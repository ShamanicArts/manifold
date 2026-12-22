use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=../../Cargo.lock");

    // 1. Exact compiler version string (`rustc --version`).
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let rustc_version = Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "unknown-rustc".into());
    println!("cargo:rustc-env=MANIFOLD_BUILD_RUSTC_VERSION={rustc_version}");

    // 2. Target triple & build profile.
    let target = env::var("TARGET").unwrap_or_else(|_| "unknown-target".into());
    let profile = env::var("PROFILE").unwrap_or_else(|_| "unknown-profile".into());
    println!("cargo:rustc-env=MANIFOLD_BUILD_TARGET={target}");
    println!("cargo:rustc-env=MANIFOLD_BUILD_PROFILE={profile}");

    // 3. Sorted list of enabled Cargo features on this crate.
    let mut features: Vec<String> = env::vars()
        .filter_map(|(k, _)| {
            k.strip_prefix("CARGO_FEATURE_")
                .map(str::to_ascii_lowercase)
        })
        .collect();
    features.sort();
    let features_csv = features.join(",");
    println!("cargo:rustc-env=MANIFOLD_BUILD_FEATURES={features_csv}");

    // 4. Exact locked psychoscript package version + checksum (when present in workspace Cargo.lock).
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let lock_path = manifest_dir.join("../../Cargo.lock");
    let vm_identity =
        parse_psychoscript_lock(&lock_path).unwrap_or_else(|| "psychoscript-unpinned".into());
    println!("cargo:rustc-env=MANIFOLD_PSYCHOSCRIPT_IDENTITY={vm_identity}");

    // 5. Git build revision (best-effort; falls back cleanly for packaged crate tarballs).
    let git_rev = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .current_dir(&manifest_dir)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "tarball".into());
    println!("cargo:rustc-env=MANIFOLD_BUILD_GIT_REV={git_rev}");
}

fn parse_psychoscript_lock(lock_path: &PathBuf) -> Option<String> {
    let text = fs::read_to_string(lock_path).ok()?;
    let mut in_pkg = false;
    let mut version = None;
    let mut checksum = None;
    let mut source = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            if in_pkg {
                break;
            }
            continue;
        }
        if trimmed == r#"name = "psychoscript""# {
            in_pkg = true;
            continue;
        }
        if !in_pkg {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("version = ") {
            version = Some(rest.trim_matches('"').to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("checksum = ") {
            checksum = Some(rest.trim_matches('"').to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("source = ") {
            source = Some(rest.trim_matches('"').to_owned());
        }
    }
    let ver = version?;
    let extra = checksum.or(source).unwrap_or_else(|| "local".into());
    Some(format!("psychoscript@{ver}#{extra}"))
}
