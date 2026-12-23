//! Blood runtime prelude emitted into auto-lowered `manifold-node-v1` packages.
//!
//! Mirrors `manifold_node::dsp_math`, `manifold_pack_fx::tail`, and
//! `manifold_pack_fx::ring` bit-for-bit in zero-allocation Blood.

pub const BLOOD_RUNTIME_HELPERS: &str = r#"
const TAIL_SILENCE: f32 = 5.0e-7f32
const RING_MAX_CHUNK: u64 = 32u64
const RING_GUARD: u64 = 3u64
const RING_MAX_DELAY_CAP: u64 = 0x3fff_0000u64
const LN_2_F32: f32 = 0.6931471805599453f32
const LOG2_E_F32: f32 = 1.4426950408889634f32
const FRAC_PI_2_F32: f32 = 1.5707963267948966f32
const FRAC_PI_4_F32: f32 = 0.7853981633974483f32
const SQRT_2_F32: f32 = 1.4142135623730951f32
const PI_F64: f64 = 3.14159265358979323846
const TAU_F64: f64 = 6.28318530717958647692
const SQRT_2_F64: f64 = 1.41421356237309504880
const FRAC_1_PI_F32: f32 = 0.3183098861837907f32
const FRAC_2_PI_F32: f32 = 0.6366197723675814f32

@inline fn cosh_f64(x: f64) -> f64 { 0.5 * (std.f64.exp(x) + std.f64.exp(0.0 - x)) }
@inline fn log10_f64(x: f64) -> f64 { std.f64.ln(x) * 0.43429448190325182765 }
@inline fn ln_1p_f32(x: f32) -> f32 { std.f64.ln(1.0 + x.to_f64()).to_f32() }

@inline fn is_finite_f32(x: f32) -> bool { (x - x) == 0.0f32 }
@inline fn abs_f32(x: f32) -> f32 { if x < 0.0f32 { 0.0f32 - x } else { x } }
@inline fn abs_f64(x: f64) -> f64 { if x < 0.0 { 0.0 - x } else { x } }
@inline fn min_f32(a: f32, b: f32) -> f32 { if a < b { a } else { b } }
@inline fn max_f32(a: f32, b: f32) -> f32 { if a > b { a } else { b } }
@inline fn min_f64(a: f64, b: f64) -> f64 { if a < b { a } else { b } }
@inline fn max_f64(a: f64, b: f64) -> f64 { if a > b { a } else { b } }
@inline fn min_u32(a: u32, b: u32) -> u32 { if a < b { a } else { b } }
@inline fn max_u32(a: u32, b: u32) -> u32 { if a > b { a } else { b } }
@inline fn min_i32(a: i32, b: i32) -> i32 { if a < b { a } else { b } }
@inline fn max_i32(a: i32, b: i32) -> i32 { if a > b { a } else { b } }
@inline fn min_u64(a: u64, b: u64) -> u64 { if a < b { a } else { b } }
@inline fn max_u64(a: u64, b: u64) -> u64 { if a > b { a } else { b } }
@inline fn clamp_f32(x: f32, lo: f32, hi: f32) -> f32 { if x < lo { lo } else if x > hi { hi } else { x } }
@inline fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 { if x < lo { lo } else if x > hi { hi } else { x } }
@inline fn clamp_i32(x: i32, lo: i32, hi: i32) -> i32 { if x < lo { lo } else if x > hi { hi } else { x } }
@inline fn clamp_u32(x: u32, lo: u32, hi: u32) -> u32 { if x < lo { lo } else if x > hi { hi } else { x } }
@inline fn clamp_u64(x: u64, lo: u64, hi: u64) -> u64 { if x < lo { lo } else if x > hi { hi } else { x } }

@inline
fn wrap_unit_f32(p_in: f32) -> f32 {
    let p: f32 = p_in
    if p >= 1.0f32 {
        p = p - 1.0f32
        if p >= 1.0f32 {
            p = p - std.f32.floor(p)
        }
    } else if p < 0.0f32 {
        p = p + 1.0f32
        if p < 0.0f32 {
            p = p - std.f32.floor(p)
        }
    }
    p
}

@inline
fn wrap_unit_f64(p_in: f64) -> f64 {
    let p: f64 = p_in
    if p >= 1.0 {
        p = p - 1.0
        if p >= 1.0 {
            p = p - std.f64.floor(p)
        }
    } else if p < 0.0 {
        p = p + 1.0
        if p < 0.0 {
            p = p - std.f64.floor(p)
        }
    }
    p
}

@inline
fn rem_euclid_f64(a: f64, b: f64) -> f64 {
    let r: f64 = a - std.f64.floor(a / b) * b
    if r < 0.0 { r + b } else if r >= b { r - b } else { r }
}

