"""Reconcile the pilot's physical sides, pipe-end roles, hosts and branch evidence.

Requires an independent frozen source table and a native-only PID snapshot.
The result is a private audit, not an engineering decision or a repair tool.
"""

from __future__ import annotations

import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path

from first_sheet_pid import reconcile, standalone, verify_labels
from first_sheet_source import one, require, save_new
from phase1_network_audit import pair
from phase1_network_audit import side as size_check
from verify_split_exports import digest, read

ROLES = {"PipingEnd1Conn": "End1", "PipingEnd2Conn": "End2", "PipingTapOrFitting": "Tap"}
SIDES = {"vertical": ("lower", "upper"), "horizontal": ("left", "right")}
PORT = "PIDPipingPort"
CONNECTOR = "PIDPipingConnector"


def relations(data):
    """Index port ownership and roles, keeping mid-span taps out of endpoint counts."""
    kinds = data["kinds"]
    owner, usage, ends, lines = {}, {}, {}, {}
    for key, a, b in data["edges"]:
        if key == "PipingPortComposition":
            require(
                kinds.get(a) == PORT
                and a not in owner
                and kinds.get(b)
                in {"PIDPipingComponent", "PIDNozzle", "PIDInlineInstrument", "PIDProcessEquipment"},
                "invalid port owner",
            )
            owner[a] = b
        if key == "PipingConnectors":
            require(
                kinds.get(a) == CONNECTOR and kinds.get(b) == "PIDPipeline" and a not in lines,
                "ambiguous pipeline",
            )
            lines[a] = b
        if key not in ROLES:
            continue
        role = ROLES[key]
        require(
            kinds.get(b) == CONNECTOR
            and kinds.get(a) in {PORT, "PIDPipingBranchPoint", "PIDBranchPoint"},
            "invalid piping role",
        )
        if role == "Tap":
            require(kinds[a] == PORT, "invalid tap owner")
        if role != "Tap":
            require((b, role) not in ends, "duplicate end")
            ends[b, role] = a
        if kinds[a] == PORT:
            require(a not in usage, "reused port")
            usage[a] = (role, b)
    require(
        set(owner) == {uid for uid, obj in kinds.items() if obj == PORT}, "missing port composition"
    )
    return owner, usage, ends, lines


def side_of(axis, center, role, points):
    """Infer a physical side only from a noncentral, identified pipe end."""
    if role == "Tap":
        return None
    require(role in ("End1", "End2") and axis in SIDES and len(points) >= 2, "bad pipe geometry")
    tip = points[0 if role == "End1" else -1]
    dim = int(axis == "vertical")
    delta = tip[dim] - center[dim]
    require(math.isfinite(delta) and abs(delta) > 1e-9, "ambiguous contact")
    return SIDES[axis][delta > 0]


def classify_side(now, before):
    if not before:
        return "added" if now else "unrecorded"
    return "same" if now else "lost"


def side_delta(before, after):
    if not before or not after:
        return [classify_side(after, bool(before))]
    fields = (
        "role",
        "port_number",
        "peer_class",
        "peer_tag",
        "line",
        "port_dn",
        "segment_dn",
        "side",
        "size_status",
        "peer_port",
        "valve_dn",
        "model_code",
        "segment_vertices",
    )
    return [k for k in fields if before.get(k) != after.get(k)] or ["same"]


def valve_issues(links, owner):
    """Distinguish a missing side from an invalid, repeated or conflicting connection."""
    issues = set()
    if len(links) < 2:
        issues.add("single" if links else "no_endpoint")
    numbers = [row["port_number"] for row in links]
    if not all(isinstance(n, str) and n.isdecimal() for n in numbers):
        issues.add("missing_number")
    if len(numbers) != len(set(numbers)):
        issues.add("duplicate_number")
    if len({row["segment"] for row in links}) != len(links):
        issues.add("same_segment")
    lines = {row["pipeline"] for row in links}
    if None in lines:
        issues.add("missing_pipeline")
    if len(lines - {None}) > 1:
        issues.add("different_pipelines")
    for row in links:
        if row.get("peer_model") == owner:
            issues.add("self_loop")
        if row["size_status"] != "equivalent":
            issues.add(row["size_status"])
    return sorted(issues)


