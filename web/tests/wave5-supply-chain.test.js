import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, existsSync } from 'node:fs';
import { parseSha256Sums, verifyBufferSha256 } from '../../packages/manifold/cli/upgrade.js';

test('parseSha256Sums and verifyBufferSha256 verify valid buffers and refuse tampered ones', () => {
  const payload = Buffer.from('manifold-release-tarball-bytes-v1');
  const digest = createHash('sha256').update(payload).digest('hex');
  const sumsText = [
    `# comment line`,
    `${digest}  manifold.tgz`,
    `${digest} *shamanicarts-manifold-0.2.68.tgz`,
  ].join('\n');

  const map = parseSha256Sums(sumsText);
  assert.equal(map.get('manifold.tgz'), digest);
  assert.equal(map.get('shamanicarts-manifold-0.2.68.tgz'), digest);

  assert.equal(verifyBufferSha256(payload, digest, 'manifold.tgz'), digest);

  const tampered = Buffer.from(payload);
  tampered[0] ^= 0xff;
  assert.throws(
    () => verifyBufferSha256(tampered, digest, 'manifold.tgz'),
    /checksum|sha256|mismatch/i,
    'tampered tarball must fail SHA-256 verification',
  );
});

test('install.sh verifies SHA-256 checksums against SHA256SUMS.txt', () => {
  const sh = readFileSync(new URL('../../install.sh', import.meta.url), 'utf8');
  assert.match(sh, /SHA256SUMS\.txt/, 'install.sh must fetch SHA256SUMS.txt');
  assert.match(sh, /sha256sum|shasum/, 'install.sh must verify SHA-256 digest');
});

test('publish-jsr.yml emits SHA256SUMS.txt and supply-chain config files exist', () => {
  const pub = readFileSync(
    new URL('../../.github/workflows/publish-jsr.yml', import.meta.url),
    'utf8',
  );
  assert.match(pub, /SHA256SUMS\.txt/, 'publish-jsr.yml must generate and upload SHA256SUMS.txt');

  const denyUrl = new URL('../../deny.toml', import.meta.url);
  assert.ok(existsSync(denyUrl), 'deny.toml must exist');
  const deny = readFileSync(denyUrl, 'utf8');
  assert.match(deny, /"MIT"/, 'deny.toml must allow MIT');
  assert.match(deny, /GPL|allow\s*=/i, 'deny.toml must enforce license policy');

  assert.ok(
    existsSync(new URL('../../.github/CODEOWNERS', import.meta.url)),
    '.github/CODEOWNERS must exist',
  );

  const ci = readFileSync(new URL('../../.github/workflows/ci.yml', import.meta.url), 'utf8');
  assert.match(ci, /clap-validator/, 'ci.yml must include clap-validator verification');
});
