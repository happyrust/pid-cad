"""Issue #282. Apply the confirmed process-only scope to sealed all-sheet observations.

This read-only overlay keeps the original 93-sheet benchmark, the additional
flow sheet, neighbouring principle sheets and excluded diagnostics separate.
Never feeds a reference or an approval into the production recognizer.
"""

from __future__ import annotations

import argparse
import math
import re
import sys
import unicodedata
from collections import Counter, defaultdict
from datetime import date
from pathlib import Path

import forward282 as fw
import pair282 as qa
import reconcile282 as rc
import title282

require = qa.require
CORE = {"process", "flow"}
KINDS = {"process": 93, "flow": 1, "principle": 3, "balance": 3, "legend": 4}


def classify(row):
    kind, label = row["kind"], (row.get("title") or "").strip()
    if kind == "process" and label.endswith("工艺及自控流程图"):
        return "process"
    if kind == "flow" and label.endswith("工艺流程图"):
        return "flow"
    if kind == "principle" and label.endswith("工艺原理流程图"):
        return "principle"
    if (
        kind in {"balance", "legend"}
        and "流程图" not in label
        and (
            not label or (kind == "balance" and "平衡表" in label) or (kind == "legend" and "图例" in label)
        )
    ):
        return "excluded"
    return "conflict"


def card_date(text):
    """Parse full calendar dates. Never infer a date from a file timestamp."""
    if text is None or text == "":
        return None
    require(isinstance(text, str), "invalid date")
    value = unicodedata.normalize("NFKC", text).strip()
    match = re.fullmatch(r"(\d{4})([.,/-])(\d{1,2})\2(\d{1,2})", value)
    if match:
        y, _, m, d = match.groups()
    else:
        match = re.fullmatch(r"(\d{4})年(\d{1,2})月(\d{1,2})日", value)
        require(match, "invalid or partial date")
        y, m, d = match.groups()
    return date(int(y), int(m), int(d)).isoformat()


def positions(labels, bounds):
    x, y, X, Y = bounds
    require(all(title282.finite(a) for a in bounds) and X > x and Y > y, "invalid text extents")
    for text, a, b, kind in labels:
        require(
            isinstance(text, str)
            and title282.finite(a)
            and title282.finite(b)
            and x <= a <= X
            and y <= b <= Y,
            "invalid text",
        )
        u, v = (a - x) / (X - x), (b - y) / (Y - y)
        if 0.60 <= u <= 1 and 0 <= v <= 0.32:
            yield text.strip(), u, v, kind


def source_date(labels, bounds):
    lines = list(positions(labels, bounds))
    markers = [(x, y) for s, x, y, _ in lines if s in ("日期", "DATE")]
    found = set()
    for s, x, y, kind in lines:
        if x < 0.72 or y > 0.13:
            continue
        label = any(0 < x - a < 0.10 and abs(y - b) < 0.012 for a, b in markers)
        if not label and kind != "ATTRIB":
            continue
        if not re.fullmatch(r"\d{4}[.,，/年-]\d{1,2}[.,，/月-]\d{1,2}日?", s):
            continue
        try:
            found.add((card_date(s), "label" if label else "attribute"))
        except ValueError:
            return None, "invalid"
    if not found:
        return None, "missing"
    if len({v for v, _ in found}) != 1:
        return None, "ambiguous"
    return min(found)


def norm(v):
    # Only spacing and Unicode presentation forms. Preserve punctuation and serial digits.
    return "".join(unicodedata.normalize("NFKC", v or "").split())


def card_titles(sheet, labels, bounds):
    lines = list(positions(labels, bounds))
    body = sheet["title"]
    points = [(x, y) for s, x, y, _ in lines if s == body]
    if not body or len(points) != 1:
        return []
    x, y = points[0]
    if not any(s == sheet["number"] and 0 < math.hypot(a - x, b - y) <= 0.12 for s, a, b, _ in lines):
        return []
    above = sorted(
        (b - y, s)
        for s, a, b, _ in lines
        if abs(x - a) <= 0.04
        and 0.004 <= b - y <= 0.055
        and len(norm(s)) >= 3
        and re.search(r"[\u4e00-\u9fff]", s)
    )
    result = [norm(body)]
    # Keep contiguous title lines only. Equally placed alternatives remain unresolved.
    for i, (dy, value) in enumerate(above):
        if i + 1 < len(above) and abs(above[i + 1][0] - dy) < 0.003:
            break
        if dy - (above[i - 1][0] if i else 0) > 0.035:
            break
        result.insert(0, norm(value) + result[0])
    return result