@inline
fn wrap_tau_f64(p_in: f64) -> f64 {
    let p: f64 = p_in
    if p >= TAU_F64 {
        p = p - TAU_F64
        if p >= TAU_F64 {
            p = rem_euclid_f64(p, TAU_F64)
        }
    } else if p < 0.0 {
        p = p + TAU_F64
        if p < 0.0 {
            p = rem_euclid_f64(p, TAU_F64)
        }
    }
    p
}

@repr(C) @derive(Copy)
pub struct QuadraturePhasor {
    cos: f64,
    sin: f64,
    rot_cos: f64,
    rot_sin: f64,
}

@inline
fn quad_phasor_new(phase: f64, inc: f64) -> QuadraturePhasor {
    QuadraturePhasor {
        cos: std.f64.cos(phase),
        sin: std.f64.sin(phase),
        rot_cos: std.f64.cos(inc),
        rot_sin: std.f64.sin(inc),
    }
}

@inline
fn quad_phasor_step(mut q: QuadraturePhasor) -> (f64, f64) {
    let out: (f64, f64) = (q.sin, q.cos)
    let next_c: f64 = q.cos * q.rot_cos - q.sin * q.rot_sin
    let next_s: f64 = q.sin * q.rot_cos + q.cos * q.rot_sin
    q.cos = next_c
    q.sin = next_s
    out
}

@inline
fn fast_sin_unit(p_in: f32) -> f32 {
    let p: f32 = wrap_unit_f32(p_in)
    let u: f32 = 4.0f32 * p
    if u > 3.0f32 {
        u = u - 4.0f32
    } else if u > 1.0f32 {
        u = 2.0f32 - u
    }
    let u2: f32 = u * u
    u * (FRAC_PI_2_F32 + u2 * (-0.6459641f32 + u2 * (0.0796926f32 - u2 * 0.0046818f32)))
}

@inline
fn flush_denormal(x: f32) -> f32 {
    if abs_f32(x) < 1.0e-20f32 { 0.0f32 } else { x }
}

@inline
fn fast_tan(x: f32) -> f32 {
    let x2: f32 = x * x
    let x4: f32 = x2 * x2
    let num: f32 = x * (945.0f32 - 105.0f32 * x2 + x4)
    let den: f32 = 945.0f32 - 420.0f32 * x2 + 15.0f32 * x4
    num / den
}

@inline
fn to_radians_f32(deg: f32) -> f32 {
    deg * 0.017453292519943295f32
}

@inline @overflow(wrap)
fn powi_f32(base_in: f32, exp_in: i32) -> f32 {
    let acc: f32 = 1.0f32
    let base: f32 = base_in
    let e: u32 = if exp_in < 0i32 {
        base = 1.0f32 / base
        (0i32 - exp_in).to_u32()
    } else {
        exp_in.to_u32()
    }
    while e > 0u32 {
        if (e & 1u32) != 0u32 {
            acc = acc * base
        }
        e = e >> 1u32
        if e > 0u32 {
            base = base * base
        }
    }
    acc
}

@inline @overflow(wrap)
fn powi_f64(base_in: f64, exp_in: i32) -> f64 {
    let acc: f64 = 1.0
    let base: f64 = base_in
    let e: u32 = if exp_in < 0i32 {
        base = 1.0 / base
        (0i32 - exp_in).to_u32()
    } else {
        exp_in.to_u32()
    }
    while e > 0u32 {
        if (e & 1u32) != 0u32 {
            acc = acc * base
        }
        e = e >> 1u32
        if e > 0u32 {
            base = base * base
        }
    }
    acc
}

@inline @overflow(wrap)
fn sat_add_u64(a: u64, b: u64) -> u64 {
    let sum: u64 = a + b
    if sum < a { 0xffff_ffff_ffff_ffffu64 } else { sum }
}

@inline @overflow(wrap)
fn fast_exp2(x_in: f32) -> f32 {
    let x: f32 = clamp_f32(x_in, -126.0f32, 126.0f32)
    let xi: f32 = std.f32.floor(x)
    let f: f32 = x - xi
    let p: f32 = 1.0f32 + f * (LN_2_F32 + f * (0.2402265f32 + f * (0.0555041f32 + f * 0.0096181f32)))
    let exp_bits: u32 = ((xi.to_i32() + 127i32).to_u32()) << 23u32
    std.f32.from_bits(exp_bits) * p
}

@inline @overflow(wrap)
fn fast_log2(x: f32) -> f32 {
    let bits: u32 = max_f32(x, 1.0e-30f32).to_bits()
    let exp: i32 = (bits >> 23u32).to_i32() - 127i32
    let mant: f32 = std.f32.from_bits((bits & 0x007f_ffffu32) | 0x3f80_0000u32)
    let m: f32 = mant - 1.0f32
    let frac: f32 = m * (LOG2_E_F32 + m * (-0.7213475f32 + m * (0.4808983f32 - m * 0.2037f32)))
    exp.to_f32() + frac
}

