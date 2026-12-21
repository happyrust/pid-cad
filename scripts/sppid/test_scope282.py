"""Independent #282 scope and duplicate retirement tests, synthetic inputs only."""

from copy import deepcopy

import pair282 as qa
import pytest


def roster():
    items = [
        ("p/a.dwg", "a"),
        ("p/a.dxf", "b"),
        ("x/a.pid", "c"),
        ("x/a - 副本.pid", "c"),
        ("x/a_Data.xml", "d"),
        ("x/a_Meta.xml", "e"),
        ("x/a.dxf", "f"),
        ("x/a.pdf", "1"),
    ]
    return {
        "1": sorted(
            [{"rel": name, "size": 11, "sha256": code * 64} for name, code in items],
            key=lambda x: x["rel"].casefold(),
        ),
        "2": [{"rel": f"b/{i}.dat", "size": 1, "sha256": "a" * 64} for i in range(475)],
        "3": [
            {"rel": "a.zip", "size": 4, "sha256": "1" * 64},
            {"rel": "b.zip", "size": 2, "sha256": "2" * 64},
        ],
    }


def live(old):
    new = deepcopy(old)
    new["1"] = [q for q in new["1"] if "副本" not in q["rel"]]
    return new


def test_only_authorized_copy_removed_without_editing_the_archive():
    frozen = roster()
    current = live(frozen)
    updated = qa.retire_pilot_copy(frozen, current)
    assert len(frozen["1"]) == 8 and len(current["1"]) == 7
    assert "retired_copy" not in current
    assert qa.inventory_sizes(updated) == {"1": 7, "2": 475, "3": 2}
    assert updated["retired_copy"]["previous"] == qa.signature(frozen)
    assert qa.inventory_sizes(frozen)["1"] == 8
    with pytest.raises(ValueError):
        qa.inventory_sizes(current)


@pytest.mark.parametrize(
    "bad",
    [
        "wrong_copy",
        "wrong_hash",
        "missing_dwg",
        "retired_original",
        "swapped",
        "missing_xml",
        "new",
        "size",
        "rename",
        "dxf",
        "zip",
        "unrelated",
        "unchanged",
    ],
)
def test_removal_cannot_hide_other_drift(bad):
    old = roster()
    drop = next(q for q in old["1"] if "副本" in q["rel"])
    new = live(old)
    active = next(q for q in new["1"] if q["rel"].endswith(".pid"))
    if bad == "wrong_copy":
        drop["rel"] = "x/other.pid"
    if bad == "wrong_hash":
        drop["sha256"] = "f" * 64
    if bad == "missing_dwg":
        new["1"] = [q for q in new["1"] if not q["rel"].endswith(".dwg")]
    if bad == "retired_original":
        active["rel"] = drop["rel"]
    if bad == "swapped":
        active["sha256"] = "b" * 64
    if bad == "missing_xml":
        new["1"] = [q for q in new["1"] if not q["rel"].endswith("_Data.xml")]
    if bad == "new":
        new["1"].append(dict(active, rel="extra.pid"))
    if bad == "size":
        drop["size"] = 0
    if bad == "rename":
        active["rel"] = "x/z.pid"
    if bad == "dxf":
        new["1"][1]["size"] += 1
    if bad == "zip":
        new["3"][0]["sha256"] = "9" * 64
    if bad == "unrelated":
        new["2"][-1]["size"] += 1
    if bad == "unchanged":
        new = old
    with pytest.raises(ValueError):
        qa.retire_pilot_copy(old, new)


@pytest.mark.parametrize("bad", ["receipt", "retired", "other", "extra", "dup", "lost", "wrong_type"])
def test_new_index_is_bound_to_frozen_old_index(bad):
    old = roster()
    updated = qa.retire_pilot_copy(old, live(old))
    if bad == "receipt":
        updated["retired_copy"]["previous"] = "0" * 64
    if bad == "retired":
        updated["retired_copy"]["removed"]["rel"] = "x/a.pid"
    if bad == "other":
        updated["2"][3]["size"] += 1
    if bad == "extra":
        updated["unknown"] = []
    if bad == "dup":
        updated["1"].append(updated["retired_copy"]["removed"])
    if bad == "lost":
        del updated["retired_copy"]
    if bad == "wrong_type":
        updated["retired_copy"] = True
    with pytest.raises(ValueError):
        qa.inventory_sizes(updated)


