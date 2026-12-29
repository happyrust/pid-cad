import copy

import pytest
from first_sheet_inputs import pairs, tally, validate_split
from verify_split_exports import digest


def test_pairs_do_not_infer_identity_or_geometry_from_the_filename():
    rows = [("F01.dwg", "1" * 64), ("F01.dxf", "2" * 64)]
    assert list(pairs(rows)) == ["F01"]
    for bad in [
        rows[:1],
        rows * 2,
        [rows[0], ("F01.dxf", "1" * 64)],
        [rows[0], ("F02.dxf", "2" * 64)],
        [("../F01.dwg", "3" * 64)],
    ]:
        with pytest.raises(ValueError):
            pairs(bad)


def test_unlabelled_is_a_separate_flag():
    row = {
        "sheet": "F01",
        "bodies": "3",
        "held": "1",
        "suggested": "2",
        "duplicate_groups": "0",
        "duplicate_hits": "0",
    }
    for family in ("GV", "GLV", "BV"):
        row.update(
            {
                family + "_labeled": str(int(family != "GV")),
                family + "_body_missing": str(int(family == "GV")),
            }
        )
    report = tally([row], {"F01": {}})
    assert report["without_duplicate_with_unlabeled"] == 1 and report["duplicate_sheets"] == 0
    for key in ("duplicate_hits", "bodies", "GLV_body_missing", "held", "suggested"):
        with pytest.raises(ValueError):
            tally([{**row, key: "6"}], {"F01": {}})


def test_plan_checks_source_bytes_twin_files_and_extras(tmp_path):
    source = tmp_path / "input.dwg"
    source.write_bytes(b"source")
    root = tmp_path / "split"
    root.mkdir()
    a, b = root / "first.dwg", root / "first.dxf"
    a.write_bytes(b"dwg")
    b.write_bytes(b"dxf")
    original = {digest(source): source}
    frozen = {"F01": {"dwg": digest(a), "dxf": digest(b)}}
    row = dict(
        stem="first",
        included=True,
        sha256=digest(a),
        dxf_sha256=digest(b),
        sheet=dict(kind="process", bounds=[0, 0, 2, 2], frame_handles=[1]),
    )
    plan = dict(
        version=1,
        excluded=0,
        sources=[
            dict(
                source=str(source),
                source_sha256=digest(source),
                outside=[],
                unlocated=[],
                external_blocks=[],
                paper_space=[],
                sheets=[row],
            )
        ],
    )
    assert validate_split(plan, original, root, frozen)["same_pair"] == 1
    drift = copy.deepcopy(frozen)
    drift["F01"]["dwg"] = "0" * 64
    assert validate_split(plan, original, root, drift)["different_pair"] == 1
    for target in (source, a, b, root / "stale.dwg"):
        previous = target.read_bytes() if target.exists() else None
        target.write_bytes(b"bad")
        with pytest.raises(ValueError):
            validate_split(plan, original, root, frozen)
        if previous:
            target.write_bytes(previous)


def test_name_conflict_or_extra_pair_must_not_be_counted(tmp_path):
    from first_sheet_inputs import pairs

    rows = [("F01.dwg", "1" * 64), ("F01.dxf", "2" * 64), ("F02.dwg", "3" * 64), ("F02.dxf", "4" * 64)]
    assert len(pairs(rows)) == 2
    with pytest.raises(ValueError):
        pairs(rows + [("F01.dxf", "4" * 64)])
    with pytest.raises(ValueError):
        pairs(rows + [("F03.dwg", "1" * 64), ("F03.dxf", "2" * 64)])
    with pytest.raises(ValueError):
        pairs(
            [("F01.dwg", "1" * 64), ("F01.dxf", "2" * 64), ("F02.dwg", "1" * 64), ("F02.dxf", "3" * 64)]
        )


def test_unverified_and_malformed_table_counts():
    row = {
        "sheet": "F01",
        "bodies": "3",
        "held": "1",
        "suggested": "2",
        "duplicate_groups": "1",
        "duplicate_hits": "2",
        "engineering_truth": "unverified",
    }
    for family in ("GV", "GLV", "BV"):
        row.update(
            {
                family + "_labeled": str(int(family != "GV")),
                family + "_body_missing": str(int(family == "GV")),
            }
        )
    assert tally([row], {"F01": {}})["suggested"] == 2
    for changes in [
        dict(engineering_truth="approved"),
        dict(duplicate_hits="1"),
        dict(duplicate_hits="3"),
        dict(held="0", suggested="3"),
        dict(suggested="02"),
    ]:
        with pytest.raises(ValueError):
            tally([{**row, **changes}], {"F01": {}})
