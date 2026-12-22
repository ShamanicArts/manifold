use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");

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
    println!(
        "cargo:rustc-env=MANIFOLD_BUILD_FEATURES={}",
        features.join(",")
    );

    // 4. Deterministic crate-local source SHA-256 over Cargo.toml, build.rs, and
    //    sorted src/**/* files. Works identically across git checkouts, path/git
    //    dependencies, crates.io tarballs, and custom CARGO_HOME layouts.
    let source_sha256 = hash_crate_sources(&manifest_dir);
    println!("cargo:rustc-env=MANIFOLD_BUILD_SOURCE_SHA256={source_sha256}");
}

fn hash_crate_sources(manifest_dir: &Path) -> String {
    let mut files = Vec::new();
    for fixed in ["Cargo.toml", "build.rs"] {
        let path = manifest_dir.join(fixed);
        if path.is_file() {
            files.push((fixed.to_owned(), path));
        }
    }
    let src_dir = manifest_dir.join("src");
    if src_dir.is_dir() {
        println!("cargo:rerun-if-changed={}", src_dir.display());
        collect_files_sorted(&src_dir, manifest_dir, &mut files);
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut hasher = Sha256::new();
    for (rel, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        if let Ok(bytes) = fs::read(path) {
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
        }
        hasher.update(b"\0");
    }
    format!("{:x}", hasher.finalize())
}

fn collect_files_sorted(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            println!("cargo:rerun-if-changed={}", path.display());
            collect_files_sorted(&path, root, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
}
