"""Replay one private, sealed first-sheet matrix. No conversion or external writes.

Receipts are local evidence, never a release or a statement of engineering intent.
Each snapshot must have been taken on a single PID before comparing companion files.
"""

from __future__ import annotations

import argparse
import itertools
import math
import re
from collections import Counter
from pathlib import Path

import pid_candidate
from first_sheet_alignment import align_pilot, compare_routes, valve_capture
from first_sheet_branches import compare_branches, inventory
from first_sheet_components import line_key, observe
from first_sheet_equipment import inspect
from first_sheet_ports import analyze
from first_sheet_source import one, require, save_new
from first_sheet_trace import line_observations
from phase1_network_audit import nominal, pair, valve_rows
from verify_split_exports import SUFFIXES, digest, files, read


def cases():
    return itertools.product(
        (1, 2),
        ("dwg", "dxf"),
        ("ordinary", "reviewed"),
        ("direct", "promoted", "reopened", "edit", "working"),
    )


def case_key(row):
    require(type(row["round"]) is int, "invalid trial")
    return row["round"], row["fmt"], row["mode"], row["route"]


def check_routes(rows):
    require(len(rows) == 40 and {case_key(r) for r in rows} == set(cases()), "missing or repeated case")


def check_edits(rows):
    targets = {}
    for row in rows:
        route, edit = row["route"], row.get("edit")
        if route in {"edit", "working"}:
            require(
                isinstance(edit, list)
                and len(edit) == 2
                and all(isinstance(t, str) and t for t in edit),
                "missing or malformed control",
            )
            require(targets.setdefault(route, edit) == edit, "different control across trials")
        else:
            require(edit is None, "unexpected edit")
    require(
        len(targets) == 2 and targets["edit"][0] != targets["working"][0],
        "controls must edit different valves",
    )


def bundle_digest(pid, expected):
    require(
        pid.suffix == ".pid" and files(pid.parent, {pid.stem + s for s in SUFFIXES}) == expected,
        "five files disagree with sealed case",
    )


def verify_tag_pool(source, actual, edit=None):
    tags = [v["tag"] for v in source]
    require(len(set(tags)) == len(tags), "repeated source tag")
    if edit:
        require(len(edit) == 2 and edit[0] in tags and edit[1] not in tags, "invalid edit")
        tags[tags.index(edit[0])] = edit[1]
    require(Counter(tags) == Counter(actual), "different tag population")


def tally_positions(rows):
    owners = [a["owner"] for a in rows.values() if a["state"] == "owned_rows"]
    require(None not in owners and len(set(owners)) == len(owners), "ambiguous row ownership")
    return dict(assigned=len(owners), unresolved=len(rows) - len(owners))


def check_owners(v, model, sym, frame):
    """Bridge a converter observation to source and native records, without depending on OID order."""
    require(
        sym["sppid_class"] == "PIDPipingComponent"
        and sym["tag"] == v["tag"]
        and sym["tag_handles"] == [int(v["text"], 16)]
        and sorted(sym["member_handles"]) == sorted(int(h, 16) for h in v["members"])
        and model["placement_axis"] == v["axis"],
        "body or label drift",
    )
    at = model["placement"]["at"]
    measured = [(x - t) / frame["scale"] for x, t in zip(at, frame["shift"])]
    residual = math.dist(measured, sym["at"])
    require(residual <= 0.001, "model at a different source location")
    kind = {"BV": "ball", "GLV": "globe"}[v["family"]]
    path = model["placement"]["symbol"]
    require(
        pid_candidate.valve_family(path) == kind and model["model_code"] == kind.title() + " valve",
        "class disagreement",
    )
    number = one(re.findall(r"valve type (\d+)", path.lower()), "unspecified valve view")
    return dict(
        id=v["id"], view=int(number), residual=residual, source_offset=math.dist(sym["at"], v["center"])
    )


def inspect_result(comparison):
    details = {
        flag: sorted(r["id"] + "." + r["side"] for r in comparison["rows"] if flag in r["flags"])
        for flag in ("lost", "lost_peer", "role", "added", "added_peer", "geometry")
    }
    details.update(
        missing_branches=len(comparison["network"]["lost"]),
        additional_branches=len(comparison["network"]["added"]),
        changed_branches=len(comparison["network"].get("changed", [])),
        changed_arms=sum(len(r["arms"]) for r in comparison["network"].get("changed", [])),
    )
    details["consistent"] = not any(details.values()) and all(
        r["flags"] in (["same"], ["unrecorded"]) for r in comparison["rows"]
    )
    return details


def cross_check(a, b):
    """Compare intrinsic fields without using export-local IDs or the one edited tag."""

    def model(q):
        return sorted(
            (v["id"], v["model_code"], v["nominal"], v["placement_axis"]) for v in q["valves"]
        )

    def labels(q):
        return {k: sorted((v["kind"], v["display"]) for v in vs) for k, vs in q["labels"].items()}

    return model(a) == model(b) and labels(a) == labels(b) and a["counts"] == b["counts"]


