"""#272 local regression against the application's stdin/stdout --serve API.

Run with PID272_SERVER pointing at an approved headless executable. Only
synthetic drawings are created. Keep the pytest temp root on the evidence drive.
"""
from contextlib import contextmanager
import json
import os
import subprocess

import pytest

from valve_inheritance import SIZE, compare_snapshots
from reuse_evidence import check_props, check_xml


SERVER = os.environ.get("PID272_SERVER")
pytestmark = pytest.mark.skipif(not SERVER, reason="requires local headless AutoPID")
AUTHOR = "PID_AUTHOR"
GRADE = "管道等级"


class Session:
    def __init__(self, process):
        self.process = process
        self.serial = 0
        assert self.read()["ready"]

    def read(self):
        line = self.process.stdout.readline()
        assert line, "headless application exited"
        return json.loads(line)

    def call(self, op, *, control=False, **fields):
        if control:
            state = self.call("state", protocol=1)
            self.serial += 1
            fields.update(protocol=1, document_id=state["document_id"], revision=state["revision"],
                          client_id="issue272", request_id=f"r{self.serial}")
        self.process.stdin.write(json.dumps(dict(op=op, **fields)) + "\n")
        self.process.stdin.flush()
        result = self.read()
        assert result["ok"], (op, result.get("code"), result.get("error"))
        return result.get("result") or result

    def draw(self, command, points):
        self.call("run", control=True, cmd=command)
        for point in points:
            self.call("input", control=True, kind="point", point=[*point, 0], space="wcs")
        self.call("input", control=True, kind="enter")

    def records(self):
        handles = [row["handle"] for row in self.call("query")["entities"]]
        items = self.call("xdata_get", control=True, handles=handles, app=AUTHOR)["items"]
        records = {}
        for item in items:
            data = item["xdata"].get(AUTHOR)
            if data:
                record = dict(entry.split("=", 1) for entry in data)
                record["props"] = json.loads(record.get("props") or "{}")
                records[item["handle"]] = record
        return records

    def put(self, handle, props, **meta):
        payload = json.dumps(props, ensure_ascii=False, separators=(",", ":"))
        self.call("xdata_set", control=True, handles=[handle], app=AUTHOR,
                  data=[{"code": 1000, "value": "props=" + payload}] +
                  [{"code": 1000, "value": k + "=" + v} for k, v in meta.items()])

    def edit(self, handle, value, key=SIZE):
        self.call("select", clear=True)
        self.call("select", control=True, handles=[handle])
        self.call("property", control=True, field="pid_props_" + key, value=value)


@contextmanager
def session(root):
    home = root / "user"
    home.mkdir(exist_ok=True)
    env = os.environ.copy()
    for key in ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME", "TEMP", "TMP", "TMPDIR"):
        env[key] = str(home)
    with (root / "server.log").open("ab") as log:
        with subprocess.Popen([SERVER, "--serve"], cwd=root, env=env, text=True, encoding="utf8",
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log) as process:
            try:
                yield Session(process)
            finally:
                process.stdin.close()
                try:
                    process.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    process.kill()
                    raise
                assert process.returncode == 0


def save(app, path):
    assert not path.exists()
    receipt = app.call("save", path=str(path))
    assert receipt["dropped_on_save"] == 0
    assert path.stat().st_size > 0


def chain(app):
    app.call("new")
    points = [(0, 0), (200, 0)]
    app.draw("PIDPIPE", points)
    line, = app.records()
    app.put(line, {SIZE: "DN50", GRADE: "A"})
    app.draw("PIDPIPE run", points)
    rows = app.records()
    run, = [h for h, row in rows.items() if row["type"] == "PIPE_RUN"]
    segment, = set(rows) - {line, run}
    return line, run, segment


