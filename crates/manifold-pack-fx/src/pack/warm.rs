//! Keeps engine compilation out of the audio callback.
//!
//! Browsers compile a wasm function the first time it runs. For a node just added
//! to a live graph that is its first block, where the compiler alone can overrun
//! the deadline several times over. The module therefore plays a moment of noise
//! through a throwaway copy of each node type while preparing the first real one.

use std::sync::atomic::{AtomicU32, Ordering};

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx, GraphError,
    MAX_CUSTOM_PORTS, NodeCapabilities, SignalKind,
};

/// Enough blocks for block-rate work, such as FFT partitions, to come round.
const BLOCKS: usize = 4;
const BLOCK: usize = 128;
/// Widest port buffer in use: four ambisonic channels.
const PORT_SAMPLES: usize = BLOCK * 4;

pub(super) struct WarmFactory<F> {
    inner: F,
    /// One bit per oversampling factor, since each runs its own code.
    done: AtomicU32,
}

/// Wrap a factory for `export_node_module!`.
pub(super) fn warm<F: CustomNodeFactory>(make: fn() -> F) -> impl Fn() -> WarmFactory<F> {
    move || WarmFactory {
        inner: make(),
        done: AtomicU32::new(0),
    }
}

fn play(node: &mut dyn CustomNode, spec: &CustomNodeSpec, sample_rate: f32) {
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
            SignalKind::Partials => manifold_node::PARTIALS_BLOCK_FLOATS,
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
        Some(SignalKind::Partials) => manifold_node::PARTIALS_BLOCK_FLOATS,
        _ => BLOCK,
    };
    let (mut left, mut right) = (vec![0.0; out0_len], vec![0.0; out0_len]);
    let mut extra = vec![vec![0.0; PORT_SAMPLES]; spec.outputs.len().saturating_sub(1)];
    for _ in 0..BLOCKS {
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
        let factor = config.get_f32("oversample").unwrap_or(1.0);
        let bit = 1 << (factor as u32).min(31);
        if self.done.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
            let mut rehearsal = self.inner.prepare(config, sample_rate, BLOCK)?;
            play(rehearsal.as_mut(), self.inner.spec(), sample_rate);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rehearses_once_and_hands_over_an_untouched_node() {
        let factory = warm(super::super::mod_delay_factory)();
        for _ in 0..2 {
            let node = factory
                .prepare(&CustomNodeConfig::new(), 48_000.0, 256)
                .unwrap();
            assert_eq!(
                node.parameter_target(0),
                Some(factory.spec().parameters[0].default)
            );
        }
        assert_eq!(factory.done.load(Ordering::Relaxed), 0b10);
    }
}