def test_working_directory_requires_explicit_migration(tmp_path):
    roots = {key: tmp_path / key for key in ("1", "2", "3")}
    items = roster()
    for key, values in items.items():
        for j, row in enumerate(values):
            path = roots[key] / row["rel"]
            if key == "2" and j < 4:
                path = path.with_suffix(".dwg")
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes((key + ("same" if path.suffix == ".pid" else str(j))).encode())
    old = qa.catalog(roots)
    (roots["1"] / "x/a - 副本.pid").unlink()
    with pytest.raises(ValueError):
        qa.catalog(roots)
    updated = qa.catalog(roots, previous=old)
    assert len(updated["1"]) == 7 and len(qa.verify_sources(updated, roots)[0]) == 4
    with pytest.raises(ValueError):
        qa.verify_sources(old, roots)
    with pytest.raises(ValueError):
        qa.catalog(roots, previous=updated)
    (roots["1"] / "x/a.pid").write_bytes(b"replacement")
    with pytest.raises(ValueError):
        qa.verify_sources(updated, roots)


def test_scope_respects_titles_and_does_not_overwrite_legacy():
    import scope282 as scope

    for kind, label, expected in [
        ("process", "冷却工艺及自控流程图", "process"),
        ("flow", "工艺流程图", "flow"),
        ("principle", "工艺原理流程图", "excluded"),
        ("balance", "物料平衡表", "excluded"),
        ("legend", "", "excluded"),
        ("legend", "工艺流程图", "conflict"),
        ("flow", "辅助系统", "conflict"),
        ("unknown", "", "conflict"),
    ]:
        row = {"kind": kind, "title": label}
        assert scope.classify(row) == expected
        assert row == {"kind": kind, "title": label}


def test_version_selection_only_with_title_number_and_distinguishing_fields():
    import scope282 as scope

    sheet = {"number": "P-1", "title": "加热单元", "revision": "0", "date": "2025.01.02"}
    base = {"number": "P-1", "title": "车间 加热单元", "revision": "0", "date": "2025-01-02"}
    other = dict(base, revision="A", date="2025-01-01")
    assert scope.version_evidence(sheet, base) == "both"
    assert scope.version_evidence(sheet, other) == "conflict"
    assert scope.version_evidence(sheet, dict(base, date="2026-01-02")) == "conflict"
    assert scope.version_evidence(sheet, dict(base, revision=None)) == "date"
    assert scope.version_evidence(sheet, dict(base, date=None)) == "revision"
    assert scope.version_evidence(sheet, dict(base, date=None, revision=None)) == "unverified"
    assert scope.version_evidence(sheet, dict(base, number="P1")) == "number_review"
    assert scope.version_evidence(sheet, dict(base, title="加热机组")) == "title_review"
    assert scope.version_evidence(sheet, dict(base, number="P-2")) == "number_conflict"
    assert scope.version_evidence(sheet, dict(base, date="2025-02-30")) == "invalid_date"


def test_versions_cannot_be_chosen_by_newest_timestamp():
    import scope282 as scope

    sheet = {"number": "P-1", "title": "泵组", "revision": "A", "date": None}
    row = {"number": "P-1", "title": "泵组", "revision": "A", "date": None}
    assert scope.narrow(sheet, {"old": row, "next": dict(row, revision="B")}) == ["old"]
    assert scope.narrow(sheet, {"old": row, "next": dict(row, saved="2030-03-01")}) == ["next", "old"]
    assert scope.narrow(sheet, {"old": row, "extra": dict(row, revision=None)}) == ["extra", "old"]
    assert scope.narrow(sheet, {"old": dict(row, revision="0")}) == []
    assert scope.narrow(sheet, {"old": dict(row, number="P1")}) == []
    assert scope.narrow(sheet, {"old": dict(row, title="别的泵")}) == []


@pytest.mark.parametrize(
    "token", ["2026.07.05", "2026-07-05", "2026/7/5", "2026年7月5日", "2026,07,05", "2026，7，5"]
)
def test_card_date_forms(token):
    import scope282 as scope

    assert scope.card_date(token) == "2026-07-05"
    for raw in ["2026-02-29", "2026", "2026-1", "from 2026.07.05", "2026-01/01"]:
        with pytest.raises(ValueError):
            scope.card_date(raw)


