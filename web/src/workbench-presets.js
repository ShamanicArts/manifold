// Categorized playable Mini-VST presets for the Manifold Browser Workbench.
// Every preset is a clean, idiomatic ES module evaluated live by LiveProjectRuntime,
// linted by inspectDeviceSource(), and rendered by @shamanicarts/manifold/ui/project-view.
import reactiveToneSource from '../../packages/manifold/examples/reactive-tone.js?raw';

const DUB_ARP_SOURCE = `import {
  createInstrument, midiArpeggiator, voiceSynth,
  lowPassFilter, stereoDelay, reverb,
} from '@shamanicarts/manifold';

const synth = createInstrument({ id: 'dub-echo-arp', name: 'Dub Echo Arp' });
const arp = synth.add('arp', midiArpeggiator, {
  rateHz: 5.5, direction: 'Ping-pong', octaves: 2, gate: 0.55, hold: 'On',
});
const voice = synth.add('voice', voiceSynth, {
  waveform: 'Saw', attack: 0.008, decay: 0.22, sustain: 0.32, release: 0.38, level: 0.28,
});
const filter = synth.add('filter', lowPassFilter, { cutoff: 2100, resonance: 0.55 });
const delay = synth.add('delay', stereoDelay, {
  leftTimeMs: 254, rightTimeMs: 381, feedback: 0.46, cutoffHz: 3200, mix: 0.36, pingPong: 'On',
});
const space = synth.add('space', reverb, { roomSize: 0.68, damping: 0.45, wet: 0.24, dry: 0.92 });

synth.connect(synth.inputs.midi, arp.inputs.midi);
synth.connect(arp.outputs.out, voice.inputs.midi);
synth.chain(voice, filter, delay, space, synth.outputs.audio);

const arpRate = synth.control('arpRate', arp.parameters.rateHz,
  { label: 'Arp Rate', min: 1, max: 16, default: 5.5 });
const arpGate = synth.control('arpGate', arp.parameters.gate,
  { label: 'Arp Gate', min: 0.1, max: 0.95, default: 0.55 });
const brightness = synth.control('brightness', filter.parameters.cutoff,
  { label: 'Brightness', min: 140, max: 8500, default: 2100 });
const resonance = synth.control('resonance', filter.parameters.resonance,
  { label: 'Resonance', min: 0.1, max: 0.92, default: 0.55 });
const echoMix = synth.control('echoMix', delay.parameters.mix,
  { label: 'Echo Mix', min: 0, max: 0.85, default: 0.36 });
const wet = synth.control('space', space.parameters.wet,
  { label: 'Reverb Wet', min: 0, max: 0.8, default: 0.24 });

synth.present((ui, live) => {
  const hz = Math.round(live.value(brightness));
  const rate = live.value(arpRate).toFixed(1);
  ui.group('Arp & Filter', (g) => {
    g.row((r) => {
      r.knob(arpRate);
      r.knob(arpGate);
      r.knob(brightness);
      r.knob(resonance);
    }, { id: 'arp-r1' });
    g.row((r) => {
      r.knob(echoMix);
      r.donut(wet);
    }, { id: 'arp-r2' });
    g.label(\`Arp \${rate} Hz · Cutoff \${hz} Hz · Latch hold is On\`, { id: 'readout' });
  }, { id: 'arp-grp', palette: 'violet', span: 'full' });
  ui.keyboard({ id: 'keyboard', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default synth;
`;

const UI_KIT_SHOWCASE_SOURCE = `import {
  createInstrument, wavetableOsc, analogFilter, eq8, reverb,
  voiceAllocator, adsr, modulatedGain, mixer,
} from '@shamanicarts/manifold';

// Portable UI Kit Showcase — every widget below renders 1:1 in Browser & Native egui.
const synth = createInstrument({ id: 'ui-kit-showcase', name: 'UI Kit Showcase' });
const osc = synth.add('osc', wavetableOsc, {
  table: 'FormantVowel', freqHz: 220, tablePos: 0.35, warpMode: 'Squeeze', warp: 0.25,
  unison: 5, detuneCents: 18, spread: 0.8, level: 0.34,
});
const filt = synth.add('filt', analogFilter, {
  topology: 'Ladder24', cutoffHz: 2400, resonance: 0.35, driveDb: 4, mix: 1,
});
const eq = synth.add('eq', eq8, {
  band1Enabled: 'On', band1Curve: 'Low shelf', band1Frequency: 120, band1GainDb: 2.5, band1Q: 0.8,
  band4Enabled: 'On', band4Curve: 'Bell', band4Frequency: 1400, band4GainDb: -2, band4Q: 1.4,
  band8Enabled: 'On', band8Curve: 'Tilt shelf', band8Frequency: 2800, band8GainDb: 1.5, band8Q: 0.7,
});
const env = synth.add('env', adsr, { attack: 0.015, decay: 0.28, sustain: 0.55, release: 0.45 });
const vca = synth.add('vca', modulatedGain, { base: 0.15, depth: 0.85 });
const space = synth.add('space', reverb, { roomSize: 0.55, damping: 0.4, wet: 0.22, dry: 0.9 });
const alloc = synth.add('alloc', voiceAllocator, { config: { voices: 1 } });
const out = synth.add('out', mixer, { config: { inputs: 1 }, masterLevel: 0.85 });

synth.connect(synth.inputs.midi, alloc.inputs.midi);
synth.connect(alloc.outputs['pitch-1'], osc.inputs.freqHz);
synth.connect(alloc.outputs['gate-1'], env.inputs.gate);
synth.connect(env.outputs.level, vca.inputs.cv);
synth.chain(osc, filt, eq, vca, space, out.inputs['in-1']);
synth.connect(out.outputs.out, synth.outputs.audio);

const pos = synth.control('pos', osc.parameters.tablePos, { label: 'Morph', min: 0, max: 1, default: 0.35 });
const warp = synth.control('warp', osc.parameters.warp, { label: 'Warp', min: 0, max: 1, default: 0.25 });
const tbl = synth.control('tbl', osc.parameters.table, { label: 'Table' });
const cutoff = synth.control('cutoff', filt.parameters.cutoffHz, { label: 'Cutoff', min: 80, max: 12000, default: 2400, unit: 'Hz' });
const res = synth.control('res', filt.parameters.resonance, { label: 'Resonance', min: 0, max: 0.95, default: 0.35 });
const topo = synth.control('topo', filt.parameters.topology, { label: 'Topology' });
const atk = synth.control('atk', env.parameters.attack, { label: 'Attack', min: 0.002, max: 1.5, default: 0.015, unit: 's' });
const dec = synth.control('dec', env.parameters.decay, { label: 'Decay', min: 0.01, max: 2, default: 0.28, unit: 's' });
const sus = synth.control('sus', env.parameters.sustain, { label: 'Sustain', min: 0, max: 1, default: 0.55 });
const rel = synth.control('rel', env.parameters.release, { label: 'Release', min: 0.02, max: 2.5, default: 0.45, unit: 's' });
const eqFreq = synth.control('eqFreq', eq.parameters.band4Frequency, { label: 'Mid Hz', min: 150, max: 8000, default: 1400, unit: 'Hz' });
const eqGain = synth.control('eqGain', eq.parameters.band4GainDb, { label: 'Mid dB', min: -12, max: 12, default: -2, unit: 'dB' });
const eqQ = synth.control('eqQ', eq.parameters.band4Q, { label: 'Mid Q', min: 0.3, max: 8, default: 1.4 });
const wet = synth.control('wet', space.parameters.wet, { label: 'Reverb', min: 0, max: 0.85, default: 0.22 });
const gain = synth.control('gain', out.parameters.masterLevel, { label: 'Master', min: 0, max: 1.2, default: 0.85 });

synth.present((ui) => {
  ui.tabs([
    {
      id: 'tab-controls',
      label: 'Widgets & XY',
      build: (t) => {
        t.group('Knobs, Donuts, Segmented & Fader', (g) => {
          g.row((r) => {
            r.knob(pos);
            r.knob(warp);
            r.donut(wet);
            r.fader(gain);
          }, { id: 'ui-row-1' });
          g.segmented(topo);
          g.dropdown(tbl);
        }, { id: 'ui-grp-1', palette: 'violet', span: 'full' });
        t.group('Filter XY Pad & ADSR', (g) => {
          g.xypad(cutoff, res, { id: 'ui-xy', xLabel: 'Cutoff', yLabel: 'Res' });
          g.adsr(atk, dec, sus, rel, { id: 'ui-adsr' });
        }, { id: 'ui-grp-2', palette: 'cyan', span: 'full' });
      },
    },
    {
      id: 'tab-displays',
      label: 'Wavetable & EQ',
      build: (t) => {
        t.group('Wavetable Display', (g) => {
          g.wavetable({ id: 'ui-wt', morph: pos, table: tbl, warp });
        }, { id: 'ui-grp-3', palette: 'blue', span: 'full' });
        t.group('Interactive EQ Band', (g) => {
          g.eq({
            id: 'ui-eq',
            bands: [{ id: 'mid', label: 'Mid', bandType: 'bell', freq: eqFreq, gain: eqGain, q: eqQ }],
          });
        }, { id: 'ui-grp-4', palette: 'amber', span: 'full' });
      },
    },
  ], { id: 'ui-tabs' });
  ui.chordPads({ id: 'chords', group: 'Play' });
  ui.keyboard({ id: 'keys', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default synth;
`;

