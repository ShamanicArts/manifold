// Single compositional UI runtime shared by Browser (mountProjectView) and
// Native Rust (crates/manifold-ui / manifold-native-gui).
//
// Higher-level House widgets (chordPads, performanceDeck, channelStrip,
// transportBar, macroBar, drumPads, lfoView, transferPlot, modMatrix,
// masterSection) are composed ONCE here out of the portable leaf primitives
// (group, row, column, grid, tabs, parameter, button, meter, label, curve,
// adsr, eq, scope, spectrum, vectorscope, loudness, spatial-panner, step-grid,
// keyboard). Neither renderer duplicates their composition or domain logic.

const DEGREE_PALETTES = Object.freeze(['cyan', 'amber', 'violet', 'green', 'pink', 'blue', 'red']);
const KEY_CAPS = Object.freeze(['Q', 'W', 'E', 'R', 'T', 'Y', 'U']);

const NOTE_NAMES_SHARP = Object.freeze([
  'C',
  'C#',
  'D',
  'D#',
  'E',
  'F',
  'F#',
  'G',
  'G#',
  'A',
  'A#',
  'B',
]);
const NOTE_NAMES_FLAT = Object.freeze([
  'C',
  'Db',
  'D',
  'Eb',
  'E',
  'F',
  'Gb',
  'G',
  'Ab',
  'A',
  'Bb',
  'B',
]);

const FLAT_ROOTS = new Set([1, 3, 5, 8, 10]);

const SCALES = Object.freeze({
  major: Object.freeze([0, 2, 4, 5, 7, 9, 11]),
  minor: Object.freeze([0, 2, 3, 5, 7, 8, 10]),
  dorian: Object.freeze([0, 2, 3, 5, 7, 9, 10]),
  phrygian: Object.freeze([0, 1, 3, 5, 7, 8, 10]),
  lydian: Object.freeze([0, 2, 4, 6, 7, 9, 11]),
  mixolydian: Object.freeze([0, 2, 4, 5, 7, 9, 10]),
  locrian: Object.freeze([0, 1, 3, 5, 6, 8, 10]),
  harmonicMinor: Object.freeze([0, 2, 3, 5, 7, 8, 11]),
  melodicMinor: Object.freeze([0, 2, 3, 5, 7, 9, 11]),
  pentatonicMinor: Object.freeze([0, 3, 5, 7, 10]),
  pentatonicMajor: Object.freeze([0, 2, 4, 7, 9]),
});

const SCALE_LABELS = Object.freeze({
  major: 'Major',
  minor: 'Natural Minor',
  dorian: 'Dorian',
  phrygian: 'Phrygian',
  lydian: 'Lydian',
  mixolydian: 'Mixolydian',
  locrian: 'Locrian',
  harmonicMinor: 'Harmonic Minor',
  melodicMinor: 'Melodic Minor',
  pentatonicMinor: 'Minor Pentatonic',
  pentatonicMajor: 'Major Pentatonic',
});

const SCALE_ALIASES = Object.freeze({
  'natural-minor': 'minor',
  naturalminor: 'minor',
  aeolian: 'minor',
  ionian: 'major',
  'harmonic-minor': 'harmonicMinor',
  harmonicminor: 'harmonicMinor',
  'melodic-minor': 'melodicMinor',
  melodicminor: 'melodicMinor',
  'minor-pentatonic': 'pentatonicMinor',
  'pentatonic-minor': 'pentatonicMinor',
  minorpentatonic: 'pentatonicMinor',
  'major-pentatonic': 'pentatonicMajor',
  'pentatonic-major': 'pentatonicMajor',
  majorpentatonic: 'pentatonicMajor',
});

const CHORD_SET_ALIASES = Object.freeze({
  'dub-9ths': 'dub9',
  dub9ths: 'dub9',
  'classic-7ths': 'sevenths',
  classic7ths: 'sevenths',
  '7ths': 'sevenths',
  'extended-11ths': 'extended11',
  extended11ths: 'extended11',
  '11ths': 'extended11',
  'triads-sus': 'triads',
  triadssus: 'triads',
});

