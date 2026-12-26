// Opt-in local OSC, OSCQuery, and Remote Touch WebSocket bridge for `manifold preview`.
// Strictly OFF by default: zero UDP sockets, zero extra HTTP listeners, and zero WebSocket
// endpoints are active until explicitly enabled via `POST /__manifold/network/configure`.
// Uses only Node.js built-ins (`node:crypto`, `node:dgram`, `node:http`, `node:os`).
import { createHash } from 'node:crypto';
import { createSocket } from 'node:dgram';
import { createServer } from 'node:http';
import { networkInterfaces } from 'node:os';

const WS_MAGIC = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';
const MAX_HTTP_BODY_BYTES = 128 * 1024;
const MAX_WS_FRAME_BYTES = 256 * 1024;
const MAX_WS_CLIENTS = 32;
const BUNDLE_HEADER = Buffer.from('#bundle\0', 'ascii');
const OSC_EPOCH_IMMEDIATE = 1n;

// ---------------------------------------------------------------------------
// Minimal pure-JS OSC 1.0 codec (`f`, `i`, `s`, `T`, `F`, `b`, `#bundle`)
// ---------------------------------------------------------------------------

function pad4(length) {
  return (length + 4) & ~3;
}

function encodeOscString(value) {
  const utf8 = Buffer.from(String(value), 'utf8');
  const paddedLen = pad4(utf8.length);
  const out = Buffer.alloc(paddedLen);
  utf8.copy(out, 0);
  return out;
}

function decodeOscString(buf, offset) {
  let end = offset;
  while (end < buf.length && buf[end] !== 0) end++;
  if (end >= buf.length) {
    throw new Error('Truncated OSC string (missing NUL terminator)');
  }
  const value = buf.toString('utf8', offset, end);
  const nextOffset = pad4(end - offset) + offset;
  if (nextOffset > buf.length) {
    throw new Error('Truncated OSC string padding');
  }
  return { value, nextOffset };
}

function isInt32(value) {
  return (
    typeof value === 'number' &&
    Number.isInteger(value) &&
    !Object.is(value, -0) &&
    value >= -2147483648 &&
    value <= 2147483647
  );
}

/**
 * Encode an OSC 1.0 message into a `Buffer`.
 * Supports plain JS values (numbers, strings, booleans, Uint8Array) or explicit typed descriptors
 * (`{ type: 'f' | 'i' | 's' | 'T' | 'F' | 'b', value }`).
 */
export function encodeOscMessage(address, args = []) {
  if (typeof address !== 'string' || !address.startsWith('/')) {
    throw new TypeError(`OSC address must be a string starting with '/': ${String(address)}`);
  }
  if (!Array.isArray(args)) {
    throw new TypeError('OSC args must be an array');
  }

  let tags = ',';
  const payloads = [];

  for (const raw of args) {
    if (raw && typeof raw === 'object' && !(raw instanceof Uint8Array) && 'type' in raw) {
      const tag = String(raw.type);
      if (tag === 'f') {
        const num = Number(raw.value);
        if (!Number.isFinite(num)) throw new RangeError(`OSC float32 must be finite: ${raw.value}`);
        const b = Buffer.allocUnsafe(4);
        b.writeFloatBE(num, 0);
        tags += 'f';
        payloads.push(b);
      } else if (tag === 'i') {
        const num = Number(raw.value);
        if (!isInt32(num)) throw new RangeError(`OSC int32 out of range: ${raw.value}`);
        const b = Buffer.allocUnsafe(4);
        b.writeInt32BE(num, 0);
        tags += 'i';
        payloads.push(b);
      } else if (tag === 's') {
        tags += 's';
        payloads.push(encodeOscString(raw.value ?? ''));
      } else if (tag === 'T' || tag === 'F') {
        tags += tag;
      } else if (tag === 'b') {
        const bytes = Buffer.from(raw.value ?? []);
        const lenBuf = Buffer.allocUnsafe(4);
        lenBuf.writeInt32BE(bytes.length, 0);
        const padLen = (4 - (bytes.length % 4)) % 4;
        tags += 'b';
        payloads.push(lenBuf, bytes, Buffer.alloc(padLen));
      } else {
        throw new TypeError(`Unsupported OSC arg type tag: ${tag}`);
      }
      continue;
    }

    if (typeof raw === 'boolean') {
      tags += raw ? 'T' : 'F';
    } else if (typeof raw === 'string') {
      tags += 's';
      payloads.push(encodeOscString(raw));
    } else if (raw instanceof Uint8Array) {
      const bytes = Buffer.from(raw.buffer, raw.byteOffset, raw.byteLength);
      const lenBuf = Buffer.allocUnsafe(4);
      lenBuf.writeInt32BE(bytes.length, 0);
      const padLen = (4 - (bytes.length % 4)) % 4;
      tags += 'b';
      payloads.push(lenBuf, bytes, Buffer.alloc(padLen));
    } else if (typeof raw === 'number') {
      if (!Number.isFinite(raw)) {
        throw new RangeError(`OSC number must be finite: ${raw}`);
      }
      const b = Buffer.allocUnsafe(4);
      if (isInt32(raw)) {
        b.writeInt32BE(raw, 0);
        tags += 'i';
      } else {
        b.writeFloatBE(raw, 0);
        tags += 'f';
      }
      payloads.push(b);
    } else {
      throw new TypeError(`Unsupported OSC argument value: ${typeof raw}`);
    }
  }

  return Buffer.concat([encodeOscString(address), encodeOscString(tags), ...payloads]);
}

/**
 * Encode an OSC 1.0 `#bundle` packet containing pre-encoded buffers or `{ address, args }` messages.
 */
export function encodeOscBundle(elements = [], timetag = OSC_EPOCH_IMMEDIATE) {
  if (!Array.isArray(elements)) {
    throw new TypeError('OSC bundle elements must be an array');
  }
  const timeBuf = Buffer.allocUnsafe(8);
  timeBuf.writeBigUInt64BE(BigInt(timetag), 0);

  const chunks = [BUNDLE_HEADER, timeBuf];
  for (const el of elements) {
    let encoded;
    if (el instanceof Uint8Array) {
      encoded = Buffer.from(el.buffer, el.byteOffset, el.byteLength);
    } else if (el && typeof el === 'object' && typeof el.address === 'string') {
      encoded = encodeOscMessage(el.address, el.args ?? []);
    } else {
      throw new TypeError('OSC bundle element must be a Buffer/Uint8Array or { address, args }');
    }
    const lenBuf = Buffer.allocUnsafe(4);
    lenBuf.writeInt32BE(encoded.length, 0);
    chunks.push(lenBuf, encoded);
  }
  return Buffer.concat(chunks);
}

/**
 * Decode an OSC 1.0 message or `#bundle` packet.
 * Returns either:
 * - `{ kind: 'message', address, types, args }`
 * - `{ kind: 'bundle', timetag, elements }`
 */
