// Run with node packages/manifold/tests/start.browser.mjs after building prepared Wasm.
// Chromium renders into a silent sink. No source is connected to a physical device.
import assert from 'node:assert/strict';
import { encodeWav, renderDevice } from '../headless.js';
import { parameterValue } from '../graph-workspace.js';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { createReadStream } from 'node:fs';

const { chromium } = createRequire(new URL('../../../web/package.json', import.meta.url))(
  'playwright-core',
);
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH ?? '/usr/bin/chromium',
  chromiumSandbox: true,
  args: ['--mute-audio', '--disable-audio-output'],
});
const server = createServer(({ url }, res) => {
  res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
  if (url === '/note.wav') {
    const wave = Float32Array.from({ length: 4800 }, (_, i) => 0.5 * Math.sin(i * 0.1));
    return res.end(encodeWav([wave]));
  }
  if (url === '/pair.wav')
    return res.end(
      encodeWav(
        [
          [0.25, 0.5],
          [-0.25, -0.5],
        ],
        44100,
      ),
    );
  if (url === '/') return res.end('<button>Start</button>');
  if (
    !/^\/(?:[\w.-]+\.js|runtime\/(?:manifold(?:-prepared)?|packs\/manifold-sampler)\.wasm)$/.test(
      url,
    )
  )
    return res.writeHead(404).end();
  res.setHeader('Content-Type', url.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
  createReadStream(new URL('..' + url, import.meta.url))
    .on('error', () => res.writeHead(404).end())
    .pipe(res);
});
try {
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.evaluate(async () => {
    const {
      createDevice,
      createEffect,
      createInstrument,
      gain,
      voiceSynth,
      sum2,
      audio,
      sampleInstrument,
    } = await import('/index.js');
    const { startEffect, startInstrument, loadSample } = await import('/browser.js');
    const contexts = [];
    window.AudioContext = class extends AudioContext {
      constructor() {
        super({ sinkId: { type: 'none' } });
        if (this.sinkId?.type !== 'none') throw Error('Silent sink unavailable');
        contexts.push(this);
      }
    };

    const sample = await loadSample('/note.wav', { label: 'Note' });
    const bytes = await (await fetch('/pair.wav')).arrayBuffer();
    const pair = await loadSample(bytes, { rate: 44100 });
    if (contexts.length || !bytes.byteLength)
      throw Error('Sample loading opened playback or consumed the source');
    const keys = createInstrument({ id: 'keys', name: 'Keys' });
    const voice = keys.add('voice', voiceSynth);
    voice.configure({ attack: 0.01, sustain: 0.8, release: 0.03, level: 0.2 });
    keys.connect(keys.inputs.midi, voice.inputs.midi);
    keys.connect(voice.outputs.out, keys.outputs.audio);

    const fx = createEffect({ id: 'volume', name: 'Volume' });
    const amp = fx.add('amp', gain);
    const volume = fx.control('volume', amp.parameters.level, {
      label: 'Volume',
      min: 0,
      max: 1,
      default: 1,
    });
    fx.connect(fx.inputs.audio, amp.inputs.audio);
    fx.connect(amp.outputs.out, fx.outputs.audio);

    async function run() {
      const player = await startInstrument(keys);
      await player.noteOn(60);
      await player.noteOff(60);
      await Promise.all([player.close(), player.close()]);
      const owned = contexts[0].state;

      const context = new AudioContext();
      const input = context.createGain();
      const output = context.createAnalyser();
      output.connect(context.destination);
      const peak = async () => {
        await new Promise((resolve) => setTimeout(resolve, 180));
        const samples = new Float32Array(output.fftSize);
        output.getFloatTimeDomainData(samples);
        return Math.max(...samples.map(Math.abs));
      };
      const synth = await startInstrument(keys, { output: input });
      const effect = await startEffect(fx, { input, output });
      await synth.noteOn(60, 96);
      const sounding = await peak();
      await effect.setControl(volume, 0);
      const muted = await peak();
      await effect.setControl(volume, 1);
      const restored = await peak();
      await synth.noteOff(60);
      const released = await peak();
      await effect.close();
      await synth.close();

      const desk = createDevice({ id: 'desk', name: 'Desk' });
      const sum = desk.add(sum2);
      // Give the first bus a distinct gain and supply the sources in reverse order.
      const trim = desk.add(gain, { level: 0.5 });
      desk.chain(desk.input('riff', audio.stereo), trim, sum.inputs.a);
      desk.connect(desk.input('bass', audio.stereo), sum.inputs.b);
      desk.connect(sum.outputs.out, desk.output('audio', audio.stereo));
      const riff = context.createConstantSource();
      const bass = context.createConstantSource();
      riff.offset.value = 0.125;
      bass.offset.value = 0.25;
      const mix = await startEffect(desk, { inputs: { bass, riff }, output });
      riff.start();
      const riffOnly = await peak();
      bass.start();
      const both = await peak();
      await mix.close();
      const disconnected = await peak();
      riff.stop();
      bass.stop();

      const instrument = createInstrument({ id: 'print', name: 'Print' });
      const note = instrument.add(sampleInstrument).sample(sample);
      instrument.chain(instrument.inputs.midi, note, instrument.outputs.audio);
      instrument.control('level', note.parameters.level, { group: 'Sound' });
      const sampler = await startInstrument(instrument, { output });
      await sampler.setControl('level', 0.25);
      const saved = sampler.toProjectJson();
      await sampler.setControl('level', 0);
      const silent = sampler.toProjectJson();
      await sampler.close();
      const shared = context.state;
      await context.close();

      const failed = await startInstrument(keys, { preparedWasmUrl: '/missing.wasm' }).then(
        () => false,
        () => true,
      );
      return {
        riffOnly,
        both,
        disconnected,
        saved,
        silent,
        pair: [...pair.pcm],
        owned,
        shared,
        sounding,
        muted,
        restored,
        released,
        failed,
        afterFailure: contexts.at(-1).state,
      };
    }
    document.querySelector('button').onclick = () => {
      window.result = run();
    };
  });
  await page.click('button');
  const result = await page.evaluate(() => window.result);
  assert.equal(result.riffOnly, 0.0625);
  assert.equal(result.both, 0.3125);
  assert.equal(result.disconnected, 0);
  // PCM16 rounding differs by one quantization step across decoders.
  for (const [i, expected] of [0.25, -0.25, 0.5, -0.5].entries())
    assert.ok(Math.abs(result.pair[i] - expected) <= 1 / 32768);
  // Reopen only the saved JSON in Node, with no browser, source Device, or control overrides.
  const render = (json) => renderDevice(JSON.parse(json), { seconds: 0.25 });
  assert.equal(parameterValue(JSON.parse(result.saved), '/level'), 0.25);
  assert.equal(parameterValue(JSON.parse(result.silent), '/level'), 0);
  const printed = await render(result.saved);
  const silent = await render(result.silent);
  assert.ok(printed.outputs[0].some((v) => Math.abs(v) > 0.001));
  assert.deepEqual(printed.outputs[0], printed.outputs[1]);
  assert.ok(silent.outputs.every((channel) => channel.every((v) => v === 0)));
  assert.equal(result.owned, 'closed');
  assert.equal(result.shared, 'running');
  assert.ok(result.sounding > 0 && result.restored > 0);
  // Gain ramps towards zero. Require at least 80 dB attenuation after settling.
  assert.ok(result.muted < result.sounding * 0.0001);
  assert.ok(result.released < result.sounding * 0.01);
  assert.equal(result.failed, true);
  assert.equal(result.afterFailure, 'closed');
} finally {
  server.close();
  await browser.close();
}
