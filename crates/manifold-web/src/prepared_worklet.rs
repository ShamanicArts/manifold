//! Experimental ownership transfer. Each handle belongs to one Wasm memory;
//! the preparer must stop accessing it before the audio agent starts. No ABI
//! operation here uses the instance's thread-local ENGINE or builds a graph.

use super::{
    ENGINE, WorkletEngine, decode_graph_event, ffi_guard, ffi_guard_void, process_engine,
    push_graph_event,
};
use manifold_core::graph::NodeId;
use std::ffi::c_void;

struct PreparedEngine {
    engine: WorkletEngine,
    identity: Vec<(NodeId, NodeId)>,
    mapped_identity: bool,
    inheritance: Vec<(NodeId, u32, NodeId)>,
    loops: Vec<(NodeId, NodeId, [f32; 7], u32)>,
    resources: Vec<(NodeId, NodeId)>,
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_prepared_version() -> u32 {
    ffi_guard(0, || 5)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_accepts_events(handle: *mut c_void, node: u32) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }.map_or(0, |prepared| {
            u32::from(prepared.engine.plan.accepts_events(node.into()))
        })
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_midi_trace_count(handle: *mut c_void) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .map_or(0, |prepared| prepared.engine.plan.midi_trace_count() as u32)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_midi_trace_field(
    handle: *mut c_void,
    index: u32,
    field: u32,
) -> u32 {
    ffi_guard(u32::MAX, || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .and_then(|prepared| prepared.engine.plan.midi_trace_entry(index as usize))
            .map_or(u32::MAX, |entry| super::midi_trace_field(entry, field))
    })
}

/// The audio owner alone queues bounded events into this engine, using the
/// actual upcoming block length. The existing Rust processor consumes them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_event_push(
    handle: *mut c_void,
    node: u32,
    offset: u32,
    kind: u32,
    channel: u32,
    note: u32,
    velocity: u32,
    value_bits: u32,
    frames: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(kind) = decode_graph_event(kind, channel, note, velocity, value_bits) else {
            return 0;
        };
        unsafe { handle.cast::<PreparedEngine>().as_mut() }.map_or(0, |prepared| {
            push_graph_event(&mut prepared.engine, node, offset, kind, frames)
        })
    })
}

/// Off-callback storage for each Wasm instance's distinct TLS and stack. The
/// caller retains the entire arena until all instances have relinquished it.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_prepared_allocate(bytes: u32, align: u32) -> *mut u8 {
    ffi_guard(std::ptr::null_mut(), || {
        let Ok(layout) = std::alloc::Layout::from_size_align(bytes as usize, align as usize) else {
            return std::ptr::null_mut();
        };
        if bytes == 0 {
            return std::ptr::null_mut();
        }
        unsafe { std::alloc::alloc_zeroed(layout) }
    })
}

/// Negative control for the allocator instrumentation (`allocation-probe` builds only).
#[cfg(feature = "allocation-probe")]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_prepared_probe_allocation() {
    ffi_guard_void(|| {
        drop(std::hint::black_box(Box::new(7_u32)));
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_prepared_take() -> *mut c_void {
    ffi_guard(std::ptr::null_mut(), || {
        ENGINE.with(|slot| {
            slot.borrow_mut()
                .take()
                .map_or(std::ptr::null_mut(), |engine| {
                    Box::into_raw(Box::new(PreparedEngine {
                        engine,
                        identity: Vec::new(),
                        mapped_identity: false,
                        inheritance: Vec::new(),
                        loops: Vec::new(),
                        resources: Vec::new(),
                    }))
                    .cast()
                })
        })
    })
}

/// # Safety
/// `handle` must be a live handle from prepared_take in this linear memory,
/// exclusively owned by this caller. The same requirement applies to all
/// handle operations below. Releasing it belongs outside the audio callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_release(handle: *mut c_void) {
    ffi_guard_void(|| {
        if !handle.is_null() {
            drop(unsafe { Box::from_raw(handle.cast::<PreparedEngine>()) });
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_input_ptr(handle: *mut c_void) -> *mut f32 {
    ffi_guard(std::ptr::null_mut(), || {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }
            .map_or(std::ptr::null_mut(), |prepared| {
                prepared.engine.input.as_mut_ptr()
            })
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_output_ptr(handle: *mut c_void) -> *const f32 {
    ffi_guard(std::ptr::null(), || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .map_or(std::ptr::null(), |prepared| prepared.engine.output.as_ptr())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_process(handle: *mut c_void, frames: u32) -> u32 {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }
            .map_or(0, |prepared| process_engine(&mut prepared.engine, frames))
    })) {
        Ok(code) => code,
        Err(_) => {
            zero_prepared_output(handle, frames);
            0
        }
    }
}

/// Zero the prepared engine output buffer after a caught audio-thread panic.
/// Allocation-free and lock-free: safe to run inside the audio callback.
fn zero_prepared_output(handle: *mut c_void, frames: u32) {
    if handle.is_null() {
        return;
    }
    let frames = frames as usize;
    if frames == 0 {
        return;
    }
    let prepared = unsafe { &mut *handle.cast::<PreparedEngine>() };
    if frames <= prepared.engine.capacity {
        prepared.engine.output.fill(0.0);
    }
}

/// Update host transport state for a prepared engine before the next process block. Zero allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_set_transport(
    handle: *mut c_void,
    playing: u32,
    tempo_bpm: f64,
    ppq_position: f64,
    bar_start_ppq: f64,
    time_sig_num: u32,
    time_sig_den: u32,
    valid: u32,
) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }.map_or(0, |prepared| {
            prepared
                .engine
                .plan
                .set_transport(manifold_core::TransportState {
                    playing: playing != 0,
                    tempo_bpm: if tempo_bpm.is_finite() && tempo_bpm > 0.0 {
                        tempo_bpm
                    } else {
                        120.0
                    },
                    ppq_position: if ppq_position.is_finite() {
                        ppq_position
                    } else {
                        0.0
                    },
                    bar_start_ppq: if bar_start_ppq.is_finite() {
                        bar_start_ppq
                    } else {
                        0.0
                    },
                    time_sig_num: time_sig_num.clamp(1, u16::MAX as u32) as u16,
                    time_sig_den: time_sig_den.clamp(1, u16::MAX as u32) as u16,
                    valid: valid != 0,
                });
            1
        })
    })
}

