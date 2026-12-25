// @ts-self-types="./workflow-widgets.d.ts"
// Musical & Workflow Surface Widgets for Manifold UI Web:
// - mountPianoRoll  : Compact interactive MIDI piano roll + velocity stem lane
// - mountPatchbay   : Modular Eurorack jack-cable patchbay with draped bezier cables
// - mountPresetBar  : Commercial plugin preset bar (prev/next, searchable drawer, A/B, undo/redo)
// Zero external dependencies. Theme-reactive via getTheme() / subscribeTheme().

import {
  applyTheme,
  listThemes,
  mixHex,
  observeResize,
  onThemeChange,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';
import { bindDialogFocus, getSharedAnnouncer } from './a11y.js';
import { widgetEditor } from './widget-editor.js';
import { enableTouchSurface } from './touch-drag.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const IS_BLACK = [false, true, false, true, false, false, true, false, true, false, true, false];
const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];

function noteLabel(midi) {
  const name = NOTE_NAMES[((midi % 12) + 12) % 12];
  const oct = Math.floor(midi / 12) - 1;
  return `${name}${oct}`;
}

function setupCanvas(element, widthHint, heightHint) {
  if (heightHint && !element.style.height) {
    element.style.height = `${heightHint}px`;
  }
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);
  const measure = () => {
    const rect = canvas.getBoundingClientRect?.() ?? { width: 0, height: 0 };
    return {
      width: Math.max(120, Math.round(rect.width || element.clientWidth || widthHint)),
      height: Math.max(80, Math.round(rect.height || element.clientHeight || heightHint)),
    };
  };
  return { canvas, measure };
}

function resolvePaletteColour(theme, key, fallback) {
  if (!key) return fallback;
  if (key.startsWith('#') || key.startsWith('rgb')) return key;
  return theme.palette?.[key]?.colour ?? fallback;
}

// ── 1. Compact Interactive MIDI Piano Roll + Velocity Lane ───────────────────

const DEFAULT_NOTES = [
  { id: 'n1', note: 60, start: 0, duration: 0.75, velocity: 0.86 },
  { id: 'n2', note: 64, start: 0.5, duration: 0.75, velocity: 0.74 },
  { id: 'n3', note: 67, start: 1.0, duration: 1.0, velocity: 0.9 },
  { id: 'n4', note: 71, start: 1.5, duration: 0.5, velocity: 0.68 },
  { id: 'n5', note: 69, start: 2.0, duration: 0.75, velocity: 0.82 },
  { id: 'n6', note: 64, start: 2.5, duration: 0.5, velocity: 0.65 },
  { id: 'n7', note: 62, start: 3.0, duration: 1.0, velocity: 0.78 },
  { id: 'n8', note: 60, start: 4.0, duration: 0.5, velocity: 0.92 },
  { id: 'n9', note: 67, start: 4.5, duration: 0.75, velocity: 0.76 },
  { id: 'n10', note: 72, start: 5.0, duration: 1.0, velocity: 0.88 },
  { id: 'n11', note: 71, start: 6.0, duration: 0.5, velocity: 0.7 },
  { id: 'n12', note: 67, start: 6.5, duration: 0.75, velocity: 0.8 },
  { id: 'n13', note: 64, start: 7.0, duration: 0.75, velocity: 0.72 },
];

