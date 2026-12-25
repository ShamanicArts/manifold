// Invoke from the repo root. Resolves Playwright from the existing web project.
// ATLAS_ROOT may point to a second checkout with PC-018. Only package JS/Wasm are served.
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { resolve, sep } from 'node:path';
import { readFile } from 'node:fs/promises';
import { once } from 'node:events';
const { chromium } = createRequire(resolve('web/package.json'))('playwright-core');
const dir = resolve(process.env.ATLAS_ROOT || '.', 'packages/manifold');
const server = createServer(async (req, res) => {
  res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
  const path = new URL(req.url, 'http://localhost').pathname;
  if (path === '/') {
    res.setHeader('Content-Type', 'text/html');
    res.end(
      '<!DOCTYPE html><title>Local test</title><div id="dial" style="width:96px;height:96px"></div>',
    );
    return;
  }
  const file = resolve(dir, '.' + path);
  const mime = { js: 'text/javascript', wasm: 'application/wasm', json: 'application/json' }[
    file.split('.').pop()
  ];
  if (file.startsWith(dir + sep) && typeof mime === 'string') {
    try {
      let content = await readFile(file);
      // Counterfactual only. The repository and audio modules on disk are unchanged.
      if (process.argv.includes('--adapt-response') && path === '/graph-host.js') {
        const before = 'meta: data.meta,';
        const original = content.toString();
        if (original.split(before).length !== 2) throw Error('Unexpected response envelope');
        content = original.replace(before, 'ok: true, meta: data.meta,');
      }
      res.setHeader('Content-Type', mime);
      res.end(content);
      return;
    } catch {}
  }
  res.writeHead(404).end();
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
let browser;
try {
  browser = await chromium.launch({
    args: ['--autoplay-policy=no-user-gesture-required', '--mute-audio'],
  });
  console.log('Chromium', browser.version());
  const page = await browser.newPage();
  page.on('pageerror', (e) => console.error('page', e.message));
  page.on('console', (msg) => {
    if (msg.type() === 'error') console.error(msg.text());
  });
  await page.goto('http://127.0.0.1:' + server.address().port + '/');
  const knob = await page.evaluate(async () => {
    const { mountKnob } = await import('/ui/widgets.js');
    const dial = document.querySelector('#dial');
    const changes = [];
    const handle = mountKnob(dial, {
      min: 20,
      max: 20000,
      value: 100,
      scale: 'log',
      label: 'Cutoff',
      onChange: (v) => changes.push(v),
    });
    const read = () => Number(dial.getAttribute('aria-valuenow'));
    const key = (k) =>
      dial.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
    handle.setModulationRange(0.1, 0.8);
    handle.setModulation([0.1, -0.1]);
    const result = { overlayValue: read(), overlayChanges: changes.length };
    key('ArrowUp');
    result.arrow = read();
    key('Home');
    result.home = read();
    key('End');
    result.end = read();
    key('Delete');
    result.reset = read();
    handle.destroy();
    const after = [];
    const second = mountKnob(dial, { min: 0, max: 1, value: 0.25, onChange: (v) => after.push(v) });
    const before = changes.length;
    key('ArrowUp');
    result.staleCallbacks = changes.length - before;
    result.freshCallbacks = after.length;
    second.destroy();
    return result;
  });
  console.log(knob);
  const history = await page.evaluate(async () => {
    const { createGestureCommits } = await import('/ui/gesture-commits.js');
    const edits = [];
    const g = createGestureCommits({
      valueOf: () => 0,
      commit: (group, origin) => edits.push({ group, origin }),
    });
    const fire = (type, pointerId) => window.dispatchEvent(new PointerEvent(type, { pointerId }));
    const wait = () => new Promise((r) => setTimeout(r, 40));
    fire('pointerdown', 1);
    g.move([{ path: '/a', value: 1 }], 'first');
    fire('pointerdown', 2);
    g.move([{ path: '/b', value: 2 }], 'second');
    fire('pointerup', 1);
    await wait();
    const firstRelease = edits.length;
    g.move([{ path: '/b', value: 3 }], 'second');
    fire('pointercancel', 2);
    await wait();
    g.dispose();
    return { firstRelease, edits };
  });
  console.log('history', JSON.stringify(history));
  for (const wired of [false, true])
    for (const execution of ['worklet', 'prepared']) {
      const result = await page.evaluate(
        async ({ mode, wired }) => {
          const { createEffect, controlValue, gain } = await import('/index.js');
          const { BrowserDeviceHost } = await import('/device-browser.js');
          const fx = createEffect({ id: 'probe', name: 'Probe' });
          const a = fx.add('a', gain, { level: 1 });
          const cv = fx.add('cv', controlValue, { value: 1 });
          fx.chain(fx.inputs.audio, a, fx.outputs.audio);
          fx.control('amount', a.parameters.level);
          fx.modSource('level', cv.outputs.out);
          if (wired) {
            const drive = fx.add('drive', controlValue, { value: 0.25 });
            fx.connect(drive.outputs.out, a.inputs.level);
          }
          const ctx = new AudioContext({ sampleRate: 48000 });
          let host = new BrowserDeviceHost(ctx, { execution: mode });
          const s = ctx.createConstantSource();
          s.offset.value = 0.125;
          const tap = ctx.createAnalyser();
          tap.fftSize = 512;
          const mute = ctx.createGain();
          mute.gain.value = 0;
          tap.connect(mute).connect(ctx.destination);
          const values = [];
          try {
            await ctx.resume();
            await host.prepare(fx);
            host.connectInput('audio', s);
            host.connectOutput('audio', tap);
            s.start();
            const route = { id: 'route', src: 'level', dst: 'amount', amount: 0.125 };
            async function observe(label) {
              const t = ctx.currentTime;
              for (let i = 0; i < 150 && ctx.currentTime - t < 0.18; i++)
                await new Promise((r) => setTimeout(r, 10));
              if (ctx.currentTime - t < 0.18) throw Error('Audio clock stalled');
              const pcm = new Float32Array(tap.fftSize);
              tap.getFloatTimeDomainData(pcm);
              const project = JSON.parse(host.toProjectJson());
              const raw = await host.exportModTelemetry();
              values.push({
                label,
                signal: pcm.at(-1) / 0.125,
                base: host.values.amount,
                exported: !!raw,
                reported: raw?.targetEffective('amount'),
                live: host.modRoutes.map((r) => r.amount),
                saved: project.modulation?.routes?.map((r) => r.amount) ?? [],
              });
            }
            await observe('base');
            await host.setModRoute(route);
            await observe('add');
            await host.previewModRoute({ ...route, amount: 0.25 });
            await observe('preview');
            await host.revertModPreview();
            await observe('revert');
            await host.removeModRoute(route.id);
            await observe('remove');
            return values;
          } finally {
            await host.close();
            await ctx.close();
          }
        },
        { mode: execution, wired },
      );
      console.log(execution, { wired }, JSON.stringify(result));
    }
} finally {
  await browser?.close();
  server.closeAllConnections();
  server.close();
}