const HAMMER_BANK_PIANO_SOURCE = `import { createInstrument, hammerBank, reverb } from '@shamanicarts/manifold';

// Coupled Piano & Dampers (hammerBank, code 191) — sympathetic string coupling + pedal.
const piano = createInstrument({ id: 'hammer-bank-piano', name: 'Hammer Bank Piano' });
const strings = piano.add('strings', hammerBank, {
  ringSec: 4.5, damperSec: 0.14, coupling: 0.35, hardness: 0.55,
  strikePosition: 0.14, pedal: 0, soft: 0, level: 0.36,
});
const hall = piano.add('hall', reverb, { roomSize: 0.62, damping: 0.48, wet: 0.22, dry: 0.92 });

piano.connect(piano.inputs.midi, strings.inputs.midi);
piano.chain(strings, hall, piano.outputs.audio);

const hardness = piano.control('hardness', strings.parameters.hardness, { label: 'Hammer', min: 0, max: 1, default: 0.55 });
const strike = piano.control('strike', strings.parameters.strikePosition, { label: 'Strike Pos', min: 0.04, max: 0.45, default: 0.14 });
const coupling = piano.control('coupling', strings.parameters.coupling, { label: 'Sympathetic', min: 0, max: 1, default: 0.35 });
const ring = piano.control('ring', strings.parameters.ringSec, { label: 'Ring', min: 0.5, max: 12, default: 4.5, unit: 's' });
const damper = piano.control('damper', strings.parameters.damperSec, { label: 'Damper', min: 0.02, max: 1.0, default: 0.14, unit: 's' });
const pedal = piano.control('pedal', strings.parameters.pedal, { label: 'Sustain Pedal', min: 0, max: 1, default: 0 });
const soft = piano.control('soft', strings.parameters.soft, { label: 'Una Corda', min: 0, max: 1, default: 0 });
const wet = piano.control('wet', hall.parameters.wet, { label: 'Hall', min: 0, max: 0.75, default: 0.22 });

piano.present((ui, live) => {
  ui.group('Strings & Hammers', (g) => {
    g.row((r) => {
      r.knob(hardness);
      r.knob(strike);
      r.knob(coupling);
      r.knob(ring);
    }, { id: 'hb-r1' });
    g.row((r) => {
      r.knob(damper);
      r.toggle(pedal);
      r.toggle(soft);
      r.donut(wet);
    }, { id: 'hb-r2' });
    g.label(\`Pedal \${live.value(pedal) > 0.5 ? 'DOWN' : 'UP'} · Coupling \${Math.round(live.value(coupling) * 100)}%\`, { id: 'status' });
  }, { id: 'hb-grp', palette: 'amber', span: 'full' });
  ui.chordPads({ id: 'chords', group: 'Play' });
  ui.keyboard({ id: 'keys', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default piano;
`;

const VENTED_REED_SOURCE = `import {
  createInstrument, voiceAllocator, ventedReed, reverb,
} from '@shamanicarts/manifold';

// Physical-Model Vented Reed Pipe (ventedReed, code 193) — breath pressure, aperture & tone-hole vent.
const pipe = createInstrument({ id: 'vented-reed-pipe', name: 'Vented Reed Pipe' });
const alloc = pipe.add('alloc', voiceAllocator, { config: { voices: 1 } });
const reed = pipe.add('reed', ventedReed, {
  freqHz: 293.66, pressure: 0.62, aperture: 0.45, vent: 0.15,
  cutoffHz: 2800, noise: 0.008, attackMs: 28, level: 0.24, hold: 'Gate',
});
const space = pipe.add('space', reverb, { roomSize: 0.58, damping: 0.42, wet: 0.26, dry: 0.9 });

pipe.connect(pipe.inputs.midi, alloc.inputs.midi);
pipe.connect(alloc.outputs['pitch-1'], reed.inputs.pitchHz);
pipe.connect(alloc.outputs['gate-1'], reed.inputs.gate);
pipe.connect(alloc.outputs['velocity-1'], reed.inputs.blow);
pipe.chain(reed, space, pipe.outputs.audio);

const pressure = pipe.control('pressure', reed.parameters.pressure, { label: 'Pressure', min: 0.05, max: 1, default: 0.62 });
const aperture = pipe.control('aperture', reed.parameters.aperture, { label: 'Aperture', min: 0.05, max: 0.78, default: 0.45 });
const vent = pipe.control('vent', reed.parameters.vent, { label: 'Vent Hole', min: 0, max: 1, default: 0.15 });
const cutoff = pipe.control('cutoff', reed.parameters.cutoffHz, { label: 'Bore LP', min: 1500, max: 9000, default: 2800, unit: 'Hz' });
const breath = pipe.control('breath', reed.parameters.noise, { label: 'Breath Noise', min: 0, max: 0.02, default: 0.008 });
const attack = pipe.control('attack', reed.parameters.attackMs, { label: 'Attack', min: 1, max: 45, default: 28, unit: 'ms' });
const hold = pipe.control('hold', reed.parameters.hold, { label: 'Drone Hold' });
const wet = pipe.control('wet', space.parameters.wet, { label: 'Room', min: 0, max: 0.8, default: 0.26 });

pipe.present((ui) => {
  ui.group('Reed & Bore', (g) => {
    g.row((r) => {
      r.knob(pressure);
      r.knob(aperture);
      r.knob(vent);
      r.knob(cutoff);
    }, { id: 'vr-r1' });
    g.row((r) => {
      r.knob(breath);
      r.knob(attack);
      r.toggle(hold);
      r.donut(wet);
    }, { id: 'vr-r2' });
  }, { id: 'vr-grp', palette: 'green', span: 'full' });
  ui.keyboard({ id: 'keys', firstNote: 50, noteCount: 25, group: 'Play' });
});

export default pipe;
`;

const THROUGH_ZERO_FM_SOURCE = `import {
  createDevice, audio, oscillator, throughZeroOsc, dcBlocker, reverb,
} from '@shamanicarts/manifold';

// Stereo Through-Zero Oscillator (throughZeroOsc, code 190) — true signed linear FM, PM, Sync & AM.
const dev = createDevice({ id: 'through-zero-fm', name: 'Through-Zero FM/PM' });
const out = dev.output('audio', audio.stereo);

const mod = dev.add('mod', oscillator, { waveform: 'Sine', frequency: 220, level: 0.75 });
const tz = dev.add('tz', throughZeroOsc, {
  freqHz: 220, deviationHz: 320, pmIndex: 1.2, amDepth: 0,
  level: 0.32, pmMode: 'Independent', direction: 'Signed',
});
const dc = dev.add('dc', dcBlocker);
const space = dev.add('space', reverb, { roomSize: 0.45, damping: 0.5, wet: 0.18, dry: 0.92 });

dev.connect(mod.outputs.out, tz.inputs.fm);
dev.connect(mod.outputs.out, tz.inputs.pm);
dev.connect(mod.outputs.out, tz.inputs.am);
dev.chain(tz, dc, space, out);

const carrierHz = dev.control('carrierHz', tz.parameters.freqHz, { label: 'Carrier', min: 40, max: 880, default: 220, unit: 'Hz' });
const modHz = dev.control('modHz', mod.parameters.frequency, { label: 'Modulator', min: 20, max: 1200, default: 220, unit: 'Hz' });
const tzFm = dev.control('tzFm', tz.parameters.deviationHz, { label: 'TZ-FM Dev', min: 0, max: 2400, default: 320, unit: 'Hz' });
const pm = dev.control('pm', tz.parameters.pmIndex, { label: 'PM Index', min: 0, max: 8, default: 1.2 });
const am = dev.control('am', tz.parameters.amDepth, { label: 'AM Depth', min: 0, max: 1, default: 0 });
const pmMode = dev.control('pmMode', tz.parameters.pmMode, { label: 'PM Mode' });

dev.present((ui, live) => {
  const ratio = (live.value(modHz) / Math.max(1, live.value(carrierHz))).toFixed(2);
  ui.group('Through-Zero Core', (g) => {
    g.row((r) => {
      r.knob(carrierHz);
      r.knob(modHz);
      r.knob(tzFm);
      r.knob(pm);
    }, { id: 'tz-r1' });
    g.row((r) => {
      r.knob(am);
      r.segmented(pmMode);
    }, { id: 'tz-r2' });
    g.label(\`Mod:Carrier = \${ratio}× · Linear TZ-FM keeps pitch center locked past 0 Hz\`, { id: 'readout' });
  }, { id: 'tz-grp', palette: 'cyan', span: 'full' });
});

export default dev;
`;

