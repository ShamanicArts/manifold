// @ts-self-types="./graph-host.d.ts"
import { validEventPayload } from './midi-event.js';
import { PORT_CATALOG } from './catalog.generated.js';
import { GraphWorkspace } from './graph-workspace.js';
import { configuredWorkspaceType } from './workspace-types.js';
import { PreparedGraphRuntime, loadCachedWasmBytes } from './prepared-runtime.js';
import { decodeSampleAsset, encodePcmBase64 } from './sample-assets.js';
import { packNodeConfig, resolvePackTypeId, resolveRequiredPackUrls } from './pack-manifest.js';
import { createSharedControlRing } from './sab-ring.js';

/** The signal graph as the worklet builds it: each built-in node carries its
 *  Rust kind code from the generated catalog; custom and pack nodes need none. */
export function workletGraph(signal) {
  return {
    ...signal,
    nodes: signal.nodes.map((node) => {
      if (node.customSpec || !Object.hasOwn(PORT_CATALOG, node.type)) return node;
      const prepared = { ...node, code: PORT_CATALOG[node.type].code };
      // Resolve the same named fields as the prepared compiler and headless
      // host before crossing into the standalone worklet. Its positional
      // fallback only covers older graphs.
      if (resolvePackTypeId(node.type)) {
        prepared.config = packNodeConfig(node, signal.initialParameters);
      }
      return prepared;
    }),
  };
}

/** Opt into iOS/Safari playback audio session when supported; optional platform failures are reported, never fatal. */
export function configurePlaybackAudioSession(onDiagnostic) {
  if (!globalThis.navigator?.audioSession) return false;
  try {
    globalThis.navigator.audioSession.type = 'playback';
    return true;
  } catch (error) {
    if (typeof onDiagnostic === 'function') {
      try {
        onDiagnostic({
          phase: 'audio-session',
          message: error instanceof Error ? error.message : String(error),
          error,
          time: Date.now(),
        });
      } catch {}
    }
    return false;
  }
}

