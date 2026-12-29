"""Bind raw source angles to exact PID geometry, without exporting drawing metadata."""

import math
import os
import struct
import subprocess
from collections import Counter, defaultdict
from dataclasses import dataclass, field

from artifact_audit import need
from cross_format_angles import (
    Page,
    angle_evidence,
    arc_points,
    text_pose,
    transform,
)
from cross_format_dwg import Drawing


def dxf_records(raw):
    lines = raw.splitlines()
    need(len(lines) % 2 == 0, "malformed DXF tags")
    current = {}
    section = block = None
    for i in range(0, len(lines), 2):
        code, value = int(lines[i]), lines[i + 1].strip()
        if code == 0:
            if current.get(0) == b"BLOCK":
                block = current.get(2)
            if current.get(0) == b"ENDBLK":
                block = None
            if current and section in (b"ENTITIES", b"BLOCKS"):
                yield section, block, current
            current = {}
        if code == 2 and current.get(0) == b"SECTION":
            section = value
        if code in (5, 50, 51) and current.get(0) in (b"ARC", b"INSERT", b"TEXT"):
            need(code not in current, "ambiguous source field")
        current[code] = value


def clean_environment():
    return {
        k: v for k, v in os.environ.items() if not k.upper().startswith(("OCS_", "PID_", "SPPID_"))
    }


def _reader(tool, path):
    proc = subprocess.run(
        [tool, path],
        env=clean_environment(),
        timeout=60,
        check=True,
        capture_output=True,
        stdin=subprocess.DEVNULL,
    )
    result = {}
    for line in proc.stdout.splitlines():
        tags = line.split(b"\t")
        if len(tags) >= 4 and tags[2] in (b"ARC", b"TEXT", b"INSERT"):
            h = int(tags[0], 16)
            need(h not in result, "duplicate reader handle")
            result[h] = (tags[2], tags[3:])
    return result


def _point(e, code):
    return float(e[code]), float(e[code + 10])


def _source_record(drawing, e, independent=None):
    h = int(e[5], 16)
    kind = e[0].decode("ascii")
    item = drawing.entity(h, kind)
    need(item.point[:2] == _point(e, 10), "source point changed")
    if independent is not None:
        tag, row = independent[h]
        need(tag == e[0] and item.point[:2] == tuple(map(float, row[:2])), "reader disagreement")
        if tag == b"ARC":
            need(
                (*item.point[:2], item.radius, item.angle, item.end) == tuple(map(float, row)),
                "independent ARC disagrees",
            )
        if tag == b"TEXT":
            # The independent reader reports degrees for TEXT, radians only for ARC.
            need(
                item.height == float(row[4]) and math.degrees(item.angle) == float(row[5]),
                "independent TEXT disagrees",
            )
    if kind == "ARC":
        need(float(e[40]) == item.radius, "radius changed")
    if kind == "INSERT":
        need(item.axes == (float(e.get(41, 1)), float(e.get(42, 1))), "block scale changed")
    if kind == "TEXT":
        need(
            item.height == float(e[40])
            and item.justification == (int(e.get(72, 0)), int(e.get(73, 0))),
            "text layout changed",
        )
        if 11 in e:
            need(_point(e, 11) == (item.alignment or item.point[:2]), "text alignment changed")
    return item


def _angles(e, item, counts):
    changes = []
    for code in (50, 51) if item.kind == "ARC" else (50,):
        rad = item.angle if code == 50 else item.end
        if code not in e:
            need(rad == 0.0, "nonzero angle missing from DXF")
            continue
        deg = float(e[code])
        kind = angle_evidence(rad, deg)
        counts[kind] += 1
        if kind == "gap":
            counts[f"{item.kind}_{code}"] += 1
            changes.append(
                {
                    "kind": item.kind,
                    "code": code,
                    "handle": int(e[5], 16),
                    "object_section_bit": item.angle_bit if code == 50 else item.end_bit,
                    "rad": rad.hex(),
                    "degrees": deg.hex(),
                    "read": math.radians(deg).hex(),
                    "delta": math.radians(deg) - rad,
                }
            )
    return changes


def _text(e):
    for enc in ("utf8", "gb18030"):
        try:
            return e[1].decode(enc).strip()
        except UnicodeError:
            continue
    raise ValueError("unsupported drawing text")


def pack_points(points):
    return b"".join(struct.pack("<dd", *pt) for pt in points)


