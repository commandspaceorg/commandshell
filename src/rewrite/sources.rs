use std::io::Write;
use std::path::Path;

use cba::bog::BogOkExt;
use cba::{dbog, ebog};

use crate::cli::config::Config;
use crate::compile::actions::StoredPath;
use crate::compile::{ActionKey, Id, actions::Variant, views::*};
use crate::errors::is_allowed::{INTERNAL_VIEW_SEP, VIEW_SEP};
use crate::errors::{RewriteError, SubstitutionError, is_allowed};
use crate::scan::parse::{FunDecl, closes_block, scan_fun_from_line_def};

impl View {
    pub fn try_resolve_action(
        &self,
        ak: ActionKey,
        cfg: &Config,
    ) -> Result<String, SubstitutionError> {
        match self.actions.get(&ak) {
            None => Err(SubstitutionError::ActionNotFound(ak.1, self.to_string())),
            Some(ac) => {
                match ac.variant {
                    Variant::None => {
                        let name = self.resolve_action(&ak);

                        if cfg.apply.resolve_bin_paths
                            && let StoredPath::Bin(_) = &ac.path
                        {
                            let base = if self.is_remote() {
                                cfg.libexec_dir()
                            } else {
                                cfg.link_dir()
                            };
                            let p = base.join(name);
                            Ok(p.to_string_lossy().to_string())
                        } else {
                            Ok(name)
                        }
                    }
                    // cmd type actions aren't stored
                    Variant::Cmd(_) => Err(SubstitutionError::IsCmd(ak.1)),
                    // not alias or variant
                    _ => Err(SubstitutionError::ActionNotFound(ak.1, self.to_string())),
                }
            }
        }
    }

    /// resolves action to its shell name from its fn declaration
    pub fn try_resolve_action_fun(
        &self,
        name: &str,
        in_lib: bool,
    ) -> Result<Option<String>, SubstitutionError> {
        let ak = if let Some(name) = name.strip_prefix('_') {
            ActionKey::new_lib(name.to_string())
        } else if in_lib {
            ActionKey::new_lib(name.to_string())
        } else {
            ActionKey::new(name.to_string())
        };

        let ret = match self.actions.get(&ak) {
            None => {
                return Err(SubstitutionError::ActionNotFound(
                    ak.1.clone(),
                    self.to_string(),
                ));
            }
            Some(ac) => match ac.variant {
                Variant::Cmd(_) | Variant::Skip => None,
                Variant::None => Some(self.resolve_action(&ak)),
                _ => {
                    return Err(SubstitutionError::ActionNotFound(
                        ak.1.clone(),
                        self.to_string(),
                    ));
                }
            },
        };

        Ok(ret)
    }
}

impl Views {
    // ------------------ RETRIEVAL -----------------------------------------------
    // Note that the underscore marking a lib action:
    // - goes on the view part when a view is specified ($${_view/action})
    // - goes on the action when no view is specified ($${_action})

    pub fn get_by_name(&self, name: &str) -> Result<&View, SubstitutionError> {
        let name = name.replace(VIEW_SEP, INTERNAL_VIEW_SEP);
        let m_id = Id::new(name);

        self.get(&m_id)
            .ok_or_else(|| SubstitutionError::ViewNotFound(m_id.to_string()))
    }
}

fn in_lib(source: &Path) -> bool {
    let starts_with_underscore = |name: Option<&std::ffi::OsStr>| {
        name.and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with('_'))
    };

    starts_with_underscore(source.file_name())
        || starts_with_underscore(source.parent().and_then(|p| p.file_name()))
}

/// Index of the first `#` which neither lies inside quotes nor is backslash escaped.
fn comment_start(line: &str) -> Option<usize> {
    let mut escaped = false;
    let mut in_single = false;
    let mut in_double = false;

    for (i, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }

        match c {
            // backslash escapes the next char everywhere except inside single quotes
            '\\' if !in_single => escaped = true,
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => return Some(i),
            _ => {}
        }
    }

    None
}

/// Which grammar a rewritten file follows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grammar {
    /// Source files (`.zshrc`, `.src`): rename action functions, elide `#[cmd]`/`Skip` blocks.
    Source,
    /// Executable scripts (`RW` bins): `$${...}` substitution and comment handling only.
    Bin,
}

