fn main() {
    println!("cargo:rerun-if-changed=src/macos_nsview.mm");
    #[cfg(target_os = "macos")]
    {
        cc::Build::new()
            .cpp(true)
            .file("src/macos_nsview.mm")
            .flag("-fobjc-arc")
            .flag("-std=c++17")
            .compile("manifold_native_gui_macos");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
