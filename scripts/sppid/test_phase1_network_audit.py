"""Safety contracts for the independent #264 evidence audit."""
from copy import deepcopy

import pytest

import phase1_network_audit as audit


@pytest.mark.parametrize("raw,dn", [
    ("0.75 in", 20), ("3/4 in", 20), ("1″", 25), ('3"', 80),
    ("4 in", 100), ("DN150", 150), ("1.50 in", 40), ("1 1/2 in", 40),
    ("100", None), ("3.01 in", None), (None, None), ("99 in", None),
])
def test_nominal_is_not_length(raw, dn):
    assert audit.nominal(raw) == dn


@pytest.mark.parametrize("reverse", [True, False])
def test_side_of_tee_is_independent_of_drawing_order(reverse):
    main = [(0, 0), (10, 0)]
    branch = [(4, 0), (4, -5)]
    if reverse:
        main.reverse()
        branch.reverse()
    assert audit.meeting(main, branch) == "tee"
    assert audit.meeting(branch, main) == "tee"


@pytest.mark.parametrize("second,kind", [
    ([(4, -3), (4, 5)], "crossing"),
    ([(4, 1), (4, 5)], "apart"),
    ([(4, 0), (4, 0)], "degenerate"),
    ([(10, 0), (13, 0)], "end"),
    ([(3, 0), (6, 0)], "overlap"),
])
def test_unproven_intersection_never_becomes_a_branch(second, kind):
    assert audit.meeting([(0, 0), (10, 0)], second) == kind


def test_leader_must_resolve_branch_competition():
    assert audit.owner(["main", "branch"], []) is None
    assert audit.owner(["main", "branch"], ["branch"]) == "branch"
    assert audit.owner(["main", "branch"], ["branch", "main"]) is None
    assert audit.owner(["branch"], ["unrelated"]) is None
    assert audit.owner(["branch"], []) == "branch"


def test_conflicting_valve_and_pipe_with_equivalent_port_is_not_hidden():
    assert audit.side("4 in", "DN150", "150 mm") == "valve_conflict"
    assert audit.side("4 in", "DN100", "100 mm") == "equivalent"
    assert audit.side("4 in", None, "100 mm") == "unverified"
    assert audit.side("4 in", "DN100", "DN150") == "port_conflict"


def test_direct_native_binding_is_a_triple():
    p = {"symbols": [123], "attrs": [[123, "A", "R"]]}
    assert audit.bound(p, [123, "A", "R"])
    for link in [[122, "A", "R"], [123, "B", "R"], [123, "A", "other"]]:
        assert not audit.bound(p, link)
    p["attrs"].append([123, "A", "other"])
    assert not audit.bound(p, [123, "A", "R"])
    p["attrs"].pop()
    p["symbols"].append(123)
    assert not audit.bound(p, [123, "A", "R"])


@pytest.mark.parametrize("action", ["missing", "altered", "manifest", "extra"])
def test_seal_rejects_replaced_inputs(tmp_path, action):
    p = tmp_path / "input"
    p.mkdir()
    sample = p / "sample.json"
    sample.write_text("{}", encoding="utf-8")
    expected = audit.seal(p)
    audit.verify(p, expected)
    if action == "missing":
        sample.unlink()
    if action == "altered":
        sample.write_text("[]", encoding="utf-8")
    if action == "manifest":
        (p / "manifest.json").write_text("{}", encoding="utf-8")
    if action == "extra":
        (p / "extra").write_bytes(b"wrong")
    with pytest.raises(ValueError):
        audit.verify(p, expected)


def test_same_name_wrong_revision_does_not_merge():
    origin = {"source": "base", "frame": "f", "handle": "1A", "revision": "A"}
    assert audit.same_object(origin, dict(origin))
    for key in origin:
        assert not audit.same_object(origin, dict(origin, **{key: "changed"}))
        assert not audit.same_object(dict(origin, **{key: None}), dict(origin, **{key: None}))


