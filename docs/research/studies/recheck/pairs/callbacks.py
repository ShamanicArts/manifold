"""Compare interleaved little-endian stereo host renders before loudness matching."""
import array
import hashlib
import json
import math
from pathlib import Path
import sys


def summarize(path):
    def read(ext):
        data = array.array('f', path.with_suffix(ext).read_bytes())
        if sys.byteorder != 'little':
            data.byteswap()
        assert len(data) == 480000 and all(map(math.isfinite, data))
        return data

    uneven = read('.raw')
    fixed = read('.fixed')
    values = [abs(a-b) for a, b in zip(uneven, fixed)]
    return {
        'peak': max(values),
        'rms': math.sqrt(math.fsum(v*v for v in values) / len(values)),
        'max_frame': values.index(max(values)) // 2 if max(values) else None,
        'uneven_sha256': hashlib.sha256(path.with_suffix('.raw').read_bytes()).hexdigest(),
        'fixed_sha256': hashlib.sha256(path.with_suffix('.fixed').read_bytes()).hexdigest(),
    }


if __name__ == '__main__':
    old, new = map(Path, sys.argv[1:])
    result = {}
    for name in ['Belfry', 'Lilt']:
        for side in 'AB':
            case = name+'-'+side
            a, b = summarize(old/case), summarize(new/case)
            if case == 'Lilt-A':
                assert a['peak'] == b['peak'] == 0
                assert a['uneven_sha256'] == b['uneven_sha256']
            else:
                assert b['peak'] < 1.2e-5 and b['peak'] < 0.005*a['peak']
                assert b['rms'] < 0.005*a['rms']
            result[case] = dict(original=a, revision=b)
    print(json.dumps(result, indent=2))
