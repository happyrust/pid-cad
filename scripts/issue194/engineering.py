"""Build a private, deterministic engineering catalogue from authorised native media."""
import argparse
from collections import Counter, defaultdict
import csv
import os
import io
import json
import math
from pathlib import Path
import re
import struct
from xml.etree import ElementTree as ET
from zipfile import ZipFile

import olefile

from catalog import bounded, digest, library_bytes, norm
from catalogue import ELEMENTS, NAMES, ROLE_BY_TYPE, CATEGORIES, ROLE, render, preview
from drawing_check import active
from native import build, decode_view, encode, inspect_sources
from observations import ARCHIVE, DRAWINGS, attributes, collect, member, require, rows
from properties import source_properties
from run_paths import check_run
from valve_profile import VALVE_PROFILE, check_fields, check_map

STANDARD = "default_ansi_si"
TYPES = {
    "Vessel": "VESSEL", "Mechanical": "EQUIPMENT", "EquipmentOther": "EQUIPMENT",
    "Exchanger": "HEAT_EXCHANGER", "PipingComp": "FITTING", "Nozzle": "NOZZLE",
    "Instrument": "INSTRUMENT", "InstrLoop": "INSTRUMENT_LOOP", "System": "SYSTEM",
    "OPC": "CONNECTOR", "SignalRun": "SIGNAL_LINE", "PipeRun": "PIPE_LINE",
    "AreaBreak": "AREA_BREAK", "ItemNote": "NOTE", "_Gap": "GAP", "Package": "PACKAGE",
    "Label": "LABEL",
}
EXTRA_NAMES = {
    "Circle": "圆", "PLC Func Access in Prime Loc": "主控室可编程控制器功能",
    "Item Note & Label": "对象备注及标签", "Hydraulic": "液压信号线",
    "Electric Motor Type 1": "电动机 1 型",
    "Primary Piping": "工艺主管线", "Secondary Piping": "工艺次管线",
    "Connect to Process": "连接工艺过程", "Electric": "电信号线",
    "Concentric Reducer": "同心异径管", "Eccentric Reducer": "偏心异径管",
    "Flanged Nozzle with blind": "带盲板法兰管口", "Cleaning Tee": "清管三通",
    "PG-Pressure Gauge": "压力表", "PT-Pressure Transmitter": "压力变送器",
    "TT-Temperature Transmitter": "温度变送器", "TG-Temperature Gauge": "温度计",
    "DCS Func Access in Prime Loc": "主控室集散控制系统功能",
    "SQ Number": "编号", "SQ Line  Number 01": "管线编号 01", "Off-Unit SQ": "跨装置页间连接符",
    "End of Group-All": "属性组终止", "2 Way Generic Body Type 1": "直通阀体 1 型",
    "2 Way Generic Body Type 2": "直通阀体 2 型", "2 Way Generic Body Type 3": "直通阀体 3 型",
    "SQ Tag Number with Balloon": "带圆框位号", "Remarks Chinese_large": "中文备注（大）",
    "Alarm High": "高报警", "Alarm Low": "低报警", "Alarm High High": "高高报警",
    "Alarm Low Low": "低低报警", "SQ Equipment ID": "设备编号", "Up Remarks": "上方备注",
    "LT-DP Level Transmitter": "差压液位变送器", "Insulation Joint": "绝缘接头",
    "Y-Strainer with flange": "法兰式 Y 型过滤器", "2 Way Globe Type 3": "直通截止阀 3 型",
    "Cap": "管帽", "PV-Pressure Regulating Valve with Flange": "带法兰压力调节阀",
    "Pneumatic": "气动信号线", "Set Fire Point": "消防点", "Set Fire Tag": "消防标记",
    "Block": "图块", "Diaphragm Actuator": "薄膜执行机构", "Safety Valve Type 2": "安全阀 2 型",
    "LG-Magnetic Float Gauge": "磁浮子液位计", "1to1Parametric V Drum": "参数化立式容器",
    "SQ Tag Number": "位号", "Nominal Diameter Break": "公称直径分界",
    "Turn off the system signal": "系统关断信号", "Rating": "压力等级",
    "FT-Ultrasonic Flowmeter": "超声波流量计", "Flange Blind": "盲法兰",
    "Quick Connection": "快速接头", "Chemical Injector": "化学注入装置", "Electric Motor": "电动机",
    "Skid Mounted Equipment": "撬装设备", "Wellhead Control Panel": "井口控制盘",
    "thermal insulation thickness": "绝热厚度", "Red Nominal Diameter": "异径公称直径",
    "MOV-GLV-Electrically Operated Valve with Flange 02": "带法兰电动截止阀 02",
    "Dual Action Cyl Act": "双作用气缸执行机构", "FT-Rotor Flowmeter": "转子流量计",
    "Metering Pump": "计量泵", "Wellhead Christmas Tree 02": "采气树 02",
    "CPE Title Block Label": "标题栏标签", "Parametric Black Box": "参数化黑箱",
    "2 Way Ball Type 1": "直通球阀 1 型", "MOV-Electrically Operated Valve": "电动阀",
    "Pulsation Damper": "脉动阻尼器", "Centrifugal Pump": "离心泵", "Pressure Setting 02": "压力设定值 02", "ESD Interlock": "紧急关断联锁",
    "Y-Strainer": "Y 型过滤器", "Plug Valve Type 1": "旋塞阀 1 型", "Manway-Small": "小型人孔",
    "3-Way Solenoid Valve": "三通电磁阀", "End of Group": "属性组终止", "Line": "直线",
    "I-P Converter": "电气转换器",
    "Disc Single-Func Field Mounted": "现场安装单功能仪表",
}
FAMILIES = {"Ball Valve": "球阀", "Globe Valve": "截止阀", "Gate Valve": "闸阀",
            "Check Valve": "止回阀", "Flange": "法兰", "Filter": "过滤器"}


