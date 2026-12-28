use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cli::config::PostprocessorMap;
use crate::compile::actions::{StoredPath, Variant};
use crate::compile::opts::ActionOpt;
use crate::compile::{View, Views};
use crate::rewrite::resolve_action_postprocessors;
use crate::shell::Dialect;

/// Collisions found across the flattened namespace of all views.
///
/// View, binary and shell function collisions are hard errors; shell alias
/// collisions and `$PATH` shadows are warnings.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionReport {
    pub view_collisions: Vec<CollisionItem>,
    pub binary_collisions: Vec<CollisionItem>,
    pub shell_function_collisions: Vec<CollisionItem>,
    pub metadata_warnings: Vec<CollisionItem>,
    pub alias_warnings: Vec<CollisionItem>,
    pub path_shadows: Vec<ShadowWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionItem {
    /// The clashing name.
    pub name: String,
    pub first_origin: String,
    pub second_origin: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShadowWarning {
    /// The `NoNamespace` name which resolves outside of the link directory.
    pub name: String,
    pub origin: String,
    pub shadowed_path: PathBuf,
}

impl CollisionReport {
    pub fn has_errors(&self) -> bool {
        !self.view_collisions.is_empty()
            || !self.binary_collisions.is_empty()
            || !self.shell_function_collisions.is_empty()
    }

    pub fn has_warnings(&self) -> bool {
        !self.metadata_warnings.is_empty()
            || !self.alias_warnings.is_empty()
            || !self.path_shadows.is_empty()
    }

    fn errors(&self) -> impl Iterator<Item = (&'static str, &CollisionItem)> {
        self.view_collisions
            .iter()
            .map(|item| ("view", item))
            .chain(self.binary_collisions.iter().map(|item| ("binary", item)))
            .chain(
                self.shell_function_collisions
                    .iter()
                    .map(|item| ("shell function", item)),
            )
    }
}

/// Formats the hard errors. Warnings are exposed through the report fields.
impl fmt::Display for CollisionReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identifier collisions found:")?;
        for (kind, item) in self.errors() {
            write!(
                f,
                "\n  {kind} '{}': {} vs {}",
                item.name, item.first_origin, item.second_origin
            )?;
        }
        Ok(())
    }
}

/// The view name used as the prefix of every action it emits.
fn effective_prefix(m: &View) -> String {
    if m.short.is_empty() {
        m.id.to_string()
    } else {
        m.short.clone()
    }
}

impl Views {
    /// Check the resolved namespace of all views for collisions.
    ///
    /// `link_dir` is used to detect `NoNamespace` actions shadowing binaries on
    /// `$PATH`; shadow detection is skipped when it is `None`.
    pub fn check_collisions(
        &self,
        dialect: Option<Dialect>,
        procs: &PostprocessorMap,
        link_dir: Option<&Path>,
    ) -> CollisionReport {
        let mut report = CollisionReport::default();

        let mut prefixes: HashMap<String, String> = HashMap::with_capacity(self.len());
        for m in self.iter() {
            report
                .metadata_warnings
                .extend(m.metadata_warnings.iter().cloned());
            let origin = m.id.to_string();
            if let Some(first) = prefixes.insert(effective_prefix(m), origin.clone()) {
                report.view_collisions.push(CollisionItem {
                    name: effective_prefix(m),
                    first_origin: first,
                    second_origin: origin,
                });
            }
        }

        let mut bins: HashMap<String, String> = HashMap::new();
        let mut functions: HashMap<String, String> = HashMap::new();
        for m in self.iter() {
            for ac in m.actions.iter() {
                // `Variant::Cmd` and `Variant::Skip` actions emit nothing
                if matches!(ac.variant, Variant::Cmd(_) | Variant::Skip) {
                    continue;
                }

                let origin = format!("{}/{}", m.id, ac.id);
                match &ac.path {
                    StoredPath::Bin(_) => record(
                        &mut bins,
                        &mut report.binary_collisions,
                        m.resolve_action(&ac.id),
                        origin,
                    ),
                    StoredPath::Source(_) if ac.variant.is_none() => record(
                        &mut functions,
                        &mut report.shell_function_collisions,
                        m.resolve_action(&ac.id),
                        origin,
                    ),
                    StoredPath::Source(_) => {}
                }
            }
        }

        // a shell function shadowing an emitted binary is just as unusable
        for (name, origin) in &functions {
            if let Some(bin_origin) = bins.get(name) {
                report.shell_function_collisions.push(CollisionItem {
                    name: name.clone(),
                    first_origin: bin_origin.clone(),
                    second_origin: origin.clone(),
                });
            }
        }

        let mut aliases: HashMap<String, String> = HashMap::new();
        for m in self.iter() {
            for ac in m.actions.iter() {
                let origin = format!("{}/{}", m.id, ac.id);

                // names claimed by tag processors that resolve cleanly for `dialect`
                let mut claimed: Vec<String> = dialect
                    .map(|dialect| {
                        resolve_action_postprocessors(m, ac, dialect, procs)
                            .into_iter()
                            .filter(|resolution| resolution.claims_name)
                            .flat_map(|resolution| resolution.values)
                            .collect()
                    })
                    .unwrap_or_default();
                if let Variant::Alias(name) = &ac.variant {
                    claimed.push(name.clone());
                }

                for alias in claimed {
                    let collides = aliases
                        .insert(alias.clone(), origin.clone())
                        .or_else(|| bins.get(&alias).or_else(|| functions.get(&alias)).cloned());
                    if let Some(first_origin) = collides
                        && first_origin != origin
                    {
                        report.alias_warnings.push(CollisionItem {
                            name: alias,
                            first_origin,
                            second_origin: origin.clone(),
                        });
                    }
                }
            }
        }

        if let Some(link_dir) = link_dir {
            for m in self.iter() {
                for ac in m.actions.iter() {
                    if !ac.opts.contains(&ActionOpt::NN)
                        || matches!(ac.variant, Variant::Cmd(_) | Variant::Skip)
                    {
                        continue;
                    }

                    let name = m.resolve_action(&ac.id);
                    let Ok(path) = which::which(&name) else {
                        continue;
                    };
                    if path.parent() != Some(link_dir) {
                        report.path_shadows.push(ShadowWarning {
                            name,
                            origin: format!("{}/{}", m.id, ac.id),
                            shadowed_path: path,
                        });
                    }
                }
            }
        }

        report
    }
}

