"""Independent #282 audit of DWG-only XML, seeded PID and PDF runs.

Runs have separate directories and externally pinned manifests. This tool
has no manual drawings, answer paths or publication authority as inputs.
"""

from __future__ import annotations

import argparse
import re
import sys
import unicodedata
from collections import Counter
from datetime import datetime
from itertools import pairwise
from pathlib import Path

import pair282 as qa

require = qa.require
MODES = ("xml", "dual", "proof")
ROUTES = tuple(m + n for m in MODES for n in ("1", "2"))


def members(stem, mode):
    require(mode in MODES and re.fullmatch(r"[A-Za-z0-9_-]+", stem), "unexpected mode or stem")
    suffixes = ["_Data.xml", "_Meta.xml", "_Coverage.json"]
    if mode != "xml":
        suffixes.append(".pid")
    if mode == "proof":
        suffixes.append(".pidplot.pdf")
    return {stem + name for name in suffixes}


def bundle(folder, stem, mode, expected):
    root = qa.corpus.checked(folder)
    names = members(stem, mode)
    require(names == {p.name for p in root.iterdir()} == set(expected), "unexpected artifact set")
    result = {name: qa.sha(qa.regular(root / name)) for name in sorted(names)}
    require(result == expected, "artifact differs from receipt")
    return result


def title_basis(left, right):
    if not left or not right:
        if not left and not right:
            return "both_absent"
        return "source_absent" if not left else "output_absent"
    if left == right:
        return "equal"
    a, b = (re.sub(r"[\W_]+", "", unicodedata.normalize("NFKC", s)).upper() for s in (left, right))
    if not a or not b:
        return "different"
    if a == b:
        return "normalized"
    return "contains" if a in b or b in a else "different"


def check_title(source, reported):
    """Keep literal number and revision differences separate from title hints."""
    result = {}
    for field, out in (("number", "drawing_number"), ("title", "drawing_title"), ("revision", "revision")):
        status = title_basis(source.get(field), reported.get(out))
        if field != "title" and status in ("contains", "normalized"):
            status = "different"
        result[field] = status
    return result


def check_status(summary, stem, mode):
    checks = summary["checks_by_sheet"]
    require(
        set(checks) == {stem}
        and checks[stem].get("strict_vendor") == "passed"
        and checks[stem].get("plot") == ("passed" if mode == "proof" else "not_run"),
        "missing or contradictory sheet checks",
    )


def check_route_id(tag, manifest, pins):
    mode = tag[:-1]
    require(
        tag in ROUTES
        and manifest["candidate"] == pins["candidate"]
        and manifest["split"] == pins["plans"][tag[-1]]
        and manifest["mode"] == {"dual": "pid", "proof": "pdf"}.get(mode, mode),
        "wrong run or version",
    )


def saved_order(copies):
    """Suggest only the latest save. Reject ambiguous, naive or conflicting evidence."""
    families = {}
    for row in copies.values():
        try:
            stamp = datetime.fromisoformat(row["saved"])
            if not isinstance(row["index"], str) or not re.fullmatch("[0-9]+", row["index"]):
                return []
            index = int(row["index"])
            key = row["raw"]
        except (TypeError, KeyError, ValueError):
            return []
        if (
            not stamp.tzinfo
            or not key
            or index < 0
            or families.setdefault(key, (stamp, index)) != (stamp, index)
        ):
            return []
    if len(families) < 2:
        return []
    ordered = sorted(families, key=families.get)
    if any(
        families[a][0] >= families[b][0] or families[a][1] >= families[b][1] for a, b in pairwise(ordered)
    ):
        return []
    return sorted(key for key, row in copies.items() if row["raw"] == ordered[-1])