export function decodeOscPacket(input) {
  const buf = Buffer.isBuffer(input)
    ? input
    : input instanceof Uint8Array
      ? Buffer.from(input.buffer, input.byteOffset, input.byteLength)
      : input instanceof ArrayBuffer
        ? Buffer.from(input)
        : null;

  if (!buf || buf.length < 4) {
    throw new Error('Invalid or truncated OSC packet');
  }

  if (buf.length >= 8 && buf.subarray(0, 8).equals(BUNDLE_HEADER)) {
    if (buf.length < 16) {
      throw new Error('Truncated OSC bundle header');
    }
    const timetag = buf.readBigUInt64BE(8);
    const elements = [];
    let offset = 16;
    while (offset < buf.length) {
      if (offset + 4 > buf.length) {
        throw new Error('Truncated OSC bundle element length');
      }
      const size = buf.readInt32BE(offset);
      offset += 4;
      if (size <= 0 || offset + size > buf.length) {
        throw new Error(`Invalid OSC bundle element size: ${size}`);
      }
      elements.push(decodeOscPacket(buf.subarray(offset, offset + size)));
      offset += size;
    }
    return { kind: 'bundle', timetag, elements };
  }

  const addrPart = decodeOscString(buf, 0);
  if (!addrPart.value.startsWith('/')) {
    throw new Error(`Invalid OSC address: ${addrPart.value}`);
  }
  let offset = addrPart.nextOffset;
  let types = '';
  const args = [];

  if (offset < buf.length && buf[offset] === 0x2c /* ',' */) {
    const tagPart = decodeOscString(buf, offset);
    types = tagPart.value.slice(1);
    offset = tagPart.nextOffset;

    for (let i = 0; i < types.length; i++) {
      const tag = types[i];
      if (tag === 'f') {
        if (offset + 4 > buf.length) throw new Error('Truncated OSC float32');
        args.push(buf.readFloatBE(offset));
        offset += 4;
      } else if (tag === 'i') {
        if (offset + 4 > buf.length) throw new Error('Truncated OSC int32');
        args.push(buf.readInt32BE(offset));
        offset += 4;
      } else if (tag === 'd') {
        if (offset + 8 > buf.length) throw new Error('Truncated OSC float64');
        args.push(buf.readDoubleBE(offset));
        offset += 8;
      } else if (tag === 'h') {
        if (offset + 8 > buf.length) throw new Error('Truncated OSC int64');
        args.push(buf.readBigInt64BE(offset));
        offset += 8;
      } else if (tag === 's') {
        const strPart = decodeOscString(buf, offset);
        args.push(strPart.value);
        offset = strPart.nextOffset;
      } else if (tag === 'b') {
        if (offset + 4 > buf.length) throw new Error('Truncated OSC blob length');
        const blobLen = buf.readInt32BE(offset);
        offset += 4;
        const padded = (blobLen + 3) & ~3;
        if (blobLen < 0 || offset + padded > buf.length) {
          throw new Error('Truncated OSC blob payload');
        }
        args.push(Buffer.from(buf.subarray(offset, offset + blobLen)));
        offset += padded;
      } else if (tag === 'T') {
        args.push(true);
      } else if (tag === 'F') {
        args.push(false);
      } else if (tag === 'N') {
        args.push(null);
      } else if (tag === 'I') {
        args.push(Infinity);
      } else {
        throw new Error(`Unsupported OSC type tag: ${tag}`);
      }
    }
  }

  return { kind: 'message', address: addrPart.value, types, args };
}

function flattenOscMessages(packet, out = []) {
  if (!packet) return out;
  if (packet.kind === 'message') {
    out.push(packet);
  } else if (packet.kind === 'bundle' && Array.isArray(packet.elements)) {
    for (const el of packet.elements) flattenOscMessages(el, out);
  }
  return out;
}

// ---------------------------------------------------------------------------
// Pure-Node RFC 6455 WebSocket helpers
// ---------------------------------------------------------------------------

function encodeWsFrame(opcode, payloadBuf) {
  const payload = Buffer.isBuffer(payloadBuf) ? payloadBuf : Buffer.from(payloadBuf ?? '');
  const len = payload.length;
  let header;
  if (len < 126) {
    header = Buffer.allocUnsafe(2);
    header[0] = 0x80 | (opcode & 0x0f);
    header[1] = len;
  } else if (len < 65536) {
    header = Buffer.allocUnsafe(4);
    header[0] = 0x80 | (opcode & 0x0f);
    header[1] = 126;
    header.writeUInt16BE(len, 2);
  } else {
    header = Buffer.allocUnsafe(10);
    header[0] = 0x80 | (opcode & 0x0f);
    header[1] = 127;
    header.writeBigUInt64BE(BigInt(len), 2);
  }
  return Buffer.concat([header, payload]);
}

function createWsClient(socket, { role, onText, onClose }) {
  let buffer = Buffer.alloc(0);
  let closed = false;
  let fragOpcode = 0;
  let fragChunks = [];

  const client = {
    role,
    socket,
    get closed() {
      return closed;
    },
    sendText(text) {
      if (closed || socket.destroyed || !socket.writable) return false;
      try {
        socket.write(encodeWsFrame(0x1, Buffer.from(text, 'utf8')));
        return true;
      } catch {
        return false;
      }
    },
    sendJson(obj) {
      return client.sendText(JSON.stringify(obj));
    },
    close(code = 1000) {
      if (closed) return;
      closed = true;
      try {
        if (!socket.destroyed && socket.writable) {
          const payload = Buffer.allocUnsafe(2);
          payload.writeUInt16BE(code, 0);
          socket.write(encodeWsFrame(0x8, payload));
        }
      } catch {}
      try {
        socket.destroy();
      } catch {}
      onClose(client);
    },
  };

  function consume(chunk) {
    if (closed || !chunk || chunk.length === 0) return;
    buffer = buffer.length === 0 ? Buffer.from(chunk) : Buffer.concat([buffer, chunk]);
    if (buffer.length > MAX_WS_FRAME_BYTES * 2) {
      client.close(1009);
      return;
    }

    while (buffer.length >= 2 && !closed) {
      const b0 = buffer[0];
      const b1 = buffer[1];
      const fin = (b0 & 0x80) !== 0;
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let payloadLen = b1 & 0x7f;
      let offset = 2;

      if (payloadLen === 126) {
        if (buffer.length < offset + 2) return;
        payloadLen = buffer.readUInt16BE(offset);
        offset += 2;
      } else if (payloadLen === 127) {
        if (buffer.length < offset + 8) return;
        const bigLen = buffer.readBigUInt64BE(offset);
        if (bigLen > BigInt(MAX_WS_FRAME_BYTES)) {
          client.close(1009);
          return;
        }
        payloadLen = Number(bigLen);
        offset += 8;
      }

      if (payloadLen > MAX_WS_FRAME_BYTES) {
        client.close(1009);
        return;
      }

      const maskLen = masked ? 4 : 0;
      if (buffer.length < offset + maskLen + payloadLen) return;

      const maskKey = masked ? buffer.subarray(offset, offset + 4) : null;
      offset += maskLen;
      const payload = Buffer.from(buffer.subarray(offset, offset + payloadLen));
      buffer = buffer.subarray(offset + payloadLen);

      if (maskKey) {
        for (let i = 0; i < payload.length; i++) {
          payload[i] ^= maskKey[i & 3];
        }
      }

      if (opcode === 0x8) {
        client.close(1000);
        return;
      }
      if (opcode === 0x9) {
        try {
          if (!socket.destroyed && socket.writable) {
            socket.write(encodeWsFrame(0xa, payload));
          }
        } catch {}
        continue;
      }
      if (opcode === 0xa) {
        continue;
      }

      let effectiveOpcode = opcode;
      if (opcode === 0x0) {
        effectiveOpcode = fragOpcode;
        fragChunks.push(payload);
      } else if (!fin) {
        fragOpcode = opcode;
        fragChunks = [payload];
        continue;
      } else {
        fragOpcode = 0;
        fragChunks = [];
      }

      if (!fin) continue;
      const fullPayload = fragChunks.length > 0 ? Buffer.concat(fragChunks) : payload;
      fragOpcode = 0;
      fragChunks = [];

      if (effectiveOpcode === 0x1) {
        onText(client, fullPayload.toString('utf8'));
      }
    }
  }

  socket.on('data', consume);
  socket.on('error', () => client.close(1006));
  socket.on('close', () => {
    if (!closed) {
      closed = true;
      onClose(client);
    }
  });
  client._feed = consume;
  return client;
}

// ---------------------------------------------------------------------------
// Helpers: host validation, LAN IP discovery, control normalization, OSCQuery
// ---------------------------------------------------------------------------

function isLoopbackAddress(host) {
  if (!host) return false;
  const h = String(host).trim();
  const bare = h.startsWith('[') ? h.slice(1, h.indexOf(']')) : h.split(':')[0];
  return (
    bare === '127.0.0.1' || bare === 'localhost' || bare === '::1' || bare === '::ffff:127.0.0.1'
  );
}

function isLoopbackOrigin(origin) {
  if (!origin) return true;
  try {
    const u = new URL(origin);
    return (u.protocol === 'http:' || u.protocol === 'https:') && isLoopbackAddress(u.host);
  } catch {
    return false;
  }
}

