fn main() {
    println!("cargo:rerun-if-changed=src/macos_nsview.mm");
    #[cfg(target_os = "macos")]
    {
        let mut build = cc::Build::new();
        build
            .cpp(true)
            .file("src/macos_nsview.mm")
            .flag("-fobjc-arc")
            .flag("-std=c++17");
        if std::env::var_os("MACOSX_DEPLOYMENT_TARGET").is_none() {
            build.flag("-mmacosx-version-min=12.0");
        }
        build.compile("manifold_native_gui_macos");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
