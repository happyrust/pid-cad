"""Replay the private #252 rejection cases entirely in memory.

Requires the same independently pinned inventory as cross_format_audit.py.
No converter, mutation, network access, or file export.
"""

import argparse
import hashlib
import json
import sys
from pathlib import Path
from unittest.mock import patch

import cross_format_audit as audit
import cross_format_batch as batch
from artifact_audit import need, pair
from cross_format_angles import angle_evidence, ordered_matches


def exercise(inventory, digest):
    archive = batch.Evidence(inventory, digest)
    rejected = []
    a = archive.trials["A", 1, "dwg"]
    c = archive.trials["C", 1, "dwg"]
    twin = archive.trials["C", 1, "dxf"]
    focus = "F02-S020"

    def reject(name, check, *args):
        try:
            check(*args)
        except (ValueError, pair.AuditError):
            rejected.append(name)
        else:
            raise RuntimeError("negative control accepted")

    def altered_pin(key, value):
        # Exercise validation after the trusted-inventory check. Substitution
        # lives in this process and never touches a file in either archive.
        read = batch.read

        def substitute(path):
            if path == inventory:
                return {**archive.inventory, key: value}
            return read(path)

        with patch.object(batch, "read", substitute):
            batch.Evidence(inventory, digest)

    reject("wrong_digest", batch.Evidence, inventory, "0" * 64)
    reject("wrong_inventory", batch.Evidence, archive.coord / "pins.json", digest)
    reject("candidate", altered_pin, "candidate", "0" * 40)
    reject(
        "prior_frame_digest",
        altered_pin,
        "digests",
        {**archive.inventory["digests"], "previous": "0" * 64},
    )
    expected = batch.read(a.root / "rc.json")["args"]
    for name, group, n, fmt in [
        ("round", "A", 2, "dwg"),
        ("format", "A", 1, "dxf"),
        ("automatic_seed", "B", 1, "dwg"),
        ("project_library", "C", 1, "dwg"),
    ]:
        trial = archive.trials[group, n, fmt]
        driver = batch.read(trial.root / ("rc.json" if group == "A" else "driver.json"))
        reject(name, batch.check_driver, driver, expected)

    pdf = "F04-S022.pidplot.pdf"
    one = c.paths("F04-S022")[".pidplot.pdf"]
    two = twin.paths("F04-S022")[".pidplot.pdf"]
    data = one.read_bytes()
    need(len(data) == two.stat().st_size and data != two.read_bytes(), "missing equal-size witness")
    reject("equal_size_pdf", batch.verify_file, two, c.files[pdf])
    reject(
        "missing_part",
        batch.check_index,
        {k: v for k, v in c.files.items() if k != pdf},
        archive.stems,
    )
    reject(
        "same_stem_other_batch",
        batch.verify_file,
        archive.trials["B", 1, "dwg"].paths(focus)[".pid"],
        a.files[focus + ".pid"],
    )
    reject("outside_sample", archive.source, "F02-S029", "dwg")

    old = batch.read(archive.previous)
    frames = {sheet["stem"]: sheet["sheet"] for d in old["sources"] for sheet in d["sheets"]}
    current = archive.frames["F02-S015"][1]
    wrong = frames["F02-S029"]
    need(
        all(current.get(k) == wrong.get(k) for k in ("number", "title", "revision"))
        and current["bounds"] != wrong["bounds"],
        "missing same-number witness",
    )
    reject("same_number_wrong_frame", batch.match_frame, current, {"F02-S029": wrong})
    reject("ambiguous_frame", batch.match_frame, current, {"one": current, "two": current})
    reject("reverse_order", ordered_matches, [b"same", b"same"], [(681, b"same"), (649, b"same")])
    reject("rotation", angle_evidence, 0.049, 2.807493196142)
    reject("geometric_shift", audit._graphic_count, [[1, 0.0]], [[1, 0.001]])
    stream = {"path": ["Sheet6"], "unknown_bytes": 0, "bytes": 1, "records": [{"bound": True}]}
    reject("bound_change", audit.validate_pid, {"first": 1, "unmapped": 0, "streams": [stream]})
    reject("unmapped", audit.validate_pid, {"first": 1, "unmapped": 1, "streams": []})
    paths = a.paths(focus)
    raw = paths["_Coverage.json"].read_bytes()
    size = paths[".pidplot.pdf"].stat().st_size
    audit.check_coverage(raw, raw, [size, size])
    reject("whitespace", audit.check_coverage, raw, raw + b" ", [size, size])
    reject("report_value", audit.check_coverage, raw, raw, [size, size + 1])
    reject(
        "one_byte",
        batch.verify_file,
        one,
        hashlib.sha256(data[:-1] + bytes([data[-1] ^ 1])).hexdigest(),
    )
    reject("truncation", batch.verify_file, one, hashlib.sha256(data[:-1]).hexdigest())
    mixed = {
        (n, f): archive.trials["A" if n == 1 else "C", n, f].files
        for n in batch.ROUNDS
        for f in batch.FORMATS
    }
    reject("cross_round_configuration", batch.rollup, mixed, archive.stems)
    need(len(set(rejected)) == 24, "missing negative cases")
    archive.verify_tools()
    fresh = batch.Evidence(inventory, digest)
    need(archive.trials == fresh.trials and archive.frames == fresh.frames, "archive changed")
    return {"rejected": rejected, "count": len(rejected), "approved": False}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", type=Path, required=True)
    parser.add_argument("--digest", required=True)
    args = parser.parse_args(argv)
    try:
        path = args.inventory.absolute()
        need(not path.resolve().is_relative_to(audit.ROOT), "private input inside checkout")
        result = exercise(path, args.digest)
        print(json.dumps(result, sort_keys=True, indent=2))
        return 0
    except Exception as err:  # noqa: BLE001 - keep local paths and identifiers out of the error
        print("Rejection audit incomplete (" + type(err).__name__ + ")", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
