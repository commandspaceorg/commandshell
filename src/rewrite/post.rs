//! Template-driven shell postprocessors: marker validation and fallback resolution.
//!
//! Every `[postprocessors.<name>]` dialect entry holds candidate [`TemplateRule`]s. A candidate
//! applies iff every marker in its `once` and `each` templates resolves for the action; the first
//! applying candidate emits `once` (at most once per action) followed by `each` per matching tag
//! value. When no candidate applies nothing is emitted at all.

use std::fmt;

use clap::ValueEnum;
use log::warn;

use crate::cli::config::{PostprocessorMap, TemplateRule};
use crate::compile::actions::{Action, StoredPath, Variant};
use crate::compile::views::{View, Views};
use crate::errors::ConfigError;
use crate::shell::{Dialect, SourceTarget, source_target};
use crate::tags;

/// A template marker: what a rule requires of the action it expands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Value,
    DialectFn,
    Fn,
    Bin,
    Cmd,
}

impl Marker {
    fn from_name(name: &str) -> Option<Marker> {
        match name {
            "value" => Some(Marker::Value),
            "dialect_fn" => Some(Marker::DialectFn),
            "fn" => Some(Marker::Fn),
            "bin" => Some(Marker::Bin),
            "cmd" => Some(Marker::Cmd),
            _ => None,
        }
    }

    /// The marker's name as written in a template.
    pub fn name(self) -> &'static str {
        match self {
            Marker::Value => "value",
            Marker::DialectFn => "dialect_fn",
            Marker::Fn => "fn",
            Marker::Bin => "bin",
            Marker::Cmd => "cmd",
        }
    }
}

/// A marker occurrence in a template, with its optional `:q` quoting modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerRef {
    pub marker: Marker,
    pub quoted: bool,
}

/// A template split into literal text and markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Segment<'a> {
    Literal(&'a str),
    Marker(MarkerRef),
}

/// Splits `template` into segments, rejecting unknown marker names and modifiers.
fn parse_template(template: &str) -> Result<Vec<Segment<'_>>, String> {
    let mut segments = Vec::new();
    let mut rest = template;

    while let Some(open) = rest.find('{') {
        if open > 0 {
            segments.push(Segment::Literal(&rest[..open]));
        }

        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err(format!("unclosed marker in template '{template}'"));
        };
        let body = &after[..close];

        let (name, quoted) = match body.split_once(':') {
            Some((name, "q")) => (name, true),
            Some((_, modifier)) => {
                return Err(format!(
                    "unknown marker modifier ':{modifier}' in template '{template}'"
                ));
            }
            None => (body, false),
        };
        let marker = Marker::from_name(name)
            .ok_or_else(|| format!("unknown marker '{{{name}}}' in template '{template}'"))?;

        segments.push(Segment::Marker(MarkerRef { marker, quoted }));
        rest = &after[close + 1..];
    }

    if !rest.is_empty() {
        segments.push(Segment::Literal(rest));
    }
    Ok(segments)
}

/// Validates processor names, aliases, rule lists, and template markers.
pub fn validate_postprocessors(procs: &PostprocessorMap) -> Result<(), ConfigError> {
    let mut triggers: Vec<&str> = Vec::new();
    for (name, proc) in procs {
        if !is_identifier(name) {
            return Err(ConfigError::InvalidPostprocessor(format!(
                "'{name}' is not a valid postprocessor name (allowed: a-z, 0-9, '_', '-')"
            )));
        }
        for alias in &proc.aliases {
            if !is_identifier(alias) {
                return Err(ConfigError::InvalidPostprocessor(format!(
                    "'{alias}' is not a valid alias of postprocessor '{name}' (allowed: a-z, 0-9, '_', '-')"
                )));
            }
        }
        triggers.push(name);
        triggers.extend(proc.aliases.iter().map(String::as_str));
    }

    // processor names and aliases share the tag-trigger namespace
    let total = triggers.len();
    triggers.sort_unstable();
    triggers.dedup();
    if triggers.len() != total {
        return Err(ConfigError::InvalidPostprocessor(
            "postprocessor names and aliases must be unique".into(),
        ));
    }

    for (name, proc) in procs {
        for &dialect in Dialect::value_variants() {
            let Some(rules) = proc.rules_for(dialect) else {
                continue;
            };
            if rules.rules().is_empty() {
                return Err(ConfigError::InvalidPostprocessor(format!(
                    "'{name}' has no {dialect} rules"
                )));
            }
            for rule in rules.rules() {
                validate_rule(name, dialect, rule)?;
            }
        }
    }

    Ok(())
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
}

