"""Tests for the offline, non-authorising #271 instance check."""

import copy
import json
from pathlib import Path
from xml.etree import ElementTree as ET

import pytest

from valve_profile import VALVE_PROFILE


def instance(family=0, view=1, variant="11"):
    definition = VALVE_PROFILE["valves"][family]
    drawing = definition["views"][view]
    row = dict(uid="one", tag="TEST1234A", graphic_oids=[71],
               reference=drawing["path"].replace("/", "\\"), kind=definition["kind"],
               variant="PIDPipingComponent#" + variant, native_type=definition["component_type"],
               connection_type=drawing["connection_type"], leaf=definition["leaf"],
               candidate=definition["description"], model="value",
               model_source="override" if family == 0 else "recognition",
               model_value=definition["description"], diameter="value",
               diameter_source="recognition", diameter_value="1/2 in",
               unverified_required=[x for x in VALVE_PROFILE["required"]
                                    if x not in ("ItemTag", "NominalDiameter")], issues=[],
               profile_version="/".join(VALVE_PROFILE[k] for k in ("map_software", "tool_schema", "schema")))
    variants = json.loads((Path(__file__).resolve().parents[2] / "assets" /
                           "pid-class-map.json").read_text(encoding="utf-8"))["variants"]
    spec, = [v for v in variants if v["variant_id"] == row["variant"]]
    obj = ET.Element("PIDPipingComponent")
    ET.SubElement(obj, "IObject", UID=row["uid"], Name=row["tag"])
    ET.SubElement(obj, "IPipeCrossSectionItem", NominalDiameter=row["diameter_value"])
    ET.SubElement(obj, "IPipingComponent", PipModelCode=row["model_value"])
    ET.SubElement(obj, "IPBSItem")
    for key, value in spec["codelist_values"].items():
        iface, field = key.split(".")
        obj.find(iface).set(field, value)
    if "IInsulatedItem" in spec["interfaces"]:
        ET.SubElement(obj, "IInsulatedItem", InsulSpec="")
    return row, obj


def audit(row, obj):
    from check_valve_instances import compare_review
    return compare_review(row, obj)


@pytest.mark.parametrize("family,view,variant", [
    (0, 1, "11"), (0, 1, "31"), (0, 1, "46"),
    *((1, view, v) for view in (0, 1) for v in ("02", "06", "24", "34")),
    *((2, view, v) for view in (0, 1) for v in ("01", "04", "14", "20")),
])
def test_used_variants_are_definition_evidence_only(family, view, variant):
    row, obj = instance(family, view, variant)
    before = copy.deepcopy(row), ET.tostring(obj)
    assert audit(row, obj) == {"required_unverified"}
    assert before == (row, ET.tostring(obj))


@pytest.mark.parametrize("family,view,variant", [(0, 1, "11"), (1, 0, "06"), (2, 1, "01")])
@pytest.mark.parametrize("state,origin,value", [
    ("missing", "missing", None), ("empty", "override", ""), ("empty", "author", "  ")])
def test_model_absence_and_explicit_clear_do_not_authorise_a_description(family, view, variant, state, origin, value):
    row, obj = instance(family, view, variant)
    row.update(model=state, model_source=origin, model_value=value, issues=["model_unconfirmed"])
    component = obj.find("IPipingComponent")
    component.set("PipModelCode", value or "")
    assert audit(row, obj) == {"model_unconfirmed", "required_unverified"}
    component.set("PipModelCode", row["candidate"])
    assert "model_changed" in audit(row, obj)
    del component.attrib["PipModelCode"]
    assert "model_attribute_missing" in audit(row, obj)


@pytest.mark.parametrize("field,value,reason", [
    ("kind", "VALVE_BALL", "definition_conflict"),
    ("native_type", 23, "definition_conflict"),
    ("connection_type", 10001, "definition_conflict"),
    ("variant", "PIDPipingComponent#01", "definition_conflict"),
    ("variant", None, "definition_conflict"),
    ("leaf", "BALL", "definition_conflict"),
    ("profile_version", "unknown", "profile_version_conflict"),
    ("candidate", "Ball valve", "definition_conflict"),
    ("tag", "TEST1234", "identity_conflict"),
    ("uid", "other", "identity_conflict"),
    ("model_source", "missing", "model_evidence_conflict"),
    ("diameter_source", "missing", "diameter_evidence_conflict"),
    ("unverified_required", ["ModelCode"], "required_evidence_conflict"),
])
def test_conflicting_row_cannot_hide_behind_valid_data(field, value, reason):
    row, obj = instance()
    row[field] = value
    assert reason in audit(row, obj)


