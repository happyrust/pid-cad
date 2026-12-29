"""Issue 282: independently recheck sealed drawings without loading a hand-drawn answer.

This is a diagnostic. It never certifies engineering acceptance or blind status.
"""

from __future__ import annotations

import argparse
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree

import olefile
import pair282 as qa
import reconcile282 as rc
import rules282 as rules
import witness282 as witness

require = qa.require
OPPOSITE = {"PipingEnd1Conn": "PipingEnd2Conn", "PipingEnd2Conn": "PipingEnd1Conn"}
ENDS = {*OPPOSITE, "PipingTapOrFitting"}
BRANCHES = {"PIDBranchPoint", "PIDPipingBranchPoint"}
END_OBJECTS = {*BRANCHES, "PIDPipingPort"}
PORT_OWNERS = {"PIDPipingComponent", "PIDInlineInstrument"}


def paths(edges):
    """Local valve sides only. Two local legs do not establish complete connections."""
    return _path_index(edges)[0]


def _path_index(edges):
    """Keep every occupant of each numbered end, even when owned by another object."""
    slots = defaultdict(list)
    owners, ports, connectors, pipelines = (defaultdict(list) for _ in range(4))
    for relation, first, second in edges:
        require(first and second and relation, "missing identity")
        if relation == "PipingPortComposition":
            owners[first].append(second)
            ports[second].append(first)
        elif relation in ENDS:
            connectors[first].append((relation, second))
            if relation in OPPOSITE:
                slots[second, relation].append(first)
        elif relation == "PipingConnectors":
            pipelines[first].append(second)
    result = {}
    for uid, items in ports.items():
        sides = []
        conflict = len(items) > 2
        for port in sorted(set(items)):
            conflict |= len(owners[port]) != 1 or len(connectors[port]) > 1
            for rel, segment in sorted(connectors[port]):
                lines = pipelines[segment]
                conflict |= len(lines) > 1
                if rel in OPPOSITE:
                    conflict |= any(len(slots[segment, end]) > 1 for end in OPPOSITE)
                sides.append([port, rel, segment, lines[0] if len(lines) == 1 else None])
        if conflict:
            state = "multiple"
        elif len(sides) < 2:
            state = "one" if sides else "none"
        else:
            taps = sum(rel == "PipingTapOrFitting" for _, rel, _, _ in sides)
            same = sides[0][2] == sides[1][2]
            if taps == 2:
                state = "inline" if same else "separate_taps"
            elif taps:
                state = "mixed"
            else:
                state = "same_segment" if same else "distinct"
        result[uid] = {
            "state": state,
            "line_ids": [x[3] for x in sides],
            "sides": sides,
            "ports": sorted(set(items)),
        }
    return result, slots, owners, connectors, pipelines


def endpoint_records(classes, edges, candidates):
    """Trace the opposite numbered slot on each observed leg of a D3 candidate.

    Unknown roles on the inspected path require separate review.
    An absent opposite edge is unresolved, never evidence of a legal open end.
    """
    edges = list(edges)
    graph, slots, owners, connectors, pipelines = _path_index(edges)
    records = {}
    affected = set()
    for uid in candidates:
        require(classes.get(uid) == "PIDPipingComponent" and uid not in records, "wrong candidate")
        route = graph.get(uid, {"state": "none", "line_ids": [], "sides": [], "ports": []})
        affected.add(uid)
        for port in route["ports"]:
            require(owners[port] == [uid] and len(connectors[port]) <= 1, "ambiguous valve port")
            affected.add(port)
        peers, peer_objects = [], {}
        for port, relation, segment, _ in route["sides"]:
            affected.add(segment)
            require(len(pipelines[segment]) <= 1, "ambiguous pipeline")
            if relation not in OPPOSITE:
                continue
            far = slots[segment, OPPOSITE[relation]]
            require(slots[segment, relation] == [port] and len(far) <= 1, "occupied slot reused")
            if not far:
                peers.append([port, "missing", None])
                continue
            other = far[0]
            affected.add(other)
            if classes.get(other) == "PIDPipingPort":
                require(len(owners[other]) == len(connectors[other]) == 1, "unresolved peer port")
                owner = owners[other][0]
                kind = "port"
            else:
                require(classes.get(other) in BRANCHES, "unsupported peer")
                owner = None
                kind = "branch"
            peers.append([port, kind, other])
            peer_objects[other] = {"class": classes[other], "owner": owner}
        if not route["ports"]:
            record = "absent"
        elif not route["sides"]:
            record = "unattached"
        elif len(peers) != len(route["sides"]):
            record = "review"
        elif route["state"] == "one":
            record = "single" if len(route["ports"]) == 1 else "partial"
        elif route["state"] == "distinct":
            record = "both"
        else:
            record = "review"
        records[uid] = {
            **route,
            "port_record": record,
            "peers": peers,
            "peer_objects": peer_objects,
        }

    # Check incoming and outgoing edges. Reversed edges would otherwise look absent.
    for relation, first, second in edges:
        if first not in affected and second not in affected:
            continue
        a, b = classes.get(first), classes.get(second)
        if relation == "PipingPortComposition":
            require(a == "PIDPipingPort" and b in PORT_OWNERS, "invalid piping port owner")
        elif relation in ENDS:
            require(a in END_OBJECTS and b == "PIDPipingConnector", "invalid connector end")
        elif relation == "PipingConnectors":
            require(a == "PIDPipingConnector" and b == "PIDPipeline", "invalid pipeline")
    return records


