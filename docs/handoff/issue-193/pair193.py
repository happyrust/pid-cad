#!/usr/bin/env python3
"""PID-CAD #193 · offline paired export and audit. NOT an SPPID importer."""
import argparse
from collections import Counter, defaultdict
import hashlib
from html import escape
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import quote
import xml.etree.ElementTree as ET

DRC, DI = "DwgRepresentationComposition", "DrawingItems"
REP, DOC = "PIDRepresentation", "PIDDrawing"
ROUTES = ("dwg", "dxf")
MAX_XML = 256 * 1024 * 1024


class AuditError(ValueError):
    pass


def require(ok, why):
    if not ok:
        raise AuditError(why)


def fingerprint(path):
    require(path.is_file() and path.stat().st_size > 0, "missing or empty: " + path.name)
    h = hashlib.sha256()
    with path.open("rb") as fp:
        for block in iter(lambda: fp.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def snapshot_dir(path):
    require(path.is_dir(), "resource folder missing")
    records = []
    for p in sorted(path.rglob("*")):
        require(not (p.is_symlink() and p.is_dir()), "no linked resource directories")
        if p.is_file():
            records.append([p.relative_to(path).as_posix(), fingerprint(p)])
    require(records, "resource folder empty")
    return hashlib.sha256(compact(records).encode()).hexdigest()


def unique_pairs(pairs):
    d = {}
    for key, v in pairs:
        require(key not in d, "duplicate JSON key")
        d[key] = v
    return d


def compact(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, allow_nan=False, separators=(",", ":"))


def readjson(raw):
    def invalid(_):
        raise AuditError("non-finite JSON number")
    return json.loads(raw, object_pairs_hook=unique_pairs, parse_constant=invalid)


def dump(path, obj):
    with path.open("x", encoding="utf-8") as fo:
        json.dump(obj, fo, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False)
        fo.write("\n")


def different(left, right):
    """Per-key changes; absent != empty, order-insensitive across XML siblings."""
    result = []
    for key in sorted(left.keys() | right.keys()):
        if key not in left or key not in right or compact(left[key]) != compact(right[key]):
            result.append({"key": key, "dwg": left.get(key), "dxf": right.get(key),
                           "kind": "only_dxf" if key not in left else "only_dwg" if key not in right else "changed"})
    return result


def flatten(data, path=""):
    flat = {}
    if isinstance(data, dict):
        if not data:
            flat[path] = {}
        for k, v in data.items():
            flat.update(flatten(v, path + "/" + k.replace("~", "~0").replace("/", "~1")))
    else:
        flat[path] = data
    return flat


def parse_xml(path, schema):
    require(0 < path.stat().st_size <= MAX_XML, "XML size")
    raw = path.read_bytes()
    txt = raw.decode("utf-16") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode("utf-8-sig")
    require("\x00" not in txt and not re.search(r"<!\s*(?:ENTITY|DOCTYPE)\b", txt, re.I), "unsupported XML declaration")
    root = ET.fromstring(txt)
    require(root.tag == "Container" and root.get("CompSchema") == schema, "bad XML container or schema")
    require(all(root.get(k, "").strip() for k in ("DocUID", "DocName", "Plant")), "missing XML identity")
    records, edges, kinds = {}, {}, {}
    for node in root.iter():
        require(not (node.text or "").strip() and not (node.tail or "").strip(), "XML text not in expected attribute form")
        require(not any(v for k, v in node.attrib.items() if re.search(r"password|loginpwd|loginuser|secret|token", k, re.I)),
                "unexpected credentials, redaction required")
    for node in root:
        require(not node.attrib and all(len(it) == 0 for it in node), "unexpected XML nesting/attribute")
        parts = {it.tag: dict(it.attrib) for it in node}
        require(len(parts) == len(node), "duplicate interface")
        uid = parts.get("IObject", {}).get("UID", "")
        require(uid and uid == uid.strip() and uid not in records, "missing/duplicate UID")
        records[uid] = {"class": node.tag, "fields": parts}
        if node.tag == "Rel":
            r = parts.get("IRel", {})
            edge = tuple(r.get(k, "") for k in ("DefUID", "UID1", "UID2"))
            require(all(edge) and edge not in edges and edge[1] != edge[2], "invalid/duplicate edge")
            edges[edge] = uid
        else:
            require("IRel" not in parts, "IRel on non-relationship")
            kinds[uid] = node.tag
    require(records and kinds, "no XML objects")
    return dict(root.attrib), records, kinds, edges


def data_xml(path, native=False):
    hdr, rec, kinds, edges = parse_xml(path, "PIDComponent")
    doc = hdr["DocUID"]
    require(kinds.get(doc) == DOC and list(kinds.values()).count(DOC) == 1, "drawing UID does not match")
    require(all(a in kinds and b in kinds for _, a, b in edges), "dangling Data relation")
    reps = {uid for uid, cls in kinds.items() if cls == REP}
    require(reps, "no graphic representations")
    via = {k: [(a, b) for key, a, b in edges if key == k] for k in (DRC, DI)}
    graph = {(doc, rep) for rep in reps}
    if set(via[DRC]) == graph:
        profile = "current"
        owners = via[DI]
    elif native and set(via[DI]) == graph:
        profile = "A01"
        owners = [(rep, obj) for obj, rep in via[DRC]]
    else:
        raise AuditError("inconsistent representation relation profile")
    require(len(owners) == len(reps) and set(x for x, _ in owners) == reps, "non-unique or missing DrawingItems")
    require(all(kinds[y] not in (DOC, REP) for _, y in owners), "bad representation owner")
    links, seen = {}, set()
    for rep, obj in owners:
        raw = rec[rep]["fields"].get("IDrawingRepresentation", {}).get("GraphicOID", "")
        require(raw.isascii() and raw.isdecimal() and int(raw) > 0, "invalid GraphicOID")
        oid = int(raw)
        require(oid not in seen, "reused GraphicOID")
        seen.add(oid)
        links[rep] = [oid, obj, rep]
    return {"header": hdr, "records": rec, "kinds": kinds, "edges": edges, "links": links, "profile": profile}


def check_meta(path, data, name):
    hdr, rec, kinds, edges = parse_xml(path, "DocVersioningComponent")
    for key in ("DocUID", "DocName", "Plant", "Project", "SoftwareVersion", "SchemaVersion", "ToolID", "ToolSignature", "Version"):
        require(hdr.get(key) == data["header"].get(key), "Data/Meta mismatch: " + key)
    require(Counter(kinds.values()) == Counter(("DocumentVersion", "DocumentRevision", "File")), "Meta classes")
    require(not (set(rec) & set(data["records"])), "Data/Meta UID collision")
    idx = {cls: uid for uid, cls in kinds.items()}
    doc, ver, rev, file_uid = hdr["DocUID"], idx["DocumentVersion"], idx["DocumentRevision"], idx["File"]
    require(set(edges) == {("VersionedDoc", doc, ver), ("RevisedDocument", rev, doc), ("FileComposition", file_uid, ver)},
            "Meta revision/file relation")
    require(rec[file_uid]["fields"]["IObject"].get("Name") == name + ".pid", "Meta file name")
    return {"header": hdr, "records": rec}


def name_row(data, uid):
    fields = data["records"][uid]["fields"]
    ident = fields["IObject"]
    tag = fields.get("IPlantItem", {}).get("ItemTag", "").strip()
    old = ident.get("ItemTag", "").strip()
    require(not (tag and old and tag != old), "inconsistent IPlantItem/IObject ItemTag")
    return {"uid": uid, "class": data["kinds"][uid], "item_tag": tag or old,
            "tag_source": "IPlantItem" if tag else "IObject" if old else None,
            "name": ident.get("Name", ""), "fields": {k + "." + attr: value
            for k, obj in fields.items() for attr, value in obj.items() if attr != "UID"}}


def ident(x):
    return x["item_tag"] or x["name"]


def business(data):
    hidden = {REP, DOC, "PIDNote", "PIDPipingPort", "PIDProcessPoint", "PIDSignalPort",
              "PIDPipingBranchPoint", "PIDSignalBranchPoint"}
    return [name_row(data, uid) for uid, cls in sorted(data["kinds"].items()) if cls not in hidden]


def reference_diff(data, ref):
    groups = []
    for source in (data, ref):
        grouped = defaultdict(list)
        for row in business(source):
            grouped[ident(row)].append(row)
        groups.append(grouped)
    left, right = groups
    out = []
    for key in sorted(set(left) | set(right)):
        a, b = left[key], right[key]
        stamp = {"label": key, "platform": [r["uid"] for r in a], "reference": [r["uid"] for r in b]}
        if not key or len(a) > 1 or len(b) > 1:
            stamp["status"] = "unnamed_or_ambiguous"
        elif not a or not b:
            stamp["status"] = "only_platform" if a else "only_reference"
        else:
            x, y = a[0], b[0]
            stamp["basis"] = "item_tag" if x["item_tag"] and y["item_tag"] else "name_candidate"
            stamp["class_pair"] = [x["class"], y["class"]]
            stamp["status"] = "class_conflict" if x["class"] != y["class"] else "candidate_not_truth"
            stamp["fields"] = [{"key": k, "platform": x["fields"].get(k), "reference": y["fields"].get(k)}
                               for k in sorted(set(x["fields"]) | set(y["fields"]))
                               if x["fields"].get(k) != y["fields"].get(k)]
        out.append(stamp)
    return {"reference_profile": ref["profile"], "reference_doc_name": ref["header"]["DocName"],
            "same_drawing_not_asserted": True, "rows": out,
            "signal_evidence": signal_evidence(ref)}


def signal_evidence(data):
    """Index both signal ends and all taps without inferring direction or matching drawings."""
    kinds = data["kinds"]
    owners, ends, taps = {}, defaultdict(dict), defaultdict(set)
    notes, rows = [], []
    used = Counter()
    for key, a, b in data["edges"]:
        x, y = kinds.get(a), kinds.get(b)
        if key == "SignalPortComposition":
            require(x == "PIDSignalPort" and y in
                    {"PIDInstrument", "PIDControlSystemFunction", "PIDInlineInstrument", "PIDNozzle"},
                    "cross-domain signal port owner")
            require(a not in owners, "duplicate signal owner")
            owners[a] = b
        if key in ("SignalEnd1Conn", "SignalEnd2Conn", "SignalTapOrFitting"):
            require(y == "PIDSignalConnector" and
                    (x in {"PIDSignalPort", "PIDSignalBranchPoint"} or
                     (key == "SignalEnd2Conn" and x == "PIDBranchPoint")),
                    "cross-domain signal endpoint")
            if key == "SignalTapOrFitting":
                require(a not in taps[b], "duplicate signal tap")
                taps[b].add(a)
            else:
                end = "1" if key == "SignalEnd1Conn" else "2"
                require(end not in ends[b], "duplicate signal endpoint")
                ends[b][end] = a
        if key in ("PipingEnd1Conn", "PipingEnd2Conn", "PipingTapOrFitting") and x == "PIDSignalPort":
            require(y == "PIDPipingConnector", "invalid piping target for signal port")
            used[a] += 1
            notes.append(["check_signal_port_on_piping", b, a, key])

    def point(port):
        parent = owners.get(port)
        return {"uid": port, "class": kinds[port], "owner_uid": parent, "owner_class": kinds.get(parent)}

    for uid, kind in sorted(kinds.items()):
        if kind != "PIDSignalConnector":
            continue
        pair = ends[uid]
        require(len(set(pair.values())) == len(pair), "same signal endpoint")
        require(taps[uid].isdisjoint(pair.values()), "signal endpoint reused as a tap")
        for port in sorted(set(pair.values()) | taps[uid]):
            if kinds[port] == "PIDSignalPort":
                used[port] += 1
                if port not in owners:
                    notes.append(["signal_port_missing_owner", uid, port])
        if len(pair) != 2:
            notes.append(["signal_missing_end", uid, len(pair)])
        elif owners.get(pair["1"], pair["1"]) == owners.get(pair["2"], pair["2"]):
            notes.append(["signal_same_owner", uid])
        else:
            notes.append(["confirm_signal_direction_and_loop", uid])
        fields = data.get("records", {}).get(uid, {}).get("fields", {})
        direction = fields.get("IConnector", {}).get("FlowDirection", "").strip()
        rows.append({"uid": uid, "ends": {k: point(v) for k, v in sorted(pair.items())},
                     "taps": [point(t) for t in sorted(taps[uid])], "flow_direction": direction or None,
                     "source_geometry": "pending", "loop": "pending", "direction_verified": False})
    for port, kind in sorted(kinds.items()):
        if kind == "PIDSignalPort" and used[port] != 1:
            notes.append(["signal_port_usage", port, used[port]])
    return {"rows": rows, "review": notes}


def signal_review(data):
    return signal_evidence(data)["review"]


def topology(data, receiver=None):
    """Current candidate profile only; do not translate reference relationships."""
    kinds = data["kinds"]
    require(data["profile"] == "current", "cannot infer candidate topology from reference dialect")
    endpoints, ports, pipes, nozzles = defaultdict(dict), {}, {}, {}
    process_points = {}
    signals = signal_evidence(data)
    review = signals["review"]
    signal_rows = {row["uid"]: row for row in signals["rows"]}
    for key, a, b in data["edges"]:
        x, y = kinds[a], kinds[b]
        match = re.fullmatch(r"(Piping|Signal)End([12])Conn", key)
        if match:
            require(y == "PID" + match[1] + "Connector", "end relation target type")
            require(x in {"PIDPipingPort", "PIDBranchPoint", "PIDPipingBranchPoint", "PIDSignalPort", "PIDSignalBranchPoint"},
                    "end relation source type")
            require(match[2] not in endpoints[b], "ambiguous end relation")
            endpoints[b][match[2]] = a
            if match[1] == "Piping" and x.startswith("PIDSignal"):
                review.append(["cross_domain_endpoint", b, a])
        if key in ("PipingPortComposition", "SignalPortComposition"):
            require(x == ("PIDPipingPort" if key.startswith("Piping") else "PIDSignalPort"), "port relation direction")
            require(a not in ports and y not in (REP, DOC, "PIDPipingPort", "PIDSignalPort", "PIDPipingConnector", "PIDSignalConnector"),
                    "invalid or duplicate port owner")
            if key == "PipingPortComposition":
                require(y in {"PIDPipingComponent", "PIDInlineInstrument", "PIDNozzle", "PIDProcessEquipment"}, "unsupported piping port owner")
            ports[a] = b
        if key == "PipingConnectors":
            require(x == "PIDPipingConnector" and y == "PIDPipeline" and a not in pipes, "line association")
            pipes[a] = b
        if key == "EquipmentComponentComposition" and x == "PIDNozzle":
            require(y in {"PIDProcessVessel", "PIDMechanicalEquipment", "PIDProcessEquipment", "PIDHeatTransferEquipment"}
                    and a not in nozzles, "nozzle parent")
            nozzles[a] = b
        if key == "ProcessPointCollection":
            require(x == "PIDProcessPoint" and y == "PIDPipingConnector" and a not in process_points, "process point owner")
            process_points[a] = b
    require(set(process_points) == {uid for uid, kind in kinds.items() if kind == "PIDProcessPoint"}, "orphan process point")
    require(Counter(process_points.values()) == Counter(uid for uid, kind in kinds.items() if kind == "PIDPipingConnector"),
            "expected a unique process point per connector")
    rows = {"Piping": [], "Signal": []}
    port_usage = Counter(a for key, a, _ in data["edges"]
                         if key in ("SignalTapOrFitting", "PipingTapOrFitting") and kinds[a].endswith("Port"))
    for uid, cls in sorted(kinds.items()):
        if cls not in ("PIDPipingConnector", "PIDSignalConnector"):
            continue
        t = cls[3:-9]
        ends = endpoints[uid]
        require(len(ends) < 2 or ends["1"] != ends["2"], "same UID at both ends")
        if len(ends) < 2:
            review.append(["missing_one_end" if ends else "no_end_links", uid])
        if t == "Piping" and uid not in pipes:
            review.append(["no_pipeline", uid])
        row = name_row(data, uid)
        line_dn = row["fields"].get("IPipeCrossSectionItem.NominalDiameter")
        result = {"uid": uid, "label": ident(row), "line_uid": pipes.get(uid), "dn": line_dn, "ends": {}}
        for k, endpoint in ends.items():
            parent = ports.get(endpoint)
            output = {"uid": endpoint, "class": kinds[endpoint], "owner_uid": parent}
            if kinds[endpoint].endswith("Port"):
                port_usage[endpoint] += 1
                dn = name_row(data, endpoint)["fields"].get("IPipeCrossSectionItem.NominalDiameter")
                output["dn"] = dn
                if (t == "Piping" and dn and line_dn and dn != line_dn
                        and compare_nominal_size(dn, line_dn) != "equivalent"):
                    review.append(["check_nominal_diameter", uid, k, endpoint, line_dn, dn])
                if parent:
                    output.update(owner_class=kinds[parent], owner_label=ident(name_row(data, parent)))
            result["ends"][k] = output
        if t == "Signal":
            evidence = signal_rows[uid]
            result.update({key: value for key, value in evidence.items() if key not in ("uid", "ends")})
        rows[t].append(result)
    for uid, kind in kinds.items():
        if kind in ("PIDPipingPort", "PIDSignalPort"):
            if uid not in ports:
                review.append(["port_without_parent", uid])
            if port_usage[uid] != 1:
                review.append(["check_port_usage", uid, port_usage[uid]])
        if kind == "PIDNozzle" and uid not in nozzles:
            review.append(["nozzle_without_equipment", uid])
    objects = business(data)
    components, vessels = [], []
    for row in objects:
        uid, fields = row["uid"], row["fields"]
        if row["class"] == "PIDPipingComponent":
            missing = [k for k in ("IPipingComponent.PipModelCode", "IPipeCrossSectionItem.NominalDiameter")
                       if not fields.get(k, "").strip()]
            if not row["item_tag"].strip():
                missing.append("ItemTag")
            components.append({"uid": uid, "item_tag": row["item_tag"], "name": row["name"],
                               "missing": missing, "port_uids": sorted(p for p, parent in ports.items() if parent == uid)})
            if missing:
                review.append(["check_component_fields", uid, missing])
        if row["class"] == "PIDProcessVessel":
            links = sorted(n for n, parent in nozzles.items() if parent == uid)
            through = {n: sorted(p for p, parent in ports.items()
                                 if parent == n and kinds[p] == "PIDPipingPort" and port_usage[p]) for n in links}
            vessels.append({"uid": uid, "item_tag": row["item_tag"], "name": row["name"],
                            "nozzles_and_linked_ports": through, "fields": fields})
            if not links or not all(through.values()):
                review.append(["check_vessel_nozzle_links", uid])
    match = [v for v in vessels if receiver and receiver in [v["item_tag"], v["name"]]]
    if receiver and len(match) != 1:
        review.append(["receiver_missing_or_ambiguous", receiver, len(match)])
    if receiver and len(match) == 1 and match[0]["item_tag"] != receiver:
        review.append(["receiver_name_only_not_item_tag", receiver])
    if not rows["Signal"]:
        review.append(["no_signal_connectors_observed_not_a_pass"])
    count = {}
    for family, segments in rows.items():
        freq = Counter(len(x["ends"]) for x in segments)
        count[family] = {"total": len(segments), "both": freq[2], "single": freq[1], "empty": freq[0]}
    return {"counts": count, "segments": rows, "components": components, "vessels": vessels, "review": review,
            "receiver_key": receiver, "receiver_candidates": len(match), "business_objects": objects}


def run_tool(cmd, env, cwd=None):
    proc = subprocess.run(list(map(str, cmd)), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          shell=False, env=env, timeout=900, stdin=subprocess.DEVNULL)
    require(proc.returncode == 0, f"{Path(cmd[0]).name} returned {proc.returncode}; inspect locally")
    return proc.stdout


def binary_probe(path, data, probe, env):
    raw = readjson(run_tool([probe, path.resolve()], env))
    require(raw["contract"] == "pid193-probe-1" and raw["doc_uid"] == data["header"]["DocUID"], "PID document identity")
    seen_attr, seen_geo, by_rep = defaultdict(list), defaultdict(list), defaultdict(list)
    for row in raw["attrs"]:
        oid, model, rid = row
        seen_attr[oid].append(row)
        by_rep[rid].append(row)
    for graphic in raw["graphics"]:
        seen_geo[graphic[1]].append(graphic)
    required = {}
    for rep, link in data["links"].items():
        oid, model, rid = link
        require(len(seen_geo[oid]) == 1, "missing/ambiguous live graphic " + str(oid))
        require(seen_attr[oid] == [link] and by_rep[rep] == [link], "UDA/OID/model/representation mismatch " + str(oid))
        required[oid] = link
    other = [row for row in raw["attrs"] if row[0] not in required]
    untracked = [row for row in other if row[1] and row[1] not in ("SP_DrawingID", "0")
                 and not row[1].startswith("Relationship.")]
    return {"links": len(required), "auxiliary_or_unmatched": len(other), "extra_model_links": sorted(untracked),
            "geometry": sorted(raw["graphics"], key=compact), "uda": sorted(raw["attrs"], key=compact)}


def verify_endpoint_coverage(data, attribution):
    """Check published end relations independently of the converter's geometry."""
    groups = {"PIDPipingPort": "snapped_to_port", "PIDBranchPoint": "snapped_to_offpage",
              "PIDPipingBranchPoint": "snapped_to_tee"}
    fields = (*groups.values(), "touching_equipment_shell", "open_free_end")
    require(isinstance(attribution, dict) and
            all(type(attribution.get(key)) is int and attribution[key] >= 0 for key in fields),
            "invalid endpoint coverage")
    expected = Counter()
    for key, source, target in data["edges"]:
        if key in ("PipingEnd1Conn", "PipingEnd2Conn"):
            group = groups.get(data["kinds"].get(source))
            require(group and data["kinds"].get(target) == "PIDPipingConnector", "invalid endpoint relation")
            expected[group] += 1
    require(all(attribution[key] == expected[key] for key in groups.values()), "endpoint coverage differs from XML")
    require(sum(attribution[key] for key in fields) == 2 * sum(
        kind == "PIDPipingConnector" for kind in data["kinds"].values()), "endpoint total differs from XML")


def verify_counts(data, cv, sm, pdf):
    require(compact(sm["sheets"]) == compact([cv]) and sm.get("errors") == [], "batch summary/coverage")
    for key, expected in {"files_converted": 1, "files_failed": 0, "pid_files_written": 1, "pdf_files_plotted": 1}.items():
        require(type(sm.get(key)) is int and sm[key] == expected, "batch count " + key)
    count = Counter(data["kinds"].values())
    rel = Counter(key for key, _, _ in data["edges"])
    reps = count[REP]
    for key, n in {"total_items_written": sum(count.values()) - reps - 1,
                   "total_relations_written": sum(rel.values()) - rel[DRC] - rel[DI]}.items():
        require(type(sm.get(key)) is int and type(cv.get(key)) is int and cv[key] == sm[key] == n, "output count " + key)
    for key, n in {"pipelines": count["PIDPipeline"], "piping_connectors": count["PIDPipingConnector"],
                   "piping_ports": count["PIDPipingPort"], "process_points": count["PIDProcessPoint"],
                   "piping_branch_points": count["PIDPipingBranchPoint"],
                   "equipment_nozzle_links": rel["EquipmentComponentComposition"],
                   "endpoint_connections": rel["PipingEnd1Conn"] + rel["PipingEnd2Conn"]}.items():
        require(type(cv["piping_synthesis"].get(key)) is int and cv["piping_synthesis"][key] == n, "piping summary " + key)
    verify_endpoint_coverage(data, cv["pipe_network_census"]["dead_end_attribution"])
    v = cv["pid_verification"]
    require(all(type(v.get(key)) is int and v[key] == reps for key in ("xml_rep_count", "matched_graphic_oids",
            "matched_model_uids", "matched_representation_uids")), "advertised representation count")
    require(all(v.get(k) == [] for k in ("missing_graphic_oids_in_pid", "missing_model_uids_in_pid", "mismatched_links")),
            "unresolved PID link in verification")
    require(v.get("a_level_index_consistent") is True and v.get("spid_matches_doc_uid") is True, "PID integrity status")
    require(v["b_level_pdf_bytes"] == pdf.stat().st_size and v["b_level_pdf_on_page"] > 0, "PDF size/content claim")
    with pdf.open("rb") as fp:
        require(fp.read(5) == b"%PDF-", "not PDF")
        fp.seek(max(0, pdf.stat().st_size - 1024))
        require(fp.read().rstrip().endswith(b"%%EOF"), "PDF truncated")


def branch_review(pipes):
    """Count network endpoints only. Physical fittings need separate source evidence."""
    points = defaultdict(list)
    for segment in pipes:
        for side, end in segment["ends"].items():
            if end["class"] == "PIDPipingBranchPoint":
                points[end["uid"]].append((segment["uid"], side, segment["line_uid"]))
    rows = []
    for point, ends in sorted(points.items()):
        count = len({item[0] for item in ends})
        rows.append({"uid": point, "ends": sorted(ends), "distinct_connectors": count,
                     "status": "three_way_candidate" if len(ends) == count == 3 else "review",
                     "physical_fitting_confirmed": False})
    return rows


# Subset of the ASME B36.10M NPS / DN designations. Neither number is a measured length.
NOMINAL_DN = {"1/2": 15, "3/4": 20, "1": 25, "1 1/4": 32, "1 1/2": 40, "1.5": 40,
              "2": 50, "2 1/2": 65, "2.5": 65, "3": 80, "4": 100, "5": 125, "6": 150,
              "8": 200, "10": 250, "12": 300, "14": 350, "16": 400, "18": 450,
              "20": 500, "22": 550, "24": 600}


def nominal_dn(raw):
    value = " ".join((raw or "").strip().lower().split())
    if value.startswith("nps"):
        return NOMINAL_DN.get(value[3:].strip())
    if value.endswith(" in"):
        return NOMINAL_DN.get(value[:-3].strip())
    match = re.fullmatch(r"(?:dn\s*([0-9]{1,3})|([0-9]{1,3})\s*mm)", value)
    if match:
        size = int(match[1] or match[2])
        if size in NOMINAL_DN.values():
            return size
    return None


def compare_nominal_size(a, b):
    left, right = nominal_dn(a), nominal_dn(b)
    if left is None or right is None:
        return "unverified"
    return "equivalent" if left == right else "conflict"


def valve_end_review(data, topology_report, binary):
    """Keep recorded valve-port connections distinct from unresolved, uncreated sides."""
    graphics = defaultdict(list)
    for graphic in binary["geometry"]:
        graphics[graphic[1]].append(graphic)
    by_owner = defaultdict(list)
    for oid, owner, _ in data["links"].values():
        by_owner[owner].append(oid)
    claimed = defaultdict(list)
    for segment in topology_report["segments"]["Piping"]:
        for side, point in segment["ends"].items():
            if point.get("owner_class") != "PIDPipingComponent":
                continue
            claimed[point["owner_uid"]].append({
                "port": point["uid"], "connector": segment["uid"], "pipe_end": side,
                "pipeline": segment["line_uid"], "diameter": point.get("dn"),
                "segment_diameter": segment.get("dn")})
    rows = []
    for component in topology_report["components"]:
        owner = component["uid"]
        fields = data["records"][owner]["fields"]
        model = fields.get("IPipingComponent", {}).get("PipModelCode")
        if model not in ("Ball valve", "Globe valve"):
            continue
        oids = sorted(by_owner[owner])
        bindings = sorted(claimed[owner], key=lambda e: (e["port"], e["connector"], e["pipe_end"]))
        lines = {e["pipeline"] for e in bindings if e["pipeline"]}
        issues = []
        if len(oids) != 1 or len(graphics[oids[0]]) != 1 or graphics[oids[0]][0][2] != "SYMBOL":
            issues.append("ambiguous_representation")
        if len({e["port"] for e in bindings}) < len(bindings):
            issues.append("repeated_port")
        if len({e["connector"] for e in bindings}) < len(bindings):
            issues.append("same_segment")
        if len(lines) > 1:
            issues.append("different_pipelines")
        if any(not e["pipeline"] for e in bindings):
            issues.append("missing_pipeline")
        if any(e["diameter"] and e["segment_diameter"] and e["diameter"] != e["segment_diameter"]
               and compare_nominal_size(e["diameter"], e["segment_diameter"]) != "equivalent"
               for e in bindings):
            issues.append("diameter_conflict")
        diameter = fields.get("IPipeCrossSectionItem", {}).get("NominalDiameter")
        for binding in bindings:
            binding["valve_size_check"] = compare_nominal_size(diameter, binding["diameter"])
        if any(e["valve_size_check"] == "conflict" for e in bindings):
            issues.append("valve_diameter_conflict")
        if len(bindings) > 2 or len(component["port_uids"]) > 2:
            issues.append("too_many_ports")
        if set(component["port_uids"]) != {e["port"] for e in bindings}:
            issues.append("unaccounted_port")
        rows.append({"owner_uid": owner, "model": model, "diameter": diameter,
                     "graphic_oids": oids, "bindings": bindings,
                     "unresolved_sides": None if issues else 2 - len(bindings),
                     "issues": issues, "source_side_confirmed": False})
    return rows


def read_route(directory, name, plant, probe, env, receiver=None, ref=None):
    directory = Path(directory)
    files = {suffix: directory / "out" / (name + suffix) for suffix in
             [".pid", "_Data.xml", "_Meta.xml", ".pidplot.pdf", "_Coverage.json"]}
    files["summary.json"] = directory / "summary.json"
    require(not directory.is_symlink() and not (directory / "out").is_symlink() and
            all(p.is_file() and not p.is_symlink() and p.stat().st_nlink == 1 for p in files.values()),
            "missing or linked required output")
    hashes = {k: fingerprint(path) for k, path in files.items()}
    data = data_xml(files["_Data.xml"])
    hdr = data["header"]
    require(hdr["Plant"] == plant and hdr["DocName"] == name and
            data["records"][hdr["DocUID"]]["fields"]["IObject"].get("Name") == name, "drawing or plant mismatch")
    meta = check_meta(files["_Meta.xml"], data, name)
    cv = readjson(files["_Coverage.json"].read_bytes())
    sm = readjson(files["summary.json"].read_bytes())
    require((cv["plant"], cv["drawing_name"], cv["doc_uid"]) == (plant, name, hdr["DocUID"]), "Coverage identity")
    verify_counts(data, cv, sm, files[".pidplot.pdf"])
    binary = binary_probe(files[".pid"], data, probe, env)
    topo = topology(data, receiver)
    topo["valve_end_review"] = valve_end_review(data, topo, binary)
    topo["branch_review"] = branch_review(topo["segments"]["Piping"])
    if binary["extra_model_links"]:
        topo["review"].append(["extra_model_links_outside_xml", len(binary["extra_model_links"])])
    result = {"header": hdr, "records": data["records"], "meta": meta, "coverage": cv, "summary": sm,
              "binary": binary, "checksums": hashes, "topology": topo, "counts_by_type": dict(Counter(data["kinds"].values())),
              "reference": reference_diff(data, ref) if ref else None}
    require(hashes == {k: fingerprint(path) for k, path in files.items()}, "output changed while reading")
    return result


def compare_graphics(a, b):
    def by_key(rows):
        mapped = defaultdict(list)
        for row in rows:
            mapped[compact(row[:3])].append(row[3:])
        return dict(mapped)

    def without_oid(rows):
        return Counter(compact([x[0], *x[2:]]) for x in rows)

    left, right = without_oid(a), without_oid(b)
    raw = different(by_key(a), by_key(b))
    return {"by_sheet_oid_type": raw, "drawing_geometry_ignoring_oid": different(dict(left), dict(right)),
            "text_by_value": different(dict(Counter(x[3] for x in a if x[2] == "TEXT")),
                                       dict(Counter(x[3] for x in b if x[2] == "TEXT")))}



def container_delta(a, b):
    """Only annotate a strict subset of directory timestamps; never edit a PID."""
    import struct
    unknown = {"state": "unexplained_bytes"}
    if a == b:
        return {"state": "identical"}
    if len(a) != len(b) or len(a) < 8192 or a[:4096] != b[:4096] or len(a) % 4096:
        return unknown
    if a[:8].hex() != "d0cf11e0a1b11ae1" or struct.unpack_from("<HHH", a, 26) != (4, 65534, 12):
        return unknown
    base = (1 + struct.unpack_from("<I", a, 48)[0]) * 4096
    if base + 4096 > len(a) or a[:base] != b[:base] or a[base+4096:] != b[base+4096:]:
        return unknown
    if a[base:base+22] != "Root Entry\0".encode("utf-16-le") or a[base+66] != 5:
        return unknown
    changed = []
    for off in range(base, base+4096, 128):
        x, y = a[off:off+128], b[off:off+128]
        if x == y:
            continue
        if x[66] != 1 or x[:100] != y[:100] or x[116:] != y[116:]:
            return unknown
        try:
            nm = x[:64].decode("utf-16-le").split("\0")[0]
        except UnicodeError:
            return unknown
        if not re.fullmatch("JSite[0-9]+", nm) or int.from_bytes(x[64:66], "little") != 2 * (len(nm) + 1):
            return unknown
        for block in (x, y):
            create, modify = struct.unpack_from("<QQ", block, 100)
            if not create or modify != create:
                return unknown
        changed.append({"name": nm, "offset": off+100, "changed_bytes": sum(i != j for i,j in zip(x, y))})
    return {"state": "only_observed_jsitedir_time_fields", "spans": changed} if changed else unknown


def render_pair(folder, name):
    """Render at a fixed longest side. Complement, not substitute, for PID probing."""
    import fitz
    from PIL import Image, ImageChops, __version__ as pillow_version
    images, dims, warnings = [], [], {}
    fitz.TOOLS.mupdf_warnings(reset=True)
    for route in ROUTES:
        path = folder / route / "out" / (name + ".pidplot.pdf")
        with fitz.open(path) as doc:
            require(doc.is_pdf and len(doc) == 1 and not doc.needs_pass and not doc.is_repaired, "single intact PDF required")
            page = doc[0]
            dims.append(list(page.rect))
            scale = 3000.0 / max(page.rect.width, page.rect.height)
            pix = page.get_pixmap(matrix=fitz.Matrix(scale, scale), colorspace=fitz.csRGB, alpha=False, annots=False)
            img = Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
            require(img.convert("L").getextrema()[0] < 245, "blank page")
            img.save(folder / (route + ".png"))
            images.append(img)
        note = fitz.TOOLS.mupdf_warnings(reset=True)
        if note:
            warnings[route] = note
    a, b = images
    result = {"warnings": warnings, "renderer": {"PyMuPDF": fitz.VersionBind, "Pillow": pillow_version}, "sizes_pt": dims,
              "dwg_size_px": list(a.size), "dxf_size_px": list(b.size)}
    if a.size != b.size or dims[0] != dims[1]:
        return dict(result, state="page_size_diff")
    r, g, blue = ImageChops.difference(a, b).split()
    peak = ImageChops.lighter(ImageChops.lighter(r, g), blue)
    hist = peak.histogram()
    n = sum(hist[1:])
    if n:
        mono = ImageChops.blend(a.convert("L"), Image.new("L", a.size, 255), 0.55).convert("RGB")
        mask = peak.point([0] + [255] * 255)
        mono.paste((212, 0, 42), (0, 0, *a.size), mask)
        mono.save(folder / "different.png")
    return dict(result, state="pixels_differ" if n else "same_render_only",
                pixels_changed=n, pixels_channel_delta_gt_8=sum(hist[9:]), bbox_px=peak.getbbox())


def build_diff(a, b, image, delta=None):
    parts = {key: different(flatten(a[key]), flatten(b[key]))
             for key in ("header", "records", "meta", "coverage", "summary")}
    parts["topology"] = different({x["uid"]: x for rows in a["topology"]["segments"].values() for x in rows},
                                   {x["uid"]: x for rows in b["topology"]["segments"].values() for x in rows})
    parts["graphics"] = compare_graphics(a["binary"]["geometry"], b["binary"]["geometry"])
    parts["uda"] = different(dict(Counter(map(compact, a["binary"]["uda"]))),
                             dict(Counter(map(compact, b["binary"]["uda"]))))
    parts["artifacts_changed"] = [k for k, value in a["checksums"].items() if value != b["checksums"][k]]
    parts["render"] = image
    flags = {key: bool(parts[key]) for key in ("header", "records", "meta", "coverage", "summary", "topology", "uda")}
    parts["pid_container"] = delta or {"state": "not_examined"}
    flags["pid_container"] = ".pid" in parts["artifacts_changed"] and parts["pid_container"]["state"] != "only_observed_jsitedir_time_fields"
    flags["graphics"] = bool(parts["graphics"]["by_sheet_oid_type"])
    flags["render"] = bool(image.get("warnings")) or image["state"] != "same_render_only"
    flags["xml_or_pdf_bytes"] = bool(set(parts["artifacts_changed"]) & {".pidplot.pdf", "_Data.xml", "_Meta.xml"})
    parts["different_or_unverified"] = [key for key, changed in flags.items() if changed]
    return parts


def signal_table(rows):
    if not rows:
        return "<p>未观察到信号连接，仍待核对原图。</p>"

    def describe(point):
        if not point:
            return "缺端"
        return " / ".join(str(v) for v in (point["class"], point["uid"],
                          point.get("owner_class"), point.get("owner_uid")) if v)

    return table(["连接 UID", "端 1 / 宿主", "端 2 / 宿主", "分接 / 宿主", "方向原值", "原图、方向和回路"],
                 [(row["uid"], describe(row["ends"].get("1")), describe(row["ends"].get("2")),
                   "、".join(map(describe, row["taps"])) or "无", row["flow_direction"] or "缺失", "待核")
                  for row in rows])


def esc(v):
    return escape(str(v), quote=True)


def row(*cols):
    return "<tr>" + "".join("<td>" + esc(x) + "</td>" for x in cols) + "</tr>"


def table(headers, rows):
    return "<table><thead><tr>" + "".join("<th>" + esc(x) + "</th>" for x in headers) + "</tr></thead><tbody>" + \
        "".join(row(*r) for r in rows) + "</tbody></table>"


def valve_table(rows):
    if not rows:
        return ""
    labels = {"ambiguous_representation": "表示不唯一", "repeated_port": "端口复用",
              "same_segment": "同一管段", "different_pipelines": "跨管线", "missing_pipeline": "缺管线",
              "diameter_conflict": "端口与管段口径不符", "valve_diameter_conflict": "阀门与端口口径不符",
              "too_many_ports": "端口超数", "unaccounted_port": "端口待查"}
    status = {"unverified": "缺证", "equivalent": "相符", "conflict": "冲突"}
    details = []
    for v in rows:
        for b in v["bindings"] or [None]:
            fields = [b["port"], b["connector"], b["pipe_end"], b["pipeline"] or "缺少",
                      b["diameter"] or "缺少", b["segment_diameter"] or "缺少",
                      status[b["valve_size_check"]]] if b else ["—"] * 7
            details.append([compact(v["graphic_oids"]), v["owner_uid"], v["model"], v["diameter"] or "缺少",
                            *fields, v["unresolved_sides"] if v["unresolved_sides"] is not None else "待核",
                            "、".join(labels[i] for i in v["issues"]) or "需对照原图"])
    return ("<h4>已识别球阀与截止阀逐端核对</h4><p>端序属于管段。阀门两侧的实际位置和允许开放条件须对照原图。"
            "阀门与端口按公称口径对照。缺少单位或无对照值时保留缺证。</p>" +
            table(["图形 OID", "阀门 UID", "类型", "阀门口径", "端口", "管段", "端序", "管线", "端口口径",
                   "管段口径", "阀与端口", "全阀未见端数", "待核事项"], details))


def receiver_table(review):
    if not review:
        return ""
    rows = review["candidates"]
    title = "<h4>审定设备的管口候选</h4><p>按原图坐标定位。根部、双法兰与外接线仅作几何核对，入口另待核。未授予模型管口或正式连接。</p>"
    if not rows:
        return title + "<p>没有满足条件的候选，需回看原图。</p>"
    return title + table(["根部坐标", "筒壁 / 短接", "两道法兰", "管侧坐标", "同轴外接线", "归属及连接"],
                         [(compact(r["root"]), compact([r["wall_handle"], r["neck_handle"]]),
                           compact(r["flange_handles"]), compact(r["pipe_side"]),
                           r["outward_handle"] if r["outward_handle"] is not None else
                           ("多条竞争" if r["outward_candidates"] else "缺少"), "待核") for r in rows])


def html_report(report, dest):
    draw = report["drawing"]
    routes = report["routes"]
    diff = report["differences"]
    images = diff["render"]
    html = ['''<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' file:">
<title>阶段一 · 双格式复验</title><style>
body{font:16px/1.65 system-ui,"Microsoft YaHei",sans-serif;color:#112f41;margin:24px auto;padding:0 18px;max-width:1150px}
h1{font-size:1.55em}h2{font-size:1.15em;color:#00695a;margin-top:1.5em}
strong{color:#9d3506}p{margin:.7em 0}table{border-collapse:collapse;width:100%}td,th{border:1px solid #cadee5;padding:6px;text-align:left;overflow-wrap:anywhere}
th{background:#e8f3f5}summary,a{color:#056380}img{max-width:100%;border:1px solid #cad7dd}details{margin:16px 0}
</style><main><h1>阶段一 #193 · 双格式复验</h1>''', "<p>" + esc(draw) + "</p>",
            "<strong>" + ("公开合成回归，不是项目首图。" if report["public_smoke"] else "离线检查，不是原版验收。") +
            "两路一致也不能证明两路都正确。未登记 Plant，未验证 SPF 接收。</strong>",
            "<p>两路使用同一 CLI、种子和参数；只把手绘 Data 作为只读对照。"
            "端点数来自 XML 关系，不代表原版管网实测。</p>",
            "<h2>01　两路结果</h2>"]
    grid = []
    for ext in ROUTES:
        d = routes[ext]
        t = d["topology"]
        n = t["counts"]["Piping"]
        grid.append([ext.upper(), d["binary"]["links"], n["total"], n["both"], n["single"], n["empty"],
                     len(t["components"]), len(t["vessels"]), t["counts"]["Signal"]["total"], len(t["review"])])
    html.append(table(["输入", "PID↔XML 表示", "管段", "双端", "单端", "无端", "管道元件", "容器", "信号段", "待核记录"], grid))
    for ext in ROUTES:
        prefix = ext + "/out/" + quote(draw, safe="")
        html.append("<p>" + ext.upper() + " · " + "　".join('<a href="' + prefix + suffix + '">' + label + '</a>'
                      for suffix, label in [(".pidplot.pdf", "PDF"), ("_Data.xml", "Data"), ("_Meta.xml", "Meta"),
                                            ("_Coverage.json", "Coverage")]) + "</p>")
    counts = [(k, len(diff[k])) for k in ("header", "records", "meta", "topology", "coverage", "uda")]
    html.append("<h2>02　逐字段对照</h2>" + table(["差异项", "条数"], counts))
    html.append("<p>图元差异（按图层所在 Sheet、OID、类型）：" + str(len(diff["graphics"]["by_sheet_oid_type"])) +
                "。文件内容哈希不同：" + esc("、".join(diff["artifacts_changed"]) or "无") +
                "。原始 .pid 不同不自动判错，也不视为等价。</p>")
    if diff["graphics"]["text_by_value"]:
        html.append(table(["文字原值", "DWG 数量", "DXF 数量"],
                    [(x["key"], x["dwg"] or 0, x["dxf"] or 0) for x in diff["graphics"]["text_by_value"]]))
    html.append("<p>PDF 同尺度渲染：" + esc(images["state"]) + "；不同像素：" + esc(images.get("pixels_changed", "未计算")) +
                "。相同仅指该渲染分辨率。</p>")
    html.append("<p>PID 原始字节定位：" + esc(diff["pid_container"]["state"]) + "。</p>")
    if images.get("warnings"):
        html.append("<strong>渲染器警告，可能发生字体替代或其他绘制异常；PDF 视觉结果待核。</strong>")
    if images.get("pixels_changed"):
        html.append('<p>红色标出不同像素，点击查看原尺寸。</p><a href="different.png"><img alt="差异叠图" src="different.png"></a>')
    html.append("<h2>03　按输入核对工程问题</h2><p>名称不等于 Item Tag。优先核对收球筒、管嘴、元件规格和未连端。"
                "单端或空端也可能是开放边界，未经确认不补线。</p>")
    for ext in ROUTES:
        t = routes[ext]["topology"]
        html.append("<h3>" + ext.upper() + "</h3>")
        if t["receiver_key"]:
            html.append("<p>指定收球筒 " + esc(t["receiver_key"]) + " 的位号或名称候选：" + str(t["receiver_candidates"]) + "。</p>")
        if t["vessels"]:
            html.append(table(["容器 Item Tag", "Name", "已关联管嘴", "有端关系的管嘴"], [
                (x["item_tag"] or "未提供", x["name"], len(x["nozzles_and_linked_ports"]),
                 sum(bool(v) for v in x["nozzles_and_linked_ports"].values())) for x in t["vessels"]]))
        if t["components"]:
            html.append(table(["管道元件 Item Tag", "Name", "端口数", "未提供字段"],
                [(x["item_tag"] or "未提供", x["name"], len(x["port_uids"]), "、".join(x["missing"])) for x in t["components"]]))
        if t["review"]:
            html.append("<details><summary>查看待核记录和定位 UID</summary>" +
                        table(["待核类型", "对象或说明"], [(q[0], compact(q[1:])) for q in t["review"]]) + "</details>")
        ref = routes[ext]["reference"]
        html.append(valve_table(t["valve_end_review"]))
        if t["branch_review"]:
            html.append("<h4>网络分支</h4><p>三路连接不能证明存在实物三通。清管三通和根部阀需分别核图。</p>" +
                        table(["分支 UID", "不同管段数", "管段、端序和管线", "状态"],
                              [(q["uid"], q["distinct_connectors"], compact(q["ends"]),
                                "三路候选" if q["status"] == "three_way_candidate" else "待核")
                               for q in t["branch_review"]]))
        html.append(receiver_table(routes[ext]["coverage"].get("receiver_review")))
        html.append("<h4>平台信号连接</h4>" + signal_table(t["segments"]["Signal"]))
        if ref:
            html.append("<details><summary>手绘信号逐项对照（端序不代表流向）</summary>" +
                        signal_table(ref["signal_evidence"]["rows"]) + "</details>")
        if ref:
            html.append("<details><summary>手绘参照：" + esc(ref["reference_doc_name"]) + "（仅候选对照，不作为正确答案）</summary>" +
                        table(["标签或名称", "对照状态", "字段差异条数"], [(z["label"] or "无名", z["status"],
                        len(z["fields"]) if "fields" in z else "未配对") for z in ref["rows"]]) + "</details>")
    if not routes["dwg"]["reference"]:
        html.append("<p>没有提供手绘 Data XML，未与手绘结果做对象对照。</p>")
    html.append('<p><a href="report.json">完整字段、关系、几何和证据摘要</a>　<a href="manifest.json">文件清单</a></p></main></html>')
    with dest.open("x", encoding="utf-8") as fp:
        fp.write("".join(html))


def inventory(out):
    result = {}
    for path in sorted(out.rglob("*")):
        require(not path.is_symlink(), "linked entry in evidence directory")
        if path.is_file() and path != out / "manifest.json":
            require(path.stat().st_nlink == 1, "hard link in evidence directory")
            result[path.relative_to(out).as_posix()] = fingerprint(path)
    return result


def check_seal(path, trusted):
    manifest = path / "manifest.json"
    require(not path.is_symlink() and not manifest.is_symlink() and fingerprint(manifest) == trusted, "seal digest mismatch")
    obj = readjson(manifest.read_bytes())
    require(obj["format"] == "pid193-manifest-1" and obj["files"] == inventory(path), "evidence missing/changed")
    require("report.json" in obj["files"] and "index.html" in obj["files"], "missing report")
    return len(obj["files"])


def convert(args):
    import tempfile
    import shutil
    require(args.plant.strip() and not args.plant.startswith("-"), "explicit plant required")
    params = {"audit_tool": Path(__file__), "xml_check": args.xml_check,
              "corpus_support": args.xml_check.parent / "corpus_index.py",
              "xml_spec": args.xml_check.resolve().parents[2] / "assets" / "pid-publish-spec.json", "exe": args.exe, "probe": args.probe, "seed": args.seed,
              "dwg": args.dwg, "dxf": args.dxf, "fonts": args.fonts,
              "sym_dir": args.sym_dir, "class_map": args.class_map, "reference_data": args.reference_data}
    files = {k: v.resolve(strict=True) for k, v in params.items() if v}
    name = files["dwg"].stem
    require(name and not name.startswith("-") and files["dxf"].stem == name, "input stems must match")
    for ext in ROUTES:
        f = files[ext]
        require(f.suffix.lower() == "." + ext, "wrong extension")
        with f.open("rb") as fp:
            start = fp.read(16384)
        if ext == "dwg":
            require(re.match(rb"AC10\d\d", start), "DWG signature")
        else:
            require(start.startswith(b"AutoCAD Binary DXF") or re.search(rb"(?im)^\s*0\s*\r?\n\s*SECTION\s*$", start), "DXF signature")
    require(files["seed"].suffix.lower() == ".pid", "seed PID required")
    require(not any(x in files["seed"].name.casefold() for x in ("test01.pid", name.casefold()+".pid")),
            "never use test01 or same-name drawing as seed")
    out = args.out.resolve()
    for item in files.values():
        require(item != out and (not item.is_dir() or item not in out.parents), "out overlaps inputs")
    def inputs():
        return {key: snapshot_dir(path) if key in ("fonts", "sym_dir") else fingerprint(path) for key, path in files.items()}
    before = inputs()
    public_seed = "8cccc7342c74af3acd2c6b25669554827c8521baf8b0e85444732667cbc2decf"
    reviewed = getattr(args, "reviewed_new_receiver", False)
    if reviewed:
        require(not args.public_smoke and args.sym_dir and args.receiver
                and args.receiver.strip() == args.receiver and not args.receiver.startswith("-"),
                "reviewed conversion requires one receiver tag, project symbols and engineering mode")
    if args.public_smoke:
        require(before["seed"] == public_seed and args.plant == "QA01" and
                name in ("symbols", "piped", "framed", "exploded", "loading", "vent"),
                "public mode reserved for six known fixtures and public seed")
    else:
        require(args.blank_seed_sha256 == before["seed"] != public_seed, "separately approved blank seed SHA-256 required")
        require(args.receiver and args.receiver.strip() and args.reference_data,
                "case mode requires expected receiver and reference XML")
        require(files["dwg"].parent != files["dxf"].parent, "isolate the two case input directories")
    require(before["dwg"] != before["dxf"] and before["seed"] != before.get("reference_data"), "reused input")
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("OCS_PID_", "PID_PLOT_", "SPPID_"))}
    env.update(RUST_MIN_STACK="67108864", PID_PLOT_FONTS=str(files["fonts"]))
    out.mkdir(exist_ok=False, parents=False)
    for route in ROUTES:
        require(inputs() == before, "input or tool changed before conversion")
        dst = out / route
        dst.mkdir()
        with tempfile.TemporaryDirectory(dir=dst) as work:
            # Pass only an isolated copy. Never pass a source directory or a reference to the converter.
            src = Path(work) / (name + "." + route)
            shutil.copyfile(files[route], src)
            require(fingerprint(src) == before[route], "staged source changed")
            cmd = [files["exe"], src, "--out", dst/"out", "--plant", args.plant, "--seed-pid", files["seed"],
                   "--summary-json", dst/"summary.json", "--verify-plot"]
            for opt in ("sym_dir", "class_map"):
                if opt in files:
                    cmd.extend(["--" + opt.replace("_", "-"), files[opt]])
            if reviewed:
                cmd.extend(["--reviewed-new-receiver", args.receiver])
            run_tool(cmd, env, work)
            require(fingerprint(src) == before[route] and before == inputs(), "input was changed during export")
    after_export = inventory(out)
    for route in ROUTES:
        xml_out = out / route / "out"
        checked = run_tool([sys.executable, "-B", files["xml_check"], "--plant", args.plant, xml_out], env, out)
        require(b"checked 2 file(s), 0 violation(s)" in checked, "unexpected independent XML checker result")
    ref = data_xml(files["reference_data"], native=True) if args.reference_data else None
    routes = {r: read_route(out/r, name, args.plant, files["probe"], env, args.receiver, ref) for r in ROUTES}
    require(args.public_smoke or all(not r["binary"]["extra_model_links"] for r in routes.values()),
            "unexpected object links outside XML: reject non-empty seed or stale payload")
    if reviewed:
        for row in routes.values():
            vessels = row["topology"]["vessels"]
            approved = [v for v in vessels if v["name"] == args.receiver]
            require(len(approved) == 1
                    and approved[0]["fields"].get("IPBSItem.ConstructionStatus") == "@NewConstruction",
                    "missing or ambiguous reviewed new receiver")
    image = render_pair(out, name)
    delta = container_delta(*[(out / route / "out" / (name+".pid")).read_bytes() for route in ROUTES])
    differences = build_diff(routes["dwg"], routes["dxf"], image, delta)
    report = {"contract": "pid193-pair-1", "public_smoke": args.public_smoke, "drawing": name,
              "receiver": args.receiver, "reviewed_new_receiver": reviewed,
              "plant": args.plant, "inputs_sha256": before, "routes": routes, "differences": differences,
              "xml_spec_checked_files": 4, "case_review_required": True, "native_plant_acceptance": "NOT_TESTED", "spf_acceptance": "NOT_TESTED",
              "format_winner": None, "default_library_modified": False}
    dump(out/"report.json", report)
    html_report(report, out/"index.html")
    files_now = inventory(out)
    require(before == inputs() and all(files_now.get(k) == v for k, v in after_export.items()), "files changed during audit")
    dump(out/"manifest.json", {"format": "pid193-manifest-1", "files": files_now})
    seal = fingerprint(out/"manifest.json")
    check_seal(out, seal)
    print("COMPARISON_ONLY; REVIEW_REQUIRED; NOT_PLANT_OR_SPF")
    print("manifest SHA-256:", seal)
    print("differences:", compact(differences["different_or_unverified"]))
    return seal, differences["different_or_unverified"]


