// Standardized dedicated Plugin Settings surface (`Audio / Quality`, `MIDI / MPE`,
// `Remote / OSC / MCP` with pure-JS inline SVG QR code, and `UI / Workflow`).
// Zero external dependencies; 28-theme compliant via `--mf-*` CSS tokens.
import { applyTheme, listThemes } from './theme.js';

// ---------------------------------------------------------------------------
// Minimal pure-JS ISO/IEC 18004 QR Code encoder (Byte mode, ECC Level L, V1-V10)
// Supports URLs up to 271 UTF-8 bytes (LAN/Tailscale URL + 32-char session token).
// ---------------------------------------------------------------------------

const QR_VERSIONS = [
  null,
  { size: 21, totalBytes: 26, dataBytes: 19, ecPerBlock: 7, blocks: [19], align: [] },
  { size: 25, totalBytes: 44, dataBytes: 34, ecPerBlock: 10, blocks: [34], align: [6, 18] },
  { size: 29, totalBytes: 70, dataBytes: 55, ecPerBlock: 15, blocks: [55], align: [6, 22] },
  { size: 33, totalBytes: 100, dataBytes: 80, ecPerBlock: 20, blocks: [80], align: [6, 26] },
  { size: 37, totalBytes: 134, dataBytes: 108, ecPerBlock: 26, blocks: [108], align: [6, 30] },
  { size: 41, totalBytes: 172, dataBytes: 136, ecPerBlock: 18, blocks: [68, 68], align: [6, 34] },
  {
    size: 45,
    totalBytes: 196,
    dataBytes: 156,
    ecPerBlock: 20,
    blocks: [78, 78],
    align: [6, 22, 38],
  },
  {
    size: 49,
    totalBytes: 242,
    dataBytes: 194,
    ecPerBlock: 24,
    blocks: [97, 97],
    align: [6, 24, 42],
  },
  {
    size: 53,
    totalBytes: 292,
    dataBytes: 232,
    ecPerBlock: 30,
    blocks: [116, 116],
    align: [6, 26, 46],
  },
  {
    size: 57,
    totalBytes: 346,
    dataBytes: 274,
    ecPerBlock: 18,
    blocks: [68, 68, 69, 69],
    align: [6, 28, 50],
  },
];

// Version info bits (18-bit BCH) for versions 7..10
const QR_VERSION_INFO = {
  7: 0x07c94,
  8: 0x085bc,
  9: 0x09a99,
  10: 0x0a4d3,
};

// Format info bits (15-bit BCH + XOR 0x5412) for ECC Level L (01) and masks 0..7
const QR_FORMAT_L = [0x77c4, 0x72f3, 0x7daa, 0x789d, 0x662f, 0x6318, 0x6c41, 0x6976];

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
(() => {
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i++) GF_EXP[i] = GF_EXP[i - 255];
})();

function gfMul(a, b) {
  return a === 0 || b === 0 ? 0 : GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGenerator(degree) {
  let poly = [1];
  for (let i = 0; i < degree; i++) {
    const next = new Array(poly.length + 1).fill(0);
    const factor = GF_EXP[i];
    for (let j = 0; j < poly.length; j++) {
      next[j] ^= poly[j];
      next[j + 1] ^= gfMul(poly[j], factor);
    }
    poly = next;
  }
  return poly;
}

function rsRemainder(data, ecCount) {
  const gen = rsGenerator(ecCount);
  const rem = new Uint8Array(ecCount);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i] ^ rem[0];
    for (let j = 0; j < ecCount - 1; j++) {
      rem[j] = rem[j + 1] ^ gfMul(gen[j + 1], factor);
    }
    rem[ecCount - 1] = gfMul(gen[ecCount], factor);
  }
  return rem;
}