def test_gate_welded_view_has_no_exact_variant():
    row, obj = instance(0, 0, "11")
    assert "definition_conflict" in audit(row, obj)


def test_missing_diameter_does_not_borrow_port_size():
    row, obj = instance()
    row.update(diameter="missing", diameter_source="missing", diameter_value=None, issues=["diameter_missing"])
    row["unverified_required"].append("NominalDiameter")
    section = obj.find("IPipeCrossSectionItem")
    del section.attrib["NominalDiameter"]
    assert audit(row, obj) == {"diameter_missing", "required_unverified"}
    section.set("NominalDiameter", "")
    assert "diameter_changed" in audit(row, obj)
    section.set("NominalDiameter", "25 mm")
    assert "diameter_changed" in audit(row, obj)


@pytest.mark.parametrize("value", ["0 mm", "1/0 in", "25", "1.5 MPa", "-20 mm", "1/3 in", "1-2/2 in"])
def test_bad_units_or_unrepresentable_diameters(value):
    row, obj = instance()
    row["diameter_value"] = value
    obj.find("IPipeCrossSectionItem").set("NominalDiameter", value)
    assert "diameter_invalid" in audit(row, obj)


def test_equivalent_size_spelling_is_still_visible():
    row, obj = instance()
    obj.find("IPipeCrossSectionItem").set("NominalDiameter", "0.5 in")
    assert audit(row, obj) == {"diameter_spelling", "required_unverified"}


def test_status_pair_and_insulation_are_separate_from_type():
    row, obj = instance()
    obj.find("IPBSItem").set("ConstructionStatus", "@ExistingConstruction")
    ET.SubElement(obj, "IInsulatedItem", InsulSpec="")
    assert audit(row, obj) == {"required_unverified", "status_differs", "insulation_differs"}
    obj.find("IPipingComponent").set("PipingComponentType2", "wrong")
    assert "enum_conflict" in audit(row, obj)


def pair():
    row, obj = instance()
    root = ET.Element("Container", DocUID="doc", CompSchema="PIDComponent", Scope="Data",
                      SchemaVersion="04.02.17.01", DocName="TEST", Plant="LOCAL")
    ET.SubElement(ET.SubElement(root, "PIDDrawing"), "IObject", UID="doc")
    root.append(obj)
    rep = ET.SubElement(root, "PIDRepresentation")
    ET.SubElement(rep, "IObject", UID="rep")
    ET.SubElement(rep, "IDrawingRepresentation", GraphicOID="71")
    for uid, first, second, rel in [("a", "doc", "rep", "DwgRepresentationComposition"),
                                    ("b", "rep", "one", "DrawingItems")]:
        edge = ET.SubElement(root, "Rel")
        ET.SubElement(edge, "IObject", UID=uid)
        ET.SubElement(edge, "IRel", UID1=first, UID2=second, DefUID=rel)
    return {"doc_uid": "doc", "drawing_name": "TEST", "plant": "LOCAL", "valve_reviews": [row]}, root


@pytest.mark.parametrize("case", ["document", "duplicate", "missing", "graphic", "owner", "link",
                                  "orphan", "extra representation", "silent omission", "duplicate interface"])
def test_cross_binding_never_uses_tag_as_a_join_key(case):
    from check_valve_instances import compare_bundle
    report, root = pair()
    row, = report["valve_reviews"]
    if case == "document":
        report["doc_uid"] = "other"
    elif case == "duplicate":
        report["valve_reviews"].append(copy.deepcopy(row))
    elif case == "missing":
        report.pop("valve_reviews")
    elif case == "graphic":
        row["graphic_oids"] = [72]
    elif case == "owner":
        root.find("Rel/IRel").set("UID1", "other")
    elif case == "link":
        root.findall("Rel/IRel")[1].set("UID2", "other")
    elif case == "orphan":
        root.remove(root.find("PIDPipingComponent"))
    elif case == "extra representation":
        r = copy.deepcopy(root.find("PIDRepresentation"))
        r.find("IObject").set("UID", "rep2")
        r.find("IDrawingRepresentation").set("GraphicOID", "72")
        root.append(r)
        for i, edge in enumerate(root.findall("Rel")):
            e = copy.deepcopy(edge)
            e.find("IObject").set("UID", "edge" + str(i))
            e.find("IRel").set("UID2" if i == 0 else "UID1", "rep2")
            root.append(e)
    elif case == "silent omission":
        other = copy.deepcopy(root.find("PIDPipingComponent"))
        other.find("IObject").set("UID", "two")
        root.append(other)
        summary = compare_bundle(report, root)
        assert summary["reviewed"] == 1 and summary["findings"]["unreviewed_type_match"] == 1
        return
    else:
        ET.SubElement(root.find("PIDPipingComponent"), "IPipingComponent")
    with pytest.raises(ValueError):
        compare_bundle(report, root)