const CHORD_SET_LABELS = Object.freeze({
  dub9: 'Dub 9ths',
  sevenths: 'Classic 7ths',
  extended11: 'Extended 11ths',
  triads: 'Triads',
});

export function normalizeScaleId(scale = 'minor') {
  if (!scale) return 'minor';
  if (SCALES[scale]) return scale;
  const k = String(scale).trim().toLowerCase().replaceAll('_', '-');
  return SCALE_ALIASES[k] ?? (SCALES[k] ? k : 'minor');
}

export function normalizeChordSetId(chordSet = 'dub9') {
  if (!chordSet) return 'dub9';
  const raw = String(chordSet).trim();
  if (CHORD_SET_LABELS[raw]) return raw;
  const k = raw.toLowerCase().replaceAll('_', '-');
  return CHORD_SET_ALIASES[k] ?? (CHORD_SET_LABELS[k] ? k : 'dub9');
}

export function parseRootPitchClass(root = 'C') {
  if (typeof root === 'number' && Number.isFinite(root)) return ((Math.round(root) % 12) + 12) % 12;
  const s = String(root ?? 'C').trim();
  const sharpIdx = NOTE_NAMES_SHARP.indexOf(s);
  if (sharpIdx >= 0) return sharpIdx;
  const flatIdx = NOTE_NAMES_FLAT.indexOf(s);
  if (flatIdx >= 0) return flatIdx;
  const upper = s.toUpperCase();
  const map = {
    C: 0,
    'C#': 1,
    DB: 1,
    D: 2,
    'D#': 3,
    EB: 3,
    E: 4,
    F: 5,
    'F#': 6,
    GB: 6,
    G: 7,
    'G#': 8,
    AB: 8,
    A: 9,
    'A#': 10,
    BB: 10,
    B: 11,
  };
  return map[upper] ?? 0;
}

function classifyChord(intervals, chordSet) {
  const has = (st) => intervals.includes(st);
  const minor3 = has(3);
  const major3 = has(4);
  const dim5 = has(6) && !has(7);
  const aug5 = has(8) && !has(7);
  const min7 = has(10);
  const maj7 = has(11);
  const has9 = has(14);
  const has11 = has(17);

  if (chordSet === 'triads') {
    if (minor3 && dim5) return { suffix: 'dim', quality: 'dim' };
    if (major3 && aug5) return { suffix: 'aug', quality: 'aug' };
    if (minor3) return { suffix: 'm', quality: 'min' };
    if (major3) return { suffix: '', quality: 'maj' };
    return { suffix: 'sus', quality: 'sus' };
  }
  if (minor3 && dim5) {
    return min7 ? { suffix: 'm7b5', quality: 'dim' } : { suffix: 'dim', quality: 'dim' };
  }
  if (minor3) {
    if (has11 && min7) return { suffix: 'm11', quality: 'min' };
    if (has9 && min7) return { suffix: 'm9', quality: 'min' };
    if (maj7) return { suffix: 'mMaj7', quality: 'min' };
    if (min7) return { suffix: 'm7', quality: 'min' };
    return { suffix: 'm', quality: 'min' };
  }
  if (major3) {
    if (has11 && maj7) return { suffix: 'maj11', quality: 'maj' };
    if (has9 && maj7) return { suffix: 'maj9', quality: 'maj' };
    if (has9 && min7) return { suffix: '9', quality: 'maj' };
    if (maj7) return { suffix: 'maj7', quality: 'maj' };
    if (min7) return { suffix: '7', quality: 'maj' };
    return { suffix: '', quality: 'maj' };
  }
  return { suffix: 'sus4', quality: 'sus' };
}

const ROMAN_UPPER = Object.freeze(['I', 'II', 'III', 'IV', 'V', 'VI', 'VII']);
const ROMAN_LOWER = Object.freeze(['i', 'ii', 'iii', 'iv', 'v', 'vi', 'vii']);

/**
 * Compute diatonic chord pads ONCE in the shared compositional runtime.
 * Consumed directly by `composeChordPads()` so Web and Native render identical pads.
 */
