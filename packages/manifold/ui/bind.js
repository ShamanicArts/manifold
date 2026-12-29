// @ts-self-types="./bind.d.ts"
// Reactive two-way UI bindings & live audio tap probes for Manifold players.
// Keeps @shamanicarts/manifold pure DSP/runtime while letting any widget in
// @shamanicarts/manifold/ui bind to a live player in one line.
// Zero external dependencies.

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const GESTURE_STEP_KEYS = new Set([
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'PageUp',
  'PageDown',
  'Home',
  'End',
]);

function formatByMeta(meta) {
  if (meta?.choices?.length) {
    const vals = meta.choiceValues ?? meta.choices.map((_, i) => i);
    return (v) => {
      let bestIdx = 0;
      let bestDist = Infinity;
      for (let i = 0; i < vals.length; i++) {
        const d = Math.abs(vals[i] - v);
        if (d < bestDist) {
          bestDist = d;
          bestIdx = i;
        }
      }
      return meta.choices[bestIdx] ?? String(v);
    };
  }
  const unit = meta?.unit ?? '';
  if (unit === 'Hz') {
    return (v) => (v >= 1000 ? `${(v / 1000).toFixed(2)} kHz` : `${Math.round(v)} Hz`);
  }
  if (unit === 'dB' || unit === 'dBTP') {
    return (v) => `${v >= 0 ? '+' : ''}${v.toFixed(1)} ${unit}`;
  }
  if (unit === 's') {
    return (v) => (v < 1 ? `${Math.round(v * 1000)} ms` : `${v.toFixed(2)} s`);
  }
  if (unit === 'ms') {
    return (v) => `${Math.round(v)} ms`;
  }
  if (unit === '%') {
    return (v) => `${Math.round(v * (meta?.max <= 1.01 ? 100 : 1))}%`;
  }
  if (unit) {
    return (v) => `${meta?.discrete ? Math.round(v) : v.toFixed(2)} ${unit}`;
  }
  if (meta?.discrete) {
    return (v) => String(Math.round(v));
  }
  return (v) => v.toFixed(2);
}

// Compact in-place radix-2 real FFT magnitude (dBFS) for driving mountSpectrum
// from lock-free Rust AudioTap time-domain frames.
function computeSpectrumDb(samples, outBins) {
  const n = 256;
  const re = new Float32Array(n);
  const im = new Float32Array(n);
  const offset = Math.max(0, samples.length - n);
  for (let i = 0; i < n; i++) {
    const w = 0.5 * (1 - Math.cos((2 * Math.PI * i) / (n - 1)));
    re[i] = (samples[offset + i] ?? 0) * w;
  }
  // Bit reversal
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      const tr = re[i];
      re[i] = re[j];
      re[j] = tr;
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const ang = (-2 * Math.PI) / len;
    const wlenRe = Math.cos(ang);
    const wlenIm = Math.sin(ang);
    for (let i = 0; i < n; i += len) {
      let wRe = 1;
      let wIm = 0;
      const half = len >> 1;
      for (let j = 0; j < half; j++) {
        const uRe = re[i + j];
        const uIm = im[i + j];
        const vRe = re[i + j + half] * wRe - im[i + j + half] * wIm;
        const vIm = re[i + j + half] * wIm + im[i + j + half] * wRe;
        re[i + j] = uRe + vRe;
        im[i + j] = uIm + vIm;
        re[i + j + half] = uRe - vRe;
        im[i + j + half] = uIm - vIm;
        const nextRe = wRe * wlenRe - wIm * wlenIm;
        wIm = wRe * wlenIm + wIm * wlenRe;
        wRe = nextRe;
      }
    }
  }
  const halfBins = n >> 1;
  const out = new Float32Array(outBins);
  for (let b = 0; b < outBins; b++) {
    const f0 = Math.floor(Math.pow(halfBins, b / outBins));
    const f1 = Math.max(f0 + 1, Math.floor(Math.pow(halfBins, (b + 1) / outBins)));
    let peak = 1e-6;
    for (let k = clamp(f0, 1, halfBins - 1); k < Math.min(halfBins, f1); k++) {
      const mag = Math.hypot(re[k], im[k]) / (n * 0.25);
      if (mag > peak) peak = mag;
    }
    out[b] = clamp(20 * Math.log10(peak), -96, 0);
  }
  return out;
}

