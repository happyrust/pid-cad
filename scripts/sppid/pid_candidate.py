"""Read-only preflight for a platform-generated PID / Data / Meta triple (#183).

This checks one candidate against an independently supplied target Plant.
It does not open a native drawing, contact a database, or authorize delivery.
"""
from __future__ import annotations

import argparse
from collections import Counter
from dataclasses import dataclass
from functools import lru_cache
import hashlib
import io
import json
import math
import re
from pathlib import Path
import stat
import struct
import sys
import xml.etree.ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parent))

from artifact_pid_diff import records
import xml_spec_check
import owner_baseline
from precheck_and_receipt import check_unique_records


class Invalid(ValueError):
    """Only fixed reason codes may leave the local inspection."""


def require(ok, reason):
    if not ok:
        raise Invalid(reason)


@dataclass
class Pair:
    document: str
    plant: str
    links: dict[int, tuple[str, str]]
    names: dict[str, str]
    classes: dict[str, str]
    related: frozenset[str] = frozenset()


def single(element, path):
    hits = element.findall(path)
    require(len(hits) == 1, "ambiguous_xml_record")
    return hits[0]


def check_pair(data: bytes, meta: bytes, stem: str, target: str) -> Pair:
    require(target.strip() and target == target.strip(), "target_plant")
    roots = []
    spec = xml_spec_check.load_spec()
    for kind, raw in (("data", data), ("meta", meta)):
        require(b"<!DOCTYPE" not in raw.upper() and b"<!ENTITY" not in raw.upper()
                and b"\0" not in raw, "xml_declaration")
        require(not xml_spec_check.check_xml_bytes(kind, kind, raw, spec, strict=True),
                "xml_structure")
        root = owner_baseline.xml_bytes(raw)
        check_unique_records(root)
        roots.append(root)
    drawing, version = roots
    require(not any(x.get(k, "").strip() for x in roots for k in ("LoginUser", "LoginPWD")),
            "xml_credentials")
    for key in ("DocUID", "DocName", "Plant", "Project", "Version", "ToolID",
                "ToolSignature", "SoftwareVersion", "SchemaVersion"):
        require(key in drawing.attrib and drawing.get(key) == version.get(key), "xml_identity")
    require(drawing.get("Plant") == target, "target_plant")
    doc = drawing.get("DocUID")
    require(doc and drawing.get("DocName") == stem
            and single(drawing, "PIDDrawing/IObject").get("UID") == doc
            and single(version, "File/IObject").get("Name") == stem + ".pid", "drawing_identity")

    require(Counter(r.tag for r in version) ==
            Counter(DocumentVersion=1, DocumentRevision=1, File=1, Rel=3)
            and all(single(r, "IObject").get("UID") != doc for r in version), "meta_structure")
    reps, models, owners, links = {}, {}, Counter(), {}
    edges = set()
    classes = {}
    for record in drawing:
        uid = single(record, "IObject").get("UID")
        if record.tag == "PIDRepresentation":
            oid = int(single(record, "IDrawingRepresentation").get("GraphicOID", "0"))
            require(0 < oid <= 0xFFFFFFFF, "graphic_oid")
            reps[uid] = oid
        elif record.tag == "Rel":
            rel = single(record, "IRel")
            left, right = rel.get("UID1"), rel.get("UID2")
            edges.add((rel.get("DefUID"), left, right))
            if rel.get("DefUID") == "DwgRepresentationComposition":
                require(left == doc, "wrong_drawing")
                owners[right] += 1
            elif rel.get("DefUID") == "DrawingItems":
                require(left not in links, "duplicate_binding")
                links[left] = right
        elif record.tag != "PIDDrawing":
            classes[uid] = record.tag
            models[uid] = single(record, "IObject").get("Name", "")
    require(all(l in models and r in models for k, l, r in edges
                if k not in ("DwgRepresentationComposition", "DrawingItems")), "business_edge")
    require(reps and len(set(reps.values())) == len(reps), "graphic_oid")
    require(owners == Counter(reps.keys()) and reps.keys() == links.keys()
            and set(links.values()) <= models.keys(), "xml_binding")
    related = frozenset(v for kind, left, right in edges
                        if kind not in ("DwgRepresentationComposition", "DrawingItems")
                        for v in (left, right))
    return Pair(doc, target, {oid: (uid, links[uid]) for uid, oid in reps.items()},
                models, classes, related)


