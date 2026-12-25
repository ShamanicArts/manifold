use std::sync::Arc;
use std::sync::atomic::Ordering;

use manifold_native::project::NativeProject;
use manifold_project_js::worker::WorkerResult;
use manifold_project_js::{HostCommand, HostCommandKind};

use crate::{GraphHost, InstalledScript, ScriptEditKind};

impl<E> GraphHost<E> {
    pub fn adopt_script_controls(&self, script: &InstalledScript) -> Option<()> {
        let authored = script.worker.published_project().ok()?;
        let _control = self.control.lock().ok()?;
        let published = self.published_state_bytes()?;
        let merged = Arc::new(
            manifold_project_js::publication::merge_published_controls(&published, &authored)
                .ok()?,
        );
        let mut state = self.state.lock().ok()?;
        let mut publication = self.publication.lock().ok()?;
        if !publication.staged.is_empty() {
            return None;
        }
        publication.committed.bytes = Arc::clone(&merged);
        *state = merged;
        Some(())
    }

    pub fn dispatch_script_command(
        &self,
        script: &mut InstalledScript,
        command: HostCommand,
        require_active_route: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> Result<u64, &'static str> {
        let (generation, kind) = match command.kind {
            HostCommandKind::Event { event } => {
                let Some(generation) = self.request_script_event(event) else {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Script event admission rejected");
                };
                (generation, ScriptEditKind::Event)
            }
            HostCommandKind::ParameterBatch { edits } => {
                let Some(generation) = self.request_live_parameter_batch(&edits) else {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Script parameter batch rejected");
                };
                (generation, ScriptEditKind::Parameter)
            }
            HostCommandKind::ReplaceGraph { document } => {
                if !replace_graph(document, &script.parameter_baseline) {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Graph publication rejected");
                }
                (
                    self.next_generation.load(Ordering::Acquire) - 1,
                    ScriptEditKind::Graph,
                )
            }
            HostCommandKind::Metadata { document } => {
                let merged = self.published_state_bytes().and_then(|published| {
                    manifold_project_js::publication::merge_published_metadata_with_registry(
                        &published,
                        &document,
                        &self.registry,
                    )
                    .ok()
                });
                let Some(merged) = merged else {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Metadata edit changed the sounding graph");
                };
                let Ok(_control) = self.control.lock() else {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Control unavailable");
                };
                let (Ok(mut state), Ok(mut publication)) =
                    (self.state.lock(), self.publication.lock())
                else {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Metadata state unavailable");
                };
                if !publication.staged.is_empty() {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Metadata edit overlaps a pending graph");
                }
                let merged = Arc::new(merged);
                publication.committed.bytes = Arc::clone(&merged);
                *state = merged;
                (
                    self.published_generation.load(Ordering::Acquire),
                    ScriptEditKind::Graph,
                )
            }
            HostCommandKind::Route {
                to,
                input_port,
                from,
                output_port,
            } => {
                let source = (from != 0).then_some((from, output_port as usize));
                let Some(generation) =
                    self.request_live_route_with(require_active_route, |current, rate, frames| {
                        NativeProject::stage_live_route_ports_from_document_with_registry(
                            current,
                            to,
                            input_port as usize,
                            source,
                            rate,
                            frames,
                            &self.registry,
                        )
                    })
                else {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Live route rejected");
                };
                (generation, ScriptEditKind::Route)
            }
            HostCommandKind::Parameter { node, id, value } => {
                let Some(generation) = self.request_live_parameter(node, id, value) else {
                    let _ = script.worker.acknowledge(command.id, false);
                    return Err("Live parameter rejected");
                };
                (generation, ScriptEditKind::Parameter)
            }
        };
        script.in_flight = Some((command.id, generation, kind));
        Ok(generation)
    }

    pub fn scripted_call(
        &self,
        method: &str,
        args: Vec<serde_json::Value>,
        require_active_route: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> Result<u64, &'static str> {
        let Ok(mut installed) = self.script.lock() else {
            return Err("script unavailable");
        };
        let Some(script) = installed.as_mut() else {
            return Err("no project package loaded");
        };
        if self.published_generation.load(Ordering::Acquire) < script.ready_generation
            || script.in_flight.is_some()
        {
            return Err("scripted graph publication pending");
        }
        let published = self
            .published_state_bytes()
            .ok_or("published graph unavailable")?;
        let WorkerResult::Project(baseline) = script
            .worker
            .synchronize_parameters(&published)
            .map_err(|_| "project script could not adopt published parameters")?
        else {
            return Err("project script submitted work while adopting parameters");
        };
        script.parameter_baseline = baseline;
        match script
            .worker
            .call(method, args)
            .map_err(|_| "project script rejected control")?
        {
            WorkerResult::Command(command) => {
                let generation = self.dispatch_script_command(
                    script,
                    command,
                    require_active_route,
                    replace_graph,
                )?;
                script.call_generation = Some(generation);
                script.last_completed = None;
                Ok(generation)
            }
            WorkerResult::Project(_) => {
                self.adopt_script_controls(script)
                    .ok_or("No-op script state rejected")?;
                let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
                script.call_generation = Some(generation);
                script.last_completed = Some((generation, true));
                Ok(generation)
            }
        }
    }

