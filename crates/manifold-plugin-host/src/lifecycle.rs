use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use manifold_native::parameters::normalized_host_values;
use manifold_native::project::NativeProject;

use crate::{GraphHost, GraphRuntime};

impl<E> GraphHost<E> {
    pub fn publish_snapshot(&self, runtime: &GraphRuntime<E>) {
        self.publish_snapshot_with_program(runtime, None);
    }

    /// Commit a successful factory selection and its slot values together.
    pub fn publish_snapshot_with_program(&self, runtime: &GraphRuntime<E>, program: Option<u32>) {
        let parameters = runtime.prepared.processor.host_parameters();
        let physical = runtime.prepared.processor.current_parameter_values();
        let values = runtime.slot_indices.iter().map(|(&slot, index)| {
            (
                slot,
                index
                    .and_then(|index| parameters[index].to_normalized(physical[index]))
                    .unwrap_or_else(|| runtime.values.read_slot(slot)),
            )
        });
        runtime.values.write_slots_and_program(values, program);
    }

    pub fn retire_old(&self) {
        while let Some(pointer) = self.retired.pop() {
            unsafe { drop(Box::from_raw(pointer as *mut GraphRuntime<E>)) };
        }
    }

    pub fn publish_pending(
        &self,
        blocked: bool,
        on_snapshot: impl FnOnce(&GraphRuntime<E>),
        on_retire: impl FnOnce(),
    ) {
        if blocked || self.retired.is_full() {
            return;
        }
        let next = self.pending.swap(null_mut(), Ordering::AcqRel);
        if next.is_null() {
            return;
        }
        let current = self.current.load(Ordering::Acquire);
        if !current.is_null()
            && !unsafe {
                (*next)
                    .prepared
                    .live_history_ready_from(&(*current).prepared)
                    && (*current)
                        .capture_worker
                        .as_ref()
                        .is_none_or(|worker| worker.try_retire())
            }
        {
            if self
                .pending
                .compare_exchange(null_mut(), next, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                let pushed = self.retired.push(next as usize);
                debug_assert!(pushed.is_ok());
                on_retire();
            }
            return;
        }
        let old = self.current.swap(next, Ordering::AcqRel);
        if !old.is_null() {
            unsafe {
                (*next).prepared.adopt_live_replacement_from(
                    &mut (*old).prepared,
                    (*next).preserve_capture_history,
                );
            }
        }
        let next_ref = unsafe { &*next };
        self.record_published_runtime_meta(next_ref);
        self.publish_snapshot(next_ref);
        on_snapshot(next_ref);
        self.network.mark_graph_swapped();
        self.published_generation
            .store(next_ref.generation, Ordering::Release);
        if !old.is_null() {
            let pushed = self.retired.push(old as usize);
            debug_assert!(pushed.is_ok());
            on_retire();
        }
    }

