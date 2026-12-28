//! CLI command handlers

use std::io::IsTerminal;

use anyhow::{Ok, Result, bail};
use cba::{
    bait::BoolExt,
    bath::collapse_tilde,
    bo::{dump_type, write_str},
    bog::BogOkExt,
    bs::create_dir,
    ibog, prints, wbog,
};
use log::warn;

use crate::{
    cli::config::cfg,
    compile::{
        Id,
        views::{TomlViews, Views},
    },
    errors::ScanReport,
    remote::{
        findings::{
            DependencyReport, SubActionCheck, evaluate_action_conditions, evaluate_pack_members,
        },
        install::{commit_prepared_action, prepare_from_catalog, prepare_registry_action},
        install_plan::DownloadCheckReport,
        is_host_compatible_id,
        manifest::{ActionManifest, OFFICIAL_REPO, RemoteManifest},
        network_utils::{fetch_registry_index, load_cached_index},
        prompts::run_interactive_install,
        publish::{baseline_version_from_path, check_publish_version, open_publish_pr},
    },
    rewrite::warn_unresolved_postprocessors,
    run::{mm_config::get_mm_cfg, start},
    scan::{collect_views, collect_views_into},
    shell::{resolved_dialect, resolved_kind},
    system::HOST_INFO,
    tags,
    view::RunViews,
};

use super::clap::*;

mod list;
mod remove;

pub fn handle_subcommand(cli: Cli) -> anyhow::Result<()> {
    match cli.subcommand {
        SubCmd::List(args) => handle_list(cli.cli_opts, args),
        SubCmd::Build(args) => handle_build(args),
        SubCmd::Run(args) => handle_run(cli.cli_opts, args),
        SubCmd::Init => handle_shell(cli.cli_opts),
        SubCmd::Download(args) => handle_download(cli.cli_opts, args),
        SubCmd::Registry(args) => handle_registry(cli.cli_opts, args),
        SubCmd::Remove(args) => handle_remove(cli.cli_opts, args),
        SubCmd::Update(args) => handle_update(cli.cli_opts, args),
        SubCmd::Publish(args) => handle_publish(cli.cli_opts, args),
        SubCmd::Doctor(args) => handle_doctor(cli.cli_opts, args),
        SubCmd::Config(args) => handle_config(args),
    }
}

