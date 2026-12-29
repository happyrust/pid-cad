"""Offline examples for #272. No native property or project data is required."""
from copy import deepcopy

import pytest

from valve_inheritance import (
    SIZE, compare_snapshots, diagnose, main, read_json, review_replay, review_rules,
)


@pytest.fixture(params=["VALVE_GATE", "VALVE_GLOBE", "VALVE_BALL"])
def case(request):
    return {
        "kind": request.param, "tag_status": "unique",
        "props": {"公称直径": "DN50", "_source_reused": True},
        "ends": [
            {"side": side, "run": "A", "role": "main", "medium": "process",
             "connected": True, "diameter": "DN50"}
            for side in ("End1", "End2")
        ],
    }


def test_agreement_is_observation_only(case):
    before = deepcopy(case)
    assert diagnose(case) == ["consistent"]
    assert case == before
    del case["props"]["公称直径"]
    assert diagnose(case) == ["missing"]
    assert "公称直径" not in case["props"]


@pytest.mark.parametrize("changes,expected", [
    ({"diameter": "DN80"}, "same_run_conflict"),
    ({"diameter": '2"'}, "unit_mismatch"),
    ({"diameter": None}, "end_size_unverified"),
    ({"diameter": "DN0"}, "end_size_unverified"),
    ({"role": "branch", "diameter": "DN25"}, "main_branch_conflict"),
    ({"role": "branch"}, "main_branch_boundary"),
    ({"run": "B", "diameter": "DN25"}, "reducing_unverified"),
    ({"run": "B"}, "distinct_runs"),
    ({"role": "unknown"}, "topology_unverified"),
    ({"run": ""}, "topology_unverified"),
    ({"medium": "signal"}, "non_process"),
    ({"medium": "nozzle"}, "non_process"),
    ({"side": "Tap"}, "ends_unverified"),
    ({"side": "End1"}, "ends_unverified"),
    ({"connected": False}, "topology_unverified"),
    ({"connected": "true"}, "topology_unverified"),
])
def test_boundary_in_either_order(case, changes, expected):
    case["ends"][1].update(changes)
    assert expected in diagnose(case)
    case["ends"].reverse()
    assert expected in diagnose(case)
    assert "consistent" not in diagnose(case)


def test_branch_pair_uses_own_size(case):
    for end in case["ends"]:
        end.update(role="branch", diameter="DN25")
    assert "valve_conflict" in diagnose(case)
    case["props"]["公称直径"] = "DN25"
    assert diagnose(case) == ["consistent"]


@pytest.mark.parametrize("value", ["DN50", "DN25", "", "  ", None])
def test_preserve_manual_value_or_clear_even_with_conflict(case, value):
    props = case["props"]
    props["__overrides"] = ["公称直径"]
    if value is None:
        del props["公称直径"]
    else:
        props["公称直径"] = value
    before = deepcopy(case)
    assert "manual_protected" in diagnose(case)
    if value == "DN25":
        assert "valve_conflict" in diagnose(case)
    case["ends"][0]["diameter"] = "DN80"
    assert {"manual_protected", "same_run_conflict"} <= set(diagnose(case))
    assert props == before["props"]


def test_unrelated_mark_and_ambiguous_tag(case):
    case["props"]["__overrides"] = ["_valve_model"]
    assert "manual_protected" not in diagnose(case)
    case["tag_status"] = "contested"
    assert "tag_unverified" in diagnose(case)
    assert "consistent" not in diagnose(case)


def test_manual_clear_and_reuse_on_reopen(case):
    original = case["props"]
    edited = dict(original, 公称直径="", __overrides=["公称直径"])
    assert not compare_snapshots(edited, deepcopy(edited))
    assert not compare_snapshots(original, deepcopy(original))
    reopened = dict(original, _source_reused="true")
    assert set(compare_snapshots(edited, reopened)) == {
        "diameter_changed", "override_changed", "reuse_changed"
    }

