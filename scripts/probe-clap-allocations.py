#!/usr/bin/env python3
"""Launch the CLAP allocation fixture in fresh processes and count alloc/free pairs.

    python3 scripts/probe-clap-allocations.py --runs 90
    python3 scripts/probe-clap-allocations.py --release --runs 90 --mode suite

The default runs the render test alone. Use serial or suite to include the
allocator calibration under one or the default number of libtest threads.
Only the serial graph and mock plug-in are covered. Process totals include
unrelated threads. The test itself enforces both render and callback budgets.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = "hosted_plugin_node_process_inside_execution_plan_is_zero_alloc"
MODES = {
    "fixture": ["--exact", FIXTURE],
    "serial": ["--test-threads=1"],
    "suite": [],
}
REPORT = re.compile(
    r"alloc/free process=(\d+/\d+) caller=(\d+/\d+) callback=(\d+/\d+) calls=(\d+)"
)


def build(release):
    command = [
        "cargo", "test", "-p", "manifold-host-clap", "--test", "clap_zero_alloc",
        "--no-run", "--message-format=json-render-diagnostics",
    ]
    if release:
        command.append("--release")
    result = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True)
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if (event.get("reason") == "compiler-artifact"
                and event["target"]["name"] == "clap_zero_alloc"
                and event.get("executable")):
            return event["executable"]
    raise SystemExit("Cargo did not report a clap_zero_alloc test binary")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--runs", type=int, default=30)
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--mode", choices=MODES, default="fixture")
    args = parser.parse_args()
    if args.runs <= 0:
        parser.error("--runs must be positive")
    binary = build(args.release)
    totals = {key: Counter() for key in ("process", "caller", "callback", "calls")}
    for run in range(args.runs):
        result = subprocess.run(
            [binary, "--nocapture", *MODES[args.mode]], cwd=ROOT, capture_output=True, text=True
        )
        reports = REPORT.findall(result.stderr)
        if result.returncode or len(reports) != 1:
            raise SystemExit(f"Failed run {run + 1}\n{result.stdout}{result.stderr}")
        for counts, value in zip(totals.values(), reports[0]):
            counts[value] += 1
    print(json.dumps({"runs": args.runs, "mode": args.mode, "release": args.release, **totals}))


if __name__ == "__main__":
    main()
