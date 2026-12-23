"""Keep technical repeatability, strict refusal and engineering approval separate."""
from copy import deepcopy

import pytest

import verify_working_network as checker
from verify_working_network import verify, check_repeats, classify, clean_input


def sample():
    return {"axis": "horizontal", "diameter": "1 in", "model": "Ball valve", "issues": [],
            "ports": [dict(side="right", port_number="2", line="25-X-001", port_dn="25 mm",
                           pipe_dn="25 mm", check="equivalent", opposite="PIDNozzle")]}


def observations():
    def route(data, meta):
        return dict(value=sample(), bindings=2, hashes={"_Data.xml": data * 64, "_Meta.xml": meta * 64})

    rows = {}
    for key in ["A00", "A00+"] + [f"R{n:03}" for n in range(1, 9)]:
        for fmt in ("dwg", "dxf"):
            strict = ({"status": "blocked_duplicate"} if key in {"R001", "R002", "R003", "R005"}
                      else route("c", "d"))
            rows[f"{key}-{fmt}"] = dict(direct=route("a", "b"), working=route("c", "d"), strict=strict)
    return {"1": rows, "2": deepcopy(rows)}


def test_unrecorded_both_times_is_not_an_accepted_open_end():
    assert classify(sample(), sample()) == {"left": "unrecorded", "right": "same"}
    got = check_repeats(observations())
    assert got["working_exports"] == 40
    assert got["strict_exports"] == 24
    assert got["duplicate_refusals"] == 16
    assert got["sides"] == {"same": 10, "unrecorded": 10}
    assert not got["engineering_approved"]


@pytest.mark.parametrize("key,val", [("line", "25-X-002"), ("port_dn", "50 mm"), ("pipe_dn", None),
                                     ("port_number", "1"), ("opposite", None), ("side", "left")])
def test_both_runs_preserve_port_identity(key, val):
    data = observations()
    for r in data.values():
        for fmt in ("dwg", "dxf"):
            r["R007-" + fmt]["working"]["value"]["ports"][0][key] = val
    with pytest.raises(ValueError):
        check_repeats(data)


@pytest.mark.parametrize("damage", ["format", "missing", "extra", "loop", "empty", "axis", "dup",
                                    "strict", "status", "hash", "stale", "link", "approval"])
def test_damaged_or_incomplete_results_are_refused(damage):
    data = observations()
    run = data["2"]
    item = run["R001-dwg"]
    v = item["working"]["value"]
    if damage == "format":
        run["R002-other"] = run.pop("R002-dxf")
    elif damage == "missing":
        del run["R008-dxf"]
    elif damage == "extra":
        run["X001-dxf"] = deepcopy(item)
    elif damage == "loop":
        v["ports"] *= 2
    elif damage == "empty":
        v["ports"] = []
    elif damage == "axis":
        v["axis"] = "vertical"
    elif damage == "dup":
        item["strict"] = deepcopy(item["working"])
    elif damage == "strict":
        run["A00-dxf"]["strict"] = {"status": "blocked_duplicate"}
    elif damage == "status":
        item["strict"]["status"] = "anything"
    elif damage == "hash":
        item["working"]["hashes"]["_Data.xml"] = "b" * 64
    elif damage == "stale":
        run["A00-dwg"]["working"]["value"]["model"] = "Globe valve"
    elif damage == "link":
        item["working"]["bindings"] = 0
    elif damage == "approval":
        item["working"]["engineering_approved"] = True
    with pytest.raises(ValueError):
        check_repeats(data)


def test_different_input_rounds_are_required(tmp_path):
    path = tmp_path / "round"
    path.mkdir()
    with pytest.raises(ValueError):
        verify(path, path, {}, None)


def test_unknown_fields_do_not_count_as_original_evidence():
    assert clean_input("a" * 64) == "a" * 64
    for bad in ("", None, "a" * 63, "z" * 64, True):
        with pytest.raises(ValueError):
            clean_input(bad)


@pytest.mark.parametrize("scenario", ["wrong_pair", "missing_hash", "no_port_field", "false_approval",
                                      "changed_new", "same_receipt", "deleted_source", "wrong_probe"])
