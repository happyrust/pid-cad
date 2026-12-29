"""Synthetic counterexamples for the offline B-line readback. No vendor inputs."""

from collections import defaultdict
from fractions import Fraction
from xml.etree import ElementTree as ET

import owner_observations as audit
import pytest
from owner_values import FieldIndex, measure
from test_pid_candidate import attributes, xml_pair


def pair():
    return [ET.fromstring(x) for x in xml_pair()]


def test_pair_identity_uses_independent_document_and_file():
    d, m = pair()
    audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")
    for doc, stem, target in [
        ("unrelated", "SYNTH-001", "P01"),
        (d.get("DocUID"), "OTHER", "P01"),
        (d.get("DocUID"), "SYNTH-001", "wrong"),
    ]:
        with pytest.raises(ValueError):
            audit.identity(d, m, doc, stem, target)


@pytest.mark.parametrize(
    "change",
    [
        "SchemaVersion",
        "SoftwareVersion",
        "ToolSignature",
        "File",
        "role",
        "revision",
    ],
)
def test_consistent_wrong_version_or_crossed_meta_is_rejected(change):
    d, m = pair()
    if change == "File":
        m.find("File/IObject").set("Name", "other.pid")
    elif change == "role":
        edge = m.find("Rel/IRel")
        edge.attrib["UID1"], edge.attrib["UID2"] = edge.get("UID2"), edge.get("UID1")
    elif change == "revision":
        m.find("DocumentRevision/IObject").set("UID", d.get("DocUID"))
    elif change == "ToolSignature":
        m.set(change, "other")
    else:
        for root in (d, m):
            root.set(change, "04.02.10.02")
    with pytest.raises(ValueError):
        audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")


def test_binary_endianness_and_dynamic_label():
    raw = attributes(oid=0x01020304, tag="GV0001A")[6:]
    audit.attribute_link(raw, 0x01020304, "GV0001A")
    for oid, tag in [(0x04030201, "GV0001A"), (0x01020304, "GV0001")]:
        with pytest.raises(ValueError):
            audit.attribute_link(raw, oid, tag)
    with pytest.raises(ValueError):
        audit.attribute_link(
            raw[:18] + raw[18:20][::-1] + raw[20:], 0x01020304, "GV0001A"
        )


def test_same_meta_cannot_establish_same_predecessor():
    row = {"source": "a" * 64, "frame": "b" * 64, "predecessor": "c" * 64}
    assert audit.lineage(row, row.copy()) == []
    for role in row:
        assert audit.lineage(row, {**row, role: "d" * 64}) == [role]
    with pytest.raises(ValueError):
        audit.lineage(row, {})


@pytest.mark.parametrize(
    "label, expected",
    [
        ("1/2 in", Fraction(1, 2)),
        ("0.5 in", Fraction(1, 2)),
        ("1-1/2 in", Fraction(3, 2)),
        ("2 3/8 in", Fraction(19, 8)),
        ("25 mm", 25),
    ],
)
def test_exact_diameter(label, expected):
    assert measure("NominalDiameter", label) == (expected, label.split()[-1])


@pytest.mark.parametrize(
    "value",
    [
        "1/0 in",
        "3/2 in",
        "-1 in",
        "0 in",
        "5",
        "3 mmHg",
        "1/2 mm",
        "1/3 in",
        "NaN in",
    ],
)
def test_invalid_diameter(value):
    with pytest.raises(ValueError):
        measure("NominalDiameter", value)


def test_pressure_does_not_erase_reference_or_precision():
    assert measure("ReliefPressure", "0.50 MPa") == (Fraction(1, 2), "MPa")
    assert measure("ReliefPressure", "0.50 MPag") == (Fraction(1, 2), "MPag")
    for value in ("0 MPa", "-1 MPa", "2 bar", "NaN MPa", "1.2", "1e2 MPa"):
        with pytest.raises(ValueError):
            measure("ReliefPressure", value)


def schema():
    types = {
        "root": "EnumListType",
        "level": "EnumListLevelType",
        "a": "EnumEnum",
        "b": "EnumEnum",
        "x": "EnumEnum",
        "y": "EnumEnum",
    }
    g = defaultdict(lambda: defaultdict(set))
    g["Realizes"]["Valve"].add("I")
    g["Exposes"]["I"].update(["Type1", "Type2"])
    g["ScopedBy"]["Type1"].add("root")
    g["ScopedBy"]["Type2"].add("level")
    g["BaseEnumListForEnumLevel"]["root"].add("level")
    g["Contains"]["root"].update(["a", "x"])
    g["Contains"]["a"].add("b")
    g["Contains"]["x"].add("y")
    return types, g


def tool_map():
    return ET.fromstring("""
    <Container>
      <SPMapClassDef><IObject UID="tool_owner"/></SPMapClassDef>
      <SPMapEnumListDef><IObject UID="list"/></SPMapEnumListDef>
      <SPMapPropertyDef><IObject UID="prop"/><IMapPropertyDef ProcessPropertyCriteria="convert"/></SPMapPropertyDef>
      <SPMapEnumDef><IObject UID="src"/></SPMapEnumDef>
      <Rel><IRel DefUID="MapEnumToEnum" UID1="src" UID2="a"/></Rel>
      <Rel><IRel DefUID="MapEnumListMapEnum" UID1="list" UID2="src"/></Rel>
      <Rel><IRel DefUID="MapPropertyMapEnumList" UID1="prop" UID2="list"/></Rel>
      <Rel><IRel DefUID="MapPropertyToProperty" UID1="prop" UID2="Type1"/>
        <IMapRel End2MapValue="Valve"/></Rel>
      <Rel><IRel DefUID="MapClassMapProperties" UID1="tool_owner" UID2="prop"/></Rel>
    </Container>""")


def test_path_is_scoped_to_same_tool_property_and_class():
    obs = ("Valve", "I", "Type1", "a")
    index = FieldIndex(schema(), schema(), tool_map(), set())
    assert index.classify(obs) == "field_handler"
    for edit in ("wrong_class", "reverse", "other_property"):
        root = tool_map()
        if edit == "wrong_class":
            root.find("Rel/IMapRel").set("End2MapValue", "Other")
        else:
            node = root.find("Rel/IRel[@DefUID='MapPropertyToProperty']")
            if edit == "reverse":
                node.attrib["UID1"], node.attrib["UID2"] = (
                    node.get("UID2"),
                    node.get("UID1"),
                )
            else:
                node.set("UID1", "other")
        assert (
            FieldIndex(schema(), schema(), root, set()).classify(obs) == "target_only"
        )


def test_global_component_and_variant_are_distinct_evidence():
    obs = ("Valve", "I", "Type2", "b")
    assert (
        FieldIndex(schema(), schema(), tool_map(), {obs}).classify(obs)
        == "variant_only"
    )
    for side in (0, 1):
        definitions = [schema(), schema()]
        definitions[side][1]["Exposes"]["I"].remove("Type2")
        assert (
            FieldIndex(*definitions, tool_map(), {obs}).classify(obs) == "invalid_scope"
        )


