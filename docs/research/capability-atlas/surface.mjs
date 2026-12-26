// One default-configuration fixture per author-visible type, then each stock engine preset.
import * as api from '../../../packages/manifold/index.js';
import { PORT_CATALOG } from '../../../packages/manifold/catalog.generated.js';
import { lowerDevice } from '../../../packages/manifold/device.js';
import { renderDevice } from '../../../packages/manifold/headless.js';
const rate = 48000,
  n = 8192;
const input = Array.from({ length: 2 }, (_, ch) =>
  Float32Array.from({ length: n }, (_, i) =>
    i === 17 ? 0.1 : 0.01 * Math.sin((2 * Math.PI * (440 + ch * 270) * i) / rate),
  ),
);
const rows = [];
async function exercise(name, make) {
  const row = { name };
  rows.push(row);
  try {
    const fx = make(row);
    const d = lowerDevice(fx);
    row.lowered = true;

    const { outputs } = await renderDevice(fx, { input, sampleRate: rate, seconds: n / rate });
    if (!outputs.length || outputs.some((x) => x.length !== n || !x.every(Number.isFinite)))
      throw Error('Output length or finite check failed');
    row.rendered = true;
    row.peak = Math.max(...outputs.map((x) => x.reduce((a, b) => Math.max(a, Math.abs(b)), 0)));
  } catch (e) {
    row.error = e.message;
  }
}
for (const spec of api.listPrimitives()) {
  await exercise(spec.type, (row) => {
    const fx = api.createEffect({ id: 'test', name: 'Test' });
    if (spec.type === 'midi-output') {
      row.path = 'boundary';
      fx.input('midi', api.midi.events);
      fx.output('notes', api.midi.events);
      fx.connect(fx.inputs.midi, fx.outputs.notes);
      fx.connect(fx.inputs.audio, fx.outputs.audio);
      return fx;
    }
    const node = fx.add('dut', api[spec.exportName]);
    const entry = PORT_CATALOG[spec.type];
    row.parameters = Object.keys(node.parameters ?? {}).length;
    const src = entry.inputs.find((x) => x.signal === 'audio');
    const dst = entry.outputs.find((x) => x.signal === 'audio');
    if (src) fx.connect(fx.inputs.audio, node.inputs[src.name]);
    if (dst) {
      row.path = 'audio';
      fx.connect(node.outputs[dst.name], fx.outputs.audio);
    } else {
      const cv = entry.outputs.find((x) => x.signal === 'control');
      if (cv) {
        row.path = 'control';
        const g = fx.add('probe', api.gain);
        fx.connect(node.outputs[cv.name], g.inputs.level);
        fx.chain(fx.inputs.audio, g, fx.outputs.audio);
      } else {
        row.path = 'independent';
        fx.connect(fx.inputs.audio, fx.outputs.audio);
      }
    }
    return fx;
  });
}
for (const [label, presets, create] of [
  ['reverb', api.REVERB_PRESETS, api.createReverbEngine],
  ['delay', api.DELAY_PRESETS, api.createDelayEngine],
  ['fm', api.FM_SYNTH_PRESETS, api.createFmSynth],
  ['modal', api.MODAL_SYNTH_PRESETS, api.createModalSynth],
  ['wavetable', api.WAVETABLE_SYNTH_PRESETS, api.createWavetableSynth],
]) {
  for (const preset of Object.keys(presets))
    await exercise(label + '/' + preset, (row) => {
      row.path = 'preset';
      return create({ preset });
    });
}
console.log(JSON.stringify(rows, null, 2));
