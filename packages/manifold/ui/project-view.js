// @ts-self-types="./project-view.d.ts"
import { mountKeyboard } from './keyboard.js';
import { mountCompactSlider } from './compact-slider.js';
import { mountFilterResponse } from './filter.js';
import { mountAdsr, mountEq, mountStepGrid, mountWaveform } from './dsp-widgets.js';
import { mountSpectrum, mountVectorscope, mountDynamicsHistory } from './analysis-widgets.js';
import { mountFader, mountSpatialPanner } from './mixing-widgets.js';
import { mountOscilloscope, mountLoudnessMeter } from './scope-widgets.js';
import { mountChordPads } from './chord-pads.js';
import { mountWavetableView, mountGranularView } from './synth-widgets.js';
import { mountTimeline } from './daw-widgets.js';
import { mountEuclidean } from './generative-widgets.js';
import { mountManifoldCanvas } from './manifold-canvas.js';
import { mountValueCell, mountStepSelector, mountReadoutField } from './value-controls.js';
import { mountScrollRegion } from './layout-primitives.js';
import {
  applyTheme,
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
} from './theme.js';
import { enableTouchSurface } from './touch-drag.js';
import { GROUP_PALETTES, UI_METRICS } from './ui-spec.generated.js';
import {
  formatControlValue,
  mountButton,
  mountDonut,
  mountDropdown,
  mountKnob,
  mountMeter,
  mountNumberBox,
  mountSegmented,
  mountToggle,
  mountXYPad,
} from './widgets.js';
import { createParameterGesture, PARAMETER_GESTURE } from './parameter-gesture.js';
import { getSharedAnnouncer } from './a11y.js';
import { createViewCollector, lowerDevice } from '../graph.js';

function findComponentById(list, id) {
  if (!Array.isArray(list)) return null;
  for (const item of list) {
    if (item.id === id) return item;
    if (Array.isArray(item.children)) {
      const hit = findComponentById(item.children, id);
      if (hit) return hit;
    }
    if (Array.isArray(item.tabs)) {
      for (const tab of item.tabs) {
        const hit = findComponentById(tab.children, id);
        if (hit) return hit;
      }
    }
  }
  return null;
}

function hasComponentType(list, types) {
  if (!Array.isArray(list)) return false;
  for (const item of list) {
    if (types.includes(item.type)) return true;
    if (Array.isArray(item.children) && hasComponentType(item.children, types)) return true;
    if (Array.isArray(item.tabs) && item.tabs.some((tab) => hasComponentType(tab.children, types)))
      return true;
  }
  return false;
}

function applyPortableStyle(el, style) {
  if (!style || typeof style !== 'object') return;
  if (style.background) el.style.backgroundColor = style.background;
  if (style.border) el.style.borderColor = style.border;
  if (style.text) el.style.color = style.text;
  if (Number.isFinite(style.radius)) el.style.borderRadius = `${style.radius}px`;
  if (Number.isFinite(style.padding)) el.style.padding = `${style.padding}px`;
  if (Number.isFinite(style.gap)) el.style.gap = `${style.gap}px`;
  if (Number.isFinite(style.height)) el.style.height = `${style.height}px`;
  if (Number.isFinite(style.minHeight)) el.style.minHeight = `${style.minHeight}px`;
  if (Number.isFinite(style.width)) el.style.width = `${style.width}px`;
  if (Number.isFinite(style.fontSize)) el.style.fontSize = `${style.fontSize}px`;
  if (style.fontWeight) el.style.fontWeight = String(style.fontWeight);
  if (Number.isFinite(style.opacity)) el.style.opacity = String(style.opacity);
  if (style.align) {
    const map = { start: 'flex-start', center: 'center', end: 'flex-end', stretch: 'stretch' };
    el.style.alignItems = map[style.align] ?? style.align;
  }
}

function schemaOf(component) {
  const { activeNotes, points, commands, color, style, label, children, tabs, ...rest } = component;
  return JSON.stringify({
    ...rest,
    ...(Array.isArray(children) ? { children: children.map(schemaOf) } : {}),
    ...(Array.isArray(tabs)
      ? {
          tabs: tabs.map((t) => ({
            id: t.id,
            label: t.label,
            children: (t.children ?? []).map(schemaOf),
          })),
        }
      : {}),
  });
}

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

