// @ts-self-types="./remote-utils.d.ts"
/**
 * Headless browser/remote utility primitives:
 * - `createRemoteViewportFit`: landscape/portrait fixed-canvas scaling using
 *   `visualViewport` / `innerWidth`/`innerHeight` (avoids `getBoundingClientRect()`
 *   transform feedback shrink) with `touch-action: none` and DPR snapping.
 * - `encodeQrMatrix`: pure dependency-free ISO/IEC 18004 Byte-mode QR code
 *   matrix encoder (Versions 1..10, EC levels L/M/Q/H) returning raw module bits.
 */

/**
 * Fit a fixed-dimension plugin surface (`width` x `height`) cleanly inside a mobile
 * or tablet viewport without `getBoundingClientRect()` double-shrink feedback.
 */
export function createRemoteViewportFit(
  element,
  {
    width,
    height,
    orientation = 'landscape',
    touchAction = 'none',
    padding = 0,
    dprAware = true,
    maxScale = Number.POSITIVE_INFINITY,
    minScale = 0.1,
    viewport = null,
    onResize = null,
  } = {},
) {
  if (!element || typeof element !== 'object' || !element.style) {
    throw new TypeError('createRemoteViewportFit requires a target DOM element');
  }
  const designW = Number(width);
  const designH = Number(height);
  if (!(designW > 0) || !(designH > 0)) {
    throw new RangeError('createRemoteViewportFit requires positive numeric width and height');
  }

  let currentScale = 1;
  let currentRotated = false;
  let disposed = false;

  const prevTouchAction = element.style.touchAction;
  const prevTransformOrigin = element.style.transformOrigin;
  const prevTransform = element.style.transform;

  if (touchAction !== null && touchAction !== undefined) {
    element.style.touchAction = String(touchAction);
  }
  element.style.transformOrigin = 'top left';

  function measureViewport() {
    if (typeof viewport === 'function') {
      const m = viewport();
      return {
        vw: Math.max(1, Number(m?.width) || designW),
        vh: Math.max(1, Number(m?.height) || designH),
        dpr: Math.max(1, Number(m?.dpr) || 1),
      };
    }
    const win = globalThis.window;
    const vv = win?.visualViewport;
    const vw = Math.max(1, Number(vv?.width ?? win?.innerWidth ?? designW));
    const vh = Math.max(1, Number(vv?.height ?? win?.innerHeight ?? designH));
    const dpr = Math.max(1, Number(win?.devicePixelRatio) || 1);
    return { vw, vh, dpr };
  }

  function update() {
    if (disposed) return { scale: currentScale, rotated: currentRotated, offsetX: 0, offsetY: 0 };
    const { vw, vh, dpr } = measureViewport();
    const availW = Math.max(1, vw - padding * 2);
    const availH = Math.max(1, vh - padding * 2);
    const rotated = orientation === 'landscape' && availH > availW;
    const targetW = rotated ? designH : designW;
    const targetH = rotated ? designW : designH;
    let scale = Math.min(availW / targetW, availH / targetH);
    scale = Math.max(minScale, Math.min(maxScale, scale));
    if (dprAware && dpr > 0) {
      const scaledPxW = Math.floor(targetW * scale * dpr) / dpr;
      scale = scaledPxW / targetW;
    }

    const drawnW = targetW * scale;
    const drawnH = targetH * scale;
    const offsetX = Math.round((vw - drawnW) * 0.5 * dpr) / dpr;
    const offsetY = Math.round((vh - drawnH) * 0.5 * dpr) / dpr;

    currentScale = scale;
    currentRotated = rotated;

    element.style.width = `${designW}px`;
    element.style.height = `${designH}px`;
    if (rotated) {
      element.style.transform = `translate3d(${offsetX + drawnW}px, ${offsetY}px, 0) rotate(90deg) scale(${scale})`;
    } else {
      element.style.transform = `translate3d(${offsetX}px, ${offsetY}px, 0) scale(${scale})`;
    }

    const metrics = {
      scale,
      rotated,
      offsetX,
      offsetY,
      viewportWidth: vw,
      viewportHeight: vh,
      dpr,
    };
    if (typeof onResize === 'function') {
      try {
        onResize(metrics);
      } catch {}
    }
    return metrics;
  }

  const onWindowResize = () => {
    update();
  };

  const win = globalThis.window;
  win?.addEventListener?.('resize', onWindowResize);
  win?.addEventListener?.('orientationchange', onWindowResize);
  win?.visualViewport?.addEventListener?.('resize', onWindowResize);

  update();

  return Object.freeze({
    update,
    getScale: () => currentScale,
    isRotated: () => currentRotated,
    dispose() {
      if (disposed) return;
      disposed = true;
      win?.removeEventListener?.('resize', onWindowResize);
      win?.removeEventListener?.('orientationchange', onWindowResize);
      win?.visualViewport?.removeEventListener?.('resize', onWindowResize);
      element.style.touchAction = prevTouchAction;
      element.style.transformOrigin = prevTransformOrigin;
      element.style.transform = prevTransform;
    },
  });
}