def checked(item):
    p = Path(item["path"])
    require(
        p.is_absolute() and p.is_file() and not p.is_symlink() and digest(p) == item["sha256"],
        "changed observation",
    )
    return read(p)


def check_storage(rows):
    for paths in (
        [Path(r["pid"]).resolve() for r in rows],
        [Path(r["snapshot"]["path"]).resolve() for r in rows],
    ):
        require(len(set(paths)) == len(rows), "reused physical file across cases")
        observed = [p.stat() for p in paths if p.is_file()]
        require(
            len({(s.st_dev, s.st_ino) for s in observed}) == len(observed), "shared file across trials"
        )


def review_fields(valves, reviews):
    require(len(valves) == len(reviews) == len({x["uid"] for x in reviews}), "review count mismatch")
    for valve in valves:
        c = one((x for x in reviews if x["uid"] == valve["model"]), "no unique valve review")
        require(
            c["tag"] == valve["full_tag"]
            and c["graphic_oids"] == [valve["graphic"]]
            and c["model_value"] == valve["model_code"]
            and c["diameter_value"] == valve["nominal"],
            "coverage valve mismatch",
        )
    return dict(
        unverified=sum(bool(x["unverified_required"]) for x in reviews),
        issues=sum(bool(x["issues"]) for x in reviews),
    )


def label_delta(before, after, edit):
    """Match within the direct/one-label path only, where all other OIDs must stay stable."""
    require(
        all(before[k] == after[k] for k in ("lines", "placements", "labels")),
        "unrelated graphics changed",
    )

    def changed(key):
        a, b = before[key], after[key]
        require(a.keys() == b.keys(), "unrelated object inserted or removed")
        return one((k for k in a if a[k] != b[k]), "expected one changed " + key)

    graphic, text = changed("attrs"), changed("texts")
    old, new = edit

    def without(row, fields):
        return {k: v for k, v in row.items() if k not in fields}

    require(
        without(before["attrs"][graphic], {"model", "rep", "tag"})
        == without(after["attrs"][graphic], {"model", "rep", "tag"}),
        "attribute role changed",
    )
    require(
        without(before["texts"][text], {"value"}) == without(after["texts"][text], {"value"}),
        "label ownership or position changed",
    )
    for obj, tag in ((before, old), (after, new)):
        require(
            str(obj["texts"][text]["owner"]) == graphic
            and obj["texts"][text]["value"] == obj["attrs"][graphic]["tag"] == tag,
            "wrong edited label",
        )
    return graphic


def source_rows(source, observations, labels):
    details = {}
    for i, b in enumerate(source["bubbles"], 1):
        label = f"B{i:02d}"
        text = sorted(int(h, 16) for h in b["labels"])
        circle = int(b["circle"], 16)
        candidates = [s for s in observations["symbols"] if s.get("tag") == b["tag"]]
        matches = [
            s
            for s in candidates
            if sorted(s.get("tag_handles", [])) == text
            and circle in s.get("member_handles", [])
            and s["sppid_class"] == labels[label].get("kind")
        ]
        details[label] = dict(
            source_labels=b["labels"],
            source_circle=b["circle"],
            linked=len(matches) == 1,
            tag_matches=len(candidates),
            recognized=[s.get("member_handles", []) for s in matches],
            declared_labels=[s.get("tag_handles", []) for s in candidates],
            native_owner=labels[label].get("owner"),
            display=labels[label]["state"],
        )
    return details


