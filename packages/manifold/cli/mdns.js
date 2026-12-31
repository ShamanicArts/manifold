// Pure-JS MIT RFC 6762 / RFC 6763 mDNS responder (zero external dependencies)
// announcing `_oscjson._tcp.local.` and `_manifold._tcp.local.` for `manifold hub`.

import { createSocket } from 'node:dgram';
import { hostname } from 'node:os';

export const MDNS_MULTICAST_V4 = '224.0.0.251';
export const MDNS_PORT = 5353;

const DNS_TYPE_A = 1;
const DNS_TYPE_PTR = 12;
const DNS_TYPE_TXT = 16;
const DNS_TYPE_SRV = 33;
const DNS_TYPE_ANY = 255;
const DNS_CLASS_IN = 1;
const DNS_CACHE_FLUSH = 0x8000;

function encodeDnsName(name) {
  const parts = String(name ?? '')
    .replace(/\.+$/, '')
    .split('.')
    .filter(Boolean);
  const chunks = [];
  for (const label of parts) {
    const buf = Buffer.from(label, 'utf8').subarray(0, 63);
    chunks.push(Buffer.from([buf.length]), buf);
  }
  chunks.push(Buffer.from([0]));
  return Buffer.concat(chunks);
}

function encodeRr(name, rrType, classBits, ttl, rdata) {
  const nameBuf = encodeDnsName(name);
  const meta = Buffer.alloc(10);
  meta.writeUInt16BE(rrType, 0);
  meta.writeUInt16BE(classBits, 2);
  meta.writeUInt32BE(ttl >>> 0, 4);
  meta.writeUInt16BE(rdata.length, 8);
  return Buffer.concat([nameBuf, meta, rdata]);
}

function parseIpv4Bytes(ip) {
  const parts = String(ip ?? '')
    .trim()
    .split('.')
    .map((p) => Number(p));
  if (parts.length !== 4 || parts.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) {
    return Buffer.from([127, 0, 0, 1]);
  }
  return Buffer.from(parts);
}

/** Encode an RFC 6762 unsolicited DNS-SD response packet (`ttl = 0` for goodbye). */
export function encodeMdnsResponse(services, ttl = 120) {
  const records = [];
  let anCount = 0;

  for (const svc of services) {
    const svcFqdn = `${String(svc.serviceType).replace(/\.+$/, '')}.local`;
    const instFqdn = `${svc.instanceName}.${svcFqdn}`;
    const hostLabel =
      String(svc.hostLabel || hostname() || 'manifold')
        .replace(/\.local\.?$/i, '')
        .replace(/[^A-Za-z0-9-]+/g, '-')
        .replace(/^-+|-+$/g, '') || 'manifold';
    const hostFqdn = `${hostLabel}.local`;

    records.push(encodeRr(svcFqdn, DNS_TYPE_PTR, DNS_CLASS_IN, ttl, encodeDnsName(instFqdn)));
    anCount += 1;

    const srvHead = Buffer.alloc(6);
    srvHead.writeUInt16BE(0, 0);
    srvHead.writeUInt16BE(0, 2);
    srvHead.writeUInt16BE(svc.port & 0xffff, 4);
    records.push(
      encodeRr(
        instFqdn,
        DNS_TYPE_SRV,
        DNS_CLASS_IN | DNS_CACHE_FLUSH,
        ttl,
        Buffer.concat([srvHead, encodeDnsName(hostFqdn)]),
      ),
    );
    anCount += 1;

    const txtEntries = Array.isArray(svc.txt) && svc.txt.length ? svc.txt : [''];
    const txtParts = txtEntries.map((entry) => {
      const b = Buffer.from(String(entry), 'utf8').subarray(0, 255);
      return Buffer.concat([Buffer.from([b.length]), b]);
    });
    records.push(
      encodeRr(
        instFqdn,
        DNS_TYPE_TXT,
        DNS_CLASS_IN | DNS_CACHE_FLUSH,
        ttl,
        Buffer.concat(txtParts),
      ),
    );
    anCount += 1;

    records.push(
      encodeRr(hostFqdn, DNS_TYPE_A, DNS_CLASS_IN | DNS_CACHE_FLUSH, ttl, parseIpv4Bytes(svc.ipv4)),
    );
    anCount += 1;
  }

  const header = Buffer.alloc(12);
  header.writeUInt16BE(0, 0);
  header.writeUInt16BE(0x8400, 2); // QR=1, AA=1
  header.writeUInt16BE(0, 4);
  header.writeUInt16BE(anCount, 6);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(0, 10);
  return Buffer.concat([header, ...records]);
}

