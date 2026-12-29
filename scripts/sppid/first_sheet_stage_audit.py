"""#241. Recheck a frozen #240 pilot matrix against separate pid_first_stage receipts.

Run locally in a trusted isolated directory only. The report contains private
coordinates. A nonzero comparison is evidence of a discrepancy, never an approval.
"""

from __future__ import annotations

import argparse
from collections import Counter
from itertools import product
from pathlib import Path

from first_sheet_source import digest, require, save_new
from first_sheet_stages import (
    complete_signature,
    direct_pairs,
    dxf_table,
    inventory,
    matched_sides,
    pid_lines,
    plotted_strokes,
    stable_body,
    table_signature,
    trace_span,
)
from verify_split_exports import read

ROUTES = ("direct", "promoted", "reopened", "edit", "working")


def check(base, observed):
    root = base.parent.parent

    def local(path, parent):
        path = Path(path).resolve(strict=True)
        require(
            path.is_relative_to(parent.resolve(strict=True)) and path.is_file(),
            "outside pilot",
        )
        return path

    def pinned(path, sha, parent):
        path = local(path, parent)
        require(digest(path) == sha, "changed source or result")
        return path

    seal = read(base / "final-m4-evidence.json")

    def sealed(key, name):
        return read(pinned(base / name, seal[key], base))

    source = sealed("source", "source-sealed.json")
    data = sealed("report", "matrix-m4.json")["results"]
    manifest = sealed("manifest", "r3-matrix-input.json")["cases"]
    rows = {tuple(r["case"]): r for r in data}
    cases = {(r["round"], r["fmt"], r["mode"], r["route"]): r for r in manifest}
    keys = set(product((1, 2), ("dxf", "dwg"), ("ordinary", "reviewed"), ROUTES))
    require(
        set(rows) == set(cases) == keys and len(data) == len(manifest) == 40,
        "pilot set changed",
    )
    probes = set()
    comparisons = {}
    total = Counter()
    misses = 0
    for key in sorted(keys):
        rnd, fmt, mode, route = key
        if route != "direct":
            continue
        name = f"{rnd}-{fmt}-{mode}"

        def trace(phase, cad, name=name, mode=mode):
            directory = observed / f"{name}-{phase}"
            receipt = read(local(directory / "receipt.json", observed))
            require(
                receipt["mode"] == ("promote" if phase == "initial" else "open")
                and receipt["reviewed"] == (phase == "initial" and mode == "reviewed")
                and receipt["source"] == digest(cad),
                "incorrect trace",
            )
            probes.add(receipt["program"])
            return read(pinned(directory / "out.json", receipt["output"], observed))

        cad = local(base / "inputs" / "SQ1" / fmt / ("A00." + fmt), base)
        probe = trace("initial", cad)
        require(
            not probe["before"]["authors"]
            and not probe["before"]["table"]["pipe_segments"],
            "preexisting author data",
        )
        handles = stable_body(source, probe)
        pairs = direct_pairs(rows[key])
        stages = [trace_span(pair, probe) for pair in pairs]
        counts = inventory(probe)
        first = table_signature(probe["after"], handles, source)
        again = table_signature(probe["repeat"], handles, source)
        require(
            probe["reported"] == counts["eligible"]
            and not probe["added_on_repeat"]
            and first == again,
            "promotion changed on repeat",
        )
        stats = {}
        different = False
        for path_kind in ROUTES:
            k = (*key[:3], path_kind)
            case = cases[k]
            result = rows[k]
            bundle = local(case["pid"], root / "242" / base.name)
            files = list(bundle.parent.iterdir())
            require(
                len(files) == 5
                and {p.name: digest(local(p, bundle.parent)) for p in files}
                == case["files"]
                == result["audit"]["files"],
                "bundle drift",
            )
            snap = case["snapshot"]
            attrs = read(
                pinned(snap["path"], snap["sha256"], root / "254" / base.name)
            )["attrs"]
            lines = pid_lines(bundle, result["alignment"]["frame"])
            ink = [plotted_strokes(pair["path"], lines, attrs) for pair in pairs]
            total.update(ink)
            comparison = matched_sides(first, result)
            stats[path_kind] = {"ink": ink, "delta": comparison}
            if path_kind in ("promoted", "edit", "working"):
                saved = local(
                    bundle.parents[1] / ("saved." + fmt), root / "242" / base.name
                )
                cold = trace(path_kind, saved)
                if path_kind == "working":
                    require(
                        not cold["authors"]
                        and not cold["table"]["pipe_segments"]
                        and (fmt != "dxf" or dxf_table(saved) is None),
                        "unexpected author in working copy",
                    )
                else:
                    signature = table_signature(cold, handles, source)
                    require(signature == first, "different author ports after reload")
                    if fmt == "dxf":
                        independent = complete_signature(
                            dxf_table(saved), handles, source
                        )
                        require(independent == signature, "DXF XRecord disagrees")
                        total["independent"] += 1
                    total["cold_ends"] += len(signature)
            if any(comparison.values()) or ink != ["bound"] * len(pairs):
                different = True
        misses += int(different)
        comparisons[name] = {
            "spans": pairs,
            "observations": stages,
            "admission": counts,
            "paths": stats,
        }
    require(len(probes) == 1 and all(probes), "mixed probes")
    return {
        "ref": seal["ref"],
        "probe": probes.pop(),
        "groups": comparisons,
        "summary": dict(total),
        "different": misses,
        "approved": False,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("observed", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        report = check(
            args.base.resolve(strict=True), args.observed.resolve(strict=True)
        )
        save_new(args.output, report)
    except (OSError, ValueError, KeyError, TypeError, IndexError) as exc:
        print("invalid pilot evidence", type(exc).__name__)
        return 2
    print(
        "groups",
        len(report["groups"]),
        "groups differing from author",
        report["different"],
        report["summary"],
    )
    return int(bool(report["different"]))


if __name__ == "__main__":
    raise SystemExit(main())