export function buildDiatonicChordPads({
  root = 'C',
  scale = 'minor',
  chordSet = 'dub9',
  octave = 3,
} = {}) {
  const rootPc = parseRootPitchClass(root);
  const scaleId = normalizeScaleId(scale);
  const setId = normalizeChordSetId(chordSet);
  const intervals = SCALES[scaleId] ?? SCALES.minor;
  const preferFlats =
    FLAT_ROOTS.has(rootPc) ||
    scaleId === 'minor' ||
    scaleId === 'dorian' ||
    scaleId === 'phrygian' ||
    scaleId === 'harmonicMinor' ||
    scaleId === 'pentatonicMinor';
  const names = preferFlats ? NOTE_NAMES_FLAT : NOTE_NAMES_SHARP;
  const baseMidi = (Math.max(1, Math.min(6, Math.round(octave))) + 1) * 12 + rootPc;

  const degSteps =
    setId === 'triads'
      ? [0, 2, 4]
      : setId === 'sevenths'
        ? [0, 2, 4, 6]
        : setId === 'extended11'
          ? [0, 2, 4, 6, 8, 10]
          : [0, 2, 4, 6, 8];

  const count = intervals.length;
  return intervals.map((rootSemi, degIdx) => {
    const chordRootMidi = baseMidi + rootSemi;
    const pc = chordRootMidi % 12;
    const midiNotes = [];
    const relIntervals = [];
    for (const step of degSteps) {
      const targetDeg = degIdx + step;
      const octWrap = Math.floor(targetDeg / count);
      const semi = intervals[targetDeg % count] + octWrap * 12 - rootSemi;
      const note = Math.max(24, Math.min(108, chordRootMidi + semi));
      if (!midiNotes.includes(note)) {
        midiNotes.push(note);
        relIntervals.push(semi);
      }
    }
    const { suffix, quality } = classifyChord(relIntervals, setId);
    const roman =
      quality === 'min' || quality === 'dim'
        ? `${ROMAN_LOWER[degIdx % 7]}${quality === 'dim' ? '°' : ''}`
        : ROMAN_UPPER[degIdx % 7];
    return {
      index: degIdx,
      name: `${names[pc]}${suffix}`,
      degree: roman,
      keyCap: KEY_CAPS[degIdx] ?? String(degIdx + 1),
      palette: DEGREE_PALETTES[degIdx % DEGREE_PALETTES.length],
      notes: midiNotes,
      noteNames: midiNotes.map((n) => names[n % 12]).join(' '),
    };
  });
}

/**
 * Compose Chord Pads purely from portable leaf primitives (`column` + `row` + `grid` of MIDI `button`s).
 * Zero platform-specific chord theory in Web or Rust.
 */
export function composeChordPads(ui, options = {}) {
  const {
    id = 'chord-pads',
    root = 'C',
    scale = 'minor',
    chordSet = 'dub9',
    octave = 3,
    group,
    label,
    palette,
    style,
    padHeight = 58,
    rootControl,
    scaleControl,
    chordSetControl,
  } = options;

  const scaleId = normalizeScaleId(scale);
  const setId = normalizeChordSetId(chordSet);
  const rootPc = parseRootPitchClass(root);
  const rootName = (FLAT_ROOTS.has(rootPc) ? NOTE_NAMES_FLAT : NOTE_NAMES_SHARP)[rootPc];
  const pads = buildDiatonicChordPads({ root: rootPc, scale: scaleId, chordSet: setId, octave });

  const emitBody = (inner) => {
    const headerControls = [];
    if (rootControl) headerControls.push(['root', rootControl]);
    if (scaleControl) headerControls.push(['scale', scaleControl]);
    if (chordSetControl) headerControls.push(['chordSet', chordSetControl]);

    if (headerControls.length > 0) {
      inner.row(
        (r) => {
          for (const [, ctrl] of headerControls) r.control(ctrl);
        },
        { id: `${id}-controls`, gap: 6 },
      );
    } else {
      inner.label(
        `${label ? `${label} · ` : ''}${rootName} ${SCALE_LABELS[scaleId] ?? scaleId} · ${CHORD_SET_LABELS[setId] ?? setId} · Keys Q–${pads.at(-1)?.keyCap ?? 'U'}`,
        { id: `${id}-meta`, fontSize: 11 },
      );
    }

    inner.grid(
      (g) => {
        for (const pad of pads) {
          g.button({
            id: `${id}-pad-${pad.index}`,
            label: pad.name,
            sublabel: pad.degree,
            badge: pad.keyCap,
            hint: pad.noteNames,
            palette: pad.palette,
            notes: pad.notes,
            velocity: 108,
            height: padHeight,
          });
        }
      },
      { id: `${id}-grid`, columns: pads.length, gap: 6 },
    );
  };

  if (group) {
    ui.group(group, emitBody, { id, span: 'full', palette, style });
  } else {
    ui.column(emitBody, { id, gap: 6, style });
  }
}

