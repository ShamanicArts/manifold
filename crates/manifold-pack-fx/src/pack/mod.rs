//! `manifold-node-v1` dynamic module adapters for the FX pack nodes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomParamSpec, GraphError, NodeCapabilities, NodeRegistry,
    Oversampler2x, Oversampler4x, Oversampler8x,
};

pub(super) enum OversampleStage {
    Off,
    X2(Box<Oversampler2x>),
    X4(Box<Oversampler4x>),
    X8(Box<Oversampler8x>),
}

impl OversampleStage {
    pub(super) fn from_config(config: &CustomNodeConfig) -> Self {
        match config.get_f32("oversample").map(|v| v.round() as i32) {
            Some(8) => Self::X8(Box::new(Oversampler8x::new())),
            Some(4) => Self::X4(Box::new(Oversampler4x::new())),
            Some(2) => Self::X2(Box::new(Oversampler2x::new())),
            _ => Self::Off,
        }
    }

    /// Saturators (`distortion`, `wave-shaper`, `wavefolder`) default to 2x linear-phase
    /// oversampling out of the box, with explicit `{ oversample: 1 }` opt-out.
    pub(super) fn from_config_default_x2(config: &CustomNodeConfig) -> Self {
        match config.get_f32("oversample").map(|v| v.round() as i32) {
            Some(8) => Self::X8(Box::new(Oversampler8x::new())),
            Some(4) => Self::X4(Box::new(Oversampler4x::new())),
            Some(1) => Self::Off,
            _ => Self::X2(Box::new(Oversampler2x::new())),
        }
    }

    pub(super) fn rate_multiplier(&self) -> f32 {
        match self {
            Self::Off => 1.0,
            Self::X2(_) => 2.0,
            Self::X4(_) => 4.0,
            Self::X8(_) => 8.0,
        }
    }

    pub(super) fn latency_samples(&self) -> usize {
        match self {
            Self::Off => 0,
            Self::X2(os) => os.latency_samples(),
            Self::X4(os) => os.latency_samples(),
            Self::X8(os) => os.latency_samples(),
        }
    }

    pub(super) fn reset(&mut self) {
        match self {
            Self::Off => {}
            Self::X2(os) => os.reset(),
            Self::X4(os) => os.reset(),
            Self::X8(os) => os.reset(),
        }
    }

    /// Pure check for whether `previous` uses the same oversampling factor,
    /// without mutating either side. Call before transferring inner state so a
    /// rejected handoff (e.g. sample-rate mismatch) never partially mutates the
    /// oversampler FIR history.
    pub(super) fn is_compatible(&self, previous: &Self) -> bool {
        matches!(
            (self, previous),
            (Self::Off, Self::Off)
                | (Self::X2(_), Self::X2(_))
                | (Self::X4(_), Self::X4(_))
                | (Self::X8(_), Self::X8(_))
        )
    }

    /// Zero-allocation FIR history transfer when the oversampling factor matches.
    pub(super) fn transfer_state_from(&mut self, previous: &Self) -> bool {
        match (self, previous) {
            (Self::Off, Self::Off) => true,
            (Self::X2(dst), Self::X2(src)) => {
                **dst = (**src).clone();
                true
            }
            (Self::X4(dst), Self::X4(src)) => {
                **dst = (**src).clone();
                true
            }
            (Self::X8(dst), Self::X8(src)) => {
                **dst = (**src).clone();
                true
            }
            _ => false,
        }
    }
}

/// Processing history (filter/shaper memories) survives identity-matched live
/// edits: `distortion`, `stereo-widener`, `wave-shaper`.
pub const LIVE_STATE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    ..NodeCapabilities::NONE
};

/// Opt-in independent L/R stereo parameter modulation.
pub const STEREO_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    supports_stereo_params: true,
    ..NodeCapabilities::NONE
};

/// Live-state preservation plus opt-in independent L/R stereo parameter modulation.
pub const LIVE_STATE_STEREO_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    supports_stereo_params: true,
    ..NodeCapabilities::NONE
};

/// Short click-free R-channel crossfade window (~1.33 ms at 48 kHz) used when a
/// dual-instance stereo-split node returns to mono (`stereo_mask == 0`) before
/// dropping back to the 1x single-instance fast path.
pub(super) const STEREO_RECONVERGE_SAMPLES: usize = 64;

