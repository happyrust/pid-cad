"""Synthetic invariants for #190. No customer identifiers or vendor examples."""

import hashlib
import json
from collections import Counter
from xml.etree import ElementTree as ET

import owner_target_audit as audit
import pytest
from owner_values import FieldIndex
from test_owner_observations import schema as base_schema
from test_owner_observations import tool_map
from test_pid_candidate import xml_pair

SPEC = {
    "data_classes": {
        "Valve": {
            "interface_attributes": {"I": {"allowed": ["Type1", "Type2", "Width"]}}
        }
    }
}


def schema():
    kinds, graph = base_schema()
    kinds.update(
        Valve="ClassDef", I="InterfaceDef", Type1="PropertyDef", Type2="PropertyDef"
    )
    return kinds, graph


def edge(doc, name, left, right, scope=None):
    link = ET.SubElement(doc, "Rel")
    ET.SubElement(link, "IRel", DefUID=name, UID1=left, UID2=right)
    if scope is not None:
        ET.SubElement(link, "IMapRel", End2MapValue=scope)


def add(doc, kind, name):
    node = ET.SubElement(doc, kind)
    ET.SubElement(node, "IObject", UID=name)
    return node


def tool():
    doc = tool_map()
    edge(doc, "MapEnumListToEnumList", "list", "root")
    add(doc, "SPMapEnumDef", "other_source")
    edge(doc, "MapEnumListMapEnum", "list", "other_source")
    edge(doc, "MapEnumMapEnum", "src", "other_source")
    edge(doc, "MapEnumToEnum", "other_source", "unknown_leaf")
    return doc


def trace(doc, values=None, defs=None):
    index = FieldIndex(*(defs or (schema(), schema())), doc, set())
    return audit.classify(index, doc, SPEC, Counter(values or {}))


def first(doc, **kw):
    return trace(doc, **kw)["records"][0]


PARENT = ("Valve", "I", "Type1", "@a")


def test_parent_use_is_not_leaf_use_and_scope_is_not_a_direct_mapping():
    item = first(tool(), values={PARENT: 7})
    assert item["parent_hits"] == 7
    assert item["scope_hits"] == 7
    assert item["field_hits"] == 7
    assert item["direct_hits"] == 0
    assert item["status"] == ["missing_both"]
    assert item["needs_site"]
    assert item["conditional_routes"] == 1
    assert item["priority"] == "parent"
    assert item["bucket"] == "scoped_route"
    assert first(tool(), values={("Valve", "I", "Type2", "@b"): 2})["field_hits"] == 0


def test_inverse_only_is_never_a_forward_path():
    t = tool()
    t.remove(t.find("Rel/IRel[@DefUID='MapPropertyToProperty']/.."))
    edge(t, "EnumToMapEnum", "unknown_leaf", "other_source")
    edge(t, "PropertyToMapProperty", "Type1", "prop")
    row = first(t, values={PARENT: 1})
    assert row["bucket"] == "no_forward_route"
    assert row["inverse_edges"] == 1 and row["routes"] == 0
    assert row["parent_hits"] == 1 and row["field_hits"] == 0
    assert row["sources"] == row["lists"] == row["properties"] == 1


def test_raw_value_cannot_resolve_an_unavailable_leaf():
    row = first(
        tool(),
        values={
            ("Valve", "I", "Type1", "@unknown_leaf"): 2,
            ("Valve", "I", "Type2", "unknown_leaf"): 1,
        },
    )
    assert row["direct_hits"] == 2 and row["literal_hits"] == 1
    assert row["priority"] == "direct"
    assert row["needs_site"] and row["status"] == ["missing_both"]


@pytest.mark.parametrize(
    "kind", ["SPMapClassDef", "SPMapPropertyDef", "SPMapEnumListDef", "SPMapEnumDef"]
)
def test_missing_evidence_not_classified_as_no_route(kind):
    t = tool()
    elem = t.find(kind) if kind != "SPMapEnumDef" else t.findall(kind)[1]
    t.remove(elem)
    row = first(t)
    assert row["bucket"] == "source_gap" and row["source_gap"]


def test_unknown_unit_never_counts_as_an_enum():
    t = tool()
    t.findall("SPMapEnumDef")[1].tag = "SPMapUoMDef"
    row = first(t)
    assert row["kind"] == "unit"
    assert row["source_gap"]
    assert row["scope_hits"] == 0


