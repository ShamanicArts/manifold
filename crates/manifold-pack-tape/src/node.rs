//! `manifold/tape-deck` graph node over [`TapeDeck`].
//!
//! Resource port:
//! - `receive_resource`: `resource::STEREO_PCM` into slot `track`, with
//!   `meta = [source_rate, bars, gain]`, planar `[left..., right...]` (the deck
//!   does not resample).
//! - `export_resource`:
//!   - `resource::PEAKS` into slot `track` (`0..tracks`) writes track waveform
//!     peak bins (`meta = [bars]`); slot `CAPTURE_STRIPS_SLOT` (`0xFFFF`) writes
//!     the 9-strip compressing retrospective capture plane peaks.
//!   - `resource::STEREO_PCM` into slot `track` exports interleaved stereo PCM
//!     (`meta = [sample_rate, bars, frames]`) starting at frame `offset`.
//!
//! Commands are listed in [`command`].
//! Meters:
//! - `0`: transport position (`0..1`)
//! - `1`: bpm
//! - `2`: playing (`0` / `1`)
//! - `3`: shuffle step (`0..7`)
//! - `4`: flywheel velocity
//! - `5`: first-loop elapsed seconds
//! - `6..10`: track `0..3` bars
//! - `10..14`: track `0..3` RMS
//! - `14..18`: track `0..3` playback position (`0..1`)

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry, resource,
};

use crate::tape_deck::{CAPTURE_STRIP_BARS, CaptureSource, MATRIX_STEPS, TapeDeck};

/// `export_resource` slot for the 9-strip compressing retrospective capture plane.
pub const CAPTURE_STRIPS_SLOT: u32 = 0xFFFF;

/// `apply_command` opcodes and their f32 argument layouts.
pub mod command {
    /// `[]`
    pub const PLAY: u32 = 1;
    /// `[]`
    pub const PAUSE: u32 = 2;
    /// `[bpm, autoplay(0/1)]` — finish a reel load and re-home the transport.
    pub const FINISH_REEL: u32 = 3;
    /// `[track]`
    pub const CLEAR_TRACK: u32 = 4;
    /// `[bpm]`
    pub const CLEAR_ALL: u32 = 5;
    /// `[track]`, or `[-1]` for the external input
    pub const CAPTURE_SOURCE: u32 = 6;
    /// `[]`
    pub const FIRST_LOOP_START: u32 = 7;
    /// `[track, target_bpm]`
    pub const FIRST_LOOP_STOP: u32 = 8;
    /// `[track, bars, overdub(0/1)]`
    pub const COMMIT_BARS: u32 = 9;
    /// `[track, gain]`
    pub const TRACK_GAIN: u32 = 10;
    /// `[]` — engage flywheel scrub.
    pub const SCRUB_START: u32 = 11;
    /// `[velocity]` — update flywheel scrub velocity (`-4..4`).
    pub const SCRUB_VELOCITY: u32 = 12;
    /// `[]` or `[release_velocity]` — release flywheel scrub.
    pub const SCRUB_END: u32 = 13;
    /// `[step_beats]` — Beat Shuffle step size in beats (`0.125..4`).
    pub const MATRIX_STEP_BEATS: u32 = 14;
    /// `[step, shuffle_on, target_step, repeat_on, rev_on, warp_on]`
    pub const MATRIX_CELL: u32 = 15;
    /// `[bpm, tape_linked(0/1)]` — set tempo with optional tape-speed link.
    pub const SET_BPM: u32 = 16;
}

const PARAM_SPEED: u32 = 0;
const PARAM_BPM: u32 = 1;

struct TapeDeckNode {
    deck: TapeDeck,
    speed: f32,
}

fn index(value: f32, count: usize) -> Option<usize> {
    (value.is_finite() && value >= 0.0 && value.fract() == 0.0 && (value as usize) < count)
        .then_some(value as usize)
}

