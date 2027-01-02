use std::sync::Arc;

use manifold_installer_core::GenericVendorAdapter;

fn main() {
    let mut args = Vec::new();
    for raw in std::env::args_os().skip(1) {
        match raw.into_string() {
            Ok(s) => args.push(s),
            Err(_) => {
                eprintln!("error: command-line argument contains non-UTF-8 bytes");
                std::process::exit(1);
            }
        }
    }

    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "Manifold Plug-In Installer Host (MIT core)\n\n\
             USAGE:\n\
               manifold-installer-host [OPTIONS]\n\
               manifold-installer-host --headless <preflight|purge|manifest|install|diag|package> [OPTIONS]\n\n\
             OPTIONS:\n\
               --hub <origin>          Release sync hub origin\n\
               --token <bearer>        Bearer token (or MANIFOLD_HUB_TOKEN)\n\
               --vst3-dir <path>       Override VST3 install directory\n\
               --clap-dir <path>       Override CLAP install directory\n\
               --state-dir <path>      Override installer state directory\n\
               --webview-html <path>   Opt-in WebView UI (falls back to native if unavailable)\n\
               --json                  JSON output in --headless mode\n"
        );
        return;
    }

    let vendor = Arc::new(GenericVendorAdapter);
    if let Err(err) = manifold_installer_host::run_stock_cli(vendor, &args) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
