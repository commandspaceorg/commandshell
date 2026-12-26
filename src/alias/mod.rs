pub mod overrides;
mod split;
mod trie;

pub use overrides::AliasOverrides;

// ---------------------------------------------------------------------
use cba::{_wbog, dbog};
use trie::solve_prefix_lengths;

use crate::alias::split::split_and_hyphenate;
use crate::view::{AliasMap, RunKind, RunView, RunViews};

pub fn round_robin_sequences<'a>(entries: impl Iterator<Item = &'a Vec<&'a str>>) -> Vec<String> {
    entries
        .map(|words| {
            let max_len = words.iter().map(|w| w.chars().count()).max().unwrap_or(0);
            let mut out = String::new();

            for i in 0..max_len {
                for w in words {
                    if let Some(c) = w.chars().nth(i) {
                        out.push(c);
                    }
                }
            }

            out
        })
        .collect()
}

/// Outputs unique pairs (a, b) where a is a prefix of b
pub fn prefix_conflicts<'a>(sequences: &'a [String]) -> impl Iterator<Item = (usize, usize)> + 'a {
    (0..sequences.len()).flat_map(move |i| {
        ((i + 1)..sequences.len()).filter_map(move |j| {
            let s1 = &sequences[i];
            let s2 = &sequences[j];

            if s2.starts_with(s1) {
                Some((i, j))
            } else if s1.starts_with(s2) {
                Some((j, i))
            } else {
                None
            }
        })
    })
}

pub fn generate_aliases(entries: &[Vec<&str>], avoid: &[&str]) -> Vec<String> {
    let mut sequences = round_robin_sequences(entries.iter());

    let mut skip_indices = Vec::new();

    for (i, j) in prefix_conflicts(&sequences) {
        if !skip_indices.contains(&i) {
            // todo: this warning can be confusing since it omits the stripped alias prefix
            _wbog!(
                "Alias";
                "'{}' and '{}' have a prefix relationship",
                entries[i].join(""),
                entries[j].join("")
            );
            skip_indices.push(i);
        }
    }

    // clear the alias for the shorter conflicting
    for i in skip_indices {
        sequences[i].clear();
    }

    let lengths = solve_prefix_lengths(sequences.clone(), avoid);

    sequences
        .into_iter()
        .zip(lengths)
        .map(|(mut s, len)| {
            // if len > s.len() {
            //     s.push_str(&" ".repeat(len - s.len()));
            //     s
            // } else {
            //     s.truncate(len);
            //     s
            // }
            s.truncate(len);
            s
        })
        .collect()
}

// ------------------------------------------------------

/// Strip prefixes shared by generated aliases to shorten them further.
///
/// `avoid` holds the pinned user aliases: the picker auto-accepts on an exact
/// alias match, so a generated alias may neither prefix nor extend one.
pub fn shorten_prefixes(words: &mut Vec<String>, avoid: &[&str]) {
    use std::collections::BTreeSet;

    loop {
        let mut best_candidate: Option<(usize, Vec<String>)> = None;
        // (total_removed, prefix_len, candidate_words)

        // Collect all possible non-empty prefixes shared by ≥2 words
        let mut prefixes: BTreeSet<String> = BTreeSet::new();
        for word in words.iter().filter(|w| w.len() > 1) {
            for len in 1..word.len() {
                prefixes.insert(word[..len].to_string());
            }
        }

        for prefix in prefixes {
            // Identify all words starting with this prefix
            let group: Vec<usize> = words
                .iter()
                .enumerate()
                .filter(|(_, w)| w.starts_with(&prefix))
                .map(|(i, _)| i)
                .collect();

            if group.len() < 2 {
                continue;
            }

            // Avoid producing empty strings
            if group.iter().any(|&i| words[i].len() == prefix.len()) {
                continue;
            }

            // Create candidate with this prefix removed
            let mut candidate = words.clone();
            for &i in &group {
                candidate[i] = candidate[i][prefix.len()..].to_string();
            }

            if prefix_conflicts(&candidate).next().is_some() {
                continue; // prefix removal would create conflicts
            }

            if candidate.iter().any(|w| collides_with_pinned(w, avoid)) {
                continue; // prefix removal would shadow a pinned alias
            }

            let total_removed: usize = group.iter().map(|_| prefix.len()).sum();

            match &best_candidate {
                None => best_candidate = Some((total_removed, candidate)),
                Some((best_score, _)) => {
                    if total_removed > *best_score {
                        best_candidate = Some((total_removed, candidate));
                    }
                }
            }
        }

        if let Some((_, candidate)) = best_candidate {
            *words = candidate;
        } else {
            break;
        }
    }
}

