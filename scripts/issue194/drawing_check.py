"""Private checks of eligible source drawing records for the globe valve pilot."""

from collections import defaultdict
import io
import math
from pathlib import Path
import struct
from zipfile import ZipFile

from catalog import digest
from observations import DRAWINGS, index, member, require


def active(stream):
    """The header counts live objects. Retired records still occupy bytes."""
    magic, count = struct.unpack_from("<II", stream)
    require(magic == 0x6C90F544, "unknown sheet header")
    offset = 8
    seen = 0
    while offset < len(stream):
        kind, size = struct.unpack_from("<HI", stream, offset)
        end = offset + 6 + size
        require(end <= len(stream), "truncated sheet record")
        if not kind & 0x8000:
            require(size >= 4, "short active record")
            seen += 1
            yield kind, stream[offset:end]
        offset = end
    require(seen == count, "active object count mismatch")


def drawing_check(backup, groups):
    """Find the same object and both connector references in each native sheet."""
    import olefile

    primary = backup.read(member(backup, "PlantData~2~711.zip", 48 * 1024**2))
    require(digest(primary) == DRAWINGS, "unexpected drawing set")
    names = index(backup, "Drawing", "Name")
    records = index(backup, "Representation", "GraphicOID")
    requested = defaultdict(list)
    for key, group in groups.items():
        for row in group["instances"]:
            requested[names[row["drawing"]]["Name"]].append((key, row))
    receipts = defaultdict(list)
    with ZipFile(io.BytesIO(primary), metadata_encoding="gbk") as drawings:
        paths = defaultdict(list)
        for item in drawings.infolist():
            if item.filename.lower().endswith(".pid"):
                paths[Path(item.filename).stem].append(item)
        for title, instances in requested.items():
            (entry,) = paths[title]
            require(entry.file_size < 64 * 1024**2, "oversize native sheet")
            drawing = drawings.read(entry)
            with olefile.OleFileIO(io.BytesIO(drawing)) as doc:
                sheet = doc.openstream("Sheet6").read()
            lookup = defaultdict(list)
            for kind, part in active(sheet):
                (oid,) = struct.unpack_from("<I", part, 6)
                lookup[oid].append((kind, part))
            for key, row in instances:
                symbol = int(row["graphic"])
                ((kind, body),) = lookup[symbol]
                require(kind == 206 and len(body) == 127, "unknown instance layout")
                transform = struct.unpack_from("<6d", body, 43)
                pos = tuple(float(row["pose"][k]) for k in ("XCoordinate", "YCoordinate"))
                rad = math.radians(int(key.split("-")[1]))
                c, s = math.cos(rad), math.sin(rad)
                require(
                    math.dist(transform[4:], pos) <= 1e-11
                    and math.dist(transform[:4], (c, s, -s, c)) <= 1e-9,
                    "pose mismatch",
                )
                ends = []
                for number, side, segment, _ in row["connections"]:
                    oid = int(records[segment]["GraphicOID"])
                    ((tag, record),) = lookup[oid]
                    require(tag == 250 and len(record) >= 52, "unknown connector layout")
                    (peer,) = struct.unpack_from("<I", record, {"Start": 34, "End": 40}[side])
                    require(peer == symbol, "wrong valve reference in native drawing")
                    ends.append(dict(id=oid, point=number, side=side, record=digest(record)))
                require(len({e["id"] for e in ends}) == 2 and len(ends) == 2, "missing segment")
                receipts[key].append(
                    dict(
                        drawing=digest(drawing), graphic=symbol, transform=transform, connections=ends
                    )
                )
    return dict(
        drawings=len(requested), counts={k: len(v) for k, v in receipts.items()}, instances=receipts
    )
