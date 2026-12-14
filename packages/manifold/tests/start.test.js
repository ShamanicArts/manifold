import test from 'node:test';
import assert from 'node:assert/strict';
import { createInstrument, createEffect } from '@shamanicarts/manifold';
import { startInstrument, startEffect } from '@shamanicarts/manifold/browser';

test('reject incorrect standard ports and missing sources before opening audio', async () => {
  const effect = createEffect({ id: 'delay', name: 'Delay' });
  const keys = createInstrument({ id: 'keys', name: 'Keys' });
  await assert.rejects(startInstrument(effect), /MIDI input/);
  await assert.rejects(startEffect(keys), /input and output/);
  await assert.rejects(startEffect(effect), /source/);
});

test('reject cross-context routing before resuming either context', async () => {
  const keys = createInstrument({ id: 'keys', name: 'Keys' });
  const context = { resume: assert.fail };
  await assert.rejects(
    startInstrument(keys, { context, output: { context: {} } }),
    /same AudioContext/,
  );
});
