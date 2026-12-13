use super::*;

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_begin(node_id: u32, frames: u32, source_rate: f32) -> u32 {
    if frames == 0
        || !source_rate.is_finite()
        || !(8_000.0..=384_000.0).contains(&source_rate)
    {
        return 0;
    }
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Ok(stereo) = prepare_planar_buffer(2, frames as usize) else {
                return 0;
            };
            engine.sample_upload = Some((node_id, source_rate, stereo));
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_ptr() -> *mut f32 {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|engine| engine.sample_upload.as_mut())
            .map_or(std::ptr::null_mut(), |(_, _, samples)| samples.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_commit() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some((node_id, source_rate, samples)) = engine.sample_upload.take() else {
                return 0;
            };
            u32::from(
                engine
                    .plan
                    .load_sample_stereo(node_id.into(), samples, source_rate),
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_share(source_node: u32, target_node: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(
                engine
                    .plan
                    .share_sample_region(source_node.into(), target_node.into()),
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_region_binding_valid(source_node: u32, target_node: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow().as_ref().map_or(0, |engine| {
            u32::from(
                source_node != target_node
                    && engine.plan.accepts_sample_region(source_node.into())
                    && engine.plan.accepts_sample_region(target_node.into()),
            )
        })
    })
}

/// Reserve a replacement for a running SampleInstrument. The browser fills
/// this storage in bounded control messages before a separate publication.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_publish_begin(
    node_id: u32,
    frames: u32,
    source_rate: f32,
) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            if engine.sample_replace_upload.is_some()
                || !(engine.plan.accepts_sample_instrument(node_id.into())
                    || engine.plan.accepts_sample_region(node_id.into()))
            {
                return 0;
            }
            let Some(upload) = StereoSampleUpload::new(frames as usize, source_rate) else {
                return 0;
            };
            engine.sample_replace_upload = Some((node_id, upload));
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_publish_ptr() -> *mut f32 {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|engine| engine.sample_replace_upload.as_mut())
            .map_or(std::ptr::null_mut(), |(_, upload)| upload.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_publish_prepare_chunk(start_frame: u32, frames: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            engine
                .sample_replace_upload
                .as_mut()
                .map_or(0, |(_, upload)| {
                    u32::from(upload.prepare_next(start_frame as usize, frames as usize))
                })
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_publish_validate(start_frame: u32, frames: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            engine
                .sample_replace_upload
                .as_mut()
                .map_or(0, |(_, upload)| {
                    u32::from(upload.validate_next(start_frame as usize, frames as usize))
                })
        })
    })
}

/// Move a completed replacement into the instrument between process calls.
/// Rejection leaves the current source untouched.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_publish_commit() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            if !engine
                .sample_replace_upload
                .as_ref()
                .is_some_and(|(_, upload)| upload.is_complete())
            {
                return 0;
            }
            let Some((node_id, upload)) = engine.sample_replace_upload.take() else {
                return 0;
            };
            let Some(source) = upload.finish() else {
                return 0;
            };
            u32::from(if engine.plan.accepts_sample_region(node_id.into()) {
                engine
                    .plan
                    .publish_validated_sample_to_region(node_id.into(), source)
            } else {
                engine
                    .plan
                    .publish_validated_sample_to_instrument(node_id.into(), source)
            })
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_sample_cancel() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(engine.sample_replace_upload.take().is_some())
        })
    })
}

/// Begin a fixed-capacity, version-1 partial upload. Each entry is four f32s:
/// frequency, amplitude, phase, and stored decay rate.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_partials_begin(node_id: u32, count: u32, fundamental: f32) -> u32 {
    manifold_partials_begin_target(node_id, 0, count, fundamental)
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_partials_begin_target(
    node_id: u32,
    target: u32,
    count: u32,
    fundamental: f32,
) -> u32 {
    if count as usize > MAX_PARTIALS || !fundamental.is_finite() || fundamental <= 0.0 {
        return 0;
    }
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let mut partials = PartialSet::default();
            partials.fundamental = fundamental;
            partials.count = count as usize;
            engine.partial_upload = Some((node_id, target, partials));
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_partials_ptr() -> *mut f32 {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|engine| engine.partial_upload.as_mut())
            .map_or(std::ptr::null_mut(), |(_, _, set)| {
                set.partials.as_mut_ptr().cast()
            })
    })
}

/// Validate the whole upload, then install it between process blocks.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_partials_commit() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some((node_id, target, partials)) = engine.partial_upload.take() else {
                return 0;
            };
            u32::from(
                engine
                    .plan
                    .load_partials_target(node_id.into(), target, partials),
            )
        })
    })
}

