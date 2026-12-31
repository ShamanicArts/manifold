//! Native YUP compiler and prepared, single-owner graph adapter.
use crate::port::{
    CompiledYdspGraph, YdspCompileOptions, YdspCompilerBackend, YdspDiagnostic, YdspError,
    YdspGraphMetadata, YdspMeterMeta, YdspParamMeta,
};
use manifold_node::events::EventKind;
use std::any::Any;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{self, NonNull};
use std::sync::Mutex;

const CHANNELS: usize = 32;

#[repr(C)]
#[derive(Default)]
struct Param {
    name: *const c_char,
    display_name: *const c_char,
    unit: *const c_char,
    minimum: f32,
    maximum: f32,
    initial: f32,
    step: f32,
    labels: usize,
    bipolar: i32,
}

unsafe extern "C" {
    fn manifold_ydsp_compiler_create() -> *mut c_void;
    fn manifold_ydsp_compiler_destroy(c: *mut c_void);
    fn manifold_ydsp_compile(
        c: *mut c_void,
        source: *const c_char,
        len: usize,
        base: *const c_char,
        base_len: usize,
        fast: i32,
        rate: f64,
        block: usize,
        graph: *mut *mut c_void,
        error: *mut c_char,
        cap: usize,
        diag: *mut c_char,
        diag_cap: usize,
    ) -> i32;
    fn manifold_ydsp_graph_destroy(g: *mut c_void);
    fn manifold_ydsp_graph_counts(
        g: *const c_void,
        inputs: *mut usize,
        outputs: *mut usize,
        event_in: *mut usize,
        event_out: *mut usize,
        params: *mut usize,
        meters: *mut usize,
        latency: *mut usize,
    ) -> i32;
    fn manifold_ydsp_graph_param_info(g: *const c_void, i: usize, param: *mut Param) -> i32;
    fn manifold_ydsp_graph_label(g: *const c_void, i: usize, j: usize) -> *const c_char;
    fn manifold_ydsp_graph_meter_name(
        g: *const c_void,
        i: usize,
        buf: *mut c_char,
        cap: usize,
    ) -> i32;
    fn manifold_ydsp_graph_set_param(g: *mut c_void, i: usize, value: f32);
    fn manifold_ydsp_graph_get_param(g: *const c_void, i: usize, value: *mut f32) -> i32;
    fn manifold_ydsp_graph_get_meter(g: *const c_void, i: usize, value: *mut f32) -> i32;
    fn manifold_ydsp_graph_push_midi_raw(
        g: *mut c_void,
        offset: u32,
        status: u8,
        a: u8,
        b: u8,
        len: u8,
    );
    fn manifold_ydsp_graph_transfer_persistent_state(dst: *mut c_void, src: *const c_void) -> i32;
    fn manifold_ydsp_graph_reset(g: *mut c_void);
    fn manifold_ydsp_graph_process(
        g: *mut c_void,
        inputs: *const *const f32,
        ni: usize,
        outputs: *const *mut f32,
        no: usize,
        frames: usize,
    ) -> i32;
}

struct Compiler(NonNull<c_void>);

// SAFETY: YUP has no compiler thread affinity. The mutex serializes all access.
unsafe impl Send for Compiler {}

impl Drop for Compiler {
    fn drop(&mut self) {
        // SAFETY: this is the sole owning handle returned by compiler_create.
        unsafe { manifold_ydsp_compiler_destroy(self.0.as_ptr()) }
    }
}

/// Shared control-thread compiler. Prepared graphs outlive the compiler independently.
pub struct YupYdspBackend {
    compiler: Mutex<Compiler>,
}

impl YupYdspBackend {
    pub fn new() -> Result<Self, YdspError> {
        // SAFETY: no arguments, null indicates construction failure.
        let raw = unsafe { manifold_ydsp_compiler_create() };
        let compiler =
            NonNull::new(raw).ok_or_else(|| YdspError::new("Cannot create YUP compiler"))?;
        Ok(Self {
            compiler: Mutex::new(Compiler(compiler)),
        })
    }
}

fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn diagnostic(line: &str) -> YdspDiagnostic {
    let mut fields = line.splitn(3, ':');
    let position = |s: &str| s.parse::<u32>().ok().filter(|n| *n != 0);
    YdspDiagnostic {
        line: fields.next().and_then(position),
        column: fields.next().and_then(position),
        message: fields.next().unwrap_or(line).to_owned(),
    }
}