function pickLanIpv4() {
  try {
    const ifaces = networkInterfaces();
    for (const entries of Object.values(ifaces)) {
      for (const entry of entries ?? []) {
        if (entry && entry.family === 'IPv4' && !entry.internal && entry.address) {
          return entry.address;
        }
      }
    }
  } catch {}
  return '127.0.0.1';
}

function parseHostPortTarget(raw) {
  if (raw == null) return null;
  const trimmed = String(raw).trim();
  if (!trimmed) return null;
  const idx = trimmed.lastIndexOf(':');
  if (idx <= 0) {
    throw new Error(`Invalid oscFeedbackTarget "${trimmed}": expected host:port`);
  }
  const host = trimmed.slice(0, idx).replace(/^\[|\]$/g, '');
  const port = Number(trimmed.slice(idx + 1));
  if (!host || !Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error(`Invalid oscFeedbackTarget "${trimmed}": expected host:port`);
  }
  return { host, port, text: `${host}:${port}` };
}

function normalizeControlEntry(raw, fallbackKey) {
  if (!raw || typeof raw !== 'object') return null;
  const rawPath =
    typeof raw.path === 'string' && raw.path.trim()
      ? raw.path.trim()
      : typeof raw.id === 'string' && raw.id.trim()
        ? raw.id.trim()
        : typeof raw.key === 'string' && raw.key.trim()
          ? raw.key.trim()
          : typeof raw.name === 'string' && raw.name.trim()
            ? raw.name.trim()
            : typeof fallbackKey === 'string'
              ? fallbackKey.trim()
              : '';
  if (!rawPath) return null;
  const path = rawPath.startsWith('/') ? rawPath : `/${rawPath}`;
  const name = path.slice(1);
  const min = Number.isFinite(Number(raw.min)) ? Number(raw.min) : 0;
  const max = Number.isFinite(Number(raw.max)) ? Number(raw.max) : 1;
  const def = Number.isFinite(Number(raw.default)) ? Number(raw.default) : min;
  const val = Number.isFinite(Number(raw.value)) ? Number(raw.value) : def;
  const choices = Array.isArray(raw.choices) ? raw.choices.map(String) : null;
  const discrete = Boolean(raw.discrete || (choices && choices.length > 0));
  return {
    name,
    path,
    label: typeof raw.label === 'string' && raw.label.trim() ? raw.label.trim() : name,
    min,
    max: max > min ? max : min + 1,
    default: def,
    value: val,
    unit: typeof raw.unit === 'string' ? raw.unit : '',
    group: typeof raw.group === 'string' && raw.group ? raw.group : 'Controls',
    discrete,
    choices,
  };
}

function normalizeControlsList(rawControls) {
  if (!rawControls) return [];
  const out = [];
  const seen = new Set();
  const list = Array.isArray(rawControls)
    ? rawControls.map((c, idx) => [c?.key ?? c?.id ?? c?.name ?? String(idx), c])
    : typeof rawControls === 'object'
      ? Object.entries(rawControls)
      : [];
  for (const [key, item] of list) {
    const norm = normalizeControlEntry(item, key);
    if (norm && !seen.has(norm.path)) {
      seen.add(norm.path);
      out.push(norm);
    }
  }
  return out;
}

function buildOscQueryDocument({ name, controls, values, oscIp, oscPort }) {
  const hostInfo = {
    NAME: name || 'Manifold Preview',
    OSC_IP: oscIp || '127.0.0.1',
    OSC_PORT: oscPort || 0,
    OSC_TRANSPORT: 'UDP',
    EXTENSIONS: {
      ACCESS: true,
      VALUE: true,
      RANGE: true,
      UNIT: true,
      DESCRIPTION: true,
      LISTEN: true,
    },
  };

  const root = {
    FULL_PATH: '/',
    DESCRIPTION: name || 'Manifold Preview',
    HOST_INFO: hostInfo,
    CONTENTS: {},
  };

  for (const ctrl of controls) {
    const segments = ctrl.path.split('/').filter(Boolean);
    if (segments.length === 0) continue;
    let cursor = root;
    let builtPath = '';
    for (let i = 0; i < segments.length; i++) {
      const seg = segments[i];
      builtPath += `/${seg}`;
      if (i === segments.length - 1) {
        const liveValue = values.has(ctrl.path) ? values.get(ctrl.path) : ctrl.value;
        const leaf = {
          FULL_PATH: ctrl.path,
          DESCRIPTION: ctrl.label || ctrl.name,
          TYPE: ctrl.discrete ? 'i' : 'f',
          ACCESS: 3,
          VALUE: [liveValue],
          RANGE: [{ MIN: ctrl.min, MAX: ctrl.max }],
        };
        if (ctrl.unit) {
          leaf.UNIT = [ctrl.unit];
        }
        cursor.CONTENTS[seg] = leaf;
      } else {
        if (!cursor.CONTENTS[seg] || !cursor.CONTENTS[seg].CONTENTS) {
          cursor.CONTENTS[seg] = { FULL_PATH: builtPath, CONTENTS: {} };
        }
        cursor = cursor.CONTENTS[seg];
      }
    }
  }

  return root;
}

function resolveOscQueryRequest(doc, subPath, query) {
  const attr = String(query ?? '').trim();
  if (attr === 'HOST_INFO') {
    return doc.HOST_INFO;
  }
  const cleanSub = !subPath || subPath === '/' ? '/' : subPath.replace(/\/+$/, '');
  let node = doc;
  if (cleanSub !== '/') {
    const segments = cleanSub.split('/').filter(Boolean);
    for (const seg of segments) {
      node = node?.CONTENTS?.[seg] ?? null;
      if (!node) return null;
    }
  }
  if (attr && attr in node) {
    return { [attr]: node[attr] };
  }
  return node;
}

function escapeHtml(text) {
  return String(text ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function renderRemoteTouchHtml(deviceName) {
  const safeName = escapeHtml(deviceName || 'Manifold Remote');
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no">
<title>${safeName} — Manifold Remote Touch</title>
<style>
  * { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
  :root {
    --bg: #0d121c;
    --surface: #141b28;
    --well: #0a0f18;
    --border: #253247;
    --text: #e6edf6;
    --muted: #8ea0b8;
    --accent: #38bdf8;
    --accent-alt: #a78bfa;
    --live: #4ade80;
    --warn: #fbbf24;
    --err: #f87171;
  }
  body {
    margin: 0;
    font: 14px/1.4 system-ui, -apple-system, sans-serif;
    background: var(--bg);
    color: var(--text);
    overscroll-behavior: none;
  }
  header {
    position: sticky;
    top: 0;
    z-index: 10;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    background: #101622;
    border-bottom: 1px solid var(--border);
  }
  .wordmark { font-size: 10px; font-weight: 700; letter-spacing: 0.16em; color: var(--accent-alt); }
  .title { font-weight: 700; font-size: 14px; }
  .spacer { flex: 1; }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--well);
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .pill.live { color: var(--live); border-color: rgba(74, 222, 128, 0.45); }
  .pill.err { color: var(--err); border-color: rgba(248, 113, 113, 0.45); }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: currentColor; }
  select.qual {
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 4px 8px;
    font-size: 12px;
  }
  main { max-width: 980px; margin: 0 auto; padding: 12px; display: grid; gap: 12px; }
  .card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px;
    display: grid;
    gap: 10px;
  }
  .card-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .card-title { font-size: 11px; font-weight: 700; letter-spacing: 0.1em; text-transform: uppercase; color: var(--muted); }
  .xy-wrap {
    position: relative;
    height: 196px;
    background: radial-gradient(circle at 50% 50%, rgba(56,189,248,0.08), var(--well) 72%);
    border: 1px solid var(--border);
    border-radius: 6px;
    touch-action: none;
    user-select: none;
    overflow: hidden;
  }
  .xy-grid-x, .xy-grid-y { position: absolute; pointer-events: none; background: rgba(142,160,184,0.16); }
  .xy-grid-x { left: 0; right: 0; top: 50%; height: 1px; }
  .xy-grid-y { top: 0; bottom: 0; left: 50%; width: 1px; }
  .xy-puck {
    position: absolute;
    width: 24px;
    height: 24px;
    margin: -12px 0 0 -12px;
    border-radius: 50%;
    border: 2px solid var(--accent);
    background: rgba(56, 189, 248, 0.28);
    box-shadow: 0 0 18px rgba(56, 189, 248, 0.45);
    pointer-events: none;
  }
  .xy-readout {
    position: absolute;
    left: 10px;
    bottom: 8px;
    font: 600 11px ui-monospace, monospace;
    color: var(--muted);
    pointer-events: none;
  }
  .controls-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 10px; }
  .ctrl {
    position: relative;
    min-height: 54px;
    border-radius: 6px;
    background: var(--well);
    border: 1px solid var(--border);
    overflow: hidden;
    touch-action: none;
    user-select: none;
  }
  .ctrl-fill {
    position: absolute;
    inset: 0 auto 0 0;
    background: linear-gradient(90deg, rgba(56, 189, 248, 0.24), rgba(167, 139, 250, 0.34));
    border-right: 2px solid var(--accent);
    pointer-events: none;
  }
  .ctrl-inner {
    position: relative;
    z-index: 1;
    display: flex;
    justify-content: space-between;
    align-items: center;
    height: 100%;
    min-height: 54px;
    padding: 0 12px;
    gap: 8px;
  }
  .ctrl-name { font-size: 13px; font-weight: 600; }
  .ctrl-val { font: 600 12px ui-monospace, monospace; color: var(--accent); }
  .toggle-btn {
    width: 100%;
    min-height: 54px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--well);
    color: var(--text);
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0 12px;
    font: 600 13px system-ui, sans-serif;
    cursor: pointer;
  }
  .toggle-btn.on { border-color: var(--accent); background: rgba(56, 189, 248, 0.16); }
  .meter-bar { height: 6px; background: var(--well); border-radius: 3px; overflow: hidden; border: 1px solid var(--border); }
  .meter-fill { height: 100%; width: 0%; background: linear-gradient(90deg, var(--live), var(--warn), var(--err)); transition: width 40ms linear; }
  .hint { color: var(--muted); font-size: 12px; margin: 0; }
