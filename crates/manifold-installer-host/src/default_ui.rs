//! Minimal, utilitarian, brand-neutral default installer UI for generic
//! Manifold SDK consumers.

use std::collections::BTreeSet;
use std::sync::{Arc, mpsc};
use std::thread;

use manifold_installer_core::{
    DiagSwitchStatus, InstallProgress, InstallReport, InstallRequest, InstallerManifest,
    InstallerPort, PluginFormat, PreflightReport, PreflightStatus, TargetOs, VendorAdapter,
};
use manifold_native_gui::egui::{self, Color32, RichText, ScrollArea, Ui};

use crate::host::{NativeInstallerApp, NativeWindowConfig};

enum WorkerMsg {
    Manifest {
        hub_origin: String,
        bearer_token: String,
        result: Box<Result<InstallerManifest, String>>,
    },
    Progress(InstallProgress),
    Done(Result<InstallReport, String>),
}

/// Plain, utilitarian default [`NativeInstallerApp`] shipped with Manifold.
pub struct StockInstallerApp {
    vendor: Arc<dyn VendorAdapter>,
    hub_origin: String,
    bearer_token: String,
    synced_hub_origin: String,
    synced_bearer_token: String,
    manifest: Option<InstallerManifest>,
    preflight: PreflightReport,
    diag_status: DiagSwitchStatus,
    selected_slugs: BTreeSet<String>,
    install_vst3: bool,
    install_clap: bool,
    busy: bool,
    progress: f32,
    status: String,
    log: Vec<String>,
    rx: mpsc::Receiver<WorkerMsg>,
    tx: mpsc::Sender<WorkerMsg>,
    worker_handle: Option<thread::JoinHandle<()>>,
}

impl StockInstallerApp {
    pub fn new(
        vendor: Arc<dyn VendorAdapter>,
        port: Arc<dyn InstallerPort>,
        hub_origin: Option<String>,
        bearer_token: Option<String>,
    ) -> Self {
        let preflight = port.preflight_scan();
        let diag_status = port.diag_kill_switch_status();
        let (tx, rx) = mpsc::channel();
        let status = format!(
            "Ready ({} | VST3: {})",
            preflight.os,
            port.install_paths().vst3_dir.display()
        );
        Self {
            vendor,
            hub_origin: hub_origin.unwrap_or_default(),
            bearer_token: bearer_token.unwrap_or_default(),
            synced_hub_origin: String::new(),
            synced_bearer_token: String::new(),
            manifest: None,
            preflight,
            diag_status,
            selected_slugs: BTreeSet::new(),
            install_vst3: true,
            install_clap: true,
            busy: false,
            progress: 0.0,
            status,
            log: Vec::new(),
            rx,
            tx,
            worker_handle: None,
        }
    }

    fn invalidate_manifest(&mut self) {
        self.manifest = None;
        self.selected_slugs.clear();
        self.synced_hub_origin.clear();
        self.synced_bearer_token.clear();
    }

    fn poll_worker(&mut self, engine: &Arc<dyn InstallerPort>) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::Manifest {
                    hub_origin,
                    bearer_token,
                    result,
                } => match *result {
                    Ok(m) => {
                        self.busy = false;
                        // Accept only if credentials still match what was fetched.
                        if hub_origin == self.hub_origin && bearer_token == self.bearer_token {
                            self.synced_hub_origin = hub_origin;
                            self.synced_bearer_token = bearer_token;
                            self.selected_slugs =
                                m.plugins.iter().map(|p| p.slug.clone()).collect();
                            self.status = format!(
                                "Loaded release {} ({} plug-in(s))",
                                m.release_id,
                                m.plugins.len()
                            );
                            self.log.push(self.status.clone());
                            self.manifest = Some(m);
                        } else {
                            self.invalidate_manifest();
                            self.status = "Credentials changed during sync; sync again.".to_owned();
                        }
                    }
                    Err(err) => {
                        self.busy = false;
                        self.invalidate_manifest();
                        self.status = format!("Sync failed: {err}");
                        self.log.push(self.status.clone());
                    }
                },
                WorkerMsg::Progress(p) => {
                    self.progress = if p.total > 0 {
                        (p.completed as f32 / p.total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    self.status = p.stage.clone();
                    self.log
                        .push(format!("[{}/{}] {}", p.completed, p.total, p.stage));
                }
                WorkerMsg::Done(Ok(rep)) => {
                    self.busy = false;
                    self.progress = 1.0;
                    self.status = format!(
                        "Installed {} artifact(s). Rescan plug-ins in your DAW.",
                        rep.items.len()
                    );
                    self.log.push(self.status.clone());
                    self.preflight = engine.preflight_scan();
                    self.diag_status = engine.diag_kill_switch_status();
                }
                WorkerMsg::Done(Err(err)) => {
                    self.busy = false;
                    self.status = format!("Install failed: {err}");
                    self.log.push(self.status.clone());
                }
            }
        }