def test_aggregate_preserves_unknowns_without_leaking_private_fields():
    from check_valve_instances import compare_bundle
    report, root = pair()
    summary = compare_bundle(report, root, {5016})
    assert summary["released"] is False and summary["reviewed"] == 1
    assert summary["dictionary_checked"] is True
    assert summary["findings"] == {"required_unverified": 1}
    assert len(summary["pending_fields"]) == 13
    assert "TEST1234A" not in json.dumps(summary)
    assert compare_bundle(report, root, {25})["findings"]["diameter_outside_project"] == 1


def test_same_wrong_model_in_both_places_is_not_confirmation():
    row, obj = instance()
    row.update(model_value="Ball valve", model_source="external")
    obj.find("IPipingComponent").set("PipModelCode", "Ball valve")
    assert "model_conflict" in audit(row, obj)


def test_model_does_not_prove_other_required_fields():
    row, obj = instance()
    row.update(unverified_required=[])
    assert "source_fields_not_attested" in audit(row, obj)


@pytest.mark.parametrize("value", ["1-1/2 in", "1 1/2 in", "1.5 in"])
def test_exact_diameter_units(value):
    from check_valve_instances import diameter_code
    assert diameter_code(value) == 5048
    assert diameter_code("40 mm") == 40


@pytest.mark.parametrize("case", ["schema", "name", "plant", "version", "scope", "unknown issues", "malformed oid"])
def test_reject_mixed_versions_and_malformed_inputs(case):
    from check_valve_instances import compare_bundle
    coverage, data = pair()
    if case == "schema":
        data.set("CompSchema", "DocVersioningComponent")
    elif case == "scope":
        data.set("Scope", "Meta")
    elif case == "name":
        coverage["drawing_name"] = "DIFFERENT"
    elif case == "plant":
        coverage["plant"] = "ANOTHER"
    elif case == "version":
        data.set("SchemaVersion", "99.99")
    elif case == "unknown issues":
        coverage["valve_reviews"][0]["issues"] = {"untrusted": True}
    else:
        data.find("PIDRepresentation/IDrawingRepresentation").set("GraphicOID", "+71")
    with pytest.raises(ValueError):
        compare_bundle(coverage, data)


def test_explicit_model_issue_cannot_be_removed_from_the_report():
    row, obj = instance()
    row.update(model="missing", model_source="missing", model_value=None)
    obj.find("IPipingComponent").set("PipModelCode", "")
    assert "issue_evidence_conflict" in audit(row, obj)


@pytest.mark.parametrize("field", ["ItemTag", "NominalDiameter"])
def test_present_field_cannot_be_reported_missing(field):
    row, obj = instance()
    row["unverified_required"].append(field)
    assert "required_evidence_conflict" in audit(row, obj)


def test_reuse_and_insulation_cannot_conceal_an_incomplete_pair():
    row, obj = instance(1, 0, "34")
    del obj.find("IPBSItem").attrib["ConstructionStatus2"]
    del obj.find("IInsulatedItem").attrib["InsulSpec"]
    assert {"status_differs", "insulation_attribute_missing"} <= audit(row, obj)


def test_cli_prints_counts_only_even_on_a_bad_document(tmp_path, capsys, monkeypatch):
    from check_valve_instances import main
    report, root = pair()
    path, xml = tmp_path / "private.json", tmp_path / "private.xml"
    path.write_text(json.dumps(report), encoding="utf-8-sig")
    ET.ElementTree(root).write(xml, encoding="utf-8")
    monkeypatch.setattr("sys.argv", ["check", str(path), str(xml)])
    main()
    disclosure = capsys.readouterr()
    assert json.loads(disclosure.out)["released"] is False
    assert "TEST1234A" not in disclosure.out and "private" not in disclosure.out
    path.write_text("{", encoding="utf-8")
    with pytest.raises(SystemExit) as error:
        main()
    assert error.value.code == 2
    result = capsys.readouterr()
    assert "private" not in result.err and "TEST1234A" not in result.err and not result.out