@inline @overflow(wrap)
fn fast_db_to_lin(db: f32) -> f32 {
    fast_exp2(db * 0.1660964f32)
}

@inline @overflow(wrap)
fn fast_lin_to_db(x: f32) -> f32 {
    fast_log2(x) * 6.0206f32
}

@inline
fn fast_tanh(x: f32) -> f32 {
    if x >= 3.0f32 {
        1.0f32
    } else if x <= -3.0f32 {
        -1.0f32
    } else {
        let x2: f32 = x * x
        x * (27.0f32 + x2) / (27.0f32 + 9.0f32 * x2)
    }
}

@inline
fn soft_ceiling(x: f32, knee: f32, ceiling: f32) -> f32 {
    let magnitude: f32 = abs_f32(x)
    if magnitude <= knee { return x }
    let room: f32 = ceiling - knee
    let bent: f32 = knee + room * fast_tanh((magnitude - knee) / room)
    std.f32.copysign(bent, x)
}

@inline
fn glide_coefficient(sample_rate: f32, seconds: f32) -> f32 {
    let sr: f64 = max_f32(sample_rate, 1.0f32).to_f64()
    clamp_f64(1.0 - std.f64.exp(-1.0 / (seconds.to_f64() * sr)), 1.0e-5, 1.0).to_f32()
}

@inline
fn glide_step(cur: f32, target: f32, coeff: f32, snap: f32) -> f32 {
    let dist: f32 = target - cur
    if abs_f32(dist) <= snap { target } else { cur + dist * coeff }
}

@repr(C) @derive(Copy)
pub struct SleepGate {
    asleep: bool,
    quiet: u64,
}

fn sleep_gate_new() -> SleepGate {
    SleepGate { asleep: true, quiet: 0u64 }
}

fn sleep_gate_reset(mut g: SleepGate) {
    g.asleep = true
    g.quiet = 0u64
}

@inline
fn sleep_gate_skip(mut g: SleepGate, input_peak: f32) -> bool {
    let silent: bool = input_peak <= TAIL_SILENCE
    if !silent {
        g.asleep = false
        g.quiet = 0u64
    }
    g.asleep
}

@inline @overflow(wrap)
fn sleep_gate_settle(mut g: SleepGate, activity: f32, frames: u64, memory: u64) -> bool {
    if activity > TAIL_SILENCE {
        g.quiet = 0u64
        return false
    }
    g.quiet = sat_add_u64(g.quiet, frames)
    if g.quiet > memory {
        g.asleep = true
    }
    g.asleep
}

@repr(C) @derive(Copy)
pub struct DcBlocker {
    x: f32,
    y: f32,
    r: f32,
}

fn dc_blocker_new(sample_rate: f32, hz: f32) -> DcBlocker {
    DcBlocker {
        x: 0.0f32,
        y: 0.0f32,
        r: clamp_f32(1.0f32 - TAU_F32 * hz / max_f32(sample_rate, 1.0f32), 0.9f32, 0.99999f32),
    }
}

fn dc_blocker_reset(mut d: DcBlocker) {
    d.x = 0.0f32
    d.y = 0.0f32
}

@inline
fn dc_blocker_process(mut d: DcBlocker, x: f32) -> f32 {
    let y: f32 = x - d.x + d.r * d.y
    d.x = x
    d.y = y
    y
}

@inline
fn dc_blocker_level(d: DcBlocker) -> f32 {
    abs_f32(d.y)
}

@repr(C) @derive(Copy)
pub struct Clock {
    write: u64,
    live: u64,
}

fn clock_default() -> Clock {
    Clock { write: 0u64, live: 0u64 }
}

@inline @overflow(wrap)
fn clock_advance(mut c: Clock, samples: u64) {
    c.write = c.write + samples
    c.live = sat_add_u64(c.live, samples)
}

@inline
fn clock_clear(mut c: Clock) {
    c.live = 0u64
}

@repr(C) @derive(Copy)
pub struct Ring {
    buf: std.ffi.MutPtr<f32>,
    mask: u64,
}

@overflow(wrap)
fn next_pow2_min64(v: u64) -> u64 {
    let p: u64 = 64u64
    while p < v && p < 0x4000_0000u64 {
        p = p * 2u64
    }
    p
}

fn ring_new(max_delay: u64) -> Ring needs { RtMem, std.Unsafe } {
    if max_delay > RING_MAX_DELAY_CAP {
        return Ring { buf: std.ffi.MutPtr.null<f32>(), mask: 0u64 }
    }
    let cap: u64 = next_pow2_min64(max_delay + 4u64 + RING_MAX_CHUNK)
    let len: u64 = cap + RING_GUARD
    let raw: std.ffi.MutPtr<u8> = RtMem.alloc(
        std.ffi.CSize.from_u64(len * 4u64),
        std.ffi.CSize.from_u64(16u64)
    )
    let ptr: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(raw.raw())
    if ptr.is_null() {
        return Ring { buf: std.ffi.MutPtr.null<f32>(), mask: 0u64 }
    }
    fill_buf(ptr, len, 0.0f32)
    Ring { buf: ptr, mask: cap - 1u64 }
}

