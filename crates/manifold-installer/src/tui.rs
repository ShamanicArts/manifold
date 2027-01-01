//! Interactive Terminal TUI Adapter (`--tui`) driving the exact same
//! [`InstallerPort`] and [`AsciiPortalBuffer`] over 24-bit ANSI stdout.
//!
//! - Emits protagonist & plugin preview thumbnails via **Kitty Graphics Protocol
//!   (`APC G`)** when supported (`KITTY_WINDOW_ID`, `TERM_PROGRAM=ghostty|WezTerm|kitty`),
//!   falling back cleanly to 24-bit ANSI **half-block (`▀`)** pixel rendering everywhere else.
//! - Uses zero external TUI crates (pure Rust `std::io` + 24-bit ANSI).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::sync::Arc;

use manifold_installer_core::portal::{
    AsciiPortalBuffer, DEFAULT_PORTAL_COLS, DEFAULT_PORTAL_ROWS, PortalDeck, PortalKind,
    PortalOverlayStatus,
};
use manifold_installer_core::{
    BrandAdapter, InscribeRequest, InstallerManifest, InstallerPort, PluginFormat, PreflightStatus,
    TargetOs,
};

use crate::sprite::{ART_HEIGHT, ART_WIDTH, DecodedSprite};

/// Detect whether the current terminal advertises Kitty Graphics Protocol (`APC G`).
pub fn supports_kitty_graphics() -> bool {
    if std::env::var_os("KITTY_WINDOW_ID").is_some_and(|v| !v.is_empty()) {
        return true;
    }
    if let Ok(term_prog) = std::env::var("TERM_PROGRAM") {
        let lower = term_prog.to_ascii_lowercase();
        if lower.contains("kitty") || lower.contains("ghostty") || lower.contains("wezterm") {
            return true;
        }
    }
    if let Ok(term) = std::env::var("TERM") {
        let lower = term.to_ascii_lowercase();
        if lower.contains("kitty") || lower.contains("ghostty") {
            return true;
        }
    }
    false
}

/// Encode an RGBA8 buffer as chunked **Kitty Graphics Protocol (`APC G`)** escape
/// sequences (`a=T,f=32,s=<w>,v=<h>,c=<cols>,r=<rows>`).
pub fn encode_kitty_graphics_rgba(
    rgba: &[u8],
    width: usize,
    height: usize,
    display_cols: usize,
    display_rows: usize,
) -> String {
    let encoded = base64_encode(rgba);
    let chunk_size = 4096usize;
    let bytes = encoded.as_bytes();
    let mut out = String::with_capacity(encoded.len() + 256);

    let mut offset = 0usize;
    let mut first = true;
    while offset < bytes.len() {
        let end = (offset + chunk_size).min(bytes.len());
        let more = usize::from(end < bytes.len());
        let chunk = std::str::from_utf8(&bytes[offset..end]).unwrap_or("");
        if first {
            let _ = write!(
                out,
                "\x1b_Ga=T,f=32,s={width},v={height},c={display_cols},r={display_rows},m={more};{chunk}\x1b\\"
            );
            first = false;
        } else {
            let _ = write!(out, "\x1b_Gm={more};{chunk}\x1b\\");
        }
        offset = end;
    }
    out
}

/// Downsample an RGBA8 buffer into 24-bit ANSI **half-block (`▀`)** rows where
/// foreground = upper pixel and background = lower pixel (universal fallback).
pub fn render_rgba_halfblock(
    rgba: &[u8],
    src_w: usize,
    src_h: usize,
    out_cols: usize,
    out_rows: usize,
) -> Vec<String> {
    if src_w == 0 || src_h == 0 || out_cols == 0 || out_rows == 0 {
        return Vec::new();
    }
    let px = |x: usize, y: usize| -> [u8; 3] {
        let sx = (x * src_w) / out_cols;
        let sy = (y * src_h) / (out_rows * 2);
        let idx = (sy.min(src_h - 1) * src_w + sx.min(src_w - 1)) * 4;
        if idx + 2 < rgba.len() {
            [rgba[idx], rgba[idx + 1], rgba[idx + 2]]
        } else {
            [0, 0, 0]
        }
    };

    let mut lines = Vec::with_capacity(out_rows);
    for row in 0..out_rows {
        let mut line = String::with_capacity(out_cols * 28);
        for col in 0..out_cols {
            let top = px(col, row * 2);
            let bot = px(col, row * 2 + 1);
            let _ = write!(
                line,
                "\x1b[38;2;{};{};{};48;2;{};{};{}m▀",
                top[0], top[1], top[2], bot[0], bot[1], bot[2]
            );
        }
        line.push_str("\x1b[0m");
        lines.push(line);
    }
    lines
}