def verify_case(source, observations, row):
    n, fmt, mode, route = case_key(row)
    pid = Path(row["pid"])
    require(pid.is_absolute(), "relative case path")
    bundle_digest(pid, row["files"])
    snapshot = checked(row["snapshot"])
    edit = row.get("edit")
    require(bool(edit) == (route in {"edit", "working"}), "missing or unexpected edit")
    audit = analyze(source, snapshot, pid, row["plant"], mode == "reviewed", edit)
    xml = pair.data_xml(pid.with_name(pid.stem + "_Data.xml"))
    cv = read(pid.with_name(pid.stem + "_Coverage.json"))
    require(audit["files"] == row["files"], "bundle changed during read")
    verify_tag_pool(source["valves"], [v["name"] for v in valve_rows(xml)], edit)
    equipment = inspect(source, audit, snapshot, cv, xml)
    alignment = align_pilot(source, audit, snapshot, equipment["network"], edit)
    parts = observe(source, audit, snapshot, alignment)
    views = []
    by_id = {v["id"]: v for v in audit["valves"]}
    for v in source["valves"]:
        valve_capture(v, observations["valve_review"])
        sym = one(
            (s for s in observations["symbols"] if s.get("tag") == v["tag"]), "duplicate recognition"
        )
        views.append(check_owners(v, by_id[v["id"]], sym, alignment["frame"]))
    lines = line_observations(source["ink"])
    require(len(lines) == len({a["raw"] for a in lines}) == 9, "wrong pilot line scope")
    names = [
        line_key(pair.name_row(xml, uid)["name"])
        for uid, k in xml["kinds"].items()
        if k == "PIDPipeline"
    ]
    require(Counter(names) == Counter(a["raw"] for a in lines), "different pipe label set")
    positions = tally_positions(alignment["labels"])
    trace = source_rows(source, observations, alignment["labels"])
    connections = [r["binding"] for r in audit["rows"] if r["binding"]]
    for link in connections:
        if link["line"]:
            matched = one(
                (line for line in lines if line["raw"] == line_key(link["line"])), "different line"
            )
            link["source_line_text"] = matched["text"]
            link["source_line_dn"] = matched["dn"]
            link["same_line_size"] = matched["dn"] == nominal(link["segment_dn"])
    profile = dict(
        roles=dict(Counter(r["role"] for r in connections)),
        distinct=dict(Counter(v["distinct_segments"] for v in audit["valves"])),
        sides=dict(Counter(r["state"] for r in audit["rows"])),
        size=dict(Counter(r["size_status"] for r in connections)),
        mapped_lines=sum(r.get("same_line_size", False) for r in connections),
        connectors=audit["counts"]["Piping"],
        branches=len(alignment["branches"]),
        nozzles=len(parts["nozzles"]),
        tee=parts["tee"]["recorded"],
        root=parts["root"]["recorded"],
        labels=positions,
        linked_source_rows=sum(v["linked"] for v in trace.values()),
        bindings=audit["bindings"],
        review=review_fields(audit["valves"], cv["valve_reviews"]),
    )
    return dict(
        case=[n, fmt, mode, route],
        audit=audit,
        alignment=alignment,
        branch_arms=inventory(audit, alignment, xml),
        parts=parts,
        views=views,
        source_rows=trace,
        profile=profile,
        neck_checks=equipment["checks"],
        issues=equipment["issues"],
    )


def replay(manifest):
    check_routes(manifest["cases"])
    check_edits(manifest["cases"])
    check_storage(manifest["cases"])
    require(re.fullmatch("[a-f0-9]{40}", manifest["reference"]), "invalid source revision")
    source = checked(manifest["source"])
    require(source.get("engineering_approved") is False, "wrong source authority")
    observed = {fmt: checked(manifest["recognition"][fmt]) for fmt in ("dwg", "dxf")}
    results = {}
    for row in manifest["cases"]:
        key = case_key(row)
        results[key] = verify_case(source, observed[key[1]], row)
    index = {case_key(row): row for row in manifest["cases"]}
    for key, row in index.items():
        if row.get("edit"):
            base = index[(*key[:3], "direct")]
            results[key]["changed_owner"] = label_delta(
                checked(base["snapshot"]), checked(row["snapshot"]), row["edit"]
            )
    summary = []
    for (n, fmt, mode, route), case in results.items():

        def contrast(ref):
            delta = compare_routes(ref["alignment"], case["alignment"])
            delta["network"]["changed"] = compare_branches(
                ref["branch_arms"], case["branch_arms"], delta["network"]
            )
            return dict(
                report=inspect_result(delta),
                changes=delta,
                fields=cross_check(ref["audit"], case["audit"]),
            )

        direct = contrast(results[n, fmt, mode, "direct"])
        steady = contrast(results[1, "dwg", mode, route])
        case.update(versus_direct=direct, versus_first=steady)
        summary.append(
            dict(
                key=case["case"],
                profile=case["profile"],
                direct=direct["report"],
                repeated=(
                    steady["report"]["consistent"]
                    and steady["fields"]
                    and case["audit"]["files"] == results[1, "dwg", mode, route]["audit"]["files"]
                ),
            )
        )
    return dict(
        reference=manifest["reference"],
        summary=summary,
        results=list(results.values()),
        engineering_approved=False,
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("manifest", type=Path)
    p.add_argument("sha256")
    p.add_argument("output", type=Path)
    args = p.parse_args()
    require(digest(args.manifest) == args.sha256, "case list changed")
    report = replay(read(args.manifest))
    require(digest(args.manifest) == args.sha256, "case list changed during verification")
    save_new(args.output, report)
    print(
        "profiles",
        len(report["summary"]),
        "repeated",
        sum(x["repeated"] for x in report["summary"]),
        "direct-route differences",
        sum(not x["direct"]["consistent"] for x in report["summary"]),
        "engineering pending",
    )


if __name__ == "__main__":
    main()
