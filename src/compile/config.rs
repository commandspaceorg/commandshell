use core::fmt;
use std::collections::{HashMap, HashSet};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, Visitor},
};

use crate::compile::{
    actions::{ActionKey, ActionType, Keybinds},
    inclusions::{Inclusion, SELF_ACTION_KEY},
};
use crate::preview::HelpSource;

#[derive(Deserialize, PartialEq, Debug)]
pub struct ConfigView {
    pub short: Option<String>,
    pub desc: Option<String>,
    #[serde(rename = "abstract")]
    pub ab: Option<String>,

    #[serde(default)]
    pub actions: HashMap<ActionKey, ConfigAction>,

    #[serde(deserialize_with = "deserialize_inclusions")]
    #[serde(default)]
    pub include: Vec<(String, Inclusion)>,
    pub envs: Option<HashMap<String, String>>,

    // invokes commandshell run <name>
    pub keys: Option<Keybinds>,

    #[serde(flatten)]
    pub settings: ConfigSettings,
}

#[derive(Default, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct ConfigSettings {
    pub auto_alias: Option<bool>,
    pub visible: Option<bool>,
}

#[derive(Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct ConfigAction {
    #[serde(default)]
    pub desc: String,
    /// Inline shell command, or `@<id>` to bind an installed remote action.
    pub cmd: String,
    #[serde(default)]
    pub help: HelpSource,
    #[serde(default)]
    pub opts: HashSet<String>,
    /// Tag list replacing the action's tags outright (`[]` clears inherited remote tags).
    pub tags: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ViewEntry {
    #[serde(alias = "mod")]
    view: String,
    #[serde(flatten)]
    inclusion: Inclusion,
}

fn deserialize_inclusions<'de, D>(deserializer: D) -> Result<Vec<(String, Inclusion)>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let entries: Vec<ViewEntry> = Vec::deserialize(deserializer)?;

    entries
        .into_iter()
        .map(|mut entry| {
            if entry.view.is_empty() || entry.view == "." {
                return Err(serde::de::Error::custom("invalid inclusion target"));
            }

            if entry.inclusion.actions.is_empty() && !entry.inclusion.flat {
                entry
                    .inclusion
                    .actions
                    .insert(SELF_ACTION_KEY.to_string(), String::new());
            }

            Ok((entry.view, entry.inclusion))
        })
        .collect()
}

// ---- ACTION

// Allows deserialize action from config into a lib via _ prefix
impl Serialize for ActionKey {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let s = match self.0 {
            ActionType::Normal => {
                if self.1.starts_with('_') || self.1.starts_with('-') || self.1.starts_with('*') {
                    format!("\\{}", self.1)
                } else {
                    self.1.clone()
                }
            }
            ActionType::Lib => format!("_{}", self.1),
        };
        serializer.serialize_str(&s)
    }
}

// only lib prefix is supported here
struct ActionKeyVisitor;

impl<'de> Visitor<'de> for ActionKeyVisitor {
    type Value = ActionKey;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a string representing ActionKey")
    }

    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        let key = if let Some(stripped) = v.strip_prefix('_') {
            ActionKey(ActionType::Lib, stripped.to_string())
        } else if let Some(stripped) = v.strip_prefix(r"\") {
            ActionKey(ActionType::Normal, stripped.to_string())
        } else {
            ActionKey(ActionType::Normal, v.to_string())
        };
        if key.1 == SELF_ACTION_KEY {
            return Err(E::custom("action name '.' is reserved"));
        }
        Ok(key)
    }
}

