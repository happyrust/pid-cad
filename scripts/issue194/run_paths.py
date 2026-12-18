"""Refuse unsafe Windows test paths before probing or creating any temporary file."""
import os
from pathlib import Path, PureWindowsPath


def check_drive(path):
    p = PureWindowsPath(path)
    if not p.is_absolute() or len(p.drive) != 2 or p.drive.upper() == "C:":
        raise ValueError("use a verified non-C local drive for tests: " + str(path))


def validate_paths(output, repo, env, resolve):
    # Do not use tempfile.gettempdir() for discovery. It may create a file on C:
    # while searching for a writable fallback.
    paths = []
    for name in ("TEMP", "TMP", "TMPDIR"):
        if not env.get(name):
            raise ValueError(f"set {name} to a non-C test directory")
        paths.append(env[name])
    for path in (*paths, repo, output):
        check_drive(path)
        check_drive(resolve(path))
    if len({PureWindowsPath(resolve(p)) for p in paths}) != 1:
        raise ValueError("TEMP, TMP and TMPDIR must point to the same directory")
    return paths[0]


def check_run(parser, output, repo):
    if os.name != "nt":
        return
    try:
        temp = Path(validate_paths(output, repo, os.environ, lambda p: Path(p).resolve()))
        if not temp.is_dir():
            raise ValueError("create the private temp directory first")
        # The launcher already verified drive mappings, space and writable paths.
        # Pin tempfile users to this directory so a failed write cannot fall back.
        import tempfile
        tempfile.tempdir = str(temp)
        with tempfile.TemporaryFile(dir=temp):
            pass
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
