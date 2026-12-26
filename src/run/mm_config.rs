use std::path::{Path, PathBuf};

use cba::{bait::TransformExt, bath::collapse_tilde, bo::load_type_or_default};
use matchmaker::{
    Action, bindmap,
    binds::{BindMap, BindMapExt, key},
    collections::HiddenColumns,
    config::{
        DisplayConfig, FrameSetting, MatcherConfig, OverlayConfig, PartialFrameSetting,
        PartialStyleSetting, PreviewConfig, QueryConfig, RenderConfig, ResultsConfig,
        RowConnectionStyle, StatusConfig, StringOrVec, StyleSetting, ToastConfig, UiConfig,
    },
    nucleo::{Color, Modifier},
};
use matchmaker_partial::Apply;
use matchmaker_partial_macros::partial;
use ratatui::{
    layout::HorizontalAlignment,
    widgets::{BorderType, Borders, Padding},
};
use serde::{Deserialize, Serialize};

use crate::{cli::paths, run::action::RunAction};

mod frame_result {
    use matchmaker::config::{FrameSetting, PartialFrameSetting};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(
        value: &Result<FrameSetting, PartialFrameSetting>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Ok(full) => full.serialize(serializer),
            Err(partial) => partial.serialize(serializer),
        }
    }

    pub fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<Result<FrameSetting, PartialFrameSetting>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let partial = PartialFrameSetting::deserialize(deserializer)?;
        Ok(Err(partial))
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MMConfig {
    /// The default overlay style
    #[serde(default)]
    pub ui: UiConfig,
    /// The input bar style
    #[serde(default)]
    pub query: QueryConfig,
    /// The action input bar
    #[serde(default)]
    pub input: InputBarConfig,
    /// Shared overlay base configuration inherited by per-overlay frames.
    #[serde(default)]
    pub overlay: OverlayConfig,
    /// Right-click context menu appearance.
    #[serde(default)]
    pub menu: MenuConfig,
    /// Session-ending confirmation prompt.
    #[serde(default)]
    pub confirm: ConfirmConfig,
    /// The results table style
    #[serde(default)]
    pub results: ResultsConfig,
    /// The toast log
    #[serde(default)]
    pub toast: ToastConfig,
    /// The preview panel style
    #[serde(default)]
    pub preview: PreviewConfig,
    #[serde(default)]
    pub footer: DisplayConfig,
    #[serde(default)]
    pub header: HeaderConfig,
    #[serde(default)]
    pub status: StatusConfig,
    #[serde(default)]
    pub preview_styles: PreviewDisplayConfig,
    #[serde(default)]
    pub misc: MiscConfig,
    /// Matcher backend and case behavior.
    #[serde(default)]
    pub matcher: MatcherConfig,

    // binds
    #[serde(default)]
    pub binds: BindMap<RunAction>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HeaderConfig {
    pub frame: FrameSetting,
    pub style: StyleSetting,
    pub row_connection: RowConnectionStyle,
    pub match_indent: bool,
    pub wrap: bool,
    pub show: bool,
}

impl Default for HeaderConfig {
    fn default() -> Self {
        Self {
            frame: Default::default(),
            style: StyleSetting {
                fg: Some(Color::Green),
                modifier: Modifier::ITALIC,
                ..Default::default()
            },
            row_connection: RowConnectionStyle::Capped,
            match_indent: true,
            wrap: false,
            show: true,
        }
    }
}

/// The action input bar opened for [`RunOpts::prompt`] actions.
///
/// [`RunOpts::prompt`]: crate::compile::opts::RunOpts::prompt
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InputBarConfig {
    pub frame: FrameSetting,
    pub style: StyleSetting,
    pub prompt: String,
    pub separator: Option<char>,
    pub max_cmd_words: usize,
    pub allow_double_flip: bool,
}

impl Default for InputBarConfig {
    fn default() -> Self {
        Self {
            frame: FrameSetting {
                sides: Some(Borders::ALL),
                ..Default::default()
            },
            style: StyleSetting::default(),
            prompt: "{cmd} ".to_string(),
            separator: None,
            max_cmd_words: 3,
            allow_double_flip: false,
        }
    }
}

/// Appearance of the right-click action and preview menus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MenuConfig {
    #[serde(with = "frame_result")]
    pub frame: Result<FrameSetting, PartialFrameSetting>,
    /// Frame around the menu search input. The default bottom padding reserves
    /// one blank line between the input and the choices.
    pub query_frame: FrameSetting,
}

impl Default for MenuConfig {
    fn default() -> Self {
        Self {
            frame: Err(PartialFrameSetting {
                sides: Some(Borders::ALL),
                ..Default::default()
            }),
            query_frame: FrameSetting {
                padding: Padding::new(0, 0, 0, 1).into(),
                ..Default::default()
            },
        }
    }
}

