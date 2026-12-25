use super::{Voice, VoiceStage};

/// Crossings at the start of one output sample. Counts include simultaneous
/// voices and multiple wraps in the same source step. A release tail is audio
/// after the natural end, not another crossing.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SliceBoundaries {
    pub end_forward: u32,
    pub end_reverse: u32,
    pub wrap_forward: u32,
    pub wrap_reverse: u32,
}

impl SliceBoundaries {
    pub(crate) fn lanes(self) -> [f32; 4] {
        [
            self.end_forward as f32,
            self.end_reverse as f32,
            self.wrap_forward as f32,
            self.wrap_reverse as f32,
        ]
    }
}

impl Voice {
    /// Advance once after reading. In both directions a span of N source
    /// frames lasts N steps at unity. The reverse cursor starts on end - 1
    /// and finishes only after start itself has been read.
    pub(super) fn advance_slice(
        &mut self,
        step: f64,
        looping: bool,
        frames: f64,
        next: &mut SliceBoundaries,
    ) {
        let from = self.position;
        let delta = if self.reverse { -step } else { step };
        // Avoid losing a sample on a rational source/output-rate boundary.
        let corrected = delta - self.cursor_error;
        self.position = from + corrected;
        self.cursor_error = (self.position - from) - corrected;
        if matches!(self.stage, VoiceStage::Release | VoiceStage::Choke) {
            if self.position < 0.0 || self.position >= frames {
                self.position = self.position.clamp(0.0, frames - 1.0);
                self.stage = VoiceStage::Idle;
            }
            return;
        }

        let (inside, excess) = if self.reverse {
            (
                from > self.start_frame - 1.0 && from <= self.end_frame - 1.0,
                self.start_frame - 1.0 - self.position,
            )
        } else {
            (
                from >= self.start_frame && from < self.end_frame,
                self.position - self.end_frame,
            )
        };
        let epsilon = 8.0 * f64::EPSILON * frames;
        if excess < -epsilon {
            return;
        }

        // A scrub can leave the head beyond the slice. Re-enter its loop or
        // release it without counting the jump as a natural completion.
        if looping {
            let span = self.end_frame - self.start_frame;
            let extra = ((excess + epsilon) / span).floor();
            let remainder = (excess - extra * span).max(0.0);
            self.position = if self.reverse {
                self.end_frame - 1.0 - remainder
            } else {
                self.start_frame + remainder
            };
            if inside {
                let count = if self.reverse {
                    &mut next.wrap_reverse
                } else {
                    &mut next.wrap_forward
                };
                *count = count.saturating_add((extra as u32).saturating_add(1));
            }
        } else {
            self.stage = VoiceStage::Release;
            if inside {
                if self.reverse {
                    next.end_reverse += 1;
                } else {
                    next.end_forward += 1;
                }
            }
        }
    }
}