// ------------------------------------------------------

/// Whether `word` collides with a pinned alias: identical to one, or a prefix
/// of one in either direction.
fn collides_with_pinned(word: &str, avoid: &[&str]) -> bool {
    avoid
        .iter()
        .any(|a| a.starts_with(word) || word.starts_with(a))
}

/// Assign display aliases for a view.
///
/// Aliases pinned in [`AliasOverrides`] are applied verbatim and excluded from
/// automatic alias generation, which only runs when [`RunView::auto_alias`] is
/// set. An empty pinned alias suppresses automatic alias generation for that
/// action. Generated aliases avoid colliding with non-empty pinned ones.
pub fn assign_aliases(m: &mut RunView, alias_map: &AliasMap, overrides: &AliasOverrides) {
    let mut to_alias = Vec::new();
    let mut to_alias_keys = Vec::new();
    let mut pinned = Vec::new();
    let mut to_avoid_owned: Vec<String> = Vec::new();

    for ra in &m.actions {
        if !ra.visible {
            continue;
        }
        // links fall back to the override of the action they resolve to
        let pinned_val = overrides.get(&m.id, &ra.name).or_else(|| match &ra.kind {
            RunKind::Link(link) => overrides.get(&link.target_view, &link.target_action),
            _ => None,
        });

        if let Some(alias) = pinned_val {
            if !alias.is_empty() {
                to_avoid_owned.push(alias.to_string());
            }
            pinned.push((ra.name.clone(), alias.to_string()));
            continue;
        }

        if !m.auto_alias {
            continue;
        }

        let val = match &ra.kind {
            RunKind::Cmd(_) | RunKind::Link(_) => split_and_hyphenate(&ra.name),
            RunKind::View { target } => {
                if let Some(alias) = alias_map.get(target)
                    && !alias.is_empty()
                {
                    vec![alias.as_str()]
                } else {
                    split_and_hyphenate(ra.name.rsplit('/').next().unwrap_or(&ra.name))
                }
            }
            _ => continue,
        };
        assert!(
            !val.iter().any(|s| s.is_empty()),
            "Found empty string in: {ra:?}",
        );

        to_alias_keys.push(ra.name.clone());
        to_alias.push(val);
    }

    let to_avoid: Vec<&str> = to_avoid_owned.iter().map(String::as_str).collect();
    let mut results = generate_aliases(&to_alias, &to_avoid);
    shorten_prefixes(&mut results, &to_avoid);

    for mut ra in m.actions.iter_mut() {
        ra.alias.clear();
    }

    for (k, alias) in pinned {
        if let Some(mut ra) = m.actions.get_mut(&k) {
            dbog!("Alias"; "{} -> {} (pinned)", alias, k);
            ra.alias = alias
        }
    }

    for (k, alias) in to_alias_keys.into_iter().zip(results) {
        if let Some(mut ra) = m.actions.get_mut(&k) {
            dbog!("Alias"; "{} -> {}", alias, k);
            ra.alias = alias
        }
    }
}

