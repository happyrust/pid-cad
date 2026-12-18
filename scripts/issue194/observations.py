"""Local, read-only checks for the two straight globe valve definitions.

The numeric record layout is deliberately limited to the reference archive
and the two reviewed families. Never extrapolate raw type codes to other items.
"""

import argparse
from collections import defaultdict
import io
import json
import math
from pathlib import Path
import re
import struct
import xml.etree.ElementTree as ET
from zipfile import BadZipFile, ZipFile

from catalog import GLOBE, digest, library_bytes
from native import OPTIONS, build, encode, inspect_sources
from prepare import templates
from run_paths import check_run

ARCHIVE = "87459747a657c3cae2522c7579e02123e0076b3c1fedcd6daa13b36ed10906c5"
DRAWINGS = "56bf4d92bd4c97464ddd192a484c076fcbc360933fcd925447633307af2bf772"
DIAMETERS = {'1/2"': "5016", '3/4"': "5024", '2"': "5064"}
SIZES = {"G1": (6, 7.62), "G2": (8, 8.89)}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def records(stream):
    """Read a complete counted symbol stream. Reject partial or trailing records."""
    magic, count = struct.unpack_from("<II", stream)
    require(magic == 0x6C90F544, "invalid symbol stream")
    offset = 8
    for _ in range(count):
        kind, length = struct.unpack_from("<HI", stream, offset)
        end = offset + 6 + length
        require(length >= 4 and end <= len(stream), "invalid symbol record length")
        yield kind, stream[offset:end]
        offset = end
    require(offset == len(stream), "unaccounted symbol bytes")


def attributes(record):
    prefix = b"_ConnectPoint\0"
    require(record[31:].startswith(prefix), "missing connection metadata")
    pos = 31 + len(prefix)
    values = {}
    while pos < len(record):
        kind, size = struct.unpack_from("<HH", record, pos)
        require(4 < size <= len(record) - pos, "invalid attribute length")
        raw = record[pos + 4 : pos + size]
        pos += size
        if kind == 0x8010:
            require(raw[:1] == b"\x01", "unknown string encoding")
            raw = raw[1:]
        key, value = raw.split(b"\0", 1)
        key = key.decode("ascii")
        require(key not in values, "duplicate point property")
        if kind == 0x8010:
            values[key] = value.rstrip(b"\0").decode("ascii")
        else:
            (values[key],) = struct.unpack({2: "<h", 3: "<i", 5: "<d"}[kind], value)
    return values


def read_ports(sheet, dynamic, info):
    """Link point coordinates to dynamic attributes by object ID, never by order."""
    (base,) = [r for kind, r in records(info) if kind == 0xBD]
    origin = struct.unpack_from("<dd", base, 22)
    points, lines, ports = {}, [], {}
    for kind, record in records(sheet):
        if kind not in (0x18, 0x5E):
            continue
        oid, page, layer = struct.unpack_from("<III", record, 6)
        require(page == 6, "unexpected page")
        if kind == 0x5E:
            require(len(record) == 40 and oid not in points, "duplicate or malformed point")
            points[oid] = struct.unpack_from("<dd", record, 24)
        elif layer == 8:
            lines.append(struct.unpack_from("<dddd", record, 24))
    for kind, record in records(dynamic):
        if kind != 0x89 or b"_ConnectPoint\0" not in record:
            continue
        values = attributes(record)
        number = values["ForeignKey"]
        (oid,) = struct.unpack_from("<I", record, 18)
        require(
            type(number) is int and number in (1, 2) and number not in ports,
            "duplicate or unsupported source number",
        )
        require(
            oid in points and values["MaxConnectedLines"] == values["AngleCount"] == 1,
            "missing or ambiguous source point",
        )
        ports[number] = dict(
            number=number,
            at_mm=[round(v * 1000, 10) for v in points.pop(oid)],
            raw_type=str(values["Type"]),
            angle_deg=math.degrees(values["A1"]) % 360,
        )
    require(not points and set(ports) == {1, 2}, "incomplete port binding")
    return [round(v * 1000, 10) for v in origin], [ports[1], ports[2]], lines


def observe(raw, path, view):
    import olefile

    family = GLOBE[path]
    count, span = SIZES[family]
    with ZipFile(io.BytesIO(raw)) as package:
        with olefile.OleFileIO(io.BytesIO(package.read(path))) as doc:
            origin, ports, lines = read_ports(
                *(
                    doc.openstream(n).read()
                    for n in ("Sheet6", "Unclustered Dynamic Attributes", "SymbolInformationCluster")
                )
            )
    require(origin == [0, 0] and view["complete"] and view["unit"] == "m", "unsupported view")
    require(count == len(view["displayed"]) == len(lines), "visible stroke count differs")
    for line, mark in zip(lines, view["displayed"]):
        g = mark["primitive"]["Line"]
        style = mark["style"]
        require(
            mark["sheet_ref"] == 6
            and mark["sheet_layer_ref"] == 8
            and style["rgb"] == [0, 0, 0]
            and abs(style["width_mm"] - 0.13) <= 1e-10
            and not style.get("paper")
            and not style.get("dash_mm")
            and all(abs(x - y) <= 1e-12 for x, y in zip(line, g["start"] + g["end"], strict=True)),
            "view or style mismatch",
        )
    for port, sign, angle in zip(ports, (-1, 1), (180, 0)):
        require(
            port["raw_type"] == "1"
            and port["at_mm"] == [sign * span / 2, 0]
            and abs(math.remainder(port["angle_deg"] - angle, 360)) < 1e-8,
            "unexpected native point or order",
        )
    return dict(origin_mm=origin, ports=ports, span_mm=span, sheet=6, strokes=count)


