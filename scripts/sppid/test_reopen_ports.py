"""Synthetic counterexamples for #264. No private files or exporters required."""
from copy import deepcopy
from pathlib import Path

import pytest

import audit_reopen_ports as audit


def row(peer=None, slot="1", size="DN1", line="L", pipe="P"):
    return dict(slot=slot, dn=size, pipe_dn=size, line=line, peer=peer, connector=pipe)


def test_uid_changes_are_local_but_end_and_peer_changes_are_separate():
    source = {("v", "1"): row(("PIDPipingComponent", "x", "1")),
              ("v", "2"): row(("PIDPipingBranchPoint", None, None))}
    cold = deepcopy(source)
    cold["v", "1"]["connector"] = "another"
    assert not audit.delta(source, cold)["changed"]
    cold["v", "1"]["peer"] = None
    cold["v", "2"]["slot"] = "2"
    assert audit.delta(source, cold)["changed"] == {
        ("v", "1"): ["peer"], ("v", "2"): ["slot"]}


def test_equal_totals_can_hide_removals_and_new_owners():
    before = {("a", "1"): row(), ("b", "2"): row()}
    after = {("a", "1"): row(line="L2"), ("c", "2"): row()}
    out = audit.delta(before, after)
    assert out["lost"] == {("b", "2")}
    assert out["gained"] == {("c", "2")}
    assert out["changed"] == {("a", "1"): ["line"]}


@pytest.mark.parametrize("field,value", [
    ("peer", ("PIDPipingComponent", "another", "1")),
    ("peer", ("PIDPipingComponent", "same", "2")),
    ("dn", "DN2"), ("pipe_dn", None), ("line", None)])
def test_same_class_does_not_hide_a_changed_owner_port_or_diameter(field, value):
    initial = row(("PIDPipingComponent", "same", "1"))
    key = "a", "1"
    assert audit.delta({key: initial}, {key: dict(initial, **{field: value})})["changed"] == {key: [field]}


def test_no_slot_null_slot_and_disappeared_bound_port_are_distinct():
    key = "A", "1"
    slots = {key: None, ("A", "2"): ("C", "1")}
    assert audit.slot_state(slots, key) == "empty"
    assert audit.slot_state(slots, ("A", "3")) == "absent"
    assert audit.slot_state(slots, ("A", "2")) == "bound"


def test_chunk_order_is_evidence():
    header = ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"]
    parts = ['part=0:{"version":', 'part=1:1}']
    assert audit.parse_parts(header + parts) == {"version": 1}
    for bad in [parts[::-1], parts[:1], [parts[0], parts[0], parts[1]],
                ['part=1:{"version":1}'], ['part=0:{"version":1,"version":1}']]:
        with pytest.raises(ValueError):
            audit.parse_parts(header + bad)


def test_near_two_decimal_boundary_requires_exact_uid():
    assert audit.precisions("2.3450") == {"2.34", "2.35"}
    assert audit.precisions("2.3449") == {"2.34"}
    assert audit.precisions("-2.3450") == {"-2.34", "-2.35"}
    with pytest.raises(ValueError):
        audit.precisions("2.35")


def graph():
    return {
        "version": 1,
        "pipe_runs": [],
        "pipe_segments": [{"handle": "C", "run_tag": "",
                           "start": {"point": [0, 0], "peer": "A:连接点1"},
                           "end": {"point": [1, 1], "peer": None}}],
        "connectors": [],
        "fittings": [{"handle": "A", "ports": {"连接点1": "C", "连接点2": None},
                      "run_tag": "", "tag": "A1"}],
    }, {"A": {"type": "VALVE", "topology": "fitting", "tag": "A1",
              "ports": "连接点1,连接点2", "props": {"_sppid_class": "PIDPipingComponent"}},
        "C": {"topology": "pipe_segment", "props": {}}}


def test_reciprocal_graph_and_unbound_slot():
    slots = audit.read_slots(*graph())
    assert slots == {("A", "1"): ("C", "1"), ("A", "2"): None}


@pytest.mark.parametrize("fault", ["dangling", "one_way", "duplicate", "version", "slot", "owner",
                                  "reverse_only", "swapped", "extra_claim"])
