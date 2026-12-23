"""Safety checks for the #264 whole-sheet replay, without private drawings."""
from copy import deepcopy

import pytest

import audit_first_valves as first


def valve():
    return {"axis": "horizontal", "model": "Ball valve", "diameter": "1 in", "issues": [],
            "ports": [{"side": "right", "port_number": "2", "opposite": "PIDInlineInstrument",
                       "pipe_dn": "DN25", "port_dn": "1 in", "line": "line", "check": "equivalent"}]}


def test_lost_instrument_is_visible_without_a_size_or_line_change():
    original = valve()
    replay = deepcopy(original)
    replay["ports"][0]["opposite"] = None
    assert first.compare_sides(original, replay) == {"left": "unrecorded", "right": "lost_peer"}



@pytest.mark.parametrize("change,status", [
    ("missing", "lost_port"), ("extra", "added_port"), ("absent", "unrecorded"),
    ("number", "changed"), ("type", "changed"), ("line", "changed"),
])
def test_both_physical_sides_have_a_disposition(change, status):
    original, replay = valve(), valve()
    if change in ("missing", "absent"):
        replay["ports"].clear()
    if change in ("extra", "absent"):
        original["ports"].clear()
    if change == "number":
        replay["ports"][0]["port_number"] = "1"
    if change == "type":
        replay["ports"][0]["opposite"] = "PIDNozzle"
    if change == "line":
        replay["ports"][0]["line"] = "other"
    assert first.compare_sides(original, replay) == {"left": "unrecorded", "right": status}


@pytest.mark.parametrize("fault", ["axis", "side", "duplicate", "port", "number"])
def test_unusable_ports_never_pass(fault):
    direct, edited = valve(), valve()
    port = edited["ports"][0]
    if fault == "axis":
        edited["axis"] = "vertical"
    if fault == "side":
        port["side"] = "lower"
    if fault == "duplicate":
        edited["ports"].append(dict(port))
    if fault == "port":
        port["port_number"] = None
    if fault == "number":
        edited["ports"].append(dict(port, side="left"))
    with pytest.raises(ValueError):
        first.compare_sides(direct, edited)


def test_renamed_valve_is_linked_to_its_original_text_handle():
    source = {"BV1001": "A1", "GLV1002": "B2"}
    assert first.reconcile_names(source, ["GLV1002", "BV2001"], ("BV1001", "BV2001")) == {
        "A1": "BV2001", "B2": "GLV1002"}


@pytest.mark.parametrize("names,edit", [
    (["BV1001"], None), (["BV1001", "BV1001"], None),
    (["BV1001", "GLV1002"], ("BV1001", "BV2001")),
    (["GLV1002", "GLV1002"], ("BV1001", "GLV1002")),
    (["BV1001", "GLV1002"], ("BV3000", "BV4000")),
])
def test_edited_and_neighbor_names_must_survive(names, edit):
    with pytest.raises(ValueError):
        first.reconcile_names({"BV1001": "A1", "GLV1002": "B2"}, names, edit)


def test_reused_handle_is_not_a_second_valve():
    with pytest.raises(ValueError):
        first.reconcile_names({"BV1001": "A", "GLV1002": "A"}, ["BV1001", "GLV1002"])


def test_both_modes_and_all_four_replays_are_required():
    samples = [dict(round=n, format=fmt, flow=mode, status="single_edit")
               for n in (1, 2) for fmt in ("dwg", "dxf") for mode in ("ordinary", "reviewed")]
    first.check_routes(samples)
    for altered in [samples[:-1], samples + samples[:1], samples[:-1] + [samples[0]],
                    samples[:-1] + [dict(samples[-1], status="blocked_duplicate")]]:
        with pytest.raises(ValueError):
            first.check_routes(altered)


def test_unchanged_selected_valve_cannot_mask_a_lost_neighbor_port():
    before = {str(i): valve() for i in range(12)}
    after = deepcopy(before)
    after["3"]["ports"].clear()
    record = dict(direct=before, edited=after)
    result = first.summarize({"ordinary": record, "reviewed": record})
    assert result["ordinary"]["counts"] == {"same": 11, "unrecorded": 12, "lost_port": 1}
    assert result["reviewed"]["sides"]["3"]["right"] == "lost_port"


def test_modes_must_cover_the_same_twelve_valves():
    group = {str(i): valve() for i in range(12)}
    record = dict(direct=group, edited=deepcopy(group))
    for other in [dict(list(group.items())[1:]), {**group, "extra": valve()}]:
        with pytest.raises(ValueError):
            first.summarize({"ordinary": record, "reviewed": dict(direct=other, edited=other)})
    other = dict(group)
    other["replacement"] = other.pop("0")
    with pytest.raises(ValueError):
        first.summarize({"ordinary": record, "reviewed": dict(direct=other, edited=other)})
    with pytest.raises(ValueError):
        first.summarize({"ordinary": record})