def test_title_fields_keep_missing_as_missing():
    import scope282 as scope

    assert scope.card_date("") is None
    assert scope.card_date(None) is None
    assert (
        scope.version_evidence({"number": "", "title": "x"}, {"number": "", "title": "x"})
        == "number_conflict"
    )
    assert (
        scope.version_evidence({"number": "A", "title": ""}, {"number": "A", "title": "x"})
        == "title_review"
    )
    assert (
        scope.version_evidence(
            {"number": "A", "title": "x", "revision": "0"},
            {
                "number": "A",
                "title": "x",
                "revision": None,
                "saved": "2026-01-01",
                "meta_date": "2026-01-01",
            },
        )
        == "unverified"
    )


def test_date_in_title_block_only():
    import scope282 as scope

    rows = [["日期", 830, 19, "TEXT"], ["2012,05,15", 860, 20, "TEXT"], ["2022.10.02", 310, 640, "TEXT"]]
    assert scope.source_date(rows, [0, 0, 1000, 700]) == ("2012-05-15", "label")
    assert scope.source_date(rows + [rows[1]], [0, 0, 1000, 700]) == ("2012-05-15", "label")
    assert scope.source_date([["2025.02.03", 930, 35, "ATTRIB"]], [0, 0, 1000, 700]) == (
        "2025-02-03",
        "attribute",
    )
    assert scope.source_date(rows[2:], [0, 0, 1000, 700]) == (None, "missing")
    assert scope.source_date(rows + [["2022.10.02", 870, 20, "TEXT"]], [0, 0, 1000, 700]) == (
        None,
        "ambiguous",
    )


def test_title_geometry_keeps_order_and_requires_locality():
    import scope282 as scope

    sheet = {"title": "工艺流程图", "number": "A-123"}
    labels = [
        ["A-123", 921, 25, "TEXT"],
        ["工艺流程图", 910, 60, "TEXT"],
        ["气体分离单元", 909, 78, "TEXT"],
        ["压缩机站", 901, 93, "TEXT"],
        ["外部图", 302, 75, "TEXT"],
    ]
    result = scope.card_titles(sheet, labels, [0, 0, 1000, 700])
    assert result == ["压缩机站气体分离单元工艺流程图", "气体分离单元工艺流程图", "工艺流程图"]
    assert scope.card_titles(sheet, labels[:-2] + [["另一个单元", 910, 78, "TEXT"]], [0, 0, 1000, 700]) == [
        "工艺流程图"
    ]
    assert scope.card_titles(sheet, labels[1:], [0, 0, 1000, 700]) == []


def test_version_matching_does_not_convert_an_ambiguous_pair_to_an_approval():
    import scope282 as scope

    source = {"number": "X-1", "title": "工艺流程图", "revision": "A", "date": "2025.02.03"}
    base = {"number": "X-1", "title": "机组一工艺流程图", "revision": "A", "date": "2025.02.03"}
    assert scope.narrow(source, {"R001": base, "R002": base}) == ["R001", "R002"]
    assert scope.version_evidence(source, dict(base, date="2025.03.04")) == "conflict"
    assert scope.version_evidence(source, dict(base, revision="a")) == "conflict"
    assert scope.version_evidence(source, dict(base, title="机组一工艺流程图修改版")) == "title_review"


def test_rebind_rejects_disconnected_previous_inventory(tmp_path):
    old = roster()
    good = qa.retire_pilot_copy(old, live(old))
    old["3"][0]["size"] += 100
    import reconcile282 as rc

    with pytest.raises(ValueError):
        rc.rebind_catalog(old, good)


def test_catalog_cli_requires_the_previously_held_digest(tmp_path):
    before = tmp_path / "prior.json"
    qa.save(before, roster())
    args = [
        "catalog",
        "--sq1",
        str(tmp_path / "one"),
        "--sq2",
        str(tmp_path / "two"),
        "--sq3",
        str(tmp_path / "three"),
        "--out",
        str(tmp_path / "result"),
        "--retire-copy-from",
        str(before),
    ]
    assert qa.main(args) == 2
    assert qa.main(args + ["--previous-sha", "0" * 64]) == 2
    assert not (tmp_path / "result").exists()