def test_inconsistent_archive_does_not_become_a_port_loss(fault):
    topo, authors = graph()
    segment = topo["pipe_segments"][0]
    fit = topo["fittings"][0]
    if fault == "dangling":
        segment["start"]["peer"] = "B:连接点1"
    elif fault == "one_way":
        fit["ports"]["连接点1"] = None
    elif fault == "duplicate":
        topo["fittings"].append(deepcopy(fit))
    elif fault == "version":
        topo["version"] = 2
    elif fault == "slot":
        segment["start"]["peer"] = "A:连接点3"
    elif fault == "owner":
        authors["A"]["owner"] = "B"
    elif fault == "reverse_only":
        segment["start"]["peer"] = None
    elif fault == "swapped":
        authors["A"]["ports"] = "连接点2,连接点1"
    else:
        segment["end"]["peer"] = segment["start"]["peer"]
    with pytest.raises(ValueError):
        audit.read_slots(topo, authors)


def test_empty_physical_end_is_not_an_approval():
    topo, authors = graph()
    topo["pipe_segments"][0]["start"]["peer"] = None
    topo["fittings"][0]["ports"]["连接点1"] = None
    assert set(audit.read_slots(topo, authors).values()) == {None}


def test_trust_rejects_wrong_digest_or_duplicate_keys(tmp_path):
    import hashlib
    f = tmp_path / "test.json"
    f.write_bytes(b'{"id":1,"id":2}')
    with pytest.raises(ValueError):
        audit.sealed_json(f, hashlib.sha256(f.read_bytes()).hexdigest())
    f.write_bytes(b'{"id":1}')
    with pytest.raises(ValueError):
        audit.sealed_json(f, "0" * 64)


def test_independent_xml_reader_detects_omitted_edge_or_ghost_port():
    owners = {"V": "A"}
    model = {"V": ("PIDPipingComponent", "T", "DN1"),
             "V.1": ("PIDPipingPort", "1", "DN1"),
             "S": ("PIDPipingConnector", "", "DN1")}
    edges = [("PipingPortComposition", "V.1", "V"), ("PipingEnd2Conn", "V.1", "S")]
    ports = audit.port_graph(model, edges, owners)
    assert ports == {("A", "1"): row(slot="2", line=None, pipe="S")}
    for bad in [edges[:1], edges[1:], edges + edges[:1], edges + edges[1:],
                edges + [("PipingEnd1Conn", "V.1", "S")],
                [("PipingPortComposition", "V", "V.1"), edges[1]]]:
        with pytest.raises(ValueError):
            audit.port_graph(model, bad, owners)
    with pytest.raises(ValueError):
        audit.port_graph(dict(model, **{"V.2": ("PIDPipingPort", "2", "")}), edges, owners)


def test_wrong_owner_or_ordinal_is_not_a_valid_port():
    model = {"V": ("PIDPipingComponent", "A", ""), "W": ("PIDPipingComponent", "B", ""),
             "V.1": ("PIDPipingPort", "1", ""), "S": ("PIDPipingConnector", "", "")}
    edges = [("PipingPortComposition", "V.1", "W"), ("PipingEnd1Conn", "V.1", "S")]
    with pytest.raises(ValueError):
        audit.port_graph(model, edges, {"V": "A", "W": "B"})
    model["V.1"] = ("PIDPipingPort", "2", "")
    edges[0] = ("PipingPortComposition", "V.1", "V")
    with pytest.raises(ValueError):
        audit.port_graph(model, edges, {"V": "A", "W": "B"})


def test_connector_slots_are_unique_even_for_different_classes():
    model = {"V": ("PIDPipingComponent", "T", ""), "V.1": ("PIDPipingPort", "1", ""),
             "B": ("PIDBranchPoint", "", ""), "S": ("PIDPipingConnector", "", "")}
    edges = [("PipingPortComposition", "V.1", "V"), ("PipingEnd1Conn", "V.1", "S"),
             ("PipingEnd2Conn", "B", "S")]
    assert audit.port_graph(model, edges, {"V": "A", "B": "C"})["A", "1"]["peer"] == (
        "PIDBranchPoint", "C", None)
    edges[2] = ("PipingEnd1Conn", "B", "S")
    with pytest.raises(ValueError):
        audit.port_graph(model, edges, {"V": "A", "B": "C"})


def test_owner_mapping_rejects_duplicate_anonymous_position_and_wrong_doc():
    c = dict(plant="X", drawing_name="test")
    c["doc_uid"] = audit.primary(c, "drawing:test")
    a = dict(tag="", props=dict(_sppid_class=audit.INLINE, _at="0.3450,1.2300"))
    key = audit.primary(c, "sym:PIDInlineInstrument::0:0.35,1.23")
    m = {key: (audit.INLINE, "", "")}
    assert audit.map_owners(m, c, {"A": a}, None, "", "direct") == {key: "A"}
    with pytest.raises(ValueError):
        audit.map_owners(m, c, {"A": a, "B": a}, None, "", "direct")
    with pytest.raises(ValueError):
        audit.map_owners(m, c, {"A": a}, None, "", "cold")
    with pytest.raises(ValueError):
        audit.map_owners(m, dict(c, doc_uid="other"), {"A": a}, None, "", "direct")


