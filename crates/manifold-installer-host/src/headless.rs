//! Headless CLI adapter and single-pass argument parser driving
//! [`InstallerPort`] and [`PackagingFactory`] for CI, SSH, and NixOS automation.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use manifold_installer_core::{
    InstallRequest, InstallerPort, NoopSigningHook, PackagingFactory, PackagingPlan, PluginFormat,
    TargetOs, VendorAdapter,
};

/// Validated single-pass CLI options shared by both native and headless modes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedCli {
    pub headless: bool,
    pub json: bool,
    pub command: Option<String>,
    pub hub: Option<String>,
    pub token: Option<String>,
    pub os: Option<TargetOs>,
    pub slugs: Option<Vec<String>>,
    pub formats: Option<Vec<PluginFormat>>,
    pub diag_on: bool,
    pub diag_off: bool,
    pub plan: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub vst3_dir: Option<PathBuf>,
    pub clap_dir: Option<PathBuf>,
    pub state_dir: Option<PathBuf>,
    pub webview_html: Option<PathBuf>,
}

/// Parse CLI arguments in a single pass, consuming option values before
/// selecting the single positional command and never echoing secret values in
/// error messages.
pub fn parse_cli_args(args: &[String]) -> Result<ParsedCli, String> {
    let mut parsed = ParsedCli::default();
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = &args[idx];
        let (flag, inline_val) = if let Some(rest) = arg.strip_prefix("--") {
            match rest.split_once('=') {
                Some((name, val)) => (format!("--{name}"), Some(val.to_owned())),
                None => (arg.clone(), None),
            }
        } else {
            (arg.clone(), None)
        };

        let mut take_val = |flag_name: &str, secret: bool| -> Result<String, String> {
            let val = if let Some(v) = inline_val.clone() {
                v
            } else {
                idx += 1;
                args.get(idx)
                    .cloned()
                    .ok_or_else(|| format!("missing value for {flag_name}"))?
            };
            if val.is_empty() {
                return Err(if secret {
                    format!("empty secret value for {flag_name}")
                } else {
                    format!("empty value for {flag_name}")
                });
            }
            Ok(val)
        };

        match flag.as_str() {
            "--headless" => {
                if inline_val.is_some() {
                    return Err("--headless does not accept a value".to_owned());
                }
                parsed.headless = true;
            }
            "--json" => {
                if inline_val.is_some() {
                    return Err("--json does not accept a value".to_owned());
                }
                parsed.json = true;
            }
            "--on" => {
                if inline_val.is_some() {
                    return Err("--on does not accept a value".to_owned());
                }
                parsed.diag_on = true;
            }
            "--off" => {
                if inline_val.is_some() {
                    return Err("--off does not accept a value".to_owned());
                }
                parsed.diag_off = true;
            }
            "--hub" => parsed.hub = Some(take_val("--hub", false)?),
            "--token" => parsed.token = Some(take_val("--token", true)?),
            "--os" => {
                let raw = take_val("--os", false)?;
                let os = TargetOs::parse(&raw).ok_or_else(|| {
                    format!("invalid --os value `{raw}` (expected windows, linux, or macos)")
                })?;
                parsed.os = Some(os);
            }
            "--slugs" => {
                let raw = take_val("--slugs", false)?;
                let slugs: Vec<String> = raw
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                if slugs.is_empty() {
                    return Err("--slugs must contain at least one slug".to_owned());
                }
                parsed.slugs = Some(slugs);
            }
            "--formats" => {
                let raw = take_val("--formats", false)?;
                let mut formats = Vec::new();
                for tok in raw.split(',') {
                    let trimmed = tok.trim();
                    let fmt = PluginFormat::parse(trimmed).ok_or_else(|| {
                        format!("invalid --formats entry `{trimmed}` (expected vst3 or clap)")
                    })?;
                    if !formats.contains(&fmt) {
                        formats.push(fmt);
                    }
                }
                if formats.is_empty() {
                    return Err("--formats must specify at least one format".to_owned());
                }
                parsed.formats = Some(formats);
            }
            "--plan" => parsed.plan = Some(PathBuf::from(take_val("--plan", false)?)),
            "--out" => parsed.out = Some(PathBuf::from(take_val("--out", false)?)),
            "--vst3-dir" => parsed.vst3_dir = Some(PathBuf::from(take_val("--vst3-dir", false)?)),
            "--clap-dir" => parsed.clap_dir = Some(PathBuf::from(take_val("--clap-dir", false)?)),
            "--state-dir" => {
                parsed.state_dir = Some(PathBuf::from(take_val("--state-dir", false)?))
            }
            "--webview-html" => {
                parsed.webview_html = Some(PathBuf::from(take_val("--webview-html", false)?))
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized option `{other}`"));
            }
            positional => {
                if parsed.command.is_some() {
                    return Err(format!("unexpected extra argument `{positional}`"));
                }
                parsed.command = Some(positional.to_owned());
            }
        }
        idx += 1;
    }

    if parsed.diag_on && parsed.diag_off {
        return Err("cannot pass both --on and --off".to_owned());
    }
    Ok(parsed)
}

