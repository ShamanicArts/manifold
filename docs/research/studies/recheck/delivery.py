"""Compare the Manifold limiter with independent reconstructions of delivered PCM."""
import array
import math
import pathlib
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
FX = pathlib.Path("crates/manifold-pack-fx/src")
MODES = ["sample", "wet", "soft", "boost", "half", "dry", "toggle"]
CASES = [f"{shape}/{mode}" for shape in ("12000_4", "impulse", "reverse") for mode in MODES]
CASES += [f"{hz}_{phase}/wet" for hz in (19200, 21600, 22800)
          for phase in range(16)]


def convert(pcm, src, dst, kernel):
    return subprocess.run([
        "ffmpeg", "-nostdin", "-v", "error", "-f", "f32le", "-ar", str(src),
        "-ac", "1", "-i", "pipe:0", "-af", f"aresample={dst}:{kernel}",
        "-f", "f32le", "pipe:1"
    ], input=pcm, stdout=subprocess.PIPE, check=True).stdout


def measure(pcm, rate, full=False):
    samples = array.array("f", pcm)
    if sys.byteorder != "little":
        samples.byteswap()
    n = rate // 5
    assert len(samples) == len(CASES) * n
    values = []
    for i, case in enumerate(CASES):
        # Exclude ramps for tones. Include the entire transient and ringing for pulses.
        trim = n // 4 if "_" in case and not full else 0
        data = samples[n*i+trim:n*(i+1)-trim]
        peak = max(map(abs, data))
        assert math.isfinite(peak) and peak > 0
        values.append(20.0 * math.log10(peak))
    return values


def full_peaks(pcm, rate, kernels):
    scans = [measure(pcm, rate, full=True)]
    for kernel in kernels:
        up = convert(pcm, rate, rate * 16, kernel)
        scans.append(measure(up, rate * 16, full=True))
    return [max(row) for row in zip(*scans, strict=True)]


def trim_and_check(pcm, rate, kernels, target=-1.0):
    # Each fixture represents one finished file. Use one linked gain per file.
    import struct
    before = full_peaks(pcm, rate, kernels)
    trim = [min(0.0, target - peak) for peak in before]
    scaled = bytearray()
    block = struct.Struct(f"<{rate // 5}f")
    for values, change in zip(block.iter_unpack(pcm), trim, strict=True):
        gain = 10.0 ** (change / 20.0)
        scaled.extend(block.pack(*(x * gain for x in values)))
    after = full_peaks(scaled, rate, kernels)
    assert max(after) <= target + 0.0001, max(after)
    return [before, trim, after]


def main():
    with tempfile.TemporaryDirectory() as directory:
        root = pathlib.Path(directory)
        for name in ("limiter.rs", "tail.rs"):
            shutil.copy(FX / name, root)
        for name in ("dsp_math.rs", "simd.rs"):
            shutil.copy(pathlib.Path("crates/manifold-node/src") / name, root)
        shutil.copy(HERE / "delivery.rs", root)
        subprocess.run(["rustc", "--edition", "2024", "-O", "delivery.rs"],
                       cwd=root, check=True)
        raw = subprocess.check_output([root / "delivery", *CASES])
    soxr = "resampler=soxr:precision=28"
    swr = "resampler=swr:filter_size=128:cutoff=0.995"
    delivered = convert(raw, 48000, 44100, soxr)
    columns = []
    for pcm, rate in ((raw, 48000), (delivered, 44100)):
        columns.append(measure(pcm, rate))
        for kernel in (soxr, swr):
            columns.append(measure(convert(pcm, rate, rate * 16, kernel), rate * 16))
    columns.extend(trim_and_check(delivered, 44100, (soxr, swr)))
    print("case,sample48,soxr48,swr48,sample44,soxr44,swr44,full44,trim,checked44")
    for row in zip(CASES, *columns, strict=True):
        print(row[0], *(f"{v:.5f}" for v in row[1:]), sep=",")


if __name__ == "__main__":
    main()