def member(source, name, limit):
    (entry,) = [e for e in source.infolist() if e.filename.rsplit("/", 1)[-1].lower() == name.lower()]
    require(entry.file_size <= limit, "oversize backup member")
    return entry


def rows(backup, table, fields):
    item = member(backup, "T_" + table + "_0.xml", 180 * 1024**2)
    # SavePlant's XmlRowID is unquoted. Read only the named quoted fields.
    pattern = re.compile(r" ({})='([^']*)'".format("|".join(map(re.escape, fields))))
    with backup.open(item) as stream, io.TextIOWrapper(stream, encoding="utf-16") as text:
        for line in text:
            if not line.startswith("<ROW "):
                continue
            pairs = pattern.findall(line)
            row = dict(pairs)
            require(
                len(row) == len(pairs) == len(fields) and all(k in row for k in fields),
                "missing or duplicate fields in " + table,
            )
            yield row


def index(backup, name, *fields):
    result = {}
    for row in rows(backup, name, ("SP_ID", *fields)):
        key = row.pop("SP_ID")
        require(key not in result, "duplicate row in " + name)
        result[key] = row
    return result


def crosscheck_enum(backup):
    schema = backup.read(member(backup, "SPPID.ddt", 16 * 1024**2))[8:].decode("utf-16")
    enum = [s.split("~~|~~") for s in schema.splitlines() if s.startswith("Insert<<|>>7<<|>>8~~|~~")]
    data = backup.read(member(backup, "RefData~4~804.zip", 16 * 1024**2))
    with ZipFile(io.BytesIO(data)) as z:
        mapping = ET.fromstring(z.read(member(z, "SPPIDDataMap.xml", 32 * 1024**2)))
    for size, code in DIAMETERS.items():
        (first,) = [s[2] for s in enum if s[1] == code]
        (other,) = [r.get("Name") for r in mapping.iter() if r.get("UID") == "SP_8_" + code]
        require(size == first == other, "diameter dictionary mismatch")


def eligible(points, links, size):
    """Two named ends, two distinct segments, one common run of the same size."""
    return (
        len(points) == len(links) == 2
        and set(points) == {("1", "1", size), ("2", "2", size)}
        and {(n, side) for n, side, _, _ in links} == {("1", "End"), ("2", "Start")}
        and len({seg for _, _, seg, _ in links}) == 2
        and len({run for _, _, _, run in links}) == 1
    )


def evidence(backup):
    crosscheck_enum(backup)
    reps = index(backup, "Representation", "FileName", "SP_ModelItemID", "SP_DrawingID", "GraphicOID")
    syms = index(
        backup, "Symbol", "RotationAngle", "ScaleFactor", "IsMirrored", "XCoordinate", "YCoordinate"
    )
    inline = index(backup, "InlineComp", "NominalDiameter", "ConnectionType", "IsReducing")
    components = index(backup, "PipingComp", "PipingCompClass", "PipingCompSubclass", "PipingCompType")
    pipes = index(backup, "PipeRun", "NominalDiameter")
    points, links, relations = defaultdict(list), defaultdict(list), set()
    for r in rows(
        backup, "PipingPoint", ("SP_PlantItemID", "PipingPointNumber", "PointIndex", "NominalDiameter")
    ):
        points[r["SP_PlantItemID"]].append(
            (r["PipingPointNumber"], r["PointIndex"], r["NominalDiameter"])
        )
    for r in rows(
        backup,
        "Relationship",
        ("SP_DrawingID", "SP_Item1ID", "SP_Item2ID", "Item1Location", "Item2Location"),
    ):
        for i, j in (("1", "2"), ("2", "1")):
            relations.add(
                (
                    r["SP_Item" + i + "ID"],
                    r["Item" + i + "Location"],
                    r["SP_Item" + j + "ID"],
                    r["SP_DrawingID"],
                )
            )
    for r in rows(
        backup,
        "Connector",
        ("SP_ID", "SP_ConnectItem1ID", "SP_ConnectItem2ID", "StartObject", "EndObject"),
    ):
        for index_, side in (("1", "Start"), ("2", "End")):
            sid = r["SP_ConnectItem" + index_ + "ID"]
            ref = reps.get(r["SP_ID"], {})
            links[sid].append((r[side + "Object"], side, r["SP_ID"], ref.get("SP_ModelItemID")))
    samples = defaultdict(list)
    for sid, ref in reps.items():
        family = GLOBE.get(ref["FileName"].lstrip("\\").replace("\\", "/"))
        if not family or sid not in syms:
            continue
        item = ref["SP_ModelItemID"]
        comp = inline.get(item, {})
        pose = syms[sid]
        if (
            pose["IsMirrored"] != "1"
            or pose["ScaleFactor"] != "1"
            or comp.get("IsReducing") != "1"
            or comp.get("ConnectionType") != {"G1": "10001", "G2": "10000"}[family]
            or components.get(item)
            != dict(PipingCompClass="6", PipingCompSubclass="1", PipingCompType="28")
        ):
            continue
        drawing = ref["SP_DrawingID"]
        for angle, nominal in OPTIONS[family]:
            size = DIAMETERS[nominal]
            if comp["NominalDiameter"] != size or not eligible(points[item], links[sid], size):
                continue
            if (
                not abs(math.remainder(math.degrees(float(pose["RotationAngle"])) - angle, 360))
                <= 1e-7
            ):
                continue
            if not all(
                (sid, n, seg, drawing) in relations
                and reps[seg]["SP_DrawingID"] == drawing
                and pipes.get(run, {}).get("NominalDiameter") == size
                for n, _, seg, run in links[sid]
            ):
                continue
            samples[f"{family}-{angle}"].append(
                dict(
                    symbol=sid,
                    drawing=drawing,
                    model=item,
                    pose=pose,
                    graphic=ref["GraphicOID"],
                    diameter_code=size,
                    connections=sorted(links[sid]),
                )
            )
    return samples


