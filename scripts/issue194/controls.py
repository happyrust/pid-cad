"""Run destructive-input controls on disposable copies of a verified native pilot."""

import argparse
from copy import deepcopy
import json
from pathlib import Path

import ezdxf

from native import build, inspect_sources, check_palette, encode
from readback import check
from window import Driver, inspect, save, sha, REPO
from verify194 import fresh
from run_paths import check_run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("archive", "source-reader", "evidence", "library", "exe", "reader", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    root = args.out.resolve()
    check_run(parser, root, REPO)
    if not __debug__ or root.is_relative_to(REPO) or root.exists():
        parser.error("enable assertions and choose a fresh private directory outside the checkout")
    exe, reader = args.exe.resolve(), args.reader.resolve()
    inv, views = inspect_sources(args.archive, args.source_reader)
    lib = build(inv, views, args.evidence.read_bytes())
    check_palette(args.library, lib)
    root.mkdir(parents=True)
    native = lib["categories"][0]["symbols"][0]
    assert native["id"] == "globe_g2_0"
    controls = {}
    with Driver(exe, lib, root) as app:
        app.host()
        assert app.draw("PALETTE valve/globe_g2_0", (40, 30))["ok"]
        save(app, root / "original.dxf")
        save(app, root / "original.dwg")
    good = inspect(reader, root / "original.dxf")
    check(good, lib, 1e-7)
    check(inspect(reader, root / "original.dwg"), lib, 1e-7)
    for problem in ("wrong-order", "wrong-run", "missing-link", "coincident", "bad-diameter"):
        cad = ezdxf.readfile(root / "original.dxf")
        (rec,) = [
            r
            for r in cad.objects.query("XRECORD")
            if any(t.value == "key=PID_AUTHOR_TOPOLOGY" for t in r.tags)
        ]
        top = json.loads("".join(tag.value for tag in rec.tags[2:]))
        (fit,) = top["fittings"]
        p1, p2 = [x["name"] for x in native["ports"]]
        e1 = next(s for s in top["pipe_segments"] if s["handle"] == fit["ports"][p1])
        if problem == "wrong-order":
            fit["ports"][p1], fit["ports"][p2] = fit["ports"][p2], fit["ports"][p1]
        if problem == "wrong-run":
            fit["run_tag"] = "wrong"
        if problem == "missing-link":
            e1["end"]["peer"] = None
        if problem == "coincident":
            e1["end"]["point"] = [44.445, 30.0]
            cad.entitydb[e1["handle"]].dxf.end = (44.445, 30.0, 0.0)
        if problem == "bad-diameter":
            top["pipe_runs"][0]["props"]["公称直径"] = '3"'
        payload = json.dumps(top, ensure_ascii=False, separators=(",", ":"))
        rec.reset([(tag.code, tag.value) for tag in rec.tags[:2]] + [(rec.tags[2].code, payload)])
        path = root / (problem + ".dxf")
        cad.saveas(path)
        prior = sha(path)
        data = inspect(reader, path)
        assert data["table"] == top
        try:
            check(data, lib, 1e-7)
        except (ValueError, KeyError):
            pass
        else:
            raise AssertionError("readback accepted " + problem)
        with Driver(exe, lib, root) as app:
            fresh(app, path)
            before = app.top()
            assert before == top
            res = app.draw("PIDFITTING globe_g2_0", (73, 30))
            assert not res["ok"] and app.top() == before, problem
            save(app, root / (problem + "-after.dxf"))
        assert sha(path) == prior and inspect(reader, root / (problem + "-after.dxf")) == data, problem
        controls[problem] = dict(rejected=True, unchanged=True, input=prior)
        print("ok", problem, flush=True)
    for name, kw in [
        ("wrong-angle", dict(start=(40, 0), end=(40, 100))),
        ("wrong-units", dict(units=6)),
        ("wrong-size", dict(nps='1/2"')),
    ]:
        with Driver(exe, lib, root) as app:
            app.host(**kw)
            before = app.top()
            result = app.draw("PIDFITTING globe_g2_0", (40, 30))
            assert not result["ok"] and app.top() == before, name
        controls[name] = dict(rejected=True, unchanged=True)
        print("ok", name, flush=True)
    corrupt = deepcopy(lib)
    corrupt["categories"][0]["symbols"][0]["ports"].reverse()
    with Driver(exe, corrupt, root) as app:
        app.host()
        before = app.top()
        assert not app.q("start", cmd="PIDFITTING globe_g2_0")["ok"] and app.top() == before
        assert app.draw("PIDFITTING gate_valve", (40, 30))["ok"]
        controls["fallback"] = dict(rejected=True, old_library_usable=True)
    (root / "controls.json").write_bytes(encode(controls))
    print("controlled refusals", len(controls))


if __name__ == "__main__":
    main()
