"""Synthetic tests for the independent forward-route audit. No project files."""

from copy import deepcopy

import forward282 as fw
import pytest


def model(rep="r", oid=10):
    owner = "v"
    items = {"d": "PIDDrawing", owner: "PIDValve", "p": "PIDPipingConnector", rep: "PIDRepresentation"}
    rec = {k: {"class": v, "fields": {"IObject": {"UID": k}}} for k, v in items.items()}
    rec[rep]["fields"]["IDrawingRepresentation"] = {"GraphicOID": str(oid)}
    edges = {}
    for key, left, right, name in [
        (fw.qa.pair.DRC, "d", rep, "a" + rep),
        (fw.qa.pair.DI, rep, owner, "b" + rep),
        ("PipeLink", "v", "p", "fixed"),
    ]:
        edges[key, left, right] = name
        rec[name] = {
            "class": "Rel",
            "fields": {"IObject": {"UID": name}, "IRel": {"DefUID": key, "UID1": left, "UID2": right}},
        }
    return {
        "header": {"DocUID": "d", "DocName": "sheet"},
        "records": rec,
        "kinds": items,
        "edges": edges,
        "links": {rep: [oid, owner, rep]},
    }


def test_template_reservations_change_only_graphic_numbers():
    left = model()
    right = model("new", 92)
    assert left["records"] != right["records"]
    assert fw.meaning(left) == fw.meaning(right)
    assert fw.meaning(left)["owners"] == {"v": 1}


@pytest.mark.parametrize(
    "mutation",
    [
        "owner",
        "attribute",
        "direction",
        "disconnected",
        "extra",
        "edge_flag",
        "doc",
        "missing",
        "link_oid",
        "link_uid",
        "relation_uid",
        "class",
    ],
)
def test_object_or_edge_difference_cannot_disappear(mutation):
    original = model()
    doc = deepcopy(original)
    if mutation == "owner":
        doc["links"]["r"][1] = "p"
        del doc["edges"][fw.qa.pair.DI, "r", "v"]
        doc["edges"][fw.qa.pair.DI, "r", "p"] = "br"
        doc["records"]["br"]["fields"]["IRel"]["UID2"] = "p"
    if mutation == "attribute":
        doc["records"]["v"]["fields"]["IObject"]["Name"] = "wrong"
    if mutation == "direction":
        del doc["edges"]["PipeLink", "v", "p"]
        doc["edges"]["PipeLink", "p", "v"] = "fixed"
        doc["records"]["fixed"]["fields"]["IRel"].update(UID1="p", UID2="v")
    if mutation == "disconnected":
        del doc["records"]["p"]
    if mutation == "extra":
        doc["records"]["r"]["fields"]["IHidden"] = {"Owner": "bad"}
    if mutation == "edge_flag":
        doc["records"]["br"]["fields"]["IRel"]["Side"] = "wrong"
    if mutation == "doc":
        doc["header"]["DocUID"] = "foreign"
    if mutation == "missing":
        del doc["edges"][fw.qa.pair.DI, "r", "v"]
    if mutation == "link_oid":
        doc["links"]["r"][0] = 999
    if mutation == "link_uid":
        doc["links"]["r"][2] = "other"
    if mutation == "relation_uid":
        doc["records"]["fixed"]["fields"]["IObject"]["UID"] = "duplicate"
    if mutation == "class":
        doc["records"]["v"]["class"] = "PIDPump"
    try:
        comparison = fw.meaning(doc)
    except ValueError:
        return
    assert comparison != fw.meaning(original)


@pytest.mark.parametrize("label", ["xml1", "dual1", "proof1"])
def test_bundle_rejects_extra_missing_empty_and_changing_files(tmp_path, label):
    mode = label[:-1]
    names = fw.members("sample", mode)
    data = {}
    for n in names:
        f = tmp_path / n
        f.write_bytes(b"fresh")
        data[n] = fw.qa.sha(f)
    assert fw.bundle(tmp_path, "sample", mode, data) == data
    extra = tmp_path / "archive.xml"
    extra.write_bytes(b"answer")
    with pytest.raises(ValueError):
        fw.bundle(tmp_path, "sample", mode, {**data, extra.name: fw.qa.sha(extra)})
    extra.unlink()
    f.write_bytes(b"changed")
    with pytest.raises(ValueError):
        fw.bundle(tmp_path, "sample", mode, data)
    f.write_bytes(b"")
    with pytest.raises(ValueError):
        fw.bundle(tmp_path, "sample", mode, {**data, n: fw.qa.sha(f)})
    f.unlink()
    with pytest.raises(ValueError):
        fw.bundle(tmp_path, "sample", mode, {k: v for k, v in data.items() if k != n})


