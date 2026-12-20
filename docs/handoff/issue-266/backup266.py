"""#266. Cross-check two offline database exports using only their audited projection.

No connections or credentials. All identifiers stay in the private report.
"""
from collections import Counter, defaultdict
import hashlib
import io
import re
import struct
import xml.etree.ElementTree as ET
import zipfile

from decisions266 import check

# Only the keys used for this check. Never log raw rows or unrelated project fields.
FIELDS = {
    "drawing": "SP_ID",
    "signalrun": "SP_ID SIGNALTYPE",
    "instrument": "SP_ID LOOPTAGSUFFIX CONTROLSCHEMEREFERENCE",
    "signalpoint": "SP_ID SP_PLANTITEMID SIGNALPOINTNUMBER POINTINDEX SIGNALPOINTUSAGE",
    "representation": "SP_ID SP_DRAWINGID SP_MODELITEMID GRAPHICOID REPRESENTATIONTYPE",
    "connector": "SP_ID SP_CONNECTITEM1ID SP_CONNECTITEM2ID STARTOBJECT ENDOBJECT",
    "relationship": "SP_ID SP_DRAWINGID SP_ITEM1ID SP_ITEM2ID ITEM1LOCATION ITEM2LOCATION",
    "opc": "SP_ID",
}


def xml_rows(archive, key):
    paths = [p for p in archive.infolist() if p.filename.replace("\\", "/").lower()
             == f"sppid/t_{key}_0.xml"]
    check(len(paths) == 1, "missing or ambiguous XML table " + key)
    count = 0
    with archive.open(paths[0]) as source, io.TextIOWrapper(source, encoding="utf16") as f:
        check(f.readline().strip() == "<DATA>", "bad table root")
        for line in f:
            if line.strip() == "</DATA>":
                check(not f.read().strip(), "extra table data")
                return
            if not line.strip():
                continue
            count += 1
            fixed = re.sub(r"(<ROW\s+XmlRowID=)(\d+)(?=\s)", r"\1'\2'", line, count=1)
            check(fixed.strip().startswith("<ROW ") and fixed.strip().endswith("/>"), "invalid row")
            try:
                entries = ET.fromstring(fixed).attrib
            except ET.ParseError:
                # Vendor fields can contain unescaped ampersands outside this projection.
                pattern = r"([\w$#.]+)\s*=\s*'([^']*)'"
                pairs = re.findall(pattern, fixed)
                check(len(dict(pairs)) == len(pairs) and
                      "".join(re.sub(pattern, "", fixed).split()) == "<ROW/>", "ambiguous XML row")
                entries = dict(pairs)
            row = {name.upper(): None if v == "{null}" else v for name, v in entries.items()}
            check(len(row) == len(entries) and int(row["XMLROWID"]) == count, "incomplete XML table")
            yield {name: row[name] for name in FIELDS[key].split()}
    raise ValueError("missing closing table tag")


def integer(raw):
    if raw == b"\x80":
        return "0"
    check(2 <= len(raw) <= 22, "unexpected Oracle number length")
    negative = raw[0] < 128
    power = 62 - raw[0] if negative else raw[0] - 193
    digits = raw[1:-1] if negative and raw[-1] == 102 else raw[1:]
    check(digits and power >= len(digits) - 1, "non-integer code")
    value = 0
    for byte in digits:
        digit = 101 - byte if negative else byte - 1
        check(0 <= digit <= 99, "bad decimal digit")
        value = 100 * value + digit
    return str((-value if negative else value) * 100 ** (power - len(digits) + 1))


