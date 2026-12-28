//! Emitting the shell artifacts: `bin/` symlinks and rewritten sources with postprocessor
//! addenda.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use cba::bath::collapse_tilde;
use cba::bog::BogOkExt;
use cba::bs::{clear_dir, set_executable, symlink};
use cba::{dbog, ibog};

use super::{rewrite_bin, rewrite_source};
use crate::cli::config::Config;
use crate::compile::actions::{StoredPath, Variant};
use crate::compile::opts::ActionOpt;
use crate::compile::views::{View, Views};
use crate::errors::GenerateError;
use crate::rewrite::post::resolve_action_postprocessors;
use crate::shell::Dialect;

impl Views {
    /// Clear the link and libexec directories, then emit every view's binaries and
    /// rewritten sources for `dialect`. With `dry`, report the operations instead.
    pub fn generate(
        &self,
        dialect: Option<Dialect>,
        cfg: &Config,
        dry: bool,
    ) -> Result<(), GenerateError> {
        let dir = cfg.link_dir();
        if dry {
            let stdout = std::io::stdout();
            let mut writer = stdout.lock();
            writeln!(writer, "> {}", collapse_tilde(&dir))?;
            for view in self.iter() {
                view.write_bins(self, &dir, &mut writer, cfg, dry)?;
                if let Some(dialect) = dialect {
                    view.write_source(dialect, self, &mut writer, cfg, dry)?;
                }
                writeln!(writer)?;
            }
            return Ok(());
        }

        if clear_dir(&dir, |_| true).is_err() {
            return Err(GenerateError::ClearDirFailed(dir.clone()));
        }
        let libexec = cfg.libexec_dir();
        std::fs::create_dir_all(&libexec)?;
        if clear_dir(&libexec, |_| true).is_err() {
            return Err(GenerateError::ClearDirFailed(libexec));
        }

        if let Some(dialect) = dialect {
            let source = cfg.generated_source(dialect);
            let mut writer = File::create(&source)?;
            dbog!("Writing sources to {source:?}");

            for view in self.iter() {
                view.write_bins(self, &dir, &mut writer, cfg, dry)?;
                view.write_source(dialect, self, &mut writer, cfg, dry)?;
                writeln!(writer)?;
            }
        } else {
            let mut sink = std::io::sink();
            for view in self.iter() {
                view.write_bins(self, &dir, &mut sink, cfg, dry)?;
            }
        }

        Ok(())
    }
}

impl View {
    /// Symlink (or template-rewrite) this view's `StoredPath::Bin` actions into `dir`.
    fn write_bins<W: Write>(
        &self,
        views: &Views,
        dir: &Path,
        writer: &mut W,
        cfg: &Config,
        dry: bool,
    ) -> Result<(), GenerateError> {
        for ac in self.actions.iter() {
            // `Variant::Cmd` and `Variant::Skip` actions are only reachable through the launcher
            if matches!(ac.variant, Variant::Cmd(_) | Variant::Skip) {
                continue;
            }

            let StoredPath::Bin(path) = &ac.path else {
                continue;
            };

            let dest = if self.is_remote() {
                cfg.libexec_dir().join(self.resolve_action(&ac.id))
            } else {
                dir.join(self.resolve_action(&ac.id))
            };

            if ac.opts.contains(&ActionOpt::RW) {
                if dry {
                    writeln!(
                        writer,
                        "{} > {}",
                        cfg.rewrite_path(path),
                        cfg.rewrite_path(&dest)
                    )?;
                } else {
                    let mut f = File::create(&dest)?;
                    ibog!("{} > {}", cfg.rewrite_path(path), cfg.rewrite_path(&dest));

                    rewrite_bin(path, &mut f, views, self, cfg)?;

                    set_executable(&dest)._ebog_("generate");
                }
            } else if dry {
                writeln!(
                    writer,
                    "{} -> {}",
                    collapse_tilde(path),
                    cfg.rewrite_path(&dest)
                )?;
            } else {
                ibog!("{} -> {}", cfg.rewrite_path(path), cfg.rewrite_path(&dest));
                symlink(path, &dest, false)._ebog_("generate");
            }
        }

        Ok(())
    }

    /// Append this view's rewritten source files and postprocessor addenda for `dialect`.
    fn write_source<W: Write>(
        &self,
        dialect: Dialect,
        views: &Views,
        writer: &mut W,
        cfg: &Config,
        dry: bool,
    ) -> Result<(), GenerateError> {
        for source in &self.sources {
            if dry {
                writeln!(writer, "{} >>", cfg.rewrite_path(source))?;
            } else {
                ibog!("{} >>", cfg.rewrite_path(source));
                rewrite_source(source.as_path(), writer, views, self, cfg)?;
            }
        }

        for ac in self.actions.iter() {
            for resolution in resolve_action_postprocessors(self, ac, dialect, &cfg.postprocessors)
            {
                for line in resolution.lines {
                    writeln!(writer, "{line}")?;
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::collect_views;
    use crate::shell::Dialect;

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn per_dialect_scan_and_apply_coexist() {
        let tmp = tempfile::tempdir().unwrap();
        let view = tmp.path().join("local/v");
        write(&view.join("commandshell.toml"), "");
        write(&view.join("a.zshrc"), "zfn() {\n    :\n}\n");
        write(&view.join("b.bashrc"), "bfn() {\n    :\n}\n");
        write(&view.join("c.src"), "shared() {\n    :\n}\n");

        let cfg = Config {
            local_dir: tmp.path().join("local"),
            remote_dir: tmp.path().join("remote"),
            data_dir: tmp.path().join("data"),
            cache_dir: tmp.path().join("cache"),
            state_dir: tmp.path().join("state"),
            ..Default::default()
        };
        std::fs::create_dir_all(&cfg.data_dir).unwrap();
        std::fs::create_dir_all(&cfg.cache_dir).unwrap();

        for dialect in [Dialect::Zsh, Dialect::Bash, Dialect::Fish] {
            let (views, report) =
                collect_views(&cfg.local_dir, Some(dialect), &cfg.postprocessors, false);
            assert!(report.is_empty(), "{report}");

            let cache = cfg.views_cache_path(dialect);
            write(&cache, &toml::to_string(&views).unwrap());

            let cached: Views = toml::from_str(&std::fs::read_to_string(&cache).unwrap()).unwrap();
            cached.generate(Some(dialect), &cfg, false).unwrap();
        }

        let source = |dialect| std::fs::read_to_string(cfg.generated_source(dialect)).unwrap();
        let zsh = source(Dialect::Zsh);
        let bash = source(Dialect::Bash);
        let fish = source(Dialect::Fish);

        assert!(zsh.contains("v-zfn") && zsh.contains("v-shared"), "{zsh}");
        assert!(!zsh.contains("bfn"), "{zsh}");
        assert!(
            bash.contains("v-bfn") && bash.contains("v-shared"),
            "{bash}"
        );
        assert!(!bash.contains("zfn"), "{bash}");
        // shared `.src` content never reaches fish
        assert!(!fish.contains("shared"), "{fish}");

        for dialect in [Dialect::Zsh, Dialect::Bash, Dialect::Fish] {
            assert!(cfg.views_cache_path(dialect).is_file());
            assert!(cfg.generated_source(dialect).is_file());
        }
    }
}
