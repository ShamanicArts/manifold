/**
 * First-class GPU visualization surface primitive (`mountShaderSurface`) and
 * plugin-wide GPU acceleration toggle (`getGpuMode` / `setGpuMode`).
 * @module
 */

export type GpuMode = 'auto' | 'on' | 'off';
export type ShaderBackend = 'webgpu' | 'webgl2' | '2d';

export interface GpuCapabilities {
  readonly webgpu: boolean;
  readonly webgl2: boolean;
  readonly preferred: ShaderBackend;
}

export interface ShaderAudioFrame {
  readonly waveform?: ArrayLike<number>;
  readonly spectrum?: ArrayLike<number>;
  readonly rms?: number;
  readonly peak?: number;
}

export interface ShaderThemeUniforms {
  readonly bg: readonly [number, number, number, number];
  readonly surface: readonly [number, number, number, number];
  readonly accent: readonly [number, number, number, number];
  readonly ink: readonly [number, number, number, number];
  readonly raw: Record<string, unknown>;
}

export interface ShaderFrameContext {
  readonly backend: ShaderBackend;
  readonly canvas: HTMLCanvasElement;
  readonly gl: WebGL2RenderingContext | null;
  readonly gpuDevice: unknown;
  readonly gpuContext: unknown;
  readonly gpuFormat: string | null;
  readonly ctx2d: CanvasRenderingContext2D | null;
  readonly width: number;
  readonly height: number;
  readonly cssWidth: number;
  readonly cssHeight: number;
  readonly dpr: number;
  readonly time: number;
  readonly dt: number;
  readonly frame: number;
  readonly theme: ShaderThemeUniforms;
  readonly audio: ShaderAudioFrame | null;
  readonly uniforms: Record<string, number | readonly number[]> | null;
}

export interface ShaderSurfaceSpec {
  readonly backend?: 'auto' | ShaderBackend;
  readonly gpu?: GpuMode;
  readonly width?: number;
  readonly height?: number;
  readonly maxFps?: number;
  readonly dpr?: number | 'auto';
  readonly pauseWhenHidden?: boolean;
  readonly autoStart?: boolean;
  readonly alpha?: boolean;
  readonly antialias?: boolean;
  readonly preserveDrawingBuffer?: boolean;
  readonly powerPreference?: 'default' | 'high-performance' | 'low-power';
  readonly ariaLabel?: string;
  readonly fragment?: string;
  readonly wgsl?: string;
  readonly uniforms?:
    | Record<string, number | readonly number[]>
    | ((frame: ShaderFrameContext) => Record<string, number | readonly number[]>);
  readonly audio?: () => ShaderAudioFrame | null;
  readonly fallback2d?: (ctx: CanvasRenderingContext2D, frame: ShaderFrameContext) => void;
  readonly onFrame?: (frame: ShaderFrameContext) => void;
  readonly onError?: (error: unknown) => void;
  readonly onBackendChange?: (backend: ShaderBackend) => void;
}

export interface ShaderSurfaceHandle {
  readonly element: HTMLElement;
  readonly canvas: HTMLCanvasElement | null;
  getBackend(): ShaderBackend;
  getGpuMode(): GpuMode;
  setGpuMode(mode: GpuMode | null | undefined): ShaderBackend;
  setFragment(glsl: string): boolean;
  setWgsl(wgsl: string | null): boolean;
  setUniforms(
    next:
      | Record<string, number | readonly number[]>
      | ((frame: ShaderFrameContext) => Record<string, number | readonly number[]>)
      | null,
  ): void;
  setMaxFps(fps: number): void;
  pause(): void;
  resume(): void;
  renderNow(): void;
  getContext():
    | {
        readonly backend: 'webgpu';
        readonly device: unknown;
        readonly context: unknown;
        readonly format: string | null;
      }
    | {
        readonly backend: 'webgl2';
        readonly gl: WebGL2RenderingContext | null;
        readonly program: WebGLProgram | null;
      }
    | { readonly backend: '2d'; readonly ctx: CanvasRenderingContext2D | null };
  destroy(): void;
}

export declare const SHADER_PRESETS: Readonly<{
  readonly phosphorScope: string;
  readonly spectralGlow: string;
}>;

export declare function getGpuMode(): GpuMode;
export declare function setGpuMode(mode: GpuMode): GpuMode;
export declare function onGpuModeChange(listener: (mode: GpuMode) => void): () => void;
export declare function detectGpuCapabilities(): GpuCapabilities;
export declare function mountShaderSurface(
  element: HTMLElement,
  spec?: ShaderSurfaceSpec,
): ShaderSurfaceHandle;
