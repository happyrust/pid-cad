"""End-to-end command tests, private test homes and synthetic strokes only."""
import math
import os
from pathlib import Path
import sys

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "docs/handoff/issue-194"))
from auto194 import Driver, helper
from verify194 import exact, inspect, save, fresh, check

EXE = os.getenv("QA194_EXE")
READER = os.getenv("QA194_READER")
pytestmark = pytest.mark.skipif(not EXE or not READER, reason="supply QA194_EXE and QA194_READER")
CASES = (("G2", 0, '2"'), ("G2", 270, '3/4"'), ("G1", 0, '1/2"'),
         ("G1", 180, '1/2"'), ("G1", 270, '3/4"'))


def profile(family, angle, nominal):
    lib = exact(helper(name=f"{family.lower()}_{angle}"), angle=angle, nominal=nominal)
    lib["inline_mm"][0]["family"] = family
    return lib


def test_history_and_repeated_insertion(tmp_path):
    with Driver(EXE, exact(helper()), tmp_path) as d:
        d.host()
        before = d.top()
        assert d.draw("PALETTE valve/helper_b", (65, 30))["ok"]
        first = d.top()
        assert len(first["fittings"]) == 1
        assert d.draw("PIDINSERT helper_b", (25, 30))["ok"]
        second = d.top()
        assert len(second["fittings"]) == 2
        for command, expected in (("UNDO", first), ("UNDO", before),
                                  ("REDO", first), ("REDO", second)):
            assert d.run(command)["ok"]
            assert d.top() == expected
        p = tmp_path / "history.dwg"
        save(d, p)
    check(inspect(READER, p), helper(), (65, 25))


@pytest.mark.parametrize("family,angle,nominal", CASES)
@pytest.mark.parametrize("reverse", (False, True))
@pytest.mark.parametrize("ext", ("dwg", "dxf"))
def test_oriented_join(tmp_path, family, angle, nominal, reverse, ext):
    lib = profile(family, angle, nominal)
    name = lib["categories"][0]["symbols"][0]["id"]
    host = [(40, 0), (40, 100)] if angle == 270 else [(0, 30), (100, 30)]
    if reverse:
        host.reverse()
    a, b = (tmp_path / f"{stem}.{ext}" for stem in ("initial", "resaved"))
    with Driver(EXE, lib, tmp_path) as d:
        d.host(*host, nps=nominal)
        result = d.draw("PALETTE valve/" + name, (40, 30))
        assert result["ok"] and result["result"]["added"] == 2, result
        top = d.top()
        save(d, a)
    data = inspect(READER, a)
    assert data["table"] == top and data["units"] == 4
    run, = top["pipe_runs"]
    fit, = top["fittings"]
    rec = data["records"][fit["handle"]]
    assert rec["owner"] == run["handle"] and fit["run_tag"] == run["tag"]
    assert rec["ports"] == "连接点1,连接点2"
    assert rec["props"]["公称直径"] == run["props"]["公称直径"] == nominal
    geom = rec["geometry"]
    assert geom["angle"] % math.tau == pytest.approx(math.radians(angle), abs=1e-8)
    if angle == 180 and ext == "dxf":
        import ezdxf
        ref, = ezdxf.readfile(a).modelspace().query("INSERT")
        assert ref.dxf.rotation == pytest.approx(180)
        text = ref.get_attrib("PID_TAG")
        assert text.dxf.rotation == pytest.approx(0)
        assert text.dxf.insert.y > geom["at"][1]
    if angle == 180:
        label, = geom["labels"]
        assert label["value"] == rec["tag"]
        assert label["angle"] == pytest.approx(0)
        assert label["at"][1] > geom["at"][1]
    assert geom["scale"] == [1, 1]
    assert geom["block"] == "PID_SYM_valve_" + name
    expected = {0: [(39, 30), (44, 30)], 180: [(41, 30), (36, 30)],
                270: [(40, 31), (40, 26)]}[angle]
    assert len(set(fit["ports"].values())) == len(top["pipe_segments"]) == 2
    assert set(run["segments"]) == set(fit["ports"].values())
    for idx, xy in enumerate(expected):
        port = f"连接点{idx + 1}"
        handle = fit["ports"][port]
        assert geom["ports"][idx] == pytest.approx(xy, abs=1e-8)
        seg, = (s for s in top["pipe_segments"] if s["handle"] == handle)
        assert seg["run_tag"] == run["tag"]
        first = (idx == 0) ^ reverse ^ (angle != 0)
        end, point = ("end", "to") if first else ("start", "from")
        assert seg[end]["point"] == pytest.approx(xy, abs=1e-8)
        assert seg[end]["peer"] == fit["handle"] + ":" + port
        row = data["records"][handle]
        assert row["owner"] == run["handle"] and row["props"]["公称直径"] == nominal
        assert row["geometry"][point] == pytest.approx((*xy, 0), abs=1e-8)
    with Driver(EXE, lib, tmp_path) as d:
        fresh(d, a)
        assert d.top() == top
        save(d, b)
    assert inspect(READER, b) == data


