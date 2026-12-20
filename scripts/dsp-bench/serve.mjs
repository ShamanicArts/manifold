#!/usr/bin/env node
// Standalone zero-dependency Node HTTP server for Manifold DSP Bench reports.
// Features:
//   - RFC 7233 HTTP 206 byte-range streaming for instant WAV seeking / A-B switching
//   - Live JSON persistence for Blind A/B CMOS sessions at <dir>/blind-results.json
//     (GET /api/blind-results, POST /api/blind-results, DELETE /api/blind-results)
//   - Binds cleanly to 127.0.0.1 (or --host) with no external dependencies.
//
// Usage:
//   node scripts/dsp-bench/serve.mjs --dir <benchOutDir> [--port 4225] [--host 127.0.0.1]

import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.svg': 'image/svg+xml',
  '.wav': 'audio/wav',
  '.mp3': 'audio/mpeg',
  '.flac': 'audio/flac',
};

function parseArgs(argv) {
  const opts = { dir: '', port: 4225, host: '127.0.0.1' };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if ((a === '--dir' || a === '--out') && argv[i + 1]) opts.dir = path.resolve(argv[++i]);
    else if (a === '--port' && argv[i + 1]) opts.port = Number(argv[++i]);
    else if (a === '--host' && argv[i + 1]) opts.host = argv[++i];
  }
  if (!opts.dir || !fs.existsSync(opts.dir)) {
    console.error('Usage: node scripts/dsp-bench/serve.mjs --dir <benchOutDir> [--port 4225]');
    process.exit(2);
  }
  return opts;
}

function readResultsFile(filePath) {
  try {
    if (fs.existsSync(filePath)) {
      const parsed = JSON.parse(fs.readFileSync(filePath, 'utf8'));
      if (parsed && typeof parsed === 'object') return parsed;
    }
  } catch {
    // Fall through to empty store
  }
  return { version: 1, updatedAt: null, groups: {} };
}

function writeResultsAtomic(filePath, data) {
  const tmp = `${filePath}.tmp.${process.pid}`;
  fs.writeFileSync(tmp, JSON.stringify(data, null, 2) + '\n');
  fs.renameSync(tmp, filePath);
}

function sendJson(res, status, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    'Content-Length': Buffer.byteLength(body),
  });
  res.end(body);
}

function readBody(req, maxBytes = 2 * 1024 * 1024) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on('data', (chunk) => {
      size += chunk.length;
      if (size > maxBytes) {
        reject(new Error('Body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')));
    req.on('error', reject);
  });
}

function serveStaticFile(req, res, rootDir, urlPath) {
  const cleanRel = decodeURIComponent(urlPath === '/' ? '/index.html' : urlPath).replace(
    /^\/+/,
    '',
  );
  const absPath = path.resolve(rootDir, cleanRel);
  if (!absPath.startsWith(rootDir + path.sep) && absPath !== rootDir) {
    res.writeHead(403);
    res.end('Forbidden');
    return;
  }
  let stat;
  try {
    stat = fs.statSync(absPath);
  } catch {
    res.writeHead(404);
    res.end('Not found');
    return;
  }
  if (!stat.isFile()) {
    res.writeHead(404);
    res.end('Not found');
    return;
  }

  const ext = path.extname(absPath).toLowerCase();
  const contentType = MIME[ext] || 'application/octet-stream';
  const total = stat.size;
  const cacheControl = ext === '.html' || ext === '.json' ? 'no-cache' : 'public, max-age=3600';
  const range = req.headers.range;

  if (range && range.startsWith('bytes=')) {
    const match = /^bytes=(\d*)-(\d*)$/.exec(range.trim());
    if (!match) {
      res.writeHead(416, { 'Content-Range': `bytes */${total}` });
      res.end();
      return;
    }
    const start = match[1] === '' ? Math.max(0, total - Number(match[2])) : Number(match[1]);
    const end = match[2] === '' ? total - 1 : Math.min(total - 1, Number(match[2]));
    if (!Number.isFinite(start) || !Number.isFinite(end) || start > end || start >= total) {
      res.writeHead(416, { 'Content-Range': `bytes */${total}` });
      res.end();
      return;
    }
    res.writeHead(206, {
      'Content-Type': contentType,
      'Accept-Ranges': 'bytes',
      'Content-Range': `bytes ${start}-${end}/${total}`,
      'Content-Length': end - start + 1,
      'Cache-Control': cacheControl,
    });
    if (req.method === 'HEAD') {
      res.end();
      return;
    }
    fs.createReadStream(absPath, { start, end }).pipe(res);
    return;
  }

  res.writeHead(200, {
    'Content-Type': contentType,
    'Accept-Ranges': 'bytes',
    'Content-Length': total,
    'Cache-Control': cacheControl,
  });
  if (req.method === 'HEAD') {
    res.end();
    return;
  }
  fs.createReadStream(absPath).pipe(res);
}

const opts = parseArgs(process.argv.slice(2));
const resultsPath = path.join(opts.dir, 'blind-results.json');

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url || '/', `http://${req.headers.host || 'localhost'}`);

  if (url.pathname === '/api/blind-results') {
    if (req.method === 'GET') {
      sendJson(res, 200, readResultsFile(resultsPath));
      return;
    }
    if (req.method === 'POST') {
      try {
        const raw = await readBody(req);
        const body = JSON.parse(raw);
        if (!body || typeof body.groupKey !== 'string' || !Array.isArray(body.pairs)) {
          sendJson(res, 400, { error: 'Expected { groupKey, pairs, calibration, summary }' });
          return;
        }
        const store = readResultsFile(resultsPath);
        store.updatedAt = new Date().toISOString();
        store.groups[body.groupKey] = {
          updatedAt: store.updatedAt,
          revealed: Boolean(body.revealed),
          calibration: body.calibration || null,
          summary: body.summary || [],
          pairs: body.pairs,
        };
        writeResultsAtomic(resultsPath, store);
        sendJson(res, 200, { ok: true, updatedAt: store.updatedAt, path: resultsPath });
      } catch (err) {
        sendJson(res, 400, { error: String(err?.message || err) });
      }
      return;
    }
    if (req.method === 'DELETE') {
      const groupKey = url.searchParams.get('group');
      const store = readResultsFile(resultsPath);
      if (groupKey) {
        delete store.groups[groupKey];
      } else {
        store.groups = {};
      }
      store.updatedAt = new Date().toISOString();
      writeResultsAtomic(resultsPath, store);
      sendJson(res, 200, { ok: true, updatedAt: store.updatedAt });
      return;
    }
    res.writeHead(405);
    res.end('Method Not Allowed');
    return;
  }

  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405);
    res.end('Method Not Allowed');
    return;
  }

  serveStaticFile(req, res, opts.dir, url.pathname);
});

server.listen(opts.port, opts.host, () => {
  console.log(`Manifold DSP Bench server listening at http://${opts.host}:${opts.port}/`);
  console.log(`  Report root:   ${opts.dir}`);
  console.log(`  Blind results: ${resultsPath}`);
});
