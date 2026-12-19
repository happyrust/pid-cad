"""Checks for the #193 offline replay contract. No engineering assets required."""
import importlib.util
import sys
from argparse import Namespace
from pathlib import Path

import pytest


SOURCE = Path(__file__).resolve().parents[2] / "docs/handoff/issue-193/pair193.py"
spec = importlib.util.spec_from_file_location("pair193", SOURCE)
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def make_run(folder, *, seed="seed-1", receiver="test", content=b"test", reviewed=False):
    folder.mkdir()
    report = {
        "contract": "pid193-pair-1", "public_smoke": True, "drawing": "piped",
        "plant": "QA01", "receiver": receiver, "inputs_sha256": {"seed": seed}, "routes": {},
        "differences": {"different_or_unverified": []},
    }
    if reviewed:
        report["reviewed_new_receiver"] = True
    for ext in audit.ROUTES:
        dest = folder / ext / "out"
        dest.mkdir(parents=True)
        pid = dest / "piped.pid"
        pid.write_bytes(content if ext == "dwg" else b"test")
        report["routes"][ext] = {"checksums": {".pid": audit.fingerprint(pid)}}
    audit.dump(folder / "report.json", report)
    (folder / "index.html").write_text("fixture", encoding="utf-8")
    audit.dump(folder / "manifest.json", {"format": "pid193-manifest-1", "files": audit.inventory(folder)})
    return audit.fingerprint(folder / "manifest.json")


@pytest.mark.parametrize("change", [{"seed": "other"}, {"receiver": "other"}])
def test_replay_requires_the_same_case_and_resources(tmp_path, change):
    one, two = tmp_path / "a", tmp_path / "b"
    seals = [make_run(one), make_run(two, **change)]
    with pytest.raises(audit.AuditError, match="different run inputs"):
        audit.repeat_diff(one, two, seals)


def test_ordinary_and_reviewed_runs_cannot_share_a_receipt(tmp_path):
    a, b = tmp_path / "first", tmp_path / "second"
    seals = [make_run(a), make_run(b, reviewed=True)]
    with pytest.raises(audit.AuditError, match="engineering decisions"):
        audit.repeat_diff(a, b, seals)


def test_replay_requires_independent_intact_runs(tmp_path):
    one, two = tmp_path / "a", tmp_path / "b"
    seals = [make_run(one), make_run(two)]
    with pytest.raises(audit.AuditError, match="independent"):
        audit.repeat_diff(one, one, seals)
    assert all(not r["changed"] for r in audit.repeat_diff(one, two, seals).values())
    (one / "dwg/out/piped.pid").write_bytes(b"changed after sealing")
    with pytest.raises(audit.AuditError, match="missing/changed"):
        audit.repeat_diff(one, two, seals)


def test_replay_keeps_unexplained_pid_changes(tmp_path):
    one, two = tmp_path / "a", tmp_path / "b"
    seals = [make_run(one), make_run(two, content=b"changed at source")]
    result = audit.repeat_diff(one, two, seals)
    assert result["dwg"]["changed"] == [".pid"]
    assert result["dxf"]["changed"] == []


