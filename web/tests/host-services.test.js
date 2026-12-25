import { test } from 'node:test';
import assert from 'node:assert/strict';
import { JsonLineDecoder, HostServices } from '../../packages/manifold/host-services.js';
import { LiveProjectRuntime } from '../../packages/manifold/live-project.js';
import { source } from '../../packages/manifold/examples/network-services.mjs';

// The network-services example with its message handler removed, or with no
// networking at all: both are ordinary source edits of the Device.
const withoutHandler = source.replace(/,\n  \(event, live\) => \{[\s\S]*?\n  \},\n\);/, '\n);');
const withoutNetwork = source.replace(/\ndevice\.network\([\s\S]*?\n\);\n/, '\n');

test('a device declares networking with a handler; settings are saved, the handler is not', async () => {
  assert.notEqual(withoutHandler, source);
  const runtime = new LiveProjectRuntime(null, source);
  assert.deepEqual(Object.keys(runtime.save().network).sort(), ['link', 'osc', 'oscQuery', 'tcp', 'udp']);
  await runtime.request({ operation: 'network.receive', event: { type: 'udp', message: { path: '/tone', value: 440 } } });
  const saved = runtime.save();
  await runtime.request({ operation: 'source.apply', source: withoutHandler });
  await runtime.request({ operation: 'network.receive', event: { type: 'udp', message: { path: '/tone', value: 880 } } });
  assert.equal(runtime.presentation().parameters.find(p => p.path === '/tone').value, 440);
  assert.deepEqual(runtime.save().network, saved.network);
});

test('TCP framing preserves split UTF-8 and coalesced messages', () => {
  const decoder = new JsonLineDecoder();
  const bytes = new TextEncoder().encode('{"label":"é"}\n{"value":4}\n');
  const split = bytes.indexOf(0xc3) + 1;
  assert.deepEqual(decoder.push(bytes.slice(0, split)), []);
  assert.deepEqual(decoder.push(bytes.slice(split)), [{ label: 'é' }, { value: 4 }]);
  assert.throws(() => new JsonLineDecoder(2).push([1, 2, 3]), /limit/);
});

test('network control replies only after audio acceptance and rejects unknown/out-of-range paths', async () => {
  let acknowledge;
  const runtime = new LiveProjectRuntime({ ready: true, setParameter: () => new Promise(resolve => { acknowledge = resolve; }) }, source);
  const request = runtime.request({ operation: 'network.receive', event: { type: 'udp', message: { path: '/tone', value: 440 } }, origin: 'udp' });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(runtime.presentation().parameters.find(p => p.path === '/tone').value, 220);
  acknowledge(true);
  const accepted = await request;
  assert.equal(accepted.networkReply.accepted, true);
  assert.equal(runtime.presentation().parameters.find(p => p.path === '/tone').value, 440);
  const revision = runtime.revision;
  await assert.rejects(runtime.request({ operation: 'network.receive', event: { type: 'osc', path: '/missing', args: [4] } }), /Expected a control path/);
  await assert.rejects(runtime.request({ operation: 'network.receive', event: { type: 'udp', message: { path: '/tone', value: 99999 } } }));
  assert.equal(runtime.revision, revision);
});

test('source replacement removes network handlers without retaining old subscriptions', async () => {
  const runtime = new LiveProjectRuntime(null, source);
  assert.notEqual(withoutNetwork, source);
  await runtime.request({ operation: 'source.apply', source: withoutNetwork });
  const revision = runtime.revision;
  await runtime.request({ operation: 'network.receive', event: { type: 'udp', message: { path: '/tone', value: 440 } } });
  assert.equal(runtime.revision, revision);
  assert.equal(runtime.presentation().parameters.find(p => p.path === '/tone').value, 220);
});

test('network intent survives save, source edits, restore and undo without saving socket handles', async () => {
  const runtime = new LiveProjectRuntime(null, source);
  await runtime.request({ operation: 'network.configure', settings: { link: { enabled: true, quantum: 8 } } });
  const saved = runtime.save();
  assert.equal(saved.network.link.enabled, true);
  assert.equal(new LiveProjectRuntime(null, source, saved).snapshot().network.link.quantum, 8);
  await runtime.request({ operation: 'source.apply', source: '// readable edit\n' + source });
  assert.equal(runtime.snapshot().network.link.enabled, true);
  await runtime.request({ operation: 'project.undo' });
  assert.equal(runtime.snapshot().network.link.quantum, 8);
  await assert.rejects(runtime.request({ operation: 'network.configure', settings: { link: { tempo: -2 } } }));
  assert.equal(runtime.snapshot().network.link.quantum, 8);
});

test('Link start/stop and tempo map atomically to core controls', async () => {
  const runtime = new LiveProjectRuntime(null, source);
  await runtime.request({ operation: 'network.receive', event: { type: 'link', state: { tempo: 180, tempoSync: true, startStopSync: true, playing: false } } });
  const parameters = runtime.presentation().parameters;
  assert.equal(parameters.find(p => p.path === '/pulse').value, 3);
  assert.equal(parameters.find(p => p.path === '/play').value, 0);
});


test('OSC binding and bundle commands preserve two unsigned tag words and wire order', async () => {
  const transport = new HostServices({ request: async command => command });
  const address = '127.0.0.1:8000';
  assert.deepEqual(await transport.bindOsc(address), { operation: 'osc.bind', address });
  assert.deepEqual(await transport.bindOsc(address, { latePolicy: 'drop' }), {
    operation: 'osc.bind', address, latePolicy: 'drop',
  });
  const timeTag = { seconds: 3950000000, fractional: 4294967295 };
  const messages = [{ path: '/pitch', args: [330] }, { path: '/gate', args: [true] }];
  assert.deepEqual(await transport.sendOscBundle(2, address, timeTag, messages), {
    operation: 'osc.sendBundle', id: 2, address, timeTag, messages,
  });
});
