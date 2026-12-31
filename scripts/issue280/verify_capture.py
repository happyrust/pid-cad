"""Replay two private #280 reports and compare them to separately captured source lists."""
from __future__ import annotations

import argparse
import csv
import io
import json
from pathlib import Path
import sys

from .inventory import (
    build_report, digest, is_digest, local_path, read_input, relative, require, serialized,
)


def verify_pair(libraries, scope, catalog, left, right):
    """Byte equality alone cannot detect the same error in both runs."""
    left, right = local_path(left), local_path(right)
    require(not left.samefile(right), "need two distinct reports")
    observed = left.read_bytes()
    require(observed == right.read_bytes(), "reports differ")
    report = build_report(libraries, scope, catalog)
    require(observed == serialized(report), "reports do not match fresh replay")
    require(not report["pending"] and report["approved"] is False, "unresolved baseline")
    pins = {}
    frozen = read_input(catalog, "catalog", pins)
    require(pins["catalog"] == report["inputs"]["catalog"], "first catalogue changed")
    entries = frozen["entries"]
    for entry in entries:
        index = entry.get("index")
        if index is None:
            continue
        require(isinstance(index, dict) and isinstance(index.get("CatalogItem"), str)
                and index["CatalogItem"].replace("\\", "/").lstrip("/") == entry["path"]
                and index.get("ItemType") == entry["kind"], "index identity differs")
    require(all(type(e.get("stock")) is int and e["stock"] >= 0 for e in entries),
            "invalid inventory count")
    require((sum(e["usage"] for e in entries), sum(e["stock"] for e in entries),
             sum(bool(e.get("index")) for e in entries)) == (52270, 913, 578),
            "first catalogue totals differ from #268")
    return report


def records(file, required, pin):
    raw = local_path(file).read_bytes()
    require(digest(raw) == pin, "capture pin mismatch")
    with io.StringIO(raw.decode("utf-8-sig"), newline="") as stream:
        table = csv.DictReader(stream, strict=True)
        fields = table.fieldnames or []
        require(required <= set(fields) and len(set(fields)) == len(fields), "unexpected CSV header")
        for row in table:
            require(None not in row and None not in row.values(), "invalid CSV record")
            path = row["Rel"].replace("\\", "/")
            if "Ext" in row:
                require(path.lower().endswith(".sym") == (row["Ext"].lower() == ".sym"),
                        "extension disagrees with path")
            if "Ext" in row or path.lower().endswith(".sym"):
                relative(path)
                yield path.split("/"), row


def verify_capture(libraries, scope, catalog, left, right, manifest, inventory, extra, pins):
    """Use only supplied files. Never open a path read from a CSV or JSON record."""
    expected = read_input(pins, "pins", {})
    require(isinstance(expected, dict) and set(expected) == {
        "manifest_sha256", "inventory_sha256", "extra_sha256", "catalog_sha256",
        "libraries_sha256", "scope_sha256",
    } and all(is_digest(h) for h in expected.values()), "invalid independent pins")
    report = verify_pair(libraries, scope, catalog, left, right)
    require(all(report["inputs"][name] == expected[name + "_sha256"]
                for name in ("catalog", "libraries", "scope")), "snapshot pin mismatch")
    remaining = {(r["group"], r["path"]): r["sha256"] for r in report["sources"]}
    # Check every declared direct resource against its own group. A captured
    # catalogue index is mandatory even if both reports omitted it.
    assets = {
        (group, asset["path"]): asset
        for group, metadata in report["libraries"].items()
        for asset in metadata["resources"] or []
    }
    direct_count = len(assets)
    indexes = count = 0
    fields = {"Rel", "Ext", "Bytes", "SHA256"}
    for parts, row in records(manifest, fields, expected["manifest_sha256"]):
        group, path = "/".join(parts[1:3]), "/".join(parts[3:])
        key = (group, path)
        value = row["SHA256"].lower()
        if not parts[-1].lower().endswith(".sym"):
            index = group in report["libraries"] and path.casefold() == "catalogindex.xml"
            if index or key in assets:
                asset = assets.pop(key, None)
                require(asset is not None and asset["sha256"] == value
                        and (asset["role"] == "index") == index, "resource mismatch")
                indexes += int(index)
            continue
        require(len(parts) >= 4 and is_digest(value) and row["Bytes"].isdecimal()
                and int(row["Bytes"]) > 0, "invalid capture row")
        require(remaining.pop(key, None) == value, "source mismatch")
        count += 1
    require(not assets, "direct resource absent from capture")
    single = list(records(inventory, {"Rel", "Name", "KB"}, expected["inventory_sha256"]))
    require(len(single) == 1, "expected one separately inventoried symbol")
    parts, row = single[0]
    extra = local_path(extra)
    require(len(parts) == 3 and parts[-1] == row["Name"] == extra.name, "wrong extra symbol")
    require(0 < extra.stat().st_size <= 16 * 1024**2, "unexpected extra symbol size")
    content = extra.read_bytes()
    require(row["KB"].isdecimal() and int(row["KB"]) == (len(content) + 1023) // 1024,
            "extra symbol size differs")
    key = ("/".join(parts[:2]), parts[-1])
    require(remaining.pop(key, None) == digest(content) == expected["extra_sha256"] and not remaining,
            "unmatched sources")
    return {
        "capture_rows": [count, len(single)], "counts": report["counts"],
        "indexes": indexes, "direct_resources": direct_count, "approved": False,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("libraries", "scope", "catalog", "left", "right",
                 "manifest", "inventory", "extra", "pins"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        result = verify_capture(**vars(args))
    except (OSError, ValueError, csv.Error, RecursionError):
        print("Capture comparison failed. Check the local files and frozen scope.", file=sys.stderr)
        return 2
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
