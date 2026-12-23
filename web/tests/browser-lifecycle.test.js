import assert from 'node:assert/strict';
import test from 'node:test';
import { createInstrument, voiceSynth } from '@shamanicarts/manifold';
import {
  configurePlaybackAudioSession,
  createAudioSession,
  startInstrument,
} from '@shamanicarts/manifold/browser';

function minimalSynth() {
  const synth = createInstrument({ id: 'lifecycle-test-synth', name: 'Lifecycle Test Synth' });
  const voice = synth.add('voice', voiceSynth);
  synth.connect(synth.inputs.midi, voice.inputs.midi);
  synth.connect(voice.outputs.out, synth.outputs.audio);
  return synth;
}

function withMockedBrowserGlobals(overrides, fn) {
  const keys = ['AudioContext', 'webkitAudioContext', 'document', 'navigator'];
  const saved = new Map();
  for (const key of keys) {
    saved.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
  }
  const restore = () => {
    for (const key of keys) {
      const desc = saved.get(key);
      if (desc) Object.defineProperty(globalThis, key, desc);
      else delete globalThis[key];
    }
  };
  for (const [key, value] of Object.entries(overrides)) {
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
      enumerable: true,
    });
  }
  return Promise.resolve().then(fn).finally(restore);
}

test('startInstrument rejects on resume timeout, closes owned context, and absorbs late resume rejection', async () => {
  const unhandled = [];
  const onUnhandled = (reason) => unhandled.push(reason);
  process.on('unhandledRejection', onUnhandled);

  let rejectLateResume;
  let closeCalls = 0;
  const diagnostics = [];

  class HangingResumeContext {
    state = 'suspended';
    sampleRate = 48_000;
    audioWorklet = { addModule: async () => {} };
    destination = {};
    resume() {
      return new Promise((_, reject) => {
        rejectLateResume = reject;
      });
    }
    async close() {
      closeCalls += 1;
      this.state = 'closed';
    }
  }

  try {
    await withMockedBrowserGlobals({ AudioContext: HangingResumeContext }, async () => {
      await assert.rejects(
        () =>
          startInstrument(minimalSynth(), {
            resumeTimeoutMs: 25,
            onDiagnostic: (entry) => diagnostics.push(entry),
          }),
        /AudioContext\.resume\(\) did not complete/,
      );
      assert.equal(closeCalls, 1, 'owned context must close when startup times out');

      // Simulate browser rejecting resume() AFTER close() / timeout.
      rejectLateResume(new Error('InvalidStateError: context closed'));
      await new Promise((r) => setTimeout(r, 15));

      assert.equal(unhandled.length, 0, 'late resume rejection must not become unhandled');
      assert.ok(
        diagnostics.some((d) => d.phase === 'resume-late-error'),
        'late resume rejection must be surfaced through onDiagnostic',
      );
    });
  } finally {
    process.off('unhandledRejection', onUnhandled);
  }
});

test('startInstrument preserves original startup error when cleanup fails and never closes borrowed context', async () => {
  const diagnostics = [];
  let ownedCloseAttempts = 0;

  class FailingResumeAndCloseContext {
    state = 'suspended';
    sampleRate = 48_000;
    audioWorklet = { addModule: async () => {} };
    destination = {};
    async resume() {
      throw new Error('autoplay-root-cause');
    }
    async close() {
      ownedCloseAttempts += 1;
      throw new Error('secondary-cleanup-failure');
    }
  }

  await withMockedBrowserGlobals({ AudioContext: FailingResumeAndCloseContext }, async () => {
    await assert.rejects(
      () =>
        startInstrument(minimalSynth(), {
          resumeTimeoutMs: 50,
          onDiagnostic: (entry) => diagnostics.push(entry),
        }),
      /autoplay-root-cause/,
    );
    assert.equal(ownedCloseAttempts, 1);
    assert.ok(
      diagnostics.some(
        (d) => d.phase === 'startup-cleanup' && d.message.includes('secondary-cleanup-failure'),
      ),
      'cleanup failure must be recorded without masking original startup error',
    );
  });

  // Borrowed context must NEVER be closed on startup failure.
  let borrowedCloseCalls = 0;
  const borrowed = {
    state: 'suspended',
    sampleRate: 48_000,
    audioWorklet: { addModule: async () => {} },
    destination: {},
    async resume() {
      throw new Error('borrowed-resume-rejected');
    },
    async close() {
      borrowedCloseCalls += 1;
    },
  };
  await assert.rejects(
    () => startInstrument(minimalSynth(), { context: borrowed, resumeTimeoutMs: 50 }),
    /borrowed-resume-rejected/,
  );
  assert.equal(borrowedCloseCalls, 0, 'borrowed AudioContext must never be closed by start()');
});

