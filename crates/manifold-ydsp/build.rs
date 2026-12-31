use std::env;
use std::path::PathBuf;
use std::process::Command;

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|err| panic!("Cannot run {command:?}: {err}"));
    assert!(status.success(), "{command:?} failed with {status}");
}

fn main() {
    if env::var_os("CARGO_FEATURE_NATIVE_JIT").is_none() {
        return;
    }
    println!("cargo:rerun-if-env-changed=YDSP_SOURCE_DIR");
    println!("cargo:rerun-if-changed=cpp");
    let source = env::var_os("YDSP_SOURCE_DIR")
        .and_then(|path| PathBuf::from(path).canonicalize().ok())
        .filter(|path| path.join("modules/yup_dsp_jit/yup_dsp_jit.h").is_file())
        .expect(
            "native-jit requires YDSP_SOURCE_DIR=/path/to/kunitoki/yup with modules/yup_dsp_jit",
        );
    for dir in ["cmake", "modules", "thirdparty"] {
        println!("cargo:rerun-if-changed={}", source.join(dir).display());
    }
    let build = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("ydsp-build");
    let mut configure = Command::new("cmake");
    configure
        .args(["-S", "cpp", "-B"])
        .arg(&build)
        .arg(format!("-DYDSP_SOURCE_DIR={}", source.display()))
        .arg("-DCMAKE_BUILD_TYPE=Release");
    if !build.join("CMakeCache.txt").exists()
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
    println!(
        "cargo:rustc-link-search=native={}",
        build.join("lib").display()
    );
    println!("cargo:rustc-link-lib=static=manifold_ydsp_shim");
    match env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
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
        os => panic!("native-jit does not support {os}"),
    }
}
