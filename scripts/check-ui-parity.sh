#!/usr/bin/env bash
# Enforces 1:1 Browser <-> Native UI Kit parity from packages/manifold/ui-spec.json:
# 1. Generated JS + Rust spec files are up to date (`generate-ui-spec.mjs --check`).
# 2. Every `mount*` export in packages/manifold/ui/index.d.ts is registered in ui-spec.json.
# 3. Every `leaf` widget in ui-spec.json has a renderer arm in BOTH
#    packages/manifold/ui/project-view.js AND crates/manifold-ui/src/lib.rs,
#    plus a builder method in packages/manifold/device-live.js.
# 4. Every `composed` widget in ui-spec.json has a surface method in packages/manifold/device-live.js.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
node "$ROOT/scripts/generate-ui-spec.mjs" --check

node --input-type=module -e '
import fs from "node:fs";
import path from "node:path";

const root = process.argv[1];
const spec = JSON.parse(fs.readFileSync(path.join(root, "packages/manifold/ui-spec.json"), "utf8"));
const indexDts = fs.readFileSync(path.join(root, "packages/manifold/ui/index.d.ts"), "utf8");
const widgetsDts = fs.readFileSync(path.join(root, "packages/manifold/ui/widgets.d.ts"), "utf8");
const looperDts = fs.readFileSync(path.join(root, "packages/manifold/ui/looper-widgets.d.ts"), "utf8");
const projectView = fs.readFileSync(path.join(root, "packages/manifold/ui/project-view.js"), "utf8");
const deviceLive = fs.readFileSync(path.join(root, "packages/manifold/device-live.js"), "utf8");
const nativeUi = fs.readFileSync(path.join(root, "crates/manifold-ui/src/lib.rs"), "utf8");

const exportedMounts = new Set();
for (const m of indexDts.matchAll(/export\s*\{([^}]+)\}\s*from/g)) {
  for (const sym of m[1].split(",").map((s) => s.trim()).filter(Boolean)) {
    if (sym.startsWith("mount")) exportedMounts.add(sym);
  }
}
const looperMounts = new Set();
for (const m of looperDts.matchAll(/export\s+(?:function|const)\s+(mount\w+)/g)) {
  if (m[1] !== "mountLoopDonut") looperMounts.add(m[1]);
}

const byMount = new Map((spec.widgets ?? []).map((w) => [w.mount, w]));
const errors = [];

// Regression guard: looper widgets (especially mountDonut) must never creep back into core UI barrels.
if (/\bmountDonut\b/.test(indexDts) || /\bmountDonut\b/.test(widgetsDts)) {
  errors.push("mountDonut must live exclusively in packages/manifold/ui/looper-widgets.{js,d.ts}, never in core ui/index.d.ts or ui/widgets.d.ts");
}

for (const mount of new Set([...exportedMounts, ...looperMounts])) {
  if (!byMount.has(mount)) {
    errors.push(`Unregistered UI Kit export: ${mount} (add to packages/manifold/ui-spec.json)`);
  }
}

for (const w of spec.widgets ?? []) {
  if (w.kind === "shell" || w.kind === "browser-canvas") continue;
  if (w.surfaceMethod && !new RegExp(`\\b${w.surfaceMethod}\\s*[(,:]`).test(deviceLive)) {
    errors.push(`Missing device-live.js surface method ui.${w.surfaceMethod}() for widget "${w.id}"`);
  }
  if (w.kind === "leaf") {
    if (!(spec.portableComponentTypes ?? []).includes(w.id)) {
      errors.push(`Leaf widget "${w.id}" missing from portableComponentTypes in ui-spec.json`);
    }
    if (!projectView.includes(`component.type === \x27${w.id}\x27`) && !projectView.includes(`case \x27${w.id}\x27`)) {
      errors.push(`Leaf widget "${w.id}" missing browser renderer in packages/manifold/ui/project-view.js`);
    }
    if (!nativeUi.includes(`"${w.id}" =>`)) {
      errors.push(`Leaf widget "${w.id}" missing native egui renderer arm in crates/manifold-ui/src/lib.rs`);
    }
  }
}

if (errors.length) {
  for (const e of errors) console.error("UI PARITY FAIL:", e);
  process.exit(1);
}
const portableCount = spec.widgets.filter((w) => w.kind !== "shell" && w.kind !== "browser-canvas").length;
const canvasCount = spec.widgets.filter((w) => w.kind === "browser-canvas").length;
const shellCount = spec.widgets.filter((w) => w.kind === "shell").length;
console.log(`UI parity check passed: ${exportedMounts.size} UI Kit exports (${portableCount} portable 1:1 Browser+Native, ${canvasCount} browser-canvas editors, ${shellCount} host shells).`);
' "$ROOT"