test('createAudioSession arms gesture recovery on timeout and reports non-fatal lifecycle diagnostics', async () => {
  const diagnostics = [];
  const docListeners = new Map();
  let resumeCalls = 0;
  let closeCalls = 0;

  class SessionContext {
    state = 'suspended';
    sampleRate = 48_000;
    audioWorklet = { addModule: async () => {} };
    destination = {};
    addEventListener() {}
    resume() {
      resumeCalls += 1;
      if (resumeCalls <= 2) {
        return new Promise(() => {}); // hang past unlock timeout
      }
      if (resumeCalls === 3) {
        throw new Error('gesture-resume-sync-throw');
      }
      if (resumeCalls === 4) {
        return Promise.reject(new Error('gesture-resume-denied'));
      }
      this.state = 'running';
      return Promise.resolve();
    }
    async close() {
      closeCalls += 1;
      throw new Error('close-failed-nonfatal');
    }
  }

  const fakeDoc = {
    addEventListener(type, fn) {
      docListeners.set(type, fn);
    },
    removeEventListener(type, fn) {
      if (docListeners.get(type) === fn) docListeners.delete(type);
    },
  };

  let audioSessionWrites = 0;
  const fakeNavigator = {
    audioSession: {
      set type(_) {
        audioSessionWrites += 1;
        throw new Error('audioSession-readonly');
      },
    },
  };

  await withMockedBrowserGlobals(
    { AudioContext: SessionContext, document: fakeDoc, navigator: fakeNavigator },
    async () => {
      const directDiag = [];
      assert.equal(
        configurePlaybackAudioSession((entry) => directDiag.push(entry)),
        false,
      );
      assert.equal(directDiag.length, 1);
      assert.equal(typeof directDiag[0].time, 'number');

      audioSessionWrites = 0;
      const session = createAudioSession({
        resumeTimeoutMs: 25,
        onDiagnostic: (entry) => diagnostics.push(entry),
      });
      session.onStateChange(() => {
        throw new Error('listener-boom');
      });

      const ctx = await session.unlock();
      // Repeated unlock() on an existing context must not emit duplicate audio-session diagnostics.
      await session.unlock();
      assert.equal(ctx.state, 'suspended');
      assert.equal(docListeners.size, 3, 'gesture recovery listeners must be armed on timeout');
      assert.equal(audioSessionWrites, 1, 'audioSession should be configured once per context');
      assert.equal(
        diagnostics.filter((d) => d.phase === 'audio-session').length,
        1,
        'audio-session diagnostic must fire once, not multiple times',
      );
      assert.ok(diagnostics.every((d) => typeof d.time === 'number'));
      assert.ok(diagnostics.some((d) => d.phase === 'resume-timeout'));
      assert.ok(diagnostics.some((d) => d.phase === 'state-listener'));

      // First gesture throws synchronously from ctx.resume() -> caught & recorded without escaping.
      assert.doesNotThrow(() => docListeners.get('click')());
      assert.ok(
        diagnostics.some(
          (d) => d.phase === 'gesture-resume' && d.message.includes('gesture-resume-sync-throw'),
        ),
      );
      assert.equal(docListeners.size, 3);

      // Second gesture rejects asynchronously -> observed via diagnostic, stays armed.
      docListeners.get('touchend')();
      await new Promise((r) => setTimeout(r, 10));
      assert.ok(
        diagnostics.some(
          (d) => d.phase === 'gesture-resume' && d.message.includes('gesture-resume-denied'),
        ),
      );
      assert.equal(docListeners.size, 3);

      // Third gesture succeeds -> disarms listeners.
      docListeners.get('keydown')();
      await new Promise((r) => setTimeout(r, 10));
      assert.equal(session.state, 'running');
      assert.equal(docListeners.size, 0);

      // Close observes non-fatal close error without throwing.
      await session.close();
      assert.equal(closeCalls, 1);
      assert.equal(session.state, 'closed');
      assert.ok(session.diagnostics.some((d) => d.phase === 'close-context'));
    },
  );
});

test('startInstrument emits audio-session diagnostic at most once (no BrowserGraphHost duplicate)', async () => {
  const diagnostics = [];
  let audioSessionWrites = 0;

  class FastFailContext {
    state = 'suspended';
    sampleRate = 48_000;
    audioWorklet = { addModule: async () => {} };
    destination = {};
    async resume() {
      throw new Error('fail-fast');
    }
    async close() {
      this.state = 'closed';
    }
  }

  const fakeNavigator = {
    audioSession: {
      set type(_) {
        audioSessionWrites += 1;
        throw new Error('audioSession-readonly');
      },
    },
  };

  await withMockedBrowserGlobals(
    { AudioContext: FastFailContext, navigator: fakeNavigator },
    async () => {
      await assert.rejects(
        () =>
          startInstrument(minimalSynth(), {
            onDiagnostic: (entry) => diagnostics.push(entry),
          }),
        /fail-fast/,
      );
      assert.equal(audioSessionWrites, 1);
      assert.equal(diagnostics.filter((d) => d.phase === 'audio-session').length, 1);
    },
  );
});
