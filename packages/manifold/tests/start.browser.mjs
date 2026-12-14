// Run with node packages/manifold/tests/start.browser.mjs after building prepared Wasm.
// Chromium renders into a silent sink. No source is connected to a physical device.
import assert from 'node:assert/strict';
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
  if (url === '/') return res.end('<button>Start</button>');
  if (!/^\/(?:[\w.-]+\.js|runtime\/manifold(?:-prepared)?\.wasm)$/.test(url))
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
    const { createEffect, createInstrument, gain, voiceSynth } = await import('/index.js');
    const { startEffect, startInstrument } = await import('/browser.js');
    const contexts = [];
    window.AudioContext = class extends AudioContext {
      constructor() {
        super({ sinkId: { type: 'none' } });
        if (this.sinkId?.type !== 'none') throw Error('Silent sink unavailable');
        contexts.push(this);
      }
    };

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
      const shared = context.state;
      await context.close();

      const failed = await startInstrument(keys, { preparedWasmUrl: '/missing.wasm' }).then(
        () => false,
        () => true,
      );
      return {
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
  console.log(result);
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