/// Linearly blend `dst_r` (currently holding `inner_r`'s R output) toward `target_r`
/// (`inner`'s R output) over the remaining `reconverge_rem` samples. Returns `true`
/// when reconvergence has completed (`*reconverge_rem == 0`).
#[inline]
pub(super) fn blend_stereo_reconverge(
    dst_r: &mut [f32],
    target_r: &[f32],
    reconverge_rem: &mut usize,
) -> bool {
    let n = dst_r.len().min(target_r.len()).min(*reconverge_rem);
    let total = STEREO_RECONVERGE_SAMPLES as f32;
    for i in 0..n {
        let done = STEREO_RECONVERGE_SAMPLES - *reconverge_rem + 1;
        let alpha = done as f32 / total;
        dst_r[i] += (target_r[i] - dst_r[i]) * alpha;
        *reconverge_rem -= 1;
    }
    *reconverge_rem == 0
}

/// Downcast a sibling instance for [`CustomNode::transfer_state_from`].
pub(super) fn sibling<T: 'static>(previous: &mut dyn CustomNode) -> Option<&mut T> {
    previous
        .as_any_mut()
        .and_then(|any| any.downcast_mut::<T>())
}

pub(super) fn param(
    id: u32,
    name: &str,
    min: f32,
    max: f32,
    default: f32,
    discrete: bool,
) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
    p.discrete = discrete;
    p
}

pub(super) fn tail_for_seconds(sample_rate: f32, seconds: f64) -> u32 {
    (f64::from(sample_rate.max(1.0)) * seconds).ceil() as u32
}

mod atomic;
mod delays;
mod detector;
mod dynamics;
mod filters;
mod modulation;
mod reverb;
mod shaping;
#[cfg(any(all(feature = "module", target_arch = "wasm32"), test))]
mod warm;

pub use atomic::*;
pub use delays::*;
pub use detector::*;
pub use dynamics::*;
pub use filters::*;
pub use modulation::*;
pub use reverb::*;
pub use shaping::*;

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(allpass_factory())?;
    registry.register_or_match(analog_filter_factory())?;
    registry.register_or_match(biquad_factory())?;
    registry.register_or_match(bit_crusher_factory())?;
    registry.register_or_match(chorus_factory())?;
    registry.register_or_match(comb_factory())?;
    registry.register_or_match(compressor_factory())?;
    registry.register_or_match(convolver_factory())?;
    registry.register_or_match(delay_tap_factory())?;
    registry.register_or_match(diffuser_factory())?;
    registry.register_or_match(distortion_factory())?;
    registry.register_or_match(early_reflections_factory())?;
    registry.register_or_match(fdn_tank_factory())?;
    registry.register_or_match(formant_filter_factory())?;
    registry.register_or_match(frequency_shift_factory())?;
    registry.register_or_match(gain_computer_factory())?;
    registry.register_or_match(stereo_detector_factory())?;
    registry.register_or_match(hilbert_transform_factory())?;
    registry.register_or_match(limiter_factory())?;
    registry.register_or_match(micro_looper_factory())?;
    registry.register_or_match(mid_side_factory())?;
    registry.register_or_match(mod_delay_factory())?;
    registry.register_or_match(modal_bank_factory())?;
    registry.register_or_match(multiband_dynamics_factory())?;
    registry.register_or_match(multiband_split_factory())?;
    registry.register_or_match(multitap_delay_factory())?;
    registry.register_or_match(noise_gate_factory())?;
    registry.register_or_match(phaser_factory())?;
    registry.register_or_match(pitch_shifter_factory())?;
    registry.register_or_match(resonator_factory())?;
    registry.register_or_match(reverb_factory())?;
    registry.register_or_match(reverse_delay_factory())?;
    registry.register_or_match(shimmer_factory())?;
    registry.register_or_match(stereo_delay_factory())?;
    registry.register_or_match(stereo_widener_factory())?;
    registry.register_or_match(stutter_factory())?;
    registry.register_or_match(time_shaper_factory())?;
    registry.register_or_match(transient_shaper_factory())?;
    registry.register_or_match(wave_shaper_factory())?;
    registry.register_or_match(wavefolder_factory())?;
    Ok(())
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    warm::warm(allpass_factory),
    warm::warm(analog_filter_factory),
    warm::warm(biquad_factory),
    warm::warm(bit_crusher_factory),
    warm::warm(chorus_factory),
    warm::warm(comb_factory),
    warm::warm(compressor_factory),
    warm::warm(convolver_factory),
    warm::warm(delay_tap_factory),
    warm::warm(diffuser_factory),
    warm::warm(distortion_factory),
    warm::warm(early_reflections_factory),
    warm::warm(fdn_tank_factory),
    warm::warm(formant_filter_factory),
    warm::warm(frequency_shift_factory),
    warm::warm(gain_computer_factory),
    warm::warm(stereo_detector_factory),
    warm::warm(hilbert_transform_factory),
    warm::warm(limiter_factory),
    warm::warm(micro_looper_factory),
    warm::warm(mid_side_factory),
    warm::warm(mod_delay_factory),
    warm::warm(modal_bank_factory),
    warm::warm(multiband_dynamics_factory),
    warm::warm(multiband_split_factory),
    warm::warm(multitap_delay_factory),
    warm::warm(noise_gate_factory),
    warm::warm(phaser_factory),
    warm::warm(pitch_shifter_factory),
    warm::warm(resonator_factory),
    warm::warm(reverb_factory),
    warm::warm(reverse_delay_factory),
    warm::warm(shimmer_factory),
    warm::warm(stereo_delay_factory),
    warm::warm(stereo_widener_factory),
    warm::warm(stutter_factory),
    warm::warm(time_shaper_factory),
    warm::warm(transient_shaper_factory),
    warm::warm(wave_shaper_factory),
    warm::warm(wavefolder_factory),
);

