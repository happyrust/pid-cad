"""Compare two fresh, private preparation-only manifests with a frozen pilot inventory.

No output file is considered an approved export. Paths are supplied only by the
offline caller. The report includes counts, never title block contents.
"""

import argparse
from collections import Counter
from pathlib import Path

from first_sheet_inputs import inspect, pairs, validate_split
from first_sheet_source import require, save_new
from verify_split_exports import digest, read


def integrity(plan):
    warnings = Counter()
    for src in plan["sources"]:
        seen = set()
        require(len(src["sheets"]) > 0, "empty master")
        for item in src["sheets"]:
            frame = item["sheet"]
            require(
                item["included"] is True and frame["kind"] in ("process", "flow", "legend"),
                "not a full development preparation",
            )
            outline = tuple(sorted(frame["frame_handles"]))
            require(
                outline and len(set(outline)) == len(outline) and outline not in seen, "ambiguous frame"
            )
            seen.add(outline)
            flags = [
                k
                for k in ("duplicate", "overlapping", "crossing", "shared", "suspect_text")
                if frame[k]
            ]
            if frame["number"] is None:
                flags.append("unnumbered")
            warnings.update(flags)
            warnings["warnings"] += int(bool(flags))
            warnings["sheets"] += 1
            for key in ("crossing", "shared"):
                warnings[key + "_occurrences"] += len(frame[key])
    require(warnings["warnings"] == plan["warnings"], "inconsistent frame warning count")
    return dict(warnings)


def prepare(paths, masters, locked):
    require(
        len(paths) == 2 and paths[0].parent.resolve() != paths[1].parent.resolve(),
        "need independent sets",
    )
    results = []
    flags = []
    for path in paths:
        require(path.name == "sheets.json" and not path.is_symlink(), "incorrect plan name")
        plan = read(path)
        result = validate_split(plan, masters, path.parent, locked)
        flags.append(integrity(plan))
        require(
            result["counts"] == {"process": 91, "flow": 1, "legend": 4}
            and result["same_pair"] == 92
            and not result["missing_pair"]
            and not result["different_pair"],
            "unexpected development scope",
        )
        results.append(result)
    require(results[0] == results[1] and flags[0] == flags[1], "different preparations")
    return dict(
        sets=2,
        frames=results[0]["counts"],
        pairs=results[0]["same_pair"],
        diagnostics=flags[0],
        engineering_approved=False,
    )


def main():
    import csv

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("freeze", type=Path)
    p.add_argument("table", type=Path)
    p.add_argument("commit")
    p.add_argument("masters", type=Path, help="isolated folder with the four original DWG copies")
    p.add_argument("plans", type=Path, nargs=2)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    freeze = read(args.freeze)
    with args.table.open(encoding="utf-8-sig", newline="") as stream:
        inspect(freeze, list(csv.DictReader(stream)), args.commit)
    files = freeze["files"]
    locked = pairs((k[6:], sha) for k, (_, sha) in files.items() if k.startswith("sheet/"))
    originals = [v for v in args.masters.iterdir() if v.suffix.lower() == ".dwg"]
    require(
        len(originals) == 4 and all(p.is_file() and not p.is_symlink() for p in originals),
        "wrong master copies",
    )
    masters = {digest(p): p for p in originals}
    require(set(masters) == {files[f"master{i}"][1] for i in range(4)}, "different master bytes")
    report = prepare(args.plans, masters, locked)
    save_new(args.output, report)
    print(report)


if __name__ == "__main__":
    main()
