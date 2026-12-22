"""Synthetic controls for the independent issue 282 check."""

import pytest
import recheck282 as a


def graph():
    return [
        ("PipingPortComposition", "A", "V"),
        ("PipingPortComposition", "B", "V"),
        ("PipingEnd1Conn", "A", "C"),
        ("PipingEnd2Conn", "B", "D"),
        ("PipingConnectors", "C", "L"),
        ("PipingConnectors", "D", "L"),
    ]


def test_distinct_ends_of_same_line_are_not_a_loop():
    assert a.paths(graph())["V"]["state"] == "distinct"
    assert a.paths(graph())["V"]["line_ids"] == ["L", "L"]


def test_nonadjacent_parts_never_fill_single_ended_valve():
    e = graph()
    e[3] = ("PipingEnd2Conn", "orphan", "D")
    assert a.paths(e)["V"]["state"] == "one"
    assert a.paths(e[:2])["V"]["state"] == "none"
    assert a.paths(e[2:]).get("V") is None


@pytest.mark.parametrize("bad", [0, 2, 4])
def test_repeated_edge_cannot_supply_an_extra_port(bad):
    e = graph()
    assert a.paths(e + [e[bad]])["V"]["state"] == "multiple"


def test_wrong_owner_and_unknown_connections_do_not_pass():
    assert a.paths(graph() + [("PipingPortComposition", "B", "X")])["V"]["state"] == "multiple"
    assert a.paths(graph() + [("PipingPortComposition", "B", "X")])["X"]["state"] == "multiple"
    assert a.paths(graph()[:4])["V"]["line_ids"] == [None, None]


def test_inline_attachment_is_distinct_from_same_end_assignment():
    e = graph()
    e[3] = ("PipingEnd2Conn", "B", "C")
    assert a.paths(e)["V"]["state"] == "same_segment"
    e[2] = ("PipingTapOrFitting", "A", "C")
    assert a.paths(e)["V"]["state"] == "mixed"
    e[3] = ("PipingTapOrFitting", "B", "C")
    assert a.paths(e)["V"]["state"] == "inline"


def test_title_source_uses_real_text_and_original_number():
    row = {"number": "X-7", "title": "T"}
    assert (
        a.title_state(row, {"drawing_number": "X-7", "drawing_title": "Zone T"}, ["T", "Zone", "X-7"])
        == "present"
    )
    assert a.title_state(row, {"drawing_number": "X-7", "drawing_title": ""}, ["T", "X-7"]) == "missing"
    with pytest.raises(ValueError):
        a.title_state(row, {"drawing_number": "Y", "drawing_title": "T"}, ["T", "X-7"])
    with pytest.raises(ValueError):
        a.title_state(row, {"drawing_number": "X-7", "drawing_title": "Zone T"}, ["T", "X-7"])


def test_numbering_order_cannot_drop_the_suffix():
    loc = [{"text": "BV-0001101A", "handle": "1"}, {"text": "BV0001101B", "handle": "2"}]
    assert a.tag_index(loc) == {"BV0001101A": ["1"], "BV0001101B": ["2"]}
    with pytest.raises(ValueError):
        a.tag_index(loc + [loc[0]])
    assert len(a.tag_index(loc + [{"text": "BV0001101B", "handle": "3"}])["BV0001101B"]) == 2


def test_exposure_inventory_includes_new_parents_and_renamed_files(tmp_path):
    source = tmp_path / "renamed.dwg"
    source.write_bytes(b"AC1032example")
    known = {"dxf": "3" * 64, "dwg": "4" * 64, "parent": "5" * 64}
    updated = {"dxf": "6" * 64, "dwg": "7" * 64, "parent": a.qa.sha(source)}
    old = {"sheets": {"A": known}, "pilot": {"dwg": "8" * 64}, "denied": ["9" * 64]}
    every = a.exposure_set(old, {"B": updated}, {"a" * 64})
    assert len(every) == 9
    assert set(known.values()) | set(updated.values()) <= every
    report = a.screen(tmp_path, every)
    assert report["overlap"] == ["renamed.dwg"]
    assert not report["approved"] and not report["blind_verified"]
    source.write_bytes(b"AC1032other")
    other = a.screen(tmp_path, every)
    assert not other["overlap"] and not other["blind_verified"]
    (tmp_path / "duplicate.dwg").write_bytes(source.read_bytes())
    with pytest.raises(ValueError):
        a.screen(tmp_path, every)


