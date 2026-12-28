// @ts-self-types="./keyboard.d.ts"
// Presentation-only keyboard with octave shifting, scale highlighting/fold, and
// clean separation between software keybed input and external/hardware MIDI display.
// Note events go to the project's authored controller, or directly to a started Manifold player.
import { focusWithoutRing } from './a11y.js';

const SCALE_INTERVALS = Object.freeze({
  chromatic: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
  minor: [0, 2, 3, 5, 7, 8, 10],
  dorian: [0, 2, 3, 5, 7, 9, 10],
  phrygian: [0, 1, 3, 5, 7, 8, 10],
  harmonicMinor: [0, 2, 3, 5, 7, 8, 11],
  melodicMinor: [0, 2, 3, 5, 7, 9, 11],
  major: [0, 2, 4, 5, 7, 9, 11],
  lydian: [0, 2, 4, 6, 7, 9, 11],
  mixolydian: [0, 2, 4, 5, 7, 9, 10],
  minorPentatonic: [0, 3, 5, 7, 10],
  hirajoshi: [0, 2, 3, 7, 8],
});

const SCALE_ALIASES = Object.freeze({
  'natural-minor': 'minor',
  aeolian: 'minor',
  'harmonic-minor': 'harmonicMinor',
  'melodic-minor': 'melodicMinor',
  'minor-pentatonic': 'minorPentatonic',
  pentatonic: 'minorPentatonic',
  ionian: 'major',
});

function resolveScaleKey(scale) {
  if (!scale || typeof scale !== 'string') return 'chromatic';
  const trimmed = scale.trim();
  if (SCALE_INTERVALS[trimmed]) return trimmed;
  const lower = trimmed.toLowerCase();
  if (SCALE_INTERVALS[lower]) return lower;
  return SCALE_ALIASES[lower] ?? 'chromatic';
}

const NOTE_LABELS = ['C', 'C♯', 'D', 'E♭', 'E', 'F', 'F♯', 'G', 'A♭', 'A', 'B♭', 'B'];

function formatMidiNote(note) {
  const n = Math.max(0, Math.min(127, Math.round(note)));
  return `${NOTE_LABELS[n % 12]}${Math.floor(n / 12) - 1}`;
}