/// Validate one action (`action.toml` or action folder) and optionally open a PR with `--pr`.
pub fn handle_publish(_cli: CliOpts, args: PublishArgs) -> Result<()> {
    let target = std::path::absolute(&args.path)?;
    let (action_dir, manifest_path) = if target.is_file() {
        let dir = target
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .to_path_buf();
        (dir, target)
    } else if target.is_dir() {
        let toml_path = target.join("action.toml");
        if !toml_path.is_file() {
            bail!(
                "no action.toml found in {} (publish validates one action at a time)",
                collapse_tilde(&target)
            );
        }
        (target, toml_path)
    } else {
        bail!("path '{}' does not exist", collapse_tilde(&target));
    };

    let folder_id = action_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let manifest = ActionManifest::load(&manifest_path)?;
    if let Some(ref mid) = manifest.id
        && !folder_id.is_empty()
        && mid != folder_id
    {
        bail!("manifest id '{mid}' does not match folder name '{folder_id}'");
    }
    let id = manifest.id.as_deref().unwrap_or(folder_id).to_string();
    manifest.validate(&id)?;

    // Validate candidate semver syntax before running baseline or network checks.
    check_publish_version(&id, None, manifest.version.as_deref())?;

    for baseline in &args.against {
        let existing_version = baseline_version_from_path(&id, baseline)?;
        check_publish_version(
            &id,
            existing_version.as_deref(),
            manifest.version.as_deref(),
        )?;
    }

    if args.refresh {
        let index = fetch_registry_index(
            &cfg().registry_url,
            &cfg().registry_cache_path(),
            &cfg().registry_etag_path(),
            true,
        )?;
        let existing_version = index.find_action(&id).and_then(|a| a.version.as_deref());
        check_publish_version(&id, existing_version, manifest.version.as_deref())?;
    } else if !args.pr {
        let cache_path = cfg().registry_cache_path();
        if cache_path.is_file() {
            match load_cached_index(&cache_path) {
                std::result::Result::Ok(index) => {
                    let existing_version =
                        index.find_action(&id).and_then(|a| a.version.as_deref());
                    check_publish_version(&id, existing_version, manifest.version.as_deref())?;
                }
                Err(err) => {
                    warn!("skipping published-version check: {err:#}");
                }
            }
        }
    }

    for entry_rel in manifest.script_entries() {
        let entry_path = action_dir.join(entry_rel);
        if !entry_path.is_file() {
            bail!(
                "{}: referenced entrypoint '{}' not found in {}",
                collapse_tilde(&manifest_path),
                entry_rel,
                collapse_tilde(&action_dir)
            );
        }
    }
    for help_rel in manifest.help_files() {
        let help_path = action_dir.join(help_rel);
        if !help_path.is_file() {
            bail!(
                "{}: referenced help file '{}' not found in {}",
                collapse_tilde(&manifest_path),
                help_rel.display(),
                collapse_tilde(&action_dir)
            );
        }
    }

    let deps = evaluate_action_conditions(&manifest.conditions);
    cliclack::log::info(format!(
        "action '{id}'{} — ok",
        manifest
            .version
            .as_deref()
            .map(|v| format!(" v{v}"))
            .unwrap_or_default()
    ))?;
    log_dependency_findings(&id, &deps)?;
    for member in evaluate_pack_members(&id, &manifest) {
        log_dependency_findings(&member.id, &member.dependencies)?;
    }

    if !args.pr {
        cliclack::log::success(format!("Validated action '{id}' — ready to publish."))?;
        return Ok(());
    }

    let pr_url = open_publish_pr(&action_dir, &id, &manifest)?;
    cliclack::log::success(format!("Opened PR for '{id}': {pr_url}"))?;
    Ok(())
}

