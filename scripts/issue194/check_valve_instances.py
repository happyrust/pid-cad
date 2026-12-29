"""Read-only #271 evidence comparison. Never authorise delivery or edit XML.

One Coverage/Data pair per invocation. Only counts leave the local comparison.
The reviewed caller retains the original input pins and the per-instance files.
"""
import argparse
from collections import Counter, defaultdict
from fractions import Fraction
import json
import math
from pathlib import Path
import re
from xml.etree import ElementTree as ET

from observations import require
from valve_profile import VALVE_PROFILE


ASSETS = Path(__file__).resolve().parents[2] / "assets"
PROFILE_VERSION = "/".join(VALVE_PROFILE[k] for k in ("map_software", "tool_schema", "schema"))
FAMILIES = {v["kind"]: v for v in VALVE_PROFILE["valves"]}
VARIANTS = {v["variant_id"]: v for v in json.loads(
    (ASSETS / "pid-class-map.json").read_text(encoding="utf-8"))["variants"]
    if v["class"] == "PIDPipingComponent"}
TYPE_KEYS = tuple(f"PipingComponentType{i}" for i in range(1, 4))
ORIGINS = {"missing", "recognition", "author", "override", "external"}


def diameter_code(value):
    """Exact native code, without converting nominal mm to physical inches."""
    if not isinstance(value, str) or len(value) > 64:
        return None
    metric = re.fullmatch(r"([0-9]+) mm", value)
    if metric:
        code = int(metric[1])
        return code if 0 < code < 5000 else None
    decimal = re.fullmatch(r"([0-9]+(?:\.[0-9]+)?) in", value)
    if decimal:
        size = Fraction(decimal[1])
    else:
        mixed = re.fullmatch(r"(?:([1-9][0-9]*)[- ])?([0-9]+)/([0-9]+) in", value)
        if not mixed or not 0 < int(mixed[2]) < int(mixed[3]):
            return None
        size = int(mixed[1] or 0) + Fraction(int(mixed[2]), int(mixed[3]))
    ticks = size * 32
    return 5000 + int(ticks) if ticks.denominator == 1 and 0 < ticks <= 2**32 - 1 - 5000 else None


def _definition(row, component, problems):
    family = FAMILIES.get(row["kind"])
    variant = VARIANTS.get(row["variant"])
    path = (row["reference"] or "").replace("\\", "/")
    view = next((v for v in family["views"] if v["path"] == path), None) if family else None
    if (not family or not variant or not view or
            path.replace("/", "\\") not in variant["symbol_paths"] or
            (row["native_type"], row["connection_type"], row["leaf"], row["candidate"]) !=
            (family["component_type"], view["connection_type"], family["leaf"], family["description"])):
        problems.add("definition_conflict")
        return
    expected = VARIANTS[family["default_variant"]]["codelist_values"]
    for key in TYPE_KEYS:
        code = expected["IPipingComponent." + key]
        if (variant["codelist_values"].get("IPipingComponent." + key) != code or
                component.find("IPipingComponent").get(key) != code):
            problems.add("enum_conflict")
    # A legitimate reuse overlay may alter the selected template's defaults.
    # Report the difference for review, never select a replacement variant.
    status = component.find("IPBSItem")
    if status is None or any(status.get(k) != variant["codelist_values"]["IPBSItem." + k]
                             for k in ("ConstructionStatus", "ConstructionStatus2")):
        problems.add("status_differs")
    insulation = component.find("IInsulatedItem")
    if (insulation is not None) != ("IInsulatedItem" in variant["interfaces"]):
        problems.add("insulation_differs")
    if insulation is not None and "InsulSpec" not in insulation.attrib:
        problems.add("insulation_attribute_missing")


def _field(row, field, problems):
    raw = row[field + "_value"]
    require(raw is None or isinstance(raw, str), "invalid field")
    state = "missing" if raw is None else "value" if raw.strip() else "empty"
    source = row[field + "_source"]
    if (row[field] != state or source not in ORIGINS or
            (source == "missing") != (state == "missing")):
        problems.add(field + "_evidence_conflict")
    return raw