/// Enable or disable universal opt-in zero-CPU idle sleep on a prepared engine. Zero allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_set_idle_sleep(
    handle: *mut c_void,
    enabled: u32,
) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }.map_or(0, |prepared| {
            prepared.engine.plan.set_idle_sleep(enabled != 0);
            1
        })
    })
}

/// Set the RT-safe overload degradation tier (`0` = normal, `1` = soft degrade,
/// `2` = overload shedding) on a prepared engine. Zero allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_set_overload_tier(
    handle: *mut c_void,
    tier: u32,
) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }.map_or(0, |prepared| {
            prepared.engine.plan.set_overload_tier(tier.min(2) as u8);
            1
        })
    })
}

/// Set the user-selected quality mode (`0` = Auto, `1` = Studio, `2` = Live,
/// `3` = Eco) on a prepared engine. Zero allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_set_quality_mode(handle: *mut c_void, mode: u32) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }.map_or(0, |prepared| {
            prepared.engine.plan.set_quality_mode(mode.min(3) as u8);
            1
        })
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_parameter(
    handle: *mut c_void,
    node_id: u32,
    id: u32,
    value: f32,
) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }.map_or(0, |engine| {
            u32::from(engine.engine.plan.set_parameter(node_id.into(), id, value))
        })
    })
}

/// Transfer the core's eligible bounded processing history at an audio boundary.
/// Handles must be distinct and exclusively owned; this is not full resource
/// continuity or a named-identity mapping for arbitrary projects.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_transfer(
    next: *mut c_void,
    previous: *mut c_void,
) -> u32 {
    ffi_guard(0, || {
        if next.is_null() || previous.is_null() || next == previous {
            return 0;
        }
        let next = unsafe { &mut *next.cast::<PreparedEngine>() };
        let previous = unsafe { &mut *previous.cast::<PreparedEngine>() };
        // Loop control intent is kept in prepared storage: applying play to an
        // empty candidate before transferring its take would incorrectly stop it.
        for (new_node, old_node, parameters, inherited) in &mut next.loops {
            for id in 0..7 {
                if *inherited & (1 << id) != 0
                    && let Some(value) = previous.engine.plan.parameter_target(*old_node, id)
                {
                    parameters[id as usize] = value;
                }
            }
            let _ = new_node;
        }
        let mut loop_count = 0;
        // One-row slices avoid building another transfer vector at publication.
        for &(node, old, parameters, _) in &next.loops {
            loop_count += next
                .engine
                .plan
                .transfer_owned_loop_history(&mut previous.engine.plan, &[(node, old, parameters)]);
        }
        if !next.mapped_identity {
            next.engine
                .plan
                .transfer_live_state_from(&mut previous.engine.plan) as u32
                + loop_count as u32
        } else {
            for &(new_node, id, old_node) in &next.inheritance {
                if next.loops.iter().any(|entry| entry.0 == new_node) {
                    continue;
                }
                if let Some(value) = previous.engine.plan.parameter_target(old_node, id) {
                    // Preparation already installed unchanged targets. In
                    // particular, oscillator recipe setters must not rebuild the
                    // same coefficients repeatedly at each audio publication.
                    if next.engine.plan.parameter_target(new_node, id) != Some(value) {
                        next.engine.plan.set_parameter(new_node, id, value);
                    }
                }
            }
            let resources = next
                .engine
                .plan
                .transfer_owned_resource_history_by_resolver(
                    &mut previous.engine.plan,
                    &next.resources,
                    |id| {
                        next.identity
                            .iter()
                            .find(|pair| pair.0 == id)
                            .map(|pair| pair.1)
                    },
                );
            next.engine
                .plan
                .transfer_live_state_by_ids(&mut previous.engine.plan, &next.identity)
                as u32
                + loop_count as u32
                + resources as u32
        }
    })
}

