// Embed the built standard Manifold web editor renderer when staged in
// `assets/` (included in published crates.io tarballs) or `../../web/dist/editor/`
// (in-repo builds after `npm --prefix web run build:editor`), and generate the
// Windows GNU WebView2 delay-import library when targeting `*-pc-windows-gnu`.
use std::{env, fs, path::PathBuf, process::Command};

const FILES: [(&str, &str); 4] = [
    ("index.html", "INDEX_HTML"),
    ("editor.js", "EDITOR_JS"),
    ("editor.css", "EDITOR_CSS"),
    ("modules.json", "MODULES_JSON"),
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=MANIFOLD_EDITOR_ASSETS_DIR");
    println!("cargo:rerun-if-env-changed=MANIFOLD_EDITOR_REQUIRE_ASSETS");
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    let env_assets = env::var_os("MANIFOLD_EDITOR_ASSETS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let local_assets = manifest_dir.join("assets");
    let workspace_assets = manifest_dir.join("../../web/dist/editor");

    let mut candidates = Vec::with_capacity(3);
    if let Some(dir) = env_assets {
        candidates.push(dir);
    }
    candidates.push(local_assets);
    candidates.push(workspace_assets);

    for dir in &candidates {
        println!("cargo:rerun-if-changed={}", dir.display());
        for (file, _) in FILES {
            println!("cargo:rerun-if-changed={}", dir.join(file).display());
        }
    }

    let source_dir = candidates
        .into_iter()
        .find(|dir| FILES.iter().all(|(file, _)| dir.join(file).is_file()));

    let require_assets = env::var("MANIFOLD_EDITOR_REQUIRE_ASSETS")
        .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false);
    if require_assets && source_dir.is_none() {
        panic!(
            "MANIFOLD_EDITOR_REQUIRE_ASSETS is set, but none of MANIFOLD_EDITOR_ASSETS_DIR, \
             crates/manifold-editor/assets/, or web/dist/editor/ contains all 4 required files \
             (index.html, editor.js, editor.css, modules.json). Run `npm --prefix web run build:editor` \
             or set MANIFOLD_EDITOR_ASSETS_DIR."
        );
    }

    let mut code = String::new();
    if let Some(dir) = source_dir {
        let embedded_dir = out_dir.join("embedded_editor");
        fs::create_dir_all(&embedded_dir).unwrap();
        code.push_str("pub const HAS_EMBEDDED_ASSETS: bool = true;\n");
        for (file, ident) in FILES {
            let bytes = fs::read(dir.join(file)).unwrap();
            fs::write(embedded_dir.join(file), bytes).unwrap();
            code.push_str(&format!(
                "pub const {ident}: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/embedded_editor/{file}\"));\n"
            ));
        }
    } else {
        code.push_str("pub const HAS_EMBEDDED_ASSETS: bool = false;\n");
        for (_, ident) in FILES {
            code.push_str(&format!("pub const {ident}: &[u8] = &[];\n"));
        }
    }
    fs::write(out_dir.join("embedded_assets.rs"), code).unwrap();

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu")
    {
        return;
    }
    // The plug-in's DSP must load before its optional browser runtime. Use a
    // delayed import, then explicitly preload the adjacent loader on UI attach.
    let definition = out_dir.join("webview2.def");
    fs::write(
        &definition,
        "LIBRARY WebView2Loader.dll\nEXPORTS\nCompareBrowserVersions\nCreateCoreWebView2Environment\nCreateCoreWebView2EnvironmentWithOptions\nGetAvailableCoreWebView2BrowserVersionString\nGetAvailableCoreWebView2BrowserVersionStringWithOptions\n",
    )
    .unwrap();
    let tool = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => "x86_64-w64-mingw32-dlltool",
        "x86" => "i686-w64-mingw32-dlltool",
        architecture => panic!("GNU WebView2 delay loading unsupported for {architecture}"),
    };
    let status = Command::new(tool)
        .arg("--input-def")
        .arg(definition)
        .arg("--output-delaylib")
        .arg(out_dir.join("libWebView2Loader.dll.a"))
        .status()
        .expect("MinGW dlltool is required for Windows GNU exports");
    assert!(status.success(), "WebView2 delay import generation failed");
    println!("cargo:rustc-link-search=native={}", out_dir.display());
}