def meaning(data):
    """Remove only generated graphic IDs after validating the two representation edges.

    The blank seed reserves OIDs. Keep every business record, relation UID,
    attribute, direction and the full owner multiplicity across both modes.
    """
    kinds, records, edges, links = (data[k] for k in ("kinds", "records", "edges", "links"))
    doc = data["header"]["DocUID"]
    reps = {k for k, t in kinds.items() if t == qa.pair.REP}
    require(
        reps and reps == links.keys() and kinds.get(doc) == "PIDDrawing",
        "missing drawing or representation",
    )
    require(
        len(records) == len(kinds) + len(edges) and set(records) == set(kinds) | set(edges.values()),
        "unaccounted record",
    )
    business = {}
    for key, kind in kinds.items():
        obj = records[key]
        require(obj["class"] == kind and obj["fields"]["IObject"]["UID"] == key, "detached object")
        if key not in reps:
            business[key] = obj
    drawing_edges = set()
    owners = Counter()
    graphic_ids = set()
    for key, (oid, owner, rid) in links.items():
        require(
            key == rid
            and owner in business
            and owner != doc
            and type(oid) is int
            and oid > 0
            and oid not in graphic_ids,
            "wrong owner or graphic",
        )
        graphic_ids.add(oid)
        require(
            records[key]["fields"]
            == {"IObject": {"UID": key}, "IDrawingRepresentation": {"GraphicOID": str(oid)}},
            "representation carries extra data",
        )
        drawing_edges.update(((qa.pair.DRC, doc, key), (qa.pair.DI, key, owner)))
        owners[owner] += 1
    require(drawing_edges <= edges.keys(), "missing representation edge")
    for (kind, a, b), uid in edges.items():
        edge = records[uid]
        expected = {"IObject": {"UID": uid}, "IRel": {"DefUID": kind, "UID1": a, "UID2": b}}
        require(edge["class"] == "Rel" and edge["fields"] == expected, "unexpected relation payload")
        if (kind, a, b) not in drawing_edges:
            require(
                a in business and b in business and kind not in (qa.pair.DI, qa.pair.DRC),
                "unaccounted graphic edge",
            )
            business[uid] = edge
    return {"header": data["header"], "objects_and_edges": business, "owners": dict(owners)}


def compare(stem, rows):
    require(rows.keys() == set(ROUTES), "missing mode or run")
    issues = []
    require(len({v["input"] for v in rows.values()}) == 1, "source changed")
    good = [v for v in rows.values() if not v["rc"]]
    for mode in MODES:
        a, b = (rows[mode + n] for n in ("1", "2"))
        if a["rc"] or b["rc"]:
            issues.append(mode + "_failed")
        if a != b:
            issues.append(mode + "_unstable")
    if any(v["skipped"] for v in good):
        issues.append("items_skipped")
    for key in ("business", "meta", "coverage", "owners"):
        if len({v[key] for v in good}) > 1:
            issues.append(key + "_changed")
    for n in ("1", "2"):
        a, b = rows["dual" + n], rows["proof" + n]
        if (
            not a["rc"]
            and not b["rc"]
            and any(
                a["files"][stem + ext] != b["files"][stem + ext]
                for ext in (".pid", "_Data.xml", "_Meta.xml")
            )
        ):
            issues.append("plot_changes_export")
            break
    return sorted(set(issues))


def check_counts(data, cv, sm, mode):
    require(sm["sheets"] == [cv] and sm["errors"] == [], "coverage or failure mismatch")
    counts = Counter(data["kinds"].values())
    rel = Counter(t for t, _, _ in data["edges"])
    n = len(data["links"])
    checks = {
        "files_converted": 1,
        "files_failed": 0,
        "pid_files_written": int(mode != "xml"),
        "pdf_files_plotted": int(mode == "proof"),
        "strict_pairs_checked": 1,
        "plots_checked": int(mode == "proof"),
        "total_items_written": len(data["kinds"]) - n - 1,
        "total_relations_written": len(data["edges"]) - 2 * n,
    }
    for key, value in checks.items():
        require(type(sm[key]) is int and sm[key] == value, "incorrect batch counts")
        if key.startswith("total_"):
            require(type(cv[key]) is int and cv[key] == value, "incorrect coverage counts")
    pipes = {
        "pipelines": counts["PIDPipeline"],
        "piping_connectors": counts["PIDPipingConnector"],
        "piping_ports": counts["PIDPipingPort"],
        "process_points": counts["PIDProcessPoint"],
        "piping_branch_points": counts["PIDPipingBranchPoint"],
        "equipment_nozzle_links": rel["EquipmentComponentComposition"],
        "endpoint_connections": rel["PipingEnd1Conn"] + rel["PipingEnd2Conn"],
    }
    require(cv["piping_synthesis"] == pipes, "unexpected piping totals")
    qa.pair.verify_endpoint_coverage(data, cv["pipe_network_census"]["dead_end_attribution"])
    require(("pid_verification" in cv) == (mode != "xml"), "wrong PID route")
    if mode != "xml":
        v = cv["pid_verification"]
        require(
            all(
                type(v[k]) is int and v[k] == n
                for k in (
                    "xml_rep_count",
                    "matched_graphic_oids",
                    "matched_model_uids",
                    "matched_representation_uids",
                )
            ),
            "unaccounted binding",
        )
        require(
            v["a_level_index_consistent"] is True
            and v["spid_matches_doc_uid"] is True
            and all(
                v[k] == []
                for k in ("missing_graphic_oids_in_pid", "missing_model_uids_in_pid", "mismatched_links")
            ),
            "bad PID checks",
        )