/// Prepare compatible immutable Sample/FFT resource identity off callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_resource_identity(
    handle: *mut c_void,
    node: u32,
    old: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        if prepared
            .resources
            .iter()
            .any(|entry| entry.0 == NodeId::from(node) || entry.1 == NodeId::from(old))
        {
            return 0;
        }
        prepared.resources.push((node.into(), old.into()));
        1
    })
}

/// Pair a stateful node with its predecessor so its state (and up to seven
/// control-intent scalars, see `manifold_prepared_state_meta`) transfers
/// across the hot-swap. Prepared off callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_state_identity(
    handle: *mut c_void,
    node: u32,
    old: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        if prepared
            .loops
            .iter()
            .any(|entry| entry.0 == NodeId::from(node) || entry.1 == NodeId::from(old))
        {
            return 0;
        }
        prepared
            .loops
            .push((node.into(), old.into(), [0., 0., 0., 1., 0., 1., 0.5], 0));
        1
    })
}

/// Set one of the seven state-transfer meta scalars for a node paired by
/// `manifold_prepared_state_identity`; `inherit` keeps the predecessor's value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_state_meta(
    handle: *mut c_void,
    node: u32,
    id: u32,
    value: f32,
    inherit: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        let Some(entry) = prepared
            .loops
            .iter_mut()
            .find(|entry| entry.0 == NodeId::from(node))
        else {
            return 0;
        };
        if id > 6 || !value.is_finite() || inherit > 1 {
            return 0;
        }
        entry.2[id as usize] = value;
        if inherit != 0 {
            entry.3 |= 1 << id;
        }
        1
    })
}

/// Read one presentation meter of a prepared node; NaN means no such meter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_node_meter(
    handle: *mut c_void,
    node: u32,
    band: u32,
) -> f32 {
    ffi_guard(f32::NAN, || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .and_then(|prepared| prepared.engine.plan.node_meter(node.into(), band as usize))
            .unwrap_or(f32::NAN)
    })
}

/// Reusable command-argument buffer for a prepared engine (preallocated at prepare).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_command_args(handle: *mut c_void, len: u32) -> *mut f32 {
    ffi_guard(std::ptr::null_mut(), || {
        unsafe { handle.cast::<PreparedEngine>().as_mut() }.map_or(
            std::ptr::null_mut(),
            |prepared| {
                if len as usize > prepared.engine.command_args.len() {
                    return std::ptr::null_mut();
                }
                prepared.engine.command_args.as_mut_ptr()
            },
        )
    })
}

/// Apply a node-defined command (`CustomNode::apply_command`) to a prepared engine between blocks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_command(
    handle: *mut c_void,
    node_id: u32,
    opcode: u32,
    args_len: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        let len = args_len as usize;
        if len > prepared.engine.command_args.len() {
            return 0;
        }
        let WorkletEngine {
            plan, command_args, ..
        } = &mut prepared.engine;
        u32::from(plan.apply_node_command(node_id.into(), opcode, &command_args[..len]))
    })
}