def test_unsupported_assumptions_do_not_close():
    assert audit.verdict("pending", False, False) == "pending"
    assert audit.verdict("wrong_connection", False, True) == "pending"
    assert audit.verdict("legal_reducer", True, False) == "pending"
    assert audit.verdict("wrong_connection", True, True) == "wrong_connection"
    with pytest.raises(ValueError):
        audit.verdict("automatic", True, True)


def sample_trials():
    return [dict(round=n, format=f, mode=m, candidate="same", resources="frozen",
                 source=f, signature={"sides": [25, 25]})
            for n in (1, 2) for f in ("dwg", "dxf") for m in ("direct", "edited")]


@pytest.mark.parametrize("key", ["candidate", "resources", "signature", "source", "mode", "format"])
def test_trial_matrix_rejects_drift(key):
    rows = sample_trials()
    assert all(audit.compare_trials(rows).values())
    rows[-1][key] = "wrong"
    with pytest.raises(ValueError):
        audit.compare_trials(rows)


def test_missing_duplicate_and_cross_format_trials():
    rows = sample_trials()
    for bad in [rows[:-1], rows + rows[-1:]]:
        with pytest.raises(ValueError):
            audit.compare_trials(bad)
    for row in rows:
        if row["format"] == "dxf" and row["mode"] == "direct":
            row["signature"] = {"sides": [80, 25]}
    assert audit.compare_trials(rows) == {"direct": False, "edited": True}


def test_scope_rejects_changed_revision_even_if_names_match():
    row = dict(stem="F01", included=True, sha256="dwg", dxf_sha256="dxf",
               sheet=dict(kind="process", revision="A"))
    index = {"sources": [{"source_sha256": "source", "sheets": [row]}]}
    assert list(audit.check_sheets(index, index)) == ["F01"]
    other = deepcopy(index)
    other["sources"][0]["sheets"][0]["sheet"]["revision"] = "B"
    with pytest.raises(ValueError):
        audit.check_sheets(index, other)


def test_unique_labeled_backup_and_independent_priority():
    row = dict(stem="F01", name="BV12345", dn="3 in", model="Ball valve")
    ref = dict(row, dn="1 in", bound=True)
    counts, cases = audit.match_inventory([row], [row], [ref])
    assert counts["size"] == 1 and cases[0]["priority"]
    assert cases[0]["historical_id"] is None
    for x, y, z in [([row] * 2, [row], [ref]), ([row], [row] * 2, [ref]),
                    ([row], [row], [ref] * 2), ([row], [row], [dict(ref, bound=False)])]:
        assert not audit.match_inventory(x, y, z)[1]


def test_order_is_not_flow_and_missing_is_not_open():
    review = dict(model="Ball valve", diameter="4 in", issues=[], bindings=[
        dict(segment_diameter="DN100", diameter="100 mm", line="L1", size_check="equivalent"),
        dict(segment_diameter="DN150", diameter="150 mm", line="L2", size_check="valve_conflict")])
    record = {"target": {"state": "recorded", "review": review}}
    expected = audit.relation_signature(record)
    review["bindings"].reverse()
    assert audit.relation_signature(record) == expected
    review["bindings"].pop()
    assert audit.relation_signature(record) != expected
    assert audit.relation_signature({"target": {"state": "absent"}}) == {"state": "absent"}


def test_reference_without_spid_still_needs_direct_binding():
    p = {"doc_uid": None, "symbols": [40], "attrs": [[40, "model", "drawing"]]}
    assert audit.bound(p, [40, "model", "drawing"])
    p["attrs"].append([43, "another", "drawing"])
    assert not audit.bound(p, [40, "model", "drawing"])


def test_source_near_tee_preserves_ambiguity():
    main = [(0, 5), (20, 5)]
    assert audit.meeting(main, [(4, 4.99), (4, -10)]) == "tee"
    assert audit.meeting(main, [(4, 4.95), (4, -10)]) == "apart"
    assert audit.meeting(main, [(4, 5.1), (4, -10)]) == "crossing"


def test_size_and_type_are_separate():
    globe = {"model": "Globe valve", "dn": "3/4 in"}
    assert audit.mismatches(globe, {"model": "Gate valve", "dn": "0.75 in"}) == ["type"]
    assert audit.mismatches(globe, {"model": "Gate valve", "dn": "80 mm"}) == ["type", "size"]
    assert audit.mismatches(globe, {"model": "Globe valve", "dn": ""}) == []


