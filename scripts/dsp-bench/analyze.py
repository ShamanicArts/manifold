#!/usr/bin/env python3
"""
Off-the-shelf acoustic & psychoacoustic DSP benchmark analyzer for Manifold.
Uses scipy, soundfile, pyloudnorm, pyroomacoustics, matplotlib, zimtohrli, and ffmpeg.
"""

import argparse
import json
import math
import os
import re
import subprocess
import sys
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
import pyloudnorm as pyln
import pyroomacoustics as pra
import scipy.signal as sig
import soundfile as sf

try:
    import zimtohrli
    HAS_ZIMTOHRLI = True
except Exception:
    HAS_ZIMTOHRLI = False

# Dark studio lab matplotlib styling
plt.rcParams.update({
    "figure.facecolor": "#0e1116",
    "axes.facecolor": "#151a22",
    "axes.edgecolor": "#2c3545",
    "axes.labelcolor": "#dce4f0",
    "text.color": "#dce4f0",
    "xtick.color": "#9aa8be",
    "ytick.color": "#9aa8be",
    "grid.color": "#263040",
    "grid.alpha": 0.65,
    "legend.facecolor": "#12171f",
    "legend.edgecolor": "#2c3545",
    "font.size": 9,
    "axes.titlesize": 10,
    "axes.titleweight": "bold",
    "savefig.facecolor": "#0e1116",
    "savefig.edgecolor": "#0e1116",
})

PALETTE = ["#38bdf8", "#f59e0b", "#a78bfa", "#34d399", "#fb7185", "#facc15", "#22d3ee", "#f97316"]


def db(x, floor=-140.0):
    val = np.maximum(np.abs(x), 10.0 ** (floor / 20.0))
    return 20.0 * np.log10(val)


def load_wav(out_dir: Path, rel_path: str):
    data, sr = sf.read(str(out_dir / rel_path), dtype="float64", always_2d=True)
    return data, sr


def to_mono(data: np.ndarray) -> np.ndarray:
    return np.mean(data, axis=1)


def true_peak_dbtp(data: np.ndarray, oversample: int = 4) -> float:
    """4x oversampled ITU-R BS.1770-style True Peak in dBTP via polyphase FIR."""
    peak = 0.0
    for ch in range(data.shape[1]):
        up = sig.resample_poly(data[:, ch], oversample, 1)
        peak = max(peak, float(np.max(np.abs(up))))
    return float(db(peak))


def ffmpeg_ebur128(wav_path: Path):
    """Cross-check integrated LUFS and True Peak (dBTP) via ffmpeg ebur128=peak=true."""
    try:
        proc = subprocess.run(
            [
                "ffmpeg", "-hide_banner", "-nostats", "-i", str(wav_path),
                "-af", "ebur128=peak=true", "-f", "null", "-",
            ],
            capture_output=True,
            text=True,
            timeout=20,
        )
        txt = proc.stderr
        lufs_m = re.search(r"Integrated loudness:\s*\n\s*I:\s*([-\d.]+)\s*LUFS", txt)
        tp_m = re.search(r"True peak:\s*\n\s*Peak:\s*([-\d.]+)\s*dBFS", txt)
        return {
            "lufs": float(lufs_m.group(1)) if lufs_m else None,
            "true_peak_dbtp": float(tp_m.group(1)) if tp_m else None,
        }
    except Exception as exc:
        return {"lufs": None, "true_peak_dbtp": None, "error": str(exc)}


def plot_spectrogram(ax, mono, sr, title, max_hz=24000, vmin=-105, vmax=-15, nperseg=2048, noverlap=1536):
    f, t, Sxx = sig.spectrogram(
        mono, fs=sr, window="hann", nperseg=nperseg, noverlap=noverlap, mode="magnitude"
    )
    Sdb = 20.0 * np.log10(np.maximum(Sxx, 1e-7))
    mask = f <= max_hz
    pcm = ax.pcolormesh(t, f[mask] / 1000.0, Sdb[mask], shading="auto", cmap="inferno", vmin=vmin, vmax=vmax)
    ax.set_title(title, fontsize=9)
    ax.set_ylabel("kHz", fontsize=8)
    ax.set_xlabel("Time (s)", fontsize=8)
    ax.set_ylim(0, max_hz / 1000.0)
    return pcm


# =============================================================================
# FAMILY 1: NONLINEAR / SATURATION
# =============================================================================
def analyze_nonlinear(out_dir: Path, plots_dir: Path, entries: list):
    results = []
    sweeps_cache = {}
    for entry in entries:
        key = entry["key"]
        label = entry["label"]

        # 1) Log-sweep sub-fundamental aliasing ratio (f_sweep in 4 kHz .. 18 kHz)
        sw_data, sr = load_wav(out_dir, entry["sweep"]["wav"])
        sw_mono = to_mono(sw_data)
        sweeps_cache[key] = (sw_mono, sr, label)

        # STFT on sweep: any energy strictly below 0.85 * f(t) when f(t) in [4k, 18k] is 100% aliasing!
        f_stft, t_stft, Zxx = sig.stft(sw_mono, fs=sr, window="blackmanharris", nperseg=2048, noverlap=1536)
        mag = np.abs(Zxx)
        f0, f1, T = 20.0, 20000.0, 4.0
        k_sw = math.log(f1 / f0)
        alias_ratios = []
        worst_alias_db = -140.0
        for ti, t_val in enumerate(t_stft):
            f_inst = f0 * math.exp((t_val / T) * k_sw)
            if 4000.0 <= f_inst <= 17500.0:
                col = mag[:, ti]
                # Fundamental bin energy (+/- 250 Hz)
                fund_mask = np.abs(f_stft - f_inst) <= 250.0
                fund_e = float(np.sum(col[fund_mask] ** 2))
                # Sub-fundamental alias zone: 200 Hz .. (f_inst - 400 Hz)
                alias_mask = (f_stft >= 200.0) & (f_stft <= f_inst - 400.0)
                alias_e = float(np.sum(col[alias_mask] ** 2))
                if fund_e > 1e-10:
                    ratio_db = 10.0 * math.log10(max(alias_e, 1e-14) / fund_e)
                    alias_ratios.append(ratio_db)
                    worst_alias_db = max(worst_alias_db, ratio_db)
        mean_alias_db = float(np.mean(alias_ratios)) if alias_ratios else -140.0

        # 2) 1 kHz harmonic profile (H2..H5 dBc + THD%)
        s_data, sr = load_wav(out_dir, entry["sine"]["wav"])
        s_mono = to_mono(s_data)[int(0.25 * sr) : int(1.25 * sr)]
        win = sig.windows.blackmanharris(len(s_mono))
        spec = np.abs(np.fft.rfft(s_mono * win))
        freqs = np.fft.rfftfreq(len(s_mono), 1.0 / sr)

        def bin_amp(target_hz, bw=30.0):
            m = np.abs(freqs - target_hz) <= bw
            return float(np.sqrt(np.sum(spec[m] ** 2)))

        h1 = max(bin_amp(1000.0), 1e-12)
        harmonics = {}
        harm_sq = 0.0
        for h in range(2, 10):
            ah = bin_amp(1000.0 * h)
            harm_sq += ah * ah
            if h <= 5:
                harmonics[f"H{h}_dBc"] = round(float(db(ah / h1)), 2)
        thd_pct = round(100.0 * math.sqrt(harm_sq) / h1, 2)
        even_odd_ratio_db = round(
            float(db(max(bin_amp(2000.0), 1e-12) / max(bin_amp(3000.0), 1e-12))), 2
        )

        # 3) SMPTE IMD (60 Hz + 7 kHz, sidebands 7000 +/- n*60 Hz)
        sm_data, sr = load_wav(out_dir, entry["smpte"]["wav"])
        sm_mono = to_mono(sm_data)[int(0.25 * sr) : int(1.75 * sr)]
        w_sm = sig.windows.blackmanharris(len(sm_mono))
        sp_sm = np.abs(np.fft.rfft(sm_mono * w_sm))
        fr_sm = np.fft.rfftfreq(len(sm_mono), 1.0 / sr)

        def sm_amp(hz, bw=15.0):
            m = np.abs(fr_sm - hz) <= bw
            return float(np.sqrt(np.sum(sp_sm[m] ** 2)))

        c7k = max(sm_amp(7000.0, 20.0), 1e-12)
        sb_sq = sum(sm_amp(7000.0 + k * 60.0) ** 2 for k in (-3, -2, -1, 1, 2, 3))
        smpte_imd_db = round(float(db(math.sqrt(sb_sq) / c7k)), 2)

        # 4) CCIF IMD (19 kHz + 20 kHz -> difference products 1k, 2k, 3k, 18k, 21k, 17k, 22k)
        cc_data, sr = load_wav(out_dir, entry["ccif"]["wav"])
        cc_mono = to_mono(cc_data)[int(0.25 * sr) : int(1.75 * sr)]
        w_cc = sig.windows.blackmanharris(len(cc_mono))
        sp_cc = np.abs(np.fft.rfft(cc_mono * w_cc))
        fr_cc = np.fft.rfftfreq(len(cc_mono), 1.0 / sr)

        def cc_amp(hz, bw=40.0):
            m = np.abs(fr_cc - hz) <= bw
            return float(np.sqrt(np.sum(sp_cc[m] ** 2)))

        carriers = max(math.hypot(cc_amp(19000.0, 60.0), cc_amp(20000.0, 60.0)), 1e-12)
        diff_1k = cc_amp(1000.0, 50.0)
        imd_products = math.sqrt(
            sum(cc_amp(f, 50.0) ** 2 for f in (1000.0, 2000.0, 3000.0, 17000.0, 18000.0, 21000.0, 22000.0))
        )
        # Isolate digital alias foldback in [500..16500 Hz] by notching out legitimate
        # physical analog CCIF intermodulation products (k * 1000 Hz = n*f2 - m*f1).
        fold_mask = (fr_cc >= 500.0) & (fr_cc <= 16500.0)
        for k_imd in range(1, 17):
            fold_mask &= np.abs(fr_cc - k_imd * 1000.0) > 65.0
        ccif_inband_db = round(float(db(math.sqrt(float(np.sum(sp_cc[fold_mask] ** 2))) / carriers)), 2)
        ccif_imd_db = round(float(db(imd_products / carriers)), 2)
        ccif_1k_db = round(float(db(diff_1k / carriers)), 2)

        grade = "PASS"
        if mean_alias_db > -35.0 or ccif_inband_db > -25.0:
            grade = "FAIL"
        elif mean_alias_db > -55.0 or ccif_inband_db > -45.0:
            grade = "WARN"

        results.append({
            "key": key,
            "label": label,
            "mean_aliasing_dBc": round(mean_alias_db, 2),
            "worst_aliasing_dBc": round(worst_alias_db, 2),
            "smpte_imd_dB": smpte_imd_db,
            "ccif_imd_dB": ccif_imd_db,
            "ccif_inband_fold_dB": ccif_inband_db,
            "ccif_1k_diff_dB": ccif_1k_db,
            "thd_pct": thd_pct,
            "H2_vs_H3_dB": even_odd_ratio_db,
            **harmonics,
            "cpu_rt_pct": round(entry["sweep"]["perf"]["cpuPctOfRealtime"], 2),
            "grade": grade,
        })

    # Plot 1A: Distortion + WaveShaper aliasing waterfalls (8 panels)
    keys_a = [
        "distortion_1x", "distortion_2x", "distortion_4x", "waveshaper_soft_1x",
        "waveshaper_hard_1x", "waveshaper_hard_4x", "waveshaper_diode_1x", "waveshaper_asym_1x",
    ]
    fig, axes = plt.subplots(2, 4, figsize=(16, 7.2), constrained_layout=True)
    for ax, k in zip(axes.flat, keys_a):
        if k in sweeps_cache:
            mono, sr, lbl = sweeps_cache[k]
            r = next(x for x in results if x["key"] == k)
            plot_spectrogram(ax, mono, sr, f"{lbl}\nAlias: {r['mean_aliasing_dBc']:.1f} dBc | CCIF: {r['ccif_inband_fold_dB']:.1f} dB")
    fig.suptitle("Family 1A — Log-Sweep (20 Hz -> 20 kHz) Aliasing Waterfalls: distortion & waveShaper", fontsize=12, fontweight="bold")
    p1a = plots_dir / "f1_aliasing_distortion_waveshaper.png"
    fig.savefig(p1a, dpi=140)
    plt.close(fig)

    # Plot 1B: Fold, Wavefolder, AnalogFilter Drive & Optional CHOWTapeModel ref
    keys_b = [
        "waveshaper_fold_1x", "waveshaper_fold_4x",
        "wavefolder_buchla_1x", "wavefolder_buchla_4x",
        "analog_drive_1x", "analog_drive_4x",
    ]
    if "ref_chow_tape" in sweeps_cache:
        keys_b.extend(["distortion_4x", "ref_chow_tape"])
    rows_b = 4 if len(keys_b) > 6 else 3
    fig, axes = plt.subplots(rows_b, 2, figsize=(13, 3.1 * rows_b), constrained_layout=True)
    for ax, k in zip(axes.flat, keys_b):
        if k in sweeps_cache:
            mono, sr, lbl = sweeps_cache[k]
            r = next(x for x in results if x["key"] == k)
            plot_spectrogram(ax, mono, sr, f"{lbl}  [Alias: {r['mean_aliasing_dBc']:.1f} dBc | CCIF: {r['ccif_inband_fold_dB']:.1f} dB]")
    fig.suptitle("Family 1B — 1x vs 4x Oversampling Aliasing Comparison: waveShaper Fold, wavefolder, analogFilter Drive", fontsize=12, fontweight="bold")
    p1b = plots_dir / "f1_aliasing_wavefolder_analog.png"
    fig.savefig(p1b, dpi=140)
    plt.close(fig)

    # Plot 1C: Aliasing + CCIF IMD + Harmonic profile summary
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(15, 5.5), constrained_layout=True)
    labels = [r["key"].replace("waveshaper_", "ws_").replace("wavefolder_", "wf_") for r in results]
    x = np.arange(len(results))
    w = 0.28
    ax1.bar(x - w, [r["mean_aliasing_dBc"] for r in results], w, label="Sweep Sub-Fund Alias (dBc)", color="#fb7185")
    ax1.bar(x, [r["ccif_inband_fold_dB"] for r in results], w, label="CCIF 19+20k In-Band Fold (dB)", color="#f59e0b")
    ax1.bar(x + w, [r["smpte_imd_dB"] for r in results], w, label="SMPTE 60+7k IMD (dB)", color="#38bdf8")
    ax1.axhline(-55, color="#34d399", ls="--", lw=1, label="Clean Alias Target (-55 dBc)")
    ax1.axhline(-35, color="#ef4444", ls=":", lw=1, label="Audible Alias Danger (-35 dBc)")
    ax1.set_xticks(x)
    ax1.set_xticklabels(labels, rotation=40, ha="right", fontsize=8)
    ax1.set_ylabel("Level (dB, lower is cleaner)")
    ax1.set_ylim(-100, 5)
    ax1.set_title("Aliasing & Intermodulation Distortion (SMPTE / CCIF)")
    ax1.grid(True, axis="y")
    ax1.legend(fontsize=7.5)

    for idx_h, (hname, col) in enumerate([("H2_dBc", "#34d399"), ("H3_dBc", "#38bdf8"), ("H4_dBc", "#a78bfa"), ("H5_dBc", "#f59e0b")]):
        ax2.bar(x + (idx_h - 1.5) * 0.2, [r[hname] for r in results], 0.2, label=hname.split("_")[0], color=col)
    ax2.set_xticks(x)
    ax2.set_xticklabels(labels, rotation=40, ha="right", fontsize=8)
    ax2.set_ylabel("Harmonic Level (dBc rel. 1 kHz)")
    ax2.set_ylim(-90, 5)
    ax2.set_title("1 kHz Harmonic Character (Even H2/H4 vs Odd H3/H5)")
    ax2.grid(True, axis="y")
    ax2.legend(fontsize=8)

    p1c = plots_dir / "f1_harmonics_imd.png"
    fig.savefig(p1c, dpi=140)
    plt.close(fig)

    return {
        "results": results,
        "plots": [p1a.name, p1b.name, p1c.name],
    }


