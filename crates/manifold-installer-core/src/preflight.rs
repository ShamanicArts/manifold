//! OS preflight diagnostics, stale shell detection, and safe purging.

use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{
    InstallPaths, InstallerError, PluginFormat, PreflightCheck, PreflightReport, PreflightStatus,
    PurgeReport, StaleShell, TargetOs,
};

/// Default stale legacy shell names flagged by preflight scans.
pub fn default_stale_shell_names() -> Vec<String> {
    vec![
        "Manifold Graph.vst3".to_owned(),
        "Manifold Graph.clap".to_owned(),
    ]
}

/// Run a complete OS & target-directory preflight scan.
pub fn run_preflight_scan(paths: &InstallPaths, stale_names: &[String]) -> PreflightReport {
    let os = TargetOs::current();
    let (distro, is_nixos) = detect_distro();
    let display_server = detect_display_server();
    let glibc_version = detect_glibc_version();

    let stale_shells = scan_stale_shells(paths, stale_names);
    let mut checks = Vec::new();

    // 1. Stale legacy shell check
    if stale_shells.is_empty() {
        checks.push(PreflightCheck {
            id: "stale".to_owned(),
            label: "Legacy Stale Plug-In Shells".to_owned(),
            status: PreflightStatus::Ok,
            badge: "CLEAN".to_owned(),
            description: "No stale Manifold Graph shells detected in VST3/CLAP folders.".to_owned(),
            remediation: None,
        });
    } else {
        let names: Vec<&str> = stale_shells.iter().map(|s| s.name.as_str()).collect();
        checks.push(PreflightCheck {
            id: "stale".to_owned(),
            label: "Legacy Stale Plug-In Shells".to_owned(),
            status: PreflightStatus::Warn,
            badge: format!("{} FOUND", stale_shells.len()),
            description: format!(
                "Detected legacy shell(s): {}. Purge before rescanning your DAW.",
                names.join(", ")
            ),
            remediation: Some(
                "Click PURGE STALE (or run `manifold-installer --headless purge`) before DAW rescan."
                    .to_owned(),
            ),
        });
    }

    // 2. OS-specific WebView / runtime library checks
    match os {
        TargetOs::Linux => {
            checks.push(check_linux_webkit(is_nixos));
            checks.push(check_linux_xwayland_dmabuf(&display_server));
            checks.push(check_linux_glibc(glibc_version.as_deref()));
        }
        TargetOs::Windows => {
            checks.push(check_windows_webview2());
        }
        TargetOs::Macos => {
            checks.push(check_macos_webkit());
        }
    }

    // 3. Target VST3 & CLAP writability
    checks.push(check_writable_dir(
        "vst3-dir",
        "VST3 Target Directory",
        &paths.vst3_dir,
    ));
    checks.push(check_writable_dir(
        "clap-dir",
        "CLAP Target Directory",
        &paths.clap_dir,
    ));

    PreflightReport {
        os,
        distro,
        is_nixos,
        display_server,
        glibc_version,
        checks,
        stale_shells,
    }
}

/// Safely remove flagged stale shell paths, refusing any path outside the
/// configured VST3/CLAP directories or not matching `stale_names`.
pub fn purge_stale_shells(
    requested: &[PathBuf],
    paths: &InstallPaths,
    stale_names: &[String],
) -> Result<PurgeReport, InstallerError> {
    let mut report = PurgeReport::default();
    let allowed_roots = [&paths.vst3_dir, &paths.clap_dir];

    for path in requested {
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            report.skipped.push(path.clone());
            continue;
        };
        let name_allowed = stale_names
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(file_name));
        let in_root = path
            .parent()
            .is_some_and(|parent| allowed_roots.iter().any(|root| *root == parent));

        if !name_allowed || !in_root {
            return Err(InstallerError::InvalidInput(format!(
                "refusing to purge unrecognized or out-of-root path: {}",
                path.display()
            )));
        }

        if !path.exists() {
            report.skipped.push(path.clone());
            continue;
        }

        if path.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
        report.purged.push(path.clone());
    }

    Ok(report)
}