// todo: add keybinds, hide cmds, add widgets
/// Write source file with action function headers resolved and `#[cmd]`/`Skip` blocks elided.
/// Returns:
/// - Ok: non-fatal error count
pub fn rewrite_source<W: Write>(
    source: &Path,
    writer: &mut W,
    views: &Views,
    m: &View,
    cfg: &Config,
) -> Result<usize, RewriteError> {
    rewrite_file(source, writer, views, m, cfg, Grammar::Source)
}

/// Write an executable script with `$${...}` templates resolved.
/// Local functions (`usage() {`) stay script-internal.
/// Returns:
/// - Ok: non-fatal error count
pub fn rewrite_bin<W: Write>(
    source: &Path,
    writer: &mut W,
    views: &Views,
    m: &View,
    cfg: &Config,
) -> Result<usize, RewriteError> {
    rewrite_file(source, writer, views, m, cfg, Grammar::Bin)
}

struct TemplateCtx<'a> {
    source: &'a Path,
    views: &'a Views,
    m: &'a View,
    cfg: &'a Config,
}

impl TemplateCtx<'_> {
    fn sub_err(&self, ln: usize, e: SubstitutionError) {
        ebog!(
            "rewrite";
            "substitution error at line {ln} in file {:?}: {e}",
            self.source
        );
    }

    /// Expands the `$${...}` templates of `line` into `out`, returning the error count.
    fn substitute(&self, ln: usize, line: &str, out: &mut String) -> usize {
        let mut err_count = 0;
        let mut state = String::new(); // outside, replace func, replace var
        let mut chars = line.chars().peekable();

        while let Some(c) = chars.next() {
            match state.len() {
                // match of $${_self-lib}, $${otherview/action}, $${/selfaction} $${?help/var}
                // having {} being non-var means compatibility with chars in action names, plus editor highlight of vars is wonky anyway
                0 => {
                    if c == '\\' {
                        // `\$${` escapes the template opening; `\\$${` is a
                        // literal backslash followed by an evaluated template
                        let ahead: String = chars.clone().take(4).collect();
                        if ahead.starts_with("$${") {
                            chars.next();
                            chars.next();
                            chars.next();
                            out.push_str("$${");
                        } else if ahead.starts_with("\\$${") {
                            for _ in 0..4 {
                                chars.next();
                            }
                            out.push('\\');
                            state.push_str("$${");
                        } else {
                            out.push('\\');
                        }
                    } else if c == '$' {
                        state.push('$');
                    } else {
                        out.push(c);
                    }
                }
                1 => {
                    if c == '$' {
                        state.push('$');
                    } else {
                        out.push_str(&state);
                        out.push(c);
                        state.clear();
                    }
                }
                2 => {
                    if c == '{' {
                        state.push('{');
                    } else if c == '$' {
                        out.push('$');
                    } else {
                        out.push_str(&state);
                        out.push(c);
                        state.clear();
                    }
                }
                _ => {
                    if c == '}' {
                        if !self.resolve_into(ln, &state, out) {
                            err_count += 1;
                            state.push('}');
                            out.push_str(&state);
                        }
                        state.clear();
                    } else if is_allowed::template_char(c) {
                        state.push(c);
                    } else {
                        self.sub_err(ln, SubstitutionError::InvalidChar(c));
                    }
                }
            }
        }

        if state.len() > 2 {
            err_count += 1;
            ebog!(
                "rewrite";
                "unclosed replacement starting at line {ln} in file {:?}",
                self.source
            );
        }
        out.push_str(&state);
        err_count
    }

    /// Resolves the template key accumulated in `state` (a full `$${...}`) into `out`.
    /// Returns false when the key could not be resolved.
    fn resolve_into(&self, ln: usize, state: &str, out: &mut String) -> bool {
        let key = &state[3..];

        // / -> signals invoke action
        // examples: $${_view/action}, $${/action}
        let resolved = if let Some((view, action)) = key.rsplit_once('/') {
            if view.is_empty() {
                // action belongs to current view
                self.m
                    .try_resolve_action(ActionKey::new(action.to_string()), self.cfg)
            } else {
                let (m_name, ak) = if let Some(m_name) = view.strip_prefix('_') {
                    (m_name, ActionKey::new_lib(action.to_string()))
                } else {
                    (view, ActionKey::new(action.to_string()))
                };

                self.views
                    .get_by_name(m_name)
                    .and_then(|m| m.try_resolve_action(ak, self.cfg))
            }
        } else if let Some(action) = key.strip_prefix('_') {
            // _ -> signals lib-action of the current view
            // example: $${_action}
            self.m
                .try_resolve_action(ActionKey::new_lib(action.to_string()), self.cfg)
        } else {
            // no match
            // lowpri: maybe default keys here
            ebog!(
                "rewrite";
                "unknown replacement key '{0}' at line {1} in file {2:?}",
                state,
                ln,
                self.source
            );
            return false;
        };

        match resolved {
            Ok(repl) => {
                dbog!("rewrite"; "Resolved ({}): {} -> {repl}", ln, key);
                out.push_str(&repl);
                true
            }
            Err(e) => {
                self.sub_err(ln, e);
                false
            }
        }
    }
}