        // Reap finished worker threads and recover cleanly if a worker panicked.
        if self.worker_handle.as_ref().is_some_and(|h| h.is_finished())
            && let Some(handle) = self.worker_handle.take()
        {
            let join_res = handle.join();
            if self.busy {
                self.busy = false;
                if join_res.is_err() {
                    self.status = "Worker exited unexpectedly (panic).".to_owned();
                    self.log.push(self.status.clone());
                }
            }
        }
    }

    fn start_sync(&mut self, engine: &Arc<dyn InstallerPort>) {
        if self.busy || self.hub_origin.trim().is_empty() {
            return;
        }
        // Invalidate any previous manifest immediately so failed syncs can never
        // send new credentials to an older release's download URLs.
        self.invalidate_manifest();
        self.busy = true;
        self.status = format!("Fetching manifest from {} ...", self.hub_origin);
        let port = Arc::clone(engine);
        let origin = self.hub_origin.clone();
        let token = self.bearer_token.clone();
        let tx = self.tx.clone();
        match thread::Builder::new()
            .name("installer-sync".to_owned())
            .spawn(move || {
                let res = port
                    .fetch_manifest(&origin, &token, TargetOs::current())
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerMsg::Manifest {
                    hub_origin: origin,
                    bearer_token: token,
                    result: Box::new(res),
                });
            }) {
            Ok(handle) => {
                self.worker_handle = Some(handle);
            }
            Err(err) => {
                self.busy = false;
                self.status = format!("Failed to spawn sync worker: {err}");
                self.log.push(self.status.clone());
            }
        }
    }

    fn start_install(&mut self, engine: &Arc<dyn InstallerPort>) {
        if self.busy {
            return;
        }
        if self.hub_origin != self.synced_hub_origin
            || self.bearer_token != self.synced_bearer_token
        {
            self.invalidate_manifest();
            self.status = "Credentials changed; click Sync before installing.".to_owned();
            return;
        }
        let Some(manifest) = self.manifest.clone() else {
            self.status = "Fetch a manifest before installing.".to_owned();
            return;
        };
        let slugs: Vec<String> = self.selected_slugs.iter().cloned().collect();
        let mut formats = Vec::new();
        if self.install_vst3 {
            formats.push(PluginFormat::Vst3);
        }
        if self.install_clap {
            formats.push(PluginFormat::Clap);
        }
        if slugs.is_empty() || formats.is_empty() {
            self.status = "Select at least one plug-in and format.".to_owned();
            return;
        }
        self.busy = true;
        self.progress = 0.0;
        let req = InstallRequest {
            manifest,
            bearer_token: self.synced_bearer_token.clone(),
            os: TargetOs::current(),
            slugs,
            formats,
        };
        let port = Arc::clone(engine);
        let tx = self.tx.clone();
        match thread::Builder::new()
            .name("installer-apply".to_owned())
            .spawn(move || {
                let tx_p = tx.clone();
                let res = port
                    .install_payloads(&req, &mut |p| {
                        let _ = tx_p.send(WorkerMsg::Progress(p));
                    })
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerMsg::Done(res));
            }) {
            Ok(handle) => {
                self.worker_handle = Some(handle);
            }
            Err(err) => {
                self.busy = false;
                self.status = format!("Failed to spawn install worker: {err}");
                self.log.push(self.status.clone());
            }
        }
    }
}

impl NativeInstallerApp for StockInstallerApp {
    fn window_config(&self) -> NativeWindowConfig {
        NativeWindowConfig::new(self.vendor.product_line(), 640, 420, false)
    }

