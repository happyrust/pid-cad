"""Run the twelve generated pairs, seal checks and independent negative controls."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys

import pair193 as audit


HERE = Path(__file__).resolve().parent
FIXTURES = ("piped", "framed", "symbols", "exploded", "loading", "vent")


def run(args):
    root = args.out.resolve()
    root.mkdir(exist_ok=False)
    rows = []
    tools = None
    for explicit in ("false", "true"):
        for name in FIXTURES:
            group = root / f"{name}-{explicit}"
            group.mkdir()
            inputs = []
            for ext in audit.ROUTES:
                src = args.fixtures / f"{name}_{explicit}.{ext}"
                dst = group / f"{name}.{ext}"
                shutil.copyfile(src, dst)
                audit.require(audit.fingerprint(src) == audit.fingerprint(dst), "fixture changed")
                inputs.extend(["--" + ext, dst])
            out = group / "pair"
            proc = subprocess.run([
                sys.executable, "-B", HERE / "pair193.py", "compare", "--public-smoke",
                "--exe", args.exe, "--probe", args.probe, "--seed", args.seed, "--fonts", args.fonts,
                "--plant", "QA01", "--receiver", "TD-0201", "--xml-check", args.xml_check,
                *inputs, "--out", out,
            ], stdout=subprocess.PIPE, timeout=2400)
            seal = re.search(rb"manifest SHA-256: ([0-9a-f]{64})", proc.stdout)
            audit.require(proc.returncode in (0, 3) and seal, f"{group.name} incomplete")
            digest = seal[1].decode("ascii")
            audit.check_seal(out, digest)
            report = audit.readjson((out / "report.json").read_bytes())
            diff = report["differences"]
            routes = report["routes"]
            audit.require(report["public_smoke"] and report["drawing"] == name, "unexpected case")
            audit.require(report["xml_spec_checked_files"] == 4, "incomplete XML audit")
            audit.require(not diff["render"]["warnings"], "unverified rendering")
            audit.require(proc.returncode == (3 if diff["different_or_unverified"] else 0), "wrong status")
            batch = {k: v for k, v in report["inputs_sha256"].items() if k not in audit.ROUTES}
            if tools is None:
                tools = batch
            audit.require(batch == tools, "tools or resources changed between fixtures")
            row = {
                "fixture": group.name, "manifest_sha256": digest,
                "bindings": [routes[r]["binary"]["links"] for r in audit.ROUTES],
                "lines": [sum(g[2] == "LINE" for g in routes[r]["binary"]["geometry"]) for r in audit.ROUTES],
                "xml_checked": report["xml_spec_checked_files"],
                "xml_equal": not set(diff["artifacts_changed"]) & {"_Data.xml", "_Meta.xml"},
                "pid_bytes": diff["pid_container"]["state"],
                "render_changed_px": diff["render"].get("pixels_changed"),
                "differences": diff["different_or_unverified"],
            }
            print(audit.compact(row), flush=True)
            rows.append(row)
    controls = subprocess.check_output([
        sys.executable, "-B", HERE / "test_pair193.py", root / "piped-false/pair",
        root / "framed-false/pair", args.probe,
    ], timeout=1200)
    negative = audit.readjson(controls)
    audit.require(len(set(negative["cases"])) == negative["negative_cases_rejected"] == 22,
                  "missing or duplicate negative controls")
    for row in rows:
        audit.check_seal(root / row["fixture"] / "pair", row["manifest_sha256"])
    audit.dump(root / "results.json", {
        "public_smoke": True, "runs": rows, "negative": negative,
        "tools": tools,
    })
    print("PUBLIC ONLY", len(rows), "pairs,", len(negative["cases"]), "controls")
    return 3 if any(row["differences"] for row in rows) else 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("fixtures", "exe", "probe", "seed", "fonts", "out"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--xml-check", type=Path, default=HERE.parents[2] / "scripts/sppid/xml_spec_check.py")
    try:
        sys.exit(run(parser.parse_args()))
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print("BLOCKED:", error, file=sys.stderr)
        sys.exit(2)
