use cba::env_vars;
use matchmaker::{
    config::PreviewerConfig,
    message::Event,
    nucleo::text::Text,
    preview::previewer::{PreviewMessage, Previewer},
};

use crate::{
    compile::actions::{StoredPath, Variant},
    preview::{HelpSource, PreviewLens},
    run::{
        action::cmd_target,
        globals::{GLOBAL, STORE},
        help,
        mm_item::Matchmaker,
        source,
    },
    utils::formatter::{
        preview_action_metadata, preview_action_summary, preview_cmd_run_formatter,
        preview_source_formatter, preview_view_metadata, preview_view_summary,
    },
    view::{Cmd, RunItem, RunKind, RunView},
};

struct Outcome {
    message: PreviewMessage,
    scroll_target: Option<isize>,
}

#[derive(Debug, Clone, Copy)]
struct PendingScrollTarget(Option<isize>);

/// The Previewer can be connected to [`Matchmaker`] using [`PickOptions::previewer`]
pub fn make_previewer(
    mm: &mut Matchmaker,
    previewer_config: PreviewerConfig, // note: help_str is provided seperately so help_colors is ignored
) -> Previewer {
    // initialize previewer
    let (previewer, tx) = Previewer::new(previewer_config);
    GLOBAL::set_preview_tx(tx);

    // preview handler
    mm.register_event_handler(
        Event::CursorChange | Event::PreviewChange | Event::Start | Event::Synced,
        |state, _| {
            refresh(state);
            state.preview_set_payload = None;
        },
    );

    // Once the new preview content has arrived, apply its initial scroll target.
    mm.register_event_handler(Event::PreviewFinished, |state, _| {
        if !state.preview_visible() {
            return;
        }
        if let Some(PendingScrollTarget(target)) = STORE::get::<PendingScrollTarget>()
            && let Some(preview_ui) = state.preview_ui.as_mut()
        {
            preview_ui.set_target(target);
        }
    });

    previewer
}

/// Recompute and send the preview for the current item and sticky lens.
pub fn refresh(state: &mut crate::run::mm_item::MMState<'_>) {
    if !state.preview_visible() {
        GLOBAL::send_preview(PreviewMessage::Stop);
        return;
    }
    let Some(item) = state.current_raw().cloned() else {
        GLOBAL::send_preview(PreviewMessage::Stop);
        return;
    };
    let requested = GLOBAL::get_preview_lens();
    let Some(outcome) = build_outcome(&item, requested) else {
        GLOBAL::send_preview(PreviewMessage::Stop);
        return;
    };

    STORE::set(PendingScrollTarget(outcome.scroll_target));
    if let Some(preview_ui) = state.preview_ui.as_mut() {
        preview_ui.config.frame.title.clear();
        preview_ui.set_target(outcome.scroll_target);
        if outcome.scroll_target.is_some() {
            preview_ui.reset_scroll();
        }
    }
    GLOBAL::send_preview(outcome.message);
}

/// The lenses available for an item in canonical cycle order.
pub fn available_lenses(item: &RunItem) -> Vec<PreviewLens> {
    if let Some(view) = view_for_item(item) {
        return view_lenses(&view);
    }
    if let Some((cmd, _, _)) = cmd_target(item) {
        return action_lenses(&cmd);
    }
    vec![PreviewLens::Summary, PreviewLens::Metadata]
}

/// Advance `current` to the next lens available for the highlighted item.
pub fn next_lens(current: PreviewLens, available: &[PreviewLens]) -> PreviewLens {
    let start = PreviewLens::ALL
        .iter()
        .position(|lens| *lens == current)
        .unwrap_or(0);
    for step in 1..=PreviewLens::ALL.len() {
        let candidate = PreviewLens::ALL[(start + step) % PreviewLens::ALL.len()];
        if available.contains(&candidate) {
            return candidate;
        }
    }
    current
}

fn action_lenses(cmd: &Cmd) -> Vec<PreviewLens> {
    let mut lenses = vec![PreviewLens::Summary, PreviewLens::Metadata];
    if !cmd.help.is_none() {
        lenses.push(PreviewLens::Usage);
    }
    if source::inspectable_source(cmd).is_some() {
        lenses.push(PreviewLens::Source);
    }
    lenses
}

