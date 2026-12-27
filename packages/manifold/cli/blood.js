// `manifold init --blood` and `manifold build`: Blood DSP node authoring & compilation.
import { execFileSync } from 'node:child_process';
import { existsSync, statSync } from 'node:fs';
import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { instantiateManifoldEngine } from '../wasm-bridge.js';
import { PKG_DIR, PKG_META } from './shared.js';

const PKG_VERSION = PKG_META.version;

function toBloodIdent(slug) {
  const cleaned = slug
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, '_')
    .replace(/^_+|_+$/g, '');
  if (!cleaned) return 'manifold_blood_node';
  return /^[a-z]/.test(cleaned) ? cleaned : `n_${cleaned}`;
}

function toDisplayName(slug) {
  return slug
    .split(/[-_]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(' ');
}

function toStructName(slug) {
  const pascal = slug
    .split(/[^A-Za-z0-9]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join('');
  return /^[A-Za-z]/.test(pascal) ? pascal : `Node${pascal || 'Dsp'}`;
}

function fnv1a64Hex(text) {
  let hash = 0xcbf29ce484222325n;
  const prime = 0x100000001b3n;
  const mask = 0xffffffffffffffffn;
  for (let i = 0; i < text.length; i++) {
    hash ^= BigInt(text.charCodeAt(i) & 0xff);
    hash = (hash * prime) & mask;
  }
  return `0x${hash.toString(16).padStart(16, '0')}u64`;
}

function resolveBloodSdkSourceDir() {
  const candidates = [];
  if (PKG_DIR) {
    candidates.push(join(PKG_DIR, 'runtime', 'blood-sdk'));
    candidates.push(resolve(PKG_DIR, '..', '..', 'sdk', 'blood', 'manifold_node'));
  }
  for (const dir of candidates) {
    if (
      existsSync(join(dir, 'package.blood')) &&
      existsSync(join(dir, 'src', 'lib.blood')) &&
      existsSync(join(dir, 'c', 'rt_mem.c'))
    ) {
      return dir;
    }
  }
  throw new Error(
    'Bundled Manifold Blood SDK (runtime/blood-sdk) was not found. Reinstall @shamanicarts/manifold.',
  );
}

export function findBloodBinary() {
  const candidates = [];
  if (process.env.BLOOD_BIN) candidates.push(process.env.BLOOD_BIN);
  candidates.push('blood');
  const home = homedir();
  if (home) {
    candidates.push(
      join(home, '.blood', 'bin', process.platform === 'win32' ? 'blood.exe' : 'blood'),
    );
  }
  for (const bin of candidates) {
    try {
      const version = execFileSync(bin, ['--version'], {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'pipe'],
      }).trim();
      return { bin, version };
    } catch {
      // Try next candidate.
    }
  }
  return null;
}

function parsePackageBlood(source) {
  const nameMatch = source.match(/\bname\s*:\s*"([^"]+)"/);
  const entryMatch = source.match(/\bentry\s*:\s*"([^"]+)"/);
  const versionMatch = source.match(/\bversion\s*:\s*"([^"]+)"/);
  return {
    name: nameMatch ? nameMatch[1] : null,
    entry: entryMatch ? entryMatch[1] : null,
    version: versionMatch ? versionMatch[1] : '0.1.0',
  };
}

function resolveBloodPackageDir(targetDir) {
  const abs = resolve(targetDir);
  if (existsSync(join(abs, 'package.blood'))) {
    return { projectDir: abs, pkgDir: abs };
  }
  const nested = join(abs, 'node');
  if (existsSync(join(nested, 'package.blood'))) {
    return { projectDir: abs, pkgDir: nested };
  }
  throw new Error(
    `No package.blood found in ${abs} (or ${nested}). Run 'manifold init <dir> --blood' first.`,
  );
}

function nativeLibName(pkgName) {
  if (process.platform === 'win32') return `${pkgName}.dll`;
  if (process.platform === 'darwin') return `lib${pkgName}.dylib`;
  return `lib${pkgName}.so`;
}