def test_old_registration_is_a_hint_only_when_number_conflicts():
    import scope282 as scope

    raw = {"kind": "flow", "number": "PX-33", "title": "工艺流程图", "revision": None}
    printed = {"drawing_number": "PX-33", "drawing_title": "工艺流程图"}
    labels = [
        ["PX-33", 930, 25, "TEXT"],
        ["工艺流程图", 910, 60, "TEXT"],
        ["A/B单元", 909, 78, "TEXT"],
        ["日期", 832, 22, "TEXT"],
        ["2024,05,06", 869, 22, "TEXT"],
    ]
    refs = {
        "R003": {
            "number": "PY-33",
            "title": "AB单元工艺流程图",
            "date": "2024-05-06",
            "revision": None,
            "xml_revision": "0",
            "editions": {},
            "issues": [],
        }
    }
    effect = scope.assess_sheet(raw, [], labels, [0, 0, 1000, 700], printed, refs)
    assert effect["candidate"] is None and effect["basis"] == "number_conflict"
    assert effect["hint"] == "R003" and effect["title_basis"] == "punctuation"
    assert effect["date_match"] == "same" and effect["versions"] == [] and not effect["approved"]


def test_title_disagreement_or_mixed_editions_never_selects_a_release():
    import scope282 as scope

    sheet = {"kind": "flow", "number": "PX-33", "title": "工艺流程图", "revision": None}
    report = {"drawing_number": "PX-33", "drawing_title": "工艺流程图"}
    labels = [
        ["PX-33", 930, 25, "TEXT"],
        ["工艺流程图", 910, 60, "TEXT"],
        ["设备单元", 909, 78, "TEXT"],
        ["日期", 832, 22, "TEXT"],
        ["2024,05,06", 869, 22, "TEXT"],
    ]
    rec = {"number": "PX-33", "title": "设备单元工艺流程图", "date": None, "revision": None}
    refs = {
        "R1": {
            **rec,
            "date": "2024-05-06",
            "xml_revision": "0",
            "editions": {"a": rec, "b": rec},
            "issues": [],
        }
    }
    x = scope.assess_sheet(sheet, [], labels, [0, 0, 1000, 700], report, refs)
    assert "multiple_editions" in x["review"] and x["versions"] == ["a", "b"]
    assert not x["approved"]
    refs["R2"] = dict(refs["R1"], number="PY-99")
    refs["R1"]["title"] = "其他单元工艺流程图"
    y = scope.assess_sheet(sheet, [], labels, [0, 0, 1000, 700], report, refs)
    assert "title_conflict" in y["review"] and not y["versions"]


def test_excluded_diagnostics_stay_visible_and_do_not_hide_process_failures():
    import scope282 as scope

    rows = {}
    for kind, count in (("process", 93), ("flow", 1), ("excluded", 10)):
        for i in range(count):
            rows[kind + str(i)] = {
                "scope": kind,
                "candidate": None,
                "bindings": 2,
                "date": None,
                "alerts": [],
            }
    rows["flow0"]["alerts"] = ["title_review"]
    rows["excluded0"]["alerts"] = ["proof_failed"]
    for i in (1, 2, 3):
        rows["excluded" + str(i)]["alerts"] = ["items_skipped"]
    results = scope.summarize(rows)
    assert results["legacy"]["total"] == 93 and results["core"]["total"] == 94
    assert results["core"]["alerts"] == {"title_review": 1}
    assert "expanded" not in results and "principle" not in results
    assert results["excluded"]["total"] == 10
    assert results["core"]["bindings"] == 188
    assert results["core"]["total"] + results["excluded"]["total"] == len(rows)
    assert results["excluded"]["alerts"] == {"proof_failed": 1, "items_skipped": 3}
    rows["flow0"]["scope"] = "excluded"
    with pytest.raises(ValueError):
        scope.summarize(rows)


def test_repeated_title_dates_are_kept_and_different_date_cannot_collapse_a_version():
    import scope282 as scope

    item = {"number": "B-01", "title": "工艺流程图", "date": "2026,05,01", "revision": "0"}
    assert scope.narrow(
        item, {"old": dict(item, date="2025.05.01"), "new": dict(item, date="2026.05.01")}
    ) == ["new"]
    assert scope.source_date([["2024,07,15", 830, 14, "TEXT"]], [0, 0, 1000, 550]) == (None, "missing")


