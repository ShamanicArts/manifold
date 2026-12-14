//! Project documents and controller bundles shared by the PsychoScript tests
//! and `examples/bench_engines.rs`.
#![allow(dead_code)]

use manifold_native::author::GraphWorkspace;

/// osc(4) -> modulated-gain(6) -> output, an LFO(5) on the gain's CV, and one
/// endpoint `/synth/level` on the gain amount.
pub fn synth_project() -> Vec<u8> {
    let mut graph = GraphWorkspace::new();
    graph.add(4, "oscillator").unwrap();
    graph.add(5, "lfo").unwrap();
    graph.add(6, "modulated-gain").unwrap();
    graph.connect(4, "out", 6, "audio").unwrap();
    graph.connect(5, "inv", 6, "cv").unwrap();
    graph.connect(6, "out", 3, "in").unwrap();
    graph
        .register_parameter("/synth/level", 6, 0, 0.0, 2.0, 0.5)
        .unwrap();
    graph.to_project_json().unwrap()
}

/// Four filtered, LFO-swept voices summed through a sum2 tree into a delay:
/// 18 nodes and one endpoint per voice level and cutoff.
pub fn complex_project() -> Vec<u8> {
    let mut graph = GraphWorkspace::new();
    let mut voices = Vec::new();
    for voice in 0..4u32 {
        let base = 10 + voice * 10;
        let (osc, lfo, filter, gain) = (base, base + 1, base + 2, base + 3);
        graph.add(osc, "oscillator").unwrap();
        graph.add(lfo, "lfo").unwrap();
        graph.add(filter, "modulated-svf").unwrap();
        graph.add(gain, "modulated-gain").unwrap();
        graph
            .set_parameter(osc, 1, 110.0 * f64::from(voice + 1))
            .unwrap();
        graph.connect(osc, "out", filter, "audio").unwrap();
        graph.connect(lfo, "out", filter, "cv").unwrap();
        graph.connect(filter, "out", gain, "audio").unwrap();
        graph
            .register_parameter(&format!("/voice{voice}/level"), gain, 0, 0.0, 2.0, 0.5)
            .unwrap();
        voices.push(gain);
    }
    graph.add(60, "sum2").unwrap();
    graph.add(61, "sum2").unwrap();
    graph.add(62, "sum2").unwrap();
    graph.add(63, "delay").unwrap();
    graph.connect(voices[0], "out", 60, "a").unwrap();
    graph.connect(voices[1], "out", 60, "b").unwrap();
    graph.connect(voices[2], "out", 61, "a").unwrap();
    graph.connect(voices[3], "out", 61, "b").unwrap();
    graph.connect(60, "out", 62, "a").unwrap();
    graph.connect(61, "out", 62, "b").unwrap();
    graph.connect(62, "out", 63, "audio").unwrap();
    graph.connect(63, "out", 3, "in").unwrap();
    graph.to_project_json().unwrap()
}

/// A sample-region (node 4) carrying a stereo PCM asset whose base64 text is
/// about `asset_bytes` long, plus the `/synth/level`-style endpoint on it.
pub fn asset_project(asset_bytes: usize) -> Vec<u8> {
    let samples = (asset_bytes / 4 * 3 / 4) & !1;
    let pcm: Vec<f32> = (0..samples)
        .map(|n| ((n as f32) * 0.001).sin() * 0.5)
        .collect();
    let mut graph = GraphWorkspace::new();
    graph.add(4, "sample-region").unwrap();
    graph.connect(4, "out", 3, "in").unwrap();
    graph
        .set_sample_asset(4, &pcm, 48_000, "bench take")
        .unwrap();
    graph
        .register_parameter("/sample/level", 4, 5, 0.0, 1.0, 1.0)
        .unwrap();
    graph.to_project_json().unwrap()
}