export async function scaffoldBloodProject(dir, name, flags) {
  const slug =
    name
      .replace(/[^A-Za-z0-9_-]/g, '-')
      .replace(/^-+|-+$/g, '')
      .toLowerCase() || 'blood-fx';
  const pkgName = toBloodIdent(slug);
  const structName = toStructName(slug);
  const displayName = toDisplayName(slug);
  const typeId =
    typeof flags['type-id'] === 'string' && flags['type-id'].trim()
      ? flags['type-id'].trim()
      : `custom/${slug}`;
  if (!/^[A-Za-z0-9_.-]+(?:\/[A-Za-z0-9_.-]+)*$/.test(typeId)) {
    throw new Error(`Invalid --type-id "${typeId}". Expected e.g. custom/${slug}`);
  }
  const stateSchema = fnv1a64Hex(`${typeId}:v1`);
  const withWeb = Boolean(flags.web);

  const targetFiles = [
    'workspace.blood',
    'node/package.blood',
    'node/src/lib.blood',
    'sdk/manifold_node/package.blood',
    'sdk/manifold_node/src/lib.blood',
    'sdk/manifold_node/c/rt_mem.c',
    'effect.js',
    '.gitignore',
    ...(withWeb ? ['index.html'] : []),
  ];
  const forceOverwrite =
    flags.force === true ||
    flags.force === 1 ||
    (typeof flags.force === 'string' && /^(true|1|yes)$/i.test(flags.force.trim()));
  const existingFiles = targetFiles.filter((file) => existsSync(join(dir, file)));
  if (existingFiles.length && !forceOverwrite) {
    console.error(
      `Refusing to overwrite existing file(s) in ${resolve(dir)}: ${existingFiles.join(', ')}\n` +
        'Pass --force (-f) to overwrite.',
    );
    return 1;
  }

  const sdkSrc = resolveBloodSdkSourceDir();
  const sdkDst = join(dir, 'sdk', 'manifold_node');
  const nodeDir = join(dir, 'node');
  await mkdir(join(sdkDst, 'src'), { recursive: true });
  await mkdir(join(sdkDst, 'c'), { recursive: true });
  await mkdir(join(nodeDir, 'src'), { recursive: true });

  await copyFile(join(sdkSrc, 'package.blood'), join(sdkDst, 'package.blood'));
  await copyFile(join(sdkSrc, 'src', 'lib.blood'), join(sdkDst, 'src', 'lib.blood'));
  await copyFile(join(sdkSrc, 'c', 'rt_mem.c'), join(sdkDst, 'c', 'rt_mem.c'));

  const manifestObj = {
    nodes: [
      {
        displayName,
        inputs: [{ name: 'in', signal: 'audio' }],
        outputs: [{ name: 'out', signal: 'audio' }],
        parameters: [
          {
            default: 2.0,
            discrete: false,
            id: 0,
            label: 'Drive',
            max: 12.0,
            min: 0.5,
            name: 'drive',
            unit: 'x',
          },
          {
            default: 0.35,
            discrete: false,
            id: 1,
            label: 'Warmth',
            max: 1.0,
            min: 0.0,
            name: 'warmth',
            unit: '',
          },
          {
            default: 1.0,
            discrete: false,
            id: 2,
            label: 'Mix',
            max: 1.0,
            min: 0.0,
            name: 'mix',
            unit: '',
          },
        ],
        schemaVersion: 1,
        supportsAtomicParameterCommit: true,
        typeId,
        version: '0.1.0',
      },
    ],
    schemaVersion: 1,
  };
  const manifestLiteral = JSON.stringify(JSON.stringify(manifestObj));

  const workspaceBlood = `Workspace {
    members: [
        "sdk/manifold_node",
        "node",
    ],
}
`;

  const packageBlood = `Package {
    name: "${pkgName}",
    entry: "${pkgName}.root",
    caps: [],
    deps: [
        Dep {
            name: "manifold_node",
            source: .Path { path: "../sdk/manifold_node" },
            allow_ffi: true,
        },
    ],
    ffi: Ffi {
        symbols: ["manifold_node_*"],
    },
}
`;

  const libBlood = `/// \`${typeId}\` — Blood DSP node authored on Manifold's \`manifold_node\` SDK.
///
/// Build with \`manifold build .\` to run the \`@budget(max_heap_allocs: 0)\` test
/// and emit both browser Wasm (\`dist/${pkgName}.wasm\`) and native cdylib artifacts.
namespace ${pkgName};

const TYPE_ID: str = "${typeId}"
const STATE_SCHEMA: u64 = ${stateSchema}
const MANIFEST: str = ${manifestLiteral}

const WARMTH_OPEN_HZ: f32 = 18000.0f32
const WARMTH_CLOSED_HZ: f32 = 300.0f32

@repr(C) @derive(Copy)
pub struct ${structName} {
    sample_rate: f32,
    drive_target: f32,
    warmth_target: f32,
    mix_target: f32,
    drive_cur: f32,
    mix_cur: f32,
    smoothing: f32,
    warmth_coeff: f32,
    dc: [manifold_node.DcBlocker; 2],
    warmth_state: [f32; 2],
    peak: f32,
}

fn warmth_coeff(sample_rate: f32, warmth: f32) -> f32 {
    let cutoff: f32 = WARMTH_OPEN_HZ * std.f32.pow(WARMTH_CLOSED_HZ / WARMTH_OPEN_HZ, warmth)
    let limited: f32 = manifold_node.min_f32(cutoff, 0.45f32 * sample_rate)
    1.0f32 - std.f32.exp((0.0f32 - manifold_node.TAU) * limited / sample_rate)
}

fn node_new(sample_rate: f32, drive: f32, warmth: f32, mix: f32) -> ${structName} {
    let dc0 = manifold_node.dc_blocker_new(sample_rate, 10.0f32)
    ${structName} {
        sample_rate: sample_rate,
        drive_target: drive,
        warmth_target: warmth,
        mix_target: mix,
        drive_cur: drive,
        mix_cur: mix,
        smoothing: manifold_node.one_pole_coeff(sample_rate, 0.005f32),
        warmth_coeff: warmth_coeff(sample_rate, warmth),
        dc: [dc0, dc0],
        warmth_state: [0.0f32; 2],
        peak: 0.0f32,
    }
}

/// Core audio kernel: zero \`RtMem\` capability (compile-time proof of no heap allocs).
@overflow(wrap)
fn node_process(mut s: ${structName}, io: manifold_node.StereoIo) needs { std.Unsafe } {
    let start_drive: f32 = s.drive_cur
    let start_mix: f32 = s.mix_cur
    let peak: f32 = 0.0f32

    let ch: u64 = 0u64
    while ch < 2u64 {
        let drive: f32 = start_drive
        let mix: f32 = start_mix
        let dc = s.dc[ch]
        let warmth: f32 = s.warmth_state[ch]
        let i: u64 = 0u64
        while i < io.frames {
            drive = drive + (s.drive_target - drive) * s.smoothing
            mix = mix + (s.mix_target - mix) * s.smoothing
            let inp: f32 = if ch == 0u64 { manifold_node.io_in_l(io, i) } else { manifold_node.io_in_r(io, i) }
            let driven: f32 = drive * inp
            let shaped: f32 = std.f32.tanh(driven) / std.f32.tanh(drive)
            let blocked: f32 = manifold_node.dc_blocker_process(mut dc, shaped)
            warmth = warmth + (blocked - warmth) * s.warmth_coeff
            let sample: f32 = inp + (warmth - inp) * mix
            if ch == 0u64 {
                manifold_node.io_write_l(io, i, sample)
            } else {
                manifold_node.io_write_r(io, i, sample)
            }
            peak = manifold_node.max_f32(peak, manifold_node.abs(sample))
            i += 1u64
        }
        s.dc[ch] = dc
        s.warmth_state[ch] = warmth
        if ch == 1u64 {
            s.drive_cur = drive
            s.mix_cur = mix
        }
        ch += 1u64
    }

    s.peak = peak
}

fn node_set_param(mut s: ${structName}, id: u32, value: f32) -> bool {
    if !manifold_node.is_finite(value) { return false }
    if id == 0u32 && value >= 0.5f32 && value <= 12.0f32 {
        s.drive_target = value
        true
    } else if id == 1u32 && value >= 0.0f32 && value <= 1.0f32 {
        s.warmth_target = value
        s.warmth_coeff = warmth_coeff(s.sample_rate, value)
        true
    } else if id == 2u32 && value >= 0.0f32 && value <= 1.0f32 {
        s.mix_target = value
        true
    } else {
        false
    }
}

fn node_param_target(s: ${structName}, id: u32) -> f32 {
    if id == 0u32 { s.drive_target }
    else if id == 1u32 { s.warmth_target }
    else if id == 2u32 { s.mix_target }
    else { 0.0f32 / 0.0f32 }
}

fn node_reset(mut s: ${structName}) {
    s.drive_cur = s.drive_target
    s.mix_cur = s.mix_target
    manifold_node.dc_blocker_reset(mut s.dc[0u64])
    manifold_node.dc_blocker_reset(mut s.dc[1u64])
    s.warmth_state = [0.0f32; 2]
    s.peak = 0.0f32
}

// ---------------------------------------------------------------------------
// \`manifold-node-v1\` ABI Exports (Wasm + Native cdylib + Live Hot-Reload)
// ---------------------------------------------------------------------------

@export("manifold_node_abi_version")
pub fn manifold_node_abi_version() -> u32 { manifold_node.ABI_VERSION }

@export("manifold_node_buffer")
pub fn manifold_node_buffer(len: std.ffi.CSize) -> std.ffi.MutPtr<u8> {
    provide { manifold_node.RtMem } { manifold_node.host_buffer(len) }
}

@export("manifold_node_manifest_len")
pub fn manifold_node_manifest_len() -> std.ffi.CSize { manifold_node.host_manifest_len(MANIFEST) }

@export("manifold_node_manifest_copy")
pub fn manifold_node_manifest_copy(ptr: std.ffi.MutPtr<u8>, cap: std.ffi.CSize) -> std.ffi.CSize {
    provide { std.Unsafe } { manifold_node.host_manifest_copy(MANIFEST, ptr, cap) }
}

@export("manifold_node_create")
pub fn manifold_node_create(
    type_ptr: std.ffi.Ptr<u8>,
    type_len: std.ffi.CSize,
    cfg_ptr: std.ffi.Ptr<u8>,
    cfg_len: std.ffi.CSize,
    sample_rate: f32,
    max_frames: std.ffi.CSize
) -> std.ffi.MutPtr<u8> {
    if !manifold_node.is_finite(sample_rate) || sample_rate <= 0.0f32 { return std.ffi.MutPtr.null<u8>() }
    provide { manifold_node.RtMem, std.Unsafe } {
        if !manifold_node.type_matches(type_ptr, type_len, TYPE_ID) { return std.ffi.MutPtr.null<u8>() }
        let cfg = manifold_node.config_view(cfg_ptr, cfg_len)
        let init = node_new(
            sample_rate,
            manifold_node.config_clamped(cfg, "drive", 0.5f32, 12.0f32, 2.0f32),
            manifold_node.config_clamped(cfg, "warmth", 0.0f32, 1.0f32, 0.35f32),
            manifold_node.config_clamped(cfg, "mix", 0.0f32, 1.0f32, 1.0f32)
        )
        let pod_token = manifold_node.assert_pod_state(STATE_SCHEMA)
        manifold_node.host_create_stereo_pod<${structName}>(pod_token, max_frames, init)
    }
}

@export("manifold_node_destroy")
pub fn manifold_node_destroy(handle: std.ffi.MutPtr<u8>) {
    provide { manifold_node.RtMem, std.Unsafe } { manifold_node.host_destroy_stereo<${structName}>(handle) }
}

@export("manifold_node_input_ptr")
pub fn manifold_node_input_ptr(h: std.ffi.MutPtr<u8>, p: std.ffi.CSize, ch: std.ffi.CSize) -> std.ffi.MutPtr<f32> {
    provide { std.Unsafe } { manifold_node.host_input_ptr_stereo<${structName}>(h, p, ch) }
}

@export("manifold_node_output_ptr")
pub fn manifold_node_output_ptr(h: std.ffi.MutPtr<u8>, p: std.ffi.CSize, ch: std.ffi.CSize) -> std.ffi.Ptr<f32> {
    provide { std.Unsafe } { manifold_node.host_output_ptr_stereo<${structName}>(h, p, ch) }
}

@export("manifold_node_process")
pub fn manifold_node_process(handle: std.ffi.MutPtr<u8>, frames: std.ffi.CSize) -> u32 {
    if handle.is_null() { return 0u32 }
    provide { std.Unsafe } {
        let s = manifold_node.host_read_state<${structName}>(handle)
        let io = manifold_node.host_stereo_io<${structName}>(handle, frames)
        node_process(mut s, io)
        manifold_node.host_write_state<${structName}>(handle, s)
    }
    1u32
}

@export("manifold_node_set_parameter")
pub fn manifold_node_set_parameter(handle: std.ffi.MutPtr<u8>, id: u32, value: f32) -> u32 {
    if handle.is_null() { return 0u32 }
    let ok: bool = provide { std.Unsafe } {
        let s = manifold_node.host_read_state<${structName}>(handle)
        let res = node_set_param(mut s, id, value)
        manifold_node.host_write_state<${structName}>(handle, s)
        res
    }
    if ok { 1u32 } else { 0u32 }
}

@export("manifold_node_parameter_target")
pub fn manifold_node_parameter_target(handle: std.ffi.MutPtr<u8>, id: u32) -> f32 {
    if handle.is_null() { return 0.0f32 / 0.0f32 }
    provide { std.Unsafe } { node_param_target(manifold_node.host_read_state<${structName}>(handle), id) }
}

@export("manifold_node_send_event")
pub fn manifold_node_send_event(_h: std.ffi.MutPtr<u8>, _k: u32, _a: u32, _b: u32, _c: u32, _v: f32) -> u32 { 0u32 }

@export("manifold_node_reset")
pub fn manifold_node_reset(handle: std.ffi.MutPtr<u8>) {
    if handle.is_null() { return }
    provide { std.Unsafe } {
        let s = manifold_node.host_read_state<${structName}>(handle)
        node_reset(mut s)
        manifold_node.host_write_state<${structName}>(handle, s)
    }
}

@export("manifold_node_meter")
pub fn manifold_node_meter(handle: std.ffi.MutPtr<u8>, band: std.ffi.CSize) -> f32 {
    if handle.is_null() { return 0.0f32 / 0.0f32 }
    provide { std.Unsafe } {
        if band.to_u64() == 0u64 { manifold_node.host_read_state<${structName}>(handle).peak }
        else { 0.0f32 / 0.0f32 }
    }
}

@export("manifold_node_latency")
pub fn manifold_node_latency(_h: std.ffi.MutPtr<u8>) -> u32 { 0u32 }

@export("manifold_node_tail")
pub fn manifold_node_tail(_h: std.ffi.MutPtr<u8>) -> u32 { 0u32 }

@export("manifold_node_state_schema")
pub fn manifold_node_state_schema(h: std.ffi.MutPtr<u8>) -> u64 {
    provide { std.Unsafe } { manifold_node.host_state_schema<${structName}>(h) }
}

@export("manifold_node_state_size")
pub fn manifold_node_state_size(h: std.ffi.MutPtr<u8>) -> std.ffi.CSize {
    provide { std.Unsafe } { manifold_node.host_state_size<${structName}>(h) }
}

@export("manifold_node_export_state")
pub fn manifold_node_export_state(h: std.ffi.MutPtr<u8>, dst: std.ffi.MutPtr<u8>, cap: std.ffi.CSize) -> std.ffi.CSize {
    provide { std.Unsafe } { manifold_node.host_export_state<${structName}>(h, dst, cap) }
}

@export("manifold_node_import_state")
pub fn manifold_node_import_state(h: std.ffi.MutPtr<u8>, schema: u64, src: std.ffi.Ptr<u8>, len: std.ffi.CSize) -> u32 {
    provide { std.Unsafe } { manifold_node.host_import_state<${structName}>(h, schema, src, len) }
}

@export("manifold_node_root")
pub fn root(flag: u32) -> u32 {
    if flag == 0x4d4e_5631 {
        let _ = manifold_node_abi_version()
        let n = manifold_node_manifest_len()
        let p = manifold_node_buffer(n)
        let _ = manifold_node_manifest_copy(p, n)
        let h = manifold_node_create(std.ffi.Ptr.as_const<u8>(p), std.ffi.CSize.from_u64(1u64), std.ffi.Ptr.null<u8>(), std.ffi.CSize.from_u64(0u64), 48000.0f32, std.ffi.CSize.from_u64(128u64))
        let _ = manifold_node_input_ptr(h, std.ffi.CSize.from_u64(0u64), std.ffi.CSize.from_u64(0u64))
        let _ = manifold_node_output_ptr(h, std.ffi.CSize.from_u64(0u64), std.ffi.CSize.from_u64(0u64))
        let _ = manifold_node_process(h, std.ffi.CSize.from_u64(128u64))
        let _ = manifold_node_set_parameter(h, 0u32, 2.0f32)
        let _ = manifold_node_parameter_target(h, 0u32)
        let _ = manifold_node_send_event(h, 0u32, 0u32, 0u32, 0u32, 0.0f32)
        manifold_node_reset(h)
        let _ = manifold_node_meter(h, std.ffi.CSize.from_u64(0u64))
        let _ = manifold_node_latency(h)
        let _ = manifold_node_tail(h)
        let _ = manifold_node_state_schema(h)
        let sz = manifold_node_state_size(h)
        let sp = manifold_node_buffer(sz)
        let _ = manifold_node_export_state(h, sp, sz)
        let _ = manifold_node_import_state(h, STATE_SCHEMA, std.ffi.Ptr.as_const<u8>(sp), sz)
        manifold_node_destroy(h)
    }
    1u32
}

@budget(max_heap_allocs: 0, max_buffer_copies: 0)
fn zero_alloc_check(mut s: ${structName}, io: manifold_node.StereoIo) needs { std.Unsafe } {
    node_process(mut s, io)
}

test "${pkgName} enforces @budget(max_heap_allocs: 0, max_buffer_copies: 0)" {
    let arena = std.arena.SlabArena.new()
    let base: u64 = arena.alloc_bytes(128u64 * 4u64 * 4u64, 16u64)
    assert base != 0u64
    provide { std.Unsafe } {
        let in_l: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base)
        let in_r: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 128u64 * 4u64)
        let out_l: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 256u64 * 4u64)
        let out_r: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 384u64 * 4u64)
        let i: u64 = 0u64
        while i < 128u64 {
            let v: f32 = std.f32.sin(i.to_f32() * 0.1f32) * 0.5f32
            in_l.write_at(i, v)
            in_r.write_at(i, v)
            out_l.write_at(i, 0.0f32)
            out_r.write_at(i, 0.0f32)
            i += 1u64
        }
        let s = node_new(48000.0f32, 4.0f32, 0.4f32, 0.9f32)
        let io = manifold_node.StereoIo {
            in_l: std.ffi.Ptr.as_const<f32>(in_l),
            in_r: std.ffi.Ptr.as_const<f32>(in_r),
            out_l: out_l,
            out_r: out_r,
            frames: 128u64,
        }
        zero_alloc_check(mut s, io)
        assert s.peak > 0.1f32
    }
    std.arena.SlabArena.free(move arena)
}
`;

  const effectJs = `import { createEffect, defineCustomNode } from '@shamanicarts/manifold';

export const bloodNode = defineCustomNode({
  schemaVersion: 1,
  typeId: '${typeId}',
  displayName: '${displayName}',
  version: '0.1.0',
  inputs: [{ name: 'in', signal: 'audio' }],
  outputs: [{ name: 'out', signal: 'audio' }],
  parameters: [
    { id: 0, name: 'drive', label: 'Drive', unit: 'x', min: 0.5, max: 12.0, default: 2.0, discrete: false },
    { id: 1, name: 'warmth', label: 'Warmth', unit: '', min: 0.0, max: 1.0, default: 0.35, discrete: false },
    { id: 2, name: 'mix', label: 'Mix', unit: '', min: 0.0, max: 1.0, default: 1.0, discrete: false },
  ],
});

const fx = createEffect({ id: '${slug}', name: '${displayName}' });
const dsp = fx.add('dsp', bloodNode, { drive: 2.0, warmth: 0.35, mix: 1.0 });

fx.expose('Tone', {
  drive: dsp.parameters.drive,
  warmth: dsp.parameters.warmth,
  mix: dsp.parameters.mix,
});

fx.chain(fx.inputs.audio, dsp, fx.outputs.audio);

export default fx;
`;

  const pkgJson = {
    name: slug,
    version: '0.1.0',
    private: true,
    type: 'module',
    scripts: {
      build: 'manifold build .',
      'build:wasm': 'manifold build . --wasm',
      'build:native': 'manifold build . --native',
      test: 'cd node && blood test',
      inspect: 'manifold inspect effect.js',
      render: `manifold render effect.js --module dist/${pkgName}.wasm --compare drive=1:8`,
      preview: withWeb ? 'manifold preview .' : 'manifold preview effect.js',
    },
    dependencies: {
      '@shamanicarts/manifold': `npm:@jsr/shamanicarts__manifold@^${PKG_VERSION}`,
    },
  };

  await writeFile(join(dir, 'workspace.blood'), workspaceBlood);
  await writeFile(join(nodeDir, 'package.blood'), packageBlood);
  await writeFile(join(nodeDir, 'src', 'lib.blood'), libBlood);
  await writeFile(join(dir, 'effect.js'), effectJs);
  await writeFile(join(dir, '.gitignore'), '.blood/\ndist/\nnode_modules/\n');
  const npmrcPath = join(dir, '.npmrc');
  const jsrLine = '@jsr:registry=https://npm.jsr.io';
  if (existsSync(npmrcPath)) {
    const existingNpmrc = await readFile(npmrcPath, 'utf8');
    if (!/^\s*@jsr:registry\s*=/m.test(existingNpmrc)) {
      const sep = existingNpmrc.length > 0 && !existingNpmrc.endsWith('\n') ? '\n' : '';
      await writeFile(npmrcPath, `${existingNpmrc}${sep}${jsrLine}\n`);
    }
  } else {
    await writeFile(npmrcPath, `${jsrLine}\n`);
  }

  if (withWeb) {
    const webHtml = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${displayName} — Manifold Blood DSP</title>
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold/ui/manifold-ui.css">
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold/ui/project-view.css">
<script type="importmap">
${JSON.stringify(
  {
    imports: {
      '@shamanicarts/manifold': '/node_modules/@shamanicarts/manifold/index.js',
      '@shamanicarts/manifold/browser': '/node_modules/@shamanicarts/manifold/browser.js',
      '@shamanicarts/manifold/ui': '/node_modules/@shamanicarts/manifold/ui/index.js',
    },
  },
  null,
  2,
)}
</script>
</head>
<body class="mf-app">
  <header class="mf-header">
    <div class="mf-brand">
      <span class="mf-brand-wordmark">MANIFOLD</span>
      <strong>${displayName}</strong>
      <span class="mf-sub">Blood DSP · ${typeId}</span>
    </div>
    <span class="mf-status" id="status">Idle</span>
    <span class="mf-spacer"></span>
    <div id="startSlot" style="width: 112px;"></div>
  </header>
  <main class="mf-main">
    <div id="deviceFace" class="mf-card">
      <p class="mf-hint">Run <code>manifold build . --wasm</code> then press Start audio.</p>
    </div>
  </main>
<script type="module">
import device from './effect.js';
import { startEffect } from '@shamanicarts/manifold/browser';
import { applyTheme, mountButton, mountDeviceView } from '@shamanicarts/manifold/ui';

applyTheme(document.documentElement, 'manifold-slate');
const statusEl = document.getElementById('status');
const faceEl = document.getElementById('deviceFace');
let ctx = null, player = null, view = null, stopSrc = null;

const startBtn = mountButton(document.getElementById('startSlot'), {
  label: 'Start audio',
  variant: 'run',
  onClick: async () => {
    if (player) {
      view?.dispose(); view = null;
      stopSrc?.(); stopSrc = null;
      await player.close(); player = null;
      await ctx.close(); ctx = null;
      startBtn.setLabel('Start audio');
      statusEl.textContent = 'Stopped';
      statusEl.className = 'mf-status';
      return;
    }
    try {
      ctx = new AudioContext();
      const bus = ctx.createGain();
      bus.gain.value = 0.14;
      const oscs = [110.0, 164.81, 220.0, 277.18].map((f) => {
        const o = ctx.createOscillator(); o.type = 'sawtooth'; o.frequency.value = f; o.connect(bus); o.start(); return o;
      });
      stopSrc = () => oscs.forEach((o) => { try { o.stop(); } catch {} });
      player = await startEffect(device, {
        context: ctx,
        input: bus,
        output: ctx.destination,
        modules: ['./dist/${pkgName}.wasm'],
      });
      faceEl.className = '';
      faceEl.replaceChildren();
      view = mountDeviceView(faceEl, device, player);
      startBtn.setLabel('Stop audio');
      statusEl.textContent = 'Running · ' + ctx.sampleRate + ' Hz';
      statusEl.className = 'mf-status live';
    } catch (err) {
      statusEl.textContent = 'Error: ' + err.message;
      statusEl.className = 'mf-status err';
    }
  },
});
</script>
</body>
</html>
`;
    await writeFile(join(dir, 'index.html'), webHtml);
  }

  const pkgPath = join(dir, 'package.json');
  let existingPkg = null;
  if (existsSync(pkgPath)) {
    try {
      existingPkg = JSON.parse(await readFile(pkgPath, 'utf8'));
    } catch {
      existingPkg = null;
    }
  }
  if (existingPkg && typeof existingPkg === 'object' && !Array.isArray(existingPkg)) {
    existingPkg.type ??= 'module';
    existingPkg.scripts = { ...(existingPkg.scripts ?? {}) };
    for (const [key, cmd] of Object.entries(pkgJson.scripts)) {
      if (!existingPkg.scripts[key]) existingPkg.scripts[key] = cmd;
    }
    existingPkg.dependencies = { ...(existingPkg.dependencies ?? {}) };
    for (const [key, version] of Object.entries(pkgJson.dependencies)) {
      if (!existingPkg.dependencies[key]) existingPkg.dependencies[key] = version;
    }
    await writeFile(pkgPath, JSON.stringify(existingPkg, null, 2) + '\n');
  } else {
    await writeFile(pkgPath, JSON.stringify(pkgJson, null, 2) + '\n');
  }

  const relDir = relative(process.cwd(), dir) || '.';
  const relEffect = relative(process.cwd(), join(dir, 'effect.js')) || 'effect.js';
  const relWasm = relative(process.cwd(), join(dir, 'dist', `${pkgName}.wasm`));
  console.log(`Scaffolded Blood DSP node (${typeId}) in ${dir}:`);
  console.log(`  - workspace.blood`);
  console.log(`  - sdk/manifold_node/  (Manifold Blood SDK)`);
  console.log(`  - node/package.blood`);
  console.log(`  - node/src/lib.blood  (@budget zero-alloc DSP + hot-reload ABI)`);
  console.log(`  - effect.js`);
  if (withWeb) console.log(`  - index.html          (Manifold House UI)`);
  console.log(`  - package.json`);
  console.log(`  - .npmrc`);
  console.log(
    `\nNext:\n  manifold build ${relDir}\n  manifold render ${relEffect} --module ${relWasm} --compare drive=1:8`,
  );
  return 0;
}

export async function cmdBuild(positionals, flags) {
  if (flags.help) {
    console.log(
      'Usage: manifold build [dir] [--wasm | --native | --all] [--opt 3|z] [--no-test] [--out <dir>] [--json]\n' +
        '  Compile a Blood DSP node package into Manifold-compatible Wasm (manifold-node-v1) and/or native cdylib artifacts.\n' +
        '  --wasm      Build browser/headless Wasm pack (<out>/<pkg>.wasm) and verify ABI v1 + manifest\n' +
        '  --native    Build native shared library (<out>/lib<pkg>.so|.dylib or <pkg>.dll)\n' +
        '  --all       Build both Wasm and native artifacts (default when neither --wasm nor --native is passed)\n' +
        '  --opt 3|z   Optimization level for Wasm builds (default: 3)\n' +
        '  --no-test   Skip `blood test` (@budget zero-alloc check) before compiling\n' +
        '  --out <dir> Output directory (default: <project>/dist)\n' +
        '  --json      Output machine-readable JSON build report',
    );
    return 0;
  }

  const targetDir = positionals[0] ?? '.';
  const { projectDir, pkgDir } = resolveBloodPackageDir(targetDir);
  const pkgSource = await readFile(join(pkgDir, 'package.blood'), 'utf8');
  const pkg = parsePackageBlood(pkgSource);
  if (!pkg.name || !pkg.entry) {
    throw new Error(`package.blood in ${pkgDir} must declare both name: "..." and entry: "..."`);
  }

  const blood = findBloodBinary();
  if (!blood) {
    throw new Error(
      'Blood compiler (`blood`) not found on PATH or in ~/.blood/bin/blood. Set BLOOD_BIN or install Blood first.',
    );
  }

  const opt = flags.opt !== undefined ? String(flags.opt) : '3';
  if (opt !== '3' && opt !== 'z' && opt !== '2' && opt !== '1' && opt !== '0') {
    throw new Error(`Invalid --opt "${opt}". Expected 0, 1, 2, 3, or z.`);
  }

  const explicitWasm = Boolean(flags.wasm);
  const explicitNative = Boolean(flags.native);
  const explicitAll = Boolean(flags.all);
  const wantWasm = explicitAll || explicitWasm || (!explicitWasm && !explicitNative);
  const wantNative = explicitAll || explicitNative || (!explicitWasm && !explicitNative);
  const runTests = !flags['no-test'];
  const outDir = resolve(flags.out ? String(flags.out) : join(projectDir, 'dist'));
  await mkdir(outDir, { recursive: true });

  const t0 = performance.now();
  let testOutput = null;
  if (runTests) {
    testOutput = execFileSync(blood.bin, ['test'], {
      cwd: pkgDir,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    });
  }

  const artifacts = [];
  let verifiedManifest = null;

  if (wantWasm) {
    const wasmPath = join(outDir, `${pkg.name}.wasm`);
    execFileSync(
      blood.bin,
      [
        'build',
        pkg.entry,
        '--emit',
        'cdylib',
        '--target',
        'wasm32-unknown-unknown',
        '--opt',
        opt,
        '-o',
        wasmPath,
      ],
      { cwd: pkgDir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] },
    );
    const wasmBytes = await readFile(wasmPath);
    const coreWasmBytes = await readFile(new URL('../runtime/manifold.wasm', import.meta.url));
    const { manifests } = await instantiateManifoldEngine(coreWasmBytes, [wasmBytes]);
    verifiedManifest = manifests[0];
    artifacts.push({
      target: 'wasm32-unknown-unknown',
      opt,
      path: wasmPath,
      bytes: statSync(wasmPath).size,
      nodes: verifiedManifest.nodes.map((n) => n.typeId),
    });
  }

  if (wantNative) {
    const nativePath = join(outDir, nativeLibName(pkg.name));
    execFileSync(
      blood.bin,
      ['build', pkg.entry, '--emit', 'cdylib', '--opt', '3', '-o', nativePath],
      { cwd: pkgDir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] },
    );
    artifacts.push({
      target: `${process.platform}-${process.arch}`,
      opt: '3',
      path: nativePath,
      bytes: statSync(nativePath).size,
    });
  }

  const elapsedMs = +(performance.now() - t0).toFixed(1);
  const report = {
    ok: true,
    package: pkg.name,
    entry: pkg.entry,
    bloodVersion: blood.version,
    tested: runTests,
    elapsedMs,
    outDir,
    artifacts,
    ...(verifiedManifest ? { manifest: verifiedManifest } : {}),
  };

  if (flags.json) {
    console.log(JSON.stringify(report, null, 2));
    return 0;
  }

  console.log(`Built Blood DSP package ${pkg.name} (${blood.version}) in ${elapsedMs}ms:`);
  if (runTests && testOutput) {
    const summaryLine = testOutput
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean)
      .slice(-1)[0];
    console.log(`  Tests:    PASS${summaryLine ? ` (${summaryLine})` : ''}`);
  }
  for (const a of artifacts) {
    const kb = (a.bytes / 1024).toFixed(1);
    const relPath = relative(process.cwd(), a.path) || a.path;
    console.log(`  Artifact: ${relPath}  (${kb} KiB, ${a.target}, -O${a.opt})`);
  }
  if (verifiedManifest) {
    for (const node of verifiedManifest.nodes) {
      const params = node.parameters.map((p) => p.name).join(', ');
      console.log(`  Node:     ${node.typeId} (${node.displayName}) — params: ${params || 'none'}`);
    }
  }
  const wasmArt = artifacts.find((a) => a.target === 'wasm32-unknown-unknown');
  const effectCandidate = join(projectDir, 'effect.js');
  if (wasmArt && existsSync(effectCandidate)) {
    const relEffect = relative(process.cwd(), effectCandidate) || 'effect.js';
    const relWasm = relative(process.cwd(), wasmArt.path) || wasmArt.path;
    console.log(`\nNext:\n  manifold render ${relEffect} --module ${relWasm}`);
  }
  return 0;
}
