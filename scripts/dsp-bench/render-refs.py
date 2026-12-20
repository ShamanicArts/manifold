#!/usr/bin/env python3
"""
Optional external VST3 reference plugin renderer for head-to-head comparison.
Only invoked when --ref-plugins <dir> is explicitly passed to run.mjs.
Runs outside Manifold's dependency tree via `uv run --with pedalboard,soundfile,numpy`.
"""

import argparse
import json
import shutil
import subprocess
import time
from pathlib import Path

import numpy as np
import soundfile as sf
from pedalboard import load_plugin


def run_vst3(plugin, audio: np.ndarray, sr: int):
    """Run stereo (N, 2) float32 audio through a Pedalboard VST3 plugin."""
    plugin.reset()
    inp = np.ascontiguousarray(audio.T, dtype=np.float32)  # (2, N)
    t0 = time.perf_counter()
    out = plugin(inp, sr)
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    out_st = np.ascontiguousarray(out.T, dtype=np.float32)
    audio_sec = len(audio) / sr
    cpu_rt = (elapsed_ms / 1000.0) / max(audio_sec, 1e-6) * 100.0
    return out_st, cpu_rt


def set_if_present(plugin, candidates):
    """Safely set plugin parameters by trying known parameter names."""
    params = set(plugin.parameters.keys())
    for names, val in candidates:
        for name in names:
            if name in params:
                try:
                    setattr(plugin, name, val)
                except Exception:
                    pass
                break


