"""Inspect the two source views and build a private, explicitly reviewed palette."""
import argparse
import hashlib
import io
import json
import math
import os
from pathlib import Path
import struct
import subprocess
from zipfile import ZipFile, BadZipFile
from xml.etree.ElementTree import ParseError

from catalog import GLOBE, LABELS, bounded, digest, inventory, library_bytes, norm

OPTIONS = {"G2": [(0, '2"'), (270, '3/4"')],
           "G1": [(0, '1/2"'), (180, '1/2"'), (270, '3/4"')]}
WEIGHTS = (0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211)


def number(value):
    if type(value) not in (int, float) or not math.isfinite(value):
        raise ValueError("invalid measurement")
    return value


def pair(values):
    if not isinstance(values, list) or len(values) != 2:
        raise ValueError("expected two coordinates")
    x, y = values
    return [number(x), number(y)]


def fingerprint(spec, symbol):
    src = spec["source"]
    h = hashlib.sha256()
    for text in (src["archive_sha256"], src["symbol_sha256"], src["evidence_sha256"],
                 spec["block"], spec["family"], spec["nominal"], symbol["label"]):
        h.update(text.encode("utf-8") + b"\0")
    h.update(struct.pack("<Ihd", src["view"], spec["angle_deg"], spec["span_mm"]))
    for shape, style in zip(symbol["geometry"], spec["strokes"], strict=True):
        h.update(struct.pack("<4d3Bh", *shape["from"], *shape["to"], *style["rgb"], style["width"]))
    for port in symbol["ports"]:
        h.update(port["name"].encode("utf-8") + b"\0")
        h.update(struct.pack("<2d", *port["at"]))
    return h.hexdigest()


def variant(row, view, decision, archive_hash, evidence_hash):
    """Use reviewed ports only. Never guess them from the visible line endings."""
    key = row["family"]
    angle, size = decision["angle_deg"], decision["nominal"]
    if type(angle) is not int or (angle, size) not in OPTIONS[key]:
        raise ValueError("unsupported combination")
    if (decision["path"] != row["path"] or decision["symbol_sha256"] != row["sha256"]
            or decision["unit"] != "mm" or decision["category"] != "阀门"
            or decision["label"] != LABELS[key] or decision.get("flow") is not None
            or not view["complete"] or view["unit"] != "m" or not view["displayed"]
            or not isinstance(decision["evidence"], str) or not decision["evidence"].strip()):
        raise ValueError("source, view, units or evidence not confirmed")
    sheet = decision["sheet"]
    if type(sheet) is not int or not 0 < sheet <= 0xffffffff:
        raise ValueError("invalid sheet")
    origin = pair(decision["origin_mm"])
    def local(xy):
        return [round(x - o, 10) for x, o in zip(pair(xy), origin)]

    strokes, lines = [], []
    if digest(json.dumps(view["displayed"], sort_keys=True, ensure_ascii=False,
                         separators=(",", ":"), allow_nan=False).encode()) != decision["view_sha256"]:
        raise ValueError("unreviewed geometry or style")
    for item in view["displayed"]:
        style = item.get("style")
        if (item["sheet_ref"] != sheet or set(item["primitive"]) != {"Line"} or not style
                or style.get("paper") or style.get("dash_mm")):
            raise ValueError("unsupported view, stroke or style")
        width = number(style["width_mm"]) * 100
        if abs(round(width) - width) > 1e-7 or round(width) not in WEIGHTS:
            raise ValueError("unrepresentable DWG lineweight")
        rgb = style["rgb"]
        if len(rgb) != 3 or not all(type(c) is int and 0 <= c <= 255 for c in rgb):
            raise ValueError("invalid colour")
        strokes.append({"rgb": rgb, "width": round(width)})
        line = item["primitive"]["Line"]
        a, b = (local([v * 1000 for v in pair(line[k])]) for k in ("start", "end"))
        if a == b:
            raise ValueError("degenerate stroke")
        lines.append({"kind": "line", "from": a, "to": b})
    if not isinstance(decision["ports"], list) or len(decision["ports"]) != 2:
        raise ValueError("two reviewed ports required")
    a, b = decision["ports"]
    ports = []
    for n, port in enumerate((a, b), 1):
        name = port["name"]
        if (type(port["number"]) is not int or port["number"] != n or port["kind"] != "equal" or not isinstance(name, str)
                or not name.strip() or name.strip() != name or any(c in name for c in ",:\0")):
            raise ValueError("unknown port order or kind")
        ports.append(dict(name=name, at=local(port["at_mm"]), type="equal", direction="unknown"))
    x, y = ports[0]["at"]
    u, v = ports[1]["at"]
    if x * u >= 0 or min(abs(x), abs(u)) < 1e-8 or y != 0 or v != 0 or a["name"].casefold() == b["name"].casefold():
        raise ValueError("unsupported native connection points")
    span = abs(u - x)
    if not math.isclose(span, number(decision["span_mm"]), abs_tol=1e-9, rel_tol=0):
        raise ValueError("span differs from measured value")
    if key == "G2" and angle == 0 and (len(lines) != 8 or round(span, 2) != 8.89):
        raise ValueError("G2 differs from the historical reference, check source version")
    name = f"globe_{key.lower()}_{angle}"
    symbol = dict(id=name, label=f"{LABELS[key]} · {angle}° {size}", geometry=lines, ports=ports)
    src = dict(archive_sha256=archive_hash, symbol_sha256=row["sha256"],
               evidence_sha256=evidence_hash, view=sheet)
    spec = dict(block="PID_SYM_valve_" + name, nominal=size, angle_deg=angle,
                family=key, span_mm=span, strokes=strokes, source=src)
    src["definition_sha256"] = fingerprint(spec, symbol)
    return symbol, spec