fn validate_rule(name: &str, dialect: Dialect, rule: &TemplateRule) -> Result<(), ConfigError> {
    let templates = rule.once().into_iter().chain([rule.each()]);

    for template in templates {
        if template.is_empty() {
            return Err(ConfigError::InvalidPostprocessor(format!(
                "'{name}.{dialect}' has an empty template"
            )));
        }
        parse_template(template)
            .map_err(|e| ConfigError::InvalidPostprocessor(format!("'{name}.{dialect}': {e}")))?;
    }

    Ok(())
}

/// Why a candidate rule could not expand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved {
    /// Markers that do not resolve for the action.
    pub markers: Vec<Marker>,
    /// Template syntax problem, which a validated config never has.
    pub template: Option<String>,
}

impl fmt::Display for Unresolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(template) = &self.template {
            return write!(f, "invalid template: {template}");
        }
        let markers: Vec<String> = self
            .markers
            .iter()
            .map(|marker| format!("{{{}}}", marker.name()))
            .collect();
        write!(f, "unsatisfied markers: {}", markers.join(", "))
    }
}

/// One postprocessor's output for one action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostResolution {
    /// Whether the matched tag values introduce a name in the shell namespace.
    pub claims_name: bool,
    /// The `<value>` payloads of this processor's tags on the action.
    pub values: Vec<String>,
    /// Expanded template lines: `once` first, then `each` per value.
    pub lines: Vec<String>,
}

/// Resolves every configured postprocessor for `ac` in `dialect`.
pub fn resolve_action_postprocessors(
    view: &View,
    ac: &Action,
    dialect: Dialect,
    procs: &PostprocessorMap,
) -> Vec<PostResolution> {
    evaluate(view, ac, dialect, procs)
        .into_iter()
        .filter_map(|(_, outcome)| outcome.ok())
        .collect()
}

/// Logs one `warn!` per action and processor that has tags but no rule resolving in `dialect`.
pub fn warn_unresolved_postprocessors(
    views: &Views,
    dialect: Option<Dialect>,
    procs: &PostprocessorMap,
) {
    let Some(dialect) = dialect else {
        return;
    };
    for view in views.iter() {
        for ac in view.actions.iter() {
            for (processor, outcome) in evaluate(view, ac, dialect, procs) {
                if let Err(unresolved) = outcome {
                    warn!(
                        "postprocessor '{processor}' skipped for '{}/{}' in {dialect}: {unresolved}",
                        view.id, ac.id,
                    );
                }
            }
        }
    }
}

/// Per-processor outcome for one action, in config order.
fn evaluate(
    view: &View,
    ac: &Action,
    dialect: Dialect,
    procs: &PostprocessorMap,
) -> Vec<(String, Result<PostResolution, Unresolved>)> {
    let mut outcomes = Vec::new();

    // skipped actions never emit, and dialect-routed sources only emit into their own artifact
    if ac.variant.is_skip() || !ac.addendum_in(dialect) {
        return outcomes;
    }

    for (name, proc) in procs {
        let values = tags::values(&ac.tags, name).collect::<Vec<_>>();
        if values.is_empty() {
            continue;
        }

        // a missing dialect entry emits nothing and reports nothing
        let Some(rules) = proc.rules_for(dialect) else {
            continue;
        };

        let mut failure: Option<Unresolved> = None;
        let mut resolved = None;
        for rule in rules.rules() {
            match expand_rule(view, ac, dialect, rule, &values) {
                Ok(lines) => {
                    resolved = Some(lines);
                    break;
                }
                Err(unresolved) => merge(&mut failure, unresolved),
            }
        }

        let outcome = match resolved {
            Some(lines) => Ok(PostResolution {
                claims_name: proc.claims_name,
                values: values.iter().map(|value| value.to_string()).collect(),
                lines,
            }),
            None => Err(failure.unwrap_or(Unresolved {
                markers: Vec::new(),
                template: None,
            })),
        };
        outcomes.push((name.clone(), outcome));
    }

    outcomes
}

/// Folds a candidate's failure into the accumulated marker set of all failed candidates.
fn merge(failure: &mut Option<Unresolved>, unresolved: Unresolved) {
    let failure = failure.get_or_insert_with(|| Unresolved {
        markers: Vec::new(),
        template: None,
    });
    if failure.template.is_none() {
        failure.template = unresolved.template;
    }
    for marker in unresolved.markers {
        if !failure.markers.contains(&marker) {
            failure.markers.push(marker);
        }
    }
}