def test_exact_units_and_unspecified_cases(case):
    for end in case["ends"]:
        end["diameter"] = '1-1/2"'
    case["props"][SIZE] = "1.5 in"
    assert diagnose(case) == ["consistent"]
    for bad in ["1/3 in", "1/0 in", "50", "0 in", 50, True]:
        case["props"][SIZE] = bad
        assert "valve_size_unverified" in diagnose(case)
    case["kind"] = "VALVE"
    case["ends"] = []
    assert {"kind_unverified", "ends_unverified"} <= set(diagnose(case))
    case["props"]["__overrides"] = SIZE
    with pytest.raises(ValueError):
        diagnose(case)


def test_snapshot_presence_and_boolean_types():
    assert compare_snapshots({}, {SIZE: ""}) == ["diameter_changed"]
    assert compare_snapshots({"_source_reused": True}, {"_source_reused": 1}) == ["reuse_changed"]
    assert compare_snapshots({SIZE: "DN50"}, {SIZE: "DN25"}) == ["diameter_changed"]


COLUMNS = ("CriterionID", "Left Property Name", "Right Property Name", "Copy", "Compare",
           "Colinear Copy", "Colinear Compare", "NonCol Copy", "NonCol Compare", "Status", "Severity")


def rules_fixture():
    rules = []
    for i in range(2, 113):
        row = {"fields": [["Rule ID", str(i)], ["Name", "Demo"], ["Left Item"],
                          ["Filter Name", "A"], ["Right Item"], ["Filter Name", "B"],
                          ["Left Connect Point Type", "3"], ["Right Connect Point Type", "-1"]],
               "checks": [], "enabled": False}
        rules.append(row)
    focus = rules[-1]
    for field, value in zip(focus["fields"], ["112", "Piping Comp To Process Pipe Run", None,
                                               "Piping Component", None, "Process Pipe Run", "1", "-1"]):
        if value:
            field[1] = value
    for row, total in [(rules[0], 978), (focus, 23)]:
        row["checks"] = [dict(zip(COLUMNS, [str(i), "private", "private", "6", "1",
                                           "6", "1", "3", "0", "1", "8"]))
                         for i in range(1, total + 1)]
    for index, left, severity in [(0, "PipingPoint1.NominalDiameter", "8"), (7, "NominalDiameter", "7")]:
        focus["checks"][index] = dict(zip(COLUMNS, [str(87 + index), left, "NominalDiameter",
                                                     "0", "0", "0", "0", "0", "0", "1", severity]))
    return rules


def test_full_review_does_not_publish_or_enable():
    rules = rules_fixture()
    before = deepcopy(rules)
    result = review_rules(rules)
    assert rules == before
    assert result["enabled"] == 0
    assert result["automatic_inheritance"] is result["released"] is False
    assert len(result["relations"]) == 111 and len(result["conditions"]) == 1001
    assert [row["criterion"] for row in result["conditions"]
            if row["reason"] == "valve_size_pending"] == ["87", "94"]
    assert "private" not in str(result)


@pytest.mark.parametrize("column", COLUMNS)
@pytest.mark.parametrize("index", [0, 7])
def test_wrong_raw_field_rejected(column, index):
    rules = rules_fixture()
    rules[-1]["checks"][index][column] = "9" if column != "CriterionID" else "123"
    with pytest.raises(ValueError):
        review_rules(rules)


@pytest.mark.parametrize("index", [1, 3, 5, 6, 7])
def test_wrong_relation_rejected(index):
    rules = rules_fixture()
    rules[-1]["fields"][index][1] = "unverified"
    with pytest.raises(ValueError):
        review_rules(rules)