@pytest.mark.parametrize("failure, message", [
    ("review-no-symbols", "project symbols"),
    ("review-wrong-tag", "receiver tag"),
    ("review-public", "engineering mode"),
    ("unapproved", "approved blank seed"),
    ("reference", "reference XML"),
    ("directory", "isolate the two"),
    ("public", "approved blank seed"),
    ("changed", "approved blank seed"),
    ("stem", "input stems"),
])
def test_engineering_case_rejected_before_conversion(tmp_path, monkeypatch, failure, message):
    def fixture(name, payload=b"fixture"):
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(payload)
        return path

    dwg = fixture("a/sheet.dwg", b"AC1032")
    dxf = fixture({"directory": "a/sheet.dxf", "stem": "b/other.dxf"}.get(failure, "b/sheet.dxf"),
                  b"0\nSECTION\n")
    seed = fixture("blank.pid", b"sample")
    digest = audit.fingerprint(seed)
    if failure == "public":
        digest = "8cccc7342c74af3acd2c6b25669554827c8521baf8b0e85444732667cbc2decf"
        original = audit.fingerprint
        monkeypatch.setattr(audit, "fingerprint", lambda path: digest if path == seed else original(path))
    if failure == "changed":
        seed.write_bytes(b"later")
    args = Namespace(dwg=dwg, dxf=dxf, plant="P01", receiver="TARGET", seed=seed,
                     fonts=fixture("fonts/font.ttf").parent, sym_dir=None, class_map=None,
                     reference_data=None if failure == "reference" else fixture("ref.xml"),
                     exe=fixture("exe"), probe=fixture("probe"), out=tmp_path / "out",
                     xml_check=SOURCE.parents[3] / "scripts/sppid/xml_spec_check.py",
                     blank_seed_sha256=None if failure == "unapproved" else digest, public_smoke=False)
    monkeypatch.setattr(audit, "run_tool", lambda *a, **k: pytest.fail("unexpected conversion"))
    if failure.startswith("review-"):
        args.reviewed_new_receiver = True
        args.public_smoke = failure == "review-public"
        args.sym_dir = None if failure == "review-no-symbols" else fixture("sym/test.sym").parent
        if failure == "review-wrong-tag":
            args.receiver = "--ignored"
    with pytest.raises(audit.AuditError, match=message):
        audit.convert(args)
    assert not args.out.exists()


@pytest.fixture
def review(monkeypatch):
    monkeypatch.setitem(sys.modules, "pair193", audit)
    mod = importlib.util.spec_from_file_location("review193", SOURCE.with_name("review193.py"))
    impl = importlib.util.module_from_spec(mod)
    mod.loader.exec_module(impl)
    return impl


def test_review_rejects_smoke_and_tampered_repeat(tmp_path, review, monkeypatch):
    seals = [make_run(tmp_path / folder) for folder in ("run-1", "run-2")]
    path = tmp_path / "repeat.json"
    audit.dump(path, {"manifests": seals, "routes": audit.repeat_diff(
        tmp_path / "run-1", tmp_path / "run-2", seals), "public_smoke": True, "route_differences": [[], []]})
    digest = audit.fingerprint(path)
    monkeypatch.setattr(sys, "argv", ["review193", str(tmp_path), digest, "--out", str(tmp_path / "review")])
    with pytest.raises(audit.AuditError, match="public fixtures"):
        review.main()
    path.write_text("{}", encoding="utf-8")
    with pytest.raises(audit.AuditError, match="digest mismatch"):
        audit.verify_repeat(tmp_path, digest)


def test_counts_only_common_adjudicated_items(review):
    report = {"routes": {r: {"records": {"1": {}, "2": {}, "3": {}}} for r in audit.ROUTES}}
    item = {"source": "A", "expected": "valve", "reference": "different", "evidence": "table",
            "dwg": {"uid": "1", "status": "correct"}, "dxf": {"uid": "", "status": "missed"}}
    pending = dict(item, source="B", dwg={"uid": "2", "status": "correct"},
                   dxf={"uid": "", "status": "pending"})
    decisions = {"repeat_sha256": "one", "items": [item, pending],
                 "extras": [{"route": "dxf", "uid": "3", "evidence": "duplicate"}]}
    n, unknown, rows = review.counts(report, decisions, "one")
    assert (n, unknown) == (1, 1)
    assert rows["dwg"] == {"correct": 1} and rows["dxf"] == {"missed": 1, "extra": 1}
    with pytest.raises(audit.AuditError, match="another batch"):
        review.counts(report, decisions, "two")
    for uid, message in [("1", "duplicate output"), ("4", "unknown output")]:
        pending["dwg"]["uid"] = uid
        with pytest.raises(audit.AuditError, match=message):
            review.counts(report, decisions, "one")