/** Retained kit projection of the same compositional component/endpoint model used by egui. */
export function mountProjectView(
  element,
  runtime,
  {
    request = (command) => runtime.request(command),
    onError = (error) => console.error(error),
    undo = true,
    beginGesture,
    endGesture,
  } = {},
) {
  const ownedGesture = !runtime?.[PARAMETER_GESTURE];
  const gesture = ownedGesture
    ? createParameterGesture(runtime, request, onError, { undo })
    : runtime;
  const hostBeginGesture =
    typeof beginGesture === 'function'
      ? beginGesture
      : typeof runtime?.beginGesture === 'function'
        ? (path) => runtime.beginGesture(path)
        : null;
  const hostEndGesture =
    typeof endGesture === 'function'
      ? endGesture
      : typeof runtime?.endGesture === 'function'
        ? (path) => runtime.endGesture(path)
        : null;
  const hasHostGestures = Boolean(hostBeginGesture || hostEndGesture);
  const activeGestures = new Map(); // path -> { token: number, dirty: boolean }
  let gestureTokenSeq = 0;

  const beginHostGesture = (paths) => {
    if (!hasHostGestures) return;
    const list = Array.isArray(paths) ? paths : [paths];
    for (const path of list) {
      if (!path) continue;
      const existing = activeGestures.get(path);
      if (existing) {
        existing.token = ++gestureTokenSeq;
        continue;
      }
      activeGestures.set(path, { token: ++gestureTokenSeq, dirty: false });
      hostBeginGesture?.(path);
    }
  };

  const markHostGestureDirty = (paths) => {
    if (!hasHostGestures || activeGestures.size === 0) return;
    const list = Array.isArray(paths) ? paths : [paths];
    for (const path of list) {
      const entry = activeGestures.get(path);
      if (entry) entry.dirty = true;
    }
  };

  const closeHostGestureNow = (path) => {
    if (!activeGestures.has(path)) return;
    activeGestures.delete(path);
    hostEndGesture?.(path);
  };

  const endHostGesture = (paths) => {
    if (!hasHostGestures) return;
    const list = Array.isArray(paths) ? paths : [paths];
    for (const path of list) {
      const entry = activeGestures.get(path);
      if (!entry) continue;
      if (!entry.dirty || typeof gesture.settled !== 'function') {
        closeHostGestureNow(path);
      } else {
        const expectedToken = entry.token;
        gesture
          .settled()
          .catch(() => {})
          .finally(() => {
            const current = activeGestures.get(path);
            if (current && current.token === expectedToken) {
              closeHostGestureNow(path);
            }
          });
      }
    }
  };

  const flushHostGestures = () => {
    if (!hasHostGestures || activeGestures.size === 0) return;
    for (const path of [...activeGestures.keys()]) {
      closeHostGestureNow(path);
    }
  };

  // Attach start listeners before mounting the widget and end listeners after,
  // so beginGesture fires before any pointerdown/keydown onChange and endGesture
  // fires after the widget completes pointerup/cancel/blur.
  const bindElementGesture = (el, paths, { pointer = true, keyboard = true } = {}) => {
    const list = (Array.isArray(paths) ? paths : [paths]).filter(Boolean);
    if (!hasHostGestures || !list.length || !el || typeof el.addEventListener !== 'function') {
      return { afterMount: () => {}, detach: () => {} };
    }
    let pointerActive = false;
    let pointerId = null;
    let keyActive = false;
    const onPointerDown = (e) => {
      if (e?.isPrimary === false) return;
      if (e?.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
      pointerActive = true;
      pointerId = e?.pointerId ?? null;
      beginHostGesture(list);
    };
    const onPointerEnd = (e) => {
      if (!pointerActive) return;
      if (pointerId !== null && e?.pointerId !== undefined && e.pointerId !== pointerId) return;
      pointerActive = false;
      pointerId = null;
      if (!keyActive) endHostGesture(list);
    };
    const onKeyDown = (e) => {
      if (!GESTURE_STEP_KEYS.has(e?.key)) return;
      keyActive = true;
      beginHostGesture(list);
    };
    const onKeyUp = (e) => {
      if (!keyActive) return;
      if (e?.key && !GESTURE_STEP_KEYS.has(e.key)) return;
      keyActive = false;
      if (!pointerActive) endHostGesture(list);
    };
    const onBlur = () => {
      if (!pointerActive && !keyActive) return;
      pointerActive = false;
      pointerId = null;
      keyActive = false;
      endHostGesture(list);
    };
    if (pointer) el.addEventListener('pointerdown', onPointerDown);
    if (keyboard) el.addEventListener('keydown', onKeyDown);
    let endAttached = false;
    const afterMount = () => {
      if (endAttached) return;
      endAttached = true;
      if (pointer) {
        el.addEventListener('pointerup', onPointerEnd);
        el.addEventListener('pointercancel', onPointerEnd);
        el.addEventListener('lostpointercapture', onPointerEnd);
      }
      if (keyboard) el.addEventListener('keyup', onKeyUp);
      el.addEventListener('blur', onBlur);
    };
    const detach = () => {
      if (pointer) el.removeEventListener('pointerdown', onPointerDown);
      if (keyboard) el.removeEventListener('keydown', onKeyDown);
      if (endAttached) {
        if (pointer) {
          el.removeEventListener('pointerup', onPointerEnd);
          el.removeEventListener('pointercancel', onPointerEnd);
          el.removeEventListener('lostpointercapture', onPointerEnd);
        }
        if (keyboard) el.removeEventListener('keyup', onKeyUp);
        el.removeEventListener('blur', onBlur);
      }
      if (pointerActive || keyActive) {
        pointerActive = false;
        pointerId = null;
        keyActive = false;
        for (const p of list) closeHostGestureNow(p);
      }
    };
    return { afterMount, detach };
  };
  getSharedAnnouncer(element);
  let signature = '',
    bindings = [],
    items = new Map(),
    groupElements = new Map();
  const activeTabById = new Map();
  element.classList.add('manifold-project-view');
  const responses = document.createElement('div'),
    controls = document.createElement('div');
  responses.className = 'manifold-responses';
  controls.className = 'manifold-controls';
  element.replaceChildren(responses, controls);

  const place = (parent, children) => {
    children.forEach((child, index) => {
      if (parent.children[index] !== child)
        parent.insertBefore(child, parent.children[index] ?? null);
    });
    while (parent.children.length > children.length) parent.lastElementChild.remove();
  };

  const send = (path, value, operation = 'parameter.set') => {
    markHostGestureDirty(path);
    return gesture.set(path, value, 'retained', operation).catch(() => {});
  };
  const sendBatch = (edits, operation = 'parameter.set') => {
    markHostGestureDirty(edits.map((e) => e.path));
    return gesture.setBatch(edits, 'retained', operation).catch(() => {});
  };

  const value = (state, path) => {
    const control = state.graph.controls?.find((e) => e.path === path);
    if (control) return control.value;
    const endpoint = (state.graph.endpoints ?? []).find((e) => e.path === path);
    return state.graph.signal.initialParameters.find(
      (p) => p.nodeId === endpoint?.nodeId && p.id === endpoint?.id,
    )?.value;
  };

  const findEndpoint = (state, path, kind = 'parameter') =>
    (kind === 'control' ? state.graph.controls : state.graph.endpoints)?.find(
      (e) => e.path === path,
    ) ?? state.graph.endpoints?.find((e) => e.path === path);

  function mountLeafOrContainer(component, state, inheritedPalette, outBindings, groupCounter) {
    const palKey = component.palette || inheritedPalette || 'blue';
    const findCurrent = (st) => findComponentById(st.view, component.id) ?? component;

    // ── Compositional containers ────────────────────────────────────────────
    if (component.type === 'group') {
      const section = document.createElement('section');
      section.className = 'manifold-group';
      section.dataset.componentId = component.id;
      const gIdx = groupCounter.value++;
      const groupPal = component.palette || GROUP_PALETTES[gIdx % GROUP_PALETTES.length];
      if (component.span === 'full' || component.span === 2) section.classList.add('full-width');
      applyPortableStyle(section, component.style);
      if (Number.isFinite(component.gap)) section.style.gap = `${component.gap}px`;

      let heading = null;
      if (component.landmark || component.label) {
        section.setAttribute('role', 'region');
        section.setAttribute('aria-label', component.landmark ?? component.label);
      }
      if (component.description) {
        section.setAttribute('aria-description', component.description);
      }
      if (component.label) {
        heading = document.createElement('h3');
        heading.textContent = component.label;
        section.append(heading);
      }

      const body = document.createElement('div');
      if (Number.isFinite(component.columns) && component.columns > 1) {
        body.className = 'manifold-grid';
        body.style.gridTemplateColumns = `repeat(${Math.floor(component.columns)}, minmax(0, 1fr))`;
      } else {
        body.className = 'manifold-column';
      }
      if (Number.isFinite(component.gap)) body.style.gap = `${component.gap}px`;
      for (const child of component.children ?? []) {
        body.append(mountLeafOrContainer(child, state, groupPal, outBindings, groupCounter));
      }
      section.append(body);

      if (heading) {
        outBindings.push({
          sync: (st) => {
            const cur = findCurrent(st);
            const theme = resolveTheme(element);
            heading.textContent = cur.label ?? '';
            heading.style.color =
              cur.style?.accent ?? resolvePalettePair(theme, cur.palette || groupPal).colour;
          },
        });
      }
      return section;
    }

    if (component.type === 'row') {
      const rowEl = document.createElement('div');
      rowEl.className = 'manifold-row';
      rowEl.dataset.componentId = component.id;
      if (Number.isFinite(component.gap)) rowEl.style.gap = `${component.gap}px`;
      if (component.align) {
        const map = { start: 'flex-start', center: 'center', end: 'flex-end', stretch: 'stretch' };
        rowEl.style.alignItems = map[component.align] ?? component.align;
      }
      if (Array.isArray(component.weights) && component.weights.length) {
        rowEl.style.display = 'grid';
        rowEl.style.gridTemplateColumns = component.weights
          .map((w) => `minmax(0, ${Math.max(0.05, Number(w) || 1)}fr)`)
          .join(' ');
      }
      applyPortableStyle(rowEl, component.style);
      for (const child of component.children ?? []) {
        rowEl.append(mountLeafOrContainer(child, state, palKey, outBindings, groupCounter));
      }
      return rowEl;
    }

    if (component.type === 'column') {
      const colEl = document.createElement('div');
      colEl.className = 'manifold-column';
      colEl.dataset.componentId = component.id;
      if (Number.isFinite(component.gap)) colEl.style.gap = `${component.gap}px`;
      applyPortableStyle(colEl, component.style);
      for (const child of component.children ?? []) {
        colEl.append(mountLeafOrContainer(child, state, palKey, outBindings, groupCounter));
      }
      return colEl;
    }

    if (component.type === 'grid') {
      const gridEl = document.createElement('div');
      gridEl.className = 'manifold-grid';
      gridEl.dataset.componentId = component.id;
      const cols = Math.max(1, Math.floor(component.columns ?? 2));
      gridEl.style.gridTemplateColumns = `repeat(${cols}, minmax(0, 1fr))`;
      if (Number.isFinite(component.gap)) gridEl.style.gap = `${component.gap}px`;
      applyPortableStyle(gridEl, component.style);
      for (const child of component.children ?? []) {
        gridEl.append(mountLeafOrContainer(child, state, palKey, outBindings, groupCounter));
      }
      return gridEl;
    }

    if (component.type === 'tabs') {
      const wrap = document.createElement('div');
      wrap.className = 'manifold-tabs';
      wrap.dataset.componentId = component.id;
      applyPortableStyle(wrap, component.style);

      const bar = document.createElement('div');
      bar.className = 'manifold-tabs-bar';
      bar.setAttribute('role', 'tablist');
      if (component.label) bar.setAttribute('aria-label', component.label);
      const tabs = component.tabs ?? [];
      let activeId =
        activeTabById.get(component.id) ?? component.defaultTab ?? tabs[0]?.id ?? 'tab-0';
      if (!tabs.some((t) => t.id === activeId)) activeId = tabs[0]?.id ?? 'tab-0';
      activeTabById.set(component.id, activeId);

      const panels = new Map();
      const buttons = new Map();

      const selectTab = (id, { focus = false } = {}) => {
        activeId = id;
        activeTabById.set(component.id, id);
        const tabAccent =
          component.style?.accent ?? resolvePalettePair(resolveTheme(element), palKey).colour;
        for (const [tid, btn] of buttons) {
          const on = tid === id;
          btn.classList.toggle('active', on);
          btn.setAttribute('aria-selected', on ? 'true' : 'false');
          btn.tabIndex = on ? 0 : -1;
          btn.style.backgroundColor = on ? tabAccent : '';
          btn.style.borderColor = on ? tabAccent : '';
          if (on && focus) btn.focus?.({ preventScroll: true });
        }
        for (const [tid, panel] of panels) panel.hidden = tid !== id;
        for (const b of outBindings) b.paint?.();
      };

      const tabIds = tabs.map((t) => t.id);
      for (const tab of tabs) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'manifold-tab-btn';
        btn.setAttribute('role', 'tab');
        const tabBtnId = `mf-tab-${component.id}-${tab.id}`;
        const panelId = `mf-panel-${component.id}-${tab.id}`;
        btn.id = tabBtnId;
        btn.setAttribute('aria-controls', panelId);
        btn.textContent = tab.label;
        const on = tab.id === activeId;
        btn.classList.toggle('active', on);
        btn.setAttribute('aria-selected', on ? 'true' : 'false');
        btn.tabIndex = on ? 0 : -1;
        if (on) {
          const tabAccent =
            component.style?.accent ?? resolvePalettePair(resolveTheme(element), palKey).colour;
          btn.style.backgroundColor = tabAccent;
          btn.style.borderColor = tabAccent;
        }
        btn.addEventListener('click', () => selectTab(tab.id));
        btn.addEventListener('keydown', (e) => {
          const idx = tabIds.indexOf(tab.id);
          if (idx < 0) return;
          if (e.key === 'ArrowRight') {
            e.preventDefault();
            selectTab(tabIds[(idx + 1) % tabIds.length], { focus: true });
          } else if (e.key === 'ArrowLeft') {
            e.preventDefault();
            selectTab(tabIds[(idx - 1 + tabIds.length) % tabIds.length], { focus: true });
          } else if (e.key === 'Home') {
            e.preventDefault();
            selectTab(tabIds[0], { focus: true });
          } else if (e.key === 'End') {
            e.preventDefault();
            selectTab(tabIds[tabIds.length - 1], { focus: true });
          }
        });
        bar.append(btn);
        buttons.set(tab.id, btn);

        const panel = document.createElement('div');
        panel.id = panelId;
        panel.className = 'manifold-tabs-panel';
        panel.setAttribute('role', 'tabpanel');
        panel.setAttribute('aria-labelledby', tabBtnId);
        panel.hidden = tab.id !== activeId;
        for (const child of tab.children ?? []) {
          panel.append(mountLeafOrContainer(child, state, palKey, outBindings, groupCounter));
        }
        panels.set(tab.id, panel);
      }

      wrap.append(bar, ...panels.values());
      return wrap;
    }

    if (component.type === 'scroll-region') {
      const host = document.createElement('div');
      host.className = 'manifold-scroll-region';
      host.dataset.componentId = component.id;
      const maxH = component.maxHeight ?? component.height ?? component.style?.height;
      if (Number.isFinite(maxH)) host.style.maxHeight = `${maxH}px`;
      applyPortableStyle(host, component.style);
      const region = mountScrollRegion(host, {
        axis: component.axis ?? 'y',
        ariaLabel: component.label || 'Scroll region',
        content: (container) => {
          for (const child of component.children ?? []) {
            container.append(mountLeafOrContainer(child, state, palKey, outBindings, groupCounter));
          }
        },
      });
      outBindings.push({
        paint: () => region.refresh?.(),
        destroy: () => region.destroy?.(),
        sync: () => {},
      });
      return host;
    }

    // ── Leaf primitives ─────────────────────────────────────────────────────
    if (component.type === 'filter-response') {
      const canvas = document.createElement('canvas');
      canvas.className = 'manifold-filter-response';
      applyPortableStyle(canvas, component.style);
      const base = component.base ?? '/plugin/params';
      const frPaths = [`${base}/cutoff`, `${base}/resonance`];
      const frGesture = bindElementGesture(canvas, frPaths);
      const response = mountFilterResponse(canvas, (values) => {
        sendBatch([
          { path: `${base}/cutoff`, value: values.cutoff },
          { path: `${base}/resonance`, value: values.resonance },
        ]);
      });
      frGesture.afterMount();
      outBindings.push({
        paint: response.paint,
        destroy: () => {
          frGesture.detach();
          response.destroy();
        },
        sync: (st) =>
          response.sync({
            mode: value(st, `${base}/type`),
            cutoff: value(st, `${base}/cutoff`),
            resonance: value(st, `${base}/resonance`),
          }),
      });
      return canvas;
    }

    if (
      ['parameter', 'control', 'value-cell', 'step-selector', 'readout-field'].includes(
        component.type,
      )
    ) {
      const endpoint = findEndpoint(state, component.path, component.type);
      const operation = component.type === 'control' ? 'control.set' : 'parameter.set';
      const effectiveWidget =
        !component.widget &&
        ['value-cell', 'step-selector', 'readout-field'].includes(component.type)
          ? component.type
          : component.widget;
      if (!endpoint) {
        const missing = document.createElement('span');
        missing.textContent = component.label ?? component.path;
        return missing;
      }
      const isDiscrete = Boolean(endpoint.discrete || component.discrete);
      const emitValue = (next) =>
        send(component.path, isDiscrete ? Math.round(next) : next, operation);

      if (effectiveWidget === 'value-cell') {
        const row = document.createElement('div');
        row.className = 'manifold-value-cell';
        row.dataset.parameterPath = component.path;
        if (component.surface) row.dataset.mfSurface = component.surface;
        applyPortableStyle(row, component.style);
        const cellGesture = bindElementGesture(row, component.path);
        const cell = mountValueCell(row, {
          label: component.label ?? component.path.slice(1),
          min: endpoint.min,
          max: endpoint.max,
          value: endpoint.default,
          defaultValue: endpoint.default,
          step: isDiscrete ? 1 : 0,
          scale: component.scale ?? 'linear',
          unit: component.unit ?? '',
          disabled: Boolean(component.disabled),
          surface: component.surface,
          palette: component.style?.accent ? undefined : palKey,
          ...(component.style?.accent ? { accent: component.style.accent } : {}),
          onChange: emitValue,
        });
        cellGesture.afterMount();
        outBindings.push({
          destroy: () => {
            cellGesture.detach();
            cell.destroy();
          },
          sync: (st) => {
            cell.setValue(Number(value(st, component.path)), false);
          },
        });
        return row;
      }

      if (effectiveWidget === 'readout-field') {
        const row = document.createElement('div');
        row.className = 'manifold-readout-field';
        row.dataset.parameterPath = component.path;
        if (component.surface) row.dataset.mfSurface = component.surface;
        applyPortableStyle(row, component.style);
        const rfGesture = bindElementGesture(row, component.path);
        const rf = mountReadoutField(row, {
          label: component.label ?? component.path.slice(1),
          min: endpoint.min,
          max: endpoint.max,
          value: endpoint.default,
          defaultValue: endpoint.default,
          step: isDiscrete ? 1 : 0,
          scale: component.scale ?? 'linear',
          unit: component.unit ?? '',
          disabled: Boolean(component.disabled),
          surface: component.surface,
          palette: component.style?.accent ? undefined : palKey,
          ...(component.style?.accent ? { accent: component.style.accent } : {}),
          onChange: emitValue,
        });
        rfGesture.afterMount();
        outBindings.push({
          destroy: () => {
            rfGesture.detach();
            rf.destroy();
          },
          sync: (st) => {
            rf.setValue(Number(value(st, component.path)), false);
          },
        });
        return row;
      }

      if (component.choices?.length && effectiveWidget === 'step-selector') {
        const row = document.createElement('div');
        row.className = 'manifold-step-selector';
        row.dataset.parameterPath = component.path;
        if (component.surface) row.dataset.mfSurface = component.surface;
        applyPortableStyle(row, component.style);
        const stepper = mountStepSelector(row, {
          label: component.label ?? component.path.slice(1),
          choices: component.choices.map((choice, index) => ({
            label: choice,
            value: component.choiceValues?.[index] ?? index,
            disabled: component.disabledChoices?.includes(index) ?? false,
          })),
          value: endpoint.default,
          wrap: component.wrap !== false,
          disabled: Boolean(component.disabled),
          surface: component.surface,
          palette: component.style?.accent ? undefined : palKey,
          ...(component.style?.accent ? { accent: component.style.accent } : {}),
          onChange: (next) => send(component.path, Number(next), operation),
        });
        outBindings.push({
          destroy: stepper.destroy,
          sync: (st) => {
            stepper.setValue(Number(value(st, component.path)), false);
          },
        });
        return row;
      }

      if (
        effectiveWidget === 'toggle' ||
        (!effectiveWidget &&
          !component.choices?.length &&
          isDiscrete &&
          endpoint.min === 0 &&
          endpoint.max === 1)
      ) {
        const row = document.createElement('div');
        row.className = 'manifold-toggle';
        row.dataset.parameterPath = component.path;
        applyPortableStyle(row, component.style);
        const toggle = mountToggle(row, {
          label: component.label ?? component.path.slice(1),
          value: Number(endpoint.default) >= 0.5,
          palette: component.style?.accent ? undefined : palKey,
          ...(component.style?.accent
            ? {
                onColour: component.style.accent,
                offColour: component.style.background ?? '#334155',
                textColour: component.style.text,
              }
            : {}),
          onChange: (next) => send(component.path, next ? 1 : 0, operation),
        });
        outBindings.push({
          paint: toggle.paint,
          destroy: toggle.destroy,
          sync: (st) => {
            const current = findCurrent(st);
            toggle.setLabel(current.label ?? current.path.slice(1));
            if (current.style?.accent) {
              toggle.setStyle({
                onColour: current.style.accent,
                offColour: current.style.background ?? '#334155',
                textColour: current.style.text,
              });
            }
            toggle.setValue(Number(value(st, component.path)) >= 0.5, false);
          },
        });
        return row;
      }

      if (
        component.choices?.length &&
        (component.widget === 'segmented' || component.inlineChoices)
      ) {
        const row = document.createElement('div');
        row.className = 'manifold-segmented';
        row.dataset.parameterPath = component.path;
        applyPortableStyle(row, component.style);
        const seg = mountSegmented(row, {
          label: component.label ?? component.path.slice(1),
          options: component.choices.map((choice, index) => ({
            label: choice,
            value: component.choiceValues?.[index] ?? index,
            disabled: component.disabledChoices?.includes(index) ?? false,
          })),
          value: endpoint.default,
          selectedBg:
            component.style?.accent ?? resolvePalettePair(resolveTheme(element), palKey).colour,
          bg: component.style?.background,
          onChange: (next) => send(component.path, Number(next), operation),
        });
        outBindings.push({
          paint: seg.paint,
          destroy: seg.destroy,
          sync: (st) => {
            const current = findCurrent(st);
            seg.setLabel?.(current.label ?? current.path.slice(1));
            seg.setStyle?.({
              selectedBg:
                current.style?.accent ??
                resolvePalettePair(resolveTheme(element), current.palette || palKey).colour,
              bg: current.style?.background,
            });
            seg.setValue(Number(value(st, component.path)), false);
          },
        });
        return row;
      }

      if (component.choices?.length && component.widget === 'dropdown') {
        const row = document.createElement('div');
        row.className = 'manifold-dropdown';
        row.dataset.parameterPath = component.path;
        applyPortableStyle(row, component.style);
        const drop = mountDropdown(row, {
          id: component.id,
          label: component.label ?? component.path.slice(1),
          options: component.choices.map((choice, index) => ({
            label: choice,
            value: component.choiceValues?.[index] ?? index,
            disabled: component.disabledChoices?.includes(index) ?? false,
          })),
          value: endpoint.default,
          colour: component.style?.accent,
          bg: component.style?.background,
          onChange: (next) => send(component.path, Number(next), operation),
        });
        outBindings.push({
          paint: drop.paint,
          destroy: drop.destroy,
          sync: (st) => {
            const current = findCurrent(st);
            drop.setLabel?.(current.label ?? current.path.slice(1));
            drop.setStyle?.({
              colour: current.style?.accent,
              bg: current.style?.background,
            });
            drop.setValue(Number(value(st, component.path)), false);
          },
        });
        return row;
      }

      if (component.choices?.length) {
        const row = document.createElement('label');
        row.className = 'manifold-choice';
        applyPortableStyle(row, component.style);
        const caption = document.createElement('span');
        caption.className = 'manifold-choice-label';
        caption.textContent = component.label ?? component.path.slice(1);
        const select = document.createElement('select');
        select.dataset.parameterPath = component.path;
        select.setAttribute('aria-label', component.label ?? component.path);
        component.choices.forEach((choice, index) => {
          const option = document.createElement('option');
          option.value = String(component.choiceValues?.[index] ?? index);
          option.textContent = choice;
          option.disabled = component.disabledChoices?.includes(index) ?? false;
          select.append(option);
        });
        select.onchange = () => send(component.path, Number(select.value), operation);
        row.append(caption, select);
        outBindings.push({
          sync: (st) => {
            const current = findCurrent(st);
            caption.textContent = current.label ?? current.path.slice(1);
            select.value = String(value(st, component.path));
            [...select.options].forEach((option, index) => {
              option.disabled = current.disabledChoices?.includes(index) ?? false;
            });
            select.setAttribute('aria-label', current.label ?? current.path);
            select.style.color = current.style?.text ?? '';
            select.style.backgroundColor = current.style?.background ?? '';
            select.style.borderColor = current.style?.accent ?? '';
          },
        });
        return row;
      }

      if (component.widget === 'numberbox') {
        const row = document.createElement('div');
        row.className = 'manifold-numberbox';
        row.dataset.parameterPath = component.path;
        applyPortableStyle(row, component.style);
        const numGesture = bindElementGesture(row, component.path);
        const num = mountNumberBox(row, {
          label: component.label ?? component.path.slice(1),
          min: endpoint.min,
          max: endpoint.max,
          value: endpoint.default,
          step: isDiscrete ? 1 : 0.1,
          unit: component.unit ?? '',
          format: (v) =>
            formatControlValue(v, {
              min: endpoint.min,
              max: endpoint.max,
              discrete: isDiscrete,
              unit: component.unit ?? '',
            }),
          palette: component.style?.accent ? undefined : palKey,
          ...(component.style?.accent
            ? { colour: component.style.accent, bg: component.style.background ?? '#1e293b' }
            : {}),
          onChange: emitValue,
        });
        numGesture.afterMount();
        outBindings.push({
          paint: num.paint,
          destroy: () => {
            numGesture.detach();
            num.destroy();
          },
          sync: (st) => {
            const current = findCurrent(st);
            num.setLabel(current.label ?? current.path.slice(1));
            num.setValue(Number(value(st, component.path)), false);
          },
        });
        return row;
      }

      if (component.widget === 'fader') {
        const row = document.createElement('div');
        row.className = 'manifold-fader';
        row.dataset.parameterPath = component.path;
        applyPortableStyle(row, component.style);
        const unit = component.unit ?? '';
        const isDbUnit = typeof unit === 'string' && unit.trim().toLowerCase() === 'db';
        const isDbFader =
          component.scale !== 'linear' &&
          component.scale !== 'log' &&
          endpoint.min < 0 &&
          (isDbUnit || (!unit && endpoint.min <= -24 && endpoint.max <= 24));
        const formatFaderVal =
          typeof component.valueFormatter === 'function'
            ? (v) => String(component.valueFormatter(v))
            : isDbFader
              ? undefined
              : (v) =>
                  formatControlValue(v, {
                    min: endpoint.min,
                    max: endpoint.max,
                    discrete: isDiscrete,
                    unit,
                  });
        const faderKeyGesture = bindElementGesture(row, component.path, { pointer: false });
        const fader = mountFader(row, {
          label: component.label ?? component.path.slice(1),
          ...(isDbFader
            ? { minDb: endpoint.min, maxDb: endpoint.max }
            : { min: endpoint.min, max: endpoint.max, scale: component.scale ?? 'linear' }),
          value: endpoint.default,
          step: isDiscrete ? 1 : 0,
          format: formatFaderVal,
          height: component.height ?? UI_METRICS.faderHeight,
          showMeter: component.showMeter !== false,
          palette: palKey,
          onGestureStart: () => beginHostGesture(component.path),
          onGestureEnd: () => endHostGesture(component.path),
          onChange: emitValue,
        });
        faderKeyGesture.afterMount();
        outBindings.push({
          paint: fader.paint,
          destroy: () => {
            faderKeyGesture.detach();
            closeHostGestureNow(component.path);
            fader.destroy();
          },
          sync: (st) => {
            fader.setValue(Number(value(st, component.path)), false);
            const rms = st.analysis?.rms;
            if (Number.isFinite(rms)) fader.setLevel(rms, rms);
          },
        });
        return row;
      }

      if (component.widget === 'donut') {
        const row = document.createElement('div');
        row.className = 'manifold-donut';
        row.dataset.parameterPath = component.path;
        applyPortableStyle(row, component.style);
        const isLog = component.scale === 'log' && endpoint.min > 0 && endpoint.max > endpoint.min;
        const toUnit = (v) =>
          isLog
            ? Math.log(Math.max(endpoint.min, v) / endpoint.min) /
              Math.log(endpoint.max / endpoint.min)
            : (v - endpoint.min) / Math.max(1e-6, endpoint.max - endpoint.min);
        const fromUnit = (u) =>
          isLog
            ? endpoint.min * Math.pow(endpoint.max / endpoint.min, u)
            : endpoint.min + u * (endpoint.max - endpoint.min);
        const fmt = (v) =>
          formatControlValue(v, {
            min: endpoint.min,
            max: endpoint.max,
            discrete: isDiscrete,
            unit: component.unit ?? '',
          });
        const donutGesture = bindElementGesture(row, component.path);
        const donut = mountDonut(row, {
          label: component.label ?? component.path.slice(1),
          playhead: toUnit(endpoint.default),
          valueText: fmt(endpoint.default),
          palette: component.style?.accent ? undefined : palKey,
          ...(component.style?.accent ? { ringColour: component.style.accent } : {}),
          onSeek: (unit) => emitValue(fromUnit(unit)),
        });
        donutGesture.afterMount();
        outBindings.push({
          paint: donut.paint,
          destroy: () => {
            donutGesture.detach();
            donut.destroy();
          },
          sync: (st) => {
            const curVal = Number(value(st, component.path));
            donut.setPlayhead(toUnit(curVal), fmt(curVal));
          },
        });
        return row;
      }

      if (effectiveWidget === 'knob' || effectiveWidget === 'encoder') {
        const row = document.createElement('div');
        row.className = 'manifold-knob';
        row.dataset.parameterPath = component.path;
        if (component.surface) row.dataset.mfSurface = component.surface;
        if (component.description) row.setAttribute('aria-description', component.description);
        applyPortableStyle(row, component.style);
        const formatVal =
          typeof component.valueFormatter === 'function'
            ? (v) => String(component.valueFormatter(v))
            : (v) =>
                formatControlValue(v, {
                  min: endpoint.min,
                  max: endpoint.max,
                  discrete: isDiscrete,
                  unit: component.unit ?? '',
                });
        const knobKeyGesture = bindElementGesture(row, component.path, { pointer: false });
        const effectiveMode = effectiveWidget === 'encoder' ? 'encoder' : component.mode;
        const knob = mountKnob(row, {
          label: component.label ?? component.path.slice(1),
          min: endpoint.min,
          max: endpoint.max,
          value: endpoint.default,
          step: isDiscrete ? 1 : 0,
          scale: component.scale ?? 'linear',
          unit: component.unit ?? '',
          format: formatVal,
          disabled: Boolean(component.disabled),
          ...(effectiveMode ? { mode: effectiveMode } : {}),
          ...(component.wrap !== undefined ? { wrap: component.wrap } : {}),
          ...(component.detents !== undefined ? { detents: component.detents } : {}),
          ...(component.turns !== undefined ? { turns: component.turns } : {}),
          ...(component.variant ? { variant: component.variant } : {}),
          ...(component.size !== undefined ? { size: component.size } : {}),
          ...(component.labelPosition ? { labelPosition: component.labelPosition } : {}),
          ...(component.valuePosition ? { valuePosition: component.valuePosition } : {}),
          ...(component.labelCase ? { labelCase: component.labelCase } : {}),
          palette: component.style?.accent ? undefined : palKey,
          ...(component.style?.accent
            ? { colour: component.style.accent, bg: component.style.background ?? '#1e293b' }
            : {}),
          onGestureStart: () => beginHostGesture(component.path),
          onGestureEnd: () => endHostGesture(component.path),
          onChange: emitValue,
        });
        knobKeyGesture.afterMount();
        outBindings.push({
          paint: knob.paint,
          destroy: () => {
            knobKeyGesture.detach();
            closeHostGestureNow(component.path);
            knob.destroy();
          },
          sync: (st) => {
            const current = findCurrent(st);
            knob.setLabel(current.label ?? current.path.slice(1));
            knob.setValue(Number(value(st, component.path)), false);
          },
        });
        return row;
      }

      const row = document.createElement('div');
      row.className = 'manifold-slider';
      row.dataset.parameterPath = component.path;
      if (component.description) row.setAttribute('aria-description', component.description);
      applyPortableStyle(row, component.style);
      const formatSliderVal =
        typeof component.valueFormatter === 'function'
          ? (v) => String(component.valueFormatter(v))
          : (v) =>
              formatControlValue(v, {
                min: endpoint.min,
                max: endpoint.max,
                discrete: isDiscrete,
                unit: component.unit ?? '',
              });
      const sliderGesture = bindElementGesture(row, component.path);
      const slider = mountCompactSlider(row, {
        label: component.label ?? component.path,
        min: endpoint.min,
        max: endpoint.max,
        value: endpoint.default,
        step: isDiscrete ? 1 : 0,
        scale: component.scale ?? 'linear',
        format: formatSliderVal,
        palette: component.style?.accent ? undefined : palKey,
        ...(component.style?.accent
          ? {
              style: {
                colour: component.style.accent,
                bg: component.style.background ?? '#1e1b33',
                text: component.style.text,
              },
            }
          : {}),
      });
      slider.onChange(emitValue);
      sliderGesture.afterMount();
      outBindings.push({
        paint: slider.paint,
        destroy: () => {
          sliderGesture.detach();
          slider.destroy();
        },
        sync: (st) => {
          const current = findCurrent(st);
          slider.setLabel(current.label ?? current.path);
          if (current.style?.accent) {
            slider.setStyle({
              colour: current.style.accent,
              bg: current.style.background ?? '#1e1b33',
              text: current.style.text,
            });
          }
          slider.setValue(value(st, component.path));
        },
      });
      return row;
    }

    if (component.type === 'xypad') {
      const padEl = document.createElement('div');
      padEl.dataset.componentId = component.id;
      padEl.style.height = `${component.height ?? UI_METRICS.xypadHeight}px`;
      applyPortableStyle(padEl, component.style);
      const xEp = findEndpoint(state, component.xPath);
      const yEp = findEndpoint(state, component.yPath);
      const norm = (v, ep) => (ep && ep.max > ep.min ? (v - ep.min) / (ep.max - ep.min) : v);
      const denorm = (t, ep) => (ep ? ep.min + t * (ep.max - ep.min) : t);
      const xyGesture = bindElementGesture(padEl, [component.xPath, component.yPath]);
      const pad = mountXYPad(padEl, {
        title: component.label ?? '',
        xLabel: component.xLabel ?? 'X',
        yLabel: component.yLabel ?? 'Y',
        palette: component.style?.accent ? undefined : palKey,
        ...(component.style?.accent
          ? {
              handleColour: component.style.accent,
              bgColour: component.style.background ?? '#0d1420',
            }
          : {}),
        onChange: (nx, ny) => {
          const edits = [];
          if (component.xPath) edits.push({ path: component.xPath, value: denorm(nx, xEp) });
          if (component.yPath) edits.push({ path: component.yPath, value: denorm(ny, yEp) });
          if (edits.length) sendBatch(edits);
        },
      });
      xyGesture.afterMount();
      outBindings.push({
        paint: pad.paint,
        destroy: () => {
          xyGesture.detach();
          pad.destroy();
        },
        sync: (st) => {
          const xv = component.xPath ? value(st, component.xPath) : 0.5;
          const yv = component.yPath ? value(st, component.yPath) : 0.5;
          pad.setValues(norm(xv, xEp), norm(yv, yEp), false);
        },
      });
      return padEl;
    }

    if (component.type === 'meter') {
      const meterEl = document.createElement('div');
      meterEl.dataset.componentId = component.id;
      if (component.orientation === 'vertical') {
        meterEl.style.width = '18px';
        meterEl.style.height = `${component.height ?? UI_METRICS.faderHeight}px`;
        meterEl.style.flex = '0 0 auto';
      }
      applyPortableStyle(meterEl, component.style);
      const meter = mountMeter(meterEl, {
        value: component.value ?? 0,
        orientation: component.orientation ?? 'horizontal',
        colour: component.style?.accent ?? '#22c55e',
        bg: component.style?.background ?? '#1e293b',
      });
      outBindings.push({
        paint: meter.paint,
        destroy: meter.destroy,
        sync: (st) => {
          const current = findCurrent(st);
          const val = component.path
            ? value(st, component.path)
            : (st.analysis?.rms ?? current?.value ?? 0);
          meter.setValue(Number(val) || 0);
        },
      });
      return meterEl;
    }

    if (component.type === 'button') {
      // Composed MIDI pad (chord pad / drum pad) when `notes` array is present
      if (Array.isArray(component.notes) && component.notes.length > 0) {
        const padBtn = document.createElement('button');
        padBtn.type = 'button';
        padBtn.className = 'manifold-midi-pad';
        padBtn.dataset.componentId = component.id;
        if (Number.isFinite(component.height)) padBtn.style.minHeight = `${component.height}px`;
        applyPortableStyle(padBtn, component.style);

        const top = document.createElement('div');
        top.className = 'manifold-midi-pad-top';
        const sub = document.createElement('span');
        sub.className = 'manifold-midi-pad-sub';
        sub.textContent = component.sublabel ?? '';
        const badge = document.createElement('span');
        badge.className = 'manifold-midi-pad-badge';
        badge.textContent = component.badge ?? '';
        badge.hidden = !component.badge;
        top.append(sub, badge);

        const mainLbl = document.createElement('span');
        mainLbl.className = 'manifold-midi-pad-label';
        mainLbl.textContent = component.label ?? 'Pad';

        const hint = document.createElement('span');
        hint.className = 'manifold-midi-pad-hint';
        hint.textContent = component.hint ?? '';
        hint.hidden = !component.hint;

        padBtn.append(top, mainLbl, hint);

        let held = false;
        const notes = component.notes.map((n) => Math.max(0, Math.min(127, Math.round(n))));
        const vel = Math.max(1, Math.min(127, Math.round(component.velocity ?? 108)));
        const trigger = (on) => {
          if (held === on) return;
          held = on;
          padBtn.classList.toggle('held', on);
          for (const note of notes) {
            Promise.resolve(
              request({
                operation: 'event.send',
                event: { type: on ? 'note-on' : 'note-off', note, velocity: on ? vel : 0 },
                origin: 'retained',
              }),
            ).catch(onError);
          }
        };

        enableTouchSurface(padBtn);
        padBtn.addEventListener('pointerdown', (e) => {
          if (e.pointerType === 'mouse' && e.button !== 0) return;
          e.preventDefault();
          try {
            padBtn.setPointerCapture?.(e.pointerId);
          } catch {}
          trigger(true);
        });
        for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
          padBtn.addEventListener(ev, () => trigger(false));
        }

        const keyCap = String(component.badge ?? '').toUpperCase();
        const onKeyDown = (e) => {
          if (!keyCap || e.repeat || e.metaKey || e.ctrlKey || e.altKey) return;
          if (['INPUT', 'TEXTAREA', 'SELECT'].includes(document.activeElement?.tagName)) return;
          if (padBtn.closest('[hidden]')) return;
          if (e.key.toUpperCase() === keyCap) trigger(true);
        };
        const onKeyUp = (e) => {
          if (keyCap && e.key.toUpperCase() === keyCap) trigger(false);
        };
        if (keyCap && keyCap.length === 1) {
          window.addEventListener('keydown', onKeyDown);
          window.addEventListener('keyup', onKeyUp);
        }

        outBindings.push({
          sync: (st) => {
            const cur = findCurrent(st);
            const theme = resolveTheme(element);
            const pair = resolvePalettePair(theme, cur.palette || palKey);
            padBtn.style.setProperty('--pad-accent', cur.style?.accent ?? pair.colour);
            padBtn.style.setProperty('--pad-bg', cur.style?.background ?? pair.bg);
            mainLbl.textContent = cur.label ?? 'Pad';
            sub.textContent = cur.sublabel ?? '';
          },
          destroy: () => {
            if (held) trigger(false);
            if (keyCap && keyCap.length === 1) {
              window.removeEventListener('keydown', onKeyDown);
              window.removeEventListener('keyup', onKeyUp);
            }
          },
        });
        return padBtn;
      }

      const btnEl = document.createElement('div');
      btnEl.dataset.componentId = component.id;
      applyPortableStyle(btnEl, component.style);
      const btn = mountButton(btnEl, {
        label: component.label ?? 'Action',
        palette: component.style?.accent ? undefined : palKey,
        bg: component.style?.background,
        textColour: component.style?.text,
        onClick: () => {
          if (component.path) send(component.path, component.value ?? 1);
        },
      });
      outBindings.push({
        paint: btn.paint,
        destroy: btn.destroy,
        sync: (st) => {
          const current = findCurrent(st);
          btn.setLabel(current?.label ?? 'Action');
        },
      });
      return btnEl;
    }

    if (component.type === 'canvas') {
      const host = document.createElement('div');
      host.className = 'manifold-canvas';
      host.dataset.componentId = component.id;
      applyPortableStyle(host, component.style);
      const canvasHandle = mountManifoldCanvas(host, {
        commands: component.commands ?? [],
        width: component.width ?? component.style?.width,
        height: component.height ?? component.style?.height ?? UI_METRICS.canvasHeight ?? 140,
        label: component.label ?? 'Canvas',
        palette: component.style?.accent ? undefined : palKey,
        background: component.style?.background,
        border: component.style?.border,
      });
      outBindings.push({
        paint: canvasHandle.redraw,
        destroy: canvasHandle.destroy,
        sync: (st) => {
          const cur = findCurrent(st);
          canvasHandle.setCommands(cur?.commands ?? []);
        },
      });
      return host;
    }

    if (component.type === 'web-slot') {
      const slotEl = document.createElement('div');
      slotEl.className = 'manifold-web-slot';
      slotEl.dataset.componentId = component.id;
      slotEl.dataset.webSlotId = component.id;
      if (component.url) slotEl.dataset.webSlotUrl = component.url;
      slotEl.setAttribute('role', 'region');
      slotEl.setAttribute('aria-label', component.label ?? 'WebView Slot');
      slotEl.style.height = `${component.height ?? component.style?.height ?? UI_METRICS.webSlotHeight ?? 180}px`;
      if (Number.isFinite(component.width ?? component.style?.width)) {
        slotEl.style.width = `${component.width ?? component.style?.width}px`;
      }
      applyPortableStyle(slotEl, component.style);
      const caption = document.createElement('span');
      caption.className = 'manifold-web-slot-fallback';
      caption.textContent =
        component.fallbackLabel ?? component.label ?? component.url ?? 'Embedded WebView Slot';
      slotEl.append(caption);
      outBindings.push({
        sync: (st) => {
          const cur = findCurrent(st);
          const theme = resolveTheme(element);
          slotEl.style.backgroundColor = cur.style?.background ?? theme.surfaces.well;
          slotEl.style.border = `1px solid ${cur.style?.border ?? theme.surfaces.wellBorder ?? theme.surfaces.border}`;
          caption.style.color = theme.ink.wellMuted ?? theme.ink.muted;
          caption.textContent =
            cur.fallbackLabel ?? cur.label ?? cur.url ?? 'Embedded WebView Slot';
        },
      });
      return slotEl;
    }

    if (component.type === 'quality-badge') {
      const modes = ['auto', 'studio', 'live', 'eco'];
      let currentMode = 'auto';
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'manifold-quality-badge';
      btn.dataset.componentId = component.id;
      btn.disabled = Boolean(component.disabled);
      applyPortableStyle(btn, component.style);
      btn.addEventListener('click', () => {
        if (btn.disabled) return;
        const idx = modes.indexOf(currentMode);
        const next = modes[(idx + 1 + modes.length) % modes.length];
        currentMode = next;
        Promise.resolve(
          request({ operation: 'quality.setMode', mode: next, origin: 'retained' }),
        ).catch(onError);
      });
      outBindings.push({
        sync: (st) => {
          const cur = findCurrent(st);
          const q = st.quality ?? {};
          currentMode = String(q.mode || 'auto').toLowerCase();
          const tier = String(q.effectiveTier || 'studio').toUpperCase();
          const text = q.offline
            ? `OFFLINE · ${tier}`
            : currentMode === 'auto'
              ? `AUTO · ${tier}`
              : currentMode.toUpperCase();
          btn.textContent = cur.label ? `${cur.label} ${text}` : text;
          btn.setAttribute('aria-label', `${cur.label || 'Audio Quality Mode'}: ${text}`);
        },
      });
      return btn;
    }

    if (component.type === 'network-status') {
      const pill = document.createElement('span');
      pill.className = 'manifold-network-status';
      pill.dataset.componentId = component.id;
      pill.setAttribute('role', 'status');
      applyPortableStyle(pill, component.style);
      outBindings.push({
        sync: (st) => {
          const cur = findCurrent(st);
          const n = st.network ?? {};
          let text = 'NET OFF';
          if (n.error) {
            text = 'NET ERR';
          } else if (n.active) {
            const parts = [];
            if (n.oscPort > 0) parts.push(`OSC :${n.oscPort}`);
            if (n.oscQueryUrl) parts.push('OSCQ');
            if (n.linkPeers > 0 || n.linkTempo != null) parts.push(`LINK ${n.linkPeers ?? 0}`);
            text = parts.length ? parts.join(' · ') : 'NET ACTIVE';
          }
          pill.textContent = cur.label ? `${cur.label} ${text}` : text;
        },
      });
      return pill;
    }

    if (component.type === 'curve') {
      const canvas = document.createElement('canvas');
      canvas.dataset.componentId = component.id;
      canvas.className = 'manifold-curve';
      canvas.setAttribute('role', 'img');
      applyPortableStyle(canvas, component.style);
      let current = component;
      const paint = () => {
        const theme = resolveTheme(element);
        const pair = resolvePalettePair(theme, current.palette || palKey);
        const ratio = window.devicePixelRatio || 1,
          w = canvas.clientWidth || 240,
          h = current.height ?? 108;
        canvas.style.height = h + 'px';
        canvas.width = Math.max(1, Math.round(w * ratio));
        canvas.height = Math.max(1, Math.round(h * ratio));
        const pen = canvas.getContext('2d');
        pen.setTransform(ratio, 0, 0, ratio, 0, 0);
        pen.fillStyle = current.style?.background ?? theme.surfaces.well;
        pen.fillRect(0, 0, w, h);
        pen.strokeStyle = theme.surfaces.grid;
        pen.lineWidth = 1;
        for (let i = 1; i <= 3; i++) {
          pen.beginPath();
          pen.moveTo(0, (h * i) / 4);
          pen.lineTo(w, (h * i) / 4);
          pen.stroke();
        }
        const stroke = current.color ?? current.style?.accent ?? pair.colour;
        pen.strokeStyle = stroke;
        pen.lineWidth = 1.75;
        pen.beginPath();
        (current.points ?? []).forEach(([x, y], i) => {
          i ? pen.lineTo(x * w, (1 - y) * h) : pen.moveTo(x * w, (1 - y) * h);
        });
        pen.stroke();
        if (current.label) {
          pen.fillStyle = current.style?.text ?? stroke;
          pen.font = '11px system-ui';
          pen.fillText(current.label, 6, 14);
        }
      };
      outBindings.push({
        paint,
        sync: (st) => {
          current = findCurrent(st);
          canvas.setAttribute('aria-label', current.label ?? 'Curve');
        },
      });
      return canvas;
    }

    if (component.type === 'adsr') {
      const adsrEl = document.createElement('div');
      adsrEl.dataset.componentId = component.id;
      adsrEl.style.height = `${component.height ?? UI_METRICS.adsrHeight}px`;
      applyPortableStyle(adsrEl, component.style);
      const aEp = findEndpoint(state, component.attackPath);
      const dEp = findEndpoint(state, component.decayPath);
      const sEp = findEndpoint(state, component.sustainPath);
      const rEp = findEndpoint(state, component.releasePath);
      const clampEp = (v, ep) => (ep ? Math.max(ep.min, Math.min(ep.max, v)) : v);
      const readVal = (st, path, fb) => {
        const v = path ? value(st, path) : undefined;
        return Number.isFinite(v) ? v : fb;
      };
      const adsrGesture = bindElementGesture(adsrEl, [
        component.attackPath,
        component.decayPath,
        component.sustainPath,
        component.releasePath,
      ]);
      const adsrHandle = mountAdsr(adsrEl, {
        title: component.title ?? component.label ?? '',
        palette: palKey,
        height: component.height ?? UI_METRICS.adsrHeight,
        attack: readVal(state, component.attackPath, 0.02),
        decay: readVal(state, component.decayPath, 0.25),
        sustain: readVal(state, component.sustainPath, 0.65),
        release: readVal(state, component.releasePath, 0.45),
        onChange: (next) => {
          const edits = [];
          if (component.attackPath && aEp)
            edits.push({ path: component.attackPath, value: clampEp(next.attack, aEp) });
          if (component.decayPath && dEp)
            edits.push({ path: component.decayPath, value: clampEp(next.decay, dEp) });
          if (component.sustainPath && sEp)
            edits.push({ path: component.sustainPath, value: clampEp(next.sustain, sEp) });
          if (component.releasePath && rEp)
            edits.push({ path: component.releasePath, value: clampEp(next.release, rEp) });
          if (edits.length) sendBatch(edits);
        },
      });
      adsrGesture.afterMount();
      outBindings.push({
        destroy: () => {
          adsrGesture.detach();
          adsrHandle.destroy();
        },
        sync: (st) => {
          adsrHandle.setValues(
            {
              attack: readVal(st, component.attackPath, 0.02),
              decay: readVal(st, component.decayPath, 0.25),
              sustain: readVal(st, component.sustainPath, 0.65),
              release: readVal(st, component.releasePath, 0.45),
            },
            false,
          );
        },
      });
      return adsrEl;
    }

    if (component.type === 'eq') {
      const eqEl = document.createElement('div');
      eqEl.dataset.componentId = component.id;
      eqEl.style.height = `${component.height ?? UI_METRICS.eqHeight}px`;
      applyPortableStyle(eqEl, component.style);
      const bandDefs = component.bands ?? [];
      const readBands = (st) =>
        bandDefs.map((b, i) => ({
          type: b.bandType ?? 'peak',
          freq: b.freqPath ? (value(st, b.freqPath) ?? 1000) : (b.freq ?? 1000),
          gain: b.gainPath ? (value(st, b.gainPath) ?? 0) : (b.gain ?? 0),
          q: b.qPath ? (value(st, b.qPath) ?? 1) : (b.q ?? 1),
          enabled: b.enabledPath ? (value(st, b.enabledPath) ?? 1) >= 0.5 : true,
          palette: b.palette || GROUP_PALETTES[i % GROUP_PALETTES.length],
        }));
      const eqHandle = mountEq(eqEl, {
        title: component.label ?? 'PARAMETRIC EQ',
        height: component.height ?? UI_METRICS.eqHeight,
        bands: readBands(state),
        onChange: (idx, band) => {
          const def = bandDefs[idx];
          if (!def) return;
          const edits = [];
          const clampPath = (p, v) => {
            const ep = findEndpoint(state, p);
            return ep ? Math.max(ep.min, Math.min(ep.max, v)) : v;
          };
          if (def.freqPath)
            edits.push({ path: def.freqPath, value: clampPath(def.freqPath, band.freq) });
          if (def.gainPath)
            edits.push({ path: def.gainPath, value: clampPath(def.gainPath, band.gain) });
          if (def.qPath) edits.push({ path: def.qPath, value: clampPath(def.qPath, band.q) });
          if (edits.length) sendBatch(edits);
        },
      });
      outBindings.push({
        destroy: eqHandle.destroy,
        paint: eqHandle.paint,
        sync: (st) => eqHandle.setBands(readBands(st)),
      });
      return eqEl;
    }

    if (component.type === 'spatial-panner') {
      const panEl = document.createElement('div');
      panEl.dataset.componentId = component.id;
      panEl.style.height = `${component.height ?? UI_METRICS.spatialPannerHeight}px`;
      applyPortableStyle(panEl, component.style);
      const azEp = findEndpoint(state, component.azimuthPath);
      const distEp = findEndpoint(state, component.distancePath);
      const spEp = findEndpoint(state, component.spreadPath);
      const toXY = (st) => {
        const azDeg = component.azimuthPath ? (value(st, component.azimuthPath) ?? 0) : 0;
        const minD = distEp?.min ?? 0;
        const maxD = distEp?.max ?? 10;
        const dist = component.distancePath ? (value(st, component.distancePath) ?? minD) : minD;
        const span = Math.max(1e-6, maxD - minD);
        const r = Math.max(0, Math.min(1, (dist - minD) / span));
        const rad = (azDeg * Math.PI) / 180;
        return {
          id: 'src',
          label: component.label ?? 'FOA',
          x: -Math.sin(rad) * r,
          y: Math.cos(rad) * r,
          spread: component.spreadPath
            ? Math.max(0, Math.min(1, (value(st, component.spreadPath) ?? 15) / (spEp?.max ?? 180)))
            : 0.25,
          palette: palKey,
        };
      };
      const panGesture = bindElementGesture(panEl, [component.azimuthPath, component.distancePath]);
      const panHandle = mountSpatialPanner(panEl, {
        roomName: component.label ?? '360° SOUNDFIELD',
        height: component.height ?? UI_METRICS.spatialPannerHeight,
        distRange: distEp ? [distEp.min, distEp.max] : [0, 10],
        sources: [toXY(state)],
        onChange: (_idx, src) => {
          const edits = [];
          const rawR = Math.hypot(src.x, src.y);
          const r = rawR < 0.025 ? 0 : Math.min(1, rawR);
          const azDeg = r === 0 ? 0 : (-Math.atan2(src.x, src.y) * 180) / Math.PI;
          if (component.azimuthPath && azEp) {
            edits.push({
              path: component.azimuthPath,
              value: Math.max(azEp.min, Math.min(azEp.max, azDeg)),
            });
          }
          if (component.distancePath && distEp) {
            const d = distEp.min + r * (distEp.max - distEp.min);
            edits.push({ path: component.distancePath, value: d });
          }
          if (edits.length) sendBatch(edits);
        },
      });
      panGesture.afterMount();
      outBindings.push({
        destroy: () => {
          panGesture.detach();
          panHandle.destroy();
        },
        paint: panHandle.paint,
        sync: (st) => panHandle.setSources([toXY(st)]),
      });
      return panEl;
    }

    if (component.type === 'step-grid') {
      const gridEl = document.createElement('div');
      gridEl.dataset.componentId = component.id;
      gridEl.style.height = `${component.height ?? UI_METRICS.stepGridHeight}px`;
      applyPortableStyle(gridEl, component.style);
      const sgHandle = mountStepGrid(gridEl, {
        steps: component.steps ?? 16,
        rows: component.rows ?? ['HI', 'SN', 'OH', 'KD'],
        rowPalettes: GROUP_PALETTES,
        initial: component.pattern,
        height: component.height ?? UI_METRICS.stepGridHeight,
        onChange: (r, c, active) => {
          const idx = r * (component.steps ?? 16) + c;
          const path = component.stepPaths?.[idx];
          if (path) send(path, active ? 1 : 0);
        },
      });
      outBindings.push({
        destroy: sgHandle.destroy,
        paint: sgHandle.paint,
        sync: () => {},
      });
      return gridEl;
    }

    if (component.type === 'scope') {
      const scopeEl = document.createElement('div');
      scopeEl.dataset.componentId = component.id;
      scopeEl.style.height = `${component.height ?? UI_METRICS.scopeHeight}px`;
      applyPortableStyle(scopeEl, component.style);
      const scope = mountOscilloscope(scopeEl, {
        title: component.label ?? 'OUTPUT SCOPE',
        palette: palKey,
        height: component.height ?? UI_METRICS.scopeHeight,
        empty: true,
        compareSamples: null,
      });
      outBindings.push({
        destroy: scope.destroy,
        pushSamples: (s) => scope.pushSamples(s, null),
        sync: (st) => {
          const wf = st.analysis?.waveform;
          if (wf && wf.length) scope.pushSamples(wf, null);
        },
      });
      return scopeEl;
    }

    if (component.type === 'spectrum') {
      const specEl = document.createElement('div');
      specEl.dataset.componentId = component.id;
      specEl.style.height = `${component.height ?? UI_METRICS.spectrumHeight}px`;
      applyPortableStyle(specEl, component.style);
      const spec = mountSpectrum(specEl, {
        title: component.label ?? 'FFT SPECTRUM',
        palette: palKey,
        height: component.height ?? UI_METRICS.spectrumHeight,
        empty: true,
      });
      outBindings.push({
        destroy: spec.destroy,
        pushBins: (b) => spec.pushBins(b),
        sync: (st) => {
          const bins = st.analysis?.spectrum;
          if (bins && bins.length) spec.pushBins(bins);
        },
      });
      return specEl;
    }

    if (component.type === 'vectorscope') {
      const vecEl = document.createElement('div');
      vecEl.dataset.componentId = component.id;
      vecEl.style.height = `${component.height ?? UI_METRICS.vectorscopeHeight}px`;
      applyPortableStyle(vecEl, component.style);
      const vec = mountVectorscope(vecEl, {
        title: component.label ?? 'VECTORSCOPE',
        palette: palKey,
        height: component.height ?? UI_METRICS.vectorscopeHeight,
        empty: true,
      });
      outBindings.push({
        destroy: vec.destroy,
        paint: vec.paint,
        sync: (st) => {
          const wf = st.analysis?.waveform;
          const wfR = st.analysis?.waveformR ?? wf;
          if (wf && wf.length) vec.pushStereo(wf, wfR);
        },
      });
      return vecEl;
    }

    if (component.type === 'loudness') {
      const loudEl = document.createElement('div');
      loudEl.dataset.componentId = component.id;
      loudEl.style.height = `${component.height ?? UI_METRICS.loudnessHeight}px`;
      applyPortableStyle(loudEl, component.style);
      const loud = mountLoudnessMeter(loudEl, {
        targetLufs: component.targetLufs ?? -14,
        height: component.height ?? UI_METRICS.loudnessHeight,
      });
      outBindings.push({
        destroy: loud.destroy,
        sync: (st) => {
          const m = st.analysis?.loudness;
          if (m) loud.pushMetrics(m);
        },
      });
      return loudEl;
    }

    if (component.type === 'wavetable') {
      const wtEl = document.createElement('div');
      wtEl.dataset.componentId = component.id;
      applyPortableStyle(wtEl, component.style);
      const makeFrames = (bankIdx) =>
        Array.from({ length: 16 }, (_, f) => {
          const m = f / 15;
          const samples = new Float32Array(64);
          for (let i = 0; i < 64; i++) {
            const p = (i / 64) * Math.PI * 2;
            const h2 = Math.sin(p * (2 + (bankIdx % 3))) * m * 0.6;
            const h3 = Math.sin(p * (3 + (bankIdx % 5))) * m * m * 0.42;
            const base = Math.sin(p * (1 + Math.floor(bankIdx / 2)) + m * 2.2) * (1 - 0.3 * m);
            samples[i] = Math.max(-1, Math.min(1, base + h2 + h3));
          }
          return samples;
        });
      const morphPath = component.morphPath || component.path || '';
      const tablePath = component.tablePath || '';
      const initBank = tablePath ? Math.round(Number(value(state, tablePath) ?? 0)) : 0;
      const initMorph = morphPath
        ? Number(value(state, morphPath) ?? 0.35)
        : (component.value ?? 0.35);
      const wt = mountWavetableView(wtEl, {
        title: component.label || 'WAVETABLE 3D',
        palette: palKey,
        height: component.height ?? UI_METRICS.wavetableHeight ?? 136,
        morph: initMorph,
        frames: makeFrames(initBank),
        onChange: (morph) => {
          if (morphPath) send(morphPath, morph);
        },
      });
      let lastBank = initBank;
      outBindings.push({
        paint: wt.paint,
        destroy: wt.destroy,
        sync: (st) => {
          if (morphPath) {
            const v = value(st, morphPath);
            if (Number.isFinite(v)) wt.setMorph(Number(v), false);
          }
          if (tablePath) {
            const b = Math.round(Number(value(st, tablePath) ?? 0));
            if (b !== lastBank) {
              lastBank = b;
              wt.setFrames(makeFrames(b));
            }
          }
        },
      });
      return wtEl;
    }

    if (component.type === 'timeline') {
      const tlEl = document.createElement('div');
      tlEl.dataset.componentId = component.id;
      applyPortableStyle(tlEl, component.style);
      const rawTracks =
        Array.isArray(component.tracks) && component.tracks.length
          ? component.tracks
          : [
              { id: 't1', name: 'Layer 1', kind: 'audio', palette: 'cyan' },
              { id: 't2', name: 'Layer 2', kind: 'audio', palette: 'amber' },
            ];
      const buildTracks = (st) =>
        rawTracks.map((t, idx) => ({
          id: t.id ?? `track-${idx + 1}`,
          name: t.name ?? `Layer ${idx + 1}`,
          kind: t.kind ?? 'audio',
          palette: t.palette ?? GROUP_PALETTES[idx % GROUP_PALETTES.length],
          muted: t.mutePath ? Number(value(st, t.mutePath) ?? 0) >= 0.5 : Boolean(t.muted),
          armed: t.armPath ? Number(value(st, t.armPath) ?? 0) >= 0.5 : Boolean(t.armed),
          clips:
            Array.isArray(t.clips) && t.clips.length
              ? t.clips
              : [
                  {
                    id: `clip-${idx + 1}`,
                    name: t.clipName ?? `Loop ${idx + 1}`,
                    startBeat: 0,
                    lengthBeats: component.loopEnd ?? 16,
                  },
                ],
        }));
      const tl = mountTimeline(tlEl, {
        totalBeats: component.totalBeats ?? 32,
        beatsPerBar: component.beatsPerBar ?? 4,
        loopStart: component.loopStart ?? 0,
        loopEnd: component.loopEnd ?? 16,
        loopEnabled: component.loopEnabled !== false,
        height: component.height ?? Math.max(120, 44 + rawTracks.length * 44),
        tracks: buildTracks(state),
        onSeek: (beat) => {
          if (component.seekPath) {
            const len = Math.max(1, component.loopEnd ?? 16);
            send(component.seekPath, Math.max(0, Math.min(1, beat / len)));
          }
        },
        onTrackToggle: (trackId, kind, val) => {
          const match = rawTracks.find((t, i) => (t.id ?? `track-${i + 1}`) === trackId);
          if (!match) return;
          if (kind === 'mute' && match.mutePath) send(match.mutePath, val ? 1 : 0);
          if (kind === 'arm' && match.armPath) send(match.armPath, val ? 1 : 0);
        },
      });
      outBindings.push({
        paint: tl.paint,
        destroy: tl.destroy,
        sync: (st) => {
          tl.setTracks(buildTracks(st));
          const beat = st.analysis?.beat;
          if (Number.isFinite(beat)) tl.setPlayhead(Number(beat) % (component.loopEnd ?? 16));
        },
      });
      return tlEl;
    }

    if (component.type === 'waveform') {
      const wfEl = document.createElement('div');
      wfEl.dataset.componentId = component.id;
      applyPortableStyle(wfEl, component.style);
      const wf = mountWaveform(wfEl, {
        title: component.label || 'WAVEFORM',
        palette: palKey,
        height: component.height ?? UI_METRICS.waveformHeight ?? 96,
        onSeek: (u) => {
          if (component.seekPath) send(component.seekPath, u);
        },
      });
      outBindings.push({
        paint: wf.paint,
        destroy: wf.destroy,
        sync: (st) => {
          const samples = st.analysis?.waveform;
          if (samples && samples.length) wf.setSamples(Float32Array.from(samples));
          if (component.seekPath) {
            const u = value(st, component.seekPath);
            if (Number.isFinite(u)) wf.setPlayhead(Number(u));
          }
        },
      });
      return wfEl;
    }

    if (component.type === 'euclidean') {
      const euEl = document.createElement('div');
      euEl.dataset.componentId = component.id;
      applyPortableStyle(euEl, component.style);
      const readRings = (st) => [
        {
          id: 'ring-0',
          label: component.label || 'EUCLIDEAN',
          steps: Math.max(
            2,
            Math.round(
              Number(
                component.stepsPath ? value(st, component.stepsPath) : (component.steps ?? 16),
              ) || 16,
            ),
          ),
          pulses: Math.max(
            1,
            Math.round(
              Number(
                component.pulsesPath ? value(st, component.pulsesPath) : (component.pulses ?? 5),
              ) || 5,
            ),
          ),
          rotation: Math.max(
            0,
            Math.round(
              Number(
                component.rotationPath
                  ? value(st, component.rotationPath)
                  : (component.rotation ?? 0),
              ) || 0,
            ),
          ),
          palette: palKey,
        },
      ];
      const eu = mountEuclidean(euEl, {
        height: component.height ?? UI_METRICS.euclideanHeight ?? 148,
        rings: readRings(state),
        onChange: (rings) => {
          const r = rings?.[0];
          if (!r) return;
          const edits = [];
          if (component.stepsPath && Number.isFinite(r.steps))
            edits.push({ path: component.stepsPath, value: r.steps });
          if (component.pulsesPath && Number.isFinite(r.pulses))
            edits.push({ path: component.pulsesPath, value: r.pulses });
          if (component.rotationPath && Number.isFinite(r.rotation))
            edits.push({ path: component.rotationPath, value: r.rotation });
          if (edits.length) sendBatch(edits);
        },
      });
      outBindings.push({
        paint: eu.paint,
        destroy: eu.destroy,
        sync: (st) => {
          eu.setRings(readRings(st));
          const beat = st.analysis?.beat;
          if (Number.isFinite(beat)) eu.setPlayhead((Number(beat) / 4) % 1);
        },
      });
      return euEl;
    }

    if (component.type === 'granular') {
      const grEl = document.createElement('div');
      grEl.dataset.componentId = component.id;
      applyPortableStyle(grEl, component.style);
      const normOf = (st, path, fallback) => {
        if (!path) return fallback;
        const ep = findEndpoint(st, path);
        const v = value(st, path);
        if (!Number.isFinite(v)) return fallback;
        if (ep && Number.isFinite(ep.min) && Number.isFinite(ep.max) && ep.max > ep.min) {
          return Math.max(0, Math.min(1, (v - ep.min) / (ep.max - ep.min)));
        }
        return Math.max(0, Math.min(1, Number(v)));
      };
      const denormTo = (st, path, u) => {
        const ep = findEndpoint(st, path);
        const clamped = Math.max(0, Math.min(1, u));
        if (ep && Number.isFinite(ep.min) && Number.isFinite(ep.max) && ep.max > ep.min) {
          return ep.min + clamped * (ep.max - ep.min);
        }
        return clamped;
      };
      const readGranular = (st) => {
        const pos = normOf(st, component.positionPath, 0.5);
        const spray = 0.02 + normOf(st, component.sprayPath, 0.35) * 0.48;
        const loopStart = normOf(st, component.regionStartPath, 0.1);
        const loopEnd = Math.max(loopStart + 0.05, normOf(st, component.regionEndPath, 0.9));
        const sizeNorm = normOf(st, component.sizePath, 0.3);
        const grainCount = Math.max(3, Math.min(12, Math.round(3 + (1 - sizeNorm) * 8)));
        const grains = Array.from({ length: grainCount }, (_, i) => {
          const frac = grainCount > 1 ? i / (grainCount - 1) - 0.5 : 0;
          return {
            pos: Math.max(0, Math.min(1, pos + frac * spray)),
            amp: 0.45 + 0.5 * (1 - Math.abs(frac) * 1.6),
            pan: Math.max(-1, Math.min(1, frac * 1.8)),
          };
        });
        return { position: pos, spray, loopStart, loopEnd, grains };
      };
      const initGran = readGranular(state);
      const gr = mountGranularView(grEl, {
        title: component.label || 'GRANULAR CLOUD',
        palette: palKey,
        height: component.height ?? UI_METRICS.granularHeight ?? 124,
        position: initGran.position,
        spray: initGran.spray,
        loopStart: initGran.loopStart,
        loopEnd: initGran.loopEnd,
        grains: initGran.grains,
        onChange: ({ position, spray, loopStart, loopEnd }) => {
          const cur = runtime.snapshot();
          const edits = [];
          if (component.positionPath && Number.isFinite(position)) {
            edits.push({
              path: component.positionPath,
              value: denormTo(cur, component.positionPath, position),
            });
          }
          if (component.sprayPath && Number.isFinite(spray)) {
            const sprayNorm = Math.max(0, Math.min(1, (spray - 0.02) / 0.48));
            edits.push({
              path: component.sprayPath,
              value: denormTo(cur, component.sprayPath, sprayNorm),
            });
          }
          if (component.regionStartPath && Number.isFinite(loopStart)) {
            edits.push({
              path: component.regionStartPath,
              value: denormTo(cur, component.regionStartPath, loopStart),
            });
          }
          if (component.regionEndPath && Number.isFinite(loopEnd)) {
            edits.push({
              path: component.regionEndPath,
              value: denormTo(cur, component.regionEndPath, loopEnd),
            });
          }
          if (edits.length) sendBatch(edits);
        },
      });
      outBindings.push({
        paint: gr.paint,
        destroy: gr.destroy,
        sync: (st) => {
          const next = readGranular(st);
          gr.setState({
            position: next.position,
            spray: next.spray,
            loopStart: next.loopStart,
            loopEnd: next.loopEnd,
          });
          gr.setGrains(next.grains);
        },
      });
      return grEl;
    }

    if (component.type === 'dynamics-history') {
      const dhEl = document.createElement('div');
      dhEl.dataset.componentId = component.id;
      applyPortableStyle(dhEl, component.style);
      const readThreshold = (st) => {
        if (component.thresholdPath) {
          const v = value(st, component.thresholdPath);
          if (Number.isFinite(v)) return Number(v);
        }
        return Number.isFinite(component.thresholdDb) ? Number(component.thresholdDb) : -12;
      };
      const readRatio = (st) => {
        if (component.ratioPath) {
          const v = value(st, component.ratioPath);
          if (Number.isFinite(v) && v >= 1) return Number(v);
        }
        return 10;
      };
      const dh = mountDynamicsHistory(dhEl, {
        title: component.label || 'DYNAMICS',
        height: component.height ?? UI_METRICS.dynamicsHistoryHeight ?? 116,
        thresholdDb: readThreshold(state),
        lufsM: -60,
        lufsS: -60,
        truePeakDb: -60,
        maxGrDb: 0,
        empty: true,
      });
      outBindings.push({
        paint: dh.paint,
        destroy: dh.destroy,
        sync: (st) => {
          const thr = readThreshold(st);
          const ratio = readRatio(st);
          dh.setThreshold(thr);
          const rms = st.analysis?.rms;
          const peak = st.analysis?.peak;
          if (Number.isFinite(rms)) {
            const inputDb = rms > 1e-6 ? 20 * Math.log10(rms) : -48;
            const peakDb = Number.isFinite(peak) && peak > 1e-6 ? 20 * Math.log10(peak) : inputDb;
            const grDb = Number.isFinite(st.analysis?.gainReductionDb)
              ? Number(st.analysis.gainReductionDb)
              : peakDb > thr
                ? -(peakDb - thr) * (1 - 1 / Math.max(1, ratio))
                : 0;
            const outputDb = Math.max(-48, inputDb + grDb);
            dh.pushFrame({
              inputDb,
              outputDb,
              grDb,
              lufsM: st.analysis?.loudness?.momentary,
              lufsS: st.analysis?.loudness?.shortTerm,
              truePeakDb: st.analysis?.loudness?.truePeak ?? peakDb,
            });
          }
        },
      });
      return dhEl;
    }

    if (component.type === 'chord-pads') {
      const padsEl = document.createElement('div');
      padsEl.dataset.componentId = component.id;
      applyPortableStyle(padsEl, component.style);
      const pads = mountChordPads(padsEl, {
        root: component.root ?? 0,
        scale: component.scale ?? 'minor',
        chordSet: component.chordSet ?? 'dub9',
        octave: component.octave ?? 3,
        showToolbar: component.showToolbar !== false,
        request,
      });
      outBindings.push({ destroy: pads.destroy, sync: () => {} });
      return padsEl;
    }

    if (component.type === 'keyboard') {
      const keyboard = document.createElement('div');
      const wrap = document.createElement('div');
      applyPortableStyle(wrap, component.style);
      wrap.append(keyboard);
      const binding = mountKeyboard(keyboard, component, request, onError);
      outBindings.push({
        destroy: binding.destroy,
        sync: (st) => binding.sync(findCurrent(st)?.activeNotes ?? []),
      });
      return wrap;
    }

    if (component.type === 'label') {
      const label = document.createElement('span');
      label.className = 'manifold-label';
      label.dataset.componentId = component.id;
      applyPortableStyle(label, component.style);
      outBindings.push({
        sync: (st) => {
          const current = findCurrent(st);
          label.textContent = current.label ?? '';
          label.style.color = current.style?.text ?? current.style?.accent ?? '';
          label.style.backgroundColor = current.style?.background ?? '';
          label.style.fontSize = current.fontSize
            ? current.fontSize + 'px'
            : current.style?.fontSize
              ? current.style.fontSize + 'px'
              : '';
        },
      });
      return label;
    }

    const fallback = document.createElement('div');
    fallback.dataset.componentId = component.id;
    return fallback;
  }

  function display(state) {
    const presented = gesture.presentation?.(state) ?? state;
    const components = presented.components ?? presented.view ?? state.view;
    state = { ...presented, view: components };
    const next = JSON.stringify([
      state.view.map(schemaOf),
      state.graph.endpoints,
      (state.graph.controls ?? []).map(({ value, ...schema }) => schema),
    ]);
    if (next !== signature) {
      const previous = items,
        nextItems = new Map(),
        responseChildren = [],
        controlChildren = [],
        desired = new Map();
      const parameterSchemaChanged =
        !signature ||
        JSON.stringify(JSON.parse(signature).slice(1)) !==
          JSON.stringify(JSON.parse(next).slice(1));
      bindings = [];
      signature = next;
      element.classList.toggle('has-response', hasComponentType(state.view, ['filter-response']));
      const groups = new Map();
      const groupPalettes = new Map();
      const groupCounter = { value: 0 };
      const hasGroups = state.view.some((c) => c.group || c.type === 'group');
      controls.classList.toggle('has-groups', hasGroups);

      for (const component of state.view) {
        let container = controls;
        let inheritedPal = component.palette || 'blue';
        if (component.group && component.type !== 'group') {
          if (!groups.has(component.group)) {
            const gIdx = groupCounter.value++;
            const gPal =
              state.view.find((c) => c.group === component.group && c.palette)?.palette ??
              GROUP_PALETTES[gIdx % GROUP_PALETTES.length];
            groupPalettes.set(component.group, gPal);
            let entry = groupElements.get(component.group);
            if (!entry) {
              const group = document.createElement('section'),
                heading = document.createElement('h3');
              heading.textContent = component.group;
              entry = { group, heading };
              groupElements.set(component.group, entry);
            }
            const { group, heading } = entry;
            const groupMembers = state.view.filter((c) => c.group === component.group);
            group.classList.toggle(
              'curves-only',
              groupMembers.every((c) => c.type === 'curve'),
            );
            group.classList.toggle(
              'full-width',
              groupMembers.every((c) =>
                ['curve', 'keyboard', 'chord-pads', 'tabs', 'step-grid', 'eq'].includes(c.type),
              ),
            );
            group.classList.toggle(
              'knobs-only',
              groupMembers.length > 0 &&
                groupMembers.every(
                  (c) =>
                    ['parameter', 'control'].includes(c.type) &&
                    ['knob', 'donut'].includes(c.widget),
                ),
            );
            groups.set(component.group, group);
            controlChildren.push(group);
            desired.set(group, [heading]);
            bindings.push({
              sync: (st) => {
                const first = st.view.find((c) => c.group === component.group);
                const theme = resolveTheme(element);
                heading.style.color =
                  first?.style?.accent ?? resolvePalettePair(theme, gPal).colour;
              },
            });
          }
          container = groups.get(component.group);
          inheritedPal = groupPalettes.get(component.group) ?? inheritedPal;
        }

        const prior = previous.get(component.id),
          key = schemaOf(component);
        const children =
          component.type === 'filter-response'
            ? responseChildren
            : component.group && component.type !== 'group'
              ? desired.get(container)
              : controlChildren;

        if (
          prior &&
          prior.schema === key &&
          !(parameterSchemaChanged && ['parameter', 'control'].includes(component.type))
        ) {
          nextItems.set(component.id, prior);
          bindings.push(...prior.bindings);
          children.push(prior.element);
          continue;
        }

        prior?.bindings.forEach((binding) => binding.destroy?.());
        const firstBinding = bindings.length;
        const node = mountLeafOrContainer(component, state, inheritedPal, bindings, groupCounter);
        children.push(node);
        nextItems.set(component.id, {
          schema: key,
          element: node,
          bindings: bindings.slice(firstBinding),
        });
      }

      for (const [id, item] of previous)
        if (!nextItems.has(id)) item.bindings.forEach((binding) => binding.destroy?.());
      for (const [group, children] of desired) place(group, children);
      place(responses, responseChildren);
      place(controls, controlChildren);
      for (const name of groupElements.keys()) if (!groups.has(name)) groupElements.delete(name);
      items = nextItems;
    }
    for (const binding of bindings) {
      binding.sync(state);
      binding.paint?.();
    }
  }

  const unsubscribe = gesture.subscribe(display);
  const stopTheme = onThemeChange(() => display(gesture.snapshot()));
  const stopResize = observeResize(element, () => {
    for (const binding of bindings) binding.paint?.();
  });
  display(gesture.snapshot());
  return {
    paint: () => display(gesture.snapshot()),
    destroy() {
      flushHostGestures();
      unsubscribe();
      stopTheme();
      if (ownedGesture) gesture.destroy();
      stopResize();
      for (const binding of bindings) binding.destroy?.();
      element.replaceChildren();
    },
  };
}