/// Handle the build command (scan the view tree, then apply the compiled configuration)
pub fn handle_build(args: BuildArgs) -> Result<()> {
    if args.no_scan && args.no_apply {
        bail!("--no-scan and --no-apply cannot be combined");
    }

    let kind = resolved_kind()?;
    let dialect = kind.dialect();
    if !args.no_scan {
        let remote_manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;

        let (mut views, mut report) = if cfg().local_dir.is_dir() {
            collect_views(
                &cfg().local_dir,
                dialect,
                &cfg().postprocessors,
                args.allow_overrides,
            )
        } else {
            (Views::new(), ScanReport::default())
        };
        for view_path in &args.views {
            let abs = std::path::absolute(view_path)?;
            if !abs.is_dir() {
                bail!(
                    "view path '{}' is not a directory",
                    collapse_tilde(view_path)
                );
            }
            collect_views_into(
                &abs,
                &mut views,
                &mut report,
                dialect,
                &cfg().postprocessors,
                args.allow_overrides,
            );
        }

        views.insert_remote_manifest(&cfg().remote_dir, &remote_manifest, &mut report);
        views.resolve_remote_refs(&cfg().remote_dir, &remote_manifest, &mut report);
        warn_unresolved_postprocessors(&views, dialect, &cfg().postprocessors);

        if !report.is_empty() {
            bail!("{report}");
        }

        if args.dry {
            let display = views.show_list_simple(true, true);
            prints!(display);

            if args.no_apply {
                return Ok(());
            }
            println!();
        }

        let collisions =
            views.check_collisions(dialect, &cfg().postprocessors, Some(&cfg().link_dir()));
        for item in &collisions.metadata_warnings {
            warn!(
                "metadata '{}' overwritten: '{}' -> '{}'",
                item.name, item.first_origin, item.second_origin
            );
        }
        for item in &collisions.alias_warnings {
            warn!(
                "shell alias '{}' of {} collides with {}",
                item.name, item.second_origin, item.first_origin
            );
        }
        for shadow in &collisions.path_shadows {
            warn!(
                "'{}' of {} shadows {}",
                shadow.name,
                shadow.origin,
                collapse_tilde(&shadow.shadowed_path)
            );
        }
        if collisions.has_errors() {
            bail!("{collisions}");
        }

        let mut incl_report = ScanReport::default();
        views.compute_inclusions(&mut incl_report);
        if !incl_report.is_empty() {
            bail!("{incl_report}");
        }

        if args.save_envs {
            views.check_envs_mut();
        } else {
            views.check_envs();
        }

        // dry-apply the freshly scanned views instead of the stale compiled ones
        if args.dry {
            create_dir(cfg().link_dir()).or_exit();
            create_dir(cfg().libexec_dir()).or_exit();
            views.generate(dialect, cfg(), true)?;
            return Ok(());
        }

        dump_type(
            cfg().views_cache_path_for(kind),
            &TomlViews::new(views),
            toml::to_string,
        )
        ._ebog();

        if args.no_apply {
            return Ok(());
        }
    }

    let views = Views::load_cache(&cfg().views_cache_path_for(kind))?;

    create_dir(cfg().link_dir()).or_exit();
    create_dir(cfg().libexec_dir()).or_exit();

    views.generate(dialect, cfg(), args.dry)?;

    ibog!("Finished writing files and symlinks");
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
pub async fn handle_run(_cli: CliOpts, args: RunArgs) -> Result<()> {
    let kind = resolved_kind()?;
    let cache_path = cfg().views_cache_path_for(kind);

    if args.rescan {
        handle_build(BuildArgs::default())?;
    } else if !cache_path.is_file() {
        handle_build(BuildArgs {
            no_apply: true,
            ..Default::default()
        })?;
    }

    let mut views = Views::load_cache(&cache_path)?;
    if args.view == "main" && !args.rescan && views.get(&Id::new("main".into())).is_none() {
        handle_build(BuildArgs {
            no_apply: true,
            ..Default::default()
        })?;
        views = Views::load_cache(&cache_path)?;
    }

    views.retain_tagged(&tags::build_filter(
        cfg().run.patterns(&args.tags),
        &cfg().postprocessors,
    ));
    let mut views = RunViews::from_views(views, args.all);
    let unapplied = views.unapplied_actions(kind.dialect());
    if !unapplied.is_empty() {
        wbog!(
            "{} action(s) require `commandshell build` to link/generate before running: {}",
            unapplied.len(),
            unapplied.join(", ")
        );
    }
    let mm_cfg = get_mm_cfg(&crate::cli::paths::mm_cfg_path());

    // Reserved views (`actions`, `views`, and `remote` are dispatched directly by `start`).
    let exit_cmd = match args.view.as_str() {
        "themes" => {
            let view = crate::run::theme::theme_view(&crate::cli::paths::themes_dir())?;
            let id = view.id.clone();
            views.inner.insert_overwrite(view);
            start(views, id, false, mm_cfg).await?
        }
        _ => start(views, args.view, args.print, mm_cfg).await?,
    };
    if let Some(exit_cmd) = exit_cmd {
        if args.print {
            exit_cmd.print_dump();
        } else {
            exit_cmd.execute()?;
        }
    }

    Ok(())
}

/// Handle the list command
pub fn handle_list(_cli: CliOpts, args: ListArgs) -> Result<()> {
    let kind = resolved_kind()?;
    if !args.json && !cfg().views_cache_path_for(kind).is_file() {
        handle_build(BuildArgs {
            no_apply: true,
            ..Default::default()
        })?;
    }
    let mut views = list::load_listed_views(kind, args.json)?;
    views.retain_tagged(&tags::build_filter(&args.tags, &cfg().postprocessors));

    if args.json {
        let summaries = list::view_summaries(&views)?;
        println!("{}", serde_json::to_string_pretty(&summaries)?);
        return Ok(());
    }

    if !args.all {
        list::retain_visible(&mut views);
    }

    let display = views.show_list_simple(true, true);
    print!("{display}");
    Ok(())
}

/// Handle the download command (catalog `<id>`)
pub fn handle_download(_cli: CliOpts, args: DownloadArgs) -> Result<()> {
    if args.from.starts_with("http://") || args.from.starts_with("https://") {
        bail!("raw URL installs are not supported yet; install by registry action ID");
    }
    let prepared = prepare_from_catalog(&args.from, args.refresh)?;

    if args.json {
        println!("{}", serde_json::to_string_pretty(&prepared.report)?);
        return Ok(());
    }

    if args.yes {
        print_dependency_report(&prepared.id, &prepared.report)?;
    } else if !run_interactive_install(&prepared.report, || prepared.check_dependencies())? {
        return Ok(());
    }

    commit_prepared_action(&prepared)?;
    cliclack::log::success(format!(
        "Installed remote action '{}' to {}",
        prepared.id,
        collapse_tilde(&cfg().remote_manifest_path())
    ))?;
    Ok(())
}

/// Handle `commandshell registry`
pub fn handle_registry(_cli: CliOpts, args: RegistryArgs) -> Result<()> {
    let mut index = fetch_registry_index(
        &cfg().registry_url,
        &cfg().registry_cache_path(),
        &cfg().registry_etag_path(),
        args.refresh,
    )?;

    if !args.all {
        index.actions.retain(|a| is_host_compatible_id(&a.id));
    }

    let filter = tags::build_filter(&args.tags, &cfg().postprocessors);
    index.actions.retain(|a| filter.matches_all(&a.tags));

    if args.json {
        println!("{}", serde_json::to_string_pretty(&index)?);
        return Ok(());
    }

    if index.actions.is_empty() {
        println!("No actions found.");
        return Ok(());
    }

    for action in &index.actions {
        let label = action.display_name();
        let tags = if action.tags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", action.tags.join(", "))
        };
        if label == action.id {
            println!("{:<24} {}{}", action.id, action.desc, tags);
        } else {
            println!("{:<24} ({label}) {}{}", action.id, action.desc, tags);
        }
    }
    Ok(())
}

