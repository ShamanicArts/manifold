//! Unified, renderer-agnostic `AsciiPortalBuffer` (`cols x rows` cell grid)
//! implementing 6 pure-Rust procedural ASCII portals + True ANSI Box carving.
//!
//! Consumed identically by:
//! - Native zero-WebView `egui 0.36` Installing Takeover (`464x258` viewport)
//! - Interactive Terminal `--tui` adapter (24-bit ANSI stdout)
//!
//! **True ANSI Box rule:** The live install/torrent status box (`┌───┐ │ └───┘`,
//! `PIECES [███▓░░]`, `sha256:...`, atomic swap lines) is carved directly into
//! the exact same `(col, row)` character cells as the portal background — never
//! a floating subpixel overlay.

use std::fmt::Write as _;

use crate::model::SkinSpec;

/// Default character-grid dimensions matching `schemaVersion: 3` (`88x28`
/// inside the `552x342` viewport of the fixed `820x520` window).
pub const DEFAULT_PORTAL_COLS: usize = 88;
pub const DEFAULT_PORTAL_ROWS: usize = 28;

/// All 6 pure-Rust procedural ASCII portals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortalKind {
    VoidCorridor,
    MoireAperture,
    GitsMatrixGate,
    TorusRing3D,
    HarmonicField,
    TorrentHorizon,
}

impl PortalKind {
    pub const ALL: [PortalKind; 6] = [
        Self::VoidCorridor,
        Self::MoireAperture,
        Self::GitsMatrixGate,
        Self::TorusRing3D,
        Self::HarmonicField,
        Self::TorrentHorizon,
    ];

    pub const fn next(self) -> Self {
        match self {
            Self::VoidCorridor => Self::MoireAperture,
            Self::MoireAperture => Self::GitsMatrixGate,
            Self::GitsMatrixGate => Self::TorusRing3D,
            Self::TorusRing3D => Self::HarmonicField,
            Self::HarmonicField => Self::TorrentHorizon,
            Self::TorrentHorizon => Self::VoidCorridor,
        }
    }

    pub const fn from_seed(seed: u64) -> Self {
        Self::ALL[(seed as usize) % Self::ALL.len()]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::VoidCorridor => "01 VOID CORRIDOR",
            Self::MoireAperture => "02 MOIRE APERTURE",
            Self::GitsMatrixGate => "03 MATRIX GATE",
            Self::TorusRing3D => "04 TORUS 3D",
            Self::HarmonicField => "05 HARMONIC FIELD",
            Self::TorrentHorizon => "06 TORRENT HORIZON",
        }
    }
}

/// Non-repeating shuffle bag across all 6 [`PortalKind`]s so every install run
/// opens a different portal (never repeating consecutively even across reshuffles).
#[derive(Clone, Debug)]
pub struct PortalDeck {
    rng: u64,
    bag: [PortalKind; 6],
    cursor: usize,
    last: Option<PortalKind>,
}

impl PortalDeck {
    pub fn from_seed(seed: u64) -> Self {
        let mut deck = Self {
            rng: seed.wrapping_add(0x9e37_79b9_7f4a_7c15) | 1,
            bag: PortalKind::ALL,
            cursor: PortalKind::ALL.len(),
            last: None,
        };
        deck.reshuffle();
        deck
    }

    pub fn from_entropy() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x517c_c1b7_2722_0a95);
        let seed = nanos ^ ((std::process::id() as u64).rotate_left(17));
        Self::from_seed(seed)
    }

    fn next_u64(&mut self) -> u64 {
        // SplitMix64 step — fast, zero-dependency, well-distributed.
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn reshuffle(&mut self) {
        self.bag = PortalKind::ALL;
        for i in (1..self.bag.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            self.bag.swap(i, j);
        }
        // Prevent back-to-back repeat across bag boundaries.
        if let Some(prev) = self.last
            && self.bag[0] == prev
        {
            let last_idx = self.bag.len() - 1;
            self.bag.swap(0, last_idx);
        }
        self.cursor = 0;
    }

    /// Draw the next non-repeating [`PortalKind`].
    pub fn next_portal(&mut self) -> PortalKind {
        if self.cursor >= self.bag.len() {
            self.reshuffle();
        }
        let pick = self.bag[self.cursor];
        self.cursor += 1;
        self.last = Some(pick);
        pick
    }
}