def equipment_review(pair):
    """A blank tag can agree in both files. Flag it for source review, never infer one."""
    equipment = {uid for uid, cls in pair.classes.items() if cls in {
        "PIDMechanicalEquipment", "PIDProcessVessel", "PIDProcessEquipment",
        "PIDHeatTransferEquipment", "PIDHeatTransferEquip",
    }}
    return {
        "unlabeled_equipment": sum(not pair.names[uid].strip() for uid in equipment),
        "equipment_without_business_relations": len(equipment - pair.related),
    }


def u32(data, pos=0):
    require(pos + 4 <= len(data), "short_field")
    return struct.unpack_from("<I", data, pos)[0]


def live(streams, name):
    require(name in streams, "missing_stream")
    raw = streams[name]
    try:
        for start, kind, end in records(raw):
            if not kind & 0x8000:
                yield kind & 0x3FFF, raw[start + 6:end]
    except ValueError as exc:
        raise Invalid("record_chain") from exc


def objects(rows):
    index = {}
    for kind, body in rows:
        oid = u32(body)
        require(oid and oid not in index, "duplicate_oid")
        index[oid] = kind, body
    return index


def body_of(index, oid, kind):
    require(oid in index and index[oid][0] == kind, "symbol_link")
    return index[oid][1]


def check_body(index, sheet, holder, info):
    """Trace the placed definition through the server document, including its child table."""
    page = body_of(index, sheet, 0x114)
    section = u32(page, 4)
    require(u32(body_of(index, section, 0x86), 4) == holder
            and u32(body_of(index, info, 0xBD), 4) == holder, "symbol_owner")
    owner = body_of(index, holder, 0xED)
    key = "Sheets".encode("utf-16le")
    pos = owner.find(key)
    require(pos >= 0 and u32(owner, pos + len(key)) == section, "symbol_sheet")
    count = u32(page, 24)
    require(0 < count <= (len(page) - 28) // 14, "symbol_children")
    ids = [u32(page, 28 + j * 14) for j in range(count)]
    require(len(set(ids)) == count and set(ids) <= index.keys(), "symbol_children")

    parts = []
    lines = set()
    has_body = False
    # Fixed sizes from the writer and the current project symbols.
    fixed = {0x18: 50, 0x59: 43, 0x61: 59, 0x7E: 75}
    for oid in ids:
        kind, part = index[oid]
        require(u32(part, 4) == sheet, "symbol_parent")
        require(len(part) >= 18 and kind in (0x13, 0x18, 0x20, 0x4D, 0x59,
                                             0x5D, 0x61, 0x63, 0x7E, 0x84, 0x115), "unknown_geometry")
        # Compare ordered geometry with the independently frozen source census.
        # Local OIDs, style indices and rectangle edge IDs change during embedding.
        end = 62 if kind == 0x20 and len(part) >= 62 and len(part) == 62 + 4 * u32(part, 58) else None
        payload = part[12:14] + part[18:end]
        parts.append(hashlib.sha256(repr((kind, payload)).encode()).hexdigest())
        if kind in fixed:
            require(len(part) == fixed[kind], "geometry_length")
        if kind in (0x59, 0x61):
            values = struct.unpack_from("<3d" if kind == 0x59 else "<5d", part, 18)
            require(all(map(math.isfinite, values)) and values[2] > 0, "circle_geometry")
        if kind == 0x7E:
            arc = struct.unpack_from("<7d", part, 18)
            # The semi-axis is a vector. A vertical axis or ratio above one is valid.
            require(all(map(math.isfinite, arc)) and arc[4:6] != (0.0, 0.0)
                    and arc[6] > 0 and part[74] in (0, 1), "ellipse_geometry")
        if kind == 0x18:
            a, b, c, d = struct.unpack_from("<dddd", part, 18)
            require(all(map(math.isfinite, (a, b, c, d))), "invalid_line")
            has_body |= (a, b) != (c, d)
            lines.add(tuple(sorted(((a, b), (c, d)))))
        else:
            has_body = True
    require(has_body, "empty_geometry")
    # The legacy writer emits exactly these diagonals (metres). Ignore stroke order/direction.
    cross = {((-.002, -.002), (.002, .002)), ((-.002, .002), (.002, -.002))}
    require(count != 2 or lines != cross, "placeholder")
    return parts


def check_site(properties):
    """Check path agreement without ever resolving or opening an embedded path."""
    require(properties.startswith(b"OLES") and len(properties) > 18, "symbol_site")
    end = next((i for i in range(16, len(properties) - 1, 2)
                if properties[i:i+2] == b"\0\0"), None)
    require(end is not None and end + 12 <= len(properties), "symbol_site")
    absolute = properties[16:end].decode("utf-16le")
    relative = properties[end + 8:].decode("utf-16le")
    require(relative.endswith("\0\0") and relative.startswith("\\"), "symbol_site")
    name = relative[1:-2]
    require(name.casefold().endswith(".sym") and not any(c in name for c in "/:\0")
            and not {"", ".", ".."}.intersection(name.split("\\"))
            and absolute.endswith("\\Ref\\Symbols\\" + name), "symbol_site")
    return name.replace("\\", "/")


def check_sheet_geometry(kind, raw):
    """Check Sheet6 strokes and labels, whose headers differ from symbol children."""
    if kind in (0x18, 0x84):
        require(len(raw) >= 22 and raw[12:14] == b"\0\0", "sheet_stroke")
        if kind == 0x18:
            require(len(raw) == 50, "sheet_stroke")
            start = 18
        else:
            count = u32(raw, 18)
            require(count >= 2 and len(raw) == 24 + 16 * count
                    and raw[22:24] == b"\x01\x01", "sheet_stroke")
            start = 24
        points = struct.iter_unpack("<dd", memoryview(raw)[start:])
        first = next(points)
        require(all(map(math.isfinite, first)), "sheet_stroke")
        distinct = False
        for point in points:
            require(all(map(math.isfinite, point)), "sheet_stroke")
            distinct |= point != first
        require(distinct, "sheet_stroke")
    elif kind == 0x4D:
        require(len(raw) >= 60, "sheet_text")
        subtype, tail, count = struct.unpack_from("<HHH", raw, 18)
        require((subtype, tail) == (1, 1) and count <= 1024
                and len(raw) == 60 + count * 2, "sheet_text")
        try:
            raw[24:-36].decode("utf-16le")
        except UnicodeDecodeError as exc:
            raise Invalid("sheet_text") from exc
        x, y, cosine, sine = struct.unpack_from("<4d", raw, len(raw) - 36)
        require(all(map(math.isfinite, (x, y, cosine, sine)))
                and math.isclose(math.hypot(cosine, sine), 1.0, abs_tol=1e-8)
                and raw[-1] in (0x05, 0x15, 0x25), "sheet_text")


def check_labels(graphics, attribute_ids):
    """Native label -> symbol, its P&ID attribute row and the child text -> label."""
    children = set()
    for oid, (kind, raw) in graphics.items():
        if kind != 0xFA:
            continue
        require(len(raw) == 98 and raw[12:16] == b"\0\0\x02\0"
                and raw[28:34] == b"\x01\0\xfb\xff\x01\0", "label_header")
        symbol, row, text = (u32(raw, pos) for pos in (16, 22, 34))
        require(symbol in graphics and graphics[symbol][0] == 0xCE
                and attribute_ids.get(symbol) == row, "label_owner")
        require(text in graphics and graphics[text][0] == 0x4D and text not in children,
                "label_text")
        child = graphics[text][1]
        require(u32(child, 4) == oid and child[12:14] == b"\x10\0", "label_parent")
        children.add(text)
    require(all(oid in children or (u32(raw, 4) in (0, 6) and raw[12:14] == b"\0\0")
                for oid, (k, raw) in graphics.items() if k == 0x4D), "label_orphan")


def check_symbols(streams, bound, kinds=None, inventory=None, *, paths=None, attribute_ids=None):
    graphics = objects(live(streams, "Sheet6"))
    for kind, raw in graphics.values():
        check_sheet_geometry(kind, raw)
    require(set(bound) <= graphics.keys(), "missing_graphic")
    for oid, role in (kinds or {}).items():
        expected = {b"Symbol": (0xCE,), b"Connector": (0x18, 0x84)}
        require(graphics[oid][0] in expected.get(role, ()), "graphic_type")
    if attribute_ids is not None:
        check_labels(graphics, attribute_ids)
    symbols = [(oid, raw) for oid, (kind, raw) in graphics.items() if kind == 0xCE]
    if not symbols:
        return 0, 0
    sites = objects((k, b) for k, b in live(streams, "PSMcluster0") if k in (0x4A, 0xEC))
    servers, checked, sheets = {}, {}, set()
    for oid, raw in symbols:
        require(oid in bound and len(raw) == 113, "symbol_placement")
        require(raw[14:25] == bytes.fromhex("100000001c4c000001000b")
                and raw[33:37] == b"\x02\x00\xa7\x50", "symbol_header")
        a, b, c, d, x, y, scale = struct.unpack_from("<7d", raw, 37)
        determinant = a * d - b * c
        require(all(map(math.isfinite, (a, b, c, d, x, y, scale, determinant)))
                and scale > 0 and math.isclose(abs(determinant), 1.0, abs_tol=1e-8)
                and math.isclose(math.hypot(a, b), 1.0, abs_tol=1e-8)
                and math.isclose(math.hypot(c, d), 1.0, abs_tol=1e-8)
                and abs(a * c + b * d) < 1e-8, "symbol_transform")
        site, sheet, server = u32(raw, 29), u32(raw, 105), u32(raw, 109)
        name = check_site(streams.get(f"JSite{site}/JProperties", b""))
        if paths is not None:
            paths[oid] = name
        if site in checked:
            require(checked[site] == (server, sheet), "symbol_reuse")
            continue
        require((server, sheet) not in sheets, "symbol_reuse")
        sheets.add((server, sheet))
        body_of(sites, server, 0x4A)
        flavor = body_of(sites, site, 0xEC)
        if server not in servers:
            servers[server] = objects(live(streams, f"JSite{server}/PSMcluster0"))
        parts = check_body(servers[server], sheet, u32(flavor, 36), u32(flavor, 40))
        if inventory is not None:
            require(name not in inventory, "duplicate_symbol_name")
            inventory[name] = parts
        checked[site] = server, sheet
    return len(symbols), len(checked)


def attribute(row):
    if row[25:40] != b"P&IDAttributes\0":
        return None
    require(len(row) >= 40 and struct.unpack_from("<H", row, 18)[0] == len(row) - 20,
            "attribute_length")
    values = {}
    pos = 20
    while pos < len(row):
        require(len(row) - pos >= 5, "attribute_length")
        tag, size = struct.unpack_from("<HH", row, pos)
        require(5 <= size <= len(row) - pos, "attribute_length")
        if tag == 0x8010:
            key, sep, value = row[pos + 5:pos + size].partition(b"\0")
            require(key and sep and key not in values and value.endswith(b"\0"), "attribute_field")
            values[key] = value[:-1]
        pos += size
    if values.get(b"ModelItemType") == b"Drawing" and not values.get(b"DrawingID"):
        return None
    return u32(row, 12), values


# Platform writer's class names in P&IDAttributes, distinct from the XML vocabulary.
MODEL_TYPES = {
    "PIDPipingComponent": "PipingComp", "PIDHeatTransferEquipment": "Exchanger",
    "PIDMechanicalEquipment": "Mechanical", "PIDProcessEquipment": "EquipmentOther",
    "PIDNote": "Note", "PIDBranchPoint": "OPC", "PIDProcessVessel": "Vessel",
    "PIDNozzle": "Nozzle", "PIDPipingConnector": "PipeRun", "PIDSignalConnector": "SignalRun",
    "PIDInstrument": "Instrument", "PIDInlineInstrument": "Instrument",
    "PIDControlSystemFunction": "Instrument",
}


def check_binary(streams, properties, pair, inventory=None, *, paths=None):
    for field, expected in (("_SPID", pair.document), ("_PlantName", pair.plant)):
        values = [p["value"] for p in properties if p.get("property_name") == field]
        require(len(values) == 1, "pid_identity")
        value = values[0]
        if isinstance(value, bytes):
            value = value.rstrip(b"\0").decode("ascii")
        require(value == expected, "pid_identity")
    found, kinds, attribute_ids = {}, {}, {}
    for kind, row in live(streams, "Unclustered Dynamic Attributes"):
        if kind != 0x89:
            continue
        parsed = attribute(row)
        if parsed is None:
            continue
        oid, fields = parsed
        require(oid not in found and fields.get(b"DrawingNo") == pair.document.encode("ascii"),
                "pid_binding")
        model = fields.get(b"ModelID", b"").decode("ascii")
        require(model in pair.names, "pid_binding")
        require(pair.names[model].encode("utf-8") == fields.get(b"ItemTag", b""), "item_tag")
        cls = pair.classes[model]
        expected_type = MODEL_TYPES.get(cls, cls).encode("ascii")
        role = b"Connector" if cls in ("PIDPipingConnector", "PIDSignalConnector") else b"Symbol"
        require(fields.get(b"ModelItemType") == expected_type
                and fields.get(b"DrawingItemType") == role, "model_type")
        attribute_ids[oid] = u32(row)
        kinds[oid] = role
        found[oid] = fields.get(b"DrawingID"), fields.get(b"ModelID")
    expected = {key: (rep.encode("ascii"), model.encode("ascii"))
                for key, (rep, model) in pair.links.items()}
    require(found == expected, "pid_binding")
    require(len(set(attribute_ids.values())) == len(attribute_ids) and 0 not in attribute_ids.values(),
            "attribute_identity")
    return check_symbols(streams, pair.links, kinds, inventory, paths=paths, attribute_ids=attribute_ids)


LIMIT = 64 * 1024 * 1024


def read_file(path: Path) -> bytes:
    require(path.is_absolute() and ".." not in path.parts
            and not path.drive.startswith("\\\\"), "file_path")
    for node in (*reversed(path.parents), path):
        info = node.lstat()
        require(not stat.S_ISLNK(info.st_mode)
                and not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                "linked_path")
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
            and 0 < info.st_size <= LIMIT, "file_size")
    with path.open("rb") as source:
        raw = source.read(LIMIT + 1)
    require(len(raw) == info.st_size, "file_changed")
    return raw