def check_chain(rows, handles, sizes, grade, marked):
    line, run, segment = handles
    assert set(rows) == set(handles)
    for handle, expected in zip(handles, sizes, strict=True):
        props = rows[handle]["props"]
        assert props[SIZE] == expected
        assert props[GRADE] == grade
        assert (SIZE in props.get("__overrides", [])) == (marked and handle == run)


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
@pytest.mark.parametrize("value", ["DN80", "", "  "])
def test_override_against_parent(tmp_path, extension, value):
    path = tmp_path / ("conflict." + extension)
    with session(tmp_path) as app:
        handles = chain(app)
        line, run, _ = handles
        original = app.records()
        check_chain(original, handles, ["DN50"] * 3, "A", False)
        app.edit(run, value)
        edited = app.records()
        check_chain(edited, handles, ["DN50", value, value], "A", True)
        app.put(line, {SIZE: "DN150", GRADE: "B"})
        conflict = app.records()
        check_chain(conflict, handles, ["DN150", value, value], "B", True)
        for action, expected in [("undo", edited), ("undo", original),
                                 ("redo", edited), ("redo", conflict)]:
            app.call(action)
            assert app.records() == expected
        save(app, path)
        assert app.records() == conflict
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == conflict
        app.put(line, {SIZE: "DN200", GRADE: "C"})
        check_chain(app.records(), handles, ["DN200", value, value], "C", True)
        app.call("undo")
        assert app.records() == conflict


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
@pytest.mark.parametrize("kind", ["VALVE_GATE", "VALVE_GLOBE", "VALVE_BALL"])
def test_valve_records(tmp_path, extension, kind):
    # The built-in gate is the drawing control. Other families are synthetic
    # author records on separate lines, not qualified library symbols.
    path = tmp_path / ("valve." + extension)
    with session(tmp_path) as app:
        handles = chain(app)
        if kind == "VALVE_GATE":
            app.draw("PIDINSERT gate_valve", [(50, 45)])
        else:
            app.call("run", cmd="LINE 50,45 60,45")
        valve, = {item["handle"] for item in app.call("query")["entities"]} - set(handles)
        props = {SIZE: "DN50", "_source_reused": True, "_valve_kind": kind,
                 "_nominal_diameter": "DN50", "__overrides": [SIZE]}
        app.put(valve, props, type=kind, tag="V-272-A")
        initial = app.records()
        assert initial[valve]["type"] == kind
        assert initial[valve]["props"] == props
        app.edit(valve, "DN80")
        override = app.records()
        assert override[valve]["props"][SIZE] == "DN80"
        assert override[valve]["props"]["_source_reused"] is True
        app.edit(valve, "")
        clear = app.records()
        final = clear[valve]["props"]
        assert final[SIZE] == ""
        assert final["__overrides"] == [SIZE]
        assert final["_nominal_diameter"] == "DN50"
        assert compare_snapshots(dict(props, 公称直径=""), final) == []
        assert final["_source_reused"] is True
        for action, expected in [("undo", override), ("undo", initial),
                                 ("redo", override), ("redo", clear)]:
            app.call(action)
            assert app.records() == expected
        app.put(handles[0], {SIZE: "DN150"})
        conflict = app.records()
        assert conflict[valve] == clear[valve]
        save(app, path)
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == conflict
        app.edit(valve, "DN25")
        assert app.records()[valve]["props"][SIZE] == "DN25"
        app.call("undo")
        assert app.records() == conflict