impl CustomNode for TapeDeckNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.deck.process(input, output);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_SPEED => {
                self.speed = value.clamp(-2.0, 2.0);
                self.deck.set_speed(self.speed);
            }
            PARAM_BPM => self.deck.set_bpm(value.clamp(40.0, 240.0), true),
            _ => return false,
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_SPEED => Some(self.speed),
            PARAM_BPM => Some(self.deck.bpm()),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.deck.reset_processing();
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.deck.pos_norm()),
            1 => Some(self.deck.bpm()),
            2 => Some(f32::from(u8::from(self.deck.playing()))),
            3 => Some(self.deck.step_index() as f32),
            4 => Some(self.deck.velocity()),
            5 => Some(self.deck.first_loop_seconds()),
            6..=9 => Some(self.deck.track(band - 6).map_or(0.0, |t| t.bars())),
            10..=13 => Some(self.deck.track(band - 10).map_or(0.0, |t| t.rms())),
            14..=17 => Some(self.deck.track(band - 14).map_or(0.0, |t| t.pos_norm())),
            _ => None,
        }
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        match kind {
            resource::PEAKS => {
                if slot == CAPTURE_STRIPS_SLOT {
                    let strip_count = CAPTURE_STRIP_BARS.len();
                    let bins = data_out.len() / strip_count;
                    if bins == 0 {
                        return Some((0, 0));
                    }
                    let count = bins * strip_count;
                    self.deck.fill_capture_strips(bins, &mut data_out[..count]);
                    return Some((0, count));
                }
                let track = self.deck.track(slot as usize)?;
                let meta_written = if let Some(first) = meta_out.first_mut() {
                    *first = track.bars();
                    1
                } else {
                    0
                };
                track.write_peaks(data_out);
                Some((meta_written, data_out.len()))
            }
            resource::STEREO_PCM => {
                let track = self.deck.track(slot as usize)?;
                let frames = track.len();
                if meta_out.is_empty() && data_out.is_empty() {
                    return Some((3, frames * 2));
                }
                let meta = [self.deck.sample_rate(), track.bars(), frames as f32];
                let meta_written = meta_out.len().min(meta.len());
                meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);
                let start = (offset as usize).min(frames);
                let available = frames.saturating_sub(start);
                let count = available.min(data_out.len() / 2);
                let left = track.left();
                let right = track.right();
                for i in 0..count {
                    data_out[i * 2] = left[start + i];
                    data_out[i * 2 + 1] = right[start + i];
                }
                Some((meta_written, count * 2))
            }
            _ => None,
        }
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        let Some(track) = index(slot as f32, self.deck.track_count()) else {
            return false;
        };
        let [rate, bars, gain] = meta else {
            return false;
        };
        if kind != resource::STEREO_PCM
            || (*rate - self.deck.sample_rate()).abs() > 0.5
            || !data.len().is_multiple_of(2)
            || !bars.is_finite()
            || !gain.is_finite()
        {
            return false;
        }
        let (left, right) = data.split_at(data.len() / 2);
        self.deck
            .load_track(track, left.to_vec(), right.to_vec(), *bars, *gain)
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        let tracks = self.deck.track_count();
        match (opcode, args) {
            (command::PLAY, []) => self.deck.play(),
            (command::PAUSE, []) => self.deck.pause(),
            (command::FINISH_REEL, [bpm, autoplay]) => {
                self.deck.finish_reel_load(*bpm, *autoplay != 0.0)
            }
            (command::CLEAR_TRACK, [track]) => {
                let Some(track) = index(*track, tracks) else {
                    return false;
                };
                return self.deck.clear_track(track);
            }
            (command::CLEAR_ALL, [bpm]) => self.deck.clear_all(*bpm),
            (command::CAPTURE_SOURCE, [track]) if *track == -1.0 => {
                self.deck.set_capture_source(CaptureSource::External)
            }
            (command::CAPTURE_SOURCE, [track]) => {
                let Some(track) = index(*track, tracks) else {
                    return false;
                };
                self.deck.set_capture_source(CaptureSource::Track(track));
            }
            (command::FIRST_LOOP_START, []) => self.deck.first_loop_start(),
            (command::FIRST_LOOP_STOP, [track, bpm]) => {
                let Some(track) = index(*track, tracks) else {
                    return false;
                };
                return self.deck.first_loop_stop(track, *bpm).is_some();
            }
            (command::COMMIT_BARS, [track, bars, overdub]) => {
                let Some(track) = index(*track, tracks) else {
                    return false;
                };
                return self
                    .deck
                    .commit_bars(track, *bars, *overdub != 0.0)
                    .is_some();
            }
            (command::TRACK_GAIN, [track, gain]) => {
                let Some(track) = index(*track, tracks) else {
                    return false;
                };
                self.deck.set_track_gain(track, *gain);
            }
            (command::SCRUB_START, []) => self.deck.scrub_start(),
            (command::SCRUB_VELOCITY, [velocity]) => self.deck.scrub_velocity(*velocity),
            (command::SCRUB_END, []) => self.deck.scrub_end(None),
            (command::SCRUB_END, [release_velocity]) => {
                self.deck.scrub_end(Some(*release_velocity));
            }
            (command::MATRIX_STEP_BEATS, [step_beats]) if step_beats.is_finite() => {
                self.deck.matrix_mut().step_beats = step_beats.clamp(0.125, 4.0);
            }
            (command::MATRIX_CELL, [step, shuffle_on, target_step, repeat_on, rev_on, warp_on]) => {
                let Some(step_idx) = index(*step, MATRIX_STEPS) else {
                    return false;
                };
                let target = if target_step.is_finite() {
                    (*target_step).clamp(0.0, (MATRIX_STEPS - 1) as f32) as u8
                } else {
                    step_idx as u8
                };
                let matrix = self.deck.matrix_mut();
                matrix.shuffle_on[step_idx] = *shuffle_on != 0.0;
                matrix.shuffle_map[step_idx] = target;
                matrix.repeat_on[step_idx] = *repeat_on != 0.0;
                matrix.rev_on[step_idx] = *rev_on != 0.0;
                matrix.warp_on[step_idx] = *warp_on != 0.0;
            }
            (command::SET_BPM, [bpm, tape_linked]) if bpm.is_finite() => {
                self.deck
                    .set_bpm(bpm.clamp(40.0, 240.0), *tape_linked != 0.0);
            }
            _ => return false,
        }
        true
    }
}