@inline
fn ring_is_valid(r: Ring) -> bool {
    !r.buf.is_null() && r.mask >= 63u64
}

fn ring_free(mut r: Ring) needs { RtMem, std.Unsafe } {
    if !r.buf.is_null() {
        let len: u64 = r.mask + 1u64 + RING_GUARD
        let raw: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(r.buf.raw())
        RtMem.free(raw, std.ffi.CSize.from_u64(len * 4u64))
        r.buf = std.ffi.MutPtr.null<f32>()
        r.mask = 0u64
    }
}

@inline @overflow(wrap)
fn ring_max_delay(r: Ring) -> f32 {
    if r.mask < 63u64 { return 1.0f32 }
    (r.mask + 1u64 - 4u64 - RING_MAX_CHUNK).to_f32()
}

@inline @overflow(wrap)
fn ring_store(r: Ring, at: u64, val: f32) needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 { return }
    let idx: u64 = at & r.mask
    r.buf.write_at(idx, val)
    if idx < RING_GUARD {
        r.buf.write_at(r.mask + 1u64 + idx, val)
    }
}

@inline @overflow(wrap)
fn ring_seal(r: Ring, clock: Clock) needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 { return }
    ring_store(r, clock.write - 1u64, 0.0f32)
    ring_store(r, clock.write - 2u64, 0.0f32)
    ring_store(r, clock.write - 3u64, 0.0f32)
}

@inline @overflow(wrap)
fn ring_put(r: Ring, clock: Clock, value: f32) needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 { return }
    let clean: f32 = if abs_f32(value) < 1.0e6f32 { value } else { 0.0f32 }
    ring_store(r, clock.write, clean)
}

@inline @overflow(wrap)
fn ring_read_int(r: Ring, clock: Clock, whole: u64) -> f32 needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 || whole > clock.live { return 0.0f32 }
    r.buf.read_at((clock.write - whole) & r.mask)
}

@inline @overflow(wrap)
fn ring_read(r: Ring, clock: Clock, delay_in: f32) -> f32 needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 { return 0.0f32 }
    let delay: f32 = clamp_f32(delay_in, 1.0f32, ring_max_delay(r))
    let whole: u64 = delay.to_u64()
    if whole > clock.live { return 0.0f32 }
    let fraction: f32 = delay - whole.to_f32()
    if whole < 2u64 {
        let newer: f32 = ring_read_int(r, clock, 1u64)
        return newer + (ring_read_int(r, clock, 2u64) - newer) * fraction
    }
    let start: u64 = (clock.write - (whole + 2u64)) & r.mask
    let x0: f32 = r.buf.read_at(start)
    let x1: f32 = r.buf.read_at(start + 1u64)
    let x2: f32 = r.buf.read_at(start + 2u64)
    let x3: f32 = r.buf.read_at(start + 3u64)
    let t: f32 = 1.0f32 - fraction
    let t2: f32 = t * t
    let w0: f32 = t * (-0.5f32 + t * (1.0f32 - 0.5f32 * t))
    let w1: f32 = 1.0f32 + t2 * (1.5f32 * t - 2.5f32)
    let w2: f32 = t * (0.5f32 + t * (2.0f32 - 1.5f32 * t))
    let w3: f32 = t2 * (0.5f32 * t - 0.5f32)
    x0 * w0 + x1 * w1 + x2 * w2 + x3 * w3
}

@overflow(wrap)
fn fill_buf(dst: std.ffi.MutPtr<f32>, n: u64, v: f32) needs { std.Unsafe } {
    let i: u64 = 0u64
    while i < n {
        dst.write_at(i, v)
        i += 1u64
    }
}

@overflow(wrap)
fn block_peak_buf(in_l: std.ffi.Ptr<f32>, in_r: std.ffi.Ptr<f32>, n: u64) -> f32 needs { std.Unsafe } {
    let peak: f32 = 0.0f32
    let i: u64 = 0u64
    while i < n {
        peak = max_f32(peak, max_f32(abs_f32(in_l.read_at(i)), abs_f32(in_r.read_at(i))))
        i += 1u64
    }
    peak
}

@overflow(wrap)
fn block_peak_mut_buf(out_l: std.ffi.MutPtr<f32>, out_r: std.ffi.MutPtr<f32>, n: u64) -> f32 needs { std.Unsafe } {
    let peak: f32 = 0.0f32
    let i: u64 = 0u64
    while i < n {
        peak = max_f32(peak, max_f32(abs_f32(out_l.read_at(i)), abs_f32(out_r.read_at(i))))
        i += 1u64
    }
    peak
}