const TONEWHEEL_ORGAN_SOURCE = `import {
  createInstrument, createTonewheelEngine, chorus, reverb,
} from '@shamanicarts/manifold';

// Free-running Shared Tonewheel Organ (createTonewheelEngine) — compact 17-key manual + 4 jazz drawbars.
const organ = createInstrument({ id: 'tonewheel-organ', name: 'Tonewheel Organ' });
const wheel = organ.add('wheel', createTonewheelEngine({
  name: 'Tonewheel Bank',
  lowNote: 48,
  highNote: 64,
  wheelLevel: 0.14,
  stops: [
    { semitones: -12, label: '16′', gain: 0.78 },
    { semitones: 0, label: '8′', gain: 1.0 },
    { semitones: 12, label: '4′', gain: 0.65 },
    { semitones: 19, label: '2⅔′', gain: 0.32 },
  ],
}));
const rotary = organ.add('rotary', chorus, {
  rateHz: 5.6, depth: 0.42, voices: 3, spread: 0.9, feedback: 0.08, mix: 0.45,
});
const room = organ.add('room', reverb, { roomSize: 0.48, damping: 0.55, wet: 0.18, dry: 0.92 });

organ.connect(organ.inputs.midi, wheel.inputs.midi);
organ.chain(wheel, rotary, room, organ.outputs.audio);

const db16 = organ.control('db16', wheel.controls.drawbar1, { label: '16′' });
const db8 = organ.control('db8', wheel.controls.drawbar2, { label: '8′' });
const db4 = organ.control('db4', wheel.controls.drawbar3, { label: '4′' });
const db223 = organ.control('db223', wheel.controls.drawbar4, { label: '2⅔′' });
const rotRate = organ.control('rotRate', rotary.parameters.rateHz, { label: 'Leslie Rate', min: 0.6, max: 8.5, default: 5.6, unit: 'Hz' });
const rotMix = organ.control('rotMix', rotary.parameters.mix, { label: 'Leslie Mix', min: 0, max: 1, default: 0.45 });
const wet = organ.control('wet', room.parameters.wet, { label: 'Room', min: 0, max: 0.7, default: 0.18 });

organ.present((ui) => {
  ui.group('Drawbars (Free-Running Shared Wheels)', (g) => {
    g.row((r) => {
      r.fader(db16);
      r.fader(db8);
      r.fader(db4);
      r.fader(db223);
    }, { id: 'tw-r1' });
  }, { id: 'tw-grp-1', palette: 'amber', span: 'full' });
  ui.group('Rotary & Room', (g) => {
    g.row((r) => {
      r.knob(rotRate);
      r.knob(rotMix);
      r.donut(wet);
    }, { id: 'tw-r2' });
  }, { id: 'tw-grp-2', palette: 'violet', span: 'full' });
  ui.chordPads({ id: 'chords', group: 'Play' });
  ui.keyboard({ id: 'keys', firstNote: 48, noteCount: 17, group: 'Play' });
});

export default organ;
`;

const WAVETABLE_SPECTRAL_SOURCE = `import {
  createInstrument, wavetableOsc, analogFilter, voiceAllocator, adsr, modulatedGain, reverb,
} from '@shamanicarts/manifold';

// Upgraded WavetableOsc (PC-024/029/035/037): 16 unison, stack modes, Squeeze warp,
// and 11 real-time FFT spectral morph modes (Vocode, FormantScale, HarmonicStretch, Smear, Shepard...).
const synth = createInstrument({ id: 'wavetable-spectral', name: 'Wavetable Spectral 16u' });
const alloc = synth.add('alloc', voiceAllocator, { config: { voices: 1 } });
const wt = synth.add('wt', wavetableOsc, {
  table: 'HarmonicOrgan', freqHz: 110, tablePos: 0.4, warpMode: 'Squeeze', warp: 0.35,
  unison: 7, detuneCents: 22, spread: 0.85, unisonBlend: 0.72, unisonStack: 'Super',
  spectralMode: 'FormantScale', spectralAmount: 0.35, level: 0.32,
});
const filt = synth.add('filt', analogFilter, { topology: 'Ladder24', cutoffHz: 4200, resonance: 0.25, driveDb: 3 });
const env = synth.add('env', adsr, { attack: 0.012, decay: 0.35, sustain: 0.65, release: 0.5 });
const vca = synth.add('vca', modulatedGain, { base: 0.12, depth: 0.88 });
const space = synth.add('space', reverb, { roomSize: 0.65, damping: 0.4, wet: 0.24, dry: 0.9 });

synth.connect(synth.inputs.midi, alloc.inputs.midi);
synth.connect(alloc.outputs['pitch-1'], wt.inputs.freqHz);
synth.connect(alloc.outputs['gate-1'], env.inputs.gate);
synth.connect(env.outputs.level, vca.inputs.cv);
synth.chain(wt, filt, vca, space, synth.outputs.audio);

const table = synth.control('table', wt.parameters.table, { label: 'Table' });
const pos = synth.control('pos', wt.parameters.tablePos, { label: 'Morph', min: 0, max: 1, default: 0.4 });
const specMode = synth.control('specMode', wt.parameters.spectralMode, { label: 'Spectral Mode' });
const specAmt = synth.control('specAmt', wt.parameters.spectralAmount, { label: 'Spectral Amt', min: -1, max: 1, default: 0.35 });
const warpMode = synth.control('warpMode', wt.parameters.warpMode, { label: 'Warp Mode' });
const warp = synth.control('warp', wt.parameters.warp, { label: 'Warp', min: 0, max: 1, default: 0.35 });
const unison = synth.control('unison', wt.parameters.unison, { label: 'Unison', min: 1, max: 16, default: 7 });
const stack = synth.control('stack', wt.parameters.unisonStack, { label: 'Stack' });
const blend = synth.control('blend', wt.parameters.unisonBlend, { label: 'Blend', min: 0, max: 1, default: 0.72 });
const detune = synth.control('detune', wt.parameters.detuneCents, { label: 'Detune', min: 0, max: 60, default: 22, unit: 'ct' });

synth.present((ui) => {
  ui.group('Wavetable & Spectral Morph', (g) => {
    g.wavetable({ id: 'wt-disp', morph: pos, table, warp });
    g.row((r) => {
      r.dropdown(table);
      r.dropdown(specMode);
      r.dropdown(warpMode);
    }, { id: 'wt-r1' });
    g.row((r) => {
      r.knob(pos);
      r.knob(specAmt);
      r.knob(warp);
    }, { id: 'wt-r2' });
  }, { id: 'wt-grp-1', palette: 'violet', span: 'full' });
  ui.group('16-Voice Unison Stack', (g) => {
    g.row((r) => {
      r.knob(unison);
      r.knob(detune);
      r.knob(blend);
      r.dropdown(stack);
    }, { id: 'wt-r3' });
  }, { id: 'wt-grp-2', palette: 'cyan', span: 'full' });
  ui.keyboard({ id: 'keys', firstNote: 45, noteCount: 25, group: 'Play' });
});

export default synth;
`;

const SCANNED_BANK_SOURCE = `import {
  createDevice, audio, scannedBank, lfo, reverb, preparePartialTracks,
} from '@shamanicarts/manifold';

// Fixed-Cadence Scanned Partial Bank (scannedBank, code 192) — scans harmonic partial snapshots smoothly.
const dev = createDevice({ id: 'scanned-bank-synth', name: 'Scanned Partial Bank' });
const out = dev.output('audio', audio.stereo);

const sweep = dev.add('sweep', lfo, { waveform: 'Sine', rate: 0.22 });
const bank = dev.add('bank', scannedBank, {
  frequency: 146.83, amplitude: 0.45, enabled: 'On', stereoSpread: 0.75,
  unison: 3, detuneCents: 12, drive: 0.25, smooth: 0.4, contrast: 0.55,
});
const tracks = preparePartialTracks(
  [
    Array.from({ length: 12 }, (_, i) => ({ id: i + 1, frequency: 146.83 * (i + 1), amplitude: 1 / (i + 1), phase: 0 })),
    Array.from({ length: 12 }, (_, i) => ({ id: i + 1, frequency: 146.83 * (i + 1) * (i % 2 === 0 ? 1 : 1.5), amplitude: (i % 2 === 0 ? 0.9 : 0.45) / (i + 1), phase: 0 })),
    Array.from({ length: 12 }, (_, i) => ({ id: i + 1, frequency: 146.83 * Math.pow(i + 1, 1.18), amplitude: Math.exp(-i * 0.22), phase: 0 })),
  ],
  { fundamental: 146.83 },
);
for (const target of tracks.targets) bank.partials(target);
const space = dev.add('space', reverb, { roomSize: 0.72, damping: 0.35, wet: 0.3, dry: 0.88 });

dev.connect(sweep.outputs.uni, bank.inputs.position);
dev.chain(bank, space, out);

const freq = dev.control('freq', bank.parameters.frequency, { label: 'Pitch', min: 55, max: 440, default: 146.83, unit: 'Hz' });
const rate = dev.control('rate', sweep.parameters.rate, { label: 'Scan Hz', min: 0.05, max: 3, default: 0.22, unit: 'Hz' });
const contrast = dev.control('contrast', bank.parameters.contrast, { label: 'Contrast', min: 0, max: 1, default: 0.55 });
const smooth = dev.control('smooth', bank.parameters.smooth, { label: 'Smooth', min: 0, max: 1, default: 0.4 });
const drive = dev.control('drive', bank.parameters.drive, { label: 'Drive', min: 0, max: 1, default: 0.25 });
const spread = dev.control('spread', bank.parameters.stereoSpread, { label: 'Spread', min: 0, max: 1, default: 0.75 });

dev.present((ui) => {
  ui.group('Scanned Partial Bank', (g) => {
    g.row((r) => {
      r.knob(freq);
      r.knob(rate);
      r.knob(contrast);
      r.knob(smooth);
    }, { id: 'sb-r1' });
    g.row((r) => {
      r.knob(drive);
      r.knob(spread);
    }, { id: 'sb-r2' });
  }, { id: 'sb-grp', palette: 'blue', span: 'full' });
});

export default dev;
`;

