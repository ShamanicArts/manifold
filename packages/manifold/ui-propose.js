// @ts-self-types="./ui-propose.d.ts"
// Deterministic procedural faceplate proposer for Manifold Devices.
//
// Zero ML dependencies, zero browser required: inspects a Device's real control
// groups, parameter counts, and instrument/effect role, then proposes 3–4
// balanced, prose-free `device.present(ui, live)` archetypes — each scored and
// projected to a compact semantic `<svg>` wireframe via `inspectDeviceUi`.
import { inspectDeviceUi } from './ui-perception.js';

const PALETTES = ['cyan', 'amber', 'violet', 'green', 'pink', 'blue'];

function slug(str) {
  return String(str ?? 'group')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');
}

function controlKey(path) {
  return String(path ?? '').replace(/^\//, '');
}

function extractControlsAndGroups(lowered) {
  const project = lowered?.project ?? lowered;
  const view = lowered?.view ?? [];
  const endpoints = project?.endpoints ?? [];
  const isInstrument = (project?.signal?.nodes ?? []).some((n) => n.type === 'midi-input');

  // Flatten any parameter entries from lowered.view for group/label/widget metadata
  const viewParams = new Map();
  const walk = (nodes) => {
    for (const n of nodes ?? []) {
      if (!n) continue;
      if ((n.type === 'parameter' || n.type === 'control') && n.path) {
        viewParams.set(n.path, n);
      }
      if (Array.isArray(n.children)) walk(n.children);
      if (Array.isArray(n.tabs)) {
        for (const tab of n.tabs) walk(tab.children);
      }
    }
  };
  walk(view);

  const controls = endpoints.map((e) => {
    const vp = viewParams.get(e.path) ?? {};
    return {
      path: e.path,
      key: controlKey(e.path),
      label: vp.label ?? controlKey(e.path),
      group: vp.group ?? 'Controls',
      widget: vp.widget ?? (vp.choices?.length ? 'dropdown' : 'slider'),
      discrete: Boolean(vp.discrete || vp.choices?.length),
      choices: vp.choices ?? null,
    };
  });

  const groupMap = new Map();
  for (const c of controls) {
    let list = groupMap.get(c.group);
    if (!list) {
      list = [];
      groupMap.set(c.group, list);
    }
    list.push(c);
  }

  const groups = [...groupMap.entries()].map(([name, items], idx) => ({
    name,
    id: `grp-${slug(name)}`,
    palette: PALETTES[idx % PALETTES.length],
    controls: items,
  }));

  return {
    controls,
    groups,
    isInstrument,
    title: lowered?.identity?.name ?? project?.name ?? 'Device',
  };
}

function makeParamNode(c, palette) {
  return {
    id: c.path,
    type: 'parameter',
    path: c.path,
    label: c.label,
    widget: c.widget,
    palette,
  };
}

function makeGroupNode(group, opts = {}) {
  return {
    id: group.id,
    type: 'group',
    title: group.name,
    palette: group.palette,
    ...(opts.columns && opts.columns > 1 ? { columns: opts.columns } : {}),
    ...(opts.span ? { span: opts.span } : {}),
    children: group.controls.map((c) => makeParamNode(c, group.palette)),
  };
}

/**
 * Bin-pack control groups into `colCount` columns of approximately equal
 * height (greedy LPT by control weight), preserving cohesive groups intact.
 */
function balanceGroupsIntoColumns(groups, colCount) {
  const n = Math.max(1, Math.min(colCount, groups.length));
  const cols = Array.from({ length: n }, () => ({ weight: 0, groups: [] }));
  const sorted = [...groups].sort((a, b) => b.controls.length - a.controls.length);
  for (const g of sorted) {
    cols.sort((a, b) => a.weight - b.weight);
    cols[0].groups.push(g);
    cols[0].weight += g.controls.length + 1.4; // include card header/padding overhead
  }
  return cols.filter((c) => c.groups.length > 0);
}

function columnNodeFromBucket(bucket, idx) {
  if (bucket.groups.length === 1) return makeGroupNode(bucket.groups[0]);
  return {
    id: `col-${idx}`,
    type: 'column',
    children: bucket.groups.map((g) => makeGroupNode(g)),
  };
}

function renderGroupCode(g, indent, opts = {}) {
  const pad = ' '.repeat(indent);
  const optParts = [`palette: '${g.palette}'`];
  if (opts.columns && opts.columns > 1) optParts.push(`columns: ${opts.columns}`);
  const lines = [`${pad}ui.group('${g.name}', () => {`];
  for (const c of g.controls) {
    lines.push(`${pad}  ui.control('${c.key}');`);
  }
  lines.push(`${pad}}, { ${optParts.join(', ')} });`);
  return lines.join('\n');
}

function buildTightConsole(info, options) {
  const tryCols = info.groups.length >= 3 ? [2, 3] : [Math.min(2, info.groups.length || 1)];
  let best = null;
  for (const colCount of tryCols) {
    const buckets = balanceGroupsIntoColumns(info.groups, colCount);
    const view = [];
    if (buckets.length > 1) {
      view.push({
        id: 'console-row',
        type: 'row',
        children: buckets.map((b, i) => columnNodeFromBucket(b, i)),
      });
    } else if (buckets.length === 1) {
      view.push(columnNodeFromBucket(buckets[0], 0));
    }
    if (info.isInstrument) {
      view.push({
        id: 'play-deck',
        type: 'group',
        title: 'Play',
        span: 'full',
        children: [{ id: 'keyboard', type: 'keyboard' }],
      });
    }
    const probe = inspectDeviceUi({ identity: { name: info.title }, paint: true, view }, options);
    if (!best || probe.score > best.score) {
      const colSnippets = buckets.map((b) =>
        b.groups.length === 1
          ? renderGroupCode(b.groups[0], 6)
          : `      ui.column(() => {\n${b.groups.map((g) => renderGroupCode(g, 8)).join('\n')}\n      });`,
      );
      const deckCode = info.isInstrument
        ? `\n  ui.group('Play', () => {\n    ui.keyboard();\n  }, { span: 'full' });`
        : '';
      const presentCode =
        buckets.length > 1
          ? `device.present((ui) => {\n  ui.row(() => {\n${colSnippets.join('\n')}\n  });${deckCode}\n});`
          : `device.present((ui) => {\n${colSnippets.join('\n')}${deckCode}\n});`;
      best = {
        score: probe.score,
        id: 'tight-console',
        name: 'Tight Console',
        summary: `Balanced ${buckets.length}-column control chassis with zero filler prose${info.isInstrument ? ' and bottom keyboard deck' : ''}.`,
        view,
        presentCode,
      };
    }
  }
  return best;
}

function buildMonitorRail(info) {
  // If there is a compact trailing group (<=4 controls) alongside >=2 other
  // groups, tuck it into the right rail under a compact Scope so every column
  // lands near equal height with zero dead void.
  const sorted = [...info.groups].sort((a, b) => b.controls.length - a.controls.length);
  const smallest = sorted.length >= 3 && sorted.at(-1).controls.length <= 4 ? sorted.at(-1) : null;
  const mainGroups = smallest ? info.groups.filter((g) => g.id !== smallest.id) : info.groups;
  const buckets = balanceGroupsIntoColumns(mainGroups, Math.min(2, mainGroups.length || 1));

  const controlCol =
    buckets.length > 1
      ? {
          id: 'controls-split',
          type: 'row',
          children: buckets.map((b, i) => columnNodeFromBucket(b, i)),
        }
      : buckets.length === 1
        ? columnNodeFromBucket(buckets[0], 0)
        : { id: 'empty', type: 'column', children: [] };

  const railChildren = [
    {
      id: 'rail-scope',
      type: 'group',
      title: 'Output Scope',
      palette: 'cyan',
      children: [{ id: 'scope', type: 'scope', height: smallest ? 104 : 112 }],
    },
  ];
  if (smallest) {
    railChildren.push(makeGroupNode(smallest));
  } else {
    railChildren.push({
      id: 'rail-spectrum',
      type: 'group',
      title: 'Spectrum',
      palette: 'amber',
      children: [{ id: 'spectrum', type: 'spectrum', height: 112 }],
    });
  }

  const rail = { id: 'monitor-rail', type: 'column', children: railChildren };
  const weights = smallest ? [2.1, 1] : [2.5, 1];
  const view = [{ id: 'main-with-rail', type: 'row', weights, children: [controlCol, rail] }];
  if (info.isInstrument) {
    view.push({
      id: 'play-deck',
      type: 'group',
      title: 'Play',
      span: 'full',
      children: [{ id: 'keyboard', type: 'keyboard' }],
    });
  }

  const leftCode =
    buckets.length > 1
      ? `    ui.row(() => {\n${buckets
          .map((b) =>
            b.groups.length === 1
              ? renderGroupCode(b.groups[0], 6)
              : `      ui.column(() => {\n${b.groups.map((g) => renderGroupCode(g, 8)).join('\n')}\n      });`,
          )
          .join('\n')}\n    });`
      : buckets.length === 1
        ? renderGroupCode(buckets[0].groups[0], 4)
        : '';
  const railSecondCode = smallest
    ? renderGroupCode(smallest, 6)
    : `      ui.group('Spectrum', () => { ui.spectrum({ height: 112 }); }, { palette: 'amber' });`;
  const deckCode = info.isInstrument
    ? `\n  ui.group('Play', () => {\n    ui.keyboard();\n  }, { span: 'full' });`
    : '';
  const presentCode = `device.present((ui) => {\n  ui.row(() => {\n${leftCode}\n    ui.column(() => {\n      ui.group('Output Scope', () => { ui.scope({ height: ${smallest ? 104 : 112} }); }, { palette: 'cyan' });\n${railSecondCode}\n    });\n  }, { weights: [${weights.join(', ')}] });${deckCode}\n});`;

  return {
    id: 'monitor-rail',
    name: 'Monitor-Rail Split',
    summary: smallest
      ? `Pairs live Scope with "${smallest.name}" in the right rail so all columns balance cleanly with controls at top-left.`
      : 'Keeps controls at the top-left while docking compact Scope + Spectrum in a right-hand monitor rail.',
    view,
    presentCode,
  };
}

function buildCompactGrid(info) {
  // Pair dense groups in a balanced 2-column row (with 2-col internals for >=6
  // controls), and turn any odd small trailing group (<=4 controls) into a
  // crisp full-width horizontal control strip so zero columns stretch into voids.
  const sorted = [...info.groups].sort((a, b) => b.controls.length - a.controls.length);
  const stripGroup =
    info.groups.length % 2 === 1 && info.groups.length >= 3 && sorted.at(-1).controls.length <= 4
      ? sorted.at(-1)
      : null;
  const gridGroups = stripGroup ? info.groups.filter((g) => g.id !== stripGroup.id) : info.groups;

  const cards = gridGroups.map((g) =>
    makeGroupNode(g, { columns: g.controls.length >= 6 ? 2 : 1 }),
  );
  const buckets = balanceGroupsIntoColumns(
    gridGroups.map((g, i) => ({
      ...g,
      controls:
        g.controls.length >= 6 ? g.controls.slice(0, Math.ceil(g.controls.length / 2)) : g.controls,
      _card: cards[i],
    })),
    Math.min(2, cards.length || 1),
  );

  const view = [];
  if (buckets.length > 1) {
    view.push({
      id: 'compact-row',
      type: 'row',
      children: buckets.map((b, i) =>
        b.groups.length === 1
          ? b.groups[0]._card
          : { id: `compact-col-${i}`, type: 'column', children: b.groups.map((g) => g._card) },
      ),
    });
  } else if (buckets.length === 1) {
    view.push(buckets[0].groups[0]._card);
  }
  if (stripGroup) {
    view.push(
      makeGroupNode(stripGroup, {
        columns: Math.max(1, Math.min(4, stripGroup.controls.length)),
        span: 'full',
      }),
    );
  }
  if (info.isInstrument) {
    view.push({
      id: 'play-deck',
      type: 'group',
      title: 'Play',
      span: 'full',
      children: [{ id: 'keyboard', type: 'keyboard', height: 104 }],
    });
  }

  const colSnippets = buckets.map((b) =>
    b.groups.length === 1
      ? renderGroupCode(
          info.groups.find((og) => og.id === b.groups[0].id),
          6,
          {
            columns:
              info.groups.find((og) => og.id === b.groups[0].id).controls.length >= 6 ? 2 : 1,
          },
        )
      : `      ui.column(() => {\n${b.groups
          .map((g) => {
            const orig = info.groups.find((og) => og.id === g.id);
            return renderGroupCode(orig, 8, { columns: orig.controls.length >= 6 ? 2 : 1 });
          })
          .join('\n')}\n      });`,
  );
  const stripCode = stripGroup
    ? `\n${renderGroupCode(stripGroup, 2, { columns: Math.max(1, Math.min(4, stripGroup.controls.length)) })}`
    : '';
  const deckCode = info.isInstrument
    ? `\n  ui.group('Play', () => {\n    ui.keyboard({ height: 104 });\n  }, { span: 'full' });`
    : '';
  const presentCode =
    buckets.length > 1
      ? `device.present((ui) => {\n  ui.row(() => {\n${colSnippets.join('\n')}\n  });${stripCode}${deckCode}\n});`
      : `device.present((ui) => {\n${colSnippets.join('\n')}${stripCode}${deckCode}\n});`;

  return {
    id: 'compact-two-up',
    name: 'Compact Two-Up Console',
    summary: stripGroup
      ? `Balanced 2-up dense cards + full-width "${stripGroup.name}" horizontal strip — zero voids, tight vertical height.`
      : 'Uses 2-column grids inside dense groups so the entire plug-in fits comfortably in a tight DAW window.',
    view,
    presentCode,
  };
}

function buildTabbedRack(info) {
  const [primary, ...secondary] = info.groups;
  const view = [];
  const tabs = [];
  if (primary) {
    tabs.push({
      id: slug(primary.name),
      label: primary.name,
      children: [makeGroupNode(primary, { columns: primary.controls.length >= 6 ? 2 : 1 })],
    });
  }
  if (secondary.length > 0) {
    const secBuckets = balanceGroupsIntoColumns(secondary, Math.min(2, secondary.length));
    tabs.push({
      id: 'fx-space',
      label: secondary
        .map((g) => g.name)
        .join(' / ')
        .slice(0, 28),
      children: [
        secBuckets.length > 1
          ? {
              id: 'sec-row',
              type: 'row',
              children: secBuckets.map((b, i) => columnNodeFromBucket(b, i)),
            }
          : columnNodeFromBucket(secBuckets[0], 0),
      ],
    });
  }
  if (tabs.length > 0) {
    view.push({ id: 'main-tabs', type: 'tabs', defaultTab: tabs[0].id, tabs });
  }
  if (info.isInstrument) {
    view.push({
      id: 'play-deck',
      type: 'group',
      title: 'Play',
      span: 'full',
      children: [{ id: 'keyboard', type: 'keyboard' }],
    });
  }

  const tabCode = tabs
    .map((t, idx) => {
      const gs = idx === 0 ? [primary] : secondary;
      const body = gs
        .map((g) => renderGroupCode(g, 8, { columns: idx === 0 && g.controls.length >= 6 ? 2 : 1 }))
        .join('\n');
      return `    { id: '${t.id}', label: '${t.label}', build: () => {\n${body}\n    } }`;
    })
    .join(',\n');
  const deckCode = info.isInstrument
    ? `\n  ui.group('Play', () => {\n    ui.keyboard();\n  }, { span: 'full' });`
    : '';
  const presentCode = `device.present((ui) => {\n  ui.tabs([\n${tabCode}\n  ]);${deckCode}\n});`;

  return {
    id: 'tabbed-rack',
    name: 'Tabbed Rack',
    summary:
      'Keeps the primary voice/core controls up front and tucks secondary FX/utility groups into compact tabs.',
    view,
    presentCode,
  };
}

/**
 * Deterministically propose 3–4 balanced `device.present(ui, live)` faceplate
 * layouts for any lowered Manifold Device, each evaluated with `inspectDeviceUi`.
 */
export function proposeFaceplates(lowered, options = {}) {
  const info = extractControlsAndGroups(lowered);
  const raw = [buildTightConsole(info, options), buildCompactGrid(info), buildMonitorRail(info)];
  if (info.groups.length >= 2) {
    raw.push(buildTabbedRack(info));
  }

  const candidates = raw.map((cand) => {
    const simulated = {
      ...lowered,
      paint: true,
      view: cand.view,
    };
    const report = inspectDeviceUi(simulated, options);
    return {
      id: cand.id,
      name: cand.name,
      summary: cand.summary,
      score: report.score,
      metrics: report.metrics,
      hints: report.hints,
      svg: report.svg,
      presentCode: cand.presentCode,
    };
  });

  candidates.sort((a, b) => b.score - a.score || a.metrics.contentHeight - b.metrics.contentHeight);
  return {
    device: info.title,
    controlCount: info.controls.length,
    groupCount: info.groups.length,
    isInstrument: info.isInstrument,
    candidates,
  };
}
