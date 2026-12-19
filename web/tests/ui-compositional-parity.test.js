import test from 'node:test';
import assert from 'node:assert/strict';
import { createInstrument, oscillator, svf, gain, eq8, foaEncoder, foaBinaural } from '@shamanicarts/manifold';
import { lowerDevice } from '@shamanicarts/manifold/graph';
import { buildDiatonicChordPads } from '../../packages/manifold/ui-compose.js';
import {
  contrastInk,
  createTheme,
  isLightColor,
  listThemes,
  registerTheme,
  THEME_PRESETS,
} from '@shamanicarts/manifold-ui-web/theme';
import { THEME_SPEC, UI_METRICS } from '../../packages/manifold-ui-web/ui-spec.generated.js';

function walkTree(list, fn) {
  for (const item of list ?? []) {
    fn(item);
    if (Array.isArray(item.children)) walkTree(item.children, fn);
    if (Array.isArray(item.tabs)) {
      for (const tab of item.tabs) walkTree(tab.children, fn);
    }
  }
}

test('composed House widgets lower purely to portable leaf primitives', () => {
  const dev = createInstrument({ id: 'compose-test', name: 'Compose Test' });
  const osc = dev.add('osc', oscillator);
  const flt = dev.add('flt', svf);
  const eq = dev.add('eq', eq8);
  const enc = dev.add('enc', foaEncoder);
  const bin = dev.add('bin', foaBinaural);
  const out = dev.add('out', gain);
  dev.chain(osc, flt, eq, enc, bin, out, dev.outputs.audio);

  const cutoff = dev.control('cutoff', flt.parameters.cutoff, {
    label: 'Cutoff',
    min: 60,
    max: 16000,
    default: 1200,
    unit: 'Hz',
    scale: 'log',
  });
  const res = dev.control('res', flt.parameters.resonance, {
    label: 'Res',
    min: 0.1,
    max: 0.95,
    default: 0.4,
  });
  const level = dev.control('level', out.parameters.level, {
    label: 'Level',
    min: 0,
    max: 1.5,
    default: 0.8,
  });
  const az = dev.control('az', enc.parameters.azimuth, {
    label: 'Azimuth',
    min: -180,
    max: 180,
    default: 30,
    unit: 'deg',
  });
  const dist = dev.control('dist', enc.parameters.distance, {
    label: 'Distance',
    min: 0.5,
    max: 10,
    default: 2.5,
    unit: 'm',
  });
  const b1f = dev.control('b1f', eq.parameters.band1Frequency, { min: 20, max: 20000, default: 120, scale: 'log', unit: 'Hz' });
  const b1g = dev.control('b1g', eq.parameters.band1GainDb, { min: -18, max: 18, default: 3, unit: 'dB' });

  dev.theme({
    base: 'manifold-slate',
    canvas: '#10131a',
    accent: '#ff7a2e',
    cardRadius: 5,
    palette: { cyan: '#00d4ff' },
  });

  dev.present((ui) => {
    ui.group('Monitors', (g) => {
      g.row((r) => {
        r.scope({ label: 'SCOPE', palette: 'cyan' });
        r.vectorscope({ label: 'STEREO', palette: 'green' });
      });
    }, { span: 'full', style: { border: '#2e3b52', radius: 6 } });

    ui.group('EQ & Space', (g) => {
      g.eq({
        label: 'MASTER EQ',
        bands: [{ label: '1', freq: b1f, gain: b1g, palette: 'amber' }],
      });
      g.spatialPanner({ label: 'FOA RADAR', azimuth: az, distance: dist, palette: 'cyan' });
    });

    ui.channelStrip({ name: 'BUS A', gain: level, pan: res, sends: [cutoff], palette: 'amber' });
    ui.macroBar([{ control: cutoff, label: 'TONE' }, { control: res, label: 'PEAK' }]);
    ui.performanceDeck({ root: 'C', scale: 'natural-minor', chordSet: 'dub-9ths', octave: 3 });
  });

  const lowered = lowerDevice(dev);
  assert.equal(lowered.theme.base, 'manifold-slate');
  assert.equal(lowered.theme.accent, '#ff7a2e');
  assert.equal(lowered.theme.cardRadius, 5);

  const types = new Set();
  const midiPads = [];
  walkTree(lowered.view, (c) => {
    types.add(c.type);
    if (c.type === 'button' && Array.isArray(c.notes) && c.notes.length) midiPads.push(c);
  });

  // Composed chordPads must emit pure MIDI button primitives — never a platform monolith
  assert.ok(!types.has('chord-pads'), 'ui.chordPads must compose into portable button primitives');
  assert.ok(types.has('group'));
  assert.ok(types.has('row'));
  assert.ok(types.has('grid'));
  assert.ok(types.has('tabs'));
  assert.ok(types.has('eq'));
  assert.ok(types.has('spatial-panner'));
  assert.ok(types.has('vectorscope'));
  assert.equal(midiPads.length, 7, 'C natural minor dub-9ths emits 7 chord pad buttons');
  assert.deepEqual(
    midiPads.map((p) => p.label),
    ['Cm9', 'Dm7b5', 'Ebmaj9', 'Fm9', 'Gm7', 'Abmaj9', 'Bb9'],
  );
  assert.deepEqual(
    midiPads.map((p) => p.badge),
    ['Q', 'W', 'E', 'R', 'T', 'Y', 'U'],
  );
});