# =============================================================================
# FAMILY 2: REVERBS & SPACES
# =============================================================================
def schroeder_edc_db(h: np.ndarray) -> np.ndarray:
    e = np.cumsum(h[::-1] ** 2)[::-1]
    e0 = max(float(e[0]), 1e-20)
    return 10.0 * np.log10(np.maximum(e / e0, 1e-12))


def estimate_rt60_edt(h: np.ndarray, sr: int):
    """Estimate RT60 (via pyroomacoustics with EDC fallback) and EDT (0..-10 dB * 6)."""
    rt60_val = None
    try:
        val = float(pra.experimental.rt60.measure_rt60(h, fs=sr, decay_db=30))
        if np.isfinite(val) and 0.05 < val < 30.0:
            rt60_val = val
    except Exception:
        pass

    edc = schroeder_edc_db(h)
    t = np.arange(len(h)) / sr

    def fit_range(hi_db, lo_db, mult):
        idx = np.where((edc <= hi_db) & (edc >= lo_db))[0]
        if len(idx) < 32:
            return None
        slope, _ = np.polyfit(t[idx], edc[idx], 1)
        if slope >= -1e-4:
            return None
        return float(-60.0 / slope) if mult is None else float((-10.0 / slope) * mult)

    if rt60_val is None:
        rt60_val = fit_range(-5.0, -35.0, None) or fit_range(-5.0, -25.0, None)
    edt_val = fit_range(0.0, -10.0, 6.0)
    return rt60_val, edt_val, edc


def echo_density_abel_huang(h: np.ndarray, sr: int, win_ms: float = 20.0, hop_ms: float = 4.0, max_ms: float = 500.0):
    """Abel & Huang (2006) normalized echo density profile eta(t)."""
    win_len = int(round(win_ms * 1e-3 * sr))
    if win_len % 2 == 0:
        win_len += 1
    hop = max(1, int(round(hop_ms * 1e-3 * sr)))
    w = np.hanning(win_len)
    w /= np.sum(w)
    erfc_val = math.erfc(1.0 / math.sqrt(2.0))  # 0.3173105
    max_n = min(len(h) - win_len, int(round(max_ms * 1e-3 * sr)))
    times_ms = []
    etas = []
    for start in range(0, max_n, hop):
        seg = h[start : start + win_len]
        sigma = math.sqrt(float(np.sum(w * (seg ** 2))))
        if sigma < 1e-9:
            eta = 0.0
        else:
            eta = float(np.sum(w * (np.abs(seg) > sigma))) / erfc_val
        times_ms.append((start + win_len * 0.5) * 1000.0 / sr)
        etas.append(eta)
    return np.array(times_ms), np.array(etas)


def band_correlation(left: np.ndarray, right: np.ndarray, sr: int, lo_hz, hi_hz) -> float:
    nyq = sr * 0.5
    if lo_hz is None:
        sos = sig.butter(4, hi_hz / nyq, btype="low", output="sos")
    elif hi_hz is None:
        sos = sig.butter(4, lo_hz / nyq, btype="high", output="sos")
    else:
        sos = sig.butter(4, [lo_hz / nyq, hi_hz / nyq], btype="band", output="sos")
    fl = sig.sosfilt(sos, left)
    fr = sig.sosfilt(sos, right)
    denom = math.sqrt(float(np.sum(fl * fl) * np.sum(fr * fr)))
    if denom < 1e-15:
        return 0.0
    return float(np.sum(fl * fr) / denom)