def test_invalid_hierarchy_cannot_pass_by_value_membership():
    index = FieldIndex(schema(), schema(), tool_map(), set())
    assert index.chain("I", [("Type1", "a"), ("Type2", "b")])
    assert not index.chain("I", [("Type1", "a"), ("Type2", "y")])
    assert not index.chain("I", [("Type1", "b"), ("Type2", "a")])


def test_wrong_order_and_missing_references_are_not_repaired():
    kinds = {"P": "PIDPipingPort", "C": "PIDPipingComponent", "S": "PIDPipingConnector"}
    roles = {
        "PipingPortComposition": {
            "allowed_endpoints": [["PIDPipingPort", "PIDPipingComponent"]]
        },
        "PipingEnd1Conn": {
            "allowed_endpoints": [["PIDPipingPort", "PIDPipingConnector"]]
        },
    }
    good = [("PipingPortComposition", "P", "C"), ("PipingEnd1Conn", "P", "S")]
    assert not audit.check_edges(kinds, good, roles, set())
    assert audit.check_edges(
        kinds, [("PipingPortComposition", "C", "P")], roles, set()
    )["direction"]
    assert audit.check_edges(kinds, [("PipingEnd1Conn", "P", "Z")], roles, set())[
        "dangling"
    ]
    assert audit.check_edges(kinds, good * 2, roles, set())["duplicate_edge"] == 2
    gap = {("PipingPortComposition", "PIDPipingPort", "PIDPipingComponent")}
    assert audit.check_edges(kinds, good, roles, gap)["component_endpoint"] == 1


def test_same_shape_bad_tool_and_swapped_document_name():
    for key in ("ToolSignature", "SoftwareVersion", "SchemaVersion"):
        d, m = pair()
        d.set(key, "drift")
        m.set(key, "drift")
        with pytest.raises(ValueError):
            audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")
    for path in ("DocumentRevision", "DocumentVersion"):
        d, m = pair()
        m.find(path + "/IObject").set("Name", "other")
        audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")
        assert audit.version_names(m) == 1


def test_distinct_ports_cannot_share_end_but_taps_are_not_end_slots():
    kinds = {"A": "PIDPipingPort", "B": "PIDPipingPort", "S": "PIDPipingConnector"}
    contract = audit.SPEC["data_relations"]
    for kind, expected in [
        ("PipingEnd1Conn", 1),
        ("PipingEnd2Conn", 1),
        ("PipingTapOrFitting", 0),
    ]:
        rows = [(kind, "A", "S"), (kind, "B", "S")]
        assert (
            audit.check_edges(kinds, rows, contract, set())["duplicate_end"] == expected
        )


def test_same_class_cannot_hide_different_run_membership():
    kinds = {"S": "PIDPipingConnector", "A": "PIDPipeline", "B": "PIDPipeline"}
    rows = [("PipingConnectors", "S", "A"), ("PipingConnectors", "S", "B")]
    assert (
        audit.check_edges(kinds, rows, audit.SPEC["data_relations"], set())[
            "multiple_owners"
        ]
        == 1
    )


def test_missing_reverse_link_does_not_prove_process_point_identity():
    kinds = {"X": "PIDProcessPoint", "S": "PIDPipingConnector"}
    rows = [("ProcessPointCollection", "X", "S")]
    assert (
        audit.check_edges(kinds, rows, audit.SPEC["data_relations"], set())[
            "point_identity"
        ]
        == 1
    )


def test_m1_rejects_duplicate_edges_and_ambiguous_properties():
    import copy

    root = tool_map()
    root.append(copy.deepcopy(root.find("Rel")))
    with pytest.raises(ValueError):
        FieldIndex(schema(), schema(), root, set())
    root = tool_map()
    root.find("Rel/IMapRel/..").append(ET.Element("IMapRel", End2MapValue="Other"))
    with pytest.raises(ValueError):
        FieldIndex(schema(), schema(), root, set())


def test_wrong_or_omitted_units_or_hosts_cannot_look_clean():
    for value, present, expected in [
        (None, "missing", 0),
        ("", "empty", 0),
        ("0.50 MPa", "value", 0),
        ("0.50 MPag", "value", 1),
        ("0.50 bar", "value", 1),
    ]:
        d = ET.fromstring(
            '<Container><PIDInlineInstrument><IObject Name="PSV-0102A"/>'
            "<IPressureReliefItem/></PIDInlineInstrument></Container>"
        )
        if value is not None:
            d.find("PIDInlineInstrument/IPressureReliefItem").set(
                "ReliefPressure", value
            )
        result = audit.units(
            d, {("PIDInlineInstrument", "IPressureReliefItem", "ReliefPressure")}
        )
        assert result["ReliefPressure." + present] == 1
        assert result["review"] == expected
    d.find("PIDInlineInstrument/IObject").set("Name", "FT-0102")
    d.find("PIDInlineInstrument/IPressureReliefItem").set("ReliefPressure", "0.50 MPa")
    assert (
        audit.units(
            d, {("PIDInlineInstrument", "IPressureReliefItem", "ReliefPressure")}
        )["review"]
        == 1
    )


def test_invalid_scope_variant_and_unknown_target_never_pass_as_direct():
    root = tool_map()
    root.find("Rel/IRel").set("UID2", "missing")
    obs = ("Valve", "I", "Type2", "missing")
    index = FieldIndex(schema(), schema(), root, {obs})
    assert index.classify(obs) == "unresolved"
    assert index.classify(("Other", "I", "Type1", "a")) == "invalid_scope"
    assert index.classify(("Valve", "I", "Type1", "x")) == "no_route"


def test_held_does_not_mean_authorized():
    d, _ = pair()
    held = ET.SubElement(d, "PIDPipingComponent")
    ET.SubElement(held, "IObject", UID="v", Name="XF00")
    assert audit.excluded_names(d) == 1
    held.find("IObject").set("Name", "GV0101A")
    assert audit.excluded_names(d) == 0


def test_bad_hierarchy_is_visible_even_when_both_leaves_are_valid():
    idx = FieldIndex(schema(), schema(), tool_map(), set())
    element = ET.fromstring('<I Type1="@a" Type2="@y"/>')
    layouts = {"I": ("Type1", "Type2")}
    assert not audit.valid_chain(element, layouts, idx)
    element.set("Type2", "@b")
    assert audit.valid_chain(element, layouts, idx)
    element.attrib.pop("Type1")
    assert not audit.valid_chain(element, layouts, idx)


def test_locked_inputs_do_not_accept_relabelled_or_reversed_definition():
    import hashlib

    import owner_review_batch as review

    raw = b'<Container Scope="Schema" SchemaVersion="04.02.10.02" SoftwareVersion="10.00.00.0113"/>'
    with pytest.raises(ValueError, match="definition_version"):
        review.definition(raw, "ef_schema", hashlib.sha256(raw).hexdigest())
    raw = raw.replace(b"04.02.10.02", b"04.02.17.01")
    with pytest.raises(ValueError, match="definition_pin"):
        review.definition(raw, "ef_schema", "a" * 64)
    with pytest.raises(ValueError, match="definition_version"):
        review.definition(raw, "map", hashlib.sha256(raw).hexdigest())