def exp_rows(dump, table, wanted):
    """Strict reader for the pinned conventional EXP format. Reject unknown encodings."""
    marker = b'INSERT INTO "' + table.encode("ascii") + b'" ('
    start = dump.find(marker)
    check(start >= 0 and (table == "CODELISTS" or dump.find(marker, start + 1) < 0),
          "missing or ambiguous EXP table " + table)
    line = dump[start:dump.index(b"\n", start)]
    columns = [v.decode("ascii") for v in re.findall(rb'"([^"]+)"', line)[1:]]
    check(len(columns) == len(set(columns)) and wanted <= set(columns), "bad EXP columns")
    pos = start + len(line) + 1

    def word():
        nonlocal pos
        check(pos + 2 <= len(dump), "short EXP row")
        value = struct.unpack_from("<H", dump, pos)[0]
        pos += 2
        return value

    check(word() == len(columns), "wrong EXP header")
    definitions = []
    for field in columns:
        kind, width = word(), word()
        check(kind in (1, 2, 12), "unsupported EXP datatype")
        if kind == 1:
            charset, form = word(), word()
            check(field not in wanted or (charset, form) == (2000, 2), "unsupported text column")
        definitions.append((field, kind, width))
    check(word() == word() == 0, "invalid column terminator")
    while dump[pos:pos+2] != b"\xff\xff":
        result = {}
        for field, kind, width in definitions:
            size = word()
            if size == 65534:
                if field in wanted:
                    result[field] = None
                continue
            check(size <= width + 8 and pos + size <= len(dump), "invalid field extent")
            if field in wanted:
                raw = dump[pos:pos+size]
                check(kind != 12, "date in signal data")
                result[field] = raw.decode("utf-16be") if kind == 1 else integer(raw)
            pos += size
        check(word() == 0, "bad record terminator")
        yield result


def index(rows):
    result = {}
    for row in rows:
        check(row["SP_ID"] and row["SP_ID"] not in result, "missing or duplicate ID")
        result[row["SP_ID"]] = row
    return result


def trace(tables, doc):
    drawing = tables["drawing"]
    reps = tables["representation"]
    points = tables["signalpoint"]
    signals = tables["signalrun"]
    parts = tables["connector"]
    instruments = tables["instrument"]
    check(doc in drawing, "wrong drawing")
    local = {k: v for k, v in reps.items() if v["SP_DRAWINGID"] == doc}
    runs = {v["SP_MODELITEMID"] for v in local.values() if v["SP_MODELITEMID"] in signals}
    segments = {k: v["SP_MODELITEMID"] for k, v in local.items()
                if k in parts and v["SP_MODELITEMID"] in runs}
    check(runs and set(segments.values()) == runs, "zero signals or missing connections")
    by_port = defaultdict(list)
    for p in points.values():
        by_port[p["SP_PLANTITEMID"], p["SIGNALPOINTNUMBER"]].append(p)
    edges = defaultdict(list)
    for edge in tables["relationship"].values():
        for side, other in (("1", "2"), ("2", "1")):
            rep = edge["SP_ITEM" + side + "ID"]
            if rep in segments:
                check(edge["SP_DRAWINGID"] == doc, "foreign relationship")
                edges[rep].append((edge["ITEM" + side + "LOCATION"],
                                   edge["SP_ITEM" + other + "ID"], edge["ITEM" + other + "LOCATION"]))
    roles, used, hosts, links = defaultdict(set), set(), set(), []
    for rep, run in sorted(segments.items()):
        check(len(edges[rep]) == 2, "wrong endpoint count")
        for side, number in enumerate(("STARTOBJECT", "ENDOBJECT")):
            target = parts[rep]["SP_CONNECTITEM" + str(side+1) + "ID"]
            port = parts[rep][number]
            check((str(side), target, port) in edges[rep] and target in local, "wrong connection")
            host = local[target]["SP_MODELITEMID"]
            check(host in instruments and host not in tables["opc"], "unknown or non-local signal host")
            options = by_port[host, port]
            check(len(options) == 1 and options[0]["POINTINDEX"] == port and
                  (host, port) not in used and port, "wrong or reused signal point")
            used.add((host, port))
            roles[run, host].add(side)
            hosts.add(host)
            links.append((run, host, port, side, rep, target, options[0]["SP_ID"]))
    relations = []
    for signal in runs:
        sides_for_signal = [s for (rid, _), s in roles.items() if rid == signal]
        check(sides_for_signal.count({0}) == 1 and sides_for_signal.count({1}) == 1,
              "signal must have two distinct terminal hosts")
    for run, host, port, side, rep, target, key in links:
        role = "SignalTapOrFitting" if len(roles[run, host]) == 2 else f"SignalEnd{side+1}Conn"
        relations.append((run, host+"."+port, role, rep, target, key))
    metrics = dict(drawings=len(drawing), instruments=len(instruments), runs=len(signals),
                   points=len(points), drawing_runs=len(runs), same_runs=len(runs),
                   electric=sum(signals[k]["SIGNALTYPE"] == "6" for k in runs),
                   software_data=sum(signals[k]["SIGNALTYPE"] == "17" for k in runs),
                   populated_usage=sum(bool(p["SIGNALPOINTUSAGE"]) for p in points.values()),
                   target_hosts=len(hosts), matched_segments=len(segments), matched_logical_points=len(used),
                   target_control_ref=sum(bool(instruments[k]["CONTROLSCHEMEREFERENCE"]) for k in hosts),
                   target_loop_suffix=sum(bool(instruments[k]["LOOPTAGSUFFIX"]) for k in hosts),
                   target_point_usage=sum(bool(points[key]["SIGNALPOINTUSAGE"]) for *_, key in links))
    return {"metrics": metrics, "relations": sorted(relations),
            "types": {k: signals[k]["SIGNALTYPE"] for k in runs},
            "graphics": {k: (v["SP_MODELITEMID"], v["GRAPHICOID"]) for k, v in local.items()
                         if k in segments or v["SP_MODELITEMID"] in hosts}}


