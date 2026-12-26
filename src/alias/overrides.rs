//! User-pinned action display aliases and per-action runtime overrides
//! (`split` and `hide`), stored in `~/.config/commandshell/aliases.toml`.
//!
//! Keys are view ids, then action names. Aliases are pinned verbatim into the
//! runtime launcher and never mutated by automatic alias generation. An empty
//! pinned alias suppresses automatic alias generation for that action.

use std::{collections::BTreeMap, path::Path};

use anyhow::Context;
use cba::bath::collapse_tilde;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AliasOverride {
    pub alias: Option<String>,
    pub split: Option<bool>,
    pub hide: bool,
}

impl Serialize for AliasOverride {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if self.split.is_none() && !self.hide {
            serializer.serialize_str(self.alias.as_deref().unwrap_or(""))
        } else {
            use serde::ser::SerializeMap;
            let fields = usize::from(self.alias.is_some())
                + usize::from(self.split.is_some())
                + usize::from(self.hide);
            let mut map = serializer.serialize_map(Some(fields))?;
            if let Some(alias) = &self.alias {
                map.serialize_entry("alias", alias)?;
            }
            if let Some(split) = self.split {
                map.serialize_entry("split", &split)?;
            }
            if self.hide {
                map.serialize_entry("hide", &true)?;
            }
            map.end()
        }
    }
}

impl<'de> Deserialize<'de> for AliasOverride {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Plain(String),
            Table {
                #[serde(default)]
                alias: Option<String>,
                #[serde(default)]
                split: Option<bool>,
                #[serde(default)]
                hide: bool,
            },
        }

        Ok(match Raw::deserialize(deserializer)? {
            Raw::Plain(alias) => Self {
                alias: Some(alias),
                split: None,
                hide: false,
            },
            Raw::Table { alias, split, hide } => Self { alias, split, hide },
        })
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct AliasOverrides(pub BTreeMap<String, BTreeMap<String, AliasOverride>>);

impl<'de> Deserialize<'de> for AliasOverrides {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(transparent)]
        struct Raw(BTreeMap<String, BTreeMap<String, AliasOverride>>);

        let mut overrides = Self(Raw::deserialize(deserializer)?.0);
        overrides.prune_all();
        Ok(overrides)
    }
}

