// @ts-self-types="./rack.d.ts"
// Interactive Composable Rack Host (`mountRack`) supporting live switching
// between Pedalboard Strip (`mountChainRack` + docked faces) and free/snap
// Euro Grid (`mountGridSurface` with `push` / `strict` packing modes), plus
// inter-stage `audioTap` probing into `mountOscilloscope` / `mountSpectrum`.
// Zero external dependencies. Theme-reactive across all Manifold themes.

import { createBindings } from './bind.js';
import { mountCompactSlider } from './compact-slider.js';
import { mountDropdown } from './dropdown.js';
import { mountChainRack } from './generative-widgets.js';
import { mountGridSurface } from './grid.js';
import { mountOscilloscope } from './scope-widgets.js';
import { finishMount } from './theme.js';
import { mountSegmented, mountToggle } from './widgets.js';
import { mountPatchbay, mountPresetBar } from './workflow-widgets.js';

function renderDefaultFace(body, entry, ui, player) {
  const prefix = `${entry.key}/`;
  const controls = Object.entries(player?.controls ?? {}).filter(([name]) =>
    name.startsWith(prefix),
  );
  const handles = [];
  if (!controls.length) {
    const empty = document.createElement('div');
    empty.textContent = `${entry.module.name ?? entry.key} · active`;
    empty.style.fontSize = '11px';
    empty.style.color = 'var(--mf-text-dim)';
    empty.style.fontFamily = 'var(--mf-mono)';
    body.append(empty);
    return () => {};
  }
  for (const [name, meta] of controls) {
    const slot = document.createElement('div');
    if (meta.choices?.length) {
      slot.className = 'mf-dropdown';
      body.append(slot);
      handles.push(
        mountDropdown(slot, ui.control(name, { label: meta.label ?? name.slice(prefix.length) })),
      );
    } else if (meta.discrete && meta.min === 0 && meta.max === 1) {
      slot.className = 'mf-toggle';
      body.append(slot);
      handles.push(
        mountToggle(slot, ui.control(name, { label: meta.label ?? name.slice(prefix.length) })),
      );
    } else {
      slot.className = 'mf-slider';
      body.append(slot);
      handles.push(
        mountCompactSlider(
          slot,
          ui.control(name, {
            label: meta.label ?? name.slice(prefix.length),
            palette: entry.module.palette ?? 'cyan',
          }),
        ),
      );
    }
  }
  return () => {
    for (const h of handles) h.destroy?.();
  };
}