/**
 * Compose a 2-tab Performance Deck (Keyboard + Chord Pads) from portable `tabs`, `keyboard`, and `chordPads`.
 */
export function composePerformanceDeck(ui, options = {}) {
  const {
    id = 'performance-deck',
    group = 'Performance Deck',
    palette = 'cyan',
    defaultTab = 'chords',
    root = 'C',
    scale = 'minor',
    chordSet = 'dub9',
    octave = 3,
    firstNote = 48,
    noteCount = 25,
    scaleMode = 'tint',
    style,
    rootControl,
    scaleControl,
    chordSetControl,
  } = options;

  const emitTabs = (inner) => {
    inner.tabs(
      [
        {
          id: 'chords',
          label: 'Chord Pads',
          build: (t) =>
            composeChordPads(t, {
              id: `${id}-chords`,
              root,
              scale,
              chordSet,
              octave,
              rootControl,
              scaleControl,
              chordSetControl,
            }),
        },
        {
          id: 'keys',
          label: 'Keyboard',
          build: (t) =>
            t.keyboard({
              id: `${id}-keys`,
              firstNote,
              noteCount,
              root,
              scale: normalizeScaleId(scale),
              scaleMode,
            }),
        },
      ],
      { id: `${id}-tabs`, defaultTab, palette },
    );
  };

  if (group) {
    ui.group(group, emitTabs, { id, span: 'full', palette, style });
  } else {
    emitTabs(ui);
  }
}

/**
 * Compose a DAW Channel Strip out of `group` / `column`, `knob`, `slider`, `toggle` (M/S/R), `fader`, and `meter`.
 */
export function composeChannelStrip(ui, options = {}) {
  const {
    id = 'channel-strip',
    name = 'CH 1',
    palette = 'cyan',
    gain,
    pan,
    mute,
    solo,
    record,
    sends = [],
    meter,
    style,
  } = options;

  ui.group(
    name,
    (g) => {
      if (sends.length > 0) {
        g.column(
          (c) => {
            for (const s of sends) c.control(s, { palette });
          },
          { id: `${id}-sends`, gap: 4 },
        );
      }
      if (pan) {
        g.row((r) => r.knob(pan, { palette }), { id: `${id}-pan-row`, align: 'center' });
      }
      const switches = [
        mute ? ['M', mute, 'amber'] : null,
        solo ? ['S', solo, 'cyan'] : null,
        record ? ['R', record, 'red'] : null,
      ].filter(Boolean);
      if (switches.length > 0) {
        g.grid(
          (sw) => {
            for (const [lbl, ctrl, pal] of switches) {
              sw.toggle(ctrl, { label: lbl, palette: pal });
            }
          },
          { id: `${id}-msr`, columns: switches.length, gap: 4 },
        );
      }
      g.row(
        (r) => {
          if (gain) r.fader(gain, { palette });
          if (meter) r.meter({ control: meter, orientation: 'vertical', palette, height: 148 });
        },
        { id: `${id}-fader-row`, gap: 6, align: 'center' },
      );
    },
    { id, palette, style },
  );
}