def read_compound(raw):
    require(raw.startswith(bytes.fromhex("d0cf11e0a1b11ae1")) and len(raw) >= 4096,
            "compound_file")
    try:
        import olefile
    except ImportError as exc:
        raise Invalid("olefile_required") from exc
    try:
        with olefile.OleFileIO(io.BytesIO(raw), raise_defects=olefile.DEFECT_INCORRECT) as doc:
            streams = {}
            for parts in doc.listdir():
                name = "/".join(parts)
                require(all("/" not in part for part in parts) and name not in streams, "stream_name")
                if len(parts) == 1 and name.startswith("Sheet"):
                    require(name == "Sheet6", "unsupported_sheet")
                if name not in ("Sheet6", "PSMcluster0", "Unclustered Dynamic Attributes") and not (
                    len(parts) == 2 and parts[0].startswith("JSite")
                    and parts[1] in ("PSMcluster0", "JProperties")
                ):
                    continue
                size = doc.get_size(parts)
                require(0 < size <= len(raw), "stream_size")
                streams[name] = doc.openstream(parts).read()
                require(len(streams[name]) == size, "stream_size")
            props = doc.get_userdefined_properties("\x05DocumentSummaryInformation")
            require(doc.root.clsid and not doc.parsing_issues, "compound_file")
            return streams, props
    except Invalid:
        raise
    except Exception as exc:
        # Do not forward library diagnostics containing document properties or paths.
        raise Invalid("compound_file") from exc