def test_equal_names_are_separate_instances_and_untrusted_diagnostics_are_not_disclosed():
    from check_valve_instances import compare_bundle
    report, root = pair()
    other = copy.deepcopy(root.find("PIDPipingComponent"))
    other.find("IObject").set("UID", "two")
    root.append(other)
    rep = ET.SubElement(root, "PIDRepresentation")
    ET.SubElement(rep, "IObject", UID="rep2")
    ET.SubElement(rep, "IDrawingRepresentation", GraphicOID="72")
    for uid, first, second, rel in [("c", "doc", "rep2", "DwgRepresentationComposition"),
                                    ("d", "rep2", "two", "DrawingItems")]:
        edge = ET.SubElement(root, "Rel")
        ET.SubElement(edge, "IObject", UID=uid)
        ET.SubElement(edge, "IRel", UID1=first, UID2=second, DefUID=rel)
    row = copy.deepcopy(report["valve_reviews"][0])
    row.update(uid="two", graphic_oids=[72], issues=["PRIVATE_NOTE"], model_source="PRIVATE_NOTE")
    report["valve_reviews"].append(row)
    result = compare_bundle(report, root)
    assert result["reviewed"] == 2 and result["findings"]["reported_issue"] == 1
    assert "PRIVATE_NOTE" not in json.dumps(result)


def probe():
    family = VALVE_PROFILE["valves"][0]
    views = [dict(view, variant_supported=(i == 1)) for i, view in enumerate(family["views"])]
    path = family["views"][1]["path"].replace("/", "\\")
    base = dict(variant=family["default_variant"], symbol=path)
    row = dict(base, body=[10, 11, 12, 13, 14], text=[92], raw=["GV1234A"], state="paired", views=views, at=[0, 0])
    src = dict(base, handle=10, hash="a" * 64, known=True, at=[0, 0], family="gate",
               layer="gate", name="shape sample", ignored=False, members=row["body"].copy(), labels=[92], tag="GV1234A",
               nominal="", **{"class": "PIDPipingComponent"})
    symbol = dict(entity_handle=10, known=True, layer="gate", tag=src["tag"], tag_handles=[92],
                  member_handles=src["members"].copy(), symbol_path=path, variant_id=base["variant"],
                  sppid_class=src["class"], at=[0, 0], ports=[[i, 0] for i in range(5)], source_block="shape sample")
    return {"valve_review": [row], "sources": [src], "symbols": [symbol]}


def test_tagged_gate_probe_is_not_published_data():
    from check_valve_instances import compare_candidates
    data = probe()
    before = copy.deepcopy(data)
    stats = compare_candidates(data)
    assert stats["released"] is False and stats["reviewed"] == 1
    assert stats["families"]["VALVE_GATE"] == {
        "bodies": 1, "tagged": 1, "paired": 1, "no_direct": 1, "five_points": 1, "suffix": 1}
    assert "GV1234A" not in json.dumps(stats)
    assert before == data


@pytest.mark.parametrize("case", ["member", "variant", "view", "connection", "class", "suffix",
                                  "missing", "size", "source", "duplicate", "hold", "wrong_type"])
def test_unproved_candidate_evidence_is_rejected(case):
    from check_valve_instances import compare_candidates
    data = probe()
    row, src, sym = (data[key][0] for key in ("valve_review", "sources", "symbols"))
    if case == "member":
        row["body"].pop()
    elif case == "variant":
        src["variant"] = "PIDPipingComponent#01"
    elif case == "view":
        row["views"][0]["variant_supported"] = True
    elif case == "connection":
        row["views"][1]["connection_type"] = 10001
    elif case == "class":
        src["class"] = "PIDNozzle"
    elif case == "suffix":
        src["tag"] = "GV1234"
    elif case == "missing":
        data["symbols"] = []
    elif case == "size":
        sym["nominal_diameter"] = "2 in"
    elif case == "source":
        sym["tag_handles"] = [91]
    elif case == "duplicate":
        data["valve_review"].append(copy.deepcopy(row))
    elif case == "hold":
        src["valve_hold"] = "pending"
    else:
        sym["layer"] = "ball-valve"
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_held_or_block_only_candidates_remain_pending():
    from check_valve_instances import compare_candidates
    data = probe()
    data["symbols"][0]["source_block"] = "GATE VALVE TYPE 2"
    data["symbols"][0]["layer"] = "PIPING"
    data["sources"][0].update(layer="PIPING", name=data["symbols"][0]["source_block"])
    data["valve_review"][0]["state"] = "disputed"
    data["sources"][0]["valve_hold"] = "PRIVATE_REASON"
    stats = compare_candidates(data)
    assert stats["unconfirmed"] == 1 and stats["held"] == 1
    assert not stats["families"] and "PRIVATE_REASON" not in json.dumps(stats)


