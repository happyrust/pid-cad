"""Create a local verification checkout of the platform with six pinned dependencies redirected."""

import argparse
from pathlib import Path
import os
import re
import shutil
import subprocess


def prepare(platform, library, dest):
    platform, library = platform.resolve(strict=True), library.resolve(strict=True)
    dest = dest.resolve()
    if dest.exists() or dest.is_relative_to(platform) or dest.is_relative_to(library):
        raise ValueError("use an unused sibling directory")
    if os.name == "nt" and dest.drive.upper() == "C:":
        raise ValueError("verification requires a non-system destination")
    toml = (platform / "Cargo.toml").read_text("utf-8")
    packages = {"pid-parse": library, "pid-plot": library / "pid-plot"}
    packages.update(
        {
            n: library / "vendor/pdfcraft-pin" / n
            for n in ("hayro", "hayro-interpret", "hayro-syntax", "lopdf")
        }
    )
    for name, path in packages.items():
        if not (path / "Cargo.toml").is_file():
            raise ValueError(f"missing local dependency {name}")
        pattern = rf'(?m)^{re.escape(name)} = \{{ git = "https://github.com/happyrust/pid-parse", rev = "[a-f0-9]{{40}}" \}}$'
        toml, count = re.subn(
            pattern, lambda m: name + ' = { path = "' + path.as_posix() + '" }', toml
        )
        if count != 1:
            raise ValueError(f"expected one pinned {name} dependency")
    for name in ("iced", "bevy", "cryoglyph"):
        if not (dest.parent / name / "Cargo.toml").is_file():
            raise ValueError(f"missing sibling {name}")
    files = (
        subprocess.check_output(["git", "-C", str(platform), "ls-files", "-z"])
        .decode()
        .split("\0")
    )
    dest.mkdir(parents=True, exist_ok=False)
    for name in files:
        if not name or name == "Cargo.toml":
            continue
        src = platform / name
        if not src.is_file() or not src.resolve().is_relative_to(platform):
            raise ValueError(f"missing or external tracked input {name}")
        target = dest / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, target)
    (dest / "Cargo.toml").write_text(toml, encoding="utf-8", newline="\n")
    print(
        "Prepared local source snapshot. Set OCS_SPF_PAIRED_BUILD=1 for this snapshot only."
    )


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--pid-parse", type=Path, required=True)
    args.add_argument("--out", type=Path, required=True)
    opt = args.parse_args()
    prepare(Path(__file__).resolve().parents[2], opt.pid_parse, opt.out)