def test_review_reports_each_route_without_borrowing_pending_decisions(review, tmp_path, monkeypatch):
    # One format can be ready for a targeted recheck while the other still needs evidence.
    sealed = tmp_path / "sealed"
    sealed.mkdir()
    summary = {"routes": {r: {"changed": []} for r in audit.ROUTES}, "route_differences": [[], []]}
    report = {"public_smoke": False, "routes": {
        r: {"records": {"a": {}, "b": {}, "c": {}},
            "topology": {"business_objects": [{"uid": u} for u in "abc"]}}
        for r in audit.ROUTES}}
    monkeypatch.setattr(audit, "verify_repeat", lambda *args: (summary, report))
    def row(key, left, right):
        return {"source": key, "expected": "valve", "reference": "drawing", "evidence": "reviewed",
                "dwg": {"uid": key, "status": left}, "dxf": {"uid": key, "status": right}}

    decisions = {"repeat_sha256": "pair", "items": [row("a", "correct", "correct"),
                 row("b", "wrong", "pending")], "extras": []}

    def render(name, expected):
        path, output = tmp_path / (name + ".json"), tmp_path / (name + ".md")
        audit.dump(path, decisions)
        monkeypatch.setattr(sys, "argv", ["review193", str(sealed), "pair", "--decisions", str(path),
                                         "--out", str(output)])
        assert review.main() == expected
        return output.read_text(encoding="utf-8")

    partial = render("partial", 3)
    assert "共同裁决 1 项，待核 1 项" in partial
    assert "| DWG | 1 | 1 | 0 | 0 | 1 |" in partial
    assert "| DXF | 1 | 0 | 0 | 1 | 1 |" in partial
    assert "暂不扩图" not in partial and "#240" in partial
    decisions["items"][1] = row("b", "correct", "correct")
    unlisted = render("unlisted", 3)
    assert "未归项" in unlisted and "已裁决项统计持平" not in unlisted
    decisions["extras"] = [{"route": r, "uid": "c", "evidence": "verified surplus"} for r in audit.ROUTES]
    with_extras = render("extras", 3)
    assert "| DWG | 2 | 0 | 0 | 1 |" in with_extras
    assert "| DXF | 2 | 0 | 0 | 0 | 0 |" in with_extras
    decisions["extras"] = []
    decisions["items"].append(row("c", "correct", "correct"))
    complete = render("complete", 0)
    assert "已裁决项统计持平" in complete and "自动放行" in complete
    assert "共同裁决 3 项，待核 0 项" in complete


@pytest.mark.parametrize("mismatch", ["wrong_kind", "missing", "double", "boolean", "negative"])
def test_coverage_must_match_xml_endpoints_even_when_total_is_correct(mismatch):
    data = {"kinds": {"branch": "PIDBranchPoint", "port": "PIDPipingPort",
                      "tee": "PIDPipingBranchPoint", "a": "PIDPipingConnector",
                      "b": "PIDPipingConnector"},
            "edges": {("PipingEnd1Conn", "port", "a"): "a1",
                      ("PipingEnd2Conn", "tee", "a"): "a2",
                      ("PipingEnd1Conn", "branch", "b"): "b1"}}
    ends = {"snapped_to_port": 1, "snapped_to_tee": 1, "snapped_to_offpage": 1,
            "touching_equipment_shell": 0, "open_free_end": 1}
    audit.verify_endpoint_coverage(data, ends)
    if mismatch == "wrong_kind":
        ends.update(snapped_to_port=2, snapped_to_tee=0)
    elif mismatch == "missing":
        del ends["open_free_end"]
    elif mismatch == "double":
        ends["open_free_end"] = 2
    elif mismatch == "boolean":
        ends["snapped_to_port"] = True
    else:
        ends.update(touching_equipment_shell=-1, open_free_end=2)
    with pytest.raises(audit.AuditError, match="endpoint"):
        audit.verify_endpoint_coverage(data, ends)


def test_signal_domain_missing_end_and_unproved_direction():
    graph = {"kinds": {"a": "PIDSignalPort", "b": "PIDSignalPort",
                       "p": "PIDPipingPort", "c": "PIDSignalConnector",
                       "i": "PIDInstrument", "j": "PIDInstrument"},
             "edges": [("SignalPortComposition", "a", "i"), ("SignalEnd1Conn", "a", "c")]}
    assert ["signal_missing_end", "c", 1] in audit.signal_review(graph)
    graph["edges"].append(("SignalEnd2Conn", "b", "c"))
    assert ["signal_port_missing_owner", "c", "b"] in audit.signal_review(graph)
    graph["edges"].append(("SignalPortComposition", "b", "j"))
    assert audit.signal_review(graph) == [["confirm_signal_direction_and_loop", "c"]]
    graph["edges"][-1] = ("SignalPortComposition", "b", "i")
    assert ["signal_same_owner", "c"] in audit.signal_review(graph)
    graph["edges"][2] = ("SignalEnd2Conn", "p", "c")
    with pytest.raises(audit.AuditError, match="cross-domain"):
        audit.signal_review(graph)
    graph["edges"][2] = ("SignalEnd2Conn", "a", "c")
    with pytest.raises(audit.AuditError, match="same signal"):
        audit.signal_review(graph)
    graph["edges"][2] = ("SignalEnd1Conn", "b", "c")
    with pytest.raises(audit.AuditError, match="duplicate signal"):
        audit.signal_review(graph)


