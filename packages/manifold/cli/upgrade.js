// `manifold upgrade` (alias `update`): upgrade the standalone global Manifold CLI.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import { mkdir, rename, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { PKG_DIR, PKG_META } from './shared.js';

const REPO = 'ShamanicArts/manifold';
// First release shipping SHA256SUMS.txt; versions at or after this fail closed on missing sums.
const FIRST_CHECKSUM_VERSION = '0.2.68-nightly.20261227.6';

// Parse standard `sha256sum` output (`<64-hex>  <filename>` or `<64-hex> *<filename>`).
export function parseSha256Sums(text) {
  const sums = new Map();
  for (const rawLine of String(text || '').split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const match = line.match(/^([0-9a-fA-F]{64})\s+\*?(.+)$/);
    if (!match) continue;
    const digest = match[1].toLowerCase();
    const filename = match[2].trim();
    if (filename) sums.set(filename, digest);
  }
  return sums;
}

// Verify a Buffer against an expected SHA-256 hex digest. Returns the actual lowercase hex.
export function verifyBufferSha256(buffer, expectedHex, label = 'artifact') {
  const expected = String(expectedHex || '')
    .trim()
    .toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(expected)) {
    throw new Error(`Invalid SHA-256 checksum for ${label}: expected 64 hex characters`);
  }
  const actual = createHash('sha256').update(buffer).digest('hex');
  if (actual !== expected) {
    throw new Error(`SHA-256 checksum mismatch for ${label}: expected ${expected}, got ${actual}`);
  }
  return actual;
}

function readCurrentVersion() {
  return String(PKG_META.version || '0.0.0');
}

function parseSemver(v) {
  const cleaned = String(v || '')
    .replace(/^v/, '')
    .trim();
  const dashIdx = cleaned.indexOf('-');
  const coreStr = dashIdx >= 0 ? cleaned.slice(0, dashIdx) : cleaned;
  const preStr = dashIdx >= 0 ? cleaned.slice(dashIdx + 1) : '';
  const core = coreStr.split('.').map((n) => parseInt(n, 10) || 0);
  const pre = preStr ? preStr.split('.') : [];
  return { core, pre };
}

export function compareSemver(a, b) {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  for (let i = 0; i < 3; i++) {
    if ((pa.core[i] ?? 0) !== (pb.core[i] ?? 0)) {
      return (pa.core[i] ?? 0) - (pb.core[i] ?? 0);
    }
  }
  if (pa.pre.length === 0 && pb.pre.length === 0) return 0;
  if (pa.pre.length === 0) return 1;
  if (pb.pre.length === 0) return -1;
  const len = Math.max(pa.pre.length, pb.pre.length);
  for (let i = 0; i < len; i++) {
    const ia = pa.pre[i];
    const ib = pb.pre[i];
    if (ia === undefined) return -1;
    if (ib === undefined) return 1;
    const na = /^\d+$/.test(ia) ? parseInt(ia, 10) : null;
    const nb = /^\d+$/.test(ib) ? parseInt(ib, 10) : null;
    if (na !== null && nb !== null) {
      if (na !== nb) return na - nb;
    } else if (na !== null) {
      return -1;
    } else if (nb !== null) {
      return 1;
    } else if (ia !== ib) {
      return ia < ib ? -1 : 1;
    }
  }
  return 0;
}

function detectInstallKind() {
  if (!PKG_DIR) return 'jsr';
  if (existsSync(join(PKG_DIR, '..', '..', 'Cargo.toml'))) return 'repo';
  const localNodeMod = resolve(process.cwd(), 'node_modules', '@shamanicarts', 'manifold');
  if (resolve(PKG_DIR) === localNodeMod) return 'local-project';
  const normalized = resolve(PKG_DIR).replaceAll('\\', '/');
  if (normalized.endsWith('/node_modules/@shamanicarts/manifold')) return 'npm-global';
  return 'standalone';
}

function releaseToTarget(data) {
  const tag = String(data.tag_name || '').trim();
  const version = tag.replace(/^v/, '');
  if (!version) throw new Error('GitHub release is missing tag_name');
  const assets = Array.isArray(data.assets) ? data.assets : [];
  const tarballAsset =
    assets.find((a) => a.name === 'manifold.tgz') ??
    assets.find((a) => a.name === `shamanicarts-manifold-${version}.tgz`);
  const tarballUrl =
    tarballAsset?.browser_download_url ??
    `https://github.com/${REPO}/releases/download/v${version}/shamanicarts-manifold-${version}.tgz`;
  return { version, tag, tarballUrl, prerelease: Boolean(data.prerelease) };
}