export function encodeQrMatrix(text) {
  const utf8 = new TextEncoder().encode(String(text ?? ''));
  let version = 0;
  for (let v = 1; v < QR_VERSIONS.length; v++) {
    const countBits = v < 10 ? 8 : 16;
    const capBits = QR_VERSIONS[v].dataBytes * 8;
    if (4 + countBits + utf8.length * 8 <= capBits) {
      version = v;
      break;
    }
  }
  if (!version) {
    throw new RangeError(`QR payload too long (${utf8.length} bytes, max 271)`);
  }
  const spec = QR_VERSIONS[version];
  const bits = [];
  const pushBits = (val, len) => {
    for (let i = len - 1; i >= 0; i--) bits.push((val >> i) & 1);
  };

  pushBits(0b0100, 4); // Byte mode
  pushBits(utf8.length, version < 10 ? 8 : 16);
  for (const b of utf8) pushBits(b, 8);

  const maxBits = spec.dataBytes * 8;
  pushBits(0, Math.min(4, maxBits - bits.length));
  while (bits.length % 8 !== 0) bits.push(0);

  const dataBytes = new Uint8Array(spec.dataBytes);
  for (let i = 0; i < bits.length / 8; i++) {
    let byte = 0;
    for (let b = 0; b < 8; b++) byte = (byte << 1) | bits[i * 8 + b];
    dataBytes[i] = byte;
  }
  let padIdx = 0;
  const padWords = [0xec, 0x11];
  for (let i = bits.length / 8; i < spec.dataBytes; i++) {
    dataBytes[i] = padWords[padIdx++ & 1];
  }

  // Split into RS blocks and interleave data + EC codewords.
  const dataBlocks = [];
  const ecBlocks = [];
  let cursor = 0;
  for (const len of spec.blocks) {
    const slice = dataBytes.subarray(cursor, cursor + len);
    cursor += len;
    dataBlocks.push(slice);
    ecBlocks.push(rsRemainder(slice, spec.ecPerBlock));
  }
  const codewords = [];
  const maxDataLen = Math.max(...spec.blocks);
  for (let i = 0; i < maxDataLen; i++) {
    for (const blk of dataBlocks) {
      if (i < blk.length) codewords.push(blk[i]);
    }
  }
  for (let i = 0; i < spec.ecPerBlock; i++) {
    for (const ec of ecBlocks) {
      codewords.push(ec[i]);
    }
  }

  const size = spec.size;
  const grid = Array.from({ length: size }, () => new Uint8Array(size));
  const reserved = Array.from({ length: size }, () => new Uint8Array(size));

  const setFn = (r, c, dark) => {
    if (r < 0 || c < 0 || r >= size || c >= size) return;
    grid[r][c] = dark ? 1 : 0;
    reserved[r][c] = 1;
  };

  const drawFinder = (r0, c0) => {
    for (let dr = -1; dr <= 7; dr++) {
      for (let dc = -1; dc <= 7; dc++) {
        const r = r0 + dr;
        const c = c0 + dc;
        if (r < 0 || c < 0 || r >= size || c >= size) continue;
        const inOuter = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
        const dark =
          inOuter &&
          (dr === 0 ||
            dr === 6 ||
            dc === 0 ||
            dc === 6 ||
            (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4));
        setFn(r, c, dark);
      }
    }
  };
  drawFinder(0, 0);
  drawFinder(0, size - 7);
  drawFinder(size - 7, 0);

  for (let i = 8; i < size - 8; i++) {
    setFn(6, i, (i & 1) === 0);
    setFn(i, 6, (i & 1) === 0);
  }
  setFn(size - 8, 8, true); // Dark module

  // Alignment patterns
  for (const ar of spec.align) {
    for (const ac of spec.align) {
      if (reserved[ar][ac]) continue;
      for (let dr = -2; dr <= 2; dr++) {
        for (let dc = -2; dc <= 2; dc++) {
          const dark = Math.max(Math.abs(dr), Math.abs(dc)) !== 1;
          setFn(ar + dr, ac + dc, dark);
        }
      }
    }
  }

  // Reserve format info areas
  for (let i = 0; i < 9; i++) {
    if (i !== 6) {
      reserved[8][i] = 1;
      reserved[i][8] = 1;
    }
  }
  for (let i = 0; i < 8; i++) {
    reserved[8][size - 1 - i] = 1;
    reserved[size - 1 - i][8] = 1;
  }

  // Version info (v7..v10)
  if (QR_VERSION_INFO[version] !== undefined) {
    const vBits = QR_VERSION_INFO[version];
    for (let i = 0; i < 18; i++) {
      const dark = ((vBits >> i) & 1) === 1;
      const a = Math.floor(i / 3);
      const b = size - 11 + (i % 3);
      setFn(a, b, dark);
      setFn(b, a, dark);
    }
  }

  // Place codeword bits in zigzag columns
  const bitStream = [];
  for (const cw of codewords) {
    for (let i = 7; i >= 0; i--) bitStream.push((cw >> i) & 1);
  }
  let bitIdx = 0;
  let upward = true;
  for (let col = size - 1; col >= 1; col -= 2) {
    if (col === 6) col = 5;
    for (let step = 0; step < size; step++) {
      const r = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx++) {
        const c = col - dx;
        if (reserved[r][c]) continue;
        grid[r][c] = bitIdx < bitStream.length ? bitStream[bitIdx++] : 0;
      }
    }
    upward = !upward;
  }

  // Choose lowest-penalty mask (0..7)
  const maskFns = [
    (r, c) => (r + c) % 2 === 0,
    (r) => r % 2 === 0,
    (_r, c) => c % 3 === 0,
    (r, c) => (r + c) % 3 === 0,
    (r, c) => (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0,
    (r, c) => ((r * c) % 2) + ((r * c) % 3) === 0,
    (r, c) => (((r * c) % 2) + ((r * c) % 3)) % 2 === 0,
    (r, c) => (((r + c) % 2) + ((r * c) % 3)) % 2 === 0,
  ];

  let bestMask = 0;
  let bestScore = Infinity;
  let bestGrid = null;

  for (let m = 0; m < 8; m++) {
    const fn = maskFns[m];
    const cand = grid.map((row, r) =>
      row.map((val, c) => (reserved[r][c] ? val : val ^ (fn(r, c) ? 1 : 0))),
    );
    const fmt = QR_FORMAT_L[m];
    const fBit = (i) => (fmt >> i) & 1;
    for (let i = 0; i <= 5; i++) cand[8][i] = fBit(14 - i);
    cand[8][7] = fBit(8);
    cand[8][8] = fBit(7);
    cand[7][8] = fBit(6);
    for (let i = 0; i <= 5; i++) cand[5 - i][8] = fBit(5 - i);
    for (let i = 0; i < 8; i++) cand[8][size - 1 - i] = fBit(i);
    for (let i = 0; i < 7; i++) cand[size - 7 + i][8] = fBit(14 - i);

    let score = 0;
    for (let r = 0; r < size; r++) {
      let run = 1;
      for (let c = 1; c < size; c++) {
        if (cand[r][c] === cand[r][c - 1]) {
          run++;
          if (run === 5) score += 3;
          else if (run > 5) score += 1;
        } else {
          run = 1;
        }
      }
    }
    for (let c = 0; c < size; c++) {
      let run = 1;
      for (let r = 1; r < size; r++) {
        if (cand[r][c] === cand[r - 1][c]) {
          run++;
          if (run === 5) score += 3;
          else if (run > 5) score += 1;
        } else {
          run = 1;
        }
      }
    }
    if (score < bestScore) {
      bestScore = score;
      bestMask = m;
      bestGrid = cand;
    }
  }
  return { version, size, mask: bestMask, modules: bestGrid };
}

