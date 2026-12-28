pub mod parse;
mod parse_source;
mod utils;

use cba::ibog;
use cba::{bath::PathExt, bs::is_executable};

use crate::cli::config::PostprocessorMap;
use crate::compile::{actions::*, opts::*, views::*};
use crate::scan::utils::check_should_rewrite;
use crate::shell::{Dialect, source_target};
use std::path::Path;
use std::{fs, path::PathBuf};

use crate::{cli::config::VIEW_FILENAME, errors::ScanReport, macros::unwrap_or_report};
use parse::*;

/// Walks `root`, calling `callback` for every directory that defines a view.
///
/// The callback returns the view's name to extend the ancestor chain, or `None`
/// to skip the directory's subtree (e.g. when its name failed to parse).
fn find_dirs_with_ancestors<F>(root: &Path, mut callback: F)
where
    F: FnMut(&Path, &[String]) -> Option<String>,
{
    fn dfs<F>(dir: &Path, ancestors: Vec<String>, callback: &mut F, stage2: bool)
    where
        F: FnMut(&Path, &[String]) -> Option<String>,
    {
        // skip hidden dirs
        if dir.is_hidden() {
            return;
        }

        let mut new_ancestors = ancestors.clone();
        let has_view = dir.join(VIEW_FILENAME).is_file();

        if has_view {
            match callback(dir, &new_ancestors) {
                Some(name) => new_ancestors.push(name),
                None => return,
            }
        }

        let next_stage2 = stage2 || has_view;

        if let Ok(entries) = fs::read_dir(dir) {
            let mut dirs: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for sub in dirs {
                if next_stage2 && !sub.join(VIEW_FILENAME).is_file() {
                    continue;
                }
                dfs(&sub, new_ancestors.clone(), callback, next_stage2);
            }
        }
    }

    dfs(root, Vec::new(), &mut callback, false)
}

fn scan_dir(
    dir: &Path,
    dialect: Option<Dialect>,
    report: &mut ScanReport,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut execs = Vec::new();
    let mut sources = Vec::new();

    let entries = unwrap_or_report!(report, dir, "scan", fs::read_dir(dir););

    for entry in entries {
        let entry = unwrap_or_report!(report, dir, "scan", entry; continue);
        let path = entry.path();

        if path.is_file() {
            if is_executable(&path) {
                execs.push(path.clone());
            } else if dialect
                .is_some_and(|d| source_target(&path).is_some_and(|target| target.scannable_for(d)))
            {
                sources.push(path.clone());
            }
        }
    }

    execs.sort();
    sources.sort();
    (execs, sources)
}

/// Shared settings and diagnostics for scanning one view's bins and sources.
struct ViewScan<'a> {
    base_opts: &'a ActionOpts,
    base_run: &'a RunOpts,
    default_visible: bool,
    lib: bool,
    allow_overrides: bool,
    procs: &'a PostprocessorMap,
    report: &'a mut ScanReport,
}

impl ViewScan<'_> {
    fn add_sources(&mut self, sources: &[PathBuf], actions: &mut Actions) {
        for path in sources {
            let name = unwrap_or_report!(self.report, path, "scan", path.filename(); continue);

            let mut base_opts = self.base_opts.clone();
            let mut base_run = *self.base_run;
            let mut source_visibility = Visibility::Inherit;
            let (prefix, _) = Prefix::parse(name);
            unwrap_or_report!(self.report, path, "scan", prefix.apply_visibility(&mut source_visibility); continue);
            let lib = self.lib | prefix.apply_opts(&mut base_opts, &mut base_run);

            unwrap_or_report!(
                self.report,
                path,
                "source",
                add_source(
                    actions,
                    SourceCtx {
                        source: path,
                        base_opts,
                        base_run,
                        base_visibility: source_visibility,
                        default_visible: self.default_visible,
                        lib,
                        allow_overrides: self.allow_overrides,
                        procs: self.procs,
                    }
                )
            );
        }
    }

    // todo: somewhere add trace assertions?
    fn add_bins(&mut self, bins: &[PathBuf], actions: &mut Actions) {
        for path in bins {
            let binname = unwrap_or_report!(self.report, path, "scan", path.filename(); continue);

            let ActionBin {
                name,
                desc,
                mut opts,
                mut run,
                visibility,
                prefix,
            } = match binname.parse() {
                Ok(bin) => bin,
                Err(e) => {
                    self.report.push(
                        path.clone(),
                        "scan",
                        format!("Failed to parse filename: {e}"),
                    );
                    continue;
                }
            };
            ibog!("Bin"; "{name}");

            let lib_ = self.lib | prefix.apply_opts(&mut opts, &mut run);

            opts.merge_base(self.base_opts);
            run.merge_base(self.base_run);

            // todo: probably get rid of this, or allow only on local?
            if !opts.contains(&ActionOpt::RW) && check_should_rewrite(path) {
                opts.insert(ActionOpt::RW);
            };

            let mut action = Action::new(
                if lib_ {
                    ActionKey::new_lib(name.clone())
                } else {
                    ActionKey::new(name.clone())
                },
                StoredPath::Bin(path.clone()),
                desc,
                opts,
                run,
            );
            action.visible = visibility.resolve(self.default_visible);

            if let Err(e) = actions.add_with_override(action, self.allow_overrides) {
                self.report
                    .push(path.clone(), "scan", format!("Failed to add action: {e}"));
            }
        }
    }
}