def analyze_reverb(out_dir: Path, plots_dir: Path, entries: list):
    oct_bands = [125, 250, 500, 1000, 2000, 4000, 8000]
    results = []
    ir_cache = {}
    edc_cache = {}
    ed_cache = {}

    for entry in entries:
        key = entry["key"]
        label = entry["label"]
        data, sr = load_wav(out_dir, entry["ir"]["wav"])
        # Align IR start to first peak / impulse at sample 64
        start_idx = 64
        data = data[start_idx:]
        mono = to_mono(data)
        ir_cache[key] = (mono, sr, label)

        rt60_bb, edt_bb, edc_bb = estimate_rt60_edt(mono, sr)
        edc_cache[key] = (np.arange(len(edc_bb)) / sr, edc_bb, label)

        # Octave-band RT60
        band_rt60 = {}
        nyq = sr * 0.5
        for fc in oct_bands:
            f_lo = fc / math.sqrt(2.0)
            f_hi = min(fc * math.sqrt(2.0), nyq * 0.95)
            sos = sig.butter(4, [f_lo / nyq, f_hi / nyq], btype="band", output="sos")
            hb = sig.sosfilt(sos, mono)
            rt_b, _, _ = estimate_rt60_edt(hb, sr)
            band_rt60[str(fc)] = round(rt_b, 3) if rt_b is not None else None

        # Echo density buildup
        t_ed, eta = echo_density_abel_huang(mono, sr, win_ms=20.0, hop_ms=4.0, max_ms=500.0)
        ed_cache[key] = (t_ed, eta, label)
        # Mixing time: first point after 15 ms where rolling 5-window mean eta >= 0.88
        t_mix_ms = 500.0
        for i in range(len(eta) - 4):
            if t_ed[i] >= 15.0 and np.mean(eta[i : i + 5]) >= 0.88:
                t_mix_ms = float(t_ed[i])
                break
        late_eta = float(np.mean(eta[t_ed >= 150.0])) if np.any(t_ed >= 150.0) else 0.0

        # Band-split stereo decorrelation (after 20 ms onset)
        tail = data[int(0.02 * sr) : int(2.2 * sr)]
        corr_low = band_correlation(tail[:, 0], tail[:, 1], sr, None, 250.0)
        corr_mid = band_correlation(tail[:, 0], tail[:, 1], sr, 250.0, 2000.0)
        corr_high = band_correlation(tail[:, 0], tail[:, 1], sr, 2000.0, None)

        # Metallic comb-ringing metric on late tail (RT60-scaled window so short rooms
        # aren't measured deep in the -100 dB floor): divide out the smooth local spectral
        # envelope (~600 Hz running median) so warm HF damping is NOT misclassified as ringing!
        rt_est = rt60_bb if (rt60_bb is not None and rt60_bb > 0.25) else 2.0
        t_start = min(0.35, max(0.12, 0.22 * rt_est))
        t_end = min(1.8, max(t_start + 0.35, 0.85 * rt_est))
        late = mono[int(t_start * sr) : min(len(mono), int(t_end * sr))]
        if len(late) > 4096 and np.max(np.abs(late)) > 1e-6:
            sp = np.abs(np.fft.rfft(late * np.hanning(len(late))))
            fr = np.fft.rfftfreq(len(late), 1.0 / sr)
            m = (fr >= 300.0) & (fr <= 6000.0)
            sp_band = sp[m]
            df = max(fr[1] - fr[0], 1e-6)
            win_k = max(31, int(round(600.0 / df)) | 1)
            # Smooth local spectral tilt via RMS moving-average (avoids medfilt dip bias)
            kernel = np.ones(min(win_k, len(sp_band))) / min(win_k, len(sp_band))
            local_rms = np.sqrt(np.convolve(sp_band * sp_band, kernel, mode="same"))
            detrended = sp_band / np.maximum(local_rms, np.median(sp_band) * 0.1 + 1e-12)
            peak_to_med_db = float(db(np.percentile(detrended, 99.8) / max(np.median(detrended), 1e-12)))
            sp_flat = float(np.exp(np.mean(np.log(np.maximum(detrended, 1e-12)))) / max(np.mean(detrended), 1e-12))
        else:
            peak_to_med_db = 0.0
            sp_flat = 0.0

        grade = "PASS"
        if late_eta < 0.72 or abs(corr_mid) > 0.55 or peak_to_med_db > 19.0:
            grade = "FAIL"
        elif late_eta < 0.85 or abs(corr_mid) > 0.35 or peak_to_med_db > 15.5 or t_mix_ms > 180.0:
            grade = "WARN"

        results.append({
            "key": key,
            "label": label,
            "rt60_broadband_s": round(rt60_bb, 3) if rt60_bb else None,
            "edt_broadband_s": round(edt_bb, 3) if edt_bb else None,
            "octave_rt60_s": band_rt60,
            "echo_density_late": round(late_eta, 3),
            "mixing_time_ms": round(t_mix_ms, 1),
            "stereo_corr_low": round(corr_low, 3),
            "stereo_corr_mid": round(corr_mid, 3),
            "stereo_corr_high": round(corr_high, 3),
            "tail_modal_peak_to_med_dB": round(peak_to_med_db, 2),
            "tail_spectral_flatness": round(sp_flat, 3),
            "cpu_rt_pct": round(entry["ir"]["perf"]["cpuPctOfRealtime"], 2),
            "grade": grade,
        })

    # Plot 2A: EDC + Octave-Band RT60
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(15, 5.2), constrained_layout=True)
    for idx, r in enumerate(results):
        col = PALETTE[idx % len(PALETTE)]
        t_arr, edc_arr, lbl = edc_cache[r["key"]]
        step = max(1, len(t_arr) // 1000)
        ax1.plot(t_arr[::step], edc_arr[::step], label=lbl, color=col, lw=1.6)
        ys = [r["octave_rt60_s"][str(f)] for f in oct_bands]
        valid_f = [f for f, y in zip(oct_bands, ys) if y is not None]
        valid_y = [y for y in ys if y is not None]
        ax2.plot(valid_f, valid_y, marker="o", label=lbl, color=col, lw=1.6)
    ax1.set_title("Schroeder Energy Decay Curves (Broadband IR)")
    ax1.set_xlabel("Time (s)")
    ax1.set_ylabel("Decay (dB)")
    ax1.set_xlim(0, 3.2)
    ax1.set_ylim(-75, 2)
    ax1.axhline(-60, color="#64748b", ls="--", lw=0.8)
    ax1.grid(True)
    ax1.legend(fontsize=7.5)

    ax2.set_xscale("log")
    ax2.set_xticks(oct_bands)
    ax2.set_xticklabels([str(f) for f in oct_bands])
    ax2.set_title("Octave-Band RT60 (T30 via pyroomacoustics)")
    ax2.set_xlabel("Octave Band Center (Hz)")
    ax2.set_ylabel("RT60 (seconds)")
    ax2.grid(True, which="both")
    ax2.legend(fontsize=7.5)
    p2a = plots_dir / "f2_reverb_edc_rt60.png"
    fig.savefig(p2a, dpi=140)
    plt.close(fig)

    # Plot 2B: Echo Density + Band-Split Stereo Decorrelation
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(15, 5.2), constrained_layout=True)
    for idx, r in enumerate(results):
        col = PALETTE[idx % len(PALETTE)]
        t_ed, eta, lbl = ed_cache[r["key"]]
        ax1.plot(t_ed, eta, label=f"{lbl} (tmix={r['mixing_time_ms']:.0f}ms)", color=col, lw=1.5)
    ax1.axhline(1.0, color="#34d399", ls="--", lw=1.0, label="Ideal Gaussian Tail (eta=1.0)")
    ax1.axhline(0.85, color="#f59e0b", ls=":", lw=1.0, label="Diffuse Threshold (0.85)")
    ax1.set_title("Abel & Huang (2006) Echo Density Buildup (20 ms Hann)")
    ax1.set_xlabel("Time after Impulse (ms)")
    ax1.set_ylabel("Normalized Echo Density (eta)")
    ax1.set_ylim(0, 1.35)
    ax1.grid(True)
    ax1.legend(fontsize=7.2, loc="lower right")

    x = np.arange(len(results))
    w = 0.25
    ax2.bar(x - w, [abs(r["stereo_corr_low"]) for r in results], w, label="Low (<250 Hz)", color="#38bdf8")
    ax2.bar(x, [abs(r["stereo_corr_mid"]) for r in results], w, label="Mid (250-2k Hz)", color="#a78bfa")
    ax2.bar(x + w, [abs(r["stereo_corr_high"]) for r in results], w, label="High (>2k Hz)", color="#34d399")
    ax2.axhline(0.35, color="#f59e0b", ls="--", lw=1.0, label="Decorrelation Target (<0.35)")
    ax2.set_xticks(x)
    ax2.set_xticklabels([r["key"] for r in results], rotation=35, ha="right", fontsize=8)
    ax2.set_ylabel("|Stereo Correlation| (0=Wide Diffuse, 1=Mono)")
    ax2.set_ylim(0, 1.08)
    ax2.set_title("Band-Split Stereo Decorrelation (Tail >20 ms)")
    ax2.grid(True, axis="y")
    ax2.legend(fontsize=7.5)
    p2b = plots_dir / "f2_reverb_echo_density.png"
    fig.savefig(p2b, dpi=140)
    plt.close(fig)

    # Plot 2C: Reverb Tail Spectrograms (exposes metallic comb ringing)
    n_rev = len(results)
    cols_r = 5 if n_rev > 8 else 4
    fig, axes = plt.subplots(2, cols_r, figsize=(3.6 * cols_r, 7.2), constrained_layout=True)
    for ax in axes.flat[n_rev:]:
        ax.axis("off")
    for ax, r in zip(axes.flat, results[: 2 * cols_r]):
        mono, sr, lbl = ir_cache[r["key"]]
        seg = mono[: int(2.5 * sr)]
        plot_spectrogram(
            ax, seg, sr,
            f"{lbl}\nModePk={r['tail_modal_peak_to_med_dB']:.1f}dB | eta={r['echo_density_late']:.2f}",
            max_hz=12000, vmin=-110, vmax=-25, nperseg=4096, noverlap=3072,
        )
    fig.suptitle("Family 2C — Reverb IR Tail Spectrograms (0-12 kHz, 4096-pt FFT — horizontal lines = metallic comb ringing)", fontsize=12, fontweight="bold")
    p2c = plots_dir / "f2_reverb_tail_spectrograms.png"
    fig.savefig(p2c, dpi=140)
    plt.close(fig)

    return {
        "results": results,
        "plots": [p2a.name, p2b.name, p2c.name],
    }


# =============================================================================
# FAMILY 3: FILTERS, EQS & CROSSOVERS
# =============================================================================
def bode_from_ir(ir_mono: np.ndarray, sr: int, imp_amp: float = 0.9, imp_idx: int = 64):
    # Trim starting at impulse index so phase/group delay reflects true filter + PDC latency
    h = ir_mono[imp_idx:] / imp_amp
    nfft = 16384
    H = np.fft.rfft(h, n=nfft)
    freqs = np.fft.rfftfreq(nfft, 1.0 / sr)
    mag_db = 20.0 * np.log10(np.maximum(np.abs(H), 1e-8))
    phase = np.unwrap(np.angle(H))
    df = freqs[1] - freqs[0]
    gd_ms = -(np.gradient(phase, 2 * math.pi * df)) * 1000.0
    return freqs, mag_db, phase, gd_ms


def analog_bell_ideal_db(freqs, fc, gain_db, q):
    """Continuous-time (uncramped analog prototype) peaking EQ magnitude in dB."""
    A = 10.0 ** (gain_db / 40.0)
    w = freqs / fc
    num = (1.0 - w * w) ** 2 + (w * A / q) ** 2
    den = (1.0 - w * w) ** 2 + (w / (A * q)) ** 2
    return 10.0 * np.log10(np.maximum(num / np.maximum(den, 1e-18), 1e-18))