def verify_five(directory, stem, xml, snapshot):
    path = directory / (stem + ".pid")
    cover = read(directory / (stem + "_Coverage.json"))
    pdf = directory / (stem + ".pidplot.pdf")
    header = xml["header"]
    require(
        cover["doc_uid"] == header["DocUID"]
        and cover["drawing_name"] == stem
        and cover["plant"] == header["Plant"],
        "wrong coverage",
    )
    require(digest(path) == snapshot["pid"], "native file changed")
    expected = {
        stem + suffix for suffix in [".pid", "_Data.xml", "_Meta.xml", "_Coverage.json", ".pidplot.pdf"]
    }
    require({p.name for p in directory.iterdir()} == expected, "missing or extra artifact")
    require(not any(p.is_symlink() or not p.is_file() for p in directory.iterdir()), "invalid output")
    pair.verify_endpoint_coverage(xml, cover["pipe_network_census"]["dead_end_attribution"])
    rel = Counter(k for k, _, _ in xml["edges"])
    model = Counter(xml["kinds"].values())
    counts = {
        "piping_connectors": model[CONNECTOR],
        "piping_ports": model[PORT],
        "piping_branch_points": model["PIDPipingBranchPoint"],
        "equipment_nozzle_links": rel["EquipmentComponentComposition"],
        "endpoint_connections": rel["PipingEnd1Conn"] + rel["PipingEnd2Conn"],
    }
    require(
        all(cover["piping_synthesis"][name] == count for name, count in counts.items()),
        "coverage graph mismatch",
    )
    with pdf.open("rb") as handle:
        require(handle.read(5) == b"%PDF-", "invalid plot")
    import pymupdf

    with pymupdf.open(pdf) as doc:
        require(len(doc) == 1 and doc[0].get_contents(), "empty drawing")
        pixels = doc[0].get_pixmap(colorspace=pymupdf.csGRAY)
        require(min(pixels.samples) < max(pixels.samples), "blank plot")
    return {file.name: digest(file) for file in directory.iterdir()}


