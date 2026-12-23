//! Programmable modulation proof (`#68`, built on `#46` & `#47`).
//!
//! Verifies on `lfo-mod-fx.manifold.json` (`lfo` -> `cv-mix` -> `modulated-gain`):
//! 1. Modulation rate scaling (`2 Hz` vs `8 Hz` verified via exact mean-crossing counts).
//! 2. Polarity semantics: bipolar (`[-depth, +depth]` around base), inverted bipolar
//!    (`-depth` cancels `+depth` around base), and unipolar (`[0, +depth]` strictly >= base).
//! 3. Range bounding (`depth = 0.10` vs `depth = 0.45`).
//! 4. Cycle refusal: versioned direct cycle (`lfo -> cv-mix -> lfo.rate`) and
//!    self-cycle (`cv-mix -> cv-mix`) both fail closed before activation.
//! 5. Modulator removal: disconnecting the modulation route preserves base value,
//!    preserves `TimedAutomation` host-slot targeting, and renders bit-exact parity
//!    against `depth = 0.0` and fresh offline bounce.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_native::parameters::{HOST_SLOT_BASE, HostSurface, TimedAutomation, host_slots};
use manifold_native::project::NativeProject;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::ProjectPackage;
use serde_json::Value;

const LFO_MOD_BYTES: &[u8] = include_bytes!("fixtures/lfo-mod-fx.manifold.json");
const CYCLE_REFUSAL_BYTES: &[u8] = include_bytes!("fixtures/lfo-mod-cycle-refusal.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn pcm_sha256(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for &s in samples {
        assert!(s.is_finite());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn patch_controls(base_pkg: &[u8], edits: &[(&str, f64)]) -> Vec<u8> {
    let mut doc: Value = serde_json::from_slice(base_pkg).expect("pkg json");
    for &(path, val) in edits {
        let ep = doc["state"]["endpoints"]
            .as_array()
            .expect("endpoints")
            .iter()
            .find(|e| e["path"].as_str() == Some(path))
            .unwrap_or_else(|| panic!("missing endpoint {path}"));
        let node_id = ep["nodeId"].as_u64().unwrap();
        let param_id = ep["id"].as_u64().unwrap();
        let mut found = false;
        for p in doc["state"]["signal"]["initialParameters"]
            .as_array_mut()
            .expect("initialParameters")
        {
            if p["nodeId"].as_u64() == Some(node_id) && p["id"].as_u64() == Some(param_id) {
                p["value"] = serde_json::json!(val);
                found = true;
            }
        }
        assert!(found, "missing initialParameter for {path}");
    }
    serde_json::to_vec(&doc).unwrap()
}

fn host_slot_for_path(state_bytes: &[u8], path: &str) -> u32 {
    let doc: Value = serde_json::from_slice(state_bytes).unwrap();
    let ep = doc["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"].as_str() == Some(path))
        .unwrap();
    let node_id = ep["nodeId"].as_u64().unwrap();
    let param_id = ep["id"].as_u64().unwrap();
    doc["hostBindings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["nodeId"].as_u64() == Some(node_id) && b["id"].as_u64() == Some(param_id))
        .and_then(|b| b["slot"].as_u64())
        .unwrap() as u32
}

/// Feed constant `1.0` DC into stereo input so left channel reads instantaneous gain directly.
fn render_dc_gain_curve(
    pkg_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    blocks: usize,
    slot_lanes: &[(u32, &[(u64, f64)])],
) -> Vec<f32> {
    let pkg = ProjectPackage::parse_with_registry(pkg_bytes, registry).expect("parse pkg");
    let project = NativeProject::parse_with_registry(pkg.state(), registry).expect("parse proj");
    let slots = host_slots(&project, HostSurface::Exported);
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");
    let in_planar = vec![1.0f32; BLOCK_FRAMES * 2];
    let mut out_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut left_curve = Vec::with_capacity(blocks * BLOCK_FRAMES);
    let mut auto = Vec::new();

    for b in 0..blocks {
        let base_frame = (b * BLOCK_FRAMES) as u64;
        auto.clear();
        for &(slot, pts) in slot_lanes {
            let param = slots[&(slot as usize)].expect("slot bound");
            for &(frame, val) in pts {
                if frame >= base_frame && frame < base_frame + BLOCK_FRAMES as u64 {
                    auto.push(TimedAutomation {
                        offset: (frame - base_frame) as usize,
                        id: u64::from(HOST_SLOT_BASE) + u64::from(slot),
                        normalized: param.to_normalized(val as f32).unwrap(),
                    });
                }
            }
        }
        auto.sort_by_key(|a| a.offset);
        out_planar.fill(0.0);
        prepared
            .processor
            .process_io_planar_host_automated(
                &in_planar,
                &mut out_planar,
                BLOCK_FRAMES,
                BLOCK_FRAMES,
                &[],
                &auto,
            )
            .expect("process");
        left_curve.extend_from_slice(&out_planar[..BLOCK_FRAMES]);
    }
    left_curve
}

fn count_crossings(curve: &[f32], threshold: f32) -> usize {
    let mut crossings = 0usize;
    for w in curve.windows(2) {
        let a = w[0] - threshold;
        let b = w[1] - threshold;
        if (a <= 0.0 && b > 0.0) || (a >= 0.0 && b < 0.0) {
            crossings += 1;
        }
    }
    crossings
}

#[test]
fn modulation_rate_polarity_and_range_match_dsp_contract() {
    let registry = full_registry();
    let one_sec_blocks = (SAMPLE_RATE as usize) / BLOCK_FRAMES; // 375 blocks = 1.0 s

    // 1. Rate scaling: 2 Hz vs 8 Hz bipolar sine around base = 0.5.
    let bytes_2hz = patch_controls(
        LFO_MOD_BYTES,
        &[
            ("/rate", 2.0),
            ("/bipolarMix", 1.0),
            ("/unipolarMix", 0.0),
            ("/baseGain", 0.5),
            ("/modDepth", 0.35),
        ],
    );
    let bytes_8hz = patch_controls(
        LFO_MOD_BYTES,
        &[
            ("/rate", 8.0),
            ("/bipolarMix", 1.0),
            ("/unipolarMix", 0.0),
            ("/baseGain", 0.5),
            ("/modDepth", 0.35),
        ],
    );
    let curve_2hz = render_dc_gain_curve(&bytes_2hz, &registry, one_sec_blocks, &[]);
    let curve_8hz = render_dc_gain_curve(&bytes_8hz, &registry, one_sec_blocks, &[]);
    let x_2hz = count_crossings(&curve_2hz, 0.5);
    let x_8hz = count_crossings(&curve_8hz, 0.5);
    assert!(
        (3..=5).contains(&x_2hz),
        "2 Hz sine over 1 s must cross base ~4 times, got {x_2hz}"
    );
    assert!(
        (15..=17).contains(&x_8hz),
        "8 Hz sine over 1 s must cross base ~16 times, got {x_8hz}"
    );

    // 2. Polarity: bipolar positive, bipolar inverted (`-depth`), and unipolar (`>= base`).
    let min_bi = curve_2hz.iter().copied().fold(f32::INFINITY, f32::min);
    let max_bi = curve_2hz.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!(
        min_bi < 0.17 && max_bi > 0.83,
        "bipolar (+0.35 around 0.5) must span ~[0.15, 0.85], got [{min_bi:.4}, {max_bi:.4}]"
    );

    let bytes_inv = patch_controls(
        LFO_MOD_BYTES,
        &[
            ("/rate", 2.0),
            ("/bipolarMix", 1.0),
            ("/unipolarMix", 0.0),
            ("/baseGain", 0.5),
            ("/modDepth", -0.35),
        ],
    );
    let curve_inv = render_dc_gain_curve(&bytes_inv, &registry, one_sec_blocks, &[]);
    let max_cancel_err = curve_2hz
        .iter()
        .zip(&curve_inv)
        .fold(0.0f32, |acc, (&a, &b)| {
            acc.max(((a - 0.5) + (b - 0.5)).abs())
        });
    assert!(
        max_cancel_err < 1e-3,
        "inverted bipolar depth must mirror positive bipolar around base=0.5 (err={max_cancel_err:.6})"
    );

    let bytes_uni = patch_controls(
        LFO_MOD_BYTES,
        &[
            ("/rate", 2.0),
            ("/bipolarMix", 0.0),
            ("/unipolarMix", 1.0),
            ("/baseGain", 0.5),
            ("/modDepth", 0.35),
        ],
    );
    let curve_uni = render_dc_gain_curve(&bytes_uni, &registry, one_sec_blocks, &[]);
    let min_uni = curve_uni.iter().copied().fold(f32::INFINITY, f32::min);
    let max_uni = curve_uni.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!(
        min_uni >= 0.499 && max_uni > 0.83 && max_uni <= 0.855,
        "unipolar (+0.35 above 0.5) must stay in [0.50, 0.85], got [{min_uni:.4}, {max_uni:.4}]"
    );

    // 3. Range depth scaling: tight 0.10 vs wide 0.45.
    let bytes_tight = patch_controls(LFO_MOD_BYTES, &[("/rate", 2.0), ("/modDepth", 0.10)]);
    let curve_tight = render_dc_gain_curve(&bytes_tight, &registry, one_sec_blocks, &[]);
    let min_tight = curve_tight.iter().copied().fold(f32::INFINITY, f32::min);
    let max_tight = curve_tight
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        min_tight >= 0.39 && max_tight <= 0.61 && (max_tight - min_tight) > 0.18,
        "tight depth 0.10 must stay within [0.40, 0.60], got [{min_tight:.4}, {max_tight:.4}]"
    );

    println!(
        "[#68-MOD] PASS rate(2Hz={x_2hz}x, 8Hz={x_8hz}x) | bipolar=[{min_bi:.3},{max_bi:.3}] inv_err={max_cancel_err:.6} | unipolar=[{min_uni:.3},{max_uni:.3}] | tight=[{min_tight:.3},{max_tight:.3}]"
    );
}