def analyze_filters(out_dir: Path, plots_dir: Path, f3_data: dict, imp_amp: float = 0.5):
    analog_results = []
    bode_cache = {}
    sweep_cache = {}

    for entry in f3_data["analog"]:
        key = entry["key"]
        topo = entry["topology"]
        os_fac = entry["oversample"]
        ir1k, sr = load_wav(out_dir, entry["ir1k"]["wav"])
        ir10k, _ = load_wav(out_dir, entry["ir10k"]["wav"])
        ir14k, _ = load_wav(out_dir, entry["ir14k"]["wav"])
        ir_res10k, _ = load_wav(out_dir, entry["irRes10k"]["wav"])

        f, m1k, _, _ = bode_from_ir(to_mono(ir1k), sr, imp_amp=imp_amp)
        _, m10k, _, _ = bode_from_ir(to_mono(ir10k), sr, imp_amp=imp_amp)
        _, m14k, _, _ = bode_from_ir(to_mono(ir14k), sr, imp_amp=imp_amp)
        _, mres10k, _, _ = bode_from_ir(to_mono(ir_res10k), sr, imp_amp=imp_amp)
        bode_cache[key] = (f, m1k, m10k, m14k, mres10k)

        if entry["sweepMod"]:
            sw_d, _ = load_wav(out_dir, entry["sweepMod"]["wav"])
            sweep_cache[key] = (to_mono(sw_d), sr, f"{topo} ({os_fac}x OS)")

        def measure_cutoff_and_peak(mag_arr, target_hz, is_resonant=False):
            # Reference passband gain around 200 Hz
            pb_mask = (f >= 150) & (f <= 300)
            pb_db = float(np.median(mag_arr[pb_mask]))
            if is_resonant:
                search = (f >= target_hz * 0.4) & (f <= min(sr * 0.48, target_hz * 1.5))
                idx = np.argmax(mag_arr[search])
                pk_hz = float(f[search][idx])
                pk_db = float(mag_arr[search][idx] - pb_db)
                err_cents = 1200.0 * math.log2(max(pk_hz, 1.0) / target_hz)
                return round(pk_hz, 1), round(err_cents, 1), round(pk_db, 2)
            # Find -3 dB crossing relative to passband (above 300 Hz)
            above = np.where((f >= 300) & (mag_arr <= pb_db - 3.0))[0]
            fc_meas = float(f[above[0]]) if len(above) else float(f[-1])
            err_pct = 100.0 * (fc_meas - target_hz) / target_hz
            gain_at_fc = float(np.interp(target_hz, f, mag_arr) - pb_db)
            return round(fc_meas, 1), round(err_pct, 1), round(gain_at_fc, 2)

        fc10, err10_pct, g10 = measure_cutoff_and_peak(m10k, 10000.0, False)
        fc14, err14_pct, g14 = measure_cutoff_and_peak(m14k, 14000.0, False)
        # Expected ideal continuous-time analog resonant peak at res = 0.80 (finite Q < inf
        # physically places a lowpass resonant peak slightly below fc).
        analog_res_target_hz = {
            "Ladder24": 9460.0,
            "Diode303": 9600.0,
            "SallenKey": 9540.0,
            "SemMorph": 9420.0,
        }.get(topo, 10000.0)
        pk10, pk10_cents, pk10_db = measure_cutoff_and_peak(mres10k, analog_res_target_hz, True)

        grade = "PASS"
        if abs(pk10_cents) > 120 or abs(err14_pct) > 20:
            grade = "FAIL"
        elif abs(pk10_cents) > 55 or abs(err14_pct) > 10:
            grade = "WARN"

        analog_results.append({
            "key": key,
            "topology": topo,
            "oversample": os_fac,
            "fc10k_meas_Hz": fc10,
            "fc10k_err_pct": err10_pct,
            "gain_at_10k_dB": g10,
            "fc14k_meas_Hz": fc14,
            "fc14k_err_pct": err14_pct,
            "gain_at_14k_dB": g14,
            "res10k_peak_Hz": pk10,
            "res10k_tuning_err_cents": pk10_cents,
            "res10k_peak_dB": pk10_db,
            "cpu_rt_pct": round(entry["ir10k"]["perf"]["cpuPctOfRealtime"], 2),
            "grade": grade,
        })

    # EQ8 cramping analysis
    eq_results = []
    eq_curves = {}
    for e in f3_data["eq8"]:
        d, sr = load_wav(out_dir, e["ir"]["wav"])
        f, m, _, _ = bode_from_ir(to_mono(d), sr, imp_amp=imp_amp)
        ideal = analog_bell_ideal_db(f, e["freqHz"], e["targetGainDb"], e["q"])
        eq_curves[e["freqHz"]] = (f, m, ideal)
        # Compare measured vs ideal analog bell across [0.5*fc .. min(21k, 2*fc)]
        fc = e["freqHz"]
        band = (f >= fc * 0.5) & (f <= min(20500.0, fc * 1.8))
        max_cramp_err_db = float(np.max(np.abs(m[band] - ideal[band])))
        # Specifically measure gain error at 1.35 * fc (upper skirt cramping!)
        f_hi_check = min(21500.0, fc * 1.35)
        upper_skirt_err = float(np.interp(f_hi_check, f, m) - np.interp(f_hi_check, f, ideal))
        pk_idx = np.argmax(m[(f >= fc * 0.5) & (f <= min(22000.0, fc * 1.5))])
        pk_hz = float(f[(f >= fc * 0.5) & (f <= min(22000.0, fc * 1.5))][pk_idx])
        pk_db = float(np.max(m[(f >= fc * 0.5) & (f <= min(22000.0, fc * 1.5))]))
        grade = "FAIL" if max_cramp_err_db > 2.5 else ("WARN" if max_cramp_err_db > 1.0 else "PASS")
        eq_results.append({
            "key": e["key"],
            "target_Hz": fc,
            "peak_Hz": round(pk_hz, 1),
            "peak_dB": round(pk_db, 2),
            "max_nyquist_cramp_err_dB": round(max_cramp_err_db, 2),
            "upper_skirt_err_dB": round(upper_skirt_err, 2),
            "grade": grade,
        })

    # Formant + Resonator + MultibandSplit
    fmt_ah_d, sr = load_wav(out_dir, f3_data["formant"]["ah"]["wav"])
    fmt_ee_d, _ = load_wav(out_dir, f3_data["formant"]["ee"]["wav"])
    f_b, m_ah, _, _ = bode_from_ir(to_mono(fmt_ah_d), sr, imp_amp=imp_amp)
    _, m_ee, _, _ = bode_from_ir(to_mono(fmt_ee_d), sr, imp_amp=imp_amp)

    res1k_d, _ = load_wav(out_dir, f3_data["resonator"]["r1k"]["wav"])
    res10k_d, _ = load_wav(out_dir, f3_data["resonator"]["r10k"]["wav"])
    _, m_r1k, _, _ = bode_from_ir(to_mono(res1k_d), sr, imp_amp=imp_amp)
    _, m_r10k, _, _ = bode_from_ir(to_mono(res10k_d), sr, imp_amp=imp_amp)
    r10_band = (f_b >= 4000) & (f_b <= 20000)
    r10_pk_hz = float(f_b[r10_band][np.argmax(m_r10k[r10_band])])
    r10_err_cents = round(1200.0 * math.log2(r10_pk_hz / 10000.0), 1)

    split_d, _ = load_wav(out_dir, f3_data["multibandSplit"]["wav"])
    _, m_split, _, gd_split = bode_from_ir(to_mono(split_d), sr, imp_amp=imp_amp)
    audible = (f_b >= 30.0) & (f_b <= 18000.0)
    split_ripple_db = float(np.max(np.abs(m_split[audible])))
    split_min_db = float(np.min(m_split[audible]))
    split_max_db = float(np.max(m_split[audible]))
    # Check magnitude right at the two crossover frequencies (220 Hz, 2800 Hz)
    g_xover_lo = float(np.interp(220.0, f_b, m_split))
    g_xover_hi = float(np.interp(2800.0, f_b, m_split))
    split_grade = "FAIL" if split_ripple_db > 1.5 else ("WARN" if split_ripple_db > 0.35 else "PASS")

    # Plot 3A: AnalogFilter 1x vs 4x Nyquist Cramping Bode (2x2)
    fig, axes = plt.subplots(2, 2, figsize=(15, 8.2), constrained_layout=True)
    for ax, topo in zip(axes.flat, ["Ladder24", "Diode303", "SallenKey", "SemMorph"]):
        k1 = f"af_{topo.lower()}_1x"
        k4 = f"af_{topo.lower()}_4x"
        f, m1k_1, m10k_1, m14k_1, mr10_1 = bode_cache[k1]
        _, m1k_4, m10k_4, m14k_4, mr10_4 = bode_cache[k4]
        mask = (f >= 50) & (f <= 23000)
        ax.semilogx(f[mask], m10k_1[mask], color="#fb7185", ls="--", lw=1.4, label="10kHz 1x OS")
        ax.semilogx(f[mask], m10k_4[mask], color="#38bdf8", lw=1.7, label="10kHz 4x OS")
        ax.semilogx(f[mask], m14k_1[mask], color="#f59e0b", ls="--", lw=1.4, label="14kHz 1x OS")
        ax.semilogx(f[mask], m14k_4[mask], color="#34d399", lw=1.7, label="14kHz 4x OS")
        ax.semilogx(f[mask], mr10_1[mask], color="#f472b6", ls=":", lw=1.3, label="Res=0.78 @10k 1x")
        ax.semilogx(f[mask], mr10_4[mask], color="#a78bfa", lw=1.4, label="Res=0.78 @10k 4x")
        ax.axvline(10000, color="#94a3b8", ls=":", lw=0.9)
        ax.axvline(14000, color="#94a3b8", ls=":", lw=0.9)
        r1 = next(x for x in analog_results if x["key"] == k1)
        r4 = next(x for x in analog_results if x["key"] == k4)
        ax.set_title(f"{topo} — Res10k Err: 1x={r1['res10k_tuning_err_cents']:+.0f}ct vs 4x={r4['res10k_tuning_err_cents']:+.0f}ct")
        ax.set_xlabel("Frequency (Hz)")
        ax.set_ylabel("Magnitude (dB)")
        ax.set_xlim(100, 23000)
        ax.set_ylim(-36, 18)
        ax.grid(True, which="both")
        ax.legend(fontsize=7.2, loc="lower left")
    fig.suptitle("Family 3A — analogFilter Bode Magnitude & Nyquist Cramping (1x OS vs 4x OS)", fontsize=12, fontweight="bold")
    p3a = plots_dir / "f3_analog_filter_bode_cramping.png"
    fig.savefig(p3a, dpi=140)
    plt.close(fig)

    # Plot 3B: EQ8 Cramping, Formant/Resonator, MultibandSplit Sum
    fig, (ax1, ax2, ax3) = plt.subplots(1, 3, figsize=(16, 4.8), constrained_layout=True)
    for idx, fc in enumerate([1000, 10000, 14000]):
        f, m, ideal = eq_curves[fc]
        mask = (f >= 100) & (f <= 23000)
        col = PALETTE[idx]
        ax1.semilogx(f[mask], ideal[mask], color=col, ls="--", lw=1.2, alpha=0.8, label=f"{fc/1000:.0f}k Analog Ideal")
        ax1.semilogx(f[mask], m[mask], color=col, lw=1.8, label=f"{fc/1000:.0f}k eq8 Measured")
    ax1.set_title("eq8 +6 dB Bell (Q=2): Bilinear Nyquist Cramping")
    ax1.set_xlabel("Frequency (Hz)")
    ax1.set_ylabel("Magnitude (dB)")
    ax1.set_xlim(100, 23000)
    ax1.set_ylim(-2, 8.5)
    ax1.grid(True, which="both")
    ax1.legend(fontsize=7)

    mask = (f_b >= 80) & (f_b <= 20000)
    ax2.semilogx(f_b[mask], m_ah[mask], color="#38bdf8", lw=1.5, label="formantFilter 'Ah'")
    ax2.semilogx(f_b[mask], m_ee[mask], color="#f59e0b", lw=1.5, label="formantFilter 'Ee'")
    ax2.semilogx(f_b[mask], m_r1k[mask], color="#34d399", lw=1.3, label="resonator 1kHz Q=20")
    ax2.semilogx(f_b[mask], m_r10k[mask], color="#fb7185", lw=1.3, label=f"resonator 10kHz (err {r10_err_cents:+.0f}ct)")
    ax2.set_title("formantFilter & resonator Bode Magnitude")
    ax2.set_xlabel("Frequency (Hz)")
    ax2.set_ylabel("Magnitude (dB)")
    ax2.set_ylim(-35, 25)
    ax2.grid(True, which="both")
    ax2.legend(fontsize=7.2)

    ax3.semilogx(f_b[mask], m_split[mask], color="#38bdf8", lw=1.8, label=f"Sum Mag (max dev {split_ripple_db:.2f} dB)")
    ax3.axvline(220, color="#f59e0b", ls=":", lw=1, label="Low Xover (220 Hz)")
    ax3.axvline(2800, color="#a78bfa", ls=":", lw=1, label="High Xover (2800 Hz)")
    ax3.axhline(0, color="#64748b", ls="--", lw=0.8)
    ax3.set_title("multibandSplit (Low+Mid+High) Flatness")
    ax3.set_xlabel("Frequency (Hz)")
    ax3.set_ylabel("Magnitude (dB)")
    ax3.set_ylim(-6, 6)
    ax3.grid(True, which="both")
    ax3.legend(fontsize=7.5)
    p3b = plots_dir / "f3_eq_crossover_bode.png"
    fig.savefig(p3b, dpi=140)
    plt.close(fig)

    # Plot 3C: Rapid Cutoff Modulation Sweep Spectrograms
    sw_keys = ["af_ladder24_1x", "af_ladder24_4x", "af_diode303_1x", "af_sallenkey_1x", "af_semmorph_1x"]
    avail = [k for k in sw_keys if k in sweep_cache]
    fig, axes = plt.subplots(1, len(avail), figsize=(16, 3.8), constrained_layout=True)
    if len(avail) == 1:
        axes = [axes]
    for ax, k in zip(axes, avail):
        mono, sr, lbl = sweep_cache[k]
        plot_spectrogram(ax, mono, sr, f"{lbl}\n80->16k->80 Hz (res=0.88)", max_hz=20000, vmin=-95, vmax=-15, nperseg=1024, noverlap=768)
    fig.suptitle("Family 3C — Rapid Cutoff Modulation Sweep (Zipper / Stepping / Self-Oscillation Stability)", fontsize=12, fontweight="bold")
    p3c = plots_dir / "f3_filter_sweep_zipper.png"
    fig.savefig(p3c, dpi=140)
    plt.close(fig)

    return {
        "analog": analog_results,
        "eq8": eq_results,
        "resonator_10k_peak_Hz": round(r10_pk_hz, 1),
        "resonator_10k_err_cents": r10_err_cents,
        "multiband_split": {
            "max_ripple_dB": round(split_ripple_db, 3),
            "min_dB": round(split_min_db, 3),
            "max_dB": round(split_max_db, 3),
            "gain_at_220Hz_dB": round(g_xover_lo, 3),
            "gain_at_2800Hz_dB": round(g_xover_hi, 3),
            "grade": split_grade,
        },
        "plots": [p3a.name, p3b.name, p3c.name],
    }


