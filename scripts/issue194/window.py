"""Windows GPU smoke for the isolated synthetic library. No physical input or project data."""
import argparse
import json
import os
from pathlib import Path
import socket
import sys
import time

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / "docs/automation"), str(REPO / "docs/handoff/issue-194")]
from auto194 import Driver, helper
from verify194 import exact, inspect, save, check, sha


def main():
    from hidden_desktop import HiddenEditor
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("exe", "reader", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    exe, reader, root = (p.resolve() for p in (args.exe, args.reader, args.out))
    if not __debug__ or root.is_relative_to(REPO):
        parser.error("enable assertions and use a new output directory outside the checkout")
    root.mkdir(parents=True)
    os.environ["NO_PROXY"] = "127.0.0.1,localhost"
    sy = helper()
    sy["label"] = "合成测试件"
    lib = exact(sy)
    lib["categories"][0]["label"] = "阀门"
    palette = root / "symbols.json"
    palette.write_text(json.dumps(lib, ensure_ascii=False), encoding="utf8")
    drawing, first, resaved = (root / f"{name}.dwg" for name in ("pipe", "inserted", "resaved"))
    with Driver(exe, lib, root) as d:
        d.host()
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
                          temp=folder / "temp", env={"OCS_PID_SYMBOLS": str(palette)}) as editor:
            editor.wait_ready(90)
            editor.find_window(60)
            time.sleep(1)
            def operation(name, **data):
                status, reply = editor.op(name, data)
                editor.say(f"{name} {status} {reply.get('status')} {reply.get('error')}")
                assert status == 200 and reply.get("ok", True), str(reply)[:300]
                return reply
            operation("commands", cmd="PIDSCREEN editor")
            operation("commands", cmd="ZOOM E")
            time.sleep(1)
            cells = editor.bounds("PID_EDITOR:symbol:")
            assert "PID_EDITOR:symbol:PID_SYM_valve_helper_b" in cells, cells
            if not n:
                status, reply = editor.op("action", {"name": "pid_palette", "value": "insert=valve/helper_b"})
                assert status == 200 and editor.state()["command"]["name"] == "PIDFITTING", reply
                operation("input", kind="point", point=[40, 30, 0], space="wcs")
                operation("input", kind="enter")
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
        receipt["ports"] = check(result, sy, [40])
        if n:
            assert initial == result
        else:
            initial = result
        records.append(receipt)
    assert records[0]["pid"] != records[1]["pid"]
    (root / "receipt.json").write_text(json.dumps(dict(
        synthetic=True, physical_click=False, app_sha256=sha(exe), windows=records),
        ensure_ascii=False, indent=2), encoding="utf8")


if __name__ == "__main__":
    main()