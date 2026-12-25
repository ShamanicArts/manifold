import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';
import { PreparedGraphRuntime } from '../../packages/manifold/prepared-runtime.js';
import { BrowserGraphHost } from '../../packages/manifold/graph-host.js';

const PROCESSOR_SOURCE = fs.readFileSync(
  new URL('../../packages/manifold/prepared-processor.js', import.meta.url),
  'utf8',
);

const CAPACITY = 2048;

function createProcessorHarness({
  sampleRate = 48000,
  usePerformanceNow = true,
  clockNowMs = () => 0,
  onProcess = null,
  includeOverloadExport = true,
} = {}) {
  let RegisteredClass = null;
  const postedMessages = [];
  const overloadCalls = [];

  class AudioWorkletProcessor {
    constructor() {
      this.port = {
        onmessage: null,
        postMessage(msg) {
          postedMessages.push(msg);
        },
      };
    }
  }

  const sandbox = {
    AudioWorkletProcessor,
    registerProcessor(_name, cls) {
      RegisteredClass = cls;
    },
    currentFrame: 0,
    sampleRate,
    Date: {
      now: () => Math.floor(clockNowMs()),
    },
    Int32Array,
    Uint32Array,
    Uint16Array,
    Float32Array,
    Float64Array,
    Uint8Array,
    SharedArrayBuffer,
    ArrayBuffer,
    Atomics,
    Math,
    Number,
    Array,
    Object,
    Map,
    Set,
    Error,
    RangeError,
    TypeError,
    Promise,
    WebAssembly: {
      Memory: WebAssembly.Memory,
      Instance: class FakeInstance {
        constructor(_module, imports) {
          const memory = imports.env.memory;
          const exports = {
            memory,
            __tls_size: { value: 64 },
            __tls_align: { value: 8 },
            __stack_pointer: { value: 0 },
            __wasm_init_tls() {},
            manifold_version: () => 5,
            manifold_prepared_version: () => 5,
            manifold_prepared_allocate: () => 4096,
            manifold_prepared_transfer: () => 0,
            manifold_prepared_parameter_target: () => 0,
            manifold_prepared_process: (handle, frames) => {
              if (onProcess) onProcess(handle, frames, memory);
              return 1;
            },
          };
          if (includeOverloadExport) {
            exports.manifold_prepared_set_overload_tier = (handle, tier) => {
              overloadCalls.push({ handle, tier });
            };
          }
          this.exports = exports;
        }
      },
    },
    console,
  };

  if (usePerformanceNow) {
    sandbox.performance = { now: () => clockNowMs() };
  }

  vm.runInNewContext(PROCESSOR_SOURCE, sandbox, { filename: 'prepared-processor.js' });
  assert.ok(RegisteredClass, 'ManifoldPreparedProcessor must register');

  const memory = new WebAssembly.Memory({ initial: 32, maximum: 64, shared: true });
  const controlSab = new SharedArrayBuffer(32 * 4);
  const control = new Int32Array(controlSab);
  const inputPtr = 65536;
  const outputPtr = inputPtr + CAPACITY * 4 * 4;

  const processor = new RegisteredClass({
    processorOptions: {
      module: {},
      memory,
      control: controlSab,
      controlRing: null,
      telemetry: null,
    },
  });

  function publishGraph(handle, requestId = handle, { allowIdle = false } = {}) {
    const parameterBank = new SharedArrayBuffer(4);
    processor.port.onmessage({
      data: {
        type: 'publish',
        handle,
        requestId,
        inputPtr,
        outputPtr,
        parameterBank,
        parameters: [],
        nodes: [],
        io: null,
        endpoints: [],
        allowIdle,
      },
    });
  }

  function runBlock(frames = 128) {
    const outL = new Float32Array(frames);
    const outR = new Float32Array(frames);
    processor.process([], [[outL, outR]]);
    sandbox.currentFrame += frames;
    return [outL, outR];
  }

  const outputView = () => new Float32Array(memory.buffer, outputPtr, CAPACITY * 2);

  return {
    processor,
    control,
    memory,
    outputView,
    overloadCalls,
    postedMessages,
    publishGraph,
    runBlock,
  };
}