fn rewrite_file<W: Write>(
    source: &Path,
    writer: &mut W,
    views: &Views,
    m: &View,
    cfg: &Config,
    grammar: Grammar,
) -> Result<usize, RewriteError> {
    let file = std::fs::File::open(source).map_err(|e| RewriteError::Io {
        path: source.to_path_buf(),
        source: e,
    })?;
    let mut err_count = 0;
    let reader: std::io::BufReader<std::fs::File> = std::io::BufReader::new(file);
    let ctx = TemplateCtx {
        source,
        views,
        m,
        cfg,
    };
    // indentation column of the block currently being elided or passed through
    let mut elide_indent = None;
    let mut body_indent = None;
    // note: this feels a bit fragile but is correct for now
    let in_lib = in_lib(source);

    for (ln, line) in std::io::BufRead::lines(reader)
        .enumerate()
        .map(|(i, l)| (i + 1, l))
    {
        let mut line = line.map_err(|e| RewriteError::Io {
            path: source.to_path_buf(),
            source: e,
        })?;

        if let Some(indent) = elide_indent {
            if closes_block(&line, indent) {
                elide_indent = None;
                dbog!("rewrite"; "Closed cmd block on line {ln}.");
            }
            continue;
        }

        let in_body = body_indent.is_some();
        if body_indent.is_some_and(|indent| closes_block(&line, indent)) {
            body_indent = None;
        }

        // todo: lowpri: improve this naive skip subs after comment logic
        let part = if cfg.compile.skip_after_hash {
            comment_start(&line)
                .map(|idx| line.split_off(idx))
                .unwrap_or_default()
        } else if line.trim_start().starts_with('#') {
            std::mem::take(&mut line)
        } else {
            String::new()
        };

        let mut out = String::new();

        let decl = if grammar == Grammar::Source && !in_body {
            scan_fun_from_line_def(&line)
        } else {
            None
        };

        if let Some(FunDecl {
            name,
            start,
            end,
            single_line,
            ..
        }) = decl
        {
            match m.try_resolve_action_fun(&name, in_lib) {
                Ok(Some(repl)) => {
                    out = format!("{}{}{}", &line[..start], repl, &line[end..]);
                    if !single_line {
                        body_indent = Some(start);
                    }
                    dbog!("rewrite"; "Resolved ({}): {} -> {}", ln, &line[start..end], repl);
                }
                Ok(None) => {
                    if !single_line {
                        elide_indent = Some(start);
                    }
                    dbog!("rewrite"; "Opened cmd block on line {ln}: {}", &line[start..end]);
                }
                Err(e) => {
                    ctx.sub_err(ln, e);
                    err_count += 1;
                    out = line;
                }
            }
        } else {
            err_count += ctx.substitute(ln, &line, &mut out);
        }

        writeln!(writer, "{}{}", out, part).map_err(|e| RewriteError::WriteError {
            path: source.to_path_buf(),
            line: ln,
            source: e,
        })?
    }

    writeln!(writer)
        .map_err(|_| {
            format!(
                "Failed to write trailing newline in {}.",
                source.to_string_lossy()
            )
        })
        ._ebog_("rewrite"); // newline for safety

    Ok(err_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::actions::Action;
    use crate::compile::opts::{ActionOpts, RunOpts};
    use crate::preview::HelpSource;
    use std::path::PathBuf;

    fn view() -> View {
        View::new(Id::new("view".into()), "m".into(), String::new())
    }

    fn action(m: &mut View, name: &str, opts: ActionOpts) {
        m.actions
            .add(Action {
                id: ActionKey::new(name.into()),
                path: StoredPath::Bin(PathBuf::from("/bin/true")),
                source_span: None,
                variant: Variant::None,
                desc: String::new(),
                tags: Vec::new(),
                tags_explicit: false,
                remote_ref: String::new(),
                env_conditions: Default::default(),
                opts,
                run: RunOpts::new(),
                help: HelpSource::None,
                visible: false,
            })
            .expect("failed to add action");
    }

    fn cfg(skip_after_hash: bool) -> Config {
        Config {
            compile: crate::cli::config::CompileConfig {
                skip_after_hash,
                ..Default::default()
            },
            apply: crate::cli::config::ApplyConfig {
                resolve_bin_paths: false,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn cmd_action(m: &mut View, name: &str) {
        m.actions
            .add(Action {
                id: ActionKey::new(name.into()),
                path: StoredPath::Source(PathBuf::from("/tmp/grammar.zsh")),
                source_span: None,
                variant: Variant::Cmd(String::new()),
                desc: String::new(),
                tags: Vec::new(),
                tags_explicit: false,
                remote_ref: String::new(),
                env_conditions: Default::default(),
                opts: ActionOpts::new(),
                run: RunOpts::new(),
                help: HelpSource::None,
                visible: false,
            })
            .expect("failed to add action");
    }

    fn skip_action(m: &mut View, name: &str) {
        m.actions
            .add(Action {
                id: ActionKey::new(name.into()),
                path: StoredPath::Source(PathBuf::from("/tmp/grammar.zsh")),
                source_span: None,
                variant: Variant::Skip,
                desc: String::new(),
                tags: Vec::new(),
                tags_explicit: false,
                remote_ref: String::new(),
                env_conditions: Default::default(),
                opts: ActionOpts::new(),
                run: RunOpts::new(),
                help: HelpSource::None,
                visible: false,
            })
            .expect("failed to add action");
    }

    /// Rewrites `contents` as `file_name`, returning the result.
    fn rewrite_with(
        file_name: &str,
        contents: &str,
        m: &View,
        cfg: &Config,
        grammar: Grammar,
    ) -> String {
        let dir = std::env::temp_dir().join("commandshell_rewrite_tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(file_name);
        std::fs::write(&path, contents).unwrap();

        let mut out = Vec::new();
        rewrite_file(&path, &mut out, &Views::new(), m, cfg, grammar).unwrap();
        String::from_utf8(out).unwrap()
    }

    /// Rewrites `contents` as a source file named `file_name`, returning the result.
    fn rewrite_str(file_name: &str, contents: &str, m: &View, cfg: &Config) -> String {
        rewrite_with(file_name, contents, m, cfg, Grammar::Source)
    }

    #[test]
    fn source_grammar_renames_actions_and_keeps_nested_helpers() {
        let mut m = view();
        action(&mut m, "status", ActionOpts::new());
        action(&mut m, "foo", ActionOpts::new());
        action(&mut m, "cond", ActionOpts::new());
        cmd_action(&mut m, "inline");
        skip_action(&mut m, "skipped");

        let out = rewrite_str(
            "grammar.zsh",
            concat!(
                "#[desc]: Status\n",
                "status() {\n",
                "    helper() {\n",
                "        echo helper\n",
                "    }\n",
                "    $${/foo}\n",
                "}\n",
                "#[cmd]\n",
                "inline() {\n",
                "    echo inline\n",
                "}\n",
                "#[cond]: os:none\n",
                "skipped() {\n",
                "    echo skipped\n",
                "}\n",
                "if true; then\n",
                "    cond () {\n",
                "        echo cond\n",
                "    }\n",
                "fi\n",
            ),
            &m,
            &cfg(false),
        );

        assert_eq!(
            out,
            concat!(
                "#[desc]: Status\n",
                "m-status() {\n",
                "    helper() {\n",
                "        echo helper\n",
                "    }\n",
                "    m-foo\n",
                "}\n",
                "#[cmd]\n",
                // the elided block's header leaves an empty line behind
                "\n",
                "#[cond]: os:none\n",
                "\n",
                "if true; then\n",
                "    m-cond () {\n",
                "        echo cond\n",
                "    }\n",
                "fi\n",
                "\n",
            )
        );
    }

    #[test]
    fn one_line_bodies_do_not_swallow_following_lines() {
        let mut m = view();
        action(&mut m, "one", ActionOpts::new());
        action(&mut m, "two", ActionOpts::new());
        cmd_action(&mut m, "inline");

        let out = rewrite_str(
            "oneline-rewrite.zsh",
            concat!(
                "#[cmd]\n",
                "inline() { echo inline }\n",
                "one() { :; }\n",
                "two() { echo two }\n",
            ),
            &m,
            &cfg(false),
        );

        assert_eq!(
            out,
            concat!(
                "#[cmd]\n",
                // the elided one-line block leaves an empty line behind
                "\n",
                "m-one() { :; }\n",
                "m-two() { echo two }\n",
                "\n",
            )
        );
    }

    #[test]
    fn bin_grammar_only_expands_templates() {
        let mut m = view();
        action(&mut m, "act", ActionOpts::new());

        // `act` is a view action: only the source grammar renames function headers
        let out = rewrite_with(
            "script.zsh",
            concat!("act() {\n", "    echo $${/act} # $${/act}\n", "}\n",),
            &m,
            &cfg(true),
            Grammar::Bin,
        );

        assert_eq!(
            out,
            concat!("act() {\n", "    echo m-act # $${/act}\n", "}\n", "\n",)
        );
    }

    #[test]
    fn in_lib_checks_parent_dir_name_not_full_path() {
        assert!(in_lib(Path::new("/tmp/lib/_git/status.zsh")));
        assert!(in_lib(Path::new("/tmp/lib/_git")));
        assert!(!in_lib(Path::new("/tmp/lib/git/status.zsh")));
        assert!(!in_lib(Path::new("/tmp/_tmpdir/git/status.zsh")));
        assert!(!in_lib(Path::new("status.zsh")));
    }

    #[test]
    fn comment_start_ignores_quoted_hashes() {
        assert_eq!(comment_start("echo hi # done"), Some(8));
        assert_eq!(comment_start(r##"echo "#hi" # done"##), Some(11));
        assert_eq!(comment_start(r"echo '#hi' # done"), Some(11));
        assert_eq!(comment_start(r#"echo \#hi"#), None);
        assert_eq!(comment_start(r##"echo "\"#hi""##), None);
        // backslash does not escape inside single quotes
        assert_eq!(comment_start(r"echo '\' # done"), Some(9));
        assert_eq!(comment_start("echo hi"), None);
    }

    #[test]
    fn skip_after_hash_keeps_quoted_hashes() {
        let mut m = view();
        action(&mut m, "foo", ActionOpts::new());

        let out = rewrite_str(
            "hash.zsh",
            concat!(
                r##"echo "#kept" $${/foo} # $${/foo}"##,
                "\n",
                r"echo '#kept' \#kept",
                "\n",
            ),
            &m,
            &cfg(true),
        );

        assert_eq!(
            out,
            concat!(
                r##"echo "#kept" m-foo # $${/foo}"##,
                "\n",
                r"echo '#kept' \#kept",
                "\n",
                "\n",
            )
        );
    }

    #[test]
    fn backslash_before_template() {
        let mut m = view();
        action(&mut m, "act", ActionOpts::new());

        let out = rewrite_str(
            "backslash.zsh",
            concat!(
                r"echo \$${/act}",
                "\n",
                r"echo \a$${/act}",
                "\n",
                r"echo \\$${/act}",
                "\n",
                r"echo \x${unclosed",
                "\n",
            ),
            &m,
            &cfg(false),
        );

        assert_eq!(
            out,
            concat!(
                r"echo $${/act}",
                "\n",
                r"echo \am-act",
                "\n",
                r"echo \m-act",
                "\n",
                r"echo \x${unclosed",
                "\n",
                "\n",
            )
        );
    }
}