def test_same_class_with_no_uid_proof_is_rejected():
    c = dict(plant="X", drawing_name="test")
    c["doc_uid"] = audit.primary(c, "author_doc:test")
    key = audit.primary(c, "author_sym:A")
    a = dict(tag="", props=dict(_sppid_class=audit.INLINE))
    m = {key: (audit.INLINE, "", "")}
    assert audit.map_owners(m, c, {"A": a}, None, "", "cold") == {key: "A"}
    with pytest.raises(ValueError):
        audit.map_owners(m, c, {"B": a}, None, "", "cold")


def test_count_reader_is_independent_of_coverage_and_edge_uids():
    c = {"doc_uid": "X", "drawing_name": "T", "plant": "P",
         "piping_synthesis": {"piping_ports": 1, "piping_connectors": 1, "piping_branch_points": 0,
                              "endpoint_connections": 1, "pipelines": 0, "process_points": 0,
                              "equipment_nozzle_links": 0},
         "pipe_network_census": {"dead_end_attribution": dict(snapped_to_port=1,
                                  snapped_to_offpage=0, snapped_to_tee=0, open_free_end=1,
                                  touching_equipment_shell=0)},
         "total_items_written": 3, "total_relations_written": 2}
    m = {"X": ("PIDDrawing", "T", ""), "V": ("PIDPipingComponent", "T", ""),
         "V.1": ("PIDPipingPort", "1", ""), "S": ("PIDPipingConnector", "", "")}
    edges = [("PipingPortComposition", "V.1", "V"), ("PipingEnd1Conn", "V.1", "S")]
    assert audit.reconcile_counts(m, edges, c)["port"] == 1
    bad = deepcopy(c)
    bad["piping_synthesis"]["piping_ports"] = 0
    with pytest.raises(ValueError):
        audit.reconcile_counts(m, edges, bad)
    bad = deepcopy(c)
    bad["pipe_network_census"]["dead_end_attribution"]["snapped_to_port"] = 0
    with pytest.raises(ValueError):
        audit.reconcile_counts(m, edges, bad)


def test_object_page_copy_and_overlap():
    import reopen_port_payload as dwg
    assert dwg.expand(b"\x01abcd\x45\x00Z\x11\x00\x00", 8) == b"abcdcdcZ"
    assert dwg.expand(b"\x01abcd\x40\x00\x11\x00\x00", 7) == b"abcdddd"


@pytest.mark.parametrize("bad", [b"\x40\x00\x11\x00\x00", b"\x01abc",
                                 b"\x01abcd\x40\x00", b"\x01abcd\x11\x00\x01",
                                 b"\x01abcd\x40\xff\x11\x00\x00"])
def test_never_silently_pad_or_truncate_a_page(bad):
    import reopen_port_payload as dwg
    with pytest.raises(ValueError):
        dwg.expand(bad, 7)


def test_only_owner_handles_may_vary_between_formats():
    import reopen_port_payload as dwg
    left = {"pipe_lines": [{"handle": "A", "tag": "L"}],
            "pipe_runs": [{"handle": "B", "tag": "L-1"}],
            "pipe_segments": [{"handle": "C", "start": {"peer": "D:连接点1"}}]}
    right = deepcopy(left)
    right["pipe_runs"][0]["handle"] = "F"
    assert dwg.owner_map(left, right) == {"A": "A", "B": "F"}
    for key in ["pipe_lines", "pipe_runs", "pipe_segments"]:
        bad = deepcopy(right)
        bad[key][0]["tag"] = "other"
        with pytest.raises(ValueError):
            dwg.owner_map(left, bad)
    right["pipe_runs"][0]["handle"] = "A"
    with pytest.raises(ValueError):
        dwg.owner_map(left, right)


def test_author_rows_checked_as_ordered_fields_and_with_multiplicity():
    import reopen_port_payload as dwg
    values = [["type=VALVE", "tag=A", "props={}", "owner=1"], ["type=VALVE", "tag=B", "props={}"]]
    blob = dwg.frame(["type=VALVE", "tag=A", "props={}", "owner=B"]) + dwg.frame(values[1])
    dwg.check_authors(blob, values, {"1": "B"})
    for bad in (values[::-1] + values[:1], [values[0], values[1][::-1]], values[:1]):
        with pytest.raises(ValueError):
            dwg.check_authors(blob, bad, {"1": "B"})
    with pytest.raises(ValueError):
        dwg.check_authors(blob, values, {"1": "A"})