@pytest.mark.parametrize(
    "name,content", [("a.dwg", b"DWG"), ("manual.pid", b"AC1032"), ("a.bak", b"AC1032")]
)
def test_no_unverified_or_mixed_holdout(tmp_path, name, content):
    (tmp_path / name).write_bytes(content)
    with pytest.raises(ValueError):
        a.screen(tmp_path, {"a" * 64})


def test_no_empty_unknown_pool(tmp_path):
    with pytest.raises(ValueError):
        a.exposure_set({"sheets": {}, "pilot": {}, "denied": []}, {}, set())
    with pytest.raises(ValueError):
        a.screen(tmp_path, set())
    with pytest.raises(ValueError):
        a.screen(tmp_path, {"0" * 64})


def test_invalid_scope_and_reference_approval():
    with pytest.raises(ValueError):
        a.validate({"A": {}}, {"A": {}}, {})
    with pytest.raises(ValueError):
        a.validate({}, {}, {})


def test_critical_missing_conditions():
    assert a.defects({"state": "none", "line_ids": []}, None, "", "", []) == [
        "connection",
        "diameter",
        "drawing",
        "tag",
        "type",
    ]
    assert a.defects({"state": "distinct", "line_ids": ["L", "L"]}, 1, "Ball valve", "4 in", [22]) == []
    assert "line" in a.defects(
        {"state": "distinct", "line_ids": [None, "L"]}, 1, "Ball valve", "4 in", [22]
    )
    assert "tag" in a.defects({"state": "distinct", "line_ids": ["L", "L"]}, 2, "Ball valve", "4 in", [22])


def test_real_report_shape_roundtrips_without_relaxing_equality(tmp_path):
    sample = {"sheets": {"sheet": {"valve": a.paths(graph())}}}
    path = tmp_path / "round.json"
    a.qa.save(path, sample)
    assert a.qa.load(path) == sample


def test_bad_inventory_cannot_relabel_an_unrelated_source():
    assert a.eligible("F01")
    assert a.eligible("F02-S023")
    for name in ("F02-S000", "F02-S024", "F03-S012", "F04-S062", "../F01", "F02-S99"):
        assert not a.eligible(name)


def test_report_changes_are_diagnosed_independently():
    edges = graph()
    route = a.paths(edges)["V"]
    assert a.defects(route, 1, "", "", []) == ["diameter", "drawing", "type"]
    assert a.defects(route, 1, "Ball valve", "4 in", [9]) == []
    assert a.defects(a.paths(edges + [edges[4]])["V"], 1, "Ball valve", "4 in", [9]) == ["connection"]


def test_known_material_never_clears_its_own_blind_flag(tmp_path):
    trial = tmp_path / "fresh.dwg"
    trial.write_bytes(b"AC1032renamed")
    result = a.screen(tmp_path, {a.qa.sha(trial)})
    assert result["overlap"] == ["fresh.dwg"] and not result["blind_verified"]
    with pytest.raises(ValueError):
        a.screen(tmp_path, {"not-a-digest"})


def test_reject_unknown_stock_and_malformed_title():
    with pytest.raises(ValueError):
        a.title_state(
            {"number": "A", "title": "T"}, {"drawing_number": "A", "drawing_title": 3}, ["A", "T"]
        )
    with pytest.raises(ValueError):
        a.title_state(
            {"number": "A", "title": "T"},
            {"drawing_number": "A", "drawing_title": "T"},
            ["A", "T", "T"][:1],
        )


def test_multiple_owners_do_not_disappear_from_paths():
    result = a.paths(graph() + [("PipingPortComposition", "A", "W")])
    assert result["W"]["state"] == result["V"]["state"] == "multiple"
    assert len(result["V"]["ports"]) == 2
