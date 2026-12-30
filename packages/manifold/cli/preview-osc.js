// Pure-JS OSC 1.0 codec and OSCQuery document builder/resolver for `manifold preview`.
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
  const choiceValues = Array.isArray(raw.choiceValues) ? raw.choiceValues.map(Number) : null;
  const scale = typeof raw.scale === 'string' && raw.scale.trim() ? raw.scale.trim() : null;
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
    ...(scale ? { scale } : {}),
    discrete,
    choices,
    ...(choiceValues ? { choiceValues } : {}),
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

export {
  flattenOscMessages,
  parseHostPortTarget,
  normalizeControlEntry,
  normalizeControlsList,
  buildOscQueryDocument,
  resolveOscQueryRequest,
};