def compare_review(row, component, sizes=None):
    """Distinguish observations, including an explicit clear, from XML defaults."""
    problems = set()
    require(component.tag == "PIDPipingComponent", "wrong object class")
    for interface in ("IObject", "IPipingComponent", "IPipeCrossSectionItem"):
        require(len(component.findall(interface)) == 1, "missing or ambiguous interface")
    for interface in ("IPBSItem", "IInsulatedItem"):
        require(len(component.findall(interface)) <= 1, "duplicate interface")
    obj = component.find("IObject")
    if not row["uid"] or obj.get("UID") != row["uid"] or obj.get("Name") != row["tag"]:
        problems.add("identity_conflict")
    if row["profile_version"] != PROFILE_VERSION:
        problems.add("profile_version_conflict")
    _definition(row, component, problems)
    issues = row["issues"]
    require(isinstance(issues, list) and all(isinstance(s, str) for s in issues), "invalid diagnostics")
    required = row["unverified_required"]
    require(isinstance(required, list), "missing required-field evidence")
    if required:
        problems.add("required_unverified")
    else:
        # No per-field payload for the 13 other source properties is stored here.
        problems.add("source_fields_not_attested")
    if len(set(required)) != len(required) or set(required) - set(VALVE_PROFILE["required"]):
        problems.add("required_evidence_conflict")
    has_tag = bool((row["tag"] or "").strip())
    if not has_tag:
        problems.add("tag_missing")
    if has_tag == ("ItemTag" in required):
        problems.add("required_evidence_conflict")

    model = _field(row, "model", problems)
    written = component.find("IPipingComponent").get("PipModelCode")
    if not (model or "").strip():
        problems.add("model_unconfirmed")
    elif model != row["candidate"]:
        problems.add("model_conflict")
    if row["kind"] == "VALVE_GATE" and row["model_source"] == "recognition" and model:
        # The frozen recognition path has no automatic gate model.
        problems.add("unexpected_gate_model_source")
    if ("model_unconfirmed" in problems) != ("model_unconfirmed" in issues):
        problems.add("issue_evidence_conflict")
    if written is None:
        problems.add("model_attribute_missing")
    elif written != (model or ""):
        problems.add("model_changed")

    direct = _field(row, "diameter", problems)
    written = component.find("IPipeCrossSectionItem").get("NominalDiameter")
    code = diameter_code(direct)
    if not (direct or "").strip():
        problems.add("diameter_missing")
        if "NominalDiameter" not in required:
            problems.add("required_evidence_conflict")
    elif code is None:
        problems.add("diameter_invalid")
    elif sizes is not None and code not in sizes:
        problems.add("diameter_outside_project")
    if code is not None and "NominalDiameter" in required:
        problems.add("required_evidence_conflict")
    if ("diameter_missing" in problems) != ("diameter_missing" in issues):
        problems.add("issue_evidence_conflict")
    if written != direct:
        problems.add("diameter_spelling" if code is not None and code == diameter_code(written)
                     else "diameter_changed")
    return problems


