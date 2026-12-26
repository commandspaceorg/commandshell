use cba::define_collection_wrapper;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use crate::compile::Id;
use crate::errors::ScanReport;

fn deserialize_actions<'de, D>(deserializer: D) -> Result<HashMap<String, String>, D::Error>
where
    D: Deserializer<'de>,
{
    struct ActionsVisitor;

    impl<'de> Visitor<'de> for ActionsVisitor {
        type Value = HashMap<String, String>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("a string, list of strings, or map of action renames")
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            let mut map = HashMap::new();
            map.insert(value.to_string(), String::new());
            Ok(map)
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let mut map = HashMap::new();
            while let Some(action) = seq.next_element::<String>()? {
                map.insert(action, String::new());
            }
            Ok(map)
        }

        fn visit_map<A>(self, mut map_access: A) -> Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut map = HashMap::new();
            while let Some((target, alias)) = map_access.next_entry::<String, String>()? {
                map.insert(target, alias);
            }
            Ok(map)
        }
    }

    deserializer.deserialize_any(ActionsVisitor)
}

pub const SELF_ACTION_KEY: &str = ".";

/// Includes actions from another view under the current one.
///
/// Stored as a HashMap<Id, Inclusion>, deserialized from Vec<(mod, Inclusion)>.
///
/// `view` (`mod` alias), the key, refers to the view in which the specified actions should reside.
///
/// `actions` (alias `action`) maps target action names to local display names (`""` keeps the
/// original name). Accepts a string, list of strings, or `{ target = "rename" }` map.
/// The special key `"."` refers to the target view itself (as a submenu).
/// If neither `flat` nor `actions` is given, defaults to `{ "." = "" }`.
///
/// `flat` includes all invokable actions under the target view:
///   - entries in `actions` with a non-empty value rename that action,
///   - entries in `actions` with `""` exclude that action,
///   - `"."` still includes the target view submenu (under its own name if `""`, or renamed).
///
/// # Notes
/// Computed inclusion names are checked for uniqueness during [`Views::compute_inclusions()`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inclusion {
    #[serde(default, alias = "action", deserialize_with = "deserialize_actions")]
    pub actions: HashMap<String, String>,

    #[serde(default)]
    pub flat: bool,
}

impl Inclusion {
    pub fn resolved_name<'a>(target: &'a str, rename: &'a str) -> &'a str {
        if rename.is_empty() { target } else { rename }
    }

    /// Merge the other inclusion into self, recording conflicts in `report`.
    pub fn merge(&mut self, other: Self, name: &str, path: &Path, report: &mut ScanReport) {
        let was_flat = self.flat;
        if !was_flat && other.flat {
            // Upgrading from explicit to flat: empty non-"." entries were "include unchanged",
            // not flat exclusions — drop them so only "." and explicit renames carry over.
            self.actions
                .retain(|k, v| k == SELF_ACTION_KEY || !v.is_empty());
        }
        self.flat |= other.flat;

        for (target, rename) in other.actions {
            if was_flat && !other.flat && target != SELF_ACTION_KEY && rename.is_empty() {
                // Explicit unrenamed include is already covered by flat.
                continue;
            }
            match self.actions.get_mut(&target) {
                Some(existing) => {
                    if !existing.is_empty() && !rename.is_empty() && *existing != rename {
                        report.push(
                            path,
                            "inclusion",
                            format!(
                                "Conflicting rename for action '{target}' in '{name}': '{rename}' vs '{existing}'."
                            ),
                        );
                    } else if !was_flat && !other.flat {
                        report.push(
                            path,
                            "inclusion",
                            format!("Duplicate action {target} in '{name}'."),
                        );
                    } else if existing.is_empty() && !rename.is_empty() {
                        *existing = rename;
                    }
                }
                None => {
                    self.actions.insert(target, rename);
                }
            }
        }
    }
}

define_collection_wrapper!(
    #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
    #[serde(transparent)]
    Inclusions: HashMap<Id, Inclusion>
);

impl Default for Inclusions {
    fn default() -> Self {
        Self::new()
    }
}

impl Inclusions {
    /// Iterates over inclusion targets, optionally in key order.
    pub fn iter_as(&self, sort: bool) -> Box<dyn Iterator<Item = (&Id, &Inclusion)> + '_> {
        if sort {
            let mut items: Vec<_> = self.iter().collect();
            items.sort_by_key(|(id, _)| *id);
            Box::new(items.into_iter())
        } else {
            Box::new(self.iter())
        }
    }
}