def test_missing_frame_not_treated_as_exclusion():
    included = dict(stem="F01", included=True, sha256="dwg", dxf_sha256="dxf",
                    sheet=dict(kind="process", revision="A"))
    manifest = {"sources": [{"source_sha256": "source", "sheets": [included]}]}
    for other in ([], [included, included], [dict(included, included=False)],
                  [dict(included, sha256="wrong")], [dict(included, stem="../unsafe")]):
        with pytest.raises(ValueError):
            audit.check_sheets(manifest, {"sources": [{"source_sha256": "source", "sheets": other}]})


def test_scope_needs_title_and_unambiguous_sheet_evidence():
    source = [dict(stem="F01", name=n, handle=str(i)) for i, n in enumerate(["BV12345", "BV11111"])]
    created = [dict(row, model="Ball valve", dn="3 in") for row in source]
    refs = [dict(row, reference_token="R1", document_name="Drawing West", bound=True,
                 model="Ball valve", dn="1 in") for row in source]
    refs.append(dict(refs[0], reference_token="R2", document_name="East"))
    counts, rows, _ = audit.shortlist(source, created, refs, {"F01": "West"})
    assert counts["size"] == 2 and all(r["priority"] for r in rows)
    assert not audit.shortlist(source, created, refs, {"F01": "East"})[1]
    assert not audit.shortlist(source, created, refs, {"F01": ""})[1]
    refs.append(dict(refs[1], reference_token="R2", document_name="West"))
    assert not audit.shortlist(source, created, refs, {"F01": "West"})[1]


def test_undocumented_native_version_cannot_be_approved():
    source = [dict(stem="F01", name="BV11111", revision=None)]
    created = [dict(source[0], model="Ball valve", dn="3 in")]
    native = [dict(created[0], reference_token="R1", document_name="A", bound=True, dn="1 in")]
    _, bad, _ = audit.shortlist(source, created, native, {"F01": "A"})
    assert bad[0]["decision"] == "pending"
    assert bad[0]["historical_id"] is None


def test_geometry_is_independent_of_segment_order():
    p = {"target": {"state": "absent", "geometry": [["Sheet", 23, "LINE", [0, 0], [5, 2]]]}}
    q = deepcopy(p)
    q["target"]["geometry"][0][3:] = [[5, 2], [0, 0]]
    assert audit.round_stamp(p) == audit.round_stamp(q)
    q["target"]["geometry"][0][4] = [2, 3]
    assert audit.round_stamp(p) != audit.round_stamp(q)


def test_interrupted_matrix_and_control_cannot_pass():
    item = {"target": {"state": "absent"}, "binding_count": 1, "render": "pixel"}
    rows = [dict(round=n, format=fmt, flow="ordinary", source=fmt, direct=item, edited=item,
                 status="blocked_label_drift") for n in (1, 2) for fmt in ("dwg", "dxf")]
    assert not audit.verify_rounds(rows)
    with pytest.raises(ValueError):
        audit.verify_rounds(rows[:-1])
    changed = deepcopy(rows)
    changed[-1]["edited"] = dict(item, binding_count=0)
    with pytest.raises(ValueError):
        audit.verify_rounds(changed)


def test_same_count_different_source_handle_fails():
    case = {"stem": "F01", "raw": {"handle": "1A"}, "reference": {"reference_token": "R1", "uid": "X"},
            "platform": {"dn": "1 in", "model": "Ball valve", "name": "BV12345"}, "differences": ["size"]}
    r = {"cases": [case], "scope_counts": {"size": 1}, "rankings": {}, "references": {},
         "probe_sha256": "tool", "selection": "scope", "full": "input"}
    assert len(audit.stable_scope(r, r)) == 1
    other = deepcopy(r)
    other["cases"][0]["raw"]["handle"] = "1B"
    with pytest.raises(ValueError):
        audit.stable_scope(r, other)


