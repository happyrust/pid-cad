"""Record local Rust dependency inputs or compare them with a saved snapshot.

For each --dep, include tracked files, their current edits and non-ignored new
files. For a non-Git checkout include files outside target and .git. Run before
and after the build. Return 0 on success, 1 on drift and 2 on invalid evidence.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import os
import subprocess
import sys


def git(root, *args):
    return subprocess.check_output(
        ["git", "--no-optional-locks", "-C", str(root), *args],
        stderr=subprocess.PIPE,
    ).decode("utf-8").rstrip("\r\n")


def reject_links(path):
    # Check every parent before resolving a junction, including for Git files.
    for component in reversed((path.absolute(), *path.absolute().parents)):
        if component.is_symlink() or getattr(component, "is_junction", lambda: False)():
            raise ValueError("linked dependency path")


def fail_walk(error):
    raise error


def fingerprint(root):
    reject_links(root)
    root = root.resolve(strict=True)
    if not (root / "Cargo.toml").is_file():
        raise ValueError("missing dependency manifest")
    version = None
    if (root / ".git").exists():
        if Path(git(root, "rev-parse", "--show-toplevel")).resolve() != root:
            raise ValueError("wrong Git root")
        version = git(root, "rev-parse", "HEAD")
        paths = git(root, "ls-files", "--cached", "--others", "--exclude-standard", "-z")
        paths = [root / s for s in paths.split("\0") if s]
        if len(paths) != len(set(paths)):
            raise ValueError("unmerged paths")
    else:
        paths = []
        for parent, dirs, files in os.walk(root, onerror=fail_walk):
            folder = Path(parent)
            dirs[:] = [k for k in dirs if k not in {".git", "target"}]
            for name in dirs:
                reject_links(folder / name)
            paths.extend(folder / k for k in files)
    records = {}
    for path in sorted(paths):
        reject_links(path)
        if not path.resolve().is_relative_to(root):
            raise ValueError("linked dependency file")
        key = path.relative_to(root).as_posix()
        if not path.exists():
            records[key] = None
            continue
        if not path.is_file():
            raise ValueError("submodule or non-regular file needs separate inspection")
        before = path.stat()
        with path.open("rb") as f:
            digest = hashlib.file_digest(f, "sha256").hexdigest()
        after = path.stat()
        if (before.st_ino, before.st_size, before.st_mtime_ns) != (after.st_ino, after.st_size, after.st_mtime_ns):
            raise ValueError("dependency changed during read")
        records[key] = digest
    if not records.get("Cargo.toml"):
        raise ValueError("manifest excluded")
    if version and git(root, "rev-parse", "HEAD") != version:
        raise ValueError("HEAD changed during read")
    return {"version": version, "files": records}


def valid_record(record):
    if not isinstance(record, dict) or set(record) != {"version", "files"}:
        return False
    version, files = record["version"], record["files"]
    if version is not None and not (isinstance(version, str) and
                                    re.fullmatch(r"[0-9a-f]{40}(?:[0-9a-f]{24})?", version)):
        return False
    if not isinstance(files, dict) or not files.get("Cargo.toml"):
        return False
    for key, digest in files.items():
        path = PurePosixPath(key)
        if (not key or path.is_absolute() or ".." in path.parts or not path.parts
                or path.as_posix() != key or "\\" in key or ":" in key or "\x00" in key):
            return False
        if digest is None and version is not None:
            continue  # tracked deletion
        if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
            return False
    return True


def compare(before, after):
    if before.keys() != after.keys():
        raise ValueError("dependency scope changed")
    changed = {}
    for name in before:
        a, b = before[name], after[name]
        if not valid_record(a):
            raise ValueError("invalid dependency snapshot")
        left, right = a["files"], b["files"]
        files = sorted(k for k in left.keys() | right.keys()
                       if k not in left or k not in right or left[k] != right[k])
        if files or a["version"] != b["version"]:
            changed[name] = {"version": a["version"] != b["version"], "files": files}
    return changed


def no_duplicate_keys(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--dep", type=Path, action="append", required=True)
    mode = p.add_mutually_exclusive_group(required=True)
    mode.add_argument("--record", type=Path)
    mode.add_argument("--check", type=Path)
    args = p.parse_args()
    try:
        if len(set(p.name.casefold() for p in args.dep)) != len(args.dep):
            raise ValueError("ambiguous dependency names")
        dest = args.record or args.check
        reject_links(dest)
        if any(dest.resolve().is_relative_to(d.resolve()) for d in args.dep):
            raise ValueError("keep snapshots outside dependency trees")
        data = {d.name: fingerprint(d) for d in args.dep}
        if not all(map(valid_record, data.values())):
            raise ValueError("invalid dependency inputs")
        if args.record:
            with dest.open("x", encoding="utf8") as f:
                json.dump(data, f, sort_keys=True, indent=2, ensure_ascii=False)
        else:
            prior = json.loads(dest.read_bytes(), object_pairs_hook=no_duplicate_keys)
            drift = compare(prior, data)
            if drift:
                print(json.dumps(drift, ensure_ascii=False))
                return 1
        print(json.dumps({k: len(v["files"]) for k, v in data.items()}))
        return 0
    except (OSError, ValueError, TypeError, AttributeError, KeyError, subprocess.CalledProcessError) as e:
        p.error(str(e))


if __name__ == "__main__":
    sys.exit(main())
