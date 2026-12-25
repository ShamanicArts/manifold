//! Sparse, zero-allocation 8-source × 16-target CV modulation matrix
//! (`manifold/mod-matrix`).
//!
//! Replaces dozens of `cvMath` / `cvMix` / `slewControl` graph glue nodes with
//! one native Rust node that evaluates ONLY non-zero routes and cross-mod links,
//! applies per-target `base + mod * span` with `[min, max]` clamping and
//! optional 1-pole `smoothMs` anti-click slew, and publishes 24 live telemetry
//! meters (`[eff_src[0..8], out[0..16]]`) for 60 fps UI modulation rings.
//!
//! Zero heap allocations in `process()` and `apply_command()`.

pub const MAX_SOURCES: usize = 8;
pub const MAX_TARGETS: usize = 16;
const MAX_ROUTES: usize = MAX_SOURCES * MAX_TARGETS; // 128
const MAX_XMODS: usize = MAX_SOURCES * MAX_SOURCES; // 64
const ROUTE_EPS: f32 = 1e-5;

/// Command opcodes accepted by `apply_command(opcode, args)`.
pub const CMD_SET_TARGET: u32 = 1; // [dst, base, span, min, max]
pub const CMD_SET_ROUTE: u32 = 2; // [src, dst, depth]
pub const CMD_SET_XMOD: u32 = 3; // [src_a, src_b, depth]
pub const CMD_CLEAR_ROUTES: u32 = 4; // []
pub const CMD_SET_TARGET_RANGE: u32 = 5; // [dst, span, min, max] (keeps base)
pub const CMD_CLEAR_XMODS: u32 = 6; // []

#[derive(Clone, Copy)]
struct TargetConfig {
    base: f32,
    span: f32,
    min: f32,
    max: f32,
}

impl Default for TargetConfig {
    fn default() -> Self {
        Self {
            base: 0.0,
            span: 1.0,
            min: -1e6,
            max: 1e6,
        }
    }
}

pub struct ModMatrix {
    sample_rate: f32,
    smooth_ms: f32,
    smooth_coeff: f32,
    targets: [TargetConfig; MAX_TARGETS],
    routes: [[f32; MAX_TARGETS]; MAX_SOURCES],
    xmods: [[f32; MAX_SOURCES]; MAX_SOURCES],
    active_routes: [(u8, u8, f32); MAX_ROUTES],
    active_route_count: usize,
    active_xmods: [(u8, u8, f32); MAX_XMODS],
    active_xmod_count: usize,
    smoothed: [f32; MAX_TARGETS],
    smoothed_init: [bool; MAX_TARGETS],
    last_eff_src: [f32; MAX_SOURCES],
    last_out: [f32; MAX_TARGETS],
    out_bufs: Vec<f32>,
    buf_cap: usize,
}

impl ModMatrix {
    pub fn new(sample_rate: f32, max_frames: usize) -> Self {
        let sr = sample_rate.max(8_000.0);
        let cap = max_frames.max(256);
        let mut s = Self {
            sample_rate: sr,
            smooth_ms: 3.0,
            smooth_coeff: 1.0,
            targets: [TargetConfig::default(); MAX_TARGETS],
            routes: [[0.0; MAX_TARGETS]; MAX_SOURCES],
            xmods: [[0.0; MAX_SOURCES]; MAX_SOURCES],
            active_routes: [(0, 0, 0.0); MAX_ROUTES],
            active_route_count: 0,
            active_xmods: [(0, 0, 0.0); MAX_XMODS],
            active_xmod_count: 0,
            smoothed: [0.0; MAX_TARGETS],
            smoothed_init: [false; MAX_TARGETS],
            last_eff_src: [0.0; MAX_SOURCES],
            last_out: [0.0; MAX_TARGETS],
            out_bufs: vec![0.0; MAX_TARGETS * cap],
            buf_cap: cap,
        };
        s.update_smooth_coeff();
        s
    }

    #[inline]
    fn update_smooth_coeff(&mut self) {
        self.smooth_coeff = if self.smooth_ms <= 0.05 {
            1.0
        } else {
            (1.0 - (-1.0 / (self.smooth_ms * 0.001 * self.sample_rate)).exp()).clamp(1e-5, 1.0)
        };
    }

