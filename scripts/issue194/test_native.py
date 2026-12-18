"""Verify source gating on entirely invented, non-native data."""
import json

import pytest

from catalog import GLOBE, digest
from native import build, fingerprint


def inputs():
    source = "a" * 64
    symbol = "b" * 64
    path = next(p for p, key in GLOBE.items() if key == "G1")
    report = dict(archive_sha256=source, summary={"target_archive": True},
                  rows=[dict(family="G1", sha256=symbol, path=path)])
    strokes = [dict(sheet_ref=6, style=dict(width_mm=0.13, rgb=[12, 34, 56]),
                    primitive={"Line": {"start": [0.001, 0.0], "end": [0.006, 0.0]}})]
    view = dict(complete=True, displayed=strokes, unit="m")
    decision = dict(path=path, family="G1", label="截止阀一型", category="阀门", unit="mm",
                    symbol_sha256=symbol, sheet=6, span_mm=5, origin_mm=[2, 0],
                    ports=[dict(name=f"P{i}", number=i, kind="equal", at_mm=[x, 0])
                           for i, x in enumerate((1, 6), 1)],
                    angle_deg=180, nominal='1/2"', evidence="synthetic-test",
                    view_sha256=digest(json.dumps(strokes, sort_keys=True, separators=(",", ":")).encode()))
    review = dict(archive_sha256=source, decisions=[decision])
    return report, {"G1": view}, review


def test_binding_retains_local_coordinates_and_style():
    report, views, review = inputs()
    candidate = build(report, views, json.dumps(review).encode())
    item, = candidate["categories"][0]["symbols"]
    spec, = candidate["inline_mm"]
    assert item["geometry"] == [{"kind": "line", "from": [-1, 0], "to": [4, 0]}]
    assert [v["at"] for v in item["ports"]] == [[-1, 0], [4, 0]]
    assert all(v["direction"] == "unknown" for v in item["ports"])
    assert spec["angle_deg"] == 180 and spec["nominal"] == '1/2"'
    assert spec["strokes"] == [{"width": 13, "rgb": [12, 34, 56]}]
    signature = spec["source"]["definition_sha256"]
    assert signature == fingerprint(spec, item)
    item["ports"].reverse()
    assert signature != fingerprint(spec, item)


@pytest.mark.parametrize("problem", [
    "wrong-library", "wrong-hash", "wrong-sheet", "wrong-view", "partial", "wrong-nps",
    "wrong-size", "wrong-units", "inferred-flow", "zero-span", "ports-reversed",
    "unsupported-pen", "wrong-symbol", "no-evidence", "off-axis", "unsupported-curve", "duplicate",
    "boolean-port", "zero-offset", "bad-origin", "missing-ports",
])
def test_unknown_source_or_capability_never_makes_a_palette(problem):
    report, views, review = inputs()
    decision = review["decisions"][0]
    view = views["G1"]
    if problem == "boolean-port":
        decision["ports"][0]["number"] = True
    elif problem == "zero-offset":
        decision["ports"][0]["at_mm"][0] = 1.9999999999
        decision["span_mm"] = 4.0000000001
    elif problem == "bad-origin":
        decision["origin_mm"] = {"x": 2, "y": 0}
    elif problem == "missing-ports":
        decision["ports"] = None
    elif problem == "wrong-library":
        report["summary"]["target_archive"] = False
    elif problem == "wrong-hash":
        review["archive_sha256"] = "x"
    elif problem == "wrong-sheet":
        decision["sheet"] = 4
    elif problem == "wrong-view":
        decision["view_sha256"] = "y"
    elif problem == "partial":
        view["complete"] = False
    elif problem == "wrong-nps":
        decision["nominal"] = '2"'
    elif problem == "wrong-size":
        decision["span_mm"] = 9
    elif problem == "wrong-units":
        decision["unit"] = "m"
    elif problem == "inferred-flow":
        decision["flow"] = "out"
    elif problem == "zero-span":
        decision["ports"][0]["at_mm"] = [6, 0]
    elif problem == "ports-reversed":
        decision["ports"].reverse()
    elif problem == "wrong-symbol":
        decision["symbol_sha256"] = "other"
    elif problem == "no-evidence":
        decision["evidence"] = ""
    elif problem == "off-axis":
        decision["ports"][0]["at_mm"] = [1, 1]
    elif problem == "duplicate":
        review["decisions"].append(decision)
    else:
        shape = view["displayed"][0]
        if problem == "unsupported-pen":
            shape["style"]["width_mm"] = 0.01
        else:
            shape["primitive"] = {"Circle": {}}
        decision["view_sha256"] = digest(json.dumps(view["displayed"], sort_keys=True, separators=(",", ":")).encode())
    with pytest.raises(ValueError):
        build(report, views, json.dumps(review).encode())


@pytest.mark.parametrize("newline", ["\n", "\r\n"])
def test_recheck_before_launch_is_local_and_refuses_drift(monkeypatch, tmp_path, newline):
    import os
    import subprocess
    from native import checked_launch

    report, views, review = inputs()
    palette = build(report, views, json.dumps(review).encode())
    path = tmp_path / "palette.json"
    exe = tmp_path / "autopid.exe"
    exe.touch()
    calls = []
    monkeypatch.setenv("OCS_PID_SYMBOLS", "unchanged")
    def launch(cmd, **opts):
        calls.append((cmd, opts))
        return subprocess.CompletedProcess(cmd, 0)
    monkeypatch.setattr(subprocess, "run", launch)
    with pytest.raises(FileNotFoundError):
        checked_launch(exe, path, palette)
    path.write_text(json.dumps(palette, ensure_ascii=False, indent=2), encoding="utf8", newline=newline)
    review["decisions"][0]["evidence"] = "revised"
    modified = build(report, views, json.dumps(review).encode())
    with pytest.raises(ValueError, match="differs"):
        checked_launch(exe, path, modified)
    assert not calls
    assert checked_launch(exe, path, palette) == 0
    assert calls[0][0] == [str(exe.resolve()), "--new-instance"]
    assert calls[0][1]["env"]["OCS_PID_SYMBOLS"] == str(path.resolve())
    assert os.environ["OCS_PID_SYMBOLS"] == "unchanged"
    path.write_text("{}", encoding="utf8")
    with pytest.raises(ValueError):
        checked_launch(exe, path, palette)
    assert len(calls) == 1