impl YdspCompilerBackend for YupYdspBackend {
    fn backend_name(&self) -> &'static str {
        "yup-dsp-jit"
    }

    fn compile(
        &self,
        source: &str,
        options: &YdspCompileOptions,
    ) -> Result<Box<dyn CompiledYdspGraph>, YdspError> {
        let base = options.import_base_path.as_deref().unwrap_or_default();
        if source.contains('\0') || base.contains('\0') {
            return Err(YdspError::new("NUL in YDSP source or import path"));
        }
        let mut error = vec![0u8; 4096];
        let mut diagnostics = vec![0u8; 65536];
        let mut raw = ptr::null_mut();
        let compiler = self
            .compiler
            .lock()
            .map_err(|_| YdspError::new("YUP compiler poisoned"))?;
        // SAFETY: all buffers remain live for the synchronous call. The compiler
        // owns no borrowed strings on return and transfers the graph on success.
        let status = unsafe {
            manifold_ydsp_compile(
                compiler.0.as_ptr(),
                source.as_ptr().cast(),
                source.len(),
                base.as_ptr().cast(),
                base.len(),
                options.fast_math.into(),
                options.sample_rate,
                options.max_block_size,
                &mut raw,
                error.as_mut_ptr().cast(),
                error.len(),
                diagnostics.as_mut_ptr().cast(),
                diagnostics.len(),
            )
        };
        drop(compiler);
        if status != 0 {
            return Err(YdspError::with_diagnostics(
                text(&error),
                text(&diagnostics).lines().map(diagnostic).collect(),
            ));
        }
        let mut graph = YupCompiledGraph {
            raw: NonNull::new(raw).ok_or_else(|| YdspError::new("Missing YUP graph"))?,
            metadata: YdspGraphMetadata::default(),
        };
        graph.inspect()?;
        Ok(Box::new(graph))
    }
}

struct YupCompiledGraph {
    raw: NonNull<c_void>,
    metadata: YdspGraphMetadata,
}

// SAFETY: ownership moves between threads only between calls. No Sync impl,
// no concurrent access to YUP or to the wrapper's pending MIDI storage.
unsafe impl Send for YupCompiledGraph {}

impl Drop for YupCompiledGraph {
    fn drop(&mut self) {
        // SAFETY: sole owner, retired off the audio thread by the worker.
        unsafe { manifold_ydsp_graph_destroy(self.raw.as_ptr()) }
    }
}

impl YupCompiledGraph {
    fn inspect(&mut self) -> Result<(), YdspError> {
        let g = self.raw.as_ptr();
        let m = &mut self.metadata;
        let mut params = 0;
        let mut meters = 0;
        // SAFETY: graph is live and each output points to separate writable storage.
        let status = unsafe {
            manifold_ydsp_graph_counts(
                g,
                &mut m.num_audio_inputs,
                &mut m.num_audio_outputs,
                &mut m.num_event_inputs,
                &mut m.num_event_outputs,
                &mut params,
                &mut meters,
                &mut m.latency_samples,
            )
        };
        if status != 0 || m.num_audio_inputs > CHANNELS || m.num_audio_outputs > CHANNELS {
            return Err(YdspError::new("Invalid YUP stream counts"));
        }
        let copy = |s: *const c_char| {
            if s.is_null() {
                return Err(YdspError::new("Missing YUP metadata string"));
            }
            // SAFETY: called only with graph-owned NUL-terminated metadata during inspection.
            Ok(unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned())
        };
        for index in 0..params {
            let mut p = Param::default();
            // SAFETY: valid graph slot and matching repr(C) output.
            if unsafe { manifold_ydsp_graph_param_info(g, index, &mut p) } != 0 {
                return Err(YdspError::new("Cannot inspect YUP parameter"));
            }
            let mut discrete_labels = Vec::with_capacity(p.labels);
            for j in 0..p.labels {
                // SAFETY: bounded by this parameter's label count.
                discrete_labels.push(copy(unsafe { manifold_ydsp_graph_label(g, index, j) })?);
            }
            m.parameters.push(YdspParamMeta {
                index,
                name: copy(p.name)?,
                display_name: copy(p.display_name)?,
                unit: copy(p.unit)?,
                min: p.minimum,
                max: p.maximum,
                default: p.initial,
                step: p.step,
                discrete_labels,
                bipolar: p.bipolar != 0,
            });
        }
        let mut buf = vec![0u8; 256];
        for index in 0..meters {
            loop {
                // SAFETY: valid graph and writable buffer of the stated size.
                match unsafe {
                    manifold_ydsp_graph_meter_name(g, index, buf.as_mut_ptr().cast(), buf.len())
                } {
                    0 => break,
                    2 => buf.resize(buf.len() * 2, 0),
                    _ => return Err(YdspError::new("Cannot inspect YUP meter")),
                }
            }
            m.meters.push(YdspMeterMeta {
                index,
                name: text(&buf),
            });
        }
        Ok(())
    }
}