def compare_bundle(coverage, root, sizes=None):
    """Join by document, representation, GraphicOID and UID. Never join on tag alone."""
    reviews = coverage.get("valve_reviews")
    require(isinstance(reviews, list) and reviews, "no review rows")
    require(root.get("CompSchema") == "PIDComponent" and root.get("Scope") == "Data" and
            root.get("SchemaVersion") == VALVE_PROFILE["schema"], "unexpected Data schema")
    require(root.get("DocName") == coverage["drawing_name"] and root.get("Plant") == coverage["plant"],
            "wrong drawing or project")
    objects, representations, links, owners = {}, {}, defaultdict(list), defaultdict(list)
    for node in root:
        identity = node.find("IObject")
        require(len(node.findall("IObject")) == 1 and identity.get("UID") and identity.get("UID") not in objects,
                "missing or duplicate object identity")
        uid = identity.get("UID")
        objects[uid] = node
        if node.tag == "PIDRepresentation":
            drawing, = node.findall("IDrawingRepresentation")
            value = drawing.attrib["GraphicOID"]
            require(re.fullmatch(r"[0-9]+", value), "invalid graphic")
            oid = int(value)
            require(oid > 0 and oid not in representations, "ambiguous graphic")
            representations[oid] = uid
        elif node.tag == "Rel":
            edge, = node.findall("IRel")
            if edge.get("DefUID") == "DrawingItems":
                links[edge.attrib["UID1"]].append(edge.attrib["UID2"])
            if edge.get("DefUID") == "DwgRepresentationComposition":
                owners[edge.attrib["UID2"]].append(edge.attrib["UID1"])
    doc = root.get("DocUID")
    require(root.tag == "Container" and doc and doc == coverage.get("doc_uid") and
            doc in objects and objects[doc].tag == "PIDDrawing" and len(root.findall("PIDDrawing")) == 1,
            "unbound document")
    by_item = defaultdict(set)
    for oid, rep in representations.items():
        for uid in links[rep]:
            by_item[uid].add(oid)
    seen, counts, sources, pending = set(), Counter(), Counter(), Counter()
    for row in reviews:
        uid, oids = row["uid"], row["graphic_oids"]
        require(uid in objects and uid not in seen, "unbound or repeated review")
        seen.add(uid)
        require(isinstance(oids, list) and oids and all(type(o) is int and o > 0 for o in oids)
                and len(oids) == len(set(oids)), "missing or repeated graphic")
        require(set(oids) == by_item[uid], "incomplete graphic set")
        for oid in oids:
            rep = representations.get(oid)
            require(rep and links[rep] == [uid] and owners[rep] == [doc], "wrong representation")
        counts.update(compare_review(row, objects[uid], sizes))
        pending.update(set(row["unverified_required"]) & set(VALVE_PROFILE["required"]))
        if row["issues"]:
            counts["reported_issue"] += 1
        for field in ("model", "diameter"):
            origin = row[field + "_source"]
            sources[field + "_" + (origin if origin in ORIGINS else "unknown")] += 1
    # A matching enum triple can be shared by several uses. Surface every
    # unreviewed match, but never assign it a family, a tag or a code.
    triples = {tuple(VARIANTS[f["default_variant"]]["codelist_values"]["IPipingComponent." + k]
                     for k in TYPE_KEYS) for f in FAMILIES.values()}
    rep_ids = set(representations.values())
    require(all(rep in rep_ids for rep, targets in links.items()
                if any(uid in seen for uid in targets)), "unknown representation")
    for uid, node in objects.items():
        if uid not in seen and node.tag == "PIDPipingComponent":
            if any(tuple(iface.get(k) for k in TYPE_KEYS) in triples
                   for iface in node.findall("IPipingComponent")):
                counts["unreviewed_type_match"] += 1
    return dict(reviewed=len(seen), findings=dict(counts), sources=dict(sources),
                pending_fields=dict(pending), dictionary_checked=sizes is not None, released=False)


def _unique(entries):
    obj = dict(entries)
    require(len(entries) == len(obj), "duplicate evidence key")
    return obj


def _read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"), object_pairs_hook=_unique)


def _pin(probe):
    pins = {s.get("hash") for s in probe["sources"]}
    require(len(pins) == 1, "mixed or empty source")
    pin, = pins
    require(isinstance(pin, str) and re.fullmatch("[0-9a-fA-F]{64}", pin), "unknown version")
    return pin


def _handles(items):
    return (isinstance(items, list) and all(type(h) is int and 0 < h < 2**64 for h in items)
            and len(set(items)) == len(items))


def _point(coords):
    return (isinstance(coords, list) and len(coords) == 2 and
            all(type(c) in (int, float) and math.isfinite(c) for c in coords))


def _points(symbol, provisional):
    ports = symbol["ports"]
    require(isinstance(ports, list) and len(ports) == (0 if provisional else 5)
            and all(_point(p) for p in ports) and len(set(map(tuple, ports))) == len(ports),
            "inconsistent candidate points")


