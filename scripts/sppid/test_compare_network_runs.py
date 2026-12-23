from copy import deepcopy

import pytest

import compare_network_runs as audit


def valve():
    return {"state": "recorded", "geometry": [
        ["S", 1, "SYMBOL", [3, 2], [0, 1, -1, 0]], ["S", 2, "LINE", [3, 9], [3, 3]],
        ["S", 3, "LINE", [3, 1], [3, -4]]],
        "review": {"graphic_oids": [1], "model": "Ball valve", "diameter": "4 in", "issues": [],
                   "bindings": [dict(graphic_oid=2, line="A", pipe_end="2", diameter="DN150",
                                     segment_diameter="DN150", size_check="valve_conflict"),
                                dict(graphic_oid=3, line="B", pipe_end="1", diameter="DN100",
                                     segment_diameter="DN100", size_check="equivalent")]}}


def test_flipping_pipe_and_end_order_leaves_side_unchanged():
    v = valve()
    before = audit.physical_sides(v)
    v["geometry"][1][3:5] = list(reversed(v["geometry"][1][3:5]))
    v["review"]["bindings"][0]["pipe_end"] = "1"
    v["review"]["bindings"].reverse()
    assert audit.physical_sides(v) == before


def test_a_line_swap_is_visible_even_when_the_diameter_multiset_is_the_same():
    v = valve()
    before = audit.physical_sides(v)
    a, b = v["review"]["bindings"]
    a["line"], b["line"] = b["line"], a["line"]
    assert audit.physical_sides(v) != before


def test_two_possible_pipe_graphics_cannot_be_guessed():
    v = valve()
    del v["review"]["bindings"][0]["graphic_oid"]
    with pytest.raises(ValueError):
        audit.physical_sides(v)


def test_geometry_and_pipe_direction_are_independent():
    v = valve()
    v["geometry"] = [["S", 1, "SYMBOL", [2, 3], [1, 0, 0, 1]],
                     ["S", 2, "LINE", [9, 3], [3, 3]], ["S", 3, "POLY", [[1, 3], [-4, 3]]]]
    sides = audit.physical_sides(v)
    assert {p["line"]: p["side"] for p in sides["ports"]} == {"A": "right", "B": "left"}


def test_unresolved_cases_do_not_appear_fixed():
    r = {"cases": {"A": {"identity": "A", "flows": {"plain": {
        "status": "single_edit", "direct": {"ports": [{"side": "right"}]}, "edited": {"ports": []}}}},
        "B": {"identity": "B", "flows": {"plain": {"status": "blocked_label_drift"}}}},
        "loops": {"x": [{}]}, "resources": "S"}
    report = audit.compare(r, deepcopy(r))
    assert report["new_loops"] == 1 and report["lost_endpoint"] == [["A", "plain"]]
    assert report["blocked"] == [["B", "plain"]]
    assert not report["engineering_approved"]
    with pytest.raises(ValueError):
        audit.compare(r, dict(r, resources="other"))


def test_resegmentation_is_not_locally_lost():
    direct = audit.physical_sides(valve())
    edited = deepcopy(direct)
    direct["ports"][0]["opposite"] = "PIDPipingComponent"
    direct["ports"][0]["port_number"] = "1"
    edited["ports"][0]["port_number"] = "2"
    f = {"status": "single_edit", "direct": direct, "edited": edited}
    r = {"cases": {"C": {"identity": "V", "flows": {"plain": f}}}, "loops": {}, "resources": "set"}
    report = audit.compare(r, deepcopy(r))
    assert not report["lost_endpoint"] and not report["route_drift"]
    assert report["peer_changes"] == report["port_number_changes"] == [["C", "plain", "lower"]]


def test_wrong_connector_is_rejected_even_when_only_one_line_is_left():
    v = valve()
    v["geometry"].pop()
    v["review"]["bindings"].pop()
    v["review"]["bindings"][0]["graphic_oid"] = 9000
    with pytest.raises(ValueError):
        audit.physical_sides(v)


