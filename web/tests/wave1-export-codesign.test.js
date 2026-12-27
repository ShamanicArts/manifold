import assert from 'node:assert/strict';
import { test } from 'node:test';
import { adHocCodesignMacBundle as exportCodesignHelper } from '../../packages/manifold/cli/package-export.js';
import { adHocCodesignMacBundle } from '../../packages/manifold/cli/prebuilt-export.js';

test('adHocCodesignMacBundle runs ad-hoc codesign on darwin', () => {
  const calls = [];
  const notes = [];
  const result = adHocCodesignMacBundle('/tmp/Test Plugin.clap', {
    platform: 'darwin',
    runner(command, args) {
      calls.push([command, args]);
    },
    warn(message) {
      notes.push(message);
    },
  });

  assert.deepEqual(result, { signed: true, skipped: false });
  assert.equal(calls.length, 1);
  assert.equal(calls[0][0], 'codesign');
  assert.deepEqual(calls[0][1], ['--force', '--deep', '--sign', '-', '/tmp/Test Plugin.clap']);
  assert.deepEqual(notes, []);
});

test('adHocCodesignMacBundle skips codesign and emits a non-fatal note on non-darwin', () => {
  const calls = [];
  const notes = [];
  const result = adHocCodesignMacBundle('/tmp/Test Plugin.vst3', {
    platform: 'linux',
    runner(command, args) {
      calls.push([command, args]);
    },
    warn(message) {
      notes.push(message);
    },
  });

  assert.deepEqual(result, { signed: false, skipped: true });
  assert.equal(calls.length, 0);
  assert.equal(notes.length, 1);
  assert.match(notes[0], /codesign --force --deep --sign - \/tmp\/Test Plugin\.vst3/);
  assert.match(notes[0], /macOS/);
});

test('adHocCodesignMacBundle is re-exported by package-export.js', () => {
  assert.equal(exportCodesignHelper, adHocCodesignMacBundle);
});