def _check_label(row, symbol, tag, size):
    """Verify the frozen three-family vocabulary. Never use a prefix to assign type."""
    parts = row["raw"]
    require(isinstance(parts, list) and len(row["text"]) == len(parts) in (1, 2)
            and all(isinstance(p, str) and p.strip() and "\n" not in p and "\r" not in p
                    for p in parts), "missing text evidence")
    prefixes = {"gate": ("GV",), "globe-valve": ("GLV", "ATV"), "ball-valve": ("BV", "FBV")}
    accepted = prefixes[symbol["layer"]]
    if len(parts) == 2:
        require(parts[0] in accepted and re.fullmatch(r"[0-9]{4,8}[A-Z]?", parts[1]),
                "invalid split rows")
    raw = "".join(parts).strip()
    token = re.fullmatch(r"([A-Za-z]+)[ \t]*([0-9]{3,8}[A-Z]?)(?:[ \t]+([0-9]+(?:/[0-9]+)?)"
                         r'["″])?(?:[ \t]*(\(利旧\)|（利旧）))?', raw)
    require(token and token[1].upper() in accepted and token[1].upper() + token[2] == tag,
            "unverified raw label")
    if symbol["layer"] == "gate" or not raw.startswith(token[1] + token[2]):
        require(token[1] in accepted and re.fullmatch(r"[0-9]{4,8}[A-Z]?", token[2])
                and not (token[3] or token[4]), "unproved serial or annotation")
    require(bool(token[4]) == (symbol.get("description") == "利旧"), "reuse note mismatch")
    if token[3]:
        code = diameter_code(token[3] + " in")
        require(code is not None and code == diameter_code(size), "attached size differs")