/// Handle `commandshell remove <id> [--prune]`
pub fn handle_remove(_cli: CliOpts, args: RemoveArgs) -> Result<()> {
    let mut manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;
    let Some(removed) = manifest.actions.remove(&args.id) else {
        let hint = args
            .id
            .split_once('/')
            .filter(|(pack_id, _)| {
                manifest
                    .actions
                    .get(*pack_id)
                    .is_some_and(|entry| entry.is_pack())
            })
            .map(|(pack_id, _)| format!(" (member of pack '{pack_id}'; remove the pack instead)"))
            .unwrap_or_default();
        bail!("remote action '{}' is not installed{hint}", args.id);
    };
    let removed_ids = removed.flat_action_ids(&args.id);
    let action_dir = cfg().remote_actions_dir().join(&args.id);
    if action_dir.exists() {
        let _ = std::fs::remove_dir_all(&action_dir);
    }
    manifest.save(&cfg().remote_manifest_path())?;
    if args.prune {
        let pruned = remove::prune_remote_includes(&cfg().local_dir, &removed_ids)?;
        if pruned > 0 {
            println!("Pruned references from {pruned} local view config(s).");
        }
    }
    println!("Removed remote action '{}'.", args.id);
    Ok(())
}

fn prune_dangling_remote_refs() -> Result<()> {
    let manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;
    let available: Vec<String> = manifest
        .actions
        .iter()
        .flat_map(|(id, entry)| entry.flat_action_ids(id))
        .collect();
    let pruned = remove::prune_missing_remote_includes(&cfg().local_dir, &available)?;
    if pruned > 0 {
        println!("Pruned references from {pruned} local view config(s).");
    }
    Ok(())
}