const ANALOG_FILTER_LAB_SOURCE = `import {
  createDevice, audio, sawOscillator, analogFilter, lfo,
} from '@shamanicarts/manifold';

// AnalogFilter 8 Topologies (PC-023): Ladder24, Diode303, SallenKey, SemMorph,
// CombPlus, CombMinus, Formant (A->E->I->O->U), and RingMod.
const dev = createDevice({ id: 'analog-filter-lab', name: 'Analog Filter 8-Topo' });
const out = dev.output('audio', audio.stereo);

const src = dev.add('src', sawOscillator, { frequency: 110, level: 0.28 });
const carrier = dev.add('carrier', sawOscillator, { frequency: 165, level: 0.22 });
const filt = dev.add('filt', analogFilter, {
  topology: 'Formant', cutoffHz: 950, resonance: 0.62, driveDb: 6,
  bassComp: 0.35, morph: 0.35, fmDepth: 0.15, mix: 1,
});
const wobble = dev.add('wobble', lfo, { waveform: 'Sine', rate: 0.45 });

dev.connect(src.outputs.out, filt.inputs.audio);
dev.connect(carrier.outputs.out, filt.inputs.fm);
dev.connect(wobble.outputs.uni, filt.inputs.morph);
dev.connect(filt.outputs.out, out);

const topo = dev.control('topo', filt.parameters.topology, { label: 'Topology' });
const cutoff = dev.control('cutoff', filt.parameters.cutoffHz, { label: 'Cutoff / Pitch', min: 40, max: 10000, default: 950, unit: 'Hz' });
const res = dev.control('res', filt.parameters.resonance, { label: 'Resonance / FB', min: 0, max: 0.96, default: 0.62 });
const morph = dev.control('morph', filt.parameters.morph, { label: 'Morph / Vowel', min: 0, max: 1, default: 0.35 });
const drive = dev.control('drive', filt.parameters.driveDb, { label: 'Drive', min: 0, max: 24, default: 6, unit: 'dB' });
const fmDepth = dev.control('fmDepth', filt.parameters.fmDepth, { label: 'FM / Ext Ring', min: 0, max: 1, default: 0.15 });
const pitch = dev.control('pitch', src.parameters.frequency, { label: 'Source Hz', min: 55, max: 440, default: 110, unit: 'Hz' });

dev.present((ui, live) => {
  const idx = Math.round(live.value(topo));
  const activeName = topo.choices?.[idx] ?? String(idx);
  ui.group('8-Topology Creative Filter', (g) => {
    g.segmented(topo);
    g.xypad(cutoff, res, { id: 'af-xy', xLabel: 'Cutoff / Pitch', yLabel: 'Res / Feedback' });
    g.row((r) => {
      r.knob(morph);
      r.knob(drive);
      r.knob(fmDepth);
      r.knob(pitch);
    }, { id: 'af-r1' });
    g.label(\`Active: \${activeName} · Drag XY pad for atomic cutoff + resonance\`, { id: 'topo-info' });
  }, { id: 'af-grp', palette: 'pink', span: 'full' });
});

export default dev;
`;

const EQ8_MASTERING_SOURCE = `import {
  createDevice, audio, sawOscillator, stereoWidener, eq8,
} from '@shamanicarts/manifold';

// Upgraded EQ8 (PC-039): Tilt shelf, per-band Stereo/Left/Right/Mid/Side placement,
// and 12 / 24 / 48 dB/oct Butterworth LP/HP slopes.
const dev = createDevice({ id: 'eq8-mastering', name: 'EQ8 Tilt & M/S' });
const out = dev.output('audio', audio.stereo);

const src = dev.add('src', sawOscillator, { frequency: 130.81, level: 0.25 });
const wide = dev.add('wide', stereoWidener, { width: 1.45, monoLowCutoff: 140, monoLow: 'On' });
const eq = dev.add('eq', eq8, {
  band1Enabled: 'On', band1Curve: 'High pass', band1Frequency: 110, band1Q: 0.71, band1Placement: 'Side', band1Slope: '48 dB/oct',
  band2Enabled: 'On', band2Curve: 'Bell', band2Frequency: 720, band2GainDb: 4.5, band2Q: 1.8, band2Placement: 'Mid',
  band3Enabled: 'On', band3Curve: 'Tilt shelf', band3Frequency: 1400, band3GainDb: 3.0, band3Q: 0.71, band3Placement: 'Stereo',
  band4Enabled: 'On', band4Curve: 'Low pass', band4Frequency: 6500, band4Q: 0.71, band4Placement: 'Stereo', band4Slope: '48 dB/oct',
});

dev.chain(src, wide, eq, out);

const hpFreq = dev.control('hpFreq', eq.parameters.band1Frequency, { label: 'HPF Hz', min: 25, max: 800, default: 110, unit: 'Hz' });
const hpSlope = dev.control('hpSlope', eq.parameters.band1Slope, { label: 'HPF Slope' });
const hpPlace = dev.control('hpPlace', eq.parameters.band1Placement, { label: 'HPF M/S' });
const bellFreq = dev.control('bellFreq', eq.parameters.band2Frequency, { label: 'Bell Hz', min: 150, max: 6000, default: 720, unit: 'Hz' });
const bellGain = dev.control('bellGain', eq.parameters.band2GainDb, { label: 'Bell dB', min: -18, max: 18, default: 4.5, unit: 'dB' });
const bellPlace = dev.control('bellPlace', eq.parameters.band2Placement, { label: 'Bell M/S' });
const tiltFreq = dev.control('tiltFreq', eq.parameters.band3Frequency, { label: 'Tilt Pivot', min: 200, max: 6000, default: 1400, unit: 'Hz' });
const tiltGain = dev.control('tiltGain', eq.parameters.band3GainDb, { label: 'Tilt dB', min: -12, max: 12, default: 3.0, unit: 'dB' });

dev.present((ui) => {
  ui.group('EQ Curve & Tilt Shelf', (g) => {
    g.eq({
      id: 'eq8-curve',
      bands: [
        { id: 'hp', label: 'HP', bandType: 'highpass', freq: hpFreq },
        { id: 'mid', label: 'Mid', bandType: 'bell', freq: bellFreq, gain: bellGain },
        { id: 'tilt', label: 'Tilt', bandType: 'highshelf', freq: tiltFreq, gain: tiltGain },
      ],
    });
    g.row((r) => {
      r.knob(tiltFreq);
      r.knob(tiltGain);
      r.knob(bellFreq);
      r.knob(bellGain);
    }, { id: 'eq8-r1' });
  }, { id: 'eq8-grp-1', palette: 'cyan', span: 'full' });
  ui.group('Slopes (12/24/48) & Placement (St/L/R/M/S)', (g) => {
    g.row((r) => {
      r.knob(hpFreq);
      r.segmented(hpSlope);
    }, { id: 'eq8-r2' });
    g.row((r) => {
      r.dropdown(hpPlace);
      r.dropdown(bellPlace);
    }, { id: 'eq8-r3' });
  }, { id: 'eq8-grp-2', palette: 'amber', span: 'full' });
});

export default dev;
`;

const DYNAMIC_EQ_SOURCE = `import {
  createDevice, audio, sawOscillator, lfo, modulatedGain, createDynamicEqEngine,
} from '@shamanicarts/manifold';

// Composed Dynamic EQ Engine (createDynamicEqEngine, D08) — built declaratively from
// atomic biquad + stereoDetector + gainComputer + dynamic stereo gain.
const dev = createDevice({ id: 'dynamic-eq-demo', name: 'Dynamic EQ Engine' });
const out = dev.output('audio', audio.stereo);

const src = dev.add('src', sawOscillator, { frequency: 220, level: 0.36 });
const pulse = dev.add('pulse', lfo, { waveform: 'Sine', rate: 1.5 });
const pump = dev.add('pump', modulatedGain, { base: 0.25, depth: 0.75 });
const dynEq = dev.add('dynEq', createDynamicEqEngine({
  bands: [{ freqHz: 660, q: 3.2, thresholdDb: -22, ratio: 6, rangeDb: 14, attackMs: 8, releaseMs: 120 }],
}));

dev.connect(src.outputs.out, pump.inputs.audio);
dev.connect(pulse.outputs.uni, pump.inputs.cv);
dev.chain(pump, dynEq, out);

const freq = dev.control('freq', dynEq.controls.band1FreqHz, { label: 'Band Hz' });
const q = dev.control('q', dynEq.controls.band1Q, { label: 'Band Q' });
const thresh = dev.control('thresh', dynEq.controls.band1ThresholdDb, { label: 'Threshold' });
const ratio = dev.control('ratio', dynEq.controls.band1Ratio, { label: 'Ratio' });
const range = dev.control('range', dynEq.controls.band1RangeDb, { label: 'Max Cut' });
const staticGain = dev.control('staticGain', dynEq.controls.band1StaticGainDb, { label: 'Static dB' });
const attack = dev.control('attack', dynEq.controls.band1AttackMs, { label: 'Attack' });
const release = dev.control('release', dynEq.controls.band1ReleaseMs, { label: 'Release' });
const mix = dev.control('mix', dynEq.controls.mix, { label: 'Mix' });

dev.present((ui) => {
  ui.group('Dynamic Resonance Tamer (Composed Engine)', (g) => {
    g.row((r) => {
      r.knob(freq);
      r.knob(q);
      r.knob(thresh);
      r.knob(ratio);
    }, { id: 'deq-r1' });
    g.row((r) => {
      r.knob(range);
      r.knob(staticGain);
      r.knob(attack);
      r.knob(release);
    }, { id: 'deq-r2' });
    g.slider(mix);
    g.label('Composed from atomic biquad + detector + gainComputer', { id: 'note' });
  }, { id: 'deq-grp', palette: 'green', span: 'full' });
});

export default dev;
`;