/** Browser device adapter for a plain authored graph. The caller owns AudioContext and I/O. */
export class BrowserGraphHost {
  #context;
  #workletUrl;
  #wasmUrl;
  #modules;
  #node = null;
  #source = null;
  #sidechainSource = null;
  #busSources = new Map();
  #pending = new Map();
  #nextRequest = 1;
  #ready = false;
  #armedCaptureId = null;
  #currentProject = null;
  #paramLookup = null;
  #preparedRuntime = null;
  #sharedControlRing = null;
  #pageHideHandler = null;
  #processorError = null;
  #processorFailed = false;
  #transportScratchF64 = new Float64Array(1);
  #transportScratchI32 = new Int32Array(this.#transportScratchF64.buffer);
  #transportState = {
    playing: false,
    tempoBpm: 120,
    ppq: 0,
    timeSigNum: 4,
    timeSigDen: 4,
    loopStart: 0,
    loopEnd: 16,
    loopEnabled: false,
    valid: false,
    updatedAtSec: 0,
  };

  constructor(
    context,
    {
      workletUrl = new URL('./runtime/worklet-processor.js', import.meta.url),
      wasmUrl = new URL('./runtime/manifold.wasm', import.meta.url),
      modules = [],
      execution = 'worklet',
      preparedWasmUrl = new URL('./runtime/manifold-prepared.wasm', import.meta.url),
      preparedWorkletUrl = new URL('./prepared-processor.js', import.meta.url),
      preparedCompilerUrl = null,
      onDiagnostic = null,
      configureAudioSession = true,
    } = {},
  ) {
    if (!context?.audioWorklet) {
      throw new TypeError('An AudioContext is required');
    }
    if (configureAudioSession) {
      configurePlaybackAudioSession(onDiagnostic);
    }
    if (execution !== 'worklet' && execution !== 'prepared') {
      throw new TypeError(`Unknown graph execution mode: ${execution}`);
    }
    this.#context = context;
    this.#workletUrl = workletUrl;
    this.#wasmUrl = wasmUrl;
    this.#modules = Array.isArray(modules) ? [...modules] : [];
    if (execution === 'prepared') {
      if (typeof SharedArrayBuffer === 'undefined' || !globalThis.crossOriginIsolated)
        throw new Error('Prepared execution requires a cross-origin isolated document');
      this.#preparedRuntime = new PreparedGraphRuntime(context, {
        wasmUrl: preparedWasmUrl,
        workletUrl: preparedWorkletUrl,
        compilerUrl: preparedCompilerUrl,
        modules: this.#modules,
      });
    }
  }

  get ready() {
    return this.#preparedRuntime?.ready ?? (this.#ready && !this.#processorFailed);
  }
  get ioLayout() {
    return (
      this.#preparedRuntime?.current?.project.signal.io ?? this.#currentProject?.signal.io ?? null
    );
  }
  connectInput(busId, source, sourceOutput = 0) {
    if (this.#preparedRuntime) {
      this.#preparedRuntime.connectInput(busId, source, sourceOutput);
      return this;
    }
    if (!this.#ready || !this.#node) throw new Error('Prepare the graph before connecting audio');
    const index =
      this.#currentProject?.signal.io?.inputs.findIndex((bus) => bus.id === busId) ?? -1;
    if (index < 0 || !Number.isInteger(sourceOutput) || sourceOutput < 0) {
      throw new Error('Unknown input bus or source output');
    }
    const previous = this.#busSources.get(busId);
    if (source) source.connect(this.#node, sourceOutput, index);
    if (previous && (previous.source !== source || previous.output !== sourceOutput)) {
      try {
        previous.source.disconnect(this.#node, previous.output, index);
      } catch (error) {
        if (error.name !== 'InvalidAccessError') throw error;
      }
    }
    if (source) this.#busSources.set(busId, { source, output: sourceOutput, index });
    else this.#busSources.delete(busId);
    return this;
  }
  connectOutput(busId, destination, destinationInput = 0) {
    if (this.#preparedRuntime) {
      this.#preparedRuntime.connectOutput(busId, destination, destinationInput);
      return this;
    }
    if (!this.#ready || !this.#node) throw new Error('Prepare the graph before connecting audio');
    const index =
      this.#currentProject?.signal.io?.outputs.findIndex((bus) => bus.id === busId) ?? -1;
    if (index < 0 || !Number.isInteger(destinationInput) || destinationInput < 0) {
      throw new Error('Unknown output bus or destination input');
    }
    this.#node.connect(destination, index, destinationInput);
    return this;
  }

  get diagnostics() {
    if (this.#preparedRuntime) return this.#preparedRuntime.diagnostics;
    return null;
  }

  readCpuTelemetry(options) {
    if (this.#preparedRuntime) return this.#preparedRuntime.readCpuTelemetry(options);
    return null;
  }

  resetCpuTelemetry() {
    if (this.#preparedRuntime) this.#preparedRuntime.resetCpuTelemetry();
  }

  #attachPageHideCleanup() {
    if (this.#pageHideHandler || typeof globalThis.addEventListener !== 'function') return;
    this.#pageHideHandler = () => {
      try {
        Promise.resolve(this.close()).catch(() => {});
      } catch {}
    };
    globalThis.addEventListener('pagehide', this.#pageHideHandler);
  }

  #detachPageHideCleanup() {
    if (!this.#pageHideHandler) return;
    if (typeof globalThis.removeEventListener === 'function') {
      globalThis.removeEventListener('pagehide', this.#pageHideHandler);
    }
    this.#pageHideHandler = null;
  }

  async prepare(project, { patchable = true } = {}) {
    this.#attachPageHideCleanup();
    if (this.#preparedRuntime) {
      try {
        await this.#preparedRuntime.prepare(project);
        return this;
      } catch (preparedError) {
        // Automatic compatibility fallback for browsers/devices where shared prepared
        // execution fails (e.g. restricted iOS/Safari SharedArrayBuffer or Worker caps).
        console.warn(
          '[Manifold] Prepared execution unavailable on this browser; falling back to worklet mode:',
          preparedError?.message ?? preparedError,
        );
        await this.#preparedRuntime.close().catch(() => {});
        this.#preparedRuntime = null;
      }
    }
    if (this.#node) throw new Error('Graph host is already prepared');
    GraphWorkspace.fromProject(project).captureRingBytes(this.#context.sampleRate);
    const samples = (project.assets ?? []).map(decodeSampleAsset);
    const packUrls = resolveRequiredPackUrls(project.signal);
    const [, coreBytes, loadedPacks, loadedUser] = await Promise.all([
      this.#context.audioWorklet.addModule(this.#workletUrl),
      loadCachedWasmBytes(this.#wasmUrl),
      Promise.all(packUrls.map((packUrl) => loadCachedWasmBytes(packUrl))),
      Promise.all(
        this.#modules.map(async (mod) => {
          if (mod instanceof ArrayBuffer) return mod.slice(0);
          if (ArrayBuffer.isView(mod)) {
            return mod.buffer.slice(mod.byteOffset, mod.byteOffset + mod.byteLength);
          }
          const loaded = await loadCachedWasmBytes(mod);
          return loaded.slice(0);
        }),
      ),
    ]);
    const wasmBytes = coreBytes.slice(0);
    const nodeModules = [...loadedPacks.map((bytes) => bytes.slice(0)), ...loadedUser];
    const io = project.signal.io ?? null;
    const ioBytes = io ? new TextEncoder().encode(JSON.stringify(io)) : null;
    const node = new AudioWorkletNode(
      this.#context,
      'manifold-project',
      io
        ? {
            numberOfInputs: io.inputs.length,
            numberOfOutputs: io.outputs.length,
            ...(io.outputs.length === 0
              ? {}
              : { outputChannelCount: io.outputs.map((bus) => bus.channels) }),
            channelCountMode: 'max',
            channelInterpretation: 'discrete',
          }
        : { numberOfInputs: 2, numberOfOutputs: 1, outputChannelCount: [2] },
    );
    this.#node = node;
    this.#processorFailed = false;
    this.#processorError = null;
    let startupSettled = false;
    try {
      await new Promise((resolve, reject) => {
        const timeout = setTimeout(() => reject(new Error('Graph preparation timed out')), 30_000);
        const settle = (callback, value) => {
          if (startupSettled) return;
          startupSettled = true;
          clearTimeout(timeout);
          callback(value);
        };
        node.onprocessorerror = (event) => {
          if (this.#node !== node) return;
          const detail = event?.error?.message ?? event?.message;
          const error = new Error(
            detail ? `AudioWorklet processor failed: ${detail}` : 'AudioWorklet processor failed',
          );
          this.#processorError = error;
          this.#processorFailed = true;
          this.#ready = false;
          this.#rejectAll(error);
          settle(reject, error);
        };
        node.port.onmessage = ({ data }) => {
          if (data.type === 'ready') {
            this.#ready = true;
            if (globalThis.crossOriginIsolated && typeof SharedArrayBuffer !== 'undefined') {
              const ring = createSharedControlRing(512);
              if (ring) {
                this.#sharedControlRing = ring;
                node.port.postMessage({ type: 'attach-sab', buffer: ring.buffer });
              }
            }
            settle(resolve);
          } else if (data.type === 'error') {
            if (!this.#ready) settle(reject, new Error(data.message));
            else this.#rejectAll(new Error(data.message));
          } else if (
            data.type === 'loop-snapshot-empty' ||
            data.type === 'capture-stage-started' ||
            data.type === 'capture-stage-status' ||
            data.type === 'capture-stage-chunk' ||
            data.type === 'capture-published'
          ) {
            this.#captureMessage(data);
          } else if (data.type === 'capture-free-armed') {
            const pending = this.#pending.get(data.requestId);
            if (pending?.kind === 'freeArm') {
              if (data.accepted) this.#armedCaptureId = pending.captureId;
              this.#finish(
                data.requestId,
                data.accepted ? null : new Error('Free capture source unavailable'),
                data.accepted
                  ? { startOffset: data.startOffset, capacity: data.capacity }
                  : undefined,
              );
            }
          } else if (data.type === 'capture-cursor') {
            this.#finish(
              data.requestId,
              data.accepted ? null : new Error('Capture source unavailable'),
              data.accepted
                ? { startOffset: data.startOffset, capacity: data.capacity }
                : undefined,
            );
          } else if (
            data.type === 'sample-replace-started' ||
            data.type === 'sample-replace-progress' ||
            data.type === 'sample-replaced'
          ) {
            this.#sampleMessage(data);
          } else if (
            data.type === 'node-command-result' ||
            data.type === 'node-resource-uploaded' ||
            data.type === 'transport-updated' ||
            data.type === 'idle-sleep-updated'
          ) {
            this.#finish(data.requestId, null, Boolean(data.accepted ?? true));
          } else if (data.type === 'node-resource-exported') {
            this.#finish(
              data.requestId,
              null,
              data.accepted
                ? {
                    ok: true,
                    meta: data.meta,
                    data: data.data,
                    metaLen: data.metaLen,
                    dataLen: data.dataLen,
                  }
                : null,
            );
          } else if (data.type === 'node-meters-result') {
            this.#finish(
              data.requestId,
              data.accepted ? null : new Error('Node meters unavailable'),
              data.meters,
            );
          } else if (data.type === 'node-meters-batch-result') {
            if (!data.accepted) {
              this.#finish(data.requestId, new Error('Node meters batch unavailable'));
            } else {
              const packed =
                data.packed instanceof Float32Array ? data.packed : new Float32Array(0);
              const counts = data.counts ?? [];
              const out = new Array(counts.length);
              let offset = 0;
              for (let i = 0; i < counts.length; i++) {
                const count = counts[i] ?? 0;
                out[i] = packed.slice(offset, offset + count);
                offset += count;
              }
              this.#finish(data.requestId, null, out);
            }
          } else if (
            data.type === 'route-applied' ||
            data.type === 'parameter-applied' ||
            data.type === 'parameter-batch-applied'
          ) {
            const pending = this.#pending.get(data.requestId);
            if (!pending) return;
            this.#pending.delete(data.requestId);
            clearTimeout(pending.timeout);
            data.accepted
              ? pending.resolve()
              : pending.reject(new Error('Rust rejected the graph edit'));
          }
        };
        node.port.postMessage(
          {
            type: 'init',
            wasmBytes,
            nodeModules,
            graph: workletGraph({ ...project.signal, patchable }),
            ...(ioBytes ? { ioBytes } : {}),
            samples,
            sampleBindings: project.sampleBindings ?? [],
            partials: project.targets ?? [],
            nodeResources: project.nodeResources ?? [],
            ...(project.modulation ? { modulation: project.modulation } : {}),
          },
          [
            wasmBytes,
            ...nodeModules,
            ...(ioBytes ? [ioBytes.buffer] : []),
            ...samples.map((asset) => asset.stereo.buffer),
          ],
        );
      });
    } catch (error) {
      this.close();
      throw error;
    }
    this.#currentProject = structuredClone(project);
    this.#paramLookup = this.#buildParamLookup(this.#currentProject);
    return this;
  }

  #buildParamLookup(project) {
    const endpoints = new Map((project.endpoints ?? []).map((ep) => [`${ep.nodeId}:${ep.id}`, ep]));
    const indices = new Map(
      (project.signal.initialParameters ?? []).map((p, index) => [`${p.nodeId}:${p.id}`, index]),
    );
    const lookup = new Map();
    for (const node of project.signal.nodes) {
      for (const spec of configuredWorkspaceType(node).parameters ?? []) {
        const key = `${node.id}:${spec.id}`;
        lookup.set(key, {
          kind: node.type,
          spec,
          endpoint: endpoints.get(key) ?? null,
          index: indices.get(key) ?? -1,
        });
      }
    }
    return lookup;
  }

  connect(source, destination = this.#context.destination, sidechainSource = null) {
    if (this.#preparedRuntime) {
      this.#preparedRuntime.connect(source, destination, sidechainSource);
      return this;
    }
    if (!this.#ready) throw new Error('Prepare the graph before connecting audio');
    if (this.#source) this.#source.disconnect(this.#node);
    if (this.#sidechainSource) this.#sidechainSource.disconnect(this.#node);
    this.#node.disconnect();
    this.#source = source ?? null;
    this.#sidechainSource = sidechainSource;
    source?.connect(this.#node, 0, 0);
    sidechainSource?.connect(this.#node, 0, 1);
    this.#node.connect(destination);
    return this;
  }

  #request(type, payload) {
    if (!this.#ready) return Promise.reject(new Error('Graph host is not ready'));
    const requestId = this.#nextRequest++;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        this.#pending.delete(requestId);
        reject(new Error('Graph edit timed out'));
      }, 15_000);
      this.#pending.set(requestId, { resolve, reject, timeout });
      this.#node.port.postMessage({ type, requestId, ...payload });
    });
  }

  #finish(requestId, error = null, value = undefined) {
    const pending = this.#pending.get(requestId);
    if (!pending) return;
    this.#pending.delete(requestId);
    clearTimeout(pending.timeout);
    clearTimeout(pending.poll);
    if (error && pending.kind === 'capture') {
      this.#node?.port.postMessage({ type: 'capture-stage-cancel', captureId: pending.captureId });
    }
    if (error && pending.kind === 'sample') {
      this.#node?.port.postMessage({ type: 'sample-replace-cancel', requestId });
    }
    error ? pending.reject(error) : pending.resolve(value);
  }

  #captureMessage(data) {
    const pending = this.#pending.get(data.requestId);
    if (pending?.kind !== 'capture') return;
    const requestId = data.requestId;
    const captureId = pending.captureId;
    if (data.type === 'loop-snapshot-empty') {
      this.#finish(requestId, null, {
        sourceRate: this.#context.sampleRate,
        stereo: new Float32Array(0),
      });
    } else if (
      data.type === 'capture-published' ||
      (data.type === 'capture-stage-started' && !data.accepted)
    ) {
      this.#finish(requestId, new Error(data.message ?? 'Capture window was unavailable'));
    } else if (data.type === 'capture-stage-started') {
      if (pending.freeStop) this.#armedCaptureId = null;
      this.#node.port.postMessage({ type: 'capture-stage-status', requestId, captureId });
    } else if (data.type === 'capture-stage-status') {
      if (data.state === 1) {
        pending.poll = setTimeout(
          () =>
            this.#node?.port.postMessage({ type: 'capture-stage-status', requestId, captureId }),
          10,
        );
      } else if (data.state === 2 && data.frames > 0) {
        pending.stereo = new Float32Array(data.frames * 2);
        this.#node.port.postMessage({
          type: 'capture-stage-chunk',
          requestId,
          captureId,
          offset: 0,
          frames: Math.min(data.frames, 16384),
        });
      } else this.#finish(requestId, new Error('Capture window was reset'));
    } else if (data.type === 'capture-stage-chunk') {
      pending.stereo.set(data.stereo, data.offset * 2);
      const next = data.offset + data.stereo.length / 2;
      const frames = pending.stereo.length / 2;
      if (next < frames)
        this.#node.port.postMessage({
          type: 'capture-stage-chunk',
          requestId,
          captureId,
          offset: next,
          frames: Math.min(frames - next, 16384),
        });
      else {
        this.#node.port.postMessage({ type: 'capture-stage-cancel', captureId });
        this.#finish(requestId, null, {
          sourceRate: this.#context.sampleRate,
          stereo: pending.stereo,
        });
      }
    }
  }

  #sampleMessage(data) {
    const pending = this.#pending.get(data.requestId);
    if (pending?.kind !== 'sample') return;
    if (
      data.type === 'sample-replace-started' ||
      (data.type === 'sample-replace-progress' && !data.done)
    ) {
      this.#node.port.postMessage({ type: 'sample-replace-step', requestId: data.requestId });
    } else if (data.type === 'sample-replace-progress') {
      this.#node.port.postMessage({ type: 'sample-replace-commit', requestId: data.requestId });
    } else if (data.type === 'sample-replaced') {
      this.#finish(
        data.requestId,
        data.accepted ? null : new Error(data.message ?? 'Sample replacement failed'),
      );
    }
  }

  /** Freeze a chronological window of a registered retrospective source. */
  captureWindow(captureId, window = 1) {
    if (this.#preparedRuntime) return this.#preparedRuntime.captureWindow(captureId, window);
    if (!this.#ready) return Promise.reject(new Error('Prepare the graph before capturing'));
    const timing = typeof window === 'number' ? { windowSeconds: window } : window;
    const bars = timing && 'windowBars' in timing;
    const freeStop = timing?.freeStop === true;
    const manualFree = timing && Object.hasOwn(timing, 'manualStartOffsetFrames');
    if (
      !Number.isInteger(captureId) ||
      captureId < 1 ||
      !timing ||
      typeof timing !== 'object' ||
      (freeStop
        ? this.#armedCaptureId !== captureId
        : manualFree
          ? !Number.isSafeInteger(timing.manualStartOffsetFrames) ||
            timing.manualStartOffsetFrames === 0 ||
            this.#armedCaptureId !== null
          : bars
            ? !(
                Number.isFinite(timing.windowBars) &&
                timing.windowBars > 0 &&
                Number.isFinite(timing.tempoBpm) &&
                timing.tempoBpm >= 20 &&
                timing.tempoBpm <= 300
              )
            : !(Number.isFinite(timing.windowSeconds) && timing.windowSeconds > 0))
    ) {
      return Promise.reject(new RangeError('Invalid capture window'));
    }
    if ([...this.#pending.values()].some((pending) => pending.kind === 'capture')) {
      return Promise.reject(new Error('A capture window is already being exported'));
    }
    const requestId = this.#nextRequest++;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        this.#finish(requestId, new Error('Capture window timed out'));
      }, 20_000);
      this.#pending.set(requestId, {
        kind: 'capture',
        captureId,
        freeStop,
        resolve,
        reject,
        timeout,
        poll: null,
      });
      this.#node.port.postMessage({
        type: 'capture-publish-live',
        requestId,
        captureId,
        ...timing,
      });
    });
  }

  /** Copy a stopped Loop Capture take through the prepared, bounded staging path. */
  snapshotLoop(captureId) {
    if (this.#preparedRuntime) return this.#preparedRuntime.snapshotLoop(captureId);
    if (!this.#ready || !Number.isInteger(captureId) || captureId < 1) {
      return Promise.reject(new Error('Prepare a loop graph before snapshotting'));
    }
    if ([...this.#pending.values()].some((pending) => pending.kind === 'capture')) {
      return Promise.reject(new Error('A capture is already being exported'));
    }
    const requestId = this.#nextRequest++;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(
        () => this.#finish(requestId, new Error('Loop snapshot timed out')),
        30_000,
      );
      this.#pending.set(requestId, {
        kind: 'capture',
        captureId,
        resolve,
        reject,
        timeout,
        poll: null,
      });
      this.#node.port.postMessage({ type: 'loop-snapshot-start', requestId, captureId });
    });
  }

  armFreeCapture(captureId) {
    if (!this.#ready) return Promise.reject(new Error('Prepare the graph before arming capture'));
    if (
      !Number.isInteger(captureId) ||
      captureId < 1 ||
      this.#armedCaptureId !== null ||
      [...this.#pending.values()].some((pending) => pending.kind === 'freeArm')
    ) {
      return Promise.reject(new Error('A free capture is already armed or the source is invalid'));
    }
    const requestId = this.#nextRequest++;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(
        () => this.#finish(requestId, new Error('Free capture arm timed out')),
        10_000,
      );
      this.#pending.set(requestId, { kind: 'freeArm', captureId, resolve, reject, timeout });
      this.#node.port.postMessage({ type: 'capture-free-arm', requestId, captureId });
    });
  }

  /** Read a prepared ring cursor off the audio thread for a manual Free start. */
  captureCursor(captureId) {
    if (this.#preparedRuntime) return this.#preparedRuntime.captureCursor(captureId);
    if (!Number.isInteger(captureId) || captureId < 1) {
      return Promise.reject(new RangeError('Invalid capture source'));
    }
    return this.#request('capture-cursor-request', { captureId });
  }

  cancelFreeCapture() {
    this.#armedCaptureId = null;
    this.#node?.port.postMessage({ type: 'capture-free-cancel' });
  }

  /** Publish decoded PCM to one Sample Region and its named shared bindings. */
  replaceSample(nodeId, sourceRate, stereo, bindingTargets = []) {
    if (!this.#ready)
      return Promise.reject(new Error('Prepare the graph before replacing a sample'));
    if (
      !Number.isInteger(nodeId) ||
      nodeId < 1 ||
      !(stereo instanceof Float32Array) ||
      stereo.length < 2 ||
      stereo.length % 2 ||
      !Number.isFinite(sourceRate) ||
      !Array.isArray(bindingTargets) ||
      bindingTargets.some((id) => !Number.isInteger(id) || id < 1)
    ) {
      return Promise.reject(new TypeError('Invalid decoded Sample source'));
    }
    if ([...this.#pending.values()].some((pending) => pending.kind === 'sample')) {
      return Promise.reject(new Error('A sample replacement is already running'));
    }
    const requestId = this.#nextRequest++;
    const transfer = stereo.slice();
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        this.#finish(requestId, new Error('Sample replacement timed out'));
      }, 20_000);
      this.#pending.set(requestId, { kind: 'sample', resolve, reject, timeout });
      this.#node.port.postMessage(
        {
          type: 'sample-replace-begin',
          requestId,
          nodeId,
          sourceRate,
          stereo: transfer,
          bindingTargets,
        },
        [transfer.buffer],
      );
    });
  }

  readPublishedParameters() {
    if (this.#preparedRuntime) return this.#preparedRuntime.readPublishedParameters();
    if (!this.#ready || !this.#currentProject) throw new Error('Graph host is not ready');
    return structuredClone(this.#currentProject.signal.initialParameters);
  }

  async setRoute({ to, inputPort, from = null, outputPort = 0 }) {
    if (this.#preparedRuntime)
      return this.#preparedRuntime.setRoute({ to, inputPort, from, outputPort });
    const graph = GraphWorkspace.fromProject(this.#currentProject);
    const targetNode = graph.find(to);
    const target = targetNode.input(graph.describeNode(targetNode).inputs[inputPort]?.name);
    graph.disconnect(target);
    if (from !== null) {
      const source = graph.find(from);
      graph.connect(source.output(graph.describeNode(source).outputs[outputPort]?.name), target);
    }
    graph.toProject();
    await this.#request('route', { to, port: inputPort, from, outputPort });
    // Other accepted routes may have changed while this request was in flight.
    const latest = GraphWorkspace.fromProject(this.#currentProject);
    const latestNode = latest.find(to);
    const latestTarget = latestNode.input(latest.describeNode(latestNode).inputs[inputPort]?.name);
    latest.disconnect(latestTarget);
    if (from !== null) {
      const source = latest.find(from);
      latest.connect(
        source.output(latest.describeNode(source).outputs[outputPort]?.name),
        latestTarget,
      );
    }
    this.#currentProject.signal.connections = latest.toProject().signal.connections;
  }

  async setParameter({ nodeId, id, value }) {
    if (this.#preparedRuntime) return this.#preparedRuntime.setParameter({ nodeId, id, value });
    this.#validatePublishedParameters([{ nodeId, id, value }]);
    await this.#request('parameter-request', { nodeId, id, value });
    this.#commitPublishedParameters([{ nodeId, id, value }]);
  }

  async setParameterBatch(updates) {
    if (this.#preparedRuntime) return this.#preparedRuntime.setParameterBatch(updates);
    const submitted = updates.map(({ nodeId, id, value }) => ({ nodeId, id, value }));
    this.#validatePublishedParameters(submitted);
    await this.#request('parameter-batch-request', { updates: submitted });
    this.#commitPublishedParameters(submitted);
  }

  #validatePublishedParameters(edits) {
    if (!this.#ready || !this.#currentProject) throw new Error('Graph host is not ready');
    try {
      for (const edit of edits) {
        const entry = this.#paramLookup?.get(`${edit.nodeId}:${edit.id}`);
        if (!entry) throw new Error(`Unknown node parameter ${edit.nodeId}:${edit.id}`);
        const { spec, endpoint } = entry;
        let nextValue = edit.value;
        if (!spec.discrete && !spec.choices && Number.isFinite(nextValue)) {
          const sLow = Math.max(1e-6, Math.abs(spec.min) * 1e-6);
          const sHigh = Math.max(1e-6, Math.abs(spec.max) * 1e-6);
          if (nextValue < spec.min && spec.min - nextValue <= sLow) nextValue = spec.min;
          if (nextValue > spec.max && nextValue - spec.max <= sHigh) nextValue = spec.max;
          if (endpoint) {
            const eLow = Math.max(1e-6, Math.abs(endpoint.min) * 1e-6);
            const eHigh = Math.max(1e-6, Math.abs(endpoint.max) * 1e-6);
            if (nextValue < endpoint.min && endpoint.min - nextValue <= eLow)
              nextValue = endpoint.min;
            if (nextValue > endpoint.max && nextValue - endpoint.max <= eHigh)
              nextValue = endpoint.max;
          }
          edit.value = nextValue;
        }
        if (
          !Number.isFinite(nextValue) ||
          (spec.discrete && !Number.isInteger(nextValue)) ||
          (spec.choices
            ? !Number.isInteger(nextValue) ||
              !(spec.choiceValues ?? spec.choices.map((_, index) => index)).includes(nextValue)
            : nextValue < spec.min || nextValue > spec.max)
        ) {
          throw new Error(`Invalid ${entry.kind} parameter ${edit.id}`);
        }
        if (endpoint && (nextValue < endpoint.min || nextValue > endpoint.max)) {
          throw new Error(`Value exceeds published range for ${endpoint.path}`);
        }
      }
    } catch (error) {
      throw new Error(`Graph edit rejected: ${error.message}`);
    }
  }

  #commitPublishedParameters(edits) {
    const params = this.#currentProject.signal.initialParameters;
    for (const edit of edits) {
      const entry = this.#paramLookup?.get(`${edit.nodeId}:${edit.id}`);
      if (entry) {
        if (entry.index >= 0) {
          params[entry.index].value = edit.value;
        } else {
          entry.index = params.length;
          params.push({ nodeId: edit.nodeId, id: edit.id, value: edit.value });
        }
      }
    }
  }

  /** Encode little-endian f32 PCM samples into the portable `pcmF32Base64` form. */
  encodePcmBase64(samples) {
    return encodePcmBase64(samples);
  }

  /** Prepare another complete graph and publish it at a block boundary. */
  async replaceGraph(project) {
    if (this.#preparedRuntime) return this.#preparedRuntime.replaceGraph(project);
    throw new Error(
      'Live graph replacement requires prepared browser execution (cross-origin isolated COOP/COEP)',
    );
  }

  get sharedControlRing() {
    return this.#preparedRuntime?.controlRing ?? this.#sharedControlRing;
  }

  sendEvent({ nodeId, kind, channel = 0, note = 0, velocity = 0, offset = 0, value = 0 }) {
    if (this.#preparedRuntime)
      return this.#preparedRuntime.sendEventFast({
        nodeId,
        kind,
        channel,
        note,
        velocity,
        offset,
        value,
      });
    if (!this.#ready) throw new Error('Prepare the graph before sending an event');
    if (
      ![nodeId, kind, channel, note, velocity, offset].every(Number.isInteger) ||
      !Number.isFinite(value) ||
      nodeId < 1 ||
      nodeId > 0xffffffff ||
      !validEventPayload(kind, channel, note, velocity, value) ||
      offset < 0 ||
      offset > 4096
    ) {
      throw new RangeError('Invalid graph event');
    }
    const ring = this.#sharedControlRing;
    if (ring && offset === 0) {
      let pushed = false;
      if (kind === 0) pushed = ring.noteOn(nodeId, channel, note, velocity);
      else if (kind === 1) pushed = ring.noteOff(nodeId, channel, note);
      else if (kind === 2) pushed = ring.allNotesOff(nodeId);
      else if (kind === 3)
        pushed = ring.pitchBend(nodeId, channel, ((velocity & 0x7f) << 7) | (note & 0x7f));
      else if (kind === 4) pushed = ring.controlChange(nodeId, channel, note, velocity);
      if (pushed) return;
    }
    this.#node.port.postMessage({
      type: 'event',
      nodeId,
      kind,
      channel,
      note,
      velocity,
      offset,
      value,
    });
  }

  sendEventBatch(events) {
    if (!this.#preparedRuntime)
      throw new Error('Atomic event batch admission requires prepared execution');
    return this.#preparedRuntime.sendEventBatch(events);
  }
  readMidiTrace() {
    if (!this.#preparedRuntime)
      throw new Error('Public MIDI trace readback requires prepared execution');
    return this.#preparedRuntime.readMidiTrace();
  }
  readNodeMeters(nodeId, count = 8) {
    if (this.#preparedRuntime) return this.#preparedRuntime.readNodeMeters(nodeId, count);
    if (!this.#ready) return Promise.reject(new Error('Graph host is not ready'));
    return this.#request('node-meters', { nodeId, count });
  }

  readNodeMetersBatch(entries) {
    if (this.#preparedRuntime) return this.#preparedRuntime.readNodeMetersBatch(entries);
    if (!this.#ready) return Promise.reject(new Error('Graph host is not ready'));
    if (!Array.isArray(entries))
      return Promise.reject(new TypeError('Expected an array of meter requests'));
    if (entries.length === 0) return Promise.resolve([]);
    const normalized = entries.map((entry) => {
      if (!Number.isInteger(entry?.nodeId)) {
        throw new TypeError('Meter batch entry requires integer nodeId');
      }
      return { nodeId: entry.nodeId, count: entry.count ?? 8 };
    });
    return this.#request('node-meters-batch', { entries: normalized });
  }

  sendNodeCommand(nodeId, opcode, args = []) {
    if (this.#preparedRuntime) {
      return this.#preparedRuntime.sendNodeCommand(nodeId, opcode, args);
    }
    return this.#request('node-command', { nodeId, opcode, args: Array.from(args, Number) });
  }

  uploadNodeResource(nodeId, { slot = 0, kind, meta = [], data }) {
    if (this.#preparedRuntime) {
      return this.#preparedRuntime.uploadNodeResource(nodeId, { slot, kind, meta, data });
    }
    const metaArr = meta instanceof Float32Array ? new Float32Array(meta) : Float32Array.from(meta);
    const dataArr = data instanceof Float32Array ? new Float32Array(data) : Float32Array.from(data);
    if (!this.#ready) return Promise.reject(new Error('Graph host is not ready'));
    const requestId = this.#nextRequest++;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        this.#pending.delete(requestId);
        reject(new Error('Node resource upload timed out'));
      }, 10_000);
      this.#pending.set(requestId, { resolve, reject, timeout });
      this.#node.port.postMessage(
        {
          type: 'node-resource-upload',
          requestId,
          nodeId,
          slot,
          kind,
          meta: metaArr,
          data: dataArr,
        },
        [metaArr.buffer, dataArr.buffer],
      );
    });
  }

  exportNodeResource(nodeId, { slot = 0, kind, offset = 0, maxMeta = 0, maxData = 0 }) {
    if (this.#preparedRuntime) {
      return this.#preparedRuntime.exportNodeResource(nodeId, {
        slot,
        kind,
        offset,
        maxMeta,
        maxData,
      });
    }
    return this.#request('node-resource-export', {
      nodeId,
      slot,
      kind,
      offset,
      maxMeta,
      maxData,
    });
  }

  /** Lock-free SAB audio-tap read when running in prepared mode; returns null before first snapshot or in worklet mode. */
  readAudioTap(nodeId, frames = 512) {
    return this.#preparedRuntime ? this.#preparedRuntime.readAudioTap(nodeId, frames) : null;
  }

  /** Lock-free SAB flat modulation telemetry read (prepared mode); returns null before first publish or in worklet mode. */
  readModTelemetry(reuse = null) {
    return this.#preparedRuntime ? this.#preparedRuntime.readModTelemetry(reuse) : null;
  }

  /** Async flat modulation telemetry export (works in both prepared and non-SAB worklet modes). */
  async exportModTelemetry() {
    const res = await this.exportNodeResource(0, {
      slot: 0,
      kind: 11,
      offset: 0,
      maxMeta: 4,
      maxData: 128 + 256 * 4,
    });
    if (!res?.ok || res.meta.length < 4) return null;
    const version = res.meta[0] | 0;
    const sourceCount = Math.min(128, Math.max(0, res.meta[1] | 0));
    const targetCount = Math.min(256, Math.max(0, res.meta[2] | 0));
    const activeRouteCount = Math.max(0, res.meta[3] | 0);
    return {
      version,
      sourceCount,
      targetCount,
      activeRouteCount,
      sourceValues: res.data.subarray(0, sourceCount),
      targetData: res.data.subarray(sourceCount, sourceCount + targetCount * 4),
    };
  }

  /** Enable or disable universal opt-in zero-CPU idle sleep for bypassed/silent FX branches. */
  async setIdleSleep(enabled) {
    if (this.#preparedRuntime) return this.#preparedRuntime.setIdleSleep(enabled);
    if (!this.#ready || !this.#node) throw new Error('Prepare the graph before setting idle sleep');
    await this.#request('set-idle-sleep', { enabled: Boolean(enabled) });
  }

  /** Update the sample-accurate audio-thread host transport clock (`midiClip`, `clipPlayer`, `automationLane`, etc.). */
  async setTransport(patch = {}) {
    if (this.#preparedRuntime) return this.#preparedRuntime.setTransport(patch);
    if (!this.#ready || !this.#node) throw new Error('Prepare the graph before setting transport');
    const t = this.#transportState;
    if (t.playing && t.valid && !Number.isFinite(patch.ppq)) {
      t.ppq = this.getTransport().ppq;
    }
    if (typeof patch.playing === 'boolean') t.playing = patch.playing;
    if (Number.isFinite(patch.tempoBpm) && patch.tempoBpm > 0) t.tempoBpm = patch.tempoBpm;
    if (Number.isFinite(patch.ppq)) t.ppq = Math.max(0, patch.ppq);
    if (Number.isInteger(patch.timeSigNum) && patch.timeSigNum >= 1)
      t.timeSigNum = patch.timeSigNum;
    if (Number.isInteger(patch.timeSigDen) && patch.timeSigDen >= 1)
      t.timeSigDen = patch.timeSigDen;
    if (Number.isFinite(patch.loopStart)) t.loopStart = Math.max(0, patch.loopStart);
    if (Number.isFinite(patch.loopEnd)) t.loopEnd = Math.max(0, patch.loopEnd);
    if (typeof patch.loopEnabled === 'boolean') t.loopEnabled = patch.loopEnabled;
    t.valid = patch.valid === undefined ? true : Boolean(patch.valid);
    t.updatedAtSec = this.#context.currentTime ?? 0;
    await this.#request('set-transport', { ...patch, valid: t.valid });
    return this.getTransport();
  }

  /** Read the live audio-thread transport clock (exact 64-bit PPQ via SAB seqlock when available). */
  getTransport() {
    if (this.#preparedRuntime) return this.#preparedRuntime.getTransport();
    const t = this.#transportState;
    let ppq = t.ppq;
    let playing = t.playing;
    let valid = t.valid;
    let fromSab = false;
    const sabBuf = this.#sharedControlRing?.buffer;
    if (sabBuf) {
      const words = new Int32Array(sabBuf, 0, 14);
      for (let attempt = 0; attempt < 8; attempt++) {
        const s1 = Atomics.load(words, 10);
        if (s1 & 1) continue;
        const lo = Atomics.load(words, 8);
        const hi = Atomics.load(words, 9);
        const pl = Atomics.load(words, 11) !== 0;
        const vd = Atomics.load(words, 13) !== 0;
        const s2 = Atomics.load(words, 10);
        if (s1 === s2 && s1 > 0) {
          this.#transportScratchI32[0] = lo;
          this.#transportScratchI32[1] = hi;
          ppq = this.#transportScratchF64[0];
          playing = pl;
          valid = vd;
          fromSab = true;
          break;
        }
      }
    }
    if (!fromSab && playing && valid) {
      const elapsed = Math.max(0, (this.#context.currentTime ?? 0) - t.updatedAtSec);
      ppq += (t.tempoBpm / 60) * elapsed;
      if (t.loopEnabled && t.loopEnd > t.loopStart && ppq >= t.loopEnd) {
        ppq = t.loopStart + ((ppq - t.loopStart) % (t.loopEnd - t.loopStart));
      }
    }
    const beatsPerBar = Math.max(1, t.timeSigNum * (4 / Math.max(1, t.timeSigDen)));
    const barStartPpq = Math.floor(ppq / beatsPerBar) * beatsPerBar;
    return {
      playing,
      tempoBpm: t.tempoBpm,
      ppq,
      barStartPpq,
      timeSigNum: t.timeSigNum,
      timeSigDen: t.timeSigDen,
      loopStart: t.loopStart,
      loopEnd: t.loopEnd,
      loopEnabled: t.loopEnabled,
      valid,
    };
  }

  #rejectAll(error) {
    for (const [requestId, pending] of this.#pending) {
      clearTimeout(pending.timeout);
      clearTimeout(pending.poll);
      if (pending.kind === 'capture')
        this.#node?.port.postMessage({
          type: 'capture-stage-cancel',
          captureId: pending.captureId,
        });
      if (pending.kind === 'sample')
        this.#node?.port.postMessage({
          type: 'sample-replace-cancel',
          requestId,
        });
      if (pending.kind === 'freeArm') this.#node?.port.postMessage({ type: 'capture-free-cancel' });
      pending.reject(error);
    }
    this.#pending.clear();
  }

  close() {
    this.#detachPageHideCleanup();
    if (this.#preparedRuntime) return this.#preparedRuntime.close();
    this.#rejectAll(new Error('Graph host closed'));
    this.cancelFreeCapture();
    const contextClosed = this.#context?.state === 'closed';
    try {
      if (!contextClosed) {
        if (this.#source && this.#node) this.#source.disconnect(this.#node);
        if (this.#sidechainSource && this.#node) this.#sidechainSource.disconnect(this.#node);
        for (const previous of this.#busSources.values()) {
          if (this.#node) {
            try {
              previous.source.disconnect(this.#node, previous.output, previous.index);
            } catch (error) {
              if (error.name !== 'InvalidAccessError') throw error;
            }
          }
        }
        this.#node?.disconnect();
      }
    } finally {
      this.#busSources.clear();
      try {
        this.#node?.port.close();
      } catch {}
      this.#currentProject = null;
      this.#node = null;
      this.#source = null;
      this.#sidechainSource = null;
      this.#ready = false;
      this.#processorFailed = false;
      this.#processorError = null;
    }
  }
}
