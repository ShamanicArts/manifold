use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-env-changed=CARGO_HOME");
    let lock_path = manifest_dir.join("../../Cargo.lock");
    if lock_path.exists() {
        println!("cargo:rerun-if-changed={}", lock_path.display());
    }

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

    // 4. Exact locked psychoscript package version + checksum from `../../Cargo.lock` when NOT
    //    inside any Cargo cache (including custom `CARGO_HOME`) and when `../../Cargo.lock` has a
    //    single unambiguous `psychoscript` package.
    //
    //    Note: Cargo only sets `CARGO_PRIMARY_PACKAGE` when invoking `rustc` (not `build.rs`), so
    //    `src/lib.rs` combines this build-script signal with
    //    `option_env!("CARGO_PRIMARY_PACKAGE").is_some()` so external path/git/registry consumers
    //    (even when pointing into an intact sibling Manifold checkout) always observe
    //    `vm_identity_verified == false` and fail closed by default unless they supply an explicit
    //    verified host build identity via `save_session_state_with_host_identity` /
    //    `load_with_session_state_with_host_identity`.
    let in_cargo_cache = is_external_cargo_cache(&manifest_dir);
    let (vm_identity, vm_verified) = if !in_cargo_cache {
        match parse_psychoscript_lock(&lock_path) {
            Some(id) => (id, true),
            None => ("unverified-external-consumer".into(), false),
        }
    } else {
        ("unverified-external-consumer".into(), false)
    };
    println!("cargo:rustc-env=MANIFOLD_PSYCHOSCRIPT_IDENTITY={vm_identity}");
    println!(
        "cargo:rustc-env=MANIFOLD_PSYCHOSCRIPT_IDENTITY_VERIFIED={}",
        if vm_verified { "1" } else { "0" }
    );

    // 5. Deterministic source-tree SHA-256 over Cargo.toml, build.rs, and sorted src/**/* files.
    //    Guarantees a reliable, content-addressed build identity even in source archives where
    //    `.git` metadata is absent.
    let source_sha256 = hash_crate_sources(&manifest_dir);
    println!("cargo:rustc-env=MANIFOLD_BUILD_SOURCE_SHA256={source_sha256}");

    // 6. VCS revision with explicit `cargo:rerun-if-changed` on `.git/HEAD`, active branch ref,
    //    and `packed-refs` so incremental revision-only commits refresh the build fingerprint.
    //    When Git metadata is absent (source archives / packaged tarballs), binds cleanly to
    //    `archive:<source_sha256>`.
    let vcs_rev = resolve_and_watch_git_rev(&manifest_dir)
        .map(|sha| format!("git:{sha}"))
        .unwrap_or_else(|| format!("archive:{source_sha256}"));
    println!("cargo:rustc-env=MANIFOLD_BUILD_VCS_REV={vcs_rev}");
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

fn resolve_and_watch_git_rev(manifest_dir: &Path) -> Option<String> {
    let git_dir = find_git_dir(manifest_dir)?;
    let head_path = git_dir.join("HEAD");
    if !head_path.is_file() {
        return None;
    }
    println!("cargo:rerun-if-changed={}", head_path.display());

    let common_dir = resolve_git_common_dir(&git_dir);
    let head_contents = fs::read_to_string(&head_path).ok()?;
    let trimmed = head_contents.trim();

    if let Some(ref_rel) = trimmed.strip_prefix("ref: ") {
        let ref_rel = ref_rel.trim();
        let direct_ref = git_dir.join(ref_rel);
        let common_ref = common_dir.join(ref_rel);
        println!("cargo:rerun-if-changed={}", direct_ref.display());
        if common_ref != direct_ref {
            println!("cargo:rerun-if-changed={}", common_ref.display());
        }
        let packed_refs = common_dir.join("packed-refs");
        if packed_refs.is_file() {
            println!("cargo:rerun-if-changed={}", packed_refs.display());
        }
        if let Ok(sha) =
            fs::read_to_string(&direct_ref).or_else(|_| fs::read_to_string(&common_ref))
        {
            let sha = sha.trim();
            if !sha.is_empty() {
                return Some(sha.to_owned());
            }
        }
        if let Some(sha) = lookup_packed_ref(&packed_refs, ref_rel) {
            return Some(sha);
        }
    } else if !trimmed.is_empty() {
        return Some(trimmed.to_owned());
    }

    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(manifest_dir)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn find_git_dir(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        let dot_git = dir.join(".git");
        if dot_git.is_dir() {
            return Some(dot_git);
        }
        if dot_git.is_file() {
            let text = fs::read_to_string(&dot_git).ok()?;
            let raw = text.trim().strip_prefix("gitdir:")?.trim();
            let candidate = PathBuf::from(raw);
            return Some(if candidate.is_absolute() {
                candidate
            } else {
                dir.join(candidate)
            });
        }
        cur = dir.parent();
    }
    None
}