def test_bad_counts_and_repeated_criterion():
    rules = rules_fixture()
    extra = rules[0]["checks"].pop()
    with pytest.raises(ValueError):
        review_rules(rules)
    rules[0]["checks"].append(rules[0]["checks"][0])
    with pytest.raises(ValueError):
        review_rules(rules)
    rules[0]["checks"][-1] = extra
    rules[0]["enabled"] = True
    with pytest.raises(ValueError):
        review_rules(rules)

def test_replay_has_no_engineering_sides_even_when_paired(case):
    row = dict(kind=case["kind"], status="paired", tag="private", nominal_diameter=None,
               ports=case["ends"])
    rows = [row, dict(row, status="disputed"), dict(row, status="provisional", nominal_diameter='2"')]
    result = review_replay(rows)
    assert result[case["kind"]] == {
        "paired": 1, "disputed": 1, "provisional": 1, "missing": 2, "missing_paired": 1,
        "missing_disputed": 1, "ends_unverified": 3, "tag_unverified": 3
    }
    assert "private" not in str(result)
    with pytest.raises(ValueError):
        review_replay([dict(row, kind="VALVE")])


def test_reject_duplicate_mark(tmp_path):
    path = tmp_path / "props.json"
    path.write_text('{"__overrides":["size"],"__overrides":[]}', encoding="utf8")
    with pytest.raises(ValueError):
        read_json(path)


def test_compare_undo_redo_and_reopen(case):
    initial = deepcopy(case["props"])
    edited = dict(initial, 公称直径="DN20", __overrides=[SIZE])
    for expected, wrong in [(initial, edited), (edited, initial)]:
        assert not compare_snapshots(expected, deepcopy(expected))
        assert set(compare_snapshots(expected, wrong)) == {"diameter_changed", "override_changed"}
    assert compare_snapshots(edited, dict(edited, __overrides=[])) == ["override_changed"]


def test_cli_counts_only_and_safe_failure(case, tmp_path, monkeypatch, capsys):
    import json
    import sys
    rules = tmp_path / "private.json"
    rules.write_text(json.dumps(rules_fixture()), encoding="utf8")
    cases = tmp_path / "private_cases.json"
    case["observed_props"] = dict(case["props"], _source_reused="true")
    cases.write_text(json.dumps([case]), encoding="utf8")
    monkeypatch.setattr(sys, "argv", ["review", str(rules), "--cases", str(cases)])
    main()
    output = capsys.readouterr().out
    assert "private" not in output and "DN50" not in output
    assert json.loads(output)["findings"] == {"consistent": 1, "reuse_changed": 1}
    cases.write_text("[null]", encoding="utf8")
    with pytest.raises(SystemExit) as error:
        main()
    assert error.value.code == 2
    assert "private" not in capsys.readouterr().err


def test_other_relation_cannot_lend_its_codes():
    rules = rules_fixture()
    run = rules[-3]
    run["fields"][1][1] = "Process Pipe Run To Process Pipe Run"
    run["fields"][3][1] = "Process Pipe Run"
    run["fields"][5][1] = "Process Pipe Run"
    run["fields"][6][1] = "-1"
    check = rules[0]["checks"].pop()
    check.update({"Left Property Name": "NominalDiameter", "Right Property Name": "NominalDiameter"})
    run["checks"].append(check)
    assert review_rules(rules)["enabled"] == 0
    rules[-1]["checks"][7]["NonCol Copy"] = check["NonCol Copy"]
    with pytest.raises(ValueError):
        review_rules(rules)


@pytest.mark.parametrize("status", ["dimension", "note", "legend", "XF00", "duplicate", None])
def test_unconfirmed_source_never_consistent(case, status):
    case["tag_status"] = status
    assert diagnose(case) == ["tag_unverified"]


def test_manual_whitespace_and_missing_are_distinct(case):
    case["props"] = {"__overrides": [SIZE], SIZE: "  "}
    assert diagnose(case) == ["manual_protected", "empty"]
    del case["props"][SIZE]
    assert diagnose(case) == ["manual_protected", "missing"]
