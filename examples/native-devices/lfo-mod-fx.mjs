// Programmable modulation device fixture (`#68`) demonstrating rate, bipolar &
// unipolar polarity, range clamping, cycle refusal, and modulator-removal parity.

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

import {
  createEffect,
  cvMix,
  lfo,
  modulatedGain,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

export function createLfoModFx() {
  const fx = createEffect({
    id: 'lfo-mod-fx',
    name: 'Programmable LFO Modulator',
  });

  const modLfo = fx.add('lfo', lfo, {
    waveform: 0, // Sine
    rate: 4.0,
    sync: 0,
    division: 4,
    tempo: 120,
    reset: 0,
  });

  // Mixes bipolar (`out`) and unipolar (`uni`) LFO tap so hosts/tests can switch
  // cleanly between bipolar and unipolar modulation polarity.
  const polarityMix = fx.add('polarityMix', cvMix, {
    input1: 1.0,
    input2: 0.0,
    input3: 0.0,
    input4: 0.0,
    offset: 0.0,
  });

  const amp = fx.add('amp', modulatedGain, {
    base: 0.5,
    depth: 0.35,
  });

  fx.connect(modLfo.outputs.out, polarityMix.inputs['in-1']);
  fx.connect(modLfo.outputs.uni, polarityMix.inputs['in-2']);
  fx.connect(polarityMix.outputs.out, amp.inputs.cv);
  fx.chain(fx.inputs.audio, amp, fx.outputs.audio);

  fx.expose('Modulation', {
    rate: [modLfo.parameters.rate, { label: 'LFO Rate', min: 0.05, max: 20.0, unit: 'Hz' }],
    bipolarMix: [polarityMix.parameters.input1, { label: 'Bipolar Amount', min: 0.0, max: 1.0 }],
    unipolarMix: [polarityMix.parameters.input2, { label: 'Unipolar Amount', min: 0.0, max: 1.0 }],
    baseGain: [amp.parameters.base, { label: 'Base Gain', min: 0.0, max: 1.5 }],
    modDepth: [amp.parameters.depth, { label: 'Mod Depth', min: -1.0, max: 1.0 }],
  });

  fx.preset('Bipolar 4Hz', {
    rate: 4.0,
    bipolarMix: 1.0,
    unipolarMix: 0.0,
    baseGain: 0.5,
    modDepth: 0.35,
  });
  fx.preset('Unipolar 8Hz', {
    rate: 8.0,
    bipolarMix: 0.0,
    unipolarMix: 1.0,
    baseGain: 0.5,
    modDepth: 0.35,
  });

  return fx;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await createDevicePackage(createLfoModFx(), {
    packageId: 'arts.shamanic.manifold.lfo-mod-fx',
    packageVersion: '1.0.0',
  });
  const text = `${JSON.stringify(pkg, null, 2)}\n`;
  const out = resolve('crates/manifold-project-js/tests/fixtures/lfo-mod-fx.manifold.json');
  writeFileSync(out, text, 'utf8');
  console.log(
    'lfo-mod-fx.manifold.json sha256=',
    createHash('sha256').update(text).digest('hex'),
  );

  // Versioned cycle-refusal fixture: injects an illegal control feedback cycle
  // (`polarityMix.out -> lfo.rate`, closing `lfo -> polarityMix -> lfo`).
  const cyclic = structuredClone(pkg);
  cyclic.packageId = 'arts.shamanic.manifold.lfo-mod-cycle-refusal';
  const lfoNode = cyclic.state.signal.nodes.find((n) => n.type === 'lfo');
  const mixNode = cyclic.state.signal.nodes.find((n) => n.type === 'cv-mix');
  cyclic.state.signal.connections.push({
    from: mixNode.id,
    outputPort: 0,
    to: lfoNode.id,
    inputPort: 1,
  });
  const cycText = `${JSON.stringify(cyclic, null, 2)}\n`;
  const cycOut = resolve(
    'crates/manifold-project-js/tests/fixtures/lfo-mod-cycle-refusal.manifold.json',
  );
  writeFileSync(cycOut, cycText, 'utf8');
  console.log(
    'lfo-mod-cycle-refusal.manifold.json sha256=',
    createHash('sha256').update(cycText).digest('hex'),
  );
}

export default createLfoModFx();
