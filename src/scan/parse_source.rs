use crate::cli::config::PostprocessorMap;
use crate::compile::{actions::*, opts::*};
use crate::conditions::{EnvConditions, ParsedConditions};
use crate::errors::ParseSourceError;
use crate::errors::{AddActionError, is_allowed};
use crate::preview::HelpSource;
use crate::tags;
use cba::{_dbg, _eprint, _wbog, dbog, ibog, wbog};
use std::path::Path;
use std::str::FromStr;

#[derive(Debug, strum_macros::Display)]
#[strum(serialize_all = "lowercase")]
pub enum ParseSourceState {
    Fun,
    Alias,
    Cmd,
    Skip,

    AliasBlock,
    CmdBlock,

    None,
}

impl ParseSourceState {
    fn is_expecting(&self) -> bool {
        matches!(
            self,
            ParseSourceState::Fun
                | ParseSourceState::Alias
                | ParseSourceState::Cmd
                | ParseSourceState::Skip
        )
        // AliasBlock ends does not expect a continuation and transitions to None if none is given
        // CmdBlock always continues, possibly transitioning to None
    }
}

#[derive(Debug, Default, Clone)]
struct PartialAction {
    desc: String,
    help: HelpSource,
    tags: Vec<String>,
    opts: ActionOpts,
    run: RunOpts,
    visibility: Visibility,
    env_conditions: EnvConditions,
    desc_set: bool,
}

impl Actions {
    /// Called in [`add_source`]
    fn add_fun(
        &mut self,
        name: &str,
        PartialAction {
            desc,
            help,
            tags,
            opts,
            run,
            mut visibility,
            env_conditions,
            desc_set: _,
        }: PartialAction,
        ctx: &SourceCtx<'_>,
        variant: Variant,
        source_span: Option<(usize, usize)>,
    ) -> Result<(), AddActionError> {
        let key = ActionKey::new_auto(name, ctx.lib);
        visibility.merge_base(ctx.base_visibility);
        let visible = visibility.resolve(ctx.default_visible);

        if matches!(variant, Variant::Alias(_)) && key.lib() {
            return Err(AddActionError::InvalidAction(
                name.into(),
                "lib and alias are exclusive".into(),
            ));
        }

        if variant.is_skip() && self.contains_key(&key) {
            return Ok(());
            // if it doesn't exist, we need to provide some info when parsing
        }

        self.add_with_override(
            Action {
                id: key,
                path: StoredPath::Source(ctx.source.into()),
                source_span,
                desc,
                tags_explicit: !tags.is_empty(),
                tags,
                remote_ref: String::new(),
                env_conditions,
                visible,
                opts,
                run,
                help,
                variant,
            },
            ctx.allow_overrides,
        )?;

        Ok(())
    }
}

impl PartialAction {
    pub fn set_help(&mut self, s: &str, base_dir: &Path) -> Result<(), String> {
        if self.help != Default::default() {
            return Err(format!("help redeclaration: (was {:?})", self.help));
        }
        match HelpSource::from_str(s) {
            Ok(mut p) => {
                p.resolve_relative(base_dir);
                self.help = p;
                Ok(())
            }
            Err(e) => Err(format!("error parsing help: {}", e)),
        }
    }

    pub fn set_opts(&mut self, s: &str) -> Result<(), String> {
        // no redeclaration check
        for part in s.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }

            if let Ok(opt) = ActionOpt::from_str(part) {
                self.opts.insert(opt);
            } else if !self
                .run
                .apply_flag(part)
                .map_err(|bad| format!("conflicting option: {bad}"))?
            {
                if !self
                    .visibility
                    .apply_flag(part)
                    .map_err(|bad| format!("conflicting option: {bad}"))?
                {
                    return Err(format!("invalid option: {part}"));
                }
            }
        }
        Ok(())
    }

    /// Appends `#[tags]:` values; several attribute lines accumulate in order.
    pub fn push_tags(&mut self, s: &str, procs: &PostprocessorMap) -> Result<(), String> {
        self.tags.extend(tags::parse_source_tags(s, procs)?);
        Ok(())
    }

    pub fn set_desc(&mut self, s: &str) -> Result<(), String> {
        if self.desc_set {
            return Err("description redeclaration".into());
        }
        self.desc = s.to_string();
        self.desc_set = true;
        Ok(())
    }

    pub fn push_desc(&mut self, s: &str) -> Result<(), String> {
        if s.is_empty() {
            return Ok(());
        }
        if self.desc_set {
            return Err("description redeclaration".into());
        }

        if !self.desc.is_empty() {
            self.desc.push('\n');
        }
        self.desc.push_str(s);
        Ok(())
    }

    pub fn clear_desc(&mut self) {
        self.desc.clear();
        self.desc_set = false;
    }
}