/**
 * Render a pure, scannable inline SVG QR code string with zero external dependencies.
 */
export function renderQrSvg(
  text,
  { size = 148, fg = '#0b0e14', bg = '#ffffff', quietZone = 3 } = {},
) {
  const { size: n, modules } = encodeQrMatrix(text);
  const total = n + quietZone * 2;
  const parts = [];
  for (let r = 0; r < n; r++) {
    for (let c = 0; c < n; c++) {
      if (modules[r][c]) {
        parts.push(`M${c + quietZone},${r + quietZone}h1v1h-1z`);
      }
    }
  }
  const safeFg = String(fg).replace(/"/g, '');
  const safeBg = String(bg).replace(/"/g, '');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${total} ${total}" shape-rendering="crispEdges" role="img" aria-label="QR Code"><rect width="${total}" height="${total}" fill="${safeBg}" rx="1.5"/><path d="${parts.join('')}" fill="${safeFg}"/></svg>`;
}

// ---------------------------------------------------------------------------
// Standardized Dedicated Settings Panel (`mountPluginSettings`)
// ---------------------------------------------------------------------------

function el(tag, attrs = {}, children = []) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null) continue;
    if (k === 'className') node.className = v;
    else if (k === 'text') node.textContent = v;
    else if (k === 'style' && typeof v === 'string') node.style.cssText = v;
    else if (k.startsWith('on') && typeof v === 'function') {
      node.addEventListener(k.slice(2).toLowerCase(), v);
    } else {
      node.setAttribute(k, String(v));
    }
  }
  for (const child of Array.isArray(children) ? children : [children]) {
    if (child == null) continue;
    node.append(typeof child === 'string' ? document.createTextNode(child) : child);
  }
  return node;
}

/**
 * Mount the standardized dedicated Manifold Plugin Settings panel inside `container`.
 * Provides four uniform tabs across browser preview and native CLAP/VST3 WebView faces:
 * - `audio`: Quality Mode (`auto | studio | live | eco`) + optional plugin audio controls
 * - `midi`: Explicit user-initiated Web MIDI connect (never auto-prompts on refresh), MPE, panic
 * - `network`: Remote Touch Surface (Full UI vs Compact Touch, Sticky Port, LAN/Tailscale QR SVG),
 *              OSC / OSCQuery, and opt-in Per-Plugin MCP (`POST /mcp` + `manifold mcp proxy` copy)
 * - `ui`: 28-theme switcher + optional plugin workflow items
 */
export function mountPluginSettings(container, options = {}) {
  if (!container) throw new TypeError('mountPluginSettings requires a container element');

  const tabs = [
    { id: 'audio', label: 'Audio / Quality' },
    { id: 'midi', label: 'MIDI / MPE' },
    { id: 'network', label: 'Remote / OSC / MCP' },
    { id: 'ui', label: 'UI / Workflow' },
  ];
  let activeTab =
    options.initialTab && tabs.some((t) => t.id === options.initialTab)
      ? options.initialTab
      : 'network';
  let netState = {
    active: false,
    remoteUiEnabled: false,
    remoteBindAddr: '0.0.0.0',
    remoteUiPort: 4780,
    remoteUiUrl: null,
    remoteFullUiUrl: null,
    reachableUrls: [],
    hasFullUi: false,
    remoteClients: 0,
    oscEnabled: false,
    oscPort: 9000,
    oscQueryEnabled: false,
    oscQueryUrl: null,
    mcpEnabled: false,
    mcpPort: 0,
    mcpBindAddr: '127.0.0.1',
    mcpUrl: null,
    mcpToken: null,
    mcpInstanceId: null,
    ...(options.networkStatus ?? {}),
  };
  let remoteDisplayMode = 'full';
  let selectedUrlIdx = 0;
  let qualityMode = options.qualityMode ?? 'auto';
  let midiStatusText = options.midiStatus ?? 'Click Connect Web MIDI to request browser access.';

  const root = el('div', {
    className: 'mf-plugin-settings',
    style:
      'display:flex;flex-direction:column;gap:12px;padding:14px;border-radius:10px;' +
      'background:var(--mf-surface,#121720);color:var(--mf-ink,#e6edf6);' +
      'border:1px solid var(--mf-border,rgba(148,163,184,0.22));font:13px/1.4 system-ui,sans-serif;',
  });

  const header = el('div', {
    style: 'display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;',
  });
  const titleEl = el('div', {
    text: options.title ?? 'Settings',
    style: 'font-weight:700;font-size:14px;letter-spacing:0.03em;',
  });
  const tabBar = el('div', {
    role: 'tablist',
    style: 'display:flex;gap:4px;flex-wrap:wrap;',
  });
  header.append(titleEl, tabBar);
  if (typeof options.onClose === 'function') {
    header.append(
      el('button', {
        type: 'button',
        text: 'Close',
        style:
          'padding:4px 10px;border-radius:6px;border:1px solid var(--mf-border,rgba(148,163,184,0.28));' +
          'background:transparent;color:inherit;cursor:pointer;font-size:12px;',
        onClick: () => options.onClose(),
      }),
    );
  }
  const body = el('div', { style: 'display:flex;flex-direction:column;gap:12px;' });
  root.append(header, body);
  container.replaceChildren(root);

  const btnStyle = (active = false) =>
    `padding:5px 10px;border-radius:6px;font:600 12px/1.2 system-ui,sans-serif;cursor:pointer;` +
    `border:1px solid ${active ? 'var(--mf-accent,#38bdf8)' : 'var(--mf-border,rgba(148,163,184,0.26))'};` +
    `background:${active ? 'var(--mf-accent,#38bdf8)' : 'transparent'};` +
    `color:${active ? 'var(--mf-accent-ink,#0b0e14)' : 'inherit'};`;

  const inputStyle =
    'padding:5px 8px;border-radius:6px;border:1px solid var(--mf-border,rgba(148,163,184,0.28));' +
    'background:var(--mf-surface-well,#0a0f18);color:inherit;font:12px ui-monospace,monospace;';

  const cardStyle =
    'display:flex;flex-direction:column;gap:8px;padding:10px 12px;border-radius:8px;' +
    'background:var(--mf-surface-well,rgba(8,11,16,0.55));border:1px solid var(--mf-border,rgba(148,163,184,0.18));';

  const copyText = (text, btn) => {
    if (!text) return;
    navigator.clipboard?.writeText?.(text).catch(() => {});
    if (btn) {
      const prev = btn.textContent;
      btn.textContent = 'Copied';
      setTimeout(() => {
        btn.textContent = prev;
      }, 1100);
    }
  };

  async function applyNetwork(patch) {
    netState = { ...netState, ...patch };
    renderBody();
    if (typeof options.onConfigureNetwork === 'function') {
      try {
        const next = await options.onConfigureNetwork({
          remoteUiEnabled: Boolean(netState.remoteUiEnabled),
          remoteUiPort: Number(netState.remoteUiPort) || 0,
          remoteBindAddr: netState.remoteBindAddr || '127.0.0.1',
          oscEnabled: Boolean(netState.oscEnabled),
          oscPort: Number(netState.oscPort) || 0,
          oscQueryEnabled: Boolean(netState.oscQueryEnabled),
          mcpEnabled: Boolean(netState.mcpEnabled),
          mcpPort: Number(netState.mcpPort) || 0,
          mcpBindAddr: netState.mcpBindAddr || '127.0.0.1',
        });
        if (next && typeof next === 'object') {
          netState = { ...netState, ...next };
          renderBody();
        }
      } catch (err) {
        netState.error = err?.message ?? String(err);
        renderBody();
      }
    }
  }

  function resolveRemoteDisplayUrl(baseUrl) {
    if (!baseUrl) return null;
    try {
      const u = new URL(baseUrl);
      if (remoteDisplayMode === 'compact') {
        if (!u.pathname.includes('/__manifold/remote')) {
          u.searchParams.set('mode', 'compact');
        } else {
          u.searchParams.set('mode', 'compact');
        }
      } else {
        u.searchParams.delete('mode');
      }
      return u.toString();
    } catch {
      return baseUrl;
    }
  }

  function renderTabs() {
    tabBar.replaceChildren();
    for (const tab of tabs) {
      const btn = el('button', {
        type: 'button',
        role: 'tab',
        'aria-selected': String(tab.id === activeTab),
        text: tab.label,
        style: btnStyle(tab.id === activeTab),
        onClick: () => {
          activeTab = tab.id;
          renderTabs();
          renderBody();
        },
      });
      tabBar.append(btn);
    }
  }

  function renderAudioTab() {
    const modes = ['auto', 'studio', 'live', 'eco'];
    const row = el('div', { style: 'display:flex;gap:6px;flex-wrap:wrap;' });
    for (const m of modes) {
      row.append(
        el('button', {
          type: 'button',
          text: m.toUpperCase(),
          style: btnStyle(qualityMode === m),
          onClick: () => {
            qualityMode = m;
            options.onQualityModeChange?.(m);
            renderBody();
          },
        }),
      );
    }
    body.append(
      el('div', { style: cardStyle }, [
        el('div', { text: 'DSP Quality Tier', style: 'font-weight:600;font-size:12px;' }),
        row,
        el('div', {
          text: 'Auto switches gracefully under load; Studio locks full quality (forced automatically during offline DAW bounce).',
          style: 'font-size:11px;opacity:0.72;',
        }),
      ]),
    );
    if (typeof options.renderAudioExtras === 'function') {
      const extra = el('div', { style: cardStyle });
      options.renderAudioExtras(extra);
      body.append(extra);
    }
  }

  function renderMidiTab() {
    const statusLine = el('div', { text: midiStatusText, style: 'font-size:12px;opacity:0.8;' });
    const row = el('div', { style: 'display:flex;gap:8px;flex-wrap:wrap;' }, [
      el('button', {
        type: 'button',
        text: 'Connect Web MIDI',
        style: btnStyle(true),
        onClick: async () => {
          if (typeof options.onConnectMidi === 'function') {
            try {
              const res = await options.onConnectMidi();
              midiStatusText = typeof res === 'string' ? res : 'Web MIDI connected (sysex: false).';
            } catch (err) {
              midiStatusText = err?.message ?? String(err);
            }
            renderBody();
          }
        },
      }),
      el('button', {
        type: 'button',
        text: 'All Notes Off (Panic)',
        style: btnStyle(false),
        onClick: () => options.onMidiPanic?.(),
      }),
    ]);
    body.append(
      el('div', { style: cardStyle }, [
        el('div', { text: 'MIDI & MPE Input', style: 'font-weight:600;font-size:12px;' }),
        row,
        statusLine,
      ]),
    );
  }

  function renderNetworkTab() {
    // 1. Remote Touch Surface + QR SVG
    const remoteCard = el('div', { style: cardStyle });
    const remoteHead = el('div', {
      style:
        'display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;',
    });
    remoteHead.append(
      el('div', { text: 'Remote Touch Surface', style: 'font-weight:600;font-size:12px;' }),
      el('button', {
        type: 'button',
        text: netState.remoteUiEnabled ? 'Enabled' : 'Enable Remote Touch',
        style: btnStyle(Boolean(netState.remoteUiEnabled)),
        onClick: () => applyNetwork({ remoteUiEnabled: !netState.remoteUiEnabled }),
      }),
    );
    const bindSelect = el(
      'select',
      {
        style: inputStyle,
        onChange: (ev) => applyNetwork({ remoteBindAddr: ev.target.value }),
      },
      [
        el('option', { value: '0.0.0.0', text: '0.0.0.0 (LAN / Tailscale)' }),
        el('option', { value: '127.0.0.1', text: '127.0.0.1 (Local only)' }),
      ],
    );
    bindSelect.value = netState.remoteBindAddr === '127.0.0.1' ? '127.0.0.1' : '0.0.0.0';

    const portInput = el('input', {
      type: 'number',
      min: '0',
      max: '65535',
      value: String(netState.remoteUiPort ?? 4780),
      style: `${inputStyle}width:84px;`,
      onChange: (ev) => applyNetwork({ remoteUiPort: Number(ev.target.value) || 0 }),
    });

    const modeRow = el(
      'div',
      { style: 'display:flex;gap:6px;align-items:center;flex-wrap:wrap;' },
      [
        el('span', { text: 'Bind:', style: 'font-size:11px;opacity:0.75;' }),
        bindSelect,
        el('span', { text: 'Port:', style: 'font-size:11px;opacity:0.75;' }),
        portInput,
        el('button', {
          type: 'button',
          text: 'Full UI',
          style: btnStyle(remoteDisplayMode === 'full'),
          onClick: () => {
            remoteDisplayMode = 'full';
            renderBody();
          },
        }),
        el('button', {
          type: 'button',
          text: 'Compact Touch',
          style: btnStyle(remoteDisplayMode === 'compact'),
          onClick: () => {
            remoteDisplayMode = 'compact';
            renderBody();
          },
        }),
      ],
    );
    remoteCard.append(remoteHead, modeRow);

    const urls =
      Array.isArray(netState.reachableUrls) && netState.reachableUrls.length > 0
        ? netState.reachableUrls
        : [netState.remoteFullUiUrl || netState.remoteUiUrl].filter(Boolean);

    if (netState.remoteUiEnabled && urls.length > 0) {
      if (selectedUrlIdx >= urls.length) selectedUrlIdx = 0;
      const activeUrl = resolveRemoteDisplayUrl(urls[selectedUrlIdx]);
      const qrRow = el('div', {
        style: 'display:flex;gap:12px;align-items:center;flex-wrap:wrap;padding-top:4px;',
      });
      const qrBox = el('div', {
        style: 'padding:4px;border-radius:8px;background:#fff;line-height:0;flex:0 0 auto;',
      });
      try {
        qrBox.innerHTML = renderQrSvg(activeUrl, { size: 128 });
      } catch {}
      const infoCol = el('div', {
        style: 'display:flex;flex-direction:column;gap:6px;min-width:180px;flex:1;',
      });
      if (urls.length > 1) {
        const picker = el('div', { style: 'display:flex;gap:4px;flex-wrap:wrap;' });
        urls.forEach((u, idx) => {
          const isTs = /\/\/100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\./.test(u);
          picker.append(
            el('button', {
              type: 'button',
              text: isTs ? 'Tailscale' : `LAN ${idx + 1}`,
              style: btnStyle(idx === selectedUrlIdx),
              onClick: () => {
                selectedUrlIdx = idx;
                renderBody();
              },
            }),
          );
        });
        infoCol.append(picker);
      }
      const copyBtn = el('button', {
        type: 'button',
        text: 'Copy URL',
        style: btnStyle(false),
        onClick: () => copyText(activeUrl, copyBtn),
      });
      infoCol.append(
        el('code', {
          text: activeUrl,
          style: `${inputStyle}word-break:break-all;font-size:11px;`,
        }),
        el('div', { style: 'display:flex;gap:8px;align-items:center;' }, [
          copyBtn,
          el('span', {
            text: `${netState.remoteClients ?? 0} client(s) connected`,
            style: 'font-size:11px;opacity:0.75;',
          }),
        ]),
      );
      qrRow.append(qrBox, infoCol);
      remoteCard.append(qrRow);
    }
    body.append(remoteCard);

    // 2. Opt-in Per-Plugin MCP Server
    const mcpCard = el('div', { style: cardStyle });
    const mcpHead = el('div', {
      style:
        'display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;',
    });
    mcpHead.append(
      el('div', {
        text: 'Per-Plugin AI MCP Server (POST /mcp)',
        style: 'font-weight:600;font-size:12px;',
      }),
      el('button', {
        type: 'button',
        text: netState.mcpEnabled ? 'MCP Active' : 'Enable MCP',
        style: btnStyle(Boolean(netState.mcpEnabled)),
        onClick: () => applyNetwork({ mcpEnabled: !netState.mcpEnabled }),
      }),
    );
    const mcpBind = el(
      'select',
      {
        style: inputStyle,
        onChange: (ev) => applyNetwork({ mcpBindAddr: ev.target.value }),
      },
      [
        el('option', { value: '127.0.0.1', text: '127.0.0.1 (Localhost, no token)' }),
        el('option', { value: '0.0.0.0', text: '0.0.0.0 (LAN/Tailscale, Bearer token)' }),
      ],
    );
    mcpBind.value = netState.mcpBindAddr === '0.0.0.0' ? '0.0.0.0' : '127.0.0.1';
    mcpCard.append(
      mcpHead,
      el('div', { style: 'display:flex;gap:8px;align-items:center;flex-wrap:wrap;' }, [
        el('span', { text: 'Bind:', style: 'font-size:11px;opacity:0.75;' }),
        mcpBind,
      ]),
    );
    if (netState.mcpEnabled && netState.mcpUrl) {
      const mcpCopyBtn = el('button', {
        type: 'button',
        text: 'Copy Endpoint',
        style: btnStyle(false),
        onClick: () => copyText(netState.mcpUrl, mcpCopyBtn),
      });
      mcpCard.append(
        el('div', { style: 'display:flex;gap:8px;align-items:center;flex-wrap:wrap;' }, [
          el('code', { text: netState.mcpUrl, style: `${inputStyle}font-size:11px;` }),
          mcpCopyBtn,
        ]),
      );
      if (netState.mcpToken) {
        const tokBtn = el('button', {
          type: 'button',
          text: 'Copy Bearer Token',
          style: btnStyle(false),
          onClick: () => copyText(netState.mcpToken, tokBtn),
        });
        mcpCard.append(tokBtn);
      }
    }
    body.append(mcpCard);

    // 3. OSC / OSCQuery
    const oscCard = el('div', { style: cardStyle });
    oscCard.append(
      el('div', { style: 'display:flex;gap:8px;align-items:center;flex-wrap:wrap;' }, [
        el('span', { text: 'OSC / OSCQuery', style: 'font-weight:600;font-size:12px;' }),
        el('button', {
          type: 'button',
          text: netState.oscEnabled ? `OSC :${netState.oscPort}` : 'Enable OSC',
          style: btnStyle(Boolean(netState.oscEnabled)),
          onClick: () => applyNetwork({ oscEnabled: !netState.oscEnabled }),
        }),
        el('button', {
          type: 'button',
          text: netState.oscQueryEnabled ? 'OSCQuery On' : 'Enable OSCQuery',
          style: btnStyle(Boolean(netState.oscQueryEnabled)),
          onClick: () => applyNetwork({ oscQueryEnabled: !netState.oscQueryEnabled }),
        }),
      ]),
    );
    if (netState.oscQueryUrl) {
      oscCard.append(
        el('code', { text: netState.oscQueryUrl, style: `${inputStyle}font-size:11px;` }),
      );
    }
    if (netState.error) {
      oscCard.append(el('div', { text: netState.error, style: 'color:#f87171;font-size:11px;' }));
    }
    body.append(oscCard);
  }

  function renderUiTab() {
    const themes = listThemes();
    const sel = el(
      'select',
      {
        style: inputStyle,
        onChange: (ev) => {
          applyTheme(ev.target.value);
          options.onThemeChange?.(ev.target.value);
        },
      },
      themes.map((t) => el('option', { value: t.id, text: `${t.name} (${t.category})` })),
    );
    if (options.currentTheme) sel.value = options.currentTheme;
    body.append(
      el('div', { style: cardStyle }, [
        el('div', {
          text: 'Theme (28 Built-In Presets)',
          style: 'font-weight:600;font-size:12px;',
        }),
        sel,
      ]),
    );
  }

  function renderBody() {
    body.replaceChildren();
    if (activeTab === 'audio') renderAudioTab();
    else if (activeTab === 'midi') renderMidiTab();
    else if (activeTab === 'network') renderNetworkTab();
    else renderUiTab();
  }

  renderTabs();
  renderBody();

  return {
    element: root,
    setTab(id) {
      if (tabs.some((t) => t.id === id)) {
        activeTab = id;
        renderTabs();
        renderBody();
      }
    },
    update({ networkStatus, qualityMode: nextQuality, midiStatus } = {}) {
      if (networkStatus && typeof networkStatus === 'object') {
        netState = { ...netState, ...networkStatus };
      }
      if (nextQuality !== undefined) qualityMode = nextQuality;
      if (midiStatus !== undefined) midiStatusText = midiStatus;
      renderBody();
    },
    destroy() {
      root.remove();
    },
  };
}