def test_reference_tap_retains_independent_connector_size():
    data = {"edges": [("PipingPortComposition", "P", "V"), ("PipingTapOrFitting", "P", "C")],
            "kinds": {"P": "PIDPipingPort", "V": "PIDPipingComponent", "C": "PIDPipingConnector"},
            "records": {k: {"fields": {"IPipeCrossSectionItem": {"NominalDiameter": v}}}
                        for k, v in {"P": "1 in", "C": "0.75 in"}.items()}}
    ports = audit.reference_paths(data, "V")
    assert ports[0]["dn"] == "1 in"
    assert ports[0]["spans"][0]["dn"] == "0.75 in"
    assert ports[0]["spans"][0]["relation"] == "PipingTapOrFitting"


def test_excluded_baseline_changes_cannot_be_counted_as_pass(tmp_path):
    import run_network_audit as runner

    parent = tmp_path / "ops"
    parent.mkdir()
    assert runner.run([runner.sys.executable, "-B", "-c", "raise SystemExit(7)"],
                      parent / "expected", runner.os.environ, allowed_failure=True) == 7
    assert (parent / "expected/result.txt").read_text().strip() == "7"
    with pytest.raises(ValueError):
        runner.run([runner.sys.executable, "-B", "-c", "raise SystemExit(7)"],
                   parent / "failed", runner.os.environ)


def test_replay_alias_does_not_override_physical_identity():
    import run_network_audit as runner

    found = dict(stem="F01", raw={"name": "BV11111", "handle": "A"},
                 reference={"reference_token": "R9"}, priority=True)
    report = {"cases": [found], "sources": {"F01": {"dwg": "a", "dxf": "b"}}}
    alias = {("F01", "B", "R9"): "C24"}
    x = runner.sample_list(report, {"dwg": "1", "dxf": "2"}, "BV00001", alias)
    assert x[1]["token"] != "C24"
    assert x[1]["name"] == "BV11111" and x[1]["priority"]


def test_source_is_not_replaced_by_a_file_with_the_same_name(tmp_path):
    import run_network_audit as runner

    p = tmp_path / "a"
    p.write_bytes(b"approved input")
    h = runner.digest(p)
    p.write_bytes(b"other revision")
    with pytest.raises(ValueError):
        runner.copy_file(p, tmp_path / "b", h)
    assert not (tmp_path / "b").exists()


def test_selection_does_not_depend_on_expected_count():
    sr = [dict(stem="F01", name="BV12345", handle="1")]
    made = [dict(sr[0], dn="1 in", model="Ball valve")]
    ref = [dict(made[0], reference_token="R016", document_name="Sheet", bound=True)]
    stats, cases, _ = audit.shortlist(sr, made, ref, {"F01": "Sheet"})
    assert stats == {"direct": 1, "sized": 1}
    assert cases == []


def test_blocked_replay_is_visible_when_endpoints_agree():
    sample = {"target": {"state": "absent"}, "render": "image", "hashes": {".pid": "same"}}
    rows = [dict(round=n, format=f, flow="ordinary", direct=sample)
            for n in [1, 2] for f in ("dwg", "dxf")]
    result = audit.compare_flow(rows)["ordinary"]
    assert result["changed_endpoints"] is None
    assert result["agreement"]["edited"] is None
    assert result["agreement"]["direct"]["endpoint_agreement"]


def test_same_endpoint_and_reverse_segment_order():
    data = {"edges": [("PipingEnd2Conn", "P", "S"), ("PipingEnd1Conn", "P", "S")],
            "kinds": {"S": "PIDPipingConnector"}}
    assert audit.co_ref_deltas(data) == [{"connector": "S", "endpoint": "P",
                                         "kind": "PIDPipingConnector"}]
    data["edges"][0] = ("PipingEnd2Conn", "Q", "S")
    assert not audit.co_ref_deltas(data)
    data["edges"].append(("PipingEnd1Conn", "U", "S"))
    with pytest.raises(ValueError):
        audit.co_ref_deltas(data)