test('PC-061: 32-block rolling window measures accurate sub-100us avgBlockUs under 1ms quantized Date.now()', () => {
  // Simulate Chromium AudioWorkletGlobalScope (no performance.now -> 1ms integer Date.now())
  // with blocks running every 2.6667ms (128 @ 48kHz) and doing 62.5us of work.
  let wallMs = 0.0;
  let processWorkMs = 0.0625;
  const harness = createProcessorHarness({
    sampleRate: 48000,
    usePerformanceNow: false,
    clockNowMs: () => wallMs,
    onProcess: () => {
      wallMs += processWorkMs;
    },
  });
  harness.publishGraph(1, 1, { allowIdle: true });

  const rt = new PreparedGraphRuntime({ sampleRate: 48000, audioWorklet: {} });
  rt.control = harness.control;

  let sawZeroBlock = false;
  let sawOneMsBlock = false;
  // Drive 64 blocks with deterministic phase so exactly 2 of every 32 blocks straddle a 1ms tick
  // (using a 1/16 ms work window across evenly distributed fractional millisecond start phases).
  for (let i = 0; i < 64; i++) {
    // Place block start at i/32 fractional ms; with 0.0625ms (2/32 ms) duration,
    // blocks where frac in [30/32, 31/32] straddle the integer boundary => 2 per 32 blocks.
    const whole = i * 3;
    const frac = (i % 32) / 32;
    wallMs = whole + frac;
    harness.runBlock(128);
    const lastUs = Atomics.load(harness.control, 24);
    if (lastUs === 0) sawZeroBlock = true;
    if (lastUs === 1000) sawOneMsBlock = true;
  }

  assert.ok(sawZeroBlock, 'quantized Date.now() should produce 0us single-block readings');
  assert.ok(sawOneMsBlock, 'quantized Date.now() should produce 1000us single-block readings');

  const tel = rt.readCpuTelemetry();
  // Exact 2 ms accumulated over 32 blocks => 62.5 us average -> rounds to 63 us.
  assert.equal(tel.avgBlockUs, 63, `expected 63us rolling avg, got ${tel.avgBlockUs}us`);
  assert.ok(tel.avgBlockUs > 0 && tel.avgBlockUs < 100, 'avgBlockUs must resolve sub-100us');
  const expectedLoad = 62.5 / ((128 / 48000) * 1_000_000);
  assert.ok(
    Math.abs(tel.avgCpuLoad - expectedLoad) < 0.0005,
    `expected avgCpuLoad ~${expectedLoad.toFixed(4)}, got ${tel.avgCpuLoad}`,
  );
  assert.equal(tel.overloadLevel, 0);
  assert.equal(tel.overloadEvents, 0);
});