const SPECTRAL_MASK_SOURCE = `import {
  createDevice, audio, noise, sawOscillator, biquad, lfo, cvMath,
  modulatedGain, spectralMask, mixer,
} from '@shamanicarts/manifold';

// Dual-Input Stereo STFT Ratio Mask (spectralMask, code 195) — a sweeping resonant key
// carves a matching spectral notch out of a wide broadband pad in real time.
const dev = createDevice({ id: 'spectral-mask-fx', name: 'Spectral Ratio Mask' });
const out = dev.output('audio', audio.stereo);

const bed = dev.add('bed', noise, { color: 0.5, level: 0.42 });
const keyOsc = dev.add('keyOsc', sawOscillator, { frequency: 220, level: 0.5 });
const keySweep = dev.add('keySweep', lfo, { waveform: 'Sine', rate: 0.45 });
const keyScale = dev.add('keyScale', cvMath, { operation: 'Multiply', constant: 1800 });
const keyBase = dev.add('keyBase', cvMath, { operation: 'Add', constant: 320 });
const keyBand = dev.add('keyBand', biquad, { mode: 'Bandpass', freqHz: 900, q: 1.4, mix: 1 });
const keyPulse = dev.add('keyPulse', lfo, { waveform: 'Square', rate: 2.0 });
const keyGate = dev.add('keyGate', modulatedGain, { base: 0.05, depth: 0.95 });
const mask = dev.add('mask', spectralMask, { amount: 1.0, strength: 48, floorDb: -48 });
const mix = dev.add('mix', mixer, { config: { inputs: 2 }, masterLevel: 0.9, input1Gain: 1.0, input2Gain: 0.0 });

dev.connect(keySweep.outputs.uni, keyScale.inputs.a);
dev.connect(keyScale.outputs.out, keyBase.inputs.a);
dev.connect(keyBase.outputs.out, keyBand.inputs.freqHz);
dev.connect(keyOsc.outputs.out, keyBand.inputs.audio);
dev.connect(keyBand.outputs.out, keyGate.inputs.audio);
dev.connect(keyPulse.outputs.uni, keyGate.inputs.cv);
dev.connect(bed.outputs.out, mask.inputs.audio);
dev.connect(keyGate.outputs.out, mask.inputs.key);
dev.connect(mask.outputs.out, mix.inputs['in-1']);
dev.connect(keyGate.outputs.out, mix.inputs['in-2']);
dev.connect(mix.outputs.out, out);

const amount = dev.control('amount', mask.parameters.amount, { label: 'Mask Amt', min: 0, max: 1, default: 1.0 });
const strength = dev.control('strength', mask.parameters.strength, { label: 'Strength', min: 0, max: 96, default: 48 });
const floorDb = dev.control('floorDb', mask.parameters.floorDb, { label: 'Floor dB', min: -96, max: 0, default: -48, unit: 'dB' });
const keyRate = dev.control('keyRate', keyPulse.parameters.rate, { label: 'Key Pulse', min: 0.25, max: 8, default: 2.0, unit: 'Hz' });
const keyMon = dev.control('keyMon', mix.parameters.input2Gain, { label: 'Audition Key', min: 0, max: 0.8, default: 0.0 });

dev.present((ui) => {
  ui.group('STFT Dual-Input Ratio Mask', (g) => {
    g.row((r) => {
      r.knob(amount);
      r.knob(strength);
      r.knob(floorDb);
      r.knob(keyRate);
    }, { id: 'sm-r1' });
    g.slider(keyMon);
    g.label('Pulsing swept key carves live STFT notches out of the pink-noise bed (raise Audition Key to hear the sidechain)', { id: 'info' });
  }, { id: 'sm-grp', palette: 'violet', span: 'full' });
});

export default dev;
`;

const SPECTRAL_FREEZE_LOOPER_SOURCE = `import {
  createInstrument, voiceSynth, microLooper, spectralFreeze, delayTap,
} from '@shamanicarts/manifold';

// Wave 2 Atomic Primitives (177-179): delayTap + microLooper + spectralFreeze chained on a live synth.
const synth = createInstrument({ id: 'freeze-micro-rig', name: 'Freeze & Micro-Looper' });
const voice = synth.add('voice', voiceSynth, {
  waveform: 'Saw', attack: 0.01, decay: 0.25, sustain: 0.55, release: 0.4, level: 0.42,
});
const loop = synth.add('loop', microLooper, {
  loopMs: 95, speed: 1, freeze: 'Off', crossfade: 0.25, mix: 0.45,
});
const freeze = synth.add('freeze', spectralFreeze, {
  freeze: 'Off', decay: 0.92, tiltDb: -2, mix: 0.55,
});
const tap = synth.add('tap', delayTap, {
  delayMs: 280, mode: 'Varispeed', smoothMs: 35, freeze: 'Off', mix: 0.35,
});

synth.connect(synth.inputs.midi, voice.inputs.midi);
synth.chain(voice, loop, freeze, tap, synth.outputs.audio);

const loopMs = synth.control('loopMs', loop.parameters.loopMs, { label: 'Loop ms', min: 12, max: 450, default: 95, unit: 'ms' });
const loopSpeed = synth.control('loopSpeed', loop.parameters.speed, { label: 'Loop Speed', min: -2, max: 2, default: 1 });
const loopHold = synth.control('loopHold', loop.parameters.freeze, { label: 'Loop Freeze' });
const loopMix = synth.control('loopMix', loop.parameters.mix, { label: 'Loop Mix', min: 0, max: 1, default: 0.45 });
const specHold = synth.control('specHold', freeze.parameters.freeze, { label: 'Spec Freeze' });
const specTilt = synth.control('specTilt', freeze.parameters.tiltDb, { label: 'Freeze Tilt', min: -12, max: 12, default: -2, unit: 'dB' });
const specMix = synth.control('specMix', freeze.parameters.mix, { label: 'Freeze Mix', min: 0, max: 1, default: 0.55 });
const tapMs = synth.control('tapMs', tap.parameters.delayMs, { label: 'Tap ms', min: 10, max: 900, default: 280, unit: 'ms' });

synth.present((ui) => {
  ui.group('Micro-Looper (178)', (g) => {
    g.row((r) => {
      r.knob(loopMs);
      r.knob(loopSpeed);
      r.toggle(loopHold);
      r.knob(loopMix);
    }, { id: 'fm-r1' });
  }, { id: 'fm-grp-1', palette: 'amber', span: 'full' });
  ui.group('Spectral Freeze (179) & Delay Tap (177)', (g) => {
    g.row((r) => {
      r.toggle(specHold);
      r.knob(specTilt);
      r.knob(specMix);
      r.knob(tapMs);
    }, { id: 'fm-r2' });
  }, { id: 'fm-grp-2', palette: 'cyan', span: 'full' });
  ui.keyboard({ id: 'keys', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default synth;
`;

const ATOMIC_DYNAMICS_SOURCE = `import {
  createDevice, audio, sawOscillator, lfo, modulatedGain,
  biquad, stereoDetector, gainComputer,
} from '@shamanicarts/manifold';

// Atomic Dynamics Rig built visibly from biquad (169) + stereoDetector (196) + gainComputer (170, D07).
const dev = createDevice({ id: 'atomic-dynamics', name: 'Atomic Dynamics Rig' });
const out = dev.output('audio', audio.stereo);

const src = dev.add('src', sawOscillator, { frequency: 110, level: 0.35 });
const envLfo = dev.add('envLfo', lfo, { waveform: 'Sine', rate: 1.8 });
const swell = dev.add('swell', modulatedGain, { base: 0.12, depth: 0.88 });
const scFilter = dev.add('scFilter', biquad, { mode: 'Highpass', freqHz: 140, q: 0.71, mix: 1 });
const det = dev.add('det', stereoDetector, { mode: 'Peak', attackMs: 8, releaseMs: 120, holdMs: 15 });
const gc = dev.add('gc', gainComputer, {
  mode: 'DownwardComp', thresholdDb: -18, ratio: 6, kneeDb: 6, makeupDb: 4, floorDb: -60,
});
const vca = dev.add('vca', modulatedGain, { base: 0, depth: 1 });

dev.connect(src.outputs.out, swell.inputs.audio);
dev.connect(envLfo.outputs.uni, swell.inputs.cv);
dev.chain(swell, scFilter, det);
dev.connect(det.outputs.linked, gc.inputs.level);
dev.connect(swell.outputs.out, vca.inputs.audio);
dev.connect(gc.outputs.gain, vca.inputs.cv);
dev.connect(vca.outputs.out, out);

const mode = dev.control('mode', gc.parameters.mode, { label: 'Mode' });
const thresh = dev.control('thresh', gc.parameters.thresholdDb, { label: 'Thresh', min: -48, max: 0, default: -18, unit: 'dB' });
const ratio = dev.control('ratio', gc.parameters.ratio, { label: 'Ratio', min: 1, max: 20, default: 6 });
const makeup = dev.control('makeup', gc.parameters.makeupDb, { label: 'Makeup', min: -6, max: 18, default: 4, unit: 'dB' });
const floorDb = dev.control('floorDb', gc.parameters.floorDb, { label: 'Upward Floor', min: -90, max: -12, default: -60, unit: 'dB' });
const scHz = dev.control('scHz', scFilter.parameters.freqHz, { label: 'SC HPF', min: 20, max: 1200, default: 140, unit: 'Hz' });

dev.present((ui) => {
  ui.group('Atomic GainComputer (170) + StereoDetector (196)', (g) => {
    g.dynamicsHistory({ id: 'dyn-hist', threshold: thresh, ratio, makeup });
    g.segmented(mode);
    g.row((r) => {
      r.knob(thresh);
      r.knob(ratio);
      r.knob(makeup);
      r.knob(floorDb);
    }, { id: 'ad-r1' });
    g.slider(scHz);
  }, { id: 'ad-grp', palette: 'green', span: 'full' });
});

export default dev;
`;

