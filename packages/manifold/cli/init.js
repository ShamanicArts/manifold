// `manifold init`: scaffold a starter effect or instrument project.
import { existsSync } from 'node:fs';
import { mkdir, writeFile } from 'node:fs/promises';
import { basename, join, resolve } from 'node:path';

export async function cmdInit(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold init <dir> [--effect | --instrument]\n  Scaffold a minimal Manifold Device project ready for inspect, render, and preview.',
    );
    return positionals[0] ? 0 : 2;
  }
  const dir = resolve(positionals[0]);
  const isInst = Boolean(flags.instrument);
  const name =
    basename(dir)
      .replace(/[^A-Za-z0-9_-]/g, '-')
      .toLowerCase() || 'manifold-device';
  await mkdir(dir, { recursive: true });

  const deviceFile = isInst ? 'instrument.js' : 'effect.js';
  const deviceCode = isInst
    ? `import { createInstrument, voiceSynth, lowPassFilter, stereoDelay } from '@shamanicarts/manifold';

const synth = createInstrument({ id: '${name}', name: '${name}' });
const voice = synth.add('voice', voiceSynth);
const filter = synth.add('filter', lowPassFilter);
const delay = synth.add('delay', stereoDelay);

voice.configure({ waveform: 1, attack: 0.01, decay: 0.25, sustain: 0.4, release: 0.35, level: 0.25 });
filter.configure({ cutoff: 2400, resonance: 0.5 });
delay.configure({ leftTimeMs: 250, rightTimeMs: 375, feedback: 0.35, mix: 0.28, pingPong: 1 });

export const cutoff = synth.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff', min: 120, max: 12000, default: 2400, unit: 'Hz', group: 'Tone',
});
export const resonance = synth.control('resonance', filter.parameters.resonance, {
  label: 'Resonance', min: 0.1, max: 1.8, default: 0.5, group: 'Tone',
});
export const delayMix = synth.control('delayMix', delay.parameters.mix, {
  label: 'Delay', min: 0, max: 1, default: 0.28, group: 'Space',
});

synth.connect(synth.inputs.midi, voice.inputs.midi);
synth.connect(voice.outputs.out, filter.inputs.audio);
synth.connect(filter.outputs.out, delay.inputs.audio);
synth.connect(delay.outputs.out, synth.outputs.audio);

synth.present((ui, live) => {
  ui.label('Tone', { group: 'Tone' });
  ui.control(cutoff);
  ui.control(resonance);
  ui.label(\`\${Math.round(live.value(cutoff))} Hz\`, { group: 'Tone' });
  ui.control(delayMix);
});

export default synth;
`
    : `import { createEffect, distortion, modulatedSvf, lfo, crossfader } from '@shamanicarts/manifold';

const fx = createEffect({ id: '${name}', name: '${name}' });
const driveNode = fx.add('drive', distortion).configure({ drive: 3.5, wetMix: 1, output: 0.85 });
const filter = fx.add('filter', modulatedSvf).configure({ mode: 0, cutoff: 1400, resonance: 0.55, cvDepthHz: 1800 });
const mod = fx.add('lfo', lfo).configure({ waveform: 0, rate: 1.5 });
const blend = fx.add('blend', crossfader).configure({ position: 0.6, wetMix: 1 });

export const drive = fx.control('drive', driveNode.parameters.drive, { label: 'Drive', min: 1, max: 20, default: 3.5, group: 'Tone' });
export const cutoff = fx.control('cutoff', filter.parameters.cutoff, { label: 'Cutoff', min: 120, max: 12000, default: 1400, unit: 'Hz', group: 'Filter' });
export const resonance = fx.control('resonance', filter.parameters.resonance, { label: 'Resonance', min: 0.1, max: 0.95, default: 0.55, group: 'Filter' });
export const wobbleRate = fx.control('wobbleRate', mod.parameters.rate, { label: 'Wobble Rate', min: 0.1, max: 12, default: 1.5, unit: 'Hz', group: 'Motion' });
export const mix = fx.control('mix', blend.parameters.position, { label: 'Mix', min: -1, max: 1, default: 0.6, group: 'Output' });

fx.connect(fx.inputs.audio, driveNode.inputs.audio);
fx.connect(driveNode.outputs.out, filter.inputs.audio);
fx.connect(mod.outputs.out, filter.inputs.cv);
fx.connect(fx.inputs.audio, blend.inputs.a);
fx.connect(filter.outputs.out, blend.inputs.b);
fx.connect(blend.outputs.out, fx.outputs.audio);

fx.present((ui, live) => {
  ui.control(drive);
  ui.control(cutoff);
  ui.control(resonance);
  ui.control(wobbleRate);
  ui.control(mix);
  ui.label(\`\${Math.round(live.value(cutoff))} Hz · \${live.value(wobbleRate).toFixed(1)} Hz LFO\`, { group: 'Filter' });
});

export default fx;
`;

  const pkgJson = {
    name,
    private: true,
    type: 'module',
    scripts: {
      inspect: `manifold inspect ${deviceFile}`,
      render: `manifold render ${deviceFile}`,
      preview: `manifold preview ${deviceFile}`,
    },
    dependencies: {
      '@shamanicarts/manifold': '^0.1.0',
    },
  };

  await writeFile(join(dir, deviceFile), deviceCode);
  if (!existsSync(join(dir, 'package.json'))) {
    await writeFile(join(dir, 'package.json'), JSON.stringify(pkgJson, null, 2) + '\n');
  }
  console.log(`Scaffolded ${isInst ? 'instrument' : 'effect'} in ${dir}:`);
  console.log(`  - ${deviceFile}`);
  console.log(`  - package.json`);
  console.log(
    `\nNext:\n  npx manifold inspect ${join(dir, deviceFile)}\n  npx manifold render ${join(dir, deviceFile)} --compare cutoff=300:8000\n  npx manifold preview ${join(dir, deviceFile)}`,
  );
  return 0;
}