test('PC-061: hysteresis overload controller escalates 0 -> 1 -> 2, invokes Wasm hook, and recovers 2 -> 1 -> 0 after ~750ms below 60%', () => {
  let clockMs = 0;
  let blockDurationMs = 0.25; // ~9.4% load at 48k/128 (budget = 2.6667ms)
  const harness = createProcessorHarness({
    sampleRate: 48000,
    usePerformanceNow: true,
    clockNowMs: () => clockMs,
    onProcess: () => {
      clockMs += blockDurationMs;
    },
  });
  harness.publishGraph(7, 1, { allowIdle: true });
  assert.deepEqual(harness.overloadCalls, [{ handle: 7, tier: 0 }]);

  const rt = new PreparedGraphRuntime({ sampleRate: 48000, audioWorklet: {} });
  rt.control = harness.control;

  // Fill 32-block window at low load (10%).
  for (let i = 0; i < 32; i++) harness.runBlock(128);
  assert.equal(rt.readCpuTelemetry().overloadLevel, 0);
  assert.equal(rt.readCpuTelemetry().overloadEvents, 0);

  // Brief high-load burst (4 blocks at 95%): should NOT escalate to Tier 1.
  blockDurationMs = 2.53;
  for (let i = 0; i < 4; i++) harness.runBlock(128);
  blockDurationMs = 0.25;
  for (let i = 0; i < 32; i++) harness.runBlock(128);
  assert.equal(rt.readCpuTelemetry().overloadLevel, 0, 'short burst must not trigger Tier 1');

  // Sustained >85% load (~90% = 2.4ms) -> wait for rolling avg to exceed 85% + 8 consecutive blocks.
  blockDurationMs = 2.4;
  for (let i = 0; i < 40; i++) harness.runBlock(128);
  let tel = rt.readCpuTelemetry();
  assert.equal(tel.overloadLevel, 1, 'sustained ~90% load should enter Tier 1');
  assert.equal(tel.overloadEvents, 1);
  assert.deepEqual(harness.overloadCalls.at(-1), { handle: 7, tier: 1 });

  // Staying at 90% (<= 98%) must NOT escalate to Tier 2.
  for (let i = 0; i < 30; i++) harness.runBlock(128);
  assert.equal(rt.readCpuTelemetry().overloadLevel, 1);

  // Sustained >98% load (~105% = 2.8ms) -> escalates 1 -> 2 after 6 consecutive blocks > 98%.
  blockDurationMs = 2.8;
  for (let i = 0; i < 40; i++) harness.runBlock(128);
  tel = rt.readCpuTelemetry();
  assert.equal(tel.overloadLevel, 2, 'sustained ~105% load should enter Tier 2');
  assert.equal(tel.overloadEvents, 2);
  assert.deepEqual(harness.overloadCalls.at(-1), { handle: 7, tier: 2 });

  // Deadband check: load drops to 72% (between 60% and 85%) for 400 blocks (~1.07s).
  // Must stay firmly at Tier 2 with zero chatter/oscillation.
  blockDurationMs = 1.92;
  const callsBeforeDeadband = harness.overloadCalls.length;
  for (let i = 0; i < 400; i++) harness.runBlock(128);
  assert.equal(rt.readCpuTelemetry().overloadLevel, 2, '72% deadband must not recover');
  assert.equal(harness.overloadCalls.length, callsBeforeDeadband, 'no chatter in deadband');

  // Drop below 60% (~30% = 0.8ms): first settle rolling window below 60%, then verify ~750ms (~281 blocks) gate.
  blockDurationMs = 0.8;
  // Wait until rolling avg drops below 0.60, counting how many blocks ran below 0.60.
  let below60Blocks = 0;
  while (below60Blocks < 200) {
    harness.runBlock(128);
    if (rt.readCpuTelemetry().avgCpuLoad < 0.6) below60Blocks++;
  }
  assert.equal(
    rt.readCpuTelemetry().overloadLevel,
    2,
    'must still be Tier 2 after only 200 blocks (< 750ms) below 60%',
  );

  // Interrupt recovery with a brief blip to 68% -> streak resets!
  blockDurationMs = 2.2;
  while (rt.readCpuTelemetry().avgCpuLoad < 0.62) harness.runBlock(128);
  blockDurationMs = 0.8;
  below60Blocks = 0;
  while (below60Blocks < 200) {
    harness.runBlock(128);
    if (rt.readCpuTelemetry().avgCpuLoad < 0.6) below60Blocks++;
  }
  assert.equal(
    rt.readCpuTelemetry().overloadLevel,
    2,
    'interrupted recovery streak must restart the ~750ms timer',
  );

  // Finish remaining blocks to cross 281 consecutive blocks below 60% -> steps 2 -> 1!
  for (let i = 0; i < 90; i++) harness.runBlock(128);
  tel = rt.readCpuTelemetry();
  assert.equal(tel.overloadLevel, 1, 'should step cleanly 2 -> 1 after ~750ms below 60%');
  assert.equal(tel.overloadEvents, 2, 'recovery must not increment overloadEvents');
  assert.deepEqual(harness.overloadCalls.at(-1), { handle: 7, tier: 1 });

  // Must remain Tier 1 for another ~281 blocks before stepping 1 -> 0.
  for (let i = 0; i < 200; i++) harness.runBlock(128);
  assert.equal(rt.readCpuTelemetry().overloadLevel, 1, 'still Tier 1 before second 750ms window');
  for (let i = 0; i < 100; i++) harness.runBlock(128);
  tel = rt.readCpuTelemetry();
  assert.equal(tel.overloadLevel, 0, 'should step cleanly 1 -> 0 after second ~750ms window');
  assert.equal(tel.overloadEvents, 2);
  assert.deepEqual(harness.overloadCalls.at(-1), { handle: 7, tier: 0 });
});