impl RunViews {
    /// Recompute display aliases for every view from the pinned user overrides.
    pub fn apply_aliases(&mut self, overrides: &AliasOverrides) {
        let alias_map: AliasMap = self
            .iter()
            .map(|m| (m.id.clone(), m.short.clone()))
            .collect();

        for mut m in self.inner.iter_mut() {
            assign_aliases(&mut m, &alias_map, overrides);
            let view_id = m.id.clone();
            for mut item in m.actions.iter_mut() {
                item.hidden = overrides.is_hidden(&view_id, &item.name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use cba::vec_;

    use super::*;
    use crate::{
        compile::{
            actions::{StoredPath, Variant},
            opts::{ActionOpts, RunOpts},
        },
        preview::HelpSource,
        view::{Cmd, RunItem},
    };

    #[test]
    fn handles_mixed_boundaries() {
        let result = split_and_hyphenate("fooBar42Baz7HI");
        assert_eq!(result, vec!["foo", "Bar", "42", "Baz", "7", "HI"]);
    }

    #[test]
    fn ignores_leading_and_trailing_separators() {
        let result = split_and_hyphenate("__abc123__456");
        assert_eq!(result, vec!["abc", "123", "456"]);
    }

    #[test]
    fn test_round_robin_sequences() {
        let entries = [
            vec!["ab", "cd"], // acbd
            vec!["a", "xyz"], // axyz
            vec!["foo"],      // foo
            vec!["", "bar"],  // bar
        ];

        let seqs = round_robin_sequences(entries.iter());

        assert_eq!(seqs[0], "acbd");
        assert_eq!(seqs[1], "axyz");
        assert_eq!(seqs[2], "foo");
        assert_eq!(seqs[3], "bar");
    }

    #[test]
    fn test_prefix_conflicts() {
        let sequences = vec![
            "abc".to_string(),
            "ab".to_string(),
            "abcd".to_string(),
            "xyz".to_string(),
            "xy".to_string(), // prefix of 3
            "foo".to_string(),
            "foo".to_string(), // identical counts as prefix
        ];

        let conflicts: Vec<_> = prefix_conflicts(&sequences).collect();

        let expected = vec![(1, 0), (0, 2), (1, 2), (4, 3), (5, 6)];

        assert_eq!(conflicts, expected);
    }

    #[test]
    fn large_mixed_generate_aliases() {
        let input = vec![
            vec!["alpha", "beta"],   // abletpaha
            vec!["alphabet", "bet"], // ablepthabet
            vec!["foo", "bar"],      // fboaor
            vec!["fop", "baz"],      // fboapz
            vec!["sy"],              //
            vec!["s"],               // removed from candidates due to conflict
            vec!["s"],               //
            vec!["a", "xyz"],        // axyz
            vec!["ab", "xy"],        // axby
            vec!["ac", "xz"],        // axcz
            vec![""],                // cleared
            vec!["x"],               // cleared
            vec!["xy"],              // conflict
        ];

        let avoid = vec!["xy"];

        // if input is not prefix free, then a single space is used to disambiguate
        // ensures collision-free as long as input is unique
        let out = generate_aliases(&input, &avoid);
        let expected: Vec<String> = vec_![
            "ablepthaa",
            "ablepthab",
            "fboao",
            "fboap",
            "s",
            "",
            "",
            "axy",
            "axb",
            "axc",
            "",
            "",
            "", // conflict with avoid (xy)
        ];

        assert_eq!(out, expected);
    }

    // --------------------------------------------------------------

    #[test]
    fn simple_pair() {
        let mut v = vec!["abc".into(), "abd".into()];
        shorten_prefixes(&mut v, &[]);
        assert_eq!(v, vec!["c", "d"]);
    }

    #[test]
    fn prefers_more_total_removed() {
        let mut v = vec!["fooobar".into(), "fooobaz".into(), "foooz".into()]; // strip fooo, then ba
        shorten_prefixes(&mut v, &[]);
        assert_eq!(v, vec!["ar", "az", "z"]);
    }

    #[test]
    fn avoid_prefix_conflicts() {
        let mut v = vec!["ab".into(), "abc".into()];
        shorten_prefixes(&mut v, &[]);
        assert_eq!(v, vec!["ab", "abc"]);
    }

    #[test]
    fn shortening_never_shadows_a_pinned_alias() {
        // stripping the shared `x` would make `a` a prefix of the pinned `ac`
        let mut v = vec!["xa".into(), "xb".into()];
        shorten_prefixes(&mut v, &["ac"]);
        assert_eq!(v, vec!["xa", "xb"]);
    }

    #[test]
    fn unchanged_when_no_valid_reduction() {
        let mut v = vec!["cat".into(), "dog".into(), "bird".into()];
        let orig = v.clone();
        shorten_prefixes(&mut v, &[]);
        assert_eq!(v, orig);
    }

    // --------------------------------------------------------------

    fn cmd_item(name: &str) -> RunItem {
        RunItem {
            name: name.to_string(),
            alias: String::new(),
            desc: String::new(),
            visible: true,
            hidden: false,
            kind: RunKind::Cmd(Cmd {
                variant: Variant::Cmd(name.to_string()),
                help: HelpSource::None,
                run: RunOpts::default(),
                opts: ActionOpts::new(),
                tags: Vec::new(),
                source: StoredPath::Source(std::path::PathBuf::from("/dev/null")),
                remote_ref: String::new(),
                env_conditions: Default::default(),
                source_span: None,
            }),
        }
    }

    fn run_view(id: &str, names: &[&str], auto_alias: bool) -> RunView {
        RunView {
            id: id.to_string(),
            actions: names.iter().map(|n| cmd_item(n)).collect(),
            short: String::new(),
            desc: String::new(),
            paths: Vec::new(),
            envs: Default::default(),
            ab: String::new(),
            auto_alias,
        }
    }

    fn alias_of(m: &RunView, name: &str) -> String {
        m.actions.get(&name.to_string()).unwrap().alias.clone()
    }

    #[test]
    fn pinned_overrides_are_applied_verbatim_and_avoided() {
        let mut m = run_view("git", &["status", "stash", "commit"], true);
        let mut overrides = AliasOverrides::default();
        overrides.set("git".into(), "status".into(), "st".into());
        // duplicate pinned aliases within a view are allowed
        overrides.set("git".into(), "commit".into(), "st".into());

        assign_aliases(&mut m, &AliasMap::new(), &overrides);

        assert_eq!(alias_of(&m, "status"), "st");
        assert_eq!(alias_of(&m, "commit"), "st");

        // the auto-generated alias must route around the pinned ones
        let stash = alias_of(&m, "stash");
        assert!(!stash.is_empty());
        assert_ne!(stash, "st");
    }

    #[test]
    fn link_items_fall_back_to_target_overrides() {
        let mut m = run_view("mine", &[], true);
        m.actions.inner.insert_overwrite(RunItem::new_link(
            "gs".to_string(),
            String::new(),
            "git".to_string(),
            "status".to_string(),
        ));

        let mut overrides = AliasOverrides::default();
        overrides.set("git".into(), "status".into(), "pinned".into());

        assign_aliases(&mut m, &AliasMap::new(), &overrides);

        assert_eq!(alias_of(&m, "gs"), "pinned");
    }

    #[test]
    fn disabled_auto_alias_only_applies_pins() {
        let mut m = run_view("git", &["status", "stash"], false);
        let mut overrides = AliasOverrides::default();
        overrides.set("git".into(), "status".into(), "s".into());

        assign_aliases(&mut m, &AliasMap::new(), &overrides);

        assert_eq!(alias_of(&m, "status"), "s");
        assert_eq!(alias_of(&m, "stash"), "");
    }

    #[test]
    fn empty_pin_suppresses_only_the_pinned_alias() {
        let mut m = run_view("git", &["status", "stash"], true);
        let mut overrides = AliasOverrides::default();
        overrides.set("git".into(), "status".into(), String::new());

        assign_aliases(&mut m, &AliasMap::new(), &overrides);

        assert_eq!(alias_of(&m, "status"), "");
        assert!(!alias_of(&m, "stash").is_empty());
    }
}