@pytest.mark.parametrize("name", ["../bad", "X/Y", "X\\Y", "X:bad", "", ".."])
def test_tokens_do_not_supply_paths(name):
    with pytest.raises(ValueError):
        fw.members(name, "dual")


@pytest.mark.parametrize(
    "left,right,kind",
    [
        ("Unit 1", "Unit 1", "equal"),
        ("A–1", "a1", "normalized"),
        ("", "", "both_absent"),
        ("", "X", "source_absent"),
        ("A", "", "output_absent"),
        ("Unit 1", "Unit 1 system", "contains"),
        ("AB", "CD", "different"),
    ],
)
def test_title_evidence_does_not_sign_off_a_version(left, right, kind):
    assert fw.title_basis(left, right) == kind


def test_only_a_chronological_candidate_without_approval():
    row = {
        "current": {"saved": "2026-06-07T17:05:00+08:00", "raw": "x", "index": "5"},
        "backup": {"saved": "2026-06-07T09:04:00Z", "raw": "y", "index": "4"},
    }
    assert fw.saved_order(row) == ["current"]
    row["backup"]["index"] = "8"
    assert fw.saved_order(row) == []
    row["backup"]["saved"] = "2026-06-07T09:05:00Z"
    assert fw.saved_order(row) == []
    row["backup"]["raw"] = "x"
    assert fw.saved_order(row) == []


@pytest.mark.parametrize("stamp", ["", None, "2026-01-01", "2026", "2026-02-29T14:55:00+00:00"])
def test_no_invention_from_unknown_dates(stamp):
    row = {
        "current": {"saved": "2026-06-07T17:05:00+08:00", "raw": "x", "index": "5"},
        "backup": {"saved": stamp, "raw": "y", "index": "4"},
    }
    assert not fw.saved_order(row)


def test_timestamp_tie_is_allowed_only_for_identical_bytes_with_consistent_save_counters():
    row = {
        "current": {"saved": "2026-06-07T17:05:00+08:00", "raw": "x", "index": "5"},
        "backup": {"saved": "2026-06-07T09:05:00Z", "raw": "x", "index": "5"},
        "other": {"saved": "2026-06-07T01:00:00Z", "raw": "y", "index": "3"},
    }
    assert fw.saved_order(row) == ["backup", "current"]
    row["backup"]["index"] = "2"
    assert not fw.saved_order(row)


def test_semantically_identical_but_different_pid_pair_is_detected():
    sample = {
        "rc": 0,
        "input": "cad",
        "files": {"X_Data.xml": "a", "X_Meta.xml": "b", "X.pid": "c"},
        "business": "ok",
        "meta": "same",
        "coverage": "ok",
        "skipped": 0,
        "owners": 2,
    }
    rows = {m + str(n): deepcopy(sample) for m in ("xml", "dual", "proof") for n in (1, 2)}
    for name in ("xml1", "xml2"):
        del rows[name]["files"]["X.pid"]
    assert fw.compare("X", rows) == []
    rows["proof1"]["files"]["X.pid"] = "from-another-run"
    assert "proof_unstable" in fw.compare("X", rows)
    assert "plot_changes_export" in fw.compare("X", rows)


def test_no_consensus_on_missing_failed_or_skipped_replays():
    sample = {
        "rc": 0,
        "input": "cad",
        "files": {"X_Data.xml": "a", "X_Meta.xml": "b", "X.pid": "c"},
        "business": "ok",
        "meta": "same",
        "coverage": "ok",
        "skipped": 0,
        "owners": 2,
    }
    rows = {m + str(n): deepcopy(sample) for m in ("xml", "dual", "proof") for n in (1, 2)}
    rows["dual1"]["business"] = "changed"
    rows["xml1"]["skipped"] = 1
    rows["proof1"] = {"rc": 1, "input": "cad", "files": {}}
    assert {"business_changed", "items_skipped", "proof_failed"} <= set(fw.compare("X", rows))
    del rows["dual2"]
    with pytest.raises(ValueError):
        fw.compare("X", rows)


def test_ambiguous_version_counter_and_bad_timestamp_are_not_evidence():
    copies = {
        "a": {"raw": "one", "saved": "2026-05-09T06:00:00Z", "index": "1"},
        "b": {"raw": "two", "saved": "2026-05-10T06:00:00Z", "index": "2"},
    }
    for bad in [True, 2.1, "2.2", "2 ", "-2", ""]:
        assert not fw.saved_order({"a": copies["a"], "b": dict(copies["b"], index=bad)})


