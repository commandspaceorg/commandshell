use std::{array, time::Instant};

use crate::view::{RunItem, RunViews};
use crate::{
    errors::RunError,
    execute::ExitCmd,
    run::{
        DOUBLE_CLICK_INTERVAL,
        action::{RunAction, action_handler, run_action_aliaser},
        bg_tasks,
        confirm::ConfirmOverlay,
        globals::{EXEC_DISCRIMINANT, GLOBAL, InProcessExec, STORE},
        handlers::{paste_handler, sync_handler},
        help,
        input_bar::InputBar,
        menus::{
            ACTION_MENU_OVERLAY_INDEX, ActionMenuOverlay, PREVIEW_MENU_OVERLAY_INDEX,
            PreviewMenuOverlay,
        },
        mm_config::{HEADERS, MMCfg},
        mm_item::MMState,
        preview::make_previewer,
    },
};
use matchmaker::{
    Action as MMAction, MatchError, MatchResultExt, PickOptions,
    binds::MouseButton,
    config::{PreviewerConfig, RenderConfig},
    message::{Event, Interrupt},
    nucleo::ColumnOptions,
    render::{Click, ClickTarget},
};
use matchmaker::{
    Matchmaker,
    nucleo::{Column, ColumnIndexable, Worker},
};

pub fn make_mm(
    items: impl Iterator<Item = RunItem>,
    render: RenderConfig,
) -> Matchmaker<RunItem, ()> {
    // create worker
    let columns: [_; HEADERS.len()] = array::from_fn(|i| {
        Column::new(HEADERS[i], move |item: &RunItem, _d: &()| item.get_text(i))
    });

    let mut worker = Worker::new(columns, 0);
    worker
        .nucleo
        .sort_with(Some(std::sync::Arc::new(|(_ia, a), (_ib, b)| {
            a.name < b.name
        })));
    worker.set_stability(1);
    worker.set_column_options(2, ColumnOptions::Optional | ColumnOptions::OrUseDefault);
    worker.set_column_options(1, ColumnOptions::Optional | ColumnOptions::OrUseDefault);
    worker.set_column_options(0, ColumnOptions::Optional);

    // populate items
    worker.append(items);

    // create mm. The accept hook only matters when the picker exits with a
    // selection — commandshell exits through its own action handler / GLOBAL exit
    // command, so the hook returns nothing.
    let mut mm = Matchmaker::new(worker, |_state: &mut MMState<'_>| Vec::new());

    // config mm
    mm.config_render(render);

    // register handlers
    mm.register_event_handler(Event::Synced | Event::Resynced, sync_handler);
    mm.register_event_handler(Event::CursorChange, |_, _| bg_tasks::clear_ephemeral());

    mm
}

pub async fn start(
    views: RunViews,
    current: String,
    print: bool,
    MMCfg {
        render,
        binds,
        input,
        overlay,
        confirm,
        menu,
        matcher,
    }: MMCfg,
) -> anyhow::Result<Option<ExitCmd>> {
    // get initial items / special panes
    let (current, mut items) = match current.as_str() {
        "actions" => (
            "actions".to_string(),
            views.all_actions().collect::<Vec<_>>(),
        ),
        "views" => ("views".to_string(), views.all_views().collect::<Vec<_>>()),
        _ => {
            let current = views
                .get(&current)
                .ok_or(RunError::ViewNotFound(current))?
                .clone();
            (
                current.id.clone(),
                current.displayed_actions().cloned().collect(),
            )
        }
    };
    items.sort_by(|a, b| a.name.cmp(&b.name));

    // make mm
    let mut mm = make_mm(items.into_iter(), render);

    // set options
    mm.config_matcher(matcher);

    let previewer_config = PreviewerConfig::default();
    let previewer = make_previewer(&mut mm, previewer_config);

    help::init(&binds);
    help::register(&mut mm);

    mm.register_event_handler(Event::Clicked, |state, _| {
        let Some(click) = state.click().cloned() else {
            return;
        };
        let overlay = state.overlay_index();
        if click.button == MouseButton::Left {
            let double = is_double_click(&click);
            if overlay.is_none() && double && matches!(click.target, ClickTarget::Results { .. }) {
                GLOBAL::send_action(MMAction::Custom(RunAction::Accept));
                return;
            }
            if overlay == Some(crate::run::input_bar::OVERLAY_INDEX)
                && let ClickTarget::Footer {
                    action: Some(action),
                } = &click.target
            {
                let action = match action.as_str() {
                    "split" => RunAction::ToggleColumns,
                    "usage" => RunAction::Help,
                    "source" => RunAction::PageSource,
                    _ => return,
                };
                GLOBAL::send_action(MMAction::Custom(action));
            }
            return;
        }
        if click.button != MouseButton::Right {
            return;
        }
        match &click.target {
            ClickTarget::Results { row } if overlay.is_none() => {
                if let Some(idx) = state.picker_ui.results.get_index_of_row(*row) {
                    state.picker_ui.results.cursor_jump(idx);
                }
                GLOBAL::send_action(MMAction::Overlay(ACTION_MENU_OVERLAY_INDEX));
            }
            ClickTarget::Preview => {
                if overlay.is_none() {
                    GLOBAL::send_action(MMAction::Overlay(PREVIEW_MENU_OVERLAY_INDEX));
                } else if overlay == Some(PREVIEW_MENU_OVERLAY_INDEX) {
                    GLOBAL::send_action(MMAction::Custom(RunAction::PreviewMenu));
                }
            }
            _ => {}
        }
    });

    // run an accepted action without leaving the picker
    mm.register_interrupt_handler(Interrupt::Execute, |state| {
        if state.discriminant_payload != Some(EXEC_DISCRIMINANT) {
            return;
        }
        state.discriminant_payload = None;
        state.clear_interrupt();

        let Some(InProcessExec(exit_cmd)) = STORE::take::<InProcessExec>() else {
            return;
        };
        exit_cmd.run_in_process();
    });

    let menu_frame = menu.resolved_frame();
    let menu_query = menu.query_config();
    let mut options = PickOptions::new()
        .binds(binds)
        .ext_handler(action_handler)
        .ext_aliaser(run_action_aliaser)
        .paste_handler(paste_handler)
        .previewer(previewer)
        .overlay(InputBar::new(input))
        .overlay(ConfirmOverlay::new(confirm))
        .overlay(ActionMenuOverlay::new(
            menu_frame.clone(),
            menu_query.clone(),
        ))
        .overlay(PreviewMenuOverlay::new(menu_frame, menu_query))
        .overlay_config(overlay);

    GLOBAL::set_render_tx(options.render_tx());

    // init globals
    super::globals::init(views, current.clone(), print);

    match mm.pick(options).await.abort() {
        Ok(_) | Err(MatchError::NoMatch) => match GLOBAL::get_exit() {
            Some(Ok(cmd)) => Ok(Some(cmd)),
            Some(Err(e)) => Err(e.into()),
            None => Ok(None),
        },
        Err(err) => Err(err.into()),
    }
}

/// The click resolved most recently and when it landed, used to recognize
/// double-clicks on results rows.
#[derive(Debug, Clone)]
struct LastClick {
    click: Click,
    at: Instant,
}

fn same_click(last: &Click, current: &Click) -> bool {
    last.button == current.button
        && match (&last.target, &current.target) {
            (ClickTarget::Query { .. }, ClickTarget::Query { .. }) => true,
            (last, current) => last == current,
        }
}

fn is_double_click(click: &Click) -> bool {
    if let Some(last) = STORE::take::<LastClick>()
        && same_click(&last.click, click)
        && last.at.elapsed() < DOUBLE_CLICK_INTERVAL
    {
        return true;
    }
    STORE::set(LastClick {
        click: click.clone(),
        at: Instant::now(),
    });
    false
}