def version_evidence(sheet, record):
    """Use comparable title-block fields only, not filesystem or export dates."""
    a, b = sheet.get("number"), record.get("number")
    if not a or not b or a != b:
        return (
            "number_review" if a and b and a.replace("-", "") == b.replace("-", "") else "number_conflict"
        )
    key = norm(sheet.get("title"))
    if not key or not norm(record.get("title")).endswith(key):
        return "title_review"
    try:
        left, right = (card_date(obj.get("date")) for obj in (sheet, record))
    except ValueError:
        return "invalid_date"
    matches = []
    for field, x, y in (("date", left, right), ("revision", sheet.get("revision"), record.get("revision"))):
        if x in (None, "") or y in (None, ""):
            continue
        if x != y:
            return "conflict"
        matches.append(field)
    return "both" if len(matches) == 2 else matches[0] if matches else "unverified"


def narrow(sheet, records):
    """Preserve same-name copies without comparable version evidence as unresolved alternatives."""
    return sorted(
        k
        for k, v in records.items()
        if version_evidence(sheet, v) in {"date", "revision", "both", "unverified"}
    )


def assess_sheet(frame, observations, labels, bounds, report, refs):
    bucket = classify(frame)
    found, how = source_date(labels, bounds)
    row = {
        "scope": bucket,
        "date": found,
        "date_basis": how,
        "approved": False,
        "source_number": frame["number"],
        "source_title": frame["title"],
        "source_revision": frame["revision"],
        "alerts": sorted(observations),
    }
    if bucket not in CORE | {"principle"}:
        return row
    # Assess what the forward route reported independently of title matching.
    evidence = title282.check({**frame, "kind": "process"}, report, labels, bounds)
    row["output_title"] = evidence["status"]
    if evidence["status"] not in ("literal", "stacked"):
        row["alerts"] = sorted(set(observations) | {"title_review"})
    titles = card_titles(frame, labels, bounds)
    row["card_titles"] = titles
    number = frame["number"]
    exact = sorted(k for k, v in refs.items() if number and number == v["number"])
    relaxed = sorted(
        k for k, v in refs.items() if number and number.replace("-", "") == v["number"].replace("-", "")
    )
    name_hits = {text: sorted(k for k, v in refs.items() if norm(v["title"]) == text) for text in titles}
    byname = next((h for h in name_hits.values() if h), [])
    # Punctuation can differ on an export. Keep the alternate spelling as a
    # review lead only. It must never establish identity or pick an edition.
    loose_names = next(
        (
            hits
            for v in titles
            if (
                hits := sorted(
                    k
                    for k, r in refs.items()
                    if re.sub(r"[/、]", "", norm(r["title"])) == re.sub(r"[/、]", "", v)
                )
            )
        ),
        [],
    )
    row["name_clues"] = loose_names
    row["number_options"] = exact or relaxed
    row["title_options"] = byname
    choices = exact or relaxed or byname or loose_names
    key = choices[0] if len(choices) == 1 else None
    row["basis"] = (
        "ambiguous"
        if len(choices) > 1
        else "exact"
        if exact
        else "separator"
        if relaxed
        else "number_conflict"
        if byname or loose_names
        else "unmatched"
    )
    row["candidate"] = key if key and (exact or relaxed) else None
    row["hint"] = key
    row["review"] = []
    if not row["candidate"] or not exact:
        row["review"].append(row["basis"])
    if not key:
        return row
    ref = refs[key]
    agree = key in byname
    body = norm(frame["title"])
    name_ok = bool(body and norm(ref["title"]).endswith(body))
    row["title_basis"] = (
        "full" if agree else "punctuation" if key in loose_names else "body" if name_ok else "different"
    )
    if row["title_basis"] == "punctuation":
        row["review"].append("title_punctuation")
    if not titles or (not name_ok and key not in loose_names) or (byname and not agree):
        row["review"].append("title_conflict")
    row["date_match"] = (
        ("same" if found == ref["date"] else "different") if found and ref["date"] else "missing"
    )
    if row["date_match"] == "different" or how in ("ambiguous", "invalid"):
        row["review"].append("date_conflict")
    row["revision_label"] = qa.compare_revision(frame["revision"], ref["xml_revision"])
    if row["revision_label"] == "different_revision":
        row["review"].append("revision_label")
    # XML DocRevision is not an engineering drawing revision. Do not use it as one.
    row["version_basis"] = version_evidence({**frame, "date": found}, ref)
    if row["version_basis"] not in {"date", "both", "revision"}:
        row["review"].append("version_pending")
    row["versions"] = narrow({**frame, "date": found}, ref["editions"])
    if (
        "title_conflict" in row["review"]
        or "date_conflict" in row["review"]
        or "title_punctuation" in row["review"]
    ):
        row["versions"] = []
    if len(ref["editions"]) > 1:
        row["review"].append("multiple_editions")
    if row["title_basis"] == "body":
        row["review"].append("title_prefix_pending")
    row["review"].extend(ref["issues"])
    return row


