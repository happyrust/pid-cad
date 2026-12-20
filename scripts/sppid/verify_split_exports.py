"""Check an unchanged #257 inventory against actual split inputs and exported bytes.

This verifier reads private evidence locally. The diagnostic copy directory is
never accepted as a formal run. Run separately for each resource configuration.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

SUFFIXES = (".pid", ".pidplot.pdf", "_Data.xml", "_Meta.xml", "_Coverage.json")


def require(ok: bool, detail: str) -> None:
    if not ok:
        raise ValueError(detail)


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read(path: Path):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs), "duplicate JSON key")
        return obj
    return json.loads(path.read_text(encoding="utf-8-sig"), object_pairs_hook=unique)


def inventory(manifest: Path, ledger: Path, recognized: Path) -> dict[str, int]:
    plan, report, rows = map(read, [manifest, ledger, recognized])
    expected = {}
    for source in plan["sources"]:
        require(digest(Path(source["source"])) == source["source_sha256"], "original changed")
        for frame in source["sheets"]:
            if frame["sheet"]["kind"] != "process":
                continue
            stem = frame["stem"]
            name = stem + ".dwg"
            require(stem and Path(name).name == name and name not in expected, "duplicate or unsafe stem")
            require(frame["included"], "missing process frame")
            path = manifest.parent / "drawings" / name
            require(digest(path) == frame["sha256"], "split input changed")
            expected[name] = frame["sha256"]
    require(bool(expected) and expected == report["hashes"], "ledger input set mismatch")
    require(len(rows) == len(expected) and {r["name"] for r in rows} == set(expected),
            "recognition rows incomplete or repeated")
    counts = {}
    for row in rows:
        require(row["strict"] is True and row["error"] is None, "additional recognition error")
        count = row["duplicates"]
        require(type(count) is int and count >= 0, "invalid duplicate count")
        counts[row["name"]] = count
    require(counts == report["counts"], "per-sheet duplicate counts differ")
    summary = report["summary"]
    require(summary["sheets"] == len(counts) and summary["blocked"] == sum(bool(x) for x in counts.values())
            and summary["excess"] == sum(counts.values()), "ledger totals inconsistent")
    return counts


def files(out: Path, expected: set[str]) -> dict[str, str]:
    require(out.is_dir() and not out.is_symlink(), "missing or linked export directory")
    entries = list(out.iterdir())
    require(all(p.is_file() and not p.is_symlink() for p in entries), "unexpected directory or link")
    require({p.name for p in entries} == expected, "missing, blocked or extra artifact")
    return {p.name: digest(p) for p in entries}


def verify(manifest: Path, ledger: Path, desktop: Path, cli: Path) -> dict:
    counts = inventory(manifest, ledger, desktop / "recognized.json")
    valid = {Path(name).stem for name, count in counts.items() if count == 0}
    require(bool(valid), "no eligible drawings")
    expected = {stem + suffix for stem in valid for suffix in SUFFIXES}
    ui = read(desktop / "actual.json")
    require(ui["review_only"] is False and ui["failure"] is None and ui["strict"] is True
            and ui["readback"] is True, "desktop failed or review only")
    require(ui["selected"] == len(counts) and ui["eligible"] == len(valid)
            and len(ui["excluded"]) == len(counts) - len(valid)
            and ui["files"] == len(expected) and ui["pdf"] == ui["pid"] == len(valid),
            "desktop counts inconsistent")
    exclusions = {entry.split(" · ", 1)[0] for entry in ui["excluded"]}
    require(exclusions == {k for k, n in counts.items() if n}, "incorrect exclusion list")
    delivered = files(desktop / "out", expected)
    receipt = {}
    for path, sha in ui["artifacts"]:
        p = Path(path)
        require(p.parent.resolve() == (desktop / "out").resolve() and p.name not in receipt,
                "foreign or duplicate desktop receipt")
        receipt[p.name] = sha
    require(receipt == delivered, "desktop receipt mismatch")
    batch = read(cli / "summary.json")
    require(batch["files_converted"] == len(valid) and batch["files_failed"] == 0
            and not batch["errors"], "CLI failed")
    require(len(batch["sheets"]) == len(valid) and {s["drawing_name"] for s in batch["sheets"]} == valid,
            "CLI sheet list inconsistent")
    require(batch["checks_by_sheet"] == {k: {"strict_vendor": "passed", "plot": "passed"} for k in valid},
            "CLI checks missing or failed")
    inputs = files(cli / "in", {name for name, count in counts.items() if not count})
    hashes = read(ledger)["hashes"]
    require(all(hashes[k] == v for k, v in inputs.items()), "CLI inputs changed")
    written = files(cli / "out", expected)
    require(batch["files_sha256"] == written, "CLI receipt mismatch")
    require(delivered == written, "raw byte difference")
    return {"selected": len(counts), "eligible": len(valid), "blocked": len(counts) - len(valid),
            "excess": sum(counts.values()), "matched_files": len(delivered),
            "sha256": {p.name: digest(p) for p in (manifest, ledger, desktop / "recognized.json",
                       desktop / "actual.json", cli / "summary.json")}}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("manifest", "ledger", "desktop", "cli"):
        parser.add_argument("--" + name, type=Path, required=True)
    try:
        print(json.dumps(verify(**vars(parser.parse_args())), indent=2))
    except (OSError, KeyError, ValueError, TypeError, AttributeError) as exc:
        parser.error(str(exc))
