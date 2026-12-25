// @ts-self-types="./gesture-commits.d.ts"
/** Values sent while a control moves are not history. When the pointer is
 * released (or, without a pointer, once the control rests) each moved
 * parameter is committed once as an undoable edit from where it began. */
export function createGestureCommits({
  valueOf,
  commit,
  onCancel,
  target = globalThis.window,
  rest = 300,
}) {
  // Independent pointer sessions keyed by pointerId so simultaneous touches
  // from different origins never flush together or leak across cancels.
  const sessions = new Map();
  // Active pointerIds in press order (most recent last) for inferring the
  // owning pointer when callers don't pass an explicit pointerId to move().
  const pointerOrder = [];
  // Non-pointer (keyboard/wheel/programmatic) rest-debounced buckets keyed by origin.
  const restBuckets = new Map();
  let lastPointerId = 0;

  const removePointerOrder = (pid) => {
    const idx = pointerOrder.indexOf(pid);
    if (idx !== -1) pointerOrder.splice(idx, 1);
  };

  const emitEdits = (moved, origin) => {
    if (!moved.size) return;
    const edits = [...moved]
      .filter(([, m]) => m.from !== m.value)
      .map(([path, m]) => ({ path, value: m.value, from: m.from }));
    moved.clear();
    if (edits.length) commit(edits, origin);
  };

  const flushSession = (pid) => {
    const session = sessions.get(pid);
    if (!session) return;
    clearTimeout(session.timer);
    session.timer = null;
    sessions.delete(pid);
    removePointerOrder(pid);
    if (!session.moved.size) return;
    emitEdits(session.moved, session.origin);
  };

  const cancelSession = (pid) => {
    const session = sessions.get(pid);
    if (!session) return;
    clearTimeout(session.timer);
    session.timer = null;
    sessions.delete(pid);
    removePointerOrder(pid);
    if (typeof onCancel === 'function' && session.moved.size) {
      const cancelled = [...session.moved].map(([path, m]) => ({
        path,
        value: m.value,
        from: m.from,
      }));
      session.moved.clear();
      onCancel(cancelled, session.origin);
    } else {
      session.moved.clear();
    }
  };

  const flushRestBucket = (origin) => {
    const bucket = restBuckets.get(origin);
    if (!bucket) return;
    clearTimeout(bucket.timer);
    bucket.timer = null;
    restBuckets.delete(origin);
    emitEdits(bucket.moved, origin);
  };

  const resolvePointerId = (e) => (e && e.pointerId != null ? e.pointerId : lastPointerId);

  const down = (e) => {
    const pid = e && e.pointerId != null ? e.pointerId : 0;
    lastPointerId = pid;
    const prev = sessions.get(pid);
    if (prev) {
      clearTimeout(prev.timer);
      prev.timer = null;
    }
    sessions.set(pid, {
      pointerId: pid,
      origin: undefined,
      hasOrigin: false,
      moved: new Map(),
      releasing: false,
      timer: null,
    });
    removePointerOrder(pid);
    pointerOrder.push(pid);
  };

  // Commit after the release has been handled: a face often sends its final
  // value from its own pointer-up handler, which belongs to the same gesture.
  const up = (e) => {
    const pid = resolvePointerId(e);
    const session = sessions.get(pid);
    if (!session) return;
    session.releasing = true;
    clearTimeout(session.timer);
    session.timer = setTimeout(() => flushSession(pid), 0);
  };

  const cancel = (e) => {
    const pid = resolvePointerId(e);
    cancelSession(pid);
  };

  const findSessionForMove = (edits, origin, pointerId) => {
    if (pointerId != null && sessions.has(pointerId)) {
      const direct = sessions.get(pointerId);
      if (!direct.hasOrigin) {
        direct.origin = origin;
        direct.hasOrigin = true;
      }
      return direct;
    }
    // 1. Prefer an existing session already bound to this origin (most recent first).
    for (let i = pointerOrder.length - 1; i >= 0; i--) {
      const s = sessions.get(pointerOrder[i]);
      if (s && s.hasOrigin && s.origin === origin) return s;
    }
    // 2. Claim the most recently pressed unclaimed pointer session.
    for (let i = pointerOrder.length - 1; i >= 0; i--) {
      const s = sessions.get(pointerOrder[i]);
      if (s && !s.hasOrigin && !s.releasing) {
        s.origin = origin;
        s.hasOrigin = true;
        return s;
      }
    }
    // 3. Fall back to a session that already owns one of the edited paths.
    for (let i = pointerOrder.length - 1; i >= 0; i--) {
      const s = sessions.get(pointerOrder[i]);
      if (s && edits.some((edit) => s.moved.has(edit.path))) return s;
    }
    return null;
  };

  if (target) {
    target.addEventListener('pointerdown', down, true);
    target.addEventListener('pointerup', up, true);
    target.addEventListener('pointercancel', cancel, true);
  }

  return {
    move(edits, origin, options) {
      const explicitPid =
        options && options.pointerId != null
          ? options.pointerId
          : edits.find((edit) => edit && edit.pointerId != null)?.pointerId;
      const session = findSessionForMove(edits, origin, explicitPid);
      if (session) {
        for (const { path, value } of edits) {
          const from = session.moved.get(path)?.from ?? valueOf(path);
          if (from !== undefined) session.moved.set(path, { from, value });
        }
        return;
      }
      let bucket = restBuckets.get(origin);
      if (!bucket) {
        bucket = { moved: new Map(), timer: null };
        restBuckets.set(origin, bucket);
      }
      for (const { path, value } of edits) {
        const from = bucket.moved.get(path)?.from ?? valueOf(path);
        if (from !== undefined) bucket.moved.set(path, { from, value });
      }
      clearTimeout(bucket.timer);
      bucket.timer = setTimeout(() => flushRestBucket(origin), rest);
    },
    dispose() {
      for (const session of sessions.values()) {
        clearTimeout(session.timer);
        session.moved.clear();
      }
      sessions.clear();
      pointerOrder.length = 0;
      for (const bucket of restBuckets.values()) {
        clearTimeout(bucket.timer);
        bucket.moved.clear();
      }
      restBuckets.clear();
      if (target) {
        target.removeEventListener('pointerdown', down, true);
        target.removeEventListener('pointerup', up, true);
        target.removeEventListener('pointercancel', cancel, true);
      }
    },
  };
}
