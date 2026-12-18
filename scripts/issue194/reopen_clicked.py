"""Reopen drawings saved by the native card test in a separate Windows GPU process."""

import argparse
import os
from pathlib import Path
import socket
import time

from native import build, check_palette, encode, inspect_sources
from readback import check, FIRST, VARIANTS, require
from run_paths import check_run
from window import inspect, sha, REPO
from desktop import HiddenEditor, point


def reopen(exe, reader, palette, library, source, key, folder, tolerance):
    source_hash = sha(source)
    initial = inspect(reader, source)
    identity = check(initial, library, tolerance, key)
    dest = folder / "resaved.dwg"
    with socket.socket() as channel:
        channel.bind(("127.0.0.1", 0))
        port = channel.getsockname()[1]
    env = {"OCS_PID_SYMBOLS": str(palette), "TMPDIR": str(folder / "temp")}
    check_palette(palette, library)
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
            require(time.monotonic() < deadline, "drawing not active")
            time.sleep(0.25)

        def op(name, **kw):
            status, reply = editor.op(name, kw)
            require(status == 200 and reply.get("ok", True), "failed " + name)
            return reply

        def top():
            return op("commands", cmd="PIDTOPOLOGY")["result"]["topology"]

        op("commands", cmd="PIDSCREEN editor")
        op("commands", cmd="ZOOM E")
        time.sleep(0.75)
        require(top() == initial["table"], "click drawing changed")
        require(editor.capture("clicked"), "missing screenshot")
        (fit,) = initial["table"]["fittings"]
        op("commands", cmd="PIDFITTING " + fit["fitting_type"])
        op("input", kind="point", point=point(identity["angle"], 72), space="wcs")
        op("input", kind="enter")
        temporary = top()
        require(
            len(temporary["fittings"]) == 2 and len(temporary["pipe_segments"]) == 3, "edit failed"
        )
        op("commands", cmd="UNDO")
        require(top() == initial["table"], "undo mismatch")
        op("save", path=str(dest))
        time.sleep(0.8)
        require(
            dest.is_file() and not any(d["dirty"] for d in editor.documents() if not d["start"]),
            "save failed",
        )
    require(any("closed by WM_CLOSE, exit code 0" in line for line in editor.log), "unclean exit")
    after = inspect(reader, dest)
    require(
        check(after, library, tolerance, key) == identity and initial == after,
        "resaved drawing mismatch",
    )
    require(sha(source) == source_hash, "input changed")
    return dict(
        pid=editor.pid,
        source=source_hash,
        resaved=sha(dest),
        identity=identity,
        clean_exit=True,
        edit_and_undo=True,
        screen=sha(folder / "01-clicked.png"),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("archive", "source-reader", "evidence", "library", "exe", "reader", "clicked", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--tolerance-mm", required=True, type=float)
    parser.add_argument("--expand", action="store_true")
    args = parser.parse_args()
    root = args.out.resolve()
    check_run(parser, root, REPO)
    if os.name != "nt" or not __debug__ or root.is_relative_to(REPO) or root.exists():
        parser.error("use Windows with assertions and a new private folder")
    os.environ["NO_PROXY"] = "127.0.0.1,localhost"
    lib = build(*inspect_sources(args.archive, args.source_reader), args.evidence.read_bytes())
    check_palette(args.library, lib)
    order = list(VARIANTS) if args.expand else [FIRST]
    require(len(lib["inline_mm"]) == len(order), "incorrect variant count")
    log = args.clicked.parent / "native-click.log"
    messages = log.read_text(encoding="utf-8")
    require(
        "1 passed; 0 failed" in messages and "native_palette_194_click_and_edit ... ok" in messages,
        "missing native widget test result",
    )
    jobs = {}
    for key in order:
        require("verified native card " + key + " " in messages, "no matching card click")
        jobs[key] = reopen(
            args.exe.resolve(),
            args.reader.resolve(),
            args.library.resolve(),
            lib,
            (args.clicked / (key + ".dwg")).resolve(strict=True),
            key,
            root / key,
            args.tolerance_mm,
        )
    receipt = dict(
        physical_click=False,
        widget_input="iced_mouse_events",
        app=sha(args.exe),
        palette=sha(args.library),
        reader=sha(args.reader),
        input_log=sha(log),
        cases=jobs,
    )
    (root / "receipt.json").write_bytes(encode(receipt))
    print("verified", len(jobs), "clicked DWGs in separate Windows processes")


if __name__ == "__main__":
    main()
