#[cfg(target_os = "linux")]
fn main() {
    if let Err(error) = manifold_editor::run_linux_editor() {
        eprintln!("Manifold editor: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Manifold editor currently supports Linux X11 only");
    std::process::exit(1);
}