def test_equal_geometry_is_not_a_bound_peer_or_an_engineering_approval():
    coords = [[0.0, 0.0], [1.0, 2.0]]
    key = ("A", "1")
    left = {key: row(pipe="old")}
    matched = audit.compare_paths(left, {}, {"old": coords}, {"new": coords})
    assert matched[key]["same_path_count"] == 1
    assert matched[key]["lost"]
    assert matched[key]["same_end"] is None
    cold = {key: row(slot="2", pipe="new")}
    kept = audit.compare_paths(left, cold, {"old": coords}, {"new": coords[::-1]})
    assert kept[key]["same_path_count"] == 1
    assert kept[key]["same_end"] and not kept[key]["lost"]
    changed = audit.compare_paths(left, cold, {"old": coords}, {"new": coords})
    assert not changed[key]["same_end"]
    bent = audit.compare_paths(left, cold, {"old": coords}, {"new": [coords[1], [0.1, 0.1], coords[0]]})
    assert bent[key]["same_path_count"] == 0 and bent[key]["same_end"]


def test_no_cross_round_paths_or_unsealed_inputs(tmp_path):
    root = tmp_path / "old"
    root.mkdir()
    (root / "manifest.json").write_text('{"format":"pid264-v1","files":{}}', encoding="utf-8")
    import hashlib
    seal = hashlib.sha256((root / "manifest.json").read_bytes()).hexdigest()
    batch = audit.Batch(root, seal)
    with pytest.raises(ValueError):
        batch.read(Path("../elsewhere"))
    with pytest.raises(ValueError):
        batch.read(Path("unexpected"))
    with pytest.raises(ValueError):
        audit.Batch(root, "f" * 64)


def test_same_totals_wrong_bound_port_and_new_edges_are_not_reader_equivalence():
    a, b = ("A", "1"), ("B", "1")
    slots = {a: ("C", "1"), b: None}
    result = audit.from_archive(slots, {a: row(), b: row()}, {b: row()})
    assert result["missing_bound"] == [a]
    assert result["unbacked"] == [b]
    assert not result["bound_set_equal"]
    assert audit.from_archive(slots, {a: row(), b: row()}, {a: row()})["bound_set_equal"]


def test_unordered_layers_do_not_authorize_guessing_a_tee_identity():
    key = ("V", "1")
    before = {key: row((audit.TEE, None, None))}
    after = {key: row((audit.TEE, None, None), pipe="different")}
    data = audit.from_archive({key: ("C", "1")}, before, after)
    assert data["anonymous_tee_pairs"] == [key]


def test_omitted_relation_with_valid_summary_still_fails_raw_check():
    raw = (b'<Container DocName="N" Plant="P" DocUID="A">'
           b'<PIDDrawing><IObject UID="A"/></PIDDrawing>'
           b'<Rel><IObject UID="B"/><IRel UID1="A" UID2="C" DefUID="R"/></Rel></Container>')
    data = dict(header={"DocUID": "A"}, kinds={"A": "PIDDrawing"}, edges={},
                records={"A": {"fields": {"IObject": {"UID": "A"}}}, "B": {}})
    with pytest.raises(ValueError):
        audit.raw_model(raw, data, dict(drawing_name="N", doc_uid="A", plant="P"))


def test_duplicate_evidence_and_existing_output_are_refused(tmp_path):
    from argparse import Namespace
    a, b = tmp_path / "a", tmp_path / "b"
    a.mkdir()
    b.mkdir()
    args = Namespace(history=a, current=b, out=b / "out")
    with pytest.raises(ValueError):
        audit.validate_roots(args)
    args.out = tmp_path / "existing"
    args.out.mkdir()
    with pytest.raises(ValueError):
        audit.validate_roots(args)
    args.out = tmp_path / "new"
    args.current = a
    with pytest.raises(ValueError):
        audit.validate_roots(args)


def test_early_missing_and_output_only_are_distinct():
    a, b, c, d = [("A", str(i)) for i in range(1, 5)]
    slots = {a: None, b: ("C", "1"), d: ("D", "1")}
    cold = {d: row()}
    result = audit.from_archive(slots, {k: row() for k in (a, b, c, d)}, cold)
    assert result["empty_before_reopen"] == [a]
    assert result["absent_before_reopen"] == [c]
    assert result["missing_bound"] == [b]
    assert result["slot_mismatch"] == []


