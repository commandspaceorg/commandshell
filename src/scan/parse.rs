use crate::compile::opts::*;
use crate::errors::is_allowed;
use crate::errors::{ParseActionBinError, ParseViewError};
use cba::{define_restricted_wrapper, ibog};
use std::str::FromStr;

pub use super::parse_source::{
    FunDecl, ParseSourceState, SourceCtx, add_source, closes_block, scan_fun_from_line_def,
};

#[derive(Debug)]
pub struct ViewDir {
    pub name: String,
    pub short: String,
    pub base_opts: ActionOpts,
    pub base_run: RunOpts,
    pub base_visibility: Visibility,
    pub prefix: Prefix,
}

#[derive(Debug)]
enum ParseFilenameState {
    Opts,
    Name,
    Alias,
}

// _my-lib-view@my-alias%my description%NI,AL
impl FromStr for ViewDir {
    type Err = ParseViewError;

    fn from_str(s: &str) -> Result<ViewDir, ParseViewError> {
        ibog!("View"; "{s}");
        let mut base_opts = ActionOpts::new();
        let mut base_run = RunOpts::new();
        let mut base_visibility = Visibility::default();

        let (prefix, s) = Prefix::parse(s);

        let mut chars = s.chars();

        let mut name = String::new();
        let mut alias = None;
        let mut state = ParseFilenameState::Name;
        let mut current = String::new();

        while let Some(c) = chars.next() {
            match state {
                ParseFilenameState::Name => match c {
                    '\\' | '\'' => {
                        if let Some(c) = chars.next() {
                            if !is_allowed::view_char(c) {
                                return Err(ParseViewError::InvalidName(current.clone(), c));
                            }
                            current.push(c);
                        } else {
                            current.push(c);
                        }
                    }
                    '@' => {
                        name = current;
                        current = String::new();
                        state = ParseFilenameState::Alias;
                    }
                    _ => {
                        if !is_allowed::view_char(c) {
                            return Err(ParseViewError::InvalidName(current.clone(), c));
                        }
                        current.push(c);
                    }
                },
                ParseFilenameState::Alias => match c {
                    '\\' | '\'' => {
                        if let Some(c) = chars.next() {
                            if !is_allowed::view_char(c) {
                                return Err(ParseViewError::InvalidAlias(current.clone(), c));
                            }
                            current.push(c);
                        } else {
                            current.push(c);
                        }
                    }
                    '@' => {
                        alias = Some(current);
                        current = chars.collect(); // take the rest of string for opts
                        state = ParseFilenameState::Opts;
                        break;
                    }
                    _ => {
                        if !is_allowed::view_char(c) {
                            return Err(ParseViewError::InvalidAlias(current.clone(), c));
                        }
                        current.push(c);
                    }
                },
                ParseFilenameState::Opts => {
                    unreachable!()
                }
            }
        }

        // Assign remaining current
        match state {
            ParseFilenameState::Name => name = current,
            ParseFilenameState::Alias => alias = Some(current),
            ParseFilenameState::Opts => {
                let (opts, run, visibility) = from_opts_merged(current.split(','))
                    .map_err(|e| ParseViewError::InvalidOpt(e, s.into()))?;
                base_opts = opts;
                base_run = run;
                base_visibility = visibility;
            }
        }

        prefix
            .apply_visibility(&mut base_visibility)
            .map_err(|e| ParseViewError::InvalidOpt(e, s.into()))?;

        let alias = alias.unwrap_or_default();
        if name.is_empty() {
            return Err(ParseViewError::EmptyName(s.into()));
        }
        if name.chars().nth(0) == Some('_') {
            return Err(ParseViewError::ViewLeadingUnderscore(s.to_string(), name));
        }

        let ret = ViewDir {
            name,
            short: alias,
            base_opts,
            base_run,
            base_visibility,
            prefix,
        };

        Ok(ret)
    }
}

#[derive(Debug)]
pub struct ActionBin {
    pub name: String,
    pub desc: String,
    pub opts: ActionOpts,
    pub run: RunOpts,
    pub visibility: Visibility,
    pub prefix: Prefix,
}

/// See [`crate::scan::add_bins`]
impl FromStr for ActionBin {
    type Err = ParseActionBinError;

    // name@desc@opts.ext
    // name@desc.ext
    // name@@opts.ext