/// Upload up to 256 uniformly spaced prepared Main source targets. Each frame
/// occupies two header floats (partial count, fundamental) and 32 partials of
/// four floats. The entire table is validated before replacing the old one.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_begin(node_id: u32, frames: u32) -> u32 {
    if frames < 2 || frames as usize > MAX_MAIN_TEMPORAL_TARGETS {
        return 0;
    }
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            engine.temporal_upload =
                Some((node_id, vec![0.0; frames as usize * (2 + MAX_PARTIALS * 4)]));
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_ptr() -> *mut f32 {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|engine| engine.temporal_upload.as_mut())
            .map_or(std::ptr::null_mut(), |(_, values)| values.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_commit() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some((node_id, values)) = engine.temporal_upload.take() else {
                return 0;
            };
            let stride = 2 + MAX_PARTIALS * 4;
            let mut targets = Vec::with_capacity(values.len() / stride);
            for frame in values.chunks_exact(stride) {
                let count = frame[0];
                if !count.is_finite()
                    || count.fract() != 0.0
                    || !(0.0..=MAX_PARTIALS as f32).contains(&count)
                {
                    return 0;
                }
                let mut set = PartialSet {
                    fundamental: frame[1],
                    count: count as usize,
                    ..PartialSet::default()
                };
                for (index, partial) in frame[2..2 + set.count * 4].chunks_exact(4).enumerate() {
                    set.partials[index] = Partial {
                        frequency: partial[0],
                        amplitude: partial[1],
                        phase: partial[2],
                        decay_rate: partial[3],
                    };
                }
                if !set.validate() {
                    return 0;
                }
                targets.push(set);
            }
            u32::from(
                engine
                    .plan
                    .load_main_temporal_targets(node_id.into(), targets),
            )
        })
    })
}

/// Upload the extractor's original source frames. One count float precedes
/// frames of position, fundamental, partial count and 32 four-float partials.
/// The ten-float recipe is published separately before commit.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_raw_begin(node_id: u32, frames: u32) -> u32 {
    if frames < 2 || frames as usize > MAX_TEMPORAL_FRAMES {
        return 0;
    }
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            engine.temporal_raw_upload = Some((
                node_id,
                vec![0.0; 1 + frames as usize * (3 + MAX_PARTIALS * 4)],
                [0.6, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 2.0],
            ));
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_raw_ptr() -> *mut f32 {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|engine| engine.temporal_raw_upload.as_mut())
            .map_or(std::ptr::null_mut(), |(_, values, _)| values.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_raw_recipe_ptr() -> *mut f32 {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|engine| engine.temporal_raw_upload.as_mut())
            .map_or(std::ptr::null_mut(), |(_, _, recipe)| recipe.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_raw_commit() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some((node_id, values, controls)) = engine.temporal_raw_upload.take() else {
                return 0;
            };
            let count = (values.len() - 1) / (3 + MAX_PARTIALS * 4);
            if values[0] != count as f32
                || controls.iter().any(|value| !value.is_finite())
                || controls[3].fract() != 0.0
                || controls[4].fract() != 0.0
                || controls[5].fract() != 0.0
                || controls[9].fract() != 0.0
                || !(0.0..=1.0).contains(&controls[4])
                || !(0.0..=2.0).contains(&controls[3])
                || !(0.0..=7.0).contains(&controls[5])
                || !(0.0..=2.0).contains(&controls[9])
            {
                return 0;
            }
            let mut frames = Vec::with_capacity(count);
            for packed in values[1..].chunks_exact(3 + MAX_PARTIALS * 4) {
                let active = packed[2];
                if !active.is_finite()
                    || active.fract() != 0.0
                    || !(0.0..=MAX_PARTIALS as f32).contains(&active)
                {
                    return 0;
                }
                let mut partials = PartialSet {
                    fundamental: packed[1],
                    count: active as usize,
                    ..PartialSet::default()
                };
                for (index, fields) in packed[3..3 + partials.count * 4]
                    .chunks_exact(4)
                    .enumerate()
                {
                    partials.partials[index] = Partial {
                        frequency: fields[0],
                        amplitude: fields[1],
                        phase: fields[2],
                        decay_rate: fields[3],
                    };
                }
                frames.push(TemporalFrame {
                    position: packed[0],
                    source_start: 0,
                    rms: 0.0,
                    brightness: 0.0,
                    partials,
                });
            }
            let recipe = MainTemporalRecipe {
                smooth: controls[0],
                contrast: controls[1],
                shape: SpectralShape {
                    stretch: controls[2],
                    tilt_mode: controls[3] as u8,
                },
                add_flavor: if controls[4] >= 0.5 {
                    AddFlavor::Driven {
                        waveform: controls[5] as u8,
                        pulse_width: controls[6],
                    }
                } else {
                    AddFlavor::SelfResynthesis
                },
                morph: MorphRecipe {
                    position: controls[7],
                    depth: controls[8],
                    curve: controls[9] as u8,
                },
            };
            u32::from(
                engine
                    .plan
                    .load_main_temporal_frames(node_id.into(), frames, recipe),
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_clear(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(engine.plan.clear_main_temporal_targets(node_id.into()))
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_temporal_speed(node_id: u32, speed: f32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(engine.plan.set_main_temporal_speed(node_id.into(), speed))
        })
    })
}