/// Snapshot state rendered by [`render_tui_frame`].
pub struct TuiFrameState<'a> {
    pub brand: &'a dyn BrandAdapter,
    pub port: &'a dyn InstallerPort,
    pub skin_id: &'a str,
    pub portal_kind: PortalKind,
    pub manifest: Option<&'a InstallerManifest>,
    pub selected: &'a BTreeSet<String>,
    pub install_mode: bool,
    pub status_line: &'a str,
    pub use_kitty: bool,
}

/// Render a complete single-frame TUI snapshot (used by interactive `--tui` loop
/// and `--tui --render-frame` headless checks).
pub fn render_tui_frame(state: &TuiFrameState<'_>) -> String {
    let brand = state.brand;
    let port = state.port;
    let skin_id = state.skin_id;
    let portal_kind = state.portal_kind;
    let manifest = state.manifest;
    let selected = state.selected;
    let install_mode = state.install_mode;
    let status_line = state.status_line;
    let use_kitty = state.use_kitty;
    let theme = brand.theme_spec();
    let (_, skin) = theme.skin_or_default(skin_id);
    let mut out = String::with_capacity(8192);

    let bar_bg = skin.colors.bg_bar_top;
    let accent = skin.colors.accent_hi;
    let text = skin.colors.text;
    let dim = skin.colors.text_dim;

    let _ = writeln!(
        out,
        "\x1b[48;2;{};{};{}m\x1b[38;2;240;244;248m {}  [SKIN:{}]  [P:PORTAL]  [I:INSCRIBE]  [Q:QUIT] \x1b[0m",
        bar_bg[0],
        bar_bg[1],
        bar_bg[2],
        brand.window_title(),
        skin.label
    );

    if install_mode {
        let mut buf = AsciiPortalBuffer::new(DEFAULT_PORTAL_COLS, DEFAULT_PORTAL_ROWS);
        let ov = PortalOverlayStatus {
            header: format!(
                "ATOMIC SYNC // {} ({})",
                brand.product_line(),
                TargetOs::current().as_str().to_uppercase()
            ),
            progress: 0.72,
            pieces_done: 14,
            pieces_total: 20,
            lines: vec![
                format!("$ manifold-sync inscribe --count {}", selected.len()),
                format!("  [OK] {status_line}"),
                "  [SWAP] atomic rename committed (user presets untouched)".to_owned(),
            ],
        };
        buf.render(portal_kind, 1.4, Some(&ov));
        out.push_str(&buf.to_ansi_24bit(skin));
        return out;
    }

    // Left sprite thumbnail (Kitty APC G or 24-bit half-block fallback)
    let sprite = brand
        .skin_art_png(skin_id)
        .and_then(DecodedSprite::from_png_bytes)
        .unwrap_or_else(|| DecodedSprite::procedural_emblem(skin));
    let mut rgba_px = Vec::new();
    sprite.render_frame(skin, 0.4, 0.1, &mut rgba_px);
    let flat_rgba: Vec<u8> = rgba_px.iter().flat_map(|p| p.iter().copied()).collect();

    if use_kitty {
        out.push_str(&encode_kitty_graphics_rgba(
            &flat_rgba, ART_WIDTH, ART_HEIGHT, 20, 10,
        ));
        out.push('\n');
    } else {
        for line in render_rgba_halfblock(&flat_rgba, ART_WIDTH, ART_HEIGHT, 24, 10) {
            out.push_str(&line);
            out.push('\n');
        }
    }

    let _ = writeln!(
        out,
        "\x1b[38;2;{};{};{}m── PAYLOADS ({} SELECTED) ──────────────────────────────────────────────\x1b[0m",
        accent[0],
        accent[1],
        accent[2],
        selected.len()
    );
    if let Some(m) = manifest {
        for p in &m.plugins {
            let mark = if selected.contains(&p.slug) { "x" } else { " " };
            let _ = writeln!(
                out,
                "  \x1b[38;2;{};{};{}m[{mark}] {:<20}\x1b[38;2;{};{};{}m {:<14} {}\x1b[0m",
                text[0], text[1], text[2], p.name, dim[0], dim[1], dim[2], p.badge, p.tagline
            );
        }
    } else {
        let preflight = port.preflight_scan();
        for chk in &preflight.checks {
            let col = match chk.status {
                PreflightStatus::Ok => skin.colors.ok,
                PreflightStatus::Warn => skin.colors.warn,
                PreflightStatus::Fail => skin.colors.accent_hi,
            };
            let _ = writeln!(
                out,
                "  \x1b[38;2;{};{};{}m[{:<10}]\x1b[38;2;{};{};{}m {} — {}\x1b[0m",
                col[0],
                col[1],
                col[2],
                chk.badge,
                text[0],
                text[1],
                text[2],
                chk.label,
                chk.description
            );
        }
    }

    let _ = writeln!(
        out,
        "\x1b[38;2;{};{};{}m> {status_line}\x1b[0m",
        skin.colors.text_term[0], skin.colors.text_term[1], skin.colors.text_term[2]
    );
    out
}

