use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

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

fn resolve_drumform_source() -> PathBuf {
    let Some(raw) = env::var_os("DRUMFORM_CPP_DIR") else {
        panic!(
            "feature `native-ggml` requires DRUMFORM_CPP_DIR=/path/to/betweentwomidnights/drumform.cpp"
        );
    };
    let path = strip_verbatim_prefix(
        PathBuf::from(raw)
            .canonicalize()
            .expect("DRUMFORM_CPP_DIR path does not exist"),
    );
    assert!(
        path.join("include/drumform.h").is_file(),
        "DRUMFORM_CPP_DIR={} is missing include/drumform.h",
        path.display()
    );
    assert!(
        path.join("ggml/CMakeLists.txt").is_file(),
        "DRUMFORM_CPP_DIR={} is missing ggml/CMakeLists.txt (run `git submodule update --init ggml`)",
        path.display()
    );
    path
}

fn has_static_lib(dir: &Path, name: &str) -> bool {
    dir.join(format!("lib{name}.a")).is_file() || dir.join(format!("{name}.lib")).is_file()
}

fn emit_search_dir(dir: &Path, seen: &mut Vec<PathBuf>) {
    if dir.is_dir() && !seen.iter().any(|p| p == dir) {
        println!("cargo:rustc-link-search=native={}", dir.display());
        seen.push(dir.to_path_buf());
    }
}

fn main() {
    if env::var_os("CARGO_FEATURE_NATIVE_GGML").is_none() {
        return;
    }

    println!("cargo:rerun-if-env-changed=DRUMFORM_CPP_DIR");
    println!("cargo:rerun-if-env-changed=NUM_JOBS");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = resolve_drumform_source();
    for entry in ["CMakeLists.txt", "include", "src"] {
        println!("cargo:rerun-if-changed={}", source.join(entry).display());
    }

    let build = out_dir.join("drumform-build");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let vulkan = env::var_os("CARGO_FEATURE_VULKAN").is_some();
    let metal = env::var_os("CARGO_FEATURE_METAL").is_some();
    let cuda = env::var_os("CARGO_FEATURE_CUDA").is_some();

    let mut configure = Command::new("cmake");
    configure
        .arg("-S")
        .arg(&source)
        .arg("-B")
        .arg(&build)
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .arg("-DDRUMFORM_BUILD_TOOLS=OFF")
        .arg("-DGGML_BACKEND_DL=OFF")
        .arg("-DGGML_NATIVE=OFF")
        .arg("-DGGML_OPENMP=OFF")
        .arg("-DCMAKE_POSITION_INDEPENDENT_CODE=ON")
        .arg("-DCMAKE_CXX_VISIBILITY_PRESET=hidden")
        .arg("-DCMAKE_C_VISIBILITY_PRESET=hidden")
        .arg("-DBUILD_SHARED_LIBS=OFF")
        .arg(format!(
            "-DDRUMFORM_VULKAN={}",
            if vulkan { "ON" } else { "OFF" }
        ))
        .arg(format!(
            "-DDRUMFORM_METAL={}",
            if metal { "ON" } else { "OFF" }
        ))
        .arg(format!(
            "-DDRUMFORM_CUDA={}",
            if cuda { "ON" } else { "OFF" }
        ));
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
        configure
            .arg("-DGGML_AVX2=ON")
            .arg("-DGGML_FMA=ON")
            .arg("-DGGML_F16C=ON");
    }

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
            "drumform_core",
            "--parallel",
        ])
        .arg(env::var("NUM_JOBS").unwrap_or_else(|_| "1".into())));

    let candidate_dirs = [
        build.clone(),
        build.join("Release"),
        build.join("ggml/src"),
        build.join("ggml/src/Release"),
        build.join("ggml/src/ggml-vulkan"),
        build.join("ggml/src/ggml-vulkan/Release"),
        build.join("ggml/src/ggml-metal"),
        build.join("ggml/src/ggml-metal/Release"),
        build.join("ggml/src/ggml-cuda"),
        build.join("ggml/src/ggml-cuda/Release"),
        build.join("ggml/src/ggml-blas"),
        build.join("ggml/src/ggml-blas/Release"),
    ];
    let mut search_dirs = Vec::new();
    for dir in &candidate_dirs {
        emit_search_dir(dir, &mut search_dirs);
    }

    println!("cargo:rustc-link-lib=static=drumform_core");
    println!("cargo:rustc-link-lib=static=ggml");
    for optional in [
        "ggml-cpu",
        "ggml-vulkan",
        "ggml-metal",
        "ggml-cuda",
        "ggml-blas",
        "ggml-base",
    ] {
        if search_dirs.iter().any(|dir| has_static_lib(dir, optional)) {
            println!("cargo:rustc-link-lib=static={optional}");
        }
    }

    match target_os.as_str() {
        "linux" => {
            for lib in ["stdc++", "pthread", "dl", "m"] {
                println!("cargo:rustc-link-lib={lib}");
            }
            if vulkan {
                println!("cargo:rustc-link-lib=vulkan");
            }
            if cuda {
                for lib in ["cudart", "cublas", "cuda"] {
                    println!("cargo:rustc-link-lib={lib}");
                }
            }
        }
        "macos" => {
            println!("cargo:rustc-link-lib=c++");
            for framework in ["Foundation", "Accelerate"] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
            if metal {
                for framework in ["Metal", "MetalKit", "MetalPerformanceShaders"] {
                    println!("cargo:rustc-link-lib=framework={framework}");
                }
            }
        }
        "windows" => {
            if vulkan {
                println!("cargo:rustc-link-lib=vulkan-1");
            }
            if cuda {
                for lib in ["cudart", "cublas", "cuda"] {
                    println!("cargo:rustc-link-lib={lib}");
                }
            }
        }
        os => panic!("native-ggml does not support target_os={os}"),
    }
}