def main():
    parser = argparse.ArgumentParser(description="Render optional VST3 reference baselines.")
    parser.add_argument("--out", required=True)
    parser.add_argument("--ref-plugins", required=True)
    args = parser.parse_args()

    out_dir = Path(args.out)
    raw_dir = out_dir / "raw"
    ref_dir = Path(args.ref_plugins)
    manifest_path = out_dir / "render-manifest.json"
    manifest = json.loads(manifest_path.read_text())
    sr = int(manifest["sampleRate"])

    def load_stim(rel):
        d, s = sf.read(str(out_dir / rel), dtype="float32", always_2d=True)
        assert s == sr
        return d

    def save_wav(rel, data):
        p = raw_dir / f"{rel}.wav"
        p.parent.mkdir(parents=True, exist_ok=True)
        sf.write(str(p), data, sr, subtype="FLOAT")
        return f"raw/{rel}.wav"

    def find_vst3(name: str):
        for cand in (ref_dir / name, ref_dir / "vst3" / name):
            if cand.exists():
                return cand
        return None

    # 1) CHOWTapeModel.vst3 -> Family 1 Nonlinear reference
    chow_path = find_vst3("CHOWTapeModel.vst3")
    if chow_path is not None and "nonlinear" in manifest.get("families", {}):
        print(f"[Ref VST3] Loading {chow_path.name}...")
        try:
            chow = load_plugin(str(chow_path))
            # Enable hysteresis saturation with musical drive, oversampling 4x default
            set_if_present(chow, [
                (["tape_drive", "drive"], 0.72),
                (["tape_saturation", "saturation"], 0.65),
                (["tape_bias", "bias"], 0.5),
                (["tape_bypass", "hysteresis_bypass"], False),
                (["bypass"], False),
            ])
            sweep_in = load_stim("raw/ref/stim_sweep.wav")
            # Build 1k, smpte, ccif directly from the same equations so we match exactly
            t_1k = np.arange(int(1.5 * sr)) / sr
            s_1k = (0.5 * np.sin(2 * np.pi * 1000 * t_1k)).astype(np.float32)
            s_1k = np.column_stack([s_1k, s_1k])
            t_2s = np.arange(int(2.0 * sr)) / sr
            s_smpte = (0.56 * np.sin(2 * np.pi * 60 * t_2s) + 0.14 * np.sin(2 * np.pi * 7000 * t_2s)).astype(np.float32)
            s_smpte = np.column_stack([s_smpte, s_smpte])
            s_ccif = (0.35 * (np.sin(2 * np.pi * 19000 * t_2s) + np.sin(2 * np.pi * 20000 * t_2s))).astype(np.float32)
            s_ccif = np.column_stack([s_ccif, s_ccif])

            sw_out, sw_cpu = run_vst3(chow, sweep_in, sr)
            s1_out, _ = run_vst3(chow, s_1k, sr)
            sm_out, _ = run_vst3(chow, s_smpte, sr)
            cc_out, _ = run_vst3(chow, s_ccif, sr)

            manifest["families"]["nonlinear"].append({
                "key": "ref_chow_tape",
                "label": "REF: CHOWTapeModel.vst3 (Hysteresis)",
                "sweep": {"wav": save_wav("f1/ref_chow_tape_sweep", sw_out), "perf": {"cpuPctOfRealtime": sw_cpu}},
                "sine": {"wav": save_wav("f1/ref_chow_tape_1k", s1_out), "perf": {"cpuPctOfRealtime": sw_cpu}},
                "smpte": {"wav": save_wav("f1/ref_chow_tape_smpte", sm_out), "perf": {"cpuPctOfRealtime": sw_cpu}},
                "ccif": {"wav": save_wav("f1/ref_chow_tape_ccif", cc_out), "perf": {"cpuPctOfRealtime": sw_cpu}},
            })

            chords_in = load_stim("raw/ref/dry_chords.wav")
            ch_out, _ = run_vst3(chow, chords_in, sr)
            manifest["audition"].append({
                "family": "nonlinear",
                "key": "f1_ref_chow_tape_chords",
                "label": "REF: CHOWTapeModel.vst3 (Poly Chords)",
                "dryRef": "raw/ref/dry_chords.wav",
                "wetRaw": save_wav("aud/f1_ref_chow_tape_chords", ch_out),
                "stimulus": "chords",
            })
        except Exception as exc:
            print(f"[Ref VST3] CHOWTapeModel skipped: {exc}")

    # 2) DragonflyHallReverb.vst3 & DragonflyPlateReverb.vst3 -> Family 2 Reverb reference
    if "reverb" in manifest.get("families", {}):
        imp = np.zeros((int(3.5 * sr), 2), dtype=np.float32)
        imp[64, :] = 0.9
        brk_in = load_stim("raw/ref/dry_break.wav")
        chords_in = load_stim("raw/ref/dry_chords.wav")

        for fname, key, lbl in [
            ("DragonflyHallReverb.vst3", "ref_dragonfly_hall", "REF: DragonflyHallReverb.vst3"),
            ("DragonflyPlateReverb.vst3", "ref_dragonfly_plate", "REF: DragonflyPlateReverb.vst3"),
        ]:
            p = find_vst3(fname)
            if p is None:
                continue
            print(f"[Ref VST3] Loading {fname}...")
            try:
                plug = load_plugin(str(p))
                # 100% wet for IR measurement
                set_if_present(plug, [
                    (["dry_level", "dry"], 0.0),
                    (["early_level", "early"], 20.0),
                    (["late_level", "wet_level", "wet"], 80.0),
                    (["decay"], 2.8),
                ])
                ir_out, ir_cpu = run_vst3(plug, imp, sr)
                manifest["families"]["reverb"].append({
                    "key": key,
                    "label": lbl,
                    "ir": {"wav": save_wav(f"f2/{key}_ir", ir_out), "perf": {"cpuPctOfRealtime": ir_cpu}},
                })

                # Musical mix (~35% wet) for fair ear-check
                set_if_present(plug, [
                    (["dry_level", "dry"], 80.0),
                    (["early_level", "early"], 15.0),
                    (["late_level", "wet_level", "wet"], 35.0),
                ])
                brk_out, _ = run_vst3(plug, brk_in, sr)
                ch_out, _ = run_vst3(plug, chords_in, sr)
                manifest["audition"].append({
                    "family": "reverb",
                    "key": f"f2_{key}_break",
                    "label": f"{lbl} (Drum Break)",
                    "dryRef": "raw/ref/dry_break.wav",
                    "wetRaw": save_wav(f"aud/f2_{key}_break", brk_out),
                    "stimulus": "break",
                })
                manifest["audition"].append({
                    "family": "reverb",
                    "key": f"f2_{key}_chords",
                    "label": f"{lbl} (Poly Chords)",
                    "dryRef": "raw/ref/dry_chords.wav",
                    "wetRaw": save_wav(f"aud/f2_{key}_chords", ch_out),
                    "stimulus": "chords",
                })
            except Exception as exc:
                print(f"[Ref VST3] {fname} skipped: {exc}")

    # 3) Rubber Band R3 CLI (if installed on host) -> Family 5 Pitch/Spectral reference
    rb_bin = shutil.which("rubberband-r3") or shutil.which("rubberband")
    if rb_bin is not None and "spectral" in manifest.get("families", {}):
        print(f"[Ref CLI] Running {Path(rb_bin).name} for Family 5 Pitch reference...")
        try:
            def run_rb(in_rel: str, out_rel: str, semitones: float, formant: bool = False):
                in_p = out_dir / in_rel
                out_p = raw_dir / f"{out_rel}.wav"
                out_p.parent.mkdir(parents=True, exist_ok=True)
                cmd = [rb_bin, "-q", "-p", str(semitones)]
                if formant:
                    cmd.append("-F")
                cmd += [str(in_p), str(out_p)]
                t0 = time.perf_counter()
                subprocess.run(cmd, check=True)
                elapsed_ms = (time.perf_counter() - t0) * 1000.0
                d, s = sf.read(str(out_p), dtype="float32", always_2d=True)
                cpu_rt = (elapsed_ms / 1000.0) / max(len(d) / s, 1e-6) * 100.0
                return f"raw/{out_rel}.wav", cpu_rt

            nc_w, nc_cpu = run_rb("raw/ref/dry_chords.wav", "f5/ref_rb_r3_neutral_chords", 0)
            nb_w, _ = run_rb("raw/ref/dry_break.wav", "f5/ref_rb_r3_neutral_break", 0)
            uc_w, uc_cpu = run_rb("raw/ref/dry_chords.wav", "f5/ref_rb_r3_up7_chords", 7)
            ub_w, _ = run_rb("raw/ref/dry_break.wav", "f5/ref_rb_r3_up7_break", 7)
            uv_w, _ = run_rb("raw/ref/dry_vowel.wav", "f5/ref_rb_r3_up7_vowel", 7, formant=True)
            dv_w, _ = run_rb("raw/ref/dry_vowel.wav", "f5/ref_rb_r3_dn12_vowel", -12, formant=True)

            manifest["families"]["spectral"]["pitchProcessors"].append({
                "key": "ref_rubberband_r3",
                "label": "REF: Rubber Band R3 (Studio Pitch)",
                "neutralChords": {"wav": nc_w, "perf": {"cpuPctOfRealtime": nc_cpu}},
                "neutralBreak": {"wav": nb_w, "perf": {"cpuPctOfRealtime": nc_cpu}},
                "up7Chords": {"wav": uc_w, "perf": {"cpuPctOfRealtime": uc_cpu}},
                "up7Break": {"wav": ub_w, "perf": {"cpuPctOfRealtime": uc_cpu}},
                "up7Vowel": {"wav": uv_w, "perf": {"cpuPctOfRealtime": uc_cpu}},
                "dn12Vowel": {"wav": dv_w, "perf": {"cpuPctOfRealtime": uc_cpu}},
            })
            manifest["audition"].append({
                "family": "spectral",
                "key": "f5_ref_rb_r3_chords",
                "label": "REF: Rubber Band R3 (+7 st Chords)",
                "dryRef": "raw/ref/dry_chords.wav",
                "wetRaw": uc_w,
                "stimulus": "chords",
            })
            manifest["audition"].append({
                "family": "spectral",
                "key": "f5_ref_rb_r3_break",
                "label": "REF: Rubber Band R3 (+7 st Break)",
                "dryRef": "raw/ref/dry_break.wav",
                "wetRaw": ub_w,
                "stimulus": "break",
            })
            manifest["audition"].append({
                "family": "spectral",
                "key": "f5_ref_rb_r3_vowel",
                "label": "REF: Rubber Band R3 (+7 st Vowel, -F)",
                "dryRef": "raw/ref/dry_vowel.wav",
                "wetRaw": uv_w,
                "stimulus": "vowel",
            })
        except Exception as exc:
            print(f"[Ref CLI] Rubber Band skipped: {exc}")

    manifest_path.write_text(json.dumps(manifest, indent=2))
    print("[Ref VST3] Updated render-manifest.json with reference baselines.")


if __name__ == "__main__":
    main()
