use std::sync::Arc;

use manifold_installer_core::GenericBrandAdapter;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "Manifold Studio Sync Installer (MIT core)\n\n\
             USAGE:\n\
               manifold-installer [OPTIONS]\n\
               manifold-installer --tui [--render-frame] [--kitty-graphics] [OPTIONS]\n\
               manifold-installer --headless <preflight|purge|manifest|inscribe|diag|package> [OPTIONS]\n\
               manifold-installer --render-preview <dir>\n\n\
             OPTIONS:\n\
               --hub <origin>          Studio Sync hub origin\n\
               --token <bearer>        Bearer build token (or MANIFOLD_HUB_TOKEN)\n\
               --vst3-dir <path>       Override VST3 install directory\n\
               --clap-dir <path>       Override CLAP install directory\n\
               --state-dir <path>      Override installer state directory\n\
               --webview-html <path>   Opt-in WebView UI (falls back to native if unavailable)\n\
               --json                  JSON output in --headless mode\n"
        );
        return;
    }

    let brand = Arc::new(GenericBrandAdapter);
    if let Err(err) = manifold_installer::run_cli(brand, &args) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
