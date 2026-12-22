"""Check #282 title claims against a frozen, source-only CAD view.

The location checks are diagnostic for this corpus. Never substitute missing
titles, select an engineering revision or grant a release from a text match.
"""

from __future__ import annotations

import argparse
import math
import sys
from collections import Counter
from pathlib import Path

import forward282 as fw
import pair282 as qa

require = qa.require


def finite(value):
    return type(value) in (float, int) and math.isfinite(value)


def check(source, report, labels, bounds):
    """Require the number, the title and any prefix to occur together.

    Distances are fractions of the text extents, independent of DWG units.
    A distant occurrence of the same caption cannot be used as its anchor.
    These tolerances are for the already examined sheets, not for a holdout.
    """
    require(len(bounds) == 4 and all(finite(v) for v in bounds), "invalid text extents")
    x0, y0, x1, y1 = bounds
    require(x0 < x1 and y0 < y1 and finite(x1 - x0) and finite(y1 - y0), "degenerate text extents")
    all_rows = []
    for text, x, y, kind in labels:
        require(
            isinstance(text, str)
            and text.strip()
            and kind in ("TEXT", "MTEXT", "ATTRIB")
            and finite(x)
            and finite(y)
            and x0 <= x <= x1
            and y0 <= y <= y1,
            "invalid source text",
        )
        all_rows.append((text, (x - x0) / (x1 - x0), (y - y0) / (y1 - y0), kind))
    title = source.get("title") or ""
    number = source.get("number") or ""
    value = report.get("drawing_title") or ""
    require(all(isinstance(v, str) for v in (title, number, value)), "bad caption")
    matches = [t for t in all_rows if t[0] == title]
    numbers = [t for t in all_rows if t[0] == number]
    corner = [t for t in all_rows if t[1] >= 0.60 and t[2] <= 0.32]
    local = [t for t in corner if t[0] == title]
    findings = {
        "body_matches": len(matches),
        "local_matches": len(local),
        "number_hits": len(numbers),
        "source_types": sorted({t[3] for t in matches}),
        "approved": False,
        "status": "review",
    }
    if source["kind"] != "process":
        findings["status"] = "scope_pending"
    elif not number or not numbers or report.get("drawing_number") != number:
        findings["status"] = "number_conflict"
    elif not value.strip():
        findings["status"] = "missing"
    elif title.strip() and len(local) == 1:
        _, x, y, _ = local[0]
        near = [t for t in corner if t[0] == number and 0 < math.hypot(x - t[1], y - t[2]) <= 0.12]
        findings["near_number_hits"] = len(near)
        if not near:
            return findings
        if value == title:
            findings["status"] = "literal"
        elif value.endswith(" " + title):
            prefix = value[: -(len(title) + 1)]
            tops = [
                t
                for t in corner
                if t[0] == prefix and abs(x - t[1]) <= 0.025 and 0.004 <= t[2] - y <= 0.035
            ]
            if len(tops) == 1 and prefix.strip() == prefix and prefix not in ("", title, number):
                findings["status"] = "stacked"
    return findings


def cad_text(path, digest):
    """Read only the derived DXF sealed in the DWG-only observation phase."""
    import ezdxf

    qa.check_input(path, {digest}, set())
    drawing = ezdxf.readfile(qa.regular(path))
    labels = []
    for entity in drawing.modelspace():
        kind = entity.dxftype()
        parts = entity.attribs if kind == "INSERT" else [entity] if kind in ("TEXT", "MTEXT") else []
        for part in parts:
            text = part.plain_text().strip()
            if not text:
                continue
            point = part.dxf.insert
            if part.dxftype() == "TEXT":
                anchor = part.dxf.get("align_point")
                if anchor is not None and (anchor.x or anchor.y):
                    point = anchor
            labels.append((text, float(point.x), float(point.y), part.dxftype()))
    require(qa.sha(qa.regular(path)) == digest and labels, "missing or changed CAD labels")
    xs = [t[1] for t in labels]
    ys = [t[2] for t in labels]
    return labels, [min(xs), min(ys), max(xs), max(ys)]


def reported(rows, expected):
    """The six routes must refer to one input and agree on its title fields."""
    require(set(rows) == set(fw.ROUTES), "incomplete title evidence")
    claims = []
    for route in fw.ROUTES:
        trial = rows[route]
        require(trial["input"] == expected and type(trial["rc"]) is int, "wrong source or exit code")
        if trial["rc"]:
            require(
                route.startswith("proof") and trial["files"] == {} and trial["failure"],
                "bad failure receipt",
            )
            continue
        require(isinstance(trial["title_block"], dict), "invalid title block")
        claims.append(trial["title_block"])
    require(claims and all(c == claims[0] for c in claims), "contradictory title claims")
    return claims[0]


def audit(directory, lock, pins, prior):
    fw.validate_scope(pins["sources"])
    fw.validate_runs(pins)
    require(
        lock["contract"] == "issue282-1"
        and prior["input"] == qa.signature(pins)
        and prior["rows"].keys() == pins["sources"].keys(),
        "unrelated report",
    )
    require(
        lock["candidate"]["exe"] == pins["candidate"]
        and lock["sheets"].keys() == pins["sources"].keys() - {"Pilot"},
        "wrong candidate or frame set",
    )
    qa.exact_names(directory, {k + ".dxf" for k in lock["sheets"]})
    sheets = {}
    for key, record in sorted(lock["sheets"].items()):
        src = pins["sources"][key]
        require(
            (record["dwg"], record["kind"]) == (src["dwg"], src["kind"])
            and record["dxf"] not in lock["denied"],
            "detached frame",
        )
        claim = reported(prior["rows"][key], src["dwg"])
        require(fw.check_title(src, claim) == prior["titles"][key], "detached title result")
        if src["kind"] != "process":
            continue
        labels, bounds = cad_text(directory / (key + ".dxf"), record["dxf"])
        sheets[key] = check(src, claim, labels, bounds)
    require(len(sheets) == 93, "unexpected process sheet denominator")
    return {
        "sources": [qa.signature(x) for x in (lock, pins, prior)],
        "sheets": sheets,
        "counts": dict(Counter(v["status"] for v in sheets.values())),
        "approved": False,
        "blind_verified": False,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("derived", "lock", "pins", "audit", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    for key in ("lock", "pins", "audit"):
        parser.add_argument("--" + key + "-sha", required=True)
    args = parser.parse_args(argv)
    try:
        qa.disjoint([args.derived, args.lock, args.pins, args.audit, args.out])
        require(not args.out.exists(), "fresh output required")
        inputs = [(getattr(args, k), getattr(args, k + "_sha")) for k in ("lock", "pins", "audit")]
        result = audit(qa.corpus.checked(args.derived), *(qa.pinned(p, h) for p, h in inputs))
        require(all(qa.sha(qa.regular(p)) == h for p, h in inputs), "changed input")
        qa.save(args.out, result)
        require(qa.load(args.out) == result, "invalid output")
        print("title checks", result["counts"])
        return int(bool(result["counts"].keys() - {"literal", "stacked"}))
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        AttributeError,
        OSError,
        OverflowError,
        RuntimeError,
    ) as exc:
        print("invalid evidence", type(exc).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