/// Export a typed resource chunk from a prepared engine node into its preallocated export buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_resource_export(
    handle: *mut c_void,
    node_id: u32,
    slot: u32,
    kind: u32,
    offset: u32,
    max_meta: u32,
    max_data: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        let Some(total) = (max_meta as usize).checked_add(max_data as usize) else {
            return 0;
        };
        let engine = &mut prepared.engine;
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
        if total > engine.resource_export.len() {
            return 0;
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
            resource_export.copy_within(max_meta as usize..max_meta as usize + data_len, meta_len);
        }
        *resource_export_meta_len = meta_len;
        *resource_export_data_len = data_len;
        1
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_resource_export_meta_len(handle: *mut c_void) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .map_or(0, |p| p.engine.resource_export_meta_len as u32)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_resource_export_data_len(handle: *mut c_void) -> u32 {
    ffi_guard(0, || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .map_or(0, |p| p.engine.resource_export_data_len as u32)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_resource_export_ptr(handle: *mut c_void) -> *const f32 {
    ffi_guard(std::ptr::null(), || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .map_or(std::ptr::null(), |p| p.engine.resource_export.as_ptr())
    })
}

/// Stage a typed resource upload (`CustomNode::receive_resource`) on a prepared engine
/// between audio callbacks (control path only; never called inside `process`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_resource_begin(
    handle: *mut c_void,
    node_id: u32,
    slot: u32,
    kind: u32,
    meta_len: u32,
    data_len: u32,
) -> *mut f32 {
    ffi_guard(std::ptr::null_mut(), || {
        const MAX_RESOURCE_FLOATS: usize = manifold_core::node_abi::MAX_RESOURCE_STAGING_FLOATS;
        let Some(total) = (meta_len as usize).checked_add(data_len as usize) else {
            return std::ptr::null_mut();
        };
        if total > MAX_RESOURCE_FLOATS {
            return std::ptr::null_mut();
        }
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return std::ptr::null_mut();
        };
        let Ok(payload) = super::prepare_planar_buffer(1, total) else {
            return std::ptr::null_mut();
        };
        let upload = prepared
            .engine
            .resource_upload
            .insert(super::ResourceUpload {
                node: node_id,
                slot,
                kind,
                meta_len: meta_len as usize,
                payload,
            });
        upload.payload.as_mut_ptr()
    })
}

/// Deliver the staged resource to its prepared node between audio callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_resource_commit(handle: *mut c_void) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        let Some(upload) = prepared.engine.resource_upload.take() else {
            return 0;
        };
        let (meta, data) = upload.payload.split_at(upload.meta_len);
        u32::from(prepared.engine.plan.load_node_resource(
            upload.node.into(),
            upload.slot,
            upload.kind,
            meta,
            data,
        ))
    })
}

// Test-only instrumentation: count the actual Rust allocator calls through the
// `env.manifold_allocation_probe` import. Reading these counters allocates
// nothing. They do not measure JavaScript allocations. Release builds keep the
// default allocator and export none of this.
#[cfg(all(target_arch = "wasm32", feature = "allocation-probe"))]
mod allocation_probe {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU32, Ordering};
    static ALLOCATIONS: AtomicU32 = AtomicU32::new(0);
    static DEALLOCATIONS: AtomicU32 = AtomicU32::new(0);
    struct CountingAllocator;
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn manifold_allocation_probe(kind: u32);
    }
    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            unsafe {
                manifold_allocation_probe(1);
            }
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            unsafe { System.alloc(layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            unsafe {
                manifold_allocation_probe(1);
            }
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            unsafe {
                manifold_allocation_probe(1);
            }
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            unsafe { System.realloc(pointer, layout, size) }
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe {
                manifold_allocation_probe(2);
            }
            DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            unsafe { System.dealloc(pointer, layout) }
        }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn manifold_prepared_allocations() -> u32 {
        crate::ffi_guard(0, || ALLOCATIONS.load(Ordering::Relaxed))
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn manifold_prepared_deallocations() -> u32 {
        crate::ffi_guard(0, || DEALLOCATIONS.load(Ordering::Relaxed))
    }
}

/// Metadata construction belongs to the preparation owner, before handoff.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_identity(
    handle: *mut c_void,
    next: u32,
    previous: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        if prepared
            .identity
            .iter()
            .any(|(id, _)| *id == NodeId::from(next))
        {
            return 0;
        }
        prepared.identity.push((next.into(), previous.into()));
        1
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_inherit(
    handle: *mut c_void,
    next: u32,
    id: u32,
    previous: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        prepared
            .inheritance
            .push((next.into(), id, previous.into()));
        1
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_parameter_target(
    handle: *mut c_void,
    node: u32,
    id: u32,
) -> f32 {
    ffi_guard(f32::NAN, || {
        unsafe { handle.cast::<PreparedEngine>().as_ref() }
            .and_then(|prepared| prepared.engine.plan.parameter_target(node.into(), id))
            .unwrap_or(f32::NAN)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_identity_begin(handle: *mut c_void) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        prepared.mapped_identity = true;
        1
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_prepared_route(
    handle: *mut c_void,
    target: u32,
    input: u32,
    source: u32,
    output: u32,
) -> u32 {
    ffi_guard(0, || {
        let Some(prepared) = (unsafe { handle.cast::<PreparedEngine>().as_mut() }) else {
            return 0;
        };
        u32::from(
            prepared
                .engine
                .plan
                .set_route_from(
                    target.into(),
                    input as usize,
                    (source != 0).then_some((source.into(), output as usize)),
                )
                .is_ok(),
        )
    })
}