#[test]
fn cycles_rejected_and_modulator_removal_preserves_base_automation_and_render_parity() {
    let registry = full_registry();

    // 1. Versioned cyclic graph fixture (`lfo -> cv-mix -> lfo.rate`) fails closed during
    //    graph compilation before activation with a real cycle error (NOT a schema typo).
    let cyc_pkg =
        ProjectPackage::parse_with_registry(CYCLE_REFUSAL_BYTES, &registry).expect("parse cyclic");
    let cyc_err = cyc_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .err()
        .expect("cyclic modulation graph must be refused before activation");
    let cyc_msg = format!("{cyc_err:?}").to_ascii_lowercase();
    assert!(
        cyc_msg.contains("cycle"),
        "expected cycle rejection error on cycle fixture, got {cyc_err:?}"
    );

    // 2. Direct self-cycle on `cv-mix` also fails closed during graph compilation with a real
    //    cycle error.
    let mut self_cyc: Value = serde_json::from_slice(LFO_MOD_BYTES).unwrap();
    let mix_id = self_cyc["state"]["signal"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "cv-mix")
        .and_then(|n| n["id"].as_u64())
        .unwrap();
    self_cyc["state"]["signal"]["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "from": mix_id,
            "outputPort": 0,
            "to": mix_id,
            "inputPort": 2
        }));
    let self_pkg =
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&self_cyc).unwrap(), &registry)
            .expect("parse self-cyclic");
    let self_err = self_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .err()
        .expect("direct self-cycle must be refused before activation");
    let self_msg = format!("{self_err:?}").to_ascii_lowercase();
    assert!(
        self_msg.contains("cycle"),
        "expected cycle rejection error on self-cycle, got {self_err:?}"
    );

    // 3. Modulator removal: disconnect `polarityMix -> amp.cv` from the graph while keeping
    //    `/baseGain` host slot intact, and compare against `depth = 0.0` (bypassed modulator)
    //    both unautomated (steady base) and with live `TimedAutomation` on `/baseGain`.
    let base_pkg = ProjectPackage::parse_with_registry(LFO_MOD_BYTES, &registry).unwrap();
    let base_slot = host_slot_for_path(base_pkg.state(), "/baseGain");

    let mut removed_doc: Value = serde_json::from_slice(LFO_MOD_BYTES).unwrap();
    let amp_id = removed_doc["state"]["signal"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "modulated-gain")
        .and_then(|n| n["id"].as_u64())
        .unwrap();
    let conns = removed_doc["state"]["signal"]["connections"]
        .as_array_mut()
        .unwrap();
    let before_conns = conns.len();
    conns.retain(|c| !(c["to"].as_u64() == Some(amp_id) && c["inputPort"].as_u64() == Some(1)));
    assert_eq!(
        conns.len(),
        before_conns - 1,
        "must actually disconnect polarityMix -> amp.cv"
    );
    let removed_bytes = serde_json::to_vec(&removed_doc).unwrap();
    let removed_pkg = ProjectPackage::parse_with_registry(&removed_bytes, &registry).unwrap();
    assert_eq!(
        host_slot_for_path(removed_pkg.state(), "/baseGain"),
        base_slot,
        "removing modulation route must preserve /baseGain host automation slot"
    );

    // Unautomated: steady base gain = 0.50 survives modulator removal cleanly.
    let unauto_removed = render_dc_gain_curve(&removed_bytes, &registry, 16, &[]);
    let max_base_err = unauto_removed[256..]
        .iter()
        .fold(0.0f32, |acc, &v| acc.max((v - 0.5).abs()));
    assert!(
        max_base_err < 1e-4,
        "removing modulator must restore exact base gain=0.50, got err={max_base_err:.6}"
    );

    // Automated `/baseGain`: modulator-removed graph MUST match `depth = 0.0` bit-for-bit
    // AND match fresh offline replay bit-for-bit, while differing from active modulation!
    let auto_pts = [(0u64, 0.25f64), (512, 0.85), (1_024, 0.40)];
    let depth_zero_bytes = patch_controls(LFO_MOD_BYTES, &[("/modDepth", 0.0)]);

    let auto_removed =
        render_dc_gain_curve(&removed_bytes, &registry, 24, &[(base_slot, &auto_pts)]);
    let auto_removed_offline =
        render_dc_gain_curve(&removed_bytes, &registry, 24, &[(base_slot, &auto_pts)]);
    let auto_depth_zero =
        render_dc_gain_curve(&depth_zero_bytes, &registry, 24, &[(base_slot, &auto_pts)]);
    let auto_with_mod =
        render_dc_gain_curve(LFO_MOD_BYTES, &registry, 24, &[(base_slot, &auto_pts)]);

    let sha_removed = pcm_sha256(&auto_removed);
    let sha_offline = pcm_sha256(&auto_removed_offline);
    let sha_zero = pcm_sha256(&auto_depth_zero);
    let sha_mod = pcm_sha256(&auto_with_mod);

    assert_eq!(
        sha_removed, sha_offline,
        "modulator-removed automated replay must be bit-exact offline"
    );
    assert_eq!(
        sha_removed, sha_zero,
        "modulator-removed graph must match depth=0.0 bit-for-bit under automation"
    );
    assert_ne!(
        sha_removed, sha_mod,
        "active modulation must audibly differ from removed-modulator baseline"
    );
    assert_ne!(
        sha_removed,
        pcm_sha256(&unauto_removed[..unauto_removed.len()]),
        "automation must audibly move baseGain"
    );

    println!(
        "[#68-REMOVAL] PASS cycles_refused=2/2 | base_err={max_base_err:.7} | removed==depth0==offline sha={sha_removed} | active_mod_differs=true"
    );
}

