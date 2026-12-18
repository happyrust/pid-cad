"""Offline no-overwrite regression. Python >=3.9, only public fixtures in temp copies."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET

SENTINEL = b"PID-CAD QA sentinel: must not change.\n"
CONTROLS = ("single-dxf", "single-dwg", "alternate-dxf", "save-dwg", "index", "different-names")
GUARDS = ("summary", "data", "meta", "coverage", "save-dwg", "index")
NEGATIVE = ("bad-dxf", "bad-dwg", "mixed-batch", "occupied-out", "summary-is-dir",
            "summary-index-alias", "same-name", "summary-data-alias")
CASES = CONTROLS + tuple("existing-" + x for x in GUARDS) + NEGATIVE


def sha(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()


def read_json(f):
    try:
        obj = json.loads(f.read_text(encoding="utf-8-sig"))
        return obj if isinstance(obj, dict) else {}
    except (OSError, ValueError):
        return {}


def valid_set(data):
    stem = data.name[:-len("_Data.xml")]
    try:
        a = ET.parse(data).getroot()
        b = ET.parse(data.with_name(stem + "_Meta.xml")).getroot()
        c = read_json(data.with_name(stem + "_Coverage.json"))
        return (a.get("Plant") == b.get("Plant") == c.get("plant") == "QA01"
                and bool(a.get("DocUID")) and a.get("DocUID") == b.get("DocUID") == c.get("doc_uid")
                and a.get("DocName") == b.get("DocName") == c.get("drawing_name") == stem)
    except (OSError, ValueError, ET.ParseError):
        return False


def run(name, home, exe, fixtures):
    d = home / name
    d.mkdir()
    src, out = d / "input", d / "out"
    src.mkdir()
    out.mkdir()
    path = src / ("sample.dwg" if name in ("single-dwg", "bad-dwg") else "sample.dxf")
    alternate = name in ("same-name", "different-names", "alternate-dxf")
    shutil.copyfile(fixtures["alternate" if alternate else path.suffix[1:]], path)
    if name in ("bad-dwg", "bad-dxf"):
        path.write_bytes(b"not CAD")
    if name in ("same-name", "different-names", "mixed-batch"):
        if name == "mixed-batch":
            (src / "bad.dxf").write_bytes(b"not CAD")
        else:
            shutil.copyfile(fixtures["dwg"], src / ("sample.dwg" if name == "same-name" else "second.dwg"))
        path = src
    before = {p: sha(p) for p in src.iterdir()}
    summary, index, dwg = d / "summary.json", d / "index.json", d / "sample.dwg"
    data = out / "sample_Data.xml"
    if name == "summary-index-alias":
        index = summary
    if name == "summary-data-alias":
        summary = data
    if name == "summary-is-dir":
        summary.mkdir()
    guard = None
    if name == "occupied-out":
        out = guard = d / "occupied"
    if name.startswith("existing-"):
        guard = {"summary": summary, "data": data, "meta": out / "sample_Meta.xml",
                 "coverage": out / "sample_Coverage.json", "save-dwg": dwg,
                 "index": index}[name[9:]]
    if guard:
        guard.write_bytes(SENTINEL)
    args = [exe, path, "--plant", "QA01", "--out", out, "--summary-json", summary]
    if name in ("index", "existing-index", "summary-index-alias"):
        args.extend(["--export-index", index])
    if name in ("save-dwg", "existing-save-dwg"):
        args.extend(["--save-dwg", dwg])
    env = {k: v for k, v in os.environ.items() if not k.startswith(("OCS_", "PID_"))}
    for k in ("TMP", "TEMP", "TMPDIR", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"):
        env[k] = str(d)
    proc = subprocess.run(list(map(str, args)), cwd=d, env=env, timeout=90,
                          stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    rc = proc.returncode
    preserved = all(p.is_file() and sha(p) == h for p, h in before.items())
    sentinel = None if guard is None else (guard.is_file() and guard.read_bytes() == SENTINEL)
    result = read_json(summary)
    sets = list(out.rglob("*_Data.xml")) if out.is_dir() else []
    count = sum(valid_set(p) for p in sets)
    conv, fail = result.get("files_converted"), result.get("files_failed")
    # Accept only ordinary product rejection, not a crash or an unrecognized status.
    ok = rc in (1, 2) and sentinel is not False
    if name in CONTROLS or (name == "same-name" and rc == 0):
        expected = 2 if name in ("different-names", "same-name") else 1
        ok = rc == 0 and conv == expected and fail == 0 and count == len(sets) == expected
        if expected == 2:
            ok = ok and len({ET.parse(p).getroot().get("DocUID") for p in sets}) == expected
        if name == "save-dwg":
            ok = ok and dwg.is_file() and dwg.read_bytes().startswith(b"AC10")
        if name == "index":
            ok = ok and read_json(index).get("summary", {}).get("total_sheets") == 1
    if name == "mixed-batch" and result:
        ok = ok and isinstance(fail, int) and fail >= 1
    return {"ok": bool(ok and preserved), "exit": rc, "input_unchanged": preserved,
            "sentinel_unchanged": sentinel, "reported_converted": conv, "reported_failed": fail,
            "valid_output_sets": count}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    opts = parser.parse_args()
    exe = opts.exe.resolve(strict=True)
    root = opts.repo.resolve(strict=True) / "tests" / "fixtures"
    fixtures = {x: root / "plot" / ("page-setups-metric." + x) for x in ("dwg", "dxf")}
    fixtures["alternate"] = root / "dim_assoc" / "viewport_associations.dxf"
    if not exe.is_file() or not all(p.is_file() for p in fixtures.values()):
        parser.error("Expected the pid_convert executable and three repo test fixtures")
    if opts.report.exists() or opts.report.is_symlink():
        parser.error("The report must be a new file")
    rows = {}
    with tempfile.TemporaryDirectory(prefix="pid-cli-qa-") as temp:
        for name in CASES:
            try:
                rows[name] = run(name, Path(temp), exe, fixtures)
            except (OSError, subprocess.TimeoutExpired, ValueError) as e:
                rows[name] = {"ok": False, "error": type(e).__name__}
    failed = [k for k in rows if not rows[k]["ok"]]
    controls = all(rows[k]["ok"] for k in CONTROLS)
    report = {"scope": "CLI-only, public fixtures, not Windows GUI or Smart P&ID acceptance",
              "exe_sha256": sha(exe), "fixtures_sha256": {k: sha(v) for k, v in fixtures.items()},
              "controls_passed": controls, "total": len(rows), "failed": failed, "results": rows}
    with opts.report.open("x", encoding="utf-8") as f:
        json.dump(report, f, indent=2, ensure_ascii=True)
        f.write("\n")
    print("controls:", controls, "total:", len(rows), "failed:", len(failed), ", ".join(failed))
    return 2 if not controls else int(bool(failed))


if __name__ == "__main__":
    raise SystemExit(main())