// my-alias="instructions 1" -> my-alias
// we don't support alias renaming
fn parse_alias(s: &str) -> Result<String, char> {
    if let Some((name, _)) = s.split_once('=') {
        if let Some(bad) = name.chars().find(|&c| !is_allowed::alias_char(c)) {
            Err(bad)
        } else if name.is_empty() {
            Err('=')
        } else {
            Ok(name.to_string())
        }
    } else {
        Err('=')
    }
}

/// A shell function declaration header: `<indent><name>() {`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunDecl {
    pub name: String,
    /// Byte offset of the name, i.e. the declaration's indentation column.
    pub start: usize,
    /// Byte offset one past the last character of the name.
    pub end: usize,
    /// True when the block opens and closes on the header line (`fn() { ...; }`),
    /// so no body tracking is needed; `body` then holds its contents.
    pub single_line: bool,
    /// Body contents of a single-line declaration, empty otherwise.
    pub body: String,
}

/// Parses a shell function declaration header.
///
/// Accepts `<indent><name>() {` with optional whitespace before `()` and before `{`, where
/// `<name>` is non-empty and only holds [`is_allowed::shell_name_char`]s.
pub fn scan_fun_from_line_def(s: &str) -> Option<FunDecl> {
    let s_trim = s.trim_start();
    let offset = s.len() - s_trim.len();

    let name_end = s_trim
        .find(|c: char| c.is_whitespace() || c == '(')
        .unwrap_or(s_trim.len());
    let name = &s_trim[..name_end];

    let rest = s_trim[name_end..].trim_start();
    let rest = rest.strip_prefix("()")?.trim_start().strip_prefix('{')?;

    if name.is_empty() || !name.chars().all(is_allowed::shell_name_char)
    // reduce false positives by skipping names with characters forbidden to shell function names
    {
        _wbog!("A function declaration with invalid chars was skipped: {s}");
        return None;
    }

    let rest = rest.trim_start();
    let trimmed = rest.trim_end();
    let single_line = trimmed.ends_with('}');
    let body = if single_line {
        trimmed[..trimmed.len() - 1].trim_end().to_string()
    } else {
        String::new()
    };
    if !rest.is_empty() && !rest.starts_with('#') {
        wbog!(
            "Function declaration with trailing content detected:\n{}\n(to silence this warning, move the part after {{.. to a separate line)",
            s
        );
    }

    Some(FunDecl {
        name: name.to_string(),
        start: offset,
        end: offset + name_end,
        single_line,
        body,
    })
}

/// True when the first non-whitespace char of `line` is `}` at column `indent`.
pub fn closes_block(line: &str, indent: usize) -> bool {
    line.char_indices()
        .find(|&(_, c)| !c.is_whitespace())
        .is_some_and(|(i, c)| i == indent && c == '}')
}

impl ParseSourceState {
    fn set_state(&mut self, new: ParseSourceState) -> Result<(), String> {
        match self {
            ParseSourceState::Alias
            | ParseSourceState::AliasBlock // require a reset between AliasBlock and new
            | ParseSourceState::Cmd => {
                Err(format!("state redefined (was {}): {}", self, new))
            }
            ParseSourceState::Skip => Ok(()),
            ParseSourceState::None | ParseSourceState::Fun => {
                *self = new;
                Ok(())
            },
            ParseSourceState::CmdBlock => unreachable!(),
        }
    }

    fn set_state_if_none(&mut self) {
        if matches!(self, ParseSourceState::None) {
            *self = ParseSourceState::Fun
        }
    }
}

#[derive(Default)]
struct ParseSourceCmd {
    body: String,
    close: String,
    name: Option<String>,
    start_line: usize,
}

/// Settings shared by every action parsed from one source file.
pub struct SourceCtx<'a> {
    pub source: &'a Path,
    pub base_opts: ActionOpts,
    pub base_run: RunOpts,
    pub base_visibility: Visibility,
    pub default_visible: bool,
    pub lib: bool,
    pub allow_overrides: bool,
    pub procs: &'a PostprocessorMap,
}

