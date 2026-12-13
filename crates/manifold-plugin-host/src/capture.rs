use std::sync::Arc;
use std::sync::atomic::Ordering;

use manifold_native::capture_mailbox::CaptureMailbox;
use manifold_native::host_transport::CaptureWindow;
use manifold_native::project::NativeProject;

use crate::GraphHost;

impl<E> GraphHost<E> {
    /// Resolve only the runtime the callback has actually adopted. Snapshots
    /// own the Arc, so control never borrows a raw audio-runtime pointer.
    pub fn capture_mailbox(&self) -> Option<Arc<CaptureMailbox>> {
        let mut publication = self.publication.lock().ok()?;
        publication.acknowledge(self.published_generation.load(Ordering::Acquire));
        publication.committed.capture_mailbox.clone()
    }

    pub fn request_capture(&self, node: u32, frames: usize) -> bool {
        let Ok(result) = self.capture_result.lock() else {
            return false;
        };
        if result.is_some() {
            return false;
        }
        self.capture_mailbox()
            .is_some_and(|mailbox| mailbox.request(node, frames))
    }

    pub fn request_capture_seconds(&self, node: u32, seconds: f64) -> bool {
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        let Some(rate) = self
            .configuration
            .lock()
            .ok()
            .and_then(|value| *value)
            .map(|config| config.0 as f64)
        else {
            return false;
        };
        if !seconds.is_finite() || seconds <= 0.0 {
            return false;
        }
        let Ok(mut window) = self.capture_window.lock() else {
            return false;
        };
        let accepted = self.request_capture(node, (rate * seconds).round() as usize);
        if accepted {
            *window = Some(CaptureWindow::Seconds(seconds));
        }
        accepted
    }

    pub fn request_capture_bars(&self, node: u32, bars: f64) -> bool {
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        let capacity = self
            .capture_mailbox()
            .map_or(0, |mailbox| mailbox.max_frames());
        let Some((frames, timing)) = self.bar_clock.window(bars, capacity) else {
            return false;
        };
        let Ok(mut window) = self.capture_window.lock() else {
            return false;
        };
        let accepted = self.request_capture(node, frames);
        if accepted {
            *window = Some(timing);
        }
        accepted
    }

    pub fn request_capture_free_arm(&self, node: u32) -> bool {
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        let Ok(mut window) = self.capture_window.lock() else {
            return false;
        };
        let Ok(result) = self.capture_result.lock() else {
            return false;
        };
        if result.is_some() {
            return false;
        }
        let accepted = self
            .capture_mailbox()
            .is_some_and(|mailbox| mailbox.arm_free(node));
        if accepted {
            *window = None;
        }
        accepted
    }

    pub fn request_capture_free_stop(&self, node: u32) -> bool {
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        let Ok(mut window) = self.capture_window.lock() else {
            return false;
        };
        let accepted = self
            .capture_mailbox()
            .is_some_and(|mailbox| mailbox.stop_free(node));
        if accepted {
            *window = Some(CaptureWindow::Free);
        }
        accepted
    }

    /// Poll from a control thread, embed completed capture PCM into the current
    /// project document, and invoke `commit(bytes)` while still holding `self.control`.
    /// Returns `None` while the callback has not finished staging or a graph edit is pending.
    pub fn finish_capture(
        &self,
        instrument: u32,
        label: &str,
        state_bytes: impl FnOnce() -> Option<Vec<u8>>,
        commit: impl FnOnce(Vec<u8>) -> bool,
    ) -> Option<bool> {
        let _control = self.control.lock().ok()?;
        let mut request = self.capture_window.lock().ok()?;
        let mut result = self.capture_result.lock().ok()?;
        if result.is_none() {
            match self.capture_mailbox()?.take()? {
                Ok(window) => *result = Some(window),
                Err(_) => return Some(false),
            }
        }
        {
            let mut publication = self.publication.lock().ok()?;
            publication.acknowledge(self.published_generation.load(Ordering::Acquire));
            if !publication.staged.is_empty() {
                return None;
            }
        }
        let window = result.take()?;
        let request = request.take();
        let state = state_bytes()?;
        let rate = self
            .configuration
            .lock()
            .ok()
            .and_then(|value| *value)?
            .0
            .round() as u32;
        let bytes = if let Some(request) = request {
            NativeProject::embed_capture_asset_with_window_and_registry(
                &state,
                window.node,
                instrument,
                window.stereo(),
                rate,
                label,
                request,
                &self.registry,
            )
        } else {
            NativeProject::embed_capture_asset_with_registry(
                &state,
                window.node,
                instrument,
                window.stereo(),
                rate,
                label,
                &self.registry,
            )
        };
        let Ok(bytes) = bytes else {
            return Some(false);
        };
        Some(commit(bytes))
    }
}
