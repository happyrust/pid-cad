"""Exercise the generated three-sheet rebind and per-object exception fixtures."""
import argparse
import json
import os
import shutil
from pathlib import Path

from PIL import ImageChops, ImageStat
import replay_e01 as w
import replay_routes as r


def rebind(args, a, b, c):
    with w.launch(args, "first", a, b, c) as e:
        w.ready(e, a, b, c)
        ca = r.edge(e, a, "pipe_out")
        cb = r.edge(e, b, "pipe_in")
        cc = r.edge(e, c, "pipe_in")
        cid = e.document()
        r.jump(e, a, ca, b, cb)
        r.select_doc(e, a)
        r.cmd(e, f"PIDPAIR {ca['handle']} {cid}:{cc['handle']}")
        r.jump(e, a, ca, c, cc)
        r.refused(e, b, "PIDCONNECTOR JUMP " + cb["handle"])
        r.select_doc(e, a)
        r.cmd(e, "UNDO")
        r.jump(e, a, ca, b, cb)
        r.refused(e, c, "PIDCONNECTOR JUMP " + cc["handle"])
        r.select_doc(e, a)
        r.cmd(e, "REDO")
        r.jump(e, a, ca, c, cc)
        r.save(e, (a, b, c))
    w.done(e)
    with w.launch(args, "second", c, b, a) as e:
        w.ready(e, a, b, c)
        r.jump(e, a, ca, c, cc)
        r.jump(e, c, cc, a, ca)
        r.refused(e, b, "PIDCONNECTOR JUMP " + cb["handle"])
        w.capture(e, "restored")
        w.require(not any(t["dirty"] for t in e.documents()), "navigation changed a drawing")
    w.done(e)


def compare(args, path):
    with w.launch(args, path.stem, path) as e:
        w.ready(e, path)
        r.cmd(e, "ZOOM E")
        status, data = e.call("GET", "/entities")
        w.require(status == 200, "could not read document")
        handles = [entry["handle"] for entry in data["entities"] if entry["type"] == "Block Reference"]
        w.require(len(handles) == 2, "expected two symbol references")
        objects = {}
        for handle in handles:
            rc, reply = e.op("xdata_get", {"handles": [handle], "app": "PID_AUTHOR"})
            w.require(rc == 200 and reply.get("ok"), "could not read author data")
            record, = reply["items"]
            w.require(record["handle"] == handle, "author handle differs")
            fields = dict(value.split("=", 1) for value in record["xdata"]["PID_AUTHOR"])
            fields["props"] = json.loads(fields["props"])
            w.require(fields["ports"] == "P1,P2" and fields["type"] == "VALVE", "wrong class or ports")
            status, body = e.call("GET", "/entities/" + handle)
            w.require(status == 200, "could not read reference")
            entity, = body["entities"]
            w.require(entity["handle"] == handle and entity["attributes"]["PID_TAG"] == fields["tag"],
                      "instance and visible tag differ")
            objects[handle] = dict(author=fields, position=entity["position"], block=entity["block"],
                                   attributes=entity["attributes"])
        image = w.capture(e, path.stem)
        r.save(e, (path,))
    w.done(e)
    return objects, image


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "source", "palette", "out"):
        parser.add_argument("--" + name, type=w.checked, required=True)
    args = parser.parse_args()
    w.require(not args.out.exists() and not args.out.is_relative_to(args.source), "fresh output required")
    w.require(shutil.disk_usage(args.out.parent).free > 100 * 1024 ** 2, "space")
    w.require(len({w.checked(os.environ[v]).resolve() for v in ("TEMP", "TMP", "TMPDIR")}) == 1,
              "TEMP mismatch")
    bases = ["A.dwg", "B.dwg", "C.dwg", "before.dwg", "after.dwg"]
    sources = [w.checked(args.source / p) for p in bases]
    originals = [w.sha(p) for p in sources]
    args.out.mkdir()
    copies = [args.out / p for p in bases]
    for src, dst in zip(sources, copies):
        shutil.copyfile(src, dst)
    rebind(args, *copies[:3])
    before, old = compare(args, copies[3])
    after, new = compare(args, copies[4])
    w.require(before == after, "updating a symbol altered instance data")
    insulation = {obj["author"]["tag"]: obj["author"]["props"]["绝热等级"] for obj in after.values()}
    w.require(insulation == {"V-1001": "保温", "V-1002": "不保温"}, "insulation exception was lost")
    w.require(old.size == new.size, "window size changed")
    width, height = old.size
    bounds = (int(width * .24), int(height * .29), int(width * .72), int(height * .76))
    delta = ImageStat.Stat(ImageChops.difference(old.crop(bounds), new.crop(bounds))).sum
    w.require(sum(delta) > 0, "no change in the canvas")
    w.require([w.sha(f) for f in sources] == originals, "input changed")
    receipt = dict(exe=w.sha(args.exe), source=originals, attributes=after, change=delta,
                   clean_exits=4, physical_input=False)
    (args.out / "receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf8")
    print("PASS: three-sheet rebind, cold reopen, exception identity and appearance, four clean exits")


if __name__ == "__main__":
    main()