# Reviewed three-way classification uses the complete type tuple from the
# existing project class map. A valve tag prefix alone has no type authority.
@lru_cache(maxsize=1)
def valve_types():
    spec = json.loads((Path(__file__).resolve().parents[2] / "assets" /
                       "pid-class-map.json").read_text(encoding="utf-8"))
    types = {}
    for v in spec["variants"]:
        if v["class"] != "PIDPipingComponent":
            continue
        families = {valve_family(p) for p in v["symbol_paths"]} - {None}
        if len(families) != 1:
            continue
        key = tuple(v["codelist_values"].get(f"IPipingComponent.PipingComponentType{i}")
                    for i in range(1, 4))
        if all(key):
            types.setdefault(key, set()).update(families)
    return {k: next(iter(v)) for k, v in types.items() if len(v) == 1}


def valve_family(path):
    name = path.replace("\\", "/").casefold()
    match = re.fullmatch(r"piping/valves/2 way common/(gate|globe|ball) valve type [0-9]+(?: - clamp)?\.sym", name)
    return match[1] if match else None


def valve_review(drawing, links, paths=None, *, issues=None):
    """Count declared port roles per graphic without inferring physical continuity."""
    models = {obj.find("IObject").get("UID"): obj for obj in drawing
              if obj.tag not in ("Rel", "PIDDrawing", "PIDRepresentation")}
    ports, roles = {}, {}
    types = valve_types()
    paths = paths or {}
    occupied = set()
    for rel in drawing.findall("Rel/IRel"):
        left, right, kind = (rel.get(k) for k in ("UID1", "UID2", "DefUID"))
        if kind == "PipingPortComposition":
            require(left in models and models[left].tag == "PIDPipingPort"
                    and left not in ports and right in models
                    and models[right].tag not in ("PIDPipingPort", "PIDPipingConnector"),
                    "port_owner")
            ports[left] = right
        elif kind in ("PipingEnd1Conn", "PipingEnd2Conn", "PipingTapOrFitting"):
            require(left in models and right in models
                    and models[right].tag == "PIDPipingConnector", "port_peer")
            # A branch point can connect directly. Only a piping port needs an owner.
            if models[left].tag == "PIDPipingPort":
                roles.setdefault(left, []).append(kind)
            if kind != "PipingTapOrFitting":
                require((kind, right) not in occupied, "duplicate_end")
                occupied.add((kind, right))
    require(all(uid in ports for uid, obj in models.items() if obj.tag == "PIDPipingPort"),
            "port_owner")
    result = []
    for oid, (_, model) in sorted(links.items()):
        obj = models[model]
        component = obj.find("IPipingComponent")
        if obj.tag != "PIDPipingComponent":
            continue
        fields = {} if component is None else component.attrib
        code = fields.get("PipModelCode", "").strip().casefold()
        key = tuple(fields.get(f"PipingComponentType{i}") for i in range(1, 4))
        profile = types.get(key)
        symbol = valve_family(paths.get(oid, ""))
        if not (symbol or profile or "valve" in code):
            continue
        attached = [uid for uid, owner in ports.items() if owner == model]
        counts = Counter(k for uid in attached for k in roles.get(uid, ()))
        size = obj.find("IPipeCrossSectionItem")
        result.append(dict(graphic=oid, has_tag=bool(obj.find("IObject").get("Name", "").strip()),
                           has_diameter=size is not None and bool(size.get("NominalDiameter", "").strip()),
                           ports=len(attached), end1=counts["PipingEnd1Conn"],
                           end2=counts["PipingEnd2Conn"], tap=counts["PipingTapOrFitting"],
                           unlinked_ports=sum(uid not in roles for uid in attached)))
        if issues is not None:
            model_type = next((family for family in ("gate", "globe", "ball")
                               if code == family + " valve"), None)
            reasons = []
            if not result[-1]["has_tag"]:
                reasons.append("missing_tag")
            if not result[-1]["has_diameter"]:
                reasons.append("no_direct_diameter")
            if not code:
                reasons.append("model_empty" if "PipModelCode" in fields else "model_missing")
            if len({f for f in (symbol, profile, model_type) if f}) > 1:
                reasons.append("type_conflict")
            if (symbol or profile) and (not profile or not symbol):
                reasons.append("type_unconfirmed")
            if (symbol or profile) and len(attached) != 2:
                reasons.append("two_way_port_review")
            if result[-1]["unlinked_ports"]:
                reasons.append("unlinked_port")
            if any(len(roles.get(uid, ())) > 1 for uid in attached):
                reasons.append("multiple_roles")
            if reasons:
                issues.append({"graphic": oid, "reasons": reasons})
    return result