def test_strict_input_pair_does_not_silently_use_another_sheet(tmp_path):
    import hashlib

    import owner_review_batch as review

    data, meta = xml_pair()
    source = tmp_path / "SYNTH-001_Data.xml"
    companion = tmp_path / "SYNTH-001_Meta.xml"
    source.write_bytes(data)
    companion.write_bytes(meta)
    row = {
        "data": str(source),
        "doc_uid": ET.fromstring(data).get("DocUID"),
        "data_sha256": hashlib.sha256(data).hexdigest(),
        "meta_sha256": hashlib.sha256(meta).hexdigest(),
    }
    d, m = review.read_pair(row, "P01")
    assert d.get("DocUID") == m.get("DocUID") == row["doc_uid"]
    with pytest.raises(ValueError):
        review.read_pair(dict(row, doc_uid="other"), "P01")
    companion.write_bytes(meta.replace(b"SYNTH-001.pid", b"OTHER.pid"))
    with pytest.raises(ValueError, match="file_pin"):
        review.read_pair(row, "P01")


def test_value_reuse_is_not_a_direct_route_from_an_unrelated_class():
    root = tool_map()
    root.append(
        ET.fromstring(
            '<Rel><IRel DefUID="MapPropertyToProperty" UID1="other" UID2="Type2"/>'
            '<IMapRel End2MapValue="Valve"/></Rel>'
        )
    )
    idx = FieldIndex(schema(), schema(), root, set())
    assert idx.classify(("Valve", "I", "Type2", "a")) != "field_handler"


def test_no_cli_leak_or_success_on_incomplete_data(tmp_path, capsys):
    import owner_review_batch as review

    secret = str(tmp_path / "secret_filename.json")
    args = [
        "--revision",
        "b" * 40,
        "--manifest-sha256",
        "a" * 64,
        "--config",
        secret,
        "--map",
        secret,
        "--levels",
        secret,
        "--manifest",
        secret,
        "--out",
        str(tmp_path / "output.json"),
    ]
    assert review.main(args) == 2
    log = capsys.readouterr()
    assert "secret" not in log.out + log.err
    assert not (tmp_path / "output.json").exists()


def test_version_names_are_diagnostic_and_missing_ids_are_blocked():
    d, m = pair()
    m.find("DocumentRevision/IObject").set("Name", "display-only")
    assert audit.version_names(m) == 1
    for root in (d, m):
        root.attrib.pop("ToolID")
    with pytest.raises(ValueError):
        audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")


def test_observed_field_loses_its_map_when_only_the_same_value_survives():
    index = FieldIndex(schema(), schema(), tool_map(), set())
    values = {("Valve", "I", "Type1", "a"): 2, ("Valve", "I", "Type2", "b"): 5}
    result = index.summarize(values)
    assert result["uses_by_route"] == {"field_handler": 2, "no_route": 5}
    with pytest.raises(ValueError):
        index.summarize({("Valve", "I", "Type1", "a"): True})


def test_reused_oid_and_missing_representation_cannot_be_counted():
    import copy

    d, _m = pair()
    edges = [
        (v.get("DefUID"), v.get("UID1"), v.get("UID2")) for v in d.findall("Rel/IRel")
    ]
    assert len(audit.portable_geometry(d, edges)) == 1
    with pytest.raises(ValueError):
        audit.portable_geometry(d, edges[:-1])
    d.append(copy.deepcopy(d.find("PIDRepresentation")))
    with pytest.raises(ValueError):
        audit.portable_geometry(d, edges)


def test_observed_units_are_separate_from_display_candidates():
    root = ET.fromstring(
        '<Container><PIDPipingComponent><IObject UID="M" Name="GV1234A"/>'
        '<IPipingComponent PipModelCode=""/><IPipeCrossSectionItem NominalDiameter="1/2 in"/>'
        "</PIDPipingComponent></Container>"
    )
    item = {
        "uid": "M",
        "tag": "GV1234A",
        "graphic_oids": [17],
        "model": "missing",
        "model_value": None,
        "diameter": "value",
        "diameter_value": "1/2 in",
        "issues": [],
        "unverified_required": [],
        "candidate": "Gate valve",
    }
    links = {17: ("R", "M")}
    result = audit.review_coverage(root, links, [item], {17})
    assert result["model.missing_to_empty"] == 1
    for edit in (
        {"tag": "GV1234"},
        {"uid": "other"},
        {"graphic_oids": [18]},
        {"diameter_value": "1/2 mm"},
        {"model": "value", "model_value": "Gate valve"},
    ):
        with pytest.raises(ValueError):
            audit.review_coverage(root, links, [{**item, **edit}], {17})
    for reviews in ([], [item, item]):
        with pytest.raises(ValueError):
            audit.review_coverage(root, links, reviews, {17})


def test_manifest_requires_independent_version_and_frozen_inputs():
    import owner_review_batch as review

    doc = {
        "revision": "c" * 40,
        "parser_revision": review.PARSER,
        "mode": "xml",
        "plant": "P01",
        "sheets": [{"data": "private"}],
    }
    with pytest.raises(ValueError):
        review.check_manifest(doc, "a" * 40)
    with pytest.raises(ValueError):
        review.check_manifest({**doc, "parser_revision": "f" * 40}, doc["revision"])
    review.check_manifest(doc, doc["revision"])


def test_no_lineage_from_empty_or_duplicate_pins():
    with pytest.raises(ValueError):
        audit.lineage({}, {})
    with pytest.raises(ValueError):
        audit.lineage({"source": " ", "frame": None, "predecessor": []}, {})


def test_coverage_rejects_whitespace_value_even_if_agreeing_with_xml():
    root = ET.fromstring(
        '<Container><PIDPipingComponent><IObject UID="M" Name="GV1234A"/>'
        '<IPipingComponent PipModelCode=" "/></PIDPipingComponent></Container>'
    )
    row = {
        "uid": "M",
        "tag": "GV1234A",
        "graphic_oids": [1],
        "model": "value",
        "model_value": " ",
        "diameter": "missing",
        "diameter_value": None,
        "issues": [],
        "unverified_required": [],
    }
    with pytest.raises(ValueError):
        audit.review_coverage(root, {1: ("R", "M")}, [row], {1})


def test_hash_pins_and_counterparts_are_mandatory(tmp_path, capsys):
    import owner_review_batch as review

    data, meta = xml_pair()
    source = tmp_path / "SYNTH-001_Data.xml"
    source.write_bytes(data)
    path = tmp_path / "SYNTH-001_Meta.xml"
    path.write_bytes(meta)
    row = {
        "data": str(source),
        "doc_uid": ET.fromstring(data).get("DocUID"),
        "data_sha256": "a" * 64,
        "meta_sha256": "b" * 64,
    }
    with pytest.raises(ValueError, match="file_pin"):
        review.read_pair(row, "P01")
    assert not capsys.readouterr().out


