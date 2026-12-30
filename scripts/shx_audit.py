"""Check approved local SHX copies against a private JSON register, without copying fonts."""

import argparse
import hashlib
import json
from pathlib import Path
import os
import re
import stat
import sys


def reserved(name):
    if hasattr(os.path, "isreserved"):
        return os.path.isreserved(name)
    return Path(name).is_reserved()


def local(path):
    # Do not resolve a link (or a UNC path) just to decide whether it is safe.
    if str(path).startswith(("\\\\", "//")) or not path.is_absolute() or ".." in path.parts:
        raise ValueError("expected absolute local path")
    if sys.platform == "win32":
        import ctypes

        if (not re.fullmatch(r"[A-Za-z]:", path.drive)
                or ctypes.windll.kernel32.GetDriveTypeW(path.anchor) not in (2, 3, 5, 6)
                or any(":" in part or part.endswith((" ", ".")) or reserved(part)
                       for part in path.parts[1:])):
            raise ValueError("expected local volume")
    for part in (*reversed(path.parents), path):
        info = part.lstat()
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise ValueError("linked path")
    return info


def key(name):
    if not isinstance(name, str) or not re.fullmatch(r'[^\\/:*?"<>|\x00-\x1f]+\.shx', name, re.I):
        raise ValueError("expected bare SHX filename")
    if name != name.strip() or reserved(name):
        raise ValueError("invalid filename")
    return name.translate(str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz"))


def register(records):
    if not isinstance(records, list):
        raise ValueError("expected a list")
    by_copy = {}
    for row in records:
        fields = ("name", "location", "source", "version", "sha256", "license", "distribution")
        if not isinstance(row, dict) or not all(
            isinstance(row.get(f), str) and row[f].strip() for f in fields
        ):
            raise ValueError("incomplete record")
        if row["distribution"] not in ("local-only", "redistributable", "unknown"):
            raise ValueError("invalid distribution")
        if not re.fullmatch("[0-9a-f]{64}", row["sha256"]):
            raise ValueError("expected lowercase SHA-256")
        identity = (key(row["name"]), row["location"])
        if identity in by_copy:
            raise ValueError("duplicate record")
        by_copy[identity] = row
    return by_copy


def audit(names, locations, records):
    requested = list(dict.fromkeys(key(n) for n in names))
    pending = register(records)
    copies = {name: [] for name in requested}
    issues = []
    for label, folder in locations:
        if not stat.S_ISDIR(local(folder).st_mode):
            raise ValueError("expected a directory")
        hits = {}
        for path in folder.iterdir():
            if not path.name.lower().endswith(".shx"):
                continue
            name = key(path.name)
            if name not in copies:
                continue
            if name in hits or not stat.S_ISREG(local(path).st_mode):
                raise ValueError("ambiguous or invalid file")
            hits[name] = path
        for name, path in hits.items():
            with path.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            entry = pending.pop((name, label), None)
            status = "unregistered"
            if entry:
                status = entry["distribution"] if entry["sha256"] == digest else "changed"
            if status not in ("local-only", "redistributable"):
                issues.append([name, label, status])
            copies[name].append(dict(location=label, sha256=digest, status=status))

    fonts = []
    for name, items in copies.items():
        if not items:
            issues.append([name, "missing"])
        if len({c["sha256"] for c in items}) > 1:
            issues.append([name, "conflict"])
        fonts.append(dict(name=name, first=items[0]["location"] if items else None, copies=items))
    for name, label in pending:
        issues.append([name, label, "unused-record"])
    return {"fonts": fonts, "issues": issues}


def unique_fields(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate field")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", nargs="+")
    parser.add_argument("--drawing-dir", required=True, type=Path)
    parser.add_argument("--package", action="append", default=[], type=Path)
    parser.add_argument("--fonts", type=Path)
    parser.add_argument("--support", type=Path)
    parser.add_argument("--register", type=Path)
    args = parser.parse_args()
    dirs = [("drawing", args.drawing_dir)]
    dirs.extend((f"package-{i}", p) for i, p in enumerate(args.package, 1))
    dirs.extend((k, p) for k, p in (("fonts", args.fonts), ("support", args.support)) if p)
    try:
        records = []
        if args.register:
            if not stat.S_ISREG(local(args.register).st_mode):
                raise ValueError("invalid register")
            records = json.loads(args.register.read_text(encoding="utf-8-sig"), object_pairs_hook=unique_fields)
        report = audit(args.name, dirs, records)
    except (ValueError, OSError):
        print("Invalid or inaccessible local input. Check directories and register.", file=sys.stderr)
        return 2
    print(json.dumps(report, ensure_ascii=True, indent=2))
    return int(bool(report["issues"]))


if __name__ == "__main__":
    sys.exit(main())
