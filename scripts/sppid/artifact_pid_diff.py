"""Read-only, byte-exact CFB / Sheet6 probe for #265. Requires olefile 0.47.

Only the two observed record families are interpreted. Unclassified changes
remain visible. No text, user-defined attributes or file paths are printed.
"""

import argparse
import json
import math
import struct
from pathlib import Path


def first_byte(a, b):
    if a == b:
        return None
    for i, (left, right) in enumerate(zip(a, b)):
        if left != right:
            return i
    return min(len(a), len(b))


def records(raw):
    """Follow the PSM envelopes, including skipped records, without resynchronizing."""
    if len(raw) < 8:
        raise ValueError("truncated stream")
    magic, live = struct.unpack_from("<II", raw)
    if magic != 0x6C90F544:
        raise ValueError("bad sheet signature")
    pos = 8
    while pos < len(raw):
        if pos + 6 > len(raw):
            raise ValueError("truncated PSM envelope")
        kind, size = struct.unpack_from("<HI", raw, pos)
        end = pos + 6 + size
        if not size or end > len(raw):
            raise ValueError("broken PSM chain")
        if not kind & 0x8000:
            live -= 1
        yield pos, kind, end
        pos = end
    if live:
        raise ValueError("wrong live record count")


def fields(kind, body):
    """Offsets relative to the payload, following pid-parse fdb16db sheet_records."""
    if len(body) < 24 or kind & 0x8000:
        return
    kind &= 0x3FFF
    if kind == 0x84:
        (n,) = struct.unpack_from("<I", body, 18)
        if n >= 2 and 24 + 16 * n == len(body):
            for k in range(n):
                for j, axis in enumerate("xy"):
                    yield 24 + 16 * k + 8 * j, f"vertex[{k}].{axis}"
    elif kind == 0x4D:
        # Only accept an exact 36-byte tail. An extended shape needs its own decoder.
        (shape,) = struct.unpack_from("<H", body, 18)
        if shape == 1:
            length = 2 + 2 * struct.unpack_from("<H", body, 22)[0]
        elif shape == 2 and len(body) >= 32:
            (count,) = struct.unpack_from("<H", body, 30)
            if struct.unpack_from("<I", body, 22)[0] != count | 0x10000:
                return
            length = 10 + 2 * count
        elif shape == 3 and len(body) >= 28:
            a, b, n = struct.unpack_from("<HHH", body, 22)
            length = 6 + 2 * n + 8 * (a + b)
        else:
            return
        start = 22 + length
        if start + 36 == len(body):
            for k, label in enumerate(
                ("insertion.x", "insertion.y", "direction.cos", "direction.sin")
            ):
                yield start + k * 8, label


def sheet_delta(a, b):
    result = {"records": [], "unknown_bytes": 0}
    ra, rb = list(records(a)), list(records(b))
    if a[:8] != b[:8] or ra != rb:
        return {**result, "unknown_bytes": max(len(a), len(b)), "reason": "record layout"}
    for idx, (start, kind, end) in enumerate(ra):
        if a[start:end] == b[start:end]:
            continue
        base = start + 6
        left, right = a[base:end], b[base:end]
        changed = {k for k, (x, y) in enumerate(zip(left, right)) if x != y}
        row = {
            "index": idx,
            "offset": start,
            "type": kind,
            "first": base + min(changed),
            "oid": None,
            "fields": [],
        }
        if len(left) >= 4:
            row["oid"] = struct.unpack_from("<I", left)[0]
        other = dict(fields(kind, right))
        for off, label in fields(kind, left):
            x, y = left[off : off + 8], right[off : off + 8]
            if x == y or other.get(off) != label:
                continue
            u, v = (struct.unpack("<d", value)[0] for value in (x, y))
            if not all(map(math.isfinite, (u, v, u - v))):
                raise ValueError("non-finite geometry")
            changed.difference_update(range(off, off + 8))
            row["fields"].append(
                {
                    "name": label,
                    "at": base + off,
                    "left": u,
                    "right": v,
                    "bits": [x.hex(), y.hex()],
                    "abs": abs(u - v),
                }
            )
        row["unknown_bytes"] = len(changed)
        result["unknown_bytes"] += len(changed)
        result["records"].append(row)
    return result


def physical_offsets(doc, path, data, raw, positions):
    """Translate logical offsets through the FAT of a regular sized stream."""
    if len(data) < doc.minisectorcutoff:
        return set()
    sector = doc.direntries[doc._find(path)].isectStart
    seen, mapped = set(), set()
    size = doc.sectorsize
    for base in range(0, len(data), size):
        if sector in seen or not 0 <= sector < len(doc.fat):
            raise ValueError("invalid FAT chain")
        seen.add(sector)
        start = (sector + 1) * size
        piece = data[base : base + size]
        if raw[start : start + len(piece)] != piece:
            raise ValueError("wrong sector contents")
        mapped.update(start + p - base for p in positions if base <= p < base + len(piece))
        sector = doc.fat[sector]
    return mapped


def probe(left, right):
    import olefile

    a, b = left.read_bytes(), right.read_bytes()
    first = first_byte(a, b)
    report = {"first": first, "streams": [], "unmapped": 0}
    if first is None:
        return report
    physical = {i for i, (u, v) in enumerate(zip(a, b)) if u != v}
    with olefile.OleFileIO(left) as one, olefile.OleFileIO(right) as two:
        paths = sorted({tuple(p) for doc in (one, two) for p in doc.listdir()})
        for path in paths:
            parts = list(path)
            x, y = (
                doc.openstream(parts).read() if doc.exists(parts) else None for doc in (one, two)
            )
            if x == y:
                continue
            if x is None or y is None:
                report["streams"].append(
                    {"path": parts, "missing": "left" if x is None else "right"}
                )
                continue
            changed = [i for i, (u, v) in enumerate(zip(x, y)) if u != v]
            entry = {
                "path": parts,
                "first": first_byte(x, y),
                "lengths": [len(x), len(y)],
                "bytes": len(changed) + abs(len(x) - len(y)),
            }
            if path == ("Sheet6",) and len(x) == len(y):
                entry.update(sheet_delta(x, y))
                offsets = physical_offsets(one, parts, x, a, changed)
                if offsets == physical_offsets(two, parts, y, b, changed):
                    physical.difference_update(offsets)
            report["streams"].append(entry)
    report["unmapped"] = len(physical) + abs(len(a) - len(b))
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("left", type=Path)
    parser.add_argument("right", type=Path)
    args = parser.parse_args()
    print(json.dumps(probe(args.left, args.right), allow_nan=False))