pub struct TapeDeckFactory(CustomNodeSpec);

impl CustomNodeFactory for TapeDeckFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let capture_seconds = config.get_f32("captureSeconds").unwrap_or(30.0);
        let tracks = config.get_f32("tracks").unwrap_or(4.0);
        if !(1.0..=16.0).contains(&tracks) || !(1.0..=600.0).contains(&capture_seconds) {
            return Err(GraphError::InvalidPreparation);
        }
        Ok(Box::new(TapeDeckNode {
            deck: TapeDeck::new(sample_rate, capture_seconds, tracks as usize),
            speed: 1.0,
        }))
    }
}

pub fn tape_deck_factory() -> TapeDeckFactory {
    let mut speed = CustomParamSpec::float(PARAM_SPEED, "speed", "Speed", -2.0, 2.0, 1.0, "x");
    speed.discrete = false;
    let bpm = CustomParamSpec::float(PARAM_BPM, "bpm", "BPM", 40.0, 240.0, 110.0, "bpm");
    TapeDeckFactory(CustomNodeSpec {
        type_id: "manifold/tape-deck".into(),
        display_name: "Tape Deck".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![speed, bpm],
    })
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(tape_deck_factory())
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_node::node_abi::ModuleHost;

    #[test]
    fn reset_rewinds_the_loaded_reel_and_discards_scrub_and_capture_history() {
        let mut host = ModuleHost::new();
        host.ensure_init(|r| register_all(r).unwrap());
        let handle = host.create(
            "manifold/tape-deck",
            r#"{"tracks":1,"captureSeconds":1}"#,
            48_000.0,
            256,
        );
        assert_ne!(handle, 0);
        let frames = 2048;
        let data = host.resource_buffer(3 + frames * 2);
        let pcm = unsafe { std::slice::from_raw_parts_mut(data, 3 + frames * 2) };
        pcm[..3].copy_from_slice(&[48_000.0, 0.125, 0.7]);
        for (i, sample) in pcm[3..].iter_mut().enumerate() {
            *sample = (i as f32 * 0.37).sin() * 0.5;
        }
        assert_eq!(
            host.receive_resource(handle, 0, resource::STEREO_PCM, 3, frames * 2),
            1
        );
        assert_eq!(host.set_parameter(handle, PARAM_SPEED, -0.75), 1);
        assert_eq!(host.set_parameter(handle, PARAM_BPM, 132.0), 1);
        assert_eq!(host.apply_command(handle, command::PLAY, 0), 1);
        let render = |host: &mut ModuleHost| {
            assert_eq!(host.process(handle, 256), 1);
            unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 0), 256).to_vec() }
        };
        let initial = render(&mut host);
        assert!(initial.iter().any(|s| s.abs() > 0.1));
        assert_eq!(host.apply_command(handle, command::FIRST_LOOP_START, 0), 1);
        assert_eq!(host.apply_command(handle, command::SCRUB_START, 0), 1);
        unsafe {
            *host.resource_buffer(1) = 1.5;
        }
        assert_eq!(host.apply_command(handle, command::SCRUB_VELOCITY, 1), 1);
        for _ in 0..40 {
            render(&mut host);
        }
        assert!(host.meter(handle, 4) > 1.0);
        assert!(host.meter(handle, 5) > 0.1);
        assert!(host.meter(handle, 10) > 0.0);

        host.reset(handle);
        for meter in [0, 3, 4, 5, 10, 14] {
            assert_eq!(host.meter(handle, meter), 0.0, "meter {meter}");
        }
        assert_eq!(host.meter(handle, 2), 1.0);
        assert_eq!(host.meter(handle, 6), 0.125);
        assert_eq!(host.parameter_target(handle, PARAM_SPEED), -0.75);
        assert_eq!(host.parameter_target(handle, PARAM_BPM), 132.0);
        assert_eq!(render(&mut host), initial);
        assert_eq!(host.apply_command(handle, command::PAUSE, 0), 1);
        host.reset(handle);
        assert!(render(&mut host).iter().all(|s| *s == 0.0));
    }

    #[test]
    fn tape_deck_node_plays_a_reel_loaded_through_the_resource_port() {
        let mut host = ModuleHost::new();
        host.ensure_init(|r| register_all(r).unwrap());
        let handle = host.create("manifold/tape-deck", r#"{"tracks": 2}"#, 48_000.0, 256);
        assert_ne!(handle, 0);

        // One bar at 120 bpm = 2 s of a 220 Hz tone on track 1.
        let frames = 96_000;
        let meta = [48_000.0, 1.0, 1.0];
        let total = meta.len() + frames * 2;
        let ptr = host.resource_buffer(total);
        let buf = unsafe { std::slice::from_raw_parts_mut(ptr, total) };
        buf[..3].copy_from_slice(&meta);
        for i in 0..frames {
            let v = (i as f32 * std::f32::consts::TAU * 220.0 / 48_000.0).sin() * 0.5;
            buf[3 + i] = v;
            buf[3 + frames + i] = v;
        }
        assert_eq!(
            host.receive_resource(handle, 1, resource::STEREO_PCM, 3, frames * 2),
            1
        );
        // Out-of-range track and mismatched rate are rejected.
        assert_eq!(
            host.receive_resource(handle, 2, resource::STEREO_PCM, 3, frames * 2),
            0
        );
        unsafe { *ptr = 44_100.0 };
        assert_eq!(
            host.receive_resource(handle, 1, resource::STEREO_PCM, 3, frames * 2),
            0
        );

        let args = host.resource_buffer(2);
        unsafe { std::slice::from_raw_parts_mut(args, 2).copy_from_slice(&[120.0, 1.0]) };
        assert_eq!(host.apply_command(handle, command::FINISH_REEL, 2), 1);
        assert_eq!(
            host.meter(handle, 2),
            1.0,
            "autoplay should start the transport"
        );

        let mut energy = 0.0_f32;
        for _ in 0..40 {
            assert_eq!(host.process(handle, 256), 1);
            let out = unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 0), 256) };
            energy += out.iter().map(|s| s * s).sum::<f32>();
        }
        assert!(
            energy > 1.0,
            "tape deck produced no reel playback ({energy})"
        );
        assert!(host.meter(handle, 0) > 0.0);

        assert_eq!(host.apply_command(handle, command::PAUSE, 0), 1);
        assert_eq!(host.meter(handle, 2), 0.0);
        assert_eq!(host.apply_command(handle, 999, 0), 0);

        // Verify track bars meter, Beat Shuffle matrix, scrub, and peaks export.
        assert_eq!(host.meter(handle, 7), 1.0, "track 1 has 1.0 bar");
        let cell = host.resource_buffer(6);
        unsafe {
            std::slice::from_raw_parts_mut(cell, 6).copy_from_slice(&[0.0, 1.0, 3.0, 0.0, 1.0, 0.0])
        };
        assert_eq!(host.apply_command(handle, command::MATRIX_CELL, 6), 1);
        assert_eq!(host.apply_command(handle, command::SCRUB_START, 0), 1);
        let vel = host.resource_buffer(1);
        unsafe { *vel = -1.5 };
        assert_eq!(host.apply_command(handle, command::SCRUB_VELOCITY, 1), 1);
        assert_eq!(host.apply_command(handle, command::SCRUB_END, 0), 1);
        assert_eq!(
            host.export_resource(handle, 1, resource::PEAKS, 0, 1, 16),
            1
        );
        assert_eq!(host.export_data_len(), 16);
        let peak_ptr = host.export_ptr();
        let peaks = unsafe { std::slice::from_raw_parts(peak_ptr.add(1), 16) };
        assert!(peaks.iter().all(|&p| p > 0.3 && p <= 0.6));

        // Feed audio into the external capture ring, then export the 9-strip capture plane.
        let in_l = unsafe { std::slice::from_raw_parts_mut(host.input_ptr(handle, 0, 0), 256) };
        let in_r = unsafe { std::slice::from_raw_parts_mut(host.input_ptr(handle, 0, 1), 256) };
        in_l.fill(0.5);
        in_r.fill(0.5);
        assert_eq!(host.process(handle, 256), 1);

        assert_eq!(
            host.export_resource(handle, CAPTURE_STRIPS_SLOT, resource::PEAKS, 0, 0, 9 * 16),
            1
        );
        assert_eq!(host.export_data_len(), 9 * 16);
        let strips = unsafe { std::slice::from_raw_parts(host.export_ptr(), 9 * 16) };
        assert!(
            strips.iter().any(|&v| v > 0.4),
            "capture strips should record audible input peaks"
        );
    }
}