def test_bracket_and_slash_differences_do_not_silently_change_title():
    import scope282 as scope

    assert scope.norm("甲/乙") != scope.norm("甲乙")
    assert scope.norm("甲(一)") != scope.norm("甲一")
    assert scope.norm("A B") == "AB"
    assert scope.norm("A1") != scope.norm("A01")


def test_scope_counts_do_not_drop_preexisting_failures():
    import scope282 as scope

    label = {"number": "X1", "title": "物料平衡表", "kind": "balance", "revision": None}
    result = scope.assess_sheet(label, ["items_skipped"], [], [0, 0, 1, 1], {}, {})
    assert result["alerts"] == ["items_skipped"] and result["scope"] == "excluded"
    assert not result["approved"]
    missing = {"number": "X1", "title": "工艺流程图", "kind": "flow", "revision": "A"}
    result = scope.assess_sheet(
        missing,
        [],
        [["X1", 90, 4, "ATTRIB"], ["工艺流程图", 88, 8, "ATTRIB"]],
        [0, 0, 100, 100],
        {"drawing_number": "X1"},
        {},
    )
    assert (
        result["scope"] == "flow"
        and result["output_title"] == "missing"
        and result["alerts"] == ["title_review"]
    )


def test_pilot_removal_and_new_catalog_are_bound_to_previous_issued_dossier():
    import reconcile282 as rc

    old = roster()
    current = qa.retire_pilot_copy(old, live(old))
    assert rc.rebind_catalog(old, current) is current
    current["retired_copy"]["removed"]["sha256"] = "1" * 64
    with pytest.raises(ValueError):
        rc.rebind_catalog(old, current)


def test_invalid_inventory_or_timestamp_fails_closed():
    import scope282 as scope

    for bad in (None, [], {"1": [], "2": []}, {"1": [], "2": [], "3": [], "retired_copy": {"removed": {}}}):
        with pytest.raises(ValueError):
            qa.inventory_sizes(bad)
    raw = {"number": "X-1", "title": "单元", "revision": "1", "date": "2024-08-01"}
    with pytest.raises(ValueError):
        list(scope.positions([["A", 12, 2, "TEXT"]], [0, 0, 10, 10]))
    assert scope.version_evidence(raw, {**raw, "date": "2024-08-99"}) == "invalid_date"


def test_no_version_selection_for_ambiguous_title_or_same_number():
    import scope282 as scope

    a = {"title": "工艺流程图", "number": "A-01", "kind": "flow", "revision": "A"}
    b = {
        "title": "工艺流程图",
        "number": "A-01",
        "date": None,
        "revision": None,
        "xml_revision": "0",
        "issues": [],
        "editions": {},
    }
    c = scope.assess_sheet(
        a,
        [],
        [["A-01", 93, 5, "TEXT"], ["工艺流程图", 90, 8, "TEXT"]],
        [0, 0, 100, 100],
        {"drawing_number": "A-01", "drawing_title": "工艺流程图"},
        {"a": b, "b": b},
    )
    assert c["basis"] == "ambiguous" and c["candidate"] is None and not c["approved"]


def test_untrusted_scope_cannot_become_exclusion():
    import scope282 as scope

    assert scope.classify({"kind": "legend", "title": "车间工艺流程图"}) == "conflict"
    assert scope.classify({"kind": "flow", "title": "工艺原理流程图"}) == "conflict"
    assert scope.classify({"kind": "balance", "title": "管道流程图"}) == "conflict"
    with pytest.raises(ValueError):
        scope.summarize({})


def test_principle_exclusion_keeps_diagnostics_and_skips_smart_pairing():
    import scope282 as scope

    frame = {"kind": "principle", "title": "工艺原理流程图", "number": "F-009", "revision": "0"}
    report = {"drawing_number": "F-009", "drawing_title": frame["title"]}
    result = scope.assess_sheet(frame, ["items_skipped"], [], [0, 0, 1, 1], report, {})
    assert result["scope"] == "excluded" and not result["approved"]
    assert result["alerts"] == ["items_skipped"]
    assert "candidate" not in result and "review" not in result
    assert result["source_title"] == frame["title"]
    # Changing only the class or only the caption must not exclude a process drawing.
    assert scope.classify(dict(frame, title="工艺流程图")) == "conflict"
    assert scope.classify(dict(frame, kind="process")) == "conflict"
    assert scope.classify(dict(frame, kind="flow", title="工艺流程图")) == "flow"
