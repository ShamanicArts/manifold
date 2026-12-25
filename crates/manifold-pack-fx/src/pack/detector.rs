//! Stereo amplitude, right and left or linked, via sample-rate control ports.
use super::param;
use crate::stereo_detector::StereoDetector;
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError,
};

impl CustomNode for StereoDetector {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        const CHUNK: usize = 64;
        const KEY: usize = 0;
        let key = ctx.input_audio(KEY);
        let mut output = [[0.; CHUNK]; 3];
        let frames = ctx.frames();
        for start in (0..frames).step_by(CHUNK) {
            let n = (frames - start).min(CHUNK);
            for offset in 0..n {
                let input = key.map_or([0.; 2], |pair| {
                    pair.map(|c| c.get(start + offset).copied().unwrap_or(0.))
                });
                for (dst, value) in output.iter_mut().zip(self.tick(input)) {
                    dst[offset] = value;
                }
            }
            for (port, values) in output.iter().enumerate() {
                if let Some(dst) = ctx.output_control(port).and_then(|c| c.get_mut(start..)) {
                    let len = dst.len().min(n);
                    dst[..len].copy_from_slice(&values[..len]);
                }
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        StereoDetector::set_parameter(self, id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        StereoDetector::parameter_target(self, id)
    }
    fn reset(&mut self) {
        StereoDetector::reset(self)
    }
}

pub struct StereoDetectorFactory(CustomNodeSpec);
impl CustomNodeFactory for StereoDetectorFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(StereoDetector::new(sr)))
    }
}
pub fn stereo_detector_factory() -> StereoDetectorFactory {
    StereoDetectorFactory(CustomNodeSpec {
        type_id: "manifold/stereo-detector".into(),
        display_name: "Stereo Detector".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: ["left", "right", "linked"]
            .into_iter()
            .map(CustomPortSpec::control)
            .collect(),
        parameters: vec![
            param(0, "mode", 0., 1., 0., true),
            param(1, "attackMs", 0., 500., 5., false),
            param(2, "releaseMs", 0., 5000., 80., false),
            param(3, "holdMs", 0., 1000., 0., false),
        ],
    })
}