def test_frozen_tag_requires_exact_suffix_and_text_handle():
    from check_valve_instances import compare_candidates
    data = probe()
    data["valve_review"][0]["raw"] = ["GV1234B"]
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_body_missing_entire_review_cannot_silently_reduce_the_total():
    from check_valve_instances import compare_candidates
    data = probe()
    sym = copy.deepcopy(data["symbols"][0])
    sym.update(entity_handle=101, member_handles=[101], tag_handles=[102], tag="GV1235")
    data["symbols"].append(sym)
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_same_sheet_continuity_needs_members_and_points_as_separate_checks():
    from check_valve_instances import gate_continuity
    data = probe()
    data["sources"][0]["hash"] = "1" * 64
    previous = copy.deepcopy(data)
    old = previous["symbols"][0]
    old["member_handles"].append(88)
    previous["sources"][0]["members"] = old["member_handles"].copy()
    old["ports"][0] = [-1, 0]
    stats = gate_continuity(previous, data)
    assert stats["trimmed"] == stats["point_change"] == stats["retained"] == 1
    assert stats["added"] == stats["lost"] == 0
    old["member_handles"] = [10, 55, 56]
    previous["sources"][0]["members"] = old["member_handles"].copy()
    assert gate_continuity(previous, data)["rebound"] == 1
    previous["sources"][0]["tag"] = old["tag"] = "GV1234B"
    stats = gate_continuity(previous, data)
    assert stats["lost"] == stats["added"] == 1
    assert "GV1234" not in json.dumps(stats)
    previous["sources"][0]["tag"] = old["tag"] = "GV1234A"
    previous["sources"][0]["labels"] = old["tag_handles"] = [93]
    assert gate_continuity(previous, data)["lost"] == 1
    previous["sources"][0]["hash"] = "2" * 64
    with pytest.raises(ValueError):
        gate_continuity(previous, data)


def test_continuity_rejects_duplicate_old_anchor_even_when_name_matches():
    from check_valve_instances import gate_continuity
    data = probe()
    data["sources"][0]["hash"] = "2" * 64
    previous = copy.deepcopy(data)
    previous["symbols"].append(copy.deepcopy(previous["symbols"][0]))
    with pytest.raises(ValueError):
        gate_continuity(previous, data)


def test_probe_never_requires_evidence_from_orphan_text():
    from check_valve_instances import compare_candidates
    data = probe()
    data["valve_review"].append({"body": [], "raw": ["PRIVATE"]})
    stats = compare_candidates(data)
    assert stats["reviewed"] == 1 and "PRIVATE" not in json.dumps(stats)


@pytest.mark.parametrize("value", ["0.5 in", "1/2 in", "1-1/2 in", "1 1/2 in", "25 mm"])
def test_membership_uses_native_codes_not_rounded_millimetres(value):
    from check_valve_instances import compare_review
    row, obj = instance()
    row["diameter_value"] = value
    obj.find("IPipeCrossSectionItem").set("NominalDiameter", value)
    assert compare_review(row, obj, {25, 5016, 5048}) == {"required_unverified"}
    assert "diameter_outside_project" in compare_review(row, obj, {15, 40})


@pytest.mark.parametrize("case", ["denominator", "signature", "omitted unit", "lost_suffix",
                                  "annotation", "duplicate_label", "other family", "view"])
