#!/bin/sh
# Run with sh from a Manifold checkout containing the pinned revision.
# Requires git, tar, Cargo, python3 and the workspace toolchain / registry.
# Only the temporary archive receives additional integration test targets.
set -eu
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
revision=a4fb43f8a12717906d6989b78d689845373996e7
git archive "$revision" Cargo.toml Cargo.lock crates projects > "$tmp/tree.tar"
cd "$tmp"
tar -xf tree.tar
unset MANIFOLD_EXPORT_CONFIG
export CARGO_TARGET_DIR="$tmp/target"
case "${1:-}" in
  '') set -- ;;
  --ignore-rust-version) set -- --ignore-rust-version ;;
  *) echo "Only optional argument: --ignore-rust-version" >&2; exit 2 ;;
esac
cat >crates/manifold-native/tests/host_probe.rs <<'RS'
include!("offline_bounce_and_freeze.rs");
use manifold_native::{AudioBus, IoLayout, NativeProcessor, OutputBus, OutputChannel};
use manifold_stream::{StreamIoConfig, StreamIoWorker, WavSampleFormat, WavWriter};

fn impulse(registry: &mut NodeRegistry, latency: usize) -> NodeSpec {
    let spec = CustomNodeSpec {
        type_id: format!("test/impulse{latency}"),
        display_name: format!("Impulse at {latency}"),
        version: "1.0.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    };
    registry
        .register(ImpulseLatencyFactory {
            spec: spec.clone(),
            latency,
        })
        .unwrap();
    NodeSpec {
        id: latency as u64 + 1,
        kind: NodeKind::Custom {
            spec: Arc::new(spec),
            config: CustomNodeConfig::new(),
        },
    }
}

#[test]
fn host_probe_outputs() {
    let mut registry = NodeRegistry::new();
    let graph = GraphDescription {
        nodes: vec![impulse(&mut registry, 0), impulse(&mut registry, 37)],
        connections: vec![],
    };
    let layout = IoLayout {
        version: 1,
        inputs: vec![],
        input_bindings: vec![],
        outputs: vec![AudioBus {
            id: "pair".into(),
            name: "Pair".into(),
            channels: 2,
            optional: false,
        }],
        output_bindings: [1, 38]
            .map(|node| {
                Some(OutputChannel {
                    node,
                    port: 0,
                    channel: 0,
                })
            })
            .to_vec(),
    };
    let mut p = NativeProcessor::prepare_with_registry(
        &graph,
        48000.,
        128,
        false,
        Some(&layout),
        &registry,
    )
    .unwrap();
    let (mut l, mut r) = ([0.; 128], [0.; 128]);
    p.process_io(
        &[],
        &mut [OutputBus {
            channels: &mut [&mut l, &mut r],
        }],
        128,
        &[],
    )
    .unwrap();
    println!(
        "H1 latency {}, first nonzero {:?} and {:?}",
        p.latency_samples(),
        l.iter().position(|v| *v != 0.),
        r.iter().position(|v| *v != 0.)
    );
}

struct Echo([f32; 64], usize);
impl CustomNode for Echo {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let n = ctx.frames();
        let mut input = [0.; 128];
        if let Some([l, _]) = ctx.input_audio(0) {
            input[..n].copy_from_slice(&l[..n]);
        }
        if let Some([l, r]) = ctx.output_audio(0) {
            for i in 0..n {
                l[i] = input[i] + self.0[self.1] * 0.5;
                r[i] = l[i];
                self.0[self.1] = input[i];
                self.1 = (self.1 + 1) % 64;
            }
        }
    }
    fn set_parameter(&mut self, _: u32, _: f32) -> bool {
        false
    }
    fn parameter_target(&self, _: u32) -> Option<f32> {
        None
    }
    fn reset(&mut self) {
        self.0.fill(0.);
        self.1 = 0;
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(64)
    }
}
struct EchoFx(CustomNodeSpec);
impl CustomNodeFactory for EchoFx {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _: &CustomNodeConfig,
        _: f32,
        _: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(Echo([0.; 64], 0)))
    }
}