    /// Stop processing while caller holds `self.control`, preserve stopped loop takes,
    /// retire active/pending runtimes, and settle any staged snapshot onto committed state.
    pub fn deactivate_locked(&self, on_snapshot: impl Fn(&GraphRuntime<E>)) {
        self.recover_rejected_live_edits();
        self.active.store(false, Ordering::Release);
        self.processing.store(false, Ordering::Release);
        self.runtime_meta.clear();
        self.live_routes.cancel_pending();
        let pending_parameter = self.live_parameters.cancel_pending_generation();
        self.live_events.cancel_pending();
        self.bar_clock.clear();

        let current = self.current.load(Ordering::Acquire);
        let pending = self.pending.load(Ordering::Acquire);
        let mut pending_loop_state = None;
        if !current.is_null() && !pending.is_null() {
            unsafe {
                (*current).prepared.cancel_capture_staging_for_host_stop();
                (*pending).prepared.cancel_capture_staging_for_host_stop();
                (*pending).prepared.adopt_live_replacement_from(
                    &mut (*current).prepared,
                    (*pending).preserve_capture_history,
                );
                if (*pending).prepared.has_prepared_loops()
                    && (*pending).prepared.finish_recording_loops_for_host_stop()
                {
                    pending_loop_state = (*pending)
                        .prepared
                        .save_state()
                        .ok()
                        .map(|bytes| ((*pending).generation, bytes));
                }
            }
            let pending_ref = unsafe { &*pending };
            self.publish_snapshot(pending_ref);
            on_snapshot(pending_ref);
        }
        let loop_state = if !current.is_null() && self.pending.load(Ordering::Acquire).is_null() {
            let prepared = unsafe { &mut (*current).prepared };
            let saved = if prepared.has_prepared_loops()
                && prepared.finish_recording_loops_for_host_stop()
            {
                prepared.save_state().ok()
            } else {
                None
            };
            let current_ref = unsafe { &*current };
            self.publish_snapshot(current_ref);
            on_snapshot(current_ref);
            saved
        } else {
            None
        };
        if let Ok(mut window) = self.capture_window.lock() {
            *window = None;
        }
        if let Ok(mut result) = self.capture_result.lock() {
            *result = None;
        }
        for pointer in [&self.current, &self.pending] {
            let old = pointer.swap(null_mut(), Ordering::AcqRel);
            if !old.is_null() {
                unsafe { drop(Box::from_raw(old)) };
            }
        }
        self.retire_old();
        self.network.set_audio_active(false);

        let mut had_staged = false;
        let mut staged_state = None;
        if let Ok(mut publication) = self.publication.lock() {
            had_staged = !publication.staged.is_empty();
            if let Some((generation, mut snapshot)) = publication.staged.pop() {
                if let Some((saved_generation, bytes)) = pending_loop_state.take()
                    && saved_generation == generation
                {
                    snapshot.bytes = Arc::new(bytes);
                }
                let live_edit = publication.route_generation == Some(generation)
                    || publication.parameter_generation == Some(generation);
                let merge = if live_edit {
                    loop_state.as_ref().map(|live| {
                        NativeProject::merge_route_loop_state_with_registry(
                            snapshot.bytes.as_slice(),
                            live,
                            &self.registry,
                        )
                    })
                } else {
                    None
                };
                let merged = match merge {
                    Some(Ok(bytes)) => {
                        snapshot.bytes = Arc::new(bytes);
                        true
                    }
                    Some(Err(_)) => false,
                    None => true,
                };
                if merged {
                    if (pending_parameter == Some(generation)
                        || (publication.parameter_generation == Some(generation)
                            && self.live_parameters.accepted() != generation))
                        && let Ok(project) = self.parse_project(snapshot.bytes.as_slice())
                    {
                        let descriptors = self.slots_for(&project);
                        snapshot
                            .values
                            .write_slots(normalized_host_values(&descriptors));
                    }
                    staged_state = Some(Arc::clone(&snapshot.bytes));
                    publication.committed = snapshot;
                    self.published_generation
                        .store(generation, Ordering::Release);
                } else if let Some(live) = loop_state.as_ref() {
                    let bytes = Arc::new(live.clone());
                    staged_state = Some(Arc::clone(&bytes));
                    publication.committed.bytes = bytes;
                }
                publication.staged.clear();
                publication.route_generation = None;
                publication.parameter_generation = None;
            }
            publication.committed.loop_cache = None;
            publication.committed.capture_mailbox = None;
        }
        if let Some(bytes) = staged_state {
            if let Ok(mut state) = self.state.lock() {
                *state = bytes;
            }
        } else if !had_staged && let Some(bytes) = loop_state {
            let bytes = Arc::new(bytes);
            if let Ok(mut state) = self.state.lock()
                && let Ok(mut publication) = self.publication.lock()
            {
                *state = Arc::clone(&bytes);
                publication.committed.bytes = bytes;
            }
        }
    }
}
