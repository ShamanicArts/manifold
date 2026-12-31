//! Control-side compilation and bounded ownership exchange with the audio thread.
use crate::node::MAX_YDSP_CHANNELS;
use crate::port::*;
use crossbeam_queue::ArrayQueue;
use serde_json::json;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::{thread, time::Duration};

pub const MAX_YDSP_SOURCE_BYTES: usize = 256 * 1024;
pub(crate) type Graph = Box<dyn CompiledYdspGraph>;

pub(crate) struct PendingGraph {
    pub graph: Graph,
    pub rate: f64,
    pub generation: u64,
}

struct Compiler {
    backend: Arc<dyn YdspCompilerBackend>,
    options: YdspCompileOptions,
    source: String,
    initial: Option<Graph>,
    active_meta: YdspGraphMetadata,
    generation: u64,
    status: YdspCompileStatus,
}

impl Compiler {
    fn build(&self, source: &str) -> Result<Graph, YdspError> {
        let graph = self.backend.compile(source, &self.options)?;
        validate(graph.metadata())?;
        Ok(graph)
    }

    fn serialize_status(&self) -> Vec<u8> {
        let params: Vec<_> = self
            .active_meta
            .parameters
            .iter()
            .enumerate()
            .map(|(slot, p)| {
                json!({
                    "id": slot,
                    "index": p.index,
                    "name": p.name,
                    "displayName": if p.display_name.trim().is_empty() { &p.name } else { &p.display_name },
                    "unit": p.unit,
                    "min": p.min,
                    "max": p.max,
                    "default": p.default,
                    "step": p.step,
                    "discrete": !p.discrete_labels.is_empty() || p.step >= 1.0,
                    "discreteLabels": p.discrete_labels,
                    "bipolar": p.bipolar,
                })
            })
            .collect();
        let meters: Vec<_> = self
            .active_meta
            .meters
            .iter()
            .map(|m| json!({ "index": m.index, "name": m.name }))
            .collect();
        let last_error = self.status.last_error.as_ref().map(|e| {
            json!({
                "summary": e.summary,
                "diagnostics": e.diagnostics.iter().map(|d| json!({
                    "line": d.line,
                    "column": d.column,
                    "message": d.message,
                })).collect::<Vec<_>>(),
            })
        });
        let payload = json!({
            "schemaVersion": 1,
            "backend": self.backend.backend_name(),
            "generation": self.generation,
            "compileAttempts": self.status.compile_attempts,
            "audioInputs": self.active_meta.num_audio_inputs,
            "audioOutputs": self.active_meta.num_audio_outputs,
            "eventInputs": self.active_meta.num_event_inputs,
            "latencySamples": self.active_meta.latency_samples,
            "params": params,
            "meters": meters,
            "lastError": last_error,
        });
        serde_json::to_vec(&payload).unwrap_or_default()
    }
}

pub(crate) fn validate(meta: &YdspGraphMetadata) -> Result<(), YdspError> {
    if meta.num_audio_inputs > MAX_YDSP_CHANNELS || meta.num_audio_outputs > MAX_YDSP_CHANNELS {
        return Err(YdspError::new("YDSP channel limit exceeded"));
    }
    for p in &meta.parameters {
        if !p.min.is_finite() || !p.max.is_finite() || !(p.min..=p.max).contains(&p.default) {
            return Err(YdspError::new("Invalid YDSP parameter range"));
        }
    }
    Ok(())
}

pub(crate) struct Exchange {
    pub incoming: ArrayQueue<PendingGraph>,
    pub retired: ArrayQueue<Graph>,
    pub status_updates: ArrayQueue<Vec<u8>>,
    pub retired_status: ArrayQueue<Vec<u8>>,
    pub fast_math: AtomicBool,
    pub active: AtomicU64,
    free: ArrayQueue<Vec<u8>>,
    requests: ArrayQueue<Vec<u8>>,
    compiler: Mutex<Compiler>,
}

/// One handle and factory address one live stream, including its replacement plans.
#[derive(Clone)]
pub struct YdspLiveHandle(pub(crate) Arc<Exchange>);

