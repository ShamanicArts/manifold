"""Run the same atlas probes against a trusted local Git commit, without checking it out.

From the research checkout with Node 24, Python 3, rustc, Cargo registry cache and git:
  python3 docs/research/capability-atlas/replay.py a4fb43f8 /tmp/atlas-release
  python3 docs/research/capability-atlas/replay.py 44a4c69 /tmp/atlas-candidate --browser --native
The output directory must not exist. Scripts deliberately exercise and print failures
of product behaviour. A successful invocation of a probe does not imply conformance.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

base = "a4fb43f8a12717906d6989b78d689845373996e7"
folder = Path(__file__).resolve().parent
root = folder.parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("revision")
parser.add_argument("output",type=Path)
parser.add_argument("--browser",action="store_true",help="use the research checkout's Playwright and matching Chromium")
parser.add_argument("--native",action="store_true",help="include locked Cargo integration probes and offline release-mode harness builds")
args = parser.parse_args()
dest = args.output.resolve()

def git(*argv):
    return subprocess.check_output(["git",*argv],cwd=root)

revision = git("rev-parse","--verify","--end-of-options",args.revision+"^{commit}").decode().strip()
dest.mkdir(parents=True,exist_ok=False)
report = {"tested":revision,"harness":git("rev-parse","HEAD").decode().strip(),"probes":{}}
def invoke(name,cmd,cwd,inputs=(),env=None):
    output = dest / (name+".out")
    stderr = dest / (name+".err")
    with output.open("wb") as stdout, stderr.open("wb") as errors:
        run=subprocess.run(cmd,cwd=cwd,stdout=stdout,stderr=errors,env=env)
    report["probes"][name] = {"exit":run.returncode,"sha256":hashlib.sha256(output.read_bytes()).hexdigest(),
        "inputs":{f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in inputs}}
    print(name,run.returncode,flush=True)
    (dest/"report.json").write_text(json.dumps(report,indent=2)+"\n")
    return run.returncode==0

def adapt_script(name,source,work):
    # Keep the released scripts pinned. Substitute only the archived revision in copies.
    code=source.read_text()
    old="revision="+base
    if code.count(old)!=1:
        raise RuntimeError("Unexpected pin in "+source.name)
    code=code.replace(old,"revision="+revision)
    if name=="performance":
        node=":crates/manifold-node/src/lib.rs"
        fragment=git("show",base+node).splitlines()[136:230]
        actual=git("show",revision+node).splitlines()
        bounds=[i for i in range(len(actual)) if actual[i:i+len(fragment)]==fragment]
        if len(bounds)!=1:
            raise RuntimeError("Transport definition changed. Review this fixture before replay.")
        code=code.replace("137,230p",f"{bounds[0]+1},{bounds[0]+len(fragment)}p")
    path=work/source.name
    path.write_text(code)
    return path

def standalone(name,src,work,tree):
    path=work/name
    if invoke(name+"-build",["rustc","--edition=2024","-O",str(src),"-o",str(path)],tree,[src]):
        invoke(name,[str(path)],tree)

with tempfile.TemporaryDirectory(prefix="manifold-replay-") as td:
    work=Path(td)
    tree=work/"snapshot"
    tree.mkdir()
    archive=work/"source.tar"
    subprocess.run(["git","archive","-o",str(archive),revision,"crates","Cargo.toml","Cargo.lock","projects","packages/manifold"],check=True,cwd=root)
    subprocess.run(["tar","-xf",str(archive)],check=True,cwd=tree)
    packet=tree/"docs/research/capability-atlas"
    packet.mkdir(parents=True)
    has_routes=(tree/"crates/manifold-core/src/graph/modulation.rs").is_file()
    for command in ["rustc","cargo","node"]:
        invoke(command,[command,"--version"],tree)
    for name in ["meter","field","decay","ears","synth-probe"]:
        src=(tree if name=="synth-probe" else packet)/(name+".rs")
        shutil.copyfile(folder/src.name,src)
        standalone(name,src,work,tree)
    for name in ["inventory","surface","packs","telemetry","analysis-probe","spectral-probe","hardware-probe","learning-probe"]+(["routes"] if has_routes else []):
        src=packet/(name+".mjs")
        shutil.copyfile(folder/src.name,src)
        invoke(name,["node",str(src)],tree,[src])
    if has_routes and args.browser:
        src=folder/"browser-probe.mjs"
        invoke("browser",["node",str(src)],root,[src],dict(os.environ,ATLAS_ROOT=str(tree)))
    if args.native:
        crate=work/"fixtures"
        (crate/"src/bin").mkdir(parents=True)
        deps=["manifold-core","manifold-node","manifold-pack-fx","manifold-pack-synth"]
        manifest=['[package]','name = "atlas-replay"','version = "0.1.0"','edition = "2024"','[dependencies]']
        for dep in deps:
            features=", default-features = false" if "-pack-" in dep else ""
            manifest.append(f'{dep} = {{ path = "../snapshot/crates/{dep}"{features} }}')
        (crate/"Cargo.toml").write_text("\n".join(manifest)+"\n")
        for name in ["circuit","physical"]+(["stereo"] if has_routes else []):
            src=folder/(name+"-probe.rs")
            shutil.copyfile(src,crate/"src/bin"/(name+".rs"))
            invoke(name,["cargo","run","--release","--offline","--bin",name],crate,[src])
    for name in ["performance"]+(["composition","host"] if args.native else []):
        path=adapt_script(name,folder/(name+"-probes.sh"),work)
        invoke(name,["sh",str(path)],root,[path])
failures=[name for name,p in report["probes"].items() if p["exit"]]
if failures:
    raise SystemExit("Inspect logs for "+", ".join(failures))