test('PC-061: processor guards missing manifold_prepared_set_overload_tier export and supports manual override, graph swap & resetCpuTelemetry()', () => {
  // 1. Standalone compatibility when Rust Wasm does NOT yet export manifold_prepared_set_overload_tier.
  let clockMs = 0;
  const legacy = createProcessorHarness({
    usePerformanceNow: true,
    clockNowMs: () => clockMs,
    onProcess: () => {
      clockMs += 2.8;
    },
    includeOverloadExport: false,
  });
  legacy.publishGraph(1, 1, { allowIdle: true });
  for (let i = 0; i < 50; i++) legacy.runBlock(128);
  assert.equal(
    Atomics.load(legacy.control, 30),
    2,
    'SAB overloadLevel still tracks without export',
  );

  // 2. Graph swap & manual override + resetCpuTelemetry().
  let t = 0;
  const harness = createProcessorHarness({
    usePerformanceNow: true,
    clockNowMs: () => t,
    onProcess: () => {
      t += 2.8;
    },
    includeOverloadExport: true,
  });
  harness.publishGraph(10, 1, { allowIdle: true });
  for (let i = 0; i < 50; i++) harness.runBlock(128);
  assert.equal(Atomics.load(harness.control, 30), 2);

  // Swapping to a new graph resets automatic overload tier to 0 and informs the new handle.
  harness.publishGraph(11, 2, { allowIdle: false });
  harness.runBlock(128);
  assert.ok(
    harness.overloadCalls.some((c) => c.handle === 11 && c.tier === 0),
    'new handle activation must invoke manifold_prepared_set_overload_tier(11, 0)',
  );

  // Manual override applies immediately and persists across graph swap until reset.
  harness.processor.port.onmessage({
    data: { type: 'set-overload-tier', tier: 2, requestId: 99 },
  });
  assert.deepEqual(harness.overloadCalls.at(-1), { handle: 11, tier: 2 });
  assert.equal(Atomics.load(harness.control, 30), 2);

  harness.publishGraph(12, 3, { allowIdle: true });
  assert.deepEqual(harness.overloadCalls.at(-1), { handle: 12, tier: 2 });

  // Reset clears counters, rolling window, manual override, and resets handle tier to 0.
  harness.processor.port.onmessage({ data: { type: 'reset-cpu-telemetry', requestId: 100 } });
  assert.equal(Atomics.load(harness.control, 24), 0);
  assert.equal(Atomics.load(harness.control, 25), 0);
  assert.equal(Atomics.load(harness.control, 26), 0);
  assert.equal(Atomics.load(harness.control, 28), 0);
  assert.equal(Atomics.load(harness.control, 29), 0);
  assert.equal(Atomics.load(harness.control, 30), 0);
  assert.equal(Atomics.load(harness.control, 31), 0);
  assert.deepEqual(harness.overloadCalls.at(-1), { handle: 12, tier: 0 });
});

test('PC-061: output sanitizer zeroes NaN/Infinity, clamps ±16 runaways, and leaves normal finite audio bit-identical', () => {
  const expectedNormalL = new Float32Array(128);
  const expectedNormalR = new Float32Array(128);
  for (let i = 0; i < 128; i++) {
    expectedNormalL[i] = Math.fround(Math.sin(i * 0.17) * 0.95);
    expectedNormalR[i] = Math.fround(Math.cos(i * 0.23) * 15.75);
  }
  expectedNormalL[10] = 16.0;
  expectedNormalL[11] = -16.0;
  expectedNormalL[12] = 0.0;
  expectedNormalL[13] = -0.0;

  let mode = 'normal';
  const harness = createProcessorHarness({
    onProcess: (_handle, frames) => {
      const out = harness.outputView();
      if (mode === 'normal') {
        for (let i = 0; i < frames; i++) {
          out[i] = expectedNormalL[i];
          out[CAPACITY + i] = expectedNormalR[i];
        }
      } else if (mode === 'poison') {
        for (let i = 0; i < frames; i++) {
          out[i] = expectedNormalL[i];
          out[CAPACITY + i] = expectedNormalR[i];
        }
        out[0] = Number.NaN;
        out[1] = Number.POSITIVE_INFINITY;
        out[2] = Number.NEGATIVE_INFINITY;
        out[3] = 25.5;
        out[4] = -1024.0;
        out[CAPACITY + 5] = Number.NaN;
        out[CAPACITY + 6] = Number.POSITIVE_INFINITY;
        out[CAPACITY + 7] = Number.NEGATIVE_INFINITY;
        out[CAPACITY + 8] = 16.0001;
        out[CAPACITY + 9] = -16.0001;
      }
    },
  });
  harness.publishGraph(1, 1, { allowIdle: true });

  // 1. Normal finite audio must pass through bit-identical.
  const [normalL, normalR] = harness.runBlock(128);
  const normalLBits = new Uint32Array(normalL.buffer);
  const expectedLBits = new Uint32Array(expectedNormalL.buffer);
  const normalRBits = new Uint32Array(normalR.buffer);
  const expectedRBits = new Uint32Array(expectedNormalR.buffer);
  for (let i = 0; i < 128; i++) {
    assert.equal(normalLBits[i], expectedLBits[i], `L sample ${i} must be bit-identical`);
    assert.equal(normalRBits[i], expectedRBits[i], `R sample ${i} must be bit-identical`);
  }

  // 2. NaN / ±Infinity zeroed, finite runaways clamped to ±16, remaining frames bit-identical.
  mode = 'poison';
  const [sanL, sanR] = harness.runBlock(128);
  assert.equal(sanL[0], 0.0, 'NaN must be sanitized to 0.0');
  assert.equal(sanL[1], 0.0, '+Infinity must be sanitized to 0.0');
  assert.equal(sanL[2], 0.0, '-Infinity must be sanitized to 0.0');
  assert.equal(sanL[3], 16.0, '>16 finite runaway must clamp to +16.0');
  assert.equal(sanL[4], -16.0, '<-16 finite runaway must clamp to -16.0');
  assert.equal(sanR[5], 0.0, 'R NaN must be sanitized to 0.0');
  assert.equal(sanR[6], 0.0, 'R +Infinity must be sanitized to 0.0');
  assert.equal(sanR[7], 0.0, 'R -Infinity must be sanitized to 0.0');
  assert.equal(sanR[8], 16.0, 'R >16 finite runaway must clamp to +16.0');
  assert.equal(sanR[9], -16.0, 'R <-16 finite runaway must clamp to -16.0');
  for (let i = 0; i < 128; i++) {
    assert.ok(Number.isFinite(sanL[i]), `sanL[${i}] must be finite`);
    assert.ok(Number.isFinite(sanR[i]), `sanR[${i}] must be finite`);
  }
  assert.equal(sanL[20], expectedNormalL[20], 'untouched frames remain exact');

  // 3. Graph-swap deglitch ramp must not be poisoned when new graph emits NaN at frame 0.
  harness.publishGraph(2, 2, { allowIdle: false });
  const [swapL, swapR] = harness.runBlock(128);
  for (let i = 0; i < 128; i++) {
    assert.ok(Number.isFinite(swapL[i]), `post-swap L[${i}] must be finite`);
    assert.ok(Number.isFinite(swapR[i]), `post-swap R[${i}] must be finite`);
    assert.ok(Math.abs(swapL[i]) <= 16.0);
    assert.ok(Math.abs(swapR[i]) <= 16.0);
  }
});