def compare_bodies(inventory, catalogue, digest):
    raw = read_file(catalogue)
    require(hashlib.sha256(raw).hexdigest() == digest, "catalogue_revision")
    source = json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique_fields)
    require(isinstance(source, dict), "source_definition")
    for name, parts in inventory.items():
        require(name in source and parts == [part["signature"] for part in source[name]["parts"]],
                "source_definition")


def unique_fields(pairs):
    obj = {}
    for key, value in pairs:
        require(key not in obj, "duplicate_json_field")
        obj[key] = value
    return obj


def check_plot(raw):
    """Read and render the one drawing page. This cannot check its visual meaning."""
    try:
        import pymupdf as fitz
    except ImportError as exc:
        raise Invalid("pymupdf_required") from exc
    require(raw.startswith(b"%PDF-") and raw.rstrip().endswith(b"%%EOF"), "receipt_plot")
    try:
        with fitz.open(stream=raw, filetype="pdf") as pdf:
            require(pdf.is_pdf and not pdf.is_repaired and not pdf.needs_pass
                    and len(pdf) == 1, "receipt_plot")
            page = pdf[0]
            box = page.rect
            require(not box.is_empty and not box.is_infinite
                    and page.get_contents(), "receipt_plot")
            scale = min(1.0, 1024 / max(box.width, box.height))
            pix = page.get_pixmap(matrix=fitz.Matrix(scale, scale), colorspace=fitz.csGRAY,
                                  alpha=False, annots=False)
            pixels = pix.samples
            require(pixels and min(pixels) < max(pixels), "receipt_plot")
    except Invalid:
        raise
    except Exception as exc:
        raise Invalid("receipt_plot") from exc


