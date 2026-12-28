"""Synthetic role and physical-side controls for #242."""

import pytest
from first_sheet_ports import classify_side, relations, side_delta, side_of


def sample():
    kinds = dict(
        V="PIDPipingComponent",
        P="PIDPipingPort",
        Q="PIDPipingPort",
        A="PIDPipingConnector",
        B="PIDPipingConnector",
        L="PIDPipeline",
    )
    return {
        "kinds": kinds,
        "edges": [
            ("PipingPortComposition", "P", "V"),
            ("PipingPortComposition", "Q", "V"),
            ("PipingConnectors", "A", "L"),
            ("PipingConnectors", "B", "L"),
        ],
    }


def test_two_taps_on_one_host_are_never_two_pipe_ends():
    data = sample()
    data["edges"] += [("PipingTapOrFitting", p, "A") for p in ("P", "Q")]
    ports, usage, ends, pipes = relations(data)
    assert ports == {"P": "V", "Q": "V"}
    assert usage["P"] == ("Tap", "A") and usage["Q"] == ("Tap", "A")
    assert not ends and pipes["A"] == "L"
    assert classify_side(None, False) == "unrecorded"
    assert classify_side(None, True) == "lost"
    assert classify_side("Tap", False) == "added"


@pytest.mark.parametrize(
    "conflict",
    [
        ("PipingEnd1Conn", "Q", "A"),
        ("PipingTapOrFitting", "P", "B"),
        ("PipingPortComposition", "P", "V"),
        ("PipingEnd2Conn", "P", "A"),
        ("PipingConnectors", "A", "L"),
        ("PipingTapOrFitting", "Q", "V"),
    ],
)
def test_double_occupancy_stale_owner_and_foreign_connector(conflict):
    data = sample()
    data["edges"] += [("PipingEnd1Conn", "P", "A"), conflict]
    with pytest.raises(ValueError):
        relations(data)


def test_role_and_physical_side_are_independent_of_vertex_order():
    pts = [[0.0, 3.0], [0.0, 12.0]]
    assert side_of("vertical", [0, 0], "End1", pts) == "upper"
    assert side_of("vertical", [0, 0], "End2", pts[::-1]) == "upper"
    assert side_of("horizontal", [0, 0], "End2", [[0, 0], [-1, 0]]) == "left"
    assert side_of("vertical", [0, 0], "Tap", pts) is None
    with pytest.raises(ValueError):
        side_of("vertical", [0, 0], "End1", [[0, 0], [0, 1]])


def test_role_reversal_does_not_hide_a_changed_peer():
    x = dict(
        role="End1",
        port_number="2",
        peer_class="PIDNozzle",
        line="line",
        port_dn="100 mm",
        segment_dn="100 mm",
        side="upper",
    )
    y = {**x, "role": "End2", "peer_class": None}
    assert set(side_delta(x, y)) == {"role", "peer_class"}
    assert side_delta(None, None) == ["unrecorded"]
    assert side_delta(x, None) == ["lost"]
    assert side_delta(None, y) == ["added"]
    assert side_delta(x, x) == ["same"]


def test_role_or_port_number_change_cannot_pass_as_identical():
    before = {
        "role": "End2",
        "port_number": "2",
        "peer_class": "PIDPipingBranchPoint",
        "segment_vertices": [[3, 4], [5, 6]],
    }
    assert side_delta(before, {**before, "role": "End1"}) == ["role"]
    assert side_delta(before, {**before, "port_number": "1"}) == ["port_number"]
    assert "segment_vertices" in side_delta(before, {**before, "segment_vertices": [[3, 9], [5, 6]]})


def test_never_infer_two_sides_from_return_to_same_owner():
    from first_sheet_ports import valve_issues

    a = dict(
        port="a",
        port_number="1",
        role="End1",
        segment="seg",
        pipeline="L1",
        peer_model="T",
        size_status="equivalent",
    )
    b = dict(
        port="b",
        port_number="2",
        role="End2",
        segment="seg2",
        pipeline="L1",
        peer_model="T",
        size_status="equivalent",
    )
    assert valve_issues([a, b], "V") == []
    for key, value, issue in [
        ("port_number", "1", "duplicate_number"),
        ("peer_model", "V", "self_loop"),
        ("segment", "seg", "same_segment"),
        ("pipeline", "L2", "different_pipelines"),
        ("pipeline", None, "missing_pipeline"),
        ("size_status", "port_conflict", "port_conflict"),
    ]:
        assert issue in valve_issues([a, {**b, key: value}], "V")
    assert "single" in valve_issues([a], "V")
    assert "no_endpoint" in valve_issues([], "V")


def test_illegal_both_roles_on_one_end_and_tap_on_branch_rejected():
    x = sample()
    x["edges"].extend([("PipingEnd1Conn", "P", "A"), ("PipingEnd2Conn", "P", "A")])
    with pytest.raises(ValueError):
        relations(x)
    y = sample()
    y["kinds"]["T"] = "PIDPipingBranchPoint"
    y["edges"].append(("PipingTapOrFitting", "T", "A"))
    with pytest.raises(ValueError):
        relations(y)