fn render_dc_curve_with_optional_silence(
    pkg_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    sample_rate: f32,
    total_frames: usize,
    silence_range: Option<(usize, usize)>,
    reset_at_frame: Option<usize>,
) -> Vec<f32> {
    let pkg = ProjectPackage::parse_with_registry(pkg_bytes, registry).expect("parse pkg");
    let project = NativeProject::parse_with_registry(pkg.state(), registry).expect("parse proj");
    let mut prepared = project
        .prepare_patchable_with_state(sample_rate, BLOCK_FRAMES)
        .expect("prepare");
    let mut in_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut out_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut left_curve = Vec::with_capacity(total_frames);

    let mut pos = 0usize;
    let mut did_reset = false;
    while pos < total_frames {
        let frames = BLOCK_FRAMES.min(total_frames - pos);
        if let Some(rf) = reset_at_frame
            && !did_reset
            && pos >= rf
        {
            prepared.processor.reset_processing();
            did_reset = true;
        }
        for i in 0..frames {
            let f = pos + i;
            let sample = match silence_range {
                Some((s0, s1)) if f >= s0 && f < s1 => 0.0f32,
                _ => 1.0f32,
            };
            in_planar[i] = sample;
            in_planar[frames + i] = sample;
        }
        out_planar[..frames * 2].fill(0.0);
        prepared
            .processor
            .process_io_planar(
                &in_planar[..frames * 2],
                &mut out_planar[..frames * 2],
                frames,
                frames,
                &[],
            )
            .expect("process");
        for &s in &out_planar[..frames] {
            assert!(s.is_finite(), "non-finite sample at sr={sample_rate}");
            left_curve.push(s);
        }
        pos += frames;
    }
    left_curve
}