def title(path):
    name = Path(path).stem.strip()
    for en, zh in FAMILIES.items():
        match = re.fullmatch(re.escape(en) + r" Type (\d+)", name)
        if match:
            return zh + " " + match[1] + " 型"
    return EXTRA_NAMES.get(name, NAMES.get(name, name))


def component_type(path, props, index):
    """Only the six reviewed identities have a checked native type and end style."""
    kind = props.get("_Item Type")
    for family in VALVE_PROFILE["valves"]:
        for view in family["views"]:
            if path != view["path"]:
                continue
            expected = ("PipingComp", "6", "1", str(family["component_type"]))
            require(STANDARD == VALVE_PROFILE["standard"] and isinstance(index, dict) and
                    isinstance(index.get("CatalogItem"), str) and norm(index["CatalogItem"]) == path and
                    tuple(index.get(k) for k in ("ItemType", "Class", "Subclass", "Type")) == expected,
                    f"{path}: missing or inconsistent catalogue identity")
            require(tuple(str(props.get(k)) for k in ("_Item Type", "PipingCompClass",
                    "PipingCompSubclass", "PipingCompType")) == expected and
                    str(props.get("ConnectionType")) == str(view["connection_type"]) and
                    str(props.get("_ConnectPoints")) == str(family["ports"]),
                    f"{path}: native valve type, end style or point count changed")
            return family["kind"], dict(component_class=6, component_subclass=1,
                                        component_type=family["component_type"],
                                        connection_type=view["connection_type"])
    # Keep previously supported catalogue entries outside the reviewed six unchanged.
    if kind == "PipingComp" and str(props.get("PipingCompClass")) == "6" and "/Valves/" in path:
        return {"23": "VALVE_BALL", "28": "VALVE_GLOBE"}.get(str(props.get("PipingCompType")), "VALVE"), None
    return TYPES.get(kind), None


