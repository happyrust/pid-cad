"""Offline #264 comparison of two sealed first-sheet routes.

Only the caller's already-pinned history and independent replay receipts are
inputs. Never launch a converter or open a production document for writing.
Keep the detailed output in the private evidence area.
"""
import argparse
from collections import Counter, defaultdict
from decimal import Decimal
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import re
import sys
from typing import NamedTuple
import xml.etree.ElementTree as ET

import audit_network_sources as source
import phase1_network_audit as network
import recheck_network_sources as replay

pair = network.pair
require = source.require
only = source.only
PORT = "PIDPipingPort"
PIPE = "PIDPipingConnector"
TEE = "PIDPipingBranchPoint"
OFFPAGE = "PIDBranchPoint"
NOZZLE = "PIDNozzle"
COMPONENT = "PIDPipingComponent"
INLINE = "PIDInlineInstrument"
ENDS = {"PipingEnd1Conn": "1", "PipingEnd2Conn": "2"}
FIELDS = ("dn", "line", "peer", "pipe_dn", "slot")
STAGES = ("old", "strict", "direct", "cold")
FLOWS = ("A00", "A00+")
FORMATS = ("dwg", "dxf")
FILES = (".pid", ".pidplot.pdf", "_Data.xml", "_Meta.xml", "_Coverage.json")


def unique(pairs):
    result = {}
    for k, v in pairs:
        require(k not in result, "duplicate key")
        result[k] = v
    return result


def load(text):
    def invalid(_):
        raise ValueError("non-finite number")

    def finite(value):
        number = float(value)
        if not math.isfinite(number):
            invalid(value)
        return number

    return json.loads(text, object_pairs_hook=unique, parse_constant=invalid, parse_float=finite)


def checked_bytes(path, expected):
    file = network.checked(path)
    require(file.is_file() and file.stat().st_nlink == 1, "invalid evidence file")
    data = file.read_bytes()
    require(hashlib.sha256(data).hexdigest() == expected, "wrong evidence digest")
    return data


def sealed_json(path, expected):
    return load(checked_bytes(path, expected).decode("utf-8-sig"))


