// @ts-self-types="./keyboard.d.ts"
// Presentation-only keyboard with optional scale highlighting and scale-fold mode.
// Note events go to the project's authored controller, or directly to a started Manifold player.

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
        return Promise.resolve(
          request.sendMidi('midi', {
            type: 'noteOn',
            note: event.note,
            velocity: (event.velocity ?? 100) / 127,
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
  const first = component.firstNote ?? 48;
  const count = component.noteCount ?? 25;
  const pointers = new Map();
  const keys = new Map();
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
  element.className = 'manifold-keyboard';
  element.tabIndex = 0;
  element.setAttribute('aria-label', 'Instrument keyboard');

  function inScaleSet() {
    const ivs = SCALE_INTERVALS[scaleState.scale] ?? SCALE_INTERVALS.chromatic;
    return new Set(ivs.map((iv) => (scaleState.root + iv) % 12));
  }

  function releaseAll() {
    for (const note of keys.values()) send({ type: 'note-off', note, owner: owner + ':keys' });
    keys.clear();
    for (const note of pointers.values())
      send({ type: 'note-off', note, owner: owner + ':pointer' });
    pointers.clear();
  }

  function buildKeys() {
    releaseAll();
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
    const endNote = folded ? first + Math.max(count, 24) : first + count;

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
        element.focus();
        button.setPointerCapture(event.pointerId);
        pointers.set(event.pointerId, note);
        button.classList.add('active');
        send({ type: 'note-on', note, owner: owner + ':pointer', velocity: 100 });
      };
      const release = (event) => {
        const held = pointers.get(event.pointerId);
        if (held !== undefined) {
          pointers.delete(event.pointerId);
          button.classList.remove('active');
          send({ type: 'note-off', note: held, owner: owner + ':pointer' });
        }
      };
      button.onpointerup = release;
      button.onpointercancel = release;
      button.onlostpointercapture = release;
    }

    element.style?.setProperty?.('--kb-white-keys', String(Math.max(1, whiteCount)));
  }

  buildKeys();

  const mapping = 'awsedftgyhujkolp;';
  const globalKeys = component.globalKeys !== false;
  const isTextTarget = (target) => {
    if (!target || typeof target !== 'object') return false;
    const tag = String(target.tagName ?? '').toUpperCase();
    return (
      tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || Boolean(target.isContentEditable)
    );
  };
  const onKeyDown = (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (isTextTarget(event.target)) return;
    if (element.offsetParent === null) return;
    const index = mapping.indexOf(event.key.toLowerCase());
    if (index < 0 || index >= playableNotes.length || event.repeat) return;
    event.preventDefault();
    if (!keys.has(event.code)) {
      const note = playableNotes[index];
      keys.set(event.code, note);
      buttons[index]?.classList.add('active');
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
      const b = buttons.find((btn) => Number(btn.dataset.note) === note);
      b?.classList.remove('active');
      send({ type: 'note-off', note, owner: owner + ':keys' });
    }
  };
  window.addEventListener('keyup', up);
  window.addEventListener('blur', releaseAll);
  if (!globalKeys) element.onblur = releaseAll;

  const parent = element.parentElement;
  let panic = null;
  let hint = null;
  if (parent) {
    panic = document.createElement('button');
    panic.type = 'button';
    panic.textContent = 'Release all notes';
    panic.className = 'keyboard-panic';
    panic.onclick = () => {
      releaseAll();
      for (const b of buttons) b.classList.remove('active');
      send({ type: 'panic' });
    };
    parent.append(panic);
    hint = document.createElement('small');
    hint.textContent = globalKeys
      ? 'Keys • A W S E D F T G Y H U J'
      : 'Focus keyboard • A W S E D F T G Y H U J';
    parent.append(hint);
  }

  return {
    sync(notes = []) {
      for (const b of buttons) b.classList.toggle('active', notes.includes(Number(b.dataset.note)));
    },
    setScale(next = {}) {
      if (next.root !== undefined) scaleState.root = normalizeRoot(next.root);
      if (next.scale && SCALE_INTERVALS[next.scale]) scaleState.scale = next.scale;
      if (next.scaleMode) scaleState.scaleMode = next.scaleMode;
      buildKeys();
    },
    destroy() {
      releaseAll();
      if (globalKeys) window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', releaseAll);
      panic?.remove();
      hint?.remove();
    },
  };
}