impl AliasOverrides {
    /// Read overrides from `path`, treating a missing file as empty.
    ///
    /// An existing file which cannot be read or parsed is an error, so callers
    /// can avoid silently replacing the user's pins with an empty set.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", collapse_tilde(path)))?;
        toml::from_str(&contents)
            .with_context(|| format!("failed to parse {}", collapse_tilde(path)))
    }

    /// Write overrides to `path`, creating its parent directory if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut doc = toml_edit::DocumentMut::new();
        for (view_id, actions) in &self.0 {
            let mut view_table = toml_edit::Table::new();
            for (action_name, entry) in actions {
                let item = if entry.split.is_none() && !entry.hide {
                    toml_edit::Item::Value(entry.alias.as_deref().unwrap_or("").into())
                } else {
                    let mut inline = toml_edit::InlineTable::new();
                    if let Some(alias) = &entry.alias {
                        inline.insert("alias", alias.as_str().into());
                    }
                    if let Some(split) = entry.split {
                        inline.insert("split", split.into());
                    }
                    if entry.hide {
                        inline.insert("hide", true.into());
                    }
                    toml_edit::Item::Value(toml_edit::Value::InlineTable(inline))
                };
                view_table.insert(action_name, item);
            }
            doc.insert(view_id, toml_edit::Item::Table(view_table));
        }
        std::fs::write(path, doc.to_string())
    }

    pub fn get(&self, view_id: &str, action_name: &str) -> Option<&str> {
        self.0.get(view_id)?.get(action_name)?.alias.as_deref()
    }

    pub fn get_split(&self, view_id: &str, action_name: &str) -> Option<bool> {
        self.0.get(view_id)?.get(action_name)?.split
    }

    pub fn is_hidden(&self, view_id: &str, action_name: &str) -> bool {
        self.0
            .get(view_id)
            .and_then(|actions| actions.get(action_name))
            .is_some_and(|entry| entry.hide)
    }

    /// Persist whether the action is hidden from the live picker. Any pinned
    /// alias or split override is preserved.
    pub fn set_hidden(&mut self, view_id: &str, action_name: &str, hide: bool) {
        self.0
            .entry(view_id.to_string())
            .or_default()
            .entry(action_name.to_string())
            .or_default()
            .hide = hide;
        self.prune(view_id, action_name);
    }

    pub fn any_hidden(&self) -> bool {
        self.0
            .values()
            .flat_map(|actions| actions.values())
            .any(|entry| entry.hide)
    }

    /// Pin `alias` for an action, trimming surrounding whitespace. An alias
    /// that trims to empty pins an explicit empty alias, suppressing automatic
    /// alias generation for the action. Any persisted split override is
    /// preserved.
    pub fn set(&mut self, view_id: String, action_name: String, alias: String) {
        let trimmed = alias.trim();
        self.0
            .entry(view_id)
            .or_default()
            .entry(action_name)
            .or_default()
            .alias = Some(trimmed.to_string());
    }

    /// Remove the alias pin for an action while preserving any split or hide
    /// overrides.
    pub fn clear_alias(&mut self, view_id: &str, action_name: &str) {
        if let Some(entry) = self
            .0
            .get_mut(view_id)
            .and_then(|view| view.get_mut(action_name))
        {
            entry.alias = None;
        }
        self.prune(view_id, action_name);
    }

    /// Persist whether the action's prompt arguments are shell-split. Any
    /// pinned alias or hide flag is preserved; an entry with neither alias nor
    /// an active override is removed.
    pub fn set_split(&mut self, view_id: String, action_name: String, split: bool) {
        self.0
            .entry(view_id.clone())
            .or_default()
            .entry(action_name.clone())
            .or_default()
            .split = Some(split);
        self.prune(&view_id, &action_name);
    }

    fn prune_all(&mut self) {
        for view_map in self.0.values_mut() {
            view_map.retain(|_, entry| {
                entry.alias.is_some() || entry.split == Some(true) || entry.hide
            });
        }
        self.0.retain(|_, view_map| !view_map.is_empty());
    }

    fn prune(&mut self, view_id: &str, action_name: &str) {
        if let Some(view_map) = self.0.get_mut(view_id) {
            if view_map.get(action_name).is_some_and(|entry| {
                entry.alias.is_none() && entry.split != Some(true) && !entry.hide
            }) {
                view_map.remove(action_name);
            }
            if view_map.is_empty() {
                self.0.remove(view_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir()
            .join(format!(
                "commandshell-alias-overrides-{}-{name}",
                std::process::id()
            ))
            .join("aliases.toml")
    }

    #[test]
    fn save_load_set_and_empty_alias() {
        let path = temp_path("roundtrip");
        let mut overrides = AliasOverrides::load(&path).unwrap();
        assert_eq!(overrides.get("git", "status"), None);

        overrides.set("git".into(), "status".into(), " st ".into());
        overrides.set("git".into(), "commit".into(), "ci".into());
        overrides.set("git".into(), "add".into(), "  ".into());
        overrides.set_split("git".into(), "status".into(), true);
        overrides.save(&path).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("add = \"\"")
        );

        let mut loaded = AliasOverrides::load(&path).unwrap();
        assert_eq!(loaded.get("git", "status"), Some("st"));
        assert_eq!(loaded.get("git", "commit"), Some("ci"));
        assert_eq!(loaded.get("git", "add"), Some(""));
        assert_eq!(loaded.get_split("git", "status"), Some(true));
        assert_eq!(loaded.get_split("git", "commit"), None);

        loaded.set("git".into(), "status".into(), "  ".into());
        assert_eq!(loaded.get("git", "status"), Some(""));
        assert_eq!(loaded.get_split("git", "status"), Some(true));
        assert_eq!(loaded.get("git", "commit"), Some("ci"));

        loaded.clear_alias("git", "status");
        assert_eq!(loaded.get("git", "status"), None);
        assert_eq!(loaded.get_split("git", "status"), Some(true));

        loaded.set_split("git".into(), "status".into(), false);
        assert_eq!(loaded.get_split("git", "status"), None);
        assert_eq!(loaded.get("git", "commit"), Some("ci"));

        loaded.set_hidden("git", "rebase", true);
        loaded.save(&path).unwrap();
        let mut reloaded = AliasOverrides::load(&path).unwrap();
        assert!(reloaded.is_hidden("git", "rebase"));
        assert!(reloaded.any_hidden());
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("hide = true")
        );

        // clearing the hide flag prunes the entry
        reloaded.set_hidden("git", "rebase", false);
        assert!(!reloaded.any_hidden());
        assert!(
            reloaded
                .0
                .get("git")
                .is_none_or(|m| !m.contains_key("rebase"))
        );

        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