function normalizeRoot(root) {
  if (typeof root === 'number' && Number.isFinite(root)) return ((Math.round(root) % 12) + 12) % 12;
  if (typeof root === 'string') {
    const k = root.trim().toUpperCase().replace('♯', '#').replace('♭', 'B');
    const m = {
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
    if (k in m) return m[k];
  }
  return 0;
}

function makeSender(request, onError) {
  if (typeof request === 'function') {
    return (event) =>
      Promise.resolve(request({ operation: 'event.send', event, origin: 'retained' })).catch(
        onError,
      );
  }
  if (request && typeof request.sendMidi === 'function') {
    return (event) => {
      if (event.type === 'note-on') {
        const vel = Math.max(1, Math.min(127, Math.round(event.velocity ?? 100)));
        return Promise.resolve(
          request.sendMidi('midi', {
            type: 'noteOn',
            note: event.note,
            velocity: vel,
          }),
        ).catch(onError);
      }
      if (event.type === 'note-off') {
        return Promise.resolve(
          request.sendMidi('midi', { type: 'noteOff', note: event.note, velocity: 0 }),
        ).catch(onError);
      }
      if (event.type === 'panic') {
        return Promise.resolve(request.sendMidi('midi', { type: 'allNotesOff' })).catch(onError);
      }
    };
  }
  return () => {};
}

export function mountKeyboard(element, component = {}, request, onError = console.error) {
  const count = Math.max(12, Math.min(61, Math.round(component.noteCount ?? 25)));
  const clampFirst = (n) => Math.max(0, Math.min(127 - count, Math.round(n)));
  let first = clampFirst(component.firstNote ?? 48);

  const pointers = new Map();
  const keys = new Map();
  const externalNotes = new Set();
  let buttons = [];
  let playableNotes = [];

  const resolvedScale = resolveScaleKey(component.scale);
  const scaleState = {
    root: normalizeRoot(component.root ?? 0),
    scale: resolvedScale,
    scaleMode: component.scaleMode ?? (resolvedScale !== 'chromatic' ? 'highlight' : 'off'),
  };

  const send = makeSender(request ?? component.player, onError);
  const owner = 'retained:' + (component.id ?? 'keyboard');
  const compact = Boolean(component.compact);
  const showToolbar = component.showToolbar !== false && !compact;
  element.classList.add('manifold-keyboard');
  if (compact) element.classList.add('is-compact');
  element.tabIndex = 0;
  element.setAttribute('aria-label', 'Instrument keyboard');

  let rangeBadge = null;
  let oorBadge = null;

  function inScaleSet() {
    const ivs = SCALE_INTERVALS[scaleState.scale] ?? SCALE_INTERVALS.chromatic;
    return new Set(ivs.map((iv) => (scaleState.root + iv) % 12));
  }

  function renderActive() {
    const softNotes = new Set();
    for (const n of keys.values()) softNotes.add(n);
    for (const n of pointers.values()) softNotes.add(n);

    for (const b of buttons) {
      const note = Number(b.dataset.note);
      const isSoft = softNotes.has(note);
      const isExt = externalNotes.has(note);
      b.classList.toggle('active', isSoft || isExt);
      b.classList.toggle('is-external', isExt && !isSoft);
    }

    if (oorBadge) {
      const lo = playableNotes[0] ?? first;
      const hi = playableNotes[playableNotes.length - 1] ?? first + count - 1;
      const below = [];
      const above = [];
      for (const n of externalNotes) {
        if (n < lo) below.push(n);
        else if (n > hi) above.push(n);
      }
      below.sort((a, b) => a - b);
      above.sort((a, b) => a - b);
      const parts = [];
      if (below.length) parts.push(`◀ ${below.map(formatMidiNote).join(' ')}`);
      if (above.length) parts.push(`${above.map(formatMidiNote).join(' ')} ▶`);
      oorBadge.textContent = parts.join(' · ');
      oorBadge.style.display = parts.length ? '' : 'none';
    }
  }

  function updateRangeBadge() {
    if (!rangeBadge) return;
    const lo = playableNotes[0] ?? first;
    const hi = playableNotes[playableNotes.length - 1] ?? first + count - 1;
    rangeBadge.textContent = `${formatMidiNote(lo)}–${formatMidiNote(hi)}`;
  }

  function releaseSoftware() {
    for (const note of keys.values()) send({ type: 'note-off', note, owner: owner + ':keys' });
    keys.clear();
    for (const note of pointers.values())
      send({ type: 'note-off', note, owner: owner + ':pointer' });
    pointers.clear();
    renderActive();
  }

  function buildKeys() {
    releaseSoftware();
    if (typeof element.replaceChildren === 'function') element.replaceChildren();
    else element.textContent = '';
    buttons = [];
    playableNotes = [];

    const allowed = inScaleSet();
    const folded = scaleState.scaleMode === 'fold' && scaleState.scale !== 'chromatic';
    const highlight = scaleState.scaleMode === 'highlight' && scaleState.scale !== 'chromatic';

    element.classList?.toggle?.('is-folded', folded);
    element.classList?.toggle?.('is-scale-highlight', highlight);

    let whiteCount = 0;
    const endNote = Math.min(128, folded ? first + Math.max(count, 24) : first + count);

    for (let note = first; note < endNote; note++) {
      const pc = ((note % 12) + 12) % 12;
      const inScale = allowed.has(pc);
      const isRoot = pc === scaleState.root;
      if (folded && !inScale) continue;

      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.note = String(note);
      const oct = Math.floor(note / 12) - 1;

      if (folded) {
        button.className = isRoot ? 'scale-key is-scale-root' : 'scale-key is-in-scale';
        button.textContent = `${NOTE_LABELS[pc]}${oct}`;
        whiteCount++;
      } else {
        const sharp = [1, 3, 6, 8, 10].includes(pc);
        if (!sharp) whiteCount++;
        const classes = [sharp ? 'black-key' : 'white-key'];
        if (highlight) {
          if (isRoot) classes.push('is-scale-root');
          else if (inScale) classes.push('is-in-scale');
          else classes.push('is-out-scale');
        }
        button.className = classes.join(' ');
        button.textContent =
          pc === 0 || (highlight && isRoot && !sharp) ? `${NOTE_LABELS[pc]}${oct}` : '';
      }

      button.setAttribute('aria-label', `${NOTE_LABELS[pc]}${oct} (MIDI ${note})`);
      button.style.touchAction = 'none';
      button.style.userSelect = 'none';
      button.style.webkitUserSelect = 'none';
      button.style.webkitTouchCallout = 'none';
      element.append(button);
      buttons.push(button);
      playableNotes.push(note);

      button.onpointerdown = (event) => {
        event.preventDefault();
        focusWithoutRing(element);
        button.setPointerCapture(event.pointerId);
        pointers.set(event.pointerId, note);
        renderActive();
        send({ type: 'note-on', note, owner: owner + ':pointer', velocity: 100 });
      };
      const release = (event) => {
        const held = pointers.get(event.pointerId);
        if (held !== undefined) {
          pointers.delete(event.pointerId);
          renderActive();
          send({ type: 'note-off', note: held, owner: owner + ':pointer' });
        }
      };
      button.onpointerup = release;
      button.onpointercancel = release;
      button.onlostpointercapture = release;
    }

    element.style?.setProperty?.('--kb-white-keys', String(Math.max(1, whiteCount)));
    updateRangeBadge();
    renderActive();
  }

  function setFirstNote(nextFirst) {
    const clamped = clampFirst(nextFirst);
    if (clamped === first) return first;
    first = clamped;
    buildKeys();
    component.onOctaveChange?.(first);
    return first;
  }

  function shiftOctave(delta) {
    return setFirstNote(first + Math.round(delta) * 12);
  }

  buildKeys();

  const mapping = 'awsedftgyhujkolp;';
  const globalKeys = component.globalKeys !== false;
  const OPEN_OVERLAY_SELECTOR =
    '[role="listbox"], [role="menu"], [role="menuitem"], [role="option"], [role="dialog"], .mf-ss-menu, .mf-theme-switcher-drawer, .mf-preset-drawer, .mf-dropdown-overlay, .mf-cat-picker';
  const BLOCKED_ROLES = new Set([
    'listbox',
    'menu',
    'menuitem',
    'option',
    'dialog',
    'searchbox',
    'textbox',
  ]);
  const isVisibleOverlay = (node) =>
    Boolean(
      node && !node.hidden && !node.hasAttribute?.('hidden') && node.style?.display !== 'none',
    );
  const isTextTarget = (target) => {
    if (!target || typeof target !== 'object') return false;
    const tag = String(target.tagName ?? '').toUpperCase();
    if (
      tag === 'INPUT' ||
      tag === 'TEXTAREA' ||
      tag === 'SELECT' ||
      Boolean(target.isContentEditable)
    ) {
      return true;
    }
    const role = String(target.getAttribute?.('role') ?? '').toLowerCase();
    if (BLOCKED_ROLES.has(role) && isVisibleOverlay(target)) return true;
    if (role === 'combobox' && target.getAttribute?.('aria-expanded') === 'true') {
      return true;
    }
    if (typeof target.closest === 'function') {
      const overlay = target.closest(OPEN_OVERLAY_SELECTOR);
      if (isVisibleOverlay(overlay)) return true;
    }
    return false;
  };
  const onKeyDown = (event) => {
    if (event.defaultPrevented) return;
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (isTextTarget(event.target)) return;
    if (element.offsetParent === null) return;
    const lower = event.key.toLowerCase();
    if (!event.repeat && lower === 'z') {
      event.preventDefault();
      shiftOctave(-1);
      return;
    }
    if (!event.repeat && lower === 'x') {
      event.preventDefault();
      shiftOctave(1);
      return;
    }
    const index = mapping.indexOf(lower);
    if (index < 0 || index >= playableNotes.length || event.repeat) return;
    event.preventDefault();
    if (!keys.has(event.code)) {
      const note = playableNotes[index];
      keys.set(event.code, note);
      renderActive();
      send({ type: 'note-on', note, owner: owner + ':keys', velocity: 100 });
    }
  };
  if (globalKeys) {
    window.addEventListener('keydown', onKeyDown);
  } else {
    element.onkeydown = onKeyDown;
  }
  const up = (event) => {
    const note = keys.get(event.code);
    if (note !== undefined) {
      keys.delete(event.code);
      renderActive();
      send({ type: 'note-off', note, owner: owner + ':keys' });
    }
  };
  window.addEventListener('keyup', up);
  window.addEventListener('blur', releaseSoftware);
  if (!globalKeys) element.onblur = releaseSoftware;

  const parent = element.parentElement;
  let footer = null;
  if (parent && showToolbar) {
    footer = document.createElement('div');
    footer.className = 'keyboard-toolbar';

    const octDown = document.createElement('button');
    octDown.type = 'button';
    octDown.className = 'keyboard-oct-btn';
    octDown.textContent = 'Oct −';
    octDown.title = 'Shift on-screen / QWERTY keyboard down 1 octave (Z)';
    octDown.onclick = () => shiftOctave(-1);

    rangeBadge = document.createElement('span');
    rangeBadge.className = 'keyboard-range';

    const octUp = document.createElement('button');
    octUp.type = 'button';
    octUp.className = 'keyboard-oct-btn';
    octUp.textContent = 'Oct +';
    octUp.title = 'Shift on-screen / QWERTY keyboard up 1 octave (X)';
    octUp.onclick = () => shiftOctave(1);

    const panic = document.createElement('button');
    panic.type = 'button';
    panic.textContent = 'Release all notes';
    panic.className = 'keyboard-panic';
    panic.onclick = () => {
      releaseSoftware();
      externalNotes.clear();
      renderActive();
      send({ type: 'panic' });
    };

    oorBadge = document.createElement('span');
    oorBadge.className = 'keyboard-oor';
    oorBadge.style.display = 'none';

    const hint = document.createElement('small');
    hint.className = 'keyboard-hint';
    hint.textContent = globalKeys ? 'Keys A–K · Z/X octave' : 'Focus keyboard · A–K · Z/X octave';

    footer.append(octDown, rangeBadge, octUp, panic, oorBadge, hint);
    parent.append(footer);
    updateRangeBadge();
  }

  return {
    sync(notes = []) {
      externalNotes.clear();
      for (const n of notes) {
        if (Number.isFinite(n)) externalNotes.add(Math.round(n));
      }
      renderActive();
    },
    setFirstNote,
    getFirstNote() {
      return first;
    },
    setOctave(oct) {
      return setFirstNote(12 * (Math.round(oct) + 1));
    },
    shiftOctave,
    setScale(next = {}) {
      if (next.root !== undefined) scaleState.root = normalizeRoot(next.root);
      if (next.scale && SCALE_INTERVALS[next.scale]) scaleState.scale = next.scale;
      if (next.scaleMode) scaleState.scaleMode = next.scaleMode;
      buildKeys();
    },
    destroy() {
      releaseSoftware();
      if (globalKeys) window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', releaseSoftware);
      footer?.remove();
    },
  };
}
