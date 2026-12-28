"""Regression controls for #251 pilot geometry and route comparisons."""

import pytest
from first_sheet_trace import (
    align_branches,
    face_contact,
    locate,
    pipeline_site,
    registration,
    stem_identity,
)


def test_frame_requires_independent_noncollinear_landmarks_and_consistent_scale():
    paper = [(0.0, 0.0), (0.0, 10.0), (30.0, 10.0), (30.0, 0.0)]
    native = [(1.0, 2.0), (1.0, 2.01), (1.03, 2.01), (1.03, 2.0)]
    frame = registration(paper, native, 0.000001)
    assert locate(frame, (1.02, 2.005)) == pytest.approx((20.0, 5.0))
    for wrong in [
        native[::-1],
        native[:3],
        native[:-1] + [(1.05, 2.01)],
        native[:-1] + [(float("nan"), 0)],
    ]:
        with pytest.raises(ValueError):
            registration(paper, wrong, 0.000001)
    with pytest.raises(ValueError):
        registration([(0, 0), (1, 0), (2, 0)], native[:3], 0.001)


def test_removed_branch_must_be_located_by_station_without_reusing_uid():
    points = {"one": (0, 0), "two": (1, 1), "three": (2, 2)}
    changed = {"one": (1, 1), "z": (0, 0)}
    matched = align_branches(points, changed, 0.001)
    assert matched["same"] == {"one": "z", "two": "one"}
    assert matched["lost"] == ["three"] and not matched["added"]
    with pytest.raises(ValueError):
        align_branches(points, {"x": (0, 0), "y": (0.0002, 0)}, 0.001)
    with pytest.raises(ValueError):
        align_branches({"x": (0, 0), "y": (0.001, 0)}, {"z": (0.0005, 0)}, 0.001)


def test_oriented_pipe_retains_metric_gap_and_rejects_wrong_arms():
    site = dict(station=(2.0, 3.0), adjacent=[dict(near=(2.0, 3.0), far=(2.0, 8.0), handle="1")])
    points = [(2.0, 3.0), (2.0, 6.0)]
    a = face_contact(site, "upper", points, 0.01)
    assert a["axis"] and a["outward"] and a["station_gap"] == 0 and a["source"] == "unique"
    assert not face_contact(site, "upper", points[::-1], 0.01)["outward"]
    assert not face_contact(site, "upper", [(2, 3), (3, 3)], 0.01)["axis"]
    assert face_contact(site, "upper", [(2, 3.08), (2, 6)], 0.01)["station_gap"] == pytest.approx(0.08)
    assert (
        face_contact({**site, "adjacent": site["adjacent"] * 2}, "upper", points, 0.01)["source"]
        == "competition"
    )
    assert face_contact({**site, "adjacent": []}, "upper", points, 0.01)["source"] == "absent"
    with pytest.raises(ValueError):
        face_contact(site, "upper", [points[0]] * 2, 0.01)


def test_tag_edit_only_for_single_unoccupied_counterpart():
    items = [
        {"id": "V01", "tag": "BV1234A", "members": ["1", "2"], "text": "3", "axis": "vertical"},
        {"id": "V02", "tag": "BV1234B", "members": ["4", "5"], "text": "6", "axis": "vertical"},
    ]

    def row(v):
        return dict(
            id=v["id"],
            source_text=v["text"],
            source_members=v["members"][::-1],
            axis=v["axis"],
            full_tag=v["tag"],
        )

    actual = [row(v) for v in items]
    stem_identity(items, actual[::-1])
    edited = [{**actual[0], "full_tag": "BV1234C"}, actual[1]]
    stem_identity(items, edited, ("BV1234A", "BV1234C"))
    for trial in [
        edited,
        actual[:1],
        actual * 2,
        [actual[0], {**actual[1], "source_text": "3"}],
        [actual[0], {**actual[1], "source_members": ["4", "1"]}],
    ]:
        with pytest.raises(ValueError):
            stem_identity(items, trial)
    for bad in [
        ("BV1234B", "BV1234B"),
        ("BV1234A", "BV1234B"),
        ("BV1234A", "BV1234AA"),
        ("BV7777A", "BV7777C"),
    ]:
        with pytest.raises(ValueError):
            stem_identity(items, actual, bad)


def test_contact_at_intersection_cannot_establish_a_label_or_tap():
    p = (5, 3)
    assert pipeline_site(p, [(0, 3), (10, 3)], 1e-7)["state"] == "interior"
    assert pipeline_site(p, [(5, 3), (10, 3)], 1e-7)["state"] == "end"
    assert pipeline_site(p, [(5, 3.0806), (10, 3.0806)], 1e-7)["state"] == "apart"
    assert pipeline_site(p, [(0, 3), (5, 3), (10, 3)], 1e-7)["state"] == "vertex"
    assert pipeline_site(p, [(0, 3), (10, 3), (0, 3)], 1e-7)["state"] == "multiple"


def test_line_labels_require_axis_and_projected_text_without_tie_breaking():
    from first_sheet_trace import line_observations

    def label(t, a=(0, 2), angle=0):
        return dict(type="TEXT", text=t, at=a, align=a, height=3.0, rotation=angle)

    ink = {
        "a": label("150-AB-1234567-A1-A11"),
        "b": label("100-AB-1234567-A1-A11", (2, 0), 90),
        "c": label('3"'),
        "d": label("DN150"),
        "x": dict(type="LINE", points=[(-20, 0), (20, 0)]),
        "y": dict(type="LINE", points=[(0, -50), (0, 50)]),
    }
    observed = line_observations(ink)
    assert [r["dn"] for r in observed] == [150, 100]
    assert [r["candidate"] for r in observed] == ["x", "y"]
    assert all(r["classification"] == "single_geometry" for r in observed)
    assert all(r["engineering"] == "pending" for r in observed)
    ink["z"] = dict(type="LINE", points=[(-8, 0), (7, 0)])
    assert line_observations(ink)[0]["classification"] == "competition"
    assert line_observations(ink)[0]["candidate"] is None
    del ink["y"]
    assert line_observations(ink)[1]["classification"] == "absent"


def test_inlet_cannot_be_recognized_from_nearness_or_old_reference():
    from first_sheet_trace import inlet_evidence

    valves = [dict(id="A", sides={"right": {"station": [-1, 0], "adjacent": []}})]
    inlet = {"center": [0, 0.1], "adjacent": []}
    r = inlet_evidence(inlet, valves)
    assert r["candidates"][0]["delta"] == [1, 0.1]
    assert r["state"] == "unresolved" and not r["added"]
    assert inlet_evidence(inlet, [])["candidates"] == []
