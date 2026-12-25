// @ts-self-types="./chord-pads.d.ts"
// Scale-aware Chord Pad Deck & switchable Performance Deck (Keyboard <-> Chord Pads).
// Zero external dependencies. Theme-reactive via resolveTheme() / onThemeChange().

import {
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';
import { mountDropdown } from './dropdown.js';
import { mountSegmented } from './widgets.js';
import { mountKeyboard } from './keyboard.js';

export const NOTE_NAMES = Object.freeze([
  'C',
  'C♯',
  'D',
  'E♭',
  'E',
  'F',
  'F♯',
  'G',
  'A♭',
  'A',
  'B♭',
  'B',
]);

export const MUSIC_SCALES = Object.freeze({
  minor: { label: 'Natural Minor', intervals: [0, 2, 3, 5, 7, 8, 10] },
  dorian: { label: 'Dorian', intervals: [0, 2, 3, 5, 7, 9, 10] },
  phrygian: { label: 'Phrygian', intervals: [0, 1, 3, 5, 7, 8, 10] },
  harmonicMinor: { label: 'Harmonic Minor', intervals: [0, 2, 3, 5, 7, 8, 11] },
  melodicMinor: { label: 'Melodic Minor', intervals: [0, 2, 3, 5, 7, 9, 11] },
  major: { label: 'Major (Ionian)', intervals: [0, 2, 4, 5, 7, 9, 11] },
  lydian: { label: 'Lydian', intervals: [0, 2, 4, 6, 7, 9, 11] },
  mixolydian: { label: 'Mixolydian', intervals: [0, 2, 4, 5, 7, 9, 10] },
  minorPentatonic: { label: 'Minor Pentatonic', intervals: [0, 3, 5, 7, 10] },
  hirajoshi: { label: 'Hirajoshi', intervals: [0, 2, 3, 7, 8] },
});

export const CHORD_SETS = Object.freeze({
  dub9: { label: 'Dub 9ths', tag: 'DUB 9THS', degrees: [0, 2, 6, 8] },
  sevenths: { label: 'Classic 7ths', tag: '7THS', degrees: [0, 2, 4, 6] },
  elevenths: { label: 'Extended 11ths', tag: 'EXT 11THS', degrees: [0, 2, 6, 8, 10] },
  triads: { label: 'Triads', tag: 'TRIADS', degrees: [0, 2, 4] },
  sus: { label: 'Sus / Open', tag: 'SUS / OPEN', degrees: [0, 3, 4, 6] },
  power: { label: 'Sub / Fifths', tag: 'POWER + OCT', degrees: [0, 4, 7] },
});

const DEGREE_PALETTES = ['cyan', 'amber', 'violet', 'green', 'pink', 'blue', 'red'];
const ROMAN_UPPER = ['I', 'II', 'III', 'IV', 'V', 'VI', 'VII'];
const ROMAN_LOWER = ['i', 'ii', 'iii', 'iv', 'v', 'vi', 'vii'];
const PAD_KEYS = ['q', 'w', 'e', 'r', 't', 'y', 'u'];

export function parseRootNote(root) {
  if (typeof root === 'number' && Number.isFinite(root)) {
    return ((Math.round(root) % 12) + 12) % 12;
  }
  if (typeof root === 'string') {
    const norm = root.trim().toUpperCase().replace('♯', '#').replace('♭', 'B');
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
    if (norm in map) return map[norm];
  }
  return 0;
}

function classifyChord(rootPc, notes, chordSetKey) {
  const pcs = [...new Set(notes.map((n) => (((n - rootPc) % 12) + 12) % 12))].sort((a, b) => a - b);
  const has = (i) => pcs.includes(i);
  const hasMin3 = has(3);
  const hasMaj3 = has(4);
  const hasDim5 = has(6) && !has(7);
  const hasAug5 = has(8) && !has(7);
  const hasMin7 = has(10);
  const hasMaj7 = has(11);
  const has9 = has(2);
  const hasFlat9 = has(1);
  const has11 = has(5);

  let quality = '';
  let isMinorLike = false;

  if (chordSetKey === 'power') {
    quality = has(7) ? '5' : hasDim5 ? '♭5' : 'oct';
  } else if (chordSetKey === 'sus' && !hasMin3 && !hasMaj3) {
    quality = has11 ? (hasMin7 ? '7sus4' : 'sus4') : has9 ? 'sus2' : 'sus';
  } else if (hasMin3 && hasDim5) {
    isMinorLike = true;
    quality = hasMin7 ? 'm7♭5' : 'dim';
  } else if (hasMin3) {
    isMinorLike = true;
    if (has11 && hasMin7) quality = 'm11';
    else if (has9 && hasMin7) quality = 'm9';
    else if (hasFlat9 && hasMin7) quality = 'm7♭9';
    else if (hasMaj7) quality = 'mMaj7';
    else if (hasMin7) quality = 'm7';
    else quality = 'm';
  } else if (hasMaj3) {
    if (hasAug5) quality = hasMaj7 ? 'maj7♯5' : 'aug';
    else if (has11 && hasMaj7) quality = 'maj11';
    else if (has9 && hasMaj7) quality = 'maj9';
    else if (has9 && hasMin7) quality = '9';
    else if (hasFlat9 && hasMin7) quality = '7♭9';
    else if (hasMaj7) quality = 'maj7';
    else if (hasMin7) quality = '7';
    else quality = '';
  } else {
    quality = has11 ? 'sus4' : has9 ? 'sus2' : '5';
  }

  return { quality, isMinorLike, isDim: hasMin3 && hasDim5 };
}

const SCALE_ALIASES = Object.freeze({
  'natural-minor': 'minor',
  aeolian: 'minor',
  'harmonic-minor': 'harmonicMinor',
  'melodic-minor': 'melodicMinor',
  'minor-pentatonic': 'minorPentatonic',
  pentatonic: 'minorPentatonic',
  ionian: 'major',
});

const CHORD_SET_ALIASES = Object.freeze({
  'dub-9ths': 'dub9',
  'classic-7ths': 'sevenths',
  '7ths': 'sevenths',
  'extended-11ths': 'elevenths',
  '11ths': 'elevenths',
});

function resolveScaleKey(scale) {
  if (!scale || typeof scale !== 'string') return 'minor';
  const t = scale.trim();
  if (MUSIC_SCALES[t]) return t;
  const lower = t.toLowerCase();
  return MUSIC_SCALES[lower] ? lower : (SCALE_ALIASES[lower] ?? 'minor');
}

function resolveChordSetKey(chordSet) {
  if (!chordSet || typeof chordSet !== 'string') return 'dub9';
  const t = chordSet.trim();
  if (CHORD_SETS[t]) return t;
  const lower = t.toLowerCase();
  return CHORD_SETS[lower] ? lower : (CHORD_SET_ALIASES[lower] ?? 'dub9');
}

export function buildScaleChordPads({
  root = 0,
  scale = 'minor',
  chordSet = 'dub9',
  octave = 3,
} = {}) {
  const rootPc = parseRootNote(root);
  const scaleKey = resolveScaleKey(scale);
  const chordSetKey = resolveChordSetKey(chordSet);
  const scaleObj = MUSIC_SCALES[scaleKey] ?? MUSIC_SCALES.minor;
  const setObj = CHORD_SETS[chordSetKey] ?? CHORD_SETS.dub9;
  const intervals = scaleObj.intervals;
  const len = intervals.length;
  const baseMidi = 12 * (Math.max(1, Math.min(6, Math.round(octave))) + 1) + rootPc;

  const scaleMidi = (step) => {
    const oct = Math.floor(step / len);
    const idx = ((step % len) + len) % len;
    return baseMidi + oct * 12 + intervals[idx];
  };

  return intervals.map((_, degIdx) => {
    const rawNotes = [];
    for (const offset of setObj.degrees) {
      const m = scaleMidi(degIdx + offset);
      if (!rawNotes.includes(m)) rawNotes.push(m);
    }
    // Keep voicing compact and musical within ~1.5 octaves above the pad root
    const notes = rawNotes.map((n, i) => (i > 0 && n - rawNotes[0] > 19 ? n - 12 : n));
    const uniqueNotes = [...new Set(notes)].sort((a, b) => a - b);
    const chordRootPc = uniqueNotes[0] % 12;
    const { quality, isMinorLike, isDim } = classifyChord(chordRootPc, uniqueNotes, chordSet);
    const romanBase = isMinorLike ? ROMAN_LOWER[degIdx % 7] : ROMAN_UPPER[degIdx % 7];
    const roman = isDim ? `${romanBase}°` : romanBase;
    const name = `${NOTE_NAMES[chordRootPc]}${quality}`;
    const noteNames = uniqueNotes.map((n) => NOTE_NAMES[n % 12]);
    return {
      index: degIdx,
      roman,
      name,
      notes: uniqueNotes,
      noteNames,
      tag: setObj.tag,
      key: PAD_KEYS[degIdx] ?? '',
      palette: DEGREE_PALETTES[degIdx % DEGREE_PALETTES.length],
    };
  });
}

function makeMidiEmitter(spec) {
  const onNoteOn =
    typeof spec.onNoteOn === 'function'
      ? spec.onNoteOn
      : spec.player && typeof spec.player.sendMidi === 'function'
        ? (note, velocity) =>
            spec.player.sendMidi('midi', { type: 'noteOn', note, velocity: velocity / 127 })
        : typeof spec.request === 'function'
          ? (note, velocity) =>
              spec.request({
                operation: 'event.send',
                origin: 'retained',
                event: { type: 'note-on', note, velocity, owner: 'chord-pads' },
              })
          : () => {};
  const onNoteOff =
    typeof spec.onNoteOff === 'function'
      ? spec.onNoteOff
      : spec.player && typeof spec.player.sendMidi === 'function'
        ? (note) => spec.player.sendMidi('midi', { type: 'noteOff', note, velocity: 0 })
        : typeof spec.request === 'function'
          ? (note) =>
              spec.request({
                operation: 'event.send',
                origin: 'retained',
                event: { type: 'note-off', note, owner: 'chord-pads' },
              })
          : () => {};
  return { onNoteOn, onNoteOff };
}

export function mountChordPads(element, spec = {}) {
  const state = {
    root: parseRootNote(spec.root ?? 0),
    scale: resolveScaleKey(spec.scale),
    chordSet: resolveChordSetKey(spec.chordSet),
    octave: Math.max(1, Math.min(5, Math.round(spec.octave ?? 3))),
    velocity: Math.max(1, Math.min(127, Math.round(spec.velocity ?? 104))),
    globalKeys: spec.globalKeys !== false,
    showToolbar: spec.showToolbar !== false,
  };

  const { onNoteOn, onNoteOff } = makeMidiEmitter(spec);
  const activeNotes = new Map(); // midiNote -> refcount
  const activePads = new Map(); // sourceId -> { pad, el, notes }
  let pads = [];
  let padButtons = [];
  let dropdowns = [];

  element.classList.add('mf-chord-deck');
  const toolbarEl = document.createElement('div');
  toolbarEl.className = 'mf-chord-toolbar';
  const gridEl = document.createElement('div');
  gridEl.className = 'mf-chord-grid';
  const hintEl = document.createElement('div');
  hintEl.className = 'mf-chord-hint';
  element.replaceChildren(...(state.showToolbar ? [toolbarEl, gridEl, hintEl] : [gridEl, hintEl]));

  function pressNotes(notes) {
    for (const note of notes) {
      const count = activeNotes.get(note) ?? 0;
      activeNotes.set(note, count + 1);
      if (count === 0) Promise.resolve(onNoteOn(note, state.velocity)).catch(() => {});
    }
  }

  function releaseNotes(notes) {
    for (const note of notes) {
      const count = activeNotes.get(note) ?? 0;
      if (count <= 1) {
        activeNotes.delete(note);
        Promise.resolve(onNoteOff(note)).catch(() => {});
      } else {
        activeNotes.set(note, count - 1);
      }
    }
  }

  function triggerPad(sourceId, padIndex) {
    if (activePads.has(sourceId)) return;
    const pad = pads[padIndex];
    const btn = padButtons[padIndex];
    if (!pad || !btn) return;
    activePads.set(sourceId, { pad, btn, notes: pad.notes });
    btn.classList.add('is-active');
    pressNotes(pad.notes);
    spec.onChordOn?.(pad, pad.notes);
  }

  function releasePad(sourceId) {
    const entry = activePads.get(sourceId);
    if (!entry) return;
    activePads.delete(sourceId);
    // Only clear active highlight if no other source holds the same pad button
    const stillHeld = [...activePads.values()].some((v) => v.btn === entry.btn);
    if (!stillHeld) entry.btn.classList.remove('is-active');
    releaseNotes(entry.notes);
    spec.onChordOff?.(entry.pad, entry.notes);
  }

  function releaseAll() {
    for (const sourceId of [...activePads.keys()]) releasePad(sourceId);
    for (const note of [...activeNotes.keys()]) {
      activeNotes.delete(note);
      Promise.resolve(onNoteOff(note)).catch(() => {});
    }
  }

  function paintPadColors() {
    const theme = resolveTheme(element);
    const isLight = theme.mode === 'light';
    padButtons.forEach((btn, idx) => {
      const pad = pads[idx];
      if (!pad) return;
      const pair = resolvePalettePair(theme, pad.palette);
      const col = pair.colour;
      btn.style.setProperty('--pad-accent', col);
      btn.style.setProperty('--pad-bg', withAlpha(col, isLight ? 0.13 : 0.16));
      btn.style.setProperty('--pad-bg-active', withAlpha(col, isLight ? 0.3 : 0.34));
      btn.style.setProperty('--pad-border', withAlpha(col, isLight ? 0.55 : 0.65));
    });
  }

  function rebuildPads() {
    releaseAll();
    pads = buildScaleChordPads(state);
    padButtons = [];
    gridEl.style?.setProperty?.('--pad-cols', String(pads.length));
    gridEl.replaceChildren();

    pads.forEach((pad, idx) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'mf-chord-pad';
      btn.dataset.padIndex = String(idx);
      btn.setAttribute('aria-label', `${pad.roman} ${pad.name}`);

      const top = document.createElement('div');
      top.className = 'mf-chord-pad-top';
      const roman = document.createElement('span');
      roman.className = 'mf-chord-pad-roman';
      roman.textContent = pad.roman;
      const cap = document.createElement('kbd');
      cap.className = 'mf-chord-pad-key';
      cap.textContent = pad.key ? pad.key.toUpperCase() : String(idx + 1);
      top.append(roman, cap);

      const title = document.createElement('div');
      title.className = 'mf-chord-pad-name';
      title.textContent = pad.name;

      const notesEl = document.createElement('div');
      notesEl.className = 'mf-chord-pad-notes';
      notesEl.textContent = pad.noteNames.join(' · ');

      const tag = document.createElement('div');
      tag.className = 'mf-chord-pad-tag';
      tag.textContent = pad.tag;

      btn.append(top, title, notesEl, tag);
      btn.style.touchAction = 'none';
      btn.style.userSelect = 'none';
      btn.style.webkitUserSelect = 'none';
      btn.style.webkitTouchCallout = 'none';

      btn.onpointerdown = (ev) => {
        ev.preventDefault();
        btn.setPointerCapture(ev.pointerId);
        triggerPad(`ptr:${ev.pointerId}`, idx);
      };
      const onUp = (ev) => releasePad(`ptr:${ev.pointerId}`);
      btn.onpointerup = onUp;
      btn.onpointercancel = onUp;
      btn.onlostpointercapture = onUp;

      gridEl.append(btn);
      padButtons.push(btn);
    });

    paintPadColors();
    const keySpan = pads
      .map((p) => (p.key ? p.key.toUpperCase() : ''))
      .filter(Boolean)
      .join(' ');
    hintEl.textContent = `${NOTE_NAMES[state.root]} ${MUSIC_SCALES[state.scale].label} · ${CHORD_SETS[state.chordSet].label} · Hold pad or keys ${keySpan} (or 1–${pads.length})`;
  }

  function rebuildToolbar() {
    for (const d of dropdowns) d.destroy?.();
    dropdowns = [];
    if (!state.showToolbar) return;
    toolbarEl.replaceChildren();

    const addPicker = (label, options, value, width, onChange) => {
      const slot = document.createElement('div');
      slot.className = 'mf-chord-picker';
      slot.style.width = width;
      toolbarEl.append(slot);
      const dd = mountDropdown(slot, { label, options, value, onChange });
      dropdowns.push(dd);
      return dd;
    };

    addPicker(
      'Root',
      NOTE_NAMES.map((n, i) => ({ value: String(i), label: n })),
      String(state.root),
      '96px',
      (v) => {
        state.root = parseRootNote(Number(v));
        rebuildPads();
        spec.onScaleChange?.({ ...state });
      },
    );
    addPicker(
      'Scale',
      Object.entries(MUSIC_SCALES).map(([k, s]) => ({ value: k, label: s.label })),
      state.scale,
      '188px',
      (v) => {
        state.scale = v;
        rebuildPads();
        spec.onScaleChange?.({ ...state });
      },
    );
    addPicker(
      'Chord Set',
      Object.entries(CHORD_SETS).map(([k, s]) => ({ value: k, label: s.label })),
      state.chordSet,
      '166px',
      (v) => {
        state.chordSet = v;
        rebuildPads();
        spec.onScaleChange?.({ ...state });
      },
    );
    addPicker(
      'Oct',
      [2, 3, 4].map((o) => ({ value: String(o), label: `C${o}` })),
      String(state.octave),
      '90px',
      (v) => {
        state.octave = Number(v);
        rebuildPads();
        spec.onScaleChange?.({ ...state });
      },
    );
  }

  const isTextTarget = (t) =>
    Boolean(t && ['INPUT', 'TEXTAREA', 'SELECT'].includes(String(t.tagName ?? '').toUpperCase()));

  const onKeyDown = (ev) => {
    if (!state.globalKeys || ev.ctrlKey || ev.metaKey || ev.altKey || ev.repeat) return;
    if (isTextTarget(ev.target)) return;
    if (element.offsetParent === null) return; // hidden (e.g. inactive tab)
    const k = ev.key.toLowerCase();
    let idx = PAD_KEYS.indexOf(k);
    if (idx < 0 && /^[1-7]$/.test(k)) idx = Number(k) - 1;
    if (idx >= 0 && idx < pads.length) {
      ev.preventDefault();
      triggerPad(`key:${ev.code}`, idx);
    }
  };
  const onKeyUp = (ev) => releasePad(`key:${ev.code}`);

  window.addEventListener('keydown', onKeyDown);
  window.addEventListener('keyup', onKeyUp);
  window.addEventListener('blur', releaseAll);
  const unsubTheme = onThemeChange(() => paintPadColors());

  rebuildToolbar();
  rebuildPads();

  return finishMount(
    {
      setScale(next = {}) {
        if (next.root !== undefined) state.root = parseRootNote(next.root);
        if (next.scale && MUSIC_SCALES[next.scale]) state.scale = next.scale;
        if (next.chordSet && CHORD_SETS[next.chordSet]) state.chordSet = next.chordSet;
        if (next.octave !== undefined)
          state.octave = Math.max(1, Math.min(5, Math.round(next.octave)));
        rebuildToolbar();
        rebuildPads();
      },
      getPads() {
        return pads.map((p) => ({ ...p, notes: [...p.notes] }));
      },
      releaseAll,
      destroy() {
        releaseAll();
        unsubTheme();
        for (const d of dropdowns) d.destroy?.();
        window.removeEventListener('keydown', onKeyDown);
        window.removeEventListener('keyup', onKeyUp);
        window.removeEventListener('blur', releaseAll);
        element.replaceChildren();
      },
    },
    spec,
  );
}