def test_source_named_like_a_current_revision_is_not_a_pin(tmp_path):
    import owner_review_batch as review

    p = tmp_path / "codelist_values.rs"
    p.write_text("pub const LEAF_LEVELS: [Test; 1] = [];", encoding="utf8")
    with pytest.raises(ValueError, match="source_revision"):
        review.checked_source(p)


def test_known_constant_replaced_and_specialty_reassigned_are_visible():
    d = ET.fromstring(
        '<Container><PIDDrawing><IDocument DocType="changed" DocCategory="old"/></PIDDrawing>'
        '<PIDPipingComponent><IPipingComponent CommoditySpecialtyType="@other"/>'
        "</PIDPipingComponent></Container>"
    )
    assert audit.constants(
        d, {"DocType": "required", "DocCategory": "old"}, {"@allowed"}
    ) == {"drawing_constants": 1, "specialty": 1}


def test_bad_or_duplicated_tool_binding_cannot_be_proof():
    root = tool_map()
    root.find("SPMapPropertyDef").tag = "SPMapEnumDef"
    index = FieldIndex(schema(), schema(), root, set())
    assert index.classify(("Valve", "I", "Type1", "a")) != "field_handler"


def test_duplicate_and_lost_role_cannot_cancel():
    index = FieldIndex(schema(), schema(), tool_map(), set())
    root = ET.fromstring('<I Type1="@a" Type2="@b"/>')
    assert audit.valid_chain(root, {"I": ("Type1", "Type2")}, index)
    root.set("Type1", "")
    assert not audit.valid_chain(root, {"I": ("Type1", "Type2")}, index)


def test_bidirectional_membership_requires_unambiguous_scope():
    types, g = schema()
    g["Contains"]["x"].add("b")
    index = FieldIndex((types, g), schema(), tool_map(), set())
    assert index.classify(("Valve", "I", "Type2", "b")) == "invalid_scope"


def test_mixed_plant_role_or_wrong_enum_target_type_cannot_pass():
    root = tool_map()
    root.find("SPMapEnumDef").tag = "SPMapUoMDef"
    index = FieldIndex(schema(), schema(), root, set())
    assert index.classify(("Valve", "I", "Type1", "a")) == "unresolved"


def test_skipped_chain_does_not_pass_on_bare_strings():
    idx = FieldIndex(schema(), schema(), tool_map(), set())
    assert not audit.valid_chain(
        ET.fromstring('<I Type1="a"/>'), {"I": ("Type1",)}, idx
    )


def test_enum_route_scope_and_exact_quantity_reject_non_values():
    index = FieldIndex(schema(), schema(), tool_map(), set())
    assert index.classify(("Valve", "I", "Type1", "root")) == "invalid_scope"
    assert index.classify(("Valve", "I", "Type1", "a")) == "field_handler"
    assert index.classify(("Valve", "Other", "Type1", "a")) == "invalid_scope"
    for value in ("0 mm", "", " 1 in", "1 In", "1 in ", "1.5.0 mm", "0/1 in"):
        with pytest.raises(ValueError):
            measure("NominalDiameter", value)


def test_duplicate_revision_in_document_and_missing_project_are_invalid():
    d, m = pair()
    for root in (d, m):
        root.attrib.pop("Project")
    with pytest.raises(ValueError):
        audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")
    d, m = pair()
    m.find("DocumentVersion/IObject").set("UID", d.find("PIDNote/IObject").get("UID"))
    m.find("Rel/IRel").set("UID2", d.find("PIDNote/IObject").get("UID"))
    m.find("Rel/IRel[@DefUID='FileComposition']").set(
        "UID2", d.find("PIDNote/IObject").get("UID")
    )
    with pytest.raises(ValueError):
        audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")


def test_bundle_profile_and_manifest_cannot_silently_change_scope():
    import owner_review_batch as review

    doc = {
        "revision": "c" * 40,
        "parser_revision": review.PARSER,
        "mode": "xml",
        "plant": "P01",
        "sheets": [{"data": "private"}],
        "profile": "bad",
    }
    with pytest.raises(ValueError):
        review.check_manifest(doc, doc["revision"])


def test_header_pins_are_checked_before_reading_results(tmp_path):
    import json

    import owner_review_batch as review

    cfg = tmp_path / "input.json"
    cfg.write_text(
        json.dumps(
            {
                "profile": "spf-owner-v1",
                "plant": "P01",
                "ef_schema": "n",
                "pid_component": "p",
                "doc_versioning": "d",
                "unexpected": True,
            }
        )
    )
    with pytest.raises(ValueError, match="profile"):
        review.prepare(cfg, cfg, cfg)
    cfg.write_text('{"plant":"other","plant":"P01"}')
    with pytest.raises(ValueError, match="duplicate"):
        review.read_json(cfg)


def test_change_between_capture_and_readback_cannot_be_saved(monkeypatch, tmp_path):
    import hashlib
    import json

    import owner_review_batch as review

    data, meta = xml_pair()
    path = tmp_path / "SYNTH-001_Data.xml"
    path.write_bytes(data)
    path.with_name("SYNTH-001_Meta.xml").write_bytes(meta)
    manifest = tmp_path / "manifest.json"
    sheet = {
        "data": str(path),
        "doc_uid": ET.fromstring(data).get("DocUID"),
        "data_sha256": hashlib.sha256(data).hexdigest(),
        "meta_sha256": hashlib.sha256(meta).hexdigest(),
    }
    raw = json.dumps(
        {
            "mode": "xml",
            "revision": "c" * 40,
            "parser_revision": review.PARSER,
            "plant": "P01",
            "sheets": [sheet],
        }
    ).encode()
    manifest.write_bytes(raw)
    idx = FieldIndex(schema(), schema(), tool_map(), set())
    monkeypatch.setattr(
        review,
        "prepare",
        lambda *_: (
            {"unresolved": 1, "component_gaps": 0, "profile": "spf-owner-v2"},
            (idx, {}, set(), set()),
        ),
    )
    report = review.report

    def corrupt(*args):
        summary = report(*args)
        path.write_bytes(data + b" ")
        return summary

    monkeypatch.setattr(review, "report", corrupt)
    out = tmp_path / "out.json"
    args = [
        "--revision",
        "c" * 40,
        "--manifest-sha256",
        hashlib.sha256(raw).hexdigest(),
        "--map",
        str(manifest),
        "--config",
        str(manifest),
        "--levels",
        str(manifest),
        "--manifest",
        str(manifest),
        "--out",
        str(out),
    ]
    assert review.main(args) == 2
    assert not out.exists()


