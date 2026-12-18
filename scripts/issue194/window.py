"""Windows GPU smoke for the isolated synthetic library. No physical input or project data."""
import argparse
import json
import math
import os
from pathlib import Path
import socket
import sys
import time

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / "docs/automation"), str(REPO / "docs/handoff/issue-194")]
from auto194 import Driver, helper
from verify194 import exact, inspect, save, check, sha
from readback import VARIANTS
from run_paths import check_run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("exe", "reader", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--matrix", action="store_true", help="Run all five synthetic variants in separate windows")
    args = parser.parse_args()
    exe, reader, root = (p.resolve() for p in (args.exe, args.reader, args.out))
    check_run(parser, root, REPO)
    if not __debug__ or root.is_relative_to(REPO):
        parser.error("enable assertions and use a new output directory outside the checkout")
    root.mkdir(parents=True)
    os.environ["NO_PROXY"] = "127.0.0.1,localhost"
    ids = list(VARIANTS) if args.matrix else [None]
    cases = {}
    for key in ids:
        folder = root / key if key else root
        folder.mkdir(exist_ok=True)
        cases[key or "helper"] = run_case(exe, reader, folder, key)
    if args.matrix:
        (root / "receipt.json").write_text(json.dumps(dict(
            synthetic=True, physical_click=False, app_sha256=sha(exe),
            reader_sha256=sha(reader), cases=cases), ensure_ascii=False, indent=2), encoding="utf8")


def verify_join(result, symbol, angle, nps):
    table = result["table"]
    line, = table["pipe_lines"]
    run, = table["pipe_runs"]
    fit, = table["fittings"]
    rec = result["records"][fit["handle"]]
    geo = rec["geometry"]
    assert result["units"] == 4 and line["runs"] == [run["tag"]]
    assert run["line_tag"] == line["tag"] and run["tag"] == fit["run_tag"]
    assert rec["owner"] == run["handle"] and rec["kind"] == "VALVE" and rec["tag"] == fit["tag"]
    assert rec["props"]["公称直径"] == run["props"]["公称直径"] == nps
    assert geo["block"] == "PID_SYM_valve_" + symbol["id"] and geo["scale"] == [1, 1]
    assert abs(math.remainder(geo["angle"] - math.radians(angle), math.tau)) < 1e-10
    label, = geo["labels"]
    assert label["value"] == rec["tag"]
    if angle in (0, 180):
        assert abs(label["angle"]) < 1e-10 and label["at"][1] > geo["at"][1]
    assert rec["ports"].split(",") == [p["name"] for p in symbol["ports"]]
    assert len(table["pipe_segments"]) == len(run["segments"]) == len(set(fit["ports"].values())) == 2
    assert set(run["segments"]) == set(fit["ports"].values())
    expected = {0: [(39, 30), (44, 30)], 180: [(41, 30), (36, 30)],
                270: [(40, 31), (40, 26)]}[angle]
    receipt = []
    for idx, (port, xy, pt) in enumerate(zip(symbol["ports"], expected, geo["ports"], strict=True)):
        h = fit["ports"][port["name"]]
        seg, = (r for r in table["pipe_segments"] if r["handle"] == h)
        segment = result["records"][h]
        end, where = ("end", "to") if (idx == 0) == (angle == 0) else ("start", "from")
        assert seg["run_tag"] == run["tag"] and segment["owner"] == run["handle"]
        assert segment["props"]["公称直径"] == nps
        assert seg[end]["peer"] == fit["handle"] + ":" + port["name"]
        assert math.dist(xy, pt) < 1e-8 and math.dist(xy, seg[end]["point"]) < 1e-8
        assert math.dist((*xy, 0), segment["geometry"][where]) < 1e-8
        receipt.append(dict(name=port["name"], point=pt, segment=h, fitting=fit["handle"]))
    return receipt


def run_case(exe, reader, root, key):
    from hidden_desktop import HiddenEditor
    family, angle, nps = VARIANTS[key] if key else (None, 0, '2"')
    sy = helper(name=key.lower().replace("-", "_") if key else "helper_b")
    sy["label"] = "合成测试件" if not key else f"合成 {family} {angle}° {nps}"
    if key:
        # Deliberately asymmetric generic outline, independent of any native drawing.
        sy["geometry"] = [{"kind": "line", "from": a, "to": b} for a, b in
                          [([-1, 0], [1, 2]), ([1, 2], [4, 0]), ([4, 0], [1, -2]), ([1, -2], [-1, 0])]]
    lib = exact(sy, angle=angle, nominal=nps)
    if family:
        lib["inline_mm"][0]["family"] = family
    lib["categories"][0]["label"] = "阀门"
    palette = root / "symbols.json"
    palette.write_text(json.dumps(lib, ensure_ascii=False), encoding="utf8")
    drawing, first, resaved = (root / f"{name}.dwg" for name in ("pipe", "inserted", "resaved"))
    with Driver(exe, lib, root) as d:
        if angle == 270:
            d.host((40, 0), (40, 100), nps=nps)
        else:
            d.host(nps=nps)
        assert not d.top()["fittings"]
        save(d, drawing)
    records = []
    for n, (src, dst) in enumerate(((drawing, first), (first, resaved))):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        folder = root / f"window-{n}"
        before = sha(src)
        with HiddenEditor(exe, port, folder, [src, "--new-instance", "--backend", "vulkan"],
                          temp=folder / "temp", env={"OCS_PID_SYMBOLS": str(palette),
                                                     "TMPDIR": str(folder / "temp")}) as editor:
            editor.wait_ready(90)
            editor.find_window(60)
            deadline = time.monotonic() + 45
            while not any(d.get("path") and Path(d["path"]).resolve() == src
                          and d["id"] == editor.document() for d in editor.documents()):
                assert time.monotonic() < deadline, "drawing not active"
                time.sleep(0.2)

            def operation(name, **data):
                status, reply = editor.op(name, data)
                editor.say(f"{name} {status} {reply.get('status')} {reply.get('error')}")
                assert status == 200 and reply.get("ok", True), str(reply)[:300]
                return reply
            operation("commands", cmd="PIDSCREEN editor")
            operation("commands", cmd="ZOOM E")
            time.sleep(1)
            cells = editor.bounds("PID_EDITOR:symbol:")
            cell_id = "PID_EDITOR:symbol:PID_SYM_valve_" + sy["id"]
            assert cell_id in cells and min(cells[cell_id][2:]) > 0, cells
            if not n:
                status, reply = editor.op("action", {"name": "pid_palette", "value": "insert=valve/" + sy["id"]})
                assert status == 200 and editor.state()["command"]["name"] == "PIDFITTING", reply
                operation("input", kind="point", point=[40, 30, 0], space="wcs")
                operation("input", kind="enter")
            elif key:
                # Exercise editing on the reopened model, then restore it before comparing.
                before_edit = operation("commands", cmd="PIDTOPOLOGY")["result"]["topology"]
                assert before_edit == initial["table"]
                operation("commands", cmd="PIDFITTING " + sy["id"])
                extra = [40, 65, 0] if angle == 270 else [65, 30, 0]
                operation("input", kind="point", point=extra, space="wcs")
                operation("input", kind="enter")
                changed = operation("commands", cmd="PIDTOPOLOGY")["result"]["topology"]
                assert len(changed["fittings"]) == 2 and len(changed["pipe_segments"]) == 3
                operation("commands", cmd="UNDO")
                assert operation("commands", cmd="PIDTOPOLOGY")["result"]["topology"] == before_edit
            time.sleep(0.7)
            assert editor.capture("joined" if not n else "reopened")
            operation("save", path=str(dst))
            time.sleep(1)
            flags = [d["dirty"] for d in editor.documents() if not d["start"]]
            assert dst.is_file() and flags and not any(flags), flags
            receipt = dict(pid=editor.pid, cells=cells, source=before, drawing=sha(dst))
        receipt["clean_exit"] = any("closed by WM_CLOSE, exit code 0" in m for m in editor.log)
        assert receipt["clean_exit"], editor.log[-1]
        assert sha(src) == before
        result = inspect(reader, dst)
        receipt["ports"] = verify_join(result, sy, angle, nps) if key else check(result, sy, [40])
        if n:
            assert initial == result
        else:
            initial = result
        records.append(receipt)
    assert records[0]["pid"] != records[1]["pid"]
    summary = dict(synthetic=True, physical_click=False, app_sha256=sha(exe), windows=records,
                   variant=key, reopened_edit_and_undo=bool(key))
    (root / "receipt.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf8")
    return summary


if __name__ == "__main__":
    main()