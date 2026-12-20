"""Regression checks for the isolated source and reference stages of #266."""
from copy import deepcopy
from pathlib import Path
import sys

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "docs/handoff/issue-266"))
import signal266 as audit


def graph():
    return {
        "kinds": {"i": "PIDInstrument", "j": "PIDControlSystemFunction",
                  "a": "PIDSignalPort", "b": "PIDSignalPort", "t": "PIDSignalBranchPoint",
                  "s": "PIDSignalConnector", "p": "PIDPipingPort"},
        "records": {"s": {"fields": {"IConnector": {"FlowDirection": ""}}}},
        "edges": [("SignalPortComposition", "a", "i"), ("SignalPortComposition", "b", "j"),
                  ("SignalEnd1Conn", "a", "s"), ("SignalEnd2Conn", "b", "s"),
                  ("SignalTapOrFitting", "t", "s")],
    }


def test_tap_does_not_complete_missing_end():
    data = graph()
    data["edges"].pop(3)
    result = audit.check_graph(data)
    row = result["rows"][0]
    assert list(row["ends"]) == ["1"] and len(row["taps"]) == 1
    assert ["signal_missing_end", "s", 1] in result["review"]
    assert ["signal_port_usage", "b", 0] in result["review"]


@pytest.mark.parametrize("index,edge", [
    (3, ("SignalEnd2Conn", "a", "s")),
    (3, ("SignalEnd2Conn", "p", "s")),
    (3, ("SignalEnd1Conn", "b", "s")),
    (4, ("SignalTapOrFitting", "a", "s")),
    (0, ("SignalPortComposition", "a", "p")),
])
def test_invalid_graph(index, edge):
    data = graph()
    data["edges"][index] = edge
    with pytest.raises(ValueError):
        audit.check_graph(data)


def test_duplicate_tap_and_owner():
    for idx in [0, 4]:
        data = graph()
        data["edges"].append(data["edges"][idx])
        with pytest.raises(ValueError):
            audit.check_graph(data)


def test_zero_is_not_acceptance():
    assert ["zero_signal_output"] in audit.check_graph({"edges": [], "kinds": {}})["review"]


def test_explicit_flow_conflict_not_inferred_from_ends():
    data = graph()
    result = audit.check_graph(data, {"s": "forward"})
    assert ["direction_missing", "s"] in result["review"]
    data["records"]["s"]["fields"]["IConnector"]["FlowDirection"] = "reverse"
    data["edges"].reverse()
    result = audit.check_graph(data, {"s": "forward"})
    assert ["direction_conflict", "s"] in result["review"]
    assert not result["rows"][0]["direction_verified"]
    assert not audit.check_graph(data)["rows"][0]["direction_verified"]


def test_reused_and_orphaned_port():
    data = graph()
    data["kinds"]["s2"] = "PIDSignalConnector"
    data["edges"].append(("SignalEnd1Conn", "b", "s2"))
    data["edges"].pop(0)
    notes = audit.check_graph(data)["review"]
    assert ["signal_port_usage", "b", 2] in notes
    assert ["signal_port_missing_owner", "s", "a"] in notes


def figure():
    def e(handle, kind, **kwargs):
        return dict(id=handle, kind=kind, layer="0", style="Continuous", **kwargs)
    return [
        e("1", "CIRCLE", at=[0, 0], r=4), e("2", "CIRCLE", at=[0, 11], r=4),
        e("3", "TEXT", at=[0, 1], text="TT"), e("4", "TEXT", at=[0, 12], text="TI"),
        e("5", "LINE", points=[[0, 4], [0, 7]]),
        e("6", "LINE", points=[[0, 7], [0, 4]]),
        e("7", "LINE", points=[[-4, 0], [4, 0]]),
        e("8", "LINE", points=[[-3, 5], [3, 5]]),
        e("9", "LWPOLYLINE", points=[[-4, 7], [4, 7], [4, 15], [-4, 15]], closed=True),
    ]


def test_disconnected_crossing_and_frame_are_not_signal_ends():
    result = audit.geometry(figure())
    assert len(result["links"]) == 1
    line = result["links"][0]
    assert set(line["strokes"]) == {"5", "6"}
    assert set(line["circles"]) == {"1", "2"}
    assert line["direction"] is None and line["loop"] is None
    assert line["ports"] == [None, None]
    assert result == audit.geometry(list(reversed(figure())))


def test_nearby_but_separate_symbols_are_not_joined():
    items = figure()
    items[4]["points"][1][1] -= 0.5
    del items[5]
    assert not audit.geometry(items)["links"]


def test_ambiguous_endpoint_is_not_a_unique_pair():
    items = figure()
    items.append(dict(items[1], id="10"))
    assert not audit.geometry(items)["links"]