/// The generic controller `@shamanicarts/manifold` writes into every portable
/// `manifold.package` (copied from `packages/manifold/package.js`): restores
/// from the saved document and routes `set(path)` through its endpoints.
pub const PORTABLE_CONTROLLER_BUNDLE: &str = r#"var ManifoldProject = (() => {
  function makeController(host, initial) {
    let doc = structuredClone(initial);
    return {
      toProject() { return doc; },
      presentation() { return { graph: doc, parameters: doc.endpoints || [] }; },
      async set(path, value) {
        const ep = (doc.endpoints || []).find(e => e.path === path);
        if (!ep) throw new Error('unknown path: ' + path);
        const accepted = await host.setParameter({ nodeId: ep.nodeId, id: ep.id, value });
        if (!accepted) throw new Error('rejected: ' + path);
        const entry = doc.signal.initialParameters.find(p => p.nodeId === ep.nodeId && p.id === ep.id);
        if (entry) entry.value = value;
        else doc.signal.initialParameters.push({ nodeId: ep.nodeId, id: ep.id, value });
        return doc;
      },
      adoptPublishedParameters(edits) {
        for (const edit of edits) {
          const entry = doc.signal.initialParameters.find(p => p.nodeId === edit.nodeId && p.id === edit.id);
          if (entry) entry.value = edit.value;
          else doc.signal.initialParameters.push(edit);
        }
        return doc;
      },
    };
  }
  return {
    createProject() { throw new Error('saved state required'); },
    restoreProject(host, saved) { return makeController(host, saved); },
  };
})();
"#;

/// The smallest useful controller: builds its own document in `createProject`
/// and sets one parameter.
pub fn minimal_bundle(project: &[u8]) -> String {
    let document = std::str::from_utf8(project).unwrap();
    format!(
        r#"var ManifoldProject = (() => {{
  const initial = {document};
  function make(host, doc) {{
    return {{
      toProject() {{ return doc; }},
      presentation() {{ return {{ parameters: doc.endpoints || [] }}; }},
      async set(path, value) {{
        const accepted = await host.setParameter({{ nodeId: 6, id: 0, value }});
        if (!accepted) throw new Error('rejected');
        const entry = doc.signal.initialParameters.find(p => p.nodeId === 6 && p.id === 0);
        if (entry) entry.value = value;
        return doc;
      }},
    }};
  }}
  return {{
    createProject(host) {{ return make(host, structuredClone(initial)); }},
    restoreProject(host, saved) {{ return make(host, saved); }},
  }};
}})();
"#
    )
}

/// A controller that bakes a 48,000-sample wavetable into the sample-region
/// asset of `asset_project`. `bake('typed')` hands the `Float32Array` to the
/// host encoder; `bake('array')` hands it the same samples as a number array.
pub const WAVETABLE_BUNDLE: &str = r#"var ManifoldProject = (() => {
  const SAMPLES = 48000;
  const table = new Float32Array(SAMPLES);
  for (let i = 0; i < SAMPLES; i++) {
    const phase = (i % 2400) / 2400;
    table[i] = Math.sin(2 * Math.PI * phase) * 0.5 + Math.sin(6 * Math.PI * phase) * 0.15;
  }
  const tableArray = Array.from(table);
  function make(host, doc) {
    return {
      toProject() { return doc; },
      presentation() { return { parameters: [] }; },
      bake(mode) {
        const pcmF32Base64 = host.encodePcmBase64(mode === 'typed' ? table : tableArray);
        const asset = doc.assets.find(a => a.nodeId === 4);
        asset.pcmF32Base64 = pcmF32Base64;
        asset.frames = SAMPLES / 2;
        asset.label = 'wavetable';
        return doc;
      },
      adoptPublishedParameters() { return doc; },
    };
  }
  return {
    createProject() { throw new Error('saved state required'); },
    restoreProject(host, saved) { return make(host, saved); },
  };
})();
"#;