def test_same_ports_different_connector_order_preserves_diagnostic():
    a = "A", "1"
    result = audit.from_archive({a: ("C", "1")}, {a: row()}, {a: row(slot="2")})
    assert result["bound_set_equal"]
    assert result["slot_mismatch"] == [a]


def test_binding_changes_are_not_hidden_by_renaming_of_drawing():
    def ports(h, n):
        return {(h, n): row()}

    result = audit.delta(ports("A", "1"), ports("A", "2"))
    assert result["lost"] == {("A", "1")}
    assert result["gained"] == {("A", "2")}


def test_bad_graph_fragment_length_and_bad_alignment_are_rejected():
    import reopen_port_payload as dwg
    import struct
    header = "kind=graph_data"
    framed = struct.pack("<HH", 1, len(header)) + header.encode("utf-16le")
    assert dwg.graph_parts(struct.pack("<I", len(framed)) + framed) == [header]
    for data in [framed, b"\0" * 4 + framed, struct.pack("<I", len(framed) + 1) + framed,
                 struct.pack("<I", len(framed)) + framed * 2]:
        with pytest.raises(ValueError):
            dwg.graph_parts(data)


def test_wrong_version_or_unknown_page_order_cannot_be_dwg_evidence():
    import reopen_port_payload as dwg
    import struct
    for data in (b"AC1027" + bytes(300), b"AC1032" + bytes(300)):
        with pytest.raises(ValueError):
            dwg.objects(data)
    raw = b"AC1032" + bytes(250)
    vals = (0x4163043B, 9, 8, 64, dwg.PAGE, 0, 0, 0)
    hdr = struct.pack("<8I", *(x ^ 0x4164536B ^ len(raw) for x in vals))
    with pytest.raises(ValueError):
        dwg.objects(raw + hdr + bytes(32))


def test_only_local_unambiguous_author_records_are_accepted():
    graph_data, authors = graph()
    authors["A"]["tag"] = "OTHER"
    with pytest.raises(ValueError):
        audit.check_fitting_labels(graph_data, authors, "Z", "A1")
    audit.check_fitting_labels(graph_data, authors, "A", "A1")
    with pytest.raises(ValueError):
        audit.check_fitting_labels(graph_data, authors, "A", "OTHER")


def test_trace_requires_unique_saved_endpoint_and_no_peer_substitution():
    points = {"p": [[0.001, 0.002], [0.004, 0.006]]}
    segment = dict(handle="F", start=dict(point=[1, 2], peer=None),
                   end=dict(point=[4, 6], peer="A:连接点1"))
    graph_data = dict(pipe_segments=[segment])
    r = audit.trace_end(row(pipe="p"), points, graph_data)
    assert r["status"] == "empty" and r["segment"] == "F"
    r = audit.trace_end(row(pipe="p", slot="2"), points, graph_data)
    assert r["status"] == "bound" and r["peer"] == "A:连接点1"
    graph_data["pipe_segments"].append(deepcopy(segment))
    assert audit.trace_end(row(pipe="p"), points, graph_data)["status"] == "ambiguous"
    points["p"][0] = [0.0011, 0.002]
    assert audit.trace_end(row(pipe="p"), points, graph_data)["status"] == "absent"


def test_port_proof_stops_if_the_sealed_run_uses_a_different_scale():
    key = ("A", "1")
    records = {key: row(pipe="p")}
    paths = {"p": [[0.002, 0.002], [0.004, 0.006]]}
    topo = dict(pipe_segments=[dict(handle="F", start=dict(point=[1, 2], peer="A:连接点1"),
                                   end=dict(point=[4, 6], peer=None))])
    with pytest.raises(ValueError):
        audit.trace_stored(records, paths, topo, {key: ("F", "1")})
    paths["p"][0][0] = 0.001
    assert audit.trace_stored(records, paths, topo, {key: ("F", "1")}) == 1
    with pytest.raises(ValueError):
        audit.trace_stored(records, paths, topo, {key: ("B", "1")})
    topo["pipe_segments"][0]["start"]["peer"] = "B:连接点1"
    with pytest.raises(ValueError):
        audit.trace_stored(records, paths, topo, {key: ("F", "1")})


