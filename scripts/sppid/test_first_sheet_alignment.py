"""Geometry-based matching and negative controls for the pilot only."""

import pytest
from first_sheet_alignment import (
    align_sides,
    branch_points,
    compare_routes,
    directional_path,
    match_display,
    valve_capture,
)


def test_same_tag_two_bubbles_never_break_ties_by_file_order():
    bubble = dict(raw=["ZSC", "1234A"], tag="ZSC-1234A", labels=["a", "b"], center=[0, 0], radius=4.0)
    ink = {"a": {"at": [-2.0, 1.0]}, "b": {"at": [-3.0, -1.0]}}
    frame = {"scale": 1.0, "shift": [0.0, 0.0]}
    text = lambda v, y, g: {"value": v, "pos": [0.0, y], "owner": g}
    texts = {
        "3": text("ZSC", 11, 2),
        "4": text("1234A", 9, 2),
        "1": text("ZSC", 1, 1),
        "2": text("1234A", -1, 1),
    }
    snap = dict(texts=texts, placements={"1": {"at": [0, 0]}, "2": {"at": [0, 10]}})
    candidates = [
        dict(graphic=2, kind="PIDInstrument"),
        dict(graphic=1, kind="PIDControlSystemFunction"),
    ]
    item = match_display(bubble, ink, snap, frame, candidates)
    assert item["owner"] == 1 and item["state"] == "owned_rows" and item["candidates"] == 2
    texts["1"]["owner"] = 2
    assert match_display(bubble, ink, snap, frame, candidates)["state"] == "unresolved"
    texts["1"]["owner"] = 1
    texts["4"]["pos"] = [0, -1]
    texts["3"]["pos"] = [0, 1]
    assert match_display(bubble, ink, snap, frame, candidates)["state"] == "ambiguous"
    texts["4"]["pos"] = [0, 9]
    texts["3"]["pos"] = [0, 11]
    texts["5"] = text("ZSC-1234A", 2, None)
    assert match_display(bubble, ink, snap, frame, candidates)["state"] == "duplicate"


def test_reversal_preserves_directional_path_but_not_role():
    frame = dict(scale=1.0, shift=[0.0, 0.0])
    edge = dict(segment_vertices=[[1.0, 2.0], [2.0, 3.0], [3.0, 4.0]], role="End2")
    rev = dict(segment_vertices=edge["segment_vertices"][::-1], role="End1")
    assert directional_path(frame, edge) == directional_path(frame, rev)
    with pytest.raises(ValueError):
        directional_path(frame, {**edge, "role": "Tap"})
    with pytest.raises(ValueError):
        directional_path(frame, {**edge, "segment_vertices": [[0, 0], [0, 0]]})


def test_missing_peer_and_missing_port_reported_separately():
    row = dict(
        id="V01",
        side="upper",
        binding=dict(
            role="End2",
            port_number="2",
            peer_class="PIDNozzle",
            peer_tag=None,
            peer_port="1",
            segment_dn="100 mm",
        ),
        path=[[1, 2], [3, 4]],
    )
    rev = {**row, "binding": {**row["binding"], "role": "End1"}}
    lost = {**row, "binding": None, "path": None}
    assert align_sides(row, lost)["flags"] == ["lost"]
    assert align_sides(row, rev)["flags"] == ["role"]
    assert align_sides(lost, lost)["flags"] == ["unrecorded"]
    no_peer = {**row, "binding": {**row["binding"], "peer_class": None, "peer_port": None}}
    assert "lost_peer" in align_sides(row, no_peer)["flags"]
    assert "geometry" in align_sides(row, {**row, "path": [[1, 2], [4, 5]]})["flags"]
    with pytest.raises(ValueError):
        align_sides(row, {**row, "side": "lower"})
    with pytest.raises(ValueError):
        compare_routes(dict(rows=[row] * 24, reviewed=True), dict(rows=[row] * 24, reviewed=True))


def test_three_distinct_segments_are_insufficient_when_tips_are_apart():
    def arm(x, y):
        return [("A", [0, 0], [1, 0]), ("B", [0, 0], [0, 1]), ("C", [x, y], [-1, 0])]

    frame = dict(scale=1.0, shift=[0.0, 0.0])
    branches = [dict(point="J", arms=arm(0, 0))]
    assert branch_points(branches, frame)[0]["coincident"]
    for x, y in [(0.0806, 0), (0, 0.3)]:
        assert not branch_points([dict(point="J", arms=arm(x, y))], frame)[0]["coincident"]
    with pytest.raises(ValueError):
        branch_points(branches * 2, frame)


def test_candidate_member_or_text_swaps_and_wrong_axis_are_detected():
    v = dict(
        tag="BV1234A",
        members=["A", "B"],
        text="C",
        axis="vertical",
        sides={"upper": {"extra": "E"}, "lower": {"extra": "D"}},
    )
    r = dict(
        raw=["BV1234A"],
        body=[11, 10],
        text=[12],
        adjacent_faces=[13, 14],
        axis_deg=90,
        opposed_faces=True,
        state="paired",
    )
    assert valve_capture(v, [r])
    for m in [
        dict(raw=["BV1234B"]),
        dict(body=[9, 10]),
        dict(text=[1]),
        dict(axis_deg=0),
        dict(adjacent_faces=[13, 13]),
        dict(state="disputed"),
        dict(body=[10, 11, 11]),
    ]:
        with pytest.raises(ValueError):
            valve_capture(v, [{**r, **m}])