function annotateHeldNotes(list, heldNotes) {
  return list.map((component) => {
    if (component.type === 'keyboard') {
      return { ...component, activeNotes: [...heldNotes] };
    }
    if (Array.isArray(component.children)) {
      return { ...component, children: annotateHeldNotes(component.children, heldNotes) };
    }
    if (Array.isArray(component.tabs)) {
      return {
        ...component,
        tabs: component.tabs.map((tab) => ({
          ...tab,
          children: annotateHeldNotes(tab.children ?? [], heldNotes),
        })),
      };
    }
    return component;
  });
}

/**
 * A started Device's face, live: the device's present(ui, live) compositional
 * tree, or its declared controls by group, kept in step with player.values.
 */
export function mountDeviceView(
  element,
  device,
  player,
  { onError = (error) => console.error(error), theme: explicitTheme } = {},
) {
  if (
    !player ||
    typeof player.setControl !== 'function' ||
    typeof player.onControl !== 'function' ||
    !player.values
  )
    throw new TypeError('mountDeviceView expects a player from startInstrument or startEffect');
  const { project, view, paint, theme } = lowerDevice(device);
  const hasAncestorTheme =
    Boolean(element?.closest?.('[data-mf-theme]')) ||
    Boolean(globalThis.document?.documentElement?.hasAttribute?.('data-mf-theme'));
  if (explicitTheme) applyTheme(element, explicitTheme);
  else if (theme && !hasAncestorTheme) applyTheme(element, theme);
  const endpoints = project.endpoints ?? [];
  const held = new Set();

  const graph = () => {
    const values = player.values,
      current = new Map();
    for (const endpoint of endpoints) {
      const name = endpoint.path.slice(1);
      if (Object.hasOwn(values, name))
        current.set(`${endpoint.nodeId}:${endpoint.id}`, values[name]);
    }
    return {
      ...project,
      signal: {
        ...project.signal,
        initialParameters: project.signal.initialParameters.map((parameter) => {
          const key = `${parameter.nodeId}:${parameter.id}`;
          return current.has(key) ? { ...parameter, value: current.get(key) } : parameter;
        }),
      },
    };
  };

  const frame = (state) => {
    let components = view;
    if (paint) {
      components = [];
      paint(createViewCollector(components), state);
    }
    return annotateHeldNotes(components, held);
  };

  const runtime = {
    snapshot() {
      const state = { graph: graph() };
      return { ...state, view: frame(state) };
    },
    presentation(state) {
      const base = state ?? { graph: graph() };
      return { ...base, components: frame(base) };
    },
    subscribe: (listener) => player.onControl(() => listener(runtime.snapshot())),
  };

  const play = (event) => {
    if (typeof player.noteOn !== 'function') throw new TypeError('This player has no MIDI input');
    if (event.type === 'note-on') {
      held.add(event.note);
      return player.noteOn(event.note, event.velocity);
    }
    if (event.type === 'note-off') {
      held.delete(event.note);
      return player.noteOff(event.note);
    }
    if (event.type === 'panic') {
      held.clear();
      return player.allNotesOff();
    }
    throw new TypeError(`Unsupported event ${event.type}`);
  };

  const request = async (command) => {
    if (command.operation === 'parameter.set')
      return player.setControl(command.path, command.value);
    if (command.operation === 'parameter.batch') {
      if (command.undoable === true) return;
      const edits = command.edits ?? [];
      if (edits.length === 1) return player.setControl(edits[0].path, edits[0].value);
      if (edits.length > 1)
        return player.setControls(Object.fromEntries(edits.map((e) => [e.path, e.value])));
      return;
    }
    if (command.operation === 'quality.setMode' && typeof player.setQualityMode === 'function') {
      const res = await player.setQualityMode(command.mode);
      mounted.paint();
      return res;
    }
    if (command.operation === 'event.send') {
      const sent = await play(command.event);
      mounted.paint();
      return sent;
    }
    throw new TypeError(`Unsupported device view operation ${command.operation}`);
  };

  const gesture = createParameterGesture(runtime, request, onError, { undo: false });
  const mounted = mountProjectView(element, gesture, {
    request,
    onError,
    undo: false,
    ...(typeof player.beginGesture === 'function'
      ? { beginGesture: (path) => player.beginGesture(path) }
      : {}),
    ...(typeof player.endGesture === 'function'
      ? { endGesture: (path) => player.endGesture(path) }
      : {}),
  });

  let presetBar = null;
  let stopPresetSync = null;
  if (
    Array.isArray(player.presets) &&
    player.presets.length &&
    typeof player.loadPreset === 'function'
  ) {
    const resolvePresetNum = (key, raw) => {
      if (typeof raw === 'number') return raw;
      if (typeof raw === 'boolean') return raw ? 1 : 0;
      const meta = player.controls?.[key];
      if (meta?.choices && typeof raw === 'string') {
        const idx = meta.choices.findIndex((c) => c.toLowerCase() === raw.toLowerCase());
        if (idx >= 0) return meta.choiceValues?.[idx] ?? idx;
      }
      return Number(raw);
    };
    const presetEntries = [];
    presetBar = document.createElement('div');
    presetBar.className = 'manifold-presets';
    for (const preset of player.presets) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'manifold-preset';
      btn.dataset.presetName = preset.name;
      btn.textContent = preset.name;
      btn.addEventListener('click', () => {
        Promise.resolve(player.loadPreset(preset.name)).catch(onError);
      });
      presetBar.append(btn);
      const targets = Object.entries(preset.values ?? {}).map(([k, v]) => {
        const name = k.startsWith('/') ? k.slice(1) : k;
        return [name, resolvePresetNum(name, v)];
      });
      presetEntries.push({ btn, targets });
    }
    const endpointByName = new Map(endpoints.map((ep) => [ep.path.slice(1), ep]));
    const syncPresets = (state) => {
      const params = state?.graph?.signal?.initialParameters;
      const byNodeParam = params
        ? new Map(params.map((p) => [`${p.nodeId}:${p.id}`, p.value]))
        : null;
      const fallbackVals = player.values ?? {};
      for (const { btn, targets } of presetEntries) {
        const matches =
          targets.length > 0 &&
          targets.every(([k, want]) => {
            const ep = endpointByName.get(k);
            const actual =
              byNodeParam && ep ? byNodeParam.get(`${ep.nodeId}:${ep.id}`) : fallbackVals[k];
            return (
              typeof actual === 'number' &&
              Math.abs(actual - want) <= 1e-3 * Math.max(1, Math.abs(want))
            );
          });
        btn.classList.toggle('active', matches);
      }
    };
    syncPresets(gesture.snapshot());
    stopPresetSync = gesture.subscribe(syncPresets);
    element.prepend(presetBar);
  }
  return {
    update: () => mounted.paint(),
    dispose: () => {
      stopPresetSync?.();
      presetBar?.remove();
      mounted.destroy();
      gesture.destroy();
    },
  };
}
