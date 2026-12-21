"""Counterexamples for independent #282 source title verification."""

import pytest
import title282 as t


def labels():
    return [
        ["Unit A", 921, 76, "TEXT"],
        ["Pump system", 920, 70, "TEXT"],
        ["P-1", 920, 49, "TEXT"],
        ["Pump system", 120, 470, "TEXT"],
        ["P-1", 120, 450, "TEXT"],
    ]


def audit(values=None, caption="Unit A Pump system", number="P-1", kind="process"):
    source = {"kind": kind, "title": "Pump system", "number": "P-1"}
    report = {"drawing_title": caption, "drawing_number": number}
    return t.check(source, report, labels() if values is None else values, [0, 0, 1000, 600])


def test_local_proof_handles_duplicate_text_without_certifying_engineering():
    result = audit()
    assert result["status"] == "stacked"
    assert result["approved"] is False
    assert result["body_matches"] == 2 and result["local_matches"] == 1
    assert result["number_hits"] == 2
    assert audit(caption="Pump system")["status"] == "literal"


@pytest.mark.parametrize(
    "where,x,y",
    [(0, 122, 476), (0, 920, 56), (0, 920, 70), (0, 921, 100), (1, 125, 470), (2, 40, 50), (2, 920, 180)],
)
def test_detached_wrong_side_or_missing_title_context(where, x, y):
    values = labels()
    values[where][1:3] = [x, y]
    assert audit(values)["status"] == "review"


def test_unrelated_or_empty_captions_are_not_accepted_by_substring():
    for title in [
        "Unit B Pump system",
        "system",
        "Pump system Unit A",
        "Unit APump system",
        "Unit A Pump system extra",
        "unit a pump system",
    ]:
        assert audit(caption=title)["status"] == "review"
    assert audit(caption="")["status"] == "missing"
    assert audit(number="P1")["status"] == "number_conflict"
    assert audit(values=[z for z in labels() if z[0] != "P-1"])["status"] == "number_conflict"


def test_repeated_prefix_or_title_near_number_is_ambiguous():
    for extra in [["Unit A", 920, 77, "TEXT"], ["Pump system", 921, 71, "TEXT"]]:
        assert audit(labels() + [extra])["status"] == "review"


def test_attributes_remain_missing_until_the_output_carries_the_title():
    a = labels()
    a[1][-1] = "ATTRIB"
    result = audit(a, caption="")
    assert result["status"] == "missing" and result["source_types"] == ["ATTRIB", "TEXT"]
    assert audit(a, caption="Pump system")["status"] == "literal"
    assert not audit(a, caption="Pump system")["approved"]


def test_independent_scale_and_translation():
    records = [[s, 3 * x - 550, 3 * y + 201, k] for s, x, y, k in labels()]
    got = t.check(
        {"number": "P-1", "title": "Pump system", "kind": "process"},
        {"drawing_number": "P-1", "drawing_title": "Unit A Pump system"},
        records,
        [-550, 201, 2450, 2001],
    )
    assert got["status"] == "stacked"


@pytest.mark.parametrize("bounds", [[0, 0, 0, 20], [0, 0, 1, float("nan")], [0, 0, 1], ["x", 0, 1, 2]])
def test_invalid_coordinates_and_limits(bounds):
    with pytest.raises(ValueError):
        t.check(
            {"number": "P-1", "title": "Pump system", "kind": "process"},
            {"drawing_number": "P-1", "drawing_title": "Pump system"},
            labels(),
            bounds,
        )
    with pytest.raises(ValueError):
        audit([*labels(), ["bad", True, 22, "TEXT"]])


def test_rollback_and_blind_cannot_be_asserted_from_matched_titles():
    assert audit(kind="legend")["status"] == "scope_pending"
    assert (
        t.check(
            {"kind": "process", "number": "P-1", "title": ""},
            {"drawing_number": "P-1", "drawing_title": "Unit A"},
            labels(),
            [0, 0, 1000, 600],
        )["status"]
        == "review"
    )
    assert (
        audit([z for z in labels() if z[0] != "Pump system"], caption="Pump system")["status"] == "review"
    )


def test_different_title_across_routes_is_not_a_pass():
    rows = {k: {"input": "dwg", "rc": 0, "title_block": {"drawing_number": "ABC-1"}} for k in t.fw.ROUTES}
    assert t.reported(rows, "dwg") == {"drawing_number": "ABC-1"}
    with pytest.raises(ValueError):
        t.reported(rows, "other")
    rows["dual1"]["title_block"]["drawing_number"] = "ABC-2"
    with pytest.raises(ValueError):
        t.reported(rows, "dwg")
    del rows["dual1"]
    with pytest.raises(ValueError):
        t.reported(rows, "dwg")


def test_failed_route_must_have_a_valid_receipt():
    rows = {k: {"input": "dwg", "rc": 0, "title_block": {"drawing_number": "A"}} for k in t.fw.ROUTES}
    rows["proof1"] = {"input": "dwg", "rc": 1, "failure": "plot", "files": {}}
    assert t.reported(rows, "dwg")["drawing_number"] == "A"
    rows["proof1"]["files"]["extra"] = 1
    with pytest.raises(ValueError):
        t.reported(rows, "dwg")


def test_seal_and_output_paths(tmp_path):
    from copy import deepcopy

    items = {k: tmp_path / k for k in ("derived", "audit", "pins", "lock", "out")}
    items["derived"].mkdir()
    for k in ("pins", "audit", "lock"):
        t.qa.save(items[k], {"stage": k})
    args = [word for k, v in items.items() for word in ("--" + k, str(v))]
    for k in ("pins", "audit", "lock"):
        args.extend(["--" + k + "-sha", t.qa.sha(items[k])])
    other = deepcopy(args)
    other[-1] = "f" * 64
    assert t.main(other) == 2 and not items["out"].exists()
    items["out"].write_text("retain", encoding="utf8")
    assert t.main(args) == 2
    assert items["out"].read_text(encoding="utf8") == "retain"


def test_unrelated_prefix_even_at_corner():
    a = labels()
    a[0][1] = 650
    assert audit(a)["status"] == "review"
    assert audit(caption="other Pump system")["status"] == "review"