def compare_candidates(probe, sizes=None):
    """Check one already pinned #285 sheet. A pairing is not a published instance."""
    _pin(probe)
    bodies = [r for r in probe["valve_review"] if r["body"]]
    require(bodies, "no bodies to review")
    handles = {r["body"][0] for r in bodies}
    require(len(handles) == len(bodies), "ambiguous valve body")

    def index(rows, key):
        result = {}
        for entry in rows:
            handle = entry.get(key)
            if handle in handles:
                require(handle not in result, "duplicate source")
                result[handle] = entry
        require(result.keys() == handles, "incomplete source")
        return result

    sources = index(probe["sources"], "handle")
    symbols = index(probe["symbols"], "entity_handle")
    families = {value["family"]: value for value in FAMILIES.values()}
    for sym in probe["symbols"]:
        if (sym.get("known") and sym.get("layer") in families and
                sym.get("source_block", "").startswith("shape ")):
            require(sym.get("entity_handle") in handles, "valve review missing")
    stats = defaultdict(Counter)
    states = Counter()
    unconfirmed = family_differences = name_differences = 0
    occupied, used_text = set(), set()
    for row in bodies:
        h = row["body"][0]
        source, symbol = sources[h], symbols[h]
        require(row["state"] in {"paired", "missing", "conflict", "disputed", "provisional"},
                "unknown body state")
        require(_handles(row["text"]) and _handles(row["body"]), "invalid evidence handles")
        require(_point(row["at"]) and row["at"] == source["at"] == symbol["at"]
                and isinstance(source["layer"], str) and isinstance(source["name"], str) and source["name"]
                and source["ignored"] is False
                and type(symbol["known"]) is bool and source["known"] is symbol["known"],
                "inconsistent source")
        paired = row["state"] == "paired"
        provisional = row["state"] == "provisional"
        require(provisional == (symbol["source_block"] == "shape labelled pipe gap"),
                "inconsistent provisional evidence")
        states[row["state"]] += 1
        require(bool(source.get("valve_hold")) != paired, "inconsistent hold")
        members = row["body"]
        require(not occupied.intersection(members) and len(set(members)) == len(members)
                and sorted(members) == source["members"] and members == symbol["member_handles"],
                "ambiguous or missing member")
        occupied.update(members)
        tag = symbol.get("tag") or ""
        require(row["text"] == source["labels"] == symbol.get("tag_handles", [])
                and tag == source["tag"] and (not paired or (tag.strip() and row["text"])),
                "unverified tag ownership")
        if paired:
            require(not row.get("overlapping_text"), "coincident tag unresolved")
        if not provisional:
            require(not used_text.intersection(row["text"]), "duplicate assignment of a text source")
            used_text.update(row["text"])
        size = symbol.get("nominal_diameter")
        require((size or "") == source["nominal"], "diameter evidence changed")
        require(row["variant"] == source["variant"] == symbol["variant_id"] and
                row["symbol"] == source["symbol"] == symbol["symbol_path"] and
                source["class"] == symbol["sppid_class"] == "PIDPipingComponent",
                "definition references disagree")
        family = families.get(symbol["layer"])
        if not (family and symbol["known"] and symbol["source_block"].startswith("shape ")):
            unconfirmed += 1
            continue
        _points(symbol, provisional)
        # Source.layer is the CAD layer. Source.family may be the author type
        # and Source.name may be the INSERT name. None defines a valve family.
        family_differences += int(source["family"] != symbol["layer"])
        name_differences += int(source["name"] != symbol["source_block"])
        if tag.strip():
            _check_label(row, symbol, tag, size)
        variant = VARIANTS.get(row["variant"])
        require(variant is not None, "missing variant")
        views = [(v["path"], v["connection_type"],
                  v["path"].replace("/", "\\") in variant["symbol_paths"]) for v in family["views"]]
        actual = [(v["path"].replace("\\", "/"), v["connection_type"], v["variant_supported"])
                  for v in row["views"]]
        require(all(type(v["variant_supported"]) is bool for v in row["views"]) and actual == views
                and any(path == row["symbol"].replace("\\", "/") and supported
                        for path, _, supported in views), "incompatible view")
        current = stats[family["kind"]]
        current["bodies"] += 1
        if not tag.strip():
            continue
        current["tagged"] += 1
        current["paired" if paired else "held_tagged"] += 1
        if tag[-1].isalpha():
            current["suffix"] += 1
        if len(symbol["ports"]) == 5:
            current["five_points"] += 1
        if not symbol["ports"]:
            current["no_points"] += 1
        if not (size or "").strip():
            current["no_direct"] += 1
        elif diameter_code(size) is None:
            current["diameter_invalid"] += 1
        elif sizes is not None and diameter_code(size) not in sizes:
            current["diameter_outside_project"] += 1
        if symbol.get("description") == "利旧":
            current["reuse"] += 1
    require(used_text.isdisjoint(occupied), "text is also a body member")
    return dict(reviewed=len(bodies), held=len(bodies) - states["paired"], states=dict(states),
                unconfirmed=unconfirmed, families=dict(stats), source_name_differences=name_differences,
                source_family_differences=family_differences,
                dictionary_checked=sizes is not None, released=False)