def test_candidate_is_independent_of_nearby_text_and_same_name_paths(case):
    from check_valve_instances import compare_candidates
    data = probe()
    row, src, sym = (data[key][0] for key in ("valve_review", "sources", "symbols"))
    if case == "denominator":
        src["nominal"] = sym["nominal_diameter"] = "1/3 in"
        assert compare_candidates(data)["families"]["VALVE_GATE"]["diameter_invalid"] == 1
        return
    if case == "signature":
        row["symbol"] = src["symbol"] = sym["symbol_path"] = "other/Gate Valve Type 2.sym"
    elif case == "omitted unit":
        src["nominal"] = sym["nominal_diameter"] = "25"
        assert compare_candidates(data)["families"]["VALVE_GATE"]["diameter_invalid"] == 1
        return
    elif case == "lost_suffix":
        row["raw"] = ["GV1234"]
    elif case == "annotation":
        row["raw"] = ["GV1234A 1/2\""]
    elif case == "duplicate_label":
        row["text"] = src["labels"] = sym["tag_handles"] = [92, 92]
    elif case == "other family":
        row["raw"] = ["BV1234A"]
        sym["tag"] = src["tag"] = "BV1234A"
    elif case == "view":
        row["views"][0]["path"] = "other"
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_candidate_requires_evidence_for_reuse_and_attached_size():
    from check_valve_instances import compare_candidates
    data = probe()
    f = VALVE_PROFILE["valves"][2]
    row, src, sym = (data[key][0] for key in ("valve_review", "sources", "symbols"))
    row["variant"] = src["variant"] = sym["variant_id"] = f["default_variant"]
    row["symbol"] = src["symbol"] = sym["symbol_path"] = f["views"][1]["path"]
    row["views"] = [dict(view, variant_supported=True) for view in f["views"]]
    sym["tag"] = src["tag"] = "BV1234A"
    src["layer"] = sym["layer"] = f["family"]
    row["raw"] = ['BV1234A 1/2"（利旧）']
    sym["description"] = "利旧"
    sym["nominal_diameter"] = src["nominal"] = "0.5 in"
    assert compare_candidates(data)["families"]["VALVE_BALL"]["reuse"] == 1
    sym["nominal_diameter"] = src["nominal"] = "1 in"
    with pytest.raises(ValueError):
        compare_candidates(data)
    sym["nominal_diameter"] = src["nominal"] = "1/2 in"
    sym["description"] = None
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_distinct_occurrences_with_same_tag_cannot_share_the_same_text():
    from check_valve_instances import compare_candidates
    data = probe()
    other = copy.deepcopy(data)
    other["symbols"][0].update(entity_handle=99, member_handles=[99])
    other["sources"][0].update(handle=99, members=[99])
    other["valve_review"][0].update(body=[99])
    for key in data:
        data[key].extend(other[key])
    with pytest.raises(ValueError):
        compare_candidates(data)


@pytest.mark.parametrize("case", ["mixed input", "duplicate view", "shared handle", "unknown state",
                                  "unsupported control", "stale points"])
def test_probe_conflicts_do_not_count_as_another_confirmation(case):
    from check_valve_instances import compare_candidates, gate_continuity
    data = probe()
    row, src, sym = (data[key][0] for key in ("valve_review", "sources", "symbols"))
    src["hash"] = "a" * 64
    if case == "mixed input":
        data["sources"].append(dict(src, handle=88, hash="b" * 64))
    elif case == "duplicate view":
        row["views"].append(copy.deepcopy(row["views"][0]))
    elif case == "shared handle":
        src["labels"] = sym["tag_handles"] = row["text"] = [10]
    elif case == "unknown state":
        row.update(state="other")
        src["valve_hold"] = "review"
    elif case == "unsupported control":
        old = copy.deepcopy(data)
        old["symbols"][0]["variant_id"] = "PIDPipingComponent#01"
        with pytest.raises(ValueError):
            gate_continuity(old, data)
        return
    else:
        sym["ports"] = None
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_two_rows_and_a_materialised_clear_remain_distinct():
    from check_valve_instances import compare_candidates
    data = probe()
    src, sym, row = (data[key][0] for key in ("sources", "symbols", "valve_review"))
    src["labels"] = sym["tag_handles"] = row["text"] = [92, 93]
    row["raw"] = ["GV", "1234A"]
    assert compare_candidates(data)["families"]["VALVE_GATE"]["tagged"] == 1
    row, obj = instance()
    row.update(diameter="empty", diameter_source="override", diameter_value="", issues=["diameter_missing"])
    row["unverified_required"].append("NominalDiameter")
    obj.find("IPipeCrossSectionItem").set("NominalDiameter", "")
    assert audit(row, obj) == {"required_unverified", "diameter_missing"}