def test_signal_orphan_and_reused_port():
    data = {"kinds": {"a": "PIDSignalPort", "b": "PIDSignalPort",
                      "s": "PIDSignalConnector", "t": "PIDSignalConnector",
                      "i": "PIDInstrument", "j": "PIDControlSystemFunction"},
            "edges": [("SignalPortComposition", "a", "i"), ("SignalPortComposition", "b", "j"),
                      ("SignalEnd1Conn", "a", "s"), ("SignalEnd2Conn", "a", "t")]}
    result = audit.signal_review(data)
    assert ["signal_port_usage", "b", 0] in result
    assert ["signal_port_usage", "a", 2] in result


def signal_sample():
    kinds = {"a": "PIDSignalPort", "b": "PIDSignalPort", "tap": "PIDSignalPort",
             "i": "PIDInstrument", "j": "PIDControlSystemFunction", "n": "PIDNozzle",
             "s": "PIDSignalConnector", "branch": "PIDSignalBranchPoint", "end": "PIDBranchPoint"}
    return {"kinds": kinds, "profile": "current",
            "records": {uid: {"class": cls, "fields": {"IObject": {"UID": uid}}}
                        for uid, cls in kinds.items()},
            "edges": [("SignalPortComposition", "a", "i"), ("SignalPortComposition", "b", "j"),
                      ("SignalPortComposition", "tap", "n"), ("SignalEnd1Conn", "a", "s"),
                      ("SignalEnd2Conn", "b", "s"), ("SignalTapOrFitting", "tap", "s"),
                      ("SignalTapOrFitting", "branch", "s")]}


def test_taps_count_as_usage_without_becoming_endpoints():
    data = signal_sample()
    assert audit.signal_review(data) == [["confirm_signal_direction_and_loop", "s"]]
    report = audit.topology(data)
    assert not any(n[0] == "check_port_usage" for n in report["review"])
    assert report["counts"]["Signal"] == {"total": 1, "both": 1, "single": 0, "empty": 0}
    row = report["segments"]["Signal"][0]
    assert [t["uid"] for t in row["taps"]] == ["branch", "tap"]
    assert row["taps"][1]["owner_class"] == "PIDNozzle"
    data["edges"].pop(4)
    assert ["signal_missing_end", "s", 1] in audit.signal_review(data)
    assert audit.topology(data)["counts"]["Signal"]["single"] == 1


def test_only_second_signal_end_allows_generic_branch():
    data = signal_sample()
    data["edges"][4] = ("SignalEnd2Conn", "end", "s")
    assert not any(n[0] == "cross_domain_endpoint" for n in audit.topology(data)["review"])
    assert ["signal_port_usage", "b", 0] in audit.signal_review(data)
    data["edges"][3] = ("SignalEnd1Conn", "end", "s")
    with pytest.raises(audit.AuditError, match="cross-domain"):
        audit.signal_review(data)


@pytest.mark.parametrize("edge", [
    ("SignalPortComposition", "tap", "branch"),
    ("SignalTapOrFitting", "end", "s"),
    ("SignalTapOrFitting", "a", "s"),
    ("SignalTapOrFitting", "branch", "s"),
    ("SignalTapOrFitting", "tap", "j"),
])
def test_reject_invalid_signal_owner_tap_and_endpoint_reuse(edge):
    data = signal_sample()
    data["edges"][2 if edge[0] == "SignalPortComposition" else 5] = edge
    with pytest.raises(audit.AuditError):
        audit.signal_review(data)


def test_signal_tap_without_owner_and_reuse_across_connectors():
    data = signal_sample()
    data["edges"].pop(2)
    data["kinds"]["other"] = "PIDSignalConnector"
    data["edges"].append(("SignalTapOrFitting", "tap", "other"))
    notes = audit.signal_review(data)
    assert ["signal_port_missing_owner", "s", "tap"] in notes
    assert ["signal_port_usage", "tap", 2] in notes
    assert ["signal_missing_end", "other", 0] in notes