def test_same_unit_in_another_list_is_not_coverage():
    t = tool()
    add(t, "SPMapUoMListDef", "pressure_units")
    add(t, "SPMapUoMDef", "gauge")
    edge(t, "MapEnumListMapEnum", "pressure_units", "gauge")
    edge(t, "MapEnumToEnum", "gauge", "psi")
    edge(t, "MapEnumListToEnumList", "pressure_units", "pressure")
    defs = [schema(), schema()]
    for kinds, graph in defs:
        kinds.update(psi="UoMEnum", pressure="UoMListType", other="UoMListType")
        graph["Contains"]["other"].add("psi")
    result = trace(t, defs=defs)
    assert result["units"] == {"edges": 1, "covered": 0, "held": 1}
    for _, graph in defs:
        graph["Contains"]["pressure"].add("psi")
    assert trace(t, defs=defs)["units"] == {"edges": 1, "covered": 1, "held": 0}


@pytest.mark.parametrize(
    "edit", ["two_targets", "two_roots", "two_owners", "two_parents"]
)
def test_ambiguous_forward_context_is_held(edit):
    t = tool()
    if edit == "two_targets":
        edge(t, "MapEnumToEnum", "other_source", "also_unknown")
    elif edit == "two_roots":
        edge(t, "MapEnumListToEnumList", "list", "second_root")
    elif edit == "two_owners":
        add(t, "SPMapClassDef", "second")
        edge(t, "MapClassMapProperties", "second", "prop")
    else:
        edge(t, "MapEnumMapEnum", "second_parent", "other_source")
    result = trace(t)
    assert all(r["ambiguous"] and r["needs_site"] for r in result["records"])
    assert result["unresolved"] == (2 if edit == "two_targets" else 1)


def test_sibling_does_not_count_as_parent_and_dangling_parent_is_visible():
    t = tool()
    row = first(t, values={("Valve", "I", "Type1", "@x"): 11})
    assert row["scope_hits"] == 11 and row["parent_hits"] == 0
    t.remove(t.find("Rel/IRel[@UID1='src'][@DefUID='MapEnumToEnum']/.."))
    row = first(t, values={PARENT: 7})
    assert (
        row["parents"] == 1 and row["mapped_parents"] == 0 and row["parent_hits"] == 0
    )
    assert row["priority"] == "field"


def test_wrong_class_and_unexposed_route_cannot_be_used():
    t = tool()
    t.find("Rel/IMapRel").set("End2MapValue", "Other")
    row = first(t, values={PARENT: 4})
    assert row["field_hits"] == 0 and row["scoped_routes"] == 0
    assert row["bucket"] == "scope_gap"


def test_different_component_membership_prevents_parent_credit():
    t = tool()
    a, b = schema(), schema()
    b[1]["Contains"]["root"].remove("a")
    row = first(t, values={PARENT: 9}, defs=(a, b))
    assert row["parent_hits"] == row["scope_hits"] == 0


def test_target_denominator_is_not_number_of_edges_or_uses():
    t = tool()
    add(t, "SPMapEnumDef", "second")
    edge(t, "MapEnumListMapEnum", "list", "second")
    edge(t, "MapEnumToEnum", "second", "unknown_leaf")
    rep = trace(t, {PARENT: 5})
    assert rep["unresolved"] == 1 and len(rep["records"]) == 1
    assert rep["records"][0]["sources"] == 2
    assert rep["records"][0]["field_hits"] == 5
    assert "unknown_leaf" not in json.dumps(rep)
    assert not rep["delivery_approved"]


def test_parent_with_two_destinations_does_not_confirm_an_observed_leaf():
    t = tool()
    edge(t, "MapEnumToEnum", "src", "x")
    item = next(
        r for r in trace(t, {PARENT: 12})["records"] if "missing_both" in r["status"]
    )
    assert item["ambiguous"] and item["parent_hits"] == 0


def test_observation_cannot_be_credited_to_another_interface():
    row = first(tool(), values={("Valve", "J", "Type1", "@a"): 5})
    assert row["field_hits"] == row["parent_hits"] == row["scope_hits"] == 0


