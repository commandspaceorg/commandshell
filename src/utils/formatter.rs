use matchmaker::nucleo::text::{Line, Span, Text};

use crate::{
    compile::{actions::Variant, opts::ActionOpt},
    run::{globals::GLOBAL, mm_config::PreviewDisplayConfig},
    view::{Cmd, RunItem, RunView},
};

pub fn preview_cmd_run_formatter(template: &str, cmd: &str) -> String {
    substitute(template, &[("", cmd)])
}

fn preview_styles() -> PreviewDisplayConfig {
    GLOBAL::get_active_preview_styles()
}

fn header_lines(header: String, styles: &PreviewDisplayConfig) -> Vec<Line<'static>> {
    let underscore_len = header.len();
    vec![
        Line::from(Span::styled(header, styles.header)),
        Line::from(Span::styled("─".repeat(underscore_len), styles.rule)),
    ]
}

fn label_value(
    label: &str,
    value: impl Into<String>,
    styles: &PreviewDisplayConfig,
    value_style: matchmaker::config::StyleSetting,
) -> Line<'static> {
    Line::from(vec![
        Span::styled(label.to_string(), styles.label),
        Span::styled(value.into(), value_style),
    ])
}

fn description_lines(lines: &mut Vec<Line<'static>>, desc: &str, styles: &PreviewDisplayConfig) {
    if !desc.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(desc.to_string(), styles.description),
        ]));
    }
    lines.push(Line::default());
}

fn resolved_command(cmd: &Cmd, name: &str, view: &RunView) -> Option<String> {
    match &cmd.variant {
        Variant::Skip => None,
        _ => Some(cmd.cmd_path(name, view)),
    }
}

fn command_display(cmd: &Cmd, name: &str, view: &RunView) -> Option<String> {
    match &cmd.variant {
        Variant::Skip => None,
        Variant::Alias(_) => Some(format!("{} (alias)", cmd.cmd_path(name, view))),
        _ => Some(cmd.cmd_path(name, view)),
    }
}

fn variant_name(cmd: &Cmd) -> &'static str {
    match &cmd.variant {
        Variant::Cmd(_) => "cmd",
        Variant::Alias(_) => "alias",
        Variant::None => "none",
        Variant::Skip => "skip",
    }
}

fn action_opts(cmd: &Cmd) -> String {
    let mut opts = Vec::new();
    if cmd.opts.contains(&ActionOpt::NN) {
        opts.push("nn");
    }
    if cmd.opts.contains(&ActionOpt::RW) {
        opts.push("rw");
    }
    if opts.is_empty() {
        "none".to_string()
    } else {
        opts.join(", ")
    }
}

fn usage_description(cmd: &Cmd) -> String {
    cmd.help.label(|path| GLOBAL::get_misc().display_path(path))
}

pub fn preview_action_summary(
    cmd: &Cmd,
    name: &str,
    item: &RunItem,
    view: &RunView,
) -> Text<'static> {
    let styles = preview_styles();
    let mut lines = header_lines(
        format!(" ACTION: {} ", item.name.to_ascii_uppercase()),
        &styles,
    );

    description_lines(&mut lines, &item.desc, &styles);

    if let Some(command) = command_display(cmd, name, view) {
        lines.push(label_value("  command: ", command, &styles, styles.body));
    }

    let opts = if cmd.run.is_empty() {
        "none".to_string()
    } else {
        cmd.run.join_names_long()
    };
    lines.push(label_value("  opts:    ", opts, &styles, styles.opts));

    let plain_tags: Vec<&str> = cmd
        .tags
        .iter()
        .filter(|tag| !tag.contains(':'))
        .map(String::as_str)
        .collect();
    if !plain_tags.is_empty() {
        lines.push(label_value(
            "  tags:    ",
            plain_tags.join(", "),
            &styles,
            styles.body,
        ));
    }

    Text::from(lines)
}

pub fn preview_action_metadata(
    cmd: &Cmd,
    name: &str,
    item: &RunItem,
    view: &RunView,
) -> Text<'static> {
    let styles = preview_styles();
    let mut lines = header_lines(
        format!(" ACTION: {} ", item.name.to_ascii_uppercase()),
        &styles,
    );

    description_lines(&mut lines, &item.desc, &styles);

    if let Some(command) = resolved_command(cmd, name, view) {
        lines.push(label_value("  command: ", command, &styles, styles.body));
    }
    lines.push(label_value(
        "  variant: ",
        variant_name(cmd),
        &styles,
        styles.body,
    ));
    lines.push(label_value(
        "  source:  ",
        GLOBAL::get_misc().display_path(cmd.source.as_path()),
        &styles,
        styles.body,
    ));

    let run_opts = if cmd.run.is_empty() {
        "none".to_string()
    } else {
        cmd.run.join_names_long()
    };
    lines.push(label_value("  run opts: ", run_opts, &styles, styles.opts));
    lines.push(label_value(
        "  opts:     ",
        action_opts(cmd),
        &styles,
        styles.opts,
    ));
    lines.push(label_value(
        "  visible:  ",
        if item.visible { "visible" } else { "hidden" },
        &styles,
        styles.body,
    ));

    let tags = if cmd.tags.is_empty() {
        "none".to_string()
    } else {
        cmd.tags.join(", ")
    };
    lines.push(label_value("  tags:     ", tags, &styles, styles.body));
    lines.push(label_value(
        "  view:     ",
        view.id.clone(),
        &styles,
        styles.body,
    ));

    let mut env_keys: Vec<&str> = view.envs.keys().map(String::as_str).collect();
    env_keys.sort_unstable();
    lines.push(label_value(
        "  env keys: ",
        if env_keys.is_empty() {
            "none".to_string()
        } else {
            env_keys.join(", ")
        },
        &styles,
        styles.env_keys,
    ));

    if !cmd.remote_ref.is_empty() {
        lines.push(label_value(
            "  remote:   ",
            format!("@{}", cmd.remote_ref),
            &styles,
            styles.body,
        ));
    }

    lines.push(label_value(
        "  usage:    ",
        usage_description(cmd),
        &styles,
        styles.body,
    ));

    Text::from(lines)
}

