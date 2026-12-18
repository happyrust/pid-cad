"""Replay a local DXF in S01/S03/S05 and pid_convert, retaining the unmodified outputs.

Use a fresh --work directory. The directory contains private drawings and screen
captures. Only the redacted report should leave the test environment.
"""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
SUFFIXES = ("_Data.xml", "_Meta.xml", ".pid", ".pidplot.pdf", "_Coverage.json")
REPLAY = "app::pid_shell::pid_v2_phase1_tests::conversion_replay::s05_replay_real_dxf"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check_outputs(folder, stem):
    expected = {stem + suffix for suffix in SUFFIXES}
    if {p.name for p in folder.iterdir()} != expected:
        raise ValueError(f"unexpected output set in {folder.name}")
    paths = {s: folder / (stem + s) for s in SUFFIXES}
    if not all(p.is_file() and p.stat().st_size for p in paths.values()):
        raise ValueError("empty output")
    subprocess.run([sys.executable, ROOT / "scripts/sppid/xml_spec_check.py",
                    "--plant", "P01", paths["_Data.xml"], paths["_Meta.xml"]], check=True)
    report = json.loads(paths["_Coverage.json"].read_bytes())
    v = report["pid_verification"]
    n = v["xml_rep_count"]
    if not (n > 0 and n == v["matched_graphic_oids"] == v["matched_model_uids"]
            == v["matched_representation_uids"] and not v["mismatched_links"]
            and not v["missing_graphic_oids_in_pid"] and not v["missing_model_uids_in_pid"]
            and v["spid_matches_doc_uid"] and v["a_level_index_consistent"]
            and v["a_level_normalized_entities"] > 0 and v["b_level_cad_entities"] > 0
            and v["b_level_pdf_primitives"] > 0 and v["b_level_pdf_on_page"] > 0
            and v["b_level_pdf_bytes"] == paths[".pidplot.pdf"].stat().st_size
            and paths[".pidplot.pdf"].read_bytes().startswith(b"%PDF-")):
        raise ValueError("A-level cross links or B-level plot verification failed")
    return paths, {"representations": n, "links_in_error": 0,
                   "sha256": {s: sha(p) for s, p in paths.items()}}


def compare(runs):
    checks = {}
    for left, right in itertools.combinations(runs, 2):
        pairs = {}
        for s in SUFFIXES:
            a, b = runs[left][s].read_bytes(), runs[right][s].read_bytes()
            if a == b:
                pairs[s] = {"equal": True}
            else:
                offsets = [i for i, (x, y) in enumerate(zip(a, b)) if x != y]
                pairs[s] = {"equal": False, "lengths": [len(a), len(b)],
                            "different_bytes": len(offsets) + abs(len(a) - len(b)),
                            "first_offsets": offsets[:32]}
        checks[f"{left}/{right}"] = pairs
    return checks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("dxf", "seed", "work", "exe", "test-bin"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=False)
    exe = args.exe.resolve(strict=True)
    test_bin = args.test_bin.resolve(strict=True)
    seed = args.seed.resolve(strict=True)
    drawing = work / args.dxf.name
    shutil.copyfile(args.dxf, drawing)
    env = dict(os.environ, RUST_MIN_STACK="67108864", ICED_TEST_BACKEND="tiny-skia",
               OCS_REPLAY_DXF=str(drawing), OCS_REPLAY_SEED=str(seed))
    for key in ("OCS_PID_SEED_ZIP", "OCS_PID_SYM_DIR", "OCS_PID_SPPID_RUNNER", "OCS_REPLAY_DARK"):
        env.pop(key, None)
    report = {"input_sha256": sha(drawing), "seed_sha256": sha(seed),
              "cli_sha256": sha(exe), "gui_test_sha256": sha(test_bin),
              "runs": {}, "passed": False}
    runs = {}
    for name in ("cli1", "cli2", "gui1", "gui2"):
        run = work / name
        output = run / "out"
        if name.startswith("cli"):
            run.mkdir()
            cmd = [exe, drawing, "--out", output, "--seed-pid", seed,
                   "--verify-plot", "--plant", "P01", "--summary-json", run / "summary.json"]
        else:
            env["OCS_REPLAY_DIR"] = str(run)
            if name == "gui2":
                env["OCS_REPLAY_DARK"] = "1"
            cmd = [test_bin, REPLAY, "--ignored", "--exact", "--nocapture"]
        with (work / (name + ".log")).open("xb") as log:
            subprocess.run(cmd, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, check=True)
        if sha(drawing) != report["input_sha256"] or sha(seed) != report["seed_sha256"]:
            raise ValueError("drawing or seed changed during replay")
        runs[name], report["runs"][name] = check_outputs(output, drawing.stem)
        if name.startswith("cli"):
            summary = json.loads((run / "summary.json").read_bytes())
            expected = {p.name: sha(p) for p in runs[name].values()}
            if (summary["files_sha256"] != expected or summary["files_failed"] != 0
                    or any(summary[k] != 1 for k in ("files_converted", "pid_files_written",
                           "pdf_files_plotted", "strict_pairs_checked", "plots_checked"))):
                raise ValueError("CLI receipt disagrees with output")
        print(name, "verified", report["runs"][name]["representations"], flush=True)
    report["comparisons"] = compare(runs)
    report["passed"] = all(check["equal"] for pair in report["comparisons"].values()
                           for check in pair.values())
    (work / "parity.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print("raw byte parity:", report["passed"])
    return int(not report["passed"])


if __name__ == "__main__":
    sys.exit(main())