def tag_index(positions):
    index = defaultdict(list)
    seen = set()
    for loc in positions:
        handle = loc["handle"]
        require(handle and handle not in seen, "repeated source handle")
        seen.add(handle)
        key = rules.tag_key(loc["text"].strip())
        if key:
            index[key].append(handle)
    return dict(index)


def title_state(source, reported, labels):
    number = source["number"]
    title = source["title"]
    require(number and title and number in labels and title in labels, "missing source text")
    require(reported.get("drawing_number") == number, "drawing number changed")
    name = reported.get("drawing_title", "")
    if name is None:
        name = ""
    require(isinstance(name, str), "bad title")
    if not name.strip():
        return "missing"
    require(
        name == title or (name.endswith(" " + title) and name[: -(len(title) + 1)] in labels),
        "unsupported title",
    )
    return "present"


def defects(path, hits, model, diameter, graphics, names=None):
    flags = []
    if path["state"] != "distinct":
        flags.append("connection")
    expected = {"distinct": 2, "one": 1}.get(path["state"])
    lines = path["line_ids"]
    if expected and (
        len(lines) != expected
        or not all(lines)
        or (names is not None and not all((names.get(line) or "").strip() for line in lines))
    ):
        flags.append("line")
    if any(kind == "missing" for _, kind, _ in path.get("peers", [])):
        flags.append("peer")
    if not diameter.strip():
        flags.append("diameter")
    if len(graphics) != 1:
        flags.append("drawing")
    if hits != 1:
        flags.append("tag")
    if not model.strip():
        flags.append("type")
    return flags


def exposure_set(lock, roster, additional):
    require(lock["sheets"] and roster and additional, "empty exposure inventory")
    digests = set(additional) | set(lock["pilot"].values()) | set(lock["denied"])
    for view in (lock["sheets"], roster):
        for item in view.values():
            digests.update(item[k] for k in ("dwg", "dxf", "parent"))
    require(all(re.fullmatch("[a-f0-9]{64}", s) for s in digests), "invalid digest")
    return digests


def screen(folder, known):
    """Reject exact reuse, but do not infer independence from different bytes."""
    require(
        all(isinstance(h, str) and re.fullmatch("[0-9a-f]{64}", h) for h in known), "bad exposure digest"
    )
    files = list(qa.corpus.files(folder))
    require(known and files and all(p.suffix.lower() == ".dwg" for p in files), "DWG-only batch required")
    seen = {}
    overlap = []
    for p in files:
        with qa.regular(p).open("rb") as f:
            require(re.fullmatch(rb"AC[0-9]{4}", f.read(6)) and f.read(1), "invalid or empty drawing")
        h = qa.sha(p)
        require(h not in seen, "duplicate input")
        name = p.relative_to(folder).as_posix()
        seen[h] = name
        if h in known:
            overlap.append(name)
    require(
        files == list(qa.corpus.files(folder))
        and all(qa.sha(qa.regular(folder / name)) == h for h, name in seen.items()),
        "changed batch",
    )
    return {"files": seen, "overlap": sorted(overlap), "approved": False, "blind_verified": False}


def frame_keys(second):
    return {"F01"} | {
        f"{family}-S{n:03}"
        for family, count in (("F02", second), ("F03", 11), ("F04", 61))
        for n in range(1, count + 1)
    }


