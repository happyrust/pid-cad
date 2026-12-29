"""First-sheet source identity checks, independent of converter data."""

import pytest
from first_sheet_source import (
    Edge,
    ball,
    bubbles,
    contacts,
    crossed,
    nozzle_chains,
    observe_body,
    schedule,
    unique_assignment,
)


def test_text_assignment_is_bijective_without_breaking_ties_by_order():
    assert unique_assignment([[1, 3], [2, 1]]) == (0, 1)
    with pytest.raises(ValueError):
        unique_assignment([[1, 1], [1, 1]])
    with pytest.raises(ValueError):
        unique_assignment([[1], [1]])


def test_near_crossing_and_repeated_strokes_are_not_confirmed_connections():
    face = (0.0, 0.0)
    main = Edge("A", (0.0, 0.0), (10.0, 0.0), "LINE")
    cross = Edge("B", (0.0, -4.0), (0.0, 4.0), "LINE")
    second = Edge("C", (4.0, 0.0), (0.0, 0.0), "LINE")
    gap = Edge("D", (0.08, 0.0), (4.0, 0.0), "LINE")
    assert contacts([cross], face, (1.0, 0.0)) == []
    assert [r["handle"] for r in contacts([main, second], face, (1.0, 0.0))] == ["A", "C"]
    assert contacts([gap], face, (1.0, 0.0))[0]["gap"] == pytest.approx(0.08)
    assert not contacts([gap], face, (1.0, 0.0))[0]["touches"]
    assert not contacts([main], face, (-1.0, 0.0))


def test_matching_uses_whole_component_and_cannot_invent_missing_body():
    assert unique_assignment([[0.1, 5], [0.2, None]]) == (1, 0)
    for bad in ([], [[None]], [[0], [1, 2]], [[float("nan")]], [[-1]]):
        with pytest.raises(ValueError):
            unique_assignment(bad)


def test_axis_and_exterior_strokes_do_not_add_ports():
    circle = ("C", {"at": (0, 0), "radius": 0.8})
    lines = [
        Edge(str(i), a, b, "LINE")
        for i, (a, b) in enumerate(
            [
                ((1.0, 2.0), (0.36, 0.72)),
                ((-1.0, 2.0), (-0.36, 0.72)),
                ((1.0, -2.0), (0.36, -0.72)),
                ((-1.0, -2.0), (-0.36, -0.72)),
                ((1.0, 2.0), (-1.0, 2.0)),
                ((-1.0, -2.0), (1.0, -2.0)),
                ((-1.0, -2.5), (1.0, -2.5)),
                ((-1.0, 2.5), (1.0, 2.5)),
                ((0.0, -8.0), (0.0, -2.5)),
            ]
        )
    ]
    body = ball(circle, lines)
    observation = observe_body(body, lines)
    assert observation["axis"] == "vertical"
    assert observation["sides"]["upper"]["adjacent"] == []
    assert observation["sides"]["lower"]["adjacent"][0]["handle"] == "8"
    assert len(observation["members"]) == 7
    assert ball(circle, lines[1:]) is None
    assert ball(circle, lines[4:]) is None
    with pytest.raises(ValueError):
        observe_body(body, lines + [Edge("X", (-1.0, 2.7), (1.0, 2.7), "LINE")])


def test_cross_needs_two_complete_faces():
    lines = [
        Edge(str(i), a, b, "LINE")
        for i, (a, b) in enumerate(
            [
                ((-2.0, -1.0), (2.0, 1.0)),
                ((-2.0, 1.0), (2.0, -1.0)),
                ((-2.0, 1.0), (-2.0, -1.0)),
                ((2.0, 1.0), (2.0, -1.0)),
            ]
        )
    ]
    assert not list(crossed(lines[:3]))
    (body,) = crossed(lines)
    observed = observe_body(body, lines)
    assert set(observed["sides"]) == {"left", "right"}
    assert not any(s["extra"] for s in observed["sides"].values())


def test_nozzle_keeps_competition_and_missing_outgoing_separate():
    wall = Edge("w", (0.0, 0.0), (20.0, 0.0), "LINE")
    neck = Edge("n", (4.0, 2.0), (4.0, 0.0), "LINE")
    inner = Edge("i", (3.0, 2.0), (5.0, 2.0), "LINE")
    outer = Edge("o", (5.0, 2.5), (3.0, 2.5), "LINE")
    pipe = Edge("p", (4.0, 2.5), (4.0, 10.0), "LWPOLYLINE")
    other = Edge("q", (4.0, 2.5), (4.0, 6.0), "LINE")
    base = [wall, neck, inner, outer]
    assert nozzle_chains(wall, -1, 8.0, base) == []
    assert nozzle_chains(wall, 1, 8.0, base[:-1]) == []
    assert not nozzle_chains(wall, 1, 8.0, base)[0]["unique"]
    assert nozzle_chains(wall, 1, 8.0, base + [pipe])[0]["unique"]
    assert not nozzle_chains(wall, 1, 8.0, base + [pipe, other])[0]["unique"]


def test_two_rows_and_two_locations_without_borrowing_another_bubble():
    labels = [("a", dict(text="PT", at=(0, 1))), ("b", dict(text="001B", at=(0, -2)))]
    circles = [("c", dict(at=(0, 0), radius=4))]
    assert bubbles(labels[::-1], circles)[0]["tag"] == "PT-001B"
    with pytest.raises(ValueError):
        bubbles(labels, circles * 2)
    with pytest.raises(ValueError):
        bubbles(labels[:1], circles)
    table = [
        ("a", dict(text="收球筒", at=(0, 0), height=2)),
        ("b", dict(text="PR-100", at=(1, 3))),
        ("c", dict(text="PR-100", at=(30, 10))),
    ]
    assert schedule(table, "收球筒")["drawing"] == "c"
    with pytest.raises(ValueError):
        schedule(table + [("d", dict(text="PR-100", at=(35, 20)))], "收球筒")