def test_duplicate_or_incorrect_scope_is_rejected_before_reading_artifacts():
    expected = {"Pilot": {"kind": "pilot", "dwg": "f" * 64}}
    for n, count in enumerate((1, 31, 11, 61), 1):
        for i in range(1, count + 1):
            k = "F01" if n == 1 else f"F{n:02}-S{i:03}"
            expected[k] = {
                "kind": "process" if len(expected) <= 93 else "legend",
                "dwg": f"{len(expected):064x}",
            }
    fw.validate_scope(expected)
    for item in [
        dict(expected, Pilot={"kind": "process", "dwg": "f" * 64}),
        {**expected, "F03-S011": expected["F03-S010"]},
        {**expected, "F01": dict(expected["F01"], dwg="unsealed")},
        {**expected, "F01": dict(expected["F01"], kind="invalid")},
    ]:
        with pytest.raises(ValueError):
            fw.validate_scope(item)
    expected["F04-S099"] = expected.pop("F04-S061")
    with pytest.raises(ValueError):
        fw.validate_scope(expected)


def test_different_modes_must_use_distinct_rounds_and_distinct_receipt_paths():
    inputs = {tag: f"{i + 1:064x}" for i, tag in enumerate(fw.ROUTES)}
    pins = {"reports": inputs, "plans": {"1": "a" * 64, "2": "b" * 64}}
    fw.validate_runs(pins)
    with pytest.raises(ValueError):
        fw.validate_runs(dict(pins, reports={**inputs, "proof2": inputs["proof1"]}))
    with pytest.raises(ValueError):
        fw.validate_runs(dict(pins, plans={"1": "a" * 64, "2": "a" * 64}))
    with pytest.raises(ValueError):
        fw.validate_runs(dict(pins, reports={"xml1": inputs["xml1"]}))


def test_diagnose_title_without_borrowing_answers():
    raw = {"number": "AA-01", "title": "Pump A", "revision": "0", "kind": "process"}
    assert fw.check_title(
        raw, {"drawing_number": "AA-01", "drawing_title": "Unit 2 Pump A", "revision": "0"}
    ) == {"number": "equal", "title": "contains", "revision": "equal"}
    out = fw.check_title(raw, {"drawing_number": "AA01", "revision": "1"})
    assert out == {"number": "different", "title": "output_absent", "revision": "different"}


@pytest.mark.parametrize("bad", ["ignored", "unaudited", "swapped", "wrong_count", "extra"])
def test_summary_checks_are_verified_for_the_selected_route(bad):
    controls = {"strict_vendor": "passed", "plot": "not_run"}
    summary = {"checks_by_sheet": {"pilot": controls}}
    fw.check_status(summary, "pilot", "dual")
    if bad == "ignored":
        controls["strict_vendor"] = "not_run"
    elif bad == "unaudited":
        controls["plot"] = "failed"
    elif bad == "swapped":
        summary["checks_by_sheet"] = {"other": controls}
    elif bad == "extra":
        summary["checks_by_sheet"]["x"] = controls
    elif bad == "wrong_count":
        controls["plot"] = "passed"
    with pytest.raises(ValueError):
        fw.check_status(summary, "pilot", "dual")


@pytest.mark.parametrize("mode", ["xml", "dual", "proof"])
def test_route_checks_reject_swapped_runs_before_opening_files(mode):
    pins = {"candidate": "a", "plans": {"1": "a", "2": "b"}}
    manifest = {"candidate": "a", "mode": {"xml": "xml", "dual": "pid", "proof": "pdf"}[mode], "split": "a"}
    fw.check_route_id(mode + "1", manifest, pins)
    with pytest.raises(ValueError):
        fw.check_route_id(mode + "2", manifest, pins)
    with pytest.raises(ValueError):
        fw.check_route_id(mode + "1", dict(manifest, candidate="changed"), pins)


def test_a_normalized_number_must_not_suppress_a_genuine_number_change():
    old = {"number": "ABC-01", "title": "", "revision": None, "kind": "process"}
    assert fw.check_title(old, {"drawing_number": "ABC01"})["number"] == "different"
    assert fw.check_title(old, {"drawing_number": "abc-01"})["number"] == "different"
    assert fw.check_title(old, {})["number"] == "output_absent"