impl MenuConfig {
    pub fn resolved_frame(&self) -> FrameSetting {
        match &self.frame {
            Ok(frame) => frame.clone(),
            Err(partial) => {
                let mut frame = FrameSetting::default();
                frame.apply(partial.clone());
                frame
            }
        }
    }

    pub fn query_config(&self) -> QueryConfig {
        QueryConfig {
            frame: self.query_frame.clone(),
            prompt: String::new(),
            ..Default::default()
        }
    }
}

impl InputBarConfig {
    pub fn query_config(&self) -> QueryConfig {
        QueryConfig {
            frame: self.frame.clone(),
            style: self.style,
            prompt: self.prompt.clone(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfirmConfig {
    #[serde(default = "default_confirm_frame", with = "frame_result")]
    pub frame: Result<FrameSetting, PartialFrameSetting>,
    pub content_frame: FrameSetting,
    pub button_fg: Color,
    pub button_bg: Color,
    pub selected_fg: Color,
    pub selected_bg: Color,
    pub hotkey_modifier: Modifier,
    pub options_alignment: HorizontalAlignment,
    pub options_gap: u16,
}

fn default_confirm_frame() -> Result<FrameSetting, PartialFrameSetting> {
    Err(PartialFrameSetting {
        sides: Some(Borders::ALL),
        border_style: PartialStyleSetting {
            fg: Some(Color::White),
            ..Default::default()
        },
        padding: Some(Padding::new(2, 2, 0, 1).into()),
        ..Default::default()
    })
}

impl Default for ConfirmConfig {
    fn default() -> Self {
        Self {
            frame: default_confirm_frame(),
            content_frame: FrameSetting {
                border_type: Some(BorderType::LightDoubleDashed),
                ..Default::default()
            },
            button_fg: Color::Reset,
            button_bg: Color::Reset,
            selected_fg: Color::Black,
            selected_bg: Color::White,
            hotkey_modifier: Modifier::BOLD,
            options_alignment: HorizontalAlignment::Center,
            options_gap: 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[partial(derive(Debug, Clone, PartialEq, Deserialize, Serialize))]
pub struct PreviewDisplayConfig {
    pub header: StyleSetting,
    pub rule: StyleSetting,
    #[serde(alias = "prefix")]
    pub label: StyleSetting,
    pub body: StyleSetting,
    pub env_keys: StyleSetting,
    pub actions_header: StyleSetting,
    pub bullet: StyleSetting,
    pub action_name: StyleSetting,
    pub action_alias: StyleSetting,
    pub action_desc: StyleSetting,
    pub opts: StyleSetting,
    pub description: StyleSetting,
    pub source_path: StyleSetting,
}

impl Default for PreviewDisplayConfig {
    fn default() -> Self {
        Self {
            header: StyleSetting {
                fg: Some(Color::Blue),
                modifier: Modifier::BOLD,
                ..Default::default()
            },
            rule: StyleSetting {
                fg: Some(Color::DarkGray),
                ..Default::default()
            },
            label: StyleSetting {
                fg: Some(Color::Yellow),
                ..Default::default()
            },
            body: StyleSetting::DEFAULT,
            env_keys: StyleSetting {
                fg: Some(Color::Blue),
                ..Default::default()
            },
            actions_header: StyleSetting {
                modifier: Modifier::BOLD,
                ..Default::default()
            },
            bullet: StyleSetting {
                fg: Some(Color::Yellow),
                ..Default::default()
            },
            action_name: StyleSetting {
                fg: Some(Color::White),
                ..Default::default()
            },
            action_alias: StyleSetting {
                fg: Some(Color::DarkGray),
                modifier: Modifier::ITALIC,
                ..Default::default()
            },
            action_desc: StyleSetting::DEFAULT,
            opts: StyleSetting {
                fg: Some(Color::Blue),
                ..Default::default()
            },
            description: StyleSetting {
                modifier: Modifier::ITALIC,
                ..Default::default()
            },
            source_path: StyleSetting {
                fg: Some(Color::White),
                modifier: Modifier::ITALIC,
                ..Default::default()
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MiscConfig {
    /// Prefix shown in place of `local_dir` paths; empty disables abbreviation.
    pub local_prefix: String,
    /// Prefix shown in place of `remote_dir` paths; empty disables abbreviation.
    pub remote_prefix: String,
}

impl Default for MiscConfig {
    fn default() -> Self {
        Self {
            local_prefix: "@local".to_string(),
            remote_prefix: "@remote".to_string(),
        }
    }
}

impl MiscConfig {
    pub fn display_path(&self, path: &Path) -> String {
        let cfg = crate::cli::config::cfg();
        self.abbreviate(path, &cfg.local_dir, &cfg.remote_dir)
            .unwrap_or_else(|| collapse_tilde(path))
    }

    /// Replace the configured local/remote directory prefixes, if `path` is
    /// under either root and the corresponding prefix is enabled.
    pub fn abbreviate(&self, path: &Path, local_dir: &Path, remote_dir: &Path) -> Option<String> {
        let abbreviate = |prefix: &str, base: &Path| {
            if prefix.is_empty() {
                return None;
            }
            let rest = path.strip_prefix(base).ok()?;
            let mut out = PathBuf::from(prefix);
            if !rest.as_os_str().is_empty() {
                out.push(rest);
            }
            Some(out.to_string_lossy().into_owned())
        };
        abbreviate(&self.local_prefix, local_dir)
            .or_else(|| abbreviate(&self.remote_prefix, remote_dir))
    }
}

/// Load `[misc]` from the picker config so non-picker commands (scan/apply)
/// can use the same configured path prefixes.
pub fn init_misc(path: &Path) {
    let cfg: MMConfig = load_type_or_default(path, None, |s| toml::from_str(s));
    crate::run::globals::GLOBAL::init_misc(cfg.misc);
}

impl Default for MMConfig {
    fn default() -> Self {
        toml::from_str(include_str!("../../assets/config/mm.toml")).unwrap()
    }
}

pub fn default_binds() -> BindMap<RunAction> {
    let mut base = BindMap::default_binds();

    let ret = bindmap!(
        key!(enter) => RunAction::Accept,
        key!(shift-enter) => RunAction::AlternateExecute,
        key!(alt-enter) => RunAction::AlternateExecute,
        key!(ctrl-z) => RunAction::Back,
        key!(ctrl-shift-z) => RunAction::Forward,
        key!(ctrl-a) => RunAction::All,
        key!(ctrl-e) => RunAction::Views,
        key!(alt-h) => RunAction::Help,
        key!(F1) => RunAction::ShowPreview,
        key!(alt-v) => RunAction::PageSource,
        key!(alt-p) => RunAction::CyclePreviewMode,
        key!(alt-a) => RunAction::Alias,
        key!(ctrl-s) => RunAction::ToggleColumns,
        key!('?') => Action::SwitchPreview(None),
    );

    base.extend(ret);

    base
}

pub static HEADERS: [&str; 3] = ["name", "alias", "description"];
pub const ALIAS_COL: usize = 1;
pub const DESCRIPTION_COL: usize = 2;

pub struct MMCfg {
    pub render: RenderConfig,
    pub binds: BindMap<RunAction>,
    pub input: InputBarConfig,
    pub overlay: OverlayConfig,
    pub confirm: ConfirmConfig,
    pub menu: MenuConfig,
    pub matcher: MatcherConfig,
}

pub fn get_mm_cfg(path: &Path) -> MMCfg {
    let MMConfig {
        mut results,
        ui,
        query,
        input,
        overlay,
        mut menu,
        mut confirm,
        toast,
        preview,
        footer,
        header,
        status,
        preview_styles,
        misc,
        matcher,
        mut binds,
    } = load_type_or_default(path, None, |s| toml::from_str(s));

    if let Err(partial) = menu.frame.clone() {
        let mut full = overlay.frame.clone();
        full.apply(partial);
        menu.frame = Ok(full);
    }
    if let Err(partial) = confirm.frame.clone() {
        let mut full = overlay.frame.clone();
        if partial
            .style
            .as_ref()
            .is_none_or(|style| style.modifier.is_empty())
        {
            full.style.modifier = Modifier::ITALIC;
        }
        full.apply(partial);
        confirm.frame = Ok(full);
    }

    binds = default_binds().modify(|x| x.extend(binds));

    let mut hidden_columns = HiddenColumns::new_with_size(HEADERS.len());
    hidden_columns.set(DESCRIPTION_COL);
    results.hidden_columns = hidden_columns;

    let header = DisplayConfig {
        frame: header.frame,
        style: header.style,
        match_indent: header.match_indent,
        row_connection: header.row_connection,
        wrap: header.wrap,
        content: header.show.then_some(StringOrVec::Vec(
            HEADERS.iter().map(|s| s.to_string()).collect(),
        )),
        header_lines: 0,
        interactions: Default::default(),
    };

    let base_render = RenderConfig {
        ui,
        query,
        results,
        status,
        toast,
        preview,
        footer,
        header,
    };

    crate::run::globals::GLOBAL::set_base_render(base_render.clone());
    crate::run::globals::GLOBAL::init_base_preview_styles(preview_styles.clone());
    crate::run::globals::GLOBAL::init_misc(misc);

    let mut render = base_render;
    let mut active_preview_styles = preview_styles;

    if let Ok(content) = std::fs::read_to_string(paths::theme_path()) {
        if let Ok((theme_render, theme_preview)) = crate::run::theme::parse_theme_content(&content)
        {
            render.apply(theme_render);
            if let Some(t_styles) = theme_preview {
                active_preview_styles.apply(t_styles);
            }
        }
    }

    crate::run::globals::GLOBAL::set_active_preview_styles(active_preview_styles);

    MMCfg {
        render,
        binds,
        input,
        overlay,
        confirm,
        menu,
        matcher,
    }
}
