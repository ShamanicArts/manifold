import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LiveProjectRuntime } from 'manifold/live-project';
import { replaceWebViewSource } from '../../packages/manifold/web-view.js';
import { mountCustomView } from '@shamanicarts/manifold/ui/custom-view';

const webViewDeviceSource = `import { createDevice, audio, oscillator, svf } from '@shamanicarts/manifold';
const device = createDevice({ id: 'view-test', name: 'View Test' });
device.output('audio', audio.stereo);
const voice = device.add('voice', oscillator, { waveform: 'saw' });
const filter = device.add('filter', svf, { resonance: 0.6 });
device.control('pitch', voice.parameters.frequency, { min: 55, max: 880, default: 220 });
device.control('cutoff', filter.parameters.cutoff, { min: 80, max: 8000, default: 2400 });
device.chain(voice, filter, device.outputs.audio);
const webViewSource = \`import * as THREE from 'three';
export default function createView() {
  return {
    mount() {
      const palette = { tone: '#38bdf8' };
      void THREE; void palette;
      return { dispose() {} };
    },
  };
}\`;
device.webView({ source: webViewSource, dependencies: { three: '0.184.0' }, height: 300 });
export default device;
`;

test('custom view source follows accepted edits, undo and cold recall; malformed edits never reach audio', async () => {
  let replacements = 0;
  const host = { ready:true, replaceGraph:async () => { replacements++; return true; }, setParameter:async()=>true };
  const runtime = new LiveProjectRuntime(host, webViewDeviceSource);
  await runtime.request({operation:'parameter.set',path:'/pitch',value:440});
  const before = runtime.snapshot().webView;
  assert.equal(before.dependencies.three,'0.184.0');
  const changed = before.source.replace("tone: '#38bdf8'", "tone: '#fb7185'");
  await runtime.request({operation:'source.apply',source:replaceWebViewSource(runtime.source,changed)});
  assert.equal(replacements,1);
  assert.equal(runtime.snapshot().webView.source,changed);
  const saved = runtime.save();
  assert.deepEqual(new LiveProjectRuntime(null,saved.source,saved).snapshot().webView,runtime.snapshot().webView);
  const endpoint = runtime.project.endpoints.find(e=>e.path==='/pitch');
  assert.equal(runtime.project.signal.initialParameters.find(p=>p.nodeId===endpoint.nodeId&&p.id===endpoint.id).value,440);
  await assert.rejects(runtime.request({operation:'source.apply',source:replaceWebViewSource(runtime.source,'export default { broken:')}));
  assert.equal(replacements,1);
  assert.deepEqual(runtime.save(),saved);
  await runtime.request({operation:'project.undo'});
  assert.deepEqual(runtime.snapshot().webView,before);
  await runtime.request({operation:'project.restore',project:saved});
  assert.equal(runtime.snapshot().webView.source,changed);
});

test('custom modules use versioned explicit imports, shared controls and a disposable subscription', async () => {
  const runtime = new LiveProjectRuntime(null, webViewDeviceSource);
  const calls = [];
  const element = {style:{},replaceChildren(){calls.push('clear');}};
  const source = `import {record} from 'test-view';
export default function createView(){return {mount(element,api){
  record.api=api;
  return {update(state){record.updates.push(state.revision);},dispose(){record.disposals++;}};
}};}`;
  const definition = {version:1,source,dependencies:{'test-view':'1.0.0'}};
  await assert.rejects(mountCustomView(element,definition,runtime),/Unavailable view dependency/);
  const record = {updates:[],disposals:0};
  const mounted = await mountCustomView(element,definition,runtime,{modules:{'test-view':{version:'1.0.0',load:async()=>({record})}}});
  assert.equal(record.api.value('/pitch'),220);
  await record.api.set('/pitch',330);
  assert.equal(record.api.value('/pitch'),330);
  assert.deepEqual(record.updates,[0,0],'the view updates; a parameter move is not a new revision');
  mounted.dispose();mounted.dispose();
  await runtime.request({operation:'parameter.set',path:'/pitch',value:440});
  assert.deepEqual(record.updates,[0,0],'the view updates; a parameter move is not a new revision');
  assert.equal(record.disposals,1);
  assert.deepEqual(calls,['clear']);
});