def repeat_diff(first, second, seals):
    """Recheck each sealed run before comparing the same route across runs."""
    require(first.resolve() != second.resolve(), "need two independent runs")
    reports = []
    for folder, seal in zip((first, second), seals, strict=True):
        check_seal(folder, seal)
        reports.append(readjson((folder / "report.json").read_bytes()))
    a, b = reports
    for key in ("contract", "drawing", "plant", "receiver", "public_smoke", "inputs_sha256"):
        require(a[key] == b[key], "different run inputs: " + key)
    require(a.get("reviewed_new_receiver", False) == b.get("reviewed_new_receiver", False),
            "different engineering decisions")
    require(Path(a["drawing"]).name == a["drawing"] and a["drawing"] not in ("", ".", ".."),
            "invalid drawing name")
    result = {}
    for ext in ROUTES:
        left, right = [r["routes"][ext] for r in reports]
        require(left["checksums"].keys() == right["checksums"].keys(), "different output sets")
        changed = [k for k in left["checksums"] if left["checksums"][k] != right["checksums"][k]]
        pid = Path(ext) / "out" / (a["drawing"] + ".pid")
        delta = container_delta((first / pid).read_bytes(), (second / pid).read_bytes())
        if delta["state"] == "only_observed_jsitedir_time_fields":
            changed.remove(".pid")
        result[ext] = {"changed": changed, "pid_container": delta}
    for folder, seal in zip((first, second), seals, strict=True):
        check_seal(folder, seal)
    return result


