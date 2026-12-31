// Generalized live session registry shared by `manifold hub`, `manifold preview`,
// and native Rust CLAP/VST3/AUv3 plugins (`crates/manifold-services/src/session_registry.rs`).
// Atomic PID-pruned `$XDG_CACHE_HOME/manifold/instances.json` (fallback `~/.cache/manifold/instances.json`,
// overridable via `MANIFOLD_SESSION_REGISTRY_PATH` for hermetic tests).

import { randomBytes } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

export function resolveSessionRegistryPath() {
  const explicit = process.env.MANIFOLD_SESSION_REGISTRY_PATH?.trim();
  if (explicit) return explicit;
  const xdg = process.env.XDG_CACHE_HOME?.trim();
  if (xdg) return join(xdg, 'manifold', 'instances.json');
  const home = homedir();
  if (home) return join(home, '.cache', 'manifold', 'instances.json');
  return join(tmpdir(), 'manifold-cache', 'instances.json');
}

export function generateSessionInstanceId(prefix = 'manifold') {
  const clean =
    String(prefix ?? 'manifold')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 24) || 'manifold';
  return `${clean}-${process.pid}-${randomBytes(4).toString('hex')}`;
}

function isPidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  if (pid === process.pid) return true;
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return err?.code === 'EPERM';
  }
}

export function normalizeSessionInstance(entry) {
  if (!entry || typeof entry !== 'object') return null;
  if (typeof entry.instanceId !== 'string' || !entry.instanceId) return null;
  if (!Number.isInteger(entry.pid) || entry.pid <= 0) return null;
  const pluginName =
    typeof entry.pluginName === 'string' && entry.pluginName.trim()
      ? entry.pluginName.trim()
      : 'Manifold';
  const label =
    typeof entry.label === 'string' && entry.label.trim() ? entry.label.trim() : pluginName;
  return {
    instanceId: entry.instanceId,
    pid: entry.pid,
    kind: typeof entry.kind === 'string' && entry.kind ? entry.kind : 'native',
    pluginName,
    productId: typeof entry.productId === 'string' ? entry.productId : '',
    label,
    bindAddr: typeof entry.bindAddr === 'string' && entry.bindAddr ? entry.bindAddr : '127.0.0.1',
    oscPort: Number.isInteger(entry.oscPort) && entry.oscPort >= 0 ? entry.oscPort : 0,
    oscQueryUrl: typeof entry.oscQueryUrl === 'string' ? entry.oscQueryUrl : null,
    remoteUiUrl: typeof entry.remoteUiUrl === 'string' ? entry.remoteUiUrl : null,
    remoteWsUrl: typeof entry.remoteWsUrl === 'string' ? entry.remoteWsUrl : null,
    mcpUrl: typeof entry.mcpUrl === 'string' ? entry.mcpUrl : null,
    hasFullUi: Boolean(entry.hasFullUi),
    paramCount: Number.isInteger(entry.paramCount) && entry.paramCount >= 0 ? entry.paramCount : 0,
    updatedAtMs: Number.isFinite(entry.updatedAtMs) ? entry.updatedAtMs : 0,
  };
}

export function listSessionInstances(registryPath = resolveSessionRegistryPath()) {
  try {
    const raw = readFileSync(registryPath, 'utf8');
    const doc = JSON.parse(raw);
    if (!doc || !Array.isArray(doc.instances)) return [];
    const out = [];
    for (const entry of doc.instances) {
      const normalized = normalizeSessionInstance(entry);
      if (normalized && isPidAlive(normalized.pid)) {
        out.push(normalized);
      }
    }
    return out;
  } catch {
    return [];
  }
}

function writeSessionInstances(records, registryPath = resolveSessionRegistryPath()) {
  try {
    mkdirSync(dirname(registryPath), { recursive: true });
    const body = JSON.stringify(
      {
        schemaVersion: 1,
        updatedAtMs: Date.now(),
        instances: records,
      },
      null,
      2,
    );
    const tmp = `${registryPath}.tmp.${process.pid}.${Date.now()}.${randomBytes(2).toString('hex')}`;
    writeFileSync(tmp, body, 'utf8');
    try {
      renameSync(tmp, registryPath);
    } catch {
      try {
        unlinkSync(tmp);
      } catch {}
    }
  } catch {}
}

export function registerSessionInstance(record, registryPath = resolveSessionRegistryPath()) {
  const normalized = normalizeSessionInstance({
    ...record,
    pid: record?.pid ?? process.pid,
    updatedAtMs: Date.now(),
  });
  if (!normalized) return;
  const existing = listSessionInstances(registryPath).filter(
    (entry) => entry.instanceId !== normalized.instanceId,
  );
  existing.push(normalized);
  writeSessionInstances(existing, registryPath);
}

export function deregisterSessionInstance(instanceId, registryPath = resolveSessionRegistryPath()) {
  if (!instanceId) return;
  const existing = listSessionInstances(registryPath);
  const filtered = existing.filter((entry) => entry.instanceId !== instanceId);
  if (filtered.length !== existing.length) {
    writeSessionInstances(filtered, registryPath);
  }
}