def build(report, views, evidence):
    if not report["summary"]["target_archive"]:
        raise ValueError("target archive required")
    review = json.loads(evidence)
    if not isinstance(review, dict) or not isinstance(review.get("decisions"), list):
        raise ValueError("missing review decisions")
    if review.get("archive_sha256") != report["archive_sha256"]:
        raise ValueError("target archive required")
    rows = {r["family"]: r for r in report["rows"] if r["family"]}
    variants = [variant(rows[d["family"]], views[d["family"]], d, report["archive_sha256"],
                        digest(evidence)) for d in review["decisions"]]
    ids = [sym["id"] for sym, _ in variants]
    if not ids or len(set(ids)) != len(ids):
        raise ValueError("missing or repeated variant")
    return dict(standard="ANSI_SI_REVIEWED",
                categories=[dict(id="valve", label="阀门", symbols=[sym for sym, _ in variants])],
                symbol_type_map=[dict(symbol=spec["block"], types=["VALVE"]) for _, spec in variants],
                inline_mm=[spec for _, spec in variants])


def encode(obj):
    return json.dumps(obj, ensure_ascii=False, indent=2, allow_nan=False).encode("utf-8")


def decode_view(reader, data):
    result = subprocess.run([str(reader.resolve(strict=True))], input=data,
                            check=True, capture_output=True, timeout=60)
    view = json.loads(result.stdout)
    if (not isinstance(view, dict) or type(view.get("complete")) is not bool
            or view.get("unit") != "m" or not isinstance(view.get("displayed"), list)):
        raise ValueError("unexpected source reader response")
    view["view_sha256"] = digest(json.dumps(view["displayed"], sort_keys=True, ensure_ascii=False,
                                           separators=(",", ":"), allow_nan=False).encode())
    return view


def inspect_sources(source, reader):
    raw = library_bytes(source)
    report = inventory(raw)
    views = {}
    with ZipFile(io.BytesIO(raw)) as archive:
        for m in archive.infolist():
            if m.is_dir() or norm(m.filename) not in GLOBE:
                continue
            key = GLOBE[norm(m.filename)]
            if key in views:
                raise ValueError("duplicate source")
            views[key] = decode_view(reader, bounded(archive, m))
    return report, views


def check_palette(path, expected):
    """Match the exact reviewed configuration, including the order of the source ports."""
    actual = path.read_bytes()
    canonical = encode(expected)
    if actual not in (canonical, canonical.replace(b"\n", b"\r\n")):
        raise ValueError("palette differs from reviewed source")


def checked_launch(exe, path, expected):
    """Use a process-local palette only after reconstructing it from the reviewed inputs."""
    check_palette(path, expected)
    env = dict(os.environ, OCS_PID_SYMBOLS=str(path.resolve(strict=True)))
    return subprocess.run([str(exe.resolve(strict=True)), "--new-instance"], env=env, check=True).returncode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--evidence", type=Path)
    parser.add_argument("--launch", type=Path, help="Recheck an existing private palette and start AutoPID")
    args = parser.parse_args()
    if args.launch and not args.evidence:
        parser.error("launch requires the local review file")
    out = args.out.resolve()
    try:
        if out.is_relative_to(Path(__file__).resolve().parents[2]):
            raise ValueError("keep private evidence outside the checkout")
        report, views = inspect_sources(args.archive, args.reader)
        if args.launch:
            lib = build(report, views, args.evidence.read_bytes())
            return checked_launch(args.launch, out / "palette.json", lib)
        out.mkdir(parents=True, exist_ok=False)
        def write(name, obj):
            (out / name).write_bytes(encode(obj))
        write("views.json", dict(archive_sha256=report["archive_sha256"], views=views))
        print(json.dumps({"target": report["summary"]["target_archive"],
                          "displayed": {k: len(v["displayed"]) for k, v in views.items()}}))
        if args.evidence:
            lib = build(report, views, args.evidence.read_bytes())
            write("palette.json", lib)
            return 0
        return 2
    except (ValueError, KeyError, OSError, TypeError, RuntimeError, OverflowError, BadZipFile, ParseError,
            subprocess.SubprocessError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    raise SystemExit(main())