const arrangedInstrumentSource = `import { createDevice, audio, extendedOscillator, svf } from '@shamanicarts/manifold';
const device = createDevice({ id: 'arranged-test', name: 'Arranged Test' });
device.output('audio', audio.stereo);
const voice = device.add('voice', extendedOscillator);
const filter = device.add('filter', svf);
device.control('pitch', voice.parameters.frequency, { min: 55, max: 880, default: 110 });
device.control('cutoff', filter.parameters.cutoff, { min: 80, max: 8000, default: 1200 });
device.chain(voice, filter, device.outputs.audio);
const presentationLayout = [
  { path: '/pitch', x: 4, y: 12, width: 32 },
  { path: '/cutoff', x: 42, y: 12, width: 32 },
];
device.webView({
  role: 'instrument',
  height: 360,
  layout: presentationLayout,
  source: 'export default function() { return { mount() { return { dispose() {} }; } }; }',
});
export default device;
`;

test('arranged instrument presentation survives undo and cold recall with sound targets intact', async () => {
  const { replacePresentationLayout, validateWebView } = await import('../../packages/manifold/web-view.js');
  const runtime = new LiveProjectRuntime(null, arrangedInstrumentSource);
  await runtime.request({operation:'parameter.set',path:'/cutoff',value:2345});
  const before = runtime.snapshot().webView;
  assert.equal(before.role,'instrument');
  const layout = before.layout.map(item => item.path === '/pitch' ? {...item,x:29,y:20} : item);
  await runtime.request({operation:'source.apply',source:replacePresentationLayout(runtime.source,layout)});
  const saved = runtime.save();
  const restored = new LiveProjectRuntime(null,saved.source,saved);
  assert.deepEqual(restored.snapshot().webView.layout,layout);
  assert.equal(restored.presentation().parameters.find(p=>p.path==='/cutoff').value,2345);
  await runtime.request({operation:'project.undo'});
  assert.deepEqual(runtime.snapshot().webView,before);
  assert.throws(()=>validateWebView({...before,layout:[{...layout[0],x:99}]}),/outside/);
  assert.throws(()=>validateWebView({...before,layout:[layout[0],layout[0]]}),/unique/);
});

test('opted-in layout edits keep the mounted scene and update the public layout without extra subscriptions', async () => {
  const runtime=new LiveProjectRuntime(null, arrangedInstrumentSource),record={mounts:0,disposals:0,layouts:[]};
  const element={style:{},replaceChildren(){}};
  const source=`import {record} from 'test-view';export default function(){return {mount(element,api){record.mounts++;return {updateLayout(){record.layouts.push(api.layout);},dispose(){record.disposals++;}};}};}`;
  const definition={version:1,source,dependencies:{'test-view':'1.0.0'},layout:[{path:'/pitch',x:3,y:4,width:30}]};
  const mounted=await mountCustomView(element,definition,runtime,{modules:{'test-view':{version:'1.0.0',load:async()=>({record})}}});
  const layout=[{...definition.layout[0],compact:{x:2,y:8,width:46}}];
  assert.equal(mounted.updateDefinition({...definition,layout}),true);assert.deepEqual(record.layouts,[layout]);
  assert.equal(record.mounts,1);assert.equal(record.disposals,0);
  assert.equal(mounted.updateDefinition({...definition,source:source+'// changed'}),false);
  mounted.dispose();assert.equal(record.disposals,1);
});

test('bundler-style export { fn as default } works in validateWebView, evaluateSource, and mountCustomView', async () => {
  const { validateWebView } = await import('../../packages/manifold/web-view.js');
  const { evaluateSource } = await import('../../packages/manifold/project-source.js');
  const bundledView = `const helper = 1; function viewFactory() { return { mount() { return { dispose() {} }; } }; } export { helper, viewFactory as default };`;
  const validated = validateWebView({ version: 1, width: 1440, height: 900, source: bundledView });
  assert.equal(validated.width, 1440);
  assert.equal(validated.height, 900);

  const evaluated = evaluateSource(bundledView, {}, {}, (code, msg) => {
    throw new Error(`${code}: ${msg}`);
  });
  assert.equal(typeof evaluated.mount, 'function');

  // Re-exports from external modules remain rejected.
  assert.throws(
    () =>
      validateWebView({
        version: 1,
        source: `export { foo as default } from './other.js';`,
      }),
    /default synchronous view factory/,
  );
  assert.throws(
    () =>
      evaluateSource(`export { foo as default } from './other.js';`, {}, {}, (code, msg) => {
        throw new Error(`${code}: ${msg}`);
      }),
    /unsupported-export/,
  );
});