def report(app, root, command, name):
    path = root / (name + ".json")
    assert not path.exists()
    before = app.records()
    if command == "PIDCHECK":
        app.call("run", control=True, cmd="PIDCHECK")
    app.call("run", control=True, cmd=f'{command} EXPORT "{path}"')
    assert app.records() == before
    return json.loads(path.read_text(encoding="utf-8-sig"))


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
def test_clear_bom_and_checks(tmp_path, extension):
    path = tmp_path / ("clear." + extension)
    with session(tmp_path) as app:
        line, run, segment = chain(app)
        app.edit(run, "")
        app.put(line, {SIZE: "DN150", GRADE: "B"})
        expected = app.records()
        checks = report(app, tmp_path, "PIDCHECK", "check-before")
        assert checks["ok"] and checks["summary"]["rules_run"] > 0
        before = report(app, tmp_path, "PIDBOM", "before")
        assert sorted(item["nominal_diameter"] for item in before["pipe_summary"]) == ["", "DN150"]
        save(app, path)
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == expected
        fresh = report(app, tmp_path, "PIDCHECK", "check-after")
        assert fresh["ok"] and fresh["summary"]["rules_run"] > 0
        after = report(app, tmp_path, "PIDBOM", "after")
        assert after["pipe_summary"] == before["pipe_summary"]
        assert app.records()[segment]["props"][SIZE] == ""


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
def test_loose_gate_without_mark(tmp_path, extension):
    path = tmp_path / ("gate." + extension)
    with session(tmp_path) as app:
        app.call("new")
        app.draw("PIDINSERT gate_valve", [(50, 45)])
        gate, = app.records()
        app.put(gate, {SIZE: "DN50"})
        initial = app.records()
        app.edit(gate, "")
        cleared = app.records()
        assert cleared[gate]["props"] == {SIZE: ""}
        app.call("undo")
        assert app.records() == initial
        app.call("redo")
        assert app.records() == cleared
        save(app, path)
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == cleared


def test_duplicate_gate_save_is_blocked(tmp_path):
    path = tmp_path / "duplicate.dxf"
    with session(tmp_path) as app:
        app.call("new")
        app.draw("PIDINSERT gate_valve", [(50, 45)])
        app.draw("PIDINSERT gate_valve", [(100, 45)])
        a, b = app.records()
        app.put(a, {SIZE: "DN50"})
        app.put(b, {SIZE: "", "__overrides": [SIZE]})
        unique = app.records()
        app.put(b, {}, tag=unique[a]["tag"])
        conflict = app.records()
        for h in (a, b):
            assert conflict[h]["props"] == unique[h]["props"]
        assert "duplicated" in {row["tag_status"] for row in conflict.values()}
        checks = report(app, tmp_path, "PIDCHECK", "check-duplicate")
        assert checks["ok"] and checks["summary"]["rules_run"] > 0
        with pytest.raises(AssertionError, match="TAG_DUPLICATED_BLOCKS_SAVE"):
            app.call("save", path=str(path))
        assert not path.exists()
        assert app.records() == conflict
        app.call("undo")
        assert app.records() == unique
        save(app, path)
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == unique


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
def test_explicit_child_write_is_not_inheritance(tmp_path, extension):
    path = tmp_path / ("explicit." + extension)
    with session(tmp_path) as app:
        handles = chain(app)
        line, run, _ = handles
        app.edit(run, "")
        app.put(line, {SIZE: "DN150"})
        protected = app.records()
        check_chain(protected, handles, ["DN150", "", ""], "A", True)
        app.put(run, {SIZE: "DN25"})
        direct = app.records()
        check_chain(direct, handles, ["DN150", "DN25", "DN25"], "A", True)
        app.call("undo")
        assert app.records() == protected
        app.call("redo")
        assert app.records() == direct
        save(app, path)
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == direct
        app.put(line, {SIZE: "DN200"})
        check_chain(app.records(), handles, ["DN200", "DN25", "DN25"], "A", True)


