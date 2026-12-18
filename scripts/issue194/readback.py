"""Independently check a single-valve drawing and the copy saved after reopening it."""
import argparse
import json
import math
from pathlib import Path
from xml.etree.ElementTree import ParseError
from zipfile import BadZipFile
import subprocess

from catalog import digest
from native import OPTIONS, build, check_palette, fingerprint, inspect_sources


VARIANTS = {f"{key}-{angle}": (key, angle, nominal)
            for key, combinations in OPTIONS.items() for angle, nominal in combinations}
FIRST = "G2-0"


def require(ok, problem):
    if not ok:
        raise ValueError(problem)


def check(data, library, tolerance, expected_variant=FIRST):
    """Validate both links of each named port against geometry, not proximity alone."""
    require(math.isfinite(tolerance) and tolerance > 0, "provide the reviewed precision in mm")
    def close(a, b):
        return len(a) == len(b) and all(math.isfinite(x) and abs(x-y) <= tolerance
                                        for x, y in zip(a, b))
    t = data["table"]
    records = data["records"]
    require(data["units"] == 4 and t["version"] == 1, "units or topology")
    line, = t["pipe_lines"]
    run, = t["pipe_runs"]
    fit, = t["fittings"]
    segs = t["pipe_segments"]
    f = records[fit["handle"]]
    geo = f["geometry"]
    spec, = (s for s in library["inline_mm"] if s["block"] == geo["block"])
    symbol, = (s for c in library["categories"] for s in c["symbols"]
               if f"PID_SYM_{c['id']}_{s['id']}" == geo["block"])
    angle, size = spec["angle_deg"], spec["nominal"]
    require(expected_variant in VARIANTS
            and (spec["family"], angle, size) == VARIANTS[expected_variant],
            f"wrong valve or nominal size, expected {expected_variant}")
    require(library["standard"] == "ANSI_SI_REVIEWED" and
            (angle, size) in OPTIONS[spec["family"]] and
            spec["source"]["definition_sha256"] == fingerprint(spec, symbol), "unverified profile")
    require(geo["scale"] == [1, 1] and
            abs(math.remainder(geo["angle"] - math.radians(angle), math.tau)) < 1e-10,
            "scale or rotation")
    require(fit["fitting_type"] == symbol["id"] and f["kind"] == "VALVE" and
            f["role"] == "fitting" and f["tag"] == fit["tag"] and f["tag"], "valve identity")
    label, = geo["labels"]
    require(label["value"] == f["tag"], "displayed tag")
    if angle in (0, 180):
        require(abs(label["angle"]) < 1e-10 and label["at"][1] > geo["at"][1], "inverted tag")
    require(not t.get("connectors") and not t.get("signal_lines")
            and set(records) == {line["handle"], run["handle"], fit["handle"], *run["segments"]},
            "expected a single isolated run with one valve")
    require(records[line["handle"]]["role"] == "pipe_line"
            and records[line["handle"]]["kind"] == "PIPE_LINE"
            and records[run["handle"]]["role"] == "pipe_run"
            and records[run["handle"]]["kind"] == "PIPE_RUN", "wrong line or run role")
    require(line["runs"] == [run["tag"]] and run["line_tag"] == line["tag"]
            and records[line["handle"]]["tag"] == line["tag"]
            and records[run["handle"]]["tag"] == run["tag"]
            and records[run["handle"]]["owner"] == line["handle"]
            and fit["run_tag"] == run["tag"] and f["owner"] == run["handle"], "wrong run")
    require(len(run["segments"]) == len(segs) == len(set(fit["ports"].values())) == 2
            and set(run["segments"]) == set(fit["ports"].values()) == {s["handle"] for s in segs}
            and len({line["handle"], run["handle"], fit["handle"], *run["segments"]}) == 5,
            "segment identity")
    require(all(obj["props"]["公称直径"] == size for obj in
                (f, run, records[run["handle"]], *(records[h] for h in run["segments"]))), "nominal size")
    ports = symbol["ports"]
    require(len(ports) == len(geo["ports"]) == len(fit["ports"]) == 2 and
            f["ports"].split(",") == [p["name"] for p in ports], "port order")
    x, y, z = geo["at"]
    require(z == 0 and tolerance < spec["span_mm"] / 2, "position or insufficient precision")
    require(math.isclose(math.dist(*(p["at"] for p in ports)), spec["span_mm"],
                         rel_tol=0, abs_tol=tolerance), "port spacing")
    require(len(symbol["geometry"]) > 0 and all(
        p["type"] == "equal" and p["direction"] == "unknown" for p in ports), "port metadata")
    ends = set()
    axis = int(angle == 270)
    orientations = set()
    for port, actual in zip(ports, geo["ports"]):
        u, v = port["at"]
        dx, dy = {0: (u, v), 180: (-u, -v), 270: (v, -u)}[angle]
        require(close(actual, (x + dx, y + dy)), "transformed point")
        name = port["name"]
        h = fit["ports"][name]
        seg, = (s for s in segs if s["handle"] == h)
        rec = records[h]
        require(seg["run_tag"] == run["tag"] and rec["owner"] == run["handle"]
                and rec["kind"] == "PIPE_SEGMENT" and rec["role"] == "pipe_segment", "segment owner")
        side, = (k for k in ("start", "end") if seg[k]["peer"] == fit["handle"] + ":" + name)
        ends.add(side)
        opposite = "end" if side == "start" else "start"
        require(seg[opposite]["peer"] is None and close(seg[side]["point"], actual), "reciprocal point")
        for k, g in (("start", "from"), ("end", "to")):
            require(close(rec["geometry"][g], [*seg[k]["point"], 0]), "line differs from topology")
        outer = seg[opposite]["point"]
        require(abs(outer[1-axis] - actual[1-axis]) <= tolerance and
                (outer[axis] - actual[axis]) * (actual[axis] - geo["at"][axis]) > 0, "invalid host")
        orientations.add(seg["end"]["point"][axis] > seg["start"]["point"][axis])
    require(ends == {"start", "end"} and len(orientations) == 1, "segment order")
    for actual, expected, pen in zip(data["strokes"][geo["block"]], symbol["geometry"],
                                     spec["strokes"], strict=True):
        require(actual and expected["kind"] == "line" and
                close(actual["from"], expected["from"]) and close(actual["to"], expected["to"])
                and actual["rgb"] == pen["rgb"] and actual["width"] == pen["width"]
                and actual["type"] == "continuous", "stroke mismatch")
    return dict(family=spec["family"], angle=angle, nominal=size, ports=fit["ports"],
                handle=fit["handle"], run=run["handle"], line=line["handle"], tag=f["tag"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--library", type=Path, required=True)
    parser.add_argument("--tolerance-mm", type=float, required=True)
    parser.add_argument("--archive", type=Path, help="Local reference archive or backup")
    parser.add_argument("--source-reader", type=Path, help="Path to the native symbol reader")
    parser.add_argument("--evidence", type=Path, help="Local independent review file")
    parser.add_argument("--expect", choices=sorted(VARIANTS), default=FIRST,
                        help="Expected family and angle, default G2-0 (2 inch). Never inferred from DWG.")
    parser.add_argument("first", type=Path)
    parser.add_argument("resaved", type=Path)
    args = parser.parse_args()
    try:
        require(not args.first.samefile(args.resaved), "two separate files required")
        inputs = (args.archive, args.source_reader, args.evidence)
        if any(inputs) and not all(inputs):
            parser.error("--archive, --source-reader and --evidence must be supplied together")
        if all(inputs):
            report, views = inspect_sources(args.archive, args.source_reader)
            lib = build(report, views, args.evidence.read_bytes())
            check_palette(args.library, lib)
        else:
            lib = json.loads(args.library.read_bytes())
        receipts = []
        for path in (args.first, args.resaved):
            require(path.suffix.lower() == ".dwg", "DWG expected")
            before = digest(path.read_bytes())
            raw = subprocess.check_output([args.reader.resolve(), path.resolve()], timeout=60)
            row, = (line for line in raw.splitlines() if line.startswith(b"INSPECT194="))
            data = json.loads(row.split(b"=", 1)[1])
            receipts.append(check(data, lib, args.tolerance_mm, args.expect))
            require(digest(path.read_bytes()) == before, "file changed during verification")
            if path == args.first:
                first = data
        require(receipts[0] == receipts[1] and first == data, "changed drawing after reopening")
        print(json.dumps(dict(readback=True, gui_verified=False, expected=args.expect,
                              source_checked=all(inputs), **receipts[0]), ensure_ascii=False))
    except (KeyError, ValueError, TypeError, OSError, BadZipFile, ParseError, OverflowError,
            RuntimeError, subprocess.SubprocessError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
