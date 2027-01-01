use super::*;

/// Maximum f32 values in one staged resource (meta + data): shared single
/// source of truth with `manifold-node` dynamic packs (10 min 48 kHz stereo + metadata).
const MAX_RESOURCE_FLOATS: usize = manifold_core::node_abi::MAX_RESOURCE_STAGING_FLOATS;
/// Maximum f32 arguments for one node command (matches 2-slot MidiClip's
/// 512-note slot capacity: 3 header floats + 512 * 5 note words = 2563).
const MAX_COMMAND_ARGS: usize = 2563;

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
    ffi_guard(std::ptr::null_mut(), || {
        let Some(total) = (meta_len as usize).checked_add(data_len as usize) else {
            return std::ptr::null_mut();
        };
        if total > MAX_RESOURCE_FLOATS {
            return std::ptr::null_mut();
        }
        ENGINE.with(|slot_cell| {
            slot_cell
                .borrow_mut()
                .as_mut()
                .map_or(std::ptr::null_mut(), |engine| {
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
    })
}

/// Deliver the staged resource to its node between process calls.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_commit() -> u32 {
    ffi_guard(0, || {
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
    })
}

/// Reusable argument staging for [`manifold_command`]; returns null if too long.
/// When a `manifold_graph_begin` builder is active (before `manifold_prepare`),
/// stages into the builder so graph-level `node_id == 0` modulation sources and
/// routes can be registered prior to compilation and dead-node pruning.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_command_args(len: u32) -> *mut f32 {
    ffi_guard(std::ptr::null_mut(), || {
        if len as usize > MAX_COMMAND_ARGS {
            return std::ptr::null_mut();
        }
        let builder_ptr = GRAPH_BUILDER.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map_or(std::ptr::null_mut(), |builder| {
                    if builder.command_args.len() < MAX_COMMAND_ARGS {
                        builder.command_args.resize(MAX_COMMAND_ARGS, 0.0);
                    }
                    builder.command_args.as_mut_ptr()
                })
        });
        if !builder_ptr.is_null() {
            return builder_ptr;
        }
        ENGINE.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map_or(std::ptr::null_mut(), |engine| {
                    if engine.command_args.len() < MAX_COMMAND_ARGS {
                        engine.command_args.resize(MAX_COMMAND_ARGS, 0.0);
                    }
                    engine.command_args.as_mut_ptr()
                })
        })
    })
}

/// Apply a node-defined command (`CustomNode::apply_command`) or graph-level
/// command (`node_id == 0`) between process calls (or during graph build).
#[unsafe(no_mangle)]
pub extern "C" fn manifold_command(node_id: u32, opcode: u32, args_len: u32) -> u32 {
    ffi_guard(0, || {
        if node_id == 0 {
            let handled = GRAPH_BUILDER.with(|slot| {
                slot.borrow_mut().as_mut().map(|builder| {
                    let len = args_len as usize;
                    if len > builder.command_args.len() {
                        return 0;
                    }
                    u32::from(
                        builder
                            .modulation
                            .apply_graph_command(opcode, &builder.command_args[..len]),
                    )
                })
            });
            if let Some(result) = handled {
                return result;
            }
        }
        ENGINE.with(|slot| {
            slot.borrow_mut().as_mut().map_or(0, |engine| {
                let len = args_len as usize;
                if len > engine.command_args.len() {
                    return 0;
                }
                let WorkletEngine {
                    plan, command_args, ..
                } = engine;
                u32::from(plan.apply_node_command(node_id.into(), opcode, &command_args[..len]))
            })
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
    ffi_guard(0, || {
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
                let Some((meta_len, data_len)) = plan.export_node_resource(
                    node_id.into(),
                    slot,
                    kind,
                    offset,
                    meta_buf,
                    data_buf,
                ) else {
                    return 0;
                };
                if meta_len > max_meta as usize || data_len > max_data as usize {
                    return 0;
                }
                if meta_len < max_meta as usize && data_len > 0 {
                    resource_export
                        .copy_within(max_meta as usize..max_meta as usize + data_len, meta_len);
                }
                *resource_export_meta_len = meta_len;
                *resource_export_data_len = data_len;
                1
            })
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_export_meta_len() -> u32 {
    ffi_guard(0, || {
        ENGINE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map_or(0, |engine| engine.resource_export_meta_len as u32)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_export_data_len() -> u32 {
    ffi_guard(0, || {
        ENGINE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map_or(0, |engine| engine.resource_export_data_len as u32)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_resource_export_ptr() -> *const f32 {
    ffi_guard(std::ptr::null(), || {
        ENGINE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map_or(std::ptr::null(), |engine| engine.resource_export.as_ptr())
        })
    })
}