def check_receipt(pid, receipt, digest, target, document):
    """Verify the batch inventory and the five files for this particular sheet."""
    raw = read_file(receipt)
    require(hashlib.sha256(raw).hexdigest() == digest, "receipt_revision")
    summary = json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique_fields)
    require(isinstance(summary, dict) and type(summary.get("files_failed")) is int
            and summary["files_failed"] == 0 and summary.get("errors") == [], "receipt_status")
    sheets, hashes = summary.get("sheets"), summary.get("files_sha256")
    checks = summary.get("checks_by_sheet")
    require(isinstance(sheets, list) and sheets and isinstance(hashes, dict)
            and isinstance(checks, dict) and len(checks) == len(sheets)
            and all(type(summary.get(k)) is int and summary[k] == len(sheets)
                    for k in ("files_converted", "pid_files_written", "pdf_files_plotted",
                              "strict_pairs_checked", "plots_checked")), "receipt_count")
    suffixes = (".pid", "_Data.xml", "_Meta.xml", "_Coverage.json", ".pidplot.pdf")
    names, documents = set(), set()
    selected = None
    for row in sheets:
        require(isinstance(row, dict), "receipt_sheet")
        stem, uid = row.get("drawing_name"), row.get("doc_uid")
        require(isinstance(stem, str) and stem.strip() and not any(c in stem for c in "/\\:")
                and stem.casefold() not in names and isinstance(uid, str) and uid.strip()
                and uid.casefold() not in documents and row.get("plant") == target, "receipt_sheet")
        names.add(stem.casefold())
        documents.add(uid.casefold())
        status = checks.get(stem)
        require(isinstance(status, dict) and status.get("plot") == "passed"
                and status.get("strict_vendor") == "passed", "receipt_status")
        require(all(isinstance(hashes.get(stem + suffix), str)
                    and re.fullmatch("[0-9a-f]{64}", hashes[stem + suffix])
                    for suffix in suffixes), "receipt_files")
        if stem == pid.stem and uid == document:
            selected = row
    require(len(hashes) == len(sheets) * len(suffixes) and selected is not None, "receipt_identity")
    for suffix in suffixes:
        p = pid.with_name(pid.stem + suffix)
        data = read_file(p)
        require(hashlib.sha256(data).hexdigest() == hashes[p.name], "receipt_file")
        if suffix == "_Coverage.json":
            coverage = json.loads(data.decode("utf-8-sig"), object_pairs_hook=unique_fields)
            require(coverage == selected, "receipt_coverage")
        if suffix == ".pidplot.pdf":
            verification = selected.get("pid_verification")
            require(isinstance(verification, dict)
                    and verification.get("b_level_pdf_bytes") == len(data), "receipt_plot_size")
            check_plot(data)
    require(read_file(receipt) == raw, "receipt_changed")