def test_reject_duplicate_source_handles():
    with pytest.raises(ValueError):
        audit.geometry(figure() * 2)


@pytest.mark.parametrize("defect", ["missing", "tamper", "extra", "wrong_digest"])
def test_seal_rejects_changed_evidence(tmp_path, defect):
    folder = tmp_path / "capture"
    folder.mkdir()
    path = folder / "source.json"
    path.write_text("{}", encoding="utf8")
    digest = audit.seal(folder)
    audit.verify(folder, digest)
    if defect == "missing":
        path.unlink()
    elif defect == "tamper":
        path.write_text('{"x":1}', encoding="utf8")
    elif defect == "extra":
        (folder / "new.json").write_text("{}", encoding="utf8")
    else:
        digest = "0" * 64
    with pytest.raises(ValueError):
        audit.verify(folder, digest)


def test_wrong_version_and_exported_substitute(tmp_path):
    path = tmp_path / "sample.dxf"
    path.write_bytes(b"AutoCAD Binary DXF\r\n\x1a\x00fake")
    with pytest.raises(ValueError):
        audit.check_input(path, "dxf", "a" * 64)
    with pytest.raises(ValueError):
        audit.check_input(path, "dwg", audit.sha(path))

def test_empty_and_explicit_bylayer_are_equivalent_only_with_same_effective_style():
    a = dict(figure()[0], raw_style="")
    b = dict(a, raw_style="BYLAYER")
    assert not audit.delta([a], [b])
    b["style"] = "Hidden"
    assert audit.delta([a], [b]) == {"1": ["style"]}


def test_number_outside_text_anchor_is_not_attached_by_proximity():
    entities = figure()
    entities.append(dict(entities[2], id="A", at=[-4.1, 0], text="012A"))
    assert len(audit.geometry(entities)["circles"][0]["labels"]) == 1


def test_overlay_not_mistaken_for_connection_or_tap():
    entities = figure()
    result = audit.summarize_sources(entities)
    assert result["crossings"] == [{"strokes": [["5", "6"], ["8"]], "at": [0.0, 5.0]}]
    assert not result["nodes"]


def test_partial_overlap_is_not_a_second_signal():
    entities = figure()
    entities.append(dict(entities[4], id="A", points=[[0, 4], [0, 5]]))
    result = audit.summarize_sources(entities)
    assert len(result["overlaps"]) == 1
    assert len(result["links"]) == 1


@pytest.mark.parametrize("defect", ["duplicate", "missing", "crossed", "same", "tap", "other", "unseen"])
def test_reference_row_and_roles_are_bound_to_original_evidence(defect):
    data = graph()
    signal = audit.check_graph(data)["rows"][0]
    item = {"location": "S1", "reference": "s", "ends": {"1": "a", "2": "b"}, "taps": ["t"]}
    good = [item]
    audit.check_assignments(good, [signal])
    if defect == "duplicate":
        good.append(deepcopy(item))
    elif defect == "missing":
        good.clear()
    elif defect == "crossed":
        item["ends"] = {"1": "b", "2": "a"}
    elif defect == "same":
        item["ends"]["2"] = "a"
    elif defect == "tap":
        item["ends"]["2"], item["taps"][0] = "t", "b"
    elif defect == "other":
        item["reference"] = "z"
    else:
        item["taps"].append("u")
    with pytest.raises(ValueError):
        audit.check_assignments(good, [signal])


def test_wrong_or_ambiguous_binding_cannot_localize_reference():
    data = {"header": {"DocUID": "doc"}, "links": {"rep": [9, "sym", "rep"]}}
    raw = {"contract": "signal266-reference-only", "doc_uid": None, "attrs": [],
           "graphics": [["Sheet1", 9, "SYMBOL", [0.01, 0.02]]]}
    result = audit.reference_graphics(data, raw)
    assert result["doc_identity"] == "missing"
    assert result["by_model"]["sym"][0]["uda"] == "missing"
    raw["doc_uid"] = "other"
    with pytest.raises(ValueError):
        audit.reference_graphics(data, raw)
    raw["doc_uid"] = "doc"
    raw["attrs"] = [[9, "other", "rep"]]
    with pytest.raises(ValueError):
        audit.reference_graphics(data, raw)
    raw["attrs"] = [[9, "sym", "rep"]]
    raw["graphics"] *= 2
    with pytest.raises(ValueError):
        audit.reference_graphics(data, raw)


def test_reference_cannot_be_used_in_source_stage(monkeypatch):
    monkeypatch.setattr(sys, "argv", ["signal266", "capture", "--dwg", "a", "--dxf", "b",
                                      "--probe", "p", "--approved", "d", "--out", "o",
                                      "--reference", "r"])
    with pytest.raises(SystemExit) as ex:
        audit.main()
    assert ex.value.code == 2


def test_one_source_can_support_several_review_rows_and_multiple_candidates():
    g = audit.summarize_sources(figure())
    source = {"dwg": figure(), "dxf": figure()}
    entry = {"location": "C01", "category": "switch", "basis": "double contact",
             "required": ["loop"], "evidence": {"dwg": [["5"], ["6"]], "dxf": [["5"], ["6"]]},
             "exclude": {"dwg": ["7"], "dxf": ["7"]}}
    report = audit.localize(entry, source)
    assert len(report["dwg"]["paths"]) == 2
    assert report["dxf"]["excluded"][0]["id"] == "7"
    assert report["dwg"]["logical_ports"] is None
    assert g["links"][0]["direction"] is None
    entry["evidence"]["dwg"][0] = ["unknown"]
    with pytest.raises(ValueError):
        audit.localize(entry, source)


def test_structural_port_issue_in_reference_stays_open():
    data = graph()
    data["edges"][1] = ("SignalPortComposition", "b", "i")
    assert ["signal_same_owner", "s"] in audit.check_graph(data)["review"]


def test_duplicate_assignment_by_location():
    rows = audit.check_graph(graph())["rows"]
    one = {"location": "C01", "reference": "s", "ends": {"1": "a", "2": "b"}, "taps": ["t"]}
    with pytest.raises(ValueError):
        audit.check_assignments([one, dict(one, reference="s2")], rows + [dict(rows[0], uid="s2")])


def test_distinct_crossing_end_is_not_counted_as_a_junction():
    result = audit.summarize_sources(figure())
    assert result["crossings"] and not result["nodes"]


def test_forged_reference_counts_do_not_pass():
    with pytest.raises(ValueError):
        audit.require_reference(audit.check_graph(graph()))


def test_disallow_number_only_and_blank_basis():
    entry = {"location": "C01", "category": "switch", "basis": " ",
             "required": ["lookup"], "evidence": {"dwg": [["5"]], "dxf": [["5"]]},
             "exclude": {"dwg": ["8"], "dxf": ["8"]}}
    with pytest.raises(ValueError):
        audit.localize(entry, {"dwg": figure(), "dxf": figure()})


def test_reference_dependency_is_joined_but_not_a_source_port():
    data = {"header": {"DocUID": "doc"}, "links": {"r": [4, "s", "r"]}}
    raw = {"contract": "signal266-reference-only", "doc_uid": None, "attrs": [[4, "s", "r"]],
           "graphics": [["sheet", 9, "POLY", [[0, 0], [0, 1]]]], "resolved": [[4, 9]]}
    hit = audit.reference_graphics(data, raw)["by_model"]["s"][0]
    assert hit["via_dependency"] and hit["geometry"][1] == 9 and hit["uda"] == "matched"
    raw["resolved"].append([4, 10])
    raw["graphics"].append(["sheet", 10, "POLY", []])
    with pytest.raises(ValueError):
        audit.reference_graphics(data, raw)


def test_orphan_reference_dependency_is_rejected():
    data = {"header": {"DocUID": "doc"}, "links": {"r": [4, "s", "r"]}}
    raw = {"contract": "signal266-reference-only", "doc_uid": None, "attrs": [[4, "s", "r"]],
           "graphics": [], "resolved": [[4, 9]]}
    with pytest.raises(ValueError):
        audit.reference_graphics(data, raw)


def test_same_owner_even_with_explicit_flow_has_no_proven_direction():
    data = graph()
    data["edges"][1] = ("SignalPortComposition", "b", "i")
    data["records"]["s"]["fields"]["IConnector"]["FlowDirection"] = "forward"
    row = audit.check_graph(data, {"s": "forward"})["rows"][0]
    assert not row["direction_verified"]


def test_stale_source_receipt_blocks_compare(tmp_path):
    with pytest.raises(ValueError):
        audit.read_source(tmp_path, "0" * 64, {})


def test_review_never_uses_excluded_geometry_as_positive_evidence():
    entry = {"location": "C01", "category": "temperature", "basis": "coincident line",
             "required": ["point list"], "evidence": {"dwg": [["5"]], "dxf": [["5"]]},
             "exclude": {"dwg": ["5"], "dxf": ["8"]}}
    with pytest.raises(ValueError):
        audit.localize(entry, {"dwg": figure(), "dxf": figure()})