/// Maximum f32 values in one staged resource (meta + data): 10 minutes of
/// 48 kHz stereo. Larger assets must be streamed by the node's own protocol.
const MAX_RESOURCE_FLOATS: usize = 48_000 * 600 * 2;
/// Maximum f32 arguments for one node command.
const MAX_COMMAND_ARGS: usize = 64;

/// Stage a typed resource (`manifold_node::resource` kind) for a pack/custom
/// node. Returns a pointer to `meta_len + data_len` floats (meta first), or null.
/// Control path only: allocates here, never in `manifold_process`.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_begin(
    node_id: u32,
    slot: u32,
    kind: u32,
    meta_len: u32,
    data_len: u32,
) -> *mut f32 {
    let Some(total) = (meta_len as usize).checked_add(data_len as usize) else {
        return std::ptr::null_mut();
    };
    if total > MAX_RESOURCE_FLOATS {
        return std::ptr::null_mut();
    }
    ENGINE.with(|slot_cell| {
        slot_cell.borrow_mut().as_mut().map_or(std::ptr::null_mut(), |engine| {
            let Ok(payload) = prepare_planar_buffer(1, total) else {
                return std::ptr::null_mut();
            };
            let upload = engine.resource_upload.insert(ResourceUpload {
                node: node_id,
                slot,
                kind,
                meta_len: meta_len as usize,
                payload,
            });
            upload.payload.as_mut_ptr()
        })
    })
}

/// Deliver the staged resource to its node between process calls.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_commit() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some(upload) = engine.resource_upload.take() else {
                return 0;
            };
            let (meta, data) = upload.payload.split_at(upload.meta_len);
            u32::from(engine.plan.load_node_resource(
                upload.node.into(),
                upload.slot,
                upload.kind,
                meta,
                data,
            ))
        })
    })
}

/// Reusable argument staging for [`manifold_command`]; returns null if too long.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_command_args(len: u32) -> *mut f32 {
    if len as usize > MAX_COMMAND_ARGS {
        return std::ptr::null_mut();
    }
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(std::ptr::null_mut(), |engine| {
            if engine.command_args.len() < MAX_COMMAND_ARGS {
                engine.command_args.resize(MAX_COMMAND_ARGS, 0.0);
            }
            engine.command_args.as_mut_ptr()
        })
    })
}

/// Apply a node-defined command (`CustomNode::apply_command`) between process calls.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_command(node_id: u32, opcode: u32, args_len: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let len = args_len as usize;
            if len > engine.command_args.len() {
                return 0;
            }
            let WorkletEngine { plan, command_args, .. } = engine;
            u32::from(plan.apply_node_command(node_id.into(), opcode, &command_args[..len]))
        })
    })
}

/// Export a typed resource (or probe `(total_meta, total_data)` when `max_meta == 0 && max_data == 0`)
/// from a pack/custom node between process calls. Result is packed contiguously as `[meta..., data...]`
/// at [`manifold_resource_export_ptr`].
#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_export(
    node_id: u32,
    slot: u32,
    kind: u32,
    offset: u32,
    max_meta: u32,
    max_data: u32,
) -> u32 {
    let Some(total) = (max_meta as usize).checked_add(max_data as usize) else {
        return 0;
    };
    if total > MAX_RESOURCE_FLOATS {
        return 0;
    }
    ENGINE.with(|cell| {
        cell.borrow_mut().as_mut().map_or(0, |engine| {
            engine.resource_export_meta_len = 0;
            engine.resource_export_data_len = 0;
            if total == 0 {
                let Some((meta_len, data_len)) = engine.plan.export_node_resource(
                    node_id.into(),
                    slot,
                    kind,
                    offset,
                    &mut [],
                    &mut [],
                ) else {
                    return 0;
                };
                engine.resource_export_meta_len = meta_len;
                engine.resource_export_data_len = data_len;
                return 1;
            }
            if engine.resource_export.len() < total {
                engine.resource_export.resize(total, 0.0);
            }
            let WorkletEngine {
                plan,
                resource_export,
                resource_export_meta_len,
                resource_export_data_len,
                ..
            } = engine;
            let (meta_buf, rest) = resource_export.split_at_mut(max_meta as usize);
            let data_buf = &mut rest[..max_data as usize];
            let Some((meta_len, data_len)) =
                plan.export_node_resource(node_id.into(), slot, kind, offset, meta_buf, data_buf)
            else {
                return 0;
            };
            if meta_len > max_meta as usize || data_len > max_data as usize {
                return 0;
            }
            if meta_len < max_meta as usize && data_len > 0 {
                resource_export.copy_within(
                    max_meta as usize..max_meta as usize + data_len,
                    meta_len,
                );
            }
            *resource_export_meta_len = meta_len;
            *resource_export_data_len = data_len;
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_export_meta_len() -> u32 {
    ENGINE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map_or(0, |engine| engine.resource_export_meta_len as u32)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_export_data_len() -> u32 {
    ENGINE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map_or(0, |engine| engine.resource_export_data_len as u32)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_export_ptr() -> *const f32 {
    ENGINE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map_or(std::ptr::null(), |engine| engine.resource_export.as_ptr())
    })
}