    fn rebuild_active_routes(&mut self) {
        let mut n = 0usize;
        for src in 0..MAX_SOURCES {
            for dst in 0..MAX_TARGETS {
                let d = self.routes[src][dst];
                if d.abs() > ROUTE_EPS {
                    self.active_routes[n] = (src as u8, dst as u8, d);
                    n += 1;
                }
            }
        }
        self.active_route_count = n;
    }

    fn rebuild_active_xmods(&mut self) {
        let mut n = 0usize;
        for a in 0..MAX_SOURCES {
            for b in 0..MAX_SOURCES {
                if a == b {
                    continue;
                }
                let d = self.xmods[a][b];
                if d.abs() > ROUTE_EPS {
                    self.active_xmods[n] = (a as u8, b as u8, d);
                    n += 1;
                }
            }
        }
        self.active_xmod_count = n;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.smooth_ms = value.clamp(0.0, 50.0);
                self.update_smooth_coeff();
                true
            }
            1..=16 => {
                let idx = (id - 1) as usize;
                self.targets[idx].base = value.clamp(-1e6, 1e6);
                true
            }
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.smooth_ms),
            1..=16 => Some(self.targets[(id - 1) as usize].base),
            _ => None,
        }
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_SET_TARGET => {
                if args.len() < 5 || !args.iter().take(5).all(|v| v.is_finite()) {
                    return false;
                }
                let dst = args[0].round() as isize;
                if !(0..MAX_TARGETS as isize).contains(&dst) {
                    return false;
                }
                let d = dst as usize;
                let lo = args[3].min(args[4]);
                let hi = args[3].max(args[4]);
                self.targets[d] = TargetConfig {
                    base: args[1].clamp(-1e6, 1e6),
                    span: args[2].clamp(-1e6, 1e6),
                    min: lo,
                    max: hi,
                };
                true
            }
            CMD_SET_ROUTE => {
                if args.len() < 3 || !args.iter().take(3).all(|v| v.is_finite()) {
                    return false;
                }
                let src = args[0].round() as isize;
                let dst = args[1].round() as isize;
                if !(0..MAX_SOURCES as isize).contains(&src)
                    || !(0..MAX_TARGETS as isize).contains(&dst)
                {
                    return false;
                }
                let depth = args[2].clamp(-4.0, 4.0);
                self.routes[src as usize][dst as usize] =
                    if depth.abs() <= ROUTE_EPS { 0.0 } else { depth };
                self.rebuild_active_routes();
                true
            }
            CMD_SET_XMOD => {
                if args.len() < 3 || !args.iter().take(3).all(|v| v.is_finite()) {
                    return false;
                }
                let a = args[0].round() as isize;
                let b = args[1].round() as isize;
                if !(0..MAX_SOURCES as isize).contains(&a)
                    || !(0..MAX_SOURCES as isize).contains(&b)
                    || a == b
                {
                    return false;
                }
                let depth = args[2].clamp(-4.0, 4.0);
                self.xmods[a as usize][b as usize] =
                    if depth.abs() <= ROUTE_EPS { 0.0 } else { depth };
                self.rebuild_active_xmods();
                true
            }
            CMD_CLEAR_ROUTES => {
                self.routes = [[0.0; MAX_TARGETS]; MAX_SOURCES];
                self.xmods = [[0.0; MAX_SOURCES]; MAX_SOURCES];
                self.active_route_count = 0;
                self.active_xmod_count = 0;
                true
            }
            CMD_SET_TARGET_RANGE => {
                if args.len() < 4 || !args.iter().take(4).all(|v| v.is_finite()) {
                    return false;
                }
                let dst = args[0].round() as isize;
                if !(0..MAX_TARGETS as isize).contains(&dst) {
                    return false;
                }
                let d = dst as usize;
                let lo = args[2].min(args[3]);
                let hi = args[2].max(args[3]);
                self.targets[d].span = args[1].clamp(-1e6, 1e6);
                self.targets[d].min = lo;
                self.targets[d].max = hi;
                true
            }
            CMD_CLEAR_XMODS => {
                self.xmods = [[0.0; MAX_SOURCES]; MAX_SOURCES];
                self.active_xmod_count = 0;
                true
            }
            _ => false,
        }
    }

    pub fn apply_config(&mut self, values: &[(String, f64)]) {
        for (key, raw) in values {
            if !raw.is_finite() {
                continue;
            }
            let val = *raw as f32;
            if key == "smoothMs" {
                let _ = self.set_parameter(0, val);
                continue;
            }
            if let Some(rest) = key.strip_prefix('t') {
                if let Some((idx_s, field)) = rest.split_once('_')
                    && let Ok(dst) = idx_s.parse::<usize>()
                    && dst < MAX_TARGETS
                {
                    match field {
                        "base" => self.targets[dst].base = val.clamp(-1e6, 1e6),
                        "span" => self.targets[dst].span = val.clamp(-1e6, 1e6),
                        "min" => {
                            self.targets[dst].min = val;
                            if self.targets[dst].max < self.targets[dst].min {
                                self.targets[dst].max = self.targets[dst].min;
                            }
                        }
                        "max" => {
                            self.targets[dst].max = val;
                            if self.targets[dst].min > self.targets[dst].max {
                                self.targets[dst].min = self.targets[dst].max;
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
            if let Some(rest) = key.strip_prefix('r')
                && let Some((src_s, dst_s)) = rest.split_once('_')
                && let (Ok(src), Ok(dst)) = (src_s.parse::<usize>(), dst_s.parse::<usize>())
                && src < MAX_SOURCES
                && dst < MAX_TARGETS
            {
                let d = val.clamp(-4.0, 4.0);
                self.routes[src][dst] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
                continue;
            }
            if let Some(rest) = key.strip_prefix('x')
                && let Some((a_s, b_s)) = rest.split_once('_')
                && let (Ok(a), Ok(b)) = (a_s.parse::<usize>(), b_s.parse::<usize>())
                && a < MAX_SOURCES
                && b < MAX_SOURCES
                && a != b
            {
                let d = val.clamp(-4.0, 4.0);
                self.xmods[a][b] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
            }
        }
        self.rebuild_active_routes();
        self.rebuild_active_xmods();
    }

    /// Serialize full target ranges, routes, and xmods into a versioned,
    /// finite-float `OPAQUE_STATE` resource (`meta = [1, targets, routes, xmods]`).
    /// Zero heap allocation.
    pub fn export_opaque_state(
        &self,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        let rc = self.active_route_count;
        let xc = self.active_xmod_count;
        let total = MAX_TARGETS * 4 + rc * 3 + xc * 3;
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((4, total));
        }
        let meta = [1.0, MAX_TARGETS as f32, rc as f32, xc as f32];
        let meta_written = meta.len().min(meta_out.len());
        meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);

        let start = offset as usize;
        if start >= total || data_out.is_empty() {
            return Some((meta_written, 0));
        }
        let count = (total - start).min(data_out.len());
        let targets_end = MAX_TARGETS * 4;
        let routes_end = targets_end + rc * 3;
        for (i, dst_slot) in data_out[..count].iter_mut().enumerate() {
            let pos = start + i;
            *dst_slot = if pos < targets_end {
                let t = &self.targets[pos / 4];
                match pos % 4 {
                    0 => t.base,
                    1 => t.span,
                    2 => t.min,
                    _ => t.max,
                }
            } else if pos < routes_end {
                let rel = pos - targets_end;
                let (s, d, depth) = self.active_routes[rel / 3];
                match rel % 3 {
                    0 => f32::from(s),
                    1 => f32::from(d),
                    _ => depth,
                }
            } else {
                let rel = pos - routes_end;
                let (a, b, depth) = self.active_xmods[rel / 3];
                match rel % 3 {
                    0 => f32::from(a),
                    1 => f32::from(b),
                    _ => depth,
                }
            };
        }
        Some((meta_written, count))
    }

    /// Restore full target ranges, routes, and xmods from an `OPAQUE_STATE`
    /// v1 payload atomically (invalid payloads fail closed without mutating state).
    pub fn receive_opaque_state(&mut self, meta: &[f32], data: &[f32]) -> bool {
        if meta.len() < 4 || !meta.iter().take(4).all(|v| v.is_finite()) {
            return false;
        }
        if meta[0].round() != 1.0 {
            return false;
        }
        let target_count = meta[1].round() as isize;
        let route_count = meta[2].round() as isize;
        let xmod_count = meta[3].round() as isize;
        if !(0..=MAX_TARGETS as isize).contains(&target_count)
            || !(0..=MAX_ROUTES as isize).contains(&route_count)
            || !(0..=MAX_XMODS as isize).contains(&xmod_count)
        {
            return false;
        }
        let tc = target_count as usize;
        let rc = route_count as usize;
        let xc = xmod_count as usize;
        let expected = tc * 4 + rc * 3 + xc * 3;
        if data.len() < expected || !data[..expected].iter().all(|v| v.is_finite()) {
            return false;
        }

        let keep_bases = meta.get(4).is_some_and(|v| v.is_finite() && *v >= 0.5);
        let mut next_targets = self.targets;
        for (i, slot) in next_targets.iter_mut().enumerate().take(tc) {
            let base = if keep_bases {
                slot.base
            } else {
                data[i * 4].clamp(-1e6, 1e6)
            };
            let span = data[i * 4 + 1].clamp(-1e6, 1e6);
            let a = data[i * 4 + 2];
            let b = data[i * 4 + 3];
            *slot = TargetConfig {
                base,
                span,
                min: a.min(b),
                max: a.max(b),
            };
        }

        let mut next_routes = [[0.0f32; MAX_TARGETS]; MAX_SOURCES];
        let routes_base = tc * 4;
        for i in 0..rc {
            let src = data[routes_base + i * 3].round() as isize;
            let dst = data[routes_base + i * 3 + 1].round() as isize;
            if !(0..MAX_SOURCES as isize).contains(&src)
                || !(0..MAX_TARGETS as isize).contains(&dst)
            {
                return false;
            }
            let d = data[routes_base + i * 3 + 2].clamp(-4.0, 4.0);
            next_routes[src as usize][dst as usize] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
        }

        let mut next_xmods = [[0.0f32; MAX_SOURCES]; MAX_SOURCES];
        let xmods_base = routes_base + rc * 3;
        for i in 0..xc {
            let a = data[xmods_base + i * 3].round() as isize;
            let b = data[xmods_base + i * 3 + 1].round() as isize;
            if !(0..MAX_SOURCES as isize).contains(&a)
                || !(0..MAX_SOURCES as isize).contains(&b)
                || a == b
            {
                return false;
            }
            let d = data[xmods_base + i * 3 + 2].clamp(-4.0, 4.0);
            next_xmods[a as usize][b as usize] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
        }

        self.targets = next_targets;
        self.routes = next_routes;
        self.xmods = next_xmods;
        self.rebuild_active_routes();
        self.rebuild_active_xmods();
        true
    }

    pub fn reset(&mut self) {
        self.smoothed_init.fill(false);
        self.last_eff_src.fill(0.0);
        self.last_out.fill(0.0);
    }

    pub fn transfer_state_from(&mut self, prev: &Self) -> bool {
        self.targets = prev.targets;
        self.routes = prev.routes;
        self.xmods = prev.xmods;
        self.active_routes = prev.active_routes;
        self.active_route_count = prev.active_route_count;
        self.active_xmods = prev.active_xmods;
        self.active_xmod_count = prev.active_xmod_count;
        self.smoothed = prev.smoothed;
        self.smoothed_init = prev.smoothed_init;
        self.last_eff_src = prev.last_eff_src;
        self.last_out = prev.last_out;
        true
    }

    pub fn meter_band(&self, band: usize) -> Option<f32> {
        if band < MAX_SOURCES {
            Some(self.last_eff_src[band])
        } else if band < MAX_SOURCES + MAX_TARGETS {
            Some(self.last_out[band - MAX_SOURCES])
        } else {
            None
        }
    }

    #[inline]
    pub fn out_slice(&self, dst: usize, frames: usize) -> &[f32] {
        let start = dst * self.buf_cap;
        &self.out_bufs[start..start + frames]
    }

    /// Evaluate sparse matrix over `frames` samples into internal preallocated
    /// `out_bufs` (`0..16`, each of stride `self.buf_cap`). Zero allocations.
    pub fn process_block(&mut self, sources: [Option<&[f32]>; MAX_SOURCES], frames: usize) {
        let n = frames.min(self.buf_cap);
        if n == 0 {
            return;
        }
        let coeff = self.smooth_coeff;
        let route_count = self.active_route_count;
        let xmod_count = self.active_xmod_count;
        let cap = self.buf_cap;

        // Fast path when zero routes are active: compute clamped smoothed base values only.
        if route_count == 0 {
            let last_i = n - 1;
            for (s, src_opt) in sources.iter().enumerate() {
                self.last_eff_src[s] = src_opt.map_or(0.0, |b| b[last_i]);
            }
            if xmod_count > 0 {
                let raw = self.last_eff_src;
                let mut mult = [1.0f32; MAX_SOURCES];
                for &(a, b, d) in &self.active_xmods[..xmod_count] {
                    mult[b as usize] += raw[a as usize] * d;
                }
                for s in 0..MAX_SOURCES {
                    self.last_eff_src[s] = (raw[s] * mult[s]).clamp(-4.0, 4.0);
                }
            }
            for dst in 0..MAX_TARGETS {
                let cfg = self.targets[dst];
                let tgt = cfg.base.clamp(cfg.min, cfg.max);
                let out = &mut self.out_bufs[dst * cap..dst * cap + n];
                if !self.smoothed_init[dst]
                    || coeff >= 0.9999
                    || (self.smoothed[dst] - tgt).abs() < 1e-6
                {
                    self.smoothed[dst] = tgt;
                    self.smoothed_init[dst] = true;
                    out.fill(tgt);
                } else {
                    let mut cur = self.smoothed[dst];
                    for slot in out.iter_mut() {
                        cur += (tgt - cur) * coeff;
                        *slot = cur;
                    }
                    self.smoothed[dst] = cur;
                }
                self.last_out[dst] = self.smoothed[dst];
            }
            return;
        }

        let mut last_eff = [0.0f32; MAX_SOURCES];
        for i in 0..n {
            let mut raw = [0.0f32; MAX_SOURCES];
            for (s, src_opt) in sources.iter().enumerate() {
                if let Some(buf) = src_opt {
                    raw[s] = buf[i];
                }
            }
            let mut eff = raw;
            if xmod_count > 0 {
                let mut mult = [1.0f32; MAX_SOURCES];
                for &(a, b, d) in &self.active_xmods[..xmod_count] {
                    mult[b as usize] += raw[a as usize] * d;
                }
                for s in 0..MAX_SOURCES {
                    eff[s] = (raw[s] * mult[s]).clamp(-4.0, 4.0);
                }
            }
            last_eff = eff;

            let mut mod_acc = [0.0f32; MAX_TARGETS];
            for &(src, dst, depth) in &self.active_routes[..route_count] {
                mod_acc[dst as usize] += eff[src as usize] * depth;
            }

            for (dst, &mod_val) in mod_acc.iter().enumerate() {
                let cfg = self.targets[dst];
                let tgt = (cfg.base + mod_val * cfg.span).clamp(cfg.min, cfg.max);
                let val = if !self.smoothed_init[dst] || coeff >= 0.9999 {
                    self.smoothed_init[dst] = true;
                    self.smoothed[dst] = tgt;
                    tgt
                } else {
                    let next = self.smoothed[dst] + (tgt - self.smoothed[dst]) * coeff;
                    self.smoothed[dst] = next;
                    next
                };
                self.out_bufs[dst * cap + i] = val;
            }
        }
        self.last_eff_src = last_eff;
        self.last_out = self.smoothed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_routing_xmod_clamping_and_meters_work() {
        let mut m = ModMatrix::new(48_000.0, 128);
        assert!(m.set_parameter(0, 0.0)); // instant (no smoothing) for exact arithmetic check
        assert!(m.apply_command(CMD_SET_TARGET, &[0.0, 0.0, 24.0, -24.0, 24.0]));
        assert!(m.apply_command(CMD_SET_TARGET_RANGE, &[1.0, 12.0, -12.0, 12.0]));
        assert!(m.set_parameter(2, 2.0)); // base2 = +2.0
        assert!(m.apply_command(CMD_SET_ROUTE, &[0.0, 0.0, 0.5])); // src-1 -> out-1 (0.5 * 24 = 12)
        assert!(m.apply_command(CMD_SET_ROUTE, &[1.0, 1.0, 0.5])); // src-2 -> out-2
        assert!(m.apply_command(CMD_SET_XMOD, &[0.0, 1.0, 1.0])); // src-1 boosts src-2 by (1 + src1)

        let s0 = [0.5f32; 64];
        let s1 = [0.4f32; 64];
        let mut srcs: [Option<&[f32]>; MAX_SOURCES] = [None; MAX_SOURCES];
        srcs[0] = Some(&s0);
        srcs[1] = Some(&s1);
        m.process_block(srcs, 64);

        // out-1: 0 + (0.5 * 0.5) * 24 = 6.0
        assert!((m.out_slice(0, 64)[63] - 6.0).abs() < 1e-4);
        // eff_src[1] = 0.4 * (1 + 0.5 * 1.0) = 0.6 -> out-2: 2.0 + (0.6 * 0.5) * 12 = 5.6
        assert!((m.out_slice(1, 64)[63] - 5.6).abs() < 1e-4);
        assert!((m.meter_band(1).unwrap() - 0.6).abs() < 1e-4);
        assert!((m.meter_band(8).unwrap() - 6.0).abs() < 1e-4);
        assert!((m.meter_band(9).unwrap() - 5.6).abs() < 1e-4);
        assert!(m.meter_band(24).is_none());

        assert!(m.apply_command(CMD_CLEAR_ROUTES, &[]));
        assert_eq!(m.active_route_count, 0);
        assert_eq!(m.active_xmod_count, 0);
        m.process_block(srcs, 64);
        assert!((m.out_slice(1, 64)[63] - 2.0).abs() < 1e-4);
    }

    #[test]
    fn opaque_state_and_config_round_trip_routes_targets_and_xmods() {
        let mut a = ModMatrix::new(48_000.0, 128);
        a.apply_config(&[
            ("smoothMs".into(), 0.0),
            ("t0_base".into(), 440.0),
            ("t0_span".into(), 2000.0),
            ("t0_min".into(), 20.0),
            ("t0_max".into(), 20_000.0),
            ("r0_0".into(), 0.5),
            ("x1_0".into(), 0.4),
        ]);
        let (meta_len, data_len) = a.export_opaque_state(0, &mut [], &mut []).unwrap();
        assert_eq!(meta_len, 4);
        assert_eq!(data_len, MAX_TARGETS * 4 + 3 + 3);

        let mut meta = vec![0.0f32; meta_len];
        let mut data = vec![0.0f32; data_len];
        // Chunked export round-trip
        let (mw, dw1) = a
            .export_opaque_state(0, &mut meta, &mut data[..20])
            .unwrap();
        assert_eq!((mw, dw1), (4, 20));
        let (_, dw2) = a.export_opaque_state(20, &mut [], &mut data[20..]).unwrap();
        assert_eq!(dw1 + dw2, data_len);

        let mut b = ModMatrix::new(48_000.0, 128);
        assert!(b.set_parameter(0, 0.0));
        assert!(b.receive_opaque_state(&meta, &data));
        // Invalid payload must fail closed without clobbering state
        assert!(!b.receive_opaque_state(&[99.0, 16.0, 0.0, 0.0], &data));

        let s0 = [0.5f32; 32];
        let s1 = [0.5f32; 32];
        let srcs = [
            Some(&s0[..]),
            Some(&s1[..]),
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        a.process_block(srcs, 32);
        b.process_block(srcs, 32);
        // eff_s0 = 0.5 * (1 + 0.5 * 0.4) = 0.6; out0 = 440 + 0.6 * 0.5 * 2000 = 1040
        assert!((a.out_slice(0, 32)[31] - 1040.0).abs() < 1e-3);
        assert!((b.out_slice(0, 32)[31] - 1040.0).abs() < 1e-3);
    }

    #[test]
    fn smooth_ms_eliminates_step_jumps() {
        let mut m = ModMatrix::new(48_000.0, 256);
        assert!(m.set_parameter(0, 5.0)); // 5 ms smoothing
        assert!(m.apply_command(CMD_SET_TARGET, &[0.0, 0.0, 1.0, 0.0, 1.0]));
        assert!(m.apply_command(CMD_SET_ROUTE, &[0.0, 0.0, 1.0]));

        let mut step = vec![0.0f32; 256];
        for v in &mut step[64..] {
            *v = 1.0;
        }
        let mut srcs: [Option<&[f32]>; MAX_SOURCES] = [None; MAX_SOURCES];
        srcs[0] = Some(&step);
        m.process_block(srcs, 256);
        let out = m.out_slice(0, 256);
        let max_jump = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(max_jump < 0.02, "expected smooth ramp, max_jump={max_jump}");
        assert!(out[255] > 0.5 && out[255] < 0.99);
    }
}