@pytest.mark.parametrize("family,angle,nps", [("G1", 90, '1/2"'), ("G2", 180, '2"'),
                                            ("G2", 0, '1/2"'), ("G1", 270, '2"')])
def test_outside_evidence(tmp_path, family, angle, nps):
    lib = profile(family, angle, nps)
    with Driver(EXE, lib, tmp_path) as d:
        d.host(nps=nps)
        t = d.top()
        r = d.q("start", cmd=f"PIDFITTING {family.lower()}_{angle}")
        if r["ok"]:
            d.q("input", kind="point", point=[40, 30, 0], space="wcs")
            r = d.q("input", kind="enter")
        assert not r["ok"] and d.top() == t


@pytest.mark.parametrize("problem", ["wrong-order", "wrong-run", "missing-link", "coincident"])
def test_corrupt_far_side_is_refused_without_mutation(tmp_path, problem):
    """Alter the drawing, never the product result, to make a controlled invalid input."""
    import ezdxf
    import json
    lib = exact(helper())
    before = tmp_path / "before.dxf"
    control = tmp_path / "control.dxf"
    with Driver(EXE, lib, tmp_path) as d:
        d.host()
        assert d.draw("PIDFITTING helper_b", (40, 30))["ok"]
        save(d, before)
    cad = ezdxf.readfile(before)
    rec, = [r for r in cad.objects.query("XRECORD")
            if any(t.value == "key=PID_AUTHOR_TOPOLOGY" for t in r.tags)]
    topology = json.loads("".join(tag.value for tag in rec.tags[2:]))
    fit, = topology["fittings"]
    keys = list(fit["ports"])
    first = next(s for s in topology["pipe_segments"] if s["handle"] == fit["ports"][keys[0]])
    if problem == "wrong-order":
        fit["ports"][keys[0]], fit["ports"][keys[1]] = fit["ports"][keys[1]], fit["ports"][keys[0]]
    elif problem == "wrong-run":
        fit["run_tag"] = "MISMATCH"
    elif problem == "coincident":
        first["end"]["point"] = [44, 30]
        cad.entitydb[first["handle"]].dxf.end = (44, 30, 0)
    else:
        first["end"]["peer"] = None
    body = json.dumps(topology, ensure_ascii=False, separators=(",", ":"))
    code = rec.tags[2].code
    rec.reset([(t.code, t.value) for t in rec.tags[:2]]
              + [(code, body)])
    cad.saveas(control)
    assert inspect(READER, control)["table"] == topology
    with Driver(EXE, lib, tmp_path) as d:
        fresh(d, control)
        start = d.top()
        assert start == topology
        assert not d.draw("PIDFITTING helper_b", (75, 30))["ok"]
        assert d.top() == start


@pytest.mark.parametrize("angle,nps", [(180, '1/2"'), (270, '3/4"')])
def test_two_rotated_fittings_on_zero_axis(tmp_path, angle, nps):
    lib = profile("G1", angle, nps)
    def pt(t):
        return (0, t) if angle == 270 else (t, 0)
    with Driver(EXE, lib, tmp_path) as d:
        d.host(pt(10), pt(120), nps=nps)
        for position in (40, 75):
            result = d.draw(f"PIDFITTING g1_{angle}", pt(position))
            assert result["ok"], result
        top = d.top()
        assert len(top["fittings"]) == 2 and len(top["pipe_segments"]) == 3
        for seg in top["pipe_segments"]:
            for end in ("start", "end"):
                assert seg[end]["point"][int(angle == 180)] == 0


