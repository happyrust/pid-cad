"""Read one pinned .sym for #269 without changing the library or granting placement.

Run locally with --reader <trusted source194> --reader-sha256 <digest> and
--sha256 <manifest digest> <sample>. Keep --private-details output local.
The pages in 'display_pages' are observed, not predicted from the filter header.
The Rust view retains source metres. Private sheet_circles lists standalone
active circles by sheet stream before filtering or deduplication. It excludes
clusters and boundary members. origin_records reports the words at payload
offsets 12 and 14. origin_mm is the candidate used for point arithmetic.
Diagnostic coordinates use millimetres and angles use degrees. Diagnostic
poses refer to raw points. A connection angle cannot establish flow direction.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import io
import json
import math
from pathlib import Path
import re
import struct
from subprocess import SubprocessError

import olefile

from catalog import MAX_MEMBER, digest
from drawing_check import active
from engineering import decode_connections
from native import decode_view
from observations import attributes, require
from properties import source_properties


DECODE_ERRORS = (ValueError, KeyError, TypeError, OverflowError, struct.error)


def pose(point, rotation, flip_x):
    """Diagnostic local X sign change, then counterclockwise rotation about the origin."""
    require(type(rotation) is int and rotation in (0, 90, 180, 270)
            and type(flip_x) is bool, "unsupported pose")
    require(point["at"] is not None and point["number"] is not None, "unresolved point")
    x, y = point["at"]
    if flip_x:
        x = -x
    for _ in range(rotation // 90):
        x, y = -y, x
    angles = [round(rotation + (180 - a if flip_x else a), 8) % 360 for a in point["angles"]]
    return dict(point, at=[x, y], angles=angles, direction="unknown")


def pose_matrix(report):
    """Eight local poses for unambiguous raw points, including undeclared evidence."""
    points = report["points"]
    if (not points or report["origin_mm"] is None
            or any(p["number"] is None for p in points)
            or "duplicate_number" in report["issues"]):
        return []
    return [dict(rotation_deg=angle, flip_x=flip, points=[pose(p, angle, flip) for p in points])
            for angle in (0, 90, 180, 270) for flip in (False, True)]


def _mm(xy, origin=(0, 0)):
    return [round((v - o) * 1000, 10) for v, o in zip(xy, origin, strict=True)]


def _filter_header(record):
    # pid-parse b89a1ee86 view_filter_sets.rs. This is only the fixed header.
    # The bitmaps, overrides and layer table still have to decode in Rust.
    body = record[6:]
    if len(body) < 38:
        return dict(page=None, mismatches=None)
    fields = struct.unpack_from("<9IH", body)
    expected = {1: 0, 2: 0, 3: 2, 5: 1, 6: 1, 7: 0, 9: 0}
    return dict(page=fields[4], mismatches=[4 * i for i, v in expected.items() if fields[i] != v])


def _origin_record(name, raw):
    # Report the two words before the candidate coordinates without assuming
    # the layout or meanings of the longer nested drawing records.
    words = struct.unpack_from("<HH", raw, 18) if len(raw) >= 22 else (None, None)
    return dict(stream=name, length=len(raw), word_12=words[0], word_14=words[1])


def _sheet_circle(page, raw):
    # The parent reference can be an intermediate object. Use the sheet stream.
    # The fixed part includes the final direction byte. The locked reader
    # accepts additional bytes after it, without using them for the radius.
    if len(raw) < 49:
        return None
    oid, _, layer = struct.unpack_from("<III", raw, 6)
    x, y, radius = struct.unpack_from("<ddd", raw, 24)
    if radius <= 0 or not all(math.isfinite(v * 1000) for v in (x, y, radius)):
        return None
    return dict(page=page, oid=oid, layer_ref=layer, center_mm=[x * 1000, y * 1000],
                radius_mm=radius * 1000)


def _observe(streams, issues):
    origins, filters, points, circles = [], [], [], []
    links = defaultdict(list)
    sheets = {}
    for name, records in streams:
        sheet = re.fullmatch(r"Sheet(\d+)", name)
        if sheet:
            sheets[int(sheet[1])] = Counter(f"{k:04x}" for k, _ in records)
        for kind, raw in records:
            if kind == 0xBD and not sheet:
                origins.append((name, raw))
            elif kind == 0x59 and sheet:
                circle = _sheet_circle(int(sheet[1]), raw)
                if circle is None:
                    issues.add("unresolved_sheet_circle")
                else:
                    circles.append(circle)
            elif kind == 0x57 and name == "PSMcluster0":
                filters.append(_filter_header(raw))
            elif kind == 0x5E:
                require(len(raw) == 40, "malformed point")
                oid, page = struct.unpack_from("<II", raw, 6)
                require(not sheet or int(sheet[1]) == page, "inconsistent point sheet")
                xy = struct.unpack_from("<dd", raw, 24)
                require(all(math.isfinite(v) for v in xy), "invalid point coordinates")
                points.append((page, oid, xy))
            elif kind == 0x89 and b"_ConnectPoint\0" in raw:
                oid = struct.unpack_from("<I", raw, 18)[0]
                links[oid].append(raw)
    return origins, filters, points, links, sheets, circles


def _binding(raw):
    props = attributes(raw)
    number = props["ForeignKey"]
    count = props["AngleCount"]
    require(type(number) is int and number > 0, "invalid point number")
    require(type(count) is int and 0 <= count <= len(props), "invalid angle count")
    angles = [round(math.degrees(props[f"A{i}"]), 8) % 360 for i in range(1, count + 1)]
    require(all(math.isfinite(v) for v in angles), "invalid angle")
    return dict(number=number, angles=angles, native_type=str(props["Type"]),
                capacity=props["MaxConnectedLines"])


def _point_evidence(points, links, origin, issues):
    # Only attributes whose object has exactly one coordinate can be associated
    # independently. The catalogue reader's page choice is reported separately.
    counts = Counter(oid for _, oid, _ in points)
    if links.keys() - counts.keys():
        issues.add("orphan_attribute")
    rows = []
    numbers = defaultdict(list)
    for page, oid, xy in points:
        row = dict(page=page, oid=oid, number=None, source_mm=_mm(xy),
                   at=None if origin is None else _mm(xy, origin), direction="unknown")
        rows.append(row)
        if counts[oid] != 1:
            issues.add("reused_oid")
        elif not links.get(oid):
            issues.add("unbound_point")
        elif len(links[oid]) > 1:
            issues.add("multiple_attributes")
        else:
            try:
                row.update(_binding(links[oid][0]))
            except DECODE_ERRORS:
                issues.add("invalid_attribute")
            else:
                numbers[page].append(row["number"])
    for values in numbers.values():
        if len(set(values)) != len(values):
            issues.add("duplicate_number")
        elif sorted(values) != list(range(1, len(values) + 1)):
            issues.add("number_gap")
    return rows


def audit_records(streams, props, display):
    """Compare active records in storage order with the unchanged catalogue decoder."""
    streams = [(name, list(records)) for name, records in streams]
    require(len({name for name, _ in streams}) == len(streams), "duplicate stream")
    raw = props.get("_ConnectPoints")
    if "_ConnectPoints" in props:
        require(type(raw) in (int, str) and re.fullmatch(r"[0-9]+", str(raw)), "invalid declaration")
    declared = None if raw is None else int(raw)
    issues = set()
    origins, filters, points, links, sheets, circles = _observe(streams, issues)
    if any(h["mismatches"] is None for h in filters):
        issues.add("short_filter_header")
    origin = None
    if len(origins) == 1 and len(origins[0][1]) >= 38:
        xy = struct.unpack_from("<dd", origins[0][1], 22)
        if all(math.isfinite(v) for v in xy):
            origin = xy
    if origin is None:
        issues.add("unconfirmed_origin")
    observed = _point_evidence(points, links, origin, issues)
    if declared is None and (points or links):
        issues.add("missing_declaration")
    if declared == 0 and (points or links):
        issues.add("explicit_zero_with_records")
    counts = Counter(p["page"] for p in observed if p["number"] is not None)
    if declared and declared not in counts.values():
        issues.add("declared_count_mismatch")
    try:
        _, ports, page = decode_connections(streams, display, declared or 0)
        catalogue = dict(error=None, page=page, ports=ports)
    except DECODE_ERRORS as exc:
        catalogue = dict(error=str(exc), page=None, ports=[])
    return dict(declared=declared, origin_lengths=[len(r) for _, r in origins],
                origin_records=[_origin_record(name, r) for name, r in origins],
                sheet_circles=circles,
                origin_mm=None if origin is None else _mm(origin),
                display_pages=sorted(display), point_pages=sorted({p[0] for p in points}),
                sheet_records=sheets, filter_headers=filters, points=observed,
                attributes=sum(map(len, links.values())), catalogue=catalogue,
                issues=sorted(issues), release_authorized=False)


def inspect_symbol(sample, sha256, reader):
    """Read the same verified bytes in both readers. Never load executable data from the symbol."""
    return inspect_bytes(read_sample(sample, sha256), reader)


def read_sample(sample, sha256):
    require(sample.is_file() and sample.suffix.lower() == ".sym", "invalid input")
    with sample.open("rb") as stream:
        data = stream.read(MAX_MEMBER + 1)
    require(0 < len(data) <= MAX_MEMBER, "invalid input size")
    require(digest(data) == sha256.lower(), "source identity mismatch")
    return data


def inspect_bytes(data, reader, observe_filters=None):
    """Read pinned bytes once per decoder, including optional private filter evidence."""
    props = source_properties(data)
    view = decode_view(reader, data)
    require(view["complete"], "incomplete Rust read")
    marks = view["displayed"]
    require(marks and props.get("_Item Type"), "empty or untyped symbol")
    pages = {m["sheet_ref"] for m in marks}
    with olefile.OleFileIO(io.BytesIO(data)) as doc:
        names = [n for (n, *tail) in doc.listdir() if not tail and (
            re.fullmatch(r"(Sheet|PSMcluster)\d+", n)
            or n in ("SymbolInformationCluster", "Unclustered Dynamic Attributes"))]
        streams = [(n, list(active(doc.openstream(n).read()))) for n in names]
        report = audit_records(streams, props, pages)
        if observe_filters is not None:
            report["filter_records"] = observe_filters(streams)
    report.update(item_type=props["_Item Type"], rust=view, source_sha256=digest(data))
    return report


def summary(report):
    """Allow-list observations. Do not forward native strings, digests, IDs, or coordinates."""
    shapes = {"Line", "Text", "Circle", "Arc", "Boundary", "BSpline", "Polyline"}
    visible = Counter()
    for mark in report["rust"]["displayed"]:
        (name,) = mark["primitive"]
        visible[name if name in shapes else "other"] += 1
    headers = report["filter_headers"]
    return dict(display_pages=report["display_pages"], point_pages=report["point_pages"],
                visible=visible, filter_count=len(headers),
                matching_headers=sum(h["mismatches"] == [] for h in headers),
                declared=report["declared"], raw_points=len(report["points"]),
                catalogue_page=report["catalogue"]["page"],
                catalogue_points=len(report["catalogue"]["ports"]),
                catalogue_error=report["catalogue"]["error"] is not None,
                issues=report["issues"], release_authorized=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sample", type=Path)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--reader-sha256", required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--private-details", action="store_true",
                        help="emit private per-object evidence and Rust geometry on stdout")
    args = parser.parse_args()
    try:
        reader = args.reader.resolve(strict=True)
        require(reader.is_file(), "reader must be a file")
        with reader.open("rb") as stream:
            reader_digest = hashlib.file_digest(stream, "sha256").hexdigest()
        require(reader_digest == args.reader_sha256.lower(), "reader identity mismatch")
        report = inspect_symbol(args.sample, args.sha256, reader)
        if args.private_details:
            report["reader_sha256"] = reader_digest
            report["diagnostic_poses"] = pose_matrix(report)
        else:
            report = summary(report)
        print(json.dumps(report, allow_nan=False, sort_keys=True))
    except DECODE_ERRORS + (OSError, SubprocessError, IndexError) as exc:
        parser.error(f"view audit failed ({type(exc).__name__})")


if __name__ == "__main__":
    main()