def test_signal_direction_is_evidence_only_and_piping_use_is_distinct():
    data = signal_sample()
    data["records"]["s"]["fields"]["IConnector"] = {"FlowDirection": "  "}
    data["edges"].pop(5)
    data["kinds"]["pipe"] = "PIDPipingConnector"
    data["edges"].append(("PipingTapOrFitting", "tap", "pipe"))
    evidence = audit.signal_evidence(data)
    assert ["check_signal_port_on_piping", "pipe", "tap", "PipingTapOrFitting"] in evidence["review"]
    assert not any(n[0] == "signal_port_usage" for n in evidence["review"])
    assert evidence["rows"][0]["flow_direction"] is None
    assert not evidence["rows"][0]["direction_verified"]
    data["records"]["s"]["fields"]["IConnector"]["FlowDirection"] = "<reverse>"
    data["edges"].reverse()
    row = audit.signal_evidence(data)["rows"][0]
    assert row["flow_direction"] == "<reverse>"
    assert not row["direction_verified"]
    assert row["ends"]["1"]["uid"] == "a"
    assert row["ends"]["2"]["uid"] == "b"


def test_no_signals_is_not_a_pass_and_signal_only_nozzle_is_not_piped():
    data = signal_sample()
    data["kinds"]["v"] = "PIDProcessVessel"
    data["records"]["v"] = {"fields": {"IObject": {"UID": "v"}}}
    data["edges"].append(("EquipmentComponentComposition", "n", "v"))
    report = audit.topology(data)
    assert ["check_vessel_nozzle_links", "v"] in report["review"]
    assert report["vessels"][0]["nozzles_and_linked_ports"] == {"n": []}
    data["edges"] = [e for e in data["edges"] if e[2] != "s"]
    del data["kinds"]["s"]
    assert ["no_signal_connectors_observed_not_a_pass"] in audit.topology(data)["review"]


def test_signal_table_labels_pending_evidence_and_escapes_fields():
    data = signal_sample()
    data["records"]["s"]["fields"]["IConnector"] = {"FlowDirection": "<script>"}
    table = audit.signal_table(audit.signal_evidence(data)["rows"])
    assert "<script>" not in table and "&lt;script&gt;" in table
    assert "待核" in table and "PIDNozzle" in table and "PIDInstrument" in table
    assert "待核" in audit.signal_table([])


def test_receiver_evidence_is_optional_and_preserves_ambiguous_strokes():
    assert audit.receiver_table(None) == ""
    assert "没有满足条件" in audit.receiver_table({"candidates": []})
    neck = {"wall_handle": 1, "neck_handle": 2, "flange_handles": [3, 4],
            "root": [10, 12], "pipe_side": [10, 18], "outward_handle": None, "outward_candidates": 2}
    table = audit.receiver_table({"candidates": [neck]})
    assert "多条竞争" in table and "待核" in table
    assert "[10,18]" in table and "[3,4]" in table


def valve_case():
    data = {"links": {"r": [5, "v", "r"]},
            "records": {"v": {"fields": {"IPipingComponent": {"PipModelCode": "Ball valve"}}},
                        "other": {"fields": {}}}}
    def segment(uid, side, port):
        return {"uid": uid, "line_uid": "L", "dn": "50", "ends": {
            side: {"owner_uid": "v", "owner_class": "PIDPipingComponent", "uid": port, "dn": "50"}}}
    topology = {"components": [{"uid": "v", "port_uids": ["b", "a"]}, {"uid": "other", "port_uids": []}],
                "segments": {"Piping": [segment("s", "2", "b"), segment("t", "1", "a")]}}
    return data, topology, {"geometry": [["sheet", 5, "SYMBOL"]]}


def test_valve_binding_audit_is_order_independent_and_keeps_unobserved_sides_pending():
    data, report, binary = valve_case()
    rows = audit.valve_end_review(data, report, binary)
    assert len(rows) == 1
    row = rows[0]
    assert not row["source_side_confirmed"] and not row["issues"]
    assert [e["pipe_end"] for e in row["bindings"]] == ["1", "2"]
    parts = report["segments"]["Piping"]
    parts.reverse()
    assert audit.valve_end_review(data, report, binary) == rows
    for count in (1, 2):
        parts.pop()
        report["components"][0]["port_uids"].pop(0)
        row = audit.valve_end_review(data, report, binary)[0]
        assert row["unresolved_sides"] == count and not row["source_side_confirmed"]