def backup_review(xml_backup, exp_backup, approved_pid, data):
    reports = []
    archives = []
    for source, path in (("xml", xml_backup), ("exp", exp_backup)):
        with zipfile.ZipFile(path) as archive:
            items = [v for v in archive.infolist() if v.filename.lower().startswith("plantdata")
                     and v.filename.lower().endswith(".zip")]
            check(len(items) == 1, "missing plant data")
            raw = archive.read(items[0])
            archives.append(hashlib.sha256(raw).hexdigest())
            with zipfile.ZipFile(io.BytesIO(raw)) as nested:
                pids = [v for v in nested.infolist() if v.filename.lower().endswith(".pid")]
                check(sum(hashlib.sha256(nested.read(v)).hexdigest() == approved_pid for v in pids) == 1,
                      "wrong PID in backup")
            if source == "xml":
                tables = {key: index(xml_rows(archive, key)) for key in FIELDS}
            else:
                dump = archive.read("Export.dmp")
                check(b"EXPORT:V12." in dump[:40], "unexpected Oracle version")
                tables = {key: index(exp_rows(dump, "T_"+key.upper(), set(spec.split())))
                          for key, spec in FIELDS.items()}
                codes = {r["CODELIST_INDEX"]: r["CODELIST_TEXT"]
                         for r in exp_rows(dump, "CODELISTS", {"CODELIST_NUMBER", "CODELIST_INDEX", "CODELIST_TEXT"})
                         if r["CODELIST_NUMBER"] == "59"}
                check(codes.get("6") == "Electric" and codes.get("17") == "Software/data", "C59 mismatch")
                loops = sum(1 for _ in exp_rows(dump, "T_INSTRLOOP", {"SP_ID"}))
                log = archive.read("Export.log")
                check(re.findall(rb"\bT_INSTRLOOP\s+(\d+) rows exported", log) == [str(loops).encode()],
                      "loop log discrepancy")
                directions = 0
                for name in ("T_SIGNALPOINT", "T_SIGNALRUN", "T_CONNECTOR"):
                    start = dump.index(b'INSERT INTO "' + name.encode() + b'" (')
                    directions += dump[start:dump.index(b"\n", start)].count(b"DIRECTION")
            projection = trace(tables, data["header"]["DocUID"])
            check(len(pids) == projection["metrics"]["drawings"], "drawing census")
            reports.append(projection)
            del tables
    check(archives[0] == archives[1] and reports[0] == reports[1], "backup signal projections disagree")
    result = reports[0]
    expected = {(b, a, role) for role, a, b in data["edges"] if role in
                ("SignalEnd1Conn", "SignalEnd2Conn", "SignalTapOrFitting")}
    check({tuple(item[:3]) for item in result["relations"]} == expected, "reference endpoint mismatch")
    for rep, (host, oid) in result["graphics"].items():
        check(data["links"].get(rep) == [int(oid), host, rep], "backup graphic binding mismatch")
    result["metrics"].update(project_loops=loops, flow_columns=directions)
    result["plant_data"] = archives[0]
    result["role_counts"] = dict(Counter(x[2] for x in result["relations"]))
    return result
