//! PsychoScript 0.9.0 benchmark (from source vs precompiled bytecode) on
//! real Manifold controllers driven through `ProjectJsRuntime`.
//!
//!   cargo run --release -p manifold-project-js --example bench_engines
//!
//! "PsychoScript (source)" parses and compiles on every load, bypassing the
//! process compile cache; "precompiled" starts every load from one
//! `CompiledBundle`, as a second plug-in instance of the same bundle does.

use std::sync::Arc;
use std::time::{Duration, Instant};

use manifold_core::custom_node::NodeRegistry;
use manifold_project_js::{CompiledBundle, ProjectJsRuntime};
use serde_json::{Value, json};

#[path = "../tests/support/bundles.rs"]
mod bundles;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Source,
    Compiled,
}

const MODES: [Mode; 2] = [Mode::Source, Mode::Compiled];

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Source => "PsychoScript (source)",
            Mode::Compiled => "PsychoScript (precompiled)",
        }
    }
}

fn registry() -> Arc<NodeRegistry> {
    Arc::new(NodeRegistry::new())
}

/// One controller load in `mode`. `compiled` is the bundle's bytecode,
/// compiled once outside the timed region, for the precompiled mode.
fn load(
    mode: Mode,
    bundle: &str,
    compiled: &CompiledBundle,
    saved: Option<&[u8]>,
) -> ProjectJsRuntime {
    match mode {
        Mode::Source => ProjectJsRuntime::precompile_bundle(bundle)
            .and_then(|fresh| ProjectJsRuntime::load_compiled(&fresh, saved, registry())),
        Mode::Compiled => ProjectJsRuntime::load_compiled(compiled, saved, registry()),
    }
    .unwrap_or_else(|error| panic!("{} load: {error:?}", mode.name()))
}

/// Run an authored call to completion, accepting every host command.
fn drive(script: &ProjectJsRuntime, method: &str, args: &[Value]) -> Vec<u8> {
    let mut result = script.begin_call(method, args).unwrap();
    while result.is_none() {
        let command = script.take_command().expect("pending host command");
        result = script.acknowledge(command.id, true).unwrap();
    }
    result.unwrap()
}

struct Stats {
    mean: f64,
    p50: f64,
    p95: f64,
    p99: f64,
}

fn stats(mut samples: Vec<Duration>) -> Stats {
    samples.sort();
    let micros = |d: Duration| d.as_secs_f64() * 1e6;
    let at = |q: f64| micros(samples[((samples.len() - 1) as f64 * q).round() as usize]);
    Stats {
        mean: samples.iter().copied().map(micros).sum::<f64>() / samples.len() as f64,
        p50: at(0.50),
        p95: at(0.95),
        p99: at(0.99),
    }
}

fn time<T>(iterations: usize, mut f: impl FnMut() -> T) -> Vec<Duration> {
    // Two untimed runs warm caches and the allocator.
    for _ in 0..2 {
        std::hint::black_box(f());
    }
    (0..iterations)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(f());
            start.elapsed()
        })
        .collect()
}

fn ms(micros: f64) -> String {
    if micros >= 1000.0 {
        format!("{:.2} ms", micros / 1000.0)
    } else {
        format!("{micros:.1} µs")
    }
}

fn kib(bytes: usize) -> String {
    format!("{:.1} KiB", bytes as f64 / 1024.0)
}