def collect(primary, alternate, reader, output, expand):
    output = output.resolve()
    require(
        not output.is_relative_to(Path(__file__).resolve().parents[2]),
        "keep private data outside the checkout",
    )
    require(
        not output.exists() and not primary.samefile(alternate),
        "new output and two separate inputs required",
    )
    raw = library_bytes(primary)
    require(
        digest(raw) == ARCHIVE and raw == library_bytes(alternate),
        "wrong or differing symbol archives",
    )
    with ZipFile(primary) as first, ZipFile(alternate) as second:
        for backup in (first, second):
            drawings = backup.read(member(backup, "PlantData~2~711.zip", 48 * 1024**2))
            require(digest(drawings) == DRAWINGS, "wrong drawing archive")
        member(second, "Export.dmp", 160 * 1024**2)
        matches = evidence(first)
    report, views = inspect_sources(primary, reader)
    require(report["summary"]["target_archive"], "archive rejected")
    for row in report["rows"]:
        if row["family"]:
            row["view_sha256"] = views[row["family"]]["view_sha256"]
    _, review = templates(report)
    if not expand:
        review["decisions"] = review["decisions"][:1]
    proof = {}
    for row in review["decisions"]:
        key = f"{row['family']}-{row['angle_deg']}"
        observed = observe(raw, row["path"], views[row["family"]])
        require(matches.get(key), "no matching instance for " + key)
        proof[key] = dict(source=row["symbol_sha256"], observed=observed, instances=matches[key])
        row.update(
            sheet=observed["sheet"], span_mm=observed["span_mm"], origin_mm=observed["origin_mm"]
        )
        row["ports"] = [
            dict(name="连接点" + str(p["number"]), number=p["number"], kind="equal", at_mm=p["at_mm"])
            for p in observed["ports"]
        ]
    # Check physical drawing records as well as the exported database rows.
    from drawing_check import drawing_check

    with ZipFile(primary) as package:
        checked = drawing_check(package, proof)
    require(
        checked["counts"] == {k: len(v["instances"]) for k, v in proof.items()},
        "incomplete source drawing cross-check",
    )
    details = encode(proof)
    for row in review["decisions"]:
        row["evidence"] = digest(details) + "#" + row["family"] + "-" + str(row["angle_deg"])
    build(report, views, encode(review))
    output.mkdir(parents=True)
    (output / "observations.json").write_bytes(details)
    (output / "drawings.json").write_bytes(encode(checked))
    (output / "decisions.json").write_bytes(encode(review))
    return {key: len(r["instances"]) for key, r in proof.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("primary", "alternate"):
        parser.add_argument(key, type=Path)
    parser.add_argument("--reader", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument(
        "--expand", action="store_true", help="Include four additional cases after the pilot"
    )
    args = parser.parse_args()
    check_run(parser, args.out, Path(__file__).resolve().parents[2])
    try:
        counts = collect(args.primary, args.alternate, args.reader, args.out, args.expand)
        print(json.dumps({"matches": counts, "engineering_admissions": 0}))
    except (
        OSError,
        KeyError,
        ValueError,
        TypeError,
        RuntimeError,
        struct.error,
        BadZipFile,
        ET.ParseError,
    ) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