def test_all_missing_slots_are_traced_at_the_recorded_end_only():
    segment = dict(handle="F", start=dict(point=[1, 2], peer=None),
                   end=dict(point=[4, 6], peer=None))
    graph_data = dict(pipe_segments=[segment])
    points = {"p": [[0.001, 0.002], [0.004, 0.006]]}
    points["p"][0][0] += 0.00000011
    assert audit.trace_end(row(pipe="p"), points, graph_data)["status"] == "absent"
    assert audit.trace_end(row(pipe="p", slot="2"), points, graph_data)["status"] == "empty"


def test_distinguish_absent_segment_empty_slot_and_third_port():
    pts = [[0, 0], [0.0015, 0]]
    source = [("F", [0, 0], [1.5, 0])]
    saved = []
    lines = {}
    result = audit.source_trace(pts, source, saved, lines)
    assert result["below_two"] and not result["in_table"] and not result["in_cold"]
    saved.append(("F", [1.5, 0], [0, 0]))
    lines["P"] = [[0.00150001, 0], [0, 0]]
    result = audit.source_trace(pts, source, saved, lines)
    assert result["in_table"] and result["in_cold"]
    with pytest.raises(ValueError):
        audit.source_trace(pts, source, [("Z", [0, 0], [1.5, 0])], lines)
    with pytest.raises(ValueError):
        audit.source_trace(pts, source * 2, saved, lines)
    with pytest.raises(ValueError):
        audit.source_trace(pts, source, saved, dict(lines, extra=pts))


@pytest.mark.parametrize("mm,short", [(1.999, True), (2.0, False), (2.001, False)])
def test_diagnostic_length_boundary_in_both_directions(mm, short):
    pts = [[0, 0], [mm / 1000, 0]]
    source = [("A", [0, 0], [mm, 0])]
    for line in (pts, pts[::-1]):
        assert audit.source_trace(line, source, [], {})["below_two"] == short


def test_full_stroke_is_required_to_claim_a_match():
    with pytest.raises(ValueError):
        audit.source_trace([[0, 0], [0.0005, 0.001], [0.001, 0]],
                           [("A", [0, 0], [1, 0])], [], {})
    source = [("A", [0, 0], [1, 0])]
    result = audit.source_trace([[0, 0], [0.001, 0]], source, [],
                                {"p": [[0, 0], [0.0005, 0.001], [0.001, 0]]})
    assert not result["in_cold"]


def test_replayed_graph_keeps_unknown_tees_unresolved():
    slots = {("A", "1"): ("F", "1")}
    before = {("A", "1"): row(peer=(audit.TEE, None, None))}
    after = {("A", "1"): row(peer=(audit.TEE, None, None), slot="2")}
    assert audit.from_archive(slots, before, after)["anonymous_tee_pairs"] == [("A", "1")]


def test_oversize_payload_and_malformed_binding_fail_closed():
    import reopen_port_payload as dwg
    with pytest.raises(ValueError):
        dwg.objects(b"AC1032" + bytes(1024 * 1024))
    with pytest.raises(ValueError):
        audit.read_slots({"version": True}, {})
    with pytest.raises(ValueError):
        audit.read_slots({"version": 1, "fittings": [], "pipe_runs": [], "connectors": [],
                          "pipe_segments": []}, {"X": {"topology": "fitting", "props": {}}})


def test_same_tee_location_does_not_hide_different_arms():
    arms = [((0, 0), (1, 0)), ((0, 0), (0, 1)), ((0, 0), (-1, 0))]
    assert audit.same_arms(arms, arms[::-1])
    assert not audit.same_arms(arms, arms[:2])
    assert not audit.same_arms(arms, arms[:2] + [((0, 0), (0, -1))])
    assert not audit.same_arms(arms, arms + [((0, 0), (0, -1))])


def test_offpage_missing_has_independent_denominator():
    model = {"A": (audit.OFFPAGE, "", ""), "P": (audit.PIPE, "", "")}
    paths = {"P": [[0.0, 0.0], [0.001, 0.0]]}
    link = [("PipingEnd1Conn", "A", "P")]
    old = audit.junctions(model, link, {"A": "B"}, paths)
    cold = audit.junctions(model, [], {"A": "B"}, paths)
    graph_data = dict(pipe_segments=[dict(handle="F", start=dict(point=[0, 0], peer=None),
                                          end=dict(point=[1, 0], peer=None))])
    report = audit.junction_delta(old, cold, {"direct": paths, "cold": paths}, graph_data)
    assert report["offpage_lost"] == ["B"]
    assert report["offpage_empty"] == ["B"]
    assert report["offpage_gained"] == []


