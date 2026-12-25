//! Keeps engine compilation out of the audio callback.
//!
//! Browsers compile a wasm function the first time it runs. Playing a few blocks
//! of noise through a throwaway copy of each node type while preparing the first
//! real one moves that compile cost out of the real-time callback.

use std::sync::atomic::{AtomicBool, Ordering};

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx, GraphError,
    MAX_CUSTOM_PORTS, NodeCapabilities, PARTIALS_BLOCK_FLOATS, SignalKind,
};

/// Enough blocks for block-rate work (including 512-sample FFT hops) to fire once.
const BLOCKS: usize = 5;
const BLOCK: usize = 128;
/// Widest port buffer in use (covers stereo, ambisonics, and 131-float partials).
const PORT_SAMPLES: usize = BLOCK * 4;

pub(crate) struct WarmFactory<F> {
    inner: F,
    done: AtomicBool,
    prime: fn(&mut dyn CustomNode),
    blocks: usize,
}

fn noop_prime(_: &mut dyn CustomNode) {}

/// Wrap a factory for `export_node_module!`.
pub(crate) fn warm<F: CustomNodeFactory>(make: fn() -> F) -> impl Fn() -> WarmFactory<F> {
    warm_for(make, 0)
}

/// Rehearse through a full analysis window and any history-dependent work.
pub(crate) fn warm_for<F: CustomNodeFactory>(
    make: fn() -> F,
    frames: usize,
) -> impl Fn() -> WarmFactory<F> {
    move || WarmFactory {
        inner: make(),
        done: AtomicBool::new(false),
        blocks: BLOCKS.max(frames.div_ceil(BLOCK)),
        prime: noop_prime,
    }
}

/// Wrap a factory whose default state hits a neutral fast-path, priming it into
/// its active processing path during the throwaway rehearsal.
pub(crate) fn warm_with<F: CustomNodeFactory>(
    make: fn() -> F,
    prime: fn(&mut dyn CustomNode),
) -> impl Fn() -> WarmFactory<F> {
    move || WarmFactory {
        inner: make(),
        done: AtomicBool::new(false),
        prime,
        blocks: BLOCKS,
    }
}

fn play(node: &mut dyn CustomNode, spec: &CustomNodeSpec, sample_rate: f32, blocks: usize) {
    const _: () = assert!(PORT_SAMPLES >= PARTIALS_BLOCK_FLOATS);
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..PORT_SAMPLES)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.5
        })
        .collect();
    let silence = vec![0.0; PORT_SAMPLES];
    let mut inputs = [silence.as_slice(); MAX_CUSTOM_PORTS];
    let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    for (index, port) in spec.inputs.iter().take(MAX_CUSTOM_PORTS).enumerate() {
        input_signals[index] = port.signal;
        let len = match port.signal {
            SignalKind::Ambisonics => BLOCK * 4,
            SignalKind::Partials => PARTIALS_BLOCK_FLOATS,
            _ => BLOCK,
        };
        inputs[index] = if port.signal == SignalKind::Audio {
            &noise[..len]
        } else {
            &silence[..len]
        };
    }
    for (signal, port) in output_signals.iter_mut().zip(&spec.outputs) {
        *signal = port.signal;
    }
    let out0_len = match spec.outputs.first().map(|p| p.signal) {
        Some(SignalKind::Ambisonics) => BLOCK * 4,
        Some(SignalKind::Partials) => PARTIALS_BLOCK_FLOATS,
        _ => BLOCK,
    };
    let (mut left, mut right) = (vec![0.0; out0_len], vec![0.0; out0_len]);
    let mut extra = vec![vec![0.0; PORT_SAMPLES]; spec.outputs.len().saturating_sub(1)];
    for _ in 0..blocks {
        let mut ctx = CustomProcessCtx::new(
            BLOCK,
            sample_rate,
            BLOCK,
            spec.inputs.len().min(MAX_CUSTOM_PORTS),
            input_signals,
            inputs,
            inputs,
            spec.outputs.len().min(MAX_CUSTOM_PORTS),
            output_signals,
            &mut left,
            &mut right,
            &mut extra,
        );
        node.process(&mut ctx);
    }
    node.reset();
}

impl<F: CustomNodeFactory> CustomNodeFactory for WarmFactory<F> {
    fn spec(&self) -> &CustomNodeSpec {
        self.inner.spec()
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        if !self.done.swap(true, Ordering::Relaxed) {
            let mut rehearsal = self.inner.prepare(config, sample_rate, BLOCK)?;
            (self.prime)(rehearsal.as_mut());
            play(
                rehearsal.as_mut(),
                self.inner.spec(),
                sample_rate,
                self.blocks,
            );
        }
        self.inner.prepare(config, sample_rate, max_frames)
    }

    fn always_active(&self) -> bool {
        self.inner.always_active()
    }

    fn capabilities(&self) -> NodeCapabilities {
        self.inner.capabilities()
    }
}
