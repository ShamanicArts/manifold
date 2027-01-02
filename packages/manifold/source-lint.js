// @ts-self-types="./source-lint.d.ts"
// Static + graph-aware source validator for Manifold Device scripts.
// Catches magic enum numbers, loop-declared/sliced controls, repeated group
// titles, crowded rows, narrow control caps, dead RegionSelector configs,
// orphaned controls, and oversized live graphs.
import { parse } from 'acorn';
import * as primitives from './device-primitives.js';

const PRIMITIVE_BY_EXPORT = new Map();
for (const [exportName, spec] of Object.entries(primitives)) {
  if (spec && typeof spec === 'object' && typeof spec.type === 'string' && spec.parameters) {
    const paramList = Array.isArray(spec.parameters)
      ? spec.parameters
      : Object.values(spec.parameters);
    const paramMap = Object.create(null);
    for (const p of paramList) {
      if (p && typeof p.name === 'string') paramMap[p.name] = p;
    }
    PRIMITIVE_BY_EXPORT.set(exportName, { exportName, spec, params: paramMap });
  }
}

const LEAF_WIDGETS = new Set([
  'control',
  'slider',
  'knob',
  'encoder',
  'fader',
  'toggle',
  'segmented',
  'numberbox',
  'dropdown',
]);

function walkAst(node, visitor, ancestors = []) {
  if (!node || typeof node !== 'object') return;
  visitor(node, ancestors);
  ancestors.push(node);
  for (const key of Object.keys(node)) {
    if (key === 'loc' || key === 'start' || key === 'end') continue;
    const val = node[key];
    if (Array.isArray(val)) {
      for (const item of val) {
        if (item && typeof item.type === 'string') walkAst(item, visitor, ancestors);
      }
    } else if (val && typeof val.type === 'string') {
      walkAst(val, visitor, ancestors);
    }
  }
  ancestors.pop();
}

function readPropKey(prop) {
  if (!prop || prop.type !== 'Property' || prop.computed) return null;
  if (prop.key.type === 'Identifier') return prop.key.name;
  if (prop.key.type === 'Literal' && typeof prop.key.value === 'string') return prop.key.value;
  return null;
}

function readNumericLiteral(node) {
  if (!node) return null;
  if (node.type === 'Literal' && typeof node.value === 'number' && Number.isFinite(node.value)) {
    return node.value;
  }
  if (
    node.type === 'UnaryExpression' &&
    (node.operator === '-' || node.operator === '+') &&
    node.argument?.type === 'Literal' &&
    typeof node.argument.value === 'number'
  ) {
    return node.operator === '-' ? -node.argument.value : node.argument.value;
  }
  return null;
}

function readStringLiteral(node) {
  if (!node) return null;
  if (node.type === 'Literal' && typeof node.value === 'string') return node.value;
  return null;
}

function locOf(node) {
  return {
    line: node?.loc?.start?.line ?? 1,
    column: (node?.loc?.start?.column ?? 0) + 1,
  };
}

function resolveChoiceLabel(paramSpec, num) {
  const choices = paramSpec?.choices;
  if (!Array.isArray(choices) || !choices.length) return null;
  const vals = Array.isArray(paramSpec.choiceValues) ? paramSpec.choiceValues : null;
  const idx = vals ? vals.indexOf(num) : Number.isInteger(num) ? num : -1;
  if (idx >= 0 && idx < choices.length) return choices[idx];
  return null;
}

function formatChoicesPreview(choices) {
  const shown = choices.slice(0, 6).map((c) => `'${c}'`);
  return choices.length > 6 ? `${shown.join(', ')}, ...` : shown.join(', ');
}

function isMemberNamed(node, propName) {
  return (
    node?.type === 'MemberExpression' &&
    !node.computed &&
    node.property?.type === 'Identifier' &&
    node.property.name === propName
  );
}