fn main() {
    let synth = bundles::synth_project();
    let complex = bundles::complex_project();
    let minimal = bundles::minimal_bundle(&synth);
    let portable = bundles::PORTABLE_CONTROLLER_BUNDLE;
    let compiled_minimal = CompiledBundle::compile(&minimal).unwrap();
    let compiled_portable = CompiledBundle::compile(portable).unwrap();

    println!("# Manifold controller engine: PsychoScript 0.9.0\n");
    println!(
        "Graph: complex = {} nodes ({} B project JSON); synth = 3 nodes ({} B).\n",
        serde_json::from_slice::<Value>(&complex).unwrap()["signal"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        complex.len(),
        synth.len()
    );

    // 1. Cold startup.
    println!("## 1. Cold startup (parse + compile + create/restore + toProject), 30 loads\n");
    println!("| Engine | minimal controller mean | p50 | portable + complex graph mean | p50 |");
    println!("|---|---|---|---|---|");
    for mode in MODES {
        let small = stats(time(30, || load(mode, &minimal, &compiled_minimal, None)));
        let large = stats(time(30, || {
            load(mode, portable, &compiled_portable, Some(&complex))
        }));
        println!(
            "| {} | {} | {} | {} | {} |",
            mode.name(),
            ms(small.mean),
            ms(small.p50),
            ms(large.mean),
            ms(large.p50)
        );
    }
    let compile = stats(time(30, || CompiledBundle::compile(portable).unwrap()));
    println!(
        "\nPsychoScript compile alone (portable bundle): mean {}, p50 {}.\n",
        ms(compile.mean),
        ms(compile.p50)
    );

    // 2. Warm interactive set latency.
    println!(
        "## 2. Warm `set` (begin_set_path -> command -> acknowledge), 500 calls, complex graph\n"
    );
    println!("| Engine | mean | p50 | p95 | p99 |");
    println!("|---|---|---|---|---|");
    let script = load(Mode::Compiled, portable, &compiled_portable, Some(&complex));
    let mut step = 0usize;
    let samples = time(500, || {
        step += 1;
        let path = format!("/voice{}/level", step % 4);
        let value = (step % 200) as f64 / 100.0;
        let mut result = script.begin_set_path(&path, value).unwrap();
        while result.is_none() {
            let command = script.take_command().unwrap();
            result = script.acknowledge(command.id, true).unwrap();
        }
        result
    });
    let s = stats(samples);
    println!(
        "| PsychoScript | {} | {} | {} | {} |",
        ms(s.mean),
        ms(s.p50),
        ms(s.p95),
        ms(s.p99)
    );

    // 3. Large embedded asset.
    let asset = bundles::asset_project(2 * 1024 * 1024);
    println!(
        "\n## 3. Project with a 2 MiB embedded base64 asset ({} project JSON)\n",
        kib(asset.len())
    );
    println!("| Engine | cold restore mean | snapshot roundtrip mean | p95 |");
    println!("|---|---|---|---|");
    for mode in MODES {
        let cold = stats(time(10, || {
            load(mode, portable, &compiled_portable, Some(&asset))
        }));
        let script = load(mode, portable, &compiled_portable, Some(&asset));
        let round = stats(time(20, || {
            drive(&script, "adoptPublishedParameters", &[json!([])])
        }));
        println!(
            "| {} | {} | {} | {} |",
            mode.name(),
            ms(cold.mean),
            ms(round.mean),
            ms(round.p95)
        );
    }

    // 4. PCM transfer.
    let small_asset = bundles::asset_project(4 * 1024);
    println!(
        "\n## 4. 48,000-sample Float32Array -> `pcmF32Base64` asset in the project, 50 bakes\n"
    );
    println!("| Engine | input | path | mean | p50 | p95 |");
    println!("|---|---|---|---|---|---|");
    let compiled_wavetable = CompiledBundle::compile(bundles::WAVETABLE_BUNDLE).unwrap();
    for (input_mode, path) in [
        ("array", "number array crosses to Rust"),
        ("typed", "Float32Array bytes borrowed in place"),
    ] {
        let script = load(
            Mode::Compiled,
            bundles::WAVETABLE_BUNDLE,
            &compiled_wavetable,
            Some(&small_asset),
        );
        let s = stats(time(50, || drive(&script, "bake", &[json!(input_mode)])));
        println!(
            "| PsychoScript | {} | {} | {} | {} | {} |",
            input_mode,
            path,
            ms(s.mean),
            ms(s.p50),
            ms(s.p95)
        );
    }

    // 5. Resumable sessions.
    println!("\n## 5. Live session save + restore\n");
    println!("| Controller | save mean | restore mean | state size | project JSON |");
    println!("|---|---|---|---|---|");
    let generative = load(
        Mode::Compiled,
        bundles::GENERATIVE_BUNDLE,
        &CompiledBundle::compile(bundles::GENERATIVE_BUNDLE).unwrap(),
        Some(&synth),
    );
    for _ in 0..100 {
        drive(&generative, "tick", &[]);
    }
    let portable_script = load(Mode::Compiled, portable, &compiled_portable, Some(&complex));
    let asset_script = load(Mode::Compiled, portable, &compiled_portable, Some(&asset));
    for (label, bundle, script, project) in [
        (
            "generative (100 ticks), synth",
            bundles::GENERATIVE_BUNDLE,
            &generative,
            &synth,
        ),
        (
            "portable, complex graph",
            portable,
            &portable_script,
            &complex,
        ),
        ("portable, 2 MiB asset", portable, &asset_script, &asset),
    ] {
        let state = script.save_session_state().unwrap().unwrap();
        let save = stats(time(20, || script.save_session_state().unwrap()));
        let restore = stats(time(20, || {
            ProjectJsRuntime::load_with_session_state(bundle, &state, registry()).unwrap()
        }));
        println!(
            "| {} | {} | {} | {} | {} |",
            label,
            ms(save.mean),
            ms(restore.mean),
            kib(state.len()),
            kib(project.len())
        );
    }
}