    pub fn scripted_set_path(
        &self,
        path: &str,
        value: f64,
        require_active_route: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> Result<u64, &'static str> {
        if !value.is_finite() {
            return Err("non-finite project control");
        }
        self.scripted_call(
            "set",
            vec![
                serde_json::Value::from(path),
                serde_json::Value::from(value),
            ],
            require_active_route,
            replace_graph,
        )
    }

    pub fn scripted_finish(
        &self,
        require_active_route: bool,
        settle_route_when_inactive: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> Option<bool> {
        let mut installed = self.script.lock().ok()?;
        let script = installed.as_mut()?;
        let (id, generation, kind) = script.in_flight?;
        let accepted = match kind {
            ScriptEditKind::Event => self.live_events.status(generation)?,
            ScriptEditKind::Route => {
                self.live_route_status(generation, settle_route_when_inactive)?
            }
            ScriptEditKind::Parameter => self.live_parameter_status(generation)?,
            ScriptEditKind::Graph => {
                if self.published_generation.load(Ordering::Acquire) < generation {
                    return None;
                }
                true
            }
        };
        script.in_flight = None;
        let call_generation = script.call_generation.unwrap_or(generation);
        let reply = script.worker.acknowledge(id, accepted);
        if self.adopt_script_controls(script).is_none() {
            script.last_completed = Some((call_generation, false));
            return Some(false);
        }
        match reply {
            Ok(WorkerResult::Project(_)) => {
                script.last_completed = Some((call_generation, accepted));
                Some(accepted)
            }
            Ok(WorkerResult::Command(command)) => {
                if self
                    .dispatch_script_command(script, command, require_active_route, replace_graph)
                    .is_ok()
                {
                    None
                } else {
                    script.last_completed = Some((call_generation, false));
                    Some(false)
                }
            }
            Err(_) => {
                script.last_completed = Some((call_generation, false));
                Some(false)
            }
        }
    }

    pub fn has_creator(&self) -> bool {
        self.script
            .lock()
            .ok()
            .and_then(|script| {
                script.as_ref().and_then(|script| {
                    let pkg = script.package.as_ref()?;
                    serde_json::from_slice::<serde_json::Value>(pkg.state())
                        .ok()
                        .map(|project| {
                            project["liveAuthoring"]["format"] == "manifold.live-project"
                        })
                })
            })
            .unwrap_or(false)
    }

    pub fn creator_presentation(
        &self,
        require_active_route: bool,
        settle_route_when_inactive: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> Option<serde_json::Value> {
        self.scripted_finish(
            require_active_route,
            settle_route_when_inactive,
            replace_graph,
        );
        let installed = self.script.lock().ok()?;
        let script = installed.as_ref()?;
        if script.in_flight.is_some()
            || self.published_generation.load(Ordering::Acquire) < script.ready_generation
        {
            return None;
        }
        let published = self.published_state_bytes()?;
        script.worker.synchronize_parameters(&published).ok()?;
        let mut presentation = script.worker.presentation().ok()?;
        presentation["product"] = serde_json::json!({
            "name": self.product.name,
            "id": self.product.id
        });
        presentation["analysis"] = serde_json::json!({
            "rms": f32::from_bits(self.output_rms.load(Ordering::Relaxed))
        });
        if let Some(spectrum) = self.output_spectrum.snapshot() {
            presentation["analysis"]["bands"] = serde_json::json!(spectrum.bands);
            presentation["analysis"]["peakHz"] = serde_json::json!(spectrum.peak_hz);
            presentation["analysis"]["sampleRate"] = serde_json::json!(spectrum.sample_rate);
        }
        Some(presentation)
    }

    pub fn scripted_status(
        &self,
        generation: u64,
        require_active_route: bool,
        settle_route_when_inactive: bool,
        retire_on_poll: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> u8 {
        self.scripted_finish(
            require_active_route,
            settle_route_when_inactive,
            replace_graph,
        );
        if retire_on_poll {
            self.retire_old();
        }
        let Ok(installed) = self.script.lock() else {
            return 2;
        };
        let Some(script) = installed.as_ref() else {
            return 2;
        };
        if let Some((completed, accepted)) = script.last_completed
            && completed == generation
        {
            return if accepted { 1 } else { 2 };
        }
        if script.in_flight.is_some() && script.call_generation == Some(generation) {
            0
        } else {
            2
        }
    }

    pub fn host_state_bytes(
        &self,
        require_active_route: bool,
        settle_route_when_inactive: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> Option<Vec<u8>> {
        self.host_state_bytes_with_program(
            require_active_route,
            settle_route_when_inactive,
            replace_graph,
        )
        .map(|(bytes, _)| bytes)
    }

    /// The program number and graph bytes come from the same committed bank,
    /// even if another runtime is published while the package is serialized.
    pub fn host_state_bytes_with_program(
        &self,
        require_active_route: bool,
        settle_route_when_inactive: bool,
        replace_graph: &impl Fn(Vec<u8>, &[u8]) -> bool,
    ) -> Option<(Vec<u8>, u32)> {
        self.scripted_finish(
            require_active_route,
            settle_route_when_inactive,
            replace_graph,
        );
        let ((graph, committed_package), program) = self.published_snapshot_with_program()?;
        let bytes = match committed_package {
            Some(package) => package.save_with_state(&graph).ok()?,
            None => graph,
        };
        Some((bytes, program))
    }
}
