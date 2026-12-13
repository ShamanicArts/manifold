use std::sync::Arc;
use std::sync::atomic::Ordering;

use manifold_core::events::TimedEvent;
use manifold_native::live_events::EventCommand;
use manifold_native::live_routes::RouteCommand;
use manifold_native::project::{NativeProject, ProjectError, StagedRoute};

use crate::{GraphHost, StateSnapshot};

impl<E> GraphHost<E> {
    pub fn recover_rejected_live_edits(&self) {
        let route = self.live_routes.rejected();
        let parameter = self.live_parameters.rejected();
        if route == 0 && parameter == 0 {
            return;
        }
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Ok(mut publication) = self.publication.lock() else {
            return;
        };
        if route != 0 && publication.route_generation == Some(route) {
            publication.staged.retain(|(id, _)| *id != route);
            publication.route_generation = None;
            *state = Arc::clone(&publication.committed.bytes);
        }
        if parameter != 0 && publication.parameter_generation == Some(parameter) {
            publication.staged.retain(|(id, _)| *id != parameter);
            publication.parameter_generation = None;
            *state = Arc::clone(&publication.committed.bytes);
        }
    }

    pub fn request_live_route(
        &self,
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
        require_active: bool,
    ) -> Option<u64> {
        self.request_live_route_with(require_active, |current, rate, frames| {
            NativeProject::stage_live_route_with_registry(
                current,
                to,
                input,
                from,
                rate,
                frames,
                &self.registry,
            )
        })
    }

    pub fn request_live_route_with(
        &self,
        require_active: bool,
        stage: impl FnOnce(&[u8], f32, usize) -> Result<StagedRoute, ProjectError>,
    ) -> Option<u64> {
        let _control = self.control.lock().ok()?;
        if require_active && !self.active.load(Ordering::Acquire) {
            return None;
        }
        let (rate, frames) = self.configuration.lock().ok()?.as_ref().copied()?;
        if !self.pending.load(Ordering::Acquire).is_null() {
            return None;
        }
        let current = self.published_state_bytes()?;
        let staged = stage(&current, rate, frames).ok()?;
        let mut state = self.state.lock().ok()?;
        let descriptors = self.descriptors.lock().ok()?.clone();
        let bank = Arc::clone(&*self.values.lock().ok()?);
        let mut publication = self.publication.lock().ok()?;
        publication.acknowledge(self.published_generation.load(Ordering::Acquire));
        if publication.has_live_edit()
            || !publication.staged.is_empty()
            || !self.pending.load(Ordering::Acquire).is_null()
        {
            return None;
        }
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let bytes = Arc::new(staged.document);
        let snapshot = StateSnapshot {
            bytes: Arc::clone(&bytes),
            descriptors,
            values: bank,
            loop_cache: publication.committed.loop_cache.clone(),
            capture_mailbox: publication.committed.capture_mailbox.clone(),
            package: publication.committed.package.clone(),
        };
        let command = RouteCommand {
            generation,
            to: staged.to,
            input_port: staged.input_port,
            source: staged.source,
        };
        publication.staged.push((generation, snapshot));
        publication.route_generation = Some(generation);
        if self.live_routes.submit(command).is_err() {
            publication.staged.pop();
            publication.route_generation = None;
            return None;
        }
        *state = bytes;
        Some(generation)
    }

    pub fn live_route_status(&self, generation: u64, settle_when_inactive: bool) -> Option<bool> {
        if settle_when_inactive && !self.active.load(Ordering::Acquire) {
            return Some(self.published_generation.load(Ordering::Acquire) >= generation);
        }
        if self.live_routes.accepted() == generation
            && self.published_generation.load(Ordering::Acquire) >= generation
        {
            Some(true)
        } else if self.live_routes.rejected() == generation {
            Some(false)
        } else {
            None
        }
    }

    pub fn request_live_parameter(&self, node: u32, id: u32, value: f64) -> Option<u64> {
        self.request_live_parameter_batch(&[(node, id, value)])
    }

    pub fn request_live_parameter_batch(&self, edits: &[(u32, u32, f64)]) -> Option<u64> {
        if edits.is_empty() {
            return None;
        }
        let _control = self.control.lock().ok()?;
        if !self.active.load(Ordering::Acquire) || !self.pending.load(Ordering::Acquire).is_null() {
            return None;
        }
        let current = self.published_state_bytes()?;
        let document = NativeProject::stage_live_parameter_batch_with_registry(
            &current,
            edits,
            &self.registry,
        )
        .ok()?;
        let mut state = self.state.lock().ok()?;
        let descriptors = self.descriptors.lock().ok()?.clone();
        let bank = Arc::clone(&*self.values.lock().ok()?);
        let mut publication = self.publication.lock().ok()?;
        publication.acknowledge(self.published_generation.load(Ordering::Acquire));
        if publication.has_live_edit()
            || !publication.staged.is_empty()
            || !self.pending.load(Ordering::Acquire).is_null()
        {
            return None;
        }
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let bytes = Arc::new(document);
        let snapshot = StateSnapshot {
            bytes: Arc::clone(&bytes),
            descriptors,
            values: bank,
            loop_cache: publication.committed.loop_cache.clone(),
            capture_mailbox: publication.committed.capture_mailbox.clone(),
            package: publication.committed.package.clone(),
        };
        publication.staged.push((generation, snapshot));
        publication.parameter_generation = Some(generation);
        if !self.live_parameters.submit_batch(generation, edits) {
            publication.staged.pop();
            publication.parameter_generation = None;
            return None;
        }
        *state = bytes;
        Some(generation)
    }

    pub fn live_parameter_status(&self, generation: u64) -> Option<bool> {
        if !self.active.load(Ordering::Acquire) {
            return Some(self.published_generation.load(Ordering::Acquire) >= generation);
        }
        if self.live_parameters.accepted() == generation
            && self.published_generation.load(Ordering::Acquire) >= generation
        {
            Some(true)
        } else if self.live_parameters.rejected() == generation {
            Some(false)
        } else {
            None
        }
    }

    pub fn request_script_event(&self, event: TimedEvent) -> Option<u64> {
        let _control = self.control.lock().ok()?;
        if !self.active.load(Ordering::Acquire)
            || !self.processing.load(Ordering::Acquire)
            || !self.pending.load(Ordering::Acquire).is_null()
        {
            return None;
        }
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        self.live_events
            .submit(EventCommand { generation, event })
            .then_some(generation)
    }
}