def reference_dates(root, first):
    """Read the printed drawing dates on actual reference exports, never Meta timestamps."""
    import fitz

    exports = first["exports"]
    indexed = defaultdict(list)
    expected = {v["pdf"] for v in exports["artifacts"].values()}
    for path in qa.corpus.files(root):
        if path.suffix.lower() == ".pdf":
            digest = qa.sha(qa.regular(path))
            if digest in expected:
                indexed[digest].append(path)
    results = {}
    for k, item in exports["companion"].items():
        require(
            len(item["candidates"]) == 1 and item["status"] in ("exact", "alias"),
            "unverified reference export",
        )
        entry = exports["artifacts"][item["candidates"][0]]
        digest = entry["pdf"]
        require(len(indexed[digest]) == 1, "reference PDF missing or not unique")
        path = indexed[digest][0]
        with fitz.open(path) as doc:
            require(len(doc) == 1, "expected one reference page")
            page = doc[0]
            w, h = page.rect.width, page.rect.height
            words = [(z[4], z[0], h - z[1], "TEXT") for z in page.get_text("words")]
            results[k] = source_date(words, [0, 0, w, h])
        require(qa.sha(path) == digest, "PDF changed during audit")
    return results


def reference_roster(first, registry, dates, versions):
    objects = first["references"]
    require(
        len(objects) == 94 and objects.keys() == registry.keys() == dates.keys() == versions.keys(),
        "reference range mismatch",
    )
    output = {}
    for k, v in objects.items():
        r = registry[k]
        require(r.get("number") and not r["approved"], "invalid reference")
        source = versions[k]
        require(
            set(source) == {"current", "native", "pack1", "pack2"}
            and source["current"]["raw"] == v["pid"]
            and source["native"]["raw"] == v["native"]
            and source["pack1"]["raw"] == source["pack2"]["raw"],
            "version mismatch",
        )
        number = r["number"]
        base = {"number": number, "title": v["title"], "revision": r["revision"]}
        copies = defaultdict(list)
        for label, record in sorted(source.items()):
            copies[record["raw"]].append(label)
        # A reference PDF is a drawing-level clue. Never propagate its printed date
        # into one of several same-identity PID editions without a proven release link.
        editions = {
            "+".join(parts): {**base, "date": dates[k][0] if len(copies) == 1 else None}
            for parts in copies.values()
        }
        output[k] = {
            **base,
            "date": dates[k][0],
            "date_basis": dates[k][1],
            "xml_revision": v["revision"],
            "issues": v["issues"],
            "editions": editions,
            "later_save": fw.saved_order(source),
        }
    return output


def summarize(rows):
    """Keep unfiltered route findings even when a drawing leaves smart scope."""
    require(
        len(rows) == 104
        and Counter(x["scope"] for x in rows.values())
        == {"process": 93, "flow": 1, "principle": 3, "excluded": 7},
        "unconfirmed scope change",
    )
    by_ref = defaultdict(list)
    for token, row in rows.items():
        if row["scope"] in CORE and row["candidate"]:
            by_ref[row["candidate"]].append(token)
    for group in by_ref.values():
        if len(group) > 1:
            for token in group:
                if "shared" not in rows[token]["review"]:
                    rows[token]["review"].append("shared")
    scope = {}
    for label, allowed in (
        ("legacy", {"process"}),
        ("core", CORE),
        ("principle", {"principle"}),
        ("expanded", CORE | {"principle"}),
        ("excluded", {"excluded"}),
    ):
        chosen = [r for r in rows.values() if r["scope"] in allowed]
        scope[label] = {
            "total": len(chosen),
            "alerts": dict(Counter(key for row in chosen for key in row["alerts"])),
            "titles": dict(Counter(row["output_title"] for row in chosen if "output_title" in row)),
            "number_basis": dict(Counter(row["basis"] for row in chosen if "basis" in row)),
            "source_dates": sum(bool(row["date"]) for row in chosen),
            "title_basis": dict(Counter(row["title_basis"] for row in chosen if "title_basis" in row)),
            "date_match": dict(Counter(row["date_match"] for row in chosen if "date_match" in row)),
            "candidates": sum(bool(row.get("candidate")) for row in chosen),
            "different_references": len({r["candidate"] for r in chosen if r.get("candidate")}),
            "bindings": sum(row["bindings"] for row in chosen),
        }
    return scope


