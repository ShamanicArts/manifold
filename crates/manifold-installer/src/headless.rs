//! Headless CLI adapter driving the exact same [`InstallerPort`] and
//! [`PackagingFactory`] for CI, SSH, and NixOS automation.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use manifold_installer_core::{
    BrandAdapter, InscribeRequest, InstallerPort, NoopSigningHook, PackagingFactory, PackagingPlan,
    PluginFormat, TargetOs,
};

/// Execute a headless CLI subcommand (`preflight`, `purge`, `manifest`,
/// `inscribe`, `inbox`, `diag`, `package`).
pub fn run_headless(
    port: Arc<dyn InstallerPort>,
    brand: Arc<dyn BrandAdapter>,
    args: &[String],
) -> Result<(), String> {
    let json_mode = args.iter().any(|a| a == "--json");
    let subcmd = args
        .iter()
        .find(|a| !a.starts_with('-'))
        .map(String::as_str)
        .unwrap_or("preflight");

    match subcmd {
        "preflight" => {
            let report = port.preflight_scan();
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "Manifold Preflight ({} | {} | display={})",
                    report.os, report.distro, report.display_server
                );
                for check in &report.checks {
                    println!(
                        "  [{:?}] {} — {} ({})",
                        check.status, check.label, check.badge, check.description
                    );
                    if let Some(hint) = &check.remediation {
                        println!("        FIX: {hint}");
                    }
                }
            }
            Ok(())
        }
        "purge" => {
            let preflight = port.preflight_scan();
            let stale: Vec<PathBuf> = preflight.stale_shells.into_iter().map(|s| s.path).collect();
            let report = port.purge_stale(&stale).map_err(|e| e.to_string())?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                println!("Purged {} stale shell(s).", report.purged.len());
                for p in &report.purged {
                    println!("  - {}", p.display());
                }
            }
            Ok(())
        }
        "manifest" => {
            let hub = required_flag(args, "--hub")
                .or_else(|| brand.default_hub_origin().map(str::to_owned))
                .ok_or_else(|| "missing --hub <origin>".to_owned())?;
            let token = flag_value(args, "--token")
                .or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok())
                .unwrap_or_default();
            let os = flag_value(args, "--os")
                .and_then(|s| TargetOs::parse(&s))
                .unwrap_or_else(TargetOs::current);
            let manifest = port
                .fetch_manifest(&hub, &token, os)
                .map_err(|e| e.to_string())?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "Release {} (shell v{}, {} plug-ins, {} inbox fixes)",
                    manifest.release_id,
                    manifest.shell_version,
                    manifest.plugins.len(),
                    manifest.inbox_fixes.len()
                );
                for p in &manifest.plugins {
                    println!("  - {} ({}) [{}]", p.name, p.slug, p.badge);
                }
            }
            Ok(())
        }
        "inscribe" => {
            let hub = required_flag(args, "--hub")
                .or_else(|| brand.default_hub_origin().map(str::to_owned))
                .ok_or_else(|| "missing --hub <origin>".to_owned())?;
            let token = flag_value(args, "--token")
                .or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok())
                .unwrap_or_default();
            let os = flag_value(args, "--os")
                .and_then(|s| TargetOs::parse(&s))
                .unwrap_or_else(TargetOs::current);
            let manifest = port
                .fetch_manifest(&hub, &token, os)
                .map_err(|e| e.to_string())?;
            let slugs: Vec<String> = match flag_value(args, "--slugs") {
                Some(raw) => raw
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect(),
                None => manifest.plugins.iter().map(|p| p.slug.clone()).collect(),
            };
            let formats: Vec<PluginFormat> = match flag_value(args, "--formats") {
                Some(raw) => raw.split(',').filter_map(PluginFormat::parse).collect(),
                None => vec![PluginFormat::Vst3, PluginFormat::Clap],
            };
            let report = port
                .inscribe_payloads(
                    &InscribeRequest {
                        manifest,
                        bearer_token: token,
                        os,
                        slugs,
                        formats,
                    },
                    &mut |p| {
                        if !json_mode {
                            eprintln!("[{}/{}] {}", p.completed, p.total, p.stage);
                        }
                    },
                )
                .map_err(|e| e.to_string())?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                println!("Inscribed {} artifact(s).", report.items.len());
            }
            Ok(())
        }
        "diag" => {
            let status = if args.iter().any(|a| a == "--off") {
                port.set_diag_kill_switch(false)
                    .map_err(|e| e.to_string())?
            } else if args.iter().any(|a| a == "--on") {
                port.set_diag_kill_switch(true).map_err(|e| e.to_string())?
            } else {
                port.diag_kill_switch_status()
            };
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&status).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "Diagnostics enabled={} (env_override_disabled={}, configs={})",
                    status.enabled,
                    status.env_override_disabled,
                    status.updated_configs.len()
                );
            }
            Ok(())
        }
        "package" => {
            let plan_path = required_flag(args, "--plan")
                .ok_or_else(|| "missing --plan <packaging-plan.json>".to_owned())?;
            let out_dir = required_flag(args, "--out")
                .ok_or_else(|| "missing --out <output-dir>".to_owned())?;
            let raw = fs::read_to_string(&plan_path).map_err(|e| e.to_string())?;
            let plan: PackagingPlan = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let factory = PackagingFactory::new(brand.as_ref(), &NoopSigningHook);
            let outputs = factory
                .emit(&plan, &PathBuf::from(out_dir))
                .map_err(|e| e.to_string())?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&outputs).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "Emitted packaging release to {}",
                    outputs.manifest_path.display()
                );
            }
            Ok(())
        }
        other => Err(format!(
            "unknown headless command `{other}` (expected: preflight, purge, manifest, inscribe, diag, package)"
        )),
    }
}

pub fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == flag {
            return iter.next().cloned();
        }
        if let Some(rest) = arg.strip_prefix(&format!("{flag}=")) {
            return Some(rest.to_owned());
        }
    }
    None
}

fn required_flag(args: &[String], flag: &str) -> Option<String> {
    flag_value(args, flag).filter(|v| !v.trim().is_empty())
}
