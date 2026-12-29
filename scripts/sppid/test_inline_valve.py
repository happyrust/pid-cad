"""One isolated inline valve. Expected geometry comes from the source, not the XML."""
import copy
import hashlib
import json
from pathlib import Path
import struct
import sys

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pid_candidate as candidate


def sample():
    data = candidate.ET.fromstring("""
    <Root DocName="trial">
      <PIDPipingComponent><IObject UID="valve" Name="V-7"/>
        <IPipingComponent PipModelCode="Ball valve"/>
        <IPipeCrossSectionItem NominalDiameter="4 in"/></PIDPipingComponent>
      <PIDPipingPort><IObject UID="x" Name="1"/></PIDPipingPort>
      <PIDPipingPort><IObject UID="y" Name="2"/></PIDPipingPort>
      <PIDPipingConnector><IObject UID="lo"/></PIDPipingConnector>
      <PIDPipingConnector><IObject UID="hi"/></PIDPipingConnector>
      <Rel><IRel UID1="x" UID2="valve" DefUID="PipingPortComposition"/></Rel>
      <Rel><IRel UID1="y" UID2="valve" DefUID="PipingPortComposition"/></Rel>
      <Rel><IRel UID1="x" UID2="lo" DefUID="PipingEnd2Conn"/></Rel>
      <Rel><IRel UID1="y" UID2="hi" DefUID="PipingEnd1Conn"/></Rel>
    </Root>""")
    links = {71: ("r1", "valve"), 72: ("r2", "lo"), 73: ("r3", "hi")}
    expected = dict(drawing="trial", tag="V-7", model="Ball valve", diameter="4 in",
                    segments_mm=[[[20, 0], [20, 18]], [[20, 22], [20, 40]]],
                    ports={"1": [0, "PipingEnd2Conn"], "2": [1, "PipingEnd1Conn"]})
    geometry = {72: [(20., 0.), (20., 18.)], 73: [(20., 22.), (20., 40.)]}
    return data, links, geometry, expected


def test_exact_source_rejects_phantom_runs_and_exchanged_ends():
    data, links, geom, expected = sample()
    check = candidate.check_inline_valve
    assert check(data, links, geom, expected)["status"] == "MATCH"
    links[72], links[73] = links[73], links[72]
    row = check(data, links, geom, expected)
    assert row["status"] == "BLOCKED" and "port_target" in row["reasons"]
    assert "V-7" not in json.dumps(row)
    links[72], links[73] = links[73], links[72]
    data[-2][0].set("DefUID", "PipingEnd1Conn")
    assert "port_target" in check(data, links, geom, expected)["reasons"]
    data.append(candidate.ET.fromstring('<PIDPipingConnector><IObject UID="body"/></PIDPipingConnector>'))
    assert "pipe_count" in check(data, links, geom, expected)["reasons"]


def test_source_explicitly_open_and_isolated_valves():
    data, links, geom, expected = sample()
    data.remove(data[-1])
    data.remove(data[6])
    data.remove(data[2])
    expected["ports"]["2"] = None
    assert candidate.check_inline_valve(data, links, geom, expected)["status"] == "MATCH"
    for el in list(data)[1:]:
        data.remove(el)
    expected["ports"]["1"] = None
    expected["segments_mm"] = []
    row = candidate.check_inline_valve(data, {71: links[71]}, {}, expected)
    assert row["status"] == "MATCH" and row["actual_ports"] == {"1": None, "2": None}


@pytest.mark.parametrize("fault", ["duplicate_number", "tag", "model", "diameter", "gap",
                                   "missing_graphic", "extra_port", "role", "missing_relation",
                                   "reversed", "duplicate_binding", "drawing", "missing_owner"])
def test_source_conflicts_are_never_silently_accepted(fault):
    data, links, geom, expected = sample()
    if fault == "duplicate_number":
        data[2][0].set("Name", "1")
    if fault == "tag":
        data[0][0].set("Name", "wrong")
    if fault == "model":
        data[0][1].set("PipModelCode", "Globe valve")
    if fault == "diameter":
        data[0][2].set("NominalDiameter", "8 in")
    if fault == "gap":
        geom[72][1] = (20., 17.99)
    if fault == "missing_graphic":
        del geom[72]
    if fault == "extra_port":
        data.append(candidate.ET.fromstring('<PIDPipingPort><IObject UID="z" Name="3"/></PIDPipingPort>'))
    if fault == "role":
        data[-1][0].set("DefUID", "PipingTapOrFitting")
    if fault == "missing_relation":
        data.remove(data[-1])
    if fault == "reversed":
        geom[73].reverse()
    if fault == "duplicate_binding":
        links[74] = ("r4", "hi")
    if fault == "drawing":
        expected["drawing"] = "other"
    if fault == "missing_owner":
        data.remove(data[5])
    row = candidate.check_inline_valve(data, links, geom, expected)
    assert row["status"] == "BLOCKED" and row["reasons"]


