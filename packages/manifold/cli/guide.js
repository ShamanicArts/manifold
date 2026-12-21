// `manifold guide [topic]`: self-describing authoring handbook right in the CLI.

const TOPICS = {
  overview: `Manifold Authoring Guide
========================

Write a Device once in plain ESM JS or erasable TypeScript (.ts) -> runs identically
in Browser (Web Audio), Headless Node (manifold render), and Native DAW plug-ins (CLAP / VST3).

Topics (run 'manifold guide <topic>'):
  device        createEffect / createInstrument, chain, mix, wetDry, modulate, expose
  poly          First-class polyphonic synths with device.poly() + voiceAllocator
  macros        Multi-target macro controls (device.macro) & log/exp control scaling
  presets       First-class factory presets (device.preset, --preset, loadPreset)
  browser       startEffect / startInstrument, player.values / loadPreset / readMeters
  headless      CLI verification loop: inspect, render --preset, --compare, --analyze
  confined      Untrusted/AI-generated devices in the PsychoScript sandbox (--confined)
  custom-nodes  External Rust DSP nodes over manifold-node-v1 (native + Wasm)

Quick discovery commands:
  manifold packs               List core + modular Wasm packs
  manifold describe <name>     Exact ports, parameter ranges, defaults, and choices
  manifold inspect <file.js>   Validate topology, controls, presets, and warnings
  manifold render <file.js>    Offline stereo render + RMS/peak/clip/diff/pitch checks`,

  device: `Topic: Device Authoring & Combinators
=====================================

  import {
    createEffect, createInstrument,
    distortion, modulatedSvf, lfo, chorus, stereoDelay,
  } from '@shamanicarts/manifold';

  const fx = createEffect({ id: 'wobble', name: 'Wobble Filter' });
  const drive = fx.add('drive', distortion, { drive: 4, mix: 0.7 });
  const filter = fx.add('filter', modulatedSvf, { mode: 'lowpass', cutoff: 1800, resonance: 0.5 });
  const mod = fx.add('lfo', lfo, { waveform: 'sine', rate: 2.5 });

  // Parallel wet/dry + modulation + linear chain:
  fx.modulate('lfoDepth', mod.outputs.out, filter.inputs.cv, { amount: 0.6 });
  const blend = fx.wetDry('mix', fx.inputs.audio, [drive, filter], { mix: 0.8 });
  fx.connect(blend, fx.outputs.audio);

  // Batch-expose grouped controls (choice names, booleans, and auto log-scaling for Hz/s/ms):
  fx.expose('Tone', {
    drive: drive.parameters.drive,
    cutoff: [filter.parameters.cutoff, { default: 1800 }],
    resonance: filter.parameters.resonance,
    mix: blend.parameters.mix,
  });

  // Validate for disconnected nodes or dead controls:
  const check = fx.validate(); // { valid: true, warnings: [] }

Other combinators:
  fx.chain(a, b, c)                   Wire stages in series (audio, MIDI, or partials)
  fx.mix('bus', [[a, 1.0], [b, 0.7]]) Mix 2+ audio stages with optional per-stage gain & pan
  fx.wetDry('wet', src, [a, b], { mix: 0.5 })
  fx.modulate('mod', srcPort, dstPort, { amount: 0.5, bias: 0 })`,

  poly: `Topic: Polyphonic Instruments (device.poly)
===========================================

Build true per-voice polyphonic synths with voiceAllocator, per-voice filters/envelopes,
quietest-releasing voice stealing, and automatically ganged controls:

  import {
    createInstrument, extendedOscillator, modulatedSvf, adsr, reverb,
  } from '@shamanicarts/manifold';

  const synth = createInstrument({ id: 'polysaw', name: 'PolySaw' });
  const voices = synth.poly('voices', 6, (voice) => {
    const osc = voice.add('osc', extendedOscillator, {
      waveform: 'supersaw', unisonVoices: 4, detuneCents: 18, level: 0.8,
    });
    const filt = voice.add('filter', modulatedSvf, {
      mode: 'lowpass', cutoff: 2200, resonance: 0.4, cvDepthHz: 3200,
    });
    const amp = voice.add('amp', adsr, { attack: 0.01, decay: 0.2, sustain: 0.65, release: 0.4 });
    const fenv = voice.add('fenv', adsr, { attack: 0.01, decay: 0.35, sustain: 0.2, release: 0.4 });

    voice.connect(voice.inputs.pitch, osc.inputs.frequency); // pitch is in Hz with bend applied
    voice.connect(voice.inputs.gate, amp.inputs.gate);
    voice.connect(voice.inputs.gate, fenv.inputs.gate);
    voice.connect(fenv.outputs.level, filt.inputs.cv);
    voice.level(amp.outputs.level); // feeds back via cvFeedback for quietest-release stealing
    voice.chain(osc, filt, amp, voice.outputs.audio);

    voice.expose('Osc', { waveform: osc.parameters.waveform, detune: osc.parameters.detuneCents });
    voice.expose('Filter', { cutoff: filt.parameters.cutoff, resonance: filt.parameters.resonance });
    voice.expose('Env', { attack: amp.parameters.attack, release: amp.parameters.release });
  });

  const space = synth.add('reverb', reverb, { wet: 0.3 });
  synth.chain(synth.inputs.midi, voices, space, synth.outputs.audio);

  // Promote ganged voice controls to the outer instrument:
  synth.expose('Synth', {
    waveform: voices.controls.waveform,
    cutoff: voices.controls.cutoff,
    resonance: voices.controls.resonance,
    attack: voices.controls.attack,
    release: voices.controls.release,
  });`,

  macros: `Topic: Multi-Target Macros & Control Scaling
============================================

1. Multi-target macros (lower purely to controlValue + cvMath in Rust — zero audio-thread JS):
   Targets can be processor parameters OR ganged poly()/nested Device controls!
   const bloom = synth.macro('bloom', [
     [voices.controls.cutoff, 320, 9200],   // drives all N poly voices together!
     [voices.controls.detune, 6, 36],
     [space.parameters.wet, 0.12, 0.65],
   ], { label: 'Bloom', default: 0.25, group: 'Macro' });

2. Logarithmic / exponential control scaling:
   - Controls with unit 'Hz', 's', or 'ms' and min > 0, max/min >= 10 default to scale: 'log'.
   - Override explicitly on any control: { scale: 'linear' | 'log' | 'exp' }.
   - Compact sliders and mountDeviceView honor control.scale automatically.`,

  presets: `Topic: First-Class Presets
==========================

Declare validated presets directly on your Device (after declaring its controls):

  synth
    .preset('Glass Arp', { cutoff: 4800, resonance: 0.35, waveform: 'triangle', mix: 0.45 })
    .preset('Dark Pad',  { cutoff: 900,  resonance: 0.6,  waveform: 'supersaw', mix: 0.72 });

Presets automatically flow into:
  - project.json ("presets": [...])
  - Browser: player.presets, await player.loadPreset('Dark Pad')
  - UI:      mountDeviceView() renders a preset strip automatically
  - CLI:     manifold inspect synth.js, manifold render synth.js --preset "Dark Pad"
  - Node:    renderDevice(synth, { preset: 'Dark Pad', controls: { cutoff: 1200 } })`,

  browser: `Topic: Browser Hosting & Manifold House UI Kit
==============================================

  import '@shamanicarts/manifold-ui-web/project-view.css'; // imports manifold-ui.css
  import { startInstrument, startEffect } from '@shamanicarts/manifold/browser';
  import {
    MANIFOLD_PALETTE,
    mountDeviceView,
    mountSettingsPanel,
  } from '@shamanicarts/manifold-ui-web';

  // Always call inside a trusted click / touchend / keydown gesture (avoid touch pointerdown):
  const player = await startInstrument(synth);
  await player.setControl('cutoff', 2400);
  await player.setControl('mode', 'highpass');
  await player.loadPreset('Glass Arp');
  const meters = await player.readMeters('env', 1); // bounded DSP meter readback

  // Framework-agnostic snapshot (works directly with React useSyncExternalStore):
  const unsub = player.onControl(({ name, value, values }) => { ... });

  // Batteries-included live Device face (grouped sliders, dropdowns, toggles, presets, keyboard):
  const view = mountDeviceView(document.getElementById('ui'), synth, player);

  // App-level controls (MIDI ports, sync, tempo, brightness) using Manifold's real widgets:
  const settings = mountSettingsPanel(document.getElementById('settings'), {
    title: 'Sync', accent: MANIFOLD_PALETTE.cyan.colour,
    items: [
      { key: 'clock', type: 'segmented', label: 'Clock', options: ['Standalone', 'MIDI', 'Link'], span: 'full' },
      { key: 'bpm', type: 'number', label: 'Tempo', value: 120, min: 30, max: 300, unit: 'BPM' },
      { key: 'send', type: 'toggle', label: 'Send MIDI clock', value: false },
    ],
  });

  // Scaffold a complete Manifold House UI web page in one command:
  //   ./node_modules/.bin/manifold init my-synth --instrument --web

  // Clean teardown:
  view.dispose();
  settings.destroy();
  await player.close();`,

  headless: `Topic: Headless Verification Loop
=================================

Verify DSP without a browser:
  manifold inspect synth.js
  manifold render synth.js --note 60,64,67 --preset "Glass Arp" --analyze pitches
  manifold render effect.js --input chord --compare cutoff=300:8000
  manifold render effect.js --input chord --compare drive=1:18 --out out.wav
  manifold render synth.js --score cues.json --seconds 3 --out phrase.wav
  manifold preview . --port 0

cues.json example for a Device exposing cutoff
  {"notes":[{"note":60,"start":0,"duration":2,"velocity":95}],
   "automation":[{"time":0.573,"control":"cutoff","value":4100}]}
Score times are seconds. Omit notes for a control-only score.
Automation follows presets and --set, before same-sample MIDI. Values hold until changed.

Checks every render reports: RMS/peak dBFS, DC offset, NaN/Inf count, clipping count,
stereo correlation, diff RMS & audibleDifference for --compare, and pitch sequence.
Untrusted file? Add --confined to inspect/render (see 'manifold guide confined').`,

  confined: `Topic: Confined Devices (PsychoScript sandbox)
==============================================

Run untrusted or AI-generated Device code without letting it touch the machine. The file is
never imported by Node: it runs inside PsychoScript, a confined JS interpreter with no fetch,
fs, process, timers, eval, Function, Proxy or Reflect. Authors write ordinary modules
(import from '@shamanicarts/manifold', export default device; .ts may use erasable types).

  npm install psychoscript             # optional peer of @shamanicarts/manifold
  manifold inspect generated.ts --confined --json
  manifold render generated.ts --confined --input chord --json [--timeout 2000]

From code:
  import { runConfinedDevice } from '@shamanicarts/manifold/confined';
  const res = await runConfinedDevice(source, { typescript: true, timeoutMs: 2000 });
  if (res.ok) await renderDevice(res.project, { seconds: 1 });
  else console.log(res.error.kind, res.error.location, res.error.suggestions);

Results never throw. Failures keep the author's line/column, PsychoScript syntax carets,
TimeoutExceeded for runaway loops, and Manifold's "did you mean" suggestions.
The lowered project is the same JSON a native import produces.

Stateful controllers (the manifold.package 'var ManifoldProject = ...' bundle shape):
  const { session } = await createConfinedControllerSession(bundle, { host });
  await session.call('step');
  const bytes = await session.save();              // live closures -> Uint8Array
  const { session: again } = await restoreConfinedControllerSession(bytes, { host });`,

  'custom-nodes': `Topic: External Rust DSP Nodes (manifold-node-v1)
=================================================

Implement manifold_node::CustomNode + CustomNodeFactory in your own Rust crate:
  - Export spec.json from CustomNodeSpec::to_json() (single source of truth).
  - Build wasm32-unknown-unknown cdylib with manifold_node::export_node_module!(factory).
  - In JS: const myNode = defineCustomNode(spec); fx.add('fx', myNode, { ... });
  - Load dynamically in browser via startEffect(fx, { input, modules: ['./my_node.wasm'] })
    or headless via manifold render effect.js --module ./my_node.wasm.`,
};

export function cmdGuide(positionals, flags) {
  const topic = (positionals[0] ?? 'overview').toLowerCase();
  if (flags.help) {
    console.log(
      `Usage: manifold guide [topic] [--json]\n  Topics: ${Object.keys(TOPICS).join(', ')}`,
    );
    return 0;
  }
  const text = TOPICS[topic];
  if (!text) {
    console.error(
      `Unknown guide topic "${topic}". Available topics: ${Object.keys(TOPICS).join(', ')}`,
    );
    return 2;
  }
  if (flags.json) {
    console.log(JSON.stringify({ topic, topics: Object.keys(TOPICS), content: text }, null, 2));
  } else {
    console.log(text);
  }
  return 0;
}