CURRENT = frame_keys(23)
HISTORICAL = frame_keys(31)


def eligible(code):
    """Current frozen revision only. Superseded ordinals must not silently re-enter."""
    return code in CURRENT


def check_frames(rows, expected):
    """The exposure inventory is fixed, even when the incoming batch is new."""
    require(set(rows) == expected, "incomplete or unexpected frame list")
    parents = {}
    for key, row in rows.items():
        require(parents.setdefault(key[:3], row["parent"]) == row["parent"], "inconsistent source parent")
        for field in ("parent", "dwg", "dxf"):
            require(re.fullmatch("[a-f0-9]{64}", row[field]), "invalid source digest")
    require(len(set(parents.values())) == 4, "parent mismatch")
    for field in ("dwg", "dxf"):
        require(len({v[field] for v in rows.values()}) == len(rows), "duplicate split input")


def check_roster(roster):
    check_frames(roster, CURRENT)
    require(
        Counter(v["kind"] for v in roster.values()) == {"legend": 4, "flow": 1, "process": 91},
        "unapproved scope",
    )


def intake_inventory(lock, roster, extra):
    check_roster(roster)
    check_frames(lock["sheets"], HISTORICAL)
    require(
        isinstance(lock["reserved"], list) and sorted(lock["reserved"]) == sorted(lock["sheets"]),
        "incomplete prior reservation",
    )
    require(lock["approved"] is False and lock["blind_verified"] is False, "unexpected prior approval")
    require(set(lock["pilot"]) == {"dwg", "dxf"}, "incomplete pilot inventory")
    for group in (lock["denied"], extra):
        require(isinstance(group, list) and group, "missing exposure list")
    return exposure_set(lock, roster, extra)


def validate(roster, source, receipts):
    check_roster(roster)
    require(set(roster) == set(source), "current roster required")
    selected = {k for k, v in roster.items() if v["kind"] in {"flow", "process"}}
    require(set(receipts) == selected, "missing or unexpected output")
    for k, v in roster.items():
        require(
            v["dxf"] == source[k]["input"] and v["kind"] == source[k]["kind"] and v["n"] == source[k]["n"],
            "source changed",
        )
        if k in selected:
            status = receipts[k]["rc"]
            require(receipts[k]["input"] == v["dwg"] and type(status) is int and status == 0, "wrong trial")
            witness.proof_files(k, receipts[k]["files"])
    return sorted(selected)