/// Use a state machine to parse directives from a shell source file.
///
/// #[alias]: begins the alias state, which ends on encountering a non-empty, non-directive line which does not begin with `"alias "`.
pub fn add_source(actions: &mut Actions, ctx: SourceCtx<'_>) -> Result<(), ParseSourceError> {
    let file = std::fs::File::open(ctx.source)?;
    let reader: std::io::BufReader<std::fs::File> = std::io::BufReader::new(file);
    dbog!("Source"; "{:?}", ctx.source);

    let base_pa = PartialAction {
        opts: ctx.base_opts.clone(),
        run: ctx.base_run,
        ..Default::default()
    };

    let mut state = ParseSourceState::None;
    let mut pa = base_pa.clone();
    let mut cmd = ParseSourceCmd::default();
    let mut skip = false;
    // indentation column of the function body we are currently inside of
    let mut body_indent: Option<usize> = None;
    // action added for the function body we are currently inside of, and its start line
    let mut pending_body: Option<(ActionKey, usize)> = None;
    // first directly attached attribute/comment line of the pending action
    let mut pa_start: Option<usize> = None;

    for (ln, line) in std::io::BufRead::lines(reader)
        .enumerate()
        .map(|(i, l)| (i + 1, l))
    {
        let line = line?;
        if line.trim_start().is_empty() {
            if matches!(state, ParseSourceState::AliasBlock) {
                state = ParseSourceState::None;
                pa = PartialAction::default();
            }
            pa_start = None;
            continue;
        }

        // function bodies are opaque: nested declarations are not actions
        if let Some(indent) = body_indent {
            if closes_block(&line, indent) {
                body_indent = None;
                if let Some((key, start_line)) = pending_body.take()
                    && let Some(mut action) = actions.get_mut(&key)
                {
                    action.source_span = Some((start_line, ln));
                }
            }
            continue;
        }

        match state {
            ParseSourceState::Alias | ParseSourceState::AliasBlock => {
                if let Some(line) = line.trim_start().strip_prefix("alias ") {
                    ibog!("Alias"; "{line}");
                    let name = parse_alias(line).map_err(|bad| {
                        ParseSourceError::ParseAlias(
                            ln,
                            format!("invalid character '{}' in {}", bad, line),
                        )
                    })?;

                    let start_line = pa_start.unwrap_or(ln);
                    if !skip {
                        let variant = Variant::Alias(name.to_string());
                        // The name field is used for display, the other fields are irrelevant
                        actions
                            .add_fun(&name, pa.clone(), &ctx, variant, Some((start_line, ln)))
                            .map_err(|e| ParseSourceError::AddActionError(ln, e))?;
                        // keep other settings through alias blocks
                        pa.clear_desc();
                    } else {
                        dbog!("Skipped"; "{name}")
                    }

                    pa_start = None;
                    state = ParseSourceState::AliasBlock;
                    continue;
                }
            }
            ParseSourceState::Fun | ParseSourceState::None if !skip => {
                if let Some(FunDecl {
                    name,
                    start,
                    end,
                    single_line,
                    ..
                }) = scan_fun_from_line_def(&line)
                {
                    ibog!("Function"; "{}", &line[start..end]);
                    let start_line = pa_start.unwrap_or(ln);
                    let key = ActionKey::new_auto(&name, ctx.lib);
                    actions
                        .add_fun(&name, pa, &ctx, Variant::None, Some((start_line, ln)))
                        .map_err(|e| ParseSourceError::AddActionError(ln, e))?;
                    if !single_line {
                        body_indent = Some(start);
                        pending_body = Some((key, start_line));
                    }

                    pa_start = None;
                    pa = base_pa.clone();
                    state = ParseSourceState::None;
                    continue;
                }
            }
            ParseSourceState::CmdBlock => {
                if line == cmd.close {
                    let name = cmd.name.take().unwrap();
                    let span = Some((cmd.start_line, ln));

                    if skip {
                        actions
                            .add_fun(&name, pa, &ctx, Variant::Skip, span)
                            .map_err(|e| ParseSourceError::AddActionError(ln, e))?;
                    } else {
                        actions
                            .add_fun(
                                &name,
                                pa,
                                &ctx,
                                Variant::Cmd(std::mem::take(&mut cmd.body)),
                                span,
                            )
                            .map_err(|e| ParseSourceError::AddActionError(ln, e))?;
                    }

                    pa_start = None;
                    pa = base_pa.clone();
                    cmd = ParseSourceCmd::default();
                    state = ParseSourceState::None;
                    skip = false;
                } else if !skip {
                    cmd.body.push_str(&line);
                    cmd.body.push('\n');
                }
                continue;
            }
            _ => {
                let _line = line.trim_start();
                if let Some(FunDecl {
                    name,
                    start,
                    end,
                    single_line,
                    body,
                }) = scan_fun_from_line_def(_line)
                {
                    _eprint!("Opened block in state: {state}");
                    ibog!("Block"; "{}", &_line[start..end]);
                    let start_line = pa_start.unwrap_or(ln);
                    if single_line {
                        // the block opened and closed on this line: register immediately
                        // instead of waiting for a closing `}` that never comes
                        let variant = if skip {
                            Variant::Skip
                        } else {
                            Variant::Cmd(body)
                        };
                        actions
                            .add_fun(&name, pa, &ctx, variant, Some((start_line, ln)))
                            .map_err(|e| ParseSourceError::AddActionError(ln, e))?;

                        pa_start = None;
                        pa = base_pa.clone();
                        skip = false;
                        state = ParseSourceState::None;
                        continue;
                    }
                    cmd = ParseSourceCmd {
                        body: String::new(),
                        close: format!("{}}}", &line[..line.len() - _line.len()]), // keep indentation
                        name: Some(name),
                        start_line,
                    };

                    state = ParseSourceState::CmdBlock;
                    continue;
                }
            }
        }

        // fall through on non-declaration line/none state, if definition, we enter an expecting state
        if let Some(line) = line.trim_start().strip_prefix("#[") {
            dbog!("Attribute"; "#[{line}");
            if pa_start.is_none() {
                pa_start = Some(ln);
            }

            if let Some(desc) = line.strip_prefix("desc]: ").map(str::trim) {
                pa.set_desc(desc)
                    .map_err(|e| ParseSourceError::ParseAttr(ln, e))?;
                state.set_state_if_none()
            } else if let Some(prev) = line.strip_prefix("help]: ").map(str::trim) {
                pa.set_help(prev, ctx.source.parent().unwrap_or(Path::new("")))
                    .map_err(|e| ParseSourceError::ParseAttr(ln, e))?;
                state.set_state_if_none()
            } else if let Some(tags) = line.strip_prefix("tags]: ").map(str::trim) {
                pa.push_tags(tags, ctx.procs)
                    .map_err(|e| ParseSourceError::ParseAttr(ln, e))?;
                state.set_state_if_none()
            } else if line.trim_end() == "alias]" {
                state
                    .set_state(ParseSourceState::Alias)
                    .map_err(|e| ParseSourceError::ParseAttr(ln, e))?;
            } else if line.trim_end() == "cmd]" {
                state
                    .set_state(ParseSourceState::Cmd)
                    .map_err(|e| ParseSourceError::ParseAttr(ln, e))?;
            } else if let Some(opts) = line.strip_prefix("opts]: ").map(str::trim) {
                pa.set_opts(opts)
                    .map_err(|e| ParseSourceError::ParseAttr(ln, e))?;
                state.set_state_if_none()
            } else if let Some(_conds) = line
                .strip_prefix("cond]: ")
                .or_else(|| line.strip_prefix("conds]: "))
                .map(str::trim)
            {
                let conds: Vec<_> = _conds.split_whitespace().collect();
                let conds: ParsedConditions = conds
                    .try_into()
                    .map_err(|e| ParseSourceError::SysConditionParseError(ln, e))?;
                if !conds.conditions.satisfied() {
                    skip = true;
                }
                pa.env_conditions.extend(conds.env);
                _dbg!(&ctx.source; skip);
                state.set_state_if_none();
                // todo: better conditions
            } else if line.contains("]") {
                return Err(ParseSourceError::ParseAttr(ln, format!("#[{line}")));
                // should we allow?
            }
        } else if let Some(desc) = line.strip_prefix("#: ").map(str::trim) {
            if pa_start.is_none() {
                pa_start = Some(ln);
            }
            pa.push_desc(desc.trim())
                .map_err(|e| ParseSourceError::ParseAttr(ln, e))?;
            state.set_state_if_none()
        } else {
            // attributes should be followed by definitions or declarations
            pa_start = None;
            state = if state.is_expecting() {
                return Err(ParseSourceError::Unexpected(ln, line.to_string()));
            } else {
                skip = false;
                ParseSourceState::None
            }
        }
    }

    if state.is_expecting() || matches!(state, ParseSourceState::CmdBlock) {
        Err(ParseSourceError::UnexpectedEnd(state))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "\
#[desc]: Status
#[tags]: git, a:gst
status() {
    helper() {
        echo helper
    }
    helper
}

if true; then
    cond() {
        echo cond
    }
fi

#[cmd]
inline() {
    echo inline
}

_private() {
    :
}
";

    fn scan(name: &str, contents: &str) -> Result<Actions, ParseSourceError> {
        let dir = std::env::temp_dir().join("commandshell_parse_source_tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, contents).unwrap();

        let mut actions = Actions::new();
        let defaults = crate::cli::config::Config::default();
        add_source(
            &mut actions,
            SourceCtx {
                source: &path,
                base_opts: ActionOpts::new(),
                base_run: RunOpts::new(),
                base_visibility: Visibility::default(),
                default_visible: false,
                lib: false,
                allow_overrides: false,
                procs: &defaults.postprocessors,
            },
        )?;
        Ok(actions)
    }

    #[test]
    fn registers_top_level_and_conditional_functions() {
        let actions = scan("nested.zsh", SOURCE).unwrap();

        assert!(actions.contains_key(&ActionKey::new("status".into())));
        assert!(actions.contains_key(&ActionKey::new("cond".into())));
        assert!(actions.contains_key(&ActionKey::new_lib("private".into())));
        // nested declarations belong to the enclosing function body
        assert!(!actions.contains_key(&ActionKey::new("helper".into())));

        let inline = actions.get(&ActionKey::new("inline".into())).unwrap();
        assert!(matches!(inline.variant, Variant::Cmd(_)));
        assert_eq!(inline.source_span, Some((16, 19)));

        let status = actions.get(&ActionKey::new("status".into())).unwrap();
        assert_eq!(status.tags.as_slice(), ["git", "alias:gst"]);
        assert!(status.tags_explicit);
        assert_eq!(status.source_span, Some((1, 8)));

        let cond = actions.get(&ActionKey::new("cond".into())).unwrap();
        assert_eq!(cond.source_span, Some((11, 13)));

        let private = actions.get(&ActionKey::new_lib("private".into())).unwrap();
        assert_eq!(private.source_span, Some((21, 23)));
    }

    #[test]
    fn env_conditions_are_stored_without_skipping_actions() {
        let actions = scan("env.zsh", "#[cond]: KEY=value\nfn() {\n    :\n}\n").unwrap();
        let action = actions.get(&ActionKey::new("fn".into())).unwrap();
        assert_eq!(
            action.env_conditions,
            EnvConditions(vec![crate::conditions::EnvCondition::Equals {
                key: "KEY".into(),
                value: "value".into(),
            }])
        );
    }

    #[test]
    fn tag_lines_accumulate_and_keep_escaped_commas() {
        let actions = scan(
            "tags.zsh",
            "#[tags]: key:\\C-e\n#[tags]: key:\\,x, git\nfn() {\n    :\n}\n",
        )
        .unwrap();

        let tags = &actions.get(&ActionKey::new("fn".into())).unwrap().tags;
        assert_eq!(tags.as_slice(), ["key:\\C-e", "key:,x", "git"]);
    }

    #[test]
    fn one_line_bodies_close_on_their_header_line() {
        let actions = scan(
            "oneline.zsh",
            concat!(
                "#[cmd]\n",
                "inline() { echo inline }\n",
                "one() { :; }\n",
                "#[tags]: git\n",
                "two() { echo two }\n",
            ),
        )
        .unwrap();

        let inline = actions.get(&ActionKey::new("inline".into())).unwrap();
        assert!(matches!(&inline.variant, Variant::Cmd(b) if b.as_str() == "echo inline"));
        assert!(actions.contains_key(&ActionKey::new("one".into())));
        let two = actions.get(&ActionKey::new("two".into())).unwrap();
        assert_eq!(two.tags.as_slice(), ["git"]);
    }

    #[test]
    fn rejects_unmigrated_headers_after_attributes() {
        for header in ["$status@gst() {", "$status() {", "status@gst() {"] {
            let err = scan(
                "legacy.zsh",
                &format!("#[desc]: Legacy\n{header}\n    echo hi\n}}\n"),
            )
            .unwrap_err();

            assert!(
                matches!(err, ParseSourceError::Unexpected(2, _)),
                "{header}: {err:?}"
            );
        }
    }
}
