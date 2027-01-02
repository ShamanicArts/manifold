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
const FRAC_PI_2_F64: f64 = 1.57079632679489661923
const FRAC_2_PI_F64: f64 = 0.63661977236758134308
const SQRT_2_F64: f64 = 1.41421356237309504880
const FRAC_1_PI_F32: f32 = 0.3183098861837907f32
const FRAC_2_PI_F32: f32 = 0.6366197723675814f32

@inline
fn cosh_f64(x: f64) -> f64 {
    let ax: f64 = if x < 0.0 { 0.0 - x } else { x }
    if ax > 20.0 {
        std.f64.exp(ax - 0.6931471805599453)
    } else {
        0.5 * (std.f64.exp(ax) + std.f64.exp(0.0 - ax))
    }
}
@inline fn cosh_f32(x: f32) -> f32 { cosh_f64(x.to_f64()).to_f32() }
@inline fn log10_f64(x: f64) -> f64 { std.f64.ln(x) * 0.43429448190325182765 }
@inline fn ln_1p_f32(x: f32) -> f32 { std.f64.ln(1.0 + x.to_f64()).to_f32() }
@inline fn ln_1p_f64(x: f64) -> f64 { std.f64.ln(1.0 + x) }

@inline fn is_finite_f32(x: f32) -> bool { (x - x) == 0.0f32 }
@inline fn is_finite_f64(x: f64) -> bool { (x - x) == 0.0 }
@inline
fn rem_euclid_f32(a: f32, b: f32) -> f32 {
    let bm: f32 = if b < 0.0f32 { 0.0f32 - b } else { b }
    let r: f32 = a - std.f32.floor(a / bm) * bm
    if r < 0.0f32 { r + bm } else if r >= bm { r - bm } else { r }
}
@inline fn abs_f32(x: f32) -> f32 { if x < 0.0f32 { 0.0f32 - x } else { x } }
@inline fn abs_f64(x: f64) -> f64 { if x < 0.0 { 0.0 - x } else { x } }
@inline fn min_f32(a: f32, b: f32) -> f32 { if a < b { a } else { b } }
@inline fn max_f32(a: f32, b: f32) -> f32 { if a > b { a } else { b } }
@inline fn min_f64(a: f64, b: f64) -> f64 { if a < b { a } else { b } }
@inline fn max_f64(a: f64, b: f64) -> f64 { if a > b { a } else { b } }
@inline fn min_u16(a: u16, b: u16) -> u16 { if a < b { a } else { b } }
@inline fn max_u16(a: u16, b: u16) -> u16 { if a > b { a } else { b } }
@inline fn clamp_u16(x: u16, lo: u16, hi: u16) -> u16 { if x < lo { lo } else if x > hi { hi } else { x } }
@inline fn min_u32(a: u32, b: u32) -> u32 { if a < b { a } else { b } }
@inline fn max_u32(a: u32, b: u32) -> u32 { if a > b { a } else { b } }
@inline fn min_i32(a: i32, b: i32) -> i32 { if a < b { a } else { b } }
@inline fn max_i32(a: i32, b: i32) -> i32 { if a > b { a } else { b } }
@inline fn abs_i32(x: i32) -> i32 { if x < 0i32 { 0i32 - x } else { x } }
@inline fn min_i64(a: i64, b: i64) -> i64 { if a < b { a } else { b } }
@inline fn max_i64(a: i64, b: i64) -> i64 { if a > b { a } else { b } }
@inline fn abs_i64(x: i64) -> i64 { if x < 0i64 { 0i64 - x } else { x } }
@inline fn clamp_i64(x: i64, lo: i64, hi: i64) -> i64 { if x < lo { lo } else if x > hi { hi } else { x } }
@inline @overflow(wrap)
fn div_euclid_i32(a: i32, b: i32) -> i32 {
    if b == 0i32 {
        return 0i32
    }
    if b == -1i32 {
        return 0i32 - a
    }
    let q: i32 = a / b
    let r: i32 = a % b
    if r < 0i32 {
        if b > 0i32 { q - 1i32 } else { q + 1i32 }
    } else {
        q
    }
}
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
    let bm: f64 = abs_f64(b)
    if bm == 0.0 || !is_finite_f64(bm) {
        return 0.0 / 0.0
    }
    let r: f64 = a - std.f64.floor(a / bm) * bm
    if r < 0.0 { r + bm } else if r >= bm { r - bm } else { r }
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
fn sat_add_u32(a: u32, b: u32) -> u32 {
    let sum: u32 = a + b
    if sum < a { 0xffff_ffffu32 } else { sum }
}

@inline @overflow(wrap)
fn sat_sub_u32(a: u32, b: u32) -> u32 {
    if a > b { a - b } else { 0u32 }
}

@inline @overflow(wrap)
fn sat_sub_u64(a: u64, b: u64) -> u64 {
    if a > b { a - b } else { 0u64 }
}

@inline @overflow(wrap)
fn f32_to_u64_sat(x: f32) -> u64 {
    if !(x > 0.0f32) {
        0u64
    } else if x >= 18446744073709551616.0f32 {
        0xffff_ffff_ffff_ffffu64
    } else {
        x.to_u64()
    }
}

@inline @overflow(wrap)
fn f64_to_u64_sat(x: f64) -> u64 {
    if !(x > 0.0) {
        0u64
    } else if x >= 18446744073709551616.0 {
        0xffff_ffff_ffff_ffffu64
    } else {
        x.to_u64()
    }
}

@inline @overflow(wrap)
fn f32_to_u32_sat(x: f32) -> u32 {
    if !(x > 0.0f32) {
        0u32
    } else if x >= 4294967296.0f32 {
        0xffff_ffffu32
    } else {
        x.to_u32()
    }
}

@inline @overflow(wrap)
fn f64_to_u32_sat(x: f64) -> u32 {
    if !(x > 0.0) {
        0u32
    } else if x >= 4294967296.0 {
        0xffff_ffffu32
    } else {
        x.to_u32()
    }
}

@inline
fn min_u8(a: u8, b: u8) -> u8 {
    if a < b { a } else { b }
}

@inline
fn max_u8(a: u8, b: u8) -> u8 {
    if a > b { a } else { b }
}

@inline
fn clamp_u8(x: u8, lo: u8, hi: u8) -> u8 {
    min_u8(max_u8(x, lo), hi)
}

@inline @overflow(wrap)
fn f32_to_u16_sat(x: f32) -> u16 {
    if !(x > 0.0f32) {
        0u16
    } else if x >= 65535.0f32 {
        65535u16
    } else {
        x.to_u16()
    }
}

@inline @overflow(wrap)
fn f64_to_u16_sat(x: f64) -> u16 {
    if !(x > 0.0) {
        0u16
    } else if x >= 65535.0 {
        65535u16
    } else {
        x.to_u16()
    }
}

@inline @overflow(wrap)
fn f32_to_i32_sat(x: f32) -> i32 {
    if x != x {
        0i32
    } else if x >= 2147483648.0f32 {
        2147483647i32
    } else if x <= -2147483648.0f32 {
        -2147483647i32 - 1i32
    } else {
        x.to_i32()
    }
}

@inline @overflow(wrap)
fn f64_to_i32_sat(x: f64) -> i32 {
    if x != x {
        0i32
    } else if x >= 2147483647.0 {
        2147483647i32
    } else if x <= -2147483648.0 {
        -2147483647i32 - 1i32
    } else {
        x.to_i32()
    }
}

@inline @overflow(wrap)
fn f32_to_i64_sat(x: f32) -> i64 {
    if x != x {
        0i64
    } else if x >= 9223372036854775808.0f32 {
        9223372036854775807i64
    } else if x <= -9223372036854775808.0f32 {
        -9223372036854775807i64 - 1i64
    } else {
        x.to_i64()
    }
}

@inline @overflow(wrap)
fn f64_to_i64_sat(x: f64) -> i64 {
    if x != x {
        0i64
    } else if x >= 9223372036854775808.0 {
        9223372036854775807i64
    } else if x <= -9223372036854775808.0 {
        -9223372036854775807i64 - 1i64
    } else {
        x.to_i64()
    }
}

@inline @overflow(wrap)
fn f32_to_u8_sat(x: f32) -> u8 {
    if !(x > 0.0f32) {
        0u8
    } else if x >= 255.0f32 {
        255u8
    } else {
        x.to_u8()
    }
}