def connected_reports(app, root, phase):
    checks = report(app, root, "PIDCHECK", "check-" + phase)
    bom = report(app, root, "PIDBOM", "bom-" + phase)
    assert checks["ok"] and checks["summary"]["rules_run"] > 0 and bom["ok"]
    return {
        "rules": sorted((r["rule_id"], r["object"].get("tag") or "") for r in checks["results"]),
        "items": sorted((r["type_code"], r["tag"], r["spec"]) for r in bom["rows"]),
        "sizes": sorted(r["nominal_diameter"] for r in bom["pipe_summary"]),
    }


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
@pytest.mark.parametrize("symbol", ["gate_valve", "transmitter"])
def test_connected_fitting_conflicts(tmp_path, extension, symbol):
    """Exercise the actual PIDFITTING split, without assigning a native valve type."""
    path = tmp_path / (symbol + "." + extension)
    with session(tmp_path) as app:
        line, run, _ = chain(app)
        app.draw("PIDFITTING " + symbol, [(100, 0)])
        split = app.records()
        segments = {h for h, row in split.items() if row["type"] == "PIPE_SEGMENT"}
        assert len(segments) == 2
        fitting, = set(split) - segments - {line, run}
        assert all(split[h]["owner"] == run for h in segments)
        assert split[fitting]["owner"] == run
        assert split[fitting]["tag"]
        app.put(fitting, {SIZE: "DN50"})
        matched = app.records()
        baseline = connected_reports(app, tmp_path, "equal")
        app.edit(fitting, "DN25")
        reduced = app.records()
        assert reduced[fitting]["props"][SIZE] == "DN25"
        assert all(reduced[h] == matched[h] for h in matched if h != fitting)
        different = connected_reports(app, tmp_path, "different")
        app.edit(fitting, "")
        blank = app.records()
        assert blank[fitting]["props"][SIZE] == ""
        for action, expected in [("undo", reduced), ("undo", matched),
                                 ("redo", reduced), ("redo", blank)]:
            app.call(action)
            assert app.records() == expected
        app.edit(run, "DN80")
        app.put(line, {SIZE: "DN150", GRADE: "B"})
        conflict = app.records()
        assert conflict[fitting] == blank[fitting]
        assert SIZE in conflict[run]["props"]["__overrides"]
        assert all(conflict[h]["props"][SIZE] == "DN80" for h in segments | {run})
        saved = connected_reports(app, tmp_path, "cleared")
        assert saved["sizes"] == ["DN150", "DN80"]
        save(app, path)
        assert app.records() == conflict
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == conflict
        reopened = connected_reports(app, tmp_path, "reopened")
        assert reopened == saved
        app.edit(run, "DN100")
        updated = app.records()
        assert updated[fitting] == blank[fitting]
        assert all(updated[h]["props"][SIZE] == "DN100" for h in segments | {run})
        app.call("undo")
        assert app.records() == conflict
    code = "VALVE" if symbol == "gate_valve" else "FITTING"
    tag = split[fitting]["tag"]
    assert split[fitting]["type"] == code
    assert split[fitting]["topology"] == "fitting"
    assert SIZE not in split[fitting]["props"]
    assert baseline["sizes"] == different["sizes"] == ["DN50"]
    for stage in (baseline, different, saved):
        assert stage["items"].count((code, tag, "")) == 1
    assert not any(rule == "DR-106" for rule, _ in baseline["rules"] + saved["rules"])
    extra = [("DR-106", tag)] if code == "VALVE" else []
    assert different["rules"] == sorted(baseline["rules"] + extra)


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
def test_connected_warning_survives_reopen(tmp_path, extension):
    path = tmp_path / ("mismatch." + extension)
    with session(tmp_path) as app:
        line, run, _ = chain(app)
        app.draw("PIDFITTING gate_valve", [(100, 0)])
        valve, = [h for h, row in app.records().items() if row["type"] == "VALVE"]
        app.put(valve, {SIZE: "DN25", "__overrides": [SIZE]})
        expected = app.records()
        assert expected[valve]["owner"] == run
        assert expected[run]["props"][SIZE] == "DN50"
        alert = ("DR-106", expected[valve]["tag"])
        first = connected_reports(app, tmp_path, "conflict")
        assert first["rules"].count(alert) == 1
        save(app, path)
        assert app.records() == expected
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == expected
        assert connected_reports(app, tmp_path, "cold") == first
        app.put(line, {SIZE: "DN25"})
        aligned = app.records()
        assert aligned[valve] == expected[valve]
        assert aligned[run]["props"][SIZE] == "DN25"
        assert alert not in connected_reports(app, tmp_path, "aligned")["rules"]
        app.call("undo")
        assert app.records() == expected
        assert connected_reports(app, tmp_path, "restored") == first
        app.call("redo")
        assert app.records() == aligned


