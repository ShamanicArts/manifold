import assert from 'node:assert/strict';
import test from 'node:test';
import {
  adsr,
  chorus,
  createInstrument,
  extendedOscillator,
  fdnTank,
  gain,
  modulatedSvf,
  stereoDelay,
} from '../../packages/manifold/index.js';
import { lowerDevice } from '../../packages/manifold/device.js';
import { inspectDeviceUi, inspectHtmlUi } from '../../packages/manifold/ui-perception.js';
import { proposeFaceplates } from '../../packages/manifold/ui-propose.js';

function makeAsymmetricSynth() {
  const dev = createInstrument({ id: 'asym-synth', name: 'Asym Synth' });
  const osc = dev.add('osc', extendedOscillator, { waveform: 'saw', frequency: 110, level: 0.5 });
  const filt = dev.add('filt', modulatedSvf, { cutoff: 800, resonance: 0.4, drive: 1.2 });
  const env = dev.add('env', adsr, { attack: 0.01, decay: 0.4, sustain: 0.6, release: 0.5 });
  const ch = dev.add('ch', chorus, { rateHz: 0.4, depth: 0.3, mix: 0.25 });
  const dly = dev.add('dly', stereoDelay, {
    feedback: 0.5,
    mix: 0.35,
    cutoffHz: 2200,
    crossfeed: 0.2,
  });
  const rev = dev.add('rev', fdnTank, { decaySec: 4.0, mix: 0.25 });
  const out = dev.add('out', gain, { level: 0.85 });
  dev.chain(osc, filt, ch, dly, rev, out, dev.outputs.audio);

  // Asymmetric 3 groups: 8 in Chord, 7 in Delay, 3 in Space (classic void trap)
  dev.control('cutoff', filt.parameters.cutoff, { group: 'Chord', label: 'Cutoff' });
  dev.control('res', filt.parameters.resonance, { group: 'Chord', label: 'Resonance' });
  dev.control('drive', filt.parameters.drive, { group: 'Chord', label: 'Drive' });
  dev.control('detune', osc.parameters.detuneCents, { group: 'Chord', label: 'Detune' });
  dev.control('attack', env.parameters.attack, { group: 'Chord', label: 'Attack' });
  dev.control('decay', env.parameters.decay, { group: 'Chord', label: 'Decay' });
  dev.control('sustain', env.parameters.sustain, { group: 'Chord', label: 'Sustain' });
  dev.control('release', env.parameters.release, { group: 'Chord', label: 'Release' });

  dev.control('rate', ch.parameters.rateHz, { group: 'Delay', label: 'Chorus Rate' });
  dev.control('depth', ch.parameters.depth, { group: 'Delay', label: 'Chorus Depth' });
  dev.control('chMix', ch.parameters.mix, { group: 'Delay', label: 'Chorus Mix' });
  dev.control('fb', dly.parameters.feedback, { group: 'Delay', label: 'Feedback' });
  dev.control('dlyMix', dly.parameters.mix, { group: 'Delay', label: 'Delay Mix' });
  dev.control('dlyTone', dly.parameters.cutoffHz, { group: 'Delay', label: 'Delay Tone' });
  dev.control('cross', dly.parameters.crossfeed, { group: 'Delay', label: 'Crossfeed' });

  dev.control('revDecay', rev.parameters.decaySec, { group: 'Space', label: 'Reverb Decay' });
  dev.control('revMix', rev.parameters.mix, { group: 'Space', label: 'Reverb Mix' });
  dev.control('output', out.parameters.level, { group: 'Space', label: 'Output' });

  return dev;
}

test('inspectDeviceUi detects dead voids, column imbalance, and prose while emitting compact SVG', () => {
  const dev = makeAsymmetricSynth();
  const lowered = lowerDevice(dev);
  const report = inspectDeviceUi(lowered, { width: 1280, height: 800 });

  assert.equal(report.source, 'device-present');
  assert.equal(report.hasPresentFace, false);
  assert.ok(report.svg.startsWith('<svg ') && report.svg.endsWith('</svg>'));
  assert.ok(report.svg.includes('data-kind="void"'), 'should shade stretched dead void in SVG');
  const codes = new Set(report.hints.map((h) => h.code));
  assert.ok(codes.has('missing-present-face'));
  assert.ok(codes.has('dead-void'));
  assert.ok(codes.has('column-imbalance'));
});