def inspect_route(folder, stem, mode, receipt, probe, spec):
    sm = qa.pinned(folder / "summary.json", receipt["summary"])
    out = folder / "out"
    result = {"input": receipt["input"], "rc": receipt["rc"], "files": receipt["files"]}
    require(
        type(result["rc"]) is int
        and sm["files_sha256"] == result["files"]
        and receipt["errors"] == len(sm["errors"]),
        "invalid receipt",
    )
    if result["rc"]:
        require(
            sm["files_converted"] == 0
            and sm["files_failed"] == 1
            and sm["errors"]
            and not sm["sheets"]
            and not result["files"]
            and not (qa.corpus.checked(out).exists() and list(out.iterdir())),
            "bad failure or stale output",
        )
        result["failure"] = qa.failure_evidence(sm["errors"], folder)["error_digest"]
        return result
    bundle(out, stem, mode, result["files"])
    cv = qa.load(out / (stem + "_Coverage.json"))
    data = qa.pair.data_xml(out / (stem + "_Data.xml"))
    meta = qa.pair.check_meta(out / (stem + "_Meta.xml"), data, stem)
    hdr = data["header"]
    require(
        (hdr["DocName"], hdr["Plant"]) == (stem, "P01")
        and (cv["drawing_name"], cv["plant"], cv["doc_uid"]) == (stem, "P01", hdr["DocUID"]),
        "mixed document",
    )
    for role in ("Data", "Meta"):
        p = out / (stem + "_" + role + ".xml")
        require(
            not qa.xml_spec_check.check_xml_bytes(
                p.name, role.lower(), p.read_bytes(), spec, strict=True, expected_plant="P01"
            ),
            "invalid strict XML",
        )
    check_status(sm, stem, mode)
    check_counts(data, cv, sm, mode)
    semantic = meaning(data)
    result.update(
        business=qa.signature(semantic),
        meta=qa.signature(meta),
        owners=qa.signature(semantic["owners"]),
        bindings=len(data["links"]),
        objects=sm["total_items_written"],
        relations=sm["total_relations_written"],
        coverage=qa.signature({k: v for k, v in cv.items() if k != "pid_verification"}),
        skipped=len(cv["skipped_items"]),
        unmapped=cv["confidence_summary"]["unmapped_blocks"],
        classes=dict(Counter(data["kinds"].values())),
        title_block=cv["title_block"],
    )
    if mode != "xml":
        pid = qa.pair.binary_probe(out / (stem + ".pid"), data, probe, None)
        require(not pid["extra_model_links"] and pid["links"] == result["bindings"], "unverified PID")
        result.update(
            geometry=qa.signature(pid["geometry"]), text_count=sum(g[2] == "TEXT" for g in pid["geometry"])
        )
    if mode == "proof":
        pdf = out / (stem + ".pidplot.pdf")
        qa.pair.verify_counts(data, cv, sm, pdf)
        result["pdf"] = qa.pdf_evidence(pdf)
    bundle(out, stem, mode, result["files"])
    require(qa.sha(qa.regular(folder / "summary.json")) == receipt["summary"], "changed summary")
    return result