export function mountPianoRoll(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 540, spec.height ?? 240);
  const bars = Math.max(1, Number(spec.bars ?? 2));
  const beatsPerBar = Math.max(1, Number(spec.beatsPerBar ?? 4));
  const totalBeats = bars * beatsPerBar;
  let subdivisions = Math.max(1, Number(spec.subdivisions ?? 4));
  const lowNote = clamp(Math.round(spec.lowNote ?? 55), 0, 115);
  const highNote = clamp(Math.round(spec.highNote ?? 74), lowNote + 6, 127);
  const rowCount = highNote - lowNote + 1;
  let playhead = Number(spec.playhead ?? -1);
  let nextId = 100;
  let notes = (spec.notes ?? DEFAULT_NOTES).map((n, i) => ({
    id: n.id ?? `note-${i + 1}`,
    note: clamp(Math.round(n.note), lowNote, highNote),
    start: clamp(Number(n.start ?? 0), 0, totalBeats - 0.25),
    duration: clamp(Number(n.duration ?? 0.5), 0.25, totalBeats),
    velocity: clamp(Number(n.velocity ?? 0.8), 0.05, 1),
  }));
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const onAudition = typeof spec.onAudition === 'function' ? spec.onAudition : () => {};

  const KEY_W = 38;
  const HEADER_H = 18;
  let drag = null;
  let selectedId = null;
  let hoverNoteId = null;

  canvas.tabIndex = 0;
  canvas.setAttribute('role', 'application');
  canvas.setAttribute('aria-roledescription', 'piano roll');
  canvas.setAttribute('aria-label', `${spec.title ?? 'MIDI'} piano roll`);

  function sortedNotes() {
    return [...notes].sort((a, b) => a.start - b.start || a.note - b.note);
  }
  function syncPianoAria(announce = false) {
    const sel = notes.find((n) => n.id === selectedId) ?? sortedNotes()[0] ?? null;
    const text = sel
      ? `${noteLabel(sel.note)} at beat ${sel.start.toFixed(2)}, length ${sel.duration.toFixed(2)}, velocity ${Math.round(sel.velocity * 100)}% (${notes.length} notes)`
      : `Empty piano roll, press Insert to add a note`;
    canvas.setAttribute('aria-valuetext', text);
    if (announce) getSharedAnnouncer(element).announce(text);
  }
  syncPianoAria(false);

  function emit() {
    onChange(notes.map((n) => ({ ...n })));
  }

  function layout(w, h) {
    const velH = Math.max(42, Math.min(64, Math.round(h * 0.24)));
    const gridX = KEY_W;
    const gridY = HEADER_H;
    const gridW = Math.max(60, w - gridX - 4);
    const gridH = Math.max(60, h - HEADER_H - velH - 6);
    const velY = gridY + gridH + 6;
    const rowH = gridH / rowCount;
    const pxPerBeat = gridW / totalBeats;
    return { w, h, gridX, gridY, gridW, gridH, velY, velH, rowH, pxPerBeat };
  }

  function snapBeat(b) {
    const step = 1 / subdivisions;
    return Math.round(b / step) * step;
  }

  function noteRect(n, lay) {
    const x = lay.gridX + n.start * lay.pxPerBeat;
    const w = Math.max(8, n.duration * lay.pxPerBeat);
    const rowIdx = highNote - n.note;
    const y = lay.gridY + rowIdx * lay.rowH;
    return { x, y, w, h: lay.rowH };
  }

  function hitTestNote(px, py, lay) {
    for (let i = notes.length - 1; i >= 0; i--) {
      const n = notes[i];
      const r = noteRect(n, lay);
      if (px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h) {
        const edge = px >= r.x + Math.max(6, r.w - 8);
        return { note: n, edge };
      }
    }
    return null;
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const lay = layout(w, h);
    const isLight = theme.mode === 'light';
    const noteColour = resolvePaletteColour(theme, spec.palette, theme.accent);
    const wellBg = theme.surfaces.well;
    const blackRowBg = isLight ? mixHex(wellBg, '#000000', 0.06) : mixHex(wellBg, '#000000', 0.24);

    // Outer background
    ctx.fillStyle = wellBg;
    ctx.fillRect(0, 0, w, h);

    // Top bar ruler
    ctx.fillStyle = theme.surfaces.panelAlt;
    ctx.fillRect(0, 0, w, HEADER_H);
    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, HEADER_H - 0.5);
    ctx.lineTo(w, HEADER_H - 0.5);
    ctx.stroke();

    ctx.font = `700 9px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.fillText('MIDI', 6, HEADER_H / 2 + 0.5);

    for (let bar = 0; bar < bars; bar++) {
      const bx = lay.gridX + bar * beatsPerBar * lay.pxPerBeat;
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
      ctx.fillText(`BAR ${bar + 1}`, bx + 4, HEADER_H / 2 + 0.5);
    }

    // Horizontal pitch rows & piano key sidebar
    for (let i = 0; i < rowCount; i++) {
      const midi = highNote - i;
      const y = lay.gridY + i * lay.rowH;
      const isBlack = IS_BLACK[((midi % 12) + 12) % 12];
      const isC = midi % 12 === 0;

      // Grid lane tint
      ctx.fillStyle = isBlack ? blackRowBg : wellBg;
      ctx.fillRect(lay.gridX, y, lay.gridW, lay.rowH);
      ctx.strokeStyle = isC ? withAlpha(theme.surfaces.borderStrong, 0.7) : theme.surfaces.grid;
      ctx.beginPath();
      ctx.moveTo(lay.gridX, y + lay.rowH);
      ctx.lineTo(lay.gridX + lay.gridW, y + lay.rowH);
      ctx.stroke();

      // Piano sidebar key
      ctx.fillStyle = isBlack ? (isLight ? '#3b4048' : '#0a0d13') : isLight ? '#f2eee6' : '#262f40';
      ctx.fillRect(0, y, KEY_W - 1, lay.rowH - 0.5);
      if (isBlack) {
        ctx.fillStyle = isLight ? '#23272e' : '#05070b';
        ctx.fillRect(0, y + 0.5, KEY_W * 0.62, lay.rowH - 1.5);
      }
      if (isC || lay.rowH >= 13) {
        ctx.fillStyle = isBlack
          ? isLight
            ? '#d9dce2'
            : '#808fa8'
          : isLight
            ? '#2c313a'
            : '#cbd5e1';
        ctx.font = `${isC ? 700 : 500} ${Math.min(9.5, Math.max(7.5, lay.rowH - 2))}px ${theme.typography.mono}`;
        ctx.textAlign = 'right';
        ctx.fillText(noteLabel(midi), KEY_W - 4, y + lay.rowH * 0.54);
        ctx.textAlign = 'left';
      }
    }

    // Sidebar divider
    ctx.strokeStyle = theme.surfaces.borderStrong;
    ctx.beginPath();
    ctx.moveTo(KEY_W - 0.5, HEADER_H);
    ctx.lineTo(KEY_W - 0.5, h);
    ctx.stroke();

    // Vertical beat & subdivision lines (extending through velocity lane)
    const totalSteps = totalBeats * subdivisions;
    for (let s = 0; s <= totalSteps; s++) {
      const beat = s / subdivisions;
      const x = Math.round(lay.gridX + beat * lay.pxPerBeat) + 0.5;
      const isBar = s % (beatsPerBar * subdivisions) === 0;
      const isBeat = s % subdivisions === 0;
      ctx.strokeStyle = isBar
        ? withAlpha(theme.surfaces.borderStrong, 0.95)
        : isBeat
          ? withAlpha(theme.surfaces.border, 0.85)
          : withAlpha(theme.surfaces.grid, 0.55);
      ctx.lineWidth = isBar ? 1.2 : 1;
      ctx.beginPath();
      ctx.moveTo(x, lay.gridY);
      ctx.lineTo(x, lay.gridY + lay.gridH);
      ctx.moveTo(x, lay.velY);
      ctx.lineTo(x, lay.velY + lay.velH);
      ctx.stroke();
    }

    // Velocity lane header & backdrop
    ctx.fillStyle = theme.surfaces.panelAlt;
    ctx.fillRect(0, lay.velY - 6, w, 6);
    ctx.fillStyle = mixHex(wellBg, theme.surfaces.panel, 0.35);
    ctx.fillRect(lay.gridX, lay.velY, lay.gridW, lay.velH);
    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, lay.velY - 0.5);
    ctx.lineTo(w, lay.velY - 0.5);
    ctx.stroke();

    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.font = `700 8.5px ${theme.typography.mono}`;
    ctx.fillText('VEL', 8, lay.velY + 12);

    // Draw MIDI notes + velocity stems
    for (const n of notes) {
      const r = noteRect(n, lay);
      const isPlaying = playhead >= n.start && playhead < n.start + n.duration;
      const isSelected = n.id === selectedId || n.id === hoverNoteId;
      const velT = clamp(n.velocity, 0.05, 1);
      const bodyFill = isPlaying
        ? mixHex(noteColour, '#ffffff', isLight ? 0.1 : 0.35)
        : mixHex(theme.surfaces.control, noteColour, 0.42 + velT * 0.58);

      // Note block
      ctx.fillStyle = bodyFill;
      ctx.beginPath();
      ctx.roundRect(r.x + 1, r.y + 1, Math.max(4, r.w - 2), Math.max(4, r.h - 2), 2);
      ctx.fill();

      // Inner velocity bar along bottom edge of note
      ctx.fillStyle = withAlpha('#ffffff', isLight ? 0.45 : 0.32);
      ctx.fillRect(r.x + 2, r.y + r.h - 3, Math.max(2, (r.w - 4) * velT), 1.5);

      ctx.strokeStyle = isSelected ? (isLight ? '#111827' : '#ffffff') : withAlpha(noteColour, 0.9);
      ctx.lineWidth = isSelected ? 1.4 : 0.9;
      ctx.stroke();

      // Right resize handle cue
      if (r.w >= 18) {
        ctx.fillStyle = withAlpha(isLight ? '#111827' : '#ffffff', 0.35);
        ctx.fillRect(r.x + r.w - 4, r.y + 3, 1.5, Math.max(2, r.h - 6));
      }

      // Velocity stem in lower lane
      const sx = Math.round(r.x + 3) + 0.5;
      const stemTop = lay.velY + lay.velH - 4 - velT * (lay.velH - 12);
      const stemBot = lay.velY + lay.velH - 3;
      ctx.strokeStyle = isPlaying || isSelected ? noteColour : withAlpha(noteColour, 0.78);
      ctx.lineWidth = isSelected ? 2.4 : 1.8;
      ctx.beginPath();
      ctx.moveTo(sx, stemBot);
      ctx.lineTo(sx, stemTop);
      ctx.stroke();

      ctx.fillStyle = isPlaying ? '#ffffff' : noteColour;
      ctx.beginPath();
      ctx.arc(sx, stemTop, isSelected ? 3.5 : 2.7, 0, Math.PI * 2);
      ctx.fill();
    }

    // Playhead cursor
    if (playhead >= 0 && playhead <= totalBeats) {
      const px = lay.gridX + playhead * lay.pxPerBeat;
      ctx.strokeStyle = theme.status.warn;
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(px, HEADER_H);
      ctx.lineTo(px, h);
      ctx.stroke();
      ctx.fillStyle = theme.status.warn;
      ctx.beginPath();
      ctx.moveTo(px - 4.5, HEADER_H - 7);
      ctx.lineTo(px + 4.5, HEADER_H - 7);
      ctx.lineTo(px, HEADER_H);
      ctx.closePath();
      ctx.fill();
    }

    // Outer frame border
    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  function pointerCoords(e) {
    const rect = canvas.getBoundingClientRect();
    return { x: e.clientX - rect.left, y: e.clientY - rect.top };
  }

  let prPointerId = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0 && e.button !== 2)
      return;
    e.preventDefault();
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);

    // Click piano sidebar to audition pitch
    if (p.x < KEY_W && p.y >= lay.gridY && p.y <= lay.gridY + lay.gridH) {
      const midi = clamp(highNote - Math.floor((p.y - lay.gridY) / lay.rowH), lowNote, highNote);
      onAudition(midi, 0.85);
      return;
    }

    // Velocity lane edit
    if (p.x >= lay.gridX && p.y >= lay.velY) {
      prPointerId = e.pointerId;
      try {
        canvas.setPointerCapture?.(e.pointerId);
      } catch {}
      const editVel = (pt) => {
        const beat = (pt.x - lay.gridX) / lay.pxPerBeat;
        const vel = clamp(1 - (pt.y - (lay.velY + 8)) / Math.max(10, lay.velH - 12), 0.05, 1);
        let best = null;
        let bestDist = 0.6;
        for (const n of notes) {
          const d = Math.abs(n.start - beat);
          if (d < bestDist) {
            bestDist = d;
            best = n;
          }
        }
        if (best) {
          best.velocity = Math.round(vel * 100) / 100;
          selectedId = best.id;
          draw();
          emit();
        }
      };
      drag = { mode: 'vel', editVel };
      editVel(p);
      return;
    }

    if (p.x < lay.gridX || p.y < lay.gridY || p.y > lay.gridY + lay.gridH) return;

    const hit = hitTestNote(p.x, p.y, lay);
    if (hit && e.button === 2) {
      notes = notes.filter((n) => n.id !== hit.note.id);
      if (selectedId === hit.note.id) selectedId = null;
      draw();
      emit();
      return;
    }

    prPointerId = e.pointerId;
    try {
      canvas.setPointerCapture?.(e.pointerId);
    } catch {}
    if (hit) {
      selectedId = hit.note.id;
      onAudition(hit.note.note, hit.note.velocity);
      drag = {
        mode: hit.edge ? 'resize' : 'move',
        note: hit.note,
        startX: p.x,
        origStart: hit.note.start,
        origDur: hit.note.duration,
        origMidi: hit.note.note,
      };
      draw();
      return;
    }

    // Create new note
    const beat = clamp(snapBeat((p.x - lay.gridX) / lay.pxPerBeat), 0, totalBeats - 0.25);
    const midi = clamp(highNote - Math.floor((p.y - lay.gridY) / lay.rowH), lowNote, highNote);
    const created = {
      id: `n-${nextId++}`,
      note: midi,
      start: beat,
      duration: Math.min((1 / subdivisions) * 2, totalBeats - beat),
      velocity: 0.82,
    };
    notes.push(created);
    selectedId = created.id;
    onAudition(midi, created.velocity);
    drag = {
      mode: 'resize',
      note: created,
      startX: p.x,
      origStart: created.start,
      origDur: created.duration,
      origMidi: created.note,
    };
    draw();
    emit();
  });

  canvas.addEventListener('pointermove', (e) => {
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);
    if (!drag) {
      const hit = hitTestNote(p.x, p.y, lay);
      const nextHover = hit?.note.id ?? null;
      canvas.style.cursor = hit
        ? hit.edge
          ? 'ew-resize'
          : 'grab'
        : p.y >= lay.velY
          ? 'ns-resize'
          : 'crosshair';
      if (nextHover !== hoverNoteId) {
        hoverNoteId = nextHover;
        draw();
      }
      return;
    }
    if (prPointerId !== null && e.pointerId !== prPointerId) return;
    e.preventDefault();
    if (drag.mode === 'vel') {
      drag.editVel(p);
      return;
    }
    if (drag.mode === 'resize') {
      const endBeat = clamp(
        snapBeat((p.x - lay.gridX) / lay.pxPerBeat),
        drag.note.start + 1 / subdivisions,
        totalBeats,
      );
      drag.note.duration = Math.max(1 / subdivisions, endBeat - drag.note.start);
      draw();
      emit();
    } else if (drag.mode === 'move') {
      const dBeats = (p.x - drag.startX) / lay.pxPerBeat;
      drag.note.start = clamp(
        snapBeat(drag.origStart + dBeats),
        0,
        totalBeats - drag.note.duration,
      );
      const nextMidi = clamp(
        highNote - Math.floor((p.y - lay.gridY) / lay.rowH),
        lowNote,
        highNote,
      );
      if (nextMidi !== drag.note.note) {
        drag.note.note = nextMidi;
        onAudition(nextMidi, drag.note.velocity);
      }
      draw();
      emit();
    }
  });

  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => {
      if (prPointerId !== null && e.pointerId !== prPointerId) return;
      drag = null;
      prPointerId = null;
      syncPianoAria(false);
    });
  }

  canvas.addEventListener('keydown', (e) => {
    const ordered = sortedNotes();
    if (e.key === 'Insert') {
      e.preventDefault();
      const ref = notes.find((n) => n.id === selectedId) ?? ordered[ordered.length - 1];
      const start = ref
        ? clamp(snapBeat(ref.start + ref.duration), 0, totalBeats - 1 / subdivisions)
        : 0;
      const midi = ref ? ref.note : clamp(60, lowNote, highNote);
      const created = {
        id: `n-${nextId++}`,
        note: midi,
        start,
        duration: Math.min((1 / subdivisions) * 2, totalBeats - start),
        velocity: 0.82,
      };
      notes.push(created);
      selectedId = created.id;
      onAudition(created.note, created.velocity);
      draw();
      syncPianoAria(true);
      emit();
      return;
    }
    if (!ordered.length) return;
    let curIdx = ordered.findIndex((n) => n.id === selectedId);
    if (curIdx < 0) {
      curIdx = 0;
      selectedId = ordered[0].id;
    }
    if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      const next = ordered[(curIdx + (e.key === ']' ? 1 : ordered.length - 1)) % ordered.length];
      selectedId = next.id;
      onAudition(next.note, next.velocity);
      draw();
      syncPianoAria(true);
      return;
    }
    const sel = ordered[curIdx];
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      onAudition(sel.note, sel.velocity);
      syncPianoAria(true);
      return;
    }
    if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      notes = notes.filter((n) => n.id !== sel.id);
      const rem = sortedNotes();
      selectedId = rem[Math.min(curIdx, rem.length - 1)]?.id ?? null;
      draw();
      syncPianoAria(true);
      emit();
      return;
    }
    let changed = false;
    const step = 1 / subdivisions;
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      const semi = e.shiftKey ? 12 : 1;
      const nextMidi = clamp(sel.note + (e.key === 'ArrowUp' ? semi : -semi), lowNote, highNote);
      if (nextMidi !== sel.note) {
        sel.note = nextMidi;
        onAudition(sel.note, sel.velocity);
        changed = true;
      }
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      sel.start = clamp(
        snapBeat(sel.start + (e.key === 'ArrowRight' ? step : -step)),
        0,
        totalBeats - sel.duration,
      );
      changed = true;
    } else if (e.key === '+' || e.key === '=') {
      sel.duration = clamp(sel.duration + step, step, totalBeats - sel.start);
      changed = true;
    } else if (e.key === '-' || e.key === '_') {
      sel.duration = clamp(sel.duration - step, step, totalBeats - sel.start);
      changed = true;
    } else if (e.key === 'v' || e.key === 'V') {
      sel.velocity = clamp(
        Math.round((sel.velocity + (e.key === 'V' ? -0.05 : 0.05)) * 100) / 100,
        0.05,
        1,
      );
      changed = true;
    }
    if (!changed) return;
    e.preventDefault();
    draw();
    syncPianoAria(true);
    emit();
  });
  canvas.addEventListener('dblclick', (e) => {
    const { width: w, height: h } = measure();
    const lay = layout(w, h);
    const p = pointerCoords(e);
    const hit = hitTestNote(p.x, p.y, lay);
    if (hit) {
      notes = notes.filter((n) => n.id !== hit.note.id);
      if (selectedId === hit.note.id) selectedId = null;
      draw();
      emit();
    }
  });
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setNotes(next) {
        notes = (next ?? []).map((n, i) => ({
          id: n.id ?? `note-${i + 1}`,
          note: clamp(Math.round(n.note), lowNote, highNote),
          start: clamp(Number(n.start ?? 0), 0, totalBeats - 0.25),
          duration: clamp(Number(n.duration ?? 0.5), 0.25, totalBeats),
          velocity: clamp(Number(n.velocity ?? 0.8), 0.05, 1),
        }));
        draw();
      },
      getNotes: () => notes.map((n) => ({ ...n })),
      setPlayhead(beat) {
        playhead = Number(beat);
        draw();
      },
      setSnap(div) {
        subdivisions = clamp(Math.round(div), 1, 8);
        draw();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}

// ── 2. Modular Eurorack Jack-Cable Patchbay ──────────────────────────────────

const DEFAULT_JACKS = [
  // Row 1: Outputs
  { id: 'vco-out', label: 'VCO', group: 'SOURCES', direction: 'out', signal: 'audio' },
  { id: 'sub-out', label: 'SUB', group: 'SOURCES', direction: 'out', signal: 'audio' },
  { id: 'noise-out', label: 'NOISE', group: 'SOURCES', direction: 'out', signal: 'audio' },
  { id: 'lfo-out', label: 'LFO 1', group: 'MOD', direction: 'out', signal: 'cv' },
  { id: 'env-out', label: 'ENV 2', group: 'MOD', direction: 'out', signal: 'cv' },
  { id: 'clk-out', label: 'CLK', group: 'SYNC', direction: 'out', signal: 'clock' },
  // Row 2: Inputs
  { id: 'vcf-in', label: 'VCF IN', group: 'FILTER', direction: 'in', signal: 'audio' },
  { id: 'vcf-fm', label: 'FM CV', group: 'FILTER', direction: 'in', signal: 'cv' },
  { id: 'fold-in', label: 'FOLD', group: 'SHAPER', direction: 'in', signal: 'cv' },
  { id: 'vca-cv', label: 'VCA CV', group: 'AMP', direction: 'in', signal: 'cv' },
  { id: 'dly-in', label: 'DLY IN', group: 'FX', direction: 'in', signal: 'audio' },
  { id: 'trig-in', label: 'TRIG', group: 'SYNC', direction: 'in', signal: 'gate' },
];

const DEFAULT_CONNECTIONS = [
  { from: 'vco-out', to: 'vcf-in', colour: 'cyan' },
  { from: 'lfo-out', to: 'vcf-fm', colour: 'violet' },
  { from: 'env-out', to: 'vca-cv', colour: 'amber' },
  { from: 'clk-out', to: 'trig-in', colour: 'green' },
];

function signalColour(theme, signal) {
  switch (signal) {
    case 'audio':
      return theme.palette?.cyan?.colour ?? theme.accent;
    case 'cv':
      return theme.palette?.violet?.colour ?? theme.accentAlt;
    case 'gate':
      return theme.palette?.amber?.colour ?? theme.status.warn;
    case 'clock':
      return theme.palette?.green?.colour ?? theme.status.live;
    default:
      return theme.accent;
  }
}

export function mountPatchbay(element, spec = {}) {
  const editor = widgetEditor(element, spec.editor, `${spec.title ?? 'Modular'} cables`);
  const { canvas, measure } = setupCanvas(element, spec.width ?? 460, spec.height ?? 195);
  const jacks = (spec.jacks ?? DEFAULT_JACKS).map((j) => ({
    id: j.id,
    label: j.label ?? j.id,
    group: j.group ?? '',
    direction: j.direction === 'out' ? 'out' : 'in',
    signal: j.signal ?? 'cv',
    x: j.x,
    y: j.y,
  }));
  let connections = (spec.connections ?? DEFAULT_CONNECTIONS).map((c) => ({ ...c }));
  let levels = {};
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  let dragCable = null;
  let hoverJackId = null;
  let focusedJackIdx = 0;
  let pendingFromId = null;

  canvas.tabIndex = 0;
  canvas.setAttribute('role', 'application');
  canvas.setAttribute('aria-roledescription', 'modular patchbay');
  canvas.setAttribute('aria-label', `${spec.title ?? 'Modular'} patchbay`);

  function describeJack(j) {
    if (!j) return `${jacks.length} jacks`;
    const attached = connections
      .filter((c) => c.from === j.id || c.to === j.id)
      .map((c) => {
        const otherId = c.from === j.id ? c.to : c.from;
        return jacks.find((x) => x.id === otherId)?.label ?? otherId;
      });
    const pending = pendingFromId === j.id ? ', patching source selected' : '';
    const connText = attached.length ? `, patched to ${attached.join(', ')}` : ', unpatched';
    return `${j.label} ${j.direction === 'out' ? 'output' : 'input'} (${j.signal})${connText}${pending}`;
  }
  function syncPatchAria(announce = false) {
    focusedJackIdx = clamp(focusedJackIdx, 0, Math.max(0, jacks.length - 1));
    const j = jacks[focusedJackIdx];
    const text = describeJack(j);
    canvas.setAttribute('aria-valuetext', text);
    if (announce) getSharedAnnouncer(element).announce(text);
  }
  syncPatchAria(false);

  let syncCable = () => {};
  function patch(from, to) {
    const paletteBySignal = { audio: 'cyan', cv: 'violet', gate: 'amber', clock: 'green' };
    connections = connections.filter((c) => c.to !== to.id);
    connections.push({
      from: from.id,
      to: to.id,
      colour: paletteBySignal[from.signal] ?? 'cyan',
    });
  }

  if (spec.editor) {
    const outputs = jacks.filter((jack) => jack.direction === 'out');
    const inputs = jacks.filter((jack) => jack.direction === 'in');
    const source = editor.field('select', 'Source');
    const destination = editor.field('select', 'Destination');
    const option = (j) => [j.id, [j.group, j.label, `(${j.signal})`].filter(Boolean).join(' ')];
    editor.options(source, outputs.map(option));
    editor.options(destination, inputs.map(option));
    const current = () => connections.find((c) => c.to === destination.value);
    const connect = editor.button('Connect', () => {
      const from = outputs.find((j) => j.id === source.value);
      const to = inputs.find((j) => j.id === destination.value);
      if (!from || !to || current()?.from === from.id) return;
      patch(from, to);
      commitCable(to);
    });
    const disconnect = editor.button('Disconnect input', () => {
      const to = inputs.find((j) => j.id === destination.value);
      if (!to || !current()) return;
      connections = connections.filter((c) => c.to !== to.id);
      commitCable(to);
    });
    function commitCable(to) {
      pendingFromId = null;
      focusedJackIdx = jacks.indexOf(to);
      draw();
      emit();
    }
    syncCable = () => {
      const cable = current();
      const to = inputs.find((j) => j.id === destination.value);
      const from = outputs.find((j) => j.id === source.value);
      const occupant = outputs.find((j) => j.id === cable?.from);
      const active = document.activeElement;
      connect.disabled = !from || !to || cable?.from === source.value;
      disconnect.disabled = !to || !cable;
      connect.textContent = cable && !connect.disabled ? 'Replace cable' : 'Connect';
      editor.status.textContent =
        !from || !to
          ? 'Add at least one output and one input to patch a cable.'
          : cable
            ? `${to.label} receives ${occupant?.label ?? cable.from}.`
            : `${to.label} is disconnected.`;
      if (active === connect && connect.disabled && !disconnect.disabled) disconnect.focus();
      if (active === disconnect && disconnect.disabled && !connect.disabled) connect.focus();
    };
    editor.listen(source, 'change', syncCable);
    editor.listen(destination, 'change', syncCable);
    syncCable();
  }

  function emit() {
    syncCable();
    syncPatchAria(false);
    onChange(connections.map((c) => ({ ...c })));
  }

  function jackPositions(w, h) {
    const outs = jacks.filter((j) => j.direction === 'out');
    const ins = jacks.filter((j) => j.direction === 'in');
    const padX = 36;
    const usableW = Math.max(80, w - padX * 2);
    const outY = Math.round(h * 0.3);
    const inY = Math.round(h * 0.72);
    const map = new Map();
    outs.forEach((j, idx) => {
      const px =
        j.x !== undefined
          ? j.x * w
          : padX + (outs.length > 1 ? (idx / (outs.length - 1)) * usableW : usableW / 2);
      const py = j.y !== undefined ? j.y * h : outY;
      map.set(j.id, { ...j, px, py });
    });
    ins.forEach((j, idx) => {
      const px =
        j.x !== undefined
          ? j.x * w
          : padX + (ins.length > 1 ? (idx / (ins.length - 1)) * usableW : usableW / 2);
      const py = j.y !== undefined ? j.y * h : inY;
      map.set(j.id, { ...j, px, py });
    });
    return map;
  }

  function findJackAt(x, y, posMap) {
    for (const j of posMap.values()) {
      if (Math.hypot(x - j.px, y - j.py) <= 17) return j;
    }
    return null;
  }

  function drawCable(ctx, ax, ay, bx, by, colour, pulse = 0, dashed = false, panelW = 460) {
    const dx = bx - ax;
    const dist = Math.hypot(dx, by - ay);
    const nearlyVertical = Math.abs(dx) < 28;
    let c1x, c1y, c2x, c2y;
    if (nearlyVertical) {
      const bow = ax < panelW * 0.5 ? 20 : -20;
      c1x = ax + bow;
      c1y = ay + (by - ay) * 0.35;
      c2x = bx + bow;
      c2y = ay + (by - ay) * 0.72;
    } else {
      const sag = 20 + Math.min(68, dist * 0.2);
      c1x = ax + dx * 0.22;
      c1y = Math.max(ay, by) + sag * 0.56;
      c2x = ax + dx * 0.78;
      c2y = Math.max(ay, by) + sag * 0.56;
    }

    ctx.save();
    if (dashed) ctx.setLineDash([5, 4]);
    // Soft drop shadow
    ctx.strokeStyle = 'rgba(0,0,0,0.42)';
    ctx.lineWidth = 6;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(ax, ay + 3);
    ctx.bezierCurveTo(c1x, c1y + 4, c2x, c2y + 4, bx, by + 3);
    ctx.stroke();

    // Main jacket
    ctx.strokeStyle = colour;
    ctx.lineWidth = 3.8 + pulse * 1.1;
    ctx.beginPath();
    ctx.moveTo(ax, ay);
    ctx.bezierCurveTo(c1x, c1y, c2x, c2y, bx, by);
    ctx.stroke();

    // Subtle specular sheen along upper edge
    ctx.strokeStyle = withAlpha('#ffffff', 0.34 + pulse * 0.25);
    ctx.lineWidth = 1.1;
    ctx.beginPath();
    ctx.moveTo(ax, ay - 0.8);
    ctx.bezierCurveTo(c1x, c1y - 1.1, c2x, c2y - 1.1, bx, by - 0.8);
    ctx.stroke();

    // Plug caps at both ends
    for (const [px, py] of [
      [ax, ay],
      [bx, by],
    ]) {
      ctx.fillStyle = '#181c24';
      ctx.beginPath();
      ctx.arc(px, py, 5.2, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = colour;
      ctx.beginPath();
      ctx.arc(px, py, 3.1, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    // Subtle faceplate grid lines & row band labels
    ctx.strokeStyle = withAlpha(theme.surfaces.border, 0.5);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(10, Math.round(h * 0.51) + 0.5);
    ctx.lineTo(w - 10, Math.round(h * 0.51) + 0.5);
    ctx.stroke();

    ctx.font = `700 8.5px ${theme.typography.mono}`;
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.fillText('OUTPUTS (DRAG TO PATCH)', 10, 14);
    ctx.fillText('INPUTS (CLICK SOCKET TO UNPLUG)', 10, Math.round(h * 0.51) + 14);

    // Legend top-right
    const legend = [
      ['AUDIO', 'audio'],
      ['CV', 'cv'],
      ['GATE', 'gate'],
      ['CLK', 'clock'],
    ];
    let lx = w - 10;
    ctx.textAlign = 'right';
    for (let i = legend.length - 1; i >= 0; i--) {
      const [txt, sig] = legend[i];
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
      ctx.fillText(txt, lx, 14);
      const tw = ctx.measureText(txt).width;
      ctx.fillStyle = signalColour(theme, sig);
      ctx.beginPath();
      ctx.arc(lx - tw - 6, 11, 2.8, 0, Math.PI * 2);
      ctx.fill();
      lx -= tw + 18;
    }
    ctx.textAlign = 'left';

    const posMap = jackPositions(w, h);
    const connectedIds = new Set();
    for (const c of connections) {
      connectedIds.add(c.from);
      connectedIds.add(c.to);
    }

    // Draw jacks first (under cables)
    for (const j of posMap.values()) {
      const col = signalColour(theme, j.signal);
      const kbFocused = jacks[focusedJackIdx]?.id === j.id;
      const hovered = j.id === hoverJackId || kbFocused || j.id === pendingFromId;
      const validDrop =
        (dragCable &&
          dragCable.fromJack.direction !== j.direction &&
          dragCable.fromJack.id !== j.id) ||
        (pendingFromId &&
          pendingFromId !== j.id &&
          jacks.find((x) => x.id === pendingFromId)?.direction !== j.direction);

      // Eurorack convention: filled badge behind outputs, outlined behind inputs
      ctx.font = `700 8px ${theme.typography.mono}`;
      const badgeW = Math.max(46, Math.ceil(ctx.measureText(j.label).width) + 10);
      const badgeH = 14;
      const by = j.direction === 'out' ? j.py - 28 : j.py + 16;
      if (j.direction === 'out') {
        ctx.fillStyle = withAlpha(col, isLight ? 0.2 : 0.24);
        ctx.beginPath();
        ctx.roundRect(j.px - badgeW / 2, by, badgeW, badgeH, 2);
        ctx.fill();
        ctx.strokeStyle = withAlpha(col, 0.7);
        ctx.lineWidth = 0.8;
        ctx.stroke();
      }
      ctx.fillStyle =
        j.direction === 'out'
          ? (theme.ink.wellText ?? theme.ink.text)
          : (theme.ink.wellMuted ?? theme.ink.muted);
      ctx.font = `700 8.5px ${theme.typography.mono}`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(j.label, j.px, by + badgeH / 2 + 0.5);

      // Hex nut ring
      ctx.save();
      ctx.translate(j.px, j.py);
      ctx.beginPath();
      const nutR = 11.5;
      for (let s = 0; s < 6; s++) {
        const a = (Math.PI / 3) * s - Math.PI / 6;
        const hx = Math.cos(a) * nutR;
        const hy = Math.sin(a) * nutR;
        if (s === 0) ctx.moveTo(hx, hy);
        else ctx.lineTo(hx, hy);
      }
      ctx.closePath();
      ctx.fillStyle = isLight ? '#d5d1c6' : '#3a4250';
      ctx.fill();
      ctx.strokeStyle = hovered || validDrop ? col : theme.surfaces.borderStrong;
      ctx.lineWidth = hovered || validDrop ? 1.6 : 1;
      ctx.stroke();

      // Signal colour collar
      ctx.beginPath();
      ctx.arc(0, 0, 8.2, 0, Math.PI * 2);
      ctx.fillStyle = isLight ? '#232830' : '#12161e';
      ctx.fill();
      ctx.strokeStyle = withAlpha(col, connectedIds.has(j.id) || hovered ? 1 : 0.65);
      ctx.lineWidth = 1.6;
      ctx.stroke();

      // 3.5mm sleeve hole
      ctx.beginPath();
      ctx.arc(0, 0, 4.4, 0, Math.PI * 2);
      ctx.fillStyle = '#05070a';
      ctx.fill();
      ctx.restore();
    }
    ctx.textAlign = 'left';

    // Draw patched cables
    for (const c of connections) {
      const a = posMap.get(c.from);
      const b = posMap.get(c.to);
      if (!a || !b) continue;
      const col = c.colour
        ? resolvePaletteColour(theme, c.colour, signalColour(theme, a.signal))
        : signalColour(theme, a.signal);
      const pulse = clamp(Number(levels[c.from] ?? 0), 0, 1);
      drawCable(ctx, a.px, a.py, b.px, b.py, col, pulse, false, w);
    }

    // Active drag cable
    if (dragCable) {
      const a = dragCable.fromJack;
      const col = signalColour(theme, a.signal);
      drawCable(ctx, a.px, a.py, dragCable.x, dragCable.y, col, 0.4, true, w);
    }

    // Border
    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  function pointerCoords(e) {
    const rect = canvas.getBoundingClientRect();
    return { x: e.clientX - rect.left, y: e.clientY - rect.top };
  }

  let patchPointerId = null;
  editor.listen(canvas, 'pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    const { width: w, height: h } = measure();
    const posMap = jackPositions(w, h);
    const p = pointerCoords(e);
    const jack = findJackAt(p.x, p.y, posMap);
    if (!jack) return;
    e.preventDefault();

    // Clicking an already-connected input jack unplugs its cable cleanly
    if (jack.direction === 'in' && connections.some((c) => c.to === jack.id)) {
      connections = connections.filter((c) => c.to !== jack.id);
      draw();
      emit();
      return;
    }

    patchPointerId = e.pointerId;
    try {
      canvas.setPointerCapture?.(e.pointerId);
    } catch {}
    dragCable = { fromJack: jack, x: p.x, y: p.y };
    draw();
  });

  editor.listen(canvas, 'pointermove', (e) => {
    const { width: w, height: h } = measure();
    const posMap = jackPositions(w, h);
    const p = pointerCoords(e);
    const jack = findJackAt(p.x, p.y, posMap);
    hoverJackId = jack?.id ?? null;
    canvas.style.cursor = dragCable ? 'grabbing' : jack ? 'pointer' : 'default';
    if (dragCable) {
      if (patchPointerId !== null && e.pointerId !== patchPointerId) return;
      e.preventDefault();
      dragCable.x = p.x;
      dragCable.y = p.y;
    }
    draw();
  });

  const finishPatchDrag = (e, commit) => {
    if (patchPointerId !== null && e.pointerId !== patchPointerId) return;
    if (!dragCable) return;
    const start = dragCable.fromJack;
    dragCable = null;
    patchPointerId = null;
    if (commit) {
      const { width: w, height: h } = measure();
      const posMap = jackPositions(w, h);
      const p = pointerCoords(e);
      const target = findJackAt(p.x, p.y, posMap);
      if (target && target.id !== start.id && target.direction !== start.direction) {
        const from = start.direction === 'out' ? start : target;
        const to = start.direction === 'in' ? start : target;
        patch(from, to);
        emit();
      }
    }
    draw();
    syncPatchAria(false);
  };
  editor.listen(canvas, 'pointerup', (e) => finishPatchDrag(e, true));
  editor.listen(canvas, 'pointercancel', (e) => finishPatchDrag(e, false));
  editor.listen(canvas, 'lostpointercapture', (e) => finishPatchDrag(e, false));

  editor.listen(canvas, 'keydown', (e) => {
    if (!jacks.length) return;
    focusedJackIdx = clamp(focusedJackIdx, 0, jacks.length - 1);
    const cur = jacks[focusedJackIdx];
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      focusedJackIdx =
        (focusedJackIdx + (e.key === 'ArrowRight' ? 1 : jacks.length - 1)) % jacks.length;
      draw();
      syncPatchAria(true);
      return;
    }
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      const targetDir = e.key === 'ArrowUp' ? 'out' : 'in';
      const idx = jacks.findIndex((j) => j.direction === targetDir);
      if (idx >= 0) focusedJackIdx = idx;
      draw();
      syncPatchAria(true);
      return;
    }
    if (e.key === 'Escape' && pendingFromId) {
      e.preventDefault();
      pendingFromId = null;
      draw();
      getSharedAnnouncer(element).announce('Patch cancelled');
      return;
    }
    if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      const before = connections.length;
      connections = connections.filter((c) => c.from !== cur.id && c.to !== cur.id);
      if (connections.length !== before) {
        draw();
        emit();
        getSharedAnnouncer(element).announce(`Unplugged ${cur.label}`);
      }
      return;
    }
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      if (!pendingFromId) {
        pendingFromId = cur.id;
        draw();
        getSharedAnnouncer(element).announce(
          `Selected ${cur.label}. Move to an ${cur.direction === 'out' ? 'input' : 'output'} jack and press Enter to patch.`,
        );
      } else if (pendingFromId === cur.id) {
        pendingFromId = null;
        draw();
        getSharedAnnouncer(element).announce('Patch cancelled');
      } else {
        const start = jacks.find((j) => j.id === pendingFromId);
        pendingFromId = null;
        if (start && start.direction !== cur.direction) {
          const from = start.direction === 'out' ? start : cur;
          const to = start.direction === 'in' ? start : cur;
          const exists = connections.some((c) => c.from === from.id && c.to === to.id);
          if (exists) {
            connections = connections.filter((c) => !(c.from === from.id && c.to === to.id));
            getSharedAnnouncer(element).announce(`Disconnected ${from.label} from ${to.label}`);
          } else {
            patch(from, to);
            getSharedAnnouncer(element).announce(`Patched ${from.label} to ${to.label}`);
          }
          draw();
          syncPatchAria(false);
          emit();
        } else {
          draw();
          getSharedAnnouncer(element).announce(
            'Select an opposite direction jack to complete patch',
          );
        }
      }
    }
  });

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setConnections(next) {
        connections = (next ?? []).map((c) => ({ ...c }));
        syncCable();
        syncPatchAria(false);
        draw();
      },
      getConnections: () => connections.map((c) => ({ ...c })),
      setSignalLevels(next) {
        levels = { ...(next ?? {}) };
        draw();
      },
      paint: draw,
      destroy() {
        editor.destroy();
        unsub();
        stopResize();
      },
    },
    spec,
  );
}

// ── 3. Commercial-Plugin Top Preset Bar (Prev/Next, Search Drawer, A/B, Undo) ─

const DEFAULT_PRESETS = [
  { id: 'init-saw', name: 'Init Analog Lead', category: 'Lead', author: 'Manifold' },
  { id: 'glass-pad', name: 'Crystalline FDN Pad', category: 'Pad', author: 'Manifold' },
  { id: 'acid-303', name: 'Zero-Delay Acid Squelch', category: 'Bass', author: 'Manifold' },
  { id: 'tape-keys', name: 'M-201 Flutter Keys', category: 'Keys', author: 'Manifold' },
  { id: 'shimmer-arp', name: 'Cathedral Octave Arp', category: 'Arp', author: 'Manifold' },
  { id: 'grain-cloud', name: 'Micro-Grain Drift', category: 'Texture', author: 'Manifold' },
];

export function mountPresetBar(element, spec = {}) {
  const normalizePreset = (p, idx) => {
    const id = p.id ?? p.name ?? `preset-${idx}`;
    return {
      ...p,
      id,
      name: p.name ?? id,
      category: p.category ?? 'Factory',
      author: p.author ?? '',
    };
  };
  let presets = (spec.presets ?? DEFAULT_PRESETS).map(normalizePreset);
  let activeId = spec.activeId ?? spec.active ?? presets[0]?.id ?? '';
  let dirty = Boolean(spec.dirty);
  let slot = spec.slot === 'B' ? 'B' : 'A';
  let canUndo = Boolean(spec.canUndo ?? true);
  let canRedo = Boolean(spec.canRedo ?? false);
  let drawerOpen = false;
  let search = '';
  let activeCat = 'All';

  const onSelect = typeof spec.onSelect === 'function' ? spec.onSelect : () => {};
  const onSlotChange = typeof spec.onSlotChange === 'function' ? spec.onSlotChange : () => {};
  const onCopySlot = typeof spec.onCopySlot === 'function' ? spec.onCopySlot : () => {};
  const onUndo = typeof spec.onUndo === 'function' ? spec.onUndo : () => {};
  const onRedo = typeof spec.onRedo === 'function' ? spec.onRedo : () => {};

  const root = document.createElement('div');
  root.className = 'mf-preset-bar';
  root.style.position = 'relative';
  root.style.display = 'flex';
  root.style.alignItems = 'center';
  root.style.gap = '4px';
  root.style.width = '100%';
  root.style.fontFamily = 'var(--mf-font)';
  element.replaceChildren(root);

  function mkBtn(text, title, onClick) {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = text;
    b.title = title;
    b.style.height = 'var(--mf-control-h, 24px)';
    b.style.padding = '0 7px';
    b.style.borderRadius = 'var(--mf-radius-control, 2px)';
    b.style.border = '1px solid var(--mf-border)';
    b.style.background = 'var(--mf-control)';
    b.style.color = 'var(--mf-text)';
    b.style.fontSize = '11px';
    b.style.fontWeight = '600';
    b.style.fontFamily = 'var(--mf-mono)';
    b.style.cursor = 'pointer';
    b.style.display = 'inline-flex';
    b.style.alignItems = 'center';
    b.style.justifyContent = 'center';
    b.addEventListener('click', onClick);
    return b;
  }

  let typeaheadBuffer = '';
  let typeaheadTimer = null;
  const uidPrefix = `mf-pb-${Math.random().toString(36).slice(2, 8)}`;

  function selectPresetObj(next, { closeDrawer = false, restoreFocus = false } = {}) {
    if (!next) return;
    activeId = next.id;
    dirty = false;
    if (closeDrawer) {
      drawerOpen = false;
      removeDrawer();
    }
    syncBar();
    if (restoreFocus) trigger.focus?.({ preventScroll: true });
    getSharedAnnouncer(element).announce(`Preset: ${next.name}`);
    onSelect(next);
  }

  function stepPreset(delta) {
    if (!presets.length) return;
    const idx = Math.max(
      0,
      presets.findIndex((p) => p.id === activeId),
    );
    const next = presets[(idx + delta + presets.length) % presets.length];
    selectPresetObj(next);
  }

  function handleClosedTypeahead(key) {
    if (key.length !== 1 || !/\S/.test(key) || !presets.length) return false;
    clearTimeout(typeaheadTimer);
    typeaheadBuffer += key.toLowerCase();
    typeaheadTimer = setTimeout(() => {
      typeaheadBuffer = '';
      typeaheadTimer = null;
    }, 500);
    const curIdx = Math.max(
      0,
      presets.findIndex((p) => p.id === activeId),
    );
    for (let offset = 1; offset <= presets.length; offset++) {
      const cand = presets[(curIdx + offset) % presets.length];
      if (cand.name.toLowerCase().startsWith(typeaheadBuffer)) {
        selectPresetObj(cand);
        return true;
      }
    }
    return false;
  }

  let cleanupDialogFocus = null;
  let activeDrawer = null;
  function removeDrawer() {
    cleanupDialogFocus?.();
    cleanupDialogFocus = null;
    activeDrawer?.remove?.();
    activeDrawer = null;
  }

  // Persistent bar controls so keyboard focus on `.mf-preset-trigger` is NEVER destroyed across updates!
  const prevBtn = mkBtn('◀', 'Previous preset', () => stepPreset(-1));
  const nextBtn = mkBtn('▶', 'Next preset', () => stepPreset(1));

  const triggerWrap = document.createElement('div');
  triggerWrap.style.position = 'relative';
  triggerWrap.style.flex = '1 1 180px';
  triggerWrap.style.minWidth = '0';

  const trigger = document.createElement('button');
  trigger.type = 'button';
  trigger.className = 'mf-preset-trigger';
  trigger.setAttribute('role', 'combobox');
  trigger.setAttribute('aria-haspopup', 'listbox');
  trigger.setAttribute('aria-expanded', 'false');
  trigger.style.width = '100%';
  trigger.style.height = 'var(--mf-control-h, 24px)';
  trigger.style.padding = '0 9px';
  trigger.style.borderRadius = 'var(--mf-radius-control, 2px)';
  trigger.style.border = '1px solid var(--mf-border-strong)';
  trigger.style.background = 'var(--mf-surface-well)';
  trigger.style.color = 'var(--mf-well-text, var(--mf-text))';
  trigger.style.display = 'flex';
  trigger.style.alignItems = 'center';
  trigger.style.justifyContent = 'space-between';
  trigger.style.gap = '8px';
  trigger.style.cursor = 'pointer';
  trigger.style.fontSize = '11px';
  trigger.style.boxSizing = 'border-box';

  const leftMeta = document.createElement('span');
  leftMeta.style.display = 'inline-flex';
  leftMeta.style.alignItems = 'center';
  leftMeta.style.gap = '6px';
  leftMeta.style.overflow = 'hidden';
  leftMeta.style.whiteSpace = 'nowrap';
  leftMeta.style.textOverflow = 'ellipsis';

  const catTag = document.createElement('span');
  catTag.style.fontSize = '9.5px';
  catTag.style.fontWeight = '700';
  catTag.style.textTransform = 'uppercase';
  catTag.style.letterSpacing = '0.06em';
  catTag.style.color = 'var(--mf-well-accent, var(--mf-accent))';
  catTag.style.fontFamily = 'var(--mf-mono)';

  const nameSpan = document.createElement('span');
  nameSpan.style.fontWeight = '600';
  nameSpan.style.overflow = 'hidden';
  nameSpan.style.textOverflow = 'ellipsis';
  leftMeta.append(catTag, nameSpan);

  const caret = document.createElement('span');
  caret.style.color = 'var(--mf-well-text-muted, var(--mf-text-dim))';
  caret.style.fontSize = '10px';
  trigger.append(leftMeta, caret);
  trigger.addEventListener('click', () => {
    drawerOpen = !drawerOpen;
    renderDrawer();
    syncBar();
  });
  trigger.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown' && e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      if (!drawerOpen) {
        drawerOpen = true;
        renderDrawer();
        syncBar();
      }
      return;
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowRight') {
      e.preventDefault();
      e.stopPropagation();
      stepPreset(1);
      return;
    }
    if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') {
      e.preventDefault();
      e.stopPropagation();
      stepPreset(-1);
      return;
    }
    if (e.key === 'Home' && presets.length) {
      e.preventDefault();
      e.stopPropagation();
      selectPresetObj(presets[0]);
      return;
    }
    if (e.key === 'End' && presets.length) {
      e.preventDefault();
      e.stopPropagation();
      selectPresetObj(presets[presets.length - 1]);
      return;
    }
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      e.stopPropagation();
      drawerOpen = !drawerOpen;
      renderDrawer();
      syncBar();
      return;
    }
    if (e.key === 'Escape' && drawerOpen) {
      e.preventDefault();
      e.stopPropagation();
      drawerOpen = false;
      removeDrawer();
      syncBar();
      return;
    }
    if (!drawerOpen && !e.ctrlKey && !e.metaKey && !e.altKey) {
      if (handleClosedTypeahead(e.key)) {
        e.preventDefault();
        e.stopPropagation();
      }
    }
  });
  triggerWrap.append(trigger);

  // A / B compare group
  const abWrap = document.createElement('div');
  abWrap.style.display = 'inline-flex';
  abWrap.style.gap = '2px';
  const btnA = mkBtn('A', 'Compare slot A', () => {
    slot = 'A';
    syncBar();
    onSlotChange('A');
  });
  const btnB = mkBtn('B', 'Compare slot B', () => {
    slot = 'B';
    syncBar();
    onSlotChange('B');
  });
  const copyBtn = mkBtn('A→B', 'Copy active slot to compare slot', () => {
    onCopySlot(slot, slot === 'A' ? 'B' : 'A');
  });
  copyBtn.style.fontSize = '10px';
  copyBtn.style.color = 'var(--mf-text-muted)';
  abWrap.append(btnA, btnB, copyBtn);

  // Undo / Redo
  const undoBtn = mkBtn('↶', 'Undo parameter change', () => {
    if (canUndo) onUndo();
  });
  const redoBtn = mkBtn('↷', 'Redo parameter change', () => {
    if (canRedo) onRedo();
  });
  root.append(prevBtn, triggerWrap, nextBtn, abWrap, undoBtn, redoBtn);

  function syncBar() {
    const current = presets.find((p) => p.id === activeId) ?? presets[0];
    catTag.textContent = current?.category ?? 'Factory';
    nameSpan.textContent = `${current?.name ?? 'Untitled'}${dirty ? ' *' : ''}`;
    caret.textContent = drawerOpen ? '▴' : '▾';
    trigger.setAttribute('aria-expanded', String(drawerOpen));
    trigger.setAttribute('aria-label', `Preset: ${current?.name ?? 'Untitled'}`);
    trigger.setAttribute('aria-valuetext', current?.name ?? 'Untitled');
    for (const [b, s] of [
      [btnA, 'A'],
      [btnB, 'B'],
    ]) {
      const isActiveSlot = slot === s;
      b.style.background = isActiveSlot ? 'var(--mf-accent)' : 'var(--mf-control)';
      b.style.color = isActiveSlot ? 'var(--mf-accent-ink)' : 'var(--mf-text)';
      b.style.borderColor = isActiveSlot ? 'var(--mf-accent)' : 'var(--mf-border)';
    }
    copyBtn.textContent = slot === 'A' ? 'A→B' : 'B→A';
    undoBtn.disabled = !canUndo;
    redoBtn.disabled = !canRedo;
    undoBtn.style.opacity = canUndo ? '1' : '0.42';
    redoBtn.style.opacity = canRedo ? '1' : '0.42';
  }

  function renderDrawer() {
    removeDrawer();
    if (!drawerOpen) return;

    const theme = resolveTheme(element);
    const rect = trigger.getBoundingClientRect?.() ?? {
      left: 0,
      top: 0,
      bottom: 28,
      width: 280,
    };
    const vw = globalThis.innerWidth || 1280;
    const vh = globalThis.innerHeight || 800;
    const drawerW = Math.min(
      460,
      Math.max(280, Math.round(rect.width || 280)),
      Math.max(200, vw - 16),
    );
    const left = clamp(Math.round(rect.left), 8, Math.max(8, vw - drawerW - 8));
    const drawer = document.createElement('div');
    drawer.className = 'mf-preset-drawer';
    drawer.setAttribute('role', 'dialog');
    drawer.setAttribute('aria-modal', 'true');
    drawer.setAttribute('aria-label', 'Preset browser');
    drawer.style.position = 'fixed';
    drawer.style.left = `${left}px`;
    drawer.style.top = `${clamp(Math.round(rect.bottom + 4), 8, Math.max(8, vh - 80))}px`;
    drawer.style.width = `${drawerW}px`;
    drawer.style.maxWidth = 'calc(100vw - 16px)';
    drawer.style.zIndex = '9999';
    drawer.style.boxSizing = 'border-box';
    drawer.style.background = `var(--mf-surface, ${theme.surfaces.panel})`;
    drawer.style.border = `1px solid var(--mf-border-strong, ${theme.surfaces.borderStrong})`;
    drawer.style.borderRadius = 'var(--mf-radius-card, 3px)';
    drawer.style.padding = '8px';
    drawer.style.boxShadow = '0 12px 32px rgba(0, 0, 0, 0.58)';
    drawer.style.display = 'flex';
    drawer.style.flexDirection = 'column';
    drawer.style.gap = '6px';

    const listId = `${uidPrefix}-list`;
    const input = document.createElement('input');
    input.type = 'search';
    input.placeholder = 'Filter presets by name or category…';
    input.value = search;
    input.setAttribute('role', 'combobox');
    input.setAttribute('aria-autocomplete', 'list');
    input.setAttribute('aria-expanded', 'true');
    input.setAttribute('aria-controls', listId);
    input.style.width = '100%';
    input.style.boxSizing = 'border-box';
    input.style.height = '24px';
    input.style.padding = '0 8px';
    input.style.background = `var(--mf-surface-well, ${theme.surfaces.well})`;
    input.style.border = `1px solid var(--mf-border, ${theme.surfaces.border})`;
    input.style.borderRadius = 'var(--mf-radius-control, 2px)';
    input.style.color = `var(--mf-well-text, ${theme.ink.wellText ?? theme.ink.text})`;
    input.style.fontSize = '11px';
    input.style.outline = 'none';

    const cats = ['All', ...new Set(presets.map((p) => p.category))];
    const catRow = document.createElement('div');
    catRow.style.display = 'flex';
    catRow.style.flexWrap = 'wrap';
    catRow.style.gap = '4px';
    for (const c of cats) {
      const chip = mkBtn(c, `Category: ${c}`, () => {
        activeCat = c;
        renderDrawer();
      });
      chip.style.height = '20px';
      chip.style.fontSize = '10px';
      if (activeCat === c) {
        chip.style.background = 'var(--mf-accent)';
        chip.style.color = 'var(--mf-accent-ink)';
        chip.style.borderColor = 'var(--mf-accent)';
      }
      catRow.append(chip);
    }

    const listEl = document.createElement('div');
    listEl.id = listId;
    listEl.setAttribute('role', 'listbox');
    listEl.setAttribute('aria-label', 'Presets');
    listEl.style.display = 'flex';
    listEl.style.flexDirection = 'column';
    listEl.style.gap = '2px';
    listEl.style.maxHeight = '180px';
    listEl.style.overflowY = 'auto';

    let filtered = [];
    let rowEls = [];
    let highlightedIdx = -1;

    const syncHighlight = (audition = false) => {
      for (let i = 0; i < rowEls.length; i++) {
        const elRow = rowEls[i];
        const p = filtered[i];
        const isCurrent = p.id === activeId;
        const isHighlighted = i === highlightedIdx;
        if (isCurrent) elRow.classList.add('is-active');
        else elRow.classList.remove('is-active');
        if (isHighlighted) elRow.classList.add('is-highlighted');
        else elRow.classList.remove('is-highlighted');
        elRow.setAttribute('aria-selected', String(isCurrent));
        elRow.style.background = isCurrent
          ? 'var(--mf-control-active)'
          : isHighlighted
            ? 'var(--mf-control-hover)'
            : 'transparent';
        elRow.style.borderColor = isHighlighted ? 'var(--mf-accent)' : 'transparent';
      }
      if (highlightedIdx >= 0 && highlightedIdx < rowEls.length) {
        const activeRow = rowEls[highlightedIdx];
        input.setAttribute('aria-activedescendant', activeRow.id);
        activeRow.scrollIntoView?.({ block: 'nearest' });
        if (audition) {
          const picked = filtered[highlightedIdx];
          if (picked && picked.id !== activeId) {
            activeId = picked.id;
            dirty = false;
            syncBar();
            getSharedAnnouncer(element).announce(`Preset: ${picked.name}`);
            onSelect(picked);
            // Refresh active row styles after live-audition
            syncHighlight(false);
          }
        }
      } else {
        input.removeAttribute('aria-activedescendant');
      }
    };

    const renderList = () => {
      listEl.replaceChildren();
      rowEls = [];
      const q = search.trim().toLowerCase();
      filtered = presets.filter((p) => {
        if (activeCat !== 'All' && p.category !== activeCat) return false;
        if (!q) return true;
        return p.name.toLowerCase().includes(q) || p.category.toLowerCase().includes(q);
      });
      highlightedIdx = filtered.findIndex((p) => p.id === activeId);
      if (highlightedIdx < 0 && filtered.length > 0) highlightedIdx = 0;
      for (let i = 0; i < filtered.length; i++) {
        const p = filtered[i];
        const item = document.createElement('button');
        item.type = 'button';
        item.id = `${uidPrefix}-opt-${i}`;
        item.className = 'mf-preset-option';
        item.setAttribute('role', 'option');
        const isCurrent = p.id === activeId;
        item.setAttribute('aria-selected', String(isCurrent));
        item.style.width = '100%';
        item.style.boxSizing = 'border-box';
        item.style.display = 'flex';
        item.style.justifyContent = 'space-between';
        item.style.alignItems = 'center';
        item.style.padding = '5px 8px';
        item.style.border = '1px solid transparent';
        item.style.borderRadius = 'var(--mf-radius-control, 2px)';
        item.style.background = isCurrent ? 'var(--mf-control-active)' : 'transparent';
        item.style.color = 'var(--mf-text)';
        item.style.fontSize = '11px';
        item.style.cursor = 'pointer';
        item.style.textAlign = 'left';
        item.addEventListener('pointerenter', () => {
          highlightedIdx = i;
          syncHighlight(false);
        });
        const n = document.createElement('span');
        n.textContent = p.name;
        n.style.fontWeight = isCurrent ? '700' : '500';
        const tag = document.createElement('span');
        tag.textContent = p.category;
        tag.style.fontSize = '9.5px';
        tag.style.color = isCurrent ? 'var(--mf-text)' : 'var(--mf-text-muted)';
        tag.style.fontFamily = 'var(--mf-mono)';
        item.append(n, tag);
        item.addEventListener('click', () => {
          selectPresetObj(p, { closeDrawer: true, restoreFocus: true });
        });
        rowEls.push(item);
        listEl.append(item);
      }
      syncHighlight(false);
    };

    const handleDrawerKeyDown = (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        drawerOpen = false;
        removeDrawer();
        syncBar();
        trigger.focus?.({ preventScroll: true });
        return;
      }
      if (!filtered.length) return;
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = (highlightedIdx + 1 + filtered.length) % filtered.length;
        syncHighlight(true);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = (highlightedIdx - 1 + filtered.length) % filtered.length;
        syncHighlight(true);
        return;
      }
      if (e.key === 'Home' && e.target !== input) {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = 0;
        syncHighlight(true);
        return;
      }
      if (e.key === 'End' && e.target !== input) {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = filtered.length - 1;
        syncHighlight(true);
        return;
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        e.stopPropagation();
        const picked = filtered[highlightedIdx] ?? filtered[0];
        if (picked) {
          const alreadyActive = picked.id === activeId;
          drawerOpen = false;
          removeDrawer();
          syncBar();
          trigger.focus?.({ preventScroll: true });
          if (!alreadyActive) {
            activeId = picked.id;
            dirty = false;
            syncBar();
            getSharedAnnouncer(element).announce(`Preset: ${picked.name}`);
            onSelect(picked);
          }
        }
      }
    };

    input.addEventListener('input', () => {
      search = input.value;
      renderList();
    });
    input.addEventListener('keydown', handleDrawerKeyDown);
    listEl.addEventListener('keydown', handleDrawerKeyDown);

    renderList();
    drawer.append(input, catRow, listEl);
    const portalHost = document.body ?? triggerWrap;
    portalHost.append(drawer);
    activeDrawer = drawer;
    const measuredH = drawer.getBoundingClientRect?.().height || 0;
    if (measuredH > 0) {
      let top = Math.round(rect.bottom + 4);
      if (top + measuredH > vh - 8) {
        const above = Math.round(rect.top - measuredH - 4);
        top = above >= 8 ? above : Math.max(8, vh - measuredH - 8);
      }
      drawer.style.top = `${top}px`;
    }
    cleanupDialogFocus = bindDialogFocus(drawer, trigger, {
      label: 'Preset browser',
      onClose: () => {
        drawerOpen = false;
        removeDrawer();
        syncBar();
        trigger.focus?.({ preventScroll: true });
      },
    });
    if (typeof queueMicrotask === 'function') queueMicrotask(() => input.focus?.());
  }

  function render() {
    syncBar();
    if (drawerOpen) renderDrawer();
    else removeDrawer();
  }

  const onDocPointer = (e) => {
    if (drawerOpen && !root.contains(e.target) && !activeDrawer?.contains?.(e.target)) {
      drawerOpen = false;
      removeDrawer();
      syncBar();
    }
  };
  document.addEventListener?.('pointerdown', onDocPointer);
  const unsub = onThemeChange(() => {
    syncBar();
    if (drawerOpen) renderDrawer();
  });
  render();

  return finishMount(
    {
      setPresets(next) {
        presets = (next ?? []).map(normalizePreset);
        render();
      },
      setActivePreset(id) {
        activeId = id;
        syncBar();
        if (drawerOpen) renderDrawer();
      },
      setDirty(next) {
        dirty = Boolean(next);
        syncBar();
      },
      setSlot(next) {
        slot = next === 'B' ? 'B' : 'A';
        syncBar();
      },
      setHistoryState(state) {
        if (state?.canUndo !== undefined) canUndo = Boolean(state.canUndo);
        if (state?.canRedo !== undefined) canRedo = Boolean(state.canRedo);
        syncBar();
      },
      destroy() {
        clearTimeout(typeaheadTimer);
        removeDrawer();
        document.removeEventListener?.('pointerdown', onDocPointer);
        unsub();
      },
    },
    spec,
  );
}

// ── 4. Theme Switcher (live onThemeChange sync across all 28 themes) ─────────

export function mountThemeSwitcher(element, spec = {}) {
  const target = spec.target ?? null;
  const resolveTarget = () => target ?? globalThis.document?.documentElement ?? element;
  const normalizeThemes = (items) => {
    const list = items?.length ? items : listThemes();
    const catalog = new Map(listThemes().map((t) => [t.id, t]));
    return list.map((entry) => {
      if (typeof entry === 'string') {
        const found = catalog.get(entry);
        return found ?? { id: entry, name: entry, category: 'studio', mode: 'dark' };
      }
      const found = catalog.get(entry.id);
      return {
        id: entry.id,
        name: entry.name ?? found?.name ?? entry.id,
        category: entry.category ?? found?.category ?? 'studio',
        mode: entry.mode ?? found?.mode ?? 'dark',
      };
    });
  };

  let themes = normalizeThemes(spec.themes);
  const prefixLabel = spec.label ?? '';
  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  let drawerOpen = false;
  let activeTheme = resolveTheme(resolveTarget());
  let activeId = activeTheme?.id ?? themes[0]?.id ?? '';
  let activeName = themes.find((t) => t.id === activeId)?.name ?? activeTheme?.name ?? activeId;
  let disposed = false;

  const root = document.createElement('div');
  root.className = 'mf-theme-switcher';
  root.style.position = 'relative';
  root.style.display = 'inline-flex';
  root.style.alignItems = 'center';
  root.style.fontFamily = 'var(--mf-font)';
  element.replaceChildren(root);

  let cleanupDialogFocus = null;
  let activeDrawer = null;
  let drawerOptions = [];
  let highlightedIdx = -1;
  let typeaheadBuffer = '';
  let typeaheadTimer = null;
  const uidPrefix = `mf-ts-${Math.random().toString(36).slice(2, 8)}`;

  function removeDrawer() {
    cleanupDialogFocus?.();
    cleanupDialogFocus = null;
    activeDrawer?.remove?.();
    activeDrawer = null;
    drawerOptions = [];
    highlightedIdx = -1;
  }

  function syncActiveFromResolved() {
    activeTheme = resolveTheme(resolveTarget());
    activeId = activeTheme?.id ?? activeId;
    activeName = themes.find((t) => t.id === activeId)?.name ?? activeTheme?.name ?? activeId;
    root.dataset.themeId = activeId;
    root.dataset.themeName = activeName;
    if (element.dataset) {
      element.dataset.themeId = activeId;
      element.dataset.themeName = activeName;
    }
  }

  // Persistent trigger button updated in-place so focus is NEVER lost when themes switch!
  const trigger = document.createElement('button');
  trigger.type = 'button';
  trigger.className = 'mf-theme-switcher-trigger';
  trigger.setAttribute('role', 'combobox');
  trigger.setAttribute('aria-haspopup', 'listbox');
  trigger.setAttribute('aria-expanded', 'false');
  trigger.style.height = 'var(--mf-control-h, 24px)';
  trigger.style.padding = '0 9px';
  trigger.style.borderRadius = 'var(--mf-radius-control, 2px)';
  trigger.style.border = '1px solid var(--mf-border)';
  trigger.style.background = 'var(--mf-control)';
  trigger.style.color = 'var(--mf-ink, var(--mf-text))';
  trigger.style.display = 'inline-flex';
  trigger.style.alignItems = 'center';
  trigger.style.justifyContent = 'space-between';
  trigger.style.gap = '6px';
  trigger.style.cursor = 'pointer';
  trigger.style.fontSize = 'var(--mf-type-value, 11.5px)';
  trigger.style.fontFamily = 'var(--mf-font)';
  trigger.style.boxSizing = 'border-box';

  if (prefixLabel) {
    const prefixEl = document.createElement('span');
    prefixEl.className = 'mf-theme-switcher-prefix';
    prefixEl.textContent = prefixLabel;
    prefixEl.style.fontSize = 'var(--mf-type-label, 10.5px)';
    prefixEl.style.color = 'var(--mf-ink-muted, var(--mf-text-muted))';
    trigger.append(prefixEl);
  }

  const swatch = document.createElement('span');
  swatch.className = 'mf-theme-switcher-swatch';
  swatch.style.width = '7px';
  swatch.style.height = '7px';
  swatch.style.borderRadius = '50%';
  swatch.style.flexShrink = '0';

  const labelEl = document.createElement('span');
  labelEl.className = 'mf-theme-switcher-label';
  labelEl.style.fontWeight = '600';

  const caret = document.createElement('span');
  caret.className = 'mf-theme-switcher-caret';
  caret.style.fontSize = '9.5px';
  caret.style.color = 'var(--mf-ink-muted, var(--mf-text-muted))';

  trigger.append(swatch, labelEl, caret);
  root.append(trigger);

  function syncTriggerDisplay() {
    syncActiveFromResolved();
    trigger.setAttribute('aria-expanded', String(drawerOpen));
    trigger.setAttribute(
      'aria-label',
      prefixLabel ? `${prefixLabel}: ${activeName}` : `Theme: ${activeName}`,
    );
    trigger.setAttribute('aria-valuetext', activeName);
    swatch.style.background = activeTheme?.accent ?? 'var(--mf-accent)';
    labelEl.textContent = activeName;
    caret.textContent = drawerOpen ? '▴' : '▾';
  }

  function selectTheme(id, { closeDrawer = true, restoreFocus = true } = {}) {
    if (closeDrawer) {
      drawerOpen = false;
      removeDrawer();
    }
    const applied = applyTheme(resolveTarget(), id);
    syncTriggerDisplay();
    if (restoreFocus) trigger.focus?.({ preventScroll: true });
    getSharedAnnouncer(element).announce(`Theme: ${activeName}`);
    onChange(activeId, applied);
    return applied;
  }

  function stepTheme(delta) {
    if (!themes.length) return;
    const curIdx = Math.max(
      0,
      themes.findIndex((t) => t.id === activeId),
    );
    const next = themes[(curIdx + delta + themes.length) % themes.length];
    selectTheme(next.id, { closeDrawer: true, restoreFocus: true });
  }

  function findTypeaheadThemeIndex(key, startIdx) {
    if (key.length !== 1 || !/\S/.test(key) || !themes.length) return -1;
    clearTimeout(typeaheadTimer);
    typeaheadBuffer += key.toLowerCase();
    typeaheadTimer = setTimeout(() => {
      typeaheadBuffer = '';
      typeaheadTimer = null;
    }, 500);
    const base = Math.max(0, startIdx);
    for (let offset = 1; offset <= themes.length; offset++) {
      const idx = (base + offset) % themes.length;
      if (themes[idx].name.toLowerCase().startsWith(typeaheadBuffer)) return idx;
    }
    return -1;
  }

  function syncDrawerHighlight(focusOption = false) {
    if (!activeDrawer || !drawerOptions.length) return;
    for (let i = 0; i < drawerOptions.length; i++) {
      const opt = drawerOptions[i];
      const item = themes[i];
      const isCurrent = item?.id === activeId;
      const isHighlighted = i === highlightedIdx;
      if (isCurrent) opt.classList.add('is-active');
      else opt.classList.remove('is-active');
      if (isHighlighted) opt.classList.add('is-highlighted');
      else opt.classList.remove('is-highlighted');
      opt.setAttribute('aria-selected', String(isCurrent));
      opt.style.background = isCurrent
        ? 'var(--mf-accent)'
        : isHighlighted
          ? 'var(--mf-control-hover)'
          : 'transparent';
      opt.style.color = isCurrent ? 'var(--mf-accent-ink)' : 'var(--mf-panel-text, var(--mf-text))';
      opt.style.borderColor = isHighlighted ? 'var(--mf-accent)' : 'transparent';
      opt.style.fontWeight = isCurrent ? '700' : '500';
    }
    if (highlightedIdx >= 0 && highlightedIdx < drawerOptions.length) {
      const activeOpt = drawerOptions[highlightedIdx];
      activeDrawer.setAttribute('aria-activedescendant', activeOpt.id);
      trigger.setAttribute('aria-activedescendant', activeOpt.id);
      activeOpt.scrollIntoView?.({ block: 'nearest' });
      if (focusOption) activeOpt.focus?.({ preventScroll: true });
    }
  }

  function openDrawer() {
    if (disposed) return;
    drawerOpen = true;
    syncTriggerDisplay();
    renderDrawer();
  }

  function closeDrawer(restoreFocus = true) {
    drawerOpen = false;
    removeDrawer();
    trigger.removeAttribute?.('aria-activedescendant');
    syncTriggerDisplay();
    if (restoreFocus) trigger.focus?.({ preventScroll: true });
  }

  trigger.addEventListener('click', () => {
    if (drawerOpen) closeDrawer(true);
    else openDrawer();
  });

  trigger.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown' && e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      if (!drawerOpen) openDrawer();
      return;
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowRight') {
      e.preventDefault();
      e.stopPropagation();
      stepTheme(1);
      return;
    }
    if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') {
      e.preventDefault();
      e.stopPropagation();
      stepTheme(-1);
      return;
    }
    if (e.key === 'Home' && themes.length) {
      e.preventDefault();
      e.stopPropagation();
      selectTheme(themes[0].id, { closeDrawer: true, restoreFocus: true });
      return;
    }
    if (e.key === 'End' && themes.length) {
      e.preventDefault();
      e.stopPropagation();
      selectTheme(themes[themes.length - 1].id, { closeDrawer: true, restoreFocus: true });
      return;
    }
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      e.stopPropagation();
      if (drawerOpen) closeDrawer(true);
      else openDrawer();
      return;
    }
    if (e.key === 'Escape' && drawerOpen) {
      e.preventDefault();
      e.stopPropagation();
      closeDrawer(true);
      return;
    }
    if (!drawerOpen && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const curIdx = themes.findIndex((t) => t.id === activeId);
      const hit = findTypeaheadThemeIndex(e.key, curIdx);
      if (hit >= 0) {
        e.preventDefault();
        e.stopPropagation();
        selectTheme(themes[hit].id, { closeDrawer: true, restoreFocus: true });
      }
    }
  });

  function renderDrawer() {
    if (disposed) return;
    removeDrawer();
    if (!drawerOpen) return;

    const rect = trigger.getBoundingClientRect?.() ?? {
      left: 0,
      top: 0,
      bottom: 28,
      width: 180,
    };
    const vw = globalThis.innerWidth || 1280;
    const vh = globalThis.innerHeight || 800;
    const drawerW = Math.min(
      280,
      Math.max(180, Math.round(rect.width || 180)),
      Math.max(140, vw - 16),
    );
    const left = clamp(Math.round(rect.left), 8, Math.max(8, vw - drawerW - 8));

    const drawer = document.createElement('div');
    drawer.id = `${uidPrefix}-listbox`;
    drawer.className = 'mf-theme-switcher-drawer';
    drawer.tabIndex = -1;
    drawer.setAttribute('role', 'listbox');
    drawer.setAttribute('aria-label', prefixLabel || 'Theme');
    drawer.style.position = 'fixed';
    drawer.style.left = `${left}px`;
    drawer.style.top = `${clamp(Math.round(rect.bottom + 4), 8, Math.max(8, vh - 80))}px`;
    drawer.style.width = `${drawerW}px`;
    drawer.style.maxHeight = '260px';
    drawer.style.overflowY = 'auto';
    drawer.style.zIndex = '9999';
    drawer.style.boxSizing = 'border-box';
    drawer.style.background = `var(--mf-surface-elevated, ${activeTheme.surfaces.elevated})`;
    drawer.style.border = `1px solid var(--mf-border-strong, ${activeTheme.surfaces.borderStrong})`;
    drawer.style.borderRadius = 'var(--mf-radius-card, 3px)';
    drawer.style.padding = '4px';
    drawer.style.boxShadow = 'var(--mf-float-shadow, 0 10px 28px rgba(0, 0, 0, 0.58))';
    drawer.style.display = 'flex';
    drawer.style.flexDirection = 'column';
    drawer.style.gap = '2px';

    drawerOptions = [];
    for (let i = 0; i < themes.length; i++) {
      const item = themes[i];
      const isCurrent = item.id === activeId;
      const opt = document.createElement('button');
      opt.type = 'button';
      opt.id = `${uidPrefix}-opt-${i}`;
      opt.className = isCurrent ? 'mf-theme-switcher-option is-active' : 'mf-theme-switcher-option';
      opt.setAttribute('role', 'option');
      opt.setAttribute('aria-selected', String(isCurrent));
      opt.dataset.themeId = item.id;
      opt.style.width = '100%';
      opt.style.display = 'flex';
      opt.style.alignItems = 'center';
      opt.style.justifyContent = 'space-between';
      opt.style.gap = '8px';
      opt.style.padding = '4px 7px';
      opt.style.border = '1px solid transparent';
      opt.style.borderRadius = 'var(--mf-radius-control, 2px)';
      opt.style.background = isCurrent ? 'var(--mf-accent)' : 'transparent';
      opt.style.color = isCurrent ? 'var(--mf-accent-ink)' : 'var(--mf-panel-text, var(--mf-text))';
      opt.style.fontSize = 'var(--mf-type-value, 11.5px)';
      opt.style.fontWeight = isCurrent ? '700' : '500';
      opt.style.cursor = 'pointer';
      opt.style.textAlign = 'left';

      const nameSpan = document.createElement('span');
      nameSpan.textContent = item.name;
      const modeSpan = document.createElement('span');
      modeSpan.textContent = item.mode;
      modeSpan.style.fontSize = 'var(--mf-type-caption, 9.5px)';
      modeSpan.style.fontFamily = 'var(--mf-mono)';
      modeSpan.style.opacity = isCurrent ? '0.9' : '0.68';
      opt.append(nameSpan, modeSpan);
      opt.addEventListener('pointerenter', () => {
        highlightedIdx = i;
        syncDrawerHighlight(false);
      });
      opt.addEventListener('click', () => selectTheme(item.id));
      drawerOptions.push(opt);
      drawer.append(opt);
    }

    drawer.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeDrawer(true);
        return;
      }
      if (!themes.length) return;
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = (highlightedIdx + 1 + themes.length) % themes.length;
        syncDrawerHighlight(true);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = (highlightedIdx - 1 + themes.length) % themes.length;
        syncDrawerHighlight(true);
        return;
      }
      if (e.key === 'Home') {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = 0;
        syncDrawerHighlight(true);
        return;
      }
      if (e.key === 'End') {
        e.preventDefault();
        e.stopPropagation();
        highlightedIdx = themes.length - 1;
        syncDrawerHighlight(true);
        return;
      }
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        e.stopPropagation();
        const picked = themes[highlightedIdx];
        if (picked) selectTheme(picked.id, { closeDrawer: true, restoreFocus: true });
        return;
      }
      if (!e.ctrlKey && !e.metaKey && !e.altKey) {
        const hit = findTypeaheadThemeIndex(e.key, highlightedIdx);
        if (hit >= 0) {
          e.preventDefault();
          e.stopPropagation();
          highlightedIdx = hit;
          syncDrawerHighlight(true);
        }
      }
    });

    const portalHost = document.body ?? root;
    portalHost.append(drawer);
    activeDrawer = drawer;
    highlightedIdx = Math.max(
      0,
      themes.findIndex((t) => t.id === activeId),
    );
    syncDrawerHighlight(false);
    cleanupDialogFocus = bindDialogFocus(drawer, trigger, {
      label: prefixLabel || 'Theme',
      onClose: () => closeDrawer(true),
    });
    const activeOpt = drawerOptions[highlightedIdx];
    if (activeOpt) activeOpt.focus?.({ preventScroll: true });
    else drawer.focus?.({ preventScroll: true });
  }

  function render() {
    if (disposed) return;
    syncTriggerDisplay();
    if (drawerOpen) {
      if (activeDrawer) syncDrawerHighlight(false);
      else renderDrawer();
    } else {
      removeDrawer();
    }
  }

  const onDocPointer = (e) => {
    if (drawerOpen && !root.contains?.(e.target) && !activeDrawer?.contains?.(e.target)) {
      closeDrawer(false);
    }
  };
  document.addEventListener?.('pointerdown', onDocPointer);
  const unsubTheme = onThemeChange(() => {
    if (disposed) return;
    syncTriggerDisplay();
    if (drawerOpen && activeDrawer) {
      highlightedIdx = Math.max(
        0,
        themes.findIndex((t) => t.id === activeId),
      );
      syncDrawerHighlight(false);
    }
  });
  render();

  return finishMount(
    {
      element,
      getThemeId: () => activeId,
      getThemeLabel: () => activeName,
      setTheme(id) {
        return selectTheme(id, { closeDrawer: true, restoreFocus: false });
      },
      setThemes(next) {
        themes = normalizeThemes(next);
        syncTriggerDisplay();
        if (drawerOpen) renderDrawer();
      },
      open: openDrawer,
      close: () => closeDrawer(false),
      destroy() {
        disposed = true;
        clearTimeout(typeaheadTimer);
        removeDrawer();
        document.removeEventListener?.('pointerdown', onDocPointer);
        unsubTheme();
        element.replaceChildren();
      },
    },
    spec,
  );
}