const HILBERT_SHIFTER_SOURCE = `import {
  createDevice, audio, sawOscillator, hilbertTransform, quadratureOsc,
  ringModulator, sum2,
} from '@shamanicarts/manifold';

// Single-Sideband Bode Frequency Shifter wired from atomic hilbertTransform (171) + quadratureOsc (172).
// I*cos(wt) + Q*sin(wt) shifts every harmonic by +df Hz (inharmonic metallic/bell tones).
const dev = createDevice({ id: 'hilbert-freq-shifter', name: 'Hilbert Freq Shifter' });
const out = dev.output('audio', audio.stereo);

const src = dev.add('src', sawOscillator, { frequency: 220, level: 0.28 });
const hilb = dev.add('hilb', hilbertTransform, { phaseDeg: 0 });
const quad = dev.add('quad', quadratureOsc, { freqHz: 37, phase: 0, level: 1 });
const mulI = dev.add('mulI', ringModulator, { wetMix: 1 });
const mulQ = dev.add('mulQ', ringModulator, { wetMix: 1 });
const combine = dev.add('combine', sum2);

dev.connect(src.outputs.out, hilb.inputs.audio);
dev.connect(hilb.outputs.inPhase, mulI.inputs.carrier);
dev.connect(quad.outputs.cos, mulI.inputs.modulator);
dev.connect(hilb.outputs.quadrature, mulQ.inputs.carrier);
dev.connect(quad.outputs.sin, mulQ.inputs.modulator);
dev.connect(mulI.outputs.out, combine.inputs.a);
dev.connect(mulQ.outputs.out, combine.inputs.b);
dev.connect(combine.outputs.out, out);

const shiftHz = dev.control('shiftHz', quad.parameters.freqHz, { label: 'Shift Hz', min: 0.5, max: 600, default: 37, unit: 'Hz' });
const phase = dev.control('phase', hilb.parameters.phaseDeg, { label: 'Phase Deg', min: -180, max: 180, default: 0, unit: 'deg' });
const srcHz = dev.control('srcHz', src.parameters.frequency, { label: 'Source Hz', min: 55, max: 660, default: 220, unit: 'Hz' });

dev.present((ui, live) => {
  ui.group('Atomic SSB Shifter (hilbert + quadratureOsc)', (g) => {
    g.row((r) => {
      r.knob(shiftHz);
      r.knob(phase);
      r.knob(srcHz);
    }, { id: 'hs-r1' });
    g.label(\`\${Math.round(live.value(srcHz))} Hz shifted by +\${live.value(shiftHz).toFixed(1)} Hz via I·cos + Q·sin\`, { id: 'formula' });
  }, { id: 'hs-grp', palette: 'blue', span: 'full' });
});

export default dev;
`;

const STEP_V2_COUNTER_SOURCE = `import {
  createDevice, audio, stepSequencerV2, eventCounter, schmittTrigger,
  voiceSynth, analogFilter, lfo, cvMath, stereoDelay,
} from '@shamanicarts/manifold';

// Step V2 (174: separate gate + trigger + ratchets) + EventCounter (175) + SchmittTrigger (173).
const dev = createDevice({ id: 'step-v2-counter', name: 'Step V2 + Counter' });
const out = dev.output('audio', audio.stereo);

const seq = dev.add('seq', stepSequencerV2, {
  play: 'Play', length: 8, direction: 'Forward', division: '1/16',
  tempo: 124, swing: 0.25, transpose: 0, preset: 'BerlinSeq',
});
const counter = dev.add('counter', eventCounter, { length: 8, step: 1 });
const lfoSrc = dev.add('lfoSrc', lfo, { waveform: 'Sine', rate: 0.4 });
const schmitt = dev.add('schmitt', schmittTrigger, { highThreshold: 0.65, lowThreshold: 0.35, refractoryMs: 25 });
const scaleCutoff = dev.add('scaleCutoff', cvMath, { operation: 'Multiply', constant: 520 });
const offsetCutoff = dev.add('offsetCutoff', cvMath, { operation: 'Add', constant: 480 });
const voice = dev.add('voice', voiceSynth, {
  waveform: 'Saw', attack: 0.005, decay: 0.16, sustain: 0.25, release: 0.2, level: 0.36,
});
const filt = dev.add('filt', analogFilter, { topology: 'Ladder24', cutoffHz: 1800, resonance: 0.45, driveDb: 4 });
const delay = dev.add('delay', stereoDelay, {
  leftTimeMs: 242, rightTimeMs: 363, feedback: 0.38, mix: 0.28, pingPong: 'On',
});

dev.connect(seq.outputs.midi, voice.inputs.midi);
dev.connect(seq.outputs.trigger, counter.inputs.clock);
dev.connect(lfoSrc.outputs.uni, schmitt.inputs.cv);
dev.connect(schmitt.outputs.rise, counter.inputs.reset);
dev.connect(counter.outputs.index, scaleCutoff.inputs.a);
dev.connect(scaleCutoff.outputs.out, offsetCutoff.inputs.a);
dev.connect(offsetCutoff.outputs.out, filt.inputs.cutoffHz);
dev.chain(voice, filt, delay, out);

const play = dev.control('play', seq.parameters.play, { label: 'Run' });
const tempo = dev.control('tempo', seq.parameters.tempo, { label: 'Tempo', min: 60, max: 190, default: 124, unit: 'BPM' });
const swing = dev.control('swing', seq.parameters.swing, { label: 'Swing', min: 0, max: 0.75, default: 0.25 });
const preset = dev.control('preset', seq.parameters.preset, { label: 'Pattern' });
const countLen = dev.control('countLen', counter.parameters.length, { label: 'Counter Len', min: 2, max: 16, default: 8 });
const res = dev.control('res', filt.parameters.resonance, { label: 'Filter Res', min: 0.05, max: 0.9, default: 0.45 });

dev.present((ui) => {
  ui.group('Step V2 (174) -> EventCounter (175) -> Filter', (g) => {
    g.row((r) => {
      r.toggle(play);
      r.dropdown(preset);
    }, { id: 'sv2-r1' });
    g.row((r) => {
      r.knob(tempo);
      r.knob(swing);
      r.knob(countLen);
      r.knob(res);
    }, { id: 'sv2-r2' });
    g.label('Step trigger clocks EventCounter (stepping cutoff); SchmittTrigger resets on LFO rise', { id: 'info' });
  }, { id: 'sv2-grp', palette: 'amber', span: 'full' });
});

export default dev;
`;

const MULTI_BUS_POLY_SOURCE = `import {
  createInstrument, oscillator, adsr, modulatedGain, analogFilter,
  stereoDelay, reverb, mixer,
} from '@shamanicarts/manifold';

// Multi-Bus poly({ outputs: ['dry', 'wet'] }) (PC-038):
// Every voice routes a clean warm sub to the 'dry' bus and a filtered saw to the 'wet' FX bus.
const synth = createInstrument({ id: 'multi-bus-poly', name: 'Multi-Bus Poly' });

const voices = synth.poly('voices', 4, (v) => {
  const saw = v.add('saw', oscillator, { waveform: 'Saw', level: 0.75 });
  const sub = v.add('sub', oscillator, { waveform: 'Sine', level: 0.65 });
  const filt = v.add('filt', analogFilter, {
    topology: 'Ladder24', cutoffHz: 2400, resonance: 0.32, driveDb: 4, mix: 1,
  });
  const env = v.add('env', adsr, { attack: 0.008, decay: 0.35, sustain: 0.65, release: 0.45 });
  const wetVca = v.add('wetVca', modulatedGain, { base: 0, depth: 1 });
  const dryVca = v.add('dryVca', modulatedGain, { base: 0, depth: 1 });

  v.connect(v.inputs.pitch, saw.inputs.frequency);
  v.connect(v.inputs.pitch, sub.inputs.frequency);
  v.connect(v.inputs.gate, env.inputs.gate);
  v.connect(saw.outputs.out, filt.inputs.audio);
  v.connect(filt.outputs.out, wetVca.inputs.audio);
  v.connect(env.outputs.level, wetVca.inputs.cv);
  v.connect(sub.outputs.out, dryVca.inputs.audio);
  v.connect(env.outputs.level, dryVca.inputs.cv);

  // Separate stereo outputs per poly voice:
  v.connect(dryVca.outputs.out, v.outputs.dry);
  v.connect(wetVca.outputs.out, v.outputs.wet);

  v.control('cutoff', filt.parameters.cutoffHz, { label: 'Cutoff', min: 140, max: 11000, default: 2400, unit: 'Hz' });
  v.control('resonance', filt.parameters.resonance, { label: 'Resonance', min: 0.05, max: 0.9, default: 0.32 });
  v.control('decay', env.parameters.decay, { label: 'Decay', min: 0.03, max: 2.0, default: 0.35, unit: 's' });
}, { outputs: ['dry', 'wet'] });

const delay = synth.add('delay', stereoDelay, {
  leftTimeMs: 240, rightTimeMs: 360, feedback: 0.42, cutoffHz: 4200, mix: 0.45, pingPong: 'On',
});
const space = synth.add('space', reverb, { roomSize: 0.72, damping: 0.38, wet: 0.38, dry: 0.85 });
const sum = synth.add('sum', mixer, {
  config: { inputs: 2 }, masterLevel: 1.0, input1Gain: 0.85, input2Gain: 0.95,
});

synth.connect(synth.inputs.midi, voices.inputs.midi);
synth.connect(voices.outputs.dry, sum.inputs['in-1']);
synth.chain(voices.outputs.wet, delay, space, sum.inputs['in-2']);
synth.connect(sum.outputs.out, synth.outputs.audio);

const dryLvl = synth.control('dryLvl', sum.parameters.input1Gain, { label: 'Dry Sub Bus', min: 0, max: 1.5, default: 0.85 });
const wetLvl = synth.control('wetLvl', sum.parameters.input2Gain, { label: 'Wet FX Bus', min: 0, max: 1.5, default: 0.95 });
const cutoff = synth.control('cutoff', voices.controls.cutoff);
const resonance = synth.control('resonance', voices.controls.resonance);
const decay = synth.control('decay', voices.controls.decay);
const verb = synth.control('verb', space.parameters.wet, { label: 'Hall Wet', min: 0, max: 0.85, default: 0.38 });

synth.present((ui) => {
  ui.group('Dual Stereo Poly Busses (PC-038)', (g) => {
    g.row((r) => {
      r.knob(dryLvl);
      r.knob(wetLvl);
      r.donut(verb);
    }, { id: 'mbp-bus-row' });
    g.row((r) => {
      r.knob(cutoff);
      r.knob(resonance);
      r.knob(decay);
    }, { id: 'mbp-voice-row' });
    g.label('Clean sub goes straight to Dry Bus; filtered saw feeds ping-pong delay + hall on Wet FX Bus', { id: 'info' });
  }, { id: 'mbp-grp', palette: 'cyan', span: 'full' });
  ui.chordPads({ id: 'chords', group: 'Play' });
  ui.keyboard({ id: 'keys', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default synth;
`;