/// Execute a headless CLI subcommand (`preflight`, `purge`, `manifest`,
/// `install`, `diag`, `package`).
pub fn run_headless(
    port: Arc<dyn InstallerPort>,
    vendor: Arc<dyn VendorAdapter>,
    args: &[String],
) -> Result<(), String> {
    let parsed = parse_cli_args(args)?;
    run_headless_parsed(port, vendor, &parsed)
}

pub fn run_headless_parsed(
    port: Arc<dyn InstallerPort>,
    vendor: Arc<dyn VendorAdapter>,
    parsed: &ParsedCli,
) -> Result<(), String> {
    let json_mode = parsed.json;
    let subcmd = parsed.command.as_deref().unwrap_or("preflight");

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
            let hub = parsed
                .hub
                .clone()
                .or_else(|| vendor.default_hub_origin().map(str::to_owned))
                .ok_or_else(|| "missing --hub <origin>".to_owned())?;
            let token = parsed
                .token
                .clone()
                .or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok())
                .unwrap_or_default();
            let os = parsed.os.unwrap_or_else(TargetOs::current);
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
                    "Release {} (shell v{}, {} plug-in(s))",
                    manifest.release_id,
                    manifest.shell_version,
                    manifest.plugins.len()
                );
                for p in &manifest.plugins {
                    println!("  - {} ({}) [{}]", p.name, p.slug, p.plugin_version);
                }
            }
            Ok(())
        }
        "install" => {
            let hub = parsed
                .hub
                .clone()
                .or_else(|| vendor.default_hub_origin().map(str::to_owned))
                .ok_or_else(|| "missing --hub <origin>".to_owned())?;
            let token = parsed
                .token
                .clone()
                .or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok())
                .unwrap_or_default();
            let os = parsed.os.unwrap_or_else(TargetOs::current);
            let manifest = port
                .fetch_manifest(&hub, &token, os)
                .map_err(|e| e.to_string())?;
            let slugs = match &parsed.slugs {
                Some(s) => s.clone(),
                None => manifest.plugins.iter().map(|p| p.slug.clone()).collect(),
            };
            let formats = parsed
                .formats
                .clone()
                .unwrap_or_else(|| vec![PluginFormat::Vst3, PluginFormat::Clap]);
            let report = port
                .install_payloads(
                    &InstallRequest {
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
                println!("Installed {} artifact(s).", report.items.len());
            }
            Ok(())
        }
        "diag" => {
            let status = if parsed.diag_off {
                port.set_diag_kill_switch(false)
                    .map_err(|e| e.to_string())?
            } else if parsed.diag_on {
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
            let plan_path = parsed
                .plan
                .as_ref()
                .ok_or_else(|| "missing --plan <packaging-plan.json>".to_owned())?;
            let out_dir = parsed
                .out
                .as_ref()
                .ok_or_else(|| "missing --out <output-dir>".to_owned())?;
            let raw = fs::read_to_string(plan_path).map_err(|e| e.to_string())?;
            let plan: PackagingPlan = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let factory = PackagingFactory::new(vendor.as_ref(), &NoopSigningHook);
            let outputs = factory.emit(&plan, out_dir).map_err(|e| e.to_string())?;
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
            "unknown headless command `{other}` (expected: preflight, purge, manifest, install, diag, package)"
        )),
    }
}