// ---------------------------------------------------------------------------
// Pure ISO/IEC 18004 Byte-mode QR Code matrix encoder (Versions 1..10, L/M/Q/H)
// ---------------------------------------------------------------------------

const QR_ECC_FORMAT_BITS = Object.freeze({ L: 1, M: 0, Q: 3, H: 2 });

// Per-version table for Versions 1..10:
// [totalCodewords, { L: [ecPerBlock, g1Blocks, g1Data, g2Blocks, g2Data], M, Q, H }, alignmentCenters]
const QR_VERSIONS = Object.freeze([
  null,
  {
    total: 26,
    align: [],
    ec: { L: [7, 1, 19, 0, 0], M: [10, 1, 16, 0, 0], Q: [13, 1, 13, 0, 0], H: [17, 1, 9, 0, 0] },
  },
  {
    total: 44,
    align: [6, 18],
    ec: { L: [10, 1, 34, 0, 0], M: [16, 1, 28, 0, 0], Q: [22, 1, 22, 0, 0], H: [28, 1, 16, 0, 0] },
  },
  {
    total: 70,
    align: [6, 22],
    ec: { L: [15, 1, 55, 0, 0], M: [26, 1, 44, 0, 0], Q: [18, 2, 17, 0, 0], H: [22, 2, 13, 0, 0] },
  },
  {
    total: 100,
    align: [6, 26],
    ec: { L: [20, 1, 80, 0, 0], M: [18, 2, 32, 0, 0], Q: [26, 2, 24, 0, 0], H: [16, 4, 9, 0, 0] },
  },
  {
    total: 134,
    align: [6, 30],
    ec: {
      L: [26, 1, 108, 0, 0],
      M: [24, 2, 43, 0, 0],
      Q: [18, 2, 15, 2, 16],
      H: [22, 2, 11, 2, 12],
    },
  },
  {
    total: 172,
    align: [6, 34],
    ec: { L: [18, 2, 68, 0, 0], M: [16, 4, 27, 0, 0], Q: [24, 4, 19, 0, 0], H: [28, 4, 15, 0, 0] },
  },
  {
    total: 196,
    align: [6, 22, 38],
    ec: {
      L: [20, 2, 78, 0, 0],
      M: [18, 4, 31, 0, 0],
      Q: [18, 2, 14, 4, 15],
      H: [26, 4, 13, 1, 14],
    },
  },
  {
    total: 242,
    align: [6, 24, 42],
    ec: {
      L: [24, 2, 97, 0, 0],
      M: [22, 2, 38, 2, 39],
      Q: [22, 4, 18, 2, 19],
      H: [26, 4, 14, 2, 15],
    },
  },
  {
    total: 292,
    align: [6, 26, 46],
    ec: {
      L: [30, 2, 116, 0, 0],
      M: [22, 3, 36, 2, 37],
      Q: [20, 4, 16, 4, 17],
      H: [24, 4, 12, 4, 13],
    },
  },
  {
    total: 346,
    align: [6, 28, 50],
    ec: {
      L: [18, 2, 68, 2, 69],
      M: [26, 4, 43, 1, 44],
      Q: [24, 6, 19, 2, 20],
      H: [28, 6, 15, 2, 16],
    },
  },
]);

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
{
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i++) GF_EXP[i] = GF_EXP[i - 255];
}

