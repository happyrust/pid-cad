"""D3 independent valve and connector ends. Synthetic identifiers only."""

import pytest
import recheck282 as check


def network():
    classes = {
        "v": "PIDPipingComponent",
        "w": "PIDPipingComponent",
        "a": "PIDPipingPort",
        "b": "PIDPipingPort",
        "c": "PIDPipingPort",
        "d": "PIDPipingPort",
        "x": "PIDPipingConnector",
        "y": "PIDPipingConnector",
        "l": "PIDPipeline",
        "j": "PIDPipingBranchPoint",
    }
    edges = [
        ("PipingPortComposition", "a", "v"),
        ("PipingPortComposition", "b", "v"),
        ("PipingEnd1Conn", "a", "x"),
        ("PipingEnd1Conn", "b", "y"),
        ("PipingConnectors", "x", "l"),
        ("PipingConnectors", "y", "l"),
        ("PipingEnd2Conn", "c", "x"),
        ("PipingPortComposition", "c", "w"),
        ("PipingEnd2Conn", "j", "y"),
    ]
    return classes, edges


@pytest.mark.parametrize("slot", ["PipingEnd1Conn", "PipingEnd2Conn"])
def test_foreign_endpoint_cannot_share_an_occupied_slot(slot):
    _, edges = network()
    edges += [(slot, "d", "x"), ("PipingPortComposition", "d", "w")]
    route = check.paths(edges)["v"]
    assert route["state"] == "multiple"
    assert "connection" in check.defects(route, 1, "ball", "4", [2])


def test_missing_pipeline_on_the_only_recorded_side_is_not_hidden():
    _, edges = network()
    route = check.paths([edges[0], edges[2]])["v"]
    assert check.defects(route, 1, "ball", "4", [2]) == ["connection", "line"]


def audit(classes, edges, uid="v"):
    return check.endpoint_records(classes, edges, {uid})[uid]


def test_zero_and_one_port_are_distinct_from_missing_far_end():
    classes, edges = network()
    empty = audit(classes, [])
    assert empty["state"] == "none" and empty["port_record"] == "absent"
    detached = audit(classes, edges[:1])
    assert detached["state"] == "none" and detached["port_record"] == "unattached"
    one = audit(classes, [edges[0], edges[2], edges[4]])
    assert one["state"] == "one" and one["port_record"] == "single"
    assert one["peers"] == [["a", "missing", None]]
    assert "peer" in check.defects(one, 1, "ball", "4", [2])
    assert "connection" in check.defects(one, 1, "ball", "4", [2])


def test_far_port_is_not_an_extra_valve_side():
    classes, edges = network()
    row = audit(classes, [edges[i] for i in (0, 2, 4, 6, 7)])
    assert row["state"] == "one"
    assert row["peers"] == [["a", "port", "c"]]
    assert "connection" in check.defects(row, 1, "ball", "4", [5])


@pytest.mark.parametrize("branch", ["PIDPipingBranchPoint", "PIDBranchPoint"])
def test_branch_can_serve_several_segments_without_creating_a_port(branch):
    classes, edges = network()
    classes["j"] = branch
    edges[6] = ("PipingEnd2Conn", "j", "x")
    row = audit(classes, edges)
    assert row["state"] == "distinct"
    assert row["peers"] == [["a", "branch", "j"], ["b", "branch", "j"]]
    assert row == audit(classes, list(reversed(edges)))


@pytest.mark.parametrize("remove", [6, 8])
def test_two_local_sides_cannot_certify_missing_peer_as_open(remove):
    classes, edges = network()
    edges.pop(remove)
    row = audit(classes, edges)
    assert row["state"] == "distinct"
    assert "peer" in check.defects(row, 1, "ball", "4", [2])
    assert "open" not in str(row)


@pytest.mark.parametrize("slot", ["PipingEnd1Conn", "PipingEnd2Conn"])
def test_wrong_occupant_on_a_near_or_far_slot_is_rejected(slot):
    classes, edges = network()
    edges.extend([(slot, "d", "x"), ("PipingPortComposition", "d", "w")])
    with pytest.raises(ValueError):
        audit(classes, edges)


@pytest.mark.parametrize("node", ["a", "v", "c", "w", "x", "j", "l"])
def test_existing_identity_of_the_wrong_kind_is_not_an_endpoint(node):
    classes, edges = network()
    classes[node] = "PIDProcessPoint"
    with pytest.raises(ValueError):
        audit(classes, edges)


@pytest.mark.parametrize("node", ["a", "v", "c", "w", "x", "j", "l"])
def test_unresolved_identity(node):
    classes, edges = network()
    del classes[node]
    with pytest.raises(ValueError):
        audit(classes, edges)


@pytest.mark.parametrize("index", [0, 2, 4, 6, 7, 8])
def test_reversing_relation_is_rejected(index):
    classes, edges = network()
    rel, a, b = edges[index]
    edges[index] = rel, b, a
    with pytest.raises(ValueError):
        audit(classes, edges)


