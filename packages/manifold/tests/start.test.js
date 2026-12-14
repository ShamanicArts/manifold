import test from 'node:test';
import assert from 'node:assert/strict';
import { audio, createInstrument, createEffect } from '@shamanicarts/manifold';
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

test('validate every named effect input before opening or connecting audio', async () => {
  const effect = createEffect({ id: 'desk', name: 'Desk' });
  const input = { context: { resume: assert.fail }, connect: assert.fail };
  await assert.rejects(startEffect(effect, { input, inputs: { audio: input } }), /either/);
  await assert.rejects(startEffect(effect, { inputs: {} }), /source/);
  await assert.rejects(startEffect(effect, { inputs: { audio: input, typo: input } }), /typo/);
  await assert.rejects(startEffect(effect, { inputs: { audio: null } }), /source/);
  effect.input('key', audio.mono, { optional: true });
  await assert.rejects(
    startEffect(effect, { inputs: { audio: input, key: { ...input, context: {} } } }),
    /same AudioContext/,
  );
});
