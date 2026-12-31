"""Compare two approved .sym snapshots with one pinned source194 reader.

Supply each copy's independently recorded SHA-256 and the trusted executable's
SHA-256. A successful exit means the comparison ran. It does not establish that
a vendor opened, saved or accepted either file. Output omits source data.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
from subprocess import SubprocessError

from catalog import digest
from observations import require
from view_audit import DECODE_ERRORS, inspect_bytes, read_sample


def _filter_evidence(raw):
    # The locked reader checks +36 when admitting a filter. Preserve +32
    # separately even when its value falls outside the bitmap. Observe only
    # the first two frames, without predicting whether Rust accepts the set.
    active = struct.unpack_from("<I", raw, 38)[0] if len(raw) >= 42 else None
    offset = 44
    maps = []
    for _ in range(2):
        if offset + 3 > len(raw) or raw[offset] != 0xff:
            break
        size = struct.unpack_from("<H", raw, offset + 1)[0]
        offset += 3
        if offset + size > len(raw):
            break
        maps.append(digest(raw[offset:offset + size]))
        offset += size
    return dict(record=digest(raw), active=active, maps=maps if len(maps) == 2 else None)


def filter_records(streams):
    """Keep record order and include overrides and layer tables in the full digest."""
    return [_filter_evidence(raw) for name, records in streams if name == "PSMcluster0"
            for kind, raw in records if kind == 0x57]


def _encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def _bag(rows):
    # Multiplicity matters even for duplicate IDs or geometrically identical marks.
    return sorted(_encode(row) for row in rows)


def _point_ids(points):
    return [(p["page"], p["oid"]) for p in points]


def _style(mark):
    return [mark.get(k) for k in ("style", "sheet_layer_ref", "sheet_layer_number",
                                  "sheet_layer_name")]


def _valid_digest(value):
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def _valid_record(record):
    if not isinstance(record, dict) or set(record) != {"record", "active", "maps"}:
        return False
    maps = record["maps"]
    return (_valid_digest(record["record"])
            and (record["active"] is None or type(record["active"]) is int)
            and (maps is None or isinstance(maps, list) and len(maps) == 2
                 and all(_valid_digest(m) for m in maps)))


def _sheet_counts(counts):
    # JSON object keys are strings. Normalize before sorting, so pages 6 and
    # 24 compare identically in a saved report and a live observation.
    normalized = {}
    for page, values in counts.items():
        key = str(page)
        require(type(page) in (str, int) and re.fullmatch(r"0|[1-9][0-9]*", key)
                and key not in normalized, "invalid sheet counts")
        normalized[key] = values
    return normalized


def _fields(report, match_numbers):
    require(_valid_digest(report.get("source_sha256"))
            and _valid_digest(report.get("reader_sha256")), "missing or invalid identity")
    records = report.get("filter_records")
    require(isinstance(records, list) and len(records) == len(report["filter_headers"])
            and all(_valid_record(s) for s in records), "missing or invalid filter evidence")
    require(isinstance(report.get("sheet_records"), dict)
            and type(report.get("attributes")) is int and report["attributes"] >= 0,
            "missing record counts")
    view = report["rust"]
    require(type(view.get("raw_count")) is int and view["raw_count"] >= 0,
            "missing raw count")
    marks = view["displayed"]
    require(report["release_authorized"] is False and view["complete"] is True
            and view["unit"] == "m" and marks, "incomplete view")
    require(report["display_pages"] == sorted({m["sheet_ref"] for m in marks}),
            "inconsistent displayed pages")
    points = report["points"]
    require(report["point_pages"] == sorted({p["page"] for p in points}),
            "inconsistent point pages")
    ids = _point_ids(points)
    bindings = _number_keys(points) if match_numbers else ids

    def bound(*keys):
        return _bag([ident, *(p.get(k) for k in keys)]
                    for ident, p in zip(bindings, points, strict=True))

    return {
        "item_type": report["item_type"],
        "origin_records": report["origin_records"],
        "origin_mm": report["origin_mm"],
        "filter_headers": report["filter_headers"],
        "filter_records": records,
        "sheet_records": _sheet_counts(report["sheet_records"]),
        "raw_circles": _bag(report["sheet_circles"]),
        "retained_count": view["raw_count"],
        "display_pages": report["display_pages"],
        "display_page_membership": _bag(m["sheet_ref"] for m in marks),
        "display_geometry": _bag(m["primitive"] for m in marks),
        "display_style": _bag(_style(m) for m in marks),
        "lettering": _bag(m["lettering"] for m in marks if m.get("lettering") is not None),
        "declaration": report["declared"],
        "point_identity": _bag(ids),
        "point_numbers": bound("number"),
        "point_coordinates": bound("source_mm"),
        "point_offsets": bound("at"),
        "point_angles": bound("angles"),
        "point_metadata": bound("capacity", "native_type", "direction"),
        "attribute_count": report["attributes"],
        "catalogue": report["catalogue"],
        "diagnostics": report["issues"],
    }


def _number_keys(points):
    return [(p["page"], p["number"]) for p in points]


def _match_by_number(left, right):
    # Only compare by original number after local object IDs change, and
    # only when the page/number keys are unambiguous on both sides.
    ids_a, ids_b = _point_ids(left), _point_ids(right)
    if (set(ids_a) == set(ids_b) or len(set(ids_a)) != len(left)
            or len(set(ids_b)) != len(right)):
        return False
    keys = _number_keys(left)
    return (all(number is not None for _, number in keys)
            and len(set(keys)) == len(keys)
            and _bag(keys) == _bag(_number_keys(right)))


def _filter_changes(before, after, changes):
    # Don't align unrelated filters just because their table positions match.
    def by_page(report):
        pages = [h["page"] for h in report["filter_headers"]]
        if None in pages or len(set(pages)) != len(pages):
            return {}
        return dict(zip(pages, report["filter_records"], strict=True))

    left, right = by_page(before), by_page(after)
    pairs = [(left[p], right[p]) for p in left.keys() & right.keys()]
    if any(a["active"] != b["active"] for a, b in pairs):
        changes.append("filter_active_word")
    if any((a["maps"] is None) != (b["maps"] is None) for a, b in pairs):
        changes.append("bitmap_framing")
    for index, key in enumerate(("display_bitmap", "locate_bitmap")):
        if any(a["maps"] and b["maps"] and a["maps"][index] != b["maps"][index]
               for a, b in pairs):
            changes.append(key)


def _state(report):
    return dict(raw_points=len(report["points"]), origin_present=report["origin_mm"] is not None,
                unresolved=bool(report["issues"] or report["catalogue"]["error"]
                                or report["origin_mm"] is None))


def _mark_changes(left, right, changes):
    if _bag(left) == _bag(right):
        if _encode(left) != _encode(right):
            changes.append("display_order")
        return
    if "display_geometry" in changes:
        return

    # Same shapes, possibly assigned to different sheets, layers or lettering.
    for key, value in (("display_page_membership", lambda m: m["sheet_ref"]),
                       ("display_style", _style), ("lettering", lambda m: m.get("lettering"))):
        if key in changes:
            continue
        a = _bag((m["primitive"], value(m)) for m in left)
        b = _bag((m["primitive"], value(m)) for m in right)
        if a != b:
            changes.append(key)
    if not any(k in changes for k in ("display_page_membership", "display_style", "lettering")):
        changes.append("display_association")


def compare(before, after):
    """Compare observations without exporting identifiers, coordinates or file names."""
    require(before.get("reader_sha256") == after.get("reader_sha256"), "mixed reader versions")
    left, right = before["points"], after["points"]
    match_numbers = _match_by_number(left, right)
    a, b = _fields(before, match_numbers), _fields(after, match_numbers)
    changes = [k for k in a if _encode(a[k]) != _encode(b[k])]
    if "filter_records" in changes:
        _filter_changes(before, after, changes)
    if match_numbers:
        # A surviving ID can carry a different key even if all numbers still exist.
        old = dict(zip(_point_ids(left), _number_keys(left), strict=True))
        new = dict(zip(_point_ids(right), _number_keys(right), strict=True))
        if any(old[k] != new[k] for k in old.keys() & new.keys()):
            changes.append("point_numbers")
    if match_numbers or "point_identity" not in changes:
        order = _number_keys if match_numbers else _point_ids
        if order(left) != order(right):
            changes.append("point_order")
    if (not any(k.startswith("point_") and k != "point_order" for k in changes)
            and _bag(left) != _bag(right)):
        changes.append("point_association")
    _mark_changes(before["rust"]["displayed"], after["rust"]["displayed"], changes)
    same_bytes = before["source_sha256"] == after["source_sha256"]
    require(not same_bytes or not changes, "inconsistent observations for identical bytes")
    return dict(same_bytes=same_bytes,
                before=_state(before), after=_state(after), changes=changes,
                vendor_verified=False, release_authorized=False)


def _verify_reader(reader, expected):
    require(reader.is_file(), "reader must be a file")
    with reader.open("rb") as stream:
        require(hashlib.file_digest(stream, "sha256").hexdigest() == expected.lower(),
                "reader identity mismatch")


def inspect_pinned(data, reader, expected):
    _verify_reader(reader, expected)
    report = inspect_bytes(data, reader, filter_records)
    _verify_reader(reader, expected)
    report["reader_sha256"] = expected.lower()
    return report


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("before", type=Path)
    cli.add_argument("after", type=Path)
    cli.add_argument("--before-sha256", required=True)
    cli.add_argument("--after-sha256", required=True)
    cli.add_argument("--reader", required=True, type=Path)
    cli.add_argument("--reader-sha256", required=True)
    args = cli.parse_args()
    try:
        reader = args.reader.resolve(strict=True)
        first = read_sample(args.before, args.before_sha256)
        second = read_sample(args.after, args.after_sha256)
        left = inspect_pinned(first, reader, args.reader_sha256)
        right = inspect_pinned(second, reader, args.reader_sha256)
        print(json.dumps(compare(left, right), sort_keys=True, allow_nan=False))
    except DECODE_ERRORS + (OSError, IndexError, SubprocessError) as exc:
        cli.error(f"view comparison failed ({type(exc).__name__})")


if __name__ == "__main__":
    main()