def compare(args):
    if not args.repeat:
        _, differences = convert(args)
        return 3 if differences else 0
    root = args.out.resolve()
    require(all(root != p.resolve() and p.resolve() not in root.parents
                for p in (args.fonts, args.sym_dir) if p), "out overlaps resources")
    root.mkdir(exist_ok=False)
    folders = [root / "run-1", root / "run-2"]
    seals, differences = [], []
    for folder in folders:
        run = argparse.Namespace(**vars(args))
        run.out = folder
        seal, flags = convert(run)
        seals.append(seal)
        differences.append(flags)
    comparison = repeat_diff(*folders, seals)
    dump(root / "repeat.json", {"manifests": seals, "routes": comparison, "route_differences": differences,
                                "public_smoke": args.public_smoke, "case_review_required": True})
    print("repeat SHA-256:", fingerprint(root / "repeat.json"))
    return 3 if any(differences) or any(row["changed"] for row in comparison.values()) else 0


def verify_repeat(root, digest):
    path = root / "repeat.json"
    require(fingerprint(path) == digest, "repeat digest mismatch")
    summary = readjson(path.read_bytes())
    folders = [root / "run-1", root / "run-2"]
    require(repeat_diff(*folders, summary["manifests"]) == summary["routes"], "repeat comparison mismatch")
    runs = [readjson((folder / "report.json").read_bytes()) for folder in folders]
    require(summary["public_smoke"] is runs[0]["public_smoke"], "case type mismatch")
    require(summary["route_differences"] == [r["differences"]["different_or_unverified"] for r in runs],
            "route differences mismatch")
    return summary, runs[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    verify = commands.add_parser("verify", help="check against a previously recorded manifest SHA-256")
    verify.add_argument("folder", type=Path)
    verify.add_argument("trusted_sha256")
    replay = commands.add_parser("verify-repeat", help="check both sealed runs and the repeat report")
    replay.add_argument("folder", type=Path)
    replay.add_argument("trusted_sha256")
    check = commands.add_parser("compare", help="run a fresh pair of offline CLI exports and verify")
    for k in ("dwg", "dxf", "exe", "probe", "seed", "out", "fonts"):
        check.add_argument("--" + k, type=Path, required=True)
    for k in ("reference-data", "sym-dir", "class-map"):
        check.add_argument("--" + k, type=Path)
    check.add_argument("--plant", required=True)
    check.add_argument("--xml-check", type=Path, required=True, help="trusted checkout scripts/sppid/xml_spec_check.py")
    check.add_argument("--blank-seed-sha256", help="trusted blank seed checksum, not a user hand-drawn drawing")
    check.add_argument("--reviewed-new-receiver", action="store_true", help="explicitly confirm --receiver as new construction")
    check.add_argument("--receiver", help="expected vessel tag; a matching Name alone stays provisional")
    check.add_argument("--repeat", action="store_true", help="two fresh pairs, sealed and compared for repeatability")
    check.add_argument("--public-smoke", action="store_true", help="PUBLIC FIXTURES ONLY; allow known residual model links")
    args = parser.parse_args()
    try:
        if args.action == "verify":
            print("CHECKSUMS_ONLY:", check_seal(args.folder, args.trusted_sha256), "files")
            return 0
        if args.action == "verify-repeat":
            summary, _ = verify_repeat(args.folder, args.trusted_sha256)
            print("CHECKSUMS_ONLY: both runs intact; review required")
            return 3 if any(summary["route_differences"]) or any(
                row["changed"] for row in summary["routes"].values()) else 0
        return compare(args)
    except (AuditError, KeyError, IndexError, AttributeError, TypeError, ValueError, OSError, ImportError, RuntimeError,
            ET.ParseError, subprocess.SubprocessError) as exc:
        print("BLOCKED:", type(exc).__name__, str(exc), file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