function referencesControlsObject(node, controlArrayVars) {
  if (!node) return false;
  if (node.type === 'Identifier' && controlArrayVars.has(node.name)) return true;
  if (isMemberNamed(node, 'controls')) return true;
  if (node.type === 'CallExpression') {
    const callee = node.callee;
    if (
      callee?.type === 'MemberExpression' &&
      callee.object?.type === 'Identifier' &&
      callee.object.name === 'Object' &&
      callee.property?.type === 'Identifier' &&
      (callee.property.name === 'entries' ||
        callee.property.name === 'values' ||
        callee.property.name === 'keys') &&
      node.arguments.some((a) => referencesControlsObject(a, controlArrayVars))
    ) {
      return true;
    }
    if (
      callee?.type === 'MemberExpression' &&
      referencesControlsObject(callee.object, controlArrayVars)
    ) {
      return true;
    }
  }
  return false;
}

function checkParamObject(objExpr, primInfo, issues, contextLabel) {
  if (!objExpr || objExpr.type !== 'ObjectExpression' || !primInfo?.params) return;
  const params = primInfo.params;
  let regionHasExplicitTrigger = false;
  let regionHasAttackTrigger = false;
  let regionTrigger1Node = null;

  for (const prop of objExpr.properties) {
    const key = readPropKey(prop);
    if (!key || key === 'config') continue;
    const pSpec = params[key];
    if (!pSpec) continue;

    if (primInfo.spec.type === 'region-selector' && /^trigger[1-8]$/.test(key)) {
      regionHasExplicitTrigger = true;
      if (key === 'trigger1') regionTrigger1Node = prop;
      const numVal = readNumericLiteral(prop.value);
      const strVal = readStringLiteral(prop.value);
      if (numVal === 1 || (typeof strVal === 'string' && strVal.toLowerCase() === 'attack')) {
        regionHasAttackTrigger = true;
      }
    }

    const numVal = readNumericLiteral(prop.value);
    const strVal = readStringLiteral(prop.value);
    if (primInfo.spec.type === 'ring-modulator') {
      if (
        key === 'enabled' &&
        (numVal === 0 || (typeof strVal === 'string' && strVal.toLowerCase() === 'off'))
      ) {
        const { line, column } = locOf(prop);
        issues.push({
          code: 'ring-modulator-enabled-mutes',
          severity: 'warn',
          line,
          column,
          message: `${contextLabel}: ringModulator "enabled: 'Off'" hard-mutes output to 0.0 (acts as a gate, not dry bypass)`,
          suggestion: `Automate "wetMix: 0" instead if you want dry bypass; keep "enabled: 'On'" unless intentionally muting output.`,
        });
      } else if (key === 'spread' && numVal !== null && numVal > 0 && numVal <= 1.0) {
        const { line, column } = locOf(prop);
        issues.push({
          code: 'ring-modulator-spread-degrees',
          severity: 'warn',
          line,
          column,
          message: `${contextLabel}: ringModulator "spread: ${numVal}" is in degrees (0..180 deg), not normalized 0..1`,
          suggestion: `Pass carrier phase offset in degrees (e.g. spread: ${Math.round(numVal * 180)} for ${Math.round(numVal * 100)}% of 180 deg).`,
        });
      }
    }
    if (numVal !== null && Array.isArray(pSpec.choices) && pSpec.choices.length > 0) {
      // Pure numeric choices like octaves ['1', '2', '3', '4'] or explicit choiceValues (e.g. phaser stages [6, 12]) are canonical numeric values — skip.
      const allNumericLabels = pSpec.choices.every((c) => /^-?\d+(\.\d+)?$/.test(String(c)));
      const matchesChoiceValue =
        Array.isArray(pSpec.choiceValues) && pSpec.choiceValues.includes(numVal);
      if (allNumericLabels || matchesChoiceValue) continue;
      const label = resolveChoiceLabel(pSpec, numVal);
      const { line, column } = locOf(prop);
      const preview = formatChoicesPreview(pSpec.choices);
      issues.push({
        code: 'magic-choice-number',
        severity: 'warn',
        line,
        column,
        message: `${contextLabel}: "${key}: ${numVal}" uses a magic number on enum parameter (${primInfo.exportName})`,
        suggestion: label
          ? `Use "${key}: '${label}'" instead of ${numVal} (choices: ${preview}).`
          : `Use a named choice string instead of ${numVal} (choices: ${preview}).`,
      });
    }
  }

  if (
    primInfo.spec.type === 'region-selector' &&
    regionHasExplicitTrigger &&
    regionTrigger1Node &&
    !regionHasAttackTrigger
  ) {
    const { line, column } = locOf(regionTrigger1Node);
    issues.push({
      code: 'region-selector-all-off',
      severity: 'error',
      line,
      column,
      message: `${contextLabel}: regionSelector has no active 'Attack' lane (note-ons will be silent)`,
      suggestion: `Set at least one lane to triggerN: 'Attack' (e.g. trigger1: 'Attack').`,
    });
  }
}