def test_scope_claim_requires_the_actual_level_root():
    t = tool()
    t.find("Rel/IRel[@DefUID='MapEnumListToEnumList']").set("UID2", "other")
    a, b = schema(), schema()
    for types, g in (a, b):
        types["other"] = "EnumListType"
        g["Contains"]["other"].add("a")
    row = first(t, values={PARENT: 1}, defs=(a, b))
    assert row["scoped_routes"] == 0
    assert row["scope_hits"] == row["parent_hits"] == 0


def test_empty_parent_list_is_not_repaired_from_a_sibling():
    t = tool()
    t.remove(t.find("Rel/IRel[@DefUID='MapEnumListMapEnum'][@UID2='other_source']/.."))
    assert first(t)["source_gap"]


def test_missing_global_or_mistyped_component_not_silently_retired():
    t = tool()
    a, b = schema(), schema()
    a[0]["unknown_leaf"] = "EnumEnum"
    assert first(t, defs=(a, b))["status"] == ["missing_component"]
    b[0]["unknown_leaf"] = "UoMEnum"
    assert first(t, defs=(a, b))["status"] == ["type_mismatch"]


def test_plain_drawing_text_is_not_a_coded_value():
    row = first(tool(), values={("Valve", "I", "Type1", "a"): 3})
    assert row["parent_hits"] == 0 and row["scope_hits"] == 0


def test_unresolved_status_survives_no_observations():
    rep = trace(tool())
    assert rep["unresolved"] == 1 and rep["priority"] == {"unseen": 1}
    assert rep["records"][0]["needs_site"]


def test_cli_refuses_incomplete_or_wrongly_pinned_manifest(tmp_path, capsys):
    manifest = tmp_path / "private.json"
    manifest.write_text("{}", encoding="utf8")
    out = tmp_path / "result.json"
    args = [
        "--config",
        str(manifest),
        "--map",
        str(manifest),
        "--levels",
        str(manifest),
        "--manifest",
        str(manifest),
        "--manifest-sha256",
        "a" * 64,
        "--out",
        str(out),
    ]
    assert audit.main(args) == 2
    args[-3] = hashlib.sha256(manifest.read_bytes()).hexdigest()
    assert audit.main(args) == 2
    assert not out.exists()
    assert "private" not in str(capsys.readouterr())


def fixture_manifest(tmp_path):
    data, meta = xml_pair()
    f = tmp_path / "SYNTH-001_Data.xml"
    f.write_bytes(data)
    f.with_name("SYNTH-001_Meta.xml").write_bytes(meta)
    row = {
        "data": str(f),
        "doc_uid": ET.fromstring(data).get("DocUID"),
        "data_sha256": hashlib.sha256(data).hexdigest(),
        "meta_sha256": hashlib.sha256(meta).hexdigest(),
    }
    manifest = {
        "revision": audit.batch.CANDIDATE,
        "parser_revision": audit.batch.PARSER,
        "mode": "xml",
        "plant": "P01",
        "sheets": [row],
    }
    return manifest


def test_sample_manifest_has_to_match_the_candidate_and_mode(tmp_path):
    manifest = fixture_manifest(tmp_path)
    row = manifest["sheets"][0]
    index = FieldIndex(schema(), schema(), tool(), set())
    assert audit.uses(manifest, index, {})
    for changes in (
        {"revision": "a" * 40},
        {"mode": "bundle"},
        {"sheets": [row, row]},
        {"sheets": [dict(row, doc_uid="foreign")]},
    ):
        with pytest.raises(ValueError):
            audit.uses({**manifest, **changes}, index, {})


def split_lists():
    t = tool()
    add(t, "SPMapEnumListDef", "super")
    t.find("Rel/IRel[@DefUID='MapEnumListMapEnum'][@UID2='src']").set("UID1", "super")
    edge(t, "MapEnumListToEnumList", "super", "root")
    edge(t, "MapEnumListMapEnumList", "super", "list")
    return t


@pytest.mark.parametrize(
    "how", ["reverse", "delete", "wrong_scope", "missing_parent", "wrong_kind"]
)
def test_parent_witness_requires_forward_list_and_matching_scope(how):
    t = split_lists()
    assert first(t, values={PARENT: 7})["parent_hits"] == 7
    rel = t.find("Rel/IRel[@DefUID='MapEnumListMapEnumList']/..")
    if how == "reverse":
        rel.find("IRel").attrib.update(UID1="list", UID2="super")
    elif how == "delete":
        t.remove(rel)
    elif how == "wrong_scope":
        t.find("Rel/IRel[@DefUID='MapEnumListToEnumList'][@UID1='super']").set(
            "UID2", "other"
        )
    elif how == "missing_parent":
        t.remove(t.find("SPMapEnumDef"))
    else:
        t.find("SPMapEnumListDef/IObject[@UID='super']/..").tag = "SPMapUoMListDef"
    row = first(t, values={PARENT: 7})
    assert row["parent_hits"] == 0 and row["source_gap"]