impl YdspLiveHandle {
    pub(crate) fn new(
        backend: Arc<dyn YdspCompilerBackend>,
        options: YdspCompileOptions,
        source: String,
        initial: Graph,
    ) -> Result<Self, YdspError> {
        let free = ArrayQueue::new(4);
        for _ in 0..free.capacity() {
            free.push(Vec::with_capacity(MAX_YDSP_SOURCE_BYTES))
                .unwrap();
        }
        let active_meta = initial.metadata().clone();
        let compiler = Compiler {
            backend,
            options: options.clone(),
            source,
            initial: Some(initial),
            active_meta,
            generation: 0,
            status: YdspCompileStatus {
                active_generation: 0,
                compile_attempts: 0,
                last_error: None,
            },
        };
        let initial_status = compiler.serialize_status();
        let status_updates = ArrayQueue::new(4);
        let _ = status_updates.push(initial_status);

        let handle = Self(Arc::new(Exchange {
            incoming: ArrayQueue::new(4),
            retired: ArrayQueue::new(8),
            status_updates,
            retired_status: ArrayQueue::new(8),
            fast_math: AtomicBool::new(options.fast_math),
            active: AtomicU64::new(0),
            requests: ArrayQueue::new(free.capacity()),
            free,
            compiler: Mutex::new(compiler),
        }));
        let weak = Arc::downgrade(&handle.0);
        thread::Builder::new()
            .name("ydsp-compile".into())
            .spawn(move || {
                while let Some(exchange) = weak.upgrade() {
                    let handle = Self(exchange);
                    while let Some(bytes) = handle.0.requests.pop() {
                        if let Ok(source) = std::str::from_utf8(&bytes) {
                            let _ = handle.compile_source(source);
                        }
                        handle.recycle(bytes);
                    }
                    drop(handle);
                    thread::park_timeout(Duration::from_millis(5));
                }
            })
            .map_err(|e| YdspError::new(e.to_string()))?;
        Ok(handle)
    }

    pub(crate) fn prepare(&self, rate: f64) -> Result<(PendingGraph, Vec<u8>), YdspError> {
        let mut compiler = self.0.compiler.lock().unwrap();
        compiler.options.fast_math = self.0.fast_math.load(Ordering::Relaxed);
        let initial = compiler.initial.take();
        let graph = match initial {
            Some(graph) if compiler.options.sample_rate == rate => graph,
            _ => {
                compiler.options.sample_rate = rate;
                compiler.build(&compiler.source)?
            }
        };
        compiler.active_meta = graph.metadata().clone();
        let status_bytes = compiler.serialize_status();
        Ok((
            PendingGraph {
                graph,
                rate,
                generation: compiler.generation,
            },
            status_bytes,
        ))
    }

    pub fn active_generation(&self) -> u64 {
        self.0.active.load(Ordering::Acquire)
    }

    pub fn status(&self) -> YdspCompileStatus {
        let mut status = self.0.compiler.lock().unwrap().status.clone();
        status.active_generation = self.active_generation();
        status
    }

    pub fn last_error(&self) -> Option<YdspError> {
        self.status().last_error
    }

    /// Control thread only. Retired instances are reclaimed before the next compile.
    pub fn compile_source(
        &self,
        source: impl Into<String>,
    ) -> Result<YdspCompileStatus, YdspError> {
        let source = source.into();
        let mut compiler = self.0.compiler.lock().unwrap();
        while self.0.retired.pop().is_some() {}
        while self.0.retired_status.pop().is_some() {}
        compiler.status.compile_attempts += 1;
        compiler.options.fast_math = self.0.fast_math.load(Ordering::Relaxed);
        let graph = match compiler.build(&source) {
            Ok(graph) => graph,
            Err(error) => {
                compiler.status.last_error = Some(error.clone());
                let _ = self
                    .0
                    .status_updates
                    .force_push(compiler.serialize_status());
                return Err(error);
            }
        };
        compiler.status.last_error = None;
        compiler.generation += 1;
        compiler.active_meta = graph.metadata().clone();
        compiler.source = source;
        compiler.initial = None;
        let _ = self
            .0
            .status_updates
            .force_push(compiler.serialize_status());
        let _ = self.0.incoming.force_push(PendingGraph {
            graph,
            rate: compiler.options.sample_rate,
            generation: compiler.generation,
        });
        compiler.status.active_generation = self.active_generation();
        Ok(compiler.status.clone())
    }

    /// Returns false on backpressure or oversized input.
    pub fn compile_source_async(&self, source: impl Into<String>) -> bool {
        let source = source.into();
        self.enqueue(source.len(), source.bytes())
    }

    // Exactly four buffers circulate between the two queues and their borrowers.
    // Holding a buffer guarantees a vacancy in either queue.
    fn recycle(&self, mut bytes: Vec<u8>) {
        bytes.clear();
        self.0.free.push(bytes).unwrap();
    }

    fn enqueue(&self, len: usize, data: impl Iterator<Item = u8>) -> bool {
        if len > MAX_YDSP_SOURCE_BYTES {
            return false;
        }
        let Some(mut bytes) = self.0.free.pop() else {
            return false;
        };
        for byte in data {
            bytes.push(byte);
        }
        if std::str::from_utf8(&bytes).is_err() {
            self.recycle(bytes);
            return false;
        }
        self.0.requests.push(bytes).unwrap();
        true
    }

    pub(crate) fn resource(&self, data: &[f32]) -> bool {
        if data.len() > MAX_YDSP_SOURCE_BYTES || data.iter().any(|&v| v as u8 as f32 != v) {
            return false;
        }
        self.enqueue(data.len(), data.iter().map(|&v| v as u8))
    }
}