test('generated UI spec and custom theme overrides match canonical tokens', () => {
  assert.deepEqual(Object.keys(THEME_PRESETS), Object.keys(THEME_SPEC));
  assert.equal(UI_METRICS.twoColumnBreakpoint, 560);
  const custom = createTheme({
    base: 'daylight-lab',
    accent: '#ff5500',
    cardRadius: 8,
    palette: { cyan: '#0099aa' },
  });
  assert.equal(custom.mode, 'light');
  assert.equal(custom.accent, '#ff5500');
  assert.equal(custom.radii.card, 8);
  assert.equal(custom.palette.cyan.colour, '#0099aa');

  const pads = buildDiatonicChordPads({ root: 'F#', scale: 'dorian', chordSet: 'extended-11ths' });
  assert.equal(pads.length, 7);
  assert.equal(pads[0].degree, 'i');

  // Contrast-safe well & hybrid light-shell + dark-well theme parity (e.g. mpc-cream, arrakis-sand)
  for (const id of Object.keys(THEME_PRESETS)) {
    const t = THEME_PRESETS[id];
    assert.ok(t.ink.wellText && t.ink.wellMuted, `${id} has wellText and wellMuted`);
    assert.ok(t.bands?.low && t.bands?.mid && t.bands?.high, `${id} has 3-band tokens`);
    assert.ok(t.meter?.low && t.meter?.mid && t.meter?.hot, `${id} has meter tokens`);
    assert.notEqual(
      isLightColor(t.ink.wellText),
      isLightColor(t.surfaces.well),
      `${id} wellText contrasts with well`,
    );
  }
  const mpc = THEME_PRESETS['mpc-cream'];
  assert.equal(mpc.mode, 'light');
  assert.equal(isLightColor(mpc.surfaces.well), false, 'mpc-cream keeps a dark LCD well');
  assert.equal(isLightColor(mpc.ink.wellText), true, 'mpc-cream wellText is bright backlit ink');
  assert.equal(
    isLightColor(contrastInk(mpc.palette.cyan.bg, mpc)),
    false,
    'mpc-cream light tinted tracks get crisp dark ink',
  );
  const arrakis = THEME_PRESETS['arrakis-sand'];
  assert.equal(arrakis.mode, 'light');
  assert.equal(isLightColor(arrakis.ink.wellText), true, 'arrakis-sand dark well uses cream ink');

  registerTheme('test-custom-brand', 'studio-charcoal', { name: 'Test Brand', accent: '#00c4ff' });
  assert.equal(createTheme('test-custom-brand').accent, '#00c4ff');
  assert.ok(listThemes().some((item) => item.id === 'test-custom-brand'));
});
