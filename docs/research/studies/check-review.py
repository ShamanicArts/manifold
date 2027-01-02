"""Check the research register and optionally replay it against the combined code checkout."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess

STUDIES = Path(__file__).resolve().parent
ATLAS = STUDIES.parent / "capability-atlas"
SNAPSHOT = "0177bc2d6efe83adc082de2ca7da849cee3f9721"


def require(condition, label):
    if not condition:
        raise SystemExit(f"Check failed for {label}")


def rows(path, pattern):
    return [[s.strip() for s in line.split("|")[1:-1]]
            for line in path.read_text().splitlines() if re.match(pattern, line)]


def check_tables():
    original = rows(ATLAS / "decisions.md", r"^\| [A-Z]\d\d ")
    follow = rows(STUDIES.parent / "implementation.md", r"^\| [A-Z]\d\d ")
    cases = {r[0]: (r[2], r[-1]) for r in original}
    require(len(original) == len(cases) == len(follow) == 154, "decision counts")
    require(cases == {r[0]: (r[1], r[-1]) for r in follow}, "IDs, classes and acceptance")
    require(all(len(r) == 5 and r[3] for r in follow), "evidence cells")
    states = Counter(r[2] for r in follow)
    require(states == {"In review": 57, "On main": 38, "Rechecked": 36,
                       "Patch tested": 12, "Study run": 11}, "row dispositions")
    for group, review, main in [("Extend", 37, 6), ("Repair", 4, 31)]:
        require(Counter(r[2] for r in follow if r[1] == group)
                == {"In review": review, "On main": main}, group)
    report = STUDIES / "review.md"
    devices = rows(report, r"^\| 0[1-9] ")
    require({r[0] for r in devices} == {f"{i:02}" for i in range(1, 10)}, "sets")
    names = {r[1] for r in devices}
    ids = rows(STUDIES / "host-ids.md", r"^\| [^|]+ \| `arts\.")
    runs = rows(STUDIES / "host-results.md", r"^\| [^|]+ \| \d+ ")
    require(len(ids) == len(runs) == len(devices) == len(names) == 34, "plug-in counts")
    require(names == {r[0] for r in ids} == {r[0] for r in runs}, "plug-in names")
    require([sum(int(r[i]) for r in runs) for i in (1, 2)] == [279, 88], "recall totals")
    classes = {v.strip("`") for r in ids for v in r[2:]}
    require(len(classes) == 68 and all(re.fullmatch("[a-f0-9]{32}", c) for c in classes),
            "VST3 class IDs")
    recall = json.loads((STUDIES / "recheck/programs.json").read_text())
    updated = recall["devices"]
    require(len(updated) == len(names) and {r["name"] for r in updated} == names,
            "program replay inventory")
    for item in updated:
        original = next(r for r in runs if r[0] == item["name"])
        require((item["controls"], item["programs"]) == tuple(map(int, original[1:3])),
                item["name"] + " unchanged program count")
        require(item["revised_cases"] == item["legacy_saves"] == 9 * item["programs"]
                and item["legacy_control_error"] < 0.002
                and re.fullmatch("[a-f0-9]{64}", item["sha256"]), item["name"] + " replay")
    require([sum(r[key] for r in updated)
             for key in ("original_wrong", "revised_cases", "original_bypass_rejected")]
            == [54, 792, 75], "selector and migration totals")
    require(recall["totals"]["reloads"] == 1584
            and recall["totals"]["max_control_error"] < 0.002, "double load")
    heads = {}
    for row in rows(report, r"^\| \[#\d+\]"):
        number = int(re.search(r"/pull/(\d+)\)", row[0])[1])
        require(number not in heads and row[0].startswith(f"[#{number}]"), f"PR {number}")
        heads[number] = re.search(r"/commit/([0-9a-f]{40})\)", row[2])[1]
    require(set(heads) == set(range(53, 120)), "review snapshot range")
    print("154 decisions, 34 plug-ins, 68 class IDs and 67 implementation rows agree.")
    return heads


def check_checkout(root, heads):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

    require(git("rev-parse", "HEAD") == SNAPSHOT, "combined checkout revision")
    require(not git("status", "--porcelain", "--untracked-files=no"), "tracked changes")
    for head in heads.values():
        git("merge-base", "--is-ancestor", head, SNAPSHOT)

    def replay(probe):
        # Resolve the original probes' ES imports against the separate code checkout.
        source = (ATLAS / (probe + ".mjs")).read_text()
        source = source.replace("../../../packages/", (root / "packages").as_uri() + "/")
        return json.loads(subprocess.check_output(
            ["node", "--input-type=module", "-"], input=source, text=True, cwd=root))

    pack = replay("packs")
    require(len(pack) == 114 and sum(r.get("module") == "non-node" for r in pack) == 1,
            "pack manifests")
    require([sum(r.get(key, 0) for r in pack)
             for key in ("created", "processed", "writes", "readbacks")]
            == [113, 565, 2626, 2626], "factory totals")
    require({r["node"].split("/")[-1] for r in pack if r.get("issues")}
            == {"allpass", "comb", "delay-tap", "phase-vocoder", "loop-capture"},
            "known instance exceptions")
    require(all(issue[0] in ("different", "rejected") for r in pack
                for issue in r.get("issues", [])), "factory diagnostics")
    surface = replay("surface")
    require(Counter(r["path"] for r in surface) ==
            {"audio": 109, "control": 48, "preset": 26, "independent": 20, "boundary": 1},
            "authoring distribution")
    require(all(r["lowered"] and r["rendered"] for r in surface), "fixture construction")
    subprocess.run(["node", STUDIES / "recheck/terminal-peak.mjs"], cwd=root, check=True)
    print("67 review heads are ancestors. R13, R14 and D04 match the combined run.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--code", type=Path, help="clean combined checkout including Git history")
    args = parser.parse_args()
    reviews = check_tables()
    if args.code:
        check_checkout(args.code.resolve(), reviews)