def validate_scope(cases):
    expected = {"Pilot", "F01"}
    for family, count in ((2, 31), (3, 11), (4, 61)):
        expected.update(f"F{family:02}-S{n:03}" for n in range(1, count + 1))
    require(cases.keys() == expected and cases["Pilot"]["kind"] == "pilot", "wrong input scope")
    kinds = Counter(v["kind"] for v in cases.values())
    require(
        set(kinds) <= {"pilot", "process", "legend", "principle", "flow", "balance"}
        and kinds["process"] == 93
        and kinds["pilot"] == 1,
        "invalid frame class",
    )
    fingerprints = {v["dwg"] for v in cases.values()}
    require(
        len(fingerprints) == len(expected) and all(re.fullmatch("[0-9a-f]{64}", v) for v in fingerprints),
        "ambiguous or missing source digest",
    )


def validate_runs(pins):
    # This intake format captures the absolute split workspace paths in both
    # plans. Identical seals here can indicate one capture presented twice.
    for key, keys in (("reports", set(ROUTES)), ("plans", {"1", "2"})):
        values = pins[key]
        require(
            values.keys() == keys
            and len(set(values.values())) == len(keys)
            and all(re.fullmatch("[0-9a-f]{64}", v) for v in values.values()),
            "missing or reused run",
        )


def audit(roots, manifests, probe, pins):
    """Pins come from separate custody, not the content read during this pass."""
    require(roots.keys() == set(ROUTES) and manifests.keys() == set(ROUTES), "incomplete matrix")
    qa.disjoint([*roots.values(), *manifests.values(), probe])
    require(qa.sha(qa.regular(probe)) == pins["probe"], "wrong probe")
    spec = qa.xml_spec_check.load_spec()
    require(qa.signature(spec) == pins["spec"], "validator drift")
    cases = pins["sources"]
    validate_scope(cases)
    validate_runs(pins)
    entries = {k: {} for k in cases}
    for tag in ROUTES:
        manifest = qa.pinned(manifests[tag], pins["reports"][tag])
        mode = tag[:-1]
        check_route_id(tag, manifest, pins)
        require(
            manifest["rows"].keys() == cases.keys() == {p.name for p in roots[tag].iterdir()},
            "missing frame",
        )
        for stem, row in manifest["rows"].items():
            require(row["input"] == cases[stem]["dwg"], "input replacement")
            entries[stem][tag] = inspect_route(roots[tag] / stem, stem, mode, row, probe, spec)
        print(tag, len(cases), "checked", flush=True)
    findings = {}
    titles = {}
    for stem, rows in entries.items():
        issues = compare(stem, rows)
        if stem != "Pilot" and not rows["xml1"]["rc"]:
            src = cases[stem]
            require(
                "number" in src and "title" in src and "revision" in src, "missing frozen source labels"
            )
            status = check_title(src, rows["xml1"]["title_block"])
            titles[stem] = status
            if status["number"] != "equal":
                issues.append("number_changed")
            if status["revision"] not in ("equal", "both_absent"):
                issues.append("revision_changed")
            if src["kind"] == "process" and status["title"] not in ("equal", "contains", "normalized"):
                issues.append("title_review")
        if issues:
            findings[stem] = issues
    require(
        qa.sha(probe) == pins["probe"] and all(qa.sha(manifests[k]) == pins["reports"][k] for k in ROUTES),
        "receipt drift",
    )
    return {
        "rows": entries,
        "issues": findings,
        "titles": titles,
        "approved": False,
        "blind_verified": False,
        "input": qa.signature(pins),
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("runs", "manifests", "probe", "pins", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--pins-sha", required=True)
    a = parser.parse_args(argv)
    try:
        qa.disjoint([a.runs, a.manifests, a.probe, a.pins, a.out])
        require(not a.out.exists(), "new output only")
        seals = qa.pinned(a.pins, a.pins_sha)
        result = audit(
            {k: a.runs / k for k in ROUTES},
            {k: a.manifests / (k + ".json") for k in ROUTES},
            a.probe,
            seals,
        )
        require(qa.pinned(a.pins, a.pins_sha) == seals, "pins changed")
        qa.save(a.out, result)
        require(qa.load(a.out) == result, "readback failed")
        print("checked", len(result["rows"]), "with unresolved findings", len(result["issues"]))
        return int(bool(result["issues"]))
    except (ValueError, KeyError, IndexError, TypeError, OSError, RuntimeError, AttributeError) as exc:
        print("invalid evidence", type(exc).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