</style>
</head>
<body>
  <header>
    <span class="wordmark">MANIFOLD REMOTE</span>
    <span class="title" id="devName">${safeName}</span>
    <span class="spacer"></span>
    <select class="qual" id="qualitySelect" aria-label="DSP Quality Mode">
      <option value="auto">Quality: Auto</option>
      <option value="studio">Quality: Studio</option>
      <option value="live">Quality: Live</option>
      <option value="eco">Quality: Eco</option>
    </select>
    <span class="pill" id="connPill"><span class="dot"></span><span id="connText">Connecting</span></span>
  </header>
  <main>
    <section class="card" id="xyCard">
      <div class="card-head">
        <span class="card-title">XY Stage Pad</span>
        <span class="spacer"></span>
        <label style="font-size:11px;color:var(--muted)">X <select class="qual" id="xySelectX"></select></label>
        <label style="font-size:11px;color:var(--muted)">Y <select class="qual" id="xySelectY"></select></label>
      </div>
      <div class="xy-wrap" id="xyPad">
        <div class="xy-grid-x"></div>
        <div class="xy-grid-y"></div>
        <div class="xy-puck" id="xyPuck" style="left:50%;top:50%"></div>
        <div class="xy-readout" id="xyReadout">X: — · Y: —</div>
      </div>
      <div class="meter-bar" title="Live output meter"><div class="meter-fill" id="meterFill"></div></div>
    </section>
    <section class="card">
      <div class="card-head">
        <span class="card-title">Controls</span>
        <span class="spacer"></span>
        <span class="hint" id="paramCount">0 controls</span>
      </div>
      <div class="controls-grid" id="controlsGrid"></div>
    </section>
  </main>