@pytest.mark.parametrize("target,endpoint", [("controller", 192), ("pump", 186), ("gap", 165)])
def test_signal_isolation(tmp_path, target, endpoint):
    """Only exercise built-in endpoint checks on synthetic geometry."""
    path = tmp_path / "signal.dxf"
    with session(tmp_path) as app:
        line, run, segment = chain(app)
        app.draw("PIDINSERT transmitter", [(50, 80)])
        tx, = set(app.records()) - {line, run, segment}
        app.put(tx, {}, tag="PT-272")
        symbol = "pump" if target == "pump" else "controller"
        app.draw("PIDINSERT " + symbol, [(200, 80)])
        peer, = set(app.records()) - {line, run, segment, tx}
        if symbol == "controller":
            app.put(peer, {}, tag="FIC-272")
        app.draw("PIDPIPE signal", [(58, 80), (endpoint, 80)])
        before = app.records()
        signal, = [h for h, row in before.items() if row["type"] == "SIGNAL_LINE"]
        assert before[signal]["topology"] == "signal_line"
        assert all(SIZE not in before[h]["props"] for h in (signal, tx, peer))
        app.put(line, {SIZE: "DN100", GRADE: "B"})
        expected = app.records()
        assert all(expected[h]["props"][SIZE] == "DN100" for h in (run, segment))
        assert all(expected[h] == before[h] for h in (signal, tx, peer))
        first = connected_reports(app, tmp_path, "signal")
        assert first["sizes"] == ["DN100"]
        save(app, path)
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == expected
        cold = connected_reports(app, tmp_path, "signal-cold")
        assert cold == first
        app.edit(run, "")
        after = app.records()
        assert after[segment]["props"][SIZE] == ""
        assert all(after[h] == before[h] for h in (signal, tx, peer))
        app.call("undo")
        assert app.records() == expected
    actual = [(code, tag) for code, tag in first["rules"] if code in {"DR-015", "DR-108"}]
    codes = {"controller": [], "pump": ["DR-015", "DR-108"], "gap": ["DR-015"]}
    assert actual == [(code, before[signal]["tag"]) for code in codes[target]]


def check_construction(path, tag, case, phase):
    result = subprocess.run([os.environ["PID272_READER"], str(path)], check=True,
                            capture_output=True, timeout=60, cwd=path.parent)
    path.with_suffix(".xml").write_bytes(result.stdout)
    check_xml(result.stdout, tag, case, phase)


@pytest.mark.skipif(not os.environ.get("PID272_READER"), reason="requires local XML test adapter")
@pytest.mark.parametrize("extension", ["dwg", "dxf"])
def test_reuse_publication(tmp_path, extension):
    """Require #271 fixed behavior. Historical R10 output is checked separately."""
    for name, flag in [("absent", None), ("false", False), ("string", "true"),
                       ("missing", True), ("cleared", True), ("true", True)]:
        with session(tmp_path) as app:
            app.call("new")
            app.draw("PIDINSERT gate_valve", [(40, 40)])
            handle, = app.records()
            props = {"_sppid_class": "PIDPipingComponent", "_variant_id": "PIDPipingComponent#11",
                     SIZE: "50 mm", GRADE: "A", "__overrides": [SIZE]}
            if name == "missing":
                del props[SIZE]
                del props["__overrides"]
            if name == "cleared":
                props[SIZE] = ""
                props["_nominal_diameter"] = "50 mm"
            if flag is not None:
                props["_source_reused"] = flag
            app.put(handle, props)
            tag = app.records()[handle]["tag"]
            assert tag
            for phase in ("before", "edit", "undo", "redo"):
                if phase == "edit":
                    app.edit(handle, "B", GRADE)
                elif phase != "before":
                    app.call(phase)
                row = app.records()[handle]
                assert row["tag"] == tag
                check_props(row["props"], name, phase)
                path = tmp_path / f"{name}-{phase}.{extension}"
                save(app, path)
                assert app.records()[handle] == row
                check_construction(path, tag, name, phase)