def audit(folder, derived, roots, pins):
    required = {
        "original",
        "lock",
        "current",
        "pairs",
        "frames",
        "registration",
        "versions",
        "forward",
        "results",
    }
    require(isinstance(pins, dict) and pins.keys() == required, "wrong evidence roster")
    sources = {key: qa.pinned(folder / (key + ".json"), pins[key]) for key in sorted(required)}
    old, lock, current = (sources[k] for k in ("original", "lock", "current"))
    rc.validate_inventory(old, lock)
    rc.rebind_catalog(old, current)
    _, _, denied = qa.verify_sources(current, roots)
    require(denied == set(lock["denied"]), "reference boundary changed")
    first, frames, registration, versions, forward, results = (
        sources[k] for k in ("pairs", "frames", "registration", "versions", "forward", "results")
    )
    fw.validate_scope(forward["sources"])
    fw.validate_runs(forward)
    require(
        results["input"] == qa.signature(forward)
        and results["rows"].keys() == forward["sources"].keys()
        and results["approved"] is False
        and results["blind_verified"] is False
        and forward["candidate"] == lock["candidate"]["exe"],
        "wrong forward evidence",
    )
    require(
        frames == first["frames"]
        and frames.keys() == lock["sheets"].keys() == results["titles"].keys()
        and Counter(row["kind"] for row in frames.values()) == KINDS,
        "frame scope differs",
    )
    require(
        registration["sheets"].keys() == frames.keys() and registration["approved"] is False,
        "wrong registry scope",
    )
    qa.exact_names(derived, {k + ".dxf" for k in frames})
    # Fix all original fields before opening any reference export.
    source_view = {}
    for token, row in sorted(frames.items()):
        record = lock["sheets"][token]
        forward_source = forward["sources"][token]
        require(
            record["frame"] == qa.signature({k: v for k, v in row.items() if k not in {"labels", "parent"}})
            and row["parent"] == record["parent"]
            and forward_source["dwg"] == record["dwg"]
            and all(forward_source[k] == row[k] for k in ("kind", "title", "number", "revision"))
            and record["dxf"] not in denied,
            "frame identity mismatch",
        )
        routes = results["rows"][token]
        reported = title282.reported(routes, record["dwg"])
        require(fw.check_title(row, reported) == results["titles"][token], "wrong title evidence")
        labels, bounds = title282.cad_text(derived / (token + ".dxf"), record["dxf"])
        require(row["number"] in {x[0] for x in labels}, "source number not witnessed")
        alerts = fw.compare(token, routes)
        for key in ("revision", "number"):
            if results["titles"][token][key] not in ("equal", "both_absent"):
                alerts.append(key + "_changed")
        if row["kind"] == "process" and results["titles"][token]["title"] not in (
            "equal",
            "contains",
            "normalized",
        ):
            alerts.append("title_review")
        require(sorted(alerts) == sorted(results["issues"].get(token, [])), "unexpected previous findings")
        source_view[token] = (labels, bounds, reported)
    require(
        not results["issues"].get("Pilot") and not fw.compare("Pilot", results["rows"]["Pilot"]),
        "pilot results unresolved",
    )
    reference = reference_roster(
        first, registration["references"], reference_dates(roots["2"], first), versions
    )
    rows = {}
    for token, (labels, bounds, reported) in source_view.items():
        row = assess_sheet(
            frames[token], results["issues"].get(token, []), labels, bounds, reported, reference
        )
        row["bindings"] = results["rows"][token]["dual1"]["bindings"]
        row["skipped"] = results["rows"][token]["dual1"]["skipped"]
        rows[token] = row
    counts = summarize(rows)
    for k, v in reference.items():
        v["links"] = [s for s, r in rows.items() if r["scope"] in CORE and r["candidate"] == k]
    require(all(qa.sha(qa.regular(folder / (k + ".json"))) == v for k, v in pins.items()), "input drift")
    qa.verify_sources(current, roots)
    return {
        "scope": counts,
        "rows": rows,
        "references": reference,
        "source": qa.signature(pins),
        "approved": False,
        "blind_verified": False,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ("folder", "derived", "sq1", "sq2", "sq3", "pins", "out"):
        parser.add_argument("--" + k, required=True, type=Path)
    parser.add_argument("--pins-sha", required=True)
    args = parser.parse_args(argv)
    try:
        roots = {str(n): qa.corpus.checked(getattr(args, "sq" + str(n))) for n in range(1, 4)}
        qa.disjoint([*roots.values(), args.folder, args.derived, args.pins, args.out])
        require(not qa.corpus.checked(args.out).exists(), "new output required")
        pins = qa.pinned(args.pins, args.pins_sha)
        result = audit(qa.corpus.checked(args.folder), qa.corpus.checked(args.derived), roots, pins)
        require(qa.pinned(args.pins, args.pins_sha) == pins, "pin drift")
        qa.save(args.out, result)
        require(qa.load(args.out) == result, "invalid readback")
        print("scope", result["scope"]["core"])
        # This diagnostic does not certify releases, exemptions or blind acceptance.
        return 1
    except (
        ValueError,
        KeyError,
        AttributeError,
        TypeError,
        IndexError,
        RuntimeError,
        OverflowError,
        OSError,
    ) as exc:
        print("invalid evidence", type(exc).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