fn bytes_match_str(ptr: std.ffi.Ptr<u8>, len: u64, expected: str) -> bool needs { std.Unsafe } {
    if len != expected.len() { return false }
    let i: u64 = 0u64
    while i < len {
        if ptr.read_at(i) != expected.byte(i) { return false }
        i += 1u64
    }
    true
}

@inline
fn is_json_ws(b: u8) -> bool {
    b == 32u8 || b == 9u8 || b == 10u8 || b == 13u8
}

@inline
fn is_json_num_end(b: u8) -> bool {
    is_json_ws(b) || b == 44u8 || b == 125u8 || b == 93u8
}

fn skip_json_string(ptr: std.ffi.Ptr<u8>, len: u64, pos: u64) -> u64 needs { std.Unsafe } {
    let i: u64 = pos + 1u64
    while i < len {
        let b: u8 = ptr.read_at(i)
        if b == 92u8 {
            i += 2u64
        } else if b == 34u8 {
            return i + 1u64
        } else {
            i += 1u64
        }
    }
    len
}

fn parse_json_f32(ptr: std.ffi.Ptr<u8>, len: u64, key: str, fallback: f32) -> f32 needs { std.Unsafe } {
    if ptr.is_null() || len == 0u64 { return fallback }
    let klen: u64 = key.len()
    let i: u64 = 0u64
    let depth: u64 = 0u64
    let bracket_depth: u64 = 0u64
    let expect_key: bool = false

    while i < len {
        let b: u8 = ptr.read_at(i)
        if is_json_ws(b) {
            i += 1u64
        } else if b == 123u8 {
            depth += 1u64
            expect_key = depth == 1u64 && bracket_depth == 0u64
            i += 1u64
        } else if b == 125u8 {
            if depth > 0u64 { depth -= 1u64 }
            expect_key = false
            i += 1u64
        } else if b == 91u8 {
            bracket_depth += 1u64
            expect_key = false
            i += 1u64
        } else if b == 93u8 {
            if bracket_depth > 0u64 { bracket_depth -= 1u64 }
            expect_key = false
            i += 1u64
        } else if b == 44u8 {
            expect_key = depth == 1u64 && bracket_depth == 0u64
            i += 1u64
        } else if b == 34u8 {
            let end_str: u64 = skip_json_string(ptr, len, i)
            if expect_key && depth == 1u64 && end_str > i + 1u64 && (end_str - i - 2u64) == klen {
                let matched: bool = true
                let j: u64 = 0u64
                while j < klen {
                    if ptr.read_at(i + 1u64 + j) != key.byte(j) {
                        matched = false
                        break
                    }
                    j += 1u64
                }
                if matched {
                    let p: u64 = end_str
                    while p < len && is_json_ws(ptr.read_at(p)) { p += 1u64 }
                    if p < len && ptr.read_at(p) == 58u8 {
                        p += 1u64
                        while p < len && is_json_ws(ptr.read_at(p)) { p += 1u64 }
                        let neg: bool = false
                        if p < len && ptr.read_at(p) == 45u8 {
                            neg = true
                            p += 1u64
                        }
                        let val: f64 = 0.0
                        let int_digits: u64 = 0u64
                        while p < len {
                            let db: u8 = ptr.read_at(p)
                            if db >= 48u8 && db <= 57u8 {
                                val = val * 10.0 + (db - 48u8).to_f64()
                                int_digits += 1u64
                                p += 1u64
                            } else {
                                break
                            }
                        }
                        let valid_num: bool = int_digits > 0u64
                        if valid_num && p < len && ptr.read_at(p) == 46u8 {
                            p += 1u64
                            let scale: f64 = 0.1
                            let frac_digits: u64 = 0u64
                            while p < len {
                                let db: u8 = ptr.read_at(p)
                                if db >= 48u8 && db <= 57u8 {
                                    val = val + (db - 48u8).to_f64() * scale
                                    scale = scale * 0.1
                                    frac_digits += 1u64
                                    p += 1u64
                                } else {
                                    break
                                }
                            }
                            if frac_digits == 0u64 { valid_num = false }
                        }
                        let exp_val: i64 = 0i64
                        let has_exp: bool = false
                        if valid_num && p < len && (ptr.read_at(p) == 101u8 || ptr.read_at(p) == 69u8) {
                            has_exp = true
                            p += 1u64
                            let exp_neg: bool = false
                            if p < len && ptr.read_at(p) == 45u8 {
                                exp_neg = true
                                p += 1u64
                            } else if p < len && ptr.read_at(p) == 43u8 {
                                p += 1u64
                            }
                            let exp_digits: u64 = 0u64
                            let exp_mag: i64 = 0i64
                            while p < len {
                                let db: u8 = ptr.read_at(p)
                                if db >= 48u8 && db <= 57u8 {
                                    if exp_mag < 10000i64 {
                                        exp_mag = exp_mag * 10i64 + (db - 48u8).to_i64()
                                    }
                                    exp_digits += 1u64
                                    p += 1u64
                                } else {
                                    break
                                }
                            }
                            if exp_digits == 0u64 {
                                valid_num = false
                            } else {
                                exp_val = if exp_neg { 0i64 - exp_mag } else { exp_mag }
                            }
                        }
                        if valid_num && (p == len || is_json_num_end(ptr.read_at(p))) {
                            if has_exp {
                                if exp_val > 308i64 {
                                    return fallback
                                } else if exp_val < -324i64 {
                                    val = 0.0
                                } else {
                                    val = val * std.f64.pow(10.0, exp_val.to_f64())
                                }
                            }
                            let signed: f64 = if neg { 0.0 - val } else { val }
                            let out: f32 = signed.to_f32()
                            if is_finite_f32(out) { return out }
                        }
                        return fallback
                    }
                }
            }
            expect_key = false
            i = end_str
        } else {
            expect_key = false
            i += 1u64
        }
    }
    fallback
}