def test_invalid_or_missing_list_target_is_not_a_good_route():
    t = tool()
    t.remove(t.find("Rel/IRel[@DefUID='MapEnumListToEnumList']/.."))
    row = first(t)
    assert row["source_gap"] and row["scoped_routes"] == 0


def test_ambiguous_owner_and_multiple_field_uses_do_not_multiply_observations():
    t = tool()
    edge(t, "MapPropertyToProperty", "prop", "Type1", "I")
    row = first(t, values={PARENT: 2})
    assert row["ambiguous"] and row["field_hits"] == 2


def test_parent_cycle_fails_even_in_a_recognized_list():
    t = tool()
    edge(t, "MapEnumMapEnum", "other_source", "src")
    row = first(t, values={PARENT: 1})
    assert row["ambiguous"] and row["parent_hits"] == 0


def test_colliding_tool_codes_are_a_site_question():
    t = tool()
    for e in t.findall("SPMapEnumDef"):
        ET.SubElement(e, "IMapEnumDef", MapEnumNumber="1")
    row = first(t, values={PARENT: 1})
    assert row["ambiguous"] and row["needs_site"]


def test_unmapped_parent_not_promoted_by_presence_of_an_inverse():
    t = tool()
    t.remove(t.find("Rel/IRel[@UID1='src'][@DefUID='MapEnumToEnum']/.."))
    edge(t, "EnumToMapEnum", "a", "src")
    row = first(t, values={PARENT: 4})
    assert row["mapped_parents"] == 0 and row["parent_hits"] == 0


def test_no_slot_credit_for_a_mistyped_endpoint():
    t = tool()
    t.find("SPMapEnumListDef").tag = "SPMapUoMListDef"
    row = first(t, values={PARENT: 4})
    assert row["source_gap"] and row["scope_hits"] == row["parent_hits"] == 0


def test_equal_literal_is_visible_even_outside_declared_fields():
    row = first(tool(), values={("Note", "IObject", "Description", "unknown_leaf"): 1})
    assert row["literal_hits"] == 1 and row["direct_hits"] == 0
    assert row["priority"] == "literal"


def test_measurement_tokens_are_never_substituted_for_enum_ids():
    assert (
        first(tool(), values={("Valve", "I", "Width", "12 in"): 1})["direct_hits"] == 0
    )


def test_count_actual_parent_once_for_all_sibling_targets():
    t = split_lists()
    add(t, "SPMapEnumDef", "another")
    edge(t, "MapEnumListMapEnum", "list", "another")
    edge(t, "MapEnumMapEnum", "src", "another")
    edge(t, "MapEnumToEnum", "another", "second_leaf")
    result = trace(t, {PARENT: 7})
    assert result["priority"] == {"parent": 2}
    assert result["parent_occurrences"] == 7
    assert result["observed_parents"] == 1
    assert all(row["parent_hits"] == 7 for row in result["records"])


@pytest.mark.parametrize(
    "how",
    ["unknown_property", "unknown_owner", "unexposed", "wrong_root", "wrong_level"],
)
def test_both_definitions_must_authorize_the_exact_route(how):
    t = tool()
    a, b = schema(), schema()
    kinds, graph = b
    if how == "unknown_property":
        kinds["Type1"] = "ClassDef"
    elif how == "unknown_owner":
        del kinds["Valve"]
    elif how == "unexposed":
        graph["Exposes"]["I"].remove("Type1")
    elif how == "wrong_level":
        graph["ScopedBy"]["Type1"] = {"level"}
        kinds["level"] = "UoMListType"
    else:
        graph["ScopedBy"]["Type1"] = {"another"}
        kinds["another"] = "EnumListType"
    row = first(t, defs=(a, b))
    assert row["scoped_routes"] == 0 and row["bucket"] == "scope_gap"
    assert row["scope_failures"] == {how: 1}