    fn update(&mut self, ui: &mut Ui, engine: &Arc<dyn InstallerPort>) {
        self.poll_worker(engine);

        egui::CentralPanel::default().show(ui, |ui| {
            // Dedicated header line so long vendor titles never clip the Sync button.
            ui.add(egui::Label::new(RichText::new(self.vendor.product_line()).strong()).truncate());
            ui.horizontal(|ui| {
                ui.label("Hub:");
                let hub_resp = ui.add_enabled(
                    !self.busy,
                    egui::TextEdit::singleline(&mut self.hub_origin)
                        .desired_width(245.0)
                        .hint_text("https://..."),
                );
                ui.label("Token:");
                let tok_resp = ui.add_enabled(
                    !self.busy,
                    egui::TextEdit::singleline(&mut self.bearer_token)
                        .desired_width(200.0)
                        .password(true),
                );
                if hub_resp.changed() || tok_resp.changed() {
                    self.invalidate_manifest();
                }
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Sync"))
                    .clicked()
                {
                    self.start_sync(engine);
                }
            });
            ui.separator();

            ui.horizontal(|ui| {
                ui.checkbox(&mut self.install_vst3, "VST3");
                ui.checkbox(&mut self.install_clap, "CLAP");
                ui.separator();
                let mut diag_on = self.diag_status.enabled;
                if ui.checkbox(&mut diag_on, "Host diagnostics").changed()
                    && let Ok(st) = engine.set_diag_kill_switch(diag_on)
                {
                    self.diag_status = st;
                }
                if !self.preflight.stale_shells.is_empty()
                    && ui
                        .button(format!(
                            "Purge stale ({})",
                            self.preflight.stale_shells.len()
                        ))
                        .clicked()
                {
                    let stale: Vec<_> = self
                        .preflight
                        .stale_shells
                        .iter()
                        .map(|s| s.path.clone())
                        .collect();
                    if let Ok(rep) = engine.purge_stale(&stale) {
                        self.status = format!("Purged {} stale shell(s).", rep.purged.len());
                        self.preflight = engine.preflight_scan();
                    }
                }
            });
            ui.separator();

            ui.columns(2, |cols| {
                cols[0].strong("Plug-Ins");
                ScrollArea::vertical()
                    .id_salt("stock-plugins")
                    .max_height(255.0)
                    .show(&mut cols[0], |ui| {
                        if let Some(m) = &self.manifest {
                            for p in &m.plugins {
                                let mut on = self.selected_slugs.contains(&p.slug);
                                let text = format!("{} ({})", p.name, p.plugin_version);
                                if ui.checkbox(&mut on, text).changed() {
                                    if on {
                                        self.selected_slugs.insert(p.slug.clone());
                                    } else {
                                        self.selected_slugs.remove(&p.slug);
                                    }
                                }
                            }
                        } else {
                            ui.label("Enter a Hub URL and click Sync to list available plug-ins.");
                        }
                    });

                cols[1].strong("System Preflight");
                ScrollArea::vertical()
                    .id_salt("stock-preflight")
                    .max_height(255.0)
                    .show(&mut cols[1], |ui| {
                        for chk in &self.preflight.checks {
                            let color = match chk.status {
                                PreflightStatus::Ok => Color32::from_rgb(90, 210, 130),
                                PreflightStatus::Warn => Color32::from_rgb(240, 185, 60),
                                PreflightStatus::Fail => Color32::from_rgb(235, 90, 80),
                            };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&chk.badge).strong().color(color));
                                ui.label(&chk.label);
                            });
                            ui.small(&chk.description);
                            if let Some(hint) = &chk.remediation {
                                ui.small(RichText::new(hint).color(color));
                            }
                            ui.add_space(4.0);
                        }
                    });
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.add(
                    egui::ProgressBar::new(self.progress)
                        .desired_width(470.0)
                        .text(&self.status),
                );
                let can_install = !self.busy
                    && self.manifest.is_some()
                    && self.hub_origin == self.synced_hub_origin
                    && self.bearer_token == self.synced_bearer_token;
                let label = format!("Install ({})", self.selected_slugs.len());
                if ui
                    .add_enabled(can_install, egui::Button::new(label))
                    .clicked()
                {
                    self.start_install(engine);
                }
            });
        });
    }

    fn on_close(&mut self) {
        // Wait for any in-flight install/sync worker so atomic swaps + state save finish cleanly.
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }
}