#[test]
fn host_probe_tails() {
    let mut registry = NodeRegistry::new();
    let spec = CustomNodeSpec {
        type_id: "test/echo".into(),
        display_name: "Echo".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::audio("input")],
        outputs: vec![CustomPortSpec::audio("output")],
        parameters: vec![],
    };
    registry.register(EchoFx(spec.clone())).unwrap();
    let echo = |id| NodeSpec {
        id,
        kind: NodeKind::Custom {
            spec: Arc::new(spec.clone()),
            config: CustomNodeConfig::new(),
        },
    };
    let graph = GraphDescription {
        nodes: vec![
            impulse(&mut registry, 0),
            echo(2),
            echo(3),
            NodeSpec {
                id: 4,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
    };
    let dir = TestDir::new("tail-window");
    let policy = |n| TailPolicy::PlanTailOrSilence {
        max_tail_frames: 192,
        silence_threshold_db: -100.,
        consecutive_silent_frames: n,
    };
    for (tag, tail_policy) in [
        ("fixed", TailPolicy::FixedFrames(192)),
        ("cap", policy(192)),
        ("quiet", policy(8)),
    ] {
        let mut plan = compile_graph(&graph, 48000., 128, &registry);
        let path = dir.path(&format!("{tag}.wav"));
        let config = OfflineBounceConfig {
            sample_rate: 48000,
            block_frames: 32,
            channels: 2,
            encoding: SampleEncoding::Float32,
            duration_frames: 1,
            tail_policy,
            compensate_pdc: true,
            tempo_map: None,
            peak_base_bin_frames: 64,
        };
        let report =
            OfflineRenderer::bounce_stereo_to_wav(&mut plan, &config, &[], &path, None).unwrap();
        let (_, _, samples) = read_wav_interleaved(&path).unwrap();
        let hits: Vec<_> = samples
            .iter()
            .step_by(2)
            .enumerate()
            .filter(|(_, v)| **v != 0.)
            .collect();
        println!(
            "H2 {tag}, declared {:?}, written {}, nonzero {hits:?}",
            plan.tail_samples(),
            report.frames_written
        );
    }
}

#[test]
fn host_probe_record() {
    let dir = TestDir::new("record");
    let path = dir.path("take.wav");
    let worker = StreamIoWorker::new(StreamIoConfig {
        ring_frames: 8,
        chunk_frames: 8,
        ..StreamIoConfig::default()
    })
    .unwrap();
    let mut take = worker
        .register_record(WavWriter::create(&path, 48000, 1, WavSampleFormat::Float32).unwrap())
        .unwrap();
    let a = take.write_planar(&[&[0.25; 12]], 12);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while take.frames_written_to_disk() < a as u64 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let b = take.write_planar(&[&[0.75; 4]], 4);
    let overruns = take.overruns();
    let frames = StreamIoWorker::finish_record(take).unwrap();
    let (_, _, samples) = read_wav_interleaved(&path).unwrap();
    println!("H3 accepted {a}+{b} of 16, overruns {overruns}, frames {frames}, PCM {samples:?}");
}

#[test]
fn host_probe_clock() {
    use manifold_io::ClockOffsetEstimator;
    for cadence in [10_000_000, 100_000_000, 1_000_000_000u64] {
        let mut estimator = ClockOffsetEstimator::new(0);
        for i in 0..=100 {
            let host = i * cadence;
            let device = host + host / 10000;
            estimator.observe(device, host);
        }
        let residual = estimator.offset_ns() + ((100 * cadence) / 10000) as i64;
        println!(
            "H4 cadence {} ms, residual at anchor {residual} ns (~{} frames @48k)",
            cadence / 1_000_000,
            residual as f64 * 0.000048
        );
    }
}

#[test]
fn host_probe_freeze() {
    let dir = TestDir::new("freeze");
    let config = OfflineBounceConfig {
        sample_rate: 48000,
        block_frames: 32,
        channels: 2,
        encoding: SampleEncoding::Float32,
        duration_frames: 128,
        tail_policy: TailPolicy::None,
        compensate_pdc: true,
        tempo_map: None,
        peak_base_bin_frames: 64,
    };
    let freeze = || {
        freeze_track(
            "X",
            compile_latency_plan(0).0,
            b"graph-A",
            &config,
            &[],
            dir.dir("same"),
        )
        .unwrap()
    };
    let a = freeze();
    let b = freeze();
    let same = a.wav_path == b.wav_path;
    b.verify_cache_integrity().unwrap();
    let _live = a.unfreeze_with_policy(FreezeCleanupPolicy::DeleteCache);
    println!(
        "H5 same path {same}, B file exists {} and verifies {} after A deletes",
        b.wav_path.exists(),
        b.verify_cache_integrity().is_ok()
    );
}
RS
cargo test --locked "$@" -p manifold-native --no-default-features --test host_probe host_probe_ -- --nocapture
python3 - <<'PY'
from pathlib import Path
import subprocess, re
p=Path("crates/manifold-host-clap/tests/clap_zero_alloc.rs")
s=p.read_text()
# Keep the original global totals and add call-thread counters in a separate test file.
s=s.replace("struct CountingAllocator;", """
thread_local! {
    static MEASURE: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}
static THIS_ALLOC: AtomicUsize = AtomicUsize::new(0);
static THIS_FREE: AtomicUsize = AtomicUsize::new(0);
struct CountingAllocator;""")
for old,new in [('ALLOCATIONS','THIS_ALLOC'),('DEALLOCATIONS','THIS_FREE')]:
    line="        "+old+".fetch_add(1, Ordering::Relaxed);"
    s=s.replace(line,line+'\n        if MEASURE.try_with(|m|m.get()).unwrap_or(false) { '+new+'.fetch_add(1, Ordering::Relaxed); }')
s=s.replace('let allocations_before =','MEASURE.with(|m|m.set(true)); let allocations_before =')
s=s.replace('let allocations = ALLOCATIONS','MEASURE.with(|m|m.set(false)); let allocations = ALLOCATIONS')
s=s.replace('assert_eq!(allocations, 0, "audio callback must not allocate");','''println!("H6 {} {} {} {}", allocations, deallocations, THIS_ALLOC.load(Ordering::Relaxed), THIS_FREE.load(Ordering::Relaxed));''')
s=s.replace('assert_eq!(deallocations, 0, "audio callback must not deallocate");','')
assert s.count('THIS_ALLOC.fetch_add')==3 and s.count('THIS_FREE.fetch_add')==2
p.with_name("probe_alloc.rs").write_text(s)
PY
cargo test --locked "$@" -p manifold-host-clap --test probe_alloc --no-run
python3 - <<'PY'
import os, subprocess, re, collections
from pathlib import Path
f,=[p for p in Path('target/debug/deps').glob('probe_alloc-*') if p.is_file() and os.access(p,os.X_OK)]
outcomes=collections.Counter()
for i in range(30):
    output=subprocess.check_output([str(f),'--nocapture'],text=True)
    counts=re.search(r'H6 (\d+ \d+ \d+ \d+)',output).group(1)
    outcomes[counts]+=1
print('H6 (process alloc, process free, calling thread alloc, calling thread free) and launch counts:',outcomes)
PY

# Repeat the upstream bypass test with an explicit stereo binding.
python3 - <<'PY'
from pathlib import Path
p=Path("crates/manifold-vst3/src/graph_processor_tests.rs")
s=p.read_text()
start=s.index("#[test]\nfn vst3_bypass_parameter_passes_dry")
stop=s.index("#[test]",start+8)
t=s[start:stop].replace("vst3_bypass_parameter_passes_dry_audio_and_stateless_graph_has_zero_tail","vst3_bypass_parameter_explicit")
t=t.replace('let bytes = ws.to_project_json()', '''use manifold_native::{AudioBus,IoLayout,InputBinding,InputChannel,OutputChannel};
    let bus=|id:&str|AudioBus{id:id.into(),name:id.into(),channels:2,optional:false};
    ws.set_io_layout(IoLayout{
        version:1,inputs:vec![bus("in")],outputs:vec![bus("out")],
        input_bindings:vec![InputBinding{node:1,channels:[Some(InputChannel{bus:0,channel:0}),Some(InputChannel{bus:0,channel:1})]}],
        output_bindings:[0,1].map(|channel|Some(OutputChannel{node:4,port:0,channel})).to_vec(),
    }).unwrap();
    let bytes = ws.to_project_json()''')
t=t.replace('assert!(out_l[0] < 0.01 && out_l[63] > out_l[0]);','println!("H7 first block left {} -> {}",out_l[0],out_l[63]);')
t=t.replace('assert_eq!(out_l, in_l);','println!("H7 fifth block input {:?} output {:?}",[in_l[63],in_r[63]],[out_l[63],out_r[63]]);')
t=t.replace('assert_eq!(out_r, in_r);','')
p.write_text(s[:stop]+t+s[stop:])
PY
cargo test --locked "$@" -p manifold-vst3 --no-default-features --features export-symbols --lib vst3_bypass_parameter -- --nocapture

# A built plug-in prevents a false positive from the upstream test's skip path.
if [ "$(uname -s)" = Linux ]; then
  cargo build --locked "$@" -p manifold-clap --no-default-features --features export-symbols
  export MANIFOLD_CLAP_LIB="$tmp/target/debug/libmanifold_clap.so"
  test -f "$MANIFOLD_CLAP_LIB"
  cargo test --locked "$@" -p manifold-host-clap --test clap_self_host -- --nocapture
fi