def test_source_region_keeps_crossing_and_does_not_assign_it():
    from types import SimpleNamespace
    def entity(kind, handle, label="", **kwargs):
        return SimpleNamespace(dxftype=lambda: kind, plain_text=lambda: label,
                               dxf=SimpleNamespace(handle=handle, layer="pipes",
                                                   get=lambda k, v: v, **kwargs))
    items = [entity("TEXT", "A", "BV12345", insert=(0, 0), height=2),
             entity("LINE", "B", start=(-130, 1), end=(100, 1)),
             entity("LINE", "C", start=(101, 1), end=(102, 1))]
    doc = SimpleNamespace(modelspace=lambda: items, header={})
    evidence = audit.locality(doc, "BV12345")
    assert [x["handle"] for x in evidence["primitives"]] == ["A", "B"]
    assert "owner" not in evidence
    items.append(items[0])
    with pytest.raises(ValueError):
        audit.locality(doc, "BV12345")


def test_independent_volumes_must_match_identifier_and_size():
    row = {"stem": "F01", "raw": {"handle": "20", "revision": "A"},
           "reference": {"reference_token": "R002", "uid": "V"},
           "platform": {"name": "BV1234", "model": "Ball valve", "dn": "3 in"},
           "differences": ["size"]}
    report = {"scope_counts": {"size": 1}, "cases": [row], "rankings": {}, "references": {},
              "probe_sha256": "abc", "full": "all", "selection": "subset"}
    for attr in ("full", "selection", "probe_sha256"):
        with pytest.raises(ValueError):
            audit.stable_scope(report, dict(report, **{attr: "other"}))
    for field in ("dn", "name", "model"):
        mutated = deepcopy(report)
        mutated["cases"][0]["platform"][field] = "changed"
        with pytest.raises(ValueError):
            audit.stable_scope(report, mutated)


def test_matching_title_alone_does_not_justify_a_pair():
    raw = [{"stem": "F01", "name": "BV1234", "handle": "A1"}]
    made = [dict(raw[0], model="Ball valve", dn="4 in")]
    ref = dict(made[0], reference_token="A", document_name="West", bound=True, dn="1 in")
    _, cases, _ = audit.shortlist(raw, made, [ref, dict(ref, reference_token="B")], {"F01": "West"})
    assert not cases
    _, cases, _ = audit.shortlist(raw, made, [ref, ref], {"F01": "West"})
    assert not cases


def test_untrusted_manifest_cannot_bless_a_modified_trial(tmp_path):
    p = tmp_path / "run"
    p.mkdir()
    path = p / "source"
    path.write_bytes(b"source")
    original = audit.seal(p)
    path.write_bytes(b"replaced")
    (p / "manifest.json").unlink()
    changed = audit.seal(p)
    assert original != changed
    with pytest.raises(ValueError):
        audit.verify(p, original)


def test_missing_control_fails_instead_of_becoming_an_edit_pass():
    item = {"target": {"state": "absent"}, "binding_count": 1, "render": "pixel"}
    rows = [dict(round=n, format=fmt, flow="ordinary", source=fmt, direct=item,
                 status="single_edit") for n in (1, 2) for fmt in ("dwg", "dxf")]
    with pytest.raises(ValueError):
        audit.verify_rounds(rows)


def test_fixed_scope_preserves_resolved_cases_and_lists_new_findings():
    raw = dict(stem="S", handle="AA", name="BV1010", revision="B")
    ref = dict(reference_token="B1", name="BV1010", uid="V", bound=True, dn="1 in", model="Ball valve")
    made = dict(stem="S", name="BV1010", uid="P", links=[[12, "P", "R"]], dn="25 mm", model="Ball valve")
    sample = dict(stem="S", raw=raw, reference=ref, differences=["size"], priority=True)
    prior = dict(cases=[sample], sources={"S": dict(source="P", dwg="D", dxf="X")},
                 full="F", selection="L", references={"B1": "Z"}, rankings={}, excluded_invalid_xml=[])
    novel = dict(sample, raw=dict(raw, handle="AB"))
    report = dict(prior, cases=[novel])
    audit.fixed_scope(prior, report, [raw], [made], [ref])
    assert report["cases"] == [dict(sample, differences=[], platform=made)]
    assert report["new_conflicts"] == [novel]
    for sources, platform, native in [
        ([], [made], [ref]), ([dict(raw, revision="C")], [made], [ref]),
        ([dict(raw, handle="BA")], [made], [ref]), ([raw], [], [ref]),
        ([raw], [made, made], [ref]), ([raw], [dict(made, links=[])], [ref]),
        ([raw], [dict(made, uid="other")], [ref]), ([raw], [made], [dict(ref, uid="other")]),
        ([raw], [made], [dict(ref, bound=False)]),
    ]:
        with pytest.raises(ValueError):
            audit.fixed_scope(prior, dict(report), sources, platform, native)
    for key in ("full", "selection", "rankings", "references", "excluded_invalid_xml"):
        with pytest.raises(ValueError):
            audit.fixed_scope(prior, dict(report, **{key: "other"}), [raw], [made], [ref])
    with pytest.raises(ValueError):
        audit.fixed_scope(prior, dict(report, sources={}), [raw], [made], [ref])