test('PC-061: readCpuTelemetry() and resetCpuTelemetry() expose all new and existing fields on PreparedGraphRuntime and BrowserGraphHost', () => {
  const rt = new PreparedGraphRuntime({ sampleRate: 48000, audioWorklet: {} });
  const posted = [];
  rt.node = {
    port: {
      postMessage(msg) {
        posted.push(msg);
      },
    },
  };

  Atomics.store(rt.control, 24, 640);
  Atomics.store(rt.control, 25, 1820);
  Atomics.store(rt.control, 26, 2);
  Atomics.store(rt.control, 27, 2667);
  Atomics.store(rt.control, 28, 712);
  Atomics.store(rt.control, 29, 2670); // 0.2670
  Atomics.store(rt.control, 30, 1);
  Atomics.store(rt.control, 31, 3);

  const tel = rt.readCpuTelemetry();
  assert.equal(tel.lastBlockUs, 640);
  assert.equal(tel.peakBlockUs, 1820);
  assert.equal(tel.overrunCount, 2);
  assert.equal(tel.quantumUs, 2667);
  assert.ok(Math.abs(tel.cpuLoad - 640 / 2667) < 1e-6);
  assert.equal(tel.avgBlockUs, 712);
  assert.equal(tel.avgCpuLoad, 0.267);
  assert.equal(tel.overloadLevel, 1);
  assert.equal(tel.overloadEvents, 3);

  const diag = rt.diagnostics;
  assert.equal(diag.avgBlockUs, 712);
  assert.equal(diag.avgCpuLoad, 0.267);
  assert.equal(diag.overloadLevel, 1);
  assert.equal(diag.overloadEvents, 3);

  const peakReset = rt.readCpuTelemetry({ resetPeak: true });
  assert.equal(peakReset.peakBlockUs, 1820);
  assert.equal(rt.readCpuTelemetry().peakBlockUs, 640);

  rt.resetCpuTelemetry();
  const afterReset = rt.readCpuTelemetry();
  assert.equal(afterReset.lastBlockUs, 0);
  assert.equal(afterReset.peakBlockUs, 0);
  assert.equal(afterReset.overrunCount, 0);
  assert.equal(afterReset.avgBlockUs, 0);
  assert.equal(afterReset.avgCpuLoad, 0);
  assert.equal(afterReset.overloadLevel, 0);
  assert.equal(afterReset.overloadEvents, 0);
  assert.deepEqual(posted, [{ type: 'reset-cpu-telemetry' }]);

  // Worklet-mode BrowserGraphHost returns null cleanly for readCpuTelemetry and no-ops resetCpuTelemetry.
  const host = new BrowserGraphHost({ audioWorklet: {} }, { execution: 'worklet' });
  assert.equal(host.readCpuTelemetry(), null);
  assert.doesNotThrow(() => host.resetCpuTelemetry());
});