def inspect(pid: Path, target: str, *, catalogue=None, digest=None,
            receipt=None, receipt_digest=None):
    require(pid.suffix == ".pid" and pid.stem.strip(), "file_name")
    paths = [pid.with_name(pid.stem + s) for s in (".pid", "_Data.xml", "_Meta.xml")]
    raw, data, meta = files = [read_file(p) for p in paths]
    pair = check_pair(data, meta, pid.stem, target)
    streams, properties = read_compound(raw)
    inventory, symbol_paths = {}, {}
    placed, definitions = check_binary(streams, properties, pair, inventory, paths=symbol_paths)
    require((catalogue is None) == (digest is None), "catalogue_revision")
    if catalogue is not None:
        compare_bodies(inventory, catalogue, digest)
    require((receipt is None) == (receipt_digest is None), "receipt_revision")
    if receipt is not None:
        check_receipt(pid, receipt, receipt_digest, target, pair.document)
    issues = []
    valves = valve_review(owner_baseline.xml_bytes(data), pair.links, symbol_paths, issues=issues)
    blockers = [r for r in issues if {"type_conflict", "missing_tag"}.intersection(r["reasons"])]
    require(all(read_file(p) == value for p, value in zip(paths, files)), "file_changed")
    return {"bindings": len(pair.links), "symbols": placed, "definitions": definitions,
            "source_geometry": "CHECKED" if catalogue is not None else "NOT_CHECKED",
            "receipt": "CHECKED" if receipt is not None else "NOT_CHECKED",
            "valves": valves, "valve_issues": issues, "blocking_graphics": [r["graphic"] for r in blockers],
            "engineering_acceptance": "BLOCKED" if blockers else "NOT_VERIFIED",
            "unnamed_symbols": sorted(oid for oid, (_, model) in pair.links.items()
                                      if pair.classes[model] not in ("PIDPipingConnector",
                                                                    "PIDSignalConnector")
                                      and not pair.names[model].strip()),
            **equipment_review(pair)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("pid", type=Path, help="Absolute path to one local .pid")
    parser.add_argument("--plant", required=True, help="Independently verified target Plant")
    parser.add_argument("--body-catalogue", type=Path, help="Independent source geometry census")
    parser.add_argument("--body-sha256", help="Expected SHA-256 of the source geometry census")
    parser.add_argument("--receipt", type=Path, help="Frozen batch summary for this five-file set")
    parser.add_argument("--receipt-sha256", help="Independent SHA-256 of the batch summary")
    args = parser.parse_args(argv)
    result = {"mode": "offline_candidate", "consistent": False, "native_acceptance": "NOT_RUN",
              "delivery_approved": False}
    try:
        result.update(inspect(args.pid, args.plant, catalogue=args.body_catalogue,
                              digest=args.body_sha256, receipt=args.receipt,
                              receipt_digest=args.receipt_sha256))
    except Invalid as exc:
        result["reason"] = str(exc)
    except (OSError, ValueError, TypeError, ET.ParseError, IndexError, KeyError, struct.error,
            owner_baseline.expat.ExpatError, RecursionError, OverflowError):
        result["reason"] = "invalid_input"
    else:
        result["consistent"] = True
    print(json.dumps(result, sort_keys=True))
    if not result["consistent"]:
        return 2
    return 3 if result.get("blocking_graphics") else 0


if __name__ == "__main__":
    raise SystemExit(main())