impl CompiledYdspGraph for YupCompiledGraph {
    fn metadata(&self) -> &YdspGraphMetadata {
        &self.metadata
    }

    fn set_parameter(&mut self, index: usize, value: f32) {
        // SAFETY: exclusive graph access, slot checked by the shim.
        unsafe { manifold_ydsp_graph_set_param(self.raw.as_ptr(), index, value) }
    }

    fn parameter_value(&self, index: usize) -> Option<f32> {
        let mut value = 0.0;
        // SAFETY: live graph, checked slot and writable scalar.
        let status = unsafe { manifold_ydsp_graph_get_param(self.raw.as_ptr(), index, &mut value) };
        (status == 0).then_some(value)
    }

    fn meter(&self, index: usize) -> Option<f32> {
        let mut value = 0.0;
        // SAFETY: live graph, checked slot and writable scalar.
        let status = unsafe { manifold_ydsp_graph_get_meter(self.raw.as_ptr(), index, &mut value) };
        (status == 0).then_some(value)
    }

    fn push_midi(&mut self, offset: u32, event: EventKind) {
        use EventKind::*;
        if matches!(event, AllNotesOff | Panic) {
            let controller = if matches!(event, Panic) { 120 } else { 123 };
            for channel in 0..16 {
                // SAFETY: bounded, copied channel messages. Global stops cover all channels.
                unsafe {
                    manifold_ydsp_graph_push_midi_raw(
                        self.raw.as_ptr(),
                        offset,
                        0xb0 | channel,
                        controller,
                        0,
                        3,
                    )
                }
            }
            return;
        }
        let (status, channel, a, b) = match event.into_legacy_midi() {
            NoteOn {
                channel,
                note,
                velocity,
            } => (0x90, channel, note, velocity),
            NoteOff { channel, note } => (0x80, channel, note, 0),
            ControlChange {
                channel,
                controller,
                value,
            } => (0xb0, channel, controller, value),
            ChannelPressure { channel, pressure } => (0xd0, channel, pressure, 0),
            PolyPressure {
                channel,
                note,
                pressure,
            } => (0xa0, channel, note, pressure),
            PitchBend { channel, value } => {
                (0xe0, channel, (value & 127) as u8, (value >> 7) as u8)
            }
            _ => return,
        };
        if channel < 16 {
            let len = if status == 0xd0 { 2 } else { 3 };
            // SAFETY: shim copies these bytes into bounded storage or drops the event.
            unsafe {
                manifold_ydsp_graph_push_midi_raw(
                    self.raw.as_ptr(),
                    offset,
                    status | channel,
                    a,
                    b,
                    len,
                )
            }
        }
    }

    fn transfer_persistent_state_from(&mut self, previous: &dyn CompiledYdspGraph) -> bool {
        let Some(old) = previous.as_any().downcast_ref::<Self>() else {
            return false;
        };
        // SAFETY: disjoint graphs of the same backend, both borrowed through the call.
        unsafe {
            manifold_ydsp_graph_transfer_persistent_state(self.raw.as_ptr(), old.raw.as_ptr()) != 0
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn reset(&mut self) {
        // SAFETY: exclusive access between blocks.
        unsafe { manifold_ydsp_graph_reset(self.raw.as_ptr()) }
    }

    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]], frames: usize) {
        let ni = self.metadata.num_audio_inputs;
        let no = self.metadata.num_audio_outputs;
        let mut src = [ptr::null(); CHANNELS];
        let mut dst = [ptr::null_mut(); CHANNELS];
        let valid = inputs.len() >= ni
            && outputs.len() >= no
            && inputs[..ni].iter().all(|s| s.len() >= frames)
            && outputs[..no].iter().all(|s| s.len() >= frames);
        if valid {
            for (ptr, slice) in src.iter_mut().zip(&inputs[..ni]) {
                *ptr = slice.as_ptr();
            }
            for (ptr, slice) in dst.iter_mut().zip(&mut outputs[..no]) {
                *ptr = slice.as_mut_ptr();
            }
            // SAFETY: counts bounded during inspection, lengths checked above.
            // YUP borrows the disjoint slices only for the duration of process.
            let status = unsafe {
                manifold_ydsp_graph_process(
                    self.raw.as_ptr(),
                    src.as_ptr(),
                    ni,
                    dst.as_ptr(),
                    no,
                    frames,
                )
            };
            if status == 0 {
                return;
            }
        }
        for output in outputs.iter_mut().take(no) {
            let n = frames.min(output.len());
            output[..n].fill(0.0);
        }
    }
}