def test_conditional_partial_routes_have_separate_evidence():
    t = tool()
    for i in ("p2", "p3"):
        p = add(t, "SPMapPropertyDef", i)
        ET.SubElement(p, "IMapPropertyDef", ProcessPropertyCriteria="convert")
        edge(t, "MapClassMapProperties", "tool_owner", i)
        edge(t, "MapPropertyMapEnumList", i, "list")
        edge(t, "MapPropertyToProperty", i, "undefined", "Valve")
    row = first(t)
    assert row["conditional_routes"] == 3 and row["scoped_routes"] == 1
    assert row["scope_failures"] == {"unknown_property": 2}
    assert row["bucket"] == "partial_scope" and row["needs_site"]


def test_unqualified_edge_never_borrows_another_relation_scope():
    t = tool()
    edge(t, "MapPropertyToProperty", "prop", "Type1")
    item = first(t, values={PARENT: 9})
    assert item["source_gap"] and item["parent_hits"] == 0


@pytest.mark.parametrize(
    "how",
    [
        "parent_loop",
        "list_loop",
        "multiple_lists",
        "multiple_sources",
        "parent_code_collision",
    ],
)
def test_ambiguous_lineage_cannot_grant_indirect_use(how):
    t = split_lists()
    add(t, "SPMapEnumDef", "second")
    if how == "parent_loop":
        edge(t, "MapEnumMapEnum", "src", "src")
    elif how == "list_loop":
        edge(t, "MapEnumListMapEnumList", "list", "super")
    elif how == "multiple_lists":
        edge(t, "MapEnumListMapEnum", "list", "src")
    elif how == "multiple_sources":
        edge(t, "MapEnumListMapEnum", "list", "second")
        edge(t, "MapEnumToEnum", "second", "unknown_leaf")
    else:
        edge(t, "MapEnumListMapEnum", "super", "second")
        for name in ("src", "second"):
            ET.SubElement(
                t.find(f"SPMapEnumDef/IObject[@UID='{name}']/.."),
                "IMapEnumDef",
                MapEnumNumber="3",
            )
    row = first(t, values={PARENT: 4})
    assert row["ambiguous"] and row["parent_hits"] == 0


def test_distinct_lists_may_have_identical_codes():
    t = split_lists()
    for n in t.findall("SPMapEnumDef"):
        ET.SubElement(n, "IMapEnumDef", MapEnumNumber="3")
    assert first(t, values={PARENT: 4})["parent_hits"] == 4


@pytest.mark.parametrize(
    "case",
    [
        "open",
        "conflict",
        "clear",
        "unresolved_list",
        "component_gap",
        "drift",
        "bad_stamp",
        "changed_manifest",
        "bad_pair",
        "bad_inventory",
    ],
)
def test_cli_status_inventory_and_immutable_output(tmp_path, monkeypatch, capsys, case):
    manifest = fixture_manifest(tmp_path)
    t = (
        tool()
        if case not in ("clear", "component_gap", "unresolved_list")
        else tool_map()
    )
    if case == "conflict":
        edge(t, "MapEnumMapEnum", "other_source", "src")
    if case == "bad_stamp":
        manifest["parser_revision"] = "b" * 40
    index = FieldIndex(schema(), schema(), t, set())
    stats = {
        "unresolved": len(index.unresolved) + int(case == "bad_inventory"),
        "unit_edges": 0,
        "unresolved_list_references": int(case == "unresolved_list"),
        "component_gaps": int(case == "component_gap"),
    }
    p = tmp_path / "source.private.json"
    mapping = tmp_path / "map.xml"
    t.attrib.update(
        Scope="ToolSchema", SchemaVersion="07.01.00.00", SoftwareVersion="10.00.36.0023"
    )
    mapping.write_bytes(ET.tostring(t))
    p.write_text(json.dumps(manifest), encoding="utf-8")
    out = tmp_path / "audit.json"

    def prepare(*args):
        if case == "drift":
            (tmp_path / "SYNTH-001_Meta.xml").write_bytes(b"x")
        if case == "changed_manifest":
            p.write_text("{}", encoding="utf-8")
        return stats, (index, {})

    if case == "bad_pair":
        (tmp_path / "SYNTH-001_Data.xml").write_bytes(b"x")
    pin = hashlib.sha256(mapping.read_bytes()).hexdigest()
    monkeypatch.setattr(audit.batch, "prepare", prepare)
    monkeypatch.setattr(audit.batch, "locked_json", lambda _path: {"map": pin})
    args = [
        "--levels",
        str(p),
        "--map",
        str(mapping),
        "--config",
        str(p),
        "--manifest",
        str(p),
        "--manifest-sha256",
        hashlib.sha256(p.read_bytes()).hexdigest(),
        "--out",
        str(out),
    ]
    result = audit.main(args)
    if case in ("drift", "bad_stamp", "changed_manifest", "bad_pair", "bad_inventory"):
        assert result == 2 and not out.exists()
    else:
        assert result == int(case != "clear")
        original = out.read_bytes()
        data = json.loads(original)
        assert not data["delivery_approved"] and data["sheets"] == 1
        if case == "conflict":
            assert data["buckets"] == {"ambiguous": 1}
        assert audit.main(args) == 2 and out.read_bytes() == original
        assert b"unknown_leaf" not in original and b"SYNTH" not in original
    logs = str(capsys.readouterr())
    assert "source.private" not in logs and "SYNTH" not in logs


