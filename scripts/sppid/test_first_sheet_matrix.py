"""Evidence matrix checks rely on no engineering data in the source tree."""

import pytest
from first_sheet_matrix import (
    bundle_digest,
    cases,
    check_owners,
    check_routes,
    cross_check,
    inspect_result,
    tally_positions,
    verify_tag_pool,
)
from verify_split_exports import SUFFIXES, digest


def test_matrix_distinguishes_branches_modes_rounds_and_formats():
    idx = [dict(round=n, fmt=f, mode=m, route=r) for n, f, m, r in cases()]
    check_routes(idx)
    assert len(idx) == 40
    for v in [
        idx[1:],
        idx + [idx[0]],
        idx[:-1] + [idx[0]],
        idx[:-1] + [{**idx[-1], "route": "previous"}],
    ]:
        with pytest.raises(ValueError):
            check_routes(v)


def test_no_wrong_bundle_or_reused_digest(tmp_path):
    files = {}
    for suffix in SUFFIXES:
        obj = tmp_path / ("X" + suffix)
        obj.write_text(suffix, encoding="ascii")
        files[obj.name] = digest(obj)
    pid = tmp_path / "X.pid"
    bundle_digest(pid, files)
    (tmp_path / "another.pid").write_bytes(b"x")
    with pytest.raises(ValueError):
        bundle_digest(pid, files)
    (tmp_path / "another.pid").unlink()
    (tmp_path / "X_Data.xml").write_text("changed", encoding="ascii")
    with pytest.raises(ValueError):
        bundle_digest(pid, files)


def test_tag_pool_preserves_suffix_and_owner():
    raw = [dict(tag="BV1000B"), dict(tag="GLV1000A")]
    actual = ["BV1000C", "GLV1000A"]
    verify_tag_pool(raw, actual, ["BV1000B", "BV1000C"])
    for v in [["BV1000A", "GLV1000A"], actual + actual[:1], actual[:-1]]:
        with pytest.raises(ValueError):
            verify_tag_pool(raw, v, ["BV1000B", "BV1000C"])


def test_position_roundtrip_retains_two_equal_tags_as_two_distinct_hosts():
    samples = {"A": dict(owner=2, state="owned_rows"), "B": dict(owner=3, state="owned_rows")}
    assert tally_positions(samples) == dict(assigned=2, unresolved=0)
    assert tally_positions({**samples, "B": dict(state="ambiguous", owner=None)})["unresolved"] == 1
    with pytest.raises(ValueError):
        tally_positions({**samples, "B": samples["A"]})


def test_disagreeing_source_contents_and_axis_must_fail():
    source = dict(
        id="V01", tag="BV1234A", text="A", members=["1", "2"], axis="horizontal", center=[1.0, 1.0]
    )
    sym = dict(
        sppid_class="PIDPipingComponent",
        tag="BV1234A",
        tag_handles=[10],
        member_handles=[1, 2],
        at=[1.0, 1.0],
    )
    model = dict(
        placement_axis="horizontal",
        placement={"at": [0.001, 0.001], "symbol": "Piping/Valves/2 Way Common/Ball Valve Type 2.sym"},
        model_code="Ball valve",
    )
    frame = dict(scale=0.001, shift=[0.0, 0.0])
    assert check_owners({**source, "family": "BV"}, model, sym, frame)["view"] == 2
    for change in [
        dict(tag_handles=[12]),
        dict(tag="BV1234B"),
        dict(member_handles=[2, 3]),
        dict(at=[1, 2]),
    ]:
        with pytest.raises(ValueError):
            check_owners({**source, "family": "BV"}, model, {**sym, **change}, frame)
    with pytest.raises(ValueError):
        check_owners({**source, "family": "BV"}, {**model, "placement_axis": "vertical"}, sym, frame)


def test_branch_disappears_without_misreporting_as_other_end():
    result = {
        "rows": [
            {"id": "V07", "side": "left", "flags": ["lost_peer", "peer_class"]},
            {"id": "V11", "side": "lower", "flags": ["lost"]},
        ],
        "network": {"lost": ["1"], "added": []},
    }
    marks = inspect_result(result)
    assert marks["lost_peer"] == ["V07.left"] and marks["lost"] == ["V11.lower"]
    assert marks["missing_branches"] == 1 and not marks["consistent"]
    assert inspect_result(
        dict(rows=[dict(id="V01", side="upper", flags=["same"])], network=dict(lost=[], added=[]))
    )["consistent"]


def test_regression_summary_must_include_host_evidence_not_only_counts():
    row = dict(
        valves=[dict(id="A", model_code="Ball valve", nominal="100 mm", placement_axis="vertical")],
        labels={"V01": [dict(display="single", kind="PIDPipingComponent")]},
        counts={},
    )
    assert cross_check(row, row)
    assert not cross_check(
        row, {**row, "labels": {"V01": [dict(display="incomplete", kind="PIDPipingComponent")]}}
    )