@dataclass
class Sources:
    counts: Counter = field(default_factory=Counter)
    arcs: dict = field(default_factory=lambda: defaultdict(list))
    text: dict = field(default_factory=lambda: defaultdict(list))
    arc_groups: dict = field(default_factory=lambda: defaultdict(list))
    controls: list = field(default_factory=list)
    angle_rows: list = field(default_factory=list)


def _arc(source, page, e, item, changes, rank):
    def points(s, t):
        return [page.point(q) for q in arc_points(*item.point[:2], item.radius, s, t)]

    left = points(item.angle, item.end)
    right = points(math.radians(float(e[50])), math.radians(float(e[51])))
    need(len(left) == len(right), "arc sample count changed")
    key = pack_points(left), pack_points(right)
    source.arc_groups[e[8], len(left) == 2].append((rank, key))
    if not changes:
        need(key[0] == key[1], "arc changed without angle change")
    elif key[0] == key[1]:
        source.counts["same_arc_points"] += 1
        source.controls.append((rank, key[0]))
    else:
        need(
            len(changes) == 1 and all(a[0] == b[0] for a, b in zip(left, right)),
            "unexpected arc coordinate change",
        )
        source.counts["changed_arcs"] += 1
        source.counts["vertices"] += len(left)
        source.counts["changed_y"] += sum(a[1] != b[1] for a, b in zip(left, right))
        source.arcs[key].append(dict(changes[0], rank=rank))


def _placed(source, page, e, item, change, blocks, drawing):
    if item.kind == "TEXT":
        target = e
        poses = [text_pose(e, page, rot) for rot in (item.angle, math.radians(float(e[50])))]
    else:
        base, children = blocks[e[2]]
        texts = [row for row in children if row[0] == b"TEXT"]
        need(
            base is not None
            and len(texts) <= 1
            and not any(row[0] in (b"MTEXT", b"INSERT", b"ATTRIB") for row in children),
            "unsupported block composition",
        )
        rotations = (item.angle, math.radians(float(e[50])))
        placements = [transform(e, base, a) for a in rotations]
        for child in children:
            if child[0] == b"LINE":
                for code in (10, 11):
                    x, y = _point(child, code)
                    ends = [
                        page.point((x * a + y * c + u, x * b + y * d + v))
                        for (a, b, c, d), (u, v) in placements
                    ]
                    need(ends[0] == ends[1], "block line endpoint changed")
        if not texts:
            source.counts["insert_without_text"] += 1
            return
        target = texts[0]
        child = _source_record(drawing, target)
        need(
            child.angle == 0 == float(target.get(50, 0)) and item.axes[0] < 0 < item.axes[1],
            "unexpected mirrored block",
        )
        poses = [text_pose(target, page, child.angle, tx) for tx in placements]
    need(poses[0][:2] == poses[1][:2], "text anchor changed")
    packed = tuple(struct.pack("<dddd", *pose) for pose in poses)
    need(packed[0] != packed[1], "unexpected unchanged text direction")
    source.text[_text(target), *packed].append(change)
    source.counts["directions"] += 1


def inspect_sources(evidence, stem):
    _, frame = evidence.frames[stem]
    page = Page.from_frame(frame["bounds"])
    dwg = evidence.source(stem, "dwg")
    dxf = evidence.source(stem, "dxf")
    drawing = Drawing(dwg.read_bytes())
    evidence.verify_tools()
    independent = _reader(evidence.read_dwg, dwg)
    blocks, rows = {}, []
    for sec, block, e in dxf_records(dxf.read_bytes()):
        if sec == b"ENTITIES" and e[0] in (b"ARC", b"TEXT", b"INSERT"):
            rows.append(e)
        elif sec == b"BLOCKS" and e[0] == b"BLOCK":
            need(block not in blocks, "duplicate block definition")
            blocks[block] = (e, [])
        elif block in blocks:
            blocks[block][1].append(e)
    handles = [int(r[5], 16) for r in rows]
    need(
        len(set(handles)) == len(handles) and set(handles) == set(independent),
        "source handle census mismatch",
    )
    need(
        [int(e[5], 16) for e in rows if e[0] == b"ARC"]
        == [h for h, (kind, _) in independent.items() if kind == b"ARC"],
        "arc order drift",
    )
    source = Sources()
    for e in rows:
        item = _source_record(drawing, e, independent)
        source.counts[item.kind] += 1
        changes = _angles(e, item, source.counts)
        source.angle_rows.extend(changes)
        if item.kind == "ARC":
            _arc(source, page, e, item, changes, source.counts["ARC"])
        elif changes:
            _placed(source, page, e, item, changes[0], blocks, drawing)
    evidence.source(stem, "dwg")
    evidence.source(stem, "dxf")
    return source