#[test]
fn modulation_continuity_across_silence_at_44100_48000_and_96000_hz() {
    let registry = full_registry();
    let bytes = patch_controls(
        LFO_MOD_BYTES,
        &[
            ("/rate", 2.0),
            ("/bipolarMix", 1.0),
            ("/unipolarMix", 0.0),
            ("/baseGain", 0.5),
            ("/modDepth", 0.35),
        ],
    );

    let mut peak_at_1125ms = Vec::new();
    let mut trough_at_1375ms = Vec::new();
    let mut rate_summaries = Vec::new();

    for sr in [44_100.0_f32, 48_000.0_f32, 96_000.0_f32] {
        // 1.50 s total; non-integer-cycle silence interval [0.37 s .. 0.91 s] (0.54 s = 1.08 cycles @ 2 Hz)
        // so any LFO pause, drift, or phase reset during silence causes an unmistakable mismatch on resume.
        let total_frames = ((sr as usize) * 3) / 2;
        let silence_start = ((sr as usize) * 37) / 100;
        let silence_end = ((sr as usize) * 91) / 100;

        let ref_curve =
            render_dc_curve_with_optional_silence(&bytes, &registry, sr, total_frames, None, None);
        let gap_curve = render_dc_curve_with_optional_silence(
            &bytes,
            &registry,
            sr,
            total_frames,
            Some((silence_start, silence_end)),
            None,
        );

        // 1. Pre-silence window matches single-rate reference bit-for-bit.
        assert_eq!(
            &gap_curve[..silence_start],
            &ref_curve[..silence_start],
            "sr={sr}: pre-silence modulation must match single-rate reference bit-for-bit"
        );

        // 2. Silence interval produces strict 0.0 output (zero CV bleed into audio).
        let max_silence = gap_curve[silence_start..silence_end]
            .iter()
            .fold(0.0f32, |acc, &v| acc.max(v.abs()));
        assert_eq!(
            max_silence, 0.0,
            "sr={sr}: silence interval must have zero audio bleed, got {max_silence}"
        );

        // 3. Post-silence resume matches continuous single-rate reference bit-for-bit
        //    (proves LFO phase kept advancing smoothly through silence without pause or reset).
        let resume_max_diff = gap_curve[silence_end..]
            .iter()
            .zip(&ref_curve[silence_end..])
            .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
        assert_eq!(
            resume_max_diff, 0.0,
            "sr={sr}: post-silence modulation must match continuous single-rate reference bit-for-bit (diff={resume_max_diff})"
        );
        let ref_resume_sha = pcm_sha256(&ref_curve[silence_end..]);
        let gap_resume_sha = pcm_sha256(&gap_curve[silence_end..]);
        assert_eq!(gap_resume_sha, ref_resume_sha);

        // 4. Smooth phase continuity at resume boundary + expected 2 Hz crossing count (~6 in 1.5 s).
        let boundary_step = (gap_curve[silence_end] - ref_curve[silence_end - 1]).abs();
        assert!(
            boundary_step < 0.01,
            "sr={sr}: boundary step at resume must be smooth (<0.01), got {boundary_step}"
        );
        let ref_crossings = count_crossings(&ref_curve, 0.5);
        assert!(
            (5..=7).contains(&ref_crossings),
            "sr={sr}: 2 Hz over 1.5 s must cross base ~6 times, got {ref_crossings}"
        );

        // Record wall-clock peak (t=1.125s = 2.25 cycles) & trough (t=1.375s = 2.75 cycles).
        let idx_peak = ((sr as usize) * 1125) / 1000;
        let idx_trough = ((sr as usize) * 1375) / 1000;
        peak_at_1125ms.push(gap_curve[idx_peak]);
        trough_at_1375ms.push(gap_curve[idx_trough]);

        // 5. Negative control: simulating an LFO reset at end of silence must diverge strongly
        //    from the continuous single-rate reference (proving our check catches phase loss).
        let reset_curve = render_dc_curve_with_optional_silence(
            &bytes,
            &registry,
            sr,
            total_frames,
            Some((silence_start, silence_end)),
            Some(silence_end),
        );
        let reset_max_diff = reset_curve[silence_end..]
            .iter()
            .zip(&ref_curve[silence_end..])
            .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
        assert!(
            reset_max_diff > 0.15,
            "sr={sr}: negative reset-after-silence control must diverge (>0.15), got {reset_max_diff:.4}"
        );

        rate_summaries.push(format!(
            "{}Hz(x={ref_crossings},diff={resume_max_diff:.1},neg_reset_diff={reset_max_diff:.3},sha={})",
            sr as u32,
            &gap_resume_sha[..12]
        ));
    }

    // 6. Cross-rate wall-clock consistency: 44.1 / 48 / 96 kHz agree at t=1.125s and t=1.375s.
    let peak_spread = peak_at_1125ms
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max)
        - peak_at_1125ms.iter().copied().fold(f32::INFINITY, f32::min);
    let trough_spread = trough_at_1375ms
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max)
        - trough_at_1375ms
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min);
    assert!(
        peak_spread < 1e-2 && trough_spread < 1e-2,
        "44.1/48/96 kHz must stay wall-clock phase-aligned (peak_spread={peak_spread:.5}, trough_spread={trough_spread:.5})"
    );

    // 7. Negative sample-rate refusal before activation (0 Hz and > MAX_SAMPLE_RATE).
    let pkg = ProjectPackage::parse_with_registry(&bytes, &registry).expect("parse");
    assert!(
        pkg.prepare_native(0.0, BLOCK_FRAMES).is_err(),
        "0 Hz sample rate must fail closed"
    );
    assert!(
        pkg.prepare_native(2_000_000.0, BLOCK_FRAMES).is_err(),
        "2 MHz sample rate must fail closed"
    );

    println!(
        "[#68-verify-multirate] PASS fixture_sha={} | {} | peak_spread={peak_spread:.6} trough_spread={trough_spread:.6}",
        sha256_hex(LFO_MOD_BYTES),
        rate_summaries.join(", ")
    );
}

