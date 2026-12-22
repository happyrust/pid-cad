"""Replay file replacement, deletion and publication faults using disposable copies.

The desktop command drives the actual S01/S03/S05 controls and worker in an
iced test process. It does not claim native window or vendor acceptance.
All output, including the drawing, CLI logs and screenshots, stays private.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

from verify_entry_parity import REPLAY, ROOT, check_outputs, sha

CASES = ("unchanged", "replace", "delete", "conflict", "write-failure")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def replay(entry, case, home, original, seed, exe, test_bin):
    home.mkdir()
    drawing = home / original.name
    shutil.copyfile(original, drawing)
    before = sha(drawing)
    run = home / "run"
    out = run / "out"
    sentinel = out / "previous.pid"
    contents = b"preserve previous delivery\n"
    summary = home / "summary.json"
    env = {k: v for k, v in os.environ.items() if not k.startswith("OCS_")}
    env.update(RUST_MIN_STACK="67108864", ICED_TEST_BACKEND="tiny-skia",
               OCS_REPLAY_DIR=str(run), OCS_REPLAY_DXF=str(drawing), OCS_REPLAY_SEED=str(seed))
    if entry == "cli":
        cmd = [exe, drawing, "--out", out, "--seed-pid", seed, "--verify-plot",
               "--plant", "P01", "--summary-json", summary]
        if case != "unchanged":
            out.mkdir(parents=True)
            sentinel.write_bytes(contents)
    else:
        cmd = [test_bin, REPLAY, "--ignored", "--exact", "--nocapture"]
        if case != "unchanged":
            env["OCS_REPLAY_EXPECT_REJECTION"] = "1"
    collision = out / (drawing.stem + "_Meta.xml")
    changed = None
    if case == "replace":
        raw = bytearray(drawing.read_bytes())
        raw[len(raw) // 2] ^= 1
        changed = hashlib.sha256(raw).hexdigest()
        copy = home / "replacement.tmp"
        copy.write_bytes(raw)
    injected = False
    with (home / "process.log").open("xb") as log:
        with subprocess.Popen(cmd, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT) as proc:
            try:
                deadline = time.monotonic() + 240
                while case != "unchanged" and proc.poll() is None and time.monotonic() < deadline:
                    if not out.is_dir():
                        time.sleep(0.001)
                        continue
                    stage = next(out.glob(".pid-stage-*"), None)
                    if not stage or not (stage / (drawing.stem + "_Data.xml")).is_file():
                        time.sleep(0.001)
                        continue
                    if entry == "desktop":
                        with sentinel.open("xb") as old:
                            old.write(contents)
                    if case == "replace":
                        # The editor keeps a Windows read lease on the old
                        # drawing. Move that exact file aside, then install the
                        # other revision at the path it was opened from.
                        previous = home / "previous-source.tmp"
                        drawing.rename(previous)
                        copy.rename(drawing)
                        require(sha(previous) == before, "unexpected original contents")
                    elif case == "delete":
                        drawing.unlink()
                    elif case == "conflict":
                        with collision.open("xb") as other:
                            other.write(contents)
                    elif case == "write-failure":
                        # Block the final staged write with a directory, without
                        # changing permissions on the original or shared folders.
                        (stage / (drawing.stem + "_Coverage.json")).mkdir()
                    injected = True
                    break
                rc = proc.wait(timeout=max(1, deadline - time.monotonic()))
            except BaseException:
                proc.kill()
                proc.wait()
                raise
    if entry == "desktop":
        require(rc == 0 and b"1 passed; 0 failed" in (home / "process.log").read_bytes(),
                "desktop assertion failed or no test ran")
    report = {"entry": entry, "case": case, "process_exit": rc, "injected": injected}
    if case == "unchanged":
        require(rc == 0 and sha(drawing) == before, "positive control failed")
        paths, info = check_outputs(out, drawing.stem)
        if entry == "cli":
            receipt = json.loads(summary.read_bytes())
            require(receipt["files_failed"] == 0 and receipt["files_converted"] == 1
                    and receipt["files_sha256"] == {p.name: sha(p) for p in paths.values()},
                    "incorrect CLI receipt")
        report["outputs"] = info
    else:
        require(injected, "missed the staging interval")
        if entry == "cli":
            require(rc == 1, "CLI did not return an ordinary refusal")
            receipt = json.loads(summary.read_bytes())
            require(receipt["files_failed"] == 1 and receipt["files_converted"] == 0
                    and not receipt["files_sha256"] and receipt["strict_pairs_checked"] == 1,
                    "failed sheet appeared in the receipt")
            error = " ".join(receipt["errors"])
        else:
            error = (run / "rejection.txt").read_text(encoding="utf-8")
        require(error.strip(), "refusal lacks diagnostic")
        if case == "replace":
            require("换版" in error, "replacement was not diagnosed")
        if case == "conflict":
            require("_Meta.xml" in error, "occupied destination not diagnosed")
        if case == "write-failure":
            require("_Coverage.json" in error, "staged write fault not observed")
        expected = {sentinel, collision} if case == "conflict" else {sentinel}
        require(set(out.iterdir()) == expected, "residual artifacts or missing old files")
        require(all(path.read_bytes() == contents for path in expected), "old output changed")
        require(not drawing.exists() if case == "delete" else sha(drawing) == (changed or before),
                "the application modified the test input")
        report.update(preserved=True, residual_files=0)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("dxf", "seed", "work", "exe", "test-bin"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=False)
    sources = [p.resolve(strict=True) for p in (args.dxf, args.seed, args.exe, args.test_bin)]
    identities = [sha(p) for p in sources]
    results = []
    for entry in ("cli", "desktop"):
        for case in CASES:
            name = entry + "-" + case
            try:
                result = replay(entry, case, work / name, *sources)
                result["passed"] = True
            except (OSError, ValueError, KeyError, subprocess.SubprocessError) as exc:
                result = {"entry": entry, "case": case, "passed": False, "reason": str(exc)}
            require([sha(p) for p in sources] == identities, "frozen inputs changed")
            results.append(result)
            (work / "guard.json").write_text(json.dumps(
                {"identities": identities, "results": results}, indent=2), encoding="utf-8")
            print(name, result["passed"], flush=True)
    return int(not all(row["passed"] for row in results))


if __name__ == "__main__":
    raise SystemExit(main())