fn scan_stale_shells(paths: &InstallPaths, stale_names: &[String]) -> Vec<StaleShell> {
    let mut found = Vec::new();
    for (dir, format) in [
        (&paths.vst3_dir, PluginFormat::Vst3),
        (&paths.clap_dir, PluginFormat::Clap),
    ] {
        for name in stale_names {
            let candidate = dir.join(name);
            if candidate.exists() {
                found.push(StaleShell {
                    name: name.clone(),
                    format,
                    path: candidate,
                });
            }
        }
    }
    found
}

fn check_writable_dir(id: &str, label: &str, dir: &Path) -> PreflightCheck {
    if dir.exists() {
        let probe = dir.join(format!(".manifold-write-probe-{}", std::process::id()));
        match fs::write(&probe, b"ok") {
            Ok(()) => {
                let _ = fs::remove_file(&probe);
                PreflightCheck {
                    id: id.to_owned(),
                    label: label.to_owned(),
                    status: PreflightStatus::Ok,
                    badge: "WRITABLE".to_owned(),
                    description: format!("{} is writable.", dir.display()),
                    remediation: None,
                }
            }
            Err(err) => PreflightCheck {
                id: id.to_owned(),
                label: label.to_owned(),
                status: PreflightStatus::Fail,
                badge: "READ-ONLY".to_owned(),
                description: format!("Cannot write to {}: {err}", dir.display()),
                remediation: Some(format!(
                    "Ensure your user has write permissions (or run with elevated privileges) for {}.",
                    dir.display()
                )),
            },
        }
    } else {
        // Walk up to the nearest existing ancestor to see if we can create it.
        let mut ancestor = dir.parent();
        while let Some(p) = ancestor {
            if p.exists() {
                break;
            }
            ancestor = p.parent();
        }
        let parent_ok = ancestor.is_some_and(|p| {
            fs::metadata(p)
                .map(|m| !m.permissions().readonly())
                .unwrap_or(false)
        });
        if parent_ok {
            PreflightCheck {
                id: id.to_owned(),
                label: label.to_owned(),
                status: PreflightStatus::Ok,
                badge: "READY".to_owned(),
                description: format!(
                    "{} will be created automatically on install.",
                    dir.display()
                ),
                remediation: None,
            }
        } else {
            PreflightCheck {
                id: id.to_owned(),
                label: label.to_owned(),
                status: PreflightStatus::Warn,
                badge: "CREATE".to_owned(),
                description: format!(
                    "{} does not exist yet and parent may require elevation.",
                    dir.display()
                ),
                remediation: Some(format!(
                    "Create {} or run the installer with sufficient permissions.",
                    dir.display()
                )),
            }
        }
    }
}

fn check_linux_webkit(is_nixos: bool) -> PreflightCheck {
    let found = probe_shared_lib("libwebkit2gtk-4.1.so.0");
    if found {
        PreflightCheck {
            id: "webkitgtk".to_owned(),
            label: "WebKitGTK 4.1 Runtime".to_owned(),
            status: PreflightStatus::Ok,
            badge: "FOUND".to_owned(),
            description: "libwebkit2gtk-4.1.so.0 is available for rich plug-in WebView UIs."
                .to_owned(),
            remediation: None,
        }
    } else {
        let remediation = if is_nixos {
            "NixOS REAPER: add `programs.reaper.packages = with pkgs; [ pipewire.jack webkitgtk_4_1 gtk3 libsoup_3 glib ];` (or `programs.nix-ld.libraries` for other DAWs).".to_owned()
        } else {
            "Install WebKitGTK 4.1 (Arch: `webkit2gtk-4.1 gtk3 libsoup3`, Debian/Ubuntu: `libwebkit2gtk-4.1-0 libgtk-3-0 libsoup-3.0-0`, Fedora: `webkit2gtk4.1 gtk3 libsoup3`). Plug-ins still open in built-in zero-WebView fallback UI without it.".to_owned()
        };
        PreflightCheck {
            id: "webkitgtk".to_owned(),
            label: "WebKitGTK 4.1 Runtime".to_owned(),
            status: PreflightStatus::Warn,
            badge: "MISSING".to_owned(),
            description:
                "libwebkit2gtk-4.1.so.0 not found on default library search path (fallback native UI remains available)."
                    .to_owned(),
            remediation: Some(remediation),
        }
    }
}