function linearToDb(lin) {
  return lin <= 1e-4 ? -60 : clamp(20 * Math.log10(lin), -60, 12);
}

function dbToLinear(db) {
  return db <= -59.5 ? 0 : Math.pow(10, db / 20);
}

export function createBindings(player, options = {}) {
  if (!player || typeof player.setControl !== 'function') {
    throw new TypeError('createBindings expects a Manifold player or BrowserDeviceHost');
  }

  let destroyed = false;
  const controlSubs = new Map(); // controlName -> Set<(value) => void>
  const pendingSeq = new Map(); // controlName -> number
  const tapBindings = new Set(); // { target, frames, onSnapshot }
  const presetBars = new Set();
  const mountedHandles = new Set();
  const hasGestures =
    typeof player.beginGesture === 'function' || typeof player.endGesture === 'function';
  const activeGestures = new Set();
  const gestureCleanups = new Set();

  function gesturePathOf(name) {
    return player.controls?.[name]?.path ?? name;
  }

  function beginGesture(path) {
    if (destroyed || !hasGestures || !path || activeGestures.has(path)) return;
    activeGestures.add(path);
    player.beginGesture?.(path);
  }

  function endGesture(path) {
    if (!hasGestures || !path || !activeGestures.has(path)) return;
    activeGestures.delete(path);
    player.endGesture?.(path);
  }

  function attachDomGesture(el, paths) {
    if (!hasGestures || !el || typeof el.addEventListener !== 'function') return () => {};
    const list = paths.filter(Boolean);
    if (!list.length) return () => {};
    let pointerActive = false;
    let pointerId = null;
    let keyActive = false;
    const onPointerDown = (e) => {
      if (pointerActive && pointerId !== null && pointerId !== (e?.pointerId ?? null)) return;
      if (e?.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
      pointerActive = true;
      pointerId = e?.pointerId ?? null;
      for (const p of list) beginGesture(p);
    };
    const onPointerEnd = (e) => {
      if (!pointerActive) return;
      if (pointerId !== null && e?.pointerId !== undefined && e.pointerId !== pointerId) return;
      pointerActive = false;
      pointerId = null;
      if (!keyActive) {
        for (const p of list) endGesture(p);
      }
    };
    const onKeyDown = (e) => {
      if (!GESTURE_STEP_KEYS.has(e?.key)) return;
      keyActive = true;
      for (const p of list) beginGesture(p);
    };
    const onKeyUp = (e) => {
      if (!keyActive) return;
      if (e?.key && !GESTURE_STEP_KEYS.has(e.key)) return;
      keyActive = false;
      if (!pointerActive) {
        for (const p of list) endGesture(p);
      }
    };
    const onBlur = () => {
      if (!pointerActive && !keyActive) return;
      pointerActive = false;
      pointerId = null;
      keyActive = false;
      for (const p of list) endGesture(p);
    };
    el.addEventListener('pointerdown', onPointerDown, true);
    el.addEventListener('pointerup', onPointerEnd);
    el.addEventListener('pointercancel', onPointerEnd);
    el.addEventListener('lostpointercapture', onPointerEnd);
    el.addEventListener('keydown', onKeyDown, true);
    el.addEventListener('keyup', onKeyUp);
    el.addEventListener('blur', onBlur);
    const detach = () => {
      el.removeEventListener('pointerdown', onPointerDown, true);
      el.removeEventListener('pointerup', onPointerEnd);
      el.removeEventListener('pointercancel', onPointerEnd);
      el.removeEventListener('lostpointercapture', onPointerEnd);
      el.removeEventListener('keydown', onKeyDown, true);
      el.removeEventListener('keyup', onKeyUp);
      el.removeEventListener('blur', onBlur);
      if (pointerActive || keyActive) {
        pointerActive = false;
        pointerId = null;
        keyActive = false;
        for (const p of list) endGesture(p);
      }
      gestureCleanups.delete(detach);
    };
    gestureCleanups.add(detach);
    return detach;
  }

  // Undo / Redo + A/B snapshot state
  const history = [];
  let historyIdx = -1;
  let activeSlot = 'A';
  const slots = { A: { ...(player.values ?? {}) }, B: { ...(player.values ?? {}) } };
  let activePresetId = player.presets?.[0]?.name ?? '';
  let presetDirty = false;
  let suppressHistory = false;

  function snapshotValues() {
    return { ...(player.values ?? {}) };
  }

  function pushHistory(prev, next) {
    if (suppressHistory) return;
    history.splice(historyIdx + 1);
    history.push({ prev, next });
    if (history.length > 64) history.shift();
    historyIdx = history.length - 1;
    presetDirty = true;
    syncPresetBars();
  }

  function syncPresetBars() {
    for (const bar of presetBars) {
      bar.setDirty?.(presetDirty);
      bar.setSlot?.(activeSlot);
      bar.setActivePreset?.(activePresetId);
      bar.setHistoryState?.({
        canUndo: historyIdx >= 0,
        canRedo: historyIdx < history.length - 1,
      });
    }
  }

  function notifyControl(name, value) {
    const subs = controlSubs.get(name);
    if (!subs) return;
    for (const fn of subs) fn(value);
  }

  function addControlSub(name, fn) {
    if (!controlSubs.has(name)) controlSubs.set(name, new Set());
    controlSubs.get(name).add(fn);
    return () => controlSubs.get(name)?.delete(fn);
  }

  function writeControl(name, value) {
    if (destroyed) return;
    const prev = snapshotValues();
    const seq = (pendingSeq.get(name) ?? 0) + 1;
    pendingSeq.set(name, seq);
    slots[activeSlot][name] = value;

    const p = player.setControl(name, value);
    Promise.resolve(p)
      .then((accepted) => {
        if (destroyed || pendingSeq.get(name) !== seq) return;
        pendingSeq.delete(name);
        const finalVal = accepted ?? value;
        const next = { ...prev, [name]: finalVal };
        pushHistory(prev, next);
      })
      .catch(() => {
        if (pendingSeq.get(name) === seq) pendingSeq.delete(name);
      });
  }

  const unsubPlayer =
    typeof player.onControl === 'function'
      ? player.onControl((change) => {
          if (destroyed || !change?.name) return;
          if (pendingSeq.has(change.name)) return;
          slots[activeSlot][change.name] = change.value;
          notifyControl(change.name, change.value);
        })
      : () => {};

  // Shared rAF loop for live audio tap bindings (only active when taps exist)
  let rafId = 0;
  let tapInFlight = false;
  let lastTapMs = 0;
  const tapIntervalMs = Math.max(16, Math.round(1000 / Number(options.tapFps ?? 30)));

  async function pollTaps() {
    if (destroyed || tapInFlight || tapBindings.size === 0) return;
    tapInFlight = true;
    try {
      const cache = new Map();
      for (const binding of tapBindings) {
        const key = binding.getTarget();
        if (!key) continue;
        let snap = cache.get(key);
        if (!snap) {
          if (typeof key === 'object' && typeof key.getFloatTimeDomainData === 'function') {
            // Direct Web Audio AnalyserNode fallback
            const n = Math.min(key.fftSize, binding.frames);
            const buf = new Float32Array(n);
            key.getFloatTimeDomainData(buf);
            let sq = 0;
            let pk = 0;
            for (let i = 0; i < n; i++) {
              sq += buf[i] * buf[i];
              pk = Math.max(pk, Math.abs(buf[i]));
            }
            const rms = Math.sqrt(sq / Math.max(1, n));
            snap = {
              sampleRate: key.context?.sampleRate ?? 48000,
              left: buf,
              right: buf,
              rmsL: rms,
              rmsR: rms,
              peakL: pk,
              peakR: pk,
              correlation: 1,
            };
          } else if (typeof player.readTap === 'function') {
            snap = await player.readTap(key, binding.frames);
          }
          if (snap) cache.set(key, snap);
        }
        if (snap && !destroyed) binding.onSnapshot(snap);
      }
    } catch {
      // Ignore transient read errors during hot-swap or shutdown
    } finally {
      tapInFlight = false;
    }
  }

  function tickTaps(now) {
    if (destroyed || tapBindings.size === 0) {
      rafId = 0;
      return;
    }
    if (now - lastTapMs >= tapIntervalMs) {
      lastTapMs = now;
      pollTaps();
    }
    if (typeof requestAnimationFrame === 'function') {
      rafId = requestAnimationFrame(tickTaps);
    }
  }

  function ensureTapLoop() {
    if (
      !rafId &&
      !destroyed &&
      tapBindings.size > 0 &&
      typeof requestAnimationFrame === 'function'
    ) {
      rafId = requestAnimationFrame(tickTaps);
    }
  }

  function readMeta(name) {
    return (
      player.controls?.[name] ?? {
        id: name,
        label: name,
        min: 0,
        max: 1,
        default: 0,
        discrete: false,
      }
    );
  }

  function readValue(name, meta) {
    if (player.values && Object.hasOwn(player.values, name)) return player.values[name];
    if (typeof player.getControl === 'function') {
      try {
        return player.getControl(name);
      } catch {
        // Fallback to default
      }
    }
    return meta?.default ?? 0;
  }

  function applyBatch(map) {
    suppressHistory = true;
    const done =
      typeof player.setControls === 'function'
        ? player.setControls(map)
        : Promise.all(Object.entries(map).map(([k, v]) => player.setControl(k, v)));
    return Promise.resolve(done).finally(() => {
      suppressHistory = false;
      for (const [k, v] of Object.entries(map)) notifyControl(k, v);
      syncPresetBars();
    });
  }

  const api = {
    /** Bind any single-value widget (slider, knob, dropdown, segmented, radio, toggle, numberBox). */
    control(name, overrides = {}) {
      const meta = readMeta(name);
      const current = readValue(name, meta);
      const isBool =
        meta.discrete &&
        meta.min === 0 &&
        meta.max === 1 &&
        (!meta.choices || meta.choices.length === 2);
      const optionsList = meta.choices
        ? meta.choices.map((label, i) => ({
            label,
            value: meta.choiceValues?.[i] ?? i,
          }))
        : undefined;
      const userOnChange = overrides.onChange;
      const userOnMount = overrides.onMount;
      const userOnGestureStart = overrides.onGestureStart;
      const userOnGestureEnd = overrides.onGestureEnd;
      const gPath = gesturePathOf(name);

      return {
        label: meta.label ?? name,
        min: meta.min,
        max: meta.max,
        step: meta.discrete ? 1 : undefined,
        scale: meta.scale,
        unit: meta.unit,
        default: meta.default,
        ...(optionsList ? { options: optionsList } : {}),
        value: isBool && typeof overrides.toggleStyle === 'string' ? Boolean(current) : current,
        format: formatByMeta(meta),
        ...overrides,
        onGestureStart: (val) => {
          beginGesture(gPath);
          userOnGestureStart?.(val);
        },
        onGestureEnd: (val, info) => {
          endGesture(gPath);
          userOnGestureEnd?.(val, info);
        },
        onChange: (val) => {
          const num = typeof val === 'boolean' ? (val ? 1 : 0) : Number(val);
          writeControl(name, num);
          userOnChange?.(val);
        },
        onMount: (handle) => {
          mountedHandles.add(handle);
          const detachGesture = attachDomGesture(handle?.element ?? overrides.element, [gPath]);
          const unsub = addControlSub(name, (nextVal) => {
            if (typeof handle.setValue === 'function') {
              handle.setValue(
                isBool && typeof handle.getValue?.() === 'boolean' ? nextVal >= 0.5 : nextVal,
                false,
              );
            }
          });
          const origDestroy = handle.destroy?.bind(handle);
          if (origDestroy) {
            handle.destroy = () => {
              detachGesture();
              endGesture(gPath);
              unsub();
              mountedHandles.delete(handle);
              origDestroy();
            };
          }
          userOnMount?.(handle);
        },
      };
    },

    /** Bind a 4-stage ADSR visualizer (`mountAdsr`) to four named controls. */
    adsr(map, overrides = {}) {
      const keys = ['attack', 'decay', 'sustain', 'release'];
      const initial = {};
      for (const k of keys) {
        const ctrlName = map[k];
        if (ctrlName) initial[k] = readValue(ctrlName, readMeta(ctrlName));
      }
      const userOnChange = overrides.onChange;
      const userOnMount = overrides.onMount;
      const userOnGestureStart = overrides.onGestureStart;
      const userOnGestureEnd = overrides.onGestureEnd;
      const gPaths = keys.filter((k) => Boolean(map[k])).map((k) => gesturePathOf(map[k]));

      return {
        ...initial,
        ...overrides,
        onGestureStart: (val) => {
          for (const p of gPaths) beginGesture(p);
          userOnGestureStart?.(val);
        },
        onGestureEnd: (val, info) => {
          for (const p of gPaths) endGesture(p);
          userOnGestureEnd?.(val, info);
        },
        onChange: (next) => {
          for (const k of keys) {
            const ctrlName = map[k];
            if (ctrlName && next?.[k] !== undefined) writeControl(ctrlName, next[k]);
          }
          userOnChange?.(next);
        },
        onMount: (handle) => {
          mountedHandles.add(handle);
          const detachGesture = attachDomGesture(handle?.element ?? overrides.element, gPaths);
          const unsubs = keys
            .filter((k) => Boolean(map[k]))
            .map((k) =>
              addControlSub(map[k], (v) => {
                handle.setValues?.({ [k]: v });
              }),
            );
          const origDestroy = handle.destroy?.bind(handle);
          if (origDestroy) {
            handle.destroy = () => {
              detachGesture();
              for (const p of gPaths) endGesture(p);
              for (const u of unsubs) u();
              mountedHandles.delete(handle);
              origDestroy();
            };
          }
          userOnMount?.(handle);
        },
      };
    },

    /** Bind a 2D XY pad (`mountXYPad`) to two named controls (auto-normalized 0..1). */
    xy(xName, yName, overrides = {}) {
      const mx = readMeta(xName);
      const my = readMeta(yName);
      const norm = (v, m) => clamp((v - m.min) / Math.max(1e-6, m.max - m.min), 0, 1);
      const denorm = (t, m) => m.min + clamp(t, 0, 1) * (m.max - m.min);
      const userOnChange = overrides.onChange;
      const userOnMount = overrides.onMount;
      const userOnGestureStart = overrides.onGestureStart;
      const userOnGestureEnd = overrides.onGestureEnd;
      const gPaths = [gesturePathOf(xName), gesturePathOf(yName)];

      return {
        xLabel: mx.label ?? xName,
        yLabel: my.label ?? yName,
        x: norm(readValue(xName, mx), mx),
        y: norm(readValue(yName, my), my),
        ...overrides,
        onGestureStart: (...args) => {
          for (const p of gPaths) beginGesture(p);
          userOnGestureStart?.(...args);
        },
        onGestureEnd: (...args) => {
          for (const p of gPaths) endGesture(p);
          userOnGestureEnd?.(...args);
        },
        onChange: (nx, ny) => {
          writeControl(xName, denorm(nx, mx));
          writeControl(yName, denorm(ny, my));
          userOnChange?.(nx, ny);
        },
        onMount: (handle) => {
          mountedHandles.add(handle);
          const detachGesture = attachDomGesture(handle?.element ?? overrides.element, gPaths);
          const syncBoth = () => {
            handle.setValues?.(
              norm(readValue(xName, mx), mx),
              norm(readValue(yName, my), my),
              false,
            );
          };
          const ux = addControlSub(xName, syncBoth);
          const uy = addControlSub(yName, syncBoth);
          const origDestroy = handle.destroy?.bind(handle);
          if (origDestroy) {
            handle.destroy = () => {
              detachGesture();
              for (const p of gPaths) endGesture(p);
              ux();
              uy();
              mountedHandles.delete(handle);
              origDestroy();
            };
          }
          userOnMount?.(handle);
        },
      };
    },

    /** Bind a vertical IEC console fader (`mountFader`) to a gain/dB control + optional live audioTap meter. */
    fader(gainName, overrides = {}) {
      const meta = readMeta(gainName);
      const isDb = meta.unit === 'dB' || meta.min < -1;
      const toFaderDb = (v) => (isDb ? clamp(v, -60, 12) : linearToDb(v));
      const fromFaderDb = (db) =>
        isDb ? clamp(db, meta.min, meta.max) : clamp(dbToLinear(db), meta.min, meta.max);
      const tapKey = overrides.tap;
      const userOnChange = overrides.onChange;
      const userOnMount = overrides.onMount;
      const userOnGestureStart = overrides.onGestureStart;
      const userOnGestureEnd = overrides.onGestureEnd;
      const gPath = gesturePathOf(gainName);

      return {
        label: meta.label ?? gainName,
        value: toFaderDb(readValue(gainName, meta)),
        ...overrides,
        onGestureStart: (db) => {
          beginGesture(gPath);
          userOnGestureStart?.(db);
        },
        onGestureEnd: (db) => {
          endGesture(gPath);
          userOnGestureEnd?.(db);
        },
        onChange: (db) => {
          writeControl(gainName, fromFaderDb(db));
          userOnChange?.(db);
        },
        onMount: (handle) => {
          mountedHandles.add(handle);
          const detachGesture = attachDomGesture(handle?.element ?? overrides.element, [gPath]);
          const unsubCtrl = addControlSub(gainName, (v) => {
            handle.setValue?.(toFaderDb(v), false);
          });
          let tapEntry = null;
          if (tapKey) {
            tapEntry = {
              frames: 256,
              getTarget: () => tapKey,
              onSnapshot: (snap) => {
                handle.setLevel?.(clamp(snap.peakL, 0, 1), clamp(snap.peakR, 0, 1));
              },
            };
            tapBindings.add(tapEntry);
            ensureTapLoop();
          }
          const origDestroy = handle.destroy?.bind(handle);
          if (origDestroy) {
            handle.destroy = () => {
              detachGesture();
              endGesture(gPath);
              unsubCtrl();
              if (tapEntry) tapBindings.delete(tapEntry);
              mountedHandles.delete(handle);
              origDestroy();
            };
          }
          userOnMount?.(handle);
        },
      };
    },

    /** Bind `mountPresetBar` to player presets + A/B parameter snapshots + Undo/Redo history. */
    presetBar(overrides = {}) {
      const list = (player.presets ?? []).map((p) => ({
        id: p.name,
        name: p.name,
        category: p.category ?? 'Factory',
      }));
      const userOnMount = overrides.onMount;

      return {
        presets: list.length ? list : [{ id: 'Init', name: 'Init', category: 'Factory' }],
        activeId: activePresetId || list[0]?.id || 'Init',
        dirty: presetDirty,
        slot: activeSlot,
        canUndo: historyIdx >= 0,
        canRedo: historyIdx < history.length - 1,
        ...overrides,
        onSelect: async (preset) => {
          activePresetId = preset.id;
          presetDirty = false;
          if (typeof player.loadPreset === 'function' && list.some((p) => p.id === preset.id)) {
            suppressHistory = true;
            try {
              await player.loadPreset(preset.id);
              slots[activeSlot] = snapshotValues();
              for (const [k, v] of Object.entries(slots[activeSlot])) notifyControl(k, v);
            } finally {
              suppressHistory = false;
            }
          }
          syncPresetBars();
          overrides.onSelect?.(preset);
        },
        onSlotChange: (nextSlot) => {
          slots[activeSlot] = snapshotValues();
          activeSlot = nextSlot;
          applyBatch(slots[activeSlot]);
          overrides.onSlotChange?.(nextSlot);
        },
        onCopySlot: (from, to) => {
          slots[to] = { ...(from === activeSlot ? snapshotValues() : slots[from]) };
          overrides.onCopySlot?.(from, to);
        },
        onUndo: () => {
          if (historyIdx < 0) return;
          const entry = history[historyIdx--];
          slots[activeSlot] = { ...entry.prev };
          applyBatch(entry.prev);
          overrides.onUndo?.();
        },
        onRedo: () => {
          if (historyIdx >= history.length - 1) return;
          const entry = history[++historyIdx];
          slots[activeSlot] = { ...entry.next };
          applyBatch(entry.next);
          overrides.onRedo?.();
        },
        onMount: (handle) => {
          mountedHandles.add(handle);
          presetBars.add(handle);
          const origDestroy = handle.destroy?.bind(handle);
          if (origDestroy) {
            handle.destroy = () => {
              presetBars.delete(handle);
              mountedHandles.delete(handle);
              origDestroy();
            };
          }
          userOnMount?.(handle);
        },
      };
    },

    /** Bind any live analyzer/scope/meter widget to a lock-free Rust `audioTap` key (or Web Audio AnalyserNode). */
    tap(initialTarget, overrides = {}) {
      let currentTarget = initialTarget;
      const frames = clamp(Math.round(overrides.frames ?? 512), 64, 1024);
      const bins = clamp(Math.round(overrides.bins ?? 96), 16, 256);
      const userOnMount = overrides.onMount;

      return {
        ...overrides,
        setTarget(nextTarget) {
          currentTarget = nextTarget;
        },
        onMount: (handle) => {
          mountedHandles.add(handle);
          let integratedAcc = -14;
          const entry = {
            frames,
            getTarget: () => currentTarget,
            onSnapshot: (snap) => {
              // Automatically drive whichever metering/scope API this widget exposes
              if (typeof handle.pushSamples === 'function' && handle.setTrigger) {
                handle.pushSamples(snap.left);
              } else if (
                typeof handle.pushFrame === 'function' &&
                typeof handle.setMode === 'function'
              ) {
                handle.pushFrame(computeSpectrumDb(snap.left, bins));
              } else if (typeof handle.pushSamples === 'function') {
                handle.pushSamples(snap.left, snap.right);
              } else if (typeof handle.pushMetrics === 'function') {
                const mom = linearToDb((snap.rmsL + snap.rmsR) * 0.5);
                const tp = linearToDb(Math.max(snap.peakL, snap.peakR));
                integratedAcc = integratedAcc * 0.96 + mom * 0.04;
                handle.pushMetrics({
                  momentary: mom,
                  shortTerm: integratedAcc * 0.6 + mom * 0.4,
                  integrated: integratedAcc,
                  truePeak: tp,
                });
              } else if (typeof handle.setValue === 'function') {
                handle.setValue(clamp(Math.max(snap.peakL, snap.peakR), 0, 1));
              }
            },
          };
          tapBindings.add(entry);
          ensureTapLoop();

          // Attach dynamic retargeting directly onto the mounted widget handle too!
          handle.setTapTarget = (nextTarget) => {
            currentTarget = nextTarget;
          };

          const origDestroy = handle.destroy?.bind(handle);
          if (origDestroy) {
            handle.destroy = () => {
              tapBindings.delete(entry);
              mountedHandles.delete(handle);
              origDestroy();
            };
          }
          userOnMount?.(handle);
        },
      };
    },

    /** Force an immediate one-shot poll of all mounted tap bindings (useful for tests & static captures). */
    pollTapsNow: () => pollTaps(),

    /** Tear down all subscriptions and tap polling loops. Pass `{ destroyWidgets: true }` to also destroy mounted widgets. */
    destroy({ destroyWidgets = false } = {}) {
      destroyed = true;
      for (const detach of [...gestureCleanups]) detach();
      gestureCleanups.clear();
      for (const p of [...activeGestures]) endGesture(p);
      unsubPlayer?.();
      if (rafId && typeof cancelAnimationFrame === 'function') cancelAnimationFrame(rafId);
      rafId = 0;
      tapBindings.clear();
      controlSubs.clear();
      presetBars.clear();
      if (destroyWidgets) {
        for (const h of [...mountedHandles]) h.destroy?.();
      }
      mountedHandles.clear();
    },
  };

  return api;
}