function gfMul(a, b) {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGeneratorPoly(degree) {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i++) {
    const next = new Uint8Array(poly.length + 1);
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
  const gen = rsGeneratorPoly(ecCount);
  const rem = new Uint8Array(ecCount);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i] ^ rem[0];
    rem.copyWithin(0, 1);
    rem[ecCount - 1] = 0;
    if (factor !== 0) {
      for (let j = 0; j < ecCount; j++) {
        rem[j] ^= gfMul(gen[j + 1], factor);
      }
    }
  }
  return rem;
}

function pickVersion(byteLen, ecc) {
  for (let v = 1; v <= 10; v++) {
    const [, g1b, g1d, g2b, g2d] = QR_VERSIONS[v].ec[ecc];
    const dataCodewords = g1b * g1d + g2b * g2d;
    const countBits = v <= 9 ? 8 : 16;
    const neededBits = 4 + countBits + byteLen * 8;
    if (neededBits <= dataCodewords * 8) return v;
  }
  throw new RangeError(
    `QR payload too long (${byteLen} bytes) for versions 1..10 at EC level ${ecc}`,
  );
}

function buildCodewords(bytes, version, ecc) {
  const [ecPerBlock, g1b, g1d, g2b, g2d] = QR_VERSIONS[version].ec[ecc];
  const dataCapacity = g1b * g1d + g2b * g2d;
  const bits = [];
  const pushBits = (val, len) => {
    for (let i = len - 1; i >= 0; i--) bits.push((val >>> i) & 1);
  };
  // Byte mode indicator (0100) + byte length
  pushBits(0b0100, 4);
  pushBits(bytes.length, version <= 9 ? 8 : 16);
  for (const b of bytes) pushBits(b, 8);
  // Terminator (up to 4 zero bits)
  const capBits = dataCapacity * 8;
  const term = Math.min(4, capBits - bits.length);
  pushBits(0, term);
  // Byte boundary padding
  while (bits.length % 8 !== 0) bits.push(0);
  const data = new Uint8Array(dataCapacity);
  for (let i = 0; i < bits.length; i += 8) {
    let byte = 0;
    for (let b = 0; b < 8; b++) byte = (byte << 1) | bits[i + b];
    data[i >> 3] = byte;
  }
  let padPos = bits.length >> 3;
  const pads = [0xec, 0x11];
  let padIdx = 0;
  while (padPos < dataCapacity) {
    data[padPos++] = pads[padIdx];
    padIdx ^= 1;
  }

  // Split into RS blocks and interleave
  const blocks = [];
  const ecBlocks = [];
  let offset = 0;
  for (let i = 0; i < g1b; i++) {
    const slice = data.subarray(offset, offset + g1d);
    offset += g1d;
    blocks.push(slice);
    ecBlocks.push(rsRemainder(slice, ecPerBlock));
  }
  for (let i = 0; i < g2b; i++) {
    const slice = data.subarray(offset, offset + g2d);
    offset += g2d;
    blocks.push(slice);
    ecBlocks.push(rsRemainder(slice, ecPerBlock));
  }

  const out = [];
  const maxDataLen = Math.max(g1d, g2d);
  for (let i = 0; i < maxDataLen; i++) {
    for (const blk of blocks) {
      if (i < blk.length) out.push(blk[i]);
    }
  }
  for (let i = 0; i < ecPerBlock; i++) {
    for (const ec of ecBlocks) out.push(ec[i]);
  }
  return new Uint8Array(out);
}