def test_mapping_with_multiple_valid_destinations_keeps_route_ambiguity():
    root = tool_map()
    root.append(
        ET.fromstring('<Rel><IRel DefUID="MapEnumToEnum" UID1="src" UID2="x"/></Rel>')
    )
    idx = FieldIndex(schema(), schema(), root, set())
    assert idx.classify(("Valve", "I", "Type1", "a")) == "unresolved"
    assert idx.classify(("Valve", "I", "Type1", "x")) == "unresolved"


def test_noncontiguous_hierarchy_cannot_be_hidden_by_empty_values():
    root = ET.fromstring('<I Type1="@a" Type2="" Type3="@y"/>')
    assert not audit.valid_chain(
        root,
        {"I": ("Type1", "Type2", "Type3")},
        FieldIndex(schema(), schema(), tool_map(), set()),
    )


def test_pid_link_rejects_record_in_unexpected_endian_even_if_name_matches():
    import struct

    raw = bytearray(attributes(oid=17, tag="GV0001A")[6:])
    raw[12:16] = struct.pack(">I", 17)
    with pytest.raises(ValueError):
        audit.attribute_link(bytes(raw), 17, "GV0001A")


def test_paired_and_held_counts_do_not_cancel_when_endpoint_is_unowned():
    obj = {"A": "PIDPipingPort", "C": "PIDPipingConnector", "E": "PIDProcessEquipment"}
    edges = [("PipingEnd2Conn", "A", "C")]
    assert (
        audit.check_edges(obj, edges, audit.SPEC["data_relations"], set())[
            "missing_owner"
        ]
        == 1
    )
    edges.append(("PipingPortComposition", "A", "E"))
    assert not audit.check_edges(obj, edges, audit.SPEC["data_relations"], set())


def test_file_revision_and_date_need_separate_pins():
    _, m = pair()
    rev = {"revision": "0", "version": "1", "date": "2026/11/20", "path": "relative"}
    audit.version_record(m, rev)
    for key in rev:
        with pytest.raises(ValueError):
            audit.version_record(m, {**rev, key: "other"})
    m.find("File/IFile").set("FilePath", "")
    audit.version_record(m, {**rev, "path": "empty"})
    m.find("File/IFile").attrib.clear()
    with pytest.raises(ValueError):
        audit.version_record(m, {**rev, "path": "empty"})


def test_offline_batch_does_not_upgrade_partial_bundle_evidence(
    tmp_path, monkeypatch, capsys
):
    import hashlib
    import json

    import owner_review_batch as review

    def keep(path, raw):
        path.write_bytes(raw)
        return hashlib.sha256(raw).hexdigest()

    data, meta = xml_pair()
    stem = "SYNTH-001"
    path = tmp_path / (stem + "_Data.xml")
    item = {
        "data": str(path),
        "doc_uid": ET.fromstring(data).get("DocUID"),
        "data_sha256": keep(path, data),
        "meta_sha256": keep(tmp_path / (stem + "_Meta.xml"), meta),
    }
    idx = FieldIndex(schema(), schema(), tool_map(), set())
    monkeypatch.setattr(
        review,
        "prepare",
        lambda *_: (
            {"unresolved": 1, "component_gaps": 0, "profile": "spf-owner-v2"},
            (idx, {}, set(), set()),
        ),
    )

    def execute(label, mode, items):
        manifest = tmp_path / (label + ".json")
        pin = keep(
            manifest,
            json.dumps(
                {
                    "mode": mode,
                    "revision": "c" * 40,
                    "parser_revision": review.PARSER,
                    "plant": "P01",
                    "sheets": items,
                }
            ).encode(),
        )
        target = tmp_path / (label + "-report.json")
        args = [
            "--revision",
            "c" * 40,
            "--manifest-sha256",
            pin,
            "--map",
            str(manifest),
            "--config",
            str(manifest),
            "--levels",
            str(manifest),
            "--manifest",
            str(manifest),
            "--out",
            str(target),
        ]
        code = review.main(args)
        if code == 2:
            assert not target.exists()
        else:
            report = json.loads(target.read_bytes())
            assert report["candidate_release"] is False
            assert report["ready_for_external_submission"] is False
            assert "SYNTH" not in target.read_text()
            assert review.main(args) == 2
        return code

    assert execute("single", "xml", [item]) == 1
    assert execute("duplicate", "xml", [item, item]) == 2
    assert execute("missing", "bundle", [item]) == 2
    assert execute("wrongmode", "xml", [{**item, "expected": {}}]) == 2
    assert execute("old", "xml", [{**item, "doc_uid": "other"}]) == 2
    assert "SYNTH" not in str(capsys.readouterr())


def test_no_lineage_from_empty_or_wrong_predecessor():
    p = {"source": "a" * 64, "frame": "b" * 64, "predecessor": "c" * 64}
    with pytest.raises(ValueError):
        audit.lineage({**p, "predecessor": ""}, p)
    assert audit.lineage(p, {**p, "frame": "e" * 64, "predecessor": "d" * 64}) == [
        "frame",
        "predecessor",
    ]


def test_same_family_paired_but_wrong_view_cannot_be_confirmed():
    from owner_review_batch import BASE, read_json

    profile = read_json(BASE / "assets/pid-valve-types.json")
    variants = read_json(BASE / "assets/pid-class-map.json")["variants"]
    g = profile["valves"][0]
    gate = next(v for v in variants if v["variant_id"] == g["default_variant"])
    props = {
        k.split(".")[1]: v
        for k, v in gate["codelist_values"].items()
        if k.startswith("IPipingComponent.PipingComponentType")
    }
    component = ET.Element("PIDPipingComponent")
    ET.SubElement(component, "IPipingComponent", **props)
    row = {
        "kind": g["kind"],
        "profile_version": "/".join(
            profile[k] for k in ("map_software", "tool_schema", "schema")
        ),
        "variant": gate["variant_id"],
        "reference": g["views"][1]["path"],
        "native_type": g["component_type"],
        "leaf": g["leaf"],
        "connection_type": g["views"][1]["connection_type"],
        "candidate": g["description"],
    }
    assert audit.variant_confirmed(row, component, profile, variants)
    for edit in (
        {"variant": "other"},
        {"leaf": "other"},
        {"profile_version": "old"},
        {"reference": g["views"][0]["path"]},
        {"native_type": 999},
        {"connection_type": 999},
    ):
        assert not audit.variant_confirmed(
            {**row, **edit}, component, profile, variants
        )
    component.find("IPipingComponent").set("PipingComponentType2", "@invalid")
    assert not audit.variant_confirmed(row, component, profile, variants)


def test_field_rejects_naked_non_hierarchy_enum_and_preserves_empty():
    types, g = schema()
    index = FieldIndex((types, g), schema(), tool_map(), set())
    assert index.enum_expected("Type1")
    assert index.enum_expected("Type2")
    assert not index.enum_expected("Text")
    root = ET.fromstring('<I Type1="a" Type2=""/>')
    assert audit.literal_enums(root, index) == 1
    root.set("Type1", "@a")
    assert audit.literal_enums(root, index) == 0