/**
 * Inspect Manifold Device ES module source (and optional compiled project/view)
 * for common authoring smells: magic enum integers, repeated group titles,
 * dynamic/sliced control loops, narrow control caps, crowded rows, orphaned
 * controls, and oversized live graphs.
 */
export function inspectDeviceSource(source, options = {}) {
  const issues = [];
  const maxNodes = Number.isFinite(options.maxNodes) ? options.maxNodes : 180;
  if (typeof source !== 'string' || !source.trim()) {
    return {
      source: 'device-source',
      score: 100,
      ok: true,
      errorCount: 0,
      warningCount: 0,
      issues,
    };
  }

  let ast;
  try {
    ast = parse(source, {
      ecmaVersion: 2022,
      sourceType: 'module',
      locations: true,
      allowHashBang: true,
    });
  } catch (err) {
    issues.push({
      code: 'syntax-error',
      severity: 'error',
      line: err?.loc?.line ?? 1,
      column: (err?.loc?.column ?? 0) + 1,
      message: err?.message ?? String(err),
      suggestion: 'Fix the JavaScript syntax error before compiling.',
    });
    return {
      source: 'device-source',
      score: 0,
      ok: false,
      errorCount: 1,
      warningCount: 0,
      issues,
    };
  }

  // 1. Collect imported Manifold primitive aliases (e.g. `import { wavetableOsc as wt } ...`).
  const localPrimitives = new Map();
  for (const stmt of ast.body) {
    if (stmt.type !== 'ImportDeclaration') continue;
    for (const spec of stmt.specifiers ?? []) {
      if (spec.type !== 'ImportSpecifier') continue;
      const imported = spec.imported?.name;
      const local = spec.local?.name;
      if (imported && local && PRIMITIVE_BY_EXPORT.has(imported)) {
        localPrimitives.set(local, PRIMITIVE_BY_EXPORT.get(imported));
      }
    }
  }

  // 2. Track local variable -> primitive spec & initial numeric parameters from `const x = dev.add('x', prim, opts)`.
  const nodeBindings = new Map();
  const nodeInitParams = new Map();
  const nodeInitStrings = new Map();
  const controlArrayVars = new Set();
  const declaredGroupTitles = new Set();

  // First pass: gather bindings & ui.group titles.
  walkAst(ast, (node) => {
    if (node.type === 'VariableDeclarator' && node.id?.type === 'Identifier' && node.init) {
      if (referencesControlsObject(node.init, controlArrayVars)) {
        controlArrayVars.add(node.id.name);
      }
      if (
        node.init.type === 'CallExpression' &&
        isMemberNamed(node.init.callee, 'add') &&
        node.init.arguments.length >= 2
      ) {
        const defArg = node.init.arguments[1];
        if (defArg?.type === 'Identifier' && localPrimitives.has(defArg.name)) {
          nodeBindings.set(node.id.name, localPrimitives.get(defArg.name));
          const optArg = node.init.arguments[2];
          if (optArg?.type === 'ObjectExpression') {
            const numMap = new Map();
            const strMap = new Map();
            for (const prop of optArg.properties) {
              const pk = readPropKey(prop);
              if (!pk) continue;
              const nv = readNumericLiteral(prop.value);
              if (nv !== null) numMap.set(pk, nv);
              const sv = readStringLiteral(prop.value);
              if (sv !== null) strMap.set(pk, sv);
            }
            nodeInitParams.set(node.id.name, numMap);
            nodeInitStrings.set(node.id.name, strMap);
          }
        }
      }
    }
    if (
      node.type === 'CallExpression' &&
      isMemberNamed(node.callee, 'group') &&
      node.arguments.length >= 2 &&
      (node.arguments[1]?.type === 'ArrowFunctionExpression' ||
        node.arguments[1]?.type === 'FunctionExpression')
    ) {
      const title = readStringLiteral(node.arguments[0]);
      if (title) declaredGroupTitles.add(title);
    }
  });

  // Second pass: run AST lint rules.
  walkAst(ast, (node, ancestors) => {
    if (node.type !== 'CallExpression') return;
    const callee = node.callee;

    // Rule A: dev.add('name', prim, { ... })
    if (isMemberNamed(callee, 'add') && node.arguments.length >= 3) {
      const defArg = node.arguments[1];
      const optArg = node.arguments[2];
      const primInfo = defArg?.type === 'Identifier' ? localPrimitives.get(defArg.name) : null;
      if (primInfo && optArg?.type === 'ObjectExpression') {
        const keyName = readStringLiteral(node.arguments[0]) ?? primInfo.exportName;
        checkParamObject(optArg, primInfo, issues, `add('${keyName}', ${primInfo.exportName})`);
      }
    }

    // Rule B: node.configure({ ... })
    if (
      isMemberNamed(callee, 'configure') &&
      callee.object?.type === 'Identifier' &&
      node.arguments.length >= 1
    ) {
      const primInfo = nodeBindings.get(callee.object.name);
      if (primInfo && node.arguments[0]?.type === 'ObjectExpression') {
        checkParamObject(
          node.arguments[0],
          primInfo,
          issues,
          `${callee.object.name}.configure(...)`,
        );
      }
    }

    // Rule C: dev.control('key', node.parameters.param, { ... }) / dev.expose('key', node.parameters.param, { ... })
    if (
      (isMemberNamed(callee, 'control') || isMemberNamed(callee, 'expose')) &&
      node.arguments.length >= 2
    ) {
      const isExpose = isMemberNamed(callee, 'expose');
      // Check if inside a loop or Object.entries(...).map/forEach
      const inLoop =
        !isExpose &&
        ancestors.some(
          (a) =>
            a.type === 'ForStatement' ||
            a.type === 'ForOfStatement' ||
            a.type === 'ForInStatement' ||
            (a.type === 'CallExpression' &&
              (isMemberNamed(a.callee, 'map') || isMemberNamed(a.callee, 'forEach')) &&
              referencesControlsObject(a.callee.object, controlArrayVars)),
        );
      if (inLoop) {
        const { line, column } = locOf(node);
        issues.push({
          code: 'loop-control-declaration',
          severity: 'warn',
          line,
          column,
          message:
            'Declaring device.control(...) dynamically inside a loop hides parameter names and order',
          suggestion:
            'Declare explicit named controls instead (e.g. const drive = dev.control("drive", fx.controls.drive)).',
        });
      }

      const targetArg = node.arguments[1];
      const optArg = node.arguments[2];
      if (
        targetArg?.type === 'MemberExpression' &&
        !targetArg.computed &&
        targetArg.property?.type === 'Identifier' &&
        isMemberNamed(targetArg.object, 'parameters') &&
        targetArg.object.object?.type === 'Identifier' &&
        optArg?.type === 'ObjectExpression'
      ) {
        const nodeVar = targetArg.object.object.name;
        const paramName = targetArg.property.name;
        const primInfo = nodeBindings.get(nodeVar);
        const pSpec = primInfo?.params?.[paramName];
        if (pSpec) {
          const ctrlName = readStringLiteral(node.arguments[0]) ?? paramName;
          const initNum = nodeInitParams.get(nodeVar)?.get(paramName);
          for (const prop of optArg.properties) {
            const pk = readPropKey(prop);
            if (pk === 'default') {
              const numVal = readNumericLiteral(prop.value);
              if (numVal !== null && initNum !== undefined && Math.abs(numVal - initNum) > 1e-6) {
                const { line, column } = locOf(prop);
                issues.push({
                  code: 'exposed-default-overrides-node',
                  severity: 'warn',
                  line,
                  column,
                  message: `${isExpose ? 'expose' : 'control'}('${ctrlName}') default ${numVal} differs from ${nodeVar}.${paramName} initial value ${initNum} and will overwrite it at t=0`,
                  suggestion: `Align the ${isExpose ? 'expose' : 'control'} default with ${initNum} (or omit default to inherit the node's initial value).`,
                });
              }
              if (numVal !== null && Array.isArray(pSpec.choices) && pSpec.choices.length > 0) {
                const allNumeric = pSpec.choices.every((c) => /^-?\d+(\.\d+)?$/.test(String(c)));
                const matchesChoiceValue =
                  Array.isArray(pSpec.choiceValues) && pSpec.choiceValues.includes(numVal);
                if (!allNumeric && !matchesChoiceValue) {
                  const label = resolveChoiceLabel(pSpec, numVal);
                  const { line, column } = locOf(prop);
                  issues.push({
                    code: 'magic-choice-number',
                    severity: 'warn',
                    line,
                    column,
                    message: `control('${ctrlName}'): default ${numVal} uses a magic number on enum ${primInfo.exportName}.${paramName}`,
                    suggestion: label
                      ? `Use "default: '${label}'" (or omit min/max/default to inherit from the parameter).`
                      : `Use a named choice string (${formatChoicesPreview(pSpec.choices)}).`,
                  });
                }
              }
            }
            if (pk === 'max') {
              const maxVal = readNumericLiteral(prop.value);
              if (
                maxVal !== null &&
                Number.isFinite(pSpec.default) &&
                Number.isFinite(pSpec.max) &&
                pSpec.default > 1 &&
                pSpec.max >= pSpec.default * 2 &&
                maxVal < pSpec.default * 0.25
              ) {
                const { line, column } = locOf(prop);
                issues.push({
                  code: 'narrow-control-range',
                  severity: 'warn',
                  line,
                  column,
                  message: `control('${ctrlName}') caps max at ${maxVal}, far below ${primInfo.exportName}.${paramName} default ${pSpec.default} (range ${pSpec.min}..${pSpec.max})`,
                  suggestion: `Widen max toward ${pSpec.max} (or omit min/max to use the parameter's native range).`,
                });
              }
            }
          }
        }
      }
    }

    // Rule C2: dev.connect(src, dst) DX footgun checks
    if (isMemberNamed(callee, 'connect') && node.arguments.length >= 2) {
      const srcArg = node.arguments[0];
      const dstArg = node.arguments[1];
      const srcVar =
        srcArg?.type === 'MemberExpression' &&
        srcArg.object?.type === 'MemberExpression' &&
        srcArg.object.object?.type === 'Identifier'
          ? srcArg.object.object.name
          : null;
      const dstVar =
        dstArg?.type === 'MemberExpression' &&
        dstArg.object?.type === 'MemberExpression' &&
        dstArg.object.object?.type === 'Identifier'
          ? dstArg.object.object.name
          : null;
      const srcPrim = srcVar ? nodeBindings.get(srcVar) : null;
      const dstPrim = dstVar ? nodeBindings.get(dstVar) : null;

      // Warn when dcBlocker is placed directly after limiter (IIR phase rotation causes >+1 dB peak overshoot).
      if (srcPrim?.spec?.type === 'limiter' && dstPrim?.spec?.type === 'dc-blocker') {
        const { line, column } = locOf(node);
        issues.push({
          code: 'dc-blocker-after-limiter',
          severity: 'warn',
          line,
          column,
          message: `Connecting limiter (${srcVar}) -> dcBlocker (${dstVar}) can cause >+1 dB IIR phase-rotation peak overshoot past the brickwall ceiling`,
          suggestion: 'Place dcBlocker BEFORE the brickwall limiter.',
        });
      }

      // Warn when bipolar-clamped cvMix / attenuverterBias drives a physical-unit parameter (max > 10, e.g. Hz).
      if (
        (srcPrim?.spec?.type === 'cv-mix' || srcPrim?.spec?.type === 'attenuverter-bias') &&
        dstPrim &&
        dstArg?.type === 'MemberExpression' &&
        !dstArg.computed &&
        dstArg.property?.type === 'Identifier' &&
        isMemberNamed(dstArg.object, 'parameters')
      ) {
        const dstParam = dstArg.property.name;
        const pSpec = dstPrim.params?.[dstParam];
        const cmNum = nodeInitParams.get(srcVar)?.get('clampMode');
        const cmStr = nodeInitStrings.get(srcVar)?.get('clampMode');
        const isUnclamped =
          (cmNum !== undefined && cmNum >= 0.5) ||
          (typeof cmStr === 'string' && cmStr.toLowerCase() === 'unclamped');
        if (!isUnclamped && pSpec && Number.isFinite(pSpec.max) && pSpec.max > 10) {
          const { line, column } = locOf(node);
          issues.push({
            code: 'bipolar-cv-clamps-physical-param',
            severity: 'warn',
            line,
            column,
            message: `${srcPrim.exportName} (${srcVar}) defaults to Bipolar [-1, +1] clamping, which crushes physical-unit CV wired to ${dstPrim.exportName}.${dstParam} (range ${pSpec.min}..${pSpec.max})`,
            suggestion: `Pass { clampMode: 'Unclamped' } on ${srcVar} (or use cvMath) when routing Hz/ms CV.`,
          });
        }
      }
    }

    // Rule D: silent .slice(...) on controls arrays
    if (
      isMemberNamed(callee, 'slice') &&
      referencesControlsObject(callee.object, controlArrayVars)
    ) {
      const { line, column } = locOf(node);
      issues.push({
        code: 'silent-control-slice',
        severity: 'warn',
        line,
        column,
        message:
          'Slicing controls with .slice(...) can silently drop or orphan controls from the UI',
        suggestion: 'Place explicit named controls in rows/groups instead of slicing an array.',
      });
    }

    // Rule E: duplicated group title outside ui.group('Title', ...)
    if (
      callee?.type === 'MemberExpression' &&
      !callee.computed &&
      callee.property?.type === 'Identifier' &&
      ['label', 'control', 'slider', 'knob', 'encoder', 'fader', 'toggle', 'keyboard'].includes(
        callee.property.name,
      )
    ) {
      const optArg = node.arguments[node.arguments.length - 1];
      if (optArg?.type === 'ObjectExpression') {
        for (const prop of optArg.properties) {
          if (readPropKey(prop) === 'group') {
            const grp = readStringLiteral(prop.value);
            if (grp && declaredGroupTitles.has(grp)) {
              const { line, column } = locOf(prop);
              issues.push({
                code: 'duplicate-group-title',
                severity: 'warn',
                line,
                column,
                message: `Repeated group title "${grp}" outside ui.group("${grp}", ...)`,
                suggestion: `Call g.${callee.property.name}(...) inside the ui.group("${grp}", (g) => { ... }) callback instead.`,
              });
            }
          }
        }
      }
    }

    // Rule F: crowded row() inside present()
    if (
      isMemberNamed(callee, 'row') &&
      node.arguments.length >= 1 &&
      (node.arguments[0]?.type === 'ArrowFunctionExpression' ||
        node.arguments[0]?.type === 'FunctionExpression')
    ) {
      const fn = node.arguments[0];
      const rowParam = fn.params?.[0]?.type === 'Identifier' ? fn.params[0].name : null;
      if (rowParam) {
        let leafCount = 0;
        let faderCount = 0;
        walkAst(fn.body, (inner) => {
          if (
            inner.type === 'CallExpression' &&
            inner.callee?.type === 'MemberExpression' &&
            !inner.callee.computed &&
            inner.callee.object?.type === 'Identifier' &&
            inner.callee.object.name === rowParam &&
            inner.callee.property?.type === 'Identifier' &&
            LEAF_WIDGETS.has(inner.callee.property.name)
          ) {
            leafCount++;
            if (inner.callee.property.name === 'fader') faderCount++;
          }
        });
        if (leafCount > 4 || (faderCount >= 2 && leafCount >= 4 && faderCount < leafCount)) {
          const { line, column } = locOf(node);
          issues.push({
            code: 'crowded-row',
            severity: 'warn',
            line,
            column,
            message: `row() packs ${leafCount} controls (${faderCount} faders) horizontally — narrow panes will crush knobs`,
            suggestion:
              'Split into balanced rows (≤ 4 knobs per row, or separate fader & knob rows).',
          });
        }
      }
    }

    // Rule I: donut() or widget: 'donut' misused on core controls (donut lives in @shamanicarts/manifold/ui/looper, never on parameter controls!)
    if (
      node.callee?.type === 'MemberExpression' &&
      !node.callee.computed &&
      node.callee.property?.type === 'Identifier' &&
      node.callee.property.name === 'donut' &&
      node.arguments.length >= 1
    ) {
      const arg0 = node.arguments[0];
      const ctrlName =
        arg0?.type === 'Identifier'
          ? arg0.name
          : arg0?.type === 'MemberExpression' && arg0.property?.type === 'Identifier'
            ? arg0.property.name
            : '';
      const { line, column } = locOf(node);
      issues.push({
        code: 'donut-as-knob',
        severity: 'error',
        line,
        column,
        message: `donut(${ctrlName || 'control'}) is not a core parameter widget — loop donuts live in @shamanicarts/manifold/ui/looper`,
        suggestion: `Use .knob(${ctrlName || 'control'}) (270° pot) or .encoder(${ctrlName || 'control'}) / .knob(${ctrlName || 'control'}, { mode: 'encoder' }) (360° rotary encoder). Import mountDonut from '@shamanicarts/manifold/ui/looper' for looper playhead rings.`,
      });
    }
    if (
      node.type === 'Property' &&
      ((node.key?.type === 'Identifier' && node.key.name === 'widget') ||
        (node.key?.type === 'Literal' && node.key.value === 'widget')) &&
      node.value?.type === 'Literal' &&
      node.value.value === 'donut'
    ) {
      const { line, column } = locOf(node);
      issues.push({
        code: 'donut-as-knob',
        severity: 'error',
        line,
        column,
        message: `widget: 'donut' is not a valid core parameter control widget`,
        suggestion: `Use widget: 'knob' (or { widget: 'knob', mode: 'encoder' } for 360° rotary encoders). Import mountDonut from '@shamanicarts/manifold/ui/looper' for looper playhead rings.`,
      });
    }
  });

  // 3. Optional compiled graph & view checks
  const project = options.project;
  if (project?.signal?.nodes) {
    const nodes = project.signal.nodes;
    const nodeCount = nodes.length;
    let maxPolyVoices = 0;
    let totalVoices = 0;
    for (const n of nodes) {
      if (n?.type !== 'voice-allocator') continue;
      const v = Number(n.voices ?? n.config?.voices ?? n.a ?? 1);
      if (!Number.isFinite(v) || v <= 0) continue;
      if (v > maxPolyVoices) maxPolyVoices = v;
      totalVoices += v;
    }
    const isMultiVoice = maxPolyVoices >= 4 || totalVoices >= 4;
    const effectiveBudget = isMultiVoice
      ? Math.max(
          maxNodes,
          maxPolyVoices >= 4 ? maxPolyVoices * 64 + 96 : 0,
          totalVoices >= 4 ? totalVoices * 40 + 96 : 0,
        )
      : maxNodes;
    if (nodeCount > effectiveBudget) {
      issues.push({
        code: 'graph-node-budget',
        severity: 'warn',
        line: 1,
        column: 1,
        message: `Compiled graph has ${nodeCount} nodes (recommended budget <= ${effectiveBudget})`,
        suggestion: isMultiVoice
          ? 'Ensure idleSleep and v.level() voice sleeping are wired and run `manifold verify` to measure real RT CPU.'
          : 'Trim redundant sub-graph chains and run `manifold verify` to confirm AudioWorklet RT CPU stays within budget.',
      });
    }
  }

  const hasCustomWebView = Boolean(
    project?.presentation?.webView ||
      (Array.isArray(options.view) && options.view.some((c) => c?.type === 'webView')),
  );
  const view = options.view;
  if (!hasCustomWebView && Array.isArray(view) && view.length) {
    const hasContainerGroups = view.some((c) => c?.type === 'group' || c?.type === 'tabs');
    if (hasContainerGroups) {
      const orphaned = view
        .filter((c) => c?.type === 'parameter' && typeof c.path === 'string')
        .map((c) => c.path);
      if (orphaned.length > 0) {
        issues.push({
          code: 'orphaned-controls',
          severity: 'warn',
          line: 1,
          column: 1,
          message: `${orphaned.length} declared control${orphaned.length === 1 ? '' : 's'} not placed in present(): ${orphaned.slice(0, 6).join(', ')}`,
          suggestion:
            'Explicitly place every declared control in present() or avoid exposing unused child controls.',
        });
      }
    }
  }

  let errorCount = 0;
  let warningCount = 0;
  for (const item of issues) {
    if (item.severity === 'error') errorCount++;
    else warningCount++;
  }
  const score = Math.max(0, 100 - errorCount * 25 - warningCount * 8);

  return {
    source: 'device-source',
    score,
    ok: errorCount === 0 && warningCount === 0,
    errorCount,
    warningCount,
    issues,
  };
}
