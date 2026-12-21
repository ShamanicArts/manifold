// @ts-self-types="./gesture-commits.d.ts"
/** Values sent while a control moves are not history. When the pointer is
 * released (or, without a pointer, once the control rests) each moved
 * parameter is committed once as an undoable edit from where it began. */
export function createGestureCommits({ valueOf, commit, target = globalThis.window, rest = 300 }) {
  const moved = new Map();
  let pointerDown = false,
    releasing = false,
    timer = null;
  const flush = () => {
    clearTimeout(timer);
    timer = null;
    releasing = false;
    if (!moved.size) return;
    const edits = [...moved]
      .filter(([, m]) => m.from !== m.value)
      .map(([path, m]) => ({ path, value: m.value, from: m.from }));
    const origin = [...moved.values()][0].origin;
    moved.clear();
    if (edits.length) commit(edits, origin);
  };
  const down = () => {
    pointerDown = true;
  };
  // Commit after the release has been handled: a face often sends its final
  // value from its own pointer-up handler, which belongs to the same gesture.
  const up = () => {
    pointerDown = false;
    releasing = true;
    clearTimeout(timer);
    timer = setTimeout(flush, 0);
  };
  if (target) {
    target.addEventListener('pointerdown', down, true);
    for (const type of ['pointerup', 'pointercancel']) target.addEventListener(type, up, true);
  }
  return {
    move(edits, origin) {
      for (const { path, value } of edits) {
        const from = moved.get(path)?.from ?? valueOf(path);
        if (from !== undefined) moved.set(path, { from, value, origin });
      }
      if (!pointerDown && !releasing) {
        clearTimeout(timer);
        timer = setTimeout(flush, rest);
      }
    },
    dispose() {
      clearTimeout(timer);
      moved.clear();
      if (target) {
        target.removeEventListener('pointerdown', down, true);
        for (const type of ['pointerup', 'pointercancel'])
          target.removeEventListener(type, up, true);
      }
    },
  };
}
