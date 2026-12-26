"""Match the pair.py renders with a fixed gain per file and verify encoded FLACs."""
import array
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import subprocess
import sys


def ff(filename, *out):
    raw = ["-f", "f32le", "-ar", "48000", "-ac", "2"] if filename.suffix == ".raw" else []
    return subprocess.check_output(["ffmpeg", "-nostdin", "-v", "error", "-y",
                                    *raw, "-i", filename, *out])


fade = "afade=t=out:st=4.8:d=0.2"
target = -25


def measure(path):
    chain = "ebur128=metadata=1:peak=true,ametadata=print:file=-"
    if path.suffix == ".raw":
        chain = fade + "," + chain
    text = ff(path, "-af", chain, "-f", "null", "-").decode()
    def get(key):
        return float(re.findall("lavfi.r128." + key + r"=(.+)", text)[-1])
    return get("I"), get("true_peak")


def decode(file):
    out = array.array("f", ff(file, "-f", "f32le", "pipe:1"))
    if sys.byteorder != "little":
        out.byteswap()
    assert len(out) == 2 * 5 * 48000
    return out


result = {}
for name in ("Filament", "Belfry", "Ternion", "Kiln", "Lilt", "Parallax"):
    pair = {}
    audio = []
    for side in "AB":
        source = Path(f"{name}-{side}.raw")
        dest = source.with_suffix(".flac")
        first, pk = measure(source)
        gain = target - first
        for _ in range(4):
            assert pk * 10**(gain/20) < 0.85
            ff(source, "-af", f"{fade},volume={gain:.6f}dB:precision=double",
               "-sample_fmt", "s16", "-c:a", "flac", "-compression_level", "8", dest)
            final, peak = measure(dest)
            if abs(final - target) <= 0.01:
                break
            gain += target - final
        assert abs(final - target) <= 0.01 and peak < 0.85
        audio.append(decode(dest))
        pair[side] = dict(initial=first, gain=round(gain,6), lufs=final, peak=peak,
                          sha256=sha256(dest.read_bytes()).hexdigest())
    pair["difference"] = round(math.sqrt(sum((a-b)**2 for a,b in zip(*audio)) / len(audio[0])), 7)
    assert pair["difference"] > 0.001
    print(name, pair["A"]["lufs"], pair["B"]["lufs"], pair["difference"])
    result[name] = pair
Path("pairs.json").write_text(json.dumps(result, indent=2) + "\n")
