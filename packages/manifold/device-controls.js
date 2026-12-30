import { resolveParameterValue } from './graph-workspace.js';
import { fail, named, ownerOf, reference, references } from './device-ports.js';

// A named, ranged control on a Device that targets one processor parameter.
export function declareControl(device, state, key, parameter, options) {
  named(key);
  if (state.controls.has(key)) fail(`Duplicate control name: ${key}`);
  const target = ownerOf(parameter, device);
  if (!target.parameter) fail('Controls target processor parameters');
  if (
    [...state.controls.values()].some(
      (c) => c.target.node === target.node && c.target.parameter === target.parameter,
    )
  )
    fail('Reuse the existing control reference for this parameter');
  if (options !== undefined && (!options || typeof options !== 'object' || Array.isArray(options)))
    fail('Control options must be an object');
  const allowedKeys = [
    'label',
    'description',
    'valueFormatter',
    'min',
    'max',
    'default',
    'unit',
    'group',
    'style',
    'scale',
    'widget',
    'palette',
  ];
  if (options && Object.keys(options).some((k) => !allowedKeys.includes(k))) {
    const unknown = Object.keys(options).filter((k) => !allowedKeys.includes(k));
    fail(`Unknown control option: ${unknown.join(', ')}`, {
      control: key,
      unknown,
      validMembers: allowedKeys,
    });
  }
  const refData = references.get(parameter);
  const inherited = refData?.options;
  const polyMeta = refData?.polyMeta;
  const paramSpec = inherited ?? polyMeta ?? parameter;
  const baseOptions = inherited
    ? Object.fromEntries(
        Object.entries(inherited).filter(([k, v]) => allowedKeys.includes(k) && v !== undefined),
      )
    : polyMeta
      ? {
          label: polyMeta.label,
          min: polyMeta.min,
          max: polyMeta.max,
          default: Object.hasOwn(target.node.values, parameter.name)
            ? target.node.values[parameter.name]
            : polyMeta.default,
          ...(polyMeta.unit ? { unit: polyMeta.unit } : {}),
        }
      : {
          label: parameter.label ?? parameter.name,
          min: parameter.min,
          max: parameter.max,
          default: Object.hasOwn(target.node.values, parameter.name)
            ? target.node.values[parameter.name]
            : parameter.default,
          ...(parameter.unit ? { unit: parameter.unit } : {}),
        };
  const merged = { ...baseOptions, ...(options ?? {}) };
  const isDiscrete = Boolean(paramSpec.discrete ?? paramSpec.parameter?.discrete);
  const choices = paramSpec.choices ?? paramSpec.parameter?.choices;
  const choiceValues = choices
    ? choices.map(
        (_, index) =>
          (paramSpec.choiceValues ?? paramSpec.parameter?.choiceValues)?.[index] ?? index,
      )
    : null;
  const readable = {
    min: paramSpec.min,
    max: paramSpec.max,
    discrete: isDiscrete,
    choices,
    choiceValues,
  };
  if (merged.default !== undefined && typeof merged.default !== 'number')
    merged.default = resolveParameterValue(readable, merged.default, `Control "${key}" default`);
  if (typeof merged.label !== 'string' || !merged.label.trim()) fail('Give the control a label');
  if (
    merged.description !== undefined &&
    (typeof merged.description !== 'string' || !merged.description.trim())
  )
    fail('Control description must be non-empty text');
  if (merged.valueFormatter !== undefined && typeof merged.valueFormatter !== 'function')
    fail('Control valueFormatter must be a function');
  if (merged.unit !== undefined && typeof merged.unit !== 'string')
    fail('Control units must be text');
  if (merged.group !== undefined && (typeof merged.group !== 'string' || !merged.group.trim()))
    fail('Control groups must be non-empty text');
  if (merged.widget === 'donut')
    fail(
      'Control widget cannot be "donut" — donut is a circular looper playhead ring in @shamanicarts/manifold/ui/looper, not a parameter control. Use "knob" (or mode: "encoder" for 360° rotary encoders).',
    );
  const validWidgets = ['slider', 'knob', 'fader', 'toggle', 'segmented', 'numberbox', 'dropdown'];
  if (merged.widget !== undefined && !validWidgets.includes(merged.widget))
    fail(
      'Control widget must be "slider", "knob", "fader", "toggle", "segmented", "numberbox" or "dropdown"',
      { control: key, value: merged.widget, validMembers: validWidgets },
    );
  if (
    merged.palette !== undefined &&
    (typeof merged.palette !== 'string' || !merged.palette.trim())
  )
    fail('Control palette must be a non-empty palette name');
  if (
    merged.style !== undefined &&
    (!merged.style ||
      typeof merged.style !== 'object' ||
      Array.isArray(merged.style) ||
      Object.entries(merged.style).some(
        ([k, value]) =>
          !['accent', 'background', 'text'].includes(k) ||
          typeof value !== 'string' ||
          !/^#[0-9a-f]{6}$/i.test(value),
      ))
  )
    fail('Style accepts accent, background and text as six-digit hex colors');
  const min = merged.min;
  const max = merged.max;
  const def = merged.default;
  const targetName = target.node.definition
    ? `${target.node.definition.type}.${target.parameter}`
    : `${target.node.key}.${target.parameter}`;
  if (!Number.isFinite(min) || !Number.isFinite(max) || min > max)
    fail(`Control "${key}" requires finite min <= max (got [${min}, ${max}])`, {
      control: key,
      target: targetName,
      bounds: { min, max },
    });
  if (Number.isFinite(paramSpec.min) && Number.isFinite(paramSpec.max)) {
    if (min < paramSpec.min || max > paramSpec.max)
      fail(
        `Control "${key}" range [${min}, ${max}] must stay within ${targetName} allowed range [${paramSpec.min}, ${paramSpec.max}]`,
        {
          control: key,
          target: targetName,
          value: { min, max },
          bounds: { min: paramSpec.min, max: paramSpec.max },
        },
      );
  }
  if (!Number.isFinite(def) || def < min || def > max)
    fail(`Control "${key}" default ${def} must be within [${min}, ${max}]`, {
      control: key,
      target: targetName,
      value: def,
      bounds: { min, max },
    });
  if (isDiscrete && [min, max, def].some((value) => !Number.isInteger(value)))
    fail(
      `Control "${key}" targets discrete parameter ${targetName}; min, max, and default must be integers`,
      { control: key, target: targetName, discrete: true, value: def, bounds: { min, max } },
    );
  if (choiceValues && !choiceValues.includes(def))
    fail(
      `Control "${key}" default ${def} must be one of [${choiceValues.join(', ')}] (${choices.map((c) => JSON.stringify(c)).join(', ')})`,
      {
        control: key,
        target: targetName,
        value: def,
        choices: [...choices],
        choiceValues: [...choiceValues],
      },
    );
  const defaultScale =
    !isDiscrete && min > 0 && max / min >= 10 && ['Hz', 's', 'ms'].includes(merged.unit)
      ? 'log'
      : 'linear';
  const scale = merged.scale ?? defaultScale;
  if (!['linear', 'log', 'exp'].includes(scale))
    fail(`Control "${key}" scale must be "linear", "log" or "exp"`);
  if (scale === 'log' && min <= 0)
    fail(`Control "${key}" logarithmic scale requires min > 0 (got ${min})`);
  const normalized = {
    ...merged,
    scale,
    ...(merged.style ? { style: Object.freeze({ ...merged.style }) } : {}),
  };
  const control = reference(
    { owner: device, target },
    {
      id: key,
      path: `/${key}`,
      parameter,
      ...normalized,
      discrete: isDiscrete,
      ...(choices
        ? { choices: Object.freeze([...choices]), choiceValues: Object.freeze(choiceValues) }
        : {}),
    },
  );
  state.controls.set(key, { target, control });
  state.face.push({ control: key });
  return control;
}
