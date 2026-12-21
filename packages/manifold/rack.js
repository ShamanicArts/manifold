// @ts-self-types="./rack.d.ts"
// Immutable composable Rack builder (`createRack`) that compiles a list of
// portable Manifold Modules (Device + optional face/layout) and typed patches
// directly into a standard Manifold `Device` with optional inter-stage `audioTap`
// probes. Runs identically in headless Node, browser (`replaceDevice`), and
// native CLAP/VST3/AUv2 export.

import { createDevice, createEffect, createInstrument, isDevice } from './device.js';

function normalizeModule(entry, fallbackKey) {
  if (isDevice(entry)) {
    return {
      key: fallbackKey ?? entry.id ?? 'module',
      module: {
        id: entry.id,
        name: entry.name ?? entry.id,
        kind: entry.inputs?.midi ? 'SOURCE' : 'FX',
        palette: 'cyan',
        device: entry,
      },
      bypassed: false,
      layout: null,
    };
  }
  if (!entry || typeof entry !== 'object') {
    throw new TypeError('Rack module must be a Device or { id, name, device, face?, layout? }');
  }
  const mod = entry.module ?? entry;
  if (!isDevice(mod.device)) {
    throw new TypeError(`Rack module "${mod.id ?? fallbackKey}" must provide a Manifold Device`);
  }
  return {
    key: entry.key ?? fallbackKey ?? mod.id ?? mod.device.id,
    module: mod,
    bypassed: Boolean(entry.bypassed),
    layout: entry.layout ? { ...entry.layout } : null,
  };
}

function uniqueKey(existing, base) {
  const clean = String(base || 'mod').replace(/[^a-zA-Z0-9_-]/g, '_');
  if (!existing.has(clean)) return clean;
  let i = 2;
  while (existing.has(`${clean}_${i}`)) i++;
  return `${clean}_${i}`;
}

function defaultGridLayout(index, cols = 12, span = 4, rowSpan = 3) {
  const perRow = Math.max(1, Math.floor(cols / span));
  return {
    col: (index % perRow) * span,
    row: Math.floor(index / perRow) * rowSpan,
    colSpan: span,
    rowSpan,
  };
}

