//! Interactive CLI confirmation flow for `commandshell download`.

use anyhow::Result;

use super::findings::{DependencyReport, SubActionCheck};
use super::install_plan::DownloadCheckReport;

/// Displays the action summary, checks dependencies, and prompts the user to confirm installation.
pub fn run_interactive_install<F>(report: &DownloadCheckReport, mut recheck: F) -> Result<bool>
where
    F: FnMut() -> (DependencyReport, Vec<SubActionCheck>),
{
    let title = report.name.as_deref().unwrap_or(&report.id);
    let version = report
        .version
        .as_deref()
        .map(|v| format!(" v{v}"))
        .unwrap_or_default();
    let badge = if report.is_official {
        "official"
    } else {
        "unverified"
    };

    cliclack::log::info(format!(
        "Action: {title} ({}){version} [{badge}, {}]",
        report.id, report.exec_kind
    ))?;
    if !report.desc.is_empty() {
        cliclack::log::info(format!("  {}", report.desc))?;
    }
    if !report.notes.trim().is_empty() {
        cliclack::log::info(format!("Notes: {}", report.notes.trim()))?;
    }
    if report.already_installed {
        let prev = report.installed_version.as_deref().unwrap_or("unknown");
        cliclack::log::warning(format!(
            "Already installed (version: {prev}); will overwrite."
        ))?;
    }

    let mut deps = report.dependencies.clone();
    let mut members = report.sub_actions.clone();

    log_findings(&deps)?;
    log_member_findings(&members)?;
    log_missing_optional(&deps)?;

    while !deps.missing_required().is_empty() {
        let retry = cliclack::confirm("Missing requirements above. Recheck after installing them?")
            .initial_value(true)
            .interact()?;
        if !retry {
            return Ok(false);
        }
        (deps, members) = recheck();
        log_findings(&deps)?;
        log_member_findings(&members)?;
    }

    let proceed = cliclack::confirm(format!("Install '{}'?", report.id))
        .initial_value(true)
        .interact()?;
    Ok(proceed)
}

/// Prints host incompatibilities and missing required dependencies.
fn log_findings(deps: &DependencyReport) -> Result<()> {
    for (name, msg) in deps.incompatibilities() {
        cliclack::log::warning(format!("{name}: {msg}"))?;
    }
    for (name, msg, suggestion) in deps.missing_required() {
        cliclack::log::warning(format!("{name}: {msg}"))?;
        if let Some(cmd) = suggestion {
            cliclack::log::info(format!("    {cmd}"))?;
        }
    }
    Ok(())
}

fn log_missing_optional(deps: &DependencyReport) -> Result<()> {
    for (name, msg, suggestion) in deps.missing_optional() {
        cliclack::log::info(format!("optional {name}: {msg}"))?;
        if let Some(cmd) = suggestion {
            cliclack::log::info(format!("    {cmd}"))?;
        }
    }
    Ok(())
}

/// Prints the findings of each pack member that has any, so missing member requirements are
/// visible before installing the pack.
fn log_member_findings(members: &[SubActionCheck]) -> Result<()> {
    for member in members.iter().filter(|m| m.has_issues()) {
        cliclack::log::warning(format!("  {}", member.id))?;
        log_findings(&member.dependencies)?;
        log_missing_optional(&member.dependencies)?;
    }
    Ok(())
}
