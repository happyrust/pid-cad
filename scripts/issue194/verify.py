"""Run the isolated #206 matrix and the five-variant synthetic regression."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import xml.etree.ElementTree as ET

from run_paths import check_run

REPO = Path(__file__).resolve().parents[2]
KIT = REPO / "docs/handoff/issue-194"


def sha(p):
    with p.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("exe", "baseline", "reader", "out"):
        parser.add_argument("--" + key, required=True, type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    check_run(parser, out, REPO)
    if out.is_relative_to(REPO):
        parser.error("output must be outside the checkout")
    files = {k: getattr(args, k).resolve(strict=True) for k in ("exe", "baseline", "reader")}
    hashes = {k: sha(f) for k, f in files.items()}
    if len(set(hashes.values())) != 3:
        parser.error("use three different binaries")
    out.mkdir(parents=True)
    matrix = out / "matrix"
    matrix.mkdir()
    extra = out / "guards"
    extra.mkdir()
    env = dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1",
               QA194_EXE=str(files["exe"]), QA194_READER=str(files["reader"]))
    env.pop("PYTHONOPTIMIZE", None)
    env.pop("OCS_PID_SYMBOLS", None)
    env.pop("PYTEST_ADDOPTS", None)
    env["PYTEST_DISABLE_PLUGIN_AUTOLOAD"] = "1"
    assets = list((REPO / "assets").glob("pid-*.json"))
    before = {p.name: sha(p) for p in assets}
    result = dict(binaries=hashes, native_asset=False, passed=False, stages={})
    receipt = out / "receipt.json"

    def record():
        receipt.write_text(json.dumps(result, indent=2), encoding="utf8")

    def run(name, *cmd):
        log = out / (name + ".log")
        with log.open("wb") as stream:
            proc = subprocess.run([sys.executable, "-B", *cmd], env=env, cwd=REPO,
                                  stdout=stream, stderr=subprocess.STDOUT, timeout=1200)
        result["stages"][name] = {"exit": proc.returncode, "log_sha256": sha(log)}
        record()
        if proc.returncode:
            raise SystemExit(f"{name} failed, see {log}")
        print(name, "passed", flush=True)

    record()
    run("catalog", KIT / "globe/catalog194.py", "test")
    run("verify", KIT / "verify194.py", "--exe", files["exe"], "--baseline", files["baseline"],
        "--reader", files["reader"], "--out", matrix)
    report_path, = matrix.glob("*/report.json")
    data = json.loads(report_path.read_text(encoding="utf8"))
    for name, count in (("success", 14), ("rejected", 44), ("legacy", 2)):
        if len({r["case"] for r in data[name]}) != count or len(data[name]) != count:
            raise SystemExit(f"incomplete {name} matrix")
        result[name] = count
    if "before" not in data or "before_palette" not in data:
        raise SystemExit("baseline controls missing")
    run("cross", KIT / "cross194.py", report_path.parent, files["reader"])
    run("extra", KIT / "extra_guard.py", files["exe"], files["reader"], extra)
    xml = out / "results.xml"
    run("tests", "-m", "pytest", "-q", REPO / "scripts/issue194", "--junitxml", xml,
        "-o", f"cache_dir={out / 'pytest-cache'}", "--basetemp", out / "pytest-tmp")
    cases = ET.parse(xml).findall(".//testcase")
    if any(c.find("skipped") is not None for c in cases) or sum(
            c.get("name", "").startswith("test_oriented_join[") for c in cases) != 20:
        raise SystemExit("skipped tests or incomplete five-variant matrix")
    if before != {p.name: sha(p) for p in assets} or hashes != {k: sha(f) for k, f in files.items()}:
        raise SystemExit("changed inputs")
    result.update(tests=len(cases), passed=True, assets=before)
    record()
    print(receipt)


if __name__ == "__main__":
    main()