def test_scope_enforces_correct_owner_for_property_route():
    t = tool_map()
    t.append(ET.fromstring('<SPMapClassDef><IObject UID="class"/></SPMapClassDef>'))
    t.append(
        ET.fromstring(
            '<Rel><IRel DefUID="MapClassMapProperties" UID1="wrong" UID2="prop"/></Rel>'
        )
    )
    idx = FieldIndex(schema(), schema(), t, set())
    assert idx.classify(("Valve", "I", "Type1", "a")) == "target_only"


def test_same_xml_and_a_substituted_pid_fail_before_report(tmp_path):
    import hashlib
    import json

    import owner_review_batch as review

    def digest(path):
        return hashlib.sha256(path.read_bytes()).hexdigest()

    def put(name, content):
        p = tmp_path / name
        p.write_bytes(content)
        return p

    hashes = {}
    data, meta = xml_pair()
    for suffix, body in [
        ("_Data.xml", data),
        ("_Meta.xml", meta),
        (".pid", b"synthetic pid"),
        ("_Coverage.json", b"{}"),
        (".pidplot.pdf", b"synthetic plot"),
    ]:
        f = put("SYNTH-001" + suffix, body)
        hashes[f.name] = digest(f)
    receipt = put("receipt.json", json.dumps({"files_sha256": hashes}).encode())
    cat = put("cat.json", b"{}")
    sheet = {
        "data": str(tmp_path / "SYNTH-001_Data.xml"),
        "data_sha256": hashes["SYNTH-001_Data.xml"],
        "meta_sha256": hashes["SYNTH-001_Meta.xml"],
        "receipt": str(receipt),
        "receipt_sha256": digest(receipt),
        "catalogue": str(cat),
        "catalogue_sha256": digest(cat),
    }
    info = {"source": "a" * 64, "frame": "b" * 64, "predecessor": "c" * 64}
    observed = put(
        "observed.json",
        json.dumps(
            {
                **info,
                "revision": review.CANDIDATE,
                "doc_uid": "synthetic",
                "pid_sha256": hashes["SYNTH-001.pid"],
                "data_sha256": sheet["data_sha256"],
                "meta_sha256": sheet["meta_sha256"],
            }
        ).encode(),
    )
    sheet.update(
        observed=str(observed),
        observed_sha256=digest(observed),
        expected=info,
        doc_uid="synthetic",
    )
    manifest = {"mode": "bundle", "sheets": [sheet]}
    review.verify_files(manifest)
    for name in [*hashes, receipt.name, cat.name, observed.name]:
        f = tmp_path / name
        before = f.read_bytes()
        f.write_bytes(b"swapped")
        with pytest.raises(ValueError):
            review.verify_files(manifest)
        f.write_bytes(before)
    hashes["SYNTH-001_Data.xml"] = "f" * 64
    receipt.write_text(json.dumps({"files_sha256": hashes}))
    sheet["receipt_sha256"] = digest(receipt)
    with pytest.raises(ValueError):
        review.verify_files(manifest)


def test_independent_locked_manifest_rejects_revision_drift_or_missing_profile(
    tmp_path,
):
    import owner_review_batch as review

    doc = {
        "revision": "a" * 40,
        "mode": "bundle",
        "plant": "P01",
        "sheets": [{"data": "x"}],
        "parser_revision": review.PARSER,
    }
    for bad in (None, "", "WRONG", "a" * 39):
        with pytest.raises((ValueError, TypeError)):
            review.check_manifest({**doc, "revision": bad}, bad)
    with pytest.raises(ValueError):
        review.check_manifest({**doc, "sheets": []}, doc["revision"])


def test_version_record_and_duplicate_annotation_drift():
    _, m = pair()
    record = {"revision": "0", "version": "1", "date": "2026/11/20", "path": "relative"}
    m.find("DocumentRevision/IDocumentRevision").set("MajorRev_ForRevise", "7")
    with pytest.raises(ValueError):
        audit.version_record(m, record)


def test_materialized_mismatch_holds_even_when_coverage_is_clean():
    root = ET.fromstring(
        '<Container><PIDPipingComponent><IObject UID="M" Name="GV1234A"/>'
        '<IPipingComponent PipModelCode=""/></PIDPipingComponent></Container>'
    )
    row = {
        "uid": "M",
        "tag": "GV1234A",
        "graphic_oids": [1],
        "model": "missing",
        "model_value": None,
        "diameter": "missing",
        "diameter_value": None,
        "issues": [],
        "unverified_required": [],
    }
    counts = audit.review_coverage(root, {1: ("R", "M")}, [row], {1})
    assert counts["pending"] == 1
    assert counts["model.missing_to_empty"] == 1
    assert counts["diameter.missing_to_missing"] == 1


def test_both_documented_drawing_constants_keep_a_separate_denominator():
    types, graph = schema()
    types["root"] = "EnumListType"
    graph["ScopedBy"]["DocCategory"].add("root")
    graph["ScopedBy"]["DocType"].add("root")
    idx = FieldIndex((types, graph), (types, graph), tool_map(), set())
    idx.drawing_constants = {"DocCategory": "test", "DocType": "sample"}
    iface = ET.fromstring('<IDocument DocCategory="test" DocType="sample"/>')
    assert audit.literal_enums(iface, idx) == 0
    iface.set("DocType", "unknown")
    assert audit.literal_enums(iface, idx) == 1
    iface.tag = "Foreign"
    assert audit.literal_enums(iface, idx) == 2


def test_same_prop_name_on_another_interface_is_not_a_handler():
    types, graph = schema()
    graph["Realizes"]["Valve"].add("Other")
    graph["Exposes"]["Other"].add("Type1")
    root = tool_map()
    root.find("Rel/IMapRel").set("End2MapValue", "I")
    idx = FieldIndex((types, graph), (types, graph), root, set())
    assert idx.classify(("Valve", "I", "Type1", "a")) == "field_handler"
    assert idx.classify(("Valve", "Other", "Type1", "a")) == "target_only"


def test_duplicate_version_pins_are_not_accepted_as_sufficient_lineage():
    row = {"source": "a" * 64, "frame": "a" * 64, "predecessor": "a" * 64}
    with pytest.raises(ValueError):
        audit.lineage({**row, "unknown": True}, row)


def test_rejected_source_cannot_be_mislabeled_as_the_candidate():
    import owner_review_batch as review

    xmls = {
        "revision": "b" * 40,
        "mode": "bundle",
        "plant": "P01",
        "sheets": [{}],
        "parser_revision": review.PARSER,
    }
    with pytest.raises(ValueError, match="bundle_revision"):
        review.check_manifest(xmls, "b" * 40)