// todo: add trace?
fn add_view(
    dir: &Path,
    parents: &[String],
    views: &mut Views,
    report: &mut ScanReport,
    dialect: Option<Dialect>,
    procs: &PostprocessorMap,
    allow_overrides: bool,
) -> Option<String> {
    let dirname = unwrap_or_report!(report, dir, "scan", dir.filename(););

    let ViewDir {
        name,
        short,
        mut base_opts,
        mut base_run,
        base_visibility,
        prefix,
    } = unwrap_or_report!(report, dir, "scan", dirname.parse::<ViewDir>(););

    if parents.is_empty() && crate::cli::config::is_reserved_view_name(&name) {
        report.push(dir, "scan", format!("View name '{name}' is reserved."));
        return Some(name);
    }

    let (bins, sources) = scan_dir(dir, dialect, report);

    let lib = prefix.apply_opts(&mut base_opts, &mut base_run);

    let mut curr = views.get_or_insert_with(parents, name.clone(), short, String::new());
    curr.paths.push(dir.into());

    let config = View::read_config(dir, report);
    let dir_visibility = config
        .as_ref()
        .and_then(|c| c.settings.visible)
        .map(Visibility::from_bool)
        .unwrap_or(base_visibility);

    let scanned_default = dir_visibility.resolve(false);
    let config_default = dir_visibility.resolve(true);

    let mut scan = ViewScan {
        base_opts: &base_opts,
        base_run: &base_run,
        default_visible: scanned_default,
        lib,
        allow_overrides,
        procs,
        report: &mut *report,
    };
    scan.add_bins(&bins, &mut curr.actions);
    scan.add_sources(&sources, &mut curr.actions);

    curr.sources.extend(sources);
    if let Some(config) = config {
        curr.apply_config(
            config,
            dir,
            lib,
            config_default,
            allow_overrides,
            report,
            procs,
        );
    }

    Some(name)
}

/// Scan `root` for views whose sources are generated for `dialect`.
pub fn collect_views(
    root: &Path,
    dialect: Option<Dialect>,
    procs: &PostprocessorMap,
    allow_overrides: bool,
) -> (Views, ScanReport) {
    let mut views = Views::new();
    let mut report = ScanReport::default();

    collect_views_into(
        root,
        &mut views,
        &mut report,
        dialect,
        procs,
        allow_overrides,
    );

    (views, report)
}

