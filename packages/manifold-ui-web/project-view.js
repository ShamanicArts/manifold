import { mountKeyboard } from './keyboard.js';
import { mountCompactSlider } from './compact-slider.js';
import { mountFilterResponse } from './filter.js';
import { mountAdsr } from './dsp-widgets.js';
import { mountSpectrum } from './analysis-widgets.js';
import { mountOscilloscope, mountLoudnessMeter } from './scope-widgets.js';
import { mountChordPads } from './chord-pads.js';
import { applyTheme, onThemeChange, resolvePalettePair, resolveTheme } from './theme.js';
import {
  formatControlValue,
  mountButton,
  mountDropdown,
  mountKnob,
  mountMeter,
  mountNumberBox,
  mountSegmented,
  mountToggle,
  mountXYPad,
} from './widgets.js';
import { createParameterGesture, PARAMETER_GESTURE } from './parameter-gesture.js';
import { lowerDevice } from '@shamanicarts/manifold/graph';

const GROUP_PALETTES = ['cyan', 'amber', 'violet', 'green', 'pink', 'blue', 'red'];

/** Retained kit projection of the same component/endpoint model used by egui. */
export function mountProjectView(
  element,
  runtime,
  {
    request = (command) => runtime.request(command),
    onError = (error) => console.error(error),
    undo = true,
  } = {},
) {
  const ownedGesture = !runtime?.[PARAMETER_GESTURE];
  const gesture = ownedGesture
    ? createParameterGesture(runtime, request, onError, { undo })
    : runtime;
  let signature = '',
    bindings = [],
    items = new Map(),
    groupElements = new Map();
  element.classList.add('manifold-project-view');
  const responses = document.createElement('div'),
    controls = document.createElement('div');
  responses.className = 'manifold-responses';
  controls.className = 'manifold-controls';
  element.replaceChildren(responses, controls);
  // Keep unchanged controls mounted, including pointer capture and keyboard focus.
  const place = (parent, children) => {
    children.forEach((child, index) => {
      if (parent.children[index] !== child)
        parent.insertBefore(child, parent.children[index] ?? null);
    });
    while (parent.children.length > children.length) parent.lastElementChild.remove();
  };
  const schema = ({ activeNotes, points, color, style, label, ...component }) =>
    JSON.stringify(component);
  const send = (path, value, operation = 'parameter.set') =>
    gesture.set(path, value, 'retained', operation).catch(() => {});
  const sendBatch = (edits, operation = 'parameter.set') =>
    gesture.setBatch(edits, 'retained', operation).catch(() => {});
  const value = (state, path) => {
    const control = state.graph.controls?.find((e) => e.path === path);
    if (control) return control.value;
    const endpoint = (state.graph.endpoints ?? []).find((e) => e.path === path);
    return state.graph.signal.initialParameters.find(
      (p) => p.nodeId === endpoint?.nodeId && p.id === endpoint?.id,
    )?.value;
  };
  function display(state) {
    const presented = gesture.presentation?.(state) ?? state;
    const components = presented.components ?? presented.view ?? state.view;
    state = { ...presented, view: components };
    const next = JSON.stringify([
      state.view.map(schema),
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
      element.classList.toggle(
        'has-response',
        state.view.some((c) => c.type === 'filter-response'),
      );
      const groups = new Map();
      const groupPalettes = new Map();
      const resolveCompPalette = (comp) => {
        if (comp.palette) return comp.palette;
        if (comp.group && groupPalettes.has(comp.group)) return groupPalettes.get(comp.group);
        return 'blue';
      };
      const resolveColors = (comp) => {
        const theme = resolveTheme(element);
        const pair = resolvePalettePair(theme, resolveCompPalette(comp));
        return {
          accent: comp.style?.accent ?? pair.colour,
          bg: comp.style?.background ?? pair.bg,
          text: comp.style?.text,
        };
      };
      controls.classList.toggle(
        'has-groups',
        state.view.some((c) => c.group),
      );
      for (const component of state.view) {
        let container = controls;
        if (component.group) {
          if (!groups.has(component.group)) {
            const gIdx = groups.size;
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
              groupMembers.every((c) => ['curve', 'keyboard', 'chord-pads'].includes(c.type)),
            );
            group.classList.toggle(
              'knobs-only',
              groupMembers.length > 0 &&
                groupMembers.every(
                  (c) => ['parameter', 'control'].includes(c.type) && c.widget === 'knob',
                ),
            );
            groups.set(component.group, group);
            controlChildren.push(group);
            desired.set(group, [heading]);
            bindings.push({
              sync: (state) => {
                const first = state.view.find((c) => c.group === component.group);
                const theme = resolveTheme(element);
                heading.style.color =
                  first?.style?.accent ?? resolvePalettePair(theme, gPal).colour;
              },
            });
          }
          container = groups.get(component.group);
        }
        const prior = previous.get(component.id),
          key = schema(component);
        const children =
          component.type === 'filter-response'
            ? responseChildren
            : component.group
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
        let node;
        if (component.type === 'filter-response') {
          const canvas = document.createElement('canvas');
          canvas.className = 'manifold-filter-response';
          node = canvas;
          const base = component.base ?? '/plugin/params';
          const response = mountFilterResponse(canvas, (values) => {
            sendBatch([
              { path: `${base}/cutoff`, value: values.cutoff },
              { path: `${base}/resonance`, value: values.resonance },
            ]);
          });
          bindings.push({
            paint: response.paint,
            destroy: response.destroy,
            sync: (state) =>
              response.sync({
                mode: value(state, `${base}/type`),
                cutoff: value(state, `${base}/cutoff`),
                resonance: value(state, `${base}/resonance`),
              }),
          });
        } else if (['parameter', 'control'].includes(component.type)) {
          const endpoint = (
            component.type === 'control' ? state.graph.controls : state.graph.endpoints
          ).find((e) => e.path === component.path);
          const operation = component.type === 'control' ? 'control.set' : 'parameter.set';
          if (
            component.widget === 'toggle' ||
            (!component.widget &&
              !component.choices?.length &&
              endpoint.discrete &&
              endpoint.min === 0 &&
              endpoint.max === 1)
          ) {
            const row = document.createElement('div');
            row.className = 'manifold-toggle';
            row.dataset.parameterPath = component.path;
            node = row;
            const toggle = mountToggle(row, {
              label: component.label ?? component.path.slice(1),
              value: Number(endpoint.default) >= 0.5,
              palette: component.style?.accent ? undefined : resolveCompPalette(component),
              ...(component.style?.accent
                ? {
                    onColour: component.style.accent,
                    offColour: component.style.background ?? '#334155',
                    textColour: component.style.text,
                  }
                : {}),
              onChange: (next) => send(component.path, next ? 1 : 0, operation),
            });
            bindings.push({
              paint: toggle.paint,
              destroy: toggle.destroy,
              sync: (state) => {
                const current = state.view.find((c) => c.id === component.id);
                toggle.setLabel(current.label ?? current.path.slice(1));
                if (current.style?.accent) {
                  toggle.setStyle({
                    onColour: current.style.accent,
                    offColour: current.style.background ?? '#334155',
                    textColour: current.style.text,
                  });
                }
                toggle.setValue(Number(value(state, component.path)) >= 0.5, false);
              },
            });
          } else if (
            component.choices?.length &&
            (component.widget === 'segmented' || component.inlineChoices)
          ) {
            const row = document.createElement('div');
            row.className = 'manifold-segmented';
            row.dataset.parameterPath = component.path;
            node = row;
            const seg = mountSegmented(row, {
              label: component.label ?? component.path.slice(1),
              options: component.choices.map((choice, index) => ({
                label: choice,
                value: index,
                disabled: component.disabledChoices?.includes(index) ?? false,
              })),
              value: endpoint.default,
              selectedBg: component.style?.accent,
              bg: component.style?.background,
              onChange: (next) => send(component.path, Number(next), operation),
            });
            bindings.push({
              paint: seg.paint,
              destroy: seg.destroy,
              sync: (state) => {
                const current = state.view.find((c) => c.id === component.id);
                seg.setLabel(current.label ?? current.path.slice(1));
                seg.setStyle({
                  selectedBg: current.style?.accent,
                  bg: current.style?.background,
                });
                seg.setValue(Number(value(state, component.path)), false);
              },
            });
          } else if (component.choices?.length && component.widget === 'dropdown') {
            const row = document.createElement('div');
            row.className = 'manifold-dropdown';
            row.dataset.parameterPath = component.path;
            node = row;
            const drop = mountDropdown(row, {
              id: component.id,
              label: component.label ?? component.path.slice(1),
              options: component.choices.map((choice, index) => ({
                label: choice,
                value: index,
                disabled: component.disabledChoices?.includes(index) ?? false,
              })),
              value: endpoint.default,
              colour: component.style?.accent,
              bg: component.style?.background,
              onChange: (next) => send(component.path, Number(next), operation),
            });
            bindings.push({
              paint: drop.paint,
              destroy: drop.destroy,
              sync: (state) => {
                const current = state.view.find((c) => c.id === component.id);
                drop.setLabel(current.label ?? current.path.slice(1));
                drop.setStyle({
                  colour: current.style?.accent,
                  bg: current.style?.background,
                });
                drop.setValue(Number(value(state, component.path)), false);
              },
            });
          } else if (component.choices?.length) {
            const row = document.createElement('label');
            row.className = 'manifold-choice';
            const caption = document.createElement('span');
            caption.className = 'manifold-choice-label';
            caption.textContent = component.label ?? component.path.slice(1);
            const select = document.createElement('select');
            select.dataset.parameterPath = component.path;
            select.setAttribute('aria-label', component.label ?? component.path);
            component.choices.forEach((choice, index) => {
              const option = document.createElement('option');
              option.value = String(index);
              option.textContent = choice;
              option.disabled = component.disabledChoices?.includes(index) ?? false;
              select.append(option);
            });
            select.onchange = () => send(component.path, Number(select.value), operation);
            row.append(caption, select);
            node = row;
            bindings.push({
              sync: (state) => {
                const current = state.view.find((c) => c.id === component.id);
                caption.textContent = current.label ?? current.path.slice(1);
                select.value = String(value(state, component.path));
                [...select.options].forEach((option, index) => {
                  option.disabled = current.disabledChoices?.includes(index) ?? false;
                });
                select.setAttribute('aria-label', current.label ?? current.path);
                select.style.color = current.style?.text ?? '';
                select.style.backgroundColor = current.style?.background ?? '';
                select.style.borderColor = current.style?.accent ?? '';
              },
            });
          } else if (component.widget === 'numberbox') {
            const row = document.createElement('div');
            row.className = 'manifold-numberbox';
            row.dataset.parameterPath = component.path;
            node = row;
            const num = mountNumberBox(row, {
              label: component.label ?? component.path.slice(1),
              min: endpoint.min,
              max: endpoint.max,
              value: endpoint.default,
              step: endpoint.discrete ? 1 : 0.1,
              unit: component.unit ?? '',
              format: (v) =>
                formatControlValue(v, {
                  min: endpoint.min,
                  max: endpoint.max,
                  discrete: endpoint.discrete,
                  unit: component.unit ?? '',
                }),
              palette: component.style?.accent ? undefined : resolveCompPalette(component),
              ...(component.style?.accent
                ? { colour: component.style.accent, bg: component.style.background ?? '#1e293b' }
                : {}),
              onChange: (next) => send(component.path, next, operation),
            });
            bindings.push({
              paint: num.paint,
              destroy: num.destroy,
              sync: (state) => {
                const current = state.view.find((c) => c.id === component.id);
                num.setLabel(current.label ?? current.path.slice(1));
                num.setValue(Number(value(state, component.path)), false);
              },
            });
          } else if (component.widget === 'knob') {
            const row = document.createElement('div');
            row.className = 'manifold-knob';
            row.dataset.parameterPath = component.path;
            node = row;
            const knob = mountKnob(row, {
              label: component.label ?? component.path.slice(1),
              min: endpoint.min,
              max: endpoint.max,
              value: endpoint.default,
              step: endpoint.discrete ? 1 : 0,
              scale: component.scale ?? 'linear',
              unit: component.unit ?? '',
              format: (v) =>
                formatControlValue(v, {
                  min: endpoint.min,
                  max: endpoint.max,
                  discrete: endpoint.discrete,
                  unit: component.unit ?? '',
                }),
              palette: component.style?.accent ? undefined : resolveCompPalette(component),
              ...(component.style?.accent
                ? { colour: component.style.accent, bg: component.style.background ?? '#1e293b' }
                : {}),
              onChange: (next) => send(component.path, next, operation),
            });
            bindings.push({
              paint: knob.paint,
              destroy: knob.destroy,
              sync: (state) => {
                const current = state.view.find((c) => c.id === component.id);
                knob.setLabel(current.label ?? current.path.slice(1));
                knob.setValue(Number(value(state, component.path)), false);
              },
            });
          } else {
            const row = document.createElement('div');
            row.className = 'manifold-slider';
            row.dataset.parameterPath = component.path;
            node = row;
            const palKey = resolveCompPalette(component);
            const slider = mountCompactSlider(row, {
              label: component.label ?? component.path,
              min: endpoint.min,
              max: endpoint.max,
              value: endpoint.default,
              step: endpoint.discrete ? 1 : 0,
              scale: component.scale ?? 'linear',
              format: (v) =>
                formatControlValue(v, {
                  min: endpoint.min,
                  max: endpoint.max,
                  discrete: endpoint.discrete,
                  unit: component.unit ?? '',
                }),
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
            slider.onChange((next) => send(component.path, next, operation));
            bindings.push({
              paint: slider.paint,
              sync: (state) => {
                const current = state.view.find((c) => c.id === component.id);
                slider.setLabel(current.label ?? current.path);
                if (current.style?.accent) {
                  slider.setStyle({
                    colour: current.style.accent,
                    bg: current.style.background ?? '#1e1b33',
                    text: current.style.text,
                  });
                }
                slider.setValue(value(state, component.path));
              },
            });
          }
        } else if (component.type === 'xypad') {
          const padEl = document.createElement('div');
          padEl.dataset.componentId = component.id;
          node = padEl;
          const xEp = state.graph.endpoints.find((e) => e.path === component.xPath);
          const yEp = state.graph.endpoints.find((e) => e.path === component.yPath);
          const norm = (v, ep) => (ep && ep.max > ep.min ? (v - ep.min) / (ep.max - ep.min) : v);
          const denorm = (t, ep) => (ep ? ep.min + t * (ep.max - ep.min) : t);
          const pad = mountXYPad(padEl, {
            title: component.label ?? '',
            xLabel: component.xLabel ?? 'X',
            yLabel: component.yLabel ?? 'Y',
            palette: component.style?.accent ? undefined : resolveCompPalette(component),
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
          bindings.push({
            paint: pad.paint,
            destroy: pad.destroy,
            sync: (state) => {
              const xv = component.xPath ? value(state, component.xPath) : 0.5;
              const yv = component.yPath ? value(state, component.yPath) : 0.5;
              pad.setValues(norm(xv, xEp), norm(yv, yEp), false);
            },
          });
        } else if (component.type === 'meter') {
          const meterEl = document.createElement('div');
          meterEl.dataset.componentId = component.id;
          node = meterEl;
          const meter = mountMeter(meterEl, {
            value: component.value ?? 0,
            orientation: component.orientation ?? 'horizontal',
            colour: component.style?.accent ?? '#22c55e',
            bg: component.style?.background ?? '#1e293b',
          });
          bindings.push({
            paint: meter.paint,
            destroy: meter.destroy,
            sync: (state) => {
              const current = state.view.find((c) => c.id === component.id);
              const val = component.path ? value(state, component.path) : (current?.value ?? 0);
              meter.setValue(Number(val) || 0);
            },
          });
        } else if (component.type === 'button') {
          const btnEl = document.createElement('div');
          btnEl.dataset.componentId = component.id;
          node = btnEl;
          const btn = mountButton(btnEl, {
            label: component.label ?? 'Action',
            bg: component.style?.background ?? '#334155',
            textColour: component.style?.text ?? '#f8fafc',
            onClick: () => {
              if (component.path) send(component.path, component.value ?? 1);
            },
          });
          bindings.push({
            paint: btn.paint,
            destroy: btn.destroy,
            sync: (state) => {
              const current = state.view.find((c) => c.id === component.id);
              btn.setLabel(current?.label ?? 'Action');
            },
          });
        } else if (component.type === 'curve') {
          const canvas = document.createElement('canvas');
          canvas.dataset.componentId = component.id;
          canvas.className = 'manifold-curve';
          canvas.setAttribute('role', 'img');
          node = canvas;
          let current = component;
          const paint = () => {
            const ratio = window.devicePixelRatio || 1,
              w = canvas.clientWidth,
              h = current.height ?? 132;
            canvas.style.height = h + 'px';
            canvas.width = Math.max(1, w * ratio);
            canvas.height = h * ratio;
            const pen = canvas.getContext('2d');
            pen.scale(ratio, ratio);
            pen.fillStyle = current.style?.background ?? '#0d1420';
            pen.fillRect(0, 0, w, h);
            pen.strokeStyle = '#1a1a3a';
            pen.lineWidth = 1;
            for (let i = 1; i <= 3; i++) {
              pen.beginPath();
              pen.moveTo(0, (h * i) / 4);
              pen.lineTo(w, (h * i) / 4);
              pen.stroke();
            }
            pen.strokeStyle = current.color ?? current.style?.accent ?? '#a78bfa';
            pen.beginPath();
            current.points.forEach(([x, y], i) => {
              i ? pen.lineTo(x * w, y * h) : pen.moveTo(x * w, y * h);
            });
            pen.stroke();
            pen.fillStyle = current.style?.text ?? pen.strokeStyle;
            pen.font = '11px system-ui';
            pen.fillText(current.label ?? '', 4, 14);
          };
          bindings.push({
            paint,
            sync: (state) => {
              current = state.view.find((c) => c.id === component.id);
              canvas.setAttribute('aria-label', current.label);
            },
          });
        } else if (component.type === 'adsr') {
          const adsrEl = document.createElement('div');
          adsrEl.dataset.componentId = component.id;
          adsrEl.style.height = `${component.height ?? 114}px`;
          node = adsrEl;
          const findEp = (p) => (p ? state.graph.endpoints.find((e) => e.path === p) : null);
          const aEp = findEp(component.attackPath);
          const dEp = findEp(component.decayPath);
          const sEp = findEp(component.sustainPath);
          const rEp = findEp(component.releasePath);
          const clampEp = (v, ep) => (ep ? Math.max(ep.min, Math.min(ep.max, v)) : v);
          const readVal = (st, path, fb) => {
            const v = path ? value(st, path) : undefined;
            return Number.isFinite(v) ? v : fb;
          };
          const adsrHandle = mountAdsr(adsrEl, {
            title: component.label ?? 'ENVELOPE',
            palette: resolveCompPalette(component),
            height: component.height ?? 114,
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
          bindings.push({
            destroy: adsrHandle.destroy,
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
        } else if (component.type === 'scope') {
          const scopeEl = document.createElement('div');
          scopeEl.dataset.componentId = component.id;
          scopeEl.style.height = `${component.height ?? 108}px`;
          node = scopeEl;
          const scope = mountOscilloscope(scopeEl, {
            title: component.label ?? 'OUTPUT SCOPE',
            palette: resolveCompPalette(component),
            height: component.height ?? 108,
            empty: true,
            compareSamples: null,
          });
          bindings.push({
            destroy: scope.destroy,
            pushSamples: (s) => scope.pushSamples(s, null),
            sync: (st) => {
              const wf = st.analysis?.waveform;
              if (wf && wf.length) scope.pushSamples(wf, null);
            },
          });
        } else if (component.type === 'spectrum') {
          const specEl = document.createElement('div');
          specEl.dataset.componentId = component.id;
          specEl.style.height = `${component.height ?? 108}px`;
          node = specEl;
          const spec = mountSpectrum(specEl, {
            title: component.label ?? 'FFT SPECTRUM',
            palette: resolveCompPalette(component),
            height: component.height ?? 108,
            empty: true,
          });
          bindings.push({
            destroy: spec.destroy,
            pushBins: (b) => spec.pushBins(b),
            sync: (st) => {
              const bins = st.analysis?.spectrum;
              if (bins && bins.length) spec.pushBins(bins);
            },
          });
        } else if (component.type === 'loudness') {
          const loudEl = document.createElement('div');
          loudEl.dataset.componentId = component.id;
          loudEl.style.height = `${component.height ?? 120}px`;
          node = loudEl;
          const loud = mountLoudnessMeter(loudEl, {
            targetLufs: component.targetLufs ?? -14,
          });
          bindings.push({
            destroy: loud.destroy,
            sync: (st) => {
              const m = st.analysis?.loudness;
              if (m) loud.pushMetrics(m);
            },
          });
        } else if (component.type === 'chord-pads') {
          const padsEl = document.createElement('div');
          padsEl.dataset.componentId = component.id;
          node = padsEl;
          const pads = mountChordPads(padsEl, {
            root: component.root ?? 0,
            scale: component.scale ?? 'minor',
            chordSet: component.chordSet ?? 'dub9',
            octave: component.octave ?? 3,
            showToolbar: component.showToolbar !== false,
            request,
          });
          bindings.push({
            destroy: pads.destroy,
            sync: () => {},
          });
        } else if (component.type === 'keyboard') {
          const keyboard = document.createElement('div');
          // The keyboard owns sibling panic/help controls. Give it a parent
          // before mounting, and keep that content inside this component.
          node = document.createElement('div');
          node.append(keyboard);
          const binding = mountKeyboard(keyboard, component, request, onError);
          bindings.push({
            destroy: binding.destroy,
            sync: (state) =>
              binding.sync(state.view.find((c) => c.id === component.id)?.activeNotes ?? []),
          });
        } else if (component.type === 'label') {
          const label = document.createElement('span');
          label.dataset.componentId = component.id;
          node = label;
          bindings.push({
            sync: (state) => {
              const current = state.view.find((c) => c.id === component.id);
              label.textContent = current.label ?? '';
              label.style.color = current.style?.text ?? current.style?.accent ?? '';
              label.style.backgroundColor = current.style?.background ?? '';
              label.style.fontSize = current.fontSize ? current.fontSize + 'px' : '';
            },
          });
        }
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
  const observer = new ResizeObserver(() => {
    for (const binding of bindings) binding.paint?.();
  });
  observer.observe(element);
  display(gesture.snapshot());
  return {
    paint: () => display(gesture.snapshot()),
    destroy() {
      unsubscribe();
      stopTheme();
      if (ownedGesture) gesture.destroy();
      observer.disconnect();
      for (const binding of bindings) binding.destroy?.();
      element.replaceChildren();
    },
  };
}

/**
 * A started Device's face, live: the device's present(ui, live) drawing, or its
 * declared controls by group, kept in step with player.values. Gestures go to
 * player.setControl and keyboard notes to player.noteOn/noteOff. The same
 * retained view as mountProjectView, without a LiveProjectRuntime.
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
  // The lowered project with the player's accepted values in place.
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
      const add = (component) => components.push(component);
      paint(
        Object.freeze({
          parameter: (path, options = {}) =>
            add({ ...options, id: options.id ?? path, type: 'parameter', path }),
          label: (text, id = `label-${components.length}`, options = {}) =>
            add({ ...options, id, type: 'label', label: String(text) }),
          keyboard: (options = {}) =>
            add({ ...options, id: options.id ?? 'keyboard', type: 'keyboard' }),
          chordPads: (options = {}) =>
            add({
              ...options,
              id: options.id ?? `chord-pads-${components.length}`,
              type: 'chord-pads',
            }),
          xypad: (options = {}) =>
            add({ ...options, id: options.id ?? `xypad-${components.length}`, type: 'xypad' }),
          adsr: (options = {}) =>
            add({ ...options, id: options.id ?? `adsr-${components.length}`, type: 'adsr' }),
          scope: (options = {}) =>
            add({ ...options, id: options.id ?? `scope-${components.length}`, type: 'scope' }),
          spectrum: (options = {}) =>
            add({
              ...options,
              id: options.id ?? `spectrum-${components.length}`,
              type: 'spectrum',
            }),
          loudness: (options = {}) =>
            add({
              ...options,
              id: options.id ?? `loudness-${components.length}`,
              type: 'loudness',
            }),
          meter: (options = {}) =>
            add({ ...options, id: options.id ?? `meter-${components.length}`, type: 'meter' }),
          button: (options = {}) =>
            add({ ...options, id: options.id ?? `button-${components.length}`, type: 'button' }),
          curve: (options) => add({ ...options, type: 'curve' }),
          filterResponse: (base = '', id = 'response') =>
            add({ id, type: 'filter-response', base }),
        }),
        state,
      );
    }
    return components.map((component) =>
      component.type === 'keyboard' ? { ...component, activeNotes: [...held] } : component,
    );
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
    if (command.operation === 'event.send') {
      const sent = await play(command.event);
      mounted.paint();
      return sent;
    }
    throw new TypeError(`Unsupported device view operation ${command.operation}`);
  };
  const gesture = createParameterGesture(runtime, request, onError, { undo: false });
  const mounted = mountProjectView(element, gesture, { request, onError, undo: false });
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