def test_wrong_version_and_duplicate_key_never_return_a_valid_report(tmp_path, capsys, monkeypatch):
    from check_valve_instances import main
    path = tmp_path / "input.json"
    data = json.dumps(probe())
    path.write_text('{"symbols": [],' + data[1:], encoding="utf-8")
    monkeypatch.setattr("sys.argv", ["check", "--probe", str(path)])
    with pytest.raises(SystemExit) as error:
        main()
    assert error.value.code == 2
    log = capsys.readouterr()
    assert not log.out and "input.json" not in log.err and "GV1234A" not in log.err


def test_optional_project_map_validates_the_loaded_dictionary(monkeypatch, tmp_path):
    from check_valve_instances import project_sizes
    import check_valve_profile
    import valve_profile
    monkeypatch.setattr(check_valve_profile, "check_reference", lambda root: None)
    seen = []
    monkeypatch.setattr(valve_profile, "check_map", lambda root, profile: seen.append(root))
    folder = tmp_path / "SmartPlant Resources"
    folder.mkdir()
    xml = ET.Element("Container")
    for i in range(1, 83):
        ET.SubElement(ET.SubElement(xml, "Rel"), "IRel", UID1="SP_8", DefUID="MapEnumListMapEnum",
                      UID2=f"SP_8_{i}")
    path = folder / "SPPIDDataMap.xml"
    ET.ElementTree(xml).write(path)
    assert project_sizes(tmp_path) == set(range(1, 83))
    assert len(seen) == 1
    xml.remove(xml[0])
    ET.ElementTree(xml).write(path)
    with pytest.raises(ValueError):
        project_sizes(tmp_path)


@pytest.mark.parametrize("case", ["wrong pin", "changed centre", "duplicate point", "unknown body",
                                  "missing point", "false handle", "invalid number", "omitted suffix"])
def test_bad_source_or_geometry_does_not_establish_a_pair(case):
    from check_valve_instances import compare_candidates
    data = probe()
    src, sym, row = (data[key][0] for key in ("sources", "symbols", "valve_review"))
    if case == "wrong pin":
        del src["hash"]
    elif case == "changed centre":
        row["at"] = [1, 1]
    elif case == "duplicate point":
        sym["ports"][1] = sym["ports"][0]
    elif case == "unknown body":
        src["known"] = False
    elif case == "missing point":
        sym["ports"].pop()
    elif case == "false handle":
        src["labels"] = sym["tag_handles"] = row["text"] = [True]
    elif case == "invalid number":
        sym["ports"][0][0] = float("inf")
    else:
        row.update(state="disputed", raw=["GV1234"])
        src["valve_hold"] = "pending"
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_pipe_gap_is_held_even_with_a_size_and_a_tag():
    from check_valve_instances import compare_candidates
    data = probe()
    src, sym, row = (data[key][0] for key in ("sources", "symbols", "valve_review"))
    f = VALVE_PROFILE["valves"][2]
    row.update(state="provisional", raw=["BV1234A"], text=[10], body=[10],
               views=[dict(v, variant_supported=True) for v in f["views"]])
    src.update(valve_hold="pending", family="gap", labels=[10], members=[10], nominal="1 in",
               name="shape labelled pipe gap", layer=f["family"])
    sym.update(source_block="shape labelled pipe gap", layer=f["family"], ports=[], member_handles=[10],
               nominal_diameter="1 in", tag_handles=[10])
    sym["tag"] = src["tag"] = "BV1234A"
    row["variant"] = src["variant"] = sym["variant_id"] = f["default_variant"]
    row["symbol"] = src["symbol"] = sym["symbol_path"] = f["views"][1]["path"]
    summary = compare_candidates(data)
    assert summary["held"] == 1 and summary["source_family_differences"] == 1
    assert summary["families"]["VALVE_BALL"]["no_points"] == 1
    assert not summary["families"]["VALVE_BALL"].get("paired")
    src.pop("valve_hold")
    row["state"] = "paired"
    with pytest.raises(ValueError):
        compare_candidates(data)


