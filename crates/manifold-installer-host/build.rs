fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/platform/macos_window.m");
        cc::Build::new()
            .file("src/platform/macos_window.m")
            .flag("-fobjc-arc")
            .compile("manifold_installer_host_macos");
        println!("cargo:rustc-link-lib=framework=Cocoa");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
    }
}