/// Semantic color tone per character cell (mapped by each frontend to `SkinColors`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellTone {
    PortalDim,
    PortalBright,
    BoxBg,
    BoxBorder,
    BoxHeader,
    BoxOk,
    BoxCmd,
    BoxWarn,
}

/// Single cell inside [`AsciiPortalBuffer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalCell {
    pub ch: char,
    pub tone: CellTone,
}

impl Default for PortalCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            tone: CellTone::PortalDim,
        }
    }
}

/// Deadpan torrent/CLI payload status carved directly into the cell grid.
#[derive(Clone, Debug, Default)]
pub struct PortalOverlayStatus {
    pub header: String,
    pub progress: f32,
    pub pieces_done: usize,
    pub pieces_total: usize,
    pub lines: Vec<String>,
}

/// Renderer-agnostic `cols x rows` character + tone buffer.
#[derive(Clone, Debug)]
pub struct AsciiPortalBuffer {
    cols: usize,
    rows: usize,
    cells: Vec<PortalCell>,
}

impl AsciiPortalBuffer {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(20);
        let rows = rows.max(8);
        Self {
            cols,
            rows,
            cells: vec![PortalCell::default(); cols * rows],
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    #[inline]
    pub fn get(&self, col: usize, row: usize) -> PortalCell {
        self.cells[row * self.cols + col]
    }

    #[inline]
    pub fn set(&mut self, col: usize, row: usize, ch: char, tone: CellTone) {
        if col < self.cols && row < self.rows {
            self.cells[row * self.cols + col] = PortalCell { ch, tone };
        }
    }

    /// Render one procedural portal frame at time `t` seconds and optionally
    /// carve a True ANSI Box status frame directly into the character grid.
    pub fn render(&mut self, kind: PortalKind, t: f32, overlay: Option<&PortalOverlayStatus>) {
        self.cells.fill(PortalCell::default());
        match kind {
            PortalKind::VoidCorridor => self.render_void_corridor(t),
            PortalKind::MoireAperture => self.render_moire_aperture(t),
            PortalKind::GitsMatrixGate => self.render_gits_matrix_gate(t),
            PortalKind::TorusRing3D => self.render_torus_3d(t),
            PortalKind::HarmonicField => self.render_harmonic_field(t),
            PortalKind::TorrentHorizon => self.render_torrent_horizon(t, overlay),
        }
        if let Some(ov) = overlay {
            self.carve_ansi_status_box(kind, ov);
        }
    }

    /// Export plain Unicode lines (useful for assertions and minimal logs).
    pub fn to_plain_lines(&self) -> Vec<String> {
        let mut lines = Vec::with_capacity(self.rows);
        for row in 0..self.rows {
            let mut s = String::with_capacity(self.cols * 2);
            for col in 0..self.cols {
                s.push(self.get(col, row).ch);
            }
            lines.push(s);
        }
        lines
    }

    /// Render the grid as 24-bit ANSI truecolor escape sequences using `skin`.
    pub fn to_ansi_24bit(&self, skin: &SkinSpec) -> String {
        let c = &skin.colors;
        let bg = c.ascii_bg;
        let mut out = String::with_capacity(self.cols * self.rows * 12);
        for row in 0..self.rows {
            let _ = write!(out, "\x1b[48;2;{};{};{}m", bg[0], bg[1], bg[2]);
            let mut last_tone: Option<CellTone> = None;
            for col in 0..self.cols {
                let cell = self.get(col, row);
                if last_tone != Some(cell.tone) {
                    let fg = tone_rgba(cell.tone, skin);
                    let _ = write!(out, "\x1b[38;2;{};{};{}m", fg[0], fg[1], fg[2]);
                    last_tone = Some(cell.tone);
                }
                out.push(cell.ch);
            }
            out.push_str("\x1b[0m\n");
        }
        out
    }

    // ── Portal 01: VoidCorridor ────────────────────────────────────────────
    fn render_void_corridor(&mut self, t: f32) {
        const SHADE: [char; 9] = [' ', ' ', '·', '.', ':', '░', '▒', '▓', '█'];
        let cx = (self.cols - 1) as f32 * 0.5;
        let cy = (self.rows - 1) as f32 * 0.5;
        for y in 0..self.rows {
            for x in 0..self.cols {
                let dx = (x as f32 - cx) / 1.95;
                let dy = y as f32 - cy;
                let cheb = dx.abs().max(dy.abs());
                let eucl = dx.hypot(dy);
                if cheb < 1.3 {
                    continue;
                }
                let depth = (14.0 / (cheb + 0.6)) - t * 1.45;
                let ring = depth - depth.floor();
                let diag = (dx.abs() - dy.abs()).abs() < 0.55;
                let (ch, tone) = if ring < 0.14 {
                    let ch = if diag {
                        '+'
                    } else if dx.abs() > dy.abs() {
                        '│'
                    } else {
                        '─'
                    };
                    (ch, CellTone::PortalBright)
                } else if diag && cheb > 2.2 {
                    (if dx * dy > 0.0 { '\\' } else { '/' }, CellTone::PortalDim)
                } else {
                    let wave = 0.5 + 0.5 * (eucl * 0.55 - t * 2.1).sin();
                    let atten = (cheb / 13.0).min(1.0);
                    let idx = ((wave * atten * 8.0) as usize).min(SHADE.len() - 1);
                    let tone = if idx >= 6 {
                        CellTone::PortalBright
                    } else {
                        CellTone::PortalDim
                    };
                    (SHADE[idx], tone)
                };
                self.set(x, y, ch, tone);
            }
        }
    }

    // ── Portal 02: MoireAperture ───────────────────────────────────────────
    fn render_moire_aperture(&mut self, t: f32) {
        const RAMP: [char; 16] = [
            ' ', ' ', '·', '.', ',', ':', ';', '+', '=', 'x', 'X', '#', '░', '▒', '▓', '█',
        ];
        let cx = (self.cols - 1) as f32 * 0.5;
        let cy = (self.rows - 1) as f32 * 0.5;
        for y in 0..self.rows {
            for x in 0..self.cols {
                let dx = (x as f32 - cx) * 0.52;
                let dy = y as f32 - cy;
                let r = dx.hypot(dy);
                let a = dy.atan2(dx);
                let petals = (a * 6.0 + t * 0.7).cos() * (r * 0.65 - t * 1.6).sin();
                let rings = (r * 0.9 - t * 2.2 + (a * 3.0 - t * 0.5).sin() * 1.2).sin();
                let v = (petals * 0.55 + rings * 0.45 + 1.0) * 0.5;
                let mask = (-((r - 6.8) / 7.5).powi(2)).exp() + 0.25;
                let idx = ((v * mask).clamp(0.0, 0.999) * RAMP.len() as f32) as usize;
                let tone = if idx >= 11 {
                    CellTone::PortalBright
                } else {
                    CellTone::PortalDim
                };
                self.set(x, y, RAMP[idx], tone);
            }
        }
    }

    // ── Portal 03: GitsMatrixGate ──────────────────────────────────────────
    fn render_gits_matrix_gate(&mut self, t: f32) {
        const GLYPHS: [char; 32] = [
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F', 'ﾊ',
            'ﾐ', 'ﾋ', 'ｳ', 'ｼ', 'ﾅ', 'ﾓ', 'ﾆ', 'ｻ', 'ﾜ', 'ﾂ', 'ｵ', 'ﾘ', 'ｱ', 'ﾎ', 'ﾃ',
        ];
        let cx = (self.cols - 1) as f32 * 0.5;
        let cy = (self.rows - 1) as f32 * 0.5;
        let gate = 5.4 + (t * 1.7).sin() * 1.1;
        for y in 0..self.rows {
            for x in 0..self.cols {
                let dx = (x as f32 - cx).abs() * 0.52;
                let dy = (y as f32 - cy).abs();
                let manh = dx + dy;
                if (manh - gate).abs() < 0.65 {
                    self.set(x, y, '▓', CellTone::PortalBright);
                    continue;
                }
                if (manh - (gate + 1.3)).abs() < 0.45 {
                    self.set(x, y, '░', CellTone::PortalDim);
                    continue;
                }
                if manh < gate - 0.55 {
                    let inner = (manh * 1.8 - t * 3.0).sin();
                    self.set(
                        x,
                        y,
                        if inner > 0.45 { '·' } else { ' ' },
                        CellTone::PortalDim,
                    );
                    continue;
                }
                let col_seed = ((x * 37 + 13) % 97) as f32;
                let speed = 4.5 + ((x * 37 + 13) % 7) as f32 * 1.1;
                let head = (t * speed + col_seed) % (self.rows as f32 + 10.0);
                let dist = head - y as f32;
                if (0.0..11.0).contains(&dist) {
                    let gi = (x * 11 + y * 7 + (t * 9.0) as usize) % GLYPHS.len();
                    let tone = if dist < 2.2 {
                        CellTone::PortalBright
                    } else {
                        CellTone::PortalDim
                    };
                    self.set(x, y, GLYPHS[gi], tone);
                }
            }
        }
    }

    // ── Portal 04: TorusRing3D ─────────────────────────────────────────────
    fn render_torus_3d(&mut self, t: f32) {
        const LUM: [char; 14] = [
            '.', ',', '-', '~', ':', ';', '=', '!', '*', '#', '$', '@', '▓', '█',
        ];
        let mut zbuf = vec![0.0f32; self.cols * self.rows];
        let a = t * 0.85;
        let b = t * 0.55;
        let (sin_a, cos_a) = a.sin_cos();
        let (sin_b, cos_b) = b.sin_cos();

        let sx = self.cols as f32 * 0.40;
        let sy = self.rows as f32 * 0.64;
        let cx = self.cols as f32 * 0.5;
        let cy = self.rows as f32 * 0.5 - 1.0;

        let mut j = 0.0f32;
        while j < std::f32::consts::TAU {
            let (st, ct) = j.sin_cos();
            let mut i = 0.0f32;
            while i < std::f32::consts::TAU {
                let (sp, cp) = i.sin_cos();
                let h = ct + 2.15;
                let d = 1.0 / (sp * h * sin_a + st * cos_a + 5.2);
                let tt = sp * h * cos_a - st * sin_a;
                let x = (cx + sx * d * (cp * h * cos_b - tt * sin_b)).floor() as isize;
                let y = (cy + sy * d * (cp * h * sin_b + tt * cos_b)).floor() as isize;
                let n = (8.5
                    * ((st * sin_a - sp * ct * cos_a) * cos_b
                        - sp * ct * sin_a
                        - st * cos_a
                        - cp * ct * sin_b))
                    .floor() as isize;
                if x >= 0 && (x as usize) < self.cols && y >= 0 && (y as usize) < self.rows {
                    let ux = x as usize;
                    let uy = y as usize;
                    let o = uy * self.cols + ux;
                    if d > zbuf[o] {
                        zbuf[o] = d;
                        let li = n.clamp(0, (LUM.len() - 1) as isize) as usize;
                        let tone = if li >= 9 {
                            CellTone::PortalBright
                        } else {
                            CellTone::PortalDim
                        };
                        self.set(ux, uy, LUM[li], tone);
                    }
                }
                i += 0.06;
            }
            j += 0.14;
        }
    }

    // ── Portal 05: HarmonicField ───────────────────────────────────────────
    fn render_harmonic_field(&mut self, t: f32) {
        const RAMP: [char; 15] = [
            ' ', ' ', ' ', '·', '.', ':', '-', '+', '=', '*', '#', '%', '░', '▒', '▓',
        ];
        let cx = (self.cols - 1) as f32 * 0.5;
        let cy = (self.rows - 1) as f32 * 0.5;
        for y in 0..self.rows {
            for x in 0..self.cols {
                let nx = (x as f32 - cx) / 14.0;
                let ny = (y as f32 - cy) / 6.5;
                let r = nx.hypot(ny);
                let f1 = (nx * 2.4 + (ny * 2.1 + t * 0.9).cos() * 1.6).sin();
                let f2 = (r * 4.2 - t * 1.9).cos();
                let f3 = ((nx * nx - ny * ny) * 1.5 + t * 0.6).sin();
                let val = (f1 * 0.4 + f2 * 0.4 + f3 * 0.2 + 1.0) * 0.5;
                let contour = (val * 5.0 - (val * 5.0).round()).abs();
                let idx = if contour < 0.14 {
                    RAMP.len() - 1
                } else {
                    ((val * (RAMP.len() - 3) as f32) as usize).min(RAMP.len() - 1)
                };
                let tone = if contour < 0.14 {
                    CellTone::PortalBright
                } else {
                    CellTone::PortalDim
                };
                self.set(x, y, RAMP[idx], tone);
            }
        }
    }

    // ── Portal 06: TorrentHorizon ──────────────────────────────────────────
    fn render_torrent_horizon(&mut self, t: f32, overlay: Option<&PortalOverlayStatus>) {
        let horizon = (self.rows * 4) / 9;
        let cx = (self.cols - 1) as f32 * 0.5;
        let prog_pct = overlay
            .map(|o| o.progress.clamp(0.0, 1.0) * 100.0)
            .unwrap_or_else(|| (t * 18.0) % 100.0);

        for y in 0..self.rows {
            if y < horizon {
                if y == 1 || y == 2 {
                    let pad = 4usize.min(self.cols / 6);
                    let span = self.cols.saturating_sub(pad * 2).max(1);
                    for x in pad..self.cols.saturating_sub(pad) {
                        let idx = (y - 1) * span + (x - pad);
                        let frac = (idx as f32 / (span * 2) as f32) * 100.0;
                        let wave = (idx * 17 + (t * 14.0) as usize) % 100;
                        let (ch, tone) = if frac < prog_pct {
                            ('█', CellTone::PortalBright)
                        } else if wave < 18 {
                            ('▓', CellTone::PortalBright)
                        } else if wave < 40 {
                            ('▒', CellTone::PortalDim)
                        } else {
                            ('░', CellTone::PortalDim)
                        };
                        self.set(x, y, ch, tone);
                    }
                } else {
                    for x in 0..self.cols {
                        let dx = (x as f32 - cx) * 0.45;
                        let dy = y as f32 - horizon as f32 + 1.5;
                        let r = dx.hypot(dy);
                        let arc = (r - (5.5 + (t * 1.2).sin() * 0.7)).abs();
                        if arc < 0.35 {
                            self.set(x, y, '·', CellTone::PortalBright);
                        } else if arc < 0.75 && (x + y).is_multiple_of(2) {
                            self.set(x, y, ':', CellTone::PortalDim);
                        }
                    }
                }
            } else {
                let py = (y - horizon) as f32 + 1.15;
                let z = 9.0 / py;
                let z_step = (z + t * 2.2).fract();
                let h_line = z_step < 0.14;
                for x in 0..self.cols {
                    let world_x = ((x as f32 - cx) / 10.5) * z;
                    let x_frac = (world_x - world_x.round()).abs();
                    let v_line = x_frac < (0.045 * z);
                    if h_line && v_line {
                        self.set(x, y, '+', CellTone::PortalBright);
                    } else if h_line {
                        self.set(x, y, '─', CellTone::PortalDim);
                    } else if v_line {
                        let ch = if (x as f32) < cx - 2.0 {
                            '/'
                        } else if (x as f32) > cx + 2.0 {
                            '\\'
                        } else {
                            '│'
                        };
                        self.set(x, y, ch, CellTone::PortalDim);
                    } else if y == horizon {
                        self.set(x, y, '·', CellTone::PortalDim);
                    }
                }
            }
        }
    }

    /// Carve a True ANSI Box directly into the character-cell grid at the lower
    /// section of the portal (leaving the upper portal animation framed above!).
    fn carve_ansi_status_box(&mut self, kind: PortalKind, ov: &PortalOverlayStatus) {
        if self.cols < 26 || self.rows < 10 {
            return;
        }
        let box_w = self.cols.saturating_sub(6).min(78);
        let box_h = 9usize.min(self.rows.saturating_sub(2));
        let left = (self.cols - box_w) / 2;
        let top = self.rows.saturating_sub(box_h + 1);
        let right = left + box_w - 1;
        let bottom = top + box_h - 1;
        let inner_w = box_w.saturating_sub(4);

        // Clear box interior
        for y in top..=bottom {
            for x in left..=right {
                self.set(x, y, ' ', CellTone::BoxBg);
            }
        }

        // Borders
        self.set(left, top, '┌', CellTone::BoxBorder);
        self.set(right, top, '┐', CellTone::BoxBorder);
        self.set(left, bottom, '└', CellTone::BoxBorder);
        self.set(right, bottom, '┘', CellTone::BoxBorder);
        for x in (left + 1)..right {
            self.set(x, top, '─', CellTone::BoxBorder);
            self.set(x, bottom, '─', CellTone::BoxBorder);
        }
        for y in (top + 1)..bottom {
            self.set(left, y, '│', CellTone::BoxBorder);
            self.set(right, y, '│', CellTone::BoxBorder);
        }

        // Top border title stamp (`[P] 01 VOID CORRIDOR`)
        let tag = format!(" [P] {} ", kind.label());
        self.write_str_clipped(left + 2, top, &tag, inner_w, CellTone::BoxHeader);

        // Row 1: Deadpan header (`SYNC // ...`)
        let header = if ov.header.is_empty() {
            "ATOMIC SYNC // SHA-256 VERIFIED".to_owned()
        } else {
            ov.header.clone()
        };
        self.write_str_clipped(left + 2, top + 1, &header, inner_w, CellTone::BoxHeader);

        // Row 2: Live piece bitfield bar `PIECES [████████░░░░]  65% (13/20)`
        let pct = (ov.progress.clamp(0.0, 1.0) * 100.0).round() as u32;
        let bar_slots = inner_w.saturating_sub(26).clamp(8, 28);
        let lit =
            ((ov.progress.clamp(0.0, 1.0) * bar_slots as f32).round() as usize).min(bar_slots);
        let mut bar = String::with_capacity(bar_slots);
        for i in 0..bar_slots {
            if i < lit {
                bar.push('█');
            } else if i == lit && pct < 100 {
                bar.push('▓');
            } else {
                bar.push('░');
            }
        }
        let pieces_line = if ov.pieces_total > 0 {
            format!(
                "PIECES [{bar}] {pct:>3}% ({}/{})",
                ov.pieces_done, ov.pieces_total
            )
        } else {
            format!("PIECES [{bar}] {pct:>3}%")
        };
        self.write_str_clipped(left + 2, top + 2, &pieces_line, inner_w, CellTone::BoxOk);

        // Row 3: Separator `├───┤`
        if top + 3 < bottom {
            self.set(left, top + 3, '├', CellTone::BoxBorder);
            self.set(right, top + 3, '┤', CellTone::BoxBorder);
            for x in (left + 1)..right {
                self.set(x, top + 3, '─', CellTone::BoxBorder);
            }
        }

        // Rows 4..(bottom): Latest deadpan CLI lines (`$ ...`, `[OK] ...`, `[ERR] ...`)
        let max_lines = bottom.saturating_sub(top + 4);
        let start_idx = ov.lines.len().saturating_sub(max_lines);
        for (i, line) in ov.lines[start_idx..].iter().take(max_lines).enumerate() {
            let tone = if line.starts_with('$') {
                CellTone::BoxCmd
            } else if line.contains("[ERR]") || line.contains("WARN") {
                CellTone::BoxWarn
            } else {
                CellTone::BoxOk
            };
            self.write_str_clipped(left + 2, top + 4 + i, line, inner_w, tone);
        }
    }

    fn write_str_clipped(
        &mut self,
        col: usize,
        row: usize,
        text: &str,
        max_cols: usize,
        tone: CellTone,
    ) {
        for (i, ch) in text.chars().take(max_cols).enumerate() {
            self.set(col + i, row, ch, tone);
        }
    }
}

/// Map a semantic [`CellTone`] to its `[r, g, b, a]` color inside [`SkinSpec`].
pub fn tone_rgba(tone: CellTone, skin: &SkinSpec) -> [u8; 4] {
    let c = &skin.colors;
    match tone {
        CellTone::PortalDim => c.ascii_dim,
        CellTone::PortalBright => c.ascii_fg,
        CellTone::BoxBg => c.ascii_bg,
        CellTone::BoxBorder => c.border_strong,
        CellTone::BoxHeader => c.text,
        CellTone::BoxOk => c.ascii_fg,
        CellTone::BoxCmd => c.accent_hi,
        CellTone::BoxWarn => c.warn,
    }
}