def test_valve_binding_audit_flags_conflicting_evidence_without_assigning_sides():
    data, report, binary = valve_case()
    seg = report["segments"]["Piping"][1]
    seg.update(uid="s", line_uid="L2", dn="80")
    seg["ends"]["1"]["uid"] = "b"
    binary["geometry"].clear()
    row = audit.valve_end_review(data, report, binary)[0]
    assert row["unresolved_sides"] is None
    assert set(row["issues"]) == {"same_segment", "different_pipelines", "unaccounted_port",
                                  "diameter_conflict", "repeated_port", "ambiguous_representation"}


def test_three_way_branch_is_not_a_physical_tee_and_duplicate_run_is_unresolved():
    def pipe(uid, side):
        return {"uid": uid, "line_uid": "line", "ends": {
            side: {"uid": "point", "class": "PIDPipingBranchPoint"}}}
    pipes = [pipe("1", "1"), pipe("2", "1"), pipe("3", "2")]
    candidate = audit.branch_review(pipes)[0]
    assert candidate["distinct_connectors"] == 3
    assert candidate["status"] == "three_way_candidate"
    assert candidate["physical_fitting_confirmed"] is False
    pipes.append(pipe("3", "1"))
    assert audit.branch_review(pipes)[0]["status"] == "review"
    pipes[-1]["uid"] = "4"
    assert audit.branch_review(pipes)[0]["status"] == "review"
    pipes[0]["ends"]["1"]["class"] = "PIDBranchPoint"
    assert audit.branch_review(pipes)[0]["distinct_connectors"] == 3
    assert audit.branch_review([]) == []


@pytest.mark.parametrize("valve, port, expected", [
    ("4 in", "100 mm", "equivalent"), ("4 in", "150 mm", "conflict"),
    ("3 in", "80 mm", "equivalent"), ("8 in", "200 mm", "equivalent"),
    ("2 in", "50 mm", "equivalent"), ("2.5 in", "65 mm", "equivalent"),
    ("6 in", "150 mm", "equivalent"), ("4 in", "101.6 mm", "unverified"),
    ("100", "100 mm", "unverified"), ("4 in", None, "unverified"),
    ("DN100", "4 in", "equivalent"), ("1 1/2 in", "40 mm", "equivalent"),
    ("DN100", "DN150", "conflict"), ("NPS4", "100 mm", "equivalent"),
    ("4 in", "4 mm", "unverified"), ("", "", "unverified")])
def test_nominal_sizes_use_designations_instead_of_length_conversion(valve, port, expected):
    assert audit.compare_nominal_size(valve, port) == expected
    assert audit.compare_nominal_size(port, valve) == expected


def test_valve_size_is_checked_even_if_port_and_segment_agree():
    data, report, binary = valve_case()
    data["records"]["v"]["fields"]["IPipeCrossSectionItem"] = {"NominalDiameter": "4 in"}
    for segment, dn in zip(report["segments"]["Piping"], ["100 mm", "150 mm"]):
        segment["dn"] = dn
        next(iter(segment["ends"].values()))["dn"] = dn
    row = audit.valve_end_review(data, report, binary)[0]
    assert row["issues"] == ["valve_diameter_conflict"]
    assert row["unresolved_sides"] is None
    assert [e["valve_size_check"] for e in row["bindings"]] == ["conflict", "equivalent"]
    assert "150 mm" in audit.valve_table([row])
    assert "4 in" in audit.valve_table([row])


def test_port_to_segment_uses_the_same_nominal_designations():
    data, report, binary = valve_case()
    segment = report["segments"]["Piping"][0]
    segment["dn"] = "100 mm"
    segment["ends"]["2"]["dn"] = "4 in"
    row = audit.valve_end_review(data, report, binary)[0]
    assert "diameter_conflict" not in row["issues"]
    segment["dn"] = "150 mm"
    row = audit.valve_end_review(data, report, binary)[0]
    assert "diameter_conflict" in row["issues"]