fn record(
    seen: &mut HashMap<String, String>,
    collisions: &mut Vec<CollisionItem>,
    name: String,
    origin: String,
) {
    if let Some(first_origin) = seen.insert(name.clone(), origin.clone()) {
        collisions.push(CollisionItem {
            name,
            first_origin,
            second_origin: origin,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::config::Config;
    use crate::compile::actions::{Action, ActionKey};
    use crate::compile::opts::{ActionOpts, RunOpts};
    use crate::compile::{Id, View};
    use crate::preview::HelpSource;

    fn view(id: &str, short: &str) -> View {
        View::new(Id::new(id.into()), short.into(), String::new())
    }

    fn bin(m: &mut View, name: &str, opts: ActionOpts, tags: &[&str]) {
        m.actions
            .add(Action {
                id: ActionKey::new(name.into()),
                path: StoredPath::Bin(PathBuf::from("/bin/true")),
                source_span: None,
                variant: Variant::None,
                desc: String::new(),
                tags: tags.iter().map(|tag| tag.to_string()).collect(),
                tags_explicit: true,
                remote_ref: String::new(),
                env_conditions: Default::default(),
                opts,
                run: RunOpts::new(),
                help: HelpSource::None,
                visible: false,
            })
            .expect("failed to add action");
    }

    fn collisions(views: &Views) -> CollisionReport {
        views.check_collisions(Some(Dialect::Zsh), &Config::default().postprocessors, None)
    }

    #[test]
    fn nested_view_collides_with_hyphenated_action() {
        let mut views = Views::new();

        let mut nested = view("my/sub", "");
        bin(&mut nested, "foo", ActionOpts::new(), &[]);
        views.insert_overwrite(nested);

        let mut flat = view("my", "");
        bin(&mut flat, "sub-foo", ActionOpts::new(), &[]);
        views.insert_overwrite(flat);

        let report = collisions(&views);
        assert!(report.has_errors());
        assert_eq!(report.binary_collisions.len(), 1);
        assert_eq!(report.binary_collisions[0].name, "my-sub-foo");
    }

    #[test]
    fn view_short_collides_with_view_id() {
        let mut views = Views::new();

        let mut docker = view("docker", "d");
        bin(&mut docker, "ps", ActionOpts::new(), &[]);
        views.insert_overwrite(docker);

        let mut d = view("d", "");
        bin(&mut d, "ps", ActionOpts::new(), &[]);
        views.insert_overwrite(d);

        let report = collisions(&views);
        assert_eq!(report.binary_collisions.len(), 1);
        assert_eq!(report.binary_collisions[0].name, "d-ps");
    }

    #[test]
    fn no_namespace_binary_collides_with_namespaced_binary() {
        let mut views = Views::new();

        let mut tools = view("tools", "");
        bin(
            &mut tools,
            "git-status",
            [ActionOpt::NN].into_iter().collect(),
            &[],
        );
        views.insert_overwrite(tools);

        let mut git = view("git", "");
        bin(&mut git, "status", ActionOpts::new(), &[]);
        views.insert_overwrite(git);

        let report = collisions(&views);
        assert_eq!(report.binary_collisions.len(), 1);
        assert_eq!(report.binary_collisions[0].name, "git-status");
    }

    #[test]
    fn duplicate_claimed_name_warns() {
        let mut views = Views::new();

        let mut git = view("git", "");
        bin(&mut git, "status", ActionOpts::new(), &["alias:st"]);
        bin(&mut git, "switch", ActionOpts::new(), &["alias:st"]);
        views.insert_overwrite(git);

        let report = collisions(&views);
        assert!(!report.has_errors());
        assert!(report.has_warnings());
        assert_eq!(report.alias_warnings.len(), 1);
        assert_eq!(report.alias_warnings[0].name, "st");
    }
}