fn check_linux_xwayland_dmabuf(display_server: &str) -> PreflightCheck {
    let is_wayland = display_server == "wayland";
    let explicit = std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").ok();
    match (is_wayland, explicit.as_deref()) {
        (true, Some("0")) => PreflightCheck {
            id: "xwayland-dmabuf".to_owned(),
            label: "XWayland DMABUF Guard".to_owned(),
            status: PreflightStatus::Warn,
            badge: "OVERRIDE=0".to_owned(),
            description: "Wayland/XWayland detected with explicit WEBKIT_DISABLE_DMABUF_RENDERER=0 override.".to_owned(),
            remediation: Some(
                "Unset WEBKIT_DISABLE_DMABUF_RENDERER or set it to 1 if plug-in WebViews render blank under XWayland."
                    .to_owned(),
            ),
        },
        (true, _) => PreflightCheck {
            id: "xwayland-dmabuf".to_owned(),
            label: "XWayland DMABUF Guard".to_owned(),
            status: PreflightStatus::Ok,
            badge: "AUTO-GUARD".to_owned(),
            description:
                "Wayland/XWayland detected; Manifold shells auto-apply WEBKIT_DISABLE_DMABUF_RENDERER=1."
                    .to_owned(),
            remediation: None,
        },
        (false, _) => PreflightCheck {
            id: "xwayland-dmabuf".to_owned(),
            label: "XWayland DMABUF Guard".to_owned(),
            status: PreflightStatus::Ok,
            badge: "NATIVE X11".to_owned(),
            description: format!("Display session `{display_server}` requires no XWayland workaround."),
            remediation: None,
        },
    }
}

fn check_linux_glibc(glibc: Option<&str>) -> PreflightCheck {
    match glibc {
        Some(ver) => {
            let ok = parse_major_minor(ver).is_some_and(|(maj, min)| (maj, min) >= (2, 35));
            PreflightCheck {
                id: "glibc".to_owned(),
                label: "GLIBC Floor".to_owned(),
                status: if ok {
                    PreflightStatus::Ok
                } else {
                    PreflightStatus::Warn
                },
                badge: format!("v{ver}"),
                description: if ok {
                    format!("Detected GNU libc {ver}.")
                } else {
                    format!(
                        "Detected GNU libc {ver} (prebuilt shells target modern glibc >= 2.35)."
                    )
                },
                remediation: if ok {
                    None
                } else {
                    Some(
                        "Upgrade distro runtime or build native plug-in shells from source."
                            .to_owned(),
                    )
                },
            }
        }
        None => PreflightCheck {
            id: "glibc".to_owned(),
            label: "GLIBC Floor".to_owned(),
            status: PreflightStatus::Ok,
            badge: "UNKNOWN".to_owned(),
            description: "Could not parse ldd version; continuing.".to_owned(),
            remediation: None,
        },
    }
}