def test_three_routes_are_source_only_and_independent(tmp_path):
    entities = figure()
    folder = tmp_path / "run"
    folder.mkdir()
    for name in ["dwg", "dxf", "ezdxf"]:
        audit.write(folder / (name + ".json"), entities)
        audit.write(folder / (name + "-geometry.json"), audit.summarize_sources(entities))
    approved = {"dwg": "a" * 64, "dxf": "b" * 64}
    tool = {"audit": audit.sha(Path(audit.__file__)), "pair": audit.sha(Path(audit.pair.__file__)),
            "probe_source": audit.sha(audit.HERE.parents[2] / "examples/pid266_probe.rs"),
            "lock": audit.sha(audit.HERE.parents[2] / "Cargo.lock")}
    audit.write(folder / "source.json", {"inputs": approved, "tools": tool, "differences": {}})
    digest = audit.seal(folder)
    rows, meta = audit.read_source(folder, digest, approved)
    assert len(rows) == 3 and meta["inputs"] == approved
    with pytest.raises(ValueError):
        audit.read_source(folder, digest, dict(approved, dxf="a" * 64))
    (folder / "dwg.json").write_text("[]", encoding="utf-8")
    with pytest.raises(ValueError):
        audit.read_source(folder, digest, approved)


def test_contact_tolerance_is_not_directional():
    raw = figure()
    for i in [4, 5]:
        raw[i]["points"] = [[0, 4.035], [0, 7]]
    contact = audit.geometry(raw)["links"][0]
    assert contact["contacts"][0][0]["gap_mm"] == pytest.approx(0.035)
    assert contact["direction"] is None and contact["ports"] == [None, None]


def test_duplicate_file_and_nonfinite_data_rejected(tmp_path):
    bad = tmp_path / "bad.json"
    for payload in ['{"a":1,"a":2}', '{"a":NaN}']:
        bad.write_text(payload, encoding="utf-8")
        with pytest.raises(ValueError):
            audit.read(bad)


def test_reference_data_alone_not_enough_to_invent_a_symbol():
    data = {"header": {"DocUID": "doc"}, "links": {"rep": [9, "sym", "rep"]}}
    with pytest.raises(ValueError):
        audit.reference_graphics(data, {"contract": "signal266-reference-only", "doc_uid": None,
                                        "attrs": [], "graphics": []})


def test_local_svg_encodes_cad_text():
    text = dict(figure()[2], text='<script>alert(1)</script>', insert=[0, 1])
    result = audit.diagram([text], [[text]], [])
    assert "<script>" not in result and "&lt;script&gt;" in result


def test_exact_count_alone_cannot_validate_wrong_tap_hosts():
    rows = []
    for index, count in enumerate([0, 0, 0, 0, 0, 2, 4]):
        def pt(n):
            return {"uid": f"p{index}-{n}", "owner_uid": f"o{index}-{n // 2}"}
        rows.append({"uid": f"s{index}", "ends": {"1": pt(10), "2": pt(12)},
                     "taps": [pt(n) for n in range(count)], "flow_direction": None})
    graph_data = {"rows": rows, "review": []}
    audit.require_reference(graph_data)
    rows[-1]["taps"][0]["owner_uid"] = rows[-1]["ends"]["1"]["owner_uid"]
    with pytest.raises(ValueError):
        audit.require_reference(graph_data)


def test_conflicting_direct_and_indirect_geometry_is_rejected():
    data = {"header": {"DocUID": "doc"}, "links": {"r": [4, "s", "r"]}}
    raw = {"contract": "signal266-reference-only", "doc_uid": None, "attrs": [[4, "s", "r"]],
           "graphics": [["sheet", 4, "SYMBOL", [0, 0]], ["sheet", 9, "POLY", []]],
           "resolved": [[4, 9]]}
    with pytest.raises(ValueError):
        audit.reference_graphics(data, raw)


def test_new_worksheet_cannot_preassign_original_evidence(monkeypatch, tmp_path):
    from argparse import Namespace
    data = graph()
    monkeypatch.setattr(audit, "read_source", lambda *args: None)
    monkeypatch.setattr(audit, "check_input", lambda *args: None)
    monkeypatch.setattr(audit.pair, "data_xml", lambda *args, **kwargs: data)
    monkeypatch.setattr(audit, "require_reference", lambda *args: None)
    monkeypatch.setattr(audit, "verify", lambda *args: None)
    audit.write(tmp_path / "approved.json", {"reference_data": "a" * 64})
    args = Namespace(approved=tmp_path / "approved.json", capture=tmp_path, digest="d" * 64,
                     reference=tmp_path / "sample.xml", out=tmp_path / "template.json")
    assert audit.worksheet(args) == 0
    item = audit.read(args.out)["items"][0]
    assert item["location"] == "" and item["evidence"] == {"dwg": [], "dxf": []}
    assert item["taps"] == ["t"] and item["ends"] == {"1": "a", "2": "b"}
    with pytest.raises(FileExistsError):
        audit.worksheet(args)