def check_nozzle(root, phase, pump_tag):
    data = json.loads((root / f"check-{phase}.json").read_bytes())
    issue, = [r for r in data["results"] if r["rule_id"] == "DR-008"]
    assert issue["object"]["owner"] == pump_tag
    assert issue["object"]["port"] == "out1"


@pytest.mark.parametrize("extension", ["dwg", "dxf"])
@pytest.mark.parametrize("start", [(200, 0), (100, 0), (200, 10)],
                         ids=["shared-end", "midpoint", "gap"])
def test_branch_and_nozzle_boundary(tmp_path, extension, start):
    """Synthetic pipe geometry cannot establish a project branch decision."""
    path = tmp_path / ("branch." + extension)
    with session(tmp_path) as app:
        app.call("new")
        # Separate the parent line from its runs. Overlap masks endpoint evidence.
        app.draw("PIDPIPE", [(0, -80), (200, -80)])
        line, = app.records()
        app.put(line, {SIZE: "DN50", GRADE: "A"})
        app.draw("PIDPIPE run", [(0, 0), (200, 0)])
        initial = app.records()
        main, = [h for h, r in initial.items() if r["type"] == "PIPE_RUN"]
        first, = [h for h, r in initial.items() if r["type"] == "PIPE_SEGMENT"]
        app.draw("PIDPIPE run", [start, (start[0], 100)])
        added = app.records()
        branch, = [h for h, r in added.items() if r["type"] == "PIPE_RUN" and h != main]
        second, = [h for h, r in added.items() if r["type"] == "PIPE_SEGMENT" and h != first]
        assert added[second]["owner"] == branch
        assert added[branch]["owner"] == line
        app.draw("PIDINSERT pump", [(start[0] + 14, 100)])
        pump, = set(app.records()) - set(added)
        before = app.records()
        assert before[pump]["ports"] == "in1,out1"
        equal = connected_reports(app, tmp_path, "same")
        assert not any(code == "DR-105" for code, _ in equal["rules"])
        app.edit(branch, "DN25")
        edited = app.records()
        assert edited[pump] == before[pump]
        assert edited[main] == before[main] and edited[first] == before[first]
        assert edited[branch]["props"]["__overrides"] == [SIZE]
        assert edited[second]["props"][SIZE] == "DN25"
        app.put(line, {SIZE: "DN150", GRADE: "B"})
        changed = app.records()
        assert changed[pump] == before[pump]
        assert all(changed[h]["props"][SIZE] == "DN150" for h in (line, main, first))
        assert all(changed[h]["props"][SIZE] == "DN25" for h in (branch, second))
        assert all(changed[h]["props"][GRADE] == "B" for h in (main, branch, first, second))
        mismatch = connected_reports(app, tmp_path, "different")
        assert mismatch["sizes"] == ["DN150", "DN25"]
        check_nozzle(tmp_path, "different", before[pump]["tag"])
        reducer_tags = [tag for code, tag in mismatch["rules"] if code == "DR-105"]
        expected_tags = sorted([before[main]["tag"], before[branch]["tag"]])
        assert reducer_tags == (expected_tags if start == (200, 0) else [])
        for action, expected in [("undo", edited), ("undo", before),
                                 ("redo", edited), ("redo", changed)]:
            app.call(action)
            assert app.records() == expected
        save(app, path)
    with session(tmp_path) as app:
        app.call("open", path=str(path))
        assert app.records() == changed
        assert connected_reports(app, tmp_path, "cold") == mismatch
        check_nozzle(tmp_path, "cold", before[pump]["tag"])
        app.edit(branch, "")
        cleared = app.records()
        assert all(cleared[h]["props"][SIZE] == "" for h in (branch, second))
        assert cleared[main] == changed[main] and cleared[pump] == before[pump]
        app.call("undo")
        assert app.records() == changed