/// Expands `rule` for `(view, action)`, or reports the markers it cannot satisfy.
fn expand_rule(
    view: &View,
    ac: &Action,
    dialect: Dialect,
    rule: &TemplateRule,
    values: &[&str],
) -> Result<Vec<String>, Unresolved> {
    let invalid = |template: String| Unresolved {
        markers: Vec::new(),
        template: Some(template),
    };

    let once = match rule.once() {
        Some(template) => Some(parse_template(template).map_err(invalid)?),
        None => None,
    };
    let each = parse_template(rule.each()).map_err(invalid)?;

    let mut markers: Vec<Marker> = Vec::new();
    for segment in once.iter().flatten().chain(each.iter()) {
        if let Segment::Marker(MarkerRef { marker, .. }) = segment
            && !markers.contains(marker)
        {
            markers.push(*marker);
        }
    }

    let unsatisfied: Vec<Marker> = markers
        .into_iter()
        .filter(|marker| marker_value(view, ac, dialect, *marker, "").is_none())
        .collect();
    if !unsatisfied.is_empty() {
        return Err(Unresolved {
            markers: unsatisfied,
            template: None,
        });
    }

    let mut lines = Vec::new();
    if let Some(segments) = once {
        lines.push(render(&segments, view, ac, dialect, ""));
    }
    for value in values {
        lines.push(render(&each, view, ac, dialect, value));
    }
    Ok(lines)
}

fn render(segments: &[Segment], view: &View, ac: &Action, dialect: Dialect, value: &str) -> String {
    let mut out = String::new();
    for segment in segments {
        match segment {
            Segment::Literal(text) => out.push_str(text),
            Segment::Marker(MarkerRef { marker, quoted }) => {
                let resolved = marker_value(view, ac, dialect, *marker, value).unwrap_or_default();
                if *quoted {
                    out.push_str(&dialect.quote(&resolved));
                } else {
                    out.push_str(&resolved);
                }
            }
        }
    }
    out
}