"#;

pub const BLOOD_SIMD4_HELPERS: &str = r#"
@repr(C) @derive(Copy)
pub struct Simd4 {
    v: [f32; 4],
}

@inline fn simd4_zero() -> Simd4 { Simd4 { v: [0.0f32, 0.0f32, 0.0f32, 0.0f32] } }
@inline fn simd4_splat(x: f32) -> Simd4 { Simd4 { v: [x, x, x, x] } }
@inline fn simd4_new(a: f32, b: f32, c: f32, d: f32) -> Simd4 { Simd4 { v: [a, b, c, d] } }
@inline fn simd4_load(src: [f32; 4]) -> Simd4 { Simd4 { v: src } }
@inline fn simd4_to_array(a: Simd4) -> [f32; 4] { a.v }
@inline fn simd4_add(a: Simd4, b: Simd4) -> Simd4 {
    Simd4 { v: [a.v[0u64] + b.v[0u64], a.v[1u64] + b.v[1u64], a.v[2u64] + b.v[2u64], a.v[3u64] + b.v[3u64]] }
}
@inline fn simd4_sub(a: Simd4, b: Simd4) -> Simd4 {
    Simd4 { v: [a.v[0u64] - b.v[0u64], a.v[1u64] - b.v[1u64], a.v[2u64] - b.v[2u64], a.v[3u64] - b.v[3u64]] }
}
@inline fn simd4_mul(a: Simd4, b: Simd4) -> Simd4 {
    Simd4 { v: [a.v[0u64] * b.v[0u64], a.v[1u64] * b.v[1u64], a.v[2u64] * b.v[2u64], a.v[3u64] * b.v[3u64]] }
}
@inline fn simd4_mul_add(a: Simd4, b: Simd4, c: Simd4) -> Simd4 {
    Simd4 {
        v: [
            a.v[0u64] * b.v[0u64] + c.v[0u64],
            a.v[1u64] * b.v[1u64] + c.v[1u64],
            a.v[2u64] * b.v[2u64] + c.v[2u64],
            a.v[3u64] * b.v[3u64] + c.v[3u64],
        ]
    }
}
@inline fn simd4_max(a: Simd4, b: Simd4) -> Simd4 {
    Simd4 { v: [max_f32(a.v[0u64], b.v[0u64]), max_f32(a.v[1u64], b.v[1u64]), max_f32(a.v[2u64], b.v[2u64]), max_f32(a.v[3u64], b.v[3u64])] }
}
@inline fn simd4_sqrt(a: Simd4) -> Simd4 {
    Simd4 { v: [std.f32.sqrt(a.v[0u64]), std.f32.sqrt(a.v[1u64]), std.f32.sqrt(a.v[2u64]), std.f32.sqrt(a.v[3u64])] }
}
@inline fn simd4_hsum(a: Simd4) -> f32 {
    (a.v[0u64] + a.v[2u64]) + (a.v[1u64] + a.v[3u64])
}
"#;

pub const BLOOD_OVERSAMPLE_HELPERS: &str = r#"
const OS_MAX_SIDE: u64 = 16u64
const OS_MAX_HISTORY: u64 = 32u64
const OS_STAGE1_SIDE: u64 = 15u64
const OS_STAGE2_SIDE: u64 = 7u64

@inline
fn os_bessel_i0(x: f64) -> f64 {
    let q: f64 = 0.25 * x * x
    let term: f64 = 1.0
    let sum: f64 = 1.0
    let k: u64 = 1u64
    while k < 64u64 {
        let kf: f64 = (k * k).to_f64()
        term = term * (q / kf)
        sum = sum + term
        if term < sum * 1.0e-17 {
            break
        }
        k = k + 1u64
    }
    sum
}