function readDnsName(buf, start) {
  const labels = [];
  let pos = start;
  let jumped = false;
  let endPos = start;
  let hops = 0;

  while (pos < buf.length && hops < 64) {
    hops += 1;
    const len = buf[pos];
    if (len === 0) {
      if (!jumped) endPos = pos + 1;
      return { name: labels.join('.').toLowerCase(), next: endPos };
    }
    if ((len & 0xc0) === 0xc0) {
      if (pos + 1 >= buf.length) return null;
      const ptr = ((len & 0x3f) << 8) | buf[pos + 1];
      if (!jumped) {
        endPos = pos + 2;
        jumped = true;
      }
      pos = ptr;
      continue;
    }
    const next = pos + 1 + len;
    if (next > buf.length) return null;
    labels.push(buf.toString('utf8', pos + 1, next));
    pos = next;
  }
  return null;
}

export function parseMdnsQuestions(buf) {
  if (!Buffer.isBuffer(buf) || buf.length < 12) return [];
  const flags = buf.readUInt16BE(2);
  if ((flags & 0x8000) !== 0) return [];
  const qdCount = Math.min(32, buf.readUInt16BE(4));
  let pos = 12;
  const out = [];
  for (let i = 0; i < qdCount; i++) {
    const parsed = readDnsName(buf, pos);
    if (!parsed || parsed.next + 4 > buf.length) break;
    const qtype = buf.readUInt16BE(parsed.next);
    out.push({ name: parsed.name, qtype });
    pos = parsed.next + 4;
  }
  return out;
}

/**
 * Start a best-effort RFC 6762 mDNS responder for `services`.
 * Never throws if UDP multicast port 5353 is unavailable in a restricted sandbox.
 */
export async function startMdnsResponder(services) {
  if (!Array.isArray(services) || services.length === 0) {
    return { active: false, close: async () => {} };
  }
  const announcePkt = encodeMdnsResponse(services, 120);
  const goodbyePkt = encodeMdnsResponse(services, 0);
  const targets = new Set(['_services._dns-sd._udp.local']);
  for (const svc of services) {
    const st = `${String(svc.serviceType).replace(/\.+$/, '')}.local`.toLowerCase();
    targets.add(st);
    targets.add(`${svc.instanceName}.${st}`.toLowerCase());
    const hostLabel =
      String(svc.hostLabel || hostname() || 'manifold')
        .replace(/\.local\.?$/i, '')
        .replace(/[^A-Za-z0-9-]+/g, '-')
        .replace(/^-+|-+$/g, '') || 'manifold';
    targets.add(`${hostLabel}.local`.toLowerCase());
  }

  let socket = null;
  try {
    socket = createSocket({ type: 'udp4', reuseAddr: true });
    socket.on('error', () => {});
    await new Promise((resolveBind, rejectBind) => {
      socket.once('error', rejectBind);
      socket.bind(MDNS_PORT, '0.0.0.0', () => {
        socket.removeListener('error', rejectBind);
        resolveBind();
      });
    });
    try {
      socket.addMembership(MDNS_MULTICAST_V4);
      socket.setMulticastLoopback(true);
    } catch {}
  } catch {
    if (socket) {
      try {
        socket.close();
      } catch {}
      socket = null;
    }
    return { active: false, close: async () => {} };
  }

  const sendAnnounce = () => {
    try {
      socket?.send(announcePkt, MDNS_PORT, MDNS_MULTICAST_V4);
    } catch {}
  };

  socket.on('message', (msg) => {
    const qs = parseMdnsQuestions(msg);
    const matched = qs.some(
      (q) =>
        (q.qtype === DNS_TYPE_PTR ||
          q.qtype === DNS_TYPE_SRV ||
          q.qtype === DNS_TYPE_TXT ||
          q.qtype === DNS_TYPE_A ||
          q.qtype === DNS_TYPE_ANY) &&
        targets.has(q.name),
    );
    if (matched) sendAnnounce();
  });

  sendAnnounce();
  const reannounceTimer = setTimeout(sendAnnounce, 1_000);
  reannounceTimer.unref?.();

  let closed = false;
  return {
    active: true,
    async close() {
      if (closed) return;
      closed = true;
      clearTimeout(reannounceTimer);
      if (socket) {
        await new Promise((resolveClose) => {
          try {
            socket.send(goodbyePkt, MDNS_PORT, MDNS_MULTICAST_V4, () => {
              try {
                socket.close(() => resolveClose());
              } catch {
                resolveClose();
              }
            });
          } catch {
            try {
              socket.close(() => resolveClose());
            } catch {
              resolveClose();
            }
          }
        });
        socket = null;
      }
    },
  };
}