/// The value `marker` expands to for `(view, action)` in `dialect`, `None` when it does not apply.
fn marker_value(
    view: &View,
    ac: &Action,
    dialect: Dialect,
    marker: Marker,
    value: &str,
) -> Option<String> {
    match marker {
        Marker::Value => Some(value.to_string()),
        Marker::DialectFn => (ac.variant.is_none()
            && matches!(
                source_target(ac.path.as_path()),
                Some(SourceTarget::Shell(target)) if target == dialect
            ))
        .then(|| view.resolve_action(&ac.id)),
        Marker::Fn => (ac.variant.is_none() && matches!(ac.path, StoredPath::Source(_)))
            .then(|| view.resolve_action(&ac.id)),
        Marker::Bin => {
            (!view.is_remote() && ac.variant.is_none() && matches!(ac.path, StoredPath::Bin(_)))
                .then(|| view.resolve_action(&ac.id))
        }
        Marker::Cmd => match &ac.variant {
            Variant::Cmd(body) if !body.trim().contains('\n') => Some(body.trim().to_string()),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::config::{Config, PostprocessorConfig, RuleList};
    use crate::compile::actions::ActionKey;
    use crate::compile::opts::ActionOpts;
    use crate::compile::{Id, View};
    use crate::preview::HelpSource;
    use std::path::PathBuf;

    fn action(name: &str, path: StoredPath, variant: Variant, tags: &[&str]) -> Action {
        let procs = &Config::default().postprocessors;
        Action {
            id: ActionKey::new(name.into()),
            path,
            source_span: None,
            variant,
            desc: String::new(),
            tags: tags
                .iter()
                .map(|tag| tags::parse_and_canonicalize(tag, procs).unwrap())
                .collect(),
            tags_explicit: true,
            remote_ref: String::new(),
            env_conditions: Default::default(),
            opts: ActionOpts::new(),
            run: Default::default(),
            help: HelpSource::None,
            visible: false,
        }
    }

    fn view(actions: Vec<Action>) -> View {
        let mut view = View::new(Id::new("v".into()), "v".into(), String::new());
        for ac in actions {
            view.actions.add(ac).unwrap();
        }
        view
    }

    /// The expansion lines of `name`'s postprocessors in `dialect`.
    fn lines(view: &View, name: &str, dialect: Dialect) -> Vec<String> {
        let ac = view.actions.get(&ActionKey::new(name.into())).unwrap();
        resolve_action_postprocessors(view, ac, dialect, &Config::default().postprocessors)
            .into_iter()
            .flat_map(|resolution| resolution.lines)
            .collect()
    }

    #[test]
    fn alias_falls_back_across_functions_bins_and_cmds() {
        let view = view(vec![
            action(
                "status",
                StoredPath::Source(PathBuf::from("/tmp/a.zshrc")),
                Variant::None,
                &["git", "a:gs"],
            ),
            action(
                "true",
                StoredPath::Bin(PathBuf::from("/bin/true")),
                Variant::None,
                &["a:t"],
            ),
            action(
                "btop",
                StoredPath::Source(PathBuf::from("/tmp/commandshell.toml")),
                Variant::Cmd("btop -c '$HOME'".into()),
                &["a:bt"],
            ),
            action(
                "block",
                StoredPath::Source(PathBuf::from("/tmp/commandshell.toml")),
                Variant::Cmd("echo a\necho b".into()),
                &["a:bl"],
            ),
        ]);

        assert_eq!(
            lines(&view, "status", Dialect::Zsh),
            ["alias gs='v-status'"]
        );
        assert_eq!(lines(&view, "true", Dialect::Zsh), ["alias t='v-true'"]);
        assert_eq!(
            lines(&view, "btop", Dialect::Fish),
            ["alias bt 'btop -c \\'$HOME\\''"]
        );
        assert_eq!(
            lines(&view, "btop", Dialect::Zsh),
            [r#"alias bt='btop -c '\''$HOME'\'''"#]
        );
        // a multiline command satisfies no marker, so nothing at all is emitted
        assert!(lines(&view, "block", Dialect::Zsh).is_empty());
    }

    #[test]
    fn dialect_fn_skips_atomically_outside_shell_functions() {
        let view = view(vec![
            action(
                "status",
                StoredPath::Source(PathBuf::from("/tmp/a.zshrc")),
                Variant::None,
                &["key:^G", "key:^E"],
            ),
            action(
                "bash_status",
                StoredPath::Source(PathBuf::from("/tmp/a.bashrc")),
                Variant::None,
                &["key:^G", "key:^E"],
            ),
            action(
                "shared",
                StoredPath::Source(PathBuf::from("/tmp/c.src")),
                Variant::None,
                &["key:^S"],
            ),
            action(
                "true",
                StoredPath::Bin(PathBuf::from("/bin/true")),
                Variant::None,
                &["key:^T"],
            ),
            action(
                "inline",
                StoredPath::Source(PathBuf::from("/tmp/commandshell.toml")),
                Variant::Cmd("echo hi".into()),
                &["key:^I"],
            ),
        ]);

        assert_eq!(
            lines(&view, "status", Dialect::Zsh),
            [
                "zle -N 'v-status'",
                "bindkey '^G' 'v-status'",
                "bindkey '^E' 'v-status'"
            ]
        );
        assert_eq!(
            lines(&view, "bash_status", Dialect::Bash),
            [
                r#"bind -x "\"^G\": v-bash_status""#,
                r#"bind -x "\"^E\": v-bash_status""#
            ]
        );
        // `.src`, bins, and inline commands never own a dialect function: the
        // whole processor is skipped, including its `once` template
        assert!(lines(&view, "shared", Dialect::Zsh).is_empty());
        assert!(lines(&view, "true", Dialect::Zsh).is_empty());
        assert!(lines(&view, "inline", Dialect::Zsh).is_empty());
        assert!(lines(&view, "shared", Dialect::Bash).is_empty());
        // `key` declares no posix rules: skipped silently
        assert!(lines(&view, "status", Dialect::Posix).is_empty());
    }

    #[test]
    fn validation_rejects_bad_names_markers_and_empty_rule_lists() {
        let mut procs = PostprocessorMap::new();
        procs.insert(
            "alias".into(),
            PostprocessorConfig {
                aliases: vec!["a".into()],
                zsh: Some(RuleList::One(TemplateRule::Simple(
                    "alias {value}={fn:q}".into(),
                ))),
                ..Default::default()
            },
        );
        assert!(validate_postprocessors(&procs).is_ok());

        let mut bad_marker = procs.clone();
        bad_marker.get_mut("alias").unwrap().zsh = Some(RuleList::One(TemplateRule::Simple(
            "alias {value}={typo}".into(),
        )));
        assert!(validate_postprocessors(&bad_marker).is_err());

        let mut bad_alias = procs.clone();
        bad_alias.get_mut("alias").unwrap().aliases = vec!["key".into()];
        bad_alias.insert("key".into(), PostprocessorConfig::default());
        assert!(validate_postprocessors(&bad_alias).is_err());

        let mut empty = procs.clone();
        empty.get_mut("alias").unwrap().zsh = Some(RuleList::Many(Vec::new()));
        assert!(validate_postprocessors(&empty).is_err());
    }
}