def gate_continuity(previous, current):
    """Compare the #271 tagged gate cohort for one pinned drawing and format."""
    def indexed(probe):
        pins = _pin(probe)
        sources = {}
        paths = {v["path"] for v in FAMILIES["VALVE_GATE"]["views"]}
        for src in probe["sources"]:
            if not src.get("tag") or (src.get("symbol") or "").replace("\\", "/") not in paths:
                continue
            require(src["handle"] not in sources, "duplicate gate source")
            sources[src["handle"]] = src
        gates, labels = {}, set()
        for sym in probe["symbols"]:
            if sym.get("layer") != "gate" or not sym.get("tag"):
                continue
            require(sym["known"] and sym["sppid_class"] == "PIDPipingComponent"
                    and sym["source_block"].startswith("shape ") and sym.get("tag_handles")
                    and sym["member_handles"], "unconfirmed gate evidence")
            _points(sym, False)
            variant = VARIANTS.get(sym["variant_id"])
            path = sym["symbol_path"].replace("\\", "/")
            require(variant and path.replace("/", "\\") in variant["symbol_paths"]
                    and path in paths
                    and _handles(sym["tag_handles"]) and _handles(sym["member_handles"]),
                    "unverified gate definition")
            key = (tuple(sym["tag_handles"]), sym["tag"])
            anchor = sym["entity_handle"]
            src = sources.pop(anchor, None)
            require(src and src["known"] is True and anchor in sym["member_handles"]
                    and src["tag"] == sym["tag"] and src["labels"] == sym["tag_handles"]
                    and src["members"] == sorted(sym["member_handles"]) and src["at"] == sym["at"]
                    and src["variant"] == sym["variant_id"] and src["symbol"] == sym["symbol_path"]
                    and src["class"] == sym["sppid_class"]
                    and src["nominal"] == (sym.get("nominal_diameter") or "")
                    and not labels.intersection(sym["tag_handles"]), "ambiguous gate source")
            labels.update(sym["tag_handles"])
            gates[key] = sym
        require(not sources, "unmatched tagged gate source")
        return pins, gates

    old_pin, old = indexed(previous)
    new_pin, new = indexed(current)
    require(old_pin == new_pin, "different drawing revisions")
    common = old.keys() & new.keys()
    stats = Counter(previous=len(old), current=len(new), retained=len(common),
                    added=len(new.keys() - old.keys()), lost=len(old.keys() - new.keys()))
    for key in common:
        before, after = old[key], new[key]
        a, b = set(before["member_handles"]), set(after["member_handles"])
        stats["preserved" if a == b else "trimmed" if b < a else "rebound"] += 1
        if a.isdisjoint(b):
            stats["disjoint_rebound"] += 1
        for name in ("symbol_path", "variant_id", "nominal_diameter", "entity_handle"):
            if before.get(name) != after.get(name):
                stats[name + "_change"] += 1
        if before["ports"] != after["ports"]:
            stats["point_change"] += 1
    return dict(stats)


def project_sizes(project):
    """Check the same map from which the optional dictionary is extracted."""
    from check_valve_profile import check_reference
    from valve_profile import check_map
    check_reference(project)
    root = ET.parse(project / "SmartPlant Resources" / "SPPIDDataMap.xml").getroot()
    check_map(root, VALVE_PROFILE)
    sizes = [int(edge.attrib["UID2"].removeprefix("SP_8_")) for edge in root.findall("Rel/IRel")
             if edge.get("UID1") == "SP_8" and edge.get("DefUID") == "MapEnumListMapEnum"]
    require(len(sizes) == len(set(sizes)) == 82, "diameter dictionary changed")
    return set(sizes)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("coverage", type=Path, nargs="?")
    parser.add_argument("data", type=Path, nargs="?")
    parser.add_argument("--probe", type=Path, help="one pinned valve candidate JSON, without XML")
    parser.add_argument("--baseline", type=Path, help="prior frozen probe of the same source, with --probe")
    parser.add_argument("--project", type=Path, help="authorised, pinned reference for size membership")
    args = parser.parse_args()
    if args.baseline and not args.probe:
        parser.error("--baseline requires --probe")
    if not ((args.probe and not args.coverage and not args.data) or
            (not args.probe and args.coverage and args.data)):
        parser.error("supply either --probe or a Coverage/Data pair")
    try:
        sizes = project_sizes(args.project) if args.project else None
        if args.probe:
            probe = _read(args.probe)
            report = compare_candidates(probe, sizes)
            if args.baseline:
                previous = _read(args.baseline)
                report["gate_continuity"] = gate_continuity(previous, probe)
        else:
            coverage = _read(args.coverage)
            report = compare_bundle(coverage, ET.parse(args.data).getroot(), sizes)
    except (OSError, OverflowError, RecursionError, ValueError, TypeError, KeyError, IndexError,
            AttributeError, ET.ParseError):
        parser.exit(2, "Unverified valve evidence. Check the paired inputs and project version locally.\n")
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
