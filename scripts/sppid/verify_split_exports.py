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


def require_counts(record: dict, **expected: int) -> None:
    for key, value in expected.items():
        require(type(record.get(key)) is int and record[key] == value, f"inconsistent count: {key}")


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
    require(counts == report["counts"] and all(type(n) is int for n in report["counts"].values()),
            "per-sheet duplicate counts differ")
    require_counts(report["summary"], sheets=len(counts), blocked=sum(bool(x) for x in counts.values()),
                   excess=sum(counts.values()))
    return counts


def files(out: Path, expected: set[str]) -> dict[str, str]:
    require(out.is_dir() and not out.is_symlink(), "missing or linked export directory")
    entries = list(out.iterdir())
    require(all(p.is_file() and not p.is_symlink() and p.stat().st_size > 0 for p in entries),
            "empty artifact, unexpected directory or link")
    require({p.name for p in entries} == expected, "missing, blocked or extra artifact")
    return {p.name: digest(p) for p in entries}


def check_desktop_details(ui: dict, valid: set[str], hashes: dict[str, str], relations: int) -> None:
    # Older S01 captures only have aggregate fields. If detailed evidence is
    # present, it must describe the same eligible inputs, without unfinished work.
    require(ui.get("error") is None, "desktop error")
    if not any(key in ui for key in ("checks", "inputs", "strict_checks", "plot_checks", "notes", "relations")):
        return
    require_counts(ui, strict_checks=len(valid), plot_checks=len(valid), relations=relations)
    require(isinstance(ui.get("notes"), list)
            and all(isinstance(note, str) and not note.startswith("未执行 ") for note in ui["notes"]),
            "desktop has unattempted drawings")
    checks, inputs = ui.get("checks"), ui.get("inputs")
    require(isinstance(checks, list) and isinstance(inputs, list)
            and len(checks) == len(inputs) == len(valid), "incomplete desktop detail")
    versions = {Path(path): sha for path, sha in inputs}
    require({p.name: sha for p, sha in versions.items()} == {k + ".dwg": hashes[k + ".dwg"] for k in valid},
            "desktop input revision mismatch")
    require({Path(path): status for path, status in checks}
            == {p: {"strict_vendor": "passed", "plot": "passed"} for p in versions},
            "desktop checks missing or failed")


def verify(manifest: Path, ledger: Path, desktop: Path, cli: Path) -> dict:
    counts = inventory(manifest, ledger, desktop / "recognized.json")
    valid = {Path(name).stem for name, count in counts.items() if count == 0}
    require(bool(valid), "no eligible drawings")
    expected = {stem + suffix for stem in valid for suffix in SUFFIXES}
    ui = read(desktop / "actual.json")
    require(ui["review_only"] is False and ui["failure"] is None and ui["strict"] is True
            and ui["readback"] is True, "desktop failed or review only")
    require_counts(ui, selected=len(counts), eligible=len(valid), files=len(expected),
                   pdf=len(valid), pid=len(valid))
    require(isinstance(ui["excluded"], list) and len(ui["excluded"]) == len(counts) - len(valid),
            "desktop exclusions inconsistent")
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
    require(batch.get("errors") == [], "CLI failed")
    require_counts(batch, files_converted=len(valid), files_failed=0, pid_files_written=len(valid),
                   pdf_files_plotted=len(valid), strict_pairs_checked=len(valid), plots_checked=len(valid))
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
    require(all(not (desktop / "out" / name).samefile(cli / "out" / name) for name in expected),
            "desktop and CLI share an output file")
    # Check the per-sheet claims against the actual Coverage files, not just
    # their names and hashes. A stale summary can have a complete hash list.
    items = relations = 0
    for sheet in batch["sheets"]:
        coverage = read(cli / "out" / (sheet["drawing_name"] + "_Coverage.json"))
        require(coverage == sheet, "CLI sheet disagrees with coverage")
        for key in ("total_items_written", "total_relations_written"):
            require(type(sheet.get(key)) is int and sheet[key] >= 0
                    and type(coverage.get(key)) is int, f"invalid sheet count: {key}")
        items += sheet["total_items_written"]
        relations += sheet["total_relations_written"]
    require_counts(batch, total_items_written=items, total_relations_written=relations)
    require_counts(ui, items=items)
    check_desktop_details(ui, valid, hashes, relations)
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