async function fetchLatestRelease(currentVersion, { nightly = false } = {}) {
  const url = nightly
    ? `https://api.github.com/repos/${REPO}/releases?per_page=20`
    : `https://api.github.com/repos/${REPO}/releases/latest`;
  const res = await fetch(url, {
    headers: {
      Accept: 'application/vnd.github+json',
      'User-Agent': `manifold-cli/${currentVersion}`,
    },
  });
  if (!res.ok) {
    throw new Error(`Failed to check GitHub releases (HTTP ${res.status})`);
  }
  const data = await res.json();
  if (!nightly) {
    return releaseToTarget(data);
  }
  const list = Array.isArray(data) ? data : [];
  const match = list.find(
    (rel) =>
      rel &&
      !rel.draft &&
      Boolean(rel.prerelease) &&
      typeof rel.tag_name === 'string' &&
      /-nightly\./.test(rel.tag_name),
  );
  if (!match) {
    throw new Error('No nightly prerelease found on GitHub Releases yet.');
  }
  return releaseToTarget(match);
}

export async function cmdUpgrade(positionals, flags) {
  if (flags.help) {
    console.log(
      'Usage: manifold upgrade [--check] [--force] [--nightly] [--version <x.y.z[-pre]>] [--json]\n' +
        '  Check for and install the latest Manifold CLI release (zero npmjs.org).\n' +
        '  Options:\n' +
        '    --check                Check latest version without installing\n' +
        '    --force                Reinstall even if already on the target version\n' +
        '    --nightly              Opt into the latest nightly prerelease channel\n' +
        '    --version <semver>     Install a specific stable or prerelease version\n' +
        '    --require-checksum     Fail if SHA256SUMS.txt is missing\n' +
        '    --no-verify-checksum   Skip SHA-256 checksum verification\n' +
        '    --json                 Machine-readable JSON output',
    );
    return 0;
  }

  const current = readCurrentVersion();
  const kind = detectInstallKind();
  const explicit = flags.version ? String(flags.version).replace(/^v/, '').trim() : null;
  if (explicit !== null && !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(explicit)) {
    throw new Error(
      `Invalid --version value "${flags.version}": expected semver X.Y.Z or X.Y.Z-nightly.YYYYMMDD.N`,
    );
  }
  const nightly = Boolean(flags.nightly);
  const target = explicit
    ? {
        version: explicit,
        tag: `v${explicit}`,
        tarballUrl: `https://github.com/${REPO}/releases/download/v${explicit}/shamanicarts-manifold-${explicit}.tgz`,
        prerelease: explicit.includes('-'),
      }
    : await fetchLatestRelease(current, { nightly });

  const upToDate = compareSemver(current, target.version) >= 0 && !explicit;
  if (flags.check || (upToDate && !flags.force)) {
    const payload = {
      ok: true,
      current,
      latest: target.version,
      installKind: kind,
      upToDate,
      upgraded: false,
    };
    if (flags.json) {
      console.log(JSON.stringify(payload, null, 2));
    } else if (upToDate) {
      console.log(`manifold ${current} is already up to date.`);
    } else {
      console.log(`manifold ${current} -> ${target.version} available (${kind}).`);
    }
    return 0;
  }

  if (kind === 'jsr') {
    const msg =
      `Running from a remote JSR installation (${current} -> ${target.version}).\n` +
      `Update with: deno install -gAf -n manifold jsr:@shamanicarts/manifold/cli`;
    if (flags.json) {
      console.log(
        JSON.stringify(
          { ok: false, current, latest: target.version, installKind: kind, message: msg },
          null,
          2,
        ),
      );
    } else {
      console.log(msg);
    }
    return 1;
  }

  if (kind === 'repo') {
    const msg = `Running from a Manifold source checkout (${PKG_DIR}). Pull latest commits instead of running manifold upgrade.`;
    if (flags.json) {
      console.log(
        JSON.stringify(
          { ok: false, current, latest: target.version, installKind: kind, message: msg },
          null,
          2,
        ),
      );
    } else {
      console.log(msg);
    }
    return 1;
  }

  if (kind === 'local-project') {
    const msg =
      `Running from project-local node_modules (${current} -> ${target.version}).\n` +
      `Update with your package manager (npm update / pnpm update / yarn up / bun update).`;
    if (flags.json) {
      console.log(
        JSON.stringify(
          { ok: false, current, latest: target.version, installKind: kind, message: msg },
          null,
          2,
        ),
      );
    } else {
      console.log(msg);
    }
    return 1;
  }

  const downloadAndVerifyTarball = async (destPath) => {
    const res = await fetch(target.tarballUrl, {
      headers: { 'User-Agent': `manifold-cli/${current}` },
    });
    if (!res.ok) {
      throw new Error(`Failed to download ${target.tarballUrl} (HTTP ${res.status})`);
    }
    const tarballBuffer = Buffer.from(await res.arrayBuffer());
    const assetName = basename(new URL(target.tarballUrl).pathname);

    if (!flags['no-verify-checksum']) {
      const requireSums =
        Boolean(flags['require-checksum']) ||
        compareSemver(target.version, FIRST_CHECKSUM_VERSION) >= 0;
      const sumsUrl = new URL('SHA256SUMS.txt', target.tarballUrl).toString();
      const sumsRes = await fetch(sumsUrl, {
        headers: { 'User-Agent': `manifold-cli/${current}` },
      });
      if (sumsRes.status === 404 && !requireSums) {
        console.warn(
          `Warning: ${sumsUrl} is not available for historical release manifold ${target.version}; skipping SHA-256 checksum verification.`,
        );
      } else if (!sumsRes.ok) {
        throw new Error(`Failed to download ${sumsUrl} (HTTP ${sumsRes.status})`);
      } else {
        const sums = parseSha256Sums(await sumsRes.text());
        const expected =
          sums.get(assetName) ??
          (assetName === 'manifold.tgz'
            ? sums.get(`shamanicarts-manifold-${target.version}.tgz`)
            : undefined);
        if (!expected) {
          throw new Error(
            `SHA256SUMS.txt has no entry for ${assetName}; refusing to install unverified archive`,
          );
        }
        verifyBufferSha256(tarballBuffer, expected, assetName);
      }
    }
    await writeFile(destPath, tarballBuffer);
  };

  if (kind === 'npm-global') {
    const isWin = process.platform === 'win32';
    const npmCmd = isWin ? 'npm.cmd' : 'npm';
    const npmStageDir = join(tmpdir(), `manifold-npm-upgrade-${process.pid}`);
    try {
      await mkdir(npmStageDir, { recursive: true });
      const localTarball = join(npmStageDir, 'manifold.tgz');
      await downloadAndVerifyTarball(localTarball);
      execFileSync(npmCmd, ['install', '-g', localTarball], {
        stdio: flags.json ? 'pipe' : 'inherit',
        shell: isWin,
      });
    } finally {
      await rm(npmStageDir, { recursive: true, force: true }).catch(() => {});
    }
    if (flags.json) {
      console.log(
        JSON.stringify(
          { ok: true, current, latest: target.version, installKind: kind, upgraded: true },
          null,
          2,
        ),
      );
    } else {
      console.log(`Upgraded manifold ${current} -> ${target.version}`);
    }
    return 0;
  }

  // Standalone install.sh layout (~/.local/share/manifold or MANIFOLD_INSTALL_DIR)
  const parentDir = dirname(PKG_DIR);
  const stageDir = join(parentDir, `.manifold-upgrade-${process.pid}`);
  const backupDir = join(parentDir, `.manifold-backup-${process.pid}`);
  try {
    await mkdir(stageDir, { recursive: true });
    const tarballPath = join(stageDir, 'manifold.tgz');
    await downloadAndVerifyTarball(tarballPath);
    execFileSync('tar', ['-xzf', tarballPath, '-C', stageDir], { stdio: 'pipe' });

    const extractedDir = join(stageDir, 'package');
    if (!existsSync(join(extractedDir, 'cli.js'))) {
      throw new Error('Downloaded archive is missing package/cli.js');
    }

    await rename(PKG_DIR, backupDir);
    try {
      await rename(extractedDir, PKG_DIR);
    } catch (swapErr) {
      await rename(backupDir, PKG_DIR).catch(() => {});
      throw swapErr;
    }
    await rm(backupDir, { recursive: true, force: true });

    if (flags.json) {
      console.log(
        JSON.stringify(
          { ok: true, current, latest: target.version, installKind: kind, upgraded: true },
          null,
          2,
        ),
      );
    } else {
      console.log(`Upgraded manifold ${current} -> ${target.version}`);
    }
    return 0;
  } finally {
    await rm(stageDir, { recursive: true, force: true }).catch(() => {});
  }
}