@pytest.mark.parametrize("ext", ["dwg", "dxf"])
def test_synthetic_reviewed_style_and_damage(tmp_path, ext):
    import copy
    import json
    from native import build
    from readback import check as verify_drawing
    from test_native import inputs

    # Test-only stand-in for the private receipt, never exported as a usable library.
    report, views, decisions = inputs()
    report["archive_sha256"] = decisions["archive_sha256"] = "87459747a657" + "0" * 52
    lib = build(report, views, json.dumps(decisions).encode())
    a, b = (tmp_path / f"{stem}.{ext}" for stem in ("first", "resaved"))
    with Driver(EXE, lib, tmp_path) as d:
        d.host(nps='1/2"')
        assert d.draw("PALETTE valve/globe_g1_180", (40, 30))["ok"]
        save(d, a)
    with Driver(EXE, lib, tmp_path) as d:
        fresh(d, a)
        save(d, b)
        assert d.draw("PIDFITTING globe_g1_180", (75, 30))["ok"]
    original = inspect(READER, a)
    assert original == inspect(READER, b)
    with pytest.raises(ValueError, match="expected G2-0"):
        verify_drawing(original, lib, 1e-8)
    receipt = verify_drawing(original, lib, 1e-8, "G1-180")
    assert receipt["angle"] == 180 and receipt["family"] == "G1"
    if ext == "dwg":
        import subprocess
        from native import encode
        palette = tmp_path / "reviewed.json"
        palette.write_bytes(encode(lib))
        cmd = [sys.executable, "-B", Path(__file__).with_name("readback.py"),
               "--reader", READER, "--library", palette, "--tolerance-mm", "1e-8", a, b]
        def run(*args):
            return subprocess.run([*cmd, *args], capture_output=True, text=True, timeout=30)
        wrong = run()
        assert wrong.returncode == 2 and "expected G2-0" in wrong.stderr
        good = run("--expect", "G1-180")
        assert good.returncode == 0
        output = json.loads(good.stdout)
        assert output["expected"] == "G1-180" and output["readback"]
        assert not output["gui_verified"] and not output["source_checked"]
        assert run("--expect", "G1-180", "--archive", a).returncode == 2
    for other in ("G1-0", "G1-270", "G2-270"):
        with pytest.raises(ValueError, match="expected"):
            verify_drawing(original, lib, 1e-8, other)
    for problem in ("extra-valve", "wrong-size", "wrong-line", "extra-connector", "wrong-host"):
        bad = copy.deepcopy(original)
        if problem == "extra-valve":
            bad["records"]["FFFF"] = bad["records"][receipt["handle"]]
        elif problem == "wrong-size":
            bad["records"][receipt["run"]]["props"]["公称直径"] = '2"'
        elif problem == "wrong-line":
            bad["records"][receipt["line"]]["role"] = "pipe_run"
        elif problem == "extra-connector":
            bad["table"]["connectors"].append({"handle": "FFFF"})
        else:
            bad["records"][receipt["run"]]["owner"] = "FFFF"
        with pytest.raises(ValueError):
            verify_drawing(bad, lib, 1e-8, "G1-180")
    for field, replacement in (("rgb", [0, 0, 0]), ("width", 25), ("type", "dashed"),
                               ("from", [-1.2, 0])):
        bad = copy.deepcopy(original)
        next(iter(bad["strokes"].values()))[0][field] = replacement
        with pytest.raises(ValueError, match="stroke"):
            verify_drawing(bad, lib, 1e-8, "G1-180")
    bad = copy.deepcopy(original)
    bad["records"][receipt["handle"]]["ports"] = "P2,P1"
    with pytest.raises(ValueError, match="port order"):
        verify_drawing(bad, lib, 1e-8, "G1-180")
    lib["inline_mm"][0]["strokes"][0]["width"] = 25
    with Driver(EXE, lib, tmp_path) as d:
        d.host(nps='1/2"')
        assert not d.q("start", cmd="PIDFITTING globe_g1_180")["ok"]
        assert not d.top()["fittings"]
        assert d.draw("PIDFITTING gate_valve", (40, 30))["ok"]


@pytest.mark.parametrize("family,angle,nps", [case for case in CASES if case[:2] != ("G1", 180)])
def test_reviewed_readback_other_variants(tmp_path, family, angle, nps):
    """Exercise production validation with an invented eight-stroke test outline."""
    import copy
    import json
    from catalog import GLOBE, LABELS, digest
    from native import build
    from readback import check as verify_drawing
    from test_native import inputs

    report, views, decisions = inputs()
    path = next(p for p, key in GLOBE.items() if key == family)
    report["archive_sha256"] = decisions["archive_sha256"] = "87459747a657" + "0" * 52
    report["rows"][0].update(path=path, family=family)
    d = decisions["decisions"][0]
    d.update(path=path, family=family, label=LABELS[family], angle_deg=angle,
             nominal=nps, span_mm=8.89)
    d["ports"][1]["at_mm"] = [9.89, 0]
    view = views["G1"]
    vertices = [(1, 0), (2, 1), (5, 2), (8, 1), (9.89, 0), (8, -1), (5, -2), (2, -1), (1, 0)]
    strokes = []
    for start, end in zip(vertices, vertices[1:]):
        item = copy.deepcopy(view["displayed"][0])
        item["primitive"]["Line"] = {k: [v / 1000 for v in xy]
                                     for k, xy in [("start", start), ("end", end)]}
        strokes.append(item)
    view["displayed"] = strokes
    d["view_sha256"] = digest(json.dumps(strokes, sort_keys=True, separators=(",", ":")).encode())
    lib = build(report, {family: view}, json.dumps(decisions).encode())
    first, after = tmp_path / "first.dwg", tmp_path / "resaved.dwg"
    with Driver(EXE, lib, tmp_path) as app:
        if angle == 270:
            app.host((40, 0), (40, 100), nps=nps)
        else:
            app.host(nps=nps)
        assert app.draw(f"PALETTE valve/globe_{family.lower()}_{angle}", (40, 30))["ok"]
        save(app, first)
    with Driver(EXE, lib, tmp_path) as app:
        fresh(app, first)
        save(app, after)
    data = inspect(READER, first)
    assert data == inspect(READER, after)
    variant = f"{family}-{angle}"
    receipt = verify_drawing(data, lib, 1e-8, variant)
    assert (receipt["family"], receipt["angle"], receipt["nominal"]) == (family, angle, nps)
    if variant == "G2-0":
        assert verify_drawing(data, lib, 1e-8) == receipt
    else:
        with pytest.raises(ValueError, match="expected G2-0"):
            verify_drawing(data, lib, 1e-8)