const SPECTRAL_FEATURES_SOURCE = `import {
  createDevice, audio, sawOscillator, lfo, analogFilter, spectralFeatures,
  cvMath, oscillator, mixer,
} from '@shamanicarts/manifold';

// Real-Time Spectral Features Analyzer (spectralFeatures, code 194):
// tracks centroidHz, spreadHz, rolloffHz, flatness, flux & novelty on the audio thread.
const dev = createDevice({ id: 'spectral-features-demo', name: 'Spectral Features' });
const out = dev.output('audio', audio.stereo);

const src = dev.add('src', sawOscillator, { frequency: 110, level: 0.32 });
const sweep = dev.add('sweep', lfo, { waveform: 'Sine', rate: 0.35 });
const scaleSweep = dev.add('scaleSweep', cvMath, { operation: 'Multiply', constant: 4200 });
const offsetSweep = dev.add('offsetSweep', cvMath, { operation: 'Add', constant: 260 });
const filt = dev.add('filt', analogFilter, { topology: 'Ladder24', cutoffHz: 1200, resonance: 0.55 });
const feat = dev.add('feat', spectralFeatures, { minimumRms: 0.005, rolloff: 0.85, fluxThreshold: 0.1 });
const tracker = dev.add('tracker', oscillator, { waveform: 'Sine', frequency: 440, level: 0.24 });
const mix = dev.add('mix', mixer, { config: { inputs: 2 }, masterLevel: 0.9, input1Gain: 0.8, input2Gain: 0.6 });

dev.connect(sweep.outputs.uni, scaleSweep.inputs.a);
dev.connect(scaleSweep.outputs.out, offsetSweep.inputs.a);
dev.connect(offsetSweep.outputs.out, filt.inputs.cutoffHz);
dev.connect(src.outputs.out, filt.inputs.audio);
dev.connect(filt.outputs.out, feat.inputs.audio);
// Wire real-time spectral centroid straight into a sine tracker oscillator:
dev.connect(feat.outputs.centroidHz, tracker.inputs.frequency);
dev.connect(filt.outputs.out, mix.inputs['in-1']);
dev.connect(tracker.outputs.out, mix.inputs['in-2']);
dev.connect(mix.outputs.out, out);

const rate = dev.control('rate', sweep.parameters.rate, { label: 'Sweep Hz', min: 0.05, max: 3, default: 0.35, unit: 'Hz' });
const res = dev.control('res', filt.parameters.resonance, { label: 'Filter Res', min: 0.05, max: 0.9, default: 0.55 });
const srcGain = dev.control('srcGain', mix.parameters.input1Gain, { label: 'Source', min: 0, max: 1.2, default: 0.8 });
const trkGain = dev.control('trkGain', mix.parameters.input2Gain, { label: 'Centroid Sine', min: 0, max: 1.2, default: 0.6 });

dev.present((ui) => {
  ui.group('Real-Time Centroid Tracking (194)', (g) => {
    g.row((r) => {
      r.knob(rate);
      r.knob(res);
      r.knob(srcGain);
      r.knob(trkGain);
    }, { id: 'sf-r1' });
    g.label('spectralFeatures.outputs.centroidHz drives the sine pitch live as the filter sweeps', { id: 'info' });
  }, { id: 'sf-grp', palette: 'pink', span: 'full' });
});

export default dev;
`;

const VOCODER_ENGINE_SOURCE = `import {
  createDevice, audio, sawOscillator, oscillator, lfo, modulatedGain, createVocoderEngine, gain,
} from '@shamanicarts/manifold';

// Composed Vocoder Engine (createVocoderEngine) — imprints a rhythmic modulator onto a saw carrier.
const dev = createDevice({ id: 'vocoder-engine-demo', name: 'Vocoder Engine' });
const out = dev.output('audio', audio.stereo);

const carrier = dev.add('carrier', sawOscillator, { frequency: 110, level: 0.55 });
const modOsc = dev.add('modOsc', oscillator, { waveform: 'Square', frequency: 330, level: 0.65 });
const modLfo = dev.add('modLfo', lfo, { waveform: 'Sine', rate: 3.2 });
const modGate = dev.add('modGate', modulatedGain, { base: 0.08, depth: 0.92 });
const voc = dev.add('voc', createVocoderEngine('classic'));
const makeup = dev.add('makeup', gain, { level: 2.2 });

dev.connect(modOsc.outputs.out, modGate.inputs.audio);
dev.connect(modLfo.outputs.uni, modGate.inputs.cv);
dev.connect(carrier.outputs.out, voc.inputs.carrier);
dev.connect(modGate.outputs.out, voc.inputs.modulator);
dev.chain(voc, makeup, out);

const attack = dev.control('attack', voc.controls.attackMs, { label: 'Attack' });
const release = dev.control('release', voc.controls.releaseMs, { label: 'Release' });
const sensitivity = dev.control('sensitivity', voc.controls.sensitivity, { label: 'Sensitivity' });
const bandQ = dev.control('bandQ', voc.controls.bandQ, { label: 'Band Q' });
const sibHz = dev.control('sibHz', voc.controls.sibilanceHz, { label: 'Sibilance Hz' });
const sibLvl = dev.control('sibLvl', voc.controls.sibilanceLevel, { label: 'Sibilance' });
const mix = dev.control('mix', voc.controls.mix, { label: 'Mix' });
const modHz = dev.control('modHz', modOsc.parameters.frequency, { label: 'Mod Pitch', min: 80, max: 1400, default: 330, unit: 'Hz' });

dev.present((ui) => {
  ui.group('Composed Vocoder Engine', (g) => {
    g.row((r) => {
      r.knob(attack);
      r.knob(release);
      r.knob(sensitivity);
      r.knob(bandQ);
    }, { id: 'voc-r1' });
    g.row((r) => {
      r.knob(sibHz);
      r.knob(sibLvl);
      r.knob(mix);
      r.knob(modHz);
    }, { id: 'voc-r2' });
  }, { id: 'voc-grp', palette: 'violet', span: 'full' });
});

export default dev;
`;

