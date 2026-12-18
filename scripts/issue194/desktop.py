"""Read a verified private palette, join a valve and cold-open the DWG on Windows."""

import argparse
import json
import os
from pathlib import Path
import time

from native import build, check_palette, inspect_sources
from readback import check, FIRST, VARIANTS, require
from run_paths import check_run
from window import Driver, inspect, save, sha, REPO
from hidden_desktop import HiddenEditor


def point(angle, position):
    return [40, position, 0] if angle == 270 else [position, 30, 0]


def native_windows(exe, reader, library_path, library, key, root, tolerance):
    import socket

    family, angle, nominal = VARIANTS[key]
    (spec,) = [
        entry
        for entry in library["inline_mm"]
        if (entry["family"], entry["angle_deg"]) == (family, angle)
    ]
    block = spec["block"]
    name = block.removeprefix("PID_SYM_valve_")
    root.mkdir(parents=True, exist_ok=False)
    pipe, first, second = (root / n for n in ("pipe.dwg", "inserted.dwg", "resaved.dwg"))
    with Driver(exe, library, root) as d:
        d.host(point(angle, 0), point(angle, 100), nps=nominal)
        require(not d.top()["fittings"], "host should contain no valve")
        save(d, pipe)
    windows = []
    initial = None
    for turn, (source, destination) in enumerate(((pipe, first), (first, second))):
        check_palette(library_path, library)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        folder = root / f"window-{turn}"
        before = sha(source)
        env = {"OCS_PID_SYMBOLS": str(library_path.resolve()), "TMPDIR": str(folder / "temp")}
        with HiddenEditor(
            exe,
            port,
            folder,
            [source, "--new-instance", "--backend", "vulkan"],
            temp=folder / "temp",
            env=env,
        ) as editor:
            editor.wait_ready(90)
            editor.find_window(60)
            deadline = time.monotonic() + 45
            while not any(
                d.get("path") and Path(d["path"]).resolve() == source and d["id"] == editor.document()
                for d in editor.documents()
            ):
                require(time.monotonic() < deadline, "target drawing did not open")
                time.sleep(0.2)

            def op(endpoint, **args):
                status, reply = editor.op(endpoint, args)
                require(status == 200 and reply.get("ok", True), "operation failed: " + endpoint)
                return reply

            def topology():
                return op("commands", cmd="PIDTOPOLOGY")["result"]["topology"]

            op("commands", cmd="PIDSCREEN editor")
            op("commands", cmd="ZOOM E")
            time.sleep(0.8)
            cells = editor.bounds("PID_EDITOR:symbol:")
            card = "PID_EDITOR:symbol:" + block
            require(card in cells and min(cells[card][2:]) > 0, "missing valve card")
            if turn == 0:
                require(editor.capture("palette"), "palette capture failed")
                op("action", name="pid_palette", value="insert=valve/" + name)
                require((editor.state()["command"] or {}).get("name") == "PIDFITTING", "wrong tool")
                time.sleep(0.5)
                require(editor.capture("active"), "active card capture failed")
                op("input", kind="point", point=[40, 30, 0], space="wcs")
                op("input", kind="enter")
                top = topology()
                require(len(top["fittings"]) == 1 and len(top["pipe_segments"]) == 2, "initial split")
            else:
                original = topology()
                require(original == initial["table"], "cold open differs from first save")
                op("commands", cmd="PIDFITTING " + name)
                op("input", kind="point", point=point(angle, 72), space="wcs")
                op("input", kind="enter")
                changed = topology()
                require(
                    len(changed["fittings"]) == 2 and len(changed["pipe_segments"]) == 3, "reopen edit"
                )
                op("commands", cmd="UNDO")
                require(topology() == original, "undo lost the initial topology")
            time.sleep(0.6)
            require(editor.capture("reopened" if turn else "joined"), "drawing capture failed")
            op("save", path=str(destination))
            time.sleep(0.7)
            active = [d for d in editor.documents() if not d["start"]]
            require(
                destination.is_file() and active and not any(d["dirty"] for d in active),
                "incomplete save",
            )
            row = dict(pid=editor.pid, source=before, drawing=sha(destination), bounds=cells[card])
        require(any("closed by WM_CLOSE, exit code 0" in s for s in editor.log), "unclean shutdown")
        require(sha(source) == before, "original drawing changed")
        data = inspect(reader, destination)
        receipt = check(data, library, tolerance, key)
        if turn:
            require(initial == data and editor.pid != windows[0]["pid"], "reopen mismatch")
        else:
            initial = data
        reference = data["records"][receipt["handle"]]["geometry"]
        row.update(
            clean_exit=True,
            identity=receipt,
            points=reference["ports"],
            tag=reference["labels"],
            screenshots={p.name: sha(p) for p in sorted(folder.glob("*.png"))},
        )
        windows.append(row)
    return dict(
        windows=windows,
        variant=key,
        cold_edit_undo=True,
        physical_click=False,
        interaction="palette_action",
        source_checked=True,
        native_asset=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("archive", "source-reader", "evidence", "library", "exe", "reader", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--tolerance-mm", type=float, required=True)
    parser.add_argument("--expand", action="store_true")
    args = parser.parse_args()
    root = args.out.resolve()
    check_run(parser, root, REPO)
    if not __debug__ or root.is_relative_to(REPO) or root.exists():
        parser.error("enable assertions and choose a fresh private directory outside the checkout")
    if os.name != "nt":
        parser.error("Windows GPU desktop required")
    os.environ["NO_PROXY"] = "127.0.0.1,localhost"
    sources = [args.exe, args.reader, args.archive, args.source_reader, args.evidence, args.library]
    signatures = [sha(p) for p in sources]
    inputs = dict(zip(("app", "reader", "backup", "symbol_reader", "evidence", "palette"), signatures))
    report, views = inspect_sources(args.archive, args.source_reader)
    library = build(report, views, args.evidence.read_bytes())
    check_palette(args.library, library)
    order = list(VARIANTS) if args.expand else [FIRST]
    require(len(library["inline_mm"]) == len(order), "supply only the requested variants")
    root.mkdir(parents=True)
    cases = {}
    for key in order:
        cases[key] = native_windows(
            args.exe.resolve(),
            args.reader.resolve(),
            args.library,
            library,
            key,
            root / key,
            args.tolerance_mm,
        )
        require(signatures == [sha(p) for p in sources], "input digest changed")
        print(key, "saved, cold opened, edited and verified", flush=True)
    require(
        len({w["pid"] for c in cases.values() for w in c["windows"]}) == 2 * len(order),
        "duplicate process",
    )
    receipt = dict(
        native_asset=True,
        physical_click=False,
        source_checked=True,
        inputs=inputs,
        tolerance_mm=args.tolerance_mm,
        cases=cases,
    )
    (root / "receipt.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf8"
    )


if __name__ == "__main__":
    main()