def test_reuse_across_rounds_and_modes_rejected_even_when_outputs_are_identical():
    from first_sheet_matrix import check_storage

    a = dict(pid="/offline/a/X.pid", snapshot={"path": "/snap/a.json"})
    b = dict(pid="/offline/b/X.pid", snapshot={"path": "/snap/b.json"})
    check_storage([a, b])
    for mixed in [dict(b, pid=a["pid"]), dict(b, snapshot=a["snapshot"])]:
        with pytest.raises(ValueError):
            check_storage([a, mixed])


def test_coverage_is_bound_by_the_actual_model_and_nominal_values():
    from first_sheet_matrix import review_fields

    v = dict(graphic=123, model="V", full_tag="BV001A", model_code="Ball valve", nominal="50 mm")
    c = dict(
        uid="V",
        tag="BV001A",
        graphic_oids=[123],
        model_value="Ball valve",
        diameter_value="50 mm",
        unverified_required=["pending"],
        issues=[],
    )
    assert review_fields([v], [c]) == {"unverified": 1, "issues": 0}
    for bad in [
        dict(uid="W"),
        dict(graphic_oids=[124]),
        dict(tag="BV001B"),
        dict(model_value="Globe valve"),
        dict(diameter_value="80 mm"),
    ]:
        with pytest.raises(ValueError):
            review_fields([v], [{**c, **bad}])
    with pytest.raises(ValueError):
        review_fields([v], [c, c])


def test_switching_models_with_valid_links_still_requires_owned_text_and_untouched_controls():
    from first_sheet_matrix import label_delta

    source = dict(
        attrs={"1": dict(model="m", rep="r", tag="BV1111A", row=1)},
        texts={"10": dict(value="BV1111A", owner=1, pos=[1, 2])},
        lines={},
        placements={},
        labels=[],
    )
    edit = dict(
        attrs={"1": dict(model="m2", rep="r2", tag="BV1111B", row=1)},
        texts={"10": dict(value="BV1111B", owner=1, pos=[1, 2])},
        lines={},
        placements={},
        labels=[],
    )
    assert label_delta(source, edit, ["BV1111A", "BV1111B"]) == "1"
    for wrong in [
        dict(lines={"new": []}),
        dict(texts={"10": dict(value="BV1111B", owner=2, pos=[1, 2])}),
        dict(labels=[1]),
        dict(texts={"10": dict(value="BV1111B", owner=1, pos=[1, 3])}),
        dict(attrs={"1": dict(model="m2", rep="r2", tag="BV1111B", row=5)}),
    ]:
        with pytest.raises(ValueError):
            label_delta(source, {**edit, **wrong}, ["BV1111A", "BV1111B"])


def test_source_split_coverage_is_independent_of_native_owner():
    from first_sheet_matrix import source_rows

    source = {"bubbles": [{"raw": ["PT", "AB"], "tag": "PT-AB", "labels": ["F", "10"], "circle": "2"}]}
    record = dict(
        tag="PT-AB", tag_handles=[15, 16], member_handles=[2, 15, 16], sppid_class="PIDInstrument"
    )
    labels = {"B01": dict(owner=12, kind="PIDInstrument", state="owned_rows")}
    assert source_rows(source, {"symbols": [record]}, labels)["B01"]["linked"]
    for bad in [
        dict(tag="PT-BA"),
        dict(tag_handles=[]),
        dict(member_handles=[15, 16]),
        dict(sppid_class="PIDInlineInstrument"),
    ]:
        assert not source_rows(source, {"symbols": [{**record, **bad}]}, labels)["B01"]["linked"]
    assert not source_rows(source, {"symbols": [record, record]}, labels)["B01"]["linked"]


def test_matrix_cannot_substitute_an_identical_control_edit_or_change_one_round():
    from first_sheet_matrix import check_edits

    rows = []
    for n, fmt, mode, route in cases():
        item = dict(round=n, fmt=fmt, mode=mode, route=route)
        if route in {"edit", "working"}:
            item["edit"] = ["BV1234A", "BV1234B"] if route == "edit" else ["BV1235A", "BV1235B"]
        rows.append(item)
    check_edits(rows)
    for edits in (["BV1234A", "BV1234B"], None, ["BV1235A", "BV1235C"]):
        with pytest.raises(ValueError):
            check_edits([*rows[:-1], {**rows[-1], "edit": edits}])
    with pytest.raises(ValueError):
        check_edits(
            [{**v, "edit": ["BV1234A", "BV1234B"]} if v["route"] == "working" else v for v in rows]
        )


def test_distinct_path_names_do_not_prove_independent_trials(tmp_path):
    from first_sheet_matrix import check_storage

    a = tmp_path / "A.pid"
    b = tmp_path / "B.pid"
    a.write_bytes(b"one artifact")
    b.hardlink_to(a)
    with pytest.raises(ValueError):
        check_storage(
            [dict(pid=str(p), snapshot={"path": str(p.with_suffix(".json"))}) for p in (a, b)]
        )


def test_different_arms_with_the_same_branch_count_are_reported():
    change = dict(arms=[{"direction": "up", "flags": ["line", "dn"]}])
    result = dict(rows=[], network=dict(lost=[], added=[], changed=[change]))
    report = inspect_result(result)
    assert report["changed_branches"] == report["changed_arms"] == 1
    assert not report["consistent"]