    fn from_str(dirname: &str) -> Result<ActionBin, ParseActionBinError> {
        let (prefix, s) = Prefix::parse(dirname);

        let mut chars = s.chars();

        let mut name = String::new();
        let mut desc = None;
        let mut opts: ActionOpts = ActionOpts::new();
        let mut run = RunOpts::new();
        let mut visibility = Visibility::default();
        let mut state = ParseFilenameState::Name;
        let mut current = String::new();

        while let Some(c) = chars.next() {
            match state {
                ParseFilenameState::Name => match c {
                    '\\' | '\'' => {
                        if let Some(c) = chars.next() {
                            if !is_allowed::name_char(c) {
                                return Err(ParseActionBinError::InvalidName(current.clone(), c));
                            }
                            current.push(c);
                        } else {
                            current.push(c);
                        }
                    }
                    '@' => {
                        name = current;
                        current = String::new();
                        state = ParseFilenameState::Alias;
                    }
                    '.' => {
                        break;
                    }
                    _ => {
                        if !is_allowed::name_char(c) {
                            return Err(ParseActionBinError::InvalidName(current.clone(), c));
                        }
                        current.push(c);
                    }
                },
                ParseFilenameState::Alias => match c {
                    '\\' | '\'' => {
                        if let Some(c) = chars.next() {
                            if !is_allowed::desc_char(c) {
                                return Err(ParseActionBinError::InvalidName(current.clone(), c));
                            }
                            current.push(c);
                        } else {
                            current.push(c);
                        }
                    }
                    '@' => {
                        desc = Some(current);
                        current = chars.collect(); // take the rest of string for opts
                        state = ParseFilenameState::Opts;
                        break;
                    }
                    _ => current.push(c),
                },
                ParseFilenameState::Opts => {
                    unreachable!()
                }
            }
        }

        // Assign remaining current
        match state {
            ParseFilenameState::Name => name = current,
            ParseFilenameState::Alias => desc = Some(current),
            ParseFilenameState::Opts => {
                let current = current
                    .split_once('.')
                    .map(|(first, _)| first)
                    .unwrap_or(&current);

                let (_opts, _run, _visibility) = from_opts_merged(current.split(','))
                    .map_err(|e| ParseActionBinError::InvalidOpt(e, dirname.to_string()))?;
                opts = _opts;
                run = _run;
                visibility = _visibility;
            }
        }

        prefix
            .apply_visibility(&mut visibility)
            .map_err(|e| ParseActionBinError::InvalidOpt(e, dirname.to_string()))?;

        let desc = desc.unwrap_or_default();

        let ret = ActionBin {
            name,
            desc,
            opts,
            run,
            visibility,
            prefix,
        };

        Ok(ret)
    }
}

// --- Prefix

define_restricted_wrapper!(Prefix: u8 = 0);
impl Prefix {
    const LIB: u8 = 1 << 0;
    const RW: u8 = 1 << 1;
    const NN: u8 = 1 << 2;
    const PROMPT: u8 = 1 << 3;
    const H: u8 = 1 << 4;
    const V: u8 = 1 << 5;

    pub fn apply_visibility(&self, visibility: &mut Visibility) -> Result<(), String> {
        if self.0 & Self::V != 0 {
            let _ = visibility
                .apply_flag("visible")
                .map_err(|flag| format!("conflicting visibility option: {flag}"))?;
        }
        if self.0 & Self::H != 0 {
            let _ = visibility
                .apply_flag("hidden")
                .map_err(|flag| format!("conflicting visibility option: {flag}"))?;
        }
        Ok(())
    }

    /// Apply the non-visibility prefix options and return whether the lib flag is set.
    pub fn apply_opts(&self, opts: &mut ActionOpts, run: &mut RunOpts) -> bool {
        if self.0 & Self::RW != 0 {
            opts.insert(ActionOpt::RW);
        }
        if self.0 & Self::NN != 0 {
            opts.insert(ActionOpt::NN);
        }
        if self.0 & Self::PROMPT != 0 {
            run.prompt = true;
        }
        self.is_lib_prefix()
    }

    pub fn is_lib_prefix(&self) -> bool {
        self.0 & Self::LIB != 0
    }

    /// Parse the longest initial segment of prefix characters from `s`.
    pub fn parse(mut s: &str) -> (Self, &str) {
        let mut flags = 0u8;
        while let Some(c) = s.chars().next() {
            let bit = match c {
                '_' => Self::LIB,
                '!' => Self::RW,
                '=' => Self::NN,
                '>' => Self::PROMPT,
                '+' => Self::V,
                '^' | '-' => Self::H,
                '\\' | '\'' => {
                    s = &s[c.len_utf8()..];
                    break;
                }
                _ => break,
            };
            flags |= bit;
            s = &s[c.len_utf8()..];
        }
        (Self(flags), s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_view_dir_parsing() {
        let s = "myview@myalias@h";
        let view_dir = ViewDir::from_str(s).unwrap();
        assert_eq!(view_dir.name, "myview");
        assert_eq!(view_dir.base_visibility, Visibility::Hidden);
        assert!(view_dir.short == "myalias");
    }

    #[test]
    fn test_action_bin_parsing() {
        let s = "^mybin@my desc@h.sh";
        let bin = ActionBin::from_str(s).unwrap();
        assert_eq!(bin.name, "mybin");
        assert_eq!(bin.desc, "my desc");
        assert_eq!(bin.visibility, Visibility::Hidden);
        let plus = ActionBin::from_str("+mybin").unwrap();
        assert_eq!(plus.name, "mybin");
        assert_eq!(plus.visibility, Visibility::Visible);
        assert!(ActionBin::from_str("^+mybin").is_err());
        assert!(ActionBin::from_str("+^mybin").is_err());
        assert!(ActionBin::from_str("+mybin@d@v.sh").is_ok());
        assert!(ActionBin::from_str("+mybin@d@h.sh").is_err());
    }
}