fn check_windows_webview2() -> PreflightCheck {
    let mut found = false;
    for env_key in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(env_key) {
            let candidate = PathBuf::from(base)
                .join("Microsoft")
                .join("EdgeWebView")
                .join("Application");
            if candidate.is_dir() {
                found = true;
                break;
            }
        }
    }
    if found {
        PreflightCheck {
            id: "webview2".to_owned(),
            label: "Microsoft Edge WebView2".to_owned(),
            status: PreflightStatus::Ok,
            badge: "FOUND".to_owned(),
            description: "Edge WebView2 Runtime is installed.".to_owned(),
            remediation: None,
        }
    } else {
        PreflightCheck {
            id: "webview2".to_owned(),
            label: "Microsoft Edge WebView2".to_owned(),
            status: PreflightStatus::Warn,
            badge: "MISSING".to_owned(),
            description:
                "WebView2 Runtime not detected in standard folders (zero-WebView fallback UI still works)."
                    .to_owned(),
            remediation: Some(
                "Install the Microsoft Edge WebView2 Evergreen Runtime for full HTML plug-in UIs."
                    .to_owned(),
            ),
        }
    }
}

fn check_macos_webkit() -> PreflightCheck {
    let exists = Path::new("/System/Library/Frameworks/WebKit.framework").exists();
    PreflightCheck {
        id: "webkit-macos".to_owned(),
        label: "macOS WebKit Framework".to_owned(),
        status: if exists {
            PreflightStatus::Ok
        } else {
            PreflightStatus::Warn
        },
        badge: if exists { "FOUND" } else { "UNKNOWN" }.to_owned(),
        description: if exists {
            "System WebKit.framework is available.".to_owned()
        } else {
            "System WebKit.framework not found at default path.".to_owned()
        },
        remediation: None,
    }
}

fn probe_shared_lib(soname: &str) -> bool {
    if let Ok(ld_path) = std::env::var("LD_LIBRARY_PATH") {
        for dir in ld_path.split(':') {
            if !dir.is_empty() && Path::new(dir).join(soname).exists() {
                return true;
            }
        }
    }
    let standard_dirs = [
        "/usr/lib",
        "/usr/lib64",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/lib",
        "/lib64",
        "/lib/x86_64-linux-gnu",
        "/run/current-system/sw/lib",
    ];
    for dir in standard_dirs {
        if Path::new(dir).join(soname).exists() {
            return true;
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = std::process::Command::new("ldconfig").arg("-p").output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains(soname) {
                return true;
            }
        }
    }
    false
}

fn detect_distro() -> (String, bool) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = fs::read_to_string("/etc/os-release") {
            let mut pretty = String::new();
            let mut id = String::new();
            for line in content.lines() {
                if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
                    pretty = val.trim().trim_matches('"').to_owned();
                } else if let Some(val) = line.strip_prefix("ID=") {
                    id = val.trim().trim_matches('"').to_ascii_lowercase();
                }
            }
            let is_nixos = id == "nixos" || pretty.to_ascii_lowercase().contains("nixos");
            return (if pretty.is_empty() { id } else { pretty }, is_nixos);
        }
        ("Linux".to_owned(), false)
    }
    #[cfg(target_os = "macos")]
    {
        ("macOS".to_owned(), false)
    }
    #[cfg(target_os = "windows")]
    {
        ("Windows".to_owned(), false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        (std::env::consts::OS.to_owned(), false)
    }
}

fn detect_display_server() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(session) = std::env::var("XDG_SESSION_TYPE") {
            let lower = session.trim().to_ascii_lowercase();
            if lower == "wayland" || lower == "x11" {
                return lower;
            }
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            return "wayland".to_owned();
        }
        if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
            return "x11".to_owned();
        }
        "headless".to_owned()
    }
    #[cfg(target_os = "macos")]
    {
        "cocoa".to_owned()
    }
    #[cfg(target_os = "windows")]
    {
        "win32".to_owned()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        "unknown".to_owned()
    }
}

fn detect_glibc_version() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let out = std::process::Command::new("ldd")
            .arg("--version")
            .output()
            .ok()?;
        let first = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()?
            .to_owned();
        let token = first.split_whitespace().last()?;
        if parse_major_minor(token).is_some() {
            return Some(token.to_owned());
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn parse_major_minor(ver: &str) -> Option<(u32, u32)> {
    let mut parts = ver.trim().split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    Some((major, minor))
}