/**
 * Compose a DAW Transport Bar out of a `row` of `button`s, BPM `numberbox`, and status `label`.
 */
export function composeTransportBar(ui, options = {}) {
  const { id = 'transport', group, play, stop, record, loop, bpm, status, style } = options;
  const build = (inner) => {
    inner.row(
      (r) => {
        if (play) r.toggle(play, { label: 'Play', palette: 'green' });
        if (stop) r.button({ control: stop, label: 'Stop', value: 1, palette: 'red' });
        if (record) r.toggle(record, { label: 'Rec', palette: 'red' });
        if (loop) r.toggle(loop, { label: 'Loop', palette: 'amber' });
        if (bpm) r.numberbox(bpm, { palette: 'cyan' });
        if (status) r.label(status, { id: `${id}-status`, fontSize: 11 });
      },
      { id: `${id}-row`, gap: 6, align: 'center' },
    );
  };
  if (group) ui.group(group, build, { id, span: 'full', style });
  else build(ui);
}

/**
 * Compose a Macro Bar out of a `grid` of rotary `knob` controls.
 */
export function composeMacroBar(ui, controls = [], options = {}) {
  const { id = 'macros', group = 'Macros', palette = 'violet', style } = options;
  const cols = Math.max(1, Math.min(8, options.columns ?? controls.length));
  const build = (inner) => {
    inner.grid(
      (g) => {
        controls.forEach((entry, i) => {
          const ctrl = entry?.control ?? entry;
          const pal = entry?.palette ?? DEGREE_PALETTES[i % DEGREE_PALETTES.length];
          g.knob(ctrl, { palette: pal, ...(entry?.label ? { label: entry.label } : {}) });
        });
      },
      { id: `${id}-grid`, columns: cols, gap: 8 },
    );
  };
  if (group) ui.group(group, build, { id, span: 'full', palette, style });
  else build(ui);
}

/**
 * Compose a Drum Pad Grid out of a `grid` of MIDI `button` pads.
 */
export function composeDrumPads(ui, pads = [], options = {}) {
  const {
    id = 'drum-pads',
    group = 'Drum Pads',
    columns = 4,
    palette = 'amber',
    padHeight = 52,
    style,
  } = options;
  const build = (inner) => {
    inner.grid(
      (g) => {
        pads.forEach((pad, idx) => {
          const note = pad.note ?? 36 + idx;
          g.button({
            id: `${id}-pad-${idx}`,
            label: pad.label ?? `Pad ${idx + 1}`,
            sublabel: pad.sublabel ?? `N${note}`,
            badge: pad.badge ?? String(idx + 1),
            palette: pad.palette ?? DEGREE_PALETTES[idx % DEGREE_PALETTES.length],
            notes: Array.isArray(pad.notes) ? pad.notes : [note],
            velocity: pad.velocity ?? 112,
            height: padHeight,
          });
        });
      },
      { id: `${id}-grid`, columns, gap: 6 },
    );
  };
  if (group) ui.group(group, build, { id, palette, style });
  else build(ui);
}

/**
 * Compose an LFO visualizer + controls out of a portable `curve` + `row` of controls.
 */
export function composeLfoView(ui, options = {}) {
  const {
    id = 'lfo',
    group = 'LFO',
    shape = 'sine',
    rate,
    depth,
    shapeControl,
    palette = 'violet',
    height = 76,
    style,
  } = options;

  const pts = [];
  const N = 64;
  for (let i = 0; i <= N; i++) {
    const t = i / N;
    const p = (t * 2) % 1;
    let y = 0.5;
    switch (shape) {
      case 'triangle':
        y = p < 0.25 ? 0.5 + p * 2 : p < 0.75 ? 1.5 - p * 2 : p * 2 - 1.5;
        break;
      case 'saw':
        y = 1 - p;
        break;
      case 'square':
        y = p < 0.5 ? 0.9 : 0.1;
        break;
      default:
        y = 0.5 + 0.42 * Math.sin(t * Math.PI * 4);
    }
    pts.push([Number(t.toFixed(4)), Number(Math.max(0.05, Math.min(0.95, y)).toFixed(4))]);
  }

  const build = (inner) => {
    inner.curve({ id: `${id}-curve`, points: pts, height, palette });
    const ctrls = [rate, depth, shapeControl].filter(Boolean);
    if (ctrls.length > 0) {
      inner.column(
        (c) => {
          for (const ctrl of ctrls) c.control(ctrl, { palette });
        },
        { id: `${id}-controls`, gap: 5 },
      );
    }
  };
  if (group) ui.group(group, build, { id, palette, style });
  else build(ui);
}