@pytest.mark.parametrize("tag,raw", [
    ("GV123", ["GV123"]), ("GV1234A", ["GV1234a"]), ("GV1234A", ["gv1234A"]),
    ("GV1234A", ["G", "V1234A"]), ("GV1234A", ["GV1", "234A"]),
    ("GV1234A", ["GV", "123", "4A"]), ("GV1234A", ["GV1234A\n(利旧)"]),
    ("GV1234A", ["GV1234A", ""]), ("GV1234a", ["GV1234A"]),
])
def test_malformed_rows_cannot_restore_a_label(tag, raw):
    from check_valve_instances import compare_candidates
    data = probe()
    src, sym, row = (data[key][0] for key in ("sources", "symbols", "valve_review"))
    row["raw"] = raw
    src["tag"] = sym["tag"] = tag
    src["labels"] = sym["tag_handles"] = row["text"] = list(range(92, 92 + len(raw)))
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_automatic_gate_description_is_unexpected_on_this_revision():
    row, obj = instance()
    row["model_source"] = "recognition"
    assert "unexpected_gate_model_source" in audit(row, obj)
    for source in ("override", "external", "author"):
        row["model_source"] = source
        assert audit(row, obj) == {"required_unverified"}


@pytest.mark.parametrize("case", ["hold text", "unknown bool", "duplicate anchor", "duplicate text",
                                  "unknown layer format", "ignored body", "missing source name"])
def test_frozen_assignment_cannot_silently_change_denominators(case):
    from check_valve_instances import compare_candidates, gate_continuity
    data = probe()
    src, sym, row = (data[key][0] for key in ("sources", "symbols", "valve_review"))
    if case == "hold text":
        row["overlapping_text"] = [99]
    elif case == "unknown bool":
        row["views"][1]["variant_supported"] = 1
    elif case.startswith("duplicate"):
        old = copy.deepcopy(data)
        duplicate = copy.deepcopy(sym)
        if case == "duplicate anchor":
            duplicate.update(tag="GV1235", tag_handles=[99])
        else:
            duplicate.update(tag="GV1235", entity_handle=20, member_handles=[20])
        old["symbols"].append(duplicate)
        with pytest.raises(ValueError):
            gate_continuity(old, data)
        return
    elif case == "unknown layer format":
        src["layer"] = None
    elif case == "ignored body":
        src["ignored"] = True
    else:
        src["name"] = ""
    with pytest.raises(ValueError):
        compare_candidates(data)


def test_original_cad_layer_and_insert_name_are_distinct_from_recognition():
    from check_valve_instances import compare_candidates
    data = probe()
    src, sym = data["sources"][0], data["symbols"][0]
    src.update(layer="PIPING", name="Example block", family="VALVE")
    sym["source_block"] = "shape recovered valve"
    result = compare_candidates(data)
    assert result["source_name_differences"] == result["source_family_differences"] == 1
    assert result["families"]["VALVE_GATE"]["suffix"] == 1
    assert result["states"] == {"paired": 1}
    assert "Example block" not in json.dumps(result)
    assert not result["released"]


def test_hold_reasons_stay_countable_without_disclosing_them():
    from check_valve_instances import compare_candidates
    data = probe()
    src, row = data["sources"][0], data["valve_review"][0]
    src["valve_hold"] = "PRIVATE_REASON"
    row["state"] = "disputed"
    summary = compare_candidates(data)
    assert summary["states"] == {"disputed": 1}
    assert summary["families"]["VALVE_GATE"]["held_tagged"] == 1
    assert "PRIVATE_REASON" not in json.dumps(summary)


@pytest.mark.parametrize("case", ["missing source", "different tag", "wrong view", "wrong class",
                                  "duplicate source", "lost member", "old source only", "borrowed size"])
def test_previous_gate_needs_its_own_matching_source(case):
    from check_valve_instances import gate_continuity
    current = probe()
    before = copy.deepcopy(current)
    src = before["sources"][0]
    if case == "missing source":
        src["handle"] = 22
    elif case == "different tag":
        src["tag"] = "GV1234B"
    elif case == "wrong view":
        src["variant"] = "PIDPipingComponent#46"
    elif case == "wrong class":
        src["class"] = "PIDNozzle"
    elif case == "duplicate source":
        before["sources"].append(copy.deepcopy(src))
    elif case == "lost member":
        src["members"].pop()
    elif case == "old source only":
        before["symbols"] = []
    else:
        src["nominal"] = "3 in"
    with pytest.raises(ValueError):
        gate_continuity(before, current)


def test_same_text_and_no_shared_body_are_reported_separately():
    from check_valve_instances import gate_continuity
    before = probe()
    after = copy.deepcopy(before)
    after["sources"][0].update(handle=20, members=[20, 21])
    after["symbols"][0].update(entity_handle=20, member_handles=[20, 21])
    stats = gate_continuity(before, after)
    assert stats["disjoint_rebound"] == stats["retained"] == stats["entity_handle_change"] == 1
    assert stats["rebound"] == 1
