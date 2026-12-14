//! `manifold/tape-deck` graph node over [`TapeDeck`].
//!
//! Resource port: `resource::STEREO_PCM` into slot `track`, with
//! `meta = [source_rate, bars, gain]`; the source rate must equal the deck
//! rate (the deck does not resample). Commands are listed in [`command`].
//! Meters: 0 transport position (0..1), 1 bpm, 2 playing (0/1), 3 shuffle step.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry, resource,
};

use crate::tape_deck::{CaptureSource, TapeDeck};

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

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.deck.pos_norm()),
            1 => Some(self.deck.bpm()),
            2 => Some(f32::from(u8::from(self.deck.playing()))),
            3 => Some(self.deck.step_index() as f32),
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
    }
}
