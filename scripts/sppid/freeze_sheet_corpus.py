"""Freeze a read-only CAD corpus and its independent comparison sets.

The output is private. Do not put paths, input hashes or vendor files in git.
"""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import stat
import sys
import zipfile
import xml.etree.ElementTree as ET


def digest(stream):
    h = hashlib.sha256()
    for block in iter(lambda: stream.read(1024 * 1024), b""):
        h.update(block)
    return h.hexdigest()


def fingerprint(path):
    with path.open("rb") as stream:
        return digest(stream)


def checked(path):
    path = Path(path).absolute()
    for p in (path, *path.parents):
        if p.is_symlink() or (p.exists() and getattr(p.lstat(), "st_file_attributes", 0)
                              & stat.FILE_ATTRIBUTE_REPARSE_POINT):
            raise ValueError("linked corpus or output path")
    return path.resolve()


def files(path):
    checked(path)
    for p in sorted(path.iterdir()):
        checked(p)
        if p.is_dir():
            yield from files(p)
        elif p.is_file():
            yield p


def catalog(root):
    return [{"path": p.relative_to(root).as_posix(), "size": p.stat().st_size,
             "sha256": fingerprint(p)} for p in files(root)]


def inspect_backup(path):
    with zipfile.ZipFile(path) as outer:
        nested = [entry for entry in outer.infolist()
                  if entry.filename.lower().endswith(".zip")
                  and entry.filename.lower().startswith(("plantdata", "refdata"))]
        drawings, templates, symbols = [], [], 0
        for entry in nested:
            if entry.file_size > 512 * 1024**2:
                raise ValueError("oversized nested archive")
            with zipfile.ZipFile(io.BytesIO(outer.read(entry))) as inner:
                for item in inner.infolist():
                    if item.is_dir():
                        continue
                    name = item.filename.lower()
                    if name.endswith(".sym"):
                        symbols += 1
                    if not name.endswith(".pid"):
                        continue
                    with inner.open(item) as stream:
                        h = digest(stream)
                    target = drawings if entry.filename.lower().startswith("plantdata") else templates
                    target.append(h)
        if not drawings:
            raise ValueError("backup has no engineering drawings")
        return {"package_sha256": fingerprint(path), "drawings": sorted(drawings),
                "templates": sorted(templates), "symbols": symbols}


def inventory(originals, references, backups):
    sources = catalog(originals)
    reference = catalog(references)
    archives = [inspect_backup(p) for p in files(backups) if p.suffix.lower() == ".zip"]
    if not archives or not sources or not reference:
        raise ValueError("incomplete corpus")
    hashes = {h for archive in archives for h in archive["drawings"]}
    paired = []
    for row in reference:
        path = references / row["path"]
        if path.suffix.lower() != ".pid":
            continue
        record = {"token": f"R{len(paired)+1:03}", "path": row["path"],
                  "in_backup": row["sha256"] in hashes}
        for role in ("Data", "Meta"):
            xml = path.with_name(path.stem + "_" + role + ".xml")
            checked(xml)
            if not xml.is_file():
                record[role] = "missing"
                continue
            try:
                ET.parse(xml)
                record[role] = "readable"
            except ET.ParseError as exc:
                record[role] = {"invalid": list(exc.position)}
        paired.append(record)
    if not paired:
        raise ValueError("no independent PID references")
    return {"schema": 1, "originals": sources, "references": reference,
            "backups": archives, "reference_status": paired}


def unique_fields(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def matches_snapshot(current, path):
    saved = json.loads(path.read_text(encoding="utf-8-sig"), object_pairs_hook=unique_fields)
    # Object order is immaterial. Python equality alone would equate true, 1 and 1.0.
    return json.dumps(current, sort_keys=True) == json.dumps(saved, sort_keys=True, allow_nan=False)


def main(argv):
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("originals", "references", "backups"):
        p.add_argument("--" + key, type=Path, required=True)
    dest = p.add_mutually_exclusive_group(required=True)
    dest.add_argument("--out", type=Path)
    dest.add_argument("--verify", type=Path)
    args = p.parse_args(argv)
    try:
        dirs = list(map(checked, [args.originals, args.references, args.backups]))
        out = checked(args.out or args.verify)
        if any(out.is_relative_to(d) for d in dirs) or any(
                a.is_relative_to(b) or b.is_relative_to(a)
                for i, a in enumerate(dirs) for b in dirs[i + 1:]):
            raise ValueError("paths must be independent")
        current = inventory(*dirs)
        if args.out:
            if os.name == "nt" and out.drive.upper() == "C:":
                raise ValueError("output on system drive")
            with out.open("x", encoding="utf-8") as stream:
                json.dump(current, stream, ensure_ascii=False, indent=2)
        elif not matches_snapshot(current, out):
            print("corpus changed", file=sys.stderr)
            return 1
        refs = current["reference_status"]
        missing = sum(r[k] != "readable" for k in ("Data", "Meta") for r in refs)
        unmatched = sum(not r["in_backup"] for r in refs)
        print(f"originals={len(current['originals'])} references={len(current['references'])} "
              f"archives={len(current['backups'])} PID={len(refs)} "
              f"unmatched_PID={unmatched} unreadable_XML={missing} "
              f"empty={sum(not f['size'] for f in current['references'])}")
        return 0
    except (OSError, ValueError, zipfile.BadZipFile, RuntimeError) as exc:
        print(f"inventory unavailable ({type(exc).__name__})", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