def test_cross_record_checks_cannot_silently_accept_a_different_run(scenario):
    data = observations()
    if scenario in {"wrong_pair", "missing_hash", "no_port_field", "false_approval"}:
        for rows in data.values():
            for k, calls in rows.items():
                for mode, item in calls.items():
                    if "status" in item:
                        continue
                    if scenario == "wrong_pair" and k.startswith("A00+"):
                        item["value"]["axis"] = "diagonal"
                    elif scenario == "missing_hash":
                        item["hashes"]["_Data.xml"] = "not-a-hash"
                    elif scenario == "no_port_field":
                        item["value"]["ports"][0].pop("opposite")
                    elif scenario == "false_approval":
                        item["engineering_approved"] = True
        with pytest.raises(ValueError):
            checker.check_repeats(data)
    elif scenario == "changed_new":
        record = {"key": "R007", "stem": "S", "fmt": "dwg", "mode": "working",
                  "old": "BV12345", "new": "GLV99999", "handle": "AC"}
        with pytest.raises(ValueError):
            checker.validate_record(record, {"name": "BV12345", "stem": "S"}, "R007", "dwg", "working", "AC")
    else:
        pins = {"rounds": {"1": "a" * 64, "2": "b" * 64}, "probe": "c" * 64,
                "programs": {"pid193_probe": "c" * 64, "pid_convert": "d" * 64,
                             "pid_author_replay": "e" * 64}, "inputs": {"S": {"dwg": "a", "dxf": "b"}}}
        if scenario == "same_receipt":
            pins["rounds"]["2"] = pins["rounds"]["1"]
        if scenario == "deleted_source":
            pins["inputs"]["S"].pop("dxf")
        if scenario == "wrong_probe":
            pins["programs"]["pid193_probe"] = "f" * 64
        with pytest.raises(ValueError):
            checker.check_pins(pins, {"S"})


def test_a_missing_connection_is_not_authorized_by_the_other_side():
    v = sample()
    v["ports"].append(dict(v["ports"][0], side="left"))
    with pytest.raises(ValueError):
        classify(v, deepcopy(v))


def test_ordinary_and_working_cannot_be_interchanged_even_in_both_rounds():
    data = observations()
    for rows in data.values():
        for fmt in ("dwg", "dxf"):
            row = rows["R003-" + fmt]
            row["strict"], row["working"] = row["working"], row["strict"]
    with pytest.raises(ValueError):
        check_repeats(data)


@pytest.mark.parametrize("damage", ["same_handle", "wrong_flow", "first_reused"])
def test_a_repeated_source_object_or_wrong_mode_does_not_fill_the_cohort(damage):
    cases = {"A00": dict(stem="A00", flows=["ordinary", "reviewed"]),
             "R001": dict(stem="S", handle="1", flows=["ordinary"]),
             "R002": dict(stem="S", handle="2", flows=["ordinary"])}
    checker.check_cohort(cases)
    if damage == "wrong_flow":
        cases["A00"]["flows"] = ["ordinary"]
    elif damage == "first_reused":
        cases["R001"]["stem"] = "A00"
    else:
        cases["R001"]["handle"] = "2"
    with pytest.raises(ValueError):
        checker.check_cohort(cases)


def test_replaced_drawing_is_refused(tmp_path):
    paths = {fmt: tmp_path / ("sheet." + fmt) for fmt in ("dwg", "dxf")}
    for fmt, file in paths.items():
        file.write_text(fmt, encoding="ascii")
    orig = {fmt: checker.pair.fingerprint(file) for fmt, file in paths.items()}
    checker.check_original(paths, orig)
    paths["dwg"].write_text("other", encoding="ascii")
    with pytest.raises(ValueError, match="wrong input version"):
        checker.check_original(paths, orig)


def test_duplicate_identity_is_scoped_by_class_and_preserves_each_other_class():
    row = {"tag": "V001", "type_code": "VALVE", "source_handles": ["A", "B"]}
    data = {"records": {uid: {"fields": {"IObject": {"Name": "V001"}}}
                        for uid in ("a", "b", "c")},
            "kinds": {"a": "PIDPipingComponent", "b": "PIDPipingComponent",
                      "c": "PIDInstrument"},
            "links": {uid: [i, uid, "rep-" + uid] for i, uid in enumerate("abc", 1)}}
    assert checker.validate_conflicts([row], data, deepcopy(data)) == 2
    for change in ("other", "class", "owner", "representation", "source", "missing"):
        after = deepcopy(data)
        group = deepcopy(row)
        if change == "other":
            del after["records"]["c"]
        elif change == "class":
            after["kinds"]["a"] = "PIDInstrument"
        elif change == "owner":
            after["links"]["a"][1] = "b"
        elif change == "representation":
            after["links"]["b"][2] = "another"
        elif change == "source":
            group["source_handles"] = ["A", "A"]
        elif change == "missing":
            group["tag"] = "V002"
        with pytest.raises(ValueError):
            checker.validate_conflicts([group], data, after)


def test_conflicting_author_class_must_not_be_silently_skipped():
    with pytest.raises(ValueError):
        checker.validate_conflicts([{"type_code": "UNKNOWN", "tag": "V001",
                                     "source_handles": ["1", "2"]}],
                                   {"records": {}, "links": {}}, {"records": {}, "links": {}})