def identity(library, path):
    require(norm(path) == path and "\0" not in library + path, "invalid source identity")
    return digest((library + "\0" + path).encode())


def changed_valve_entries(previous, candidate):
    """Return stable references that need review before a project switches revisions."""
    for catalog in (previous, candidate):
        require(catalog.get("schema") == "autopid.library.v1" and
                catalog.get("standard_id") == STANDARD and catalog.get("archive") == ARCHIVE,
                "incompatible library revision")
    paths = {view["path"] for family in VALVE_PROFILE["valves"] for view in family["views"]}

    # Single-reference comparisons are also used by offline checks. A
    # manifest or a pair that declares types must carry all dependencies.
    manifests = any("types" in catalog for catalog in (previous, candidate))

    def select(catalog):
        result = {}
        checked = set()
        for row in catalog["entries"]:
            path = row["path"]
            if path not in paths:
                continue
            require(path not in result and row.get("id") == identity(STANDARD, path),
                    "ambiguous or changed catalogue identity")
            usage = row.get("usage")
            require(type(usage) is int and 0 <= usage < 2**64, "invalid valve usage")
            evidence = row.get("valve")
            if evidence is not None:
                require(type(row.get("source_ports")) is int and isinstance(evidence, dict) and
                        all(type(v) is int for v in evidence.values()),
                        "invalid valve evidence")
                props = {"_Item Type": row.get("kind"), "_ConnectPoints": row.get("source_ports"),
                         "PipingCompClass": evidence.get("component_class"),
                         "PipingCompSubclass": evidence.get("component_subclass"),
                         "PipingCompType": evidence.get("component_type"),
                         "ConnectionType": evidence.get("connection_type")}
                kind, expected = component_type(path, props, row.get("index"))
                require((kind, expected) == (row.get("type_code"), evidence) and row.get("role") == "element",
                        "conflicting valve reference")
                checked.add(path)
            result[path] = (usage > 0,) + tuple(row.get(k) for k in (
                "sha256", "view_sha256", "role", "type_code", "valve", "ports", "anchors",
                "geometry", "port_sheet", "source_ports", "error"))
        if manifests or result.keys() == paths:
            declared = catalog.get("types")
            require(isinstance(declared, list) and all(isinstance(t, str) for t in declared),
                    "invalid catalogue types")
            if checked or "VALVE_GATE" in declared:
                required = {"VALVE"} | {family["kind"] for family in VALVE_PROFILE["valves"]}
                require(checked == paths and required.issubset(declared),
                        "missing valve reference or type dependency")
        return result

    left, right = select(previous), select(candidate)
    return sorted(path for path in paths if left.get(path) != right.get(path))


