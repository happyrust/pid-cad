"""Replay E01 manual links using real windows on an isolated Windows desktop."""
import argparse
import json
import os
from pathlib import Path
import shutil
import time

import replay_e01 as w


def select_doc(e, path):
    target = next(doc["id"] for doc in e.documents()
                  if doc.get("path") and Path(doc["path"]) == path)
    if e.document() != target:
        w.op(e, "activate", document_id=target)
    w.until(lambda: e.document() == target)
    return target


def cmd(e, command):
    return w.op(e, "commands", cmd=command)


def edge(e, path, kind):
    select_doc(e, path)
    return next(c for c in w.topology(e)["connectors"] if c["kind"] == kind)


def jump(e, path, source, target, other):
    select_doc(e, path)
    w.op(e, "select", handles=[source["handle"]], clear=True)
    cmd(e, "PIDCONNECTOR JUMP " + source["handle"])
    w.until(lambda: w.active(e) == target and other["handle"] in e.state()["selection"])


def refused(e, path, command):
    select_doc(e, path)
    status, reply = e.op("commands", {"cmd": command})
    w.require(status >= 400 and not reply.get("ok") and w.active(e) == path,
              "ambiguous or disconnected route must be refused")


def save(e, files):
    for path in files:
        select_doc(e, path)
        if any(d["dirty"] and d["id"] == e.document() for d in e.documents()):
            w.op(e, "save", path=str(path))
    w.saved(e)


def draw(e, command, points):
    cmd(e, command)
    for point in points:
        w.op(e, "input", kind="point", point=point, space="wcs")
    w.op(e, "input", kind="enter")


def routes(args, a, b):
    result = {}
    with w.launch(args, "links", b, a) as e:
        w.ready(e, a, b)
        ca = edge(e, a, "pipe_out")
        cb = edge(e, b, "pipe_in")
        jump(e, a, ca, b, cb)
        jump(e, b, cb, a, ca)
        w.op(e, "select", handles=[w.topology(e)["fittings"][0]["handle"]], clear=True)
        cmd(e, "PIDTRACE ALLTABS")
        result["trace_a"] = e.state()["selection"]
        select_doc(e, b)
        result["trace_b"] = e.state()["selection"]
        w.require(ca["handle"] in result["trace_a"] and cb["handle"] in result["trace_b"],
                  "missing bridge from valve")
        cmd(e, "COLORTHEME 0")
        cmd(e, "ZOOM E")
        w.capture(e, "peer")
        select_doc(e, a)
        cmd(e, "PIDPAIR " + ca["handle"] + " DISCONNECT")
        refused(e, a, "PIDCONNECTOR JUMP " + ca["handle"])
        w.require(not edge(e, a, "pipe_out").get("peer"), "disconnected")
        cmd(e, "UNDO")
        jump(e, a, ca, b, cb)
        for path, kind, x in ((a, "signal_out", 270), (b, "signal_in", 40)):
            select_doc(e, path)
            draw(e, "PIDPIPE signal", [[40, 210, 0], [270, 210, 0]])
            draw(e, "PIDCONNECTOR " + kind, [[x, 210, 0]])
        sa = edge(e, a, "signal_out")
        sb = edge(e, b, "signal_in")
        bid = e.document()
        refused(e, a, f"PIDPAIR {sa['handle']} {bid}:{cb['handle']}")
        w.require(not edge(e, a, "signal_out").get("peer"), "mixed binding")
        cmd(e, f"PIDPAIR {sa['handle']} {bid}:{sb['handle']}")
        jump(e, a, sa, b, sb)
        jump(e, b, sb, a, sa)
        result["tables"] = {}
        for path in (a, b):
            select_doc(e, path)
            result["tables"][path.name] = w.topology(e)
        save(e, (a, b))
    w.done(e)
    with w.launch(args, "reverse", a, b) as e:
        w.ready(e, a, b)
        for path in (a, b):
            select_doc(e, path)
            w.require(w.topology(e) == result["tables"][path.name], "cold topology")
        jump(e, a, sa, b, sb)
        jump(e, b, sb, a, sa)
        jump(e, a, ca, b, cb)
        cmd(e, "PIDPAIR " + sb["handle"] + " DISCONNECT")
        save(e, (a, b))
    w.done(e)
    with w.launch(args, "reconnect", b, a) as e:
        w.ready(e, a, b)
        refused(e, a, "PIDCONNECTOR JUMP " + sa["handle"])
        aid = e.document()
        select_doc(e, b)
        cmd(e, f"PIDPAIR {sb['handle']} {aid}:{sa['handle']}")
        jump(e, b, sb, a, sa)
        save(e, (a, b))
    w.done(e)
    with w.launch(args, "restored", a, b) as e:
        w.ready(e, a, b)
        jump(e, a, ca, b, cb)
        jump(e, b, sb, a, sa)
        w.capture(e, "restored")
        time.sleep(.9)
        w.require(not any(t["dirty"] for t in e.documents()), "jump changed drawing")
    w.done(e)
    return result


def remove(args, a, b):
    with w.launch(args, "remove", b, a) as e:
        w.ready(e, a, b)
        ca = edge(e, a, "pipe_out")
        cb = edge(e, b, "pipe_in")
        select_doc(e, a)
        original = w.topology(e)
        w.op(e, "select", handles=[ca["handle"]], clear=True)
        w.op(e, "entities_delete", handles=[ca["handle"]])
        deleted = w.topology(e)
        w.require(all(c["kind"] != "pipe_out" for c in deleted["connectors"]), "orphan")
        cmd(e, "UNDO")
        w.require(w.topology(e) == original, "undo failed")
        cmd(e, "REDO")
        w.require(w.topology(e) == deleted, "redo failed")
        save(e, (a, b))
    w.done(e)
    with w.launch(args, "deleted", a, b) as e:
        w.ready(e, a, b)
        refused(e, b, "PIDCONNECTOR JUMP " + cb["handle"])
        select_doc(e, a)
        w.require(w.topology(e) == deleted, "stale source")
        sa = edge(e, a, "signal_out")
        sb = edge(e, b, "signal_in")
        jump(e, a, sa, b, sb)
    w.done(e)


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "source", "palette", "out"):
        parser.add_argument("--" + name, type=w.checked, required=True)
    args = parser.parse_args()
    w.require(not args.out.exists() and not args.out.is_relative_to(args.source), "fresh output required")
    w.require(shutil.disk_usage(args.out.parent).free > 100 * 1024 ** 2, "space")
    w.require(len({w.checked(os.environ[v]).resolve() for v in ("TEMP", "TMP", "TMPDIR")}) == 1,
              "TEMP mismatch")
    originals = [w.checked(args.source / name) for name in ("A.dwg", "B.dwg", "reference.dxf")]
    before = [w.sha(f) for f in originals]
    args.out.mkdir()
    a, b = [args.out / f.name for f in originals[:2]]
    for src, dst in zip(originals, (a, b)):
        shutil.copyfile(src, dst)
    receipt = routes(args, a, b)
    remove(args, a, b)
    w.require([w.sha(f) for f in originals] == before, "original input changed")
    receipt.update(exe=w.sha(args.exe), source=before, clean_exits=6, physical_input=False)
    (args.out / "receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf8")
    print("PASS: both routes, cold disconnect and recovery, delete, undo, redo, six clean exits")


if __name__ == "__main__":
    main()