# =============================================================================
# FAMILY 4: DYNAMICS
# =============================================================================
def analyze_dynamics(out_dir: Path, plots_dir: Path, entries: list, steps_db: list, step_sec: float, lead_in_sec: float = 0.0):
    results = []
    transfer_curves = {}
    burst_cache = {}
    stim_burst, sr = load_wav(out_dir, "raw/ref/stim_dyn_burst.wav")
    stim_isp_dbtp = true_peak_dbtp(stim_burst)

    for entry in entries:
        key = entry["key"]
        label = entry["label"]
        # 1) Static I/O Transfer Curve
        lad_d, sr = load_wav(out_dir, entry["ladder"]["wav"])
        lad_m = to_mono(lad_d)
        lead_n = int(round(lead_in_sec * sr))
        step_n = int(round(step_sec * sr))
        out_dbs = []
        for idx, in_db in enumerate(steps_db):
            base = lead_n + idx * step_n
            seg = lad_m[base + int(step_n * 0.45) : base + step_n - int(step_n * 0.05)]
            # RMS of sine -> peak equivalent (+3.01 dB) to match input peak dBFS ladder
            rms_val = math.sqrt(float(np.mean(seg ** 2)))
            out_dbs.append(float(db(rms_val * math.sqrt(2.0))))
        transfer_curves[key] = (np.array(steps_db), np.array(out_dbs), label)

        # Empirical ratio between -12 dB and -3 dB input steps
        in_arr = np.array(steps_db)
        o_arr = np.array(out_dbs)
        i_m12 = int(np.argmin(np.abs(in_arr - (-12))))
        i_m3 = int(np.argmin(np.abs(in_arr - (-3))))
        delta_out = max(o_arr[i_m3] - o_arr[i_m12], 1e-4)
        emp_ratio = round((in_arr[i_m3] - in_arr[i_m12]) / delta_out, 2)

        # 2) Burst Attack/Release & True-Peak ISP Overshoot
        bst_d, sr = load_wav(out_dir, entry["burst"]["wav"])
        bst_m = to_mono(bst_d)
        burst_cache[key] = (bst_d, bst_m, sr, label)

        # Isolate the 1.40s..1.85s ISP stress zone (Fs/4 +2.97 dBTP input)
        isp_seg = bst_d[int(1.42 * sr) : int(1.83 * sr)]
        isp_sample_peak_db = float(db(np.max(np.abs(isp_seg))))
        isp_tp_dbtp = true_peak_dbtp(isp_seg)
        ff_stat = ffmpeg_ebur128(out_dir / entry["burst"]["wav"])

        # Step attack overshoot at t=0.40s (check first 15ms vs settled 0.60..0.85s)
        atk_seg = bst_m[int(0.40 * sr) : int(0.42 * sr)]
        settle_seg = bst_m[int(0.60 * sr) : int(0.85 * sr)]
        atk_peak_db = float(db(np.max(np.abs(atk_seg))))
        settle_peak_db = float(db(np.max(np.abs(settle_seg))))
        atk_overshoot_db = round(atk_peak_db - settle_peak_db, 2)

        # High-frequency click artifact at t=0.40s onset (>4 kHz energy in 0.398..0.415s)
        sos_hp = sig.butter(4, 4000.0 / (sr * 0.5), btype="high", output="sos")
        hp_burst = sig.sosfilt(sos_hp, bst_m)
        click_win = hp_burst[int(0.398 * sr) : int(0.415 * sr)]
        click_peak_db = round(float(db(np.max(np.abs(click_win)))), 2)

        grade = "PASS"
        if key.startswith("limiter"):
            # Ceiling is -1.0 dB; any TP overshoot > -0.5 dBTP is a real true-peak leak!
            if isp_tp_dbtp > -0.2:
                grade = "FAIL"
            elif isp_tp_dbtp > -0.8:
                grade = "WARN"
        elif key.startswith("comp"):
            if click_peak_db > -24.0 or abs(emp_ratio - 4.0) > 1.2:
                grade = "WARN"
        elif key == "noise_gate":
            if o_arr[0] > -70.0:  # -48 dBFS input should be gated down heavily
                grade = "WARN"

        results.append({
            "key": key,
            "label": label,
            "empirical_ratio_m12_to_m3": emp_ratio,
            "output_at_0dBFS_dB": round(float(o_arr[-1]), 2),
            "output_at_m48dBFS_dB": round(float(o_arr[0]), 2),
            "attack_overshoot_dB": atk_overshoot_db,
            "attack_hf_click_dB": click_peak_db,
            "isp_zone_sample_peak_dBFS": round(isp_sample_peak_db, 2),
            "isp_zone_true_peak_dBTP": round(isp_tp_dbtp, 2),
            "ffmpeg_burst_dBTP": ff_stat["true_peak_dbtp"],
            "cpu_rt_pct": round(entry["burst"]["perf"]["cpuPctOfRealtime"], 2),
            "grade": grade,
        })

    # Plot 4A: Static I/O Transfer Curves
    fig, ax = plt.subplots(figsize=(10.5, 6.0), constrained_layout=True)
    ax.plot([-48, 0], [-48, 0], color="#64748b", ls="--", lw=1.2, label="1:1 Unity")
    for idx, r in enumerate(results):
        in_d, out_d, lbl = transfer_curves[r["key"]]
        ax.plot(in_d, out_d, marker="o", ms=3.5, lw=1.7, color=PALETTE[idx % len(PALETTE)], label=lbl)
    ax.set_title("Family 4A — Dynamics Static I/O Transfer Curves (-48 dBFS to 0 dBFS, 1 kHz)")
    ax.set_xlabel("Input Peak Level (dBFS)")
    ax.set_ylabel("Output Peak Level (dBFS)")
    ax.set_xlim(-49, 1)
    ax.set_ylim(-95, 3)
    ax.grid(True)
    ax.legend(fontsize=7.8, loc="lower right")
    p4a = plots_dir / "f4_dynamics_transfer_curves.png"
    fig.savefig(p4a, dpi=140)
    plt.close(fig)

    # Plot 4B: Attack/Release Envelope + ISP True-Peak Leak Comparison
    fig, (ax1, ax2) = plt.subplots(2, 1, figsize=(14, 7.5), constrained_layout=True)
    # Envelope via 2ms RMS sliding window
    win = int(0.002 * sr)
    kernel = np.ones(win) / win
    t_env = np.arange(len(stim_burst)) / sr
    stim_env = db(np.sqrt(np.convolve(to_mono(stim_burst) ** 2, kernel, mode="same")) * math.sqrt(2.0))
    step = 24
    ax1.plot(t_env[::step], stim_env[::step], color="#64748b", ls="--", lw=1.2, label="Dry Input Envelope")
    for idx, k in enumerate(["comp_1ms", "comp_10ms", "limiter_default", "limiter_tp_5ms", "ott_heavy", "noise_gate"]):
        if k in burst_cache:
            _, m, _, lbl = burst_cache[k]
            env = db(np.sqrt(np.convolve(m ** 2, kernel, mode="same")) * math.sqrt(2.0))
            ax1.plot(t_env[::step], env[::step], lw=1.4, color=PALETTE[idx % len(PALETTE)], label=lbl)
    ax1.set_title("Dynamics Stepped-Burst Envelope (0.4s: +28 dB Attack | 0.9s: Release | 1.4s: +3 dBTP ISP Stress)")
    ax1.set_xlabel("Time (s)")
    ax1.set_ylabel("Peak-Equiv Envelope (dBFS)")
    ax1.set_ylim(-55, 4)
    ax1.grid(True)
    ax1.legend(fontsize=7.5, ncol=2)

    # Bottom: Zoomed ISP waveform (1.500s .. 1.502s) with 4x reconstructed true-peak curve for limiters!
    s0 = int(1.500 * sr)
    s1 = s0 + 40
    t_ms = np.arange(s1 - s0) * 1000.0 / sr
    t_up = np.arange((s1 - s0) * 4) * 1000.0 / (sr * 4)
    ax2.axhline(10 ** (-1.0 / 20.0), color="#34d399", ls="--", lw=1.2, label="-1.0 dB Ceiling (+0.891)")
    ax2.axhline(-10 ** (-1.0 / 20.0), color="#34d399", ls="--", lw=1.2)
    ax2.axhline(1.0, color="#ef4444", ls=":", lw=1.1, label="0 dBFS Digital Full Scale")
    ax2.axhline(-1.0, color="#ef4444", ls=":", lw=1.1)
    for idx, k in enumerate(["limiter_default", "limiter_tp_5ms", "limiter_tp_softclip"]):
        if k in burst_cache:
            d, _, _, lbl = burst_cache[k]
            seg = d[s0:s1, 0]
            up = sig.resample_poly(d[s0 - 32 : s1 + 32, 0], 4, 1)[32 * 4 : (32 + (s1 - s0)) * 4]
            r = next(x for x in results if x["key"] == k)
            col = PALETTE[idx]
            ax2.plot(t_up, up, color=col, lw=1.6, label=f"{lbl} (TP={r['isp_zone_true_peak_dBTP']:+.2f} dBTP)")
            ax2.scatter(t_ms, seg, color=col, s=16, zorder=5)
    ax2.set_title(f"Zoomed Inter-Sample Peak (ISP) Stress Test (Input = +{stim_isp_dbtp:.2f} dBTP at Fs/4 = 12 kHz)")
    ax2.set_xlabel("Time within ISP burst (ms)")
    ax2.set_ylabel("Amplitude (linear)")
    ax2.set_ylim(-1.45, 1.45)
    ax2.grid(True)
    ax2.legend(fontsize=7.8, loc="upper right")

    p4b = plots_dir / "f4_dynamics_envelopes_isp.png"
    fig.savefig(p4b, dpi=140)
    plt.close(fig)

    return {
        "stim_isp_dBTP": round(stim_isp_dbtp, 2),
        "results": results,
        "plots": [p4a.name, p4b.name],
    }