fn resolve_git_common_dir(git_dir: &Path) -> PathBuf {
    let common_file = git_dir.join("commondir");
    if let Ok(raw) = fs::read_to_string(&common_file) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            return if path.is_absolute() {
                path
            } else {
                git_dir.join(path)
            };
        }
    }
    git_dir.to_path_buf()
}

fn lookup_packed_ref(packed_refs: &Path, ref_rel: &str) -> Option<String> {
    let text = fs::read_to_string(packed_refs).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        if let Some((sha, name)) = line.split_once(' ')
            && name.trim() == ref_rel
        {
            return Some(sha.trim().to_owned());
        }
    }
    None
}

fn is_external_cargo_cache(manifest_dir: &Path) -> bool {
    let norm = manifest_dir.to_string_lossy().replace('\\', "/");
    if norm.contains("/.cargo/git/")
        || norm.contains("/.cargo/registry/")
        || norm.contains("/git/checkouts/")
        || norm.contains("/git/db/")
        || norm.contains("/registry/src/")
        || norm.contains("/registry/cache/")
    {
        return true;
    }
    let canonical_manifest =
        fs::canonicalize(manifest_dir).unwrap_or_else(|_| manifest_dir.to_path_buf());
    for env_key in ["CARGO_HOME", "HOME", "USERPROFILE"] {
        let Ok(raw) = env::var(env_key) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        let base = if env_key == "CARGO_HOME" {
            PathBuf::from(raw)
        } else {
            PathBuf::from(raw).join(".cargo")
        };
        for sub in ["git", "registry"] {
            let cache_dir = base.join(sub);
            if manifest_dir.starts_with(&cache_dir) {
                return true;
            }
            if let Ok(canonical_cache) = fs::canonicalize(&cache_dir)
                && canonical_manifest.starts_with(&canonical_cache)
            {
                return true;
            }
        }
    }
    false
}

fn parse_psychoscript_lock(lock_path: &Path) -> Option<String> {
    let text = fs::read_to_string(lock_path).ok()?;
    let mut matches = Vec::new();
    let mut in_pkg = false;
    let mut version: Option<String> = None;
    let mut checksum: Option<String> = None;
    let mut source: Option<String> = None;

    let flush = |in_pkg: &mut bool,
                 version: &mut Option<String>,
                 checksum: &mut Option<String>,
                 source: &mut Option<String>,
                 out: &mut Vec<String>| {
        if *in_pkg {
            if let Some(ver) = version.take() {
                let extra = checksum
                    .take()
                    .or_else(|| source.take())
                    .unwrap_or_else(|| "local".into());
                out.push(format!("psychoscript@{ver}#{extra}"));
            }
            *in_pkg = false;
            *checksum = None;
            *source = None;
        }
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            flush(
                &mut in_pkg,
                &mut version,
                &mut checksum,
                &mut source,
                &mut matches,
            );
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
    flush(
        &mut in_pkg,
        &mut version,
        &mut checksum,
        &mut source,
        &mut matches,
    );
    if matches.len() == 1 {
        matches.pop()
    } else {
        None
    }
}
