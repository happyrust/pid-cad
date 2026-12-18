"""Build a private per-source review queue. No geometry or port is auto-admitted."""
import argparse
from collections import Counter
import io
import json
from pathlib import Path
from subprocess import SubprocessError
from xml.etree.ElementTree import ParseError
from zipfile import BadZipFile, ZipFile

from catalog import bounded, digest, inventory, library_bytes, norm
from native import OPTIONS, decode_view, encode
from port_review import draft


def inspect_all(raw, reader, decode=decode_view):
    report = inventory(raw)
    by_path = {r["path"]: r for r in report["rows"]}
    if len(by_path) != len(report["rows"]) or any("ambiguous_path" in r["issues"] for r in by_path.values()):
        raise ValueError("resolve path collisions before reviewing")
    views = {}
    with ZipFile(io.BytesIO(raw)) as archive:
        for member in archive.infolist():
            if member.is_dir() or not member.filename.lower().endswith(".sym"):
                continue
            row = by_path[norm(member.filename)]
            data = bounded(archive, member)
            if digest(data) != row["sha256"]:
                raise ValueError("source changed during inventory")
            if not data:
                row["decode"] = "empty_file"
                continue
            try:
                view = decode(reader, data)
            except (ValueError, SubprocessError) as exc:
                row.update(decode="error", error=type(exc).__name__)
                continue
            strokes = view["displayed"]
            status = "incomplete" if not view["complete"] else ("drawable" if strokes else "empty_view")
            row.update(decode=status, displayed=len(strokes), view_sha256=view["view_sha256"],
                       sheets=sorted({s["sheet_ref"] for s in strokes}),
                       shapes=dict(Counter(next(iter(s["primitive"])) for s in strokes)))
            if row["family"]:
                views[row["family"]] = view
    counts = Counter(r["decode"] for r in report["rows"])
    report["summary"].update(decoded=dict(counts),
                             role_hints=dict(Counter(r["role_hint"] for r in report["rows"])))
    return report, views


def templates(report):
    archive = report["archive_sha256"]
    reviews = []
    decisions = []
    for r in report["rows"]:
        reviews.append(dict(path=r["path"], sha256=r["sha256"], role=r["role_hint"],
                            label=r["label"], category=r["category"], reason=None,
                            requires_connection=None, disposition="pending", evidence={}))
        key = r["family"]
        if key:
            for angle, size in OPTIONS[key]:
                decisions.append(dict(family=key, path=r["path"], symbol_sha256=r["sha256"],
                                      label=r["label"], category=r["category"], unit="mm",
                                      sheet=None, view_sha256=r.get("view_sha256"), origin_mm=None,
                                      angle_deg=angle, nominal=size, flow=None, span_mm=None,
                                      ports=[dict(number=i, kind=None, name=None, at_mm=None) for i in (1, 2)],
                                      evidence=None))
    decisions.sort(key=lambda d: (d["family"] != "G2", d["angle_deg"]))
    return dict(archive_sha256=archive, rows=reviews), dict(archive_sha256=archive, decisions=decisions)


def prepare(source, reader, out):
    root = out.resolve()
    if root.is_relative_to(Path(__file__).resolve().parents[2]):
        raise ValueError("private output must stay outside the checkout")
    if root.exists():
        raise FileExistsError("choose a new directory")
    raw = library_bytes(source)
    report, views = inspect_all(raw, reader)
    root.mkdir(parents=True, exist_ok=False)
    reviews, decisions = templates(report)
    files = {"inventory.json": report, "views.json": views,
             "reviews.draft.json": reviews, "decisions.draft.json": decisions,
             "historical-ports.draft.json": draft(report)}
    for name, obj in files.items():
        (root / name).write_bytes(encode(obj))
    return report["summary"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--reader", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    try:
        summary = prepare(args.archive, args.reader, args.out)
    except (OSError, BadZipFile, ParseError, RuntimeError, ValueError, KeyError, TypeError) as exc:
        parser.error(str(exc))
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0 if summary["target_archive"] else 2


if __name__ == "__main__":
    raise SystemExit(main())