export function createRack(spec = {}) {
  const id = spec.id ?? 'manifold-rack';
  const name = spec.name ?? 'Manifold Rack';
  const kind = spec.kind === 'effect' ? 'effect' : 'instrument';
  const probed = spec.probed !== false;
  const gridCols = Math.max(4, Math.round(spec.cols ?? 12));

  const used = new Set();
  const entries = (spec.modules ?? []).map((raw, idx) => {
    const norm = normalizeModule(raw, raw?.key ?? raw?.id ?? `mod_${idx + 1}`);
    const key = uniqueKey(used, norm.key);
    used.add(key);
    const span = norm.layout?.colSpan ?? norm.module.layout?.colSpan ?? 4;
    const rSpan = norm.layout?.rowSpan ?? norm.module.layout?.rowSpan ?? 3;
    return Object.freeze({
      key,
      module: norm.module,
      bypassed: norm.bypassed,
      layout: Object.freeze({
        ...defaultGridLayout(idx, gridCols, span, rSpan),
        ...(norm.module.layout ?? {}),
        ...(norm.layout ?? {}),
      }),
    });
  });

  const patches = Object.freeze(
    (spec.patches ?? []).map((p) =>
      Object.freeze({
        from: p.from,
        to: p.to,
        signal: p.signal ?? 'cv',
        ...(p.colour ? { colour: p.colour } : {}),
      }),
    ),
  );

  function rebuild(nextEntries, nextPatches = patches) {
    return createRack({
      id,
      name,
      kind,
      probed,
      cols: gridCols,
      modules: nextEntries,
      patches: nextPatches,
    });
  }

  const rack = {
    id,
    name,
    kind,
    probed,
    cols: gridCols,
    modules: Object.freeze(entries),
    patches,

    insert(moduleOrDevice, opts = {}) {
      const idx =
        opts.at !== undefined
          ? Math.max(0, Math.min(entries.length, Math.round(opts.at)))
          : entries.length;
      const norm = normalizeModule(moduleOrDevice, opts.key);
      const next = [...entries];
      next.splice(idx, 0, {
        key: opts.key ?? norm.key,
        module: norm.module,
        bypassed: Boolean(opts.bypassed),
        layout: opts.layout ?? norm.layout,
      });
      return rebuild(next);
    },

    remove(key) {
      const next = entries.filter((e) => e.key !== key);
      const nextPatches = patches.filter(
        (p) => !p.from.startsWith(`${key}.`) && !p.to.startsWith(`${key}.`),
      );
      return rebuild(next, nextPatches);
    },

    move(key, toIndex) {
      const fromIdx = entries.findIndex((e) => e.key === key);
      if (fromIdx < 0) return rack;
      const clamped = Math.max(0, Math.min(entries.length - 1, Math.round(toIndex)));
      if (fromIdx === clamped) return rack;
      const next = [...entries];
      const [item] = next.splice(fromIdx, 1);
      next.splice(clamped, 0, item);
      return rebuild(next);
    },

    reorder(keys) {
      if (!Array.isArray(keys)) return rack;
      const byKey = new Map(entries.map((e) => [e.key, e]));
      const ordered = [];
      for (const k of keys) {
        const found = byKey.get(k);
        if (found) {
          ordered.push(found);
          byKey.delete(k);
        }
      }
      for (const rest of byKey.values()) ordered.push(rest);
      return rebuild(ordered);
    },

    bypass(key, bypassed) {
      return rebuild(
        entries.map((e) => (e.key === key ? { ...e, bypassed: Boolean(bypassed) } : e)),
      );
    },

    setLayout(key, rect) {
      return rebuild(
        entries.map((e) => (e.key === key ? { ...e, layout: { ...e.layout, ...rect } } : e)),
      );
    },

    patch(from, to, opts = {}) {
      if (!from || !to || from === to) throw new Error('Patch requires distinct from/to endpoints');
      const nextPatches = patches.filter((p) => p.to !== to);
      nextPatches.push({
        from,
        to,
        signal: opts.signal ?? 'cv',
        ...(opts.colour ? { colour: opts.colour } : {}),
      });
      return rebuild(entries, nextPatches);
    },

    unpatch(to) {
      return rebuild(
        entries,
        patches.filter((p) => p.to !== to),
      );
    },

    setPatches(nextList) {
      const cleaned = [];
      const seenTo = new Set();
      for (const p of nextList ?? []) {
        if (!p?.from || !p?.to || p.from === p.to || seenTo.has(p.to)) continue;
        seenTo.add(p.to);
        cleaned.push({
          from: String(p.from),
          to: String(p.to),
          signal: p.signal ?? 'cv',
          ...(p.colour ? { colour: p.colour } : {}),
        });
      }
      return rebuild(entries, cleaned);
    },

    /** Compile the entire Rack into a flat portable Manifold Device with optional inter-stage `audioTap` probes. */
    toDevice() {
      const dev =
        kind === 'effect'
          ? createEffect({ id, name })
          : kind === 'instrument'
            ? createInstrument({ id, name })
            : createDevice({ id, name });

      const activeStages = [];
      const instances = new Map();
      for (const entry of entries) {
        // Nested Devices automatically publish their controls at `${entry.key}/${ctrl}` when lowered.
        const inst = dev.add(entry.key, entry.module.device);
        instances.set(entry.key, inst);
        // Wire rack MIDI input into any module exposing a MIDI input
        if (kind === 'instrument' && inst.inputs?.midi && dev.inputs?.midi) {
          dev.connect(dev.inputs.midi, inst.inputs.midi);
        }
        if (!entry.bypassed) {
          activeStages.push({ key: entry.key, inst });
        }
      }

      // Wire active audio chain + zero-latency audioTap probe after each stage
      let cursor = kind === 'effect' ? dev.inputs.audio : null;
      const connectedPairs = new Set();
      for (const { key, inst } of activeStages) {
        const hasAudioIn = Boolean(inst.inputs?.audio);
        const hasAudioOut = Boolean(inst.outputs?.audio);
        if (cursor && hasAudioIn) {
          dev.connect(cursor, inst.inputs.audio);
        }
        if (hasAudioOut) {
          let stageOut = inst.outputs.audio;
          if (probed) {
            const tapNode = dev.tap(`tap_${key}`);
            dev.connect(stageOut, tapNode.inputs.audio);
            stageOut = tapNode.outputs.out;
          }
          cursor = stageOut;
        }
      }

      if (cursor && dev.outputs?.audio) {
        dev.connect(cursor, dev.outputs.audio);
      }

      // Connect explicit cross-module patches (e.g. `lfo.cv` -> `filter.cv`)
      for (const p of patches) {
        const pairKey = `${p.from}->${p.to}`;
        if (connectedPairs.has(pairKey)) continue;
        const [fromKey, fromPort] = String(p.from).split('.');
        const [toKey, toPort] = String(p.to).split('.');
        const src =
          fromKey === 'rack' ? dev.inputs?.[fromPort] : instances.get(fromKey)?.outputs?.[fromPort];
        const dst =
          toKey === 'rack' ? dev.outputs?.[toPort] : instances.get(toKey)?.inputs?.[toPort];
        if (src && dst) {
          connectedPairs.add(pairKey);
          dev.connect(src, dst);
        }
      }

      return dev;
    },

    toJSON() {
      return {
        id,
        name,
        kind,
        probed,
        cols: gridCols,
        modules: entries.map((e) => ({
          key: e.key,
          moduleId: e.module.id,
          bypassed: e.bypassed,
          layout: { ...e.layout },
        })),
        patches: patches.map((p) => ({ ...p })),
      };
    },
  };

  return Object.freeze(rack);
}
