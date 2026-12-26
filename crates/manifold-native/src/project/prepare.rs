//! Graph compilation and processor preparation with host bindings.

use std::collections::BTreeSet;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;

#[cfg(feature = "pack-spectral")]
use manifold_node::protocol::partials::{AddFlavor, MorphRecipe, SpectralShape};
use manifold_node::protocol::partials::{MainTemporalRecipe, TemporalFrame};
#[cfg(feature = "pack-spectral")]
use manifold_pack_spectral::temporal_partials::analyze_temporal_stereo;

use crate::NativeProcessor;
use crate::capabilities::{kind_capabilities, records_takes};

use super::*;

impl NativeProject {
    /// Compile and install state on a control thread, before publishing the processor.
    pub fn prepare(
        self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<NativeProcessor, ProjectError> {
        self.prepare_with_state(sample_rate, max_frames)
            .map(|prepared| prepared.processor)
    }

    pub fn prepare_with_state(
        self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<PreparedNativeProject, ProjectError> {
        self.prepare_with_state_inner(sample_rate, max_frames, false)
    }

    /// Prepare every graph node so a control thread can change routes between blocks.
    pub fn prepare_patchable(
        self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<NativeProcessor, ProjectError> {
        self.prepare_with_state_inner(sample_rate, max_frames, true)
            .map(|prepared| prepared.processor)
    }

    pub fn prepare_patchable_with_state(
        self,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<PreparedNativeProject, ProjectError> {
        self.prepare_with_state_inner(sample_rate, max_frames, true)
    }

    /// Prepare with `registry` resolving custom nodes, replacing the registry
    /// the project was parsed with.
    pub fn prepare_with_registry(
        self,
        sample_rate: f32,
        max_frames: usize,
        registry: &Arc<NodeRegistry>,
    ) -> Result<NativeProcessor, ProjectError> {
        self.prepare_with_state_and_registry(sample_rate, max_frames, registry)
            .map(|prepared| prepared.processor)
    }

    pub fn prepare_patchable_with_registry(
        mut self,
        sample_rate: f32,
        max_frames: usize,
        registry: &Arc<NodeRegistry>,
    ) -> Result<NativeProcessor, ProjectError> {
        self.registry = Arc::clone(registry);
        self.prepare_with_state_inner(sample_rate, max_frames, true)
            .map(|prepared| prepared.processor)
    }

    pub fn prepare_with_state_and_registry(
        mut self,
        sample_rate: f32,
        max_frames: usize,
        registry: &Arc<NodeRegistry>,
    ) -> Result<PreparedNativeProject, ProjectError> {
        self.registry = Arc::clone(registry);
        self.prepare_with_state_inner(sample_rate, max_frames, false)
    }

    pub fn prepare_patchable_with_state_and_registry(
        mut self,
        sample_rate: f32,
        max_frames: usize,
        registry: &Arc<NodeRegistry>,
    ) -> Result<PreparedNativeProject, ProjectError> {
        self.registry = Arc::clone(registry);
        self.prepare_with_state_inner(sample_rate, max_frames, true)
    }

    fn prepare_with_state_inner(
        mut self,
        sample_rate: f32,
        max_frames: usize,
        patchable: bool,
    ) -> Result<PreparedNativeProject, ProjectError> {
        let document = self.document.take();
        #[allow(unused_mut)]
        let mut prepared_temporal: Vec<(u32, f32, Vec<TemporalFrame>, MainTemporalRecipe)> =
            Vec::with_capacity(self.temporal.len());
        #[cfg(not(feature = "pack-spectral"))]
        if !self.temporal.is_empty() {
            return Err(ProjectError::Invalid(
                "pack-spectral required for temporal analysis",
            ));
        }
        #[cfg(feature = "pack-spectral")]
        for entry in &self.temporal {
            let source = self
                .assets
                .iter()
                .find(|asset| asset.node == entry.node)
                .ok_or(ProjectError::Invalid("temporal source"))?;
            let source_frames = source.stereo.len() / 2;
            let analysis =
                analyze_temporal_stereo(&source.stereo, source.rate, 0..source_frames, 128)
                    .ok_or(ProjectError::Invalid("temporal analysis"))?;
            if analysis.frames.len() < 2 {
                return Err(ProjectError::Invalid("temporal frame count"));
            }
            let values = entry.recipe;
            let recipe = MainTemporalRecipe {
                smooth: entry.smooth,
                contrast: entry.contrast,
                shape: SpectralShape {
                    stretch: values[9],
                    tilt_mode: values[10] as u8,
                },
                add_flavor: if values[5] >= 0.5 {
                    AddFlavor::Driven {
                        waveform: values[0] as u8,
                        pulse_width: values[4],
                    }
                } else {
                    AddFlavor::SelfResynthesis
                },
                morph: MorphRecipe {
                    position: values[6],
                    depth: values[7],
                    curve: values[8] as u8,
                },
            };
            prepared_temporal.push((entry.node, entry.speed, analysis.frames, recipe));
        }
        let mut processor = NativeProcessor::prepare_with_registry_and_modulation(
            &self.graph,
            sample_rate,
            max_frames,
            patchable,
            self.io.as_ref(),
            self.modulation.as_ref(),
            &self.registry,
        )
        .map_err(ProjectError::Prepare)?;
        if self.document["signal"]
            .get("idleSleep")
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            processor.set_idle_sleep(true);
        }
        let mut loop_specs = Vec::new();
        let mut capture_capacity = 0;
        for node in &self.graph.nodes {
            // Disconnected non-patchable loops can be absent from the plan.
            let Some(caps) = processor.plan.node_capabilities(node.id) else {
                continue;
            };
            if !caps.capture_ring {
                continue;
            }
            let Some(frames) = processor.capture_capacity(node.id) else {
                continue;
            };
            if !processor.reserve_capture_staging(node.id, frames) {
                return Err(ProjectError::Invalid("capture staging allocation"));
            }
            capture_capacity = capture_capacity.max(frames);
            if records_takes(caps) {
                loop_specs.push((node.id as u32, frames));
            }
        }
        let loop_asset_nodes: BTreeSet<u32> = self
            .assets
            .iter()
            .filter_map(|asset| {
                self.graph
                    .nodes
                    .iter()
                    .find(|node| node.id == u64::from(asset.node))
                    .and_then(|node| {
                        records_takes(kind_capabilities(&node.kind, &self.registry))
                            .then_some(asset.node)
                    })
            })
            .collect();
        let loop_controls: Vec<_> = self
            .parameters
            .iter()
            .filter(|parameter| loop_asset_nodes.contains(&parameter.node))
            .map(|parameter| (parameter.node, parameter.id, parameter.value))
            .collect();
        for parameter in self.parameters {
            if !processor.has_prepared_node(parameter.node.into()) {
                continue;
            }
            if !processor.set_parameter(parameter.node.into(), parameter.id, parameter.value) {
                return Err(ProjectError::Invalid("unavailable parameter"));
            }
        }
        // The document's initial values are the audible state at sample zero.
        // Settle smoothing after applying them, before any asset or event can run.
        processor.reset_processing();
        let mut decoded_asset_bytes = 0usize;
        for asset in self.assets {
            if !processor.has_prepared_node(asset.node.into()) {
                continue;
            }
            let raw_floats = asset.stereo.len();
            let source_rate = asset.rate;
            if !processor.load_sample_stereo(asset.node.into(), asset.stereo, source_rate) {
                return Err(ProjectError::Invalid("unavailable sample slot"));
            }
            // Query the actual stored float count after loading (captures
            // upsampling/resampling performed by nodes such as Granulator).
            // Fall back to the conservative upper bound between raw and
            // target-rate resampled storage if a custom node omits export_resource.
            let stored_floats = processor
                .plan
                .export_node_resource(
                    asset.node.into(),
                    0,
                    manifold_node::resource::STEREO_PCM,
                    0,
                    &mut [],
                    &mut [],
                )
                .map(|(_, data_len)| data_len)
                .unwrap_or_else(|| {
                    if source_rate.is_finite()
                        && source_rate > 1.0
                        && sample_rate.is_finite()
                        && sample_rate > 1.0
                        && (source_rate - sample_rate).abs() >= 0.01
                    {
                        let raw_frames = raw_floats / 2;
                        let resampled_frames = ((raw_frames as f64 * f64::from(sample_rate)
                            / f64::from(source_rate))
                        .round() as usize)
                            .max(2);
                        raw_floats.max(resampled_frames.saturating_mul(2))
                    } else {
                        raw_floats
                    }
                });
            let asset_bytes = stored_floats
                .checked_mul(std::mem::size_of::<f32>())
                .ok_or(ProjectError::Invalid("asset byte size overflow"))?;
            decoded_asset_bytes = decoded_asset_bytes
                .checked_add(asset_bytes)
                .ok_or(ProjectError::Invalid("aggregate asset byte size overflow"))?;
        }
        for (node, id, value) in loop_controls {
            if !processor.set_parameter(node.into(), id, value) {
                return Err(ProjectError::Invalid("loop controls"));
            }
        }
        for (source, target) in self.sample_bindings {
            if !processor.has_prepared_node(target.into()) {
                continue;
            }
            if !processor.share_sample_region(source.into(), target.into()) {
                return Err(ProjectError::Invalid("unavailable sample binding"));
            }
        }
        for target in self.targets {
            if !processor.has_prepared_node(target.node.into()) {
                continue;
            }
            if !processor.load_partials_target(target.node.into(), target.index, target.partials) {
                return Err(ProjectError::Invalid("unavailable partial target"));
            }
        }
        for res in self.node_resources {
            let graph_morph =
                res.node == 0 && res.slot == 0 && res.kind == manifold_node::resource::MORPH_BANK;
            if !graph_morph && !processor.has_prepared_node(res.node.into()) {
                continue;
            }
            if !processor.receive_resource(
                res.node.into(),
                res.slot,
                res.kind,
                &res.meta,
                &res.data,
            ) {
                return Err(ProjectError::Invalid("unavailable node resource"));
            }
        }
        for (node, speed, frames, recipe) in prepared_temporal {
            if !processor.has_prepared_node(node.into()) {
                continue;
            }
            if !processor.load_main_temporal_frames(node.into(), frames, recipe)
                || !processor.set_main_temporal_speed(node.into(), speed)
            {
                return Err(ProjectError::Invalid("unavailable temporal source"));
            }
        }
        processor.current_parameter_values =
            self.host_parameters.iter().map(|p| p.initial).collect();
        processor.host_parameters = self.host_parameters;
        processor.poly_params = crate::poly_params::PolyParamTable::build(
            &self.graph,
            &processor.plan,
            &processor.host_parameters,
        );
        for &(node, _) in &loop_specs {
            processor.refresh_loop_parameter_values(node.into());
        }
        processor.refresh_parameter_values_from_plan();
        for binding in self.host_bindings {
            processor
                .slot_bindings
                .insert(binding.slot, binding.graph_parameter);
        }
        let node_identities = document["signal"]["nodes"]
            .as_array()
            .expect("validated graph nodes")
            .iter()
            .map(|node| {
                let id = node["id"].as_u64().expect("validated node ID");
                PreparedNodeIdentity {
                    id,
                    kind: node["type"]
                        .as_str()
                        .expect("validated node type")
                        .to_owned(),
                    path: self
                        .instances
                        .iter()
                        .find(|instance| u64::from(instance.node) == id)
                        .map(|instance| instance.path.clone()),
                }
            })
            .collect();
        Ok(PreparedNativeProject {
            processor,
            document,
            registry: self.registry,
            node_identities,
            inherited_parameters: Vec::new(),
            loop_history: Vec::new(),
            resource_history: Vec::new(),
            authored_history: false,
            sample_rate,
            loop_specs,
            capture_capacity,
            decoded_asset_bytes,
            endpoints: self.endpoints,
            instances: self.instances,
            presets: self.presets,
            preset_mod_routes: self.preset_mod_routes,
            preset_mod_route_specs: self.preset_mod_route_specs,
            resource_pool: self.resource_pool,
        })
    }
}

impl PreparedNativeProject {
    /// Checked byte footprint of decoded PCM assets installed into this
    /// prepared project.
    pub fn decoded_asset_bytes(&self) -> usize {
        self.decoded_asset_bytes
    }

    /// Build a [`crate::resource_budget::ResourceCharge`] from this prepared
    /// project's real compiled buffer/PDC/asset allocations plus caller-known
    /// voice and script heap footprints.
    pub fn resource_charge(
        &self,
        voices: usize,
        voice_state_bytes: usize,
        script_heap_bytes: usize,
    ) -> crate::resource_budget::ResourceCharge {
        crate::resource_budget::ResourceCharge {
            decoded_resources_bytes: self.decoded_asset_bytes,
            voices,
            voice_state_bytes,
            graph_buffer_bytes: self.processor.graph_buffer_bytes(),
            pdc_aligner_bytes: self.processor.pdc_buffer_bytes(),
            event_and_scratch_bytes: self.processor.event_scratch_bytes(),
            script_heap_bytes,
            retained_generations: 0,
            retained_generations_bytes: 0,
        }
    }
}