/// Handle `commandshell update [id]`
pub fn handle_update(_cli: CliOpts, args: UpdateArgs) -> Result<()> {
    let manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;
    if manifest.actions.is_empty() {
        println!("No remote actions installed.");
        if args.prune {
            prune_dangling_remote_refs()?;
        }
        return Ok(());
    }

    let targets: Vec<String> = match &args.id {
        Some(id) => {
            let Some(installed) = manifest.actions.get(id) else {
                bail!("remote action '{id}' is not installed");
            };
            if !installed.is_official() {
                bail!("remote action '{id}' is not from the official registry");
            }
            vec![id.clone()]
        }
        None => manifest
            .actions
            .iter()
            .filter(|(_, a)| a.is_official())
            .map(|(id, _)| id.clone())
            .collect(),
    };

    let index = fetch_registry_index(
        &cfg().registry_url,
        &cfg().registry_cache_path(),
        &cfg().registry_etag_path(),
        args.refresh,
    )?;

    let mut updated = 0usize;
    for id in targets {
        let installed = &manifest.actions[&id];
        let upstream = match index.find_action(&id) {
            Some(upstream) => upstream,
            None => {
                cliclack::log::warning(format!(
                    "action '{id}' is not in the official registry; skipping"
                ))?;
                continue;
            }
        };
        if !installed.sha256.is_empty() && installed.sha256 == upstream.sha256 {
            continue;
        }
        let prepared = prepare_registry_action(upstream)?;
        let new_ids = prepared.entry.flat_action_ids(&id);
        let removed: Vec<String> = installed
            .flat_action_ids(&id)
            .into_iter()
            .filter(|old| !new_ids.contains(old))
            .collect();
        if args.yes {
            print_dependency_report(&prepared.id, &prepared.report)?;
        } else {
            let confirmed =
                run_interactive_install(&prepared.report, || prepared.check_dependencies())?;
            if !confirmed {
                continue;
            }
        }
        commit_prepared_action(&prepared)?;
        println!("Updated '{id}'.");
        if !removed.is_empty() {
            cliclack::log::warning(format!(
                "remote action '{id}' no longer provides: {}",
                removed.join(", ")
            ))?;
        }
        updated += 1;
    }

    if updated == 0 {
        println!("All remote actions are up to date.");
    }
    if args.prune {
        prune_dangling_remote_refs()?;
    }
    Ok(())
}