const REGION_SELECTOR_SOURCE = `import {
  createInstrument, regionSelector, voiceSynth, hammerBank, reverb, mixer,
} from '@shamanicarts/manifold';

// Articulation & Key-Split Region Selector (regionSelector, code 176):
// Low keys (< C4) trigger Saw Bass, High keys (C4+) trigger Triangle Lead,
// and releasing ANY key triggers a pitched Hammer Bank release chime!
const inst = createInstrument({ id: 'region-selector-demo', name: 'Region Selector' });
const sel = inst.add('sel', regionSelector, {
  articulation: 0,
  trigger1: 'Attack', keyMin1: 0, keyMax1: 59, velMin1: 1, velMax1: 127, articulation1: -1,
  trigger2: 'Attack', keyMin2: 60, keyMax2: 127, velMin2: 1, velMax2: 127, articulation2: -1,
  trigger3: 'Release', keyMin3: 0, keyMax3: 127, velMin3: 1, velMax3: 127, articulation3: -1,
});
const lowLayer = inst.add('lowLayer', voiceSynth, {
  waveform: 'Saw', attack: 0.008, decay: 0.22, sustain: 0.55, release: 0.25, level: 0.36,
});
const highLayer = inst.add('highLayer', voiceSynth, {
  waveform: 'Triangle', attack: 0.005, decay: 0.2, sustain: 0.5, release: 0.35, level: 0.42,
});
const releaseChime = inst.add('releaseChime', hammerBank, {
  hardness: 0.72, ringSec: 1.4, damperSec: 0.35, coupling: 0.25, level: 0.5,
});
const mix = inst.add('mix', mixer, {
  config: { inputs: 3 }, masterLevel: 0.9, input1Gain: 0.9, input2Gain: 0.9, input3Gain: 0.85,
});
const room = inst.add('room', reverb, { roomSize: 0.5, damping: 0.45, wet: 0.2, dry: 0.92 });

inst.connect(inst.inputs.midi, sel.inputs.midi);
inst.connect(sel.outputs.region1, lowLayer.inputs.midi);
inst.connect(sel.outputs.region2, highLayer.inputs.midi);
inst.connect(sel.outputs.region3, releaseChime.inputs.midi);
inst.connect(lowLayer.outputs.out, mix.inputs['in-1']);
inst.connect(highLayer.outputs.out, mix.inputs['in-2']);
inst.connect(releaseChime.outputs.out, mix.inputs['in-3']);
inst.chain(mix, room, inst.outputs.audio);

const lowLvl = inst.control('lowLvl', mix.parameters.input1Gain, { label: 'Low Split (<C4)', min: 0, max: 1.4, default: 0.9 });
const highLvl = inst.control('highLvl', mix.parameters.input2Gain, { label: 'High Split (C4+)', min: 0, max: 1.4, default: 0.9 });
const relLvl = inst.control('relLvl', mix.parameters.input3Gain, { label: 'Key-Release Chime', min: 0, max: 1.4, default: 0.85 });
const wet = inst.control('wet', room.parameters.wet, { label: 'Room', min: 0, max: 0.75, default: 0.2 });

inst.present((ui) => {
  ui.group('Region Selector (176) — Key Split + Release Trigger', (g) => {
    g.row((r) => {
      r.knob(lowLvl);
      r.knob(highLvl);
      r.knob(relLvl);
      r.donut(wet);
    }, { id: 'rs-r1' });
    g.label('Below C4 plays Saw Bass · C4+ plays Triangle Lead · Lifting any key fires the Hammer Bank release layer', { id: 'info' });
  }, { id: 'rs-grp', palette: 'blue', span: 'full' });
  ui.chordPads({ id: 'chords', group: 'Play' });
  ui.keyboard({ id: 'keys', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default inst;
`;

export const WORKBENCH_PRESETS = [
  {
    id: 'ui-kit-showcase',
    category: 'UI Kit & Starters',
    file: 'ui-kit-showcase.mjs',
    label: 'UI Kit Showcase',
    summary: 'Knobs, faders, donuts, segmented, XY pad, ADSR, wavetable, EQ & chord pads',
    source: UI_KIT_SHOWCASE_SOURCE,
    midi: true,
  },
  {
    id: 'dub-echo-arp',
    category: 'UI Kit & Starters',
    file: 'dub-echo-arp.mjs',
    label: 'Dub Echo Arp',
    summary: 'Latching Rust arpeggiator + stereo ping-pong delay + reverb',
    source: DUB_ARP_SOURCE,
    midi: true,
  },
  {
    id: 'reactive-tone',
    category: 'UI Kit & Starters',
    file: 'reactive-tone.js',
    label: 'Reactive Tone',
    summary: 'Minimal live-reactive present() example',
    source: reactiveToneSource,
  },
  {
    id: 'hammer-bank-piano',
    category: 'New Instruments',
    file: 'hammer-bank-piano.mjs',
    label: 'Hammer Bank Piano (191)',
    summary: 'Coupled piano strings, dampers, sustain pedal & una corda',
    source: HAMMER_BANK_PIANO_SOURCE,
    midi: true,
  },
  {
    id: 'vented-reed-pipe',
    category: 'New Instruments',
    file: 'vented-reed-pipe.mjs',
    label: 'Vented Reed Pipe (193)',
    summary: 'Physical-model breath/reed pipe with tone-hole vent',
    source: VENTED_REED_SOURCE,
    midi: true,
  },
  {
    id: 'through-zero-fm',
    category: 'New Instruments',
    file: 'through-zero-fm.mjs',
    label: 'Through-Zero FM (190)',
    summary: 'Stereo linear through-zero FM, PM, sync & AM oscillator',
    source: THROUGH_ZERO_FM_SOURCE,
  },
  {
    id: 'tonewheel-organ',
    category: 'New Instruments',
    file: 'tonewheel-organ.mjs',
    label: 'Tonewheel Organ',
    summary: 'Free-running shared tonewheel engine (2-oct, 6 drawbars) + rotary',
    source: TONEWHEEL_ORGAN_SOURCE,
    midi: true,
  },
  {
    id: 'wavetable-spectral',
    category: 'New Instruments',
    file: 'wavetable-spectral.mjs',
    label: 'Wavetable Spectral 16u',
    summary: '16 unison, stack shapes, Squeeze warp & 11 real-time spectral modes',
    source: WAVETABLE_SPECTRAL_SOURCE,
    midi: true,
  },
  {
    id: 'scanned-bank-synth',
    category: 'New Instruments',
    file: 'scanned-bank-synth.mjs',
    label: 'Scanned Partial Bank (192)',
    summary: 'Fixed-cadence scanned additive partial tracks',
    source: SCANNED_BANK_SOURCE,
  },
  {
    id: 'analog-filter-lab',
    category: 'New FX & Spectral',
    file: 'analog-filter-lab.mjs',
    label: 'Analog Filter 8-Topo',
    summary: 'Ladder/Diode/SallenKey/SEM + Comb+, Comb-, Formant & RingMod',
    source: ANALOG_FILTER_LAB_SOURCE,
  },
  {
    id: 'eq8-mastering',
    category: 'New FX & Spectral',
    file: 'eq8-mastering.mjs',
    label: 'EQ8 Tilt & M/S',
    summary: 'Tilt shelf, Stereo/L/R/Mid/Side placement & 12/24/48 slopes',
    source: EQ8_MASTERING_SOURCE,
  },
  {
    id: 'dynamic-eq-demo',
    category: 'New FX & Spectral',
    file: 'dynamic-eq-engine.mjs',
    label: 'Dynamic EQ Engine',
    summary: 'Declarative composed dynamic resonance tamer',
    source: DYNAMIC_EQ_SOURCE,
  },
  {
    id: 'spectral-mask-fx',
    category: 'New FX & Spectral',
    file: 'spectral-mask-fx.mjs',
    label: 'Spectral Mask (195)',
    summary: 'Dual-input stereo STFT ratio masking with live key audition',
    source: SPECTRAL_MASK_SOURCE,
  },
  {
    id: 'freeze-micro-rig',
    category: 'New FX & Spectral',
    file: 'freeze-micro-rig.mjs',
    label: 'Freeze & Micro-Looper',
    summary: 'Atomic delayTap (177) + microLooper (178) + spectralFreeze (179)',
    source: SPECTRAL_FREEZE_LOOPER_SOURCE,
    midi: true,
  },
  {
    id: 'vocoder-engine-demo',
    category: 'New FX & Spectral',
    file: 'vocoder-engine.mjs',
    label: 'Vocoder Engine',
    summary: 'Declarative composed carrier/modulator vocoder',
    source: VOCODER_ENGINE_SOURCE,
  },
  {
    id: 'atomic-dynamics',
    category: 'Atomic DSP',
    file: 'atomic-dynamics.mjs',
    label: 'Atomic Dynamics (169/170/196)',
    summary: 'biquad + stereoDetector + gainComputer (floorDb/gainDb)',
    source: ATOMIC_DYNAMICS_SOURCE,
  },
  {
    id: 'hilbert-freq-shifter',
    category: 'Atomic DSP',
    file: 'hilbert-shifter.mjs',
    label: 'Hilbert Shifter (171/172)',
    summary: 'SSB frequency shifter from hilbertTransform + quadratureOsc',
    source: HILBERT_SHIFTER_SOURCE,
  },
  {
    id: 'spectral-features-demo',
    category: 'Atomic DSP',
    file: 'spectral-features.mjs',
    label: 'Spectral Features (194)',
    summary: 'Real-time centroid/spread/rolloff/flux driving live pitch',
    source: SPECTRAL_FEATURES_SOURCE,
  },
  {
    id: 'step-v2-counter',
    category: 'Sequencing & Routing',
    file: 'step-v2-counter.mjs',
    label: 'Step V2 + Counter (173–175)',
    summary: 'stepSequencerV2 + eventCounter + schmittTrigger',
    source: STEP_V2_COUNTER_SOURCE,
  },
  {
    id: 'multi-bus-poly',
    category: 'Sequencing & Routing',
    file: 'multi-bus-poly.mjs',
    label: 'Multi-Bus Poly (PC-038)',
    summary: 'poly({ outputs: ["dry", "wet"] }) clean sub + FX stereo busses',
    source: MULTI_BUS_POLY_SOURCE,
    midi: true,
  },
  {
    id: 'region-selector-demo',
    category: 'Sequencing & Routing',
    file: 'region-selector.mjs',
    label: 'Region Selector (176)',
    summary: 'Key-split attack layers + pitched Hammer Bank release layer',
    source: REGION_SELECTOR_SOURCE,
    midi: true,
  },
];