@inline
fn os_kaiser_beta(attenuation_db: f64) -> f64 {
    if attenuation_db > 50.0 {
        0.1102 * (attenuation_db - 8.7)
    } else if attenuation_db >= 21.0 {
        0.5842 * std.f64.pow(attenuation_db - 21.0, 0.4) + 0.07886 * (attenuation_db - 21.0)
    } else {
        0.0
    }
}

@repr(C) @derive(Copy)
pub struct HalfBandTaps {
    side: u64,
    taps: [f32; 16],
}

@overflow(wrap)
fn half_band_taps_design(side: u64, attenuation_db: f64) -> HalfBandTaps {
    let centre: f64 = (2u64 * side - 1u64).to_f64()
    let beta: f64 = os_kaiser_beta(attenuation_db)
    let window_norm: f64 = os_bessel_i0(beta)
    let raw: [f64; 16] = [0.0; 16]
    let j: u64 = 0u64
    while j < side {
        let offset: f64 = (2u64 * j + 1u64).to_f64()
        let sign: f64 = if (j & 1u64) == 0u64 { 1.0 } else { -1.0 }
        let ideal: f64 = sign / (PI_F64 * offset)
        let ratio: f64 = offset / centre
        let window: f64 = os_bessel_i0(beta * std.f64.sqrt(max_f64(1.0 - ratio * ratio, 0.0))) / window_norm
        raw[j] = ideal * window
        j = j + 1u64
    }
    let side_sum: f64 = 0.0
    let s: u64 = 0u64
    while s < side {
        side_sum = side_sum + raw[s]
        s = s + 1u64
    }
    let scale: f64 = 0.25 / side_sum
    let taps: [f32; 16] = [0.0f32; 16]
    let k: u64 = 0u64
    while k < side {
        taps[k] = (raw[k] * scale).to_f32()
        k = k + 1u64
    }
    HalfBandTaps { side: side, taps: taps }
}

@inline @overflow(wrap)
fn half_band_taps_centre(t: HalfBandTaps) -> u64 {
    2u64 * t.side - 1u64
}

@repr(C) @derive(Copy)
pub struct OsHistory {
    len: u64,
    position: u64,
    samples: [f32; 64],
}

fn os_history_new(len: u64) -> OsHistory {
    OsHistory { len: len, position: 0u64, samples: [0.0f32; 64] }
}

fn os_history_reset(mut h: OsHistory) {
    h.position = 0u64
    h.samples = [0.0f32; 64]
}

@inline @overflow(wrap)
fn os_history_push(mut h: OsHistory, value: f32) {
    if h.position == 0u64 {
        h.position = h.len - 1u64
    } else {
        h.position = h.position - 1u64
    }
    h.samples[h.position] = value
    h.samples[h.position + h.len] = value
}

@inline @overflow(wrap)
fn half_band_symmetric_sum(t: HalfBandTaps, h: OsHistory) -> f32 {
    let side: u64 = t.side
    let pos: u64 = h.position
    let sum: f32 = 0.0f32
    let j: u64 = 0u64
    while j < side {
        let a: f32 = h.samples[pos + side - 1u64 - j]
        let b: f32 = h.samples[pos + side + j]
        sum = sum + t.taps[j] * (a + b)
        j = j + 1u64
    }
    sum
}

@repr(C) @derive(Copy)
pub struct OsInterpolator {
    taps: HalfBandTaps,
    history: [OsHistory; 2],
}

fn os_interp_new(taps: HalfBandTaps) -> OsInterpolator {
    let h: OsHistory = os_history_new(2u64 * taps.side)
    OsInterpolator { taps: taps, history: [h, h] }
}

fn os_interp_reset(mut ip: OsInterpolator) {
    os_history_reset(mut ip.history[0u64])
    os_history_reset(mut ip.history[1u64])
}

@inline @overflow(wrap)
fn os_interp_process(mut ip: OsInterpolator, input: [f32; 2]) -> [[f32; 2]; 2] {
    let even: [f32; 2] = [0.0f32; 2]
    let odd: [f32; 2] = [0.0f32; 2]
    let ch: u64 = 0u64
    while ch < 2u64 {
        os_history_push(mut ip.history[ch], input[ch])
        even[ch] = 2.0f32 * half_band_symmetric_sum(ip.taps, ip.history[ch])
        odd[ch] = ip.history[ch].samples[ip.history[ch].position + ip.taps.side - 1u64]
        ch = ch + 1u64
    }
    [even, odd]
}

@repr(C) @derive(Copy)
pub struct OsDecimator {
    taps: HalfBandTaps,
    even: [OsHistory; 2],
    odd: [OsHistory; 2],
}

