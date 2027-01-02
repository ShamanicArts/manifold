"""Exercise exported VST3 layouts and compare all rendered float32 channels."""
import array
import json
import os
from pathlib import Path
import subprocess
import sys


host = Path(os.environ['CARGO_TARGET_DIR']) / 'debug' / 'w04-host'
before = '--baseline' in sys.argv
rows = []


def render(mode, rate, block, mute=False):
    """Run the actual processor in a fresh process, then collect its planar PCM."""
    command = [str(host), mode, str(rate), str(block)]
    if mute:
        command.append('mute')
    data = json.loads(subprocess.check_output(command))
    pcm = Path(f'{mode}-{rate}-{block}-{str(mute).lower()}.f32')
    samples = pcm.read_bytes()
    pcm.unlink()
    rows.append(data)
    return data, samples


def delta(x, y):
    assert len(x) == len(y)
    if x == y:
        return 0
    return max(abs(a - b) for a, b in zip(array.array('f', x), array.array('f', y)))


def outputs(result):
    return [p['name'] for p in result['ports'] if p['direction']]


for rate in (44100, 48000, 96000):
    # Isolate VST3 bus order and activation before testing the decoder.
    wire, pcm = render('wire', rate, 'uneven')
    muted, _ = render('wire', rate, 'uneven', True)
    assert outputs(wire) == ['Discrete · ' + str(i + 1) for i in range(6)]
    identity = [[0.25 * int(i == j) for j in range(6)] for i in range(6)]
    assert wire['matrix'] == identity
    identity[2][2] = 0.0
    assert muted['matrix'] == identity
    _, large = render('wire', rate, 4096)
    assert pcm == large

    named, reference = render('named', rate, 'uneven')
    assert outputs(named) == ['L', 'R', 'C', 'LFE', 'Ls', 'Rs']
    for source, speaker in enumerate((0, 1, 2, 4, 5)):
        values = named['matrix'][source]
        assert values[speaker] == max(values) and abs(max(values) - 0.1768) < 0.0001
        assert named['lfe'][source]['hz60'] > 0.12
        assert named['lfe'][source]['hz1000'] < 0.0001

    print(rate, 'Hz', flush=True)
    for mode in ('named', 'pairs'):
        for block in ('uneven', 2048, 2049, 4096):
            if block == 'uneven' and mode == 'named':
                continue
            trial, samples = render(mode, rate, block)
            if mode == 'pairs':
                assert outputs(trial) == ['L / R', 'C / LFE', 'Ls / Rs']
            error = delta(samples, reference)
            trial['delta_vs_named_uneven'] = error
            center = trial['matrix'][2][2]
            bass = trial['lfe'][2]['hz60']
            print(f'  {mode} {block} C {center:.6f} LFE {bass:.6f} delta {error}', flush=True)
            if before and block in (2049, 4096):
                assert center == 0 and error > 0.17
            else:
                assert abs(center - 0.1768) < 0.0001 and error < 1e-5

Path('before.json' if before else 'after.json').write_text(json.dumps(rows, indent=2) + '\n')