def test_same_content_separate_inputs_still_require_frozen_source(tmp_path):
    import hashlib
    import json

    import owner_review_batch as review

    info = {"source": "a" * 64, "frame": "b" * 64, "predecessor": "c" * 64}
    fact = {
        "revision": review.CANDIDATE,
        "doc_uid": "synthetic",
        "pid_sha256": "e" * 64,
        "data_sha256": "d" * 64,
        "meta_sha256": "f" * 64,
        **info,
    }
    row = {
        "doc_uid": "synthetic",
        "expected": info,
        "data_sha256": "d" * 64,
        "meta_sha256": "f" * 64,
    }
    p = tmp_path / "source.json"

    def set_record(payload):
        p.write_bytes(json.dumps(payload).encode())
        row.update(
            observed=str(p), observed_sha256=hashlib.sha256(p.read_bytes()).hexdigest()
        )

    set_record(fact)
    review.source_record(row, "e" * 64)
    for name in [
        "revision",
        "doc_uid",
        "source",
        "frame",
        "predecessor",
        "pid_sha256",
        "data_sha256",
        "meta_sha256",
    ]:
        set_record({**fact, name: "0" * 64})
        with pytest.raises(ValueError):
            review.source_record(row, "e" * 64)
    set_record(fact)
    p.write_bytes(p.read_bytes() + b" ")
    with pytest.raises(ValueError):
        review.source_record(row, "e" * 64)


def test_processor_count_cannot_hide_a_different_tool_owner():
    t = tool_map()
    for name in ("owner", "second"):
        t.append(
            ET.fromstring(f'<SPMapClassDef><IObject UID="{name}"/></SPMapClassDef>')
        )
        t.append(
            ET.fromstring(
                f'<Rel><IRel DefUID="MapClassMapProperties" UID1="{name}" UID2="prop"/></Rel>'
            )
        )
    idx = FieldIndex(schema(), schema(), t, set())
    assert idx.classify(("Valve", "I", "Type1", "a")) == "target_only"


def test_bound_receipt_is_not_a_file_path_fallback():
    d, m = pair()
    m.find("File/IFile").set("FilePath", "//other/example")
    audit.identity(d, m, d.get("DocUID"), "SYNTH-001", "P01")
    assert audit.file_location(m) == "absolute"
    m.find("File/IFile").set("FilePath", "files")
    assert audit.file_location(m) == "relative"
    m.find("File/IFile").set("FilePath", "")
    assert audit.file_location(m) == "empty"
    m.find("File/IFile").attrib.clear()
    assert audit.file_location(m) == "missing"


def test_bound_bundle_is_rechecked_as_a_unit(tmp_path, monkeypatch):
    """A synthetic native reader isolates the batch join from the separate binary fixtures."""
    import hashlib
    import json

    import owner_review_batch as review

    def save(file, obj):
        raw = obj if isinstance(obj, bytes) else json.dumps(obj).encode()
        (tmp_path / file).write_bytes(raw)
        return hashlib.sha256(raw).hexdigest()

    data, meta = xml_pair()
    stem = "SYNTH-001"
    uid = ET.fromstring(data).get("DocUID")
    cov = {"drawing_name": stem}  # empty vector omitted by the producer
    pins = {
        stem + suffix: save(stem + suffix, content)
        for suffix, content in (
            ("_Data.xml", data),
            ("_Meta.xml", meta),
            (".pid", b"example"),
            ("_Coverage.json", cov),
            (".pidplot.pdf", b"example"),
        )
    }
    provenance = {"source": "c" * 64, "frame": "b" * 64, "predecessor": "d" * 64}
    fact = {
        **provenance,
        "revision": review.CANDIDATE,
        "doc_uid": uid,
        "pid_sha256": pins[stem + ".pid"],
        "data_sha256": pins[stem + "_Data.xml"],
        "meta_sha256": pins[stem + "_Meta.xml"],
    }
    record = {
        "data": str(tmp_path / (stem + "_Data.xml")),
        "data_sha256": fact["data_sha256"],
        "meta_sha256": fact["meta_sha256"],
        "doc_uid": uid,
        "catalogue": str(tmp_path / "catalogue.json"),
        "catalogue_sha256": save("catalogue.json", {}),
        "expected": provenance,
        "observed": str(tmp_path / "source.json"),
        "observed_sha256": save("source.json", fact),
        "receipt": str(tmp_path / "receipt.json"),
        "receipt_sha256": save("receipt.json", {"sheets": [cov], "files_sha256": pins}),
        "version": {
            "revision": "0",
            "version": "1",
            "date": "2026/11/20",
            "path": "relative",
        },
    }
    manifest = {
        "mode": "bundle",
        "sheets": [record],
        "plant": "P01",
        "revision": review.CANDIDATE,
        "parser_revision": review.PARSER,
    }
    monkeypatch.setattr(
        review.pid_candidate,
        "inspect",
        lambda *_a, **_kw: {
            "bindings": 1,
            "valve_issues": [],
            "valves": [],
            "blocking_graphics": [],
        },
    )
    checks = FieldIndex(schema(), schema(), tool_map(), set()), {}, set(), set()
    review.check_manifest(manifest, review.CANDIDATE)
    result = review.report(manifest, {}, checks)
    review.verify_files(manifest)
    assert (
        result["records"][0]["bindings"] == 1 and result["candidate_release"] is False
    )
    for key in ("frame", "predecessor", "source"):
        changed = {**record, "expected": {**provenance, key: "e" * 64}}
        with pytest.raises(ValueError, match="lineage"):
            review.report({**manifest, "sheets": [changed]}, {}, checks)
    save(stem + ".pid", b"substituted")
    with pytest.raises(ValueError, match="source_binding"):
        review.report(manifest, {}, checks)


def test_invalid_declared_profile_does_not_become_checked():
    import owner_review_batch as review

    profile = review.read_json(review.BASE / "assets/pid-valve-types.json")
    review.check_profile_versions(profile)
    for key in ("schema", "map_software", "tool_schema"):
        with pytest.raises(ValueError):
            review.check_profile_versions({**profile, key: "unrelated"})


def test_port_roles_and_identity_are_not_inferred_from_equal_counts():
    kinds = {
        "P": "PIDPipingPort",
        "C": "PIDPipingComponent",
        "S": "PIDPipingConnector",
        "R": "PIDPipingConnector",
    }
    rows = [
        ("PipingPortComposition", "P", "C"),
        ("PipingEnd1Conn", "P", "S"),
        ("PipingEnd2Conn", "P", "R"),
    ]
    issues = audit.check_edges(kinds, rows, audit.SPEC["data_relations"], set())
    assert issues["multiple_port_roles"] == 1


def test_temperature_has_no_offline_conversion_authority():
    node = ET.fromstring(
        '<Container><PIDProcessPoint><IBulkBaseProcessPoint PhaseTemperatureBase="22 C"/></PIDProcessPoint></Container>'
    )
    result = audit.units(
        node, {("PIDProcessPoint", "IBulkBaseProcessPoint", "PhaseTemperatureBase")}
    )
    assert result["review"] == 1 and result["PhaseTemperatureBase.value"] == 1


