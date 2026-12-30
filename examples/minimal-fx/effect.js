import { analogFilter, createEffect, distortion, shimmer } from '@shamanicarts/manifold';

const fx = createEffect({ id: 'minimal-fx', name: 'Minimal Shimmer Drive' });

const drive = fx.add('drive', distortion, { drive: 3.5, wetMix: 1, output: 0.85 });
const filter = fx.add('filter', analogFilter, {
  topology: 'SemMorph',
  cutoffHz: 2400,
  resonance: 0.3,
  mix: 1,
});
const space = fx.add('shimmer', shimmer, {
  size: 0.72,
  pitchSemitones: 12,
  feedback: 0.52,
  modulation: 0.35,
  cutoffHz: 6500,
  mix: 1,
});

const wet = fx.wetDry(fx.inputs.audio, [drive, filter, space], { mix: 0.45 });
fx.connect(wet, fx.outputs.audio);

fx.expose('Tone', {
  drive: [drive.parameters.drive, { label: 'Drive', min: 1, max: 18, default: 3.5 }],
  cutoff: [
    filter.parameters.cutoffHz,
    { label: 'Cutoff', min: 120, max: 14000, default: 2400, unit: 'Hz' },
  ],
  resonance: [filter.parameters.resonance, { label: 'Resonance', min: 0, max: 0.9, default: 0.3 }],
});
fx.expose('Space', {
  size: [space.parameters.size, { label: 'Size', min: 0.1, max: 1, default: 0.72 }],
  feedback: [space.parameters.feedback, { label: 'Feedback', min: 0, max: 0.9, default: 0.52 }],
  mix: [wet.parameters.mix, { label: 'Wet / Dry', min: 0, max: 1, default: 0.45 }],
});

fx.preset('Warm Grit', { drive: 5.5, cutoff: 1900, resonance: 0.35, size: 0.55, feedback: 0.35, mix: 0.4 });
fx.preset('Cathedral Halo', { drive: 2.0, cutoff: 5800, resonance: 0.15, size: 0.88, feedback: 0.74, mix: 0.65 });

fx.theme('manifold-slate');
fx.present((ui) => {
  ui.spectrum({ label: 'Spectrum', palette: 'violet' });
  ui.knob(fx.controls.drive, { group: 'Tone', palette: 'amber' });
  ui.knob(fx.controls.cutoff, { group: 'Tone', palette: 'cyan' });
  ui.knob(fx.controls.resonance, { group: 'Tone', palette: 'cyan' });
  ui.control(fx.controls.size, { group: 'Space', palette: 'violet' });
  ui.control(fx.controls.feedback, { group: 'Space', palette: 'violet' });
  ui.control(fx.controls.mix, { group: 'Space', palette: 'green' });
});

export default fx;