impl<'de> Deserialize<'de> for ActionKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_str(ActionKeyVisitor)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::collections::HashMap;

    #[derive(Deserialize)]
    struct Root {
        #[serde(deserialize_with = "deserialize_inclusions")]
        #[serde(default)]
        inclusions: Vec<(String, Inclusion)>,
    }

    #[test]
    fn test_inclusions_deserialization_logic() {
        let toml_str = r#"
            [[inclusions]]
            view = "api"
            actions = { "." = "custom_name", get = "", post = "" }

            [[inclusions]]
            view = "auth"

            [[inclusions]]
            view = "storage"
            flat = true
            actions = { backup = "bak", prune = "" }

            [[inclusions]]
            view = "metrics"
            action = "increment"

            [[inclusions]]
            view = "remote"
            actions = { git-branch-clean = "clean branches", port-kill = "" }
        "#;

        let root: Root = toml::from_str(toml_str).expect("Failed to parse TOML");
        let map: HashMap<_, _> = root.inclusions.into_iter().collect();

        // 1. Check explicit values including "." view rename
        let api = &map["api"];
        assert_eq!(
            api.actions,
            HashMap::from([
                (".".into(), "custom_name".into()),
                ("get".into(), "".into()),
                ("post".into(), "".into()),
            ])
        );

        // 2. Check the "." defaulting logic when neither flat nor actions is set
        let auth = &map["auth"];
        assert_eq!(auth.actions, HashMap::from([(".".into(), "".into())]));

        // 3. Check that 'flat' prevents the "." default and preserves rename/exclude map
        let storage = &map["storage"];
        assert!(storage.flat);
        assert_eq!(
            storage.actions,
            HashMap::from([("backup".into(), "bak".into()), ("prune".into(), "".into())])
        );

        // 4. Check that existing actions prevent the "." default
        let metrics = &map["metrics"];
        assert_eq!(
            metrics.actions,
            HashMap::from([("increment".into(), "".into())])
        );

        // 5. Check map form with explicit renames and empty-string identity
        let remote = &map["remote"];
        assert!(!remote.flat);
        assert_eq!(
            remote.actions,
            HashMap::from([
                ("git-branch-clean".into(), "clean branches".into()),
                ("port-kill".into(), "".into()),
            ])
        );

        // 6. Ensure "mod" validation would fail
        let invalid_toml = r#"[[inclusions]]
                             view = "." "#;
        let result: Result<Root, _> = toml::from_str(invalid_toml);
        assert!(
            result.is_err(),
            "Should have failed due to invalid inclusion target '.'"
        );
    }

    // ---------- ActionKey ----------

    #[derive(Deserialize)]
    struct Wrapper {
        key: ActionKey,
    }

    #[test]
    fn test_actionkey_deserialization() {
        let Wrapper { key: k } = toml::from_str(r#"key = "build""#).unwrap();
        assert_eq!(k, ActionKey(ActionType::Normal, "build".into()));

        let Wrapper { key: k } = toml::from_str(r#"key = "_deploy""#).unwrap();
        assert_eq!(k, ActionKey(ActionType::Lib, "deploy".into()));

        let Wrapper { key: k } = toml::from_str(r#"key = "\\_literal""#).unwrap();
        assert_eq!(k, ActionKey(ActionType::Normal, "_literal".into()));
    }

    // ---------- ConfigAction ----------

    #[test]
    fn test_configaction_deserialization() {
        let toml_str = r#"
            desc = "list"
            cmd = "eza"
            opts = ["fast", "color"]
            tags = ["git", "a:gs"]
        "#;

        let action: ConfigAction = toml::from_str(toml_str).unwrap();

        assert_eq!(action.desc, "list");
        assert_eq!(action.cmd, "eza");

        let opts = action.opts;
        assert_eq!(opts.len(), 2);
        assert!(opts.contains("fast"));
        assert!(opts.contains("color"));

        assert_eq!(
            action.tags.unwrap(),
            vec!["git".to_string(), "a:gs".to_string()]
        );
    }

    // ---------- ConfigView ----------

    #[test]
    fn test_configview_deserialize_matches_expected() {
        use std::collections::{HashMap, HashSet};

        let toml_str = r#"
        short = "core"
        desc = "core view"

        [envs]
        RUST_LOG = "debug"

        [actions._build]
        cmd = "cargo build"
        opts = ["release"]

        [actions.test]
        cmd = "cargo test"
        tags = ["key:^T"]

        [[include]]
        view = "auth"
    "#;

        let parsed: ConfigView = toml::from_str(toml_str).unwrap();

        let mut actions = HashMap::new();

        actions.insert(
            ActionKey(ActionType::Lib, "build".into()),
            ConfigAction {
                desc: String::new(),
                cmd: "cargo build".into(),
                help: HelpSource::None,
                opts: HashSet::from(["release".into()]),
                tags: None,
            },
        );

        actions.insert(
            ActionKey(ActionType::Normal, "test".into()),
            ConfigAction {
                desc: String::new(),
                cmd: "cargo test".into(),
                help: HelpSource::None,
                opts: Default::default(),
                tags: Some(vec!["key:^T".into()]),
            },
        );

        let mut envs = HashMap::new();
        envs.insert("RUST_LOG".into(), "debug".into());

        let include = vec![(
            "auth".into(),
            Inclusion {
                actions: HashMap::from([(SELF_ACTION_KEY.into(), String::new())]),
                flat: false,
            },
        )];

        let settings = ConfigSettings::default();

        let expected = ConfigView {
            actions,
            ab: None,
            short: Some("core".into()),
            desc: Some("core view".into()),
            include,
            envs: Some(envs),
            keys: None,
            settings,
        };

        assert_eq!(parsed, expected);
    }
}
