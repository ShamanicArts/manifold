// `manifold upgrade` (alias `update`): upgrade the standalone global Manifold CLI.
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, rename, rm, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { PKG_DIR, PKG_META } from './shared.js';

const REPO = 'ShamanicArts/manifold';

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

  if (kind === 'npm-global') {
    const isWin = process.platform === 'win32';
    const npmCmd = isWin ? 'npm.cmd' : 'npm';
    execFileSync(npmCmd, ['install', '-g', target.tarballUrl], {
      stdio: flags.json ? 'pipe' : 'inherit',
      shell: isWin,
    });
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
    const res = await fetch(target.tarballUrl, {
      headers: { 'User-Agent': `manifold-cli/${current}` },
    });
    if (!res.ok) {
      throw new Error(`Failed to download ${target.tarballUrl} (HTTP ${res.status})`);
    }
    const tarballPath = join(stageDir, 'manifold.tgz');
    await writeFile(tarballPath, Buffer.from(await res.arrayBuffer()));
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