fn view_lenses(view: &RunView) -> Vec<PreviewLens> {
    let mut lenses = vec![PreviewLens::Summary, PreviewLens::Metadata];
    if source::inspectable_view_source(view).is_some() {
        lenses.push(PreviewLens::Source);
    }
    lenses
}

fn resolve_lens(requested: PreviewLens, available: &[PreviewLens]) -> PreviewLens {
    if available.contains(&requested) {
        requested
    } else {
        PreviewLens::Metadata
    }
}

fn build_outcome(item: &RunItem, requested: PreviewLens) -> Option<Outcome> {
    if let Some(view) = view_for_item(item) {
        return Some(view_outcome(&view, requested));
    }
    let (cmd, name, view) = cmd_target(item)?;
    Some(action_outcome(&cmd, &name, item, &view, requested))
}

fn view_for_item(item: &RunItem) -> Option<RunView> {
    match &item.kind {
        RunKind::View { target } => GLOBAL::with_views(|views| views.get(target).cloned()),
        RunKind::AllView { .. } => GLOBAL::with_views(|views| views.get(&item.name).cloned()),
        RunKind::Special(_) => GLOBAL::with_views(|views| {
            views
                .get(&crate::run::theme::THEME_VIEW_ID.to_string())
                .cloned()
        }),
        _ => None,
    }
}

fn view_outcome(view: &RunView, requested: PreviewLens) -> Outcome {
    let available = view_lenses(view);
    let rendered = resolve_lens(requested, &available);

    match rendered {
        PreviewLens::Summary => Outcome {
            message: PreviewMessage::Set(preview_view_summary(view)),
            scroll_target: None,
        },
        PreviewLens::Metadata => Outcome {
            message: PreviewMessage::Set(preview_view_metadata(view)),
            scroll_target: None,
        },
        PreviewLens::Source => {
            let Some((header, text)) = source::inspectable_view_source(view) else {
                return Outcome {
                    message: PreviewMessage::Set(preview_view_metadata(view)),
                    scroll_target: None,
                };
            };
            Outcome {
                message: PreviewMessage::Set(preview_source_formatter(&header, &text)),
                scroll_target: None,
            }
        }
        PreviewLens::Usage => Outcome {
            message: PreviewMessage::Set(preview_view_metadata(view)),
            scroll_target: None,
        },
    }
}

fn action_outcome(
    cmd: &Cmd,
    name: &str,
    item: &RunItem,
    view: &RunView,
    requested: PreviewLens,
) -> Outcome {
    let available = action_lenses(cmd);
    let rendered = resolve_lens(requested, &available);

    match rendered {
        PreviewLens::Summary => Outcome {
            message: PreviewMessage::Set(preview_action_summary(cmd, name, item, view)),
            scroll_target: None,
        },
        PreviewLens::Metadata => Outcome {
            message: PreviewMessage::Set(preview_action_metadata(cmd, name, item, view)),
            scroll_target: None,
        },
        PreviewLens::Usage => match &cmd.help {
            HelpSource::Command(template) => {
                let path = cmd.cmd_path(name, view);
                Outcome {
                    message: PreviewMessage::Run(
                        preview_cmd_run_formatter(template, &path),
                        env_vars!(),
                    ),
                    scroll_target: None,
                }
            }
            HelpSource::File(path) => Outcome {
                message: PreviewMessage::Set(Text::from(help::usage_file_text(path))),
                scroll_target: None,
            },
            HelpSource::None => Outcome {
                message: PreviewMessage::Set(preview_action_metadata(cmd, name, item, view)),
                scroll_target: None,
            },
        },
        PreviewLens::Source => {
            let Some((header, text)) = source::inspectable_source(cmd) else {
                return Outcome {
                    message: PreviewMessage::Set(preview_action_metadata(cmd, name, item, view)),
                    scroll_target: None,
                };
            };
            Outcome {
                message: PreviewMessage::Set(preview_source_formatter(&header, &text)),
                scroll_target: source_scroll_target(cmd),
            }
        }
    }
}

fn source_scroll_target(cmd: &Cmd) -> Option<isize> {
    if !matches!(cmd.source, StoredPath::Source(_)) {
        return None;
    }
    if !matches!(cmd.variant, Variant::None | Variant::Alias(_)) {
        return None;
    }
    cmd.source_span.map(|(start, _)| start as isize + 1)
}