/// Scan `root` and append discovered views into `views` and diagnostics into `report`.
pub fn collect_views_into(
    root: &Path,
    views: &mut Views,
    report: &mut ScanReport,
    dialect: Option<Dialect>,
    procs: &PostprocessorMap,
    allow_overrides: bool,
) {
    find_dirs_with_ancestors(root, |dir, ancestors| {
        add_view(
            dir,
            ancestors,
            views,
            report,
            dialect,
            procs,
            allow_overrides,
        )
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn write_file(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn write_exec(path: &Path, contents: &str) {
        write_file(path, contents);
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn visibility_defaults_and_per_folder_overrides() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("local");
        let procs = crate::cli::config::Config::default().postprocessors;

        // Default folder (including `main`): config visible, scanned hidden, explicit opts win.
        let main_dir = root.join("main");
        write_file(
            &main_dir.join(VIEW_FILENAME),
            concat!(
                "[actions.cfg_default]\ncmd = \"echo cfg\"\n",
                "[actions.cfg_hidden]\ncmd = \"echo h\"\nopts = [\"h\"]\n",
            ),
        );
        write_exec(&main_dir.join("bin_default"), "#!/bin/sh\necho b\n");
        write_exec(&main_dir.join("+bin_vis"), "#!/bin/sh\necho bv\n");
        write_file(
            &main_dir.join("funcs.zshrc"),
            "fn_default() {\n  echo f\n}\n#[opts]: v\nfn_vis() {\n  echo fv\n}\n",
        );

        // Folder with `visible = false` overriding `+` folder prefix: both config and scanned default hidden.
        let hidden_dir = root.join("+hiddenview");
        write_file(
            &hidden_dir.join(VIEW_FILENAME),
            concat!(
                "visible = false\n",
                "[actions.cfg_default]\ncmd = \"echo cfg\"\n",
                "[actions.cfg_vis]\ncmd = \"echo v\"\nopts = [\"v\"]\n",
            ),
        );
        write_exec(&hidden_dir.join("bin_default"), "#!/bin/sh\necho b\n");
        write_exec(&hidden_dir.join("+bin_vis"), "#!/bin/sh\necho bv\n");

        // Multi-dir view: folder 1 sets `visible = true`, folder 2 uses default.
        let dir1 = root.join("g1/shared");
        write_file(
            &dir1.join(VIEW_FILENAME),
            "visible = true\n[actions.from_dir1]\ncmd = \"echo 1\"\n",
        );
        write_exec(&dir1.join("bin1"), "#!/bin/sh\necho 1\n");
        write_exec(&dir1.join("^bin1_hidden"), "#!/bin/sh\necho 1h\n");

        let dir2 = root.join("g2/shared");
        write_file(
            &dir2.join(VIEW_FILENAME),
            "[actions.from_dir2]\ncmd = \"echo 2\"\n",
        );
        write_exec(&dir2.join("bin2"), "#!/bin/sh\necho 2\n");

        let (views, report) = collect_views(&root, Some(Dialect::Zsh), &procs, false);
        assert!(report.is_empty(), "{report}");

        let vis = |view: &str, action: &str| {
            views
                .get(&crate::compile::Id::new(view.into()))
                .unwrap()
                .actions
                .get(&ActionKey::new(action.into()))
                .unwrap()
                .is_visible()
        };

        assert!(vis("main", "cfg_default"));
        assert!(!vis("main", "cfg_hidden"));
        assert!(!vis("main", "bin_default"));
        assert!(vis("main", "bin_vis"));
        assert!(!vis("main", "fn_default"));
        assert!(vis("main", "fn_vis"));

        assert!(!vis("hiddenview", "cfg_default"));
        assert!(vis("hiddenview", "cfg_vis"));
        assert!(!vis("hiddenview", "bin_default"));
        assert!(vis("hiddenview", "bin_vis"));

        assert!(vis("shared", "from_dir1"));
        assert!(vis("shared", "bin1"));
        assert!(!vis("shared", "bin1_hidden"));
        assert!(vis("shared", "from_dir2"));
        assert!(!vis("shared", "bin2"));
    }

    #[test]
    fn duplicate_actions_error_by_default_and_last_wins_with_allow_overrides() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("local");
        let procs = crate::cli::config::Config::default().postprocessors;

        let dir1 = root.join("a/demo");
        write_file(
            &dir1.join(VIEW_FILENAME),
            "[actions.dup]\ndesc = \"from config 1\"\ncmd = \"echo cfg1\"\n",
        );
        write_exec(&dir1.join("dup"), "#!/bin/sh\necho bin1\n");

        let dir2 = root.join("b/demo");
        write_file(
            &dir2.join(VIEW_FILENAME),
            "[actions.dup]\ndesc = \"from config 2\"\ncmd = \"echo cfg2\"\nopts = [\"h\"]\n",
        );

        let (_, report) = collect_views(&root, Some(Dialect::Zsh), &procs, false);
        assert!(!report.is_empty());

        let (views, report) = collect_views(&root, Some(Dialect::Zsh), &procs, true);
        assert!(report.is_empty(), "{report}");

        let dup = views
            .get(&crate::compile::Id::new("demo".into()))
            .unwrap()
            .actions
            .get(&ActionKey::new("dup".into()))
            .unwrap();
        assert_eq!(dup.desc, "from config 2");
        assert!(matches!(&dup.variant, Variant::Cmd(c) if c == "echo cfg2"));
        assert!(!dup.is_visible());
    }
}
