"""A branch can stay in position while losing assignments on individual arms."""

import pytest
from first_sheet_branches import arm_delta, arm_table, compare_branches


def station():
    return dict(
        key="old",
        arms=[("a", [0, 0], [0, 6]), ("b", [0, 0], [2, 0]), ("c", [0, 0], [-2, 0])],
        distinct=True,
        coincident=True,
    )


def test_same_station_and_different_arms_do_not_cancel_out():
    props = {k: dict(line="A", dn="150", role="End2") for k in "abc"}
    props["a"] = dict(line="B", dn="100", role="End1")
    before = arm_table(station(), props)
    current = station()
    current["arms"].reverse()
    current["key"] = "new"
    after = arm_table(current, props)
    assert arm_delta(before, after) == []
    after["up"]["line"] = "A"
    after["right"]["line"] = None
    after["right"]["dn"] = None
    after["left"]["role"] = "End1"
    delta = arm_delta(before, after)
    assert {r["direction"]: r["flags"] for r in delta} == {
        "left": ["role"],
        "right": ["line", "dn"],
        "up": ["line"],
    }
    changed = compare_branches({"old": before}, {"new": after}, {"same": {"old": "new"}})
    assert len(changed) == 1 and changed[0]["arms"] == delta
    assert not compare_branches({"old": before}, {}, {"same": {}, "lost": ["old"]})


def test_unknown_or_reused_direction_is_never_attributed_to_another_arm():
    props = {k: dict(line=None, dn=None, role="End1") for k in "abc"}
    for vec in ([0, 0], [0, 3], [1, 1]):
        s = station()
        s["arms"][1] = ("b", [0, 0], vec)
        with pytest.raises(ValueError):
            arm_table(s, props)
    for change in [dict(distinct=False), dict(coincident=False), dict(arms=station()["arms"][:2])]:
        with pytest.raises(ValueError):
            arm_table({**station(), **change}, props)


def test_reassigned_direction_and_changed_adjacent_vertex_remain_visible():
    props = {k: dict(line=None, dn=None, role="End1") for k in "abc"}
    before = arm_table(station(), props)
    v = station()
    v["arms"][1] = ("b", [0, 0], [0, -3])
    v["arms"][0] = ("a", [0, 0], [0, 2])
    flags = {r["direction"]: r["flags"] for r in arm_delta(before, arm_table(v, props))}
    assert flags == {"right": ["lost"], "down": ["added"], "up": ["next_vertex"]}


def test_branch_metadata_uses_the_whole_line_name_and_explicit_end():
    from first_sheet_branches import branch_fields

    xml = {
        "kinds": {"a": "PIDPipingConnector", "b": "PIDPipingConnector", "L": "PIDPipeline"},
        "records": {
            "a": {"fields": {"IPipeCrossSectionItem": {"NominalDiameter": "150 mm"}}},
            "b": {"fields": {}},
            "L": {"fields": {"IObject": {"Name": "150-A"}}},
        },
        "edges": [("PipingConnectors", "a", "L")],
    }
    fields = branch_fields([("a", "1", "L"), ("b", "2", None)], xml)
    assert fields["a"] == dict(dn="150 mm", line="150-A", role="End1")
    assert fields["b"] == dict(dn=None, line=None, role="End2")
    with pytest.raises(ValueError):
        branch_fields([("a", "2", "L"), ("a", "1", "L")], xml)
    with pytest.raises(ValueError):
        branch_fields([("a", "0", "L")], xml)