export function mountRack(element, spec = {}) {
  let rack = spec.rack;
  if (!rack || !Array.isArray(rack.modules)) {
    throw new TypeError('mountRack expects { rack } created by createRack(...)');
  }
  const player = spec.player ?? null;
  const ownsBindings = !spec.bindings && Boolean(player);
  const ui = spec.bindings ?? (player ? createBindings(player) : null);
  let view = spec.view === 'grid' ? 'grid' : 'strip';
  let packing = spec.packing === 'strict' ? 'strict' : 'push';
  let showPatchbay = Boolean(spec.showPatchbay);
  let inspectedIdx = Math.min(
    Math.max(0, spec.inspectedTap ?? 0),
    Math.max(0, rack.modules.length - 1),
  );
  let probeLayout = { col: 0, row: 3, colSpan: 6, rowSpan: 3 };
  const onRackChange = typeof spec.onRackChange === 'function' ? spec.onRackChange : () => {};

  const root = document.createElement('div');
  root.className = 'mf-rack-host';
  root.style.display = 'flex';
  root.style.flexDirection = 'column';
  root.style.gap = 'var(--mf-gutter, 8px)';
  element.replaceChildren(root);

  let activeCleanups = [];

  function cleanupChildren() {
    for (const fn of activeCleanups) {
      if (typeof fn === 'function') fn();
      else fn?.destroy?.();
    }
    activeCleanups = [];
  }

  function updateRack(nextRack) {
    rack = nextRack;
    onRackChange(rack);
    if (player && typeof player.replaceDevice === 'function') {
      Promise.resolve(player.replaceDevice(rack.toDevice())).catch(() => {});
    }
    render();
  }

  function moduleScopeUi(entry) {
    if (!ui) return null;
    const prefix = `${entry.key}/`;
    const scoped = (name) => (name.includes('/') ? name : `${prefix}${name}`);
    return {
      ...ui,
      control: (name, overrides) => ui.control(scoped(name), overrides),
      adsr: (map, overrides) =>
        ui.adsr(Object.fromEntries(Object.entries(map).map(([k, v]) => [k, scoped(v)])), overrides),
      xy: (x, y, overrides) => ui.xy(scoped(x), scoped(y), overrides),
      fader: (gain, overrides) => ui.fader(scoped(gain), overrides),
    };
  }

  function render() {
    cleanupChildren();
    root.replaceChildren();

    // 1. Rack Toolbar (Strip | Euro Grid, Push | Strict, Patchbay toggle, optional PresetBar)
    const bar = document.createElement('div');
    bar.className = 'mf-card';
    bar.style.position = 'relative';
    bar.style.zIndex = '20';
    bar.style.display = 'flex';
    bar.style.flexDirection = 'row';
    bar.style.flexWrap = 'wrap';
    bar.style.alignItems = 'center';
    bar.style.gap = '8px';
    bar.style.padding = '8px 10px';

    const title = document.createElement('strong');
    title.textContent = rack.name ?? 'MANIFOLD RACK';
    title.style.fontSize = '11px';
    title.style.letterSpacing = '0.07em';
    title.style.textTransform = 'uppercase';
    title.style.fontFamily = 'var(--mf-mono)';

    const viewSegSlot = document.createElement('div');
    viewSegSlot.style.width = '164px';

    const packSegSlot = document.createElement('div');
    packSegSlot.style.width = '144px';
    if (view !== 'grid') packSegSlot.style.display = 'none';

    const patchTogSlot = document.createElement('div');
    patchTogSlot.style.width = '94px';

    bar.append(title, viewSegSlot, packSegSlot, patchTogSlot);

    if (ui) {
      const presetSlot = document.createElement('div');
      presetSlot.style.flex = '1 1 280px';
      bar.append(presetSlot);
      activeCleanups.push(mountPresetBar(presetSlot, ui.presetBar()));
    }
    root.append(bar);

    activeCleanups.push(
      mountSegmented(viewSegSlot, {
        options: [
          { label: 'Strip', value: 'strip' },
          { label: 'Euro Grid', value: 'grid' },
        ],
        value: view,
        onChange: (v) => {
          view = String(v) === 'grid' ? 'grid' : 'strip';
          render();
        },
      }),
    );

    activeCleanups.push(
      mountSegmented(packSegSlot, {
        options: [
          { label: 'Push', value: 'push' },
          { label: 'Strict', value: 'strict' },
        ],
        value: packing,
        onChange: (v) => {
          packing = String(v) === 'strict' ? 'strict' : 'push';
          render();
        },
      }),
    );

    activeCleanups.push(
      mountToggle(patchTogSlot, {
        label: 'Patchbay',
        value: showPatchbay,
        onChange: (v) => {
          showPatchbay = Boolean(v);
          render();
        },
      }),
    );

    // 2. Main Rack Surface: Strip OR Euro Grid
    const tapKeyForIdx = (idx) => {
      const entry = rack.modules[idx];
      return entry ? `tap_${entry.key}` : null;
    };

    if (view === 'strip') {
      // Top Pedalboard Signal-Flow Strip
      const stripCard = document.createElement('section');
      stripCard.className = 'mf-card';
      const stripSlot = document.createElement('div');
      stripCard.append(stripSlot);
      root.append(stripCard);

      let probeScope = null;
      const chainHandle = mountChainRack(stripSlot, {
        height: 98,
        inspectedTap: inspectedIdx,
        modules: rack.modules.map((e) => ({
          id: e.key,
          name: (e.module.name ?? e.key).toUpperCase(),
          kind: e.module.kind ?? 'FX',
          palette: e.module.palette ?? 'cyan',
          bypassed: e.bypassed,
          mix: 1,
          level: e.bypassed ? 0.1 : 0.72,
        })),
        onReorder: (nextMods) => {
          const keys = nextMods.map((m) => m.id);
          if (typeof rack.reorder === 'function') updateRack(rack.reorder(keys));
          else {
            const movedKey = nextMods.find((m, i) => rack.modules[i]?.key !== m.id)?.id;
            if (movedKey) {
              updateRack(
                rack.move(
                  movedKey,
                  nextMods.findIndex((m) => m.id === movedKey),
                ),
              );
            }
          }
        },
        onToggleBypass: ({ id, bypassed }) => updateRack(rack.bypass(id, bypassed)),
        onInspectTap: ({ index }) => {
          inspectedIdx = index;
          const nextTap = tapKeyForIdx(index);
          if (probeScope?.setTapTarget && nextTap) probeScope.setTapTarget(nextTap);
          spec.onSelectTap?.({ index, tapKey: nextTap });
        },
      });
      activeCleanups.push(chainHandle);

      // Docked Module Faces row + live Probe Scope card
      const deck = document.createElement('div');
      deck.style.display = 'grid';
      deck.style.gridTemplateColumns = `repeat(auto-fit, minmax(220px, 1fr))`;
      deck.style.gap = 'var(--mf-gutter, 8px)';
      root.append(deck);

      let dragCardKey = null;
      for (const entry of rack.modules) {
        const card = document.createElement('section');
        card.className = 'mf-card';
        card.style.opacity = entry.bypassed ? '0.52' : '1';
        const head = document.createElement('div');
        head.className = 'mf-card-head';
        head.draggable = true;
        head.style.cursor = 'grab';
        head.title = 'Drag card header to reorder signal chain';
        const titleGroup = document.createElement('div');
        titleGroup.style.display = 'inline-flex';
        titleGroup.style.alignItems = 'center';
        titleGroup.style.gap = '5px';
        const grip = document.createElement('span');
        grip.textContent = '⋮⋮';
        grip.style.color = 'var(--mf-text-dim)';
        grip.style.fontSize = '10px';
        const h3 = document.createElement('h3');
        h3.className = 'mf-card-title';
        h3.textContent = entry.module.name ?? entry.key;
        titleGroup.append(grip, h3);
        const tag = document.createElement('span');
        tag.className = 'mf-card-meta';
        tag.textContent = entry.bypassed ? 'BYPASSED' : (entry.module.kind ?? 'MODULE');
        head.append(titleGroup, tag);

        head.addEventListener('dragstart', (e) => {
          dragCardKey = entry.key;
          card.style.opacity = '0.55';
          e.dataTransfer?.setData?.('text/plain', entry.key);
          e.dataTransfer?.setDragImage?.(card, 24, 16);
        });
        head.addEventListener('dragend', () => {
          dragCardKey = null;
          card.style.opacity = entry.bypassed ? '0.52' : '1';
        });
        card.addEventListener('dragover', (e) => {
          if (!dragCardKey || dragCardKey === entry.key) return;
          e.preventDefault();
          card.style.outline = '1.5px dashed var(--mf-accent)';
        });
        card.addEventListener('dragleave', () => {
          card.style.outline = '';
        });
        card.addEventListener('drop', (e) => {
          e.preventDefault();
          card.style.outline = '';
          if (!dragCardKey || dragCardKey === entry.key) return;
          const destIdx = rack.modules.findIndex((m) => m.key === entry.key);
          if (destIdx >= 0) updateRack(rack.move(dragCardKey, destIdx));
        });

        const body = document.createElement('div');
        body.style.display = 'flex';
        body.style.flexDirection = 'column';
        body.style.gap = '6px';
        card.append(head, body);
        deck.append(card);

        const modUi = moduleScopeUi(entry);
        const cleanup =
          typeof entry.module.face === 'function'
            ? entry.module.face(body, modUi, entry)
            : renderDefaultFace(body, entry, modUi, player);
        if (cleanup) activeCleanups.push(cleanup);
      }

      // Live Tap Probe card
      const probeCard = document.createElement('section');
      probeCard.className = 'mf-card';
      const probeHead = document.createElement('div');
      probeHead.className = 'mf-card-head';
      const probeTitle = document.createElement('h3');
      probeTitle.className = 'mf-card-title';
      probeTitle.textContent = `Stage Tap Probe · ${rack.modules[inspectedIdx]?.module.name ?? 'Master'}`;
      probeHead.append(probeTitle);
      const probeSlot = document.createElement('div');
      probeCard.append(probeHead, probeSlot);
      deck.append(probeCard);

      const tapSpec =
        ui && tapKeyForIdx(inspectedIdx)
          ? ui.tap(tapKeyForIdx(inspectedIdx), { height: 156, palette: 'amber' })
          : { height: 156, palette: 'amber' };
      probeScope = mountOscilloscope(probeSlot, tapSpec);
      activeCleanups.push(probeScope);
    } else {
      // Euro Grid view (drag headers to move, drag corners to stretch, Push vs Strict packing)
      const gridSlot = document.createElement('div');
      root.append(gridSlot);
      let gridProbeScope = null;
      const gridHandle = mountGridSurface(gridSlot, {
        cols: rack.cols ?? 12,
        rowHeight: 66,
        gap: 8,
        packing,
        items: [
          ...rack.modules.map((entry) => ({
            id: entry.key,
            title: entry.module.name ?? entry.key,
            subtitle: entry.bypassed ? 'BYPASSED' : (entry.module.kind ?? 'MODULE'),
            palette: entry.module.palette ?? 'cyan',
            col: entry.layout.col,
            row: entry.layout.row,
            colSpan: entry.layout.colSpan,
            rowSpan: entry.layout.rowSpan,
            render: (body) => {
              const modUi = moduleScopeUi(entry);
              return typeof entry.module.face === 'function'
                ? entry.module.face(body, modUi, entry)
                : renderDefaultFace(body, entry, modUi, player);
            },
          })),
          {
            id: '__probe__',
            title: 'Tap Probe Scope',
            subtitle: `Post ${rack.modules[inspectedIdx]?.key ?? 'stage'}`,
            palette: 'amber',
            col: probeLayout.col,
            row: probeLayout.row,
            colSpan: probeLayout.colSpan,
            rowSpan: probeLayout.rowSpan,
            headerActions: (actions) => {
              const sel = document.createElement('div');
              sel.style.width = '118px';
              actions.append(sel);
              const drop = mountDropdown(sel, {
                options: rack.modules.map((m, idx) => ({
                  label: `Post ${m.module.name ?? m.key}`,
                  value: idx,
                })),
                value: inspectedIdx,
                onChange: (idx) => {
                  inspectedIdx = Number(idx);
                  const nextTap = tapKeyForIdx(inspectedIdx);
                  const subEl = actions.parentElement?.querySelector?.('.mf-euro-tile-sub');
                  if (subEl)
                    subEl.textContent = `Post ${rack.modules[inspectedIdx]?.key ?? 'stage'}`;
                  if (gridProbeScope?.setTapTarget && nextTap) gridProbeScope.setTapTarget(nextTap);
                  spec.onSelectTap?.({ index: inspectedIdx, tapKey: nextTap });
                },
              });
              activeCleanups.push(drop);
            },
            render: (body) => {
              body.style.overflow = 'hidden';
              const slot = document.createElement('div');
              slot.style.flex = '1 1 auto';
              slot.style.minHeight = '0';
              slot.style.height = '100%';
              body.append(slot);
              const tapSpec =
                ui && tapKeyForIdx(inspectedIdx)
                  ? ui.tap(tapKeyForIdx(inspectedIdx), { palette: 'amber' })
                  : { palette: 'amber' };
              gridProbeScope = mountOscilloscope(slot, tapSpec);
              return gridProbeScope;
            },
          },
        ],
        onLayoutChange: (rects) => {
          let next = rack;
          for (const r of rects) {
            if (r.id === '__probe__') {
              probeLayout = { col: r.col, row: r.row, colSpan: r.colSpan, rowSpan: r.rowSpan };
              continue;
            }
            next = next.setLayout(r.id, r);
          }
          rack = next;
          onRackChange(rack);
        },
      });
      activeCleanups.push(gridHandle);
    }

    // 3. Optional Collapsible Modular Patchbay Drawer (wired directly to real rack module ports & rack.patches)
    if (showPatchbay) {
      const inferSignal = (portKey, portObj) => {
        const name = String(portKey ?? '').toLowerCase();
        const sig = String(portObj?.signal ?? portObj?.kind ?? '').toLowerCase();
        if (sig === 'midi' || name === 'midi') return 'gate';
        if (name.includes('clk') || name.includes('clock')) return 'clock';
        if (name.includes('gate') || name.includes('trig')) return 'gate';
        if (
          name.includes('cv') ||
          name.includes('mod') ||
          name.includes('lfo') ||
          name.includes('env') ||
          portObj?.channels === 1
        ) {
          return 'cv';
        }
        return 'audio';
      };
      const jacks = [];
      const jackSignal = new Map();
      const stripDir = (id) => String(id ?? '').replace(/^(out|in):/, '');
      for (const entry of rack.modules) {
        const group = (entry.module.name ?? entry.key).toUpperCase();
        const shortTag = entry.key.slice(0, 6).toUpperCase();
        const dev = entry.module.device;
        for (const [portName, portObj] of Object.entries(dev?.outputs ?? {})) {
          const endpoint = `${entry.key}.${portName}`;
          const id = `out:${endpoint}`;
          const signal = inferSignal(portName, portObj);
          jackSignal.set(endpoint, signal);
          jacks.push({
            id,
            label: `${shortTag} ${portName.toUpperCase()}`,
            group,
            direction: 'out',
            signal,
          });
        }
        for (const [portName, portObj] of Object.entries(dev?.inputs ?? {})) {
          const endpoint = `${entry.key}.${portName}`;
          const id = `in:${endpoint}`;
          const signal = inferSignal(portName, portObj);
          jackSignal.set(endpoint, signal);
          jacks.push({
            id,
            label: `${shortTag} ${portName.toUpperCase()}`,
            group,
            direction: 'in',
            signal,
          });
        }
      }

      const pbCard = document.createElement('section');
      pbCard.className = 'mf-card';
      const pbHead = document.createElement('div');
      pbHead.className = 'mf-card-head';
      const pbTitle = document.createElement('h3');
      pbTitle.className = 'mf-card-title';
      pbTitle.textContent = 'Rack CV & Audio Patchbay';
      const pbMeta = document.createElement('span');
      pbMeta.className = 'mf-card-meta';
      const updatePatchMeta = (count) => {
        pbMeta.textContent = `${count} ${count === 1 ? 'CABLE' : 'CABLES'} · DRAG OUT→IN · CLICK IN TO UNPATCH`;
      };
      updatePatchMeta(rack.patches.length);
      pbHead.append(pbTitle, pbMeta);
      const pbSlot = document.createElement('div');
      pbCard.append(pbHead, pbSlot);
      root.append(pbCard);
      activeCleanups.push(
        mountPatchbay(pbSlot, {
          height: 196,
          jacks: jacks.length ? jacks : undefined,
          connections: rack.patches.map((p) => ({
            from: `out:${p.from}`,
            to: `in:${p.to}`,
            colour: p.colour,
          })),
          onChange: (conns) => {
            const mapped = conns.map((c) => {
              const from = stripDir(c.from);
              const to = stripDir(c.to);
              return {
                from,
                to,
                signal: jackSignal.get(from) ?? 'cv',
                ...(c.colour ? { colour: c.colour } : {}),
              };
            });
            rack = rack.setPatches(mapped);
            updatePatchMeta(rack.patches.length);
            onRackChange(rack);
          },
        }),
      );
    }
  }

  render();

  return finishMount(
    {
      setRack(nextRack) {
        rack = nextRack;
        render();
      },
      getRack: () => rack,
      setView(nextView) {
        view = nextView === 'grid' ? 'grid' : 'strip';
        render();
      },
      setPacking(nextPacking) {
        packing = nextPacking === 'strict' ? 'strict' : 'push';
        render();
      },
      destroy() {
        cleanupChildren();
        if (ownsBindings) ui?.destroy();
      },
    },
    spec,
  );
}