def test_manifest_cannot_choose_a_different_plant_than_the_locked_profile():
    import owner_review_batch as review

    m = {
        "mode": "bundle",
        "revision": review.CANDIDATE,
        "parser_revision": review.PARSER,
        "plant": "ANOTHER",
        "sheets": [{}],
    }
    with pytest.raises(ValueError, match="plant"):
        review.check_manifest(m, review.CANDIDATE)


def test_same_valve_family_different_placed_view_does_not_confirm_coverage():
    import owner_review_batch as review
    from test_pid_candidate import BODY, site_properties, symbol_fixture

    profile = review.read_json(review.BASE / "assets/pid-valve-types.json")
    variants = review.read_json(review.BASE / "assets/pid-class-map.json")["variants"]
    gate = profile["valves"][0]
    variant = next(v for v in variants if v["variant_id"] == gate["default_variant"])
    attrs = {
        k.split(".")[1]: v
        for k, v in variant["codelist_values"].items()
        if k.startswith("IPipingComponent.PipingComponentType")
    }
    data = ET.Element("Container")
    obj = ET.SubElement(data, "PIDPipingComponent")
    ET.SubElement(obj, "IObject", UID="M", Name="GV0012A")
    ET.SubElement(obj, "IPipingComponent", PipModelCode=gate["description"], **attrs)
    ET.SubElement(obj, "IPipeCrossSectionItem", NominalDiameter="2 in")
    item = {
        "uid": "M",
        "tag": "GV0012A",
        "graphic_oids": [101],
        "kind": gate["kind"],
        "native_type": gate["component_type"],
        "leaf": gate["leaf"],
        "candidate": gate["description"],
        "variant": gate["default_variant"],
        "connection_type": gate["views"][1]["connection_type"],
        "reference": gate["views"][1]["path"],
        "profile_version": "/".join(
            profile[k] for k in ("map_software", "tool_schema", "schema")
        ),
        "issues": [],
        "unverified_required": [],
        "model": "value",
        "diameter": "value",
        "model_source": "recognition",
        "diameter_source": "author",
        "model_value": gate["description"],
        "diameter_value": "2 in",
    }

    def check(row, view):
        streams = symbol_fixture(BODY)
        streams["JSite20/JProperties"] = site_properties(
            view["path"].replace("/", "\\")
        )
        paths = audit.placed_views(streams, {101})
        return audit.review_coverage(
            data,
            {101: ("R", "M")},
            [row],
            {101},
            profile=profile,
            variants=variants,
            views=paths,
        )

    assert check(item, gate["views"][1])["pending"] == 0
    obj.find("IPipingComponent").set("PipModelCode", "different model")
    conflict = check({**item, "model_value": "different model"}, gate["views"][1])
    assert conflict["model_conflict"] == conflict["pending"] == 1
    obj.find("IPipingComponent").set("PipModelCode", gate["description"])
    with pytest.raises(ValueError, match="placed_view"):
        check(item, gate["views"][0])
    for edit in ({"model_source": "missing"}, {"diameter_source": "guessed"}):
        with pytest.raises(ValueError, match="origin"):
            check({**item, **edit}, gate["views"][1])


def test_same_tool_field_with_no_class_cannot_confirm_a_property_route():
    root = tool_map()
    for rel in root.findall("Rel"):
        if rel.find("IRel").get("DefUID") == "MapClassMapProperties":
            root.remove(rel)
    index = FieldIndex(schema(), schema(), root, set())
    assert index.classify(("Valve", "I", "Type1", "a")) == "target_only"


def test_signal_slots_and_owner_are_checked_independently_of_piping():
    kinds = {
        "A": "PIDSignalPort",
        "B": "PIDSignalPort",
        "I": "PIDInstrument",
        "S": "PIDSignalConnector",
    }
    rows = [
        ("SignalPortComposition", "A", "I"),
        ("SignalEnd1Conn", "A", "S"),
        ("SignalEnd1Conn", "B", "S"),
    ]
    issues = audit.check_edges(kinds, rows, audit.SPEC["data_relations"], set())
    assert issues["duplicate_end"] == issues["missing_owner"] == 1
    rows[-1] = ("SignalEnd2Conn", "B", "S")
    rows.append(("SignalPortComposition", "B", "I"))
    assert not audit.check_edges(kinds, rows, audit.SPEC["data_relations"], set())


def test_same_length_changed_repository_map_cannot_be_relabelled(tmp_path):
    import owner_review_batch as review

    raw = (review.BASE / "assets/pid-class-map.json").read_bytes()
    p = tmp_path / "pid-class-map.json"
    p.write_bytes(raw)
    assert len(review.locked_json(p)["variants"]) == 237
    p.write_bytes(raw.replace(b"PIDPipingComponent", b"PIDPipingComponenX", 1))
    with pytest.raises(ValueError, match="revision"):
        review.locked_json(p)


def test_same_property_without_the_declared_tool_list_is_not_a_route():
    root = tool_map()
    root.remove(root.find("SPMapEnumListDef"))
    index = FieldIndex(schema(), schema(), root, set())
    assert index.classify(("Valve", "I", "Type1", "a")) == "target_only"


def test_missing_valve_review_cannot_be_treated_as_an_empty_sheet():
    with pytest.raises(ValueError, match="coverage_scope"):
        audit.review_coverage(ET.Element("Container"), {}, [], {71})


def test_wrong_parser_companion_cannot_be_paired_with_right_levels(
    tmp_path, monkeypatch
):
    import hashlib

    import owner_review_batch as review

    levels = tmp_path / "codelist_values.rs"
    levels.write_bytes(b"synthetic")
    monkeypatch.setattr(
        review, "LEVELS_BLOB", hashlib.sha1(b"blob 9\0synthetic").hexdigest()
    )
    (tmp_path / "catalog.rs").write_bytes(b"wrong version")
    with pytest.raises(ValueError, match="source_revision"):
        review.checked_source(levels)


def test_multiple_dangling_tool_list_references_are_counted_apart_from_enum_targets():
    root = tool_map()
    for prop in ("prop", "other"):
        root.append(
            ET.fromstring(
                f'<Rel><IRel DefUID="MapPropertyMapEnumList" UID1="{prop}" UID2="unknown"/></Rel>'
            )
        )
    index = FieldIndex(schema(), schema(), root, set())
    assert index.list_stats == {
        "list_references": 3,
        "unresolved_list_references": 2,
        "unresolved_lists": 1,
    }
    assert not index.unresolved
    assert index.classify(("Valve", "I", "Type1", "a")) == "field_handler"


def test_malformed_profile_cannot_override_target_plant_or_profile():
    import owner_review_batch as review

    valid = {
        "revision": review.CANDIDATE,
        "parser_revision": review.PARSER,
        "sheets": [{}],
        "mode": "bundle",
        "plant": "P01",
    }
    for bad in ("", None, " P01", "P01 ", 1, ["P01"]):
        with pytest.raises((ValueError, TypeError)):
            review.check_manifest({**valid, "plant": bad}, review.CANDIDATE)
