//! Action tag parsing, canonicalization, and filter construction.
//!
//! `:` is reserved for configured postprocessors: a tag containing `:` splits on the first `:`
//! into `<trigger>:<value>`, where `<trigger>` is a processor name or one of its aliases and the
//! canonical form stores the processor name (`a:gs` -> `alias:gs`). A tag without `:` is a plain
//! metadata tag matching `[a-z0-9_/-]+`.

use crate::cli::config::PostprocessorMap;
use crate::conditions::FiltersOr;
use crate::errors::is_allowed;
use crate::utils::text::split_unescaped_comma;

/// A parsed tag: either a plain metadata tag or a postprocessor pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagRef<'a> {
    Plain(&'a str),
    Proc { canonical: &'a str, value: &'a str },
}

/// True for a plain metadata tag: non-empty `[a-z0-9_/-]+`.
pub fn is_plain_tag(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '/' | '-'))
}

/// The primary processor `trigger` names, either itself or one of its aliases.
pub fn canonical_proc<'a>(procs: &'a PostprocessorMap, trigger: &str) -> Option<&'a str> {
    procs
        .get_key_value(trigger)
        .map(|(name, _)| name.as_str())
        .or_else(|| {
            procs
                .iter()
                .find(|(_, proc)| proc.aliases.iter().any(|alias| alias == trigger))
                .map(|(name, _)| name.as_str())
        })
}

impl<'a> TagRef<'a> {
    /// Parses a single tag, resolving its trigger to the canonical processor name.
    pub fn parse(raw: &'a str, procs: &'a PostprocessorMap) -> Result<TagRef<'a>, String> {
        let Some((trigger, value)) = raw.split_once(':') else {
            return if is_plain_tag(raw) {
                Ok(TagRef::Plain(raw))
            } else {
                Err(format!(
                    "invalid tag '{raw}': plain tags must match [a-z0-9_/-]+"
                ))
            };
        };

        if value.is_empty() {
            return Err(format!("invalid tag '{raw}': empty postprocessor value"));
        }

        let canonical = canonical_proc(procs, trigger)
            .ok_or_else(|| format!("unknown postprocessor '{trigger}' in tag '{raw}'"))?;

        // a `claims_name` processor's value is emitted as a shell name
        if procs[canonical].claims_name
            && let Some(bad) = value.chars().find(|c| !is_allowed::alias_char(*c))
        {
            return Err(format!(
                "invalid shell name '{value}' in tag '{raw}': '{bad}' is not allowed"
            ));
        }

        Ok(TagRef::Proc { canonical, value })
    }
}

/// Parses one tag and stores its canonical spelling (`a:gs` -> `alias:gs`).
pub fn parse_and_canonicalize(raw: &str, procs: &PostprocessorMap) -> Result<String, String> {
    Ok(match TagRef::parse(raw, procs)? {
        TagRef::Plain(tag) => tag.to_string(),
        TagRef::Proc { canonical, value } => format!("{canonical}:{value}"),
    })
}

/// Parses the `#[tags]:` attribute value: unescaped-`,` separated, canonicalized tags.
pub fn parse_source_tags(line: &str, procs: &PostprocessorMap) -> Result<Vec<String>, String> {
    split_unescaped_comma(line)
        .iter()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty())
        .map(|tag| parse_and_canonicalize(tag, procs))
        .collect()
}

/// The `<value>` payloads of every `<canonical_proc>:<value>` tag on an action, in tag order.
pub fn values<'a>(
    tags: &'a [String],
    canonical_proc: &'a str,
) -> impl Iterator<Item = &'a str> + 'a {
    tags.iter().filter_map(move |tag| {
        tag.strip_prefix(canonical_proc)
            .and_then(|rest| rest.strip_prefix(':'))
    })
}

/// Builds a tag filter, normalizing `<alias_trigger>:` prefixes to `<processor_name>:`.
pub fn build_filter(patterns: &[String], procs: &PostprocessorMap) -> FiltersOr {
    let normalized = patterns
        .iter()
        .flat_map(|pattern| pattern.split(','))
        .map(|token| normalize_filter_token(token, procs))
        .collect::<Vec<_>>();

    FiltersOr::from_patterns(&normalized)
}

fn normalize_filter_token(token: &str, procs: &PostprocessorMap) -> String {
    let token = token.trim();
    let (negated, body) = match token.strip_prefix('!') {
        Some(body) => ("!", body.trim()),
        None => ("", token),
    };

    let Some((trigger, value)) = body.split_once(':') else {
        return format!("{negated}{body}");
    };
    match canonical_proc(procs, trigger) {
        Some(canonical) => format!("{negated}{canonical}:{value}"),
        None => format!("{negated}{body}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::config::PostprocessorConfig;
    use crate::conditions::Pattern;

    fn procs() -> PostprocessorMap {
        let mut procs = PostprocessorMap::new();
        procs.insert(
            "alias".into(),
            PostprocessorConfig {
                aliases: vec!["a".into()],
                claims_name: true,
                ..Default::default()
            },
        );
        procs.insert("key".into(), PostprocessorConfig::default());
        procs
    }

    #[test]
    fn canonicalizes_trigger_aliases_and_rejects_unknown_prefixes() {
        let procs = procs();

        assert_eq!(parse_and_canonicalize("a:gs", &procs).unwrap(), "alias:gs");
        assert_eq!(
            parse_and_canonicalize("alias:gs", &procs).unwrap(),
            "alias:gs"
        );
        assert_eq!(
            parse_and_canonicalize("key:^E^E", &procs).unwrap(),
            "key:^E^E"
        );
        assert_eq!(parse_and_canonicalize("git", &procs).unwrap(), "git");

        assert!(parse_and_canonicalize("keys:^g", &procs).is_err());
        assert!(parse_and_canonicalize("alias:", &procs).is_err());
        assert!(parse_and_canonicalize("Git", &procs).is_err());
        assert!(parse_and_canonicalize("git,hub", &procs).is_err());
        // `claims_name` values become shell names
        assert!(parse_and_canonicalize("a:gs x", &procs).is_err());
        assert!(is_plain_tag("git/hub-x1"));
        assert!(!is_plain_tag("key:*"));
        assert!(!is_plain_tag(""));
    }

    #[test]
    fn filter_normalizes_alias_prefixes() {
        let procs = procs();
        let filter = build_filter(
            &["a:*".into(), "!alias:gs".into(), "!key:^[[A".into()],
            &procs,
        );

        assert_eq!(
            filter.positives,
            Some(vec![Pattern::Prefix("alias:".into())])
        );
        assert_eq!(
            filter.negatives,
            vec![
                Pattern::Exact("alias:gs".into()),
                Pattern::Exact("key:^[[A".into())
            ]
        );
        assert!(filter.matches_all(&["alias:gst".into()]));
        assert!(!filter.matches_all(&["alias:gs".into()]));
    }
}