def test_triple_to_four_free_ends_is_not_the_same_relationship():
    pts = [[1, 0], [0, 1], [-1, 0], [0, -1]]
    lines = {str(i): [[0.0, 0.0], p] for i, p in enumerate(pts)}
    model = {"A": (audit.TEE, "", "")}
    edges = [("PipingEnd1Conn", "A", str(i)) for i in range(3)]
    before = audit.junctions(model, edges, {}, lines)
    cold = audit.junctions({}, [], {}, lines)
    result = audit.junction_delta(before, cold, {"direct": lines, "cold": lines}, dict(pipe_segments=[]))
    assert result["tee_missing"][0]["free_ends_here"] == 4
    assert result["tee_lost_ends"] == 3
    with pytest.raises(ValueError):
        audit.junctions(model, edges[:2], {}, lines)


def test_geometry_changes_cannot_be_hidden_by_equal_counts():
    baseline = dict(lost=0, gained=0, changed=0, bound_check={"bound_set_equal": True, "slot_mismatch": []},
                    same_stored_endpoint=1, geometry_controls=1, resegmented=0, changed_tee_peers=[],
                    junctions=dict(tee_missing=[], tee_new=0, tee_matching_arms=1, tee_location_pairs=1,
                                   offpage_lost=[], offpage_gained=[], offpage_changed=[]))
    rec = dict(summary=baseline, stages={s: dict(counts={"port": 1}) for s in audit.STAGES})
    assert not audit.different(rec)
    for field, value in (("tee_missing", ["A"]), ("tee_new", 1), ("tee_matching_arms", 0),
                         ("offpage_changed", ["B"]), ("offpage_lost", ["C"])):
        bad = deepcopy(rec)
        bad["summary"]["junctions"][field] = value
        assert audit.different(bad)
    assert audit.different(dict(rec, summary=dict(baseline, resegmented=1)))
    assert audit.different(dict(rec, summary=dict(baseline, same_stored_endpoint=0)))


def test_preserve_end_orientation_through_reversal():
    left = [[0.0, 0.0], [0.001, 0.002]]
    right = [[0.00100002, 0.00200002], [0.0, 0.0]]
    assert audit.same_stroke(left, "1", right, "2")
    assert not audit.same_stroke(left, "1", right, "1")
    assert not audit.same_stroke(left, "1", right + [[0.0, 0.0]], "2")


def test_same_offpage_owner_but_moved_end_is_reported():
    d = dict(tees={}, offpage={"V": row(pipe="a")}, occupied=set())
    c = dict(tees={}, offpage={"V": row(pipe="b")}, occupied=set())
    paths = dict(direct={"a": [[0, 0], [1, 0]]}, cold={"b": [[0, 0], [0, 2]]})
    assert not audit.junction_delta(d, c, paths, {})["offpage_changed"]
    paths["cold"]["b"][0] = [0.01, 0]
    assert audit.junction_delta(d, c, paths, {})["offpage_changed"] == ["V"]


def test_duplicate_key_or_missing_input_cannot_create_an_evidence_dir(tmp_path):
    import hashlib
    manifest = tmp_path / "manifest.json"
    manifest.write_bytes(b'{"format":"pid264-v1","files":{"a":"bad","a":"bad"}}')
    with pytest.raises(ValueError):
        audit.Batch(tmp_path, hashlib.sha256(manifest.read_bytes()).hexdigest())


def test_reassigned_geometry_cannot_be_hidden_by_a_matching_neighbor():
    paths = {"dupe": [[0, 0], [1, 0]], "actual": [[0, 0], [1, 1]]}
    key = ("V", "1")
    traced = audit.compare_paths({key: row(pipe="dupe")}, {key: row(pipe="actual")}, paths, paths)
    assert traced[key]["same_path_count"] == 1 and not traced[key]["same_bound_path"]
    assert not traced[key]["same_bound_stroke"]


def test_repeatable_side_pairing_keeps_the_same_stored_owner():
    before = {"direct_endpoint": {"status": "bound", "segment": "A", "side": "1", "peer": "V:连接点1"}}
    expected = dict(before["direct_endpoint"])
    assert audit.same_stored_endpoint(dict(before, cold_endpoint=expected))
    for field in ("status", "side", "segment", "peer"):
        assert not audit.same_stored_endpoint(dict(before, cold_endpoint=dict(expected, **{field: "other"})))


def test_slot_absence_never_allows_an_unproven_nozzle():
    g, records = graph()
    records["D"] = dict(ports="连接点1", props={"_sppid_class": audit.NOZZLE})
    with pytest.raises(ValueError):
        audit.read_slots(g, records)


