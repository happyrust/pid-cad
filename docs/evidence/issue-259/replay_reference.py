"""Verify that the E01 reference is read-only and local to the generated test sheet."""
import argparse
import json
import os
from pathlib import Path
import shutil
import time

import replay_e01 as w
from replay_routes import select_doc


def references(e):
    return [x["status"] for x in e.state().get("xrefs", [])]


def documents(e):
    return [(d["id"], Path(d["path"]).name, d["dirty"], d["revision"])
            for d in e.documents() if not d["start"]]


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "source", "palette", "out"):
        parser.add_argument("--" + name, type=w.checked, required=True)
    args = parser.parse_args()
    w.require(not args.out.exists() and not args.out.is_relative_to(args.source), "fresh output required")
    w.require(shutil.disk_usage(args.out.parent).free > 100 * 1024 ** 2, "space")
    w.require(len({w.checked(os.environ[v]).resolve() for v in ("TEMP", "TMP", "TMPDIR")}) == 1,
              "TEMP mismatch")
    a, b, ref = [w.checked(args.source / n) for n in ("A.dwg", "B.dwg", "reference.dxf")]
    w.require(ref.read_bytes() == b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n10\n20\n50\n11\n50\n21\n50\n0\nENDSEC\n0\nEOF\n",
              "expected the generated E01 reference fixture")
    before = [w.sha(f) for f in (a, b, ref)]
    args.out.mkdir()
    result = {"exe": w.sha(args.exe), "inputs": before}
    with w.launch(args, "duplicate", b, a) as e:
        w.ready(e, b, a)
        select_doc(e, a)
        opened = documents(e)
        original = w.topology(e)
        w.require(len(opened) == 2 and not any(row[2] for row in opened), "unexpected initial state")
        w.require(references(e) == ["loaded"], "missing initial reference")
        loaded = e.state()["xrefs"][0]
        w.require(Path(loaded["path"]).resolve() == ref.resolve(), "reference is not this generated fixture")
        status, reply = e.op("open", {"path": str(a)})
        time.sleep(.8)
        result["duplicate"] = [status, reply.get("ok"), len(documents(e))]
        w.require(documents(e) == opened, "duplicate tab")
        select_doc(e, a)
        w.require(w.topology(e) == original, "opening duplicate changed topology")
        select_doc(e, b)
        w.require(not references(e), "reference crossed to B")
        status, reply = e.op("open", {"path": str(args.out / "absent.dxf")})
        result["invalid"] = [status, reply.get("ok")]
        w.require(not reply.get("ok") and documents(e) == opened, "invalid path changed tabs")
        w.capture(e, "invalid")
    w.done(e)
    backup = ref.with_name("reference.dxf.e01-test")
    w.require(not backup.exists() and w.sha(ref) == before[2], "reference changed")
    ref.rename(backup)
    try:
        with w.launch(args, "missing", a, b) as e:
            w.ready(e, a, b)
            select_doc(e, a)
            result["missing"] = references(e)
            w.require(references(e) == ["not_found"] and w.topology(e) == original, "missing reference")
            w.capture(e, "missing")
            select_doc(e, b)
            w.require(not references(e), "missing reference leaked into B")
        w.done(e)
    finally:
        backup.rename(ref)
    with w.launch(args, "restored", a) as e:
        w.ready(e, a)
        w.require(references(e) == ["loaded"] and w.topology(e) == original, "recovery failed")
        w.capture(e, "restored")
    w.done(e)
    w.require(before == [w.sha(f) for f in (a, b, ref)], "input bytes changed")
    result.update(clean_exits=3, preserved=True, physical_input=False)
    (args.out / "receipt.json").write_text(json.dumps(result, indent=2), encoding="utf8")
    print("PASS: duplicate, invalid path, tab isolation, missing reference, recovery")


if __name__ == "__main__":
    main()