test('proposeFaceplates generates balanced 0%-void device.present candidates for asymmetric synths', () => {
  const dev = makeAsymmetricSynth();
  const lowered = lowerDevice(dev);
  const proposed = proposeFaceplates(lowered, { width: 1280, height: 800 });

  assert.equal(proposed.controlCount, 18);
  assert.equal(proposed.groupCount, 3);
  assert.ok(proposed.candidates.length >= 3);

  const best = proposed.candidates[0];
  assert.ok(best.score >= 95, `expected top proposal score >= 95, got ${best.score}`);
  assert.equal(best.metrics.areaPct.deadVoid, 0);
  assert.ok(best.metrics.columnImbalanceRatio <= 1.2);
  assert.ok(best.presentCode.includes('device.present('));
  assert.ok(best.svg.startsWith('<svg ') && best.svg.endsWith('</svg>'));
});

test('inspectHtmlUi catches tutorial prose, bullet spec lists, website footers, raw inputs, and spacer voids', () => {
  const sloppyHtml = `<!doctype html><html><head><title>Sloppy Synth</title>
  <style>.device-grid .mf-card > .card-note { margin-top: auto; }</style></head><body>
  <header>Sloppy</header>
  <section class="mf-card"><div class="viz-grid"></div></section>
  <section class="mf-card"><h2>Voice</h2>
    <input type="range" min="0" max="1">
    <p class="card-note">Every voice runs a five-way supersaw through its own resonant low-pass filter envelope and saturator.</p>
    <ul><li>Oscillator bank</li><li>Filter stage</li><li>Delay tank</li></ul>
  </section>
  <footer>Manifold UI · sliders, dropdowns, scope, keyboard</footer>
  </body></html>`;

  const sloppy = inspectHtmlUi(sloppyHtml);
  const codes = new Set(sloppy.hints.map((h) => h.code));
  assert.ok(codes.has('faceplate-prose'));
  assert.ok(codes.has('bullet-spec-list'));
  assert.ok(codes.has('footer-chrome'));
  assert.ok(codes.has('raw-html-control'));
  assert.ok(codes.has('spacer-void-css'));
  assert.ok(sloppy.score < 50, `expected low score on sloppy HTML, got ${sloppy.score}`);

  const cleanHtml = `<!doctype html><html lang="en"><head><title>Clean Synth</title></head><body>
  <header>Clean</header>
  <section class="mf-card"><h2>Voice</h2><div id="cutoff"></div></section>
  <script>mountCompactSlider(cutoff, {});</script>
  </body></html>`;
  const clean = inspectHtmlUi(cleanHtml);
  assert.equal(clean.hints.length, 0);
  assert.equal(clean.score, 100);
});

test('inspectHtmlUi accessibility pass flags unlabeled buttons, unfocusable ARIA roles, unlabeled canvases, and missing lang', () => {
  const inaccessible = `<!doctype html><html><head><title>A11y Audit</title></head><body>
    <button><svg viewBox="0 0 24 24"></svg></button>
    <div role="button">Trigger</div>
    <canvas id="scope"></canvas>
  </body></html>`;
  const report = inspectHtmlUi(inaccessible);
  const codes = new Set(report.hints.map((h) => h.code));
  assert.ok(codes.has('a11y-unlabeled-button'));
  assert.ok(codes.has('a11y-unfocusable-interactive'));
  assert.ok(codes.has('a11y-unlabeled-canvas'));
  assert.ok(codes.has('a11y-missing-lang'));
  assert.ok(report.metrics.a11yIssueCount >= 4);

  const accessible = `<!doctype html><html lang="en"><head><title>A11y Clean</title></head><body class="mf-app">
    <button aria-label="Play"><svg viewBox="0 0 24 24"></svg></button>
    <div role="button" tabindex="0">Trigger</div>
    <canvas id="scope" aria-label="Waveform scope"></canvas>
  </body></html>`;
  const ok = inspectHtmlUi(accessible);
  assert.equal(ok.metrics.a11yIssueCount, 0);
  assert.equal(ok.score, 100);
});