def test_shape_agreement_never_allows_other_xml_interfaces():
    good = dict(IObject={"UID": "H", "Name": "1"}, IConnection={}, IPipeCrossSectionItem={},
                IPipingConnection={}, IPipingPort={}, IPort={})
    audit.port_interfaces(good)
    for key in ("IConnection", "IPort", "IPipingPort"):
        bad = dict(good)
        del bad[key]
        with pytest.raises(ValueError):
            audit.port_interfaces(bad)
    with pytest.raises(ValueError):
        audit.port_interfaces(dict(good, IAlternate={}))


def test_an_unresolved_slot_can_never_be_counted_as_a_confirmed_peer():
    g, records = graph()
    g["pipe_segments"][0]["start"]["peer"] = None
    g["fittings"][0]["ports"]["连接点1"] = None
    slots = audit.read_slots(g, records)
    outsider = ("B", "1")
    report = audit.from_archive(slots, {outsider: row()}, {})
    assert report["absent_before_reopen"] == [outsider]
    assert not report["empty_before_reopen"]


def test_unmapped_owner_marker_is_not_equivalent():
    import reopen_port_payload as dwg
    values = [["type=VALVE", "props={}", "owner=Z"]]
    with pytest.raises(ValueError):
        dwg.check_authors(dwg.frame(values[0]), values, {})


def test_wrong_role_and_duplicate_links_cannot_pretend_to_be_an_empty_slot():
    for name in ("A", "C"):
        g, records = graph()
        del records[name]
        with pytest.raises(ValueError):
            audit.read_slots(g, records)
    original = {"A": (audit.OFFPAGE, "", ""), "P": (audit.PIPE, "", "")}
    paths = {"P": [[0, 0], [1, 0]]}
    with pytest.raises(ValueError):
        audit.junctions(original, [("PipingEnd1Conn", "A", "P"), ("PipingEnd2Conn", "A", "P")],
                        {"A": "B"}, paths)


def test_crossed_tees_are_visible_even_if_all_tee_totals_and_locations_match():
    arm_a = [((0, 0), (1, 0)), ((0, 0), (0, 1)), ((0, 0), (-1, 0))]
    arm_b = [((5, 0), (6, 0)), ((5, 0), (5, 1)), ((5, 0), (4, 0))]
    key = ("A", "1")
    old = {key: row((audit.TEE, None, None), slot="2", pipe="x")}
    cold = {key: row((audit.TEE, None, None), slot="1", pipe="y")}
    a = dict(tees={"J": arm_a, "K": arm_b}, by_end={("x", "1"): "J"})
    b = dict(tees={"R": arm_a[::-1], "S": arm_b}, by_end={("y", "2"): "R"})
    assert audit.changed_tee_peers([key], old, cold, a, b) == []
    b["by_end"]["y", "2"] = "S"
    assert audit.changed_tee_peers([key], old, cold, a, b) == [key]


def test_wrong_port_shape_does_not_turn_into_a_confirmed_change():
    f = {"IObject": {}, "IConnection": {}, "IPipeCrossSectionItem": {}, "IPipingConnection": {},
         "IPipingPort": {}, "IPort": {}}
    audit.port_interfaces(f)
    f["IConnection"] = {"Tag": "not part of the baseline"}
    with pytest.raises(ValueError):
        audit.port_interfaces(f)


def test_four_decimal_boundary_is_never_a_nearest_owner_fallback():
    c = dict(plant="X", drawing_name="test")
    c["doc_uid"] = audit.primary(c, "drawing:test")
    a = dict(tag="", props=dict(_sppid_class=audit.INLINE, _at="0.3449,1.2300"))
    key = audit.primary(c, "sym:PIDInlineInstrument::0:0.35,1.23")
    with pytest.raises(ValueError):
        audit.map_owners({key: (audit.INLINE, "", "")}, c, {"A": a}, None, "", "old")


def test_damaged_page_never_replaces_the_last_object_section():
    import reopen_port_payload as dwg
    import struct
    raw = b"AC1032" + bytes(250)
    vals = (0x4163043B, 9, 8, 64, 0, 0, 0, 0)
    hdr = struct.pack("<8I", *(x ^ 0x4164536B ^ len(raw) for x in vals))
    with pytest.raises(ValueError):
        dwg.objects(raw + hdr + bytes(32))


def test_no_raw_receipt_access_outside_local_inputs(tmp_path):
    from argparse import Namespace
    with pytest.raises(ValueError):
        audit.validate_roots(Namespace(history=tmp_path, current=Path("../sibling"),
                                       out=tmp_path / "out"))