@pytest.mark.parametrize("count", [0, -1, True, 1.5])
def test_reject_bad_use_denominators(count):
    with pytest.raises(ValueError):
        trace(tool(), {PARENT: count})


@pytest.mark.parametrize(
    "which", ["missing", "wrong", "same_root_wrong_branch", "literal"]
)
def test_single_valid_value_must_not_hide_a_broken_level_chain(which):
    f = ET.fromstring('<Valve><I Type1="@a" Type2="@b"/></Valve>')
    index = FieldIndex(schema(), schema(), tool(), set())
    rules = {"I": ("Type1", "Type2")}
    assert audit.sheet_values([f], index, rules)[PARENT] == 1
    if which == "missing":
        del f.find("I").attrib["Type1"]
    elif which == "wrong":
        f.find("I").set("Type2", "@a")
    elif which == "same_root_wrong_branch":
        f.find("I").set("Type2", "@y")
    else:
        f.find("I").set("Type2", "b")
    with pytest.raises(ValueError, match="level_chain"):
        audit.sheet_values([f], index, rules)


def test_locked_pair_cannot_be_exchanged_for_a_second_drawing_of_same_class(tmp_path):
    first_manifest = fixture_manifest(tmp_path)
    row = first_manifest["sheets"][0]
    a, b = xml_pair()
    other = tmp_path / "SYNTH-002_Data.xml"
    for name, source in [(other, a), (tmp_path / "SYNTH-002_Meta.xml", b)]:
        name.write_bytes(source.replace(b"SYNTH-001", b"SYNTH-002"))
    alternate = {
        **row,
        "data": str(other),
        "data_sha256": hashlib.sha256(other.read_bytes()).hexdigest(),
        "meta_sha256": hashlib.sha256(
            (tmp_path / "SYNTH-002_Meta.xml").read_bytes()
        ).hexdigest(),
    }
    index = FieldIndex(schema(), schema(), tool(), set())
    with pytest.raises(ValueError):
        audit.uses({**first_manifest, "sheets": [row, alternate]}, index, {})
    with pytest.raises(ValueError):
        audit.uses(
            {**first_manifest, "sheets": [{**row, "data": str(other)}]}, index, {}
        )


def test_class_and_interface_types_both_matter_for_parent_credit():
    t = tool()
    a, b = schema(), schema()
    b[0]["Valve"] = "PropertyDef"
    row = first(t, values={PARENT: 9}, defs=(a, b))
    assert row["scope_hits"] == row["parent_hits"] == 0
    assert row["scope_failures"] == {"unknown_owner": 1}


def test_conflicting_explicit_tool_class_is_held_for_configuration():
    t = tool()
    edge(t, "MapClassToClass", "tool_owner", "Other")
    row = first(t, values={PARENT: 3})
    assert row["ambiguous"] and row["bucket"] == "ambiguous"
    assert row["scoped_routes"] == row["parent_hits"] == 0
    assert row["field_hits"] == 3 and row["needs_site"]


def test_missing_source_definition_and_unmapped_parent_are_distinct():
    t = tool()
    t.remove(t.find("Rel/IRel[@DefUID='MapEnumToEnum'][@UID1='src']/.."))
    row = first(t, values={PARENT: 1})
    assert row["parent_evidence"] == ["unmapped"]
    assert not row["source_gap"] and row["mapped_parents"] == 0