/**
 * Compose a Waveshaper Transfer Curve + controls out of a portable `curve` + controls.
 */
export function composeTransferPlot(ui, options = {}) {
  const {
    id = 'transfer',
    group = 'Shaper',
    driveValue = 2.0,
    drive,
    mix,
    palette = 'amber',
    height = 84,
    style,
  } = options;

  const pts = [];
  const N = 64;
  const g = Math.max(0.25, Number(driveValue) || 1);
  for (let i = 0; i <= N; i++) {
    const t = i / N;
    const x = t * 2 - 1;
    const y = Math.tanh(x * g) / Math.tanh(g);
    pts.push([Number(t.toFixed(4)), Number((0.5 + y * 0.44).toFixed(4))]);
  }

  const build = (inner) => {
    inner.curve({ id: `${id}-curve`, points: pts, height, palette });
    const ctrls = [drive, mix].filter(Boolean);
    if (ctrls.length > 0) {
      inner.column(
        (c) => {
          for (const ctrl of ctrls) c.control(ctrl, { palette });
        },
        { id: `${id}-controls`, gap: 5 },
      );
    }
  };
  if (group) ui.group(group, build, { id, palette, style });
  else build(ui);
}

/**
 * Compose a Modulation Matrix out of a `column` of `row`s (labels + bipolar depth sliders).
 */
export function composeModMatrix(ui, rows = [], options = {}) {
  const { id = 'mod-matrix', group = 'Mod Matrix', palette = 'pink', style } = options;
  const build = (inner) => {
    for (let i = 0; i < rows.length; i++) {
      const row = rows[i];
      inner.row(
        (r) => {
          r.label(`${row.source ?? 'Src'} → ${row.target ?? 'Dest'}`, {
            id: `${id}-lbl-${i}`,
            fontSize: 11,
          });
          if (row.amount) r.control(row.amount, { palette: row.palette ?? palette });
        },
        { id: `${id}-row-${i}`, gap: 8, align: 'center', weights: [0.42, 0.58] },
      );
    }
  };
  if (group) ui.group(group, build, { id, palette, style });
  else build(ui);
}

/**
 * Compose a Track-by-Scene Clip Launcher grid from portable `grid` + `button` leaves.
 */
export function composeClipLauncher(ui, options = {}) {
  const {
    id = 'clip-launcher',
    group = 'Clip Launcher',
    palette = 'cyan',
    tracks = [
      { id: 't1', name: 'Layer 1', palette: 'cyan' },
      { id: 't2', name: 'Layer 2', palette: 'amber' },
      { id: 't3', name: 'Layer 3', palette: 'violet' },
      { id: 't4', name: 'Layer 4', palette: 'green' },
    ],
    scenes = [
      { id: 's1', name: 'Scene 1' },
      { id: 's2', name: 'Scene 2' },
    ],
    style,
  } = options;
  const cols = Math.max(1, tracks.length);
  const build = (inner) => {
    inner.grid(
      (g) => {
        for (let s = 0; s < scenes.length; s++) {
          const sc = scenes[s];
          for (let t = 0; t < tracks.length; t++) {
            const tr = tracks[t];
            const clip = sc.clips?.[t];
            g.button({
              id: `${id}-s${s}-t${t}`,
              label: clip?.name ?? `${tr.name ?? `T${t + 1}`} · ${sc.name ?? `S${s + 1}`}`,
              sublabel: sc.name ?? `S${s + 1}`,
              palette: clip?.palette ?? tr.palette ?? palette,
              ...(clip?.control ? { control: clip.control, value: clip.value ?? 1 } : {}),
              height: 40,
            });
          }
        }
      },
      { id: `${id}-grid`, columns: cols, gap: 5 },
    );
  };
  if (group) ui.group(group, build, { id, palette, style });
  else build(ui);
}