def inspect(folder, k, src, labels, receipt, prefixes):
    expected = receipt["files"]
    qa.bundle(folder, k, expected)
    try:
        qa.pdf_evidence(folder / (k + ".pidplot.pdf"))
    except RuntimeError as error:
        raise ValueError("unreadable plotted PDF") from error
    path = folder / (k + "_Data.xml")
    other = qa.pair.data_xml(path)
    qa.pair.check_meta(folder / (k + "_Meta.xml"), other, k)
    xml = ElementTree.parse(path).getroot()
    coverage = qa.load(folder / (k + "_Coverage.json"))
    require(coverage["doc_uid"] == xml.get("DocUID") and coverage["drawing_name"] == k, "document mismatch")
    require(not coverage["skipped_items"], "skipped output")
    view = witness.model_view(xml, k)
    witness.check_model(
        view, other["links"], coverage["total_items_written"], coverage["total_relations_written"]
    )
    witness.check_edges(
        view, [e for e in other["edges"] if e[0] not in ("DwgRepresentationComposition", "DrawingItems")]
    )
    pid = folder / (k + ".pid")
    with olefile.OleFileIO(pid) as doc:
        rules.check_generated_identity(
            doc.get_userdefined_properties("\x05DocumentSummaryInformation"), xml.get("DocUID")
        )
    witness.check_links(view["links"], *rc.native_view(pid))
    title = title_state(src, coverage["title_block"], [v[0] for v in labels])
    notes = rules.annotations(labels)
    locations = tag_index(notes["tags"])
    objects = {x.find("IObject").get("UID"): x for x in xml if x.tag == "PIDPipingComponent"}
    keys = Counter(rules.tag_key(n) for i, n in view["names"].items() if i in objects)
    by_model = defaultdict(list)
    for oid, mid, _ in view["links"].values():
        by_model[mid].append(oid)
    candidates = [
        uid
        for uid in objects
        if (parts := rules.parts(view["names"].get(uid, ""))) and parts["prefix"] in prefixes
    ]
    graph = endpoint_records(view["classes"], view["edges"], candidates)
    results = {}
    for uid, route in graph.items():
        obj = objects[uid]
        name = view["names"].get(uid, "")
        key = rules.tag_key(name)
        handles = locations.get(key, [])
        props = obj.find("IPipingComponent")
        size = obj.find("IPipeCrossSectionItem")
        model = props.get("PipModelCode", "") if props is not None else ""
        diameter = size.get("NominalDiameter", "") if size is not None else ""
        flags = defects(
            route, len(handles) if keys[key] == 1 else None, model, diameter, by_model[uid], view["names"]
        )
        results[uid] = {
            **route,
            "tag": name,
            "handles": handles,
            "type": model,
            "diameter": diameter,
            "flags": sorted(flags),
            "graphics": sorted(by_model[uid]),
        }
    qa.bundle(folder, k, expected)
    return {
        "title": title,
        "objects": len(view["classes"]),
        "relations": len(view["edges"]),
        "bindings": len(view["links"]),
        "items": results,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pins", type=Path, required=True)
    parser.add_argument("--pins-sha", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--roster", type=Path, required=True)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--proof", type=Path)
    modes.add_argument("--intake", type=Path)
    proof_fields = ("source", "rules", "receipts")
    intake_fields = ("prior", "extra")
    for arg in proof_fields + intake_fields:
        parser.add_argument("--" + arg, type=Path)
    args = parser.parse_args(argv)
    try:
        fields, excluded = (intake_fields, proof_fields) if args.intake else (proof_fields, intake_fields)
        require(all(getattr(args, key) is None for key in excluded), "input from another mode")
        inputs = {key: getattr(args, key) for key in ("roster", *fields)}
        require(all(inputs.values()), "missing input")
        qa.disjoint([args.pins, args.out, args.intake or args.proof, *inputs.values()])
        require(not qa.corpus.checked(args.out).exists(), "new output required")
        pins = qa.pinned(args.pins, args.pins_sha)
        require(set(pins) == set(inputs), "unexpected input set")
        docs = {k: qa.pinned(p, pins[k]) for k, p in inputs.items()}
        roster = docs["roster"]
        if args.intake:
            known = intake_inventory(docs["prior"], roster, docs["extra"])
            result = screen(args.intake, known)
        else:
            catalog = docs["rules"]
            require(
                catalog["approved"] is False and set(catalog["sheets"]) == set(roster),
                "rule inventory mismatch",
            )
            # rules282.extract records the convention, CAD and roster digests in this order.
            require(
                isinstance(catalog["inputs"], list)
                and catalog["inputs"][1:] == [pins["source"], pins["roster"]]
                and re.fullmatch("[a-f0-9]{64}", catalog["inputs"][0]),
                "rule inputs do not match sealed sources",
            )
            selected = validate(roster, docs["source"], docs["receipts"])
            for key, sheet in catalog["sheets"].items():
                require(
                    sheet["family"] == key[:3] and sheet["kind"] == roster[key]["kind"],
                    "wrong rule family or role",
                )
            require({p.name for p in args.proof.iterdir()} == set(selected), "unexpected proof folders")
            output = {}
            for k in selected:
                output[k] = inspect(
                    args.proof / k / "out",
                    k,
                    roster[k],
                    docs["source"][k]["labels"],
                    docs["receipts"][k],
                    rules.valve_codes(catalog, k),
                )
            # A previously checked sheet can change while subsequent sheets are being read.
            require({p.name for p in args.proof.iterdir()} == set(selected), "proof folders changed")
            for k in selected:
                qa.bundle(args.proof / k / "out", k, docs["receipts"][k]["files"])
            result = {"sheets": output, "approved": False, "blind_verified": False}
        require(
            all(qa.sha(qa.regular(p)) == pins[k] for k, p in inputs.items())
            and qa.sha(qa.regular(args.pins)) == args.pins_sha,
            "input drift",
        )
        qa.save(args.out, result)
        require(qa.load(args.out) == result, "roundtrip")
        print("independent evidence written without approval")
        return 1
    except (ValueError, TypeError, IndexError, KeyError, OSError, ElementTree.ParseError, AttributeError):
        print("invalid or changed evidence", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