// ── Switchable Performance Deck (Keyboard <-> Chord Pads, shared scale state) ─

export function mountPerformanceDeck(element, spec = {}) {
  let mode = spec.mode === 'pads' ? 'pads' : 'keyboard';
  const scaleState = {
    root: parseRootNote(spec.root ?? 0),
    scale: spec.scale && MUSIC_SCALES[spec.scale] ? spec.scale : 'minor',
    chordSet: spec.chordSet && CHORD_SETS[spec.chordSet] ? spec.chordSet : 'dub9',
    octave: Math.max(1, Math.min(5, Math.round(spec.octave ?? 3))),
    scaleMode: spec.scaleMode ?? 'highlight',
  };

  element.classList.add('mf-perf-deck');
  const head = document.createElement('div');
  head.className = 'mf-perf-head';
  const leftHead = document.createElement('div');
  leftHead.className = 'mf-perf-title';
  const titleSpan = document.createElement('span');
  titleSpan.className = 'mf-label';
  titleSpan.textContent = spec.title ?? 'PERFORMANCE DECK';
  const metaSpan = document.createElement('span');
  metaSpan.className = 'mf-perf-meta';
  leftHead.append(titleSpan, metaSpan);

  const rightHead = document.createElement('div');
  rightHead.className = 'mf-perf-controls';
  const foldSlot = document.createElement('div');
  foldSlot.style.width = '148px';
  const segSlot = document.createElement('div');
  segSlot.style.width = '204px';
  rightHead.append(foldSlot, segSlot);
  head.append(leftHead, rightHead);

  const kbHost = document.createElement('div');
  kbHost.className = 'mf-perf-pane';
  const kbInner = document.createElement('div');
  kbHost.append(kbInner);

  const padsHost = document.createElement('div');
  padsHost.className = 'mf-perf-pane';

  element.replaceChildren(head, kbHost, padsHost);

  const { onNoteOn, onNoteOff } = makeMidiEmitter(spec);
  const kbRequest = (req) => {
    const ev = req?.event;
    if (!ev) return;
    if (ev.type === 'note-on') return onNoteOn(ev.note, ev.velocity ?? 100);
    if (ev.type === 'note-off') return onNoteOff(ev.note);
    if (ev.type === 'panic') {
      chordHandle.releaseAll();
      spec.onPanic?.();
    }
  };

  const kbHandle = mountKeyboard(
    kbInner,
    {
      id: spec.id ?? 'perf-keyboard',
      firstNote: spec.firstNote ?? 12 * (scaleState.octave + 1),
      noteCount: spec.noteCount ?? 25,
      root: scaleState.root,
      scale: scaleState.scale,
      scaleMode: scaleState.scaleMode,
      globalKeys: spec.globalKeys !== false,
    },
    kbRequest,
  );

  const chordHandle = mountChordPads(padsHost, {
    ...spec,
    ...scaleState,
    onScaleChange(next) {
      scaleState.root = next.root;
      scaleState.scale = next.scale;
      scaleState.chordSet = next.chordSet;
      scaleState.octave = next.octave;
      kbHandle.setOctave?.(scaleState.octave);
      kbHandle.setScale?.({
        root: scaleState.root,
        scale: scaleState.scale,
        scaleMode: scaleState.scaleMode,
      });
      updateMeta();
      spec.onScaleChange?.({ ...scaleState });
    },
  });

  const foldSeg = mountSegmented(foldSlot, {
    options: [
      { value: 'highlight', label: 'Tint' },
      { value: 'fold', label: 'Fold' },
      { value: 'off', label: 'All' },
    ],
    value: scaleState.scaleMode,
    onChange(v) {
      scaleState.scaleMode = v;
      kbHandle.setScale?.({
        root: scaleState.root,
        scale: scaleState.scale,
        scaleMode: v,
      });
      updateMeta();
    },
  });

  const modeSeg = mountSegmented(segSlot, {
    options: [
      { value: 'keyboard', label: 'Keyboard' },
      { value: 'pads', label: 'Chord Pads' },
    ],
    value: mode,
    onChange(v) {
      setMode(v);
      spec.onModeChange?.(v);
    },
  });

  function updateMeta() {
    const scaleLabel = MUSIC_SCALES[scaleState.scale]?.label ?? 'Minor';
    metaSpan.textContent =
      mode === 'pads'
        ? `${NOTE_NAMES[scaleState.root]} ${scaleLabel} · ${CHORD_SETS[scaleState.chordSet]?.label}`
        : `${NOTE_NAMES[scaleState.root]} ${scaleLabel} · ${scaleState.scaleMode === 'fold' ? 'Folded to scale' : scaleState.scaleMode === 'highlight' ? 'Scale tinted' : 'Chromatic'}`;
  }

  function setMode(next) {
    mode = next === 'pads' ? 'pads' : 'keyboard';
    kbHost.style.display = mode === 'keyboard' ? '' : 'none';
    padsHost.style.display = mode === 'pads' ? '' : 'none';
    foldSlot.style.display = mode === 'keyboard' ? '' : 'none';
    if (mode === 'keyboard') chordHandle.releaseAll();
    updateMeta();
  }

  setMode(mode);

  return finishMount(
    {
      setMode(next) {
        setMode(next);
        modeSeg.setValue?.(mode);
      },
      setScale(next = {}) {
        if (next.scaleMode) {
          scaleState.scaleMode = next.scaleMode;
          foldSeg.setValue?.(next.scaleMode);
        }
        chordHandle.setScale(next);
        kbHandle.setScale?.({
          root: next.root ?? scaleState.root,
          scale: next.scale ?? scaleState.scale,
          scaleMode: next.scaleMode ?? scaleState.scaleMode,
        });
        updateMeta();
      },
      sync(notes = []) {
        kbHandle.sync(notes);
      },
      releaseAll() {
        chordHandle.releaseAll();
      },
      destroy() {
        foldSeg.destroy?.();
        modeSeg.destroy?.();
        kbHandle.destroy?.();
        chordHandle.destroy?.();
        element.replaceChildren();
      },
    },
    spec,
  );
}