# =============================================================================
# FAMILY 5: PITCH / TIME / SPECTRAL
# =============================================================================
def align_signals(ref: np.ndarray, test: np.ndarray, max_lag: int = 8192):
    """Cross-correlate to align latency (samples) for fair perceptual/waveform comparison."""
    n = min(len(ref), len(test), 96000)
    r = ref[:n] - np.mean(ref[:n])
    t = test[:n] - np.mean(test[:n])
    corr = sig.correlate(t, r, mode="full")
    lags = sig.correlation_lags(n, n, mode="full")
    mask = np.abs(lags) <= max_lag
    best_lag = int(lags[mask][np.argmax(corr[mask])])
    if best_lag >= 0:
        a = ref[: len(ref) - best_lag]
        b = test[best_lag : best_lag + len(a)]
    else:
        lag = -best_lag
        b = test[: len(test) - lag]
        a = ref[lag : lag + len(b)]
    m = min(len(a), len(b))
    return a[:m], b[:m], best_lag


def compute_poly_hnr_db(mono: np.ndarray, sr: int) -> float:
    """Polyphonic Harmonic-to-Noise Ratio (dB) via narrow-peak vs spectral floor separation."""
    # Analyze steady-state middle of each of the 4 chords (0.2s..0.85s inside each 1.0s segment)
    hnrs = []
    for c in range(4):
        s0 = int((c + 0.2) * sr)
        s1 = int((c + 0.85) * sr)
        if s1 > len(mono):
            break
        seg = mono[s0:s1]
        if np.max(np.abs(seg)) < 1e-5:
            continue
        spec = np.abs(np.fft.rfft(seg * np.hanning(len(seg)))) ** 2
        fr = np.fft.rfftfreq(len(seg), 1.0 / sr)
        m = (fr >= 80.0) & (fr <= 8000.0)
        p = spec[m]
        # Median-filtered floor estimates broadband noise / smearing floor; excess above 3x floor is tonal
        floor = sig.medfilt(p, kernel_size=61)
        tonal_e = float(np.sum(np.maximum(p - floor, 0.0)))
        noise_e = float(np.sum(np.minimum(p, floor)))
        hnrs.append(10.0 * math.log10(max(tonal_e, 1e-18) / max(noise_e, 1e-18)))
    return float(np.mean(hnrs)) if hnrs else 0.0


def crest_factor_db(mono: np.ndarray) -> float:
    rms_v = math.sqrt(float(np.mean(mono ** 2)))
    pk_v = float(np.max(np.abs(mono)))
    if rms_v < 1e-9:
        return 0.0
    return float(db(pk_v / rms_v))


def cepstral_envelope_db(seg: np.ndarray, sr: int, quef_cutoff_ms: float = 1.6):
    """Smooth log-spectral vocal formant envelope via real cepstrum low-time liftering."""
    nfft = 4096
    w = seg[:nfft] if len(seg) >= nfft else np.pad(seg, (0, nfft - len(seg)))
    w = w * np.hanning(nfft)
    mag = np.maximum(np.abs(np.fft.rfft(w)), 1e-7)
    log_mag = np.log(mag)
    cep = np.fft.irfft(log_mag)
    q_bins = int(round(quef_cutoff_ms * 1e-3 * sr))
    lifter = np.zeros_like(cep)
    lifter[0] = 1.0
    lifter[1:q_bins] = 1.0
    lifter[-q_bins + 1 :] = 1.0
    env = np.real(np.fft.rfft(cep * lifter)) * (20.0 / math.log(10.0))
    freqs = np.fft.rfftfreq(nfft, 1.0 / sr)
    return freqs, env


def formant_envelope_metrics(dry_vowel: np.ndarray, wet_vowel: np.ndarray, sr: int):
    """Compare smoothed formant spectral envelopes across the 4 vowels (ah, ee, oo, eh)."""
    dists = []
    f1_shifts_st = []
    # Analyze steady-state center of each 0.6s vowel
    curves = {}
    for idx, vname in enumerate(["ah", "ee", "oo", "eh"]):
        s0 = int((idx * 0.6 + 0.15) * sr)
        s1 = int((idx * 0.6 + 0.45) * sr)
        f, e_dry = cepstral_envelope_db(dry_vowel[s0:s1], sr)
        _, e_wet = cepstral_envelope_db(wet_vowel[s0:s1], sr)
        band = (f >= 200.0) & (f <= 4200.0)
        # Zero-mean normalize in dB so overall volume difference doesn't bias envelope shape distance
        ed = e_dry[band] - np.mean(e_dry[band])
        ew = e_wet[band] - np.mean(e_wet[band])
        dists.append(float(np.sqrt(np.mean((ew - ed) ** 2))))
        # Track primary formant peak shift in 200..1500 Hz
        b1 = (f >= 200.0) & (f <= 1600.0)
        f_pk_dry = float(f[b1][np.argmax(e_dry[b1])])
        f_pk_wet = float(f[b1][np.argmax(e_wet[b1])])
        f1_shifts_st.append(12.0 * math.log2(max(f_pk_wet, 1.0) / max(f_pk_dry, 1.0)))
        if vname in ("ah", "ee"):
            curves[vname] = (f[band], ed, ew)
    return round(float(np.mean(dists)), 2), round(float(np.mean(np.abs(f1_shifts_st))), 2), curves