def analyze(source, snapshot, path, plant, reviewed=False, edit=None):
    """Every side is kept, including unrecorded ones and separately unresolved taps."""
    require(json.loads(json.dumps(standalone(path))) == snapshot, "changed PID evidence")
    sidecars = reconcile(snapshot, path, plant)
    xml = pair.data_xml(path.with_name(path.stem + "_Data.xml"))
    pair.check_meta(path.with_name(path.stem + "_Meta.xml"), xml, path.stem)
    files = verify_five(path.parent, path.stem, xml, snapshot)
    labels = verify_labels(snapshot, sidecars, source, reviewed, edit)
    owners, uses, ends, lines = relations(xml)
    graph = pair.topology(xml)
    ids = defaultdict(list)
    for oid, (_, model) in sidecars.links.items():
        ids[model].append(oid)

    def graphic(uid):
        return str(one(ids[uid], "missing or ambiguous representation"))

    def dn(uid):
        return xml["records"][uid]["fields"].get("IPipeCrossSectionItem", {}).get("NominalDiameter")

    def name(uid):
        return sidecars.names.get(uid, "") or None

    def other(role):
        return {"End1": "End2", "End2": "End1"}.get(role)

    def trace(port):
        if port not in uses:
            return {"port": port, "port_number": name(port), "role": "Orphan"}
        role, segment = uses[port]
        peer = ends.get((segment, other(role)))
        other_model = owners.get(peer, peer)
        line = lines.get(segment)
        return dict(
            port=port,
            port_number=name(port),
            port_dn=dn(port),
            role=role,
            segment=segment,
            segment_oid=graphic(segment),
            segment_dn=dn(segment),
            pipeline=line,
            line=name(line),
            peer=peer,
            peer_model=other_model,
            peer_class=xml["kinds"].get(other_model),
            peer_tag=name(other_model),
            peer_port=name(peer) if peer in owners else None,
        )

    by_owner = defaultdict(list)
    for port, parent in owners.items():
        by_owner[parent].append(port)
    valves, rows, unresolved = [], [], []
    for origin in source["valves"]:
        code, axis = origin["id"], origin["axis"]
        (obj,) = labels[code]
        model = obj["model"]
        placement = snapshot["placements"][str(obj["graphic"])]
        transform = placement["transform"]
        fields = xml["records"][model]["fields"].get("IPipingComponent", {})
        actual = "vertical" if abs(transform[1]) > abs(transform[0]) else "horizontal"
        inspected = dict(
            id=code,
            graphic=obj["graphic"],
            model=model,
            rep=obj["rep"],
            full_tag=name(model),
            axis=axis,
            placement_axis=actual,
            nominal=dn(model),
            model_code=fields.get("PipModelCode"),
            source_text=origin["text"],
            source_members=origin["members"],
            placement=placement,
            ports=len(by_owner[model]),
            roles=[],
        )
        seen, roles = {}, []
        for port in by_owner[model]:
            link = trace(port)
            roles.append(link["role"])
            if link["role"] not in {"End1", "End2"}:
                unresolved.append(dict(id=code, link=link, reason="no verified physical position"))
                continue
            points = snapshot["lines"][link["segment_oid"]]
            physical = side_of(axis, placement["at"], link["role"], points)
            require(physical not in seen, "two port records on one physical side")
            tip = points[0 if link["role"] == "End1" else -1]
            link.update(
                side=physical,
                valve_dn=dn(model),
                model_code=inspected["model_code"],
                contact=tip,
                segment_vertices=points,
                size_status=size_check(dn(model), link["port_dn"], link["segment_dn"]),
            )
            seen[physical] = link
        inspected["roles"] = sorted(roles)
        inspected["issues"] = valve_issues(list(seen.values()), model)
        inspected["distinct_segments"] = len({link["segment"] for link in seen.values()})
        valves.append(inspected)
        for physical in SIDES[axis]:
            record = seen.get(physical)
            rows.append(
                dict(
                    id=code,
                    side=physical,
                    source=origin["sides"][physical],
                    binding=record,
                    state="recorded"
                    if record
                    else "unassigned"
                    if len(roles) > len(seen)
                    else "unrecorded",
                    engineering="pending",
                )
            )
    require(
        len(rows) == 24
        and len({(r["id"], r["side"]) for r in rows}) == 24
        and len({v["model"] for v in valves}) == 12,
        "pilot coverage",
    )
    nozzles = []
    parent = {}
    for key, left, right in xml["edges"]:
        if key == "EquipmentComponentComposition" and xml["kinds"][left] == "PIDNozzle":
            require(left not in parent, "duplicate nozzle host")
            parent[left] = right
    for uid, kind in xml["kinds"].items():
        if kind == "PIDNozzle":
            oid = graphic(uid)
            nozzles.append(
                dict(
                    uid=uid,
                    graphic=oid,
                    host=parent.get(uid),
                    placement=snapshot["placements"][oid],
                    ports=[trace(p) for p in by_owner[uid]],
                )
            )
    branches = pair.branch_review(graph["segments"]["Piping"])
    specialty = []
    for oid, sym in snapshot["placements"].items():
        key = sym["symbol"].lower()
        if "cleaning tee" in key or "generic body" in key:
            uid = snapshot["attrs"][oid]["model"]
            specialty.append(
                dict(
                    uid=uid,
                    graphic=oid,
                    placement=sym,
                    tag=name(uid),
                    ports=[trace(p) for p in by_owner[uid]],
                )
            )
    return dict(
        schema="pilot-sides-1",
        reviewed=reviewed,
        files=files,
        bindings=len(snapshot["attrs"]),
        labels=labels,
        valves=valves,
        rows=rows,
        unresolved=unresolved,
        nozzles=nozzles,
        branches=branches,
        specialty=specialty,
        equipment=graph["vessels"],
        counts=graph["counts"],
        engineering_approved=False,
    )


def compare(before, after):
    def index(data):
        rows = {(r["id"], r["side"]): r for r in data["rows"]}
        require(len(rows) == len(data["rows"]) == 24, "wrong side population")
        return rows

    left, right = index(before), index(after)
    require(
        set(left) == set(right) and before["reviewed"] == after["reviewed"], "different route scope"
    )
    changes = []
    for key, a in sorted(left.items()):
        b = right[key]
        require(a["source"] == b["source"], "different source geometry")
        changes.append(dict(id=a["id"], side=a["side"], changes=side_delta(a["binding"], b["binding"])))
    return changes


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "snapshot", "pid", "out"):
        p.add_argument(name, type=Path)
    p.add_argument("--source-sha256", required=True)
    p.add_argument("--snapshot-sha256", required=True)
    p.add_argument("--plant", required=True)
    p.add_argument("--reviewed", action="store_true")
    p.add_argument("--edit", nargs=2)
    args = p.parse_args()
    require(
        digest(args.source) == args.source_sha256 and digest(args.snapshot) == args.snapshot_sha256,
        "frozen inputs changed",
    )
    report = analyze(
        read(args.source), read(args.snapshot), args.pid, args.plant, args.reviewed, args.edit
    )
    save_new(args.out, report)
    print(
        "valves",
        len(report["valves"]),
        "sides",
        dict(Counter(r["state"] for r in report["rows"])),
        "roles",
        dict(Counter(role for v in report["valves"] for role in v["roles"])),
        "engineering pending",
    )


if __name__ == "__main__":
    main()