@pytest.mark.parametrize("fault", ["missing", "nonfinite", "bool", "ambiguous", "short",
                                   "out_of_range", "duplicate", "format", "extra", "same_end"])
def test_bad_expectations_are_invalid(fault):
    data, links, geom, spec = sample()
    if fault == "missing":
        del spec["ports"]["1"]
    if fault == "nonfinite":
        spec["segments_mm"][0][0][1] = float("nan")
    if fault == "bool":
        spec["ports"]["1"][0] = False
    if fault == "ambiguous":
        spec["segments_mm"][0] = copy.deepcopy(spec["segments_mm"][1])
    if fault == "short":
        spec["segments_mm"][1].pop()
    if fault == "out_of_range":
        spec["ports"]["1"][0] = -1
    if fault == "duplicate":
        spec["ports"]["2"] = [0, "PipingEnd1Conn"]
    if fault == "format":
        spec["ports"]["2"] = "PipingEnd1Conn"
    if fault == "extra":
        spec["extra"] = None
    if fault == "same_end":
        spec["segments_mm"][1][1] = spec["segments_mm"][1][0]
    with pytest.raises(candidate.Invalid):
        candidate.check_inline_valve(data, links, geom, spec)


def test_source_file_pin_and_raw_pid_readback(tmp_path):
    data, links, geom, spec = sample()
    path = tmp_path / "expected.json"
    raw = json.dumps(spec).encode()
    path.write_bytes(raw)
    pin = hashlib.sha256(raw).hexdigest()
    assert candidate.read_inline_expectation(path, pin) == spec
    path.write_bytes(raw + b"\n")
    with pytest.raises(candidate.Invalid, match="expectation_revision"):
        candidate.read_inline_expectation(path, pin)
    line = struct.pack("<IIIHIdddd", 72, 6, 8, 0, 1, .02, 0., .02, .018)
    stream = struct.pack("<IIHI", 0x6C90F544, 1, 0x18, len(line)) + line
    assert candidate.straight_lines_mm({"Sheet6": stream}) == {72: geom[72]}


def test_no_cross_type_or_unrepresented_valve_passes():
    data, links, geom, expected = sample()
    del links[71]
    row = candidate.check_inline_valve(data, links, geom, expected)
    assert "component_binding" in row["reasons"]
    links[71] = ("r1", "valve")
    links[74] = ("r4", "other")
    assert candidate.check_inline_valve(data, links, geom, expected)["status"] == "BLOCKED"


def test_unbound_ordinary_line_is_optional_but_enforced_when_pinned():
    data, links, geom, expected = sample()
    expected["ordinary_mm"] = [[22, 14], [26, 14]]
    row = candidate.check_inline_valve(data, links, geom, expected)
    assert "ordinary_line" in row["reasons"]
    geom[88] = [(26., 14.), (22., 14.)]
    assert candidate.check_inline_valve(data, links, geom, expected)["status"] == "MATCH"
    geom[89] = geom[88]
    assert "ordinary_line" in candidate.check_inline_valve(data, links, geom, expected)["reasons"]


def test_pinned_expectation_mismatch_returns_blocked_exit_code(monkeypatch, capsys):
    def inspect(*args, **kwargs):
        assert kwargs["inline_expectation"] == Path("expected.json")
        assert kwargs["expectation_digest"] == "abc"
        return dict(engineering_acceptance="BLOCKED", blocking_graphics=[],
                    inline_valve={"status": "BLOCKED", "reasons": ["pipe_count"]})
    monkeypatch.setattr(candidate, "inspect", inspect)
    assert candidate.main(["test.pid", "--plant", "SYNTH", "--inline-expectation",
                           "expected.json", "--expectation-sha256", "abc"]) == 3
    row = json.loads(capsys.readouterr().out)
    assert row["consistent"] and not row["delivery_approved"]
    assert row["native_acceptance"] == "NOT_RUN"


def test_malformed_pin_cannot_claim_a_direction():
    data, links, geom, expected = sample()
    expected["ports"]["1"] = [0, "PipingEnd1Conn"]
    assert "port_target" in candidate.check_inline_valve(data, links, geom, expected)["reasons"]
    expected["segments_mm"] = [[[0, 0], [1, 0]], [[0, 0], [1, 0]]]
    with pytest.raises(candidate.Invalid):
        candidate.check_inline_valve(data, links, geom, expected)