def parse_parts(values):
    require(values[:2] == ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"], "wrong graph")
    require(len(values) > 2 and all(isinstance(t, str) for t in values), "empty graph")
    # graph_data.rs writes a compact graph as one unnumbered UTF-8 JSON value.
    if len(values) == 3 and not values[2].startswith("part="):
        require(len(values[2].encode("utf-8")) <= 2000, "oversize compact graph")
        graph = load(values[2])
        require(isinstance(graph, dict) and isinstance(graph.get("pipe_segments"), list),
                "invalid compact topology")
        return graph
    pieces = []
    for i, value in enumerate(values[2:]):
        prefix, sep, chunk = value.partition(":")
        require(sep and prefix == f"part={i}" and chunk, "missing or unordered part")
        pieces.append(chunk)
    return load("".join(pieces))


def slot_state(slots, key):
    if key not in slots:
        return "absent"
    return "empty" if slots[key] is None else "bound"


def read_slots(graph, authors):
    """Require an exact inverse for every stored fitting link, including unlabelled runs."""
    require(type(graph["version"]) is int and graph["version"] == 1, "unknown graph")
    fits = unique((f["handle"], f) for f in graph["fittings"])
    runs = unique((r["tag"], r) for r in graph["pipe_runs"])
    offpage = unique((c["handle"], c) for c in graph["connectors"])
    require(set(fits) == {h for h, a in authors.items() if a.get("topology") == "fitting"},
            "author and fitting sets disagree")
    require(not set(fits) & set(offpage), "ambiguous endpoint type")
    slots, reverse = {}, {}
    for h, fit in fits.items():
        a = authors[h]
        names = a["ports"].split(",")
        require(names == ["连接点1", "连接点2"] and set(names) == set(fit["ports"]),
                "unknown fitting port layout")
        run = runs.get(fit["run_tag"])
        require((run is not None or not fit["run_tag"])
                and a.get("owner", "") == (run["handle"] if run else ""), "wrong run owner")
        for i, name in enumerate(names, 1):
            key = h, str(i)
            slots[key] = None
            if (seg := fit["ports"][name]) is not None:
                require(seg and (run is None or seg in run["segments"]), "orphan segment")
                reverse[key] = seg
    for h, a in authors.items():
        if a["props"].get("_sppid_class") == NOZZLE:
            require(a["ports"] == "连接点1" and a["props"].get("_reviewed_receiver"),
                    "missing nozzle review")
            slots[h, "1"] = None
    for seg in graph["pipe_segments"]:
        handle = seg["handle"]
        require(authors.get(handle, {}).get("topology") == "pipe_segment", "dangling segment")
        for end, side in (("start", "1"), ("end", "2")):
            peer = seg[end]["peer"]
            if peer is None:
                continue
            h, _, name = peer.partition(":")
            require(h in authors and name in authors[h].get("ports", "").split(","),
                    "dangling segment peer")
            if h in offpage:
                require(authors[h]["props"].get("_sppid_class") == OFFPAGE, "wrong offpage peer")
                continue
            key = h, name.removeprefix("连接点")
            require(key in slots and slots[key] is None, "unknown or multiply claimed slot")
            if h in fits:
                require(reverse.pop(key, None) == handle and seg["run_tag"] == fits[h]["run_tag"],
                        "non-reciprocal fitting")
            slots[key] = handle, side
    require(not reverse, "reverse link without segment peer")
    return slots


def delta(before, after):
    """Only compare mapped owner/number pairs. Connector IDs are local to a writer."""
    changed = {}
    for k in sorted(before.keys() & after.keys()):
        fields = [f for f in FIELDS if before[k][f] != after[k][f]]
        if fields:
            changed[k] = fields
    return dict(lost=before.keys() - after.keys(), gained=after.keys() - before.keys(),
                changed=changed)


def precisions(value):
    """Possible two-place renderings of an author position stored to four places."""
    require(re.fullmatch(r"-?[0-9]+\.[0-9]{4}", value), "unrecognised coordinate")
    x = Decimal(value)
    return {format(x + Decimal(offset), ".2f") for offset in ("-0.00005", "0.00005")}


def primary(coverage, key):
    # pid_publish/uid.rs. Use existing drawing identifiers exclusively as a consistency check.
    parts = ["ocs/pid-publish/object", coverage["plant"], coverage["drawing_name"], key]
    return hashlib.sha256("\x1f".join(parts).encode()).hexdigest()[:32].upper()


def read_dxf(file, row, reviewed):
    import ezdxf

    doc = ezdxf.readfile(file)
    space = doc.modelspace()
    record = space.block_record.get_extension_dict()["PID_AUTHOR_TOPOLOGY"]
    require(record.dxftype() == "XRECORD" and all(t.code == 1 for t in record.tags), "bad graph")
    parts = [t.value for t in record.tags]
    graph = parse_parts(parts)
    authors, rows = {}, []
    for entity in space:
        if not entity.has_xdata("PID_AUTHOR"):
            continue
        values = entity.get_xdata("PID_AUTHOR")
        require(all(t.code == 1000 and "=" in t.value for t in values), "bad author field")
        rows.append([t.value for t in values])
        a = unique(t.value.split("=", 1) for t in values)
        h = entity.dxf.handle
        require(h not in authors and "props_ref" not in a, "ambiguous or overflowed author")
        a["props"] = load(a["props"] or "{}")
        authors[h] = a
    target = only(h for h, a in authors.items() if a.get("tag_source") == "manual")
    edited = authors[target]
    props = edited["props"]
    require(edited["tag"] == props["_canvas_tag"] == row["new"]
            and props["_source_tag"] == row["old"] and props["_tag_handles"] == row["handle"]
            and edited["tag_status"] == "ok" and edited["type"] == "VALVE"
            and props["_sppid_class"] == COMPONENT, "different edit")
    require(sum(bool(a["props"].get("_reviewed_receiver")) for a in authors.values())
            == (5 if reviewed else 0), "wrong receiver mode")
    check_fitting_labels(graph, authors, target, row["old"])
    return authors, graph, target, rows


def check_fitting_labels(graph, authors, target, old):
    for f in graph["fittings"]:
        h = f["handle"]
        tag = old if h == target else authors[h]["tag"]
        require((f.get("tag") or "") == tag, "unrelated fitting label")


def map_owners(model, coverage, authors, target, old, stage):
    """Reproduce only the two documented UID constructors for this sealed cohort.

    The recognition index alone cannot identify an anonymous symbol. Require
    a unique match on the exact rendered key and a bijection to saved authors.
    """
    require(stage in STAGES, "unknown export stage")
    prefix = "author_doc" if stage == "cold" else "drawing"
    require(coverage["doc_uid"] == primary(coverage, prefix + ":" + coverage["drawing_name"]),
            "unexpected writer")
    groups = defaultdict(list)
    for h, a in authors.items():
        if cls := a["props"].get("_sppid_class"):
            tag = old if h == target and stage in ("old", "direct") else a["tag"]
            groups[cls, tag].append(h)
    classes = {cls for cls, _ in groups}
    linked = {}
    for u, (cls, tag, _) in model.items():
        if cls not in classes:
            continue
        matches = []
        for h in groups[cls, tag]:
            if stage == "cold":
                if primary(coverage, "author_sym:" + h) == u:
                    matches.append(h)
                continue
            x, y = authors[h]["props"]["_at"].split(",")
            for a, b in itertools.product(precisions(x), precisions(y)):
                key = f"sym:{cls}:{tag}:{len(linked)}:{a},{b}"
                if primary(coverage, key) == u:
                    matches.append(h)
        require(len(matches) == 1, "unmapped or ambiguous symbol")
        linked[u] = matches[0]
    require(len(linked) == len(set(linked.values())) == sum(map(len, groups.values())),
            "missing or repeated symbol")
    return linked


def port_graph(model, edges, owners):
    """Extract the physical port number separately from the connector's End1/End2."""
    port_ids = {u for u, rec in model.items() if rec[0] == PORT}
    parents = unique((p, h) for d, p, h in edges if d == "PipingPortComposition")
    lines = unique((p, line) for d, p, line in edges if d == "PipingConnectors")
    require(set(parents) == port_ids, "orphan port or composition")
    for pipe, line in lines.items():
        require(model[pipe][0] == PIPE and model[line][0] == "PIDPipeline"
                and model[line][1], "invalid line membership")
    ends = unique(((pipe, ENDS[d]), p) for d, p, pipe in edges if d in ENDS)
    keys = {}
    for p, h in parents.items():
        n = model[p][1]
        require(h in owners and model[h][0] in (COMPONENT, INLINE, NOZZLE)
                and re.fullmatch("[1-9][0-9]*", n) and p == h + "." + n,
                "bad port or owner")
        keys[p] = owners[h], n
    records = {}
    for (pipe, side), p in ends.items():
        require(model[pipe][0] == PIPE and model[p][0] in (PORT, TEE, OFFPAGE),
                "bad connector end")
        if p not in keys:
            continue
        far = ends.get((pipe, "1" if side == "2" else "2"))
        peer = None
        if far in keys:
            peer = (model[parents[far]][0], *keys[far])
        elif far is not None:
            require(model[far][0] == TEE or far in owners, "unmapped peer")
            # Anonymous tees have no stable CAD handle. Only compare the class here.
            peer = (model[far][0], owners.get(far), None)
        require(keys[p] not in records, "multiple connector ends claim one port")
        records[keys[p]] = dict(connector=pipe, slot=side, peer=peer, dn=model[p][2],
                                pipe_dn=model[pipe][2], line=model[lines[pipe]][1] if pipe in lines else None)
    require(len(records) == len(port_ids), "port missing its connector end")
    return records


def reconcile_counts(model, edges, coverage):
    count = Counter(r[0] for r in model.values())
    by_rel = Counter(d for d, _, _ in edges)
    by_end = Counter(model[a][0] for d, a, _ in edges if d in ENDS)
    numbers = dict(port=count[PORT], connector=count[PIPE], tee=count[TEE],
                   port_end=by_end[PORT], tee_end=by_end[TEE], offpage_end=by_end[OFFPAGE],
                   composition=by_rel["PipingPortComposition"], ends=sum(by_end.values()))
    require(numbers["port"] == numbers["port_end"] == numbers["composition"],
            "unbalanced port inventory")
    require(coverage["piping_synthesis"] == dict(
        pipelines=count["PIDPipeline"], piping_connectors=count[PIPE],
        process_points=count["PIDProcessPoint"], piping_ports=count[PORT],
        piping_branch_points=count[TEE], equipment_nozzle_links=by_rel["EquipmentComponentComposition"],
        endpoint_connections=numbers["ends"]), "coverage synthesis differs from XML")
    dead = coverage["pipe_network_census"]["dead_end_attribution"]
    require(dead["snapped_to_port"] == by_end[PORT] and dead["snapped_to_tee"] == by_end[TEE]
            and dead["snapped_to_offpage"] == by_end[OFFPAGE]
            and sum(dead.values()) == 2 * count[PIPE], "endpoint census differs from XML")
    require(coverage["total_items_written"] == len(model) - count["PIDRepresentation"] - 1
            and coverage["total_relations_written"] == len(edges) - 2 * count["PIDRepresentation"],
            "coverage business totals differ from XML")
    return numbers


def port_interfaces(fields):
    expected = {"IObject", "IConnection", "IPipeCrossSectionItem", "IPipingConnection", "IPipingPort", "IPort"}
    require(set(fields) == expected and all(not fields[t] for t in
            ("IConnection", "IPipingConnection", "IPipingPort", "IPort"))
            and set(fields["IObject"]) <= {"UID", "Name"}
            and set(fields["IPipeCrossSectionItem"]) <= {"NominalDiameter"},
            "unexpected port interface profile")


def raw_model(raw, data, coverage):
    """Cross-check every UID, raw interface and relation without using the pair graph."""
    require(0 < len(raw) <= pair.MAX_XML, "unsafe XML length")
    text = raw.decode("utf-16" if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else "utf-8-sig")
    require("\x00" not in text and not re.search(r"<!\s*(?:ENTITY|DOCTYPE)\b", text, re.I), "unsafe XML")
    root = ET.fromstring(text)
    model, edges, all_ids = {}, {}, set()
    for element in root:
        fields = unique((child.tag, child.attrib) for child in element)
        obj = fields["IObject"]
        u = obj["UID"]
        require(u and u not in all_ids, "duplicate object or relation")
        all_ids.add(u)
        if element.tag == "Rel":
            relation = fields["IRel"]
            edge = tuple(relation[f] for f in ("DefUID", "UID1", "UID2"))
            require(edge not in edges, "duplicate relation")
            edges[edge] = u
        else:
            require(data["kinds"].get(u) == element.tag and data["records"][u]["fields"] == fields,
                    "reader changed model fields")
            if element.tag == PORT:
                port_interfaces(fields)
            dn = fields.get("IPipeCrossSectionItem", {}).get("NominalDiameter", "")
            model[u] = (element.tag, obj.get("Name", ""), dn)
    require(edges == data["edges"] and all_ids == set(data["records"]), "reader omitted records")
    require(root.get("DocUID") == coverage["doc_uid"] == data["header"]["DocUID"]
            and root.get("DocName") == coverage["drawing_name"]
            and root.get("Plant") == coverage["plant"], "wrong coverage identity")
    return model, list(edges)


def paths_from_pid(binary, data, model):
    paths = {}
    by_oid = {g[1]: g for g in binary["geometry"]}
    for oid, item, _ in data["links"].values():
        if model[item][0] != PIPE:
            continue
        row = by_oid[oid]
        require(item not in paths and row[2] in ("LINE", "POLY"), "unknown pipe graphic")
        points = row[3:5] if row[2] == "LINE" else row[3]
        require(len(points) >= 2 and all(len(p) == 2 and all(map(math.isfinite, p)) for p in points),
                "invalid pipe geometry")
        paths[item] = points
    require(len(paths) == sum(c == PIPE for c, _, _ in model.values()), "unbound pipe graphic")
    return paths


def same_stroke(a, side_a, b, side_b):
    """Compare all vertices from the port's end, at the archived coordinate resolution."""
    oriented = b if side_a == side_b else b[::-1]
    return len(a) == len(b) and all(math.dist(p, q) * 1000 <= 0.0001 for p, q in zip(a, oriented))


def same_stored_endpoint(row):
    left, right = row["direct_endpoint"], row["cold_endpoint"]
    fields = ("status", "segment", "side", "peer")
    return left["status"] == "bound" and all(left[k] == right[k] for k in fields)


def compare_paths(before, after, left, right):
    """An identical stroke is evidence of retained geometry, never evidence of a link."""
    def signature(points):
        fwd = tuple(map(tuple, points))
        return min(fwd, fwd[::-1])

    def end(record, paths):
        return paths[record["connector"]][0 if record["slot"] == "1" else -1]

    shapes = Counter(signature(line) for line in right.values())
    result = {}
    for k, row in before.items():
        path = left[row["connector"]]
        dest = after.get(k)
        result[k] = dict(lost=dest is None, same_path_count=shapes[signature(path)],
                         same_end=None if dest is None else end(row, left) == end(dest, right),
                         same_bound_path=None if dest is None else
                         signature(path) == signature(right[dest["connector"]]),
                         same_bound_stroke=None if dest is None else
                         same_stroke(path, row["slot"], right[dest["connector"]], dest["slot"]))
    return result


def from_archive(slots, direct, cold):
    bound = {k for k, v in slots.items() if v}
    tees = [k for k in direct.keys() & cold.keys()
            if direct[k]["peer"] == cold[k]["peer"] == (TEE, None, None)]
    lost = direct.keys() - cold.keys()
    return dict(bound_set_equal=bound == cold.keys(), bound=len(bound),
                missing_bound=sorted(bound - cold.keys()), unbacked=sorted(cold.keys() - bound),
                empty_before_reopen=sorted(k for k in lost if slot_state(slots, k) == "empty"),
                absent_before_reopen=sorted(lost - slots.keys()),
                slot_mismatch=sorted(k for k in bound & cold.keys() if slots[k][1] != cold[k]["slot"]),
                anonymous_tee_pairs=sorted(tees))


class Batch:
    """Only address fixed paths under a pinned, local #264 manifest."""
    def __init__(self, root, digest):
        self.root = network.checked(root)
        manifest = sealed_json(root / "manifest.json", digest)
        require(manifest["format"] == "pid264-v1", "unexpected manifest")
        self.files = manifest["files"]

    def read(self, relative, expected=None):
        key = Path(relative).as_posix()
        require(key in self.files and ".." not in Path(relative).parts
                and not Path(relative).anchor and ":" not in key, "unknown evidence")
        if expected is not None:
            require(expected == self.files[key], "independent receipt disagrees")
        return checked_bytes(self.root / relative, self.files[key])

    def json(self, relative):
        return load(self.read(relative).decode("utf-8-sig"))


def validate_roots(args):
    require(all(p.is_absolute() and ".." not in p.parts and not p.drive.startswith("\\\\")
                for p in (args.history, args.current, args.out)), "absolute local evidence paths required")
    roots = [network.checked(x) for x in (args.history, args.current, args.out)]
    require(all(p.is_dir() for p in roots[:2]) and not roots[2].exists()
            and roots[2].parent.is_dir(), "bad inputs or existing output")
    for a, b in itertools.permutations(roots, 2):
        require(not a.resolve().is_relative_to(b.resolve()), "overlapping evidence roots")


class Stage(NamedTuple):
    summary: dict
    ports: dict
    paths: dict
    junctions: dict
    header: tuple


def read_bundle(batch, folder, expected, stage, authors, target, edit, reviewed, probe):
    stem = edit["stem"]
    output = folder / "out"
    if stage == "strict":
        output = folder / "result/out"
    require(set(expected["hashes"]) == set(FILES), "incomplete five-file receipt")
    require({f.name for f in network.checked(batch.root / output).iterdir()}
            == {stem + ext for ext in FILES}, "unexpected bundle contents")
    blobs = {ext: batch.read(output / (stem + ext), expected["hashes"][ext]) for ext in FILES}
    c = load(blobs["_Coverage.json"].decode("utf-8-sig"))
    require(c["drawing_name"] == stem and bool(c.get("receiver_review")) == reviewed
            and c.get("working_copy") is None, "wrong route")
    root = batch.root / output
    data = pair.data_xml(root / (stem + "_Data.xml"))
    pair.check_meta(root / (stem + "_Meta.xml"), data, stem)
    model, edges = raw_model(blobs["_Data.xml"], data, c)
    counts = reconcile_counts(model, edges, c)
    owners = map_owners(model, c, authors, target, edit["old"], stage)
    ports = port_graph(model, edges, owners)
    label = edit["new" if stage in ("cold", "strict") else "old"]
    source.check_xml(data, label, expected["value"])
    binary = pair.binary_probe(root / (stem + ".pid"), data, probe, os.environ.copy())
    require(not binary["extra_model_links"] and binary["links"] == expected["bindings"],
            "PID and XML binding mismatch")
    paths = paths_from_pid(binary, data, model)
    for ext in FILES:
        batch.read(output / (stem + ext), expected["hashes"][ext])
    reviews = c.get("valve_reviews", [])
    valve_ids = {u for u, h in owners.items() if authors[h]["type"] == "VALVE"}
    if stage in ("direct", "cold"):
        require(Counter(r["uid"] for r in reviews) == Counter(valve_ids), "missing valve review")
    info = dict(counts=counts, symbols=len(owners), bindings=binary["links"],
                key="author_doc" if stage == "cold" else "drawing",
                verified_kinds=sum(bool(r.get("kind")) for r in reviews),
                unconfirmed=sum("type_unconfirmed" in r["issues"] for r in reviews))
    header = tuple(data["header"][k] for k in ("CompSchema", "SchemaVersion", "DocName", "Plant",
                                                "SoftwareVersion", "Version", "ToolID"))
    return Stage(info, ports, paths, junctions(model, edges, owners, paths), header)


def trace_end(row, paths, graph):
    """Only for these sealed 1 mm/unit plots. Reject ambiguous coincidence."""
    p = paths[row["connector"]][0 if row["slot"] == "1" else -1]
    point = tuple(v * 1000 for v in p)
    matches = [(s["handle"], side, s[end]["peer"]) for s in graph["pipe_segments"]
               for end, side in (("start", "1"), ("end", "2"))
               if math.dist(point, s[end]["point"]) <= 0.0001]
    if len(matches) != 1:
        return dict(status="ambiguous" if matches else "absent", point=point)
    handle, side, peer = matches[0]
    return dict(status="bound" if peer else "empty", point=point, segment=handle, side=side, peer=peer)


def trace_stored(records, paths, graph, slots):
    checked = 0
    for key, record in records.items():
        if not slots.get(key):
            continue
        pos = trace_end(record, paths, graph)
        require(pos["status"] == "bound" and (pos["segment"], pos["side"]) == slots[key]
                and pos["peer"] == key[0] + ":连接点" + key[1], "wrong saved endpoint or scale")
        checked += 1
    require(checked > 0, "no geometric control")
    return checked


def drawing_segments(path):
    """Index only straight source strokes, including straight polyline spans."""
    import ezdxf

    doc = ezdxf.readfile(path)
    strokes = []
    for ent in doc.modelspace():
        if ent.dxftype() == "LINE":
            pts = [tuple(ent.dxf.start)[:2], tuple(ent.dxf.end)[:2]]
        elif ent.dxftype() == "LWPOLYLINE" and not ent.has_arc:
            pts = list(ent.get_points("xy"))
            if ent.closed:
                pts.append(pts[0])
        else:
            continue
        strokes.extend((ent.dxf.handle, x, y) for x, y in zip(pts, pts[1:]))
    return strokes, {e.dxf.handle: e.dxftype() for e in doc.modelspace()}


def source_trace(path, original, table, cold):
    """Demand both endpoints on one source span. Never choose a nearest object."""
    require(len(path) == 2, "not a single source span")
    a, b = [tuple(v * 1000 for v in p) for p in path]

    def match(left, right):
        return min(max(math.dist(a, x), math.dist(b, y))
                   for x, y in ((left, right), (right, left))) <= 0.0001

    raw = [h for h, x, y in original if match(x, y)]
    persisted = [h for h, x, y in table if match(x, y)]
    written = [k for k, pts in cold.items() if len(pts) == 2
               and match(*[tuple(v * 1000 for v in p) for p in pts])]
    require(len(raw) == 1 and (not persisted or persisted == raw) and len(written) <= 1,
            "unconfirmed source or ambiguous span")
    return dict(source=raw[0], below_two=math.dist(a, b) < 2.0,
                in_table=bool(persisted), in_cold=bool(written),
                cold_connector=written[0] if written else None)


def loss_details(rows, stages, graph, authors, original, member_types):
    table = [(s["handle"], s["start"]["point"], s["end"]["point"]) for s in graph["pipe_segments"]]
    spans, absent, unpaired = {}, set(), set()
    for r in rows:
        if not r["lost"]:
            continue
        h = r["owner"]
        key = r["stages"]["direct"]["connector"]
        trace = source_trace(stages["direct"].paths[key], original, table, stages["cold"].paths)
        require(spans.setdefault(key, trace) == trace, "inconsistent shared segment")
        props = authors[h]["props"]
        require(h in member_types and all(m in member_types for m in props["_member_handles"].split(",")),
                "missing source member")
        r["owner_entity"] = member_types[h]
        r["has_model_marker"] = "_valve_model" in props
        path = props.get("_symbol_path", "").replace("\\", "/").lower()
        r["control_valve"] = props["_sppid_class"] == INLINE and "/control valves/" in path
        r["source_span"] = trace
        if not trace["in_table"]:
            absent.add(key)
        elif r["direct_endpoint"]["status"] == "empty":
            unpaired.add(key)
    return dict(distinct_spans=len(spans), absent_spans=len(absent),
                absent_below_two=sum(spans[k]["below_two"] for k in absent),
                unpaired_spans=len(unpaired), present_in_cold=sum(x["in_cold"] for x in spans.values()))


def junctions(model, edges, owners, paths):
    """Non-port ends. Retain the adjacent vertex to compare local arms independently."""
    tees, other, used, by_end = defaultdict(list), {}, set(), {}
    for d, uid, pipe in edges:
        if d not in ENDS:
            continue
        side = ENDS[d]
        require((pipe, side) not in used, "duplicate occupied end")
        used.add((pipe, side))
        cls = model[uid][0]
        if cls == TEE:
            by_end[pipe, side] = uid
            pts = paths[pipe]
            tees[uid].append(tuple(tuple(v * 1000 for v in pt)
                                   for pt in (pts[:2] if side == "1" else pts[::-1][:2])))
        elif cls == OFFPAGE:
            h = owners[uid]
            require(h not in other, "ambiguous offpage symbol")
            other[h] = dict(connector=pipe, slot=side)
    require(set(tees) == {u for u, row in model.items() if row[0] == TEE}
            and all(len(arms) == 3 for arms in tees.values()), "unexpected tee degree")
    return dict(tees=tees, offpage=other, occupied=used, by_end=by_end)


def same_arms(left, right):
    return len(left) == len(right) == 3 and any(
        all(math.dist(x, y) <= 0.0001 for a, b in zip(left, order) for x, y in zip(a, b))
        for order in itertools.permutations(right))


def changed_tee_peers(keys, direct, cold, before, after):
    """Compare the junction actually referenced by the opposite connector end."""
    def arms(row, junction):
        other = "1" if row["slot"] == "2" else "2"
        uid = junction["by_end"][row["connector"], other]
        return junction["tees"][uid]

    return sorted(k for k in keys if not same_arms(arms(direct[k], before), arms(cold[k], after)))


def junction_delta(before, after, paths, graph):
    old, cold = before["offpage"], after["offpage"]
    missing = sorted(old.keys() - cold.keys())
    empty = [h for h in missing if trace_end(old[h], paths["direct"], graph)["status"] == "empty"]

    def endpoint(table, stage, h):
        row = table[h]
        return paths[stage][row["connector"]][0 if row["slot"] == "1" else -1]

    moved = [h for h in sorted(old.keys() & cold.keys()) if old[h]["slot"] != cold[h]["slot"]
             or math.dist(endpoint(old, "direct", h), endpoint(cold, "cold", h)) * 1000 > 0.0001]
    prior = before["tees"]
    now = after["tees"]
    matched = set()
    gone = []
    stable = 0
    for uid, arms in prior.items():
        point = arms[0][0]
        require(all(math.dist(point, p) <= 0.0001 for p, _ in arms), "dispersed tee")
        candidates = [n for n, group in now.items()
                      if all(math.dist(point, p) <= 0.0001 for p, _ in group)]
        require(len(candidates) <= 1 and not matched.intersection(candidates), "ambiguous tee")
        if candidates:
            matched.add(candidates[0])
            stable += same_arms(arms, now[candidates[0]])
            continue
        free = sum(math.dist(point, tuple(v * 1000 for v in pt)) <= 0.0001
                   for pipe, pts in paths["cold"].items()
                   for side, pt in (("1", pts[0]), ("2", pts[-1]))
                   if (pipe, side) not in after["occupied"])
        gone.append(dict(uid=uid, free_ends_here=free))
    return dict(offpage_lost=missing, offpage_gained=sorted(cold.keys() - old.keys()),
                offpage_empty=empty, offpage_changed=moved, tee_missing=gone, tee_lost_ends=3 * len(gone),
                tee_new=len(now) - len(matched), tee_location_pairs=len(matched),
                tee_matching_arms=stable)


def compare_stages(stages, slots, authors, target, graph, original, member_types):
    require(len({stages[t].header for t in STAGES}) == 1, "different XML header profile")
    base = stages["direct"].ports
    cold = stages["cold"].ports
    for stage in ("old", "strict"):
        other = stages[stage].ports
        require(base.keys() == other.keys() and not delta(base, other)["changed"]
                and all(stages["direct"].paths[base[k]["connector"]]
                        == stages[stage].paths[other[k]["connector"]] for k in base)
                and stages["direct"].summary["counts"] == stages[stage].summary["counts"],
                "earlier output already differs")
    difference = delta(base, cold)
    traces = compare_paths(base, cold, stages["direct"].paths, stages["cold"].paths)
    controls = trace_stored(cold, stages["cold"].paths, graph, slots)
    counts, losses = Counter(), Counter()
    rows = []
    for key in sorted(base.keys() | cold.keys()):
        h, no = key
        a = authors[h]
        group = a["type"] if a["type"] in ("VALVE", "FITTING") else a["props"]["_sppid_class"]
        state = slot_state(slots, key)
        seen = key in difference["lost"]
        if seen:
            losses[group] += 1
            counts[state] += 1
        rows.append(dict(owner=h, port=no, group=group, target=h == target, tagged=bool(a["tag"]),
                         stored=state, binding=slots.get(key), lost=seen, gained=key in difference["gained"],
                         changed=difference["changed"].get(key, []), geometry=traces.get(key),
                         direct_endpoint=trace_end(base[key], stages["direct"].paths, graph) if key in base else None,
                         cold_endpoint=trace_end(cold[key], stages["cold"].paths, graph) if key in cold else None,
                         stages={s: stages[s].ports.get(key) for s in STAGES}))
    peers = Counter(row["stages"]["direct"]["peer"][0] for row in rows
                    if "peer" in row["changed"] and not row["stages"]["cold"]["peer"]
                    and row["stages"]["direct"]["peer"])
    summary = dict(lost=len(difference["lost"]), gained=len(difference["gained"]),
                   geometry_controls=controls,
                   saved_endpoint_states=dict(Counter(r["direct_endpoint"]["status"] for r in rows if r["lost"])),
                   changed=len(difference["changed"]), by_type=dict(losses), by_slot=dict(counts),
                   owners_lost_ports=len({h for h, _ in difference["lost"]}),
                   lost_peers=dict(peers), slot_changes=sum("slot" in r["changed"] for r in rows),
                   retained_path_on_loss=sum(r["lost"] and r["geometry"]["same_path_count"] == 1
                                             for r in rows),
                   target_changes=[(r["port"], r["changed"]) for r in rows if r["target"]],
                   bound_check=from_archive(slots, base, cold))
    summary["source"] = loss_details(rows, stages, graph, authors, original, member_types)
    summary["junctions"] = junction_delta(stages["direct"].junctions, stages["cold"].junctions,
                                          {t: stages[t].paths for t in ("direct", "cold")}, graph)
    summary["changed_tee_peers"] = changed_tee_peers(
        summary["bound_check"]["anonymous_tee_pairs"], base, cold, stages["direct"].junctions, stages["cold"].junctions)
    kept = [r for r in rows if not r["lost"] and not r["gained"]]
    summary["same_stored_endpoint"] = sum(map(same_stored_endpoint, kept))
    summary["resegmented"] = sum(not r["geometry"]["same_bound_stroke"] for r in kept)
    return dict(summary=summary, rows=rows, stages={s: stages[s].summary for s in STAGES})


def check_commands(prior, current, flow, fmt, edit, pins, original, saved):
    old = Path(flow) / fmt
    strict = prior.json(old / "strict/rc.json")
    cold = current.json(old / "cold/rc.json")
    before = prior.json(old / "direct/rc.json")
    after = current.json(old / "direct/rc.json")
    for cmd in (strict, cold, before, after):
        require(type(cmd["rc"]) is int and cmd["rc"] == 0, "unsuccessful archive")
    reviewed = flow == "A00+"
    require(Path(strict["args"][0]).name == "pid_author_replay.exe"
            and strict["args"][1:] == [str(original), pins["seed"], pins["symbols"],
                                     str(saved.parent), edit["old"], edit["new"]]
            + ([pins["receiver"]] if reviewed else []), "wrong save invocation")
    require(Path(cold["args"][0]).name == "pid264_reopen.exe"
            and cold["args"][1:] == [str(saved), edit["stem"], pins["seed"], pins["symbols"],
                                    str(current.root / old / "cold/out")], "unrelated reopen")
    require(re.fullmatch(rb"reopened in process [1-9][0-9]*",
                         current.read(old / "cold/command.log").strip()), "missing cold process")
    for batch, rc in ((prior, before), (current, after)):
        folder = batch.root / old / "direct"
        args = rc["args"]
        require(Path(args[0]).name == "pid_convert.exe" and Path(args[1]) == original
                and args[2:4] == ["--plant", "P01"] and args[4:] == [
                    "--seed-pid", pins["seed"], "--sym-dir", pins["symbols"],
                    "--class-map", pins["mapping"], "--verify-plot", "--out", str(folder / "out"),
                    "--summary-json", str(folder / "summary.json")]
                + (["--reviewed-new-receiver", pins["receiver"]] if reviewed else []),
                "unrelated direct export")


def read_trial(prior, current, records, item, pins, flow, measured, replayed, probe):
    import reopen_port_payload as dwg

    edits = {}
    for fmt in FORMATS:
        record = records[f"{flow}-{fmt}-strict"]
        edit = replay.edit_receipt(item, flow, fmt, record)
        edits[fmt] = edit
        folder = Path(flow) / fmt
        name = folder / "strict/result" / ("saved." + fmt)
        prior.read(name, edit["saved"])
        original = Path(pins["inputs"][item["stem"]][fmt])
        require(original.is_absolute() and ".." not in original.parts
                and original.name == item["stem"] + "." + fmt
                and original.is_relative_to(prior.root.parents[2])
                and network.checked(original).resolve().is_relative_to(prior.root.parents[2].resolve()),
                "original outside local evidence")
        checked_bytes(original, item[fmt])
        check_commands(prior, current, flow, fmt, edit, pins, original, prior.root / name)
    edit = edits["dxf"]
    require(edits["dwg"]["new"] == edit["new"], "different edits")
    base = prior.root / flow
    dxf = base / "dxf/strict/result/saved.dxf"
    authors, graph, target, rows = read_dxf(dxf, edit, flow == "A00+")
    checked_bytes(dxf, edit["saved"])
    remapped = dwg.compare(checked_bytes(base / "dwg/strict/result/saved.dwg", edits["dwg"]["saved"]),
                           rows, graph, parse_parts)
    slots = read_slots(graph, authors)
    drawing = Path(pins["inputs"][item["stem"]]["dxf"])
    original, member_types = drawing_segments(drawing)
    checked_bytes(drawing, item["dxf"])
    comparisons, hashes = [], []
    for fmt in FORMATS:
        folder = Path(flow) / fmt
        historical = measured[flow + "-" + fmt]
        receipts = {"old": historical["direct"], "strict": historical["strict"],
                    "direct": replayed[flow][fmt]["direct"], "cold": replayed[flow][fmt]["cold"]}
        stages = {}
        for stage, receipt in receipts.items():
            batch = prior if stage in ("old", "strict") else current
            path = folder / ("direct" if stage == "old" else stage)
            stages[stage] = read_bundle(batch, path, receipt, stage, authors, target, edits[fmt],
                                        flow == "A00+", probe)
        comparisons.append(compare_stages(stages, slots, authors, target, graph, original, member_types))
        hashes.append({s: v["hashes"] for s, v in receipts.items()})
    require(comparisons[0] == comparisons[1] and hashes[0] == hashes[1], "format mismatch")
    valves = [a["props"] for a in authors.values() if a["type"] == "VALVE"]
    legacy = sum("_valve_model" in p and not {"_valve_kind", "_valve_model_auto",
                 "_legacy_valve_faces"}.intersection(p) for p in valves)
    return dict(comparisons[0], author_records=len(authors), remapped_markers=remapped,
                legacy_valves=legacy, saved_segments=len(graph["pipe_segments"]),
                saved_fittings=len(graph["fittings"]), saved_connectors=len(graph["connectors"]),
                hashes=hashes[0], saved={fmt: edits[fmt]["saved"] for fmt in FORMATS})


def investigate(args):
    validate_roots(args)
    cur, old = args.current, args.history
    idx = sealed_json(cur / "evidence-summary-r3.json", args.current_seal)
    ship = sealed_json(old / "ship-verified.json", args.history_seal)
    require(idx["engineering_approved"] is False and idx["release"] is False
            and ship["verified"] is True and ship["engineering"] is False and ship["release"] is False,
            "wrong technical scope")
    stamps = unique((k.replace("\\", "/"), v) for k, v in ship["files"].items())
    live = old / "live92"
    pins = sealed_json(live / "pins-v2.json", stamps["live92/pins-v2.json"])
    measured = sealed_json(live / "measured23.json", stamps["live92/measured23.json"])
    files = idx["files"]
    joined = Batch(cur / "joined-21b", files["joined-21b/manifest.json"]).json("sources-and-sides.json")
    checked = Batch(cur / "verified-06", files["verified-06/manifest.json"]).json("recheck.json")
    tools = sealed_json(cur / "programs.json", files["programs.json"])
    require(tools["revision"] == joined["mapping_revision"] == source.REVISION
            and joined["historical_revision"] == source.HISTORY
            and joined["pins_seal"] == stamps["live92/pins-v2.json"]
            and joined["measured_seal"] == stamps["live92/measured23.json"]
            and checked["history"] == joined["historical_seal"] == args.history_seal
            and checked["mapping"] == joined["mapping_seal"]
            and checked["programs"] == files["programs.json"]
            and checked["summary"]["engineering_approved"] is False
            and joined["engineering_approved"] is False, "mixed receipt lineage")
    start = sealed_json(cur / "inputs-start.json", files["inputs-start.json"])
    require(start["history"] == checked["history"] and start["mapping"] == checked["mapping"]
            and start["commit"] == source.REVISION and len(checked["rounds"]) == 2,
            "wrong R3 baseline")
    item = joined["instances"]["A00"]["identity"]
    require(item["stem"] == item["token"] == "A00" and item["handle"] == pins["first_label"]
            and dict(only(i for i in pins["samples"] if i["token"] == "A00"),
                     handle=pins["first_label"]) == item, "wrong first drawing")
    require(args.probe == cur / "sealed-tools/pid193_probe.exe", "unknown probe")
    probe = network.checked(args.probe)
    checked_bytes(probe, tools["programs"]["pid193_probe"])
    results, seals = [], []
    for rep in ("1", "2"):
        root = "locked-" + rep
        prior_seal = pins["rounds"][rep]
        digest = files[root + "/manifest.json"]
        require(prior_seal == measured["receipts"][rep]["round"]
                and digest == checked["rounds"][int(rep) - 1], "wrong round")
        prior, current = Batch(live / ("round" + rep), prior_seal), Batch(cur / root, digest)
        run = current.json("run.json")
        require(run["round"] == rep and run["history"] == args.history_seal
                and run["mapping"] == checked["mapping"] and run["tools"] == checked["programs"]
                and run["programs"] == tools["programs"]
                and run["symbol_lock"] == current.files["symbol-inventory.json"], "different run")
        current.read("symbol-inventory.json", run["symbol_lock"])
        records = prior.json("routes.json")
        results.append({flow: read_trial(prior, current, records, item, pins, flow,
                                         measured["formats"][rep], checked["results"], probe)
                        for flow in FLOWS})
        seals.append((prior_seal, digest))
    require(all(x != y for x, y in zip(*seals)) and results[0] == results[1], "rounds disagree")
    for result in results[0].values():
        require(only({r["owner"] for r in result["rows"] if r["target"]})
                == format(joined["instances"]["A00"]["source"]["symbol"]["entity_handle"], "X"),
                "wrong sealed target owner")
    checked_bytes(probe, tools["programs"]["pid193_probe"])
    checked_bytes(cur / "evidence-summary-r3.json", args.current_seal)
    checked_bytes(old / "ship-verified.json", args.history_seal)
    losses = [{(r["owner"], r["port"], r["group"], r["source_span"]["source"])
               for r in result["rows"] if r["lost"]} for result in results[0].values()]
    return dict(engineering_approved=False, release=False, approved_reexports=0, results=results[0],
                common_missing=len(losses[0] & losses[1]), mode_only_missing=len(losses[0] ^ losses[1]),
                rounds=seals, current=args.current_seal, history=args.history_seal)


def different(result):
    s = result["summary"]
    j = s["junctions"]
    return bool(s["lost"] or s["gained"] or s["changed"] or s["resegmented"] or s["changed_tee_peers"]
                or not s["bound_check"]["bound_set_equal"] or s["bound_check"]["slot_mismatch"]
                or s["same_stored_endpoint"] != s["geometry_controls"]
                or j["tee_missing"] or j["tee_new"] or j["tee_matching_arms"] != j["tee_location_pairs"]
                or j["offpage_lost"] or j["offpage_gained"] or j["offpage_changed"]
                or result["stages"]["direct"]["counts"] != result["stages"]["cold"]["counts"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("history", "current", "out", "probe"):
        parser.add_argument("--" + name, required=True, type=Path)
    for name in ("history-seal", "current-seal"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args()
    try:
        report = investigate(args)
        destination = network.fresh(args.out)
        pair.dump(destination / "reopen-ports.json", report)
        network.seal(destination)
        for i, result in enumerate(report["results"].values(), 1):
            s = result["summary"]
            print("mode", i, "lost", s["lost"], "added", s["gained"], "changed", s["changed"],
                  "stored bindings", s["bound_check"]["bound"], "engineering pending")
        return int(any(map(different, report["results"].values())))
    except Exception as error:
        print("Incomplete sealed comparison:", type(error).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
