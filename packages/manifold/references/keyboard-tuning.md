# Keyboard tuning for polyphonic instruments

Import from `@shamanicarts/manifold/tuning`. Use numeric cents or positive integer ratio strings. Omit unison and include the period as the final interval. A map repeats once per period, starting with slot zero at `rootKey`. Each slot selects a zero-based degree or `null` for a silent key.

```js
import { createInstrument, oscillator, adsr } from '@shamanicarts/manifold';
import { prepareKeyboardTuning, tunedPoly } from '@shamanicarts/manifold/tuning';

const scale = prepareKeyboardTuning({
  intervals: ['9/8', '4/3', '3/2', '5/3', 1200, '9/4', '3/1'],
  keyboard: [0, 1, null, 2, 3, 4, 5, 6],
  rootKey: 60, referenceKey: 64, referenceHz: 330,
  firstKey: 48, lastKey: 84,
});
const alternate = prepareKeyboardTuning({ ...scale.source, referenceHz: 352 });
const synth = createInstrument({ id: 'tritave', name: 'Tritave' });
const keys = tunedPoly(synth, 'keys', 4, scale, (voice, pitch) => {
  const tone = voice.add(oscillator, { waveform: 'sine', level: 0.3 });
  const envelope = voice.add(adsr, { attack: 0.005, release: 0.3 });
  voice.connect(pitch, tone.inputs.frequency);
  voice.connect(voice.inputs.gate, envelope.inputs.gate);
  voice.chain(tone, envelope, voice.outputs.audio);
}, { alternate, held: 'glide', glideSamples: 960 });
synth.expose({ tuning: keys.controls.tuning });
synth.connect(keys.outputs.audio, synth.outputs.audio);
export default synth;
```

The example places key 60 at 220 Hz, mutes 62, and repeats at 660 Hz on 68. `scale.frequencies` contains 128 entries in Hz or `null`. Save `scale.source` as versioned JSON to reopen in an authoring application. Recompile edits with `prepareKeyboardTuning`. Both scale and map accept 1–64 entries. Omitting the map assigns one consecutive key per degree. The defaults put slot zero at 60, anchor 69 to 440 Hz, and enable 0–127. The reference must be enabled.

`tunedPoly` connects MIDI automatically. Supply `midi` to use an upstream processor. Muted keys are filtered before allocation. Physical note numbers remain distinct even when two keys sound the same pitch. Use the callback's second argument for pitch in Hz with the allocator's bend and expression. Regular `voice.inputs.pitch` remains available. Check the chosen oscillator's Hz limits and allow bend headroom. Corrections beyond ±240 semitones are rejected.

An optional `alternate` must enable the same keys. The `tuning` control interpolates in cents from the original table at 0 to the alternate at 1. The default `held: 'freeze'` samples that control on each rising gate. A lane reused without a low gate retains its previous setting until the next rise. With `held: 'glide'`, all voices follow a one-pole smoothed mix starting at zero. `glideSamples` sets the divisor from 1 to 96000, with 960 as the default. At 48 kHz, 960 samples cover about 63% of a change in 20 ms.

The exported graph contains ordinary MIDI and CV nodes. Selectors scale with the number of keyboard slots per voice and filters with the number of muted runs. Check larger graphs with a headless render before export.