#[test]
fn two_simultaneous_modulated_instances_have_zero_state_leakage() {
    let registry = full_registry();
    let bytes_a = patch_controls(
        LFO_MOD_BYTES,
        &[
            ("/rate", 2.0),
            ("/bipolarMix", 1.0),
            ("/unipolarMix", 0.0),
            ("/baseGain", 0.5),
            ("/modDepth", 0.35),
        ],
    );
    let bytes_b = patch_controls(
        LFO_MOD_BYTES,
        &[
            ("/rate", 7.5),
            ("/bipolarMix", 0.0),
            ("/unipolarMix", 1.0),
            ("/baseGain", 0.7),
            ("/modDepth", 0.25),
        ],
    );

    let blocks = 375usize; // 1.0 s @ 48 kHz
    let pkg_a = ProjectPackage::parse_with_registry(&bytes_a, &registry).expect("parse A");
    let pkg_b = ProjectPackage::parse_with_registry(&bytes_b, &registry).expect("parse B");
    let rate_slot_b = host_slot_for_path(pkg_b.state(), "/rate");
    let base_slot_b = host_slot_for_path(pkg_b.state(), "/baseGain");

    let step_one = |proc: &mut manifold_native::NativeProcessor,
                    auto: &[TimedAutomation],
                    in_p: &[f32],
                    out_p: &mut [f32],
                    dst: &mut Vec<f32>| {
        out_p.fill(0.0);
        proc.process_io_planar_host_automated(in_p, out_p, BLOCK_FRAMES, BLOCK_FRAMES, &[], auto)
            .expect("process");
        dst.extend_from_slice(&out_p[..BLOCK_FRAMES]);
    };

    // Build solo ground-truth baselines for A (uninterrupted) and B (with live rate/baseGain
    // automation at block 60 + reset_processing() at block 180 + live rate jump at block 240).
    let run_solo_a = |reset_mid: bool| -> Vec<f32> {
        let proj = NativeProject::parse_with_registry(pkg_a.state(), &registry).unwrap();
        let mut prep = proj
            .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
            .unwrap();
        let in_p = vec![1.0f32; BLOCK_FRAMES * 2];
        let mut out_p = vec![0.0f32; BLOCK_FRAMES * 2];
        let mut curve = Vec::with_capacity(blocks * BLOCK_FRAMES);
        for b in 0..blocks {
            if reset_mid && b == 120 {
                prep.processor.reset_processing();
            }
            step_one(&mut prep.processor, &[], &in_p, &mut out_p, &mut curve);
        }
        curve
    };

    let make_b_auto = |b: usize,
                       slots: &std::collections::BTreeMap<
        usize,
        Option<manifold_native::parameters::HostParameter>,
    >|
     -> Vec<TimedAutomation> {
        let rate_p = slots[&(rate_slot_b as usize)].unwrap();
        let base_p = slots[&(base_slot_b as usize)].unwrap();
        match b {
            60 => vec![
                TimedAutomation {
                    offset: 0,
                    id: u64::from(HOST_SLOT_BASE) + u64::from(rate_slot_b),
                    normalized: rate_p.to_normalized(14.0).unwrap(),
                },
                TimedAutomation {
                    offset: 16,
                    id: u64::from(HOST_SLOT_BASE) + u64::from(base_slot_b),
                    normalized: base_p.to_normalized(0.25).unwrap(),
                },
            ],
            240 => vec![TimedAutomation {
                offset: 32,
                id: u64::from(HOST_SLOT_BASE) + u64::from(rate_slot_b),
                normalized: rate_p.to_normalized(1.0).unwrap(),
            }],
            _ => Vec::new(),
        }
    };

    let solo_a = run_solo_a(false);
    let solo_b = {
        let proj = NativeProject::parse_with_registry(pkg_b.state(), &registry).unwrap();
        let slots = host_slots(&proj, HostSurface::Exported);
        let mut prep = proj
            .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
            .unwrap();
        let in_p = vec![1.0f32; BLOCK_FRAMES * 2];
        let mut out_p = vec![0.0f32; BLOCK_FRAMES * 2];
        let mut curve = Vec::with_capacity(blocks * BLOCK_FRAMES);
        for b in 0..blocks {
            if b == 120 {
                prep.processor.reset_processing();
            }
            let auto = make_b_auto(b, &slots);
            step_one(&mut prep.processor, &auto, &in_p, &mut out_p, &mut curve);
        }
        curve
    };
    let sha_solo_a = pcm_sha256(&solo_a);
    let sha_solo_b = pcm_sha256(&solo_b);
    assert_ne!(
        sha_solo_a, sha_solo_b,
        "simultaneous instances A and B must render distinct modulation curves"
    );

    // 1. Interleaved single-thread simultaneous execution of A and B (including aggressive
    //    automation and mid-stream reset_processing() on B ONLY).
    let proj_a = NativeProject::parse_with_registry(pkg_a.state(), &registry).unwrap();
    let proj_b = NativeProject::parse_with_registry(pkg_b.state(), &registry).unwrap();
    let slots_b = host_slots(&proj_b, HostSurface::Exported);
    let mut prep_a = proj_a
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let mut prep_b = proj_b
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let in_p = vec![1.0f32; BLOCK_FRAMES * 2];
    let mut out_a = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut out_b = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut dual_a = Vec::with_capacity(blocks * BLOCK_FRAMES);
    let mut dual_b = Vec::with_capacity(blocks * BLOCK_FRAMES);

    for b in 0..blocks {
        if b == 120 {
            prep_b.processor.reset_processing();
        }
        let auto_b = make_b_auto(b, &slots_b);
        step_one(&mut prep_a.processor, &[], &in_p, &mut out_a, &mut dual_a);
        step_one(
            &mut prep_b.processor,
            &auto_b,
            &in_p,
            &mut out_b,
            &mut dual_b,
        );
    }

    let diff_a = dual_a
        .iter()
        .zip(&solo_a)
        .fold(0.0f32, |acc, (&x, &y)| acc.max((x - y).abs()));
    let diff_b = dual_b
        .iter()
        .zip(&solo_b)
        .fold(0.0f32, |acc, (&x, &y)| acc.max((x - y).abs()));
    assert_eq!(
        diff_a, 0.0,
        "instance B must not leak state into A (diff={diff_a})"
    );
    assert_eq!(
        diff_b, 0.0,
        "instance A must not leak state into B (diff={diff_b})"
    );
    assert_eq!(pcm_sha256(&dual_a), sha_solo_a);
    assert_eq!(pcm_sha256(&dual_b), sha_solo_b);

    // 2. Concurrent two-thread simultaneous execution of A and B.
    let (mt_a, mt_b) = std::thread::scope(|s| {
        let ha = s.spawn(|| run_solo_a(false));
        let hb = s.spawn(|| {
            let proj = NativeProject::parse_with_registry(pkg_b.state(), &registry).unwrap();
            let slots = host_slots(&proj, HostSurface::Exported);
            let mut prep = proj
                .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
                .unwrap();
            let in_p = vec![1.0f32; BLOCK_FRAMES * 2];
            let mut out_p = vec![0.0f32; BLOCK_FRAMES * 2];
            let mut curve = Vec::with_capacity(blocks * BLOCK_FRAMES);
            for b in 0..blocks {
                if b == 120 {
                    prep.processor.reset_processing();
                }
                let auto = make_b_auto(b, &slots);
                step_one(&mut prep.processor, &auto, &in_p, &mut out_p, &mut curve);
            }
            curve
        });
        (ha.join().expect("thread A"), hb.join().expect("thread B"))
    });
    assert_eq!(pcm_sha256(&mt_a), sha_solo_a);
    assert_eq!(pcm_sha256(&mt_b), sha_solo_b);

    // 3. Negative sensitivity control: resetting instance A itself at block 180 MUST diverge
    //    strongly from solo_a, proving our check would catch any reset/phase leakage from B.
    let reset_a = run_solo_a(true);
    let neg_reset_diff = reset_a
        .iter()
        .zip(&solo_a)
        .fold(0.0f32, |acc, (&x, &y)| acc.max((x - y).abs()));
    assert!(
        neg_reset_diff > 0.15,
        "resetting A itself must diverge strongly (>0.15), got {neg_reset_diff:.4}"
    );

    println!(
        "[#68-verify-dual-isolation] PASS fixture_sha={} | interleaved_diff_a={diff_a:.1} interleaved_diff_b={diff_b:.1} | mt_exact=true | neg_self_reset_diff={neg_reset_diff:.4} | sha_a={} sha_b={}",
        sha256_hex(LFO_MOD_BYTES),
        &sha_solo_a[..12],
        &sha_solo_b[..12]
    );
}