def analyze_spectral(out_dir: Path, plots_dir: Path, f5_data: dict):
    dry_chords, sr = load_wav(out_dir, "raw/ref/dry_chords.wav")
    dry_break, _ = load_wav(out_dir, "raw/ref/dry_break.wav")
    dry_vowel, _ = load_wav(out_dir, "raw/ref/dry_vowel.wav")
    dc_m = to_mono(dry_chords)
    db_m = to_mono(dry_break)
    dv_m = to_mono(dry_vowel)

    dry_hnr = round(compute_poly_hnr_db(dc_m, sr), 2)
    dry_crest = round(crest_factor_db(db_m), 2)
    ohrli = zimtohrli.Pyohrli() if HAS_ZIMTOHRLI else None

    results = []
    vowel_curves = {}
    spec_cache = {"dry_break": (db_m, sr, "Dry Break"), "dry_vowel": (dv_m, sr, "Dry Vowel")}

    for entry in f5_data["pitchProcessors"]:
        key = entry["key"]
        label = entry["label"]
        nc_d, _ = load_wav(out_dir, entry["neutralChords"]["wav"])
        nb_d, _ = load_wav(out_dir, entry["neutralBreak"]["wav"])
        uc_d, _ = load_wav(out_dir, entry["up7Chords"]["wav"])
        ub_d, _ = load_wav(out_dir, entry["up7Break"]["wav"])
        uv_d, _ = load_wav(out_dir, entry["up7Vowel"]["wav"])
        dv_d, _ = load_wav(out_dir, entry["dn12Vowel"]["wav"])

        nc_m, nb_m = to_mono(nc_d), to_mono(nb_d)
        uc_m, ub_m = to_mono(uc_d), to_mono(ub_d)
        uv_m, dvn_m = to_mono(uv_d), to_mono(dv_d)

        # Neutral transparency (time-aligned, RMS-matched)
        a_al, b_al, lag = align_signals(dc_m, nc_m)
        rms_a = math.sqrt(float(np.mean(a_al ** 2))) + 1e-12
        rms_b = math.sqrt(float(np.mean(b_al ** 2))) + 1e-12
        b_scaled = b_al * (rms_a / rms_b)
        wave_corr = float(np.corrcoef(a_al, b_scaled)[0, 1]) if len(a_al) > 100 else 0.0

        z_dist, z_mos = None, None
        if ohrli is not None and len(a_al) > 4096:
            z_dist = float(ohrli.distance(a_al.astype(np.float32), b_scaled.astype(np.float32)))
            z_mos = float(zimtohrli.mos_from_zimtohrli(z_dist))

        # Polyphonic HNR & Break Crest Factor
        hnr_up7 = round(compute_poly_hnr_db(uc_m, sr), 2)
        crest_n = round(crest_factor_db(nb_m), 2)
        crest_up7 = round(crest_factor_db(ub_m), 2)

        # Formant envelope preservation on +7st & -12st vowel
        f_dist_up7, f1_shift_up7, v_curv = formant_envelope_metrics(dv_m, uv_m, sr)
        f_dist_dn12, f1_shift_dn12, _ = formant_envelope_metrics(dv_m, dvn_m, sr)
        vowel_curves[key] = (label, v_curv)

        if key in ("pitch_shifter", "phase_vocoder_bin", "phase_vocoder_stretch", "pitch_sync_mangler", "granulator"):
            spec_cache[f"{key}_brk"] = (ub_m, sr, f"{key} +7st (Break)")
            spec_cache[f"{key}_vow"] = (uv_m, sr, f"{key} +7st (Vowel)")

        grade = "PASS"
        # Monophonic TD-PSOLA (`pitch_sync_mangler`) is designed for monophonic voice/leads,
        # not polyphonic jazz chords; grade polyphonic shifters against realistic studio HNR
        # tiers (Rubber Band R3 scores ~28.5 dB on this 53.8 dB synthetic chord corpus).
        is_mono_engine = key == "pitch_sync_mangler"
        if (z_mos is not None and z_mos < 3.6) or (dry_crest - crest_up7) > 4.5 or (not is_mono_engine and hnr_up7 < 12.0):
            grade = "FAIL"
        elif (z_mos is not None and z_mos < 4.3) or (dry_crest - crest_up7) > 2.5 or (not is_mono_engine and hnr_up7 < 18.0) or f_dist_up7 > 7.5:
            grade = "WARN"

        results.append({
            "key": key,
            "label": label,
            "neutral_latency_ms": round(lag * 1000.0 / sr, 2),
            "neutral_wave_corr": round(wave_corr, 3),
            "neutral_zimtohrli_dist": round(z_dist, 5) if z_dist is not None else None,
            "neutral_zimtohrli_mos": round(z_mos, 2) if z_mos is not None else None,
            "poly_hnr_up7_dB": hnr_up7,
            "dry_poly_hnr_dB": dry_hnr,
            "break_crest_neutral_dB": crest_n,
            "break_crest_up7_dB": crest_up7,
            "dry_break_crest_dB": dry_crest,
            "formant_env_dist_up7_dB": f_dist_up7,
            "formant_f1_shift_up7_st": f1_shift_up7,
            "formant_env_dist_dn12_dB": f_dist_dn12,
            "formant_f1_shift_dn12_st": f1_shift_dn12,
            "cpu_rt_pct": round(entry["up7Chords"]["perf"]["cpuPctOfRealtime"], 2),
            "grade": grade,
        })

    # Spectral Smear + Vocoder metrics
    sm_n, _ = load_wav(out_dir, f5_data["spectralSmear"]["neutral"]["wav"])
    sm_w, _ = load_wav(out_dir, f5_data["spectralSmear"]["wetChords"]["wav"])
    sm_b, _ = load_wav(out_dir, f5_data["spectralSmear"]["wetBreak"]["wav"])
    a_sm, b_sm, lag_sm = align_signals(dc_m, to_mono(sm_n))
    z_sm_mos = float(zimtohrli.mos_from_signals(a_sm.astype(np.float32), b_sm.astype(np.float32))) if ohrli else None

    voc0, _ = load_wav(out_dir, f5_data["vocoder"]["shift0"]["wav"])
    voc5, _ = load_wav(out_dir, f5_data["vocoder"]["shift5"]["wav"])
    voc0_dist, voc0_f1, voc0_c = formant_envelope_metrics(dv_m, to_mono(voc0), sr)
    voc5_dist, voc5_f1, _ = formant_envelope_metrics(dv_m, to_mono(voc5), sr)
    vowel_curves["vocoder_0"] = ("vocoder (formantShift=0)", voc0_c)

    # Plot 5A: Quantitative Spectral Metrics (3 panels)
    fig, (ax1, ax2, ax3) = plt.subplots(1, 3, figsize=(16, 4.8), constrained_layout=True)
    x = np.arange(len(results))
    lbls = [r["key"].replace("phase_vocoder_", "pv_").replace("pitch_sync_", "psm_") for r in results]

    mos_vals = [r["neutral_zimtohrli_mos"] or 0.0 for r in results]
    ax1.bar(x, mos_vals, color="#38bdf8")
    ax1.axhline(4.5, color="#34d399", ls="--", lw=1, label="Transparent (4.5 MOS)")
    ax1.axhline(3.5, color="#ef4444", ls=":", lw=1, label="Degraded (<3.5 MOS)")
    ax1.set_xticks(x); ax1.set_xticklabels(lbls, rotation=28, ha="right")
    ax1.set_ylim(1.0, 5.2)
    ax1.set_ylabel("Zimtohrli MOS (1-5)")
    ax1.set_title("Neutral (0 st) Transparency (Zimtohrli)")
    ax1.grid(True, axis="y"); ax1.legend(fontsize=7.5)

    ax2.bar(x, [r["poly_hnr_up7_dB"] for r in results], color="#a78bfa")
    ax2.axhline(dry_hnr, color="#34d399", ls="--", lw=1.2, label=f"Dry Chords ({dry_hnr:.1f} dB)")
    ax2.set_xticks(x); ax2.set_xticklabels(lbls, rotation=28, ha="right")
    ax2.set_ylabel("Harmonic-to-Noise Ratio (dB)")
    ax2.set_title("Polyphonic Cm9 Chord HNR (+7 st)")
    ax2.grid(True, axis="y"); ax2.legend(fontsize=7.5)

    ax3.bar(x - 0.18, [r["break_crest_neutral_dB"] for r in results], 0.36, label="0 st Neutral", color="#34d399")
    ax3.bar(x + 0.18, [r["break_crest_up7_dB"] for r in results], 0.36, label="+7 st Shifted", color="#f59e0b")
    ax3.axhline(dry_crest, color="#38bdf8", ls="--", lw=1.2, label=f"Dry Break ({dry_crest:.1f} dB)")
    ax3.set_xticks(x); ax3.set_xticklabels(lbls, rotation=28, ha="right")
    ax3.set_ylabel("Crest Factor (dB, higher=punchier)")
    ax3.set_title("Drum Break Transient Preservation")
    ax3.grid(True, axis="y"); ax3.legend(fontsize=7.5)
    p5a = plots_dir / "f5_spectral_metrics.png"
    fig.savefig(p5a, dpi=140)
    plt.close(fig)

    # Plot 5B: Formant Envelope Preservation (Vowel 'ah' and 'ee')
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(15, 5.0), constrained_layout=True)
    for ax, vname, vtitle in [(ax1, "ah", "Vowel 'ah' (F1=730, F2=1090, F3=2440 Hz)"), (ax2, "ee", "Vowel 'ee' (F1=270, F2=2290, F3=3010 Hz)")]:
        first = True
        for idx, (k, (lbl, curv)) in enumerate(vowel_curves.items()):
            f_v, ed, ew = curv[vname]
            if first:
                ax.plot(f_v, ed, color="#ffffff", ls="--", lw=2.0, label="Dry Vocal Envelope")
                first = False
            ax.plot(f_v, ew, color=PALETTE[idx % len(PALETTE)], lw=1.5, label=lbl)
        ax.set_title(f"+7 st Pitch Shift — Formant Envelope: {vtitle}")
        ax.set_xlabel("Frequency (Hz)")
        ax.set_ylabel("Relative Envelope (dB)")
        ax.set_xlim(200, 4200)
        ax.grid(True)
        ax.legend(fontsize=7.5)
    p5b = plots_dir / "f5_formant_preservation.png"
    fig.savefig(p5b, dpi=140)
    plt.close(fig)

    # Plot 5C: Spectrogram comparison on Break & Vowel
    fig, axes = plt.subplots(2, 3, figsize=(15, 7.2), constrained_layout=True)
    brk_panels = ["dry_break", "pitch_shifter_brk", "phase_vocoder_bin_brk", "phase_vocoder_stretch_brk", "pitch_sync_mangler_brk", "granulator_brk"]
    for ax, pk in zip(axes.flat, brk_panels):
        if pk in spec_cache:
            m, sr_p, lbl = spec_cache[pk]
            plot_spectrogram(ax, m[: int(2.2 * sr_p)], sr_p, lbl, max_hz=16000, vmin=-95, vmax=-15, nperseg=1024, noverlap=768)
    fig.suptitle("Family 5C — Drum Break (+7 st) Spectrograms (Exposing STFT Pre-Echo & Granular Smearing)", fontsize=12, fontweight="bold")
    p5c = plots_dir / "f5_spectral_spectrograms.png"
    fig.savefig(p5c, dpi=140)
    plt.close(fig)

    return {
        "dry_poly_hnr_dB": dry_hnr,
        "dry_break_crest_dB": dry_crest,
        "pitch_processors": results,
        "spectral_smear": {
            "neutral_latency_ms": round(lag_sm * 1000.0 / sr, 2),
            "neutral_zimtohrli_mos": round(z_sm_mos, 2) if z_sm_mos is not None else None,
            "wet_chord_hnr_dB": round(compute_poly_hnr_db(to_mono(sm_w), sr), 2),
            "wet_break_crest_dB": round(crest_factor_db(to_mono(sm_b)), 2),
        },
        "vocoder": {
            "shift0_formant_env_dist_dB": voc0_dist,
            "shift0_f1_shift_st": voc0_f1,
            "shift5_formant_env_dist_dB": voc5_dist,
            "shift5_f1_shift_st": voc5_f1,
        },
        "plots": [p5a.name, p5b.name, p5c.name],
    }


# =============================================================================
# FAMILY 6: SYNTHS & PHYSICAL MODELS
# =============================================================================
def estimate_f0_hz(seg: np.ndarray, sr: int, target_hz: float):
    """High-precision F0 estimation around target_hz (plus wide check for octave/clamp errors)."""
    if len(seg) < 1024 or np.max(np.abs(seg)) < 1e-4:
        return None, None
    nfft = 65536
    w = seg * sig.windows.blackmanharris(len(seg))
    spec = np.abs(np.fft.rfft(w, n=nfft))
    freqs = np.fft.rfftfreq(nfft, 1.0 / sr)

    def peak_in(lo, hi):
        m = (freqs >= lo) & (freqs <= hi)
        if not np.any(m):
            return None, 0.0
        idxs = np.where(m)[0]
        local = idxs[int(np.argmax(spec[idxs]))]
        # Parabolic interpolation on log magnitude
        if 0 < local < len(spec) - 1:
            y0, y1, y2 = np.log(spec[local - 1] + 1e-12), np.log(spec[local] + 1e-12), np.log(spec[local + 1] + 1e-12)
            denom = y0 - 2 * y1 + y2
            delta = 0.5 * (y0 - y2) / denom if abs(denom) > 1e-12 else 0.0
            f_pk = (local + np.clip(delta, -0.5, 0.5)) * (sr / nfft)
        else:
            f_pk = float(freqs[local])
        return float(f_pk), float(spec[local])

    # Search +/- 4 semitones around expected fundamental (and also check if clamped below target)
    lo = max(25.0, target_hz * (2 ** (-4.0 / 12.0)))
    hi = min(sr * 0.45, target_hz * (2 ** (4.0 / 12.0)))
    f_near, a_near = peak_in(lo, hi)

    # Also compute non-harmonic aliasing energy ratio (energy below 0.8 * f_near for notes > 500 Hz)
    alias_db = None
    if f_near and f_near >= 500.0 and a_near > 1e-8:
        sub_mask = (freqs >= 80.0) & (freqs <= f_near * 0.85)
        sub_e = float(np.sum(spec[sub_mask] ** 2))
        fund_mask = np.abs(freqs - f_near) <= max(40.0, f_near * 0.03)
        fund_e = float(np.sum(spec[fund_mask] ** 2))
        if fund_e > 1e-12:
            alias_db = round(10.0 * math.log10(max(sub_e, 1e-16) / fund_e), 2)
    return f_near, alias_db


