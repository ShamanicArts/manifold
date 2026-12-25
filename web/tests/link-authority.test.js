import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LiveProjectRuntime } from '../../packages/manifold/live-project.js';

const source = `
import { createDevice, audio, gain, linkClock } from '@shamanicarts/manifold';
const d = createDevice({id:'authority',name:'Authority'});
d.input('audio', audio.stereo);
d.output('audio', audio.stereo);
const phase = d.add('grid', linkClock, {quantum:3.5});
const amp = d.add('amp', gain);
d.chain(d.inputs.audio,amp,d.outputs.audio);
d.connect(phase.outputs.gate,amp.inputs.level);
d.network({ link: { enabled:true, quantum:3.5 } });
export default d;
`;

function fixture() {
  const sent = [];
  const host = {
    ready: true,
    accept: true,
    sendEvent(e) {
      sent.push([e.note, e.value]);
      return this.accept;
    },
  };
  const live = new LiveProjectRuntime(host, source);
  return {
    host,
    sent,
    configure: (link) => live.request({ operation: 'network.configure', settings: { link } }),
    update: (options) =>
      live.request({
        operation: 'network.receive',
        event: {
          type: 'link',
          state: {
            tempo: 126,
            beat: 1.25,
            playing: true,
            quantum: 3.5,
            ...options,
          },
        },
      }),
  };
}

test('tempo and start/stop have independent Link ownership and release paths', async () => {
  const { update, configure, sent } = fixture();
  await update({ tempoSync: false, startStopSync: false });
  assert.deepEqual(sent, []);
  await update({ tempoSync: false });
  assert.deepEqual(sent.splice(0), [[2, 1]]);
  await update({ startStopSync: false });
  assert.deepEqual(sent.splice(0), [
    [4, 2],
    [0, 126],
    [3, 3.5],
    [1, 1.25],
  ]);
  await update({ tempoSync: false });
  assert.deepEqual(sent.splice(0), [
    [4, 1],
    [2, 1],
  ]);
  await update({});
  assert.deepEqual(sent.splice(0), [
    [0, 126],
    [3, 3.5],
    [1, 1.25],
  ]);
  await configure({ enabled: false });
  assert.deepEqual(sent.splice(0), [[4, 3]]);
  await update({});
  assert.deepEqual(sent, []);
  await configure({ enabled: true, tempoSync: false });
  await update({});
  assert.deepEqual(sent.splice(0), [[2, 1]]);
});

test('rejected host updates count only accepted sends and retry without throttling', async () => {
  const { host, sent, update } = fixture();
  host.accept = false;
  assert.equal((await update({})).networkRouted ?? 0, 0);
  assert.equal(sent.length, 4);
  host.accept = true;
  assert.equal((await update({})).networkRouted, 4);
  assert.deepEqual(sent.slice(0, 4), sent.slice(4));
});
