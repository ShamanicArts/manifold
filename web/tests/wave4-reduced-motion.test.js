import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { prefersReducedMotion, onReducedMotionChange } from '../../packages/manifold/ui/a11y.js';
import {
  prefersReducedMotion as reExportedPrefersReducedMotion,
  onReducedMotionChange as reExportedOnReducedMotionChange,
} from '../../packages/manifold/ui/index.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function createMatchMediaMock({ matches = false, legacy = false, withEventTarget = true } = {}) {
  const listeners = new Set();
  const legacyListeners = new Set();
  const mql = {
    matches,
    media: '(prefers-reduced-motion: reduce)',
  };
  if (withEventTarget) {
    if (!legacy) {
      mql.addEventListener = (type, listener) => {
        if (type === 'change') listeners.add(listener);
      };
      mql.removeEventListener = (type, listener) => {
        if (type === 'change') listeners.delete(listener);
      };
    }
  }
  if (legacy) {
    mql.addListener = (listener) => legacyListeners.add(listener);
    mql.removeListener = (listener) => legacyListeners.delete(listener);
  }
  const fire = (nextMatches) => {
    mql.matches = nextMatches;
    const event = { matches: nextMatches };
    for (const listener of [...listeners, ...legacyListeners]) listener(event);
  };
  const win = { matchMedia: () => mql };
  return { win, mql, fire, listeners, legacyListeners };
}

test('prefersReducedMotion returns false when window or matchMedia is absent', () => {
  assert.equal(prefersReducedMotion(undefined), false);
  assert.equal(prefersReducedMotion(null), false);
  assert.equal(prefersReducedMotion({}), false);
  assert.equal(prefersReducedMotion({ matchMedia: 'not-a-function' }), false);
  assert.equal(
    prefersReducedMotion(
      Object.defineProperty({}, 'matchMedia', {
        get() {
          throw new Error('blocked');
        },
      }),
    ),
    false,
  );
});

test('prefersReducedMotion reflects matchMedia matches state', () => {
  const matching = createMatchMediaMock({ matches: true });
  assert.equal(prefersReducedMotion(matching.win), true);
  const notMatching = createMatchMediaMock({ matches: false });
  assert.equal(prefersReducedMotion(notMatching.win), false);
});

test('onReducedMotionChange subscribes with addEventListener and stops after unsubscribe', () => {
  const { win, fire, listeners } = createMatchMediaMock({ matches: false });
  const seen = [];
  const unsubscribe = onReducedMotionChange((value) => seen.push(value), win);
  assert.equal(listeners.size, 1);

  fire(true);
  fire(false);
  assert.deepEqual(seen, [true, false]);

  unsubscribe();
  assert.equal(listeners.size, 0);
  fire(true);
  assert.deepEqual(seen, [true, false]);

  // Unsubscribe is idempotent.
  unsubscribe();
  unsubscribe();
  assert.equal(listeners.size, 0);
});

test('onReducedMotionChange supports legacy addListener/removeListener', () => {
  const { win, fire, legacyListeners } = createMatchMediaMock({ matches: true, legacy: true });
  const seen = [];
  const unsubscribe = onReducedMotionChange((value) => seen.push(value), win);
  assert.equal(legacyListeners.size, 1);

  fire(false);
  assert.deepEqual(seen, [false]);

  unsubscribe();
  assert.equal(legacyListeners.size, 0);
  fire(true);
  assert.deepEqual(seen, [false]);

  unsubscribe();
  assert.equal(legacyListeners.size, 0);
});

test('onReducedMotionChange is a no-op without matchMedia', () => {
  const listener = () => {
    throw new Error('should not be called');
  };
  const unsubscribe = onReducedMotionChange(listener, undefined);
  assert.equal(typeof unsubscribe, 'function');
  unsubscribe();
  assert.equal(prefersReducedMotion(), false);
});

test('index.js re-exports prefersReducedMotion and onReducedMotionChange', () => {
  assert.equal(reExportedPrefersReducedMotion, prefersReducedMotion);
  assert.equal(reExportedOnReducedMotionChange, onReducedMotionChange);
});

test('manifold-ui.css includes prefers-reduced-motion media query', async () => {
  const css = await readFile(resolve(REPO_ROOT, 'packages/manifold/ui/manifold-ui.css'), 'utf8');
  assert.match(css, /@media\s*\(prefers-reduced-motion:\s*reduce\)/);
  assert.match(css, /animation-duration:\s*0\.01ms\s*!important/);
  assert.match(css, /animation-iteration-count:\s*1\s*!important/);
  assert.match(css, /transition-duration:\s*0\.01ms\s*!important/);
  assert.match(css, /scroll-behavior:\s*auto\s*!important/);
  assert.match(css, /\.mf-mod-pie-layer/);
  assert.match(css, /\.mf-mod-cursor-ring/);
  assert.match(css, /\.mf-mod-scrub-hud/);
});