@inline @overflow(wrap)
fn f64_to_u8_sat(x: f64) -> u8 {
    if !(x > 0.0) {
        0u8
    } else if x >= 255.0 {
        255u8
    } else {
        x.to_u8()
    }
}

@repr(C) @derive(Copy)
pub struct TransportState {
    playing: bool,
    tempo_bpm: f64,
    ppq_position: f64,
    bar_start_ppq: f64,
    time_sig_num: u16,
    time_sig_den: u16,
    valid: bool,
}

@inline
fn transport_default() -> TransportState {
    TransportState {
        playing: false,
        tempo_bpm: 120.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4u16,
        time_sig_den: 4u16,
        valid: false,
    }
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

@inline @overflow(wrap)
fn fast_powf_unit(u: f32, exp: f32) -> f32 {
    if u <= 0.0f32 {
        0.0f32
    } else if u >= 1.0f32 {
        1.0f32
    } else {
        clamp_f32(fast_exp2(exp * fast_log2(u)), 0.0f32, 1.0f32)
    }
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
pub struct TailFlusher {
    rem: u64,
    total: u64,
}

fn tail_flusher_new() -> TailFlusher {
    TailFlusher { rem: 0u64, total: 1u64 }
}

@inline
fn tail_flusher_arm(mut f: TailFlusher, sample_rate: f32) {
    if f.rem == 0u64 {
        let raw: f32 = max_f32(sample_rate, 1.0f32) * 0.003f32
        let n_f: f32 = max_f32(std.f64.round(raw.to_f64()).to_f32(), 1.0f32)
        let n: u64 = f32_to_u64_sat(n_f)
        f.total = n
        f.rem = n
    }
}

@inline
fn tail_flusher_reset(mut f: TailFlusher) {
    f.rem = 0u64
}

@inline
fn tail_flusher_is_active(f: TailFlusher) -> bool {
    f.rem > 0u64
}

@inline
fn tail_flusher_remaining(f: TailFlusher) -> u64 {
    f.rem
}

@inline @overflow(wrap)
fn tail_flusher_step(mut f: TailFlusher) -> (f32, bool) {
    if f.rem == 0u64 {
        return (1.0f32, false)
    }
    f.rem -= 1u64
    let denom: u64 = if f.total > 1u64 { f.total } else { 1u64 }
    let frac: f64 = f.rem.to_f64() / denom.to_f64()
    let gain: f32 = (0.5 - 0.5 * std.f64.cos(PI_F64 * frac)).to_f32()
    (gain, f.rem == 0u64)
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

@overflow(wrap)
fn sleep_gate_wake_offset(g: SleepGate, left: std.ffi.Ptr<f32>, right: std.ffi.Ptr<f32>, n: u64, peak: f32) -> u64 needs { std.Unsafe } {
    if !g.asleep || peak <= TAIL_SILENCE { return 0u64 }
    let i: u64 = 0u64
    while i < n {
        if abs_f32(left.read_at(i)) > TAIL_SILENCE || abs_f32(right.read_at(i)) > TAIL_SILENCE { return i }
        i += 1u64
    }
    n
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

@inline
fn dc_blocker_state(d: DcBlocker) -> (f32, f32, f32) {
    (d.x, d.y, d.r)
}

@inline
fn dc_blocker_set_state(mut d: DcBlocker, x: f32, y: f32) {
    d.x = x
    d.y = y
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
    c.write = 0u64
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

@overflow(wrap)
fn next_pow2_u64(v: u64) -> u64 {
    if v <= 1u64 { return 1u64 }
    let p: u64 = 1u64
    while p < v && p < 0x4000_0000u64 {
        p = p * 2u64
    }
    p
}

@inline @overflow(wrap)
fn rem_euclid_i32(x: i32, rhs: i32) -> i32 {
    if rhs == 0i32 { return 0i32 }
    if rhs == -1i32 { return 0i32 }
    let r: i32 = x % rhs
    let abs_rhs: i32 = if rhs < 0i32 { 0i32 - rhs } else { rhs }
    if r < 0i32 { r + abs_rhs } else { r }
}

@inline @overflow(wrap)
fn rem_euclid_i64(x: i64, rhs: i64) -> i64 {
    if rhs == 0i64 { return 0i64 }
    if rhs == -1i64 { return 0i64 }
    let r: i64 = x % rhs
    let abs_rhs: i64 = if rhs < 0i64 { 0i64 - rhs } else { rhs }
    if r < 0i64 { r + abs_rhs } else { r }
}

@inline @overflow(wrap)
fn trailing_zeros_u64(v_in: u64) -> u32 {
    if v_in == 0u64 { return 64u32 }
    let v: u64 = v_in
    let n: u32 = 0u32
    while (v & 1u64) == 0u64 {
        v = v >> 1u64
        n += 1u32
    }
    n
}

@inline @overflow(wrap)
fn trailing_zeros_u32(v_in: u32) -> u32 {
    if v_in == 0u32 { return 32u32 }
    let v: u32 = v_in
    let n: u32 = 0u32
    while (v & 1u32) == 0u32 {
        v = v >> 1u32
        n += 1u32
    }
    n
}

@inline @overflow(wrap)
fn reverse_bits_u64(v_in: u64) -> u64 {
    let v: u64 = v_in
    let r: u64 = 0u64
    let i: u32 = 0u32
    while i < 64u32 {
        r = (r << 1u64) | (v & 1u64)
        v = v >> 1u64
        i += 1u32
    }
    r
}

@inline @overflow(wrap)
fn reverse_bits_u32(v_in: u32) -> u32 {
    let v: u32 = v_in
    let r: u32 = 0u32
    let i: u32 = 0u32
    while i < 32u32 {
        r = (r << 1u32) | (v & 1u32)
        v = v >> 1u32
        i += 1u32
    }
    r
}

@inline
fn hypot_f64(a_in: f64, b_in: f64) -> f64 {
    let a: f64 = std.f64.abs(a_in)
    let b: f64 = std.f64.abs(b_in)
    if a == (1.0 / 0.0) || b == (1.0 / 0.0) { return 1.0 / 0.0 }
    let hi: f64 = if a > b { a } else { b }
    let lo: f64 = if a > b { b } else { a }
    if hi == 0.0 { return 0.0 }
    let r: f64 = lo / hi
    hi * std.f64.sqrt(1.0 + r * r)
}

@inline
fn hypot_f32(a_in: f32, b_in: f32) -> f32 {
    hypot_f64(a_in.to_f64(), b_in.to_f64()).to_f32()
}

const F32_BUF_MAX_LEN: u64 = 16_777_216u64

@repr(C) @derive(Copy)
pub struct F32Buf {
    ptr: std.ffi.MutPtr<f32>,
    len: u64,
}

fn f32_buf_empty() -> F32Buf {
    F32Buf { ptr: std.ffi.MutPtr.null<f32>(), len: 0u64 }
}

fn f32_buf_new(len: u64, fill: f32) -> F32Buf needs { RtMem, std.Unsafe } {
    if len == 0u64 {
        return f32_buf_empty()
    }
    if len > F32_BUF_MAX_LEN {
        return F32Buf { ptr: std.ffi.MutPtr.null<f32>(), len: 1u64 }
    }
    let bytes: u64 = len * 4u64
    let raw: std.ffi.MutPtr<u8> = RtMem.alloc(std.ffi.CSize.from_u64(bytes), std.ffi.CSize.from_u64(16u64))
    if raw.is_null() {
        return F32Buf { ptr: std.ffi.MutPtr.null<f32>(), len: 1u64 }
    }
    let ptr: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(raw.raw())
    let i: u64 = 0u64
    while i < len {
        ptr.write_at(i, fill)
        i += 1u64
    }
    F32Buf { ptr: ptr, len: len }
}

@inline
fn f32_buf_is_valid(b: F32Buf) -> bool {
    !b.ptr.is_null() || b.len == 0u64
}

fn f32_buf_free(mut b: F32Buf) needs { RtMem, std.Unsafe } {
    if !b.ptr.is_null() && b.len > 0u64 {
        let raw: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(b.ptr.raw())
        RtMem.free(raw, std.ffi.CSize.from_u64(b.len * 4u64))
        b.ptr = std.ffi.MutPtr.null<f32>()
        b.len = 0u64
    }
}

@inline
fn f32_buf_fill(b: F32Buf, val: f32) needs { std.Unsafe } {
    if b.ptr.is_null() { return }
    let i: u64 = 0u64
    while i < b.len {
        b.ptr.write_at(i, val)
        i += 1u64
    }
}

@inline
fn f32_buf_get(b: F32Buf, idx: u64) -> f32 needs { std.Unsafe } {
    if !b.ptr.is_null() && idx < b.len {
        b.ptr.read_at(idx)
    } else {
        0.0f32
    }
}

@inline
fn f32_buf_set(b: F32Buf, idx: u64, val: f32) needs { std.Unsafe } {
    if !b.ptr.is_null() && idx < b.len {
        b.ptr.write_at(idx, val)
    }
}

@inline
fn f32_buf_copy_from(dst: F32Buf, src: F32Buf) needs { std.Unsafe } {
    if dst.ptr.is_null() || src.ptr.is_null() || dst.ptr.raw() == src.ptr.raw() {
        return
    }
    let n: u64 = min_u64(dst.len, src.len)
    let i: u64 = 0u64
    while i < n {
        dst.ptr.write_at(i, src.ptr.read_at(i))
        i += 1u64
    }
}

fn f32_buf_deinterleave_stereo(
    data: std.ffi.Ptr<f32>,
    frames: u64,
    mut dst_l: F32Buf,
    mut dst_r: F32Buf
) -> bool needs { RtMem, std.Unsafe } {
    if frames == 0u64 || data.is_null() || frames > F32_BUF_MAX_LEN {
        return false
    }
    let new_l: F32Buf = f32_buf_new(frames, 0.0f32)
    if !f32_buf_is_valid(new_l) {
        return false
    }
    let new_r: F32Buf = f32_buf_new(frames, 0.0f32)
    if !f32_buf_is_valid(new_r) {
        f32_buf_free(mut new_l)
        return false
    }
    let i: u64 = 0u64
    while i < frames {
        let l: f32 = data.read_at(i * 2u64)
        let r: f32 = data.read_at(i * 2u64 + 1u64)
        new_l.ptr.write_at(i, if is_finite_f32(l) { l } else { 0.0f32 })
        new_r.ptr.write_at(i, if is_finite_f32(r) { r } else { 0.0f32 })
        i += 1u64
    }
    f32_buf_free(mut dst_l)
    f32_buf_free(mut dst_r)
    dst_l = new_l
    dst_r = new_r
    true
}

@repr(C) @derive(Copy)
pub struct U64Buf {
    ptr: std.ffi.MutPtr<u64>,
    len: u64,
}

fn u64_buf_empty() -> U64Buf {
    U64Buf { ptr: std.ffi.MutPtr.null<u64>(), len: 0u64 }
}

fn u64_buf_new(len: u64, fill: u64) -> U64Buf needs { RtMem, std.Unsafe } {
    if len == 0u64 {
        return u64_buf_empty()
    }
    if len > F32_BUF_MAX_LEN {
        return U64Buf { ptr: std.ffi.MutPtr.null<u64>(), len: 1u64 }
    }
    let bytes: u64 = len * 8u64
    let raw: std.ffi.MutPtr<u8> = RtMem.alloc(std.ffi.CSize.from_u64(bytes), std.ffi.CSize.from_u64(16u64))
    if raw.is_null() {
        return U64Buf { ptr: std.ffi.MutPtr.null<u64>(), len: 1u64 }
    }
    let ptr: std.ffi.MutPtr<u64> = std.ffi.MutPtr.from_raw<u64>(raw.raw())
    let i: u64 = 0u64
    while i < len {
        ptr.write_at(i, fill)
        i += 1u64
    }
    U64Buf { ptr: ptr, len: len }
}

@inline
fn u64_buf_is_valid(b: U64Buf) -> bool {
    !b.ptr.is_null() || b.len == 0u64
}

fn u64_buf_free(mut b: U64Buf) needs { RtMem, std.Unsafe } {
    if !b.ptr.is_null() && b.len > 0u64 {
        let raw: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(b.ptr.raw())
        RtMem.free(raw, std.ffi.CSize.from_u64(b.len * 8u64))
        b.ptr = std.ffi.MutPtr.null<u64>()
        b.len = 0u64
    }
}

@inline
fn u64_buf_fill(b: U64Buf, val: u64) needs { std.Unsafe } {
    if b.ptr.is_null() { return }
    let i: u64 = 0u64
    while i < b.len {
        b.ptr.write_at(i, val)
        i += 1u64
    }
}

@inline
fn u64_buf_get(b: U64Buf, idx: u64) -> u64 needs { std.Unsafe } {
    if !b.ptr.is_null() && idx < b.len {
        b.ptr.read_at(idx)
    } else {
        0u64
    }
}

@inline
fn u64_buf_set(b: U64Buf, idx: u64, val: u64) needs { std.Unsafe } {
    if !b.ptr.is_null() && idx < b.len {
        b.ptr.write_at(idx, val)
    }
}

@repr(C) @derive(Copy)
pub struct EventKind {
    kind: u32,
    a: u32,
    b: u32,
    c: u32,
    value: f32,
}

@inline @overflow(wrap)
fn event_write_words(out_words: std.ffi.MutPtr<u32>, idx: u64, port: u32, ev: EventKind) needs { std.Unsafe } {
    let base: u64 = idx * 6u64
    out_words.write_at(base, port)
    out_words.write_at(base + 1u64, ev.kind)
    out_words.write_at(base + 2u64, ev.a)
    out_words.write_at(base + 3u64, ev.b)
    out_words.write_at(base + 4u64, ev.c)
    out_words.write_at(base + 5u64, ev.value.to_bits())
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
fn ring_capacity(r: Ring) -> u64 {
    if r.mask < 63u64 { 0u64 } else { r.mask + 1u64 }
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
fn cubic_weights(t: f32) -> [f32; 4] {
    let t2: f32 = t * t
    [
        t * (-0.5f32 + t * (1.0f32 - 0.5f32 * t)),
        1.0f32 + t2 * (1.5f32 * t - 2.5f32),
        t * (0.5f32 + t * (2.0f32 - 1.5f32 * t)),
        t2 * (0.5f32 * t - 0.5f32),
    ]
}

@repr(C) @derive(Copy)
pub struct FixedTap {
    whole: u64,
    weights: [f32; 4],
}

@inline @overflow(wrap)
fn fixed_tap_new(delay_in: f32) -> FixedTap {
    let delay: f32 = max_f32(delay_in, 2.0f32)
    let whole: u64 = delay.to_u64()
    FixedTap {
        whole: whole,
        weights: cubic_weights(1.0f32 - (delay - whole.to_f32())),
    }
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
    let w: [f32; 4] = cubic_weights(1.0f32 - fraction)
    x0 * w[0u64] + x1 * w[1u64] + x2 * w[2u64] + x3 * w[3u64]
}

@inline @overflow(wrap)
fn ring_put_ptr(r: Ring, clock: Clock, ptr: std.ffi.Ptr<f32>, start_in: u64, frames_in: u64) needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 || ptr.is_null() { return }
    let start: u64 = clock.write & r.mask
    let end: u64 = start + frames_in
    if start >= RING_GUARD && end <= r.mask + 1u64 {
        let i: u64 = 0u64
        while i < frames_in {
            let v: f32 = ptr.read_at(start_in + i)
            let clean: f32 = if abs_f32(v) < 1.0e6f32 { v } else { 0.0f32 }
            r.buf.write_at(start + i, clean)
            i += 1u64
        }
    } else {
        let i: u64 = 0u64
        while i < frames_in {
            let v: f32 = ptr.read_at(start_in + i)
            let clean: f32 = if abs_f32(v) < 1.0e6f32 { v } else { 0.0f32 }
            ring_store(r, clock.write + i, clean)
            i += 1u64
        }
    }
}

@inline @overflow(wrap)
fn ring_put_block_32(r: Ring, clock: Clock, values: [f32; 32], count_in: u64) needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 { return }
    let count: u64 = min_u64(count_in, 32u64)
    let start: u64 = clock.write & r.mask
    let end: u64 = start + count
    if start >= RING_GUARD && end <= r.mask + 1u64 {
        let i: u64 = 0u64
        while i < count {
            let v: f32 = values[i]
            let clean: f32 = if abs_f32(v) < 1.0e6f32 { v } else { 0.0f32 }
            r.buf.write_at(start + i, clean)
            i += 1u64
        }
    } else {
        let i: u64 = 0u64
        while i < count {
            let v: f32 = values[i]
            let clean: f32 = if abs_f32(v) < 1.0e6f32 { v } else { 0.0f32 }
            ring_store(r, clock.write + i, clean)
            i += 1u64
        }
    }
}

@inline @overflow(wrap)
fn ring_read_glide_32(r: Ring, clock: Clock, delay: f32, step: f32, mut out: [f32; 32], frames_in: u64) needs { std.Unsafe } {
    let frames: u64 = min_u64(frames_in, 32u64)
    if r.buf.is_null() || r.mask < 63u64 {
        let z: u64 = 0u64
        while z < frames {
            out[z] = 0.0f32
            z += 1u64
        }
        return
    }
    let max_d: f32 = ring_max_delay(r)
    let capacity: u64 = r.mask + 1u64
    let at: u64 = 0u64
    while at < frames {
        let d: f32 = clamp_f32(delay + step * at.to_f32(), 2.0f32, max_d)
        let whole: u64 = d.to_u64()
        let fraction: f32 = d - whole.to_f32()
        let room: f32 = if step > 0.0f32 {
            (1.0f32 - fraction) / step
        } else if step < 0.0f32 {
            fraction / (0.0f32 - step)
        } else {
            frames.to_f32()
        }
        let rem: u64 = frames - at
        let room_u: u64 = if room >= rem.to_f32() { rem } else if room <= 0.0f32 { 0u64 } else { room.to_u64() }
        let run: u64 = min_u64(room_u + 1u64, rem)
        let live: u64 = clock.live + at
        if whole > live {
            run = min_u64(run, whole - live)
            let z: u64 = 0u64
            while z < run {
                out[at + z] = 0.0f32
                z += 1u64
            }
            at += run
            continue
        }
        let start: u64 = ((clock.write + at) - (whole + 2u64)) & r.mask
        run = min_u64(run, capacity - start)
        let first: f32 = 1.0f32 - fraction
        let i: u64 = 0u64
        while i < run {
            let w: [f32; 4] = cubic_weights(first - step * (i.to_i32()).to_f32())
            out[at + i] = r.buf.read_at(start + i) * w[0u64]
                + r.buf.read_at(start + i + 1u64) * w[1u64]
                + r.buf.read_at(start + i + 2u64) * w[2u64]
                + r.buf.read_at(start + i + 3u64) * w[3u64]
            i += 1u64
        }
        at += run
    }
}

@inline @overflow(wrap)
fn ring_accumulate_tap_32(r: Ring, clock: Clock, tap: FixedTap, gain: f32, mut out: [f32; 32], frames_in: u64) needs { std.Unsafe } {
    if r.buf.is_null() || r.mask < 63u64 { return }
    let frames: u64 = min_u64(frames_in, 32u64)
    let w0: f32 = tap.weights[0u64] * gain
    let w1: f32 = tap.weights[1u64] * gain
    let w2: f32 = tap.weights[2u64] * gain
    let w3: f32 = tap.weights[3u64] * gain
    let start: u64 = (clock.write - (tap.whole + 2u64)) & r.mask
    let buf_len: u64 = r.mask + 1u64 + RING_GUARD
    if tap.whole <= clock.live && start + frames + 3u64 <= buf_len {
        let i: u64 = 0u64
        while i < frames {
            out[i] += r.buf.read_at(start + i) * w0
                + r.buf.read_at(start + i + 1u64) * w1
                + r.buf.read_at(start + i + 2u64) * w2
                + r.buf.read_at(start + i + 3u64) * w3
            i += 1u64
        }
        return
    }
    let offset: u64 = 0u64
    while offset < frames {
        if tap.whole <= clock.live + offset {
            let ws: u64 = ((clock.write + offset) - (tap.whole + 2u64)) & r.mask
            out[offset] += r.buf.read_at(ws) * w0
                + r.buf.read_at(ws + 1u64) * w1
                + r.buf.read_at(ws + 2u64) * w2
                + r.buf.read_at(ws + 3u64) * w3
        }
        offset += 1u64
    }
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
const OS_STAGE3_SIDE: u64 = 5u64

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

@repr(C) @derive(Copy)
pub struct Oversampler8x {
    up1: OsInterpolator,
    up2: OsInterpolator,
    up3: OsInterpolator,
    down3: OsDecimator,
    down2: OsDecimator,
    down1: OsDecimator,
    align4: [f32; 2],
}

fn oversampler8x_new() -> Oversampler8x {
    let stage1: HalfBandTaps = half_band_taps_design(OS_STAGE1_SIDE, 110.0)
    let stage2: HalfBandTaps = half_band_taps_design(OS_STAGE2_SIDE, 110.0)
    let stage3: HalfBandTaps = half_band_taps_design(OS_STAGE3_SIDE, 110.0)
    Oversampler8x {
        up1: os_interp_new(stage1),
        up2: os_interp_new(stage2),
        up3: os_interp_new(stage3),
        down3: os_decim_new(stage3),
        down2: os_decim_new(stage2),
        down1: os_decim_new(stage1),
        align4: [0.0f32; 2],
    }
}

fn oversampler8x_reset(mut o: Oversampler8x) {
    os_interp_reset(mut o.up1)
    os_interp_reset(mut o.up2)
    os_interp_reset(mut o.up3)
    os_decim_reset(mut o.down3)
    os_decim_reset(mut o.down2)
    os_decim_reset(mut o.down1)
    o.align4 = [0.0f32; 2]
}

@inline @overflow(wrap)
fn oversampler8x_latency(o: Oversampler8x) -> u64 {
    let stage3_at_2x: u64 = (half_band_taps_centre(o.up3.taps) + 1u64) / 2u64
    let stage2_and_3_at_1x: u64 = (half_band_taps_centre(o.up2.taps) + stage3_at_2x) / 2u64
    half_band_taps_centre(o.up1.taps) + stage2_and_3_at_1x
}
"#;

pub const BLOOD_ADAA_HELPERS: &str = r#"
const CURVE_TANH: u8 = 0u8
const CURVE_TUBE: u8 = 1u8
const CURVE_ARCTANGENT: u8 = 2u8
const CURVE_HARD_CLIP: u8 = 3u8
const CURVE_FOLD: u8 = 4u8
const CURVE_ALGEBRAIC: u8 = 5u8
const CURVE_SOFT_KNEE: u8 = 6u8

const ADAA_SMALL_STEP: f32 = 0.5f32
const ADAA_TANH_INTEGRAL_LIMIT: f32 = 2.3483865f32
const ADAA_TUBE_FLOOR: f32 = 0.8f32
const ADAA_DIODE_POS: f32 = 0.95f32
const ADAA_DIODE_NEG: f32 = 0.42f32

@inline
fn adaa_tanh_integral(x: f32) -> f32 {
    let m: f32 = abs_f32(x)
    if m >= 3.0f32 {
        m - 3.0f32 + ADAA_TANH_INTEGRAL_LIMIT
    } else {
        let x2: f32 = x * x
        x2 * (1.0f32 / 18.0f32) + (4.0f32 / 3.0f32) * ln_1p_f32(x2 * (1.0f32 / 3.0f32))
    }
}

@inline
fn adaa_curve_from_index(idx: u64) -> u8 {
    if idx == 1u64 { CURVE_TUBE }
    else if idx == 2u64 { CURVE_ARCTANGENT }
    else if idx == 3u64 { CURVE_HARD_CLIP }
    else if idx == 4u64 { CURVE_FOLD }
    else if idx == 5u64 { CURVE_ALGEBRAIC }
    else if idx == 6u64 { CURVE_SOFT_KNEE }
    else { CURVE_TANH }
}

@inline
fn adaa_curve_value(curve: u8, x: f32) -> f32 {
    if curve == CURVE_TANH {
        fast_tanh(x)
    } else if curve == CURVE_TUBE {
        if x >= 0.0f32 { fast_tanh(x) } else { ADAA_TUBE_FLOOR * fast_tanh(x * (1.0f32 / ADAA_TUBE_FLOOR)) }
    } else if curve == CURVE_ARCTANGENT {
        FRAC_2_PI_F32 * std.f32.atan(x * 1.5f32)
    } else if curve == CURVE_HARD_CLIP {
        clamp_f32(x, -1.0f32, 1.0f32)
    } else if curve == CURVE_FOLD {
        let m: f32 = abs_f32(x)
        let folded: f32 = if m <= 1.0f32 { m } else { max_f32(2.0f32 - m, -1.0f32) }
        std.f32.copysign(folded, x) * (if folded < 0.0f32 { -1.0f32 } else { 1.0f32 })
    } else if curve == CURVE_ALGEBRAIC {
        x / std.f32.sqrt(1.0f32 + x * x)
    } else {
        if x >= 0.0f32 { ADAA_DIODE_POS * fast_tanh(x * (1.0f32 / ADAA_DIODE_POS)) }
        else { ADAA_DIODE_NEG * fast_tanh(x * (1.0f32 / ADAA_DIODE_NEG)) }
    }
}

@inline
fn adaa_curve_integral(curve: u8, x: f32) -> f32 {
    if curve == CURVE_TANH {
        adaa_tanh_integral(x)
    } else if curve == CURVE_TUBE {
        if x >= 0.0f32 { adaa_tanh_integral(x) }
        else { ADAA_TUBE_FLOOR * ADAA_TUBE_FLOOR * adaa_tanh_integral(x * (1.0f32 / ADAA_TUBE_FLOOR)) }
    } else if curve == CURVE_ARCTANGENT {
        let scaled: f32 = 1.5f32 * x
        FRAC_2_PI_F32 * (x * std.f32.atan(scaled) - ln_1p_f32(scaled * scaled) * (1.0f32 / 3.0f32))
    } else if curve == CURVE_HARD_CLIP {
        let m: f32 = abs_f32(x)
        if m <= 1.0f32 { 0.5f32 * x * x } else { m - 0.5f32 }
    } else if curve == CURVE_FOLD {
        let m: f32 = abs_f32(x)
        if m <= 1.0f32 { 0.5f32 * x * x }
        else if m <= 3.0f32 { 2.0f32 * m - 0.5f32 * x * x - 1.0f32 }
        else { 3.5f32 - m }
    } else if curve == CURVE_ALGEBRAIC {
        std.f32.sqrt(1.0f32 + x * x)
    } else {
        if x >= 0.0f32 { ADAA_DIODE_POS * ADAA_DIODE_POS * adaa_tanh_integral(x * (1.0f32 / ADAA_DIODE_POS)) }
        else { ADAA_DIODE_NEG * ADAA_DIODE_NEG * adaa_tanh_integral(x * (1.0f32 / ADAA_DIODE_NEG)) }
    }
}

@inline
fn adaa_curve_average(curve: u8, a: f32, b: f32, mut at_a: f32) -> f32 {
    if curve == CURVE_ALGEBRAIC {
        return (a + b) / (std.f32.sqrt(1.0f32 + a * a) + std.f32.sqrt(1.0f32 + b * b))
    }
    let step: f32 = b - a
    let q_lim: f32 = if curve == CURVE_HARD_CLIP || curve == CURVE_FOLD { 0.01f32 } else { ADAA_SMALL_STEP }
    if abs_f32(step) < q_lim {
        at_a = 0.0f32 / 0.0f32
        let centre: f32 = 0.5f32 * (a + b)
        let reach: f32 = step * 0.28867513f32
        return 0.5f32 * (adaa_curve_value(curve, centre - reach) + adaa_curve_value(curve, centre + reach))
    }
    let from: f32 = if at_a != at_a { adaa_curve_integral(curve, a) } else { at_a }
    let to: f32 = adaa_curve_integral(curve, b)
    at_a = to
    (to - from) / step
}

@repr(C) @derive(Copy)
pub struct Emphasis {
    y: f32,
}

@inline fn emphasis_default() -> Emphasis { Emphasis { y: 0.0f32 } }

@inline
fn emphasis_process(mut e: Emphasis, x: f32) -> f32 {
    e.y = 1.3f32 * x - 0.3f32 * e.y
    e.y
}

@inline fn emphasis_level(e: Emphasis) -> f32 { abs_f32(e.y) }

@repr(C) @derive(Copy)
pub struct FoldAdaa2 {
    x1: f64,
    f1_1: f64,
    f2_1: f64,
    d1_prev: f64,
    dx_prev: f64,
    primed: bool,
}

@inline
fn fold_adaa2_value(x: f64) -> f64 {
    let m: f64 = abs_f64(x)
    let folded: f64 = if m <= 1.0 { m } else { max_f64(2.0 - m, -1.0) }
    if x >= 0.0 { folded } else { 0.0 - folded }
}

@inline
fn fold_adaa2_f1(x: f64) -> f64 {
    let m: f64 = abs_f64(x)
    if m <= 1.0 { 0.5 * m * m }
    else if m <= 3.0 { 2.0 * m - 0.5 * m * m - 1.0 }
    else { 3.5 - m }
}

@inline
fn fold_adaa2_f2(x: f64) -> f64 {
    let m: f64 = abs_f64(x)
    let v: f64 = if m <= 1.0 { m * m * m * (1.0 / 6.0) }
        else if m <= 3.0 { m * m - m * m * m * (1.0 / 6.0) - m + (1.0 / 3.0) }
        else { 3.5 * m - 0.5 * m * m - (25.0 / 6.0) }
    if x >= 0.0 { v } else { 0.0 - v }
}

@inline
fn fold_adaa2_new() -> FoldAdaa2 {
    FoldAdaa2 { x1: 0.0, f1_1: 0.0, f2_1: 0.0, d1_prev: 0.0, dx_prev: 0.0, primed: false }
}

@inline
fn fold_adaa2_settle_at(mut f: FoldAdaa2, driven: f32) {
    let x: f64 = driven.to_f64()
    let f1: f64 = fold_adaa2_f1(x)
    f.x1 = x
    f.f1_1 = f1
    f.f2_1 = fold_adaa2_f2(x)
    f.d1_prev = f1
    f.dx_prev = 0.0
    f.primed = true
}

@inline
fn fold_adaa2_left_ramp_small(x0: f64, dx: f64) -> f64 {
    let u1: f64 = 0.5 - 0.2886751345948129
    let u2: f64 = 0.5 + 0.2886751345948129
    0.5 * (u1 * fold_adaa2_value(x0 + u1 * dx) + u2 * fold_adaa2_value(x0 + u2 * dx))
}

@inline
fn fold_adaa2_right_ramp_small(x1: f64, dx: f64) -> f64 {
    let u1: f64 = 0.5 - 0.2886751345948129
    let u2: f64 = 0.5 + 0.2886751345948129
    0.5 * ((1.0 - u1) * fold_adaa2_value(x1 + u1 * dx) + (1.0 - u2) * fold_adaa2_value(x1 + u2 * dx))
}

@inline
fn fold_adaa2_process(mut f: FoldAdaa2, driven: f32) -> f32 {
    let x2: f64 = driven.to_f64()
    let f1_2: f64 = fold_adaa2_f1(x2)
    let f2_2: f64 = fold_adaa2_f2(x2)
    if !f.primed {
        f.x1 = x2
        f.f1_1 = f1_2
        f.f2_1 = f2_2
        f.d1_prev = f1_2
        f.dx_prev = 0.0
        f.primed = true
        return fold_adaa2_value(x2).to_f32()
    }
    let dx_curr: f64 = x2 - f.x1
    let d1_curr: f64 = 0.0
    let right_ramp: f64 = 0.0
    if abs_f64(dx_curr) >= 1.0e-4 {
        d1_curr = (f2_2 - f.f2_1) / dx_curr
        right_ramp = (d1_curr - f.f1_1) / dx_curr
    } else {
        let mid: f64 = 0.5 * (f.x1 + x2)
        d1_curr = fold_adaa2_f1(mid)
        right_ramp = fold_adaa2_right_ramp_small(f.x1, dx_curr)
    }
    let left_ramp: f64 = if abs_f64(f.dx_prev) >= 1.0e-4 {
        (f.f1_1 - f.d1_prev) / f.dx_prev
    } else {
        fold_adaa2_left_ramp_small(f.x1 - f.dx_prev, f.dx_prev)
    }
    let out: f64 = left_ramp + right_ramp
    f.x1 = x2
    f.f1_1 = f1_2
    f.f2_1 = f2_2
    f.d1_prev = d1_curr
    f.dx_prev = dx_curr
    out.to_f32()
}

@repr(C) @derive(Copy)
pub struct Shaper {
    emphasis: Emphasis,
    previous: f32,
    integral: f32,
    fold_adaa2: FoldAdaa2,
    curve: u8,
}

@inline
fn shaper_new() -> Shaper {
    Shaper {
        emphasis: emphasis_default(),
        previous: 0.0f32,
        integral: 0.0f32 / 0.0f32,
        fold_adaa2: fold_adaa2_new(),
        curve: CURVE_TANH,
    }
}

@inline fn shaper_reset(mut s: Shaper) { s = shaper_new() }

@inline
fn shaper_settle_at(mut s: Shaper, driven: f32) {
    s.emphasis = emphasis_default()
    s.previous = driven
    s.integral = 0.0f32 / 0.0f32
    fold_adaa2_settle_at(mut s.fold_adaa2, driven)
}

@inline
fn shaper_process(mut s: Shaper, curve: u8, signal: f32, gain: f32, offset: f32) -> f32 {
    if curve != s.curve {
        s.curve = curve
        s.integral = 0.0f32 / 0.0f32
        if curve == CURVE_FOLD {
            fold_adaa2_settle_at(mut s.fold_adaa2, s.previous)
        }
    }
    let driven: f32 = emphasis_process(mut s.emphasis, signal) * gain + offset
    let shaped: f32 = if curve == CURVE_FOLD {
        fold_adaa2_process(mut s.fold_adaa2, driven)
    } else {
        adaa_curve_average(curve, s.previous, driven, mut s.integral)
    }
    s.previous = driven
    shaped
}

@inline fn shaper_level(s: Shaper) -> f32 { emphasis_level(s.emphasis) }
"#;

pub const BLOOD_TANK_HELPERS: &str = r#"
const LINES: u64 = 8u64
const MIN_DELAY: f32 = 35.0f32
const LEFT_SIGNS: [f32; 4] = [1.0f32, 1.0f32, 1.0f32, -1.0f32]
const RIGHT_SIGNS: [f32; 4] = [1.0f32, -1.0f32, 1.0f32, 1.0f32]
const SILENT_ROWS: [[f32; 32]; 8] = [[0.0f32; 32]; 8]

@repr(C) @derive(Copy)
pub struct BlockAllpass {
    buf: std.ffi.MutPtr<f32>,
    len: u64,
    at: u64,
    live: u64,
}

fn block_allpass_new(length: u64) -> BlockAllpass needs { RtMem, std.Unsafe } {
    let cap: u64 = if length < 16u64 { 16u64 } else { length }
    let raw: std.ffi.MutPtr<u8> = RtMem.alloc(
        std.ffi.CSize.from_u64(cap * 4u64),
        std.ffi.CSize.from_u64(16u64)
    )
    if raw.is_null() {
        return BlockAllpass { buf: std.ffi.MutPtr.null<f32>(), len: 0u64, at: 0u64, live: 0u64 }
    }
    let ptr: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(raw.raw())
    let i: u64 = 0u64
    while i < cap {
        ptr.write_at(i, 0.0f32)
        i += 1u64
    }
    BlockAllpass { buf: ptr, len: cap, at: 0u64, live: 0u64 }
}

@inline fn block_allpass_is_valid(ap: BlockAllpass) -> bool { !ap.buf.is_null() && ap.len > 0u64 }

fn block_allpass_free(mut ap: BlockAllpass) needs { RtMem, std.Unsafe } {
    if !ap.buf.is_null() && ap.len > 0u64 {
        let raw: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(ap.buf.raw())
        RtMem.free(raw, std.ffi.CSize.from_u64(ap.len * 4u64))
    }
    ap.buf = std.ffi.MutPtr.null<f32>()
    ap.len = 0u64
    ap.at = 0u64
    ap.live = 0u64
}

@inline fn block_allpass_len(ap: BlockAllpass) -> u64 { ap.len }
@inline fn block_allpass_is_empty(ap: BlockAllpass) -> bool { ap.live == 0u64 }
@inline fn block_allpass_clear(mut ap: BlockAllpass) { ap.at = 0u64; ap.live = 0u64 }

@inline @overflow(wrap)
fn block_allpass_process_32(
    mut ap: BlockAllpass,
    samples_in: [f32; 32],
    frames: u64,
    g_in: f32,
    step: f32
) -> [f32; 32] needs { std.Unsafe } {
    let samples: [f32; 32] = samples_in
    let g: f32 = g_in
    let length: u64 = ap.len
    if length == 0u64 || ap.buf.is_null() {
        return samples
    }
    let n: u64 = if frames < 32u64 { frames } else { 32u64 }
    let i: u64 = 0u64
    while i < n {
        let delayed: f32 = if ap.live >= length {
            ap.buf.read_at(ap.at)
        } else {
            ap.live += 1u64
            0.0f32
        }
        let s: f32 = samples[i]
        let stored: f32 = s - g * delayed
        samples[i] = g * stored + delayed
        ap.buf.write_at(ap.at, stored)
        ap.at += 1u64
        if ap.at == length {
            ap.at = 0u64
        }
        g += step
        i += 1u64
    }
    samples
}

@repr(C) @derive(Copy)
pub struct DelayBank {
    lines: [Ring; 8],
    clock: Clock,
    delays: [f32; 8],
}

fn delay_bank_new(longest: [f32; 8]) -> DelayBank needs { RtMem, std.Unsafe } {
    let empty_ring: Ring = Ring { buf: std.ffi.MutPtr.null<f32>(), mask: 0u64 }
    let lines: [Ring; 8] = [empty_ring; 8]
    let failed: bool = false
    let i: u64 = 0u64
    while i < 8u64 {
        let raw_len: f32 = longest[i]
        let clamped_len: f32 = if is_finite_f32(raw_len) { max_f32(raw_len, 0.0f32) } else { 0.0f32 }
        let cap: u64 = std.f32.ceil(clamped_len).to_u64() + 32u64
        let r: Ring = ring_new(cap)
        if !ring_is_valid(r) {
            failed = true
            break
        }
        lines[i] = r
        i += 1u64
    }
    if failed {
        let j: u64 = 0u64
        while j < i {
            ring_free(mut lines[j])
            j += 1u64
        }
    }
    DelayBank {
        lines: lines,
        clock: clock_default(),
        delays: [0.0f32 / 0.0f32; 8],
    }
}

fn delay_bank_is_valid(db: DelayBank) -> bool {
    let i: u64 = 0u64
    while i < 8u64 {
        if !ring_is_valid(db.lines[i]) { return false }
        i += 1u64
    }
    true
}

fn delay_bank_free(mut db: DelayBank) needs { RtMem, std.Unsafe } {
    let i: u64 = 0u64
    while i < 8u64 {
        ring_free(mut db.lines[i])
        i += 1u64
    }
}

fn delay_bank_clear(mut db: DelayBank) needs { std.Unsafe } {
    clock_clear(mut db.clock)
    let i: u64 = 0u64
    while i < 8u64 {
        ring_seal(db.lines[i], db.clock)
        i += 1u64
    }
    db.delays = [0.0f32 / 0.0f32; 8]
}

fn delay_bank_same_shape(a: DelayBank, b: DelayBank) -> bool {
    let i: u64 = 0u64
    while i < 8u64 {
        if a.lines[i].mask != b.lines[i].mask { return false }
        i += 1u64
    }
    true
}

@inline @overflow(wrap)
fn delay_bank_read(
    mut db: DelayBank,
    delays: [f32; 8],
    frames: u64,
    rows_in: [[f32; 32]; 8]
) -> [[f32; 32]; 8] needs { std.Unsafe } {
    let rows: [[f32; 32]; 8] = rows_in
    let per_frame: f32 = 1.0f32 / frames.to_f32()
    let i: u64 = 0u64
    while i < 8u64 {
        let goal: f32 = max_f32(delays[i], MIN_DELAY)
        let prev_d: f32 = db.delays[i]
        let from: f32 = if prev_d != prev_d { goal } else { prev_d }
        let step: f32 = (goal - from) * per_frame
        ring_read_glide_32(db.lines[i], db.clock, from, step, mut rows[i], frames)
        db.delays[i] = goal
        i += 1u64
    }
    rows
}

@inline @overflow(wrap)
fn delay_bank_write(mut db: DelayBank, rows: [[f32; 32]; 8], frames: u64) needs { std.Unsafe } {
    let i: u64 = 0u64
    while i < 8u64 {
        ring_put_block_32(db.lines[i], db.clock, rows[i], frames)
        i += 1u64
    }
    clock_advance(mut db.clock, frames)
}

@inline @overflow(wrap)
fn tank_butterfly(mut rows: [[f32; 32]; 8], a: u64, b: u64) {
    let i: u64 = 0u64
    while i < 32u64 {
        let x: f32 = rows[a][i]
        let y: f32 = rows[b][i]
        rows[a][i] = x + y
        rows[b][i] = x - y
        i += 1u64
    }
}

@inline @overflow(wrap)
fn tank_scale(mut rows: [[f32; 32]; 8], gain: f32) {
    let r: u64 = 0u64
    while r < 8u64 {
        let i: u64 = 0u64
        while i < 32u64 {
            rows[r][i] = rows[r][i] * gain
            i += 1u64
        }
        r += 1u64
    }
}

@inline @overflow(wrap)
fn tank_scatter_hadamard(mut rows: [[f32; 32]; 8]) {
    tank_butterfly(mut rows, 0u64, 1u64)
    tank_butterfly(mut rows, 2u64, 3u64)
    tank_butterfly(mut rows, 4u64, 5u64)
    tank_butterfly(mut rows, 6u64, 7u64)
    tank_butterfly(mut rows, 0u64, 2u64)
    tank_butterfly(mut rows, 1u64, 3u64)
    tank_butterfly(mut rows, 4u64, 6u64)
    tank_butterfly(mut rows, 5u64, 7u64)
    tank_butterfly(mut rows, 0u64, 4u64)
    tank_butterfly(mut rows, 1u64, 5u64)
    tank_butterfly(mut rows, 2u64, 6u64)
    tank_butterfly(mut rows, 3u64, 7u64)
    tank_scale(mut rows, FRAC_1_SQRT_2 * 0.5f32)
}

@inline @overflow(wrap)
fn tank_scatter_householder(mut rows: [[f32; 32]; 8]) {
    let sum: [f32; 32] = [0.0f32; 32]
    let r: u64 = 0u64
    while r < 8u64 {
        let i: u64 = 0u64
        while i < 32u64 {
            sum[i] += rows[r][i]
            i += 1u64
        }
        r += 1u64
    }
    let r2: u64 = 0u64
    while r2 < 8u64 {
        let i: u64 = 0u64
        while i < 32u64 {
            rows[r2][i] = 0.25f32 * sum[i] - rows[r2][i]
            i += 1u64
        }
        r2 += 1u64
    }
}

@inline @overflow(wrap)
fn tank_scatter_plate(mut rows: [[f32; 32]; 8]) {
    tank_butterfly(mut rows, 0u64, 2u64)
    tank_butterfly(mut rows, 4u64, 6u64)
    tank_butterfly(mut rows, 1u64, 3u64)
    tank_butterfly(mut rows, 5u64, 7u64)
    tank_butterfly(mut rows, 0u64, 4u64)
    tank_butterfly(mut rows, 2u64, 6u64)
    tank_butterfly(mut rows, 1u64, 5u64)
    tank_butterfly(mut rows, 3u64, 7u64)
    let odd0: [f32; 32] = rows[1u64]
    let odd1: [f32; 32] = rows[3u64]
    let odd2: [f32; 32] = rows[5u64]
    let odd3: [f32; 32] = rows[7u64]
    rows[1u64] = odd1
    tank_butterfly(mut rows, 0u64, 1u64)
    rows[3u64] = odd2
    tank_butterfly(mut rows, 2u64, 3u64)
    rows[5u64] = odd3
    tank_butterfly(mut rows, 4u64, 5u64)
    rows[7u64] = odd0
    tank_butterfly(mut rows, 6u64, 7u64)
    tank_scale(mut rows, 0.5f32 * FRAC_1_SQRT_2)
}

@inline @overflow(wrap)
fn tank_collect(rows: [[f32; 32]; 8]) -> [[f32; 32]; 2] {
    let out: [[f32; 32]; 2] = [[0.0f32; 32]; 2]
    let pair: u64 = 0u64
    while pair < 4u64 {
        let gl: f32 = 0.5f32 * LEFT_SIGNS[pair]
        let gr: f32 = 0.5f32 * RIGHT_SIGNS[pair]
        let i: u64 = 0u64
        while i < 32u64 {
            out[0u64][i] += gl * rows[2u64 * pair][i]
            out[1u64][i] += gr * rows[2u64 * pair + 1u64][i]
            i += 1u64
        }
        pair += 1u64
    }
    out
}

@repr(C) @derive(Copy)
pub struct Wander {
    seed: u32,
    rng: u32,
    first: f32,
    second: f32,
    start: f32,
    end: f32,
    remaining: u64,
}

@inline fn wander_new(seed: u32) -> Wander {
    let initial: u32 = seed | 1u32
    Wander { seed: initial, rng: initial, first: 0.0f32, second: 0.0f32, start: 0.0f32, end: 0.0f32, remaining: 0u64 }
}
@inline fn wander_reset(mut w: Wander) { w.rng = w.seed; w.first = 0.0f32; w.second = 0.0f32; w.start = 0.0f32; w.end = 0.0f32; w.remaining = 0u64 }

@inline @overflow(wrap)
fn wander_draw(mut w: Wander, per_sample: f32) -> f32 {
    let x: u32 = w.rng
    x = x ^ (x << 13u32)
    x = x ^ (x >> 17u32)
    x = x ^ (x << 5u32)
    w.rng = x
    let fr: f32 = 32.0f32
    let noise: f32 = (x.to_f32() * (2.0f32 / 4294967295.0f32) - 1.0f32) / std.f32.sqrt(fr)
    let k: f32 = min_f32(per_sample * fr, 0.5f32)
    w.first += (noise - w.first) * k
    w.second += (w.first - w.second) * k
    clamp_f32(w.second * 18.0f32, -1.0f32, 1.0f32)
}

@inline @overflow(wrap)
fn wander_advance(mut w: Wander, per_sample: f32, frames: u64) -> f32 {
    let left: u64 = frames
    while left > 0u64 {
        if w.remaining == 0u64 {
            w.start = w.end
            let next_value: f32 = wander_draw(mut w, per_sample)
            w.end = next_value
            w.remaining = 32u64
        }
        let count: u64 = min_u64(left, w.remaining)
        w.remaining -= count
        left -= count
    }
    if w.remaining == 0u64 { return w.end }
    let t: f32 = (32u64 - w.remaining).to_f32() / 32.0f32
    w.start + t * (w.end - w.start)
}
"#;

pub const BLOOD_PARTIALS_HELPERS: &str = r#"
const MAX_PARTIALS: u64 = 32u64
const MAX_TEMPORAL_FRAMES: u64 = 128u64
const PARTIALS_BLOCK_FLOATS: u64 = 131u64
const TEMPORAL_FRAME_BUF_MAX_LEN: u64 = 1024u64

@repr(C) @derive(Copy)
pub struct Partial {
    frequency: f32,
    amplitude: f32,
    phase: f32,
    decay_rate: f32,
}

@repr(C) @derive(Copy)
pub struct PartialSet {
    fundamental: f32,
    count: u64,
    partials: [Partial; 32],
}

@repr(C) @derive(Copy)
pub struct TemporalFrame {
    position: f32,
    source_start: u64,
    rms: f32,
    brightness: f32,
    partials: PartialSet,
}

@repr(C) @derive(Copy)
pub struct SpectralShape {
    stretch: f32,
    tilt_mode: u8,
}

@repr(C) @derive(Copy)
pub struct MorphRecipe {
    position: f32,
    depth: f32,
    curve: u8,
}

@repr(C) @derive(Copy)
pub struct TemporalFrameBuf {
    ptr: std.ffi.MutPtr<TemporalFrame>,
    len: u64,
}

@inline
fn partial_default() -> Partial {
    Partial { frequency: 0.0f32, amplitude: 0.0f32, phase: 0.0f32, decay_rate: 0.0f32 }
}

@inline
fn partial_set_default() -> PartialSet {
    PartialSet {
        fundamental: 440.0f32,
        count: 0u64,
        partials: [partial_default(); 32],
    }
}

@inline
fn temporal_frame_default() -> TemporalFrame {
    TemporalFrame {
        position: 0.0f32,
        source_start: 0u64,
        rms: 0.0f32,
        brightness: 0.0f32,
        partials: partial_set_default(),
    }
}

@inline
fn spectral_shape_default() -> SpectralShape {
    SpectralShape { stretch: 0.0f32, tilt_mode: 0u8 }
}

@inline
fn morph_recipe_default() -> MorphRecipe {
    MorphRecipe { position: 0.0f32, depth: 0.0f32, curve: 0u8 }
}

@inline
fn partial_set_validate(set: PartialSet) -> bool {
    if set.count > 32u64 || !is_finite_f32(set.fundamental) || set.fundamental <= 0.0f32 {
        return false
    }
    let i: u64 = 0u64
    while i < set.count {
        let p: Partial = set.partials[i]
        if !is_finite_f32(p.frequency) || p.frequency < 0.0f32 || p.frequency > 24000.0f32 {
            return false
        }
        if !is_finite_f32(p.amplitude) || p.amplitude < 0.0f32 {
            return false
        }
        if !is_finite_f32(p.phase) || !is_finite_f32(p.decay_rate) || p.decay_rate < 0.0f32 {
            return false
        }
        i += 1u64
    }
    true
}

fn temporal_frame_buf_empty() -> TemporalFrameBuf {
    TemporalFrameBuf { ptr: std.ffi.MutPtr.null<TemporalFrame>(), len: 0u64 }
}

fn temporal_frame_buf_new(len: u64) -> TemporalFrameBuf needs { RtMem, std.Unsafe } {
    if len == 0u64 {
        return temporal_frame_buf_empty()
    }
    if len > TEMPORAL_FRAME_BUF_MAX_LEN {
        return TemporalFrameBuf { ptr: std.ffi.MutPtr.null<TemporalFrame>(), len: 1u64 }
    }
    let elem_sz: u64 = std.mem.size_of<TemporalFrame>()
    let bytes: u64 = len * elem_sz
    let raw: std.ffi.MutPtr<u8> = RtMem.alloc(std.ffi.CSize.from_u64(bytes), std.ffi.CSize.from_u64(16u64))
    if raw.is_null() {
        return TemporalFrameBuf { ptr: std.ffi.MutPtr.null<TemporalFrame>(), len: 1u64 }
    }
    let ptr: std.ffi.MutPtr<TemporalFrame> = std.ffi.MutPtr.from_raw<TemporalFrame>(raw.raw())
    let def_tf: TemporalFrame = temporal_frame_default()
    let i: u64 = 0u64
    while i < len {
        ptr.write_at(i, def_tf)
        i += 1u64
    }
    TemporalFrameBuf { ptr: ptr, len: len }
}

@inline
fn temporal_frame_buf_is_valid(b: TemporalFrameBuf) -> bool {
    !b.ptr.is_null() || b.len == 0u64
}

fn temporal_frame_buf_drop(mut b: TemporalFrameBuf) needs { RtMem, std.Unsafe } {
    if !b.ptr.is_null() {
        let bytes: u64 = b.len * std.mem.size_of<TemporalFrame>()
        let raw: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(b.ptr.raw())
        RtMem.free(raw, std.ffi.CSize.from_u64(bytes))
    }
    b.ptr = std.ffi.MutPtr.null<TemporalFrame>()
    b.len = 0u64
}

@inline
fn temporal_frame_buf_get(b: TemporalFrameBuf, idx: u64) -> TemporalFrame needs { std.Unsafe } {
    if b.ptr.is_null() || idx >= b.len {
        return temporal_frame_default()
    }
    b.ptr.read_at(idx)
}

@inline
fn temporal_frame_buf_get_bounded(b: TemporalFrameBuf, idx: u64, limit: u64) -> TemporalFrame needs { std.Unsafe } {
    if b.ptr.is_null() || idx >= limit || idx >= b.len {
        return temporal_frame_default()
    }
    b.ptr.read_at(idx)
}

@inline
fn temporal_frame_buf_set(mut b: TemporalFrameBuf, idx: u64, v: TemporalFrame) needs { std.Unsafe } {
    if b.ptr.is_null() || idx >= b.len {
        return
    }
    b.ptr.write_at(idx, v)
}

@inline @overflow(wrap)
fn bump_partials_rev(rev: u32) -> u32 {
    let next: u32 = rev + 1u32
    if next == 0u32 { 1u32 } else { next }
}

@inline @overflow(wrap)
fn pack_partial_set(set: PartialSet, revision: u32, out: std.ffi.MutPtr<f32>) needs { std.Unsafe } {
    if out.is_null() { return }
    let masked: u32 = revision & 0x00ff_ffffu32
    let rev_out: u32 = if masked < 1u32 { 1u32 } else { masked }
    out.write_at(0u64, rev_out.to_f32())
    let count: u64 = min_u64(set.count, 32u64)
    out.write_at(1u64, count.to_f32())
    out.write_at(2u64, set.fundamental)
    let i: u64 = 0u64
    while i < count {
        let p: Partial = set.partials[i]
        let base: u64 = 3u64 + i * 4u64
        out.write_at(base, p.frequency)
        out.write_at(base + 1u64, p.amplitude)
        out.write_at(base + 2u64, p.phase)
        out.write_at(base + 3u64, p.decay_rate)
        i += 1u64
    }
    let j: u64 = 3u64 + count * 4u64
    while j < 131u64 {
        out.write_at(j, 0.0f32)
        j += 1u64
    }
}

@inline @overflow(wrap)
fn unpack_partial_set(buf: std.ffi.Ptr<f32>) -> (bool, u32, PartialSet) needs { std.Unsafe } {
    if buf.is_null() {
        return (false, 0u32, partial_set_default())
    }
    let rev_f: f32 = buf.read_at(0u64)
    if !(rev_f > 0.0f32) {
        return (false, 0u32, partial_set_default())
    }
    let rev: u32 = f32_to_u32_sat(rev_f)
    let cnt_f: f32 = buf.read_at(1u64)
    let count: u64 = if is_finite_f32(cnt_f) {
        f32_to_u64_sat(clamp_f32(std.f32.round(cnt_f), 0.0f32, 32.0f32))
    } else if cnt_f > 0.0f32 {
        32u64
    } else {
        0u64
    }
    let f0: f32 = buf.read_at(2u64)
    let fundamental: f32 = if is_finite_f32(f0) && f0 > 0.0f32 { f0 } else { 440.0f32 }
    let set: PartialSet = PartialSet {
        fundamental: fundamental,
        count: count,
        partials: [partial_default(); 32],
    }
    let i: u64 = 0u64
    while i < count {
        let base: u64 = 3u64 + i * 4u64
        set.partials[i] = Partial {
            frequency: buf.read_at(base),
            amplitude: buf.read_at(base + 1u64),
            phase: buf.read_at(base + 2u64),
            decay_rate: buf.read_at(base + 3u64),
        }
        i += 1u64
    }
    (true, rev, set)
}

@inline @overflow(wrap)
fn parse_partial_resource(
    meta_ptr: std.ffi.Ptr<f32>,
    mlen: u64,
    data_ptr: std.ffi.Ptr<f32>,
    dlen: u64
) -> (bool, PartialSet) needs { std.Unsafe } {
    if mlen == 0u64 || meta_ptr.is_null() {
        return (false, partial_set_default())
    }
    if dlen > 0u64 && data_ptr.is_null() {
        return (false, partial_set_default())
    }
    let fund: f32 = meta_ptr.read_at(0u64)
    if !is_finite_f32(fund) || fund <= 0.0f32 || (dlen % 4u64) != 0u64 {
        return (false, partial_set_default())
    }
    let count: u64 = dlen / 4u64
    if count > 32u64 {
        return (false, partial_set_default())
    }
    let set: PartialSet = PartialSet {
        fundamental: fund,
        count: count,
        partials: [partial_default(); 32],
    }
    let i: u64 = 0u64
    while i < count {
        let base: u64 = i * 4u64
        set.partials[i] = Partial {
            frequency: data_ptr.read_at(base),
            amplitude: data_ptr.read_at(base + 1u64),
            phase: data_ptr.read_at(base + 2u64),
            decay_rate: data_ptr.read_at(base + 3u64),
        }
        i += 1u64
    }
    if partial_set_validate(set) {
        (true, set)
    } else {
        (false, partial_set_default())
    }
}
"#;

pub const RT_MEM_C: &str = include_str!("rt_mem.c");