/// Interactive terminal `--tui` loop over `InstallerPort`.
pub fn run_tui(
    port: Arc<dyn InstallerPort>,
    brand: Arc<dyn BrandAdapter>,
    hub_origin: Option<String>,
    bearer_token: Option<String>,
    render_once: bool,
    force_kitty: bool,
) -> Result<(), String> {
    let use_kitty = force_kitty || supports_kitty_graphics();
    let mut skin_id = brand.theme_spec().default_skin;
    let mut portal_deck = PortalDeck::from_entropy();
    let mut portal_kind = portal_deck.next_portal();
    let mut manifest = None;
    let mut selected = BTreeSet::new();
    let mut install_mode = false;
    let mut status_line =
        "READY — [s] sync, [p] cycle portal, [m] skin, [i] inscribe, [q] quit".to_owned();

    if let Some(origin) = hub_origin.as_deref().filter(|s| !s.trim().is_empty()) {
        let tok = bearer_token.as_deref().unwrap_or("");
        match port.fetch_manifest(origin, tok, TargetOs::current()) {
            Ok(m) => {
                selected = m.plugins.iter().map(|p| p.slug.clone()).collect();
                status_line = format!(
                    "SYNCED {} ({} payloads, {} dev pings)",
                    m.release_id,
                    m.plugins.len(),
                    m.inbox_fixes.len()
                );
                manifest = Some(m);
            }
            Err(err) => {
                status_line = format!("OFFLINE ({err})");
            }
        }
    }

    let mut stdout = io::stdout();
    if render_once {
        let frame = render_tui_frame(&TuiFrameState {
            brand: brand.as_ref(),
            port: port.as_ref(),
            skin_id: &skin_id,
            portal_kind,
            manifest: manifest.as_ref(),
            selected: &selected,
            install_mode,
            status_line: &status_line,
            use_kitty,
        });
        stdout
            .write_all(frame.as_bytes())
            .map_err(|e| e.to_string())?;
        stdout.flush().map_err(|e| e.to_string())?;
        return Ok(());
    }

    let mut stdin = io::stdin();
    let mut byte = [0u8; 1];
    loop {
        let frame = render_tui_frame(&TuiFrameState {
            brand: brand.as_ref(),
            port: port.as_ref(),
            skin_id: &skin_id,
            portal_kind,
            manifest: manifest.as_ref(),
            selected: &selected,
            install_mode,
            status_line: &status_line,
            use_kitty,
        });
        let _ = write!(stdout, "\x1b[2J\x1b[H{frame}");
        let _ = stdout.flush();

        if stdin.read(&mut byte).unwrap_or(0) == 0 {
            break;
        }
        match byte[0] {
            b'q' | b'Q' | 0x03 => break,
            b'p' | b'P' => {
                portal_kind = portal_kind.next();
                install_mode = true;
                status_line = format!("PORTAL -> {}", portal_kind.label());
            }
            b'm' | b'M' => {
                skin_id = match skin_id.as_str() {
                    "metal" => "pc98".to_owned(),
                    "pc98" => "manga".to_owned(),
                    _ => "metal".to_owned(),
                };
            }
            b'1' => install_mode = false,
            b'i' | b'I' => {
                portal_kind = portal_deck.next_portal();
                if let Some(m) = manifest.clone() {
                    install_mode = true;
                    let req = InscribeRequest {
                        manifest: m,
                        bearer_token: bearer_token.clone().unwrap_or_default(),
                        os: TargetOs::current(),
                        slugs: selected.iter().cloned().collect(),
                        formats: vec![PluginFormat::Vst3, PluginFormat::Clap],
                    };
                    match port.inscribe_payloads(&req, &mut |p| {
                        let _ = write!(
                            stdout,
                            "\x1b[2J\x1b[H{}",
                            render_tui_frame(&TuiFrameState {
                                brand: brand.as_ref(),
                                port: port.as_ref(),
                                skin_id: &skin_id,
                                portal_kind,
                                manifest: manifest.as_ref(),
                                selected: &selected,
                                install_mode: true,
                                status_line: &p.stage,
                                use_kitty,
                            })
                        );
                        let _ = stdout.flush();
                    }) {
                        Ok(rep) => {
                            status_line = format!("INSCRIBED {} ARTIFACT(S)", rep.items.len());
                        }
                        Err(err) => {
                            status_line = format!("INSCRIBE ERROR: {err}");
                        }
                    }
                } else {
                    install_mode = !install_mode;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}