<script>
(() => {
  const connPill = document.getElementById('connPill');
  const connText = document.getElementById('connText');
  const devNameEl = document.getElementById('devName');
  const grid = document.getElementById('controlsGrid');
  const countEl = document.getElementById('paramCount');
  const xyPad = document.getElementById('xyPad');
  const xyPuck = document.getElementById('xyPuck');
  const xyReadout = document.getElementById('xyReadout');
  const xySelectX = document.getElementById('xySelectX');
  const xySelectY = document.getElementById('xySelectY');
  const qualitySelect = document.getElementById('qualitySelect');
  const meterFill = document.getElementById('meterFill');

  let ws = null;
  let controls = [];
  const byPath = new Map();
  const values = new Map();
  const painters = new Map();
  let xPath = '';
  let yPath = '';

  const fmt = (ctrl, v) => {
    if (ctrl.choices && ctrl.choices.length) {
      const idx = Math.max(0, Math.min(ctrl.choices.length - 1, Math.round(v)));
      return ctrl.choices[idx];
    }
    if (ctrl.discrete) return String(Math.round(v));
    const n = Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2);
    return ctrl.unit ? n + ' ' + ctrl.unit : n;
  };

  const send = (obj) => {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(obj));
    }
  };

  const paintXY = () => {
    const cx = byPath.get(xPath);
    const cy = byPath.get(yPath);
    if (!cx && !cy) {
      xyReadout.textContent = 'No continuous controls mapped';
      return;
    }
    const nx = cx ? Math.max(0, Math.min(1, ((values.get(xPath) ?? cx.default) - cx.min) / Math.max(1e-9, cx.max - cx.min))) : 0.5;
    const ny = cy ? Math.max(0, Math.min(1, ((values.get(yPath) ?? cy.default) - cy.min) / Math.max(1e-9, cy.max - cy.min))) : 0.5;
    xyPuck.style.left = (nx * 100).toFixed(1) + '%';
    xyPuck.style.top = ((1 - ny) * 100).toFixed(1) + '%';
    const xTxt = cx ? cx.label + ': ' + fmt(cx, values.get(xPath) ?? cx.default) : '—';
    const yTxt = cy ? cy.label + ': ' + fmt(cy, values.get(yPath) ?? cy.default) : '—';
    xyReadout.textContent = xTxt + ' · ' + yTxt;
  };

  const applyLocal = (path, value) => {
    values.set(path, value);
    painters.get(path)?.(value);
    if (path === xPath || path === yPath) paintXY();
  };

  const renderControls = () => {
    grid.replaceChildren();
    painters.clear();
    countEl.textContent = controls.length + (controls.length === 1 ? ' control' : ' controls');

    xySelectX.replaceChildren();
    xySelectY.replaceChildren();
    for (const ctrl of controls) {
      for (const sel of [xySelectX, xySelectY]) {
        const opt = document.createElement('option');
        opt.value = ctrl.path;
        opt.textContent = ctrl.label;
        sel.append(opt);
      }
    }
    if (!byPath.has(xPath)) xPath = controls[0]?.path ?? '';
    if (!byPath.has(yPath)) yPath = controls[1]?.path ?? controls[0]?.path ?? '';
    xySelectX.value = xPath;
    xySelectY.value = yPath;

    for (const ctrl of controls) {
      const curVal = values.has(ctrl.path) ? values.get(ctrl.path) : ctrl.default;
      values.set(ctrl.path, curVal);

      if (ctrl.discrete && ctrl.max - ctrl.min <= 1) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'toggle-btn';
        const nm = document.createElement('span');
        nm.textContent = ctrl.label;
        const st = document.createElement('span');
        st.className = 'ctrl-val';
        btn.append(nm, st);
        const paint = (v) => {
          const on = Math.round(v) >= ctrl.max;
          btn.classList.toggle('on', on);
          st.textContent = ctrl.choices ? fmt(ctrl, v) : (on ? 'ON' : 'OFF');
        };
        paint(curVal);
        painters.set(ctrl.path, paint);
        btn.addEventListener('click', () => {
          const next = Math.round(values.get(ctrl.path) ?? ctrl.default) >= ctrl.max ? ctrl.min : ctrl.max;
          applyLocal(ctrl.path, next);
          send({ kind: 'gesture-begin', path: ctrl.path });
          send({ kind: 'parameter', path: ctrl.path, value: next });
          send({ kind: 'gesture-end', path: ctrl.path });
        });
        grid.append(btn);
        continue;
      }

      const slot = document.createElement('div');
      slot.className = 'ctrl';
      const fill = document.createElement('div');
      fill.className = 'ctrl-fill';
      const inner = document.createElement('div');
      inner.className = 'ctrl-inner';
      const nm = document.createElement('span');
      nm.className = 'ctrl-name';
      nm.textContent = ctrl.label;
      const valEl = document.createElement('span');
      valEl.className = 'ctrl-val';
      inner.append(nm, valEl);
      slot.append(fill, inner);
      grid.append(slot);

      const paint = (v) => {
        const t = Math.max(0, Math.min(1, (v - ctrl.min) / Math.max(1e-9, ctrl.max - ctrl.min)));
        fill.style.width = (t * 100).toFixed(1) + '%';
        valEl.textContent = fmt(ctrl, v);
      };
      paint(curVal);
      painters.set(ctrl.path, paint);

      const setFromPointer = (ev) => {
        const r = slot.getBoundingClientRect();
        const t = Math.max(0, Math.min(1, (ev.clientX - r.left) / Math.max(1, r.width)));
        let v = ctrl.min + t * (ctrl.max - ctrl.min);
        if (ctrl.discrete) v = Math.round(v);
        applyLocal(ctrl.path, v);
        send({ kind: 'parameter', path: ctrl.path, value: v, normalized: t });
      };
      slot.addEventListener('pointerdown', (ev) => {
        slot.setPointerCapture(ev.pointerId);
        send({ kind: 'gesture-begin', path: ctrl.path });
        setFromPointer(ev);
      });
      slot.addEventListener('pointermove', (ev) => {
        if (ev.buttons & 1 || ev.pointerType === 'touch') setFromPointer(ev);
      });
      const endDrag = () => send({ kind: 'gesture-end', path: ctrl.path });
      slot.addEventListener('pointerup', endDrag);
      slot.addEventListener('pointercancel', endDrag);
    }
    paintXY();
  };

  xySelectX.addEventListener('change', () => { xPath = xySelectX.value; paintXY(); });
  xySelectY.addEventListener('change', () => { yPath = xySelectY.value; paintXY(); });
  qualitySelect.addEventListener('change', () => {
    send({ kind: 'quality.setMode', mode: qualitySelect.value });
  });

  const driveXY = (ev) => {
    const r = xyPad.getBoundingClientRect();
    const nx = Math.max(0, Math.min(1, (ev.clientX - r.left) / Math.max(1, r.width)));
    const ny = Math.max(0, Math.min(1, 1 - (ev.clientY - r.top) / Math.max(1, r.height)));
    const cx = byPath.get(xPath);
    const cy = byPath.get(yPath);
    const xv = cx ? (cx.discrete ? Math.round(cx.min + nx * (cx.max - cx.min)) : cx.min + nx * (cx.max - cx.min)) : nx;
    const yv = cy ? (cy.discrete ? Math.round(cy.min + ny * (cy.max - cy.min)) : cy.min + ny * (cy.max - cy.min)) : ny;
    if (cx) applyLocal(xPath, xv);
    if (cy) applyLocal(yPath, yv);
    send({ kind: 'xy', xPath, yPath, x: xv, y: yv, nx, ny });
  };
  let xyActive = false;
  xyPad.addEventListener('pointerdown', (ev) => {
    xyActive = true;
    xyPad.setPointerCapture(ev.pointerId);
    if (xPath) send({ kind: 'gesture-begin', path: xPath });
    if (yPath && yPath !== xPath) send({ kind: 'gesture-begin', path: yPath });
    driveXY(ev);
  });
  xyPad.addEventListener('pointermove', (ev) => { if (xyActive) driveXY(ev); });
  const endXY = () => {
    if (!xyActive) return;
    xyActive = false;
    if (xPath) send({ kind: 'gesture-end', path: xPath });
    if (yPath && yPath !== xPath) send({ kind: 'gesture-end', path: yPath });
  };
  xyPad.addEventListener('pointerup', endXY);
  xyPad.addEventListener('pointercancel', endXY);

  function connect() {
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    connPill.className = 'pill';
    connText.textContent = 'Connecting';
    ws = new WebSocket(proto + '//' + location.host + '/__manifold/ws?role=remote');
    ws.onopen = () => {
      connPill.className = 'pill live';
      connText.textContent = 'Connected';
      send({ kind: 'hello', role: 'remote' });
    };
    ws.onmessage = (ev) => {
      let msg;
      try { msg = JSON.parse(ev.data); } catch { return; }
      if (msg.kind === 'snapshot') {
        if (msg.name) devNameEl.textContent = msg.name;
        controls = Array.isArray(msg.controls) ? msg.controls : [];
        byPath.clear();
        for (const c of controls) byPath.set(c.path, c);
        if (msg.values && typeof msg.values === 'object') {
          for (const [k, v] of Object.entries(msg.values)) {
            const p = k.startsWith('/') ? k : '/' + k;
            if (typeof v === 'number' && Number.isFinite(v)) values.set(p, v);
          }
        }
        renderControls();
      } else if (msg.kind === 'parameter' && typeof msg.path === 'string' && typeof msg.value === 'number') {
        applyLocal(msg.path, msg.value);
      } else if (msg.kind === 'meters') {
        const level = typeof msg.peak === 'number' ? msg.peak : Array.isArray(msg.values) ? Math.max(...msg.values.map(Math.abs), 0) : 0;
        meterFill.style.width = (Math.max(0, Math.min(1, level)) * 100).toFixed(1) + '%';
      }
    };
    ws.onclose = () => {
      connPill.className = 'pill err';
      connText.textContent = 'Reconnecting';
      setTimeout(connect, 1200);
    };
    ws.onerror = () => {
      try { ws.close(); } catch {}
    };
  }
  connect();
})();
</script>
</body>
</html>`;
}

// ---------------------------------------------------------------------------
// Main bridge factory
// ---------------------------------------------------------------------------

function readJsonBody(req) {
  return new Promise((resolveBody, rejectBody) => {
    const chunks = [];
    let total = 0;
    req.on('data', (chunk) => {
      total += chunk.length;
      if (total > MAX_HTTP_BODY_BYTES) {
        rejectBody(new Error('Request body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      if (chunks.length === 0) {
        resolveBody({});
        return;
      }
      try {
        const parsed = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
          rejectBody(new Error('Expected JSON object body'));
          return;
        }
        resolveBody(parsed);
      } catch (err) {
        rejectBody(err);
      }
    });
    req.on('error', rejectBody);
  });
}

function sendJson(res, statusCode, payload, req) {
  const body = JSON.stringify(payload);
  const headers = {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    'Content-Length': Buffer.byteLength(body),
  };
  if (req?.headers?.origin && isLoopbackOrigin(req.headers.origin)) {
    headers['Access-Control-Allow-Origin'] = req.headers.origin;
  }
  res.writeHead(statusCode, headers);
  res.end(body);
}

/**
 * Create an opt-in local OSC / OSCQuery / Remote Touch WebSocket bridge attached to an HTTP server.
 * Strictly OFF by default: binds zero extra sockets until configured via `POST /__manifold/network/configure`.
 */
export function createPreviewNetworkBridge({ server, getDeviceMetadata } = {}) {
  if (!server || typeof server.on !== 'function') {
    throw new TypeError('createPreviewNetworkBridge requires an http.Server instance');
  }

  let closed = false;
  let oscEnabled = false;
  let oscPort = 0;
  let oscSocket = null;
  let oscFeedbackSocket = null;
  let oscFeedbackTarget = null;

  let oscQueryEnabled = false;
  let oscQueryServer = null;
  let oscQueryPort = 0;
  let oscQueryDedicated = false;

  let remoteUiEnabled = false;
  let remoteBindAddr = '127.0.0.1';
  let remoteServer = null;
  let remoteUiPort = 0;

  let lastError = null;
  let overrideDeviceName = null;
  let overrideControls = null;

  const liveValues = new Map();
  const wsClients = new Set();

  function getDeviceInfo() {
    let meta = null;
    if (typeof getDeviceMetadata === 'function') {
      try {
        meta = getDeviceMetadata() ?? null;
      } catch {}
    }
    const name = overrideDeviceName ?? meta?.name ?? 'Manifold Preview';
    const controls = normalizeControlsList(overrideControls ?? meta?.controls ?? []);
    for (const ctrl of controls) {
      if (!liveValues.has(ctrl.path)) {
        liveValues.set(ctrl.path, ctrl.value);
      }
    }
    return { name, controls };
  }

  function findControl(pathOrName) {
    if (typeof pathOrName !== 'string' || !pathOrName) return null;
    const targetPath = pathOrName.startsWith('/') ? pathOrName : `/${pathOrName}`;
    const { controls } = getDeviceInfo();
    return controls.find((c) => c.path === targetPath) ?? null;
  }

  function getPreviewPort() {
    try {
      const addr = server.address();
      return addr && typeof addr === 'object' ? addr.port : 0;
    } catch {
      return 0;
    }
  }

  function countRemoteClients() {
    let count = 0;
    for (const client of wsClients) {
      if (!client.closed && client.role !== 'host') count++;
    }
    return count;
  }

  function isActive() {
    return oscEnabled || oscQueryEnabled || remoteUiEnabled;
  }

  function getStatus() {
    const { controls } = getDeviceInfo();
    const previewPort = getPreviewPort();
    const oscQueryUrl = !oscQueryEnabled
      ? null
      : oscQueryDedicated && oscQueryPort > 0
        ? `http://127.0.0.1:${oscQueryPort}`
        : previewPort > 0
          ? `http://127.0.0.1:${previewPort}/__manifold/oscquery`
          : '/__manifold/oscquery';

    let remoteUiUrl = null;
    let remoteWsUrl = null;
    let effectiveRemotePort = 0;
    if (remoteUiEnabled) {
      if (remoteServer && remoteUiPort > 0) {
        const displayHost =
          remoteBindAddr === '0.0.0.0' || remoteBindAddr === '::' ? pickLanIpv4() : remoteBindAddr;
        effectiveRemotePort = remoteUiPort;
        remoteUiUrl = `http://${displayHost}:${remoteUiPort}/__manifold/remote`;
        remoteWsUrl = `ws://${displayHost}:${remoteUiPort}/__manifold/ws`;
      } else if (previewPort > 0) {
        effectiveRemotePort = previewPort;
        remoteUiUrl = `http://127.0.0.1:${previewPort}/__manifold/remote`;
        remoteWsUrl = `ws://127.0.0.1:${previewPort}/__manifold/ws`;
      }
    }

    return {
      active: isActive(),
      oscEnabled,
      oscPort: oscEnabled ? oscPort : 0,
      oscQueryEnabled,
      oscQueryUrl,
      oscFeedbackTarget: oscFeedbackTarget ? oscFeedbackTarget.text : null,
      remoteUiEnabled,
      remoteUiPort: effectiveRemotePort,
      remoteBindAddr,
      remoteUiUrl,
      remoteWsUrl,
      remoteClients: countRemoteClients(),
      paramCount: controls.length,
      error: lastError,
    };
  }

  function buildSnapshotPayload() {
    const { name, controls } = getDeviceInfo();
    const valuesObj = {};
    for (const ctrl of controls) {
      valuesObj[ctrl.path] = liveValues.has(ctrl.path) ? liveValues.get(ctrl.path) : ctrl.value;
    }
    return {
      kind: 'snapshot',
      name,
      controls,
      values: valuesObj,
      status: getStatus(),
    };
  }

  function broadcastWs(payload, { exclude = null, roleFilter = null } = {}) {
    const text = JSON.stringify(payload);
    for (const client of [...wsClients]) {
      if (client === exclude || client.closed) continue;
      if (roleFilter && client.role !== roleFilter) continue;
      client.sendText(text);
    }
  }

  function broadcastStatus() {
    broadcastWs({ kind: 'status', status: getStatus() });
  }

  function sendOscFeedback(path, value, discrete) {
    if (!oscFeedbackTarget) return;
    const sock = oscSocket ?? oscFeedbackSocket;
    if (!sock) return;
    try {
      const arg = discrete && isInt32(value) ? { type: 'i', value } : { type: 'f', value };
      const buf = encodeOscMessage(path, [arg]);
      sock.send(buf, oscFeedbackTarget.port, oscFeedbackTarget.host);
    } catch {}
  }

  function applyParameterUpdate(
    pathOrName,
    rawValue,
    normalizedInput,
    source,
    senderClient = null,
  ) {
    const path = pathOrName.startsWith('/') ? pathOrName : `/${pathOrName}`;
    const ctrl = findControl(path);
    let value = Number(rawValue);
    let normalized = Number(normalizedInput);

    if (!Number.isFinite(value)) {
      if (ctrl && Number.isFinite(normalized)) {
        const clampedNorm = Math.max(0, Math.min(1, normalized));
        value = ctrl.min + clampedNorm * (ctrl.max - ctrl.min);
        if (ctrl.discrete) value = Math.round(value);
      } else {
        return;
      }
    }

    if (ctrl) {
      value = Math.max(ctrl.min, Math.min(ctrl.max, value));
      if (ctrl.discrete) value = Math.round(value);
      normalized = (value - ctrl.min) / Math.max(1e-9, ctrl.max - ctrl.min);
    } else if (!Number.isFinite(normalized)) {
      normalized = value;
    }

    liveValues.set(path, value);

    broadcastWs(
      {
        kind: 'parameter',
        path,
        name: path.slice(1),
        value,
        normalized,
        source,
      },
      { exclude: senderClient },
    );

    if (source !== 'osc') {
      sendOscFeedback(path, value, Boolean(ctrl?.discrete));
    }
  }

  function handleWsMessage(client, text) {
    let msg;
    try {
      msg = JSON.parse(text);
    } catch {
      return;
    }
    if (!msg || typeof msg !== 'object') return;

    if (msg.kind === 'hello') {
      if (msg.role === 'host' || msg.role === 'remote') {
        client.role = msg.role;
      }
      if (typeof msg.name === 'string' && msg.name.trim()) {
        overrideDeviceName = msg.name.trim();
      }
      if (msg.controls) {
        overrideControls = normalizeControlsList(msg.controls);
      }
      if (msg.values && typeof msg.values === 'object') {
        for (const [k, v] of Object.entries(msg.values)) {
          if (typeof v === 'number' && Number.isFinite(v)) {
            const p = k.startsWith('/') ? k : `/${k}`;
            liveValues.set(p, v);
          }
        }
      }
      if (client.role === 'host') {
        broadcastWs(buildSnapshotPayload(), { exclude: client, roleFilter: 'remote' });
      } else if (client.role === 'remote') {
        client.sendJson(buildSnapshotPayload());
      }
      broadcastStatus();
      return;
    }

    if (msg.kind === 'request-snapshot') {
      client.sendJson(buildSnapshotPayload());
      return;
    }

    if (msg.kind === 'parameter') {
      const target = typeof msg.path === 'string' ? msg.path : msg.name;
      if (typeof target === 'string' && target.length > 0) {
        applyParameterUpdate(target, msg.value, msg.normalized, client.role, client);
      }
      return;
    }

    if (msg.kind === 'gesture-begin' || msg.kind === 'gesture-end') {
      broadcastWs(msg, { exclude: client });
      return;
    }

    if (msg.kind === 'xy') {
      broadcastWs(msg, { exclude: client });
      if (typeof msg.xPath === 'string' && msg.xPath) {
        applyParameterUpdate(msg.xPath, msg.x, msg.nx, client.role, client);
      }
      if (typeof msg.yPath === 'string' && msg.yPath && msg.yPath !== msg.xPath) {
        applyParameterUpdate(msg.yPath, msg.y, msg.ny, client.role, client);
      }
      return;
    }

    if (msg.kind === 'quality.setMode' && msg.mode !== undefined) {
      broadcastWs(
        { kind: 'quality.setMode', mode: msg.mode, source: client.role },
        { exclude: client },
      );
      return;
    }

    if (msg.kind === 'meters') {
      broadcastWs(msg, { exclude: client });
      return;
    }

    if (msg.kind === 'sync' && msg.values && typeof msg.values === 'object') {
      for (const [k, v] of Object.entries(msg.values)) {
        if (typeof v === 'number' && Number.isFinite(v)) {
          const p = k.startsWith('/') ? k : `/${k}`;
          liveValues.set(p, v);
        }
      }
      broadcastWs(msg, { exclude: client });
    }
  }

  function closeOscSocket() {
    if (oscSocket) {
      try {
        oscSocket.close();
      } catch {}
      oscSocket = null;
    }
    oscPort = 0;
  }

  function closeFeedbackSocket() {
    if (oscFeedbackSocket) {
      try {
        oscFeedbackSocket.close();
      } catch {}
      oscFeedbackSocket = null;
    }
  }

  function closeOscQueryServer() {
    if (oscQueryServer) {
      try {
        oscQueryServer.closeAllConnections?.();
      } catch {}
      try {
        oscQueryServer.close();
      } catch {}
      oscQueryServer = null;
    }
    oscQueryPort = 0;
    oscQueryDedicated = false;
  }

  function closeRemoteServer() {
    if (remoteServer) {
      try {
        remoteServer.closeAllConnections?.();
      } catch {}
      try {
        remoteServer.close();
      } catch {}
      remoteServer = null;
    }
    remoteUiPort = 0;
  }

  function closeAllWsClients(filter = null) {
    for (const client of [...wsClients]) {
      if (filter && !filter(client)) continue;
      client.close(1001);
      wsClients.delete(client);
    }
  }

  async function bindOscSocket(requestedPort, bindHost) {
    closeOscSocket();
    const sock = createSocket('udp4');
    await new Promise((resolveBind, rejectBind) => {
      const onErr = (err) => {
        sock.removeListener('listening', onListen);
        try {
          sock.close();
        } catch {}
        rejectBind(err);
      };
      const onListen = () => {
        sock.removeListener('error', onErr);
        resolveBind();
      };
      sock.once('error', onErr);
      sock.once('listening', onListen);
      sock.bind(requestedPort, bindHost);
    });

    sock.on('error', (err) => {
      lastError = err?.message ?? String(err);
    });
    sock.on('message', (msgBuf) => {
      try {
        const packet = decodeOscPacket(msgBuf);
        const messages = flattenOscMessages(packet);
        for (const m of messages) {
          if (!m.args.length) continue;
          const first = m.args[0];
          const num =
            typeof first === 'number' ? first : typeof first === 'boolean' ? (first ? 1 : 0) : NaN;
          if (Number.isFinite(num)) {
            applyParameterUpdate(m.address, num, undefined, 'osc', null);
          }
        }
      } catch {}
    });

    oscSocket = sock;
    oscPort = sock.address().port;
  }

  function handleOscQueryHttp(req, res, subPath, query) {
    if (!oscQueryEnabled) {
      sendJson(res, 403, { error: 'OSCQuery is disabled' }, req);
      return;
    }
    const { name, controls } = getDeviceInfo();
    const doc = buildOscQueryDocument({
      name,
      controls,
      values: liveValues,
      oscIp: '127.0.0.1',
      oscPort: oscEnabled ? oscPort : 0,
    });
    const resolved = resolveOscQueryRequest(doc, subPath, query);
    if (resolved == null) {
      sendJson(res, 404, { error: 'OSCQuery path not found' }, req);
      return;
    }
    sendJson(res, 200, resolved, req);
  }

  async function bindOscQueryServer(requestedPort) {
    closeOscQueryServer();
    const srv = createServer((req, res) => {
      const rawUrl = req.url || '/';
      const qIdx = rawUrl.indexOf('?');
      const pathPart = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
      const queryPart = qIdx >= 0 ? rawUrl.slice(qIdx + 1) : '';
      handleOscQueryHttp(req, res, pathPart, queryPart);
    });
    await new Promise((resolveListen, rejectListen) => {
      srv.once('error', rejectListen);
      srv.listen(requestedPort, '127.0.0.1', () => {
        srv.removeListener('error', rejectListen);
        resolveListen();
      });
    });
    oscQueryServer = srv;
    oscQueryPort = srv.address().port;
    oscQueryDedicated = true;
  }

  function handleUpgrade(req, socket, head) {
    if (closed) {
      socket.write('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    let parsed;
    try {
      parsed = new URL(req.url || '/', 'http://127.0.0.1');
    } catch {
      socket.write('HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    if (parsed.pathname !== '/__manifold/ws') {
      socket.write('HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    if (!isActive()) {
      socket.write('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }

    const roleParam = parsed.searchParams.get('role');
    const isLocalPeer = isLoopbackAddress(socket.remoteAddress);
    const role = roleParam === 'host' ? 'host' : roleParam === 'remote' ? 'remote' : 'client';

    if ((role === 'remote' || !isLocalPeer) && !remoteUiEnabled) {
      socket.write('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    if (wsClients.size >= MAX_WS_CLIENTS) {
      socket.write('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }

    const key = req.headers['sec-websocket-key'];
    const upgradeHeader = String(req.headers.upgrade ?? '').toLowerCase();
    if (!key || upgradeHeader !== 'websocket') {
      socket.write('HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }

    const accept = createHash('sha1').update(`${key}${WS_MAGIC}`).digest('base64');
    socket.write(
      [
        'HTTP/1.1 101 Switching Protocols',
        'Upgrade: websocket',
        'Connection: Upgrade',
        `Sec-WebSocket-Accept: ${accept}`,
        '',
        '',
      ].join('\r\n'),
    );

    const client = createWsClient(socket, {
      role,
      onText: handleWsMessage,
      onClose: (c) => {
        if (wsClients.delete(c)) {
          broadcastStatus();
        }
      },
    });
    wsClients.add(client);

    if (head && head.length > 0) {
      client._feed(head);
    }
    if (role === 'remote') {
      client.sendJson(buildSnapshotPayload());
      broadcastStatus();
    }
  }

  async function bindRemoteServer(requestedPort, bindHost) {
    closeRemoteServer();
    const srv = createServer((req, res) => {
      const rawUrl = req.url || '/';
      const pathPart = rawUrl.split('?')[0];
      if (!remoteUiEnabled) {
        sendJson(res, 403, { error: 'Remote Touch UI is disabled' }, req);
        return;
      }
      if (pathPart === '/' || pathPart === '/__manifold/remote') {
        const { name } = getDeviceInfo();
        const html = renderRemoteTouchHtml(name);
        res.writeHead(200, {
          'Content-Type': 'text/html; charset=utf-8',
          'Cache-Control': 'no-store',
          'Content-Length': Buffer.byteLength(html),
        });
        res.end(html);
        return;
      }
      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not Found');
    });
    srv.on('upgrade', handleUpgrade);
    await new Promise((resolveListen, rejectListen) => {
      srv.once('error', rejectListen);
      srv.listen(requestedPort, bindHost, () => {
        srv.removeListener('error', rejectListen);
        resolveListen();
      });
    });
    remoteServer = srv;
    remoteUiPort = srv.address().port;
  }

  async function configure(config = {}) {
    if (closed) {
      throw new Error('Preview network bridge is closed');
    }
    if (!config || typeof config !== 'object' || Array.isArray(config)) {
      throw new TypeError('Network configuration must be an object');
    }

    lastError = null;

    if (typeof config.name === 'string' && config.name.trim()) {
      overrideDeviceName = config.name.trim();
    }
    if (config.controls !== undefined) {
      overrideControls = normalizeControlsList(config.controls);
    }

    if (config.oscFeedbackTarget !== undefined) {
      oscFeedbackTarget = parseHostPortTarget(config.oscFeedbackTarget);
    }

    const hasServiceFlags =
      config.active !== undefined ||
      config.oscEnabled !== undefined ||
      config.oscQueryEnabled !== undefined ||
      config.remoteUiEnabled !== undefined;

    if (!hasServiceFlags) {
      return getStatus();
    }

    const disableAll = config.active === false;
    const nextOscEnabled = disableAll ? false : Boolean(config.oscEnabled);
    const nextOscQueryEnabled = disableAll ? false : Boolean(config.oscQueryEnabled);
    const nextRemoteUiEnabled = disableAll ? false : Boolean(config.remoteUiEnabled);

    const reqOscPort = config.oscPort == null ? 0 : Number(config.oscPort);
    if (!Number.isInteger(reqOscPort) || reqOscPort < 0 || reqOscPort > 65535) {
      throw new RangeError(`Invalid oscPort: ${config.oscPort}`);
    }

    const hasExplicitOscQueryPort =
      config.oscQueryPort !== undefined && config.oscQueryPort !== null;
    const reqOscQueryPort = hasExplicitOscQueryPort ? Number(config.oscQueryPort) : 0;
    if (
      hasExplicitOscQueryPort &&
      (!Number.isInteger(reqOscQueryPort) || reqOscQueryPort < 0 || reqOscQueryPort > 65535)
    ) {
      throw new RangeError(`Invalid oscQueryPort: ${config.oscQueryPort}`);
    }

    const nextBindAddr =
      typeof config.remoteBindAddr === 'string' && config.remoteBindAddr.trim()
        ? config.remoteBindAddr.trim()
        : '127.0.0.1';
    const hasExplicitRemotePort = config.remoteUiPort !== undefined && config.remoteUiPort !== null;
    const reqRemotePort = hasExplicitRemotePort ? Number(config.remoteUiPort) : 0;
    if (
      hasExplicitRemotePort &&
      (!Number.isInteger(reqRemotePort) || reqRemotePort < 0 || reqRemotePort > 65535)
    ) {
      throw new RangeError(`Invalid remoteUiPort: ${config.remoteUiPort}`);
    }

    // 1. Configure UDP OSC listener
    if (nextOscEnabled) {
      const oscBindHost = isLoopbackAddress(nextBindAddr) ? '127.0.0.1' : nextBindAddr;
      const shouldReuse = oscSocket && oscEnabled && reqOscPort > 0 && reqOscPort === oscPort;
      if (!shouldReuse) {
        await bindOscSocket(reqOscPort, oscBindHost);
      }
      oscEnabled = true;
    } else {
      closeOscSocket();
      oscEnabled = false;
    }

    // Optional feedback-only UDP sender when feedback target is set without inbound OSC
    if (oscFeedbackTarget && !oscSocket && (nextOscQueryEnabled || nextRemoteUiEnabled)) {
      if (!oscFeedbackSocket) {
        oscFeedbackSocket = createSocket('udp4');
      }
    } else {
      closeFeedbackSocket();
    }

    // 2. Configure OSCQuery
    if (nextOscQueryEnabled) {
      oscQueryEnabled = true;
      if (hasExplicitOscQueryPort) {
        await bindOscQueryServer(reqOscQueryPort);
      } else {
        closeOscQueryServer();
      }
    } else {
      oscQueryEnabled = false;
      closeOscQueryServer();
    }

    // 3. Configure Remote Touch UI
    remoteBindAddr = nextBindAddr;
    if (nextRemoteUiEnabled) {
      remoteUiEnabled = true;
      const needsSeparateRemoteServer =
        !isLoopbackAddress(remoteBindAddr) ||
        (hasExplicitRemotePort && reqRemotePort !== getPreviewPort());
      if (needsSeparateRemoteServer) {
        await bindRemoteServer(reqRemotePort, remoteBindAddr);
      } else {
        closeRemoteServer();
      }
    } else {
      remoteUiEnabled = false;
      closeRemoteServer();
      closeAllWsClients((c) => c.role === 'remote');
    }

    if (!isActive()) {
      closeAllWsClients();
    } else {
      broadcastStatus();
    }

    return getStatus();
  }

  function handleRequest(req, res) {
    const rawUrl = req.url || '/';
    const qIdx = rawUrl.indexOf('?');
    const rawPath = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
    const query = qIdx >= 0 ? rawUrl.slice(qIdx + 1) : '';

    let urlPath;
    try {
      urlPath = decodeURIComponent(rawPath);
    } catch {
      return false;
    }

    if (urlPath === '/__manifold/network/status') {
      if (!isLoopbackAddress(req.headers.host) || !isLoopbackOrigin(req.headers.origin)) {
        sendJson(res, 403, { error: 'Forbidden' }, req);
        return true;
      }
      if (req.method === 'OPTIONS') {
        res.writeHead(204, {
          ...(req.headers.origin ? { 'Access-Control-Allow-Origin': req.headers.origin } : {}),
          'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
          'Access-Control-Allow-Headers': 'Content-Type',
        });
        res.end();
        return true;
      }
      if (req.method !== 'GET') {
        sendJson(res, 405, { error: 'Method Not Allowed' }, req);
        return true;
      }
      sendJson(res, 200, getStatus(), req);
      return true;
    }

    if (urlPath === '/__manifold/network/configure') {
      if (!isLoopbackAddress(req.headers.host) || !isLoopbackOrigin(req.headers.origin)) {
        sendJson(res, 403, { error: 'Forbidden' }, req);
        return true;
      }
      if (req.method === 'OPTIONS') {
        res.writeHead(204, {
          ...(req.headers.origin ? { 'Access-Control-Allow-Origin': req.headers.origin } : {}),
          'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
          'Access-Control-Allow-Headers': 'Content-Type',
        });
        res.end();
        return true;
      }
      if (req.method !== 'POST') {
        sendJson(res, 405, { error: 'Method Not Allowed' }, req);
        return true;
      }
      readJsonBody(req)
        .then((body) => configure(body))
        .then((status) => sendJson(res, 200, status, req))
        .catch((err) => {
          lastError = err?.message ?? String(err);
          sendJson(res, 400, { ...getStatus(), error: lastError }, req);
        });
      return true;
    }

    if (urlPath === '/__manifold/oscquery' || urlPath.startsWith('/__manifold/oscquery/')) {
      const subPath =
        urlPath === '/__manifold/oscquery' ? '/' : urlPath.slice('/__manifold/oscquery'.length);
      handleOscQueryHttp(req, res, subPath, query);
      return true;
    }

    if (urlPath === '/__manifold/remote' || urlPath === '/__manifold/remote/') {
      if (!remoteUiEnabled) {
        sendJson(res, 403, { error: 'Remote Touch UI is disabled' }, req);
        return true;
      }
      const { name } = getDeviceInfo();
      const html = renderRemoteTouchHtml(name);
      res.writeHead(200, {
        'Content-Type': 'text/html; charset=utf-8',
        'Cache-Control': 'no-store',
        'Content-Length': Buffer.byteLength(html),
      });
      res.end(html);
      return true;
    }

    return false;
  }

  // Attach request interceptor before any existing request listeners so bridge routes
  // never collide with the preview server's static/404 handler.
  const previousRequestListeners = server.listeners('request').slice();
  server.removeAllListeners('request');
  const dispatchRequest = (req, res) => {
    if (handleRequest(req, res)) return;
    if (previousRequestListeners.length === 0) {
      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not Found');
      return;
    }
    for (const fn of previousRequestListeners) {
      fn.call(server, req, res);
    }
  };
  server.on('request', dispatchRequest);
  server.on('upgrade', handleUpgrade);

  function close() {
    if (closed) return;
    closed = true;
    oscEnabled = false;
    oscQueryEnabled = false;
    remoteUiEnabled = false;
    closeOscSocket();
    closeFeedbackSocket();
    closeOscQueryServer();
    closeRemoteServer();
    closeAllWsClients();
    server.removeListener('upgrade', handleUpgrade);
    server.removeListener('request', dispatchRequest);
    for (const fn of previousRequestListeners) {
      server.on('request', fn);
    }
  }

  return {
    getStatus,
    configure,
    handleRequest,
    close,
  };
}