function bchFormatBits(eccBits, mask) {
  const data = (eccBits << 3) | mask;
  let rem = data << 10;
  for (let i = 14; i >= 10; i--) {
    if ((rem >>> i) & 1) rem ^= 0x537 << (i - 10);
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function bchVersionBits(version) {
  let rem = version << 12;
  for (let i = 17; i >= 12; i--) {
    if ((rem >>> i) & 1) rem ^= 0x1f25 << (i - 12);
  }
  return (version << 12) | rem;
}

function maskBit(mask, r, c) {
  switch (mask) {
    case 0:
      return (r + c) % 2 === 0;
    case 1:
      return r % 2 === 0;
    case 2:
      return c % 3 === 0;
    case 3:
      return (r + c) % 3 === 0;
    case 4:
      return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
    case 5:
      return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6:
      return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
    case 7:
      return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
    default:
      return false;
  }
}

function scoreMatrix(modules, size) {
  let penalty = 0;
  // N1: adjacent same-color runs >= 5
  for (let r = 0; r < size; r++) {
    let runColor = modules[r * size];
    let runLen = 1;
    for (let c = 1; c < size; c++) {
      const v = modules[r * size + c];
      if (v === runColor) {
        runLen++;
      } else {
        if (runLen >= 5) penalty += 3 + (runLen - 5);
        runColor = v;
        runLen = 1;
      }
    }
    if (runLen >= 5) penalty += 3 + (runLen - 5);
  }
  for (let c = 0; c < size; c++) {
    let runColor = modules[c];
    let runLen = 1;
    for (let r = 1; r < size; r++) {
      const v = modules[r * size + c];
      if (v === runColor) {
        runLen++;
      } else {
        if (runLen >= 5) penalty += 3 + (runLen - 5);
        runColor = v;
        runLen = 1;
      }
    }
    if (runLen >= 5) penalty += 3 + (runLen - 5);
  }
  // N2: 2x2 blocks of same color
  for (let r = 0; r < size - 1; r++) {
    for (let c = 0; c < size - 1; c++) {
      const v = modules[r * size + c];
      if (
        v === modules[r * size + c + 1] &&
        v === modules[(r + 1) * size + c] &&
        v === modules[(r + 1) * size + c + 1]
      ) {
        penalty += 3;
      }
    }
  }
  // N4: dark balance
  let dark = 0;
  for (let i = 0; i < modules.length; i++) dark += modules[i];
  const pct = (dark * 100) / modules.length;
  penalty += Math.floor(Math.abs(pct - 50) / 5) * 10;
  return penalty;
}

/**
 * Encode a UTF-8 string into a raw ISO/IEC 18004 QR Code boolean module matrix
 * (Byte mode, Versions 1..10, EC levels `'L' | 'M' | 'Q' | 'H'`).
 *
 * Pure data primitive (zero SVG/HTML/DOM opinionated rendering).
 */
export function encodeQrMatrix(text, { ecc = 'M' } = {}) {
  const level = String(ecc).toUpperCase();
  if (!(level in QR_ECC_FORMAT_BITS)) {
    throw new RangeError(`Unsupported QR error-correction level "${ecc}" (expected L, M, Q, or H)`);
  }
  const bytes = text instanceof Uint8Array ? text : new TextEncoder().encode(String(text ?? ''));
  const version = pickVersion(bytes.length, level);
  const size = 17 + version * 4;
  const codewords = buildCodewords(bytes, version, level);

  const base = new Uint8Array(size * size);
  const isFunc = new Uint8Array(size * size);
  const setFunc = (r, c, dark) => {
    if (r < 0 || r >= size || c < 0 || c >= size) return;
    base[r * size + c] = dark ? 1 : 0;
    isFunc[r * size + c] = 1;
  };

  // Finder patterns + separators
  const drawFinder = (top, left) => {
    for (let dr = -1; dr <= 7; dr++) {
      for (let dc = -1; dc <= 7; dc++) {
        const r = top + dr;
        const c = left + dc;
        if (r < 0 || r >= size || c < 0 || c >= size) continue;
        const inOuter = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
        const dark =
          inOuter &&
          (dr === 0 ||
            dr === 6 ||
            dc === 0 ||
            dc === 6 ||
            (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4));
        setFunc(r, c, dark);
      }
    }
  };
  drawFinder(0, 0);
  drawFinder(0, size - 7);
  drawFinder(size - 7, 0);

  // Timing patterns
  for (let i = 8; i < size - 8; i++) {
    setFunc(6, i, i % 2 === 0);
    setFunc(i, 6, i % 2 === 0);
  }

  // Alignment patterns
  const centers = QR_VERSIONS[version].align;
  for (const r0 of centers) {
    for (const c0 of centers) {
      if (isFunc[r0 * size + c0]) continue;
      for (let dr = -2; dr <= 2; dr++) {
        for (let dc = -2; dc <= 2; dc++) {
          const dist = Math.max(Math.abs(dr), Math.abs(dc));
          setFunc(r0 + dr, c0 + dc, dist === 0 || dist === 2);
        }
      }
    }
  }

  // Dark module & reserve format info strips
  setFunc(size - 8, 8, true);
  for (let i = 0; i <= 8; i++) {
    if (!isFunc[8 * size + i]) setFunc(8, i, false);
    if (!isFunc[i * size + 8]) setFunc(i, 8, false);
  }
  for (let i = size - 8; i < size; i++) {
    if (!isFunc[8 * size + i]) setFunc(8, i, false);
    if (!isFunc[i * size + 8]) setFunc(i, 8, false);
  }

  // Version info (Versions >= 7)
  if (version >= 7) {
    const vBits = bchVersionBits(version);
    for (let i = 0; i < 18; i++) {
      const bit = Boolean((vBits >>> i) & 1);
      const a = Math.floor(i / 3);
      const b = size - 11 + (i % 3);
      setFunc(a, b, bit);
      setFunc(b, a, bit);
    }
  }

  // Place data + EC bits in zigzag columns right-to-left
  let bitIdx = 0;
  const totalBits = codewords.length * 8;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    const upward = (((size - 1 - right) >> 1) & 1) === 0;
    for (let step = 0; step < size; step++) {
      const r = upward ? size - 1 - step : step;
      for (let j = 0; j < 2; j++) {
        const c = right - j;
        if (isFunc[r * size + c]) continue;
        let bit = 0;
        if (bitIdx < totalBits) {
          bit = (codewords[bitIdx >> 3] >>> (7 - (bitIdx & 7))) & 1;
          bitIdx++;
        }
        base[r * size + c] = bit;
      }
    }
  }

  // Pick lowest-penalty mask 0..7 and write format info
  let bestModules = null;
  let bestScore = Number.POSITIVE_INFINITY;
  for (let mask = 0; mask < 8; mask++) {
    const candidate = new Uint8Array(base);
    for (let r = 0; r < size; r++) {
      for (let c = 0; c < size; c++) {
        if (!isFunc[r * size + c] && maskBit(mask, r, c)) {
          candidate[r * size + c] ^= 1;
        }
      }
    }
    const fmt = bchFormatBits(QR_ECC_FORMAT_BITS[level], mask);
    // Copy 1 (around top-left finder): MSB bit 14 at (8,0) .. LSB bit 0 at (0,8)
    for (let i = 0; i <= 5; i++) candidate[8 * size + i] = (fmt >>> (14 - i)) & 1;
    candidate[8 * size + 7] = (fmt >>> 8) & 1;
    candidate[8 * size + 8] = (fmt >>> 7) & 1;
    candidate[7 * size + 8] = (fmt >>> 6) & 1;
    for (let i = 0; i <= 5; i++) candidate[(5 - i) * size + 8] = (fmt >>> (5 - i)) & 1;

    // Copy 2: 7 bits down col 8 from (size-1,8)..(size-7,8) = bits 14..8,
    // leaving (size-8,8) as the fixed dark module; then 8 bits across row 8
    // from (8,size-8)..(8,size-1) = bits 7..0.
    for (let i = 0; i < 7; i++) candidate[(size - 1 - i) * size + 8] = (fmt >>> (14 - i)) & 1;
    candidate[(size - 8) * size + 8] = 1;
    for (let i = 0; i < 8; i++) candidate[8 * size + (size - 8 + i)] = (fmt >>> (7 - i)) & 1;

    const s = scoreMatrix(candidate, size);
    if (s < bestScore) {
      bestScore = s;
      bestModules = candidate;
    }
  }

  return Object.freeze({
    size,
    version,
    ecc: level,
    modules: bestModules,
    isDark(x, y) {
      if (x < 0 || y < 0 || x >= size || y >= size) return false;
      return bestModules[y * size + x] === 1;
    },
  });
}