fn os_decim_new(taps: HalfBandTaps) -> OsDecimator {
    let e: OsHistory = os_history_new(2u64 * taps.side)
    let o: OsHistory = os_history_new(taps.side)
    OsDecimator { taps: taps, even: [e, e], odd: [o, o] }
}

fn os_decim_reset(mut d: OsDecimator) {
    os_history_reset(mut d.even[0u64])
    os_history_reset(mut d.even[1u64])
    os_history_reset(mut d.odd[0u64])
    os_history_reset(mut d.odd[1u64])
}

@inline @overflow(wrap)
fn os_decim_process(mut d: OsDecimator, even: [f32; 2], odd: [f32; 2]) -> [f32; 2] {
    let out: [f32; 2] = [0.0f32; 2]
    let ch: u64 = 0u64
    while ch < 2u64 {
        os_history_push(mut d.even[ch], even[ch])
        let centre: f32 = d.odd[ch].samples[d.odd[ch].position + d.taps.side - 1u64]
        out[ch] = 0.5f32 * centre + half_band_symmetric_sum(d.taps, d.even[ch])
        os_history_push(mut d.odd[ch], odd[ch])
        ch = ch + 1u64
    }
    out
}

@repr(C) @derive(Copy)
pub struct Decimator2x {
    down1: OsDecimator,
}

fn decimator2x_new() -> Decimator2x {
    let stage1: HalfBandTaps = half_band_taps_design(OS_STAGE1_SIDE, 110.0)
    Decimator2x { down1: os_decim_new(stage1) }
}

fn decimator2x_reset(mut d: Decimator2x) {
    os_decim_reset(mut d.down1)
}

@inline
fn decimator2x_process(mut d: Decimator2x, samples: [[f32; 2]; 2]) -> [f32; 2] {
    os_decim_process(mut d.down1, samples[0u64], samples[1u64])
}

@repr(C) @derive(Copy)
pub struct Decimator4x {
    down2: OsDecimator,
    down1: OsDecimator,
}

fn decimator4x_new() -> Decimator4x {
    let stage1: HalfBandTaps = half_band_taps_design(OS_STAGE1_SIDE, 110.0)
    let stage2: HalfBandTaps = half_band_taps_design(OS_STAGE2_SIDE, 110.0)
    Decimator4x { down2: os_decim_new(stage2), down1: os_decim_new(stage1) }
}

fn decimator4x_reset(mut d: Decimator4x) {
    os_decim_reset(mut d.down2)
    os_decim_reset(mut d.down1)
}

@inline
fn decimator4x_process(mut d: Decimator4x, samples: [[f32; 2]; 4]) -> [f32; 2] {
    let m0: [f32; 2] = os_decim_process(mut d.down2, samples[0u64], samples[1u64])
    let m1: [f32; 2] = os_decim_process(mut d.down2, samples[2u64], samples[3u64])
    os_decim_process(mut d.down1, m0, m1)
}

@repr(C) @derive(Copy)
pub struct Oversampler2x {
    up: OsInterpolator,
    down: OsDecimator,
}

fn oversampler2x_new() -> Oversampler2x {
    let taps: HalfBandTaps = half_band_taps_design(OS_STAGE1_SIDE, 110.0)
    Oversampler2x { up: os_interp_new(taps), down: os_decim_new(taps) }
}

fn oversampler2x_reset(mut o: Oversampler2x) {
    os_interp_reset(mut o.up)
    os_decim_reset(mut o.down)
}

@inline fn oversampler2x_latency(o: Oversampler2x) -> u64 { half_band_taps_centre(o.up.taps) }

@repr(C) @derive(Copy)
pub struct Oversampler4x {
    up1: OsInterpolator,
    up2: OsInterpolator,
    down2: OsDecimator,
    down1: OsDecimator,
    align: [f32; 2],
}

fn oversampler4x_new() -> Oversampler4x {
    let stage1: HalfBandTaps = half_band_taps_design(OS_STAGE1_SIDE, 110.0)
    let stage2: HalfBandTaps = half_band_taps_design(OS_STAGE2_SIDE, 110.0)
    Oversampler4x {
        up1: os_interp_new(stage1),
        up2: os_interp_new(stage2),
        down2: os_decim_new(stage2),
        down1: os_decim_new(stage1),
        align: [0.0f32; 2],
    }
}

fn oversampler4x_reset(mut o: Oversampler4x) {
    os_interp_reset(mut o.up1)
    os_interp_reset(mut o.up2)
    os_decim_reset(mut o.down2)
    os_decim_reset(mut o.down1)
    o.align = [0.0f32; 2]
}

@inline @overflow(wrap)
fn oversampler4x_latency(o: Oversampler4x) -> u64 {
    (2u64 * half_band_taps_centre(o.up1.taps) + half_band_taps_centre(o.up2.taps) + 1u64) / 2u64
}
"#;

pub const RT_MEM_C: &str = include_str!("rt_mem.c");