def rows_by_source(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate source " + key)
        result[key] = value
    return result


def classify_paths(files, index):
    return dict(both=len(files.keys() & index.keys()), files_only=sorted(files.keys() - index.keys()),
                index_only=sorted(index.keys() - files.keys()))


def drawing_usage(backup):
    ids = {r["SP_ID"] for r in rows(backup, "Drawing", ("SP_ID",))}
    live, stock = Counter(), Counter()
    for r in rows(backup, "Representation", ("SP_DrawingID", "FileName")):
        name = r["FileName"]
        if name.lower().endswith(".sym"):
            (live if r["SP_DrawingID"] in ids else stock)[norm(name.replace("~~", "'"))] += 1
    return live, stock


def audit_drawings(before, after):
    old, new = Counter(before.values()), Counter(after.values())
    missing = defaultdict(list)
    for k in sorted(before.keys() - after.keys()):
        missing[before[k]].append(k)
    renamed = []
    for k in sorted(after.keys() - before.keys()):
        group = missing[after[k]]
        if group:
            renamed.append({"from": group.pop(0), "to": k})
    return dict(identical_content=sum((old & new).values()), renamed=renamed,
                same_name_different_content=sorted(k for k in before.keys() & after.keys()
                                                   if before[k] != after[k]))


def role_counts(entries):
    result = {}
    for row in entries:
        group = result.setdefault(row["role"], dict(total=0, on_drawing=0, needs_sample=0))
        group["total"] += 1
        group["on_drawing"] += int(row["usage"] > 0)
        group["needs_sample"] += int(not row["usage"] and row["role"] != "placeholder")
    return result


def join_ports(origin, points, metadata, expected):
    output = {}
    seen = set()
    for oid, p in metadata:
        num = p["ForeignKey"]
        require(oid in points and oid not in seen and type(num) is int and num > 0
                and num not in output, "ambiguous connection point")
        seen.add(oid)
        pos = [round((v-o) * 1000, 10) for v, o in zip(points[oid], origin, strict=True)]
        angles = [round(math.degrees(p["A" + str(i+1)]), 8) % 360 for i in range(p["AngleCount"])]
        require(all(math.isfinite(x) for x in pos + angles), "invalid connection point")
        output[num] = dict(number=num, oid=oid, at=pos, native_type=str(p["Type"]),
                           angles=angles, capacity=p["MaxConnectedLines"], direction="unknown")
    require(len(output) == expected, "connection count differs")
    return [output[n] for n in sorted(output)]


def decode_connections(streams, display, expected):
    """Use object and sheet identifiers, including points stored in PSM clusters."""
    origins, candidates, metadata = [], defaultdict(dict), defaultdict(list)
    for name, records in streams:
        page_name = re.fullmatch(r"Sheet([0-9]+)", name)
        for k, record in records:
            if k == 0xBD and not page_name:
                if len(record) >= 38:
                    origins.append(struct.unpack_from("<dd", record, 22))
            elif k == 0x5E:
                require(len(record) == 40, "malformed point")
                oid, page = struct.unpack_from("<II", record, 6)
                if page_name:
                    require(page == int(page_name[1]), "inconsistent point sheet")
                require(oid not in candidates[page], "duplicate point")
                candidates[page][oid] = struct.unpack_from("<dd", record, 24)
            elif k == 0x89 and b"_ConnectPoint\0" in record:
                oid = struct.unpack_from("<I", record, 18)[0]
                metadata[oid].append(record)
    require(len(origins) == 1 and all(math.isfinite(v) for v in origins[0]), "unconfirmed origin")
    origin = origins[0]
    require(len(display) == 1 or (not expected and display), "unresolved view")
    views = {}
    for page, coords in candidates.items():
        matched = [(oid, attributes(record)) for oid in coords for record in metadata[oid]]
        if len(matched) != expected:
            continue
        views[page] = join_ports(origin, coords, matched, expected)
    if not expected:
        require(not any(metadata[oid] for pts in candidates.values() for oid in pts), "undeclared points")
        ports, page = [], None
    else:
        direct = display.intersection(views)
        require(len(direct) == 1 or len(views) == 1, "non-unique or missing connection view")
        page = next(iter(direct or views))
        ports = views[page]
    return [round(v * 1000, 10) for v in origin], ports, page


def connections(data, sheets, expected):
    with olefile.OleFileIO(io.BytesIO(data)) as doc:
        names = [n[0] for n in doc.listdir() if len(n) == 1 and (
            re.fullmatch(r"(Sheet|PSMcluster)[0-9]+", n[0])
            or n[0] in ("SymbolInformationCluster", "Unclustered Dynamic Attributes"))]
        return decode_connections(((name, active(doc.openstream(name).read())) for name in names),
                                  sheets, expected)


def extract_rules(text):
    rules = []
    current = check = None
    for r in csv.reader(io.StringIO(text)):
        if not r:
            continue
        key = r[0]
        if key == "Begin Rule":
            require(current is None, "nested rule")
            current = dict(fields=[], checks=[], enabled=False)
        elif key == "End Rule":
            require(current is not None and check is None, "orphan rule")
            rules.append(current)
            current = None
        elif key == "Begin Consistency Check":
            require(current is not None and check is None, "nested check")
            check = {}
        elif key == "End Consistency Check":
            require(check is not None and current is not None, "orphan check")
            current["checks"].append(check)
            check = None
        elif check is not None and len(r) >= 2:
            require(key not in check, "duplicate check field")
            check[key] = r[1]
        elif current is not None:
            current["fields"].append(r)
    require(current is None and check is None, "truncated rules")
    return rules


def all_libraries(z):
    groups, conflicts, seen, blobs = defaultdict(list), defaultdict(set), set(), set()
    for i in sorted(z.infolist(), key=lambda m: m.filename):
        if not i.filename.lower().endswith(".sym"):
            continue
        parts = norm(i.filename).split("/")
        require(len(parts) >= 5 and i.filename not in seen, "ambiguous symbol archive")
        seen.add(i.filename)
        group, path = "/".join(parts[3:5]), "/".join(parts[5:])
        if not path:
            group, path = "/".join(parts[2:4]), parts[-1]
        b = bounded(z, i)
        h = digest(b)
        blobs.add(h)
        try:
            kind = source_properties(b).get("_Item Type")
        except (OSError, ValueError, struct.error, KeyError):
            kind = None
        groups[group].append(dict(path=path, sha256=h, kind=kind, id=identity(group, path)))
        if parts[4] in ("Symbols", "AP1_Symbols"):
            conflicts[path.casefold()].add(h)
    return dict(sources=len(seen), different_content=len(blobs), groups=groups,
                conflicts={k: sorted(v) for k, v in conflicts.items() if len(v) > 1})


def resource(z, suffix):
    (i,) = [m for m in z.infolist() if m.filename.endswith("/" + suffix)]
    return bounded(z, i)


def load_resources(z, backup):
    prefix = "03-reference-data/SQPlant/"
    db = resource(z, prefix + "SmartPlant Resources/SPPIDDataMap.xml")
    with ZipFile(io.BytesIO(backup.read(member(backup, "RefData~4~804.zip", 16 * 1024**2)))) as a:
        require(db == a.read("SPPIDDataMap.xml"), "wrong data map")
    x = ET.fromstring(db)
    check_map(x, VALVE_PROFILE)
    resources = dict(map_sha256=digest(db), map_version=x.get("SoftwareVersion"),
                     classes=len(list(x.iter("SPMapClassDef"))), properties=len(list(x.iter("SPMapPropertyDef"))))
    fields = ("ItemTagFormat.xml", "ItemTagValidation.xml", "ObjectAttrValidation.xml")
    roots = {name: ET.fromstring(resource(z, prefix + name)) for name in (*fields, "InsulationSpec.isl")}
    check_fields(*(roots[name] for name in fields), VALVE_PROFILE)
    for name, root in roots.items():
        resources[name] = [dict(tag=e.tag, attrs={k: v for k, v in e.attrib.items()
                           if k not in ("ActiveProjectName", "ProgID")}) for e in root.iter()]
    data = resource(z, prefix + "rules.rul")
    try:
        text = data.decode("utf-8-sig")
    except UnicodeError:
        text = data.decode("gb18030")
    return resources, extract_rules(text)


def assemble(z, primary, reader, out):
    inventory = all_libraries(z)
    require(inventory["sources"] == 6168, "different native revision")
    native = {r["path"]: r["sha256"] for r in inventory["groups"]["SQPlant/Symbols"]}
    raw = library_bytes(primary)
    require(digest(raw) == ARCHIVE, "different backup revision")
    with ZipFile(primary) as backup:
        live, stock = drawing_usage(backup)
        resources, rules = load_resources(z, backup)
        drawing_bytes = backup.read(member(backup, "PlantData~2~711.zip", 48 * 1024**2))
        require(digest(drawing_bytes) == DRAWINGS, "different reference drawings")
        with ZipFile(io.BytesIO(drawing_bytes), metadata_encoding="gb18030") as dwgs:
            before = rows_by_source((Path(i.filename).name, digest(dwgs.read(i)))
                                    for i in dwgs.infolist() if i.filename.lower().endswith(".pid"))
    after = rows_by_source((Path(i.filename).name, digest(z.read(i))) for i in z.infolist()
                          if "/05-sample-pid/SQPlant/" in i.filename and i.filename.lower().endswith(".pid"))
    with ZipFile(io.BytesIO(raw)) as a:
        files = rows_by_source((norm(i.filename), i) for i in a.infolist() if i.filename.lower().endswith(".sym"))
        require({k: digest(bounded(a, i)) for k, i in files.items()} == native, "symbol source mismatch")
        index_bytes = resource(z, "03-reference-data/SQPlant/Symbols/CatalogIndex.xml")
        require(index_bytes == a.read("CatalogIndex.xml"), "different catalogue")
        index = rows_by_source((norm(x.attrib["CatalogItem"]), x.attrib) for x in
                               ET.fromstring(index_bytes).iter("CICatalogItem"))
        overview = dict(drawings=audit_drawings(before, after), index=classify_paths(files, index),
                        missing={p: live[p] for p in sorted(live.keys() - files.keys())},
                        references=sum(live.values()), unplaced=sum(stock.values()),
                        rules=len(rules), checks=sum(len(r["checks"]) for r in rules),
                        sources=inventory["sources"], unique=inventory["different_content"],
                        conflicts=len(inventory["conflicts"]))
        entries = []
        for path, i in sorted(files.items()):
            b = bounded(a, i)
            p = source_properties(b)
            kind = p.get("_Item Type")
            require(path not in index or index[path]["ItemType"] == kind, "conflicting native kind")
            view = decode_view(reader, b)
            marks = view["displayed"]
            require(view["complete"] and bool(marks) == bool(kind), "incomplete or unknown source")
            role = ROLE_BY_TYPE.get(kind, "element" if kind in ELEMENTS else "placeholder")
            require(kind is None or kind in TYPES, "unknown role")
            sheets = {m["sheet_ref"] for m in marks}
            ports, origin, reason, port_sheet = [], None, None, None
            try:
                origin, ports, port_sheet = connections(b, sheets, int(p.get("_ConnectPoints") or 0))
            except (ValueError, KeyError, OSError, struct.error, TypeError) as exc:
                reason = str(exc)
            code, valve = component_type(path, p, index.get(path))
            anchors = [m for m in marks if "Text" in m["primitive"]]
            entries.append(dict(id=identity(STANDARD, path), path=path, title=title(path), role=role,
                                sha256=native[path], view_sha256=view["view_sha256"], kind=kind, type_code=code,
                                code=str(p.get("aabbcc_code", "")), usage=live[path], stock=stock[path],
                                index=index.get(path), source_ports=int(p.get("_ConnectPoints") or 0), ports=ports,
                                origin_mm=origin, port_sheet=port_sheet, error=reason, anchors=anchors,
                                geometry=preview_geometry(marks, origin), marks=marks))
            if valve is not None:
                entries[-1]["valve"] = valve
    require({e["path"] for e in entries if "valve" in e} ==
            {v["path"] for f in VALVE_PROFILE["valves"] for v in f["views"]},
            "incomplete valve catalogue")
    overview["roles"] = role_counts(entries)
    overview["points"] = sum(len(e["ports"]) for e in entries)
    overview["unresolved"] = sum(bool(e["error"]) for e in entries if e["role"] != "placeholder")
    overview["top_100"] = sum(sorted((e["usage"] for e in entries), reverse=True)[:100])
    for name, payload in [("libraries", inventory), ("rules", rules), ("resources", resources),
                          ("summary", overview)]:
        (out / (name + ".json")).write_bytes(encode(payload))
    return entries, overview


def preview_geometry(marks, origin):
    """Display paths only. Preserve exact curves, fill metadata and text separately in marks."""
    from catalogue import coordinates

    def convert(xy):
        return [round(x * 1000 - o, 9) for x, o in zip(xy, origin or [0, 0], strict=True)]

    shapes = []
    for m in marks:
        primitive = m["primitive"]
        for item in primitive.get("Boundary", {}).get("members", [primitive]):
            if "Text" in item:
                t = item["Text"]
                value = t["text"].strip()
                shapes.append(dict(kind="text", value=value if value and value != "NULL" else "…",
                                   at=convert(t["at"]), height=(m["lettering"]["height_m"] or 0.003) * 1000))
            elif "Circle" in item:
                c = item["Circle"]
                shapes.append(dict(kind="circle", center=convert(c["center"]), radius=c["radius"] * 1000))
            elif "Line" in item:
                a, b = coordinates(item)
                shapes.append({"kind": "line", "from": convert(a), "to": convert(b)})
            else:
                shapes.append(dict(kind="polyline", points=[convert(p) for p in coordinates(item)], closed=False))
    return shapes


def render_atlas(entries, out):
    cards = []
    for entry in sorted(entries, key=lambda row: (-row["usage"], row["path"])):
        applicable = entry["role"] != "placeholder"
        reviewed = entry["path"] in ("Piping/Valves/2 Way Common/Globe Valve Type 1.sym",
                                     "Piping/Valves/2 Way Common/Globe Valve Type 2.sym")
        status = "不适用" if not applicable else "限定规格" if reviewed else "只读预览"
        detail = ["空占位" if not applicable else "有原图引用" if entry["usage"] else "待核标准样图"]
        detail.append("原点或连接点待核" if entry["error"] else "连接点记录 " + str(len(entry["ports"])))
        if not entry["index"]:
            detail.append("目录索引缺失")
        card = dict(path=entry["path"], code=entry.get("code"), type_code=entry.get("type_code"),
                    label=entry["title"], category=CATEGORIES[entry["path"].split("/")[0]],
                    role=ROLE[entry["role"]], kind=entry["kind"] or "", status=status,
                    reason=" · ".join(detail), occurrences=entry["usage"], sha256=entry["sha256"],
                    view_sha256=entry["view_sha256"], indexed=bool(entry["index"]), displayed=len(entry["marks"]))
        cards.append((card, preview(dict(displayed=entry["marks"]))))
    (out / "index.html").write_text(render(cards), encoding="utf8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("media", "primary", "alternate", "reader", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[2]
    check_run(parser, args.out, repo)
    out = args.out.resolve()
    require(not out.is_relative_to(repo), "private output must be outside the checkout")
    require(not out.is_relative_to(Path(os.environ.get("PID_SOURCE_ROOT", repo)).resolve()),
            "private output must be outside the source checkout")
    out.mkdir(parents=True, exist_ok=False)
    collect(args.primary, args.alternate, args.reader, out / "evidence", True)
    report, views = inspect_sources(args.primary, args.reader)
    palette = build(report, views, (out / "evidence/decisions.json").read_bytes())
    with ZipFile(args.media, metadata_encoding="gb18030") as z:
        entries, summary = assemble(z, args.primary, args.reader, out)
    payload = dict(schema="autopid.library.v1", standard_id=STANDARD, archive=ARCHIVE,
                   types=sorted({e["type_code"] for e in entries if e["type_code"]} | {"VALVE"}),
                   reviewed=palette, entries=entries)
    data = json.dumps(payload, sort_keys=True, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()
    (out / "catalog.json").write_bytes(data)
    render_atlas(entries, out)
    from engineering_samples import generate
    generate(payload, out / "samples")
    print(json.dumps({**{k: v for k, v in summary.items() if k not in ("drawings", "index")},
                      "revision": digest(data)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