#[cfg(test)]
mod oversample_fx_tests {
    use super::*;
    use manifold_node::{CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind};

    fn render_tone_alias_db(mut node: Box<dyn CustomNode>, sr: f32) -> f32 {
        // 5 kHz sine at -12 dBFS into high-drive tanh; measure 3rd-harmonic alias vs non-harmonic bins.
        let n = 4096usize;
        let f0 = 5000.0f32;
        let input: Vec<f32> = (0..n)
            .map(|i| 0.25 * (2.0 * std::f32::consts::PI * f0 * i as f32 / sr).sin())
            .collect();
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        let mut in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        in_sigs[0] = SignalKind::Audio;
        let mut out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        out_sigs[0] = SignalKind::Audio;
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            n,
            sr,
            n,
            1,
            in_sigs,
            [&input; MAX_CUSTOM_PORTS],
            [&input; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            &mut out_l,
            &mut out_r,
            &mut extra,
        );
        node.process(&mut ctx);
        // Analyze second half with Hann window for DFT at 5 kHz (fundamental) and 2 kHz (aliased 10th/9th fold = 48k - 9*5k = 3k, 5*5k=25k->23k, 7*5k=35k->13k).
        let slice = &out_l[n / 2..];
        let m = slice.len();
        let dft_mag = |freq: f32| -> f32 {
            let mut re = 0.0f64;
            let mut im = 0.0f64;
            for (k, &s) in slice.iter().enumerate() {
                let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * k as f64 / m as f64).cos());
                let ang = 2.0 * std::f64::consts::PI * f64::from(freq) * k as f64 / f64::from(sr);
                re += f64::from(s) * w * ang.cos();
                im -= f64::from(s) * w * ang.sin();
            }
            (re * re + im * im).sqrt() as f32
        };
        let fund = dft_mag(5000.0).max(1e-12);
        // 7th harmonic of 5 kHz = 35 kHz folds to 48 - 35 = 13 kHz (in-band alias!).
        let alias_13k = dft_mag(13000.0).max(1e-12);
        20.0 * (alias_13k / fund).log10()
    }

    #[test]
    fn waveshaper_and_distortion_oversampling_reports_exact_pdc_and_suppresses_aliasing() {
        let ws_f = wave_shaper_factory();
        let ws_default = ws_f
            .prepare(&CustomNodeConfig::new(), 48_000.0, 4096)
            .unwrap();
        assert_eq!(ws_default.latency_samples(), 29);
        let mut ws1 = ws_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 1.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let mut ws2 = ws_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let mut ws4 = ws_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(ws1.latency_samples(), 0);
        assert_eq!(ws2.latency_samples(), 29);
        assert_eq!(ws4.latency_samples(), 36);
        for n in [&mut ws1, &mut ws2, &mut ws4] {
            n.set_parameter(1, 24.0); // 24 dB drive
        }
        let db1 = render_tone_alias_db(ws1, 48_000.0);
        let db2 = render_tone_alias_db(ws2, 48_000.0);
        let db4 = render_tone_alias_db(ws4, 48_000.0);
        assert!(
            db2 < db1 - 25.0,
            "2x oversampled WaveShaper must cut 13 kHz alias by >25 dB: 1x={db1:.1} dB, 2x={db2:.1} dB"
        );
        assert!(
            db4 < db1 - 45.0,
            "4x oversampled WaveShaper must cut 13 kHz alias by >45 dB: 1x={db1:.1} dB, 4x={db4:.1} dB"
        );

        let dist_f = distortion_factory();
        let d2 = dist_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let d4 = dist_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(d2.latency_samples(), 29);
        assert_eq!(d4.latency_samples(), 36);

        let wf_f = wavefolder_factory();
        let wf_default = wf_f
            .prepare(&CustomNodeConfig::new(), 48_000.0, 4096)
            .unwrap();
        assert_eq!(wf_default.latency_samples(), 29);
        let mut wf1 = wf_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 1.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let mut wf2 = wf_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let mut wf4 = wf_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let wf8 = wf_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 8.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(wf1.latency_samples(), 0);
        assert_eq!(wf2.latency_samples(), 29);
        assert_eq!(wf4.latency_samples(), 36);
        assert_eq!(wf8.latency_samples(), 38);
        for n in [&mut wf1, &mut wf2, &mut wf4] {
            n.set_parameter(0, 1.0); // Serge sharp fold
            n.set_parameter(1, 6.0); // 6x folds
            n.set_parameter(3, 20000.0); // wide open damp so aliasing is exposed
        }
        let wdb1 = render_tone_alias_db(wf1, 48_000.0);
        let wdb2 = render_tone_alias_db(wf2, 48_000.0);
        let wdb4 = render_tone_alias_db(wf4, 48_000.0);
        assert!(
            wdb2 < wdb1 - 15.0,
            "2x oversampled Wavefolder must suppress 13 kHz alias: 1x={wdb1:.1} dB, 2x={wdb2:.1} dB"
        );
        assert!(
            wdb1 < -40.0 && wdb4 < -60.0,
            "Wavefolder must hold the 13 kHz alias below -40 dB at 1x and -60 dB at 4x: 1x={wdb1:.1} dB, 4x={wdb4:.1} dB"
        );

        let af_f = analog_filter_factory();
        let af2 = af_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let af4 = af_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(af2.latency_samples(), 29);
        assert_eq!(af4.latency_samples(), 36);
    }

    #[test]
    fn rejected_oversampled_transfer_state_does_not_mutate_fir_history() {
        let factories: Vec<Box<dyn CustomNodeFactory>> = vec![
            Box::new(wave_shaper_factory()),
            Box::new(wavefolder_factory()),
            Box::new(analog_filter_factory()),
        ];
        let cfg = CustomNodeConfig::new().with("oversample", 2.0);
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        for factory in factories {
            let mut prev = factory.prepare(&cfg, 48_000.0, 128).unwrap();
            let hot_l = [0.75_f32; 128];
            let hot_r = [-0.65_f32; 128];
            let mut out_l = [0.0_f32; 128];
            let mut out_r = [0.0_f32; 128];
            let mut extra = Vec::new();
            for _ in 0..4 {
                let mut ctx = CustomProcessCtx::new(
                    128,
                    48_000.0,
                    128,
                    1,
                    in_sigs,
                    [&hot_l[..]; MAX_CUSTOM_PORTS],
                    [&hot_r[..]; MAX_CUSTOM_PORTS],
                    1,
                    out_sigs,
                    &mut out_l,
                    &mut out_r,
                    &mut extra,
                );
                prev.process(&mut ctx);
            }

            // Prepare target at a mismatched sample rate so transfer_state_from MUST return false
            // AND leave the target's oversampler FIR history completely clean (zeroed).
            let mut next = factory.prepare(&cfg, 44_100.0, 128).unwrap();
            assert!(
                !next.transfer_state_from(&mut *prev, &[]),
                "{} must reject sample-rate mismatch handoff",
                factory.spec().type_id
            );

            let zero = [0.0_f32; 128];
            let mut next_l = [0.0_f32; 128];
            let mut next_r = [0.0_f32; 128];
            let mut ctx = CustomProcessCtx::new(
                128,
                44_100.0,
                128,
                1,
                in_sigs,
                [&zero[..]; MAX_CUSTOM_PORTS],
                [&zero[..]; MAX_CUSTOM_PORTS],
                1,
                out_sigs,
                &mut next_l,
                &mut next_r,
                &mut extra,
            );
            next.process(&mut ctx);
            let max_leak = next_l
                .iter()
                .chain(&next_r)
                .fold(0.0_f32, |m, &x| m.max(x.abs()));
            assert!(
                max_leak < 1e-6,
                "{} leaked stale oversampler FIR audio ({max_leak}) after rejected transfer_state_from",
                factory.spec().type_id
            );
        }
    }
}
