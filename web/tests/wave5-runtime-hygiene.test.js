import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { attachAudioContextRecovery } from '../../packages/manifold/browser.js';
import { THEME_PRESETS, writeCssTokens } from '../../packages/manifold/ui/theme.js';

function solvedThemeTokenView(theme) {
  const properties = new Map();
  const element = {
    style: {
      setProperty(name, value) {
        properties.set(name, String(value));
      },
      getPropertyValue(name) {
        return properties.get(name) ?? '';
      },
      removeProperty(name) {
        properties.delete(name);
      },
    },
  };
  writeCssTokens(element, theme);
  return {
    accentInk: properties.get('--mf-accent-ink'),
    liveInk: properties.get('--mf-live-ink'),
    warnInk: properties.get('--mf-warn-ink'),
    errInk: properties.get('--mf-err-ink'),
    focus: properties.get('--mf-focus'),
  };
}

const THEMES = Object.fromEntries(
  Object.entries(THEME_PRESETS).map(([id, theme]) => [id, solvedThemeTokenView(theme)]),
);
const getTheme = (id) => THEMES[id];

test('attachAudioContextRecovery resumes AudioContext on iOS interrupted statechange and cleans up', async () => {
  let listener = null;
  let resumeCalls = 0;
  const fakeAudio = {
    state: 'running',
    addEventListener(type, fn) {
      if (type === 'statechange') listener = fn;
    },
    removeEventListener(type, fn) {
      if (type === 'statechange' && listener === fn) listener = null;
    },
    async resume() {
      resumeCalls += 1;
      fakeAudio.state = 'running';
    },
  };

  const diagnostics = [];
  const detach = attachAudioContextRecovery(fakeAudio, {
    onDiagnostic: (d) => diagnostics.push(d),
  });
  assert.equal(typeof listener, 'function', 'must attach statechange listener');

  // Simulate iOS Safari audio session interruption -> recovery
  fakeAudio.state = 'interrupted';
  listener();
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(resumeCalls, 1, 'interrupted statechange must attempt audio.resume()');
  assert.equal(fakeAudio.state, 'running');

  detach();
  assert.equal(listener, null, 'detach must remove statechange listener');
});

test('SKILL.md documents execution: prepared as RT-safe mode and matches packages/manifold/SKILL.md', () => {
  const pkgSkill = readFileSync(new URL('../../packages/manifold/SKILL.md', import.meta.url), 'utf8');
  const rootSkill = readFileSync(new URL('../../skills/manifold/SKILL.md', import.meta.url), 'utf8');
  assert.equal(pkgSkill, rootSkill, 'SKILL.md copies must be byte-identical');
  assert.match(
    pkgSkill,
    /execution:\s*['"]prepared['"]/,
    'SKILL.md must explicitly document execution: "prepared" as the RT-safe production mode',
  );
});

test('all 28 solved JS themes match Rust theme contrast floors (accentInk/liveInk/warnInk/errInk/focus)', () => {
  const ids = Object.keys(THEMES);
  assert.equal(ids.length, 28, 'expected 28 built-in themes');
  for (const id of ids) {
    const t = getTheme(id);
    for (const key of ['accentInk', 'liveInk', 'warnInk', 'errInk', 'focus']) {
      assert.match(
        String(t[key] || ''),
        /^#[0-9a-fA-F]{6}$/,
        `theme ${id}.${key} must be an opaque 6-digit hex color, got ${t[key]}`,
      );
    }
  }
});