/// Check host compatibility and dependencies for installed remote actions
pub fn handle_doctor(_cli: CliOpts, args: DoctorArgs) -> Result<()> {
    let manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;

    let mut action_reports = Vec::with_capacity(manifest.actions.len());
    let mut all_green = true;

    for (id, entry) in &manifest.actions {
        let deps = evaluate_action_conditions(&entry.conditions);
        let members = evaluate_pack_members(id, &entry.manifest);
        let missing_entry = entry
            .entry_paths(&cfg().remote_dir, id)
            .into_iter()
            .find(|p| !p.is_file())
            .map(|p| p.display().to_string());

        let has_issues = deps.is_incompatible()
            || deps.has_missing_required()
            || missing_entry.is_some()
            || members.iter().any(SubActionCheck::has_issues);
        if has_issues {
            all_green = false;
        }
        action_reports.push((id, entry, deps, missing_entry, members));
    }

    if args.json {
        let actions_json: Vec<_> = action_reports
            .iter()
            .map(|(id, _, deps, missing_entry, members)| {
                serde_json::json!({
                    "id": id,
                    "compatible": !deps.is_incompatible(),
                    "missing_entry": missing_entry,
                    "conditions": deps,
                    "members": members,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "host": {
                    "os": HOST_INFO.os,
                    "distro": HOST_INFO.distro,
                    "arch": HOST_INFO.arch,
                    "kernel": HOST_INFO.kernel,
                    "host": HOST_INFO.host,
                },
                "all_green": all_green,
                "actions": actions_json,
            }))?
        );
        return Ok(());
    }

    cliclack::log::info(format!(
        "Host: os={} distro={} arch={} kernel={}",
        HOST_INFO.os,
        HOST_INFO.distro.as_deref().unwrap_or("unknown"),
        HOST_INFO.arch,
        HOST_INFO.kernel,
    ))?;

    if action_reports.is_empty() {
        cliclack::log::info("No remote actions installed.")?;
        return Ok(());
    }

    let mut issue_count = 0usize;
    let mut optional_count = 0usize;

    for (id, _, deps, missing_entry, members) in &action_reports {
        let incompat = deps.incompatibilities();
        let req = deps.missing_required();
        let opt = deps.missing_optional();
        let faulty_members: Vec<_> = members
            .iter()
            .filter(|member| member.has_issues())
            .collect();

        if !incompat.is_empty()
            || !req.is_empty()
            || missing_entry.is_some()
            || !faulty_members.is_empty()
        {
            issue_count += 1;
        }
        if !opt.is_empty() {
            optional_count += 1;
        }

        if incompat.is_empty()
            && req.is_empty()
            && opt.is_empty()
            && missing_entry.is_none()
            && faulty_members.is_empty()
        {
            continue;
        }

        cliclack::log::warning(format!("Action '{id}':"))?;
        if let Some(path) = missing_entry {
            cliclack::log::warning(format!(
                "  missing script entrypoint: {}",
                collapse_tilde(std::path::Path::new(path))
            ))?;
        }
        for (name, msg) in incompat {
            cliclack::log::warning(format!("  {name}: {msg}"))?;
        }
        for (name, msg, suggestion) in req {
            cliclack::log::warning(format!("  {name}: {msg}"))?;
            if let Some(cmd) = suggestion {
                cliclack::log::info(format!("    {cmd}"))?;
            }
        }
        for (name, msg, suggestion) in opt {
            cliclack::log::info(format!("  optional {name}: {msg}"))?;
            if let Some(cmd) = suggestion {
                cliclack::log::info(format!("    {cmd}"))?;
            }
        }
        for member in faulty_members {
            cliclack::log::warning(format!("  {}", member.id))?;
            for (name, msg) in member.dependencies.incompatibilities() {
                cliclack::log::warning(format!("    {name}: {msg}"))?;
            }
            for (name, msg, suggestion) in member.dependencies.missing_required() {
                cliclack::log::warning(format!("    {name}: {msg}"))?;
                if let Some(cmd) = suggestion {
                    cliclack::log::info(format!("      {cmd}"))?;
                }
            }
            for (name, msg, suggestion) in member.dependencies.missing_optional() {
                cliclack::log::info(format!("    optional {name}: {msg}"))?;
                if let Some(cmd) = suggestion {
                    cliclack::log::info(format!("      {cmd}"))?;
                }
            }
        }
    }

    let total = action_reports.len();
    if issue_count == 0 && optional_count == 0 {
        cliclack::log::success(format!(
            "All {total} installed remote action(s) are healthy."
        ))?;
    } else if issue_count == 0 {
        cliclack::log::success(format!(
            "All {total} installed remote action(s) are compatible ({optional_count} with optional suggestions)."
        ))?;
    } else {
        cliclack::log::warning(format!(
            "{issue_count}/{total} installed remote action(s) have unmet conditions or missing requirements."
        ))?;
    }

    Ok(())
}

/// Inspect or dump the current configuration
pub fn handle_config(args: ConfigArgs) -> Result<()> {
    match args
        .cmd
        .unwrap_or(ConfigCmd::Paths(ConfigPathArgs::default()))
    {
        ConfigCmd::Paths(args) => handle_config_path(args),
        ConfigCmd::Dump => handle_config_dump(),
    }
}