def test_fixed_sample_set_rejects_replacements_and_resource_drift():
    cases = [dict(token="A00")] + [dict(token=f"C{i}", priority=i == 7) for i in range(8)]
    baseline = dict(samples=cases, resources="F")
    audit.lock_samples(baseline, cases[::-1], "F")
    for bad in (cases[1:], cases + cases[:1], cases[:-1] + [dict(token="X", priority=True)]):
        with pytest.raises(ValueError):
            audit.lock_samples(baseline, bad, "F")
    with pytest.raises(ValueError):
        audit.lock_samples(baseline, cases, "Z")


def test_protected_save_is_distinct_from_drift_or_success(tmp_path):
    msg = "TAG_DUPLICATED_BLOCKS_SAVE"
    target = tmp_path / "bundle"
    target.mkdir()
    rc = tmp_path / "result.txt"
    rc.write_text("1", encoding="ascii")
    audit.check_refusal(tmp_path, msg)
    assert audit.control_drift("CONTROL unexpected_labels=0 delta=1 repeat=0\n", True) == 0
    assert audit.control_drift("CONTROL unexpected_labels=8 delta=1\n", False) == 8
    for invalid in ("", "CONTROL unexpected_labels=8 delta=1 repeat=0",
                    "CONTROL unexpected_labels=0 delta=1", "CONTROL unexpected_labels=0 delta=2 repeat=0"):
        with pytest.raises(ValueError):
            audit.control_drift(invalid, True)
    for code, text in (("0", msg), ("2", msg), ("1", "other"), ("1", msg + " unexpected label changes")):
        rc.write_text(code, encoding="ascii")
        with pytest.raises(ValueError):
            audit.check_refusal(tmp_path, text)
    (target / "partial.pid").write_bytes(b"partial")
    with pytest.raises(ValueError):
        audit.check_refusal(tmp_path, msg)
    runs = [dict(flow="ordinary", round=n, format=f, source=f, status="blocked_duplicate",
                 baseline_changes=0, control_error="duplicate_tag",
                 direct=dict(target=dict(state="absent"), hashes={}, binding_count=1, render="X"))
            for f in ("dwg", "dxf") for n in (1, 2)]
    assert audit.verify_rounds(runs) is False