def test_changing_only_one_side_is_a_regression():
    a = audit.physical_sides(valve())
    b = deepcopy(a)
    b["ports"][1]["pipe_dn"] = "DN100"
    state = {"status": "single_edit", "direct": a, "edited": b}
    r = {"cases": {"A": {"identity": "T", "flows": {"plain": state}}}, "loops": {}, "resources": "S"}
    result = audit.compare(r, r)
    assert result["route_drift"] == [["A", "plain"]]
    assert not result["lost_endpoint"] and result["unresolved"]


def test_degenerate_terminal_is_unresolved():
    v = valve()
    v["geometry"][1][4] = [3, 2]
    with pytest.raises(ValueError):
        audit.physical_sides(v)


def test_ascii_flip_changes_only_one_entity():
    import reverse_network_inputs as rev
    raw = (b"0\nLINE\n5\nA\n10\n1\n20\n2\n11\n3\n21\n4\n"
           b"0\nLINE\n5\nB\n10\n2\n20\n1\n11\n5\n21\n6\n0\nEOF\n")
    changed = rev.reversed_bytes(raw, "A")
    assert changed == raw.replace(b"10\n1\n20\n2\n11\n3\n21\n4", b"10\n3\n20\n4\n11\n1\n21\n2")
    assert rev.reversed_bytes(changed, "A") == raw
    with pytest.raises(ValueError):
        rev.reversed_bytes(raw + raw, "A")
    with pytest.raises(ValueError):
        rev.reversed_bytes(raw, "C")


def test_bent_polyline_never_drops_a_vertex():
    import reverse_network_inputs as rev
    raw = b"0\nLWPOLYLINE\n5\nA\n10\n1\n20\n2\n10\n3\n20\n4\n10\n5\n20\n6\n0\nEOF\n"
    with pytest.raises(ValueError):
        rev.reversed_bytes(raw, "A")


def test_repeated_contact_on_one_side_is_ambiguous():
    v = valve()
    v["geometry"][2][3] = [3, 3]
    with pytest.raises(ValueError):
        audit.physical_sides(v)


@pytest.mark.parametrize("axis", [[0, 0], [float("nan"), 0], [1, float("inf")]])
def test_indeterminate_axis_never_supplies_a_side(axis):
    v = valve()
    v["geometry"][0][4][:2] = axis
    with pytest.raises(ValueError):
        audit.physical_sides(v)


def test_same_case_labels_cannot_hide_a_new_sheet():
    r = {"cases": {}, "resources": "S", "loops": {}, "inputs": {"F01": {"dwg": "first"}}}
    with pytest.raises(ValueError):
        audit.compare(r, dict(r, inputs={"F01": {"dwg": "replacement"}}))


def test_missing_mode_is_not_a_complete_replay():
    from pathlib import Path
    with pytest.raises(ValueError):
        audit.summarize_routes(Path("."), {"identity": {"stem": "A00", "flows": ["ordinary"]},
                                           "samples": []})


def test_missing_and_swapped_port_numbers_remain_unresolved():
    a = audit.physical_sides(valve())
    for end in a["ports"]:
        end["line"] = "pipe"
        end["check"] = "equivalent"
    state = {"status": "single_edit", "direct": a, "edited": deepcopy(a)}
    r = {"cases": {"A": {"identity": "T", "flows": {"plain": state}}}, "loops": {}, "resources": "S"}
    assert audit.compare(r, r)["unresolved"] == [["A", "plain"]]


def test_changed_first_source_cannot_reuse_an_earlier_case_identity():
    item = {"stem": "A00", "name": "BV12345"}
    pin = {"seal": "receipt", "handle": "1A"}
    manifest = {"first_source": pin}
    old = audit.case_identity(item, manifest)
    assert old["first_source"] == pin and "first_source" not in item
    assert audit.case_identity(item, {}) == item
    other = {"stem": "F01"}
    assert audit.case_identity(other, manifest) == other
    previous = {"resources": "r", "cases": {"A00": {"identity": old, "flows": {}}}}
    updated = {"resources": "r", "cases": {"A00": {"identity": item, "flows": {}}}}
    with pytest.raises(ValueError, match="case or input"):
        audit.compare(previous, updated)
