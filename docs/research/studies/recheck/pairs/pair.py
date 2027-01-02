"""Run in a new directory with pair.rs. Pass the unpacked nine-set parent folder."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys

sets = {"Filament": "01", "Belfry": "01", "Ternion": "01", "Kiln": "06",
        "Lilt": "08", "Parallax": "09"}
base = Path(sys.argv[1]).resolve()
# The exported test host uses the actual VST3 factory, unmodified.
host = base / "Manifold-Studies-09/Host"
src = (host / "src/main.rs").read_text()
assert hashlib.sha256(src.encode()).hexdigest() == "8f33049e42330dbb21c52f3225d77560952ef5e661e1c7c84bf46548c48a5af4"
for name in ("Cargo.toml", "Cargo.lock", "LICENSE"):
    shutil.copy(host / name, name)
Path("src").mkdir(exist_ok=True)
shutil.copy(host / "src/host.rs", "src/host.rs")
key = "        let controller_id = x.controller_id;"
assert src.count(key) == 1
src = src.replace(key, Path("pair.rs").read_text() + "\n" + key)
Path("src/main.rs").write_text(src)
subprocess.run(["cargo", "build", "--locked"], check=True)
for name, serial in sets.items():
    folder = base / ("Manifold-Studies-" + serial) / "Plugins" / (name + ".vst3")
    assert folder.is_dir(), folder
    subprocess.run(["target/debug/manifold-host-smoke", folder, "--rate=48000"],
                   check=True, env={**os.environ, "PAIR": name})

if len(sys.argv) > 2:
    revised = Path(sys.argv[2]).resolve()
    Path("revised").mkdir(exist_ok=True)
    for name in ("Belfry", "Lilt"):
        folder = revised / (name + ".vst3")
        assert folder.is_dir(), folder
        subprocess.run([Path("target/debug/manifold-host-smoke").resolve(), folder, "--rate=48000"],
                       check=True, cwd="revised", env={**os.environ, "PAIR": name})
