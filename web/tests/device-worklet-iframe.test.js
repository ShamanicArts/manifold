import test from 'node:test';
import assert from 'node:assert/strict';
import { createEffect, createInstrument, distortion, lowPassFilter, voiceSynth } from '@shamanicarts/manifold';
import { startEffect, startInstrument } from '@shamanicarts/manifold/browser';
import { withIframeAudioWorklet, rms } from './support/iframe-worklet.js';


test('startEffect runs a nested createEffect Device cleanly in a non-isolated iframe (no SharedArrayBuffer)', async () => {
  await withIframeAudioWorklet(async ({ ctx, makeSource, renderBlocks }) => {
    const warm = createEffect({ id: 'warm', name: 'Warm' });
    const sat = warm.add('sat', distortion).configure({ drive: 8, wetMix: 1, output: 0.9 });
    const tone = warm.add('tone', lowPassFilter).configure({ cutoff: 2200, resonance: 0.4 });
    const toneCtrl = warm.control('cutoff', tone.parameters.cutoff, { label: 'Cutoff', min: 150, max: 12000, default: 2200 });
    warm.connect(warm.inputs.audio, sat.inputs.audio);
    warm.connect(sat.outputs.out, tone.inputs.audio);
    warm.connect(tone.outputs.out, warm.outputs.audio);

    const fx = createEffect({ id: 'iframe-fx', name: 'Iframe FX' });
    const stage = fx.add('stage', warm);
    const cutoff = fx.control('cutoff', stage.controls.cutoff);
    fx.connect(fx.inputs.audio, stage.inputs.audio);
    fx.connect(stage.outputs.audio, fx.outputs.audio);

    const player = await startEffect(fx, { input: makeSource(), output: ctx.destination });
    const fillSine = (l, r, base) => {
      for (let i = 0; i < l.length; i++) {
        const s = 0.25 * Math.sin((2 * Math.PI * 440 * (base + i)) / 48000);
        l[i] = s;
        r[i] = s;
      }
    };

    const bright = renderBlocks(8, fillSine);
    assert.ok(rms(bright.outL) > 0.05, `Expected audible wet output, got RMS ${rms(bright.outL)}`);

    await player.setControl(cutoff, 200);
    renderBlocks(16, fillSine); // allow SVF cutoff smoothing ramp to settle
    const dark = renderBlocks(8, fillSine);
    assert.ok(rms(dark.outL) < rms(bright.outL) * 0.7, `Lowering cutoff should darken output: bright=${rms(bright.outL)}, dark=${rms(dark.outL)}`);
    await player.close();
  });
});

test('startInstrument runs a createInstrument Device with MIDI cleanly in a non-isolated iframe', async () => {
  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const synth = createInstrument({ id: 'iframe-synth', name: 'Iframe Synth' });
    const voice = synth.add('voice', voiceSynth).configure({ waveform: 1, attack: 0.002, decay: 0.2, sustain: 0.6, release: 0.2, level: 0.4 });
    const filter = synth.add('filter', lowPassFilter).configure({ cutoff: 3500, resonance: 0.3 });
    const cutoff = synth.control('cutoff', filter.parameters.cutoff, { label: 'Cutoff', min: 150, max: 12000, default: 3500 });
    synth.connect(synth.inputs.midi, voice.inputs.midi);
    synth.connect(voice.outputs.out, filter.inputs.audio);
    synth.connect(filter.outputs.out, synth.outputs.audio);

    const player = await startInstrument(synth, { context: ctx, output: ctx.destination });
    const silent = renderBlocks(2);
    assert.ok(rms(silent.outL) < 1e-5, 'Instrument should start silent before noteOn');

    await player.noteOn(60, 110);
    // Allow microtask port delivery
    await new Promise((r) => setTimeout(r, 10));
    const playing = renderBlocks(8);
    assert.ok(rms(playing.outL) > 0.02, `Expected audible synth after noteOn, got RMS ${rms(playing.outL)}`);

    await player.setControl(cutoff, 220);
    renderBlocks(16); // allow SVF cutoff smoothing ramp to settle
    const filtered = renderBlocks(8);
    assert.ok(rms(filtered.outL) < rms(playing.outL) * 0.85, `Lowering filter cutoff should attenuate synth output: playing=${rms(playing.outL)}, filtered=${rms(filtered.outL)}`);
    await player.close();
  });
});