def test_pinned_run_seal_is_metadata_not_a_resource(monkeypatch, tmp_path):
    import run_network_audit as runner

    inputs = {key: tmp_path / key for key in ("corpus", "full", "selection", "references", "backups",
              "programs", "dwg", "dxf", "fonts", "mapping", "symbols", "seed", "first-report",
              "out", "baseline")}
    inputs["full"] = tmp_path / "manifest" / "full.json"
    flags = [v for key, path in inputs.items() for v in ("--" + key, str(path))]
    inputs["out"].mkdir()
    sample = dict(token="A00", stem="A00", name="BV1234", flows=["ordinary", "reviewed"])
    first = {"inputs_sha256": {}, "receiver": "R", "plant": "P", "reviewed_new_receiver": True,
             "routes": {"dwg": {"topology": {"valve_end_review": [
                 {"model": "Ball valve", "owner_uid": "V", "diameter": "4 in",
                  "bindings": [{"diameter": "100 mm"}, {"diameter": "150 mm"}]}]},
                 "records": {"V": {"fields": {"IObject": {"Name": "BV1234"}}}}}}}
    first["routes"]["dxf"] = deepcopy(first["routes"]["dwg"])

    def fake_load(path):
        return first if path == inputs["first-report"] else {"samples": [sample]}

    manifest = {}
    monkeypatch.setattr(runner, "load", fake_load)
    monkeypatch.setattr(runner, "dump", lambda path, row: manifest.update(row))
    monkeypatch.setattr(runner, "frozen", lambda *args: dict(resources="unchanged"))
    monkeypatch.setattr(runner, "prepare", lambda *args: tmp_path)
    monkeypatch.setattr(runner, "fresh_scope", lambda *args: ({}, ["a", "b"]))
    monkeypatch.setattr(runner, "sample_list", lambda *args: [sample])
    monkeypatch.setattr(runner, "trial", lambda *args: None)
    for fn in ("verify", "stable_scope", "lock_samples", "check_sheets", "summarize", "seal"):
        monkeypatch.setattr(audit, fn, lambda *args: None)
    monkeypatch.setattr(audit, "private_inputs", lambda *args: {"samples": [sample]})
    monkeypatch.setattr(audit, "fresh", lambda dest: dest)
    runner.main([*flags, "--baseline-seal", "independent"])
    assert manifest == dict(resources="unchanged", samples=[sample], baseline_seal="independent")


def _reviewed_report():
    valve = {"model": "Ball valve", "diameter": "4 in", "owner_uid": "v",
             "bindings": [{"diameter": "100 mm"}, {"diameter": "100 mm"}]}
    route = {"topology": {"valve_end_review": [valve]},
             "records": {"v": {"fields": {"IObject": {"Name": "BV10001"}}}}}
    return {"reviewed_new_receiver": True, "public_smoke": False,
            "inputs_sha256": {"dwg": "a", "dxf": "b"},
            "routes": {"dwg": route, "dxf": deepcopy(route)}}


def _first_identity():
    return {"name": "BV10001", "handle": "1F", "dwg": "a", "dxf": "b"}


def test_reviewed_first_uses_frozen_source_even_when_pipe_sizes_change():
    import run_network_audit as runner

    report = _reviewed_report()
    for other in ("150 mm", "100 mm", None):
        for route in report["routes"].values():
            route["topology"]["valve_end_review"][0]["bindings"][1]["diameter"] = other
        assert runner.first_target(report, _first_identity()) == "BV10001"


def test_legacy_first_requires_one_mixed_size_target_per_route():
    import run_network_audit as runner

    report = _reviewed_report()
    with pytest.raises(ValueError):
        runner.first_target(report)
    for route in report["routes"].values():
        route["topology"]["valve_end_review"][0]["bindings"][1]["diameter"] = "150 mm"
    assert runner.first_target(report) == "BV10001"
    report["routes"]["dxf"]["records"]["v"]["fields"]["IObject"]["Name"] = "BV10002"
    with pytest.raises(ValueError):
        runner.first_target(report)


@pytest.mark.parametrize("fault", ["smoke", "unreviewed", "dwg", "dxf", "name", "ambiguous",
                                   "model", "size", "missing_route", "blank_handle"])
def test_frozen_first_rejects_replacement_or_ambiguous_target(fault):
    import run_network_audit as runner

    report, source = _reviewed_report(), _first_identity()
    route = report["routes"]["dxf"]
    valve = route["topology"]["valve_end_review"][0]
    if fault == "smoke":
        report["public_smoke"] = True
    elif fault == "unreviewed":
        report["reviewed_new_receiver"] = False
    elif fault in ("dwg", "dxf"):
        source[fault] = "wrong"
    elif fault == "name":
        source["name"] = "BV10002"
    elif fault == "ambiguous":
        route["topology"]["valve_end_review"].append(deepcopy(valve))
    elif fault == "model":
        valve["model"] = "Globe valve"
    elif fault == "size":
        valve["diameter"] = "2 in"
    elif fault == "missing_route":
        del report["routes"]["dxf"]
    else:
        source["handle"] = ""
    with pytest.raises(ValueError):
        runner.first_target(report, source)