/// The wavetable `WAVETABLE_BUNDLE` computes, for checking the bytes Rust got.
pub fn expected_wavetable() -> Vec<f32> {
    (0..48_000)
        .map(|i| {
            let phase = (i % 2400) as f64 / 2400.0;
            ((2.0 * std::f64::consts::PI * phase).sin() * 0.5
                + (6.0 * std::f64::consts::PI * phase).sin() * 0.15) as f32
        })
        .collect()
}

/// A generative controller whose state lives only in JS closures: a step
/// counter and a mulberry32 PRNG. Each `tick()` plays one note and moves the
/// gain, both drawn from the PRNG.
pub const GENERATIVE_BUNDLE: &str = r#"var ManifoldProject = (() => {
  function mulberry32(seed) {
    let a = seed >>> 0;
    return () => {
      a = (a + 0x6D2B79F5) >>> 0;
      let t = a;
      t = Math.imul(t ^ (t >>> 15), t | 1);
      t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
  const SCALE = [0, 2, 3, 5, 7, 8, 10];
  function make(host, doc) {
    const random = mulberry32(0xC0FFEE);
    let step = 0;
    return {
      toProject() { return doc; },
      presentation() { return { step }; },
      async tick() {
        step += 1;
        const note = 48 + SCALE[Math.floor(random() * SCALE.length)] + 12 * (step % 3);
        const velocity = 40 + Math.floor(random() * 80);
        await host.sendEvent({ kind: 0, nodeId: 4, note, velocity });
        const value = Math.round(random() * 2000) / 1000;
        const accepted = await host.setParameter({ nodeId: 6, id: 0, value });
        if (!accepted) throw new Error('rejected');
        const entry = doc.signal.initialParameters.find(p => p.nodeId === 6 && p.id === 0);
        if (entry) entry.value = value;
        return doc;
      },
    };
  }
  return {
    createProject() { throw new Error('saved state required'); },
    restoreProject(host, saved) { return make(host, saved); },
  };
})();
"#;

/// An erasable-TypeScript controller: interfaces, type aliases, generics,
/// annotations, `as`, `satisfies` and non-null assertions, no transpiler.
pub fn typescript_bundle(project: &[u8]) -> String {
    let document = std::str::from_utf8(project).unwrap();
    format!(
        r#"interface ParameterEdit {{ nodeId: number; id: number; value: number; }}
interface Host {{ setParameter(edit: ParameterEdit): Promise<boolean>; }}
type Endpoint = {{ path: string; nodeId: number; id: number }};
type Project = {{ endpoints?: Endpoint[]; signal: {{ initialParameters: ParameterEdit[] }} }};

function findOne<T>(items: readonly T[], test: (item: T) => boolean): T | undefined {{
  for (const item of items) if (test(item)) return item;
  return undefined;
}}

class Controller {{
  private readonly host: Host;
  private doc: Project;
  constructor(host: Host, doc: Project) {{
    this.host = host;
    this.doc = doc;
  }}
  toProject(): Project {{ return this.doc; }}
  presentation(): {{ parameters: Endpoint[] }} {{
    return {{ parameters: this.doc.endpoints ?? [] }} satisfies {{ parameters: Endpoint[] }};
  }}
  async set(path: string, value: number): Promise<Project> {{
    const endpoint = findOne<Endpoint>(this.doc.endpoints!, e => e.path === path);
    if (!endpoint) throw new Error(`unknown path: ${{path}}`);
    const accepted: boolean = await this.host.setParameter({{ nodeId: endpoint.nodeId, id: endpoint.id, value }});
    if (!accepted) throw new Error('rejected');
    const entry = findOne(this.doc.signal.initialParameters,
      p => p.nodeId === endpoint.nodeId && p.id === endpoint.id) as ParameterEdit;
    entry.value = value;
    return this.doc;
  }}
}}

const initialProject: Project = {document} as Project;

var ManifoldProject = {{
  createProject: (host: Host): Controller => new Controller(host, structuredClone(initialProject)),
  restoreProject: (host: Host, saved: Project): Controller => new Controller(host, saved),
}};
"#
    )
}