/**
 * Compose an Isomorphic Scale-Locked Harmonic Note Grid from portable `grid` + MIDI `button` pads.
 */
export function composeHarmonicGrid(ui, options = {}) {
  const {
    id = 'harmonic-grid',
    group = 'Harmonic Grid',
    palette = 'cyan',
    cols = 8,
    rows = 3,
    root = 'C',
    scale = 'minor',
    octave = 3,
    velocity = 104,
    style,
  } = options;
  const rootPc = parseRootPitchClass(root);
  const scaleDef = MUSIC_SCALES[normalizeScaleId(scale)] ?? MUSIC_SCALES.minor;
  const iv = scaleDef.intervals;
  const baseMidi = (octave + 1) * 12 + rootPc;
  const noteNames = ['C', 'C#', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B'];
  const rowPals = ['cyan', 'violet', 'amber', 'green'];
  const build = (inner) => {
    inner.grid(
      (g) => {
        for (let r = rows - 1; r >= 0; r--) {
          for (let c = 0; c < cols; c++) {
            const deg = r * 3 + c;
            const octShift = Math.floor(deg / iv.length);
            const semi = iv[deg % iv.length] + octShift * 12;
            const midi = Math.max(0, Math.min(127, baseMidi + semi));
            const lbl = `${noteNames[midi % 12]}${Math.floor(midi / 12) - 1}`;
            g.button({
              id: `${id}-r${r}-c${c}`,
              label: lbl,
              notes: [midi],
              velocity,
              palette: deg % iv.length === 0 ? 'amber' : rowPals[r % rowPals.length] || palette,
              height: 36,
            });
          }
        }
      },
      { id: `${id}-grid`, columns: cols, gap: 4 },
    );
  };
  if (group) ui.group(group, build, { id, palette, span: 'full', style });
  else build(ui);
}

/**
 * Compose a horizontal Signal-Chain Module Strip from portable `row` + `group` + bypass controls.
 */
export function composeChainRack(ui, modules = [], options = {}) {
  const { id = 'chain-rack', group = 'Signal Chain', palette = 'blue', style } = options;
  const list = Array.isArray(modules) ? modules : [];
  const build = (inner) => {
    inner.row(
      (r) => {
        for (let i = 0; i < list.length; i++) {
          const m = list[i];
          r.group(
            m.name ?? `Stage ${i + 1}`,
            (g) => {
              if (m.subtitle) g.label(m.subtitle, { id: `${id}-sub-${i}`, fontSize: 10 });
              if (m.bypass) g.toggle(m.bypass, { palette: m.palette ?? palette });
              for (const c of m.controls ?? []) g.control(c, { palette: m.palette ?? palette });
            },
            { id: `${id}-mod-${i}`, palette: m.palette ?? palette },
          );
        }
      },
      { id: `${id}-row`, gap: 6 },
    );
  };
  if (group) ui.group(group, build, { id, palette, span: 'full', style });
  else build(ui);
}

/**
 * Compose a timed Parameter Automation Curve from portable `curve` + optional controls.
 */
export function composeAutomationCurve(ui, options = {}) {
  const {
    id = 'automation-curve',
    group = 'Automation',
    label = 'Automation',
    palette = 'amber',
    points = [
      [0, 0.2],
      [0.25, 0.78],
      [0.55, 0.42],
      [0.82, 0.9],
      [1, 0.2],
    ],
    height = 104,
    controls = [],
    style,
  } = options;
  const build = (inner) => {
    inner.curve({ id: `${id}-plot`, label, palette, points, height });
    for (const c of controls) inner.control(c, { palette });
  };
  if (group) ui.group(group, build, { id, palette, style });
  else build(ui);
}
