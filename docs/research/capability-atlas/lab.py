"""Replay supplementary cases at F, G and H. From the research checkout run
  npm ci --prefix packages/manifold --ignore-scripts
  python3 docs/research/capability-atlas/lab.py > /tmp/manifold-lab.json
Requires Git with all three Git objects, tar, Node 24, Rust 1.99.1 and a populated Cargo
registry cache for the locked graph. Runs against disposable archives, offline.
Exit 0 means the probes ran. A measurement can still expose a product problem.
"""
from pathlib import Path
import argparse
import hashlib
import json
import os
import subprocess
import tempfile

here = Path(__file__).resolve().parent
root = here.parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--checkpoint", choices=["F","G","H"], default="F")
args = parser.parse_args()
revision = {"F":"a1fb05911a9045396d9eed15ac13f086281a6d28",
            "H":"fa690a95f720b4ce5bdb41b4105da676d93f9667",
            "G":"b699b01432f8dc74bb2249a2bbb22853bfd8e859"}[args.checkpoint]
record = {"revision": revision, "platform": os.uname().sysname + " " + os.uname().machine,
          "tools": {}, "resources": {}, "measurements": {}}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def capture(name, command, cwd, source):
    data = subprocess.check_output(command, cwd=cwd)
    record["measurements"][name] = {
        "input": source.name,
        "input_sha256": digest(source.read_bytes()),
        "stdout_sha256": digest(data),
        "lines": data.decode("utf-8").splitlines(),
    }


for tool in ["node", "rustc", "cargo"]:
    record["tools"][tool] = subprocess.check_output([tool, "--version"], text=True).strip()
if not (root / "packages/manifold/node_modules/acorn").is_dir():
    raise SystemExit("Install the locked packages/manifold dependencies first (see lab.py).")
if "revision=a1fb05911a9045396d9eed15ac13f086281a6d28" not in (here / "sync-probe.sh").read_text():
    raise SystemExit("Review clock fixture revision.")

with tempfile.TemporaryDirectory(prefix="manifold-lab-") as temp:
    tree = Path(temp)
    archive = tree / "tree.tar"
    subprocess.run(["git", "archive", "-o", str(archive), revision, "Cargo.toml",
                    "Cargo.lock", "crates", "packages/manifold", "projects"],
                   check=True, cwd=root)
    subprocess.run(["tar", "-xf", str(archive)], cwd=tree, check=True)
    runtime = tree / "packages/manifold/runtime"
    for f in sorted(runtime.rglob("*.wasm")):
        record["resources"][str(f.relative_to(runtime))] = digest(f.read_bytes())
    for name in ("logic", "organ", "vocoder"):
        source = here / (name + "-probe.mjs")
        args = [str(tree)] if name == "organ" else []
        capture(name, ["node", str(source), *args], tree, source)
    example = tree / "crates/manifold-core/examples/atlas_logic.rs"
    example.parent.mkdir(exist_ok=True)
    source = here / "logic-probe.rs"
    example.write_bytes(source.read_bytes())
    capture("gesture", ["cargo", "run", "--release", "--locked", "--offline", "--quiet",
                        "--no-default-features", "-p", "manifold-core",
                        "--example", "atlas_logic"], tree, source)
    source = here / "sync-probe.sh"
    script = tree / source.name
    script.write_text(source.read_text().replace(
        "revision=a1fb05911a9045396d9eed15ac13f086281a6d28", "revision=" + revision))
    capture("sync", ["sh", str(script)], root, script)
print(json.dumps(record, indent=2, ensure_ascii=False))
