use std::env;
use std::path::PathBuf;
use std::process::Command;

const PINNED_YUP_REPO: &str = "https://github.com/kunitoki/yup.git";
const PINNED_YUP_REV: &str = "9397caf2e231b005dd5a1fa79bd426a089fd0f03";

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|err| panic!("Cannot run {command:?}: {err}"));
    assert!(status.success(), "{command:?} failed with {status}");
}

/// Strip Windows extended-length `\\?\` UNC prefix from `canonicalize()` so
/// CMake and MSBuild `.vcxproj` include paths resolve cleanly on MSVC runners.
fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path
    }
}

fn resolve_yup_source(out_dir: &std::path::Path) -> PathBuf {
    if let Some(raw) = env::var_os("YDSP_SOURCE_DIR") {
        let path = strip_verbatim_prefix(
            PathBuf::from(raw)
                .canonicalize()
                .expect("YDSP_SOURCE_DIR path does not exist"),
        );
        assert!(
            path.join("modules/yup_dsp_jit/yup_dsp_jit.h").is_file(),
            "YDSP_SOURCE_DIR={} is missing modules/yup_dsp_jit/yup_dsp_jit.h",
            path.display()
        );
        return path;
    }

    if env::var("YDSP_AUTO_FETCH").ok().as_deref() == Some("1") {
        let checkout = out_dir.join("yup-src");
        if !checkout.join("modules/yup_dsp_jit/yup_dsp_jit.h").is_file() {
            let _ = std::fs::remove_dir_all(&checkout);
            run(Command::new("git").args(["init", "-q"]).arg(&checkout));
            run(Command::new("git").current_dir(&checkout).args([
                "remote",
                "add",
                "origin",
                PINNED_YUP_REPO,
            ]));
            run(Command::new("git").current_dir(&checkout).args([
                "fetch",
                "--depth",
                "1",
                "origin",
                PINNED_YUP_REV,
            ]));
            run(Command::new("git")
                .current_dir(&checkout)
                .args(["checkout", "-q", "FETCH_HEAD"]));
        }
        return checkout;
    }

    panic!(
        "native-jit requires YDSP_SOURCE_DIR=/path/to/kunitoki/yup (or YDSP_AUTO_FETCH=1 to fetch pinned rev {PINNED_YUP_REV} into OUT_DIR)"
    );
}

fn main() {
    if env::var_os("CARGO_FEATURE_NATIVE_JIT").is_none() {
        return;
    }
    println!("cargo:rerun-if-env-changed=YDSP_SOURCE_DIR");
    println!("cargo:rerun-if-env-changed=YDSP_AUTO_FETCH");
    println!("cargo:rerun-if-changed=cpp");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = resolve_yup_source(&out_dir);
    if env::var_os("YDSP_SOURCE_DIR").is_some() {
        for dir in ["cmake", "modules", "thirdparty"] {
            println!("cargo:rerun-if-changed={}", source.join(dir).display());
        }
    }

    let build = out_dir.join("ydsp-build");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let cmake_source = source.to_string_lossy().replace('\\', "/");
    let mut configure = Command::new("cmake");
    configure
        .args(["-S", "cpp", "-B"])
        .arg(&build)
        .arg(format!("-DYDSP_SOURCE_DIR={cmake_source}"))
        .arg("-DCMAKE_CXX_SCAN_FOR_MODULES=OFF")
        .arg("-DCMAKE_BUILD_TYPE=Release");
    if target_os != "windows"
        && !build.join("CMakeCache.txt").exists()
        && Command::new("ninja")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        configure.args(["-G", "Ninja"]);
    }
    run(&mut configure);
    run(Command::new("cmake")
        .arg("--build")
        .arg(&build)
        .args([
            "--config",
            "Release",
            "--target",
            "manifold_ydsp_shim",
            "--parallel",
        ])
        .arg(env::var("NUM_JOBS").unwrap_or_else(|_| "1".into())));

    let lib_dir = build.join("lib");
    let release_lib_dir = lib_dir.join("Release");
    if release_lib_dir.is_dir() {
        println!(
            "cargo:rustc-link-search=native={}",
            release_lib_dir.display()
        );
    }
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=manifold_ydsp_shim");

    match target_os.as_str() {
        "linux" => {
            for lib in ["stdc++", "pthread", "dl", "m", "rt"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        "macos" => {
            println!("cargo:rustc-link-lib=c++");
            for framework in ["Foundation", "Cocoa", "IOKit", "Security", "Accelerate"] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
        }
        "windows" => {
            for lib in [
                "user32", "ole32", "advapi32", "shell32", "ws2_32", "winmm", "bcrypt", "kernel32",
                "shlwapi", "rpcrt4", "iphlpapi", "dbghelp",
            ] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        os => panic!("native-jit does not support {os}"),
    }
}
