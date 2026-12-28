"""Read-only F-line cross-check of the frozen development DWG/DXF pairs.

No list of confirmed engineering items is inferred from drawing-level counters.
Only files explicitly registered in the supplied common freeze are inspected.
"""

from __future__ import annotations

import argparse
import csv
import re
from collections import Counter, defaultdict
from pathlib import Path

from verify_split_exports import digest, read, require


def pairs(rows):
    by_sheet = defaultdict(dict)
    for name, sha in rows:
        require(
            re.fullmatch(r"F\d{2}(?:-S\d{3}[A-Z]?)?\.(?:dwg|dxf)", name)
            and re.fullmatch("[a-f0-9]{64}", sha),
            "invalid sheet alias or digest",
        )
        code, fmt = name.rsplit(".", 1)
        require(fmt not in by_sheet[code], "duplicate sheet")
        by_sheet[code][fmt] = sha
    require(
        by_sheet and all(set(v) == {"dwg", "dxf"} and v["dwg"] != v["dxf"] for v in by_sheet.values()),
        "incomplete or reused input",
    )
    require(
        len({h for v in by_sheet.values() for h in v.values()}) == 2 * len(by_sheet),
        "reused drawing bytes",
    )
    return dict(by_sheet)


def tally(table, sources):
    require(
        len(table) == len(sources) and {r["sheet"] for r in table} == set(sources), "different scope"
    )
    result = Counter()
    for row in table:

        def number(key):
            text = row[key]
            require(re.fullmatch(r"0|[1-9][0-9]*", text), "non-canonical count")
            return int(text)

        total = number("bodies")
        missing = sum(number(k + "_body_missing") for k in ("GV", "GLV", "BV"))
        labelled = sum(number(k + "_labeled") for k in ("GV", "GLV", "BV"))
        groups, hits = number("duplicate_groups"), number("duplicate_hits")
        require(bool(groups) == bool(hits) and hits >= 2 * groups, "duplicate accounting")
        require(
            total == missing + labelled == number("held") + number("suggested")
            and number("held") >= missing,
            "body accounting",
        )
        require(
            row.get("engineering_truth", "unverified") == "unverified" and hits <= labelled,
            "unsupported evidence claim",
        )
        result.update(
            sheets=1,
            suggested=number("suggested"),
            held=number("held"),
            bodies=total,
            unlabeled=missing,
            duplicate_groups=groups,
            duplicate_sheets=int(groups > 0),
            duplicate_hits=hits,
            excess=hits - groups,
            without_duplicate_with_unlabeled=int(not groups and missing > 0),
        )
    return dict(result)


def validate_split(plan, originals, root, locked):
    """Compare both actual files and manifest bytes. Never match by historical sequence."""
    require(
        plan["version"] == 1 and plan["excluded"] == 0 and len(plan["sources"]) == len(originals),
        "incomplete source plan",
    )
    expected = set(originals)
    all_files = defaultdict(dict)
    for kind in ("dwg", "dxf"):
        for path in root.rglob("*." + kind):
            require(path.stem not in all_files[kind] and not path.is_symlink(), "duplicate input")
            all_files[kind][path.stem] = path
    by_parent, counts = {}, Counter()
    actual = set()
    for item in plan["sources"]:
        source = Path(item["source"])
        key = item["source_sha256"]
        require(
            key in expected and originals[key] == source and digest(source) == key,
            "wrong master or changed file",
        )
        expected.remove(key)
        frames = []
        for frame in item["sheets"]:
            s, stem = frame["sheet"], frame["stem"]
            require(
                frame["included"] and stem not in actual and s["bounds"] and s["frame_handles"],
                "missing or duplicate included frame",
            )
            actual.add(stem)
            hashes = {}
            for ext, field in (("dwg", "sha256"), ("dxf", "dxf_sha256")):
                require(
                    stem in all_files[ext] and digest(all_files[ext][stem]) == frame[field],
                    "absent or changed split",
                )
                hashes[ext] = frame[field]
            counts[s["kind"]] += 1
            frames.append(dict(sha=hashes, frame=s))
        by_parent[key] = dict(
            frames=frames,
            outside=item["outside"],
            unlocated=item["unlocated"],
            xrefs=item["external_blocks"],
            layouts=item["paper_space"],
        )
    require(
        not expected and all(set(all_files[k]) == actual for k in ("dwg", "dxf")), "unaccounted input"
    )
    observed = Counter(
        (v["sha"]["dwg"], v["sha"]["dxf"])
        for m in by_parent.values()
        for v in m["frames"]
        if v["frame"]["kind"] in {"process", "flow"}
    )
    known = Counter((v["dwg"], v["dxf"]) for v in locked.values())
    return dict(
        counts=dict(counts),
        parents=by_parent,
        same_pair=sum((observed & known).values()),
        different_pair=sum((observed - known).values()),
        missing_pair=sum((known - observed).values()),
    )


def inspect(frozen, table, tip):
    require(frozen["tip"] == tip and re.fullmatch("[a-f0-9]{40}", tip), "wrong candidate")
    files = frozen["files"]

    def check(key):
        path, sha = files[key]
        p = Path(path)
        require(
            p.is_absolute() and p.is_file() and not p.is_symlink() and digest(p) == sha,
            "not a frozen file",
        )
        return sha

    require(len({check(f"master{i}") for i in range(4)}) == 4, "ambiguous master set")
    require(check("pilot-dwg") != check("pilot-dxf"), "reused pilot")
    sheets = [k for k in files if k.startswith("sheet/")]
    require(
        all(
            re.fullmatch(r"sheet/F\d{2}(?:-S\d{3}[A-Z]?)?\.(?:dwg|dxf)", k)
            and Path(files[k][0]).name == k[6:]
            for k in sheets
        ),
        "unsafe or relabeled sheet",
    )
    corpus = pairs((k[6:], check(k)) for k in sheets)
    require(len(corpus) == 92 and frozen["counts"]["process"] == 91, "unexpected development scope")
    return tally(table, corpus)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("freeze", type=Path)
    p.add_argument("table", type=Path)
    p.add_argument("commit")
    args = p.parse_args()
    with args.table.open(encoding="utf-8-sig", newline="") as stream:
        print(inspect(read(args.freeze), list(csv.DictReader(stream)), args.commit))


if __name__ == "__main__":
    main()