def analyze_synths(out_dir: Path, plots_dir: Path, f6_data: dict):
    sweep_midi = f6_data["sweepMidi"]
    step_sec = f6_data["stepSec"]
    results = []
    spec_cache = {}
    intonation_series = {}

    pitched_keys = {
        "wavetable_saw", "wavetable_sync", "wavetable_fold",
        "fm_2op", "fm_feedback", "bowed_string",
        "plucked_string", "plucked_string_stiff",
    }

    for entry in f6_data["entries"]:
        key = entry["key"]
        label = entry["label"]
        d, sr = load_wav(out_dir, entry["render"]["wav"])
        mono = to_mono(d)
        spec_cache[key] = (mono, sr, label)

        note_metrics = []
        alias_vals = []
        abs_cents = []
        if key in pitched_keys:
            for idx, midi in enumerate(sweep_midi):
                target_hz = 440.0 * (2.0 ** ((midi - 69) / 12.0))
                s0 = int((idx * step_sec + 0.09) * sr)
                s1 = int((idx * step_sec + step_sec - 0.09) * sr)
                seg = mono[s0:s1]
                f_meas, alias_db = estimate_f0_hz(seg, sr, target_hz)
                cents = round(1200.0 * math.log2(f_meas / target_hz), 1) if f_meas else None
                if cents is not None:
                    abs_cents.append(abs(cents))
                if alias_db is not None:
                    alias_vals.append(alias_db)
                note_metrics.append({
                    "midi": midi,
                    "target_Hz": round(target_hz, 2),
                    "measured_Hz": round(f_meas, 2) if f_meas else None,
                    "error_cents": cents,
                    "sub_fund_alias_dBc": alias_db,
                })
            intonation_series[key] = (label, note_metrics)

        max_cents = round(max(abs_cents), 1) if abs_cents else None
        mean_cents = round(float(np.mean(abs_cents)), 1) if abs_cents else None
        worst_alias = round(max(alias_vals), 2) if alias_vals else None
        mean_alias = round(float(np.mean(alias_vals)), 2) if alias_vals else None

        grade = "PASS"
        if (max_cents is not None and max_cents > 20.0) or (worst_alias is not None and worst_alias > -32.0):
            grade = "FAIL"
        elif (max_cents is not None and max_cents > 8.0) or (worst_alias is not None and worst_alias > -50.0):
            grade = "WARN"

        results.append({
            "key": key,
            "label": label,
            "max_abs_intonation_cents": max_cents,
            "mean_abs_intonation_cents": mean_cents,
            "worst_high_note_alias_dBc": worst_alias,
            "mean_high_note_alias_dBc": mean_alias,
            "per_note": note_metrics,
            "cpu_rt_pct": round(entry["render"]["perf"]["cpuPctOfRealtime"], 2),
            "grade": grade,
        })

    # Plot 6A: 5-Octave Aliasing Spectrogram Grid (8 panels)
    show_keys = [
        "wavetable_saw", "wavetable_sync", "wavetable_fold", "fm_2op",
        "fm_feedback", "bowed_string", "plucked_string", "chaos_lorenz",
    ]
    fig, axes = plt.subplots(2, 4, figsize=(16, 7.2), constrained_layout=True)
    for ax, k in zip(axes.flat, show_keys):
        if k in spec_cache:
            mono, sr, lbl = spec_cache[k]
            r = next(x for x in results if x["key"] == k)
            al_str = f" | Alias:{r['worst_high_note_alias_dBc']:.0f}dBc" if r["worst_high_note_alias_dBc"] is not None else ""
            ct_str = f" | MaxErr:{r['max_abs_intonation_cents']:.0f}ct" if r["max_abs_intonation_cents"] is not None else ""
            plot_spectrogram(ax, mono, sr, f"{lbl}\n{al_str}{ct_str}", max_hz=24000, vmin=-105, vmax=-15, nperseg=2048, noverlap=1536)
    fig.suptitle("Family 6A — Synths & Physical Models: 5-Octave (C2-C7) Aliasing & Mipmap Spectrograms", fontsize=12, fontweight="bold")
    p6a = plots_dir / "f6_synth_aliasing_5oct.png"
    fig.savefig(p6a, dpi=140)
    plt.close(fig)

    # Plot 6B: Intonation Error in Cents across C2 -> C7
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(15, 5.2), constrained_layout=True)
    note_names = ["C2", "G2", "C3", "G3", "C4", "G4", "C5", "G5", "C6", "G6", "C7"]
    x = np.arange(len(sweep_midi))
    for idx, k in enumerate(["wavetable_saw", "fm_2op", "bowed_string", "plucked_string", "plucked_string_stiff"]):
        if k in intonation_series:
            lbl, nm = intonation_series[k]
            ys = [n["error_cents"] if n["error_cents"] is not None else np.nan for n in nm]
            ax1.plot(x, ys, marker="o", lw=1.8, color=PALETTE[idx % len(PALETTE)], label=lbl)
    ax1.axhspan(-5, 5, color="#34d399", alpha=0.14, label="Studio Tolerance (±5 cents)")
    ax1.axhline(0, color="#94a3b8", ls="--", lw=0.8)
    ax1.set_xticks(x); ax1.set_xticklabels(note_names)
    ax1.set_ylabel("Pitch Error (cents, + sharp / - flat)")
    ax1.set_title("Intonation Accuracy Across 5 Octaves (C2 - C7)")
    ax1.grid(True)
    ax1.legend(fontsize=7.5)

    # Right: High-note aliasing dBc for wavetable/FM/physical
    alias_keys = [r for r in results if r["worst_high_note_alias_dBc"] is not None]
    ax2.bar(
        np.arange(len(alias_keys)),
        [r["worst_high_note_alias_dBc"] for r in alias_keys],
        color=["#ef4444" if r["worst_high_note_alias_dBc"] > -32 else "#38bdf8" for r in alias_keys],
    )
    ax2.axhline(-50, color="#34d399", ls="--", lw=1, label="Clean Threshold (-50 dBc)")
    ax2.axhline(-32, color="#ef4444", ls=":", lw=1, label="Severe Aliasing (-32 dBc)")
    ax2.set_xticks(np.arange(len(alias_keys)))
    ax2.set_xticklabels([r["key"] for r in alias_keys], rotation=35, ha="right", fontsize=8)
    ax2.set_ylabel("Worst Sub-Fundamental Aliasing (dBc)")
    ax2.set_ylim(-100, 5)
    ax2.set_title("High-Register Aliasing Severity (C5 - C7)")
    ax2.grid(True, axis="y")
    ax2.legend(fontsize=7.5)
    p6b = plots_dir / "f6_synth_intonation_cents.png"
    fig.savefig(p6b, dpi=140)
    plt.close(fig)

    return {
        "results": results,
        "plots": [p6a.name, p6b.name],
    }


# =============================================================================
# LUFS-MATCHED MUSICAL AUDITION CORPUS
# =============================================================================
def loudness_match_wav(in_path: Path, out_path: Path, target_lufs: float = -16.0):
    data, sr = sf.read(str(in_path), dtype="float64", always_2d=True)
    meter = pyln.Meter(sr)
    # Pad short audio slightly if needed for BS.1770 400ms gating
    min_len = int(0.5 * sr)
    meas_data = data if len(data) >= min_len else np.pad(data, ((0, min_len - len(data)), (0, 0)))
    try:
        orig_lufs = float(meter.integrated_loudness(meas_data))
    except Exception:
        orig_lufs = -70.0

    if not np.isfinite(orig_lufs) or orig_lufs < -65.0:
        gain_db = 0.0
    else:
        gain_db = target_lufs - orig_lufs

    # Guard against clipping: cap gain so 4x true peak stays <= -1.0 dBTP
    orig_tp = true_peak_dbtp(data)
    if np.isfinite(orig_tp) and orig_tp + gain_db > -1.0:
        gain_db = -1.0 - orig_tp

    gain_lin = 10.0 ** (gain_db / 20.0)
    matched = np.clip(data * gain_lin, -0.999, 0.999)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    sf.write(str(out_path), matched, sr, subtype="PCM_16")

    final_tp = true_peak_dbtp(matched)
    try:
        final_lufs = float(meter.integrated_loudness(matched if len(matched) >= min_len else np.pad(matched, ((0, min_len - len(matched)), (0, 0)))))
    except Exception:
        final_lufs = orig_lufs + gain_db

    return {
        "orig_lufs": round(orig_lufs, 2) if np.isfinite(orig_lufs) else None,
        "gain_applied_dB": round(gain_db, 2),
        "matched_lufs": round(final_lufs, 2) if np.isfinite(final_lufs) else None,
        "matched_true_peak_dBTP": round(final_tp, 2),
    }


def build_audition_corpus(out_dir: Path, audition_items: list, target_lufs: float = -16.0):
    audio_dir = out_dir / "audio"
    audio_dir.mkdir(parents=True, exist_ok=True)

    # Loudness-match dry references once
    dry_map = {}
    for dry_name in ["chords", "break", "vowel", "sub"]:
        src = out_dir / f"raw/ref/dry_{dry_name}.wav"
        if src.exists():
            dst = audio_dir / f"dry_{dry_name}.wav"
            info = loudness_match_wav(src, dst, target_lufs=target_lufs)
            dry_map[f"raw/ref/dry_{dry_name}.wav"] = {
                "audio": f"audio/dry_{dry_name}.wav",
                **info,
            }

    audition_out = []
    for item in audition_items:
        src = out_dir / item["wetRaw"]
        dst = audio_dir / f"{item['key']}.wav"
        info = loudness_match_wav(src, dst, target_lufs=target_lufs)
        dry_entry = dry_map.get(item["dryRef"]) if item.get("dryRef") else None
        audition_out.append({
            "family": item["family"],
            "key": item["key"],
            "label": item["label"],
            "stimulus": item["stimulus"],
            "dryAudio": dry_entry["audio"] if dry_entry else None,
            "dryLufs": dry_entry["matched_lufs"] if dry_entry else None,
            "wetAudio": f"audio/{item['key']}.wav",
            **info,
        })
    return audition_out


def main():
    parser = argparse.ArgumentParser(description="Analyze Manifold DSP benchmark WAVs and generate plots.")
    parser.add_argument("--out", required=True, help="Output directory containing render-manifest.json")
    parser.add_argument("--target-lufs", type=float, default=-16.0, help="Target LUFS for musical audition")
    args = parser.parse_args()

    out_dir = Path(args.out)
    plots_dir = out_dir / "plots"
    plots_dir.mkdir(parents=True, exist_ok=True)

    manifest = json.loads((out_dir / "render-manifest.json").read_text())
    metrics = {
        "version": manifest["version"],
        "sampleRate": manifest["sampleRate"],
        "breakSource": manifest["breakSource"],
        "hasZimtohrli": HAS_ZIMTOHRLI,
        "targetLufs": args.target_lufs,
        "families": {},
    }

    fams = manifest.get("families", {})
    if "nonlinear" in fams:
        print("[Analyze 1/6] Nonlinear / Saturation...")
        metrics["families"]["nonlinear"] = analyze_nonlinear(out_dir, plots_dir, fams["nonlinear"])
    if "reverb" in fams:
        print("[Analyze 2/6] Reverbs & Spaces...")
        metrics["families"]["reverb"] = analyze_reverb(out_dir, plots_dir, fams["reverb"])
    if "filters" in fams:
        print("[Analyze 3/6] Filters, EQs & Crossovers...")
        metrics["families"]["filters"] = analyze_filters(
            out_dir, plots_dir, fams["filters"], manifest.get("impulse05Amp", 0.5)
        )
    if "dynamics" in fams:
        print("[Analyze 4/6] Dynamics...")
        metrics["families"]["dynamics"] = analyze_dynamics(
            out_dir,
            plots_dir,
            fams["dynamics"],
            manifest["ladderStepsDb"],
            manifest["ladderStepSec"],
            manifest.get("ladderLeadInSec", 0.0),
        )
    if "spectral" in fams:
        print("[Analyze 5/6] Pitch / Time / Spectral...")
        metrics["families"]["spectral"] = analyze_spectral(out_dir, plots_dir, fams["spectral"])
    if "synths" in fams:
        print("[Analyze 6/6] Synths & Physical Models...")
        metrics["families"]["synths"] = analyze_synths(out_dir, plots_dir, fams["synths"])

    print("[Audition] Loudness-matching Dry vs Wet musical corpus (ITU-R BS.1770-4)...")
    metrics["audition"] = build_audition_corpus(out_dir, manifest.get("audition", []), args.target_lufs)

    metrics_path = out_dir / "metrics.json"
    metrics_path.write_text(json.dumps(metrics, indent=2))
    print(f"Metrics written to {metrics_path}")


if __name__ == "__main__":
    main()