@pytest.mark.parametrize("fault", ["wrong_handle", "duplicate", "missing", "source_changed"])
def test_first_source_text_must_be_unique_and_bound_to_its_handle(tmp_path, monkeypatch, fault):
    import sys
    from types import SimpleNamespace

    import run_network_audit as runner

    source = _first_identity()
    rows = [dict(name=source["name"], handle=source["handle"])]
    if fault == "duplicate":
        rows.append(dict(name=source["name"], handle="2B"))
    elif fault == "missing":
        rows.clear()
    # Unit tests do not require the optional CAD reader. Real DXF inputs are
    # exercised by the private corpus run.
    monkeypatch.setitem(sys.modules, "ezdxf", SimpleNamespace(readfile=lambda path: rows))
    monkeypatch.setattr(audit, "source_valves", iter)
    path = tmp_path / "source.dxf"
    path.write_bytes(b"independent drawing")
    source["dxf"] = runner.digest(path)
    if fault == "wrong_handle":
        source["handle"] = "ABCDEF"
    if fault == "source_changed":
        source["dxf"] = "changed"
    with pytest.raises(ValueError):
        runner.check_first_source(path, source)


def test_source_pin_must_be_present_and_sealed_before_it_is_used(tmp_path):
    import json
    import run_network_audit as runner

    path = tmp_path / "source.json"
    source = _first_identity()
    path.write_text(json.dumps(source), encoding="utf-8")
    seal = runner.digest(path)
    assert runner.read_first_source(path, seal) == source
    path.write_text(json.dumps(dict(source, handle="2A")), encoding="utf-8")
    with pytest.raises(ValueError, match="untrusted"):
        runner.read_first_source(path, seal)


def test_same_nominal_size_does_not_make_a_second_label_the_target():
    import run_network_audit as runner

    report = _reviewed_report()
    for route in report["routes"].values():
        valves = route["topology"]["valve_end_review"]
        valves.insert(0, dict(valves[0], owner_uid="unrelated"))
        route["records"]["unrelated"] = {"fields": {"IObject": {"Name": "BV10002"}}}
    assert runner.first_target(report, _first_identity()) == "BV10001"


@pytest.mark.parametrize("peer", [
    {"class": "PIDPipingBranchPoint"},
    {"class": "PIDPipingPort", "owner_class": "PIDInlineInstrument"},
])
def test_reexport_losing_the_other_end_is_not_a_stable_pipe(peer):
    binding = dict(segment_diameter="DN25", diameter="1 in", line="L1",
                   size_check="equivalent", other_end=peer)
    review = dict(model="Ball valve", diameter="1 in", issues=[], bindings=[binding])
    direct = {"target": {"state": "recorded", "review": review, "geometry": []},
              "render": "image", "hashes": {".pid": "example"}}
    edited = deepcopy(direct)
    edited["target"]["review"]["bindings"][0]["other_end"] = None
    records = [dict(round=n, format=fmt, flow="ordinary", direct=direct, edited=edited)
               for n in (1, 2) for fmt in ("dwg", "dxf")]
    assert audit.compare_flow(records)["ordinary"]["changed_endpoints"] is True
    records[-1]["edited"] = direct
    assert not audit.compare_flow(records)["ordinary"]["agreement"]["edited"]["endpoint_agreement"]


def test_local_ids_do_not_change_the_semantics_of_an_opposite_port():
    other = {"class": "PIDPipingPort", "owner_class": "PIDNozzle", "uid": "U1", "owner_uid": "O1"}
    binding = dict(segment_diameter="DN25", diameter="1 in", line="L1",
                   size_check="equivalent", other_end=other)
    review = dict(model="Ball valve", diameter="1 in", issues=[], bindings=[binding])
    item = {"target": {"state": "recorded", "review": review}}
    expected = audit.relation_signature(item)
    other.update(uid="U2", owner_uid="O2")
    assert audit.relation_signature(item) == expected
    other.update(owner_class="PIDPipingComponent")
    assert audit.relation_signature(item) != expected
