// Per-plugin MCP live instance registry, Streamable HTTP JSON-RPC 2.0 helper,
// and `manifold mcp list | proxy` CLI subcommands.
// Uses only Node.js built-ins (`node:fs`, `node:os`, `node:path`, `node:readline`, `node:crypto`).

import { randomBytes, timingSafeEqual } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';

export const MCP_PROTOCOL_VERSION = '2025-03-26';

export function resolveMcpRegistryPath() {
  const explicit = process.env.MANIFOLD_MCP_REGISTRY_PATH?.trim();
  if (explicit) return explicit;
  const xdg = process.env.XDG_CACHE_HOME?.trim();
  if (xdg) return join(xdg, 'manifold', 'mcp-instances.json');
  const home = homedir();
  if (home) return join(home, '.cache', 'manifold', 'mcp-instances.json');
  return join(tmpdir(), 'manifold-cache', 'mcp-instances.json');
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

export function listMcpInstances(registryPath = resolveMcpRegistryPath()) {
  try {
    const raw = readFileSync(registryPath, 'utf8');
    const doc = JSON.parse(raw);
    if (!doc || !Array.isArray(doc.instances)) return [];
    return doc.instances.filter(
      (entry) =>
        entry &&
        typeof entry.instanceId === 'string' &&
        typeof entry.url === 'string' &&
        isPidAlive(entry.pid),
    );
  } catch {
    return [];
  }
}

function writeMcpInstances(records, registryPath = resolveMcpRegistryPath()) {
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
    const tmp = `${registryPath}.tmp.${process.pid}.${Date.now()}`;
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

export function registerMcpInstance(record, registryPath = resolveMcpRegistryPath()) {
  const existing = listMcpInstances(registryPath).filter(
    (entry) => entry.instanceId !== record.instanceId,
  );
  existing.push({
    ...record,
    pid: record.pid ?? process.pid,
    updatedAtMs: Date.now(),
  });
  writeMcpInstances(existing, registryPath);
}

export function deregisterMcpInstance(instanceId, registryPath = resolveMcpRegistryPath()) {
  if (!instanceId) return;
  const existing = listMcpInstances(registryPath);
  const filtered = existing.filter((entry) => entry.instanceId !== instanceId);
  if (filtered.length !== existing.length) {
    writeMcpInstances(filtered, registryPath);
  }
}

export function generateMcpToken() {
  return randomBytes(16).toString('hex');
}

export function constantTimeTokenEquals(a, b) {
  if (typeof a !== 'string' || typeof b !== 'string') return false;
  const ba = Buffer.from(a, 'utf8');
  const bb = Buffer.from(b, 'utf8');
  if (ba.length !== bb.length) return false;
  return timingSafeEqual(ba, bb);
}

export const PLUGIN_MCP_TOOLS = Object.freeze([
  {
    name: 'get_plugin_info',
    description: 'Inspect plugin metadata, control count, quality tier, and network/remote URLs.',
    inputSchema: { type: 'object', properties: {} },
  },
  {
    name: 'list_controls',
    description:
      'List exposed plugin controls with current physical values, bounds, units, and groups.',
    inputSchema: {
      type: 'object',
      properties: {
        group: { type: 'string', description: 'Optional group name substring filter.' },
        search: { type: 'string', description: 'Optional path/label substring filter.' },
        offset: { type: 'integer', minimum: 0 },
        limit: { type: 'integer', minimum: 1, maximum: 512 },
      },
    },
  },
  {
    name: 'set_controls',
    description: 'Batch-set one or more controls by path/name to physical values.',
    inputSchema: {
      type: 'object',
      properties: {
        controls: {
          description: 'Object mapping path->value OR array of {path, value} objects.',
          type: ['object', 'array'],
        },
      },
      required: ['controls'],
    },
  },
  {
    name: 'list_mod_routes',
    description: 'List active modulation routes.',
    inputSchema: { type: 'object', properties: {} },
  },
  {
    name: 'set_mod_route',
    description: 'Add or update a modulation route.',
    inputSchema: {
      type: 'object',
      properties: {
        id: { type: 'string' },
        src: { type: ['string', 'integer'] },
        dst: { type: 'string' },
        amount: { type: 'number' },
        bipolar: { type: 'boolean' },
        stereo: { type: 'boolean' },
        scale: { type: 'string' },
      },
      required: ['src', 'dst', 'amount'],
    },
  },
  {
    name: 'remove_mod_route',
    description: 'Remove a modulation route by id or slot.',
    inputSchema: {
      type: 'object',
      properties: {
        id: { type: 'string' },
        slot: { type: 'integer', minimum: 0, maximum: 255 },
      },
    },
  },
  {
    name: 'get_morph_state',
    description: 'Inspect live MorphBank cursor (x, y), site metadata, and reserved route slots.',
    inputSchema: { type: 'object', properties: {} },
  },
  {
    name: 'set_morph',
    description:
      'Move morph cursor (x, y), reposition a Voronoi site, adjust smoothing/quality tier, or clear the active bank.',
    inputSchema: {
      type: 'object',
      properties: {
        x: { type: 'number', minimum: 0, maximum: 1 },
        y: { type: 'number', minimum: 0, maximum: 1 },
        moveSite: {
          type: 'object',
          properties: {
            index: { type: 'integer', minimum: 0, maximum: 15 },
            x: { type: 'number' },
            y: { type: 'number' },
          },
        },
        qualityTier: { type: 'string', enum: ['auto', 'studio', 'live', 'eco'] },
        smoothingMs: { type: 'number', minimum: 0 },
        clear: { type: 'boolean' },
      },
    },
  },
  {
    name: 'list_presets',
    description: 'List available plugin presets.',
    inputSchema: { type: 'object', properties: {} },
  },
  {
    name: 'apply_preset',
    description: 'Recall a preset by name or index.',
    inputSchema: {
      type: 'object',
      properties: {
        name: { type: 'string' },
        index: { type: 'integer', minimum: 0 },
      },
    },
  },
  {
    name: 'read_audio_telemetry',
    description: 'Read live output RMS, peak, dBFS, and quality tier.',
    inputSchema: { type: 'object', properties: {} },
  },
  {
    name: 'audition_notes',
    description: 'Send MIDI note-on/note-off or panic to audition the live sound.',
    inputSchema: {
      type: 'object',
      properties: {
        notes: { type: 'array', items: { type: 'integer', minimum: 0, maximum: 127 } },
        velocity: { type: 'integer', minimum: 0, maximum: 127 },
        on: { type: 'boolean' },
        panic: { type: 'boolean' },
      },
    },
  },
  {
    name: 'capture_audio_analysis',
    description: 'Read bounded audio telemetry analysis (RMS, peak, dBFS, crest factor).',
    inputSchema: { type: 'object', properties: {} },
  },
]);

export function handleMcpJsonRpc(
  payload,
  { serverName, serverVersion, tools = PLUGIN_MCP_TOOLS, callTool },
) {
  if (!payload || typeof payload !== 'object' || Array.isArray(payload)) {
    return {
      status: 200,
      body: {
        jsonrpc: '2.0',
        id: null,
        error: { code: -32600, message: 'JSON-RPC request must be an object' },
      },
    };
  }
  const hasId = Object.hasOwn(payload, 'id') && payload.id !== undefined;
  const method = payload.method;
  if (typeof method !== 'string') {
    return {
      status: 200,
      body: {
        jsonrpc: '2.0',
        id: hasId ? payload.id : null,
        error: { code: -32600, message: 'Missing JSON-RPC method' },
      },
    };
  }
  if (!hasId) {
    return { status: 202, body: null };
  }
  const id = payload.id;
  const params = payload.params && typeof payload.params === 'object' ? payload.params : {};

  if (method === 'initialize') {
    return {
      status: 200,
      body: {
        jsonrpc: '2.0',
        id,
        result: {
          protocolVersion: MCP_PROTOCOL_VERSION,
          capabilities: { tools: { listChanged: false } },
          serverInfo: { name: serverName || 'Manifold', version: serverVersion || '0.0.0' },
        },
      },
    };
  }
  if (method === 'ping') {
    return { status: 200, body: { jsonrpc: '2.0', id, result: {} } };
  }
  if (method === 'tools/list') {
    return { status: 200, body: { jsonrpc: '2.0', id, result: { tools } } };
  }
  if (method === 'resources/list') {
    return { status: 200, body: { jsonrpc: '2.0', id, result: { resources: [] } } };
  }
  if (method === 'prompts/list') {
    return { status: 200, body: { jsonrpc: '2.0', id, result: { prompts: [] } } };
  }
  if (method === 'tools/call') {
    const toolName = params.name;
    if (typeof toolName !== 'string' || !toolName) {
      return {
        status: 200,
        body: {
          jsonrpc: '2.0',
          id,
          error: { code: -32602, message: 'tools/call requires string params.name' },
        },
      };
    }
    const args = params.arguments && typeof params.arguments === 'object' ? params.arguments : {};
    try {
      const result = callTool(toolName, args);
      return {
        status: 200,
        body: {
          jsonrpc: '2.0',
          id,
          result: {
            content: [{ type: 'text', text: JSON.stringify(result, null, 2) }],
            structuredContent: result,
            isError: false,
          },
        },
      };
    } catch (err) {
      return {
        status: 200,
        body: {
          jsonrpc: '2.0',
          id,
          result: {
            content: [{ type: 'text', text: err?.message ?? String(err) }],
            isError: true,
          },
        },
      };
    }
  }
  return {
    status: 200,
    body: {
      jsonrpc: '2.0',
      id,
      error: { code: -32601, message: `Method not found: ${method}` },
    },
  };
}

// ---------------------------------------------------------------------------
// CLI: `manifold mcp list` & `manifold mcp proxy`
// ---------------------------------------------------------------------------

const MCP_HELP = `manifold mcp — discover and proxy live per-plugin Manifold MCP endpoints

Usage:
  manifold mcp list  [--json]
  manifold mcp proxy [--instance <id-or-name>] [--token <bearer>]

Examples:
  manifold mcp list
  claude mcp add manifold -- manifold mcp proxy`;

function selectInstance(instances, selector) {
  if (!instances.length) return null;
  if (!selector) {
    return instances.length === 1 ? instances[0] : null;
  }
  const needle = String(selector).trim().toLowerCase();
  return (
    instances.find((i) => i.instanceId.toLowerCase() === needle) ??
    instances.find((i) => (i.pluginName || '').toLowerCase() === needle) ??
    instances.find((i) => (i.pluginName || '').toLowerCase().includes(needle)) ??
    null
  );
}

async function forwardMcpToolCall(instance, toolName, args, token) {
  const headers = { 'Content-Type': 'application/json', Accept: 'application/json' };
  if (token) headers.Authorization = `Bearer ${token}`;
  const resp = await fetch(instance.url, {
    method: 'POST',
    headers,
    body: JSON.stringify({
      jsonrpc: '2.0',
      id: Date.now(),
      method: 'tools/call',
      params: { name: toolName, arguments: args },
    }),
  });
  if (!resp.ok) {
    throw new Error(`HTTP ${resp.status} from ${instance.url}`);
  }
  const json = await resp.json();
  if (json.error) {
    throw new Error(json.error.message || JSON.stringify(json.error));
  }
  return json.result;
}

async function runStdioProxy(flags) {
  const defaultInstance = typeof flags.instance === 'string' ? flags.instance : null;
  const bearerToken =
    typeof flags.token === 'string' ? flags.token : process.env.MANIFOLD_MCP_TOKEN;

  const proxyTools = [
    {
      name: 'list_instances',
      description:
        'List all currently running Manifold plugin MCP instances (native CLAP/VST3 and browser).',
      inputSchema: { type: 'object', properties: {} },
    },
    ...PLUGIN_MCP_TOOLS.map((tool) => ({
      ...tool,
      inputSchema: {
        ...tool.inputSchema,
        properties: {
          instance: {
            type: 'string',
            description:
              'Optional target plugin instanceId or name (defaults automatically when only one plugin is running).',
          },
          ...(tool.inputSchema?.properties ?? {}),
        },
      },
    })),
  ];

  const writeMsg = (obj) => {
    process.stdout.write(`${JSON.stringify(obj)}\n`);
  };

  const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const line of rl) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    let payload;
    try {
      payload = JSON.parse(trimmed);
    } catch {
      writeMsg({
        jsonrpc: '2.0',
        id: null,
        error: { code: -32700, message: 'Parse error' },
      });
      continue;
    }
    const hasId = Object.hasOwn(payload, 'id') && payload.id !== undefined;
    if (!hasId) continue;
    const id = payload.id;
    const method = payload.method;
    const params = payload.params && typeof payload.params === 'object' ? payload.params : {};

    if (method === 'initialize') {
      writeMsg({
        jsonrpc: '2.0',
        id,
        result: {
          protocolVersion: MCP_PROTOCOL_VERSION,
          capabilities: { tools: { listChanged: false } },
          serverInfo: { name: 'manifold-mcp-proxy', version: '1.0.0' },
        },
      });
      continue;
    }
    if (method === 'ping') {
      writeMsg({ jsonrpc: '2.0', id, result: {} });
      continue;
    }
    if (method === 'tools/list') {
      writeMsg({ jsonrpc: '2.0', id, result: { tools: proxyTools } });
      continue;
    }
    if (method === 'tools/call') {
      const toolName = params.name;
      const rawArgs =
        params.arguments && typeof params.arguments === 'object' ? { ...params.arguments } : {};
      if (toolName === 'list_instances') {
        const instances = listMcpInstances();
        writeMsg({
          jsonrpc: '2.0',
          id,
          result: {
            content: [{ type: 'text', text: JSON.stringify({ instances }, null, 2) }],
            structuredContent: { instances },
            isError: false,
          },
        });
        continue;
      }
      const selector = rawArgs.instance ?? defaultInstance;
      delete rawArgs.instance;
      const instances = listMcpInstances();
      const target = selectInstance(instances, selector);
      if (!target) {
        const hint =
          instances.length === 0
            ? 'No running Manifold plugin MCP instances found. Enable MCP in a plugin Settings/Network panel first.'
            : `Multiple Manifold MCP instances running (${instances.map((i) => `${i.pluginName}:${i.instanceId}`).join(', ')}). Pass \`instance\` to select one.`;
        writeMsg({
          jsonrpc: '2.0',
          id,
          result: { content: [{ type: 'text', text: hint }], isError: true },
        });
        continue;
      }
      try {
        const forwarded = await forwardMcpToolCall(target, toolName, rawArgs, bearerToken);
        writeMsg({ jsonrpc: '2.0', id, result: forwarded });
      } catch (err) {
        writeMsg({
          jsonrpc: '2.0',
          id,
          result: {
            content: [{ type: 'text', text: err?.message ?? String(err) }],
            isError: true,
          },
        });
      }
      continue;
    }
    writeMsg({
      jsonrpc: '2.0',
      id,
      error: { code: -32601, message: `Method not found: ${method}` },
    });
  }
  return 0;
}

export async function cmdMcp(positionals = [], flags = {}) {
  const sub = positionals[0];
  if (!sub || sub === 'help' || flags.help || flags.h) {
    console.log(MCP_HELP);
    return 0;
  }
  if (sub === 'list') {
    const instances = listMcpInstances();
    if (flags.json) {
      console.log(JSON.stringify({ instances }, null, 2));
      return 0;
    }
    if (instances.length === 0) {
      console.log('No live Manifold plugin MCP instances registered.');
      return 0;
    }
    for (const inst of instances) {
      console.log(
        `${inst.instanceId}  ${inst.pluginName} (${inst.kind})  ${inst.url}  pid=${inst.pid}${inst.tokenRequired ? '  [bearer-auth]' : ''}`,
      );
    }
    return 0;
  }
  if (sub === 'proxy') {
    return runStdioProxy(flags);
  }
  console.error(`Unknown mcp subcommand: ${sub}\n\n${MCP_HELP}`);
  return 2;
}