pub fn preview_view_summary(view: &RunView) -> Text<'static> {
    let styles = preview_styles();
    let mut lines = header_lines(format!(" VIEW: {} ", view.id.to_ascii_uppercase()), &styles);

    description_lines(&mut lines, &view.desc, &styles);

    if !view.ab.is_empty() {
        lines.push(label_value(
            "  info: ",
            view.ab.clone(),
            &styles,
            styles.body,
        ));
    }

    push_view_actions(&mut lines, &styles, view.displayed_actions());

    Text::from(lines)
}

pub fn preview_view_metadata(view: &RunView) -> Text<'static> {
    let styles = preview_styles();
    let mut lines = header_lines(format!(" VIEW: {} ", view.id.to_ascii_uppercase()), &styles);

    description_lines(&mut lines, &view.desc, &styles);

    if !view.ab.is_empty() {
        lines.push(label_value(
            "  info: ",
            view.ab.clone(),
            &styles,
            styles.body,
        ));
    }

    if !view.paths.is_empty() {
        lines.push(Line::from(Span::styled("  sources:", styles.label)));
        for path in &view.paths {
            lines.push(Line::from(Span::styled(
                format!("    {}", GLOBAL::get_misc().display_path(path)),
                styles.body,
            )));
        }
    }

    if !view.short.is_empty() {
        lines.push(label_value(
            "  short:    ",
            view.short.clone(),
            &styles,
            styles.body,
        ));
    }

    let mut env_keys: Vec<&str> = view.envs.keys().map(String::as_str).collect();
    env_keys.sort_unstable();
    if !env_keys.is_empty() {
        lines.push(label_value(
            "  env keys: ",
            env_keys.join(", "),
            &styles,
            styles.env_keys,
        ));
    }

    push_view_actions(&mut lines, &styles, view.actions.iter());

    Text::from(lines)
}

fn push_view_actions<'a>(
    lines: &mut Vec<Line<'static>>,
    styles: &PreviewDisplayConfig,
    mut actions: impl Iterator<Item = &'a RunItem>,
) {
    let Some(first) = actions.next() else {
        return;
    };

    if lines.last().is_some_and(|line| !line.spans.is_empty()) {
        lines.push(Line::default());
    }
    lines.push(Line::from(Span::styled(" ACTIONS", styles.actions_header)));

    for item in std::iter::once(first).chain(actions) {
        let mut action_spans = vec![
            Span::styled("  • ", styles.bullet),
            Span::styled(item.name.clone(), styles.action_name),
        ];

        if !item.alias.is_empty() {
            action_spans.push(Span::styled(
                format!(" ({})", item.alias),
                styles.action_alias,
            ));
        }

        lines.push(Line::from(action_spans));

        if !item.desc.is_empty() {
            lines.push(Line::from(vec![
                Span::raw("      "),
                Span::styled(item.desc.clone(), styles.action_desc),
            ]));
        }
    }
}

pub fn preview_source_formatter(header: &str, body: &str) -> Text<'static> {
    let styles = preview_styles();
    let mut lines = vec![Line::from(Span::styled(
        header.to_string(),
        styles.source_path,
    ))];
    lines.extend(body.lines().map(|line| Line::raw(line.to_string())));
    Text::from(lines)
}

fn substitute(input: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '{' => {
                let mut key = String::new();
                let mut closed = false;

                while let Some(&ch) = chars.peek() {
                    chars.next();
                    if ch == '}' {
                        closed = true;
                        break;
                    }
                    key.push(ch);
                }

                if closed {
                    if let Some((_, v)) = pairs.iter().find(|(k, _)| *k == key) {
                        out.push_str(v);
                    } else {
                        out.push('{');
                        out.push_str(&key);
                        out.push('}');
                    }
                } else {
                    out.push('{');
                    out.push_str(&key);
                }
            }
            _ => out.push(c),
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::substitute;

    #[test]
    fn substitution_features() {
        let pairs = [("name", "Alice"), ("greet", "Hello"), ("", "EMPTY")];

        // basic substitution
        assert_eq!(substitute("{greet}, {name}!", &pairs), "Hello, Alice!");

        // unknown key remains unchanged
        assert_eq!(substitute("Value: {unknown}", &pairs), "Value: {unknown}");

        // empty key substitution {}
        assert_eq!(substitute("Empty: {}", &pairs), "Empty: EMPTY");

        // multiple substitutions
        assert_eq!(
            substitute("{greet} {name} {greet}", &pairs),
            "Hello Alice Hello"
        );

        // escaped braces
        assert_eq!(substitute(r"\{name\}", &pairs), "{name}");

        // escaping arbitrary character
        assert_eq!(substitute(r"\{greet}", &pairs), "{greet}");

        // unmatched opening brace
        assert_eq!(substitute("Start {name", &pairs), "Start {name");

        // unmatched closing
        assert_eq!(substitute(r"\{ {name} {} }", &pairs), "{ Alice EMPTY }");
    }
}