fn handle_config_path(args: ConfigPathArgs) -> Result<()> {
    if args.json {
        let kind = resolved_kind()?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "local_dir": &cfg().local_dir,
                "remote_dir": &cfg().remote_dir,
                "remote_manifest_path": cfg().remote_manifest_path(),
                "libexec_dir": cfg().libexec_dir(),
                "views_cache_path": cfg().views_cache_path_for(kind),
                "main_config_path": cfg().main_config_path(),
                "official_repo": OFFICIAL_REPO,
                "registry_url": cfg().registry_url,
                "default_auto_alias": cfg().compile.auto_alias,
            }))?
        );
        return Ok(());
    }

    println!("config: {}", crate::cli::paths::config_path().display());
    println!("mm: {}", crate::cli::paths::mm_cfg_path().display());
    println!("local: {}", cfg().local_dir.display());
    println!("remote: {}", cfg().remote_dir.display());
    println!("data: {}", cfg().data_dir.display());
    println!("cache: {}", cfg().cache_dir.display());
    println!("state: {}", cfg().state_dir.display());
    println!(
        "env overrides: {}, {}, {}",
        crate::cli::paths::config_dir_env_var(),
        crate::cli::paths::cache_dir_env_var(),
        crate::cli::paths::state_dir_env_var()
    );
    Ok(())
}

fn handle_config_dump() -> Result<()> {
    if std::io::stdout().is_terminal() {
        let config = crate::cli::paths::config_path();
        if !config.exists() {
            write_str(&config, include_str!("../../../assets/config/config.toml"))?;
            println!("Wrote config to {}", config.display());
        }
        let mm = crate::cli::paths::mm_cfg_path();
        if !mm.exists() {
            #[cfg(debug_assertions)]
            let mm_default = include_str!("../../../assets/config/mm.dev.toml");
            #[cfg(not(debug_assertions))]
            let mm_default = include_str!("../../../assets/config/mm.toml");
            write_str(&mm, mm_default)?;
            println!("Wrote mm config to {}", mm.display());
        }
    } else {
        let contents = toml::to_string_pretty(cfg())?;
        print!("{contents}");
    }
    Ok(())
}

/// output shell initialization
pub fn handle_shell(_cli: CliOpts) -> Result<()> {
    let dialect = resolved_dialect()?;
    let source = cfg().generated_source(dialect);
    println!("{}", dialect.init_snippet(&cfg().link_dir(), &source));
    if !source.is_file() {
        eprintln!(
            "hint: {} does not exist yet — run 'commandshell build --shell {}'",
            collapse_tilde(&source),
            dialect
        );
    }
    Ok(())
}

/// Prints dependency diagnostics for a non-interactive (`--yes`) install or update.
fn print_dependency_report(id: &str, report: &DownloadCheckReport) -> Result<()> {
    log_dependency_findings(id, &report.dependencies)?;
    for member in report.sub_actions.iter().filter(|m| m.has_issues()) {
        log_dependency_findings(&member.id, &member.dependencies)?;
    }
    Ok(())
}

/// Prints the findings of one action or pack member without prompting.
fn log_dependency_findings(id: &str, deps: &DependencyReport) -> Result<()> {
    for (name, msg) in deps.incompatibilities() {
        cliclack::log::warning(format!("'{id}': {name}: {msg}"))?;
    }
    for (name, msg, suggestion) in deps.missing_required() {
        cliclack::log::warning(format!("'{id}': {name}: {msg}"))?;
        if let Some(cmd) = suggestion {
            cliclack::log::info(format!("    {cmd}"))?;
        }
    }
    for (name, msg, suggestion) in deps.missing_optional() {
        cliclack::log::info(format!("'{id}': optional {name}: {msg}"))?;
        if let Some(cmd) = suggestion {
            cliclack::log::info(format!("    {cmd}"))?;
        }
    }
    Ok(())
}