@pytest.mark.parametrize(
    "extra",
    [
        ("PipingPortComposition", "c", "v"),
        ("PipingPortComposition", "c", "w"),
        ("PipingEnd1Conn", "c", "y"),
        ("PipingTapOrFitting", "c", "y"),
        ("PipingEnd1Conn", "a", "x"),
        ("PipingEnd2Conn", "j", "y"),
        ("PipingConnectors", "x", "l"),
    ],
)
def test_repeated_or_reused_endpoint_evidence_is_rejected(extra):
    classes, edges = network()
    with pytest.raises(ValueError):
        audit(classes, edges + [extra])


def test_orphan_peer_port_cannot_be_counted_as_a_branch():
    classes, edges = network()
    edges.pop(7)
    with pytest.raises(ValueError):
        audit(classes, edges)


def test_tap_must_not_replace_the_missing_end():
    classes, edges = network()
    edges[6] = ("PipingTapOrFitting", "c", "x")
    row = audit(classes, edges)
    assert row["peers"][0] == ["a", "missing", None]
    assert "peer" in check.defects(row, 1, "ball", "4", [1])


def test_local_tap_is_not_a_single_recorded_end():
    classes, edges = network()
    row = audit(classes, [edges[0], ("PipingTapOrFitting", "a", "x")])
    assert row["port_record"] == "review"
    assert row["peers"] == []
    assert "connection" in check.defects(row, 1, "ball", "4", [1])


def test_unconnected_second_port_remains_visible():
    classes, edges = network()
    edges.pop(3)
    row = audit(classes, edges)
    assert row["port_record"] == "partial" and row["ports"] == ["a", "b"]
    assert "connection" in check.defects(row, 1, "ball", "4", [8])


def test_inline_instrument_is_a_possible_owner_of_the_other_port():
    classes, edges = network()
    classes["w"] = "PIDInlineInstrument"
    row = audit(classes, edges)
    assert row["port_record"] == "both"
    assert row["peers"] == [["a", "port", "c"], ["b", "branch", "j"]]
    assert check.defects(row, 1, "ball", "4", [8], {"l": "line"}) == []


@pytest.mark.parametrize("text", ["", "   ", None])
def test_unnamed_pipeline_on_a_single_leg(text):
    classes, edges = network()
    row = audit(classes, [edges[i] for i in (0, 2, 4, 6, 7)])
    assert check.defects(row, 1, "ball", "4", [8], {"l": text}) == [
        "connection",
        "line",
    ]


def test_repeated_candidate_cannot_silently_collapse():
    classes, edges = network()
    with pytest.raises(ValueError):
        check.endpoint_records(classes, edges, ["v", "v"])


def test_conflicts_elsewhere_cannot_supply_the_candidate_with_a_peer():
    classes, edges = network()
    edges.pop(6)
    classes["z"] = "PIDPipingConnector"
    edges.extend([("PipingEnd2Conn", x, "z") for x in ("c", "d")])
    row = audit(classes, edges)
    assert row["peers"][0] == ["a", "missing", None]


def test_self_return_is_never_verified_as_two_independent_sides():
    classes, edges = network()
    edges[3] = ("PipingEnd2Conn", "b", "x")
    row = audit(classes, edges[:6])
    assert row["port_record"] == "review" and row["state"] == "same_segment"
    assert "connection" in check.defects(row, 1, "ball", "4", [8])


def test_reversed_port_and_segment_order_preserves_correct_peers():
    classes, edges = network()
    edges = [(check.OPPOSITE.get(r, r), a, b) for r, a, b in edges]
    assert audit(classes, edges)["peers"] == [["a", "port", "c"], ["b", "branch", "j"]]


def test_two_valid_peer_ports_swapped_preserve_counts_but_change_sealed_edges():
    classes, edges = network()
    edges[8] = ("PipingEnd2Conn", "d", "y")
    edges.append(("PipingPortComposition", "d", "w"))
    before = audit(classes, edges)
    swapped = list(edges)
    swapped[6], swapped[8] = ("PipingEnd2Conn", "d", "x"), ("PipingEnd2Conn", "c", "y")
    after = audit(classes, swapped)
    assert before["state"] == after["state"] == "distinct"
    assert before["sides"] == after["sides"] and before["peers"] != after["peers"]
    with pytest.raises(ValueError):
        check.witness.check_edges({"edges": swapped}, edges)


def test_peer_owner_change_survives_equal_counts_and_unchanged_port_ids():
    classes, edges = network()
    changed = list(edges)
    changed[7] = ("PipingPortComposition", "c", "another")
    classes["another"] = "PIDPipingComponent"
    before = audit(classes, edges)
    after = audit(classes, changed)
    assert before["peers"] == after["peers"]
    assert before["peer_objects"]["c"] == {"class": "PIDPipingPort", "owner": "w"}
    assert after["peer_objects"]["c"]["owner"] == "another"
    with pytest.raises(ValueError):
        check.witness.check_edges({"edges": changed}, edges)


def test_branch_kind_change_is_visible_even_if_all_edges_match():
    classes, edges = network()
    before = audit(classes, edges)
    classes["j"] = "PIDBranchPoint"
    after = audit(classes, edges)
    assert before["peers"] == after["peers"]
    assert before["peer_objects"]["j"]["class"] == "PIDPipingBranchPoint"
    assert after["peer_objects"]["j"] == {"class": "PIDBranchPoint", "owner": None}


def test_empty_scope_never_adds_objects():
    classes, edges = network()
    assert check.endpoint_records(classes, edges, []) == {}
