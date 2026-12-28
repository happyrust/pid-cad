"""Independent first-sheet equipment and specialty checks."""

import pytest
from first_sheet_components import (
    identify_root,
    line_key,
    match_nozzles,
    source_meetings,
    trace_component,
)

FRAME = dict(scale=0.001, shift=[0.0, 0.0])


def test_normalization_preserves_every_character_after_the_diameter():
    assert line_key("100 mm-AB-1234567-K1-T20") == "100-AB-1234567-K1-T20"
    assert line_key("100-AB-1234567-K1-T20") == "100-AB-1234567-K1-T20"
    for other in (
        "150 mm-AB-1234567-K1-T20",
        "100 mm-AB-1234567-K1-T21",
        "100 mm-AB-1234567-K2-T20",
        "100 mm-AB-1234567-K1",
    ):
        assert line_key(other) != "100-AB-1234567-K1-T20"
    assert line_key(None) is None
    assert line_key("100x mm-AB-1234567-K1-T20") is None


def test_root_symbol_requires_source_location_not_just_library_name():
    parts = [
        {"graphic": "99", "placement": {"symbol": "Generic Body 1.sym", "at": [0.05, 0.1]}},
        {"graphic": "98", "placement": {"symbol": "Generic Body 1.sym", "at": [0.05, 0.102]}},
    ]
    assert identify_root(parts, FRAME, [50, 100])["graphic"] == "99"
    assert identify_root(parts[::-1], FRAME, [50, 100])["graphic"] == "99"
    for invalid in (parts[1:], parts + [parts[0]]):
        with pytest.raises(ValueError):
            identify_root(invalid, FRAME, [50, 100])


def test_nozzle_graph_needs_one_unique_source_station_and_no_borrowing():
    source = [dict(station=[1, 2], root=[1, 0], direction=1, outgoing=[dict(handle="ac", far=[1, 5])])]
    snapshot = dict(lines={"100": [[0.001, 0.005], [0.001, 0.002]]})
    obs = dict(
        host="v",
        uid="n",
        graphic="g",
        placement=dict(at=[0.001, 0.001], transform=[0, 1, -1, 0]),
        ports=[
            dict(
                port="p",
                role="End2",
                segment="s",
                segment_oid="100",
                peer_model="z",
                peer_class="PIDInlineInstrument",
            )
        ],
    )
    sites = match_nozzles(source, [obs], "v", snapshot, FRAME)
    assert sites[0]["host_confirmed"] and sites[0]["far_gap"] == 0 and sites[0]["direction"]
    assert not match_nozzles(source, [{**obs, "host": "other"}], "v", snapshot, FRAME)[0][
        "host_confirmed"
    ]
    with pytest.raises(ValueError):
        match_nozzles(source, [obs, obs], "v", snapshot, FRAME)
    with pytest.raises(ValueError):
        match_nozzles(source, [obs], "v", dict(lines={"100": [[0.001, 0.005], [0.001, 0.008]]}), FRAME)
    with pytest.raises(ValueError):
        match_nozzles(source, [{**obs, "ports": []}], "v", snapshot, FRAME)


def test_crossing_and_apart_strokes_do_not_count_as_joins():
    ink = {
        "h": dict(points=[[-2, 0], [2, 0]]),
        "v": dict(points=[[0, -2], [0, 2]]),
        "b": dict(points=[[0, 0.0806], [0, 1]]),
    }
    x = source_meetings([0, 0], ink)
    assert x["classification"] == "interior_crossing" and x["end"] == 0
    ink["v"]["points"] = [[0, 0], [0, 2]]
    assert source_meetings([0, 0], ink)["classification"] == "end_on_interior"
    ink["c"] = dict(points=[[0, 0], [0, 2]])
    assert source_meetings([0, 0], ink)["classification"] == "competing"
    assert source_meetings([0, 3], ink)["classification"] == "unresolved"


def test_an_unconnected_object_must_not_be_promoted_by_geometry():
    site = [dict(near=[0, 1], far=[0, 4], handle="A")]
    part = dict(graphic="a", ports=[], uid="n")
    assert trace_component(site, part, dict(lines={}), FRAME)["recorded"] == 0
    port = dict(segment_oid="g", segment="s", role="End1", port="p", peer_model=None)
    part["ports"] = [port]
    assert (
        trace_component(site, part, dict(lines={"g": [[0, 0.001], [0, 0.004]]}), FRAME)["matches"] == 1
    )
    part["ports"].append(port)
    with pytest.raises(ValueError):
        trace_component(site, part, dict(lines={"g": [[0, 0.001], [0, 0.004]]}), FRAME)
