"""Offline-only schema regression cases for #190."""

from collections import defaultdict

import owner_schema_check as sc
import pytest


def hierarchy():
    graph = defaultdict(lambda: defaultdict(set))
    graph["Exposes"]["I"].update(("Level1", "Level2"))
    graph["ScopedBy"]["Level1"].add("root")
    graph["ScopedBy"]["Level2"].add("sub")
    graph["BaseEnumListForEnumLevel"]["root"].add("sub")
    graph["Contains"]["root"].update(("left", "right"))
    graph["Contains"]["left"].add("leaf")
    types = {
        "root": "EnumListType",
        "sub": "EnumListLevelType",
        "left": "EnumEnum",
        "right": "EnumEnum",
        "leaf": "EnumEnum",
    }
    return types, graph


def test_two_valid_parents_in_the_same_scope_are_ambiguous():
    types, edges = hierarchy()
    edges["Contains"]["right"].add("leaf")
    assert not sc.check_chain(
        types, edges, "I", [("Level1", "left"), ("Level2", "leaf")]
    )


def test_a_different_enumeration_does_not_create_local_ambiguity():
    types, edges = hierarchy()
    edges["Contains"]["another_list"].add("leaf")
    assert sc.check_chain(types, edges, "I", [("Level1", "left"), ("Level2", "leaf")])


def test_a_cycle_cannot_prove_a_chain():
    types, edges = hierarchy()
    edges["Contains"]["leaf"].add("left")
    assert not sc.check_chain(
        types, edges, "I", [("Level1", "left"), ("Level2", "leaf")]
    )


def test_an_empty_chain_does_not_pass():
    assert not sc.check_chain(*hierarchy(), "I", [])


def test_unrelated_enum_level_and_missing_definition_are_rejected():
    types, edges = hierarchy()
    edges["ScopedBy"]["Level2"].add("other")
    assert not sc.check_chain(types, edges, "I", [("Level2", "leaf")])
    edges["ScopedBy"]["Level2"].remove("other")
    types["leaf"] = "PropertyDef"
    assert not sc.check_chain(types, edges, "I", [("Level2", "leaf")])


def test_scope_rejects_ambiguity_above_a_singleton_leaf():
    types, edges = hierarchy()
    edges["Contains"]["right"].add("leaf")
    assert not sc.check_chain(types, edges, "I", [("Level2", "leaf")])


def test_duplicate_profile_key_cannot_silently_select_the_right_plant():
    with pytest.raises(ValueError, match="duplicate"):
        sc.unique_fields([("plant", "other"), ("plant", "P01")])


def test_forward_enum_resolution_is_per_source_and_counts_distinct_targets():
    from owner_resolution import enum_rows

    paths = {"SP_10_1": {"A"}, "SP_10_2": {"A"}, "SP_11_1": {"B", "C"}}
    origin = {k: "SPMapEnumDef" for k in paths}
    ef = {"A": "EnumEnum", "B": "EnumListType", "C": "EnumEnum"}
    component = {"B": "EnumListType", "C": "EnumEnum"}
    issues = list(enum_rows(paths, origin, ef, component, {"A", "C"}))
    assert [(x["source"], x["target"], x["status"], x["observed"]) for x in issues] == [
        ("SP_10_1", "A", "missing_component", True),
        ("SP_10_2", "A", "missing_component", True),
        ("SP_11_1", "B", "ambiguous_source", False),
        ("SP_11_1", "C", "ambiguous_source", True),
    ]


@pytest.mark.parametrize(
    "src,glob,comp,status",
    [
        ("SPMapUoMDef", "UoMEnum", "UoMEnum", "resolved"),
        ("SPMapUoMDef", "EnumEnum", "EnumEnum", "type_mismatch"),
        ("SPMapEnumDef", "EnumListType", "EnumEnum", "type_mismatch"),
        ("SPMapEnumDef", "EnumEnum", "EnumEnum", "resolved"),
        ("SPMapEnumDef", None, "EnumEnum", "missing_global"),
        ("SPMapEnumDef", None, None, "missing_both"),
        (None, "EnumEnum", "EnumEnum", "invalid_source"),
    ],
)
def test_target_kind_and_definition_presence_matter(src, glob, comp, status):
    from owner_resolution import enum_rows

    [row] = enum_rows({"S": {"T"}}, {"S": src}, {"T": glob}, {"T": comp}, set())
    assert row["status"] == status
    assert not row["observed"]


def test_repeated_link_cannot_disappear_when_grouped(tmp_path):
    import owner_baseline as ob
    from owner_resolution import mapping_evidence

    edge = b'<Rel><IRel DefUID="MapEnumToEnum" UID1="s" UID2="t"/></Rel>'
    data = (
        b'<Container><SPMapEnumDef><IObject UID="s"/></SPMapEnumDef>'
        + edge * 2
        + b"</Container>"
    )
    with pytest.raises(ValueError, match="duplicate"):
        mapping_evidence(data, ob.catalog_maps(data)[0], {}, {}, set(), tmp_path)


def test_count_sources_targets_and_observations_separately(tmp_path):
    import owner_baseline as ob
    from owner_resolution import mapping_evidence

    body = "".join(
        f'<SPMapEnumDef><IObject UID="{src}"/></SPMapEnumDef>'
        f'<Rel><IRel DefUID="MapEnumToEnum" UID1="{src}" UID2="{dst}"/></Rel>'
        for src, dst in (("SP_1_1", "M"), ("SP_1_2", "M"), ("SP_2_1", "T"))
    )
    data = f"<Container>{body}</Container>".encode()
    types = {"T": "EnumEnum"}
    result = mapping_evidence(
        data, ob.catalog_maps(data)[0], types, types, {"M"}, tmp_path
    )
    assert result["forward_edges"] == 3 and result["target_count"] == 2
    assert result["unresolved_edges"] == 2 and result["unresolved_targets"] == 1
    assert result["unresolved_targets_in_reference"] == 1
    assert result["unresolved_by_source"] == {"SP_1": 2}


def test_contract_checks_actual_names_not_the_required_allowed_keys(tmp_path):
    from owner_resolution import specification_evidence

    grid = {"UID": set(), "Size": {"Length"}}
    edges = {
        "Realizes": {"C": {"I"}},
        "Implies": {"I": {"IObject"}},
        "Exposes": {"I": {"Size"}},
        "ScopedBy": grid,
        "HasDefaultSI": {"Length": {"m"}},
        "Contains": {"Length": {"m"}},
    }
    ids = {
        "C": "ClassDef",
        "I": "InterfaceDef",
        "Size": "PropertyDef",
        "Length": "UoMListType",
        "m": "UoMEnum",
    }
    assets = dict.fromkeys(("ef_schema", "pid_component"), (ids, edges))
    cls = {
        "allowed_interfaces": ["I", "IObject"],
        "required_interfaces": ["IObject"],
        "interface_attributes": {
            "I": {"required": [], "allowed": ["Size"]},
            "IObject": {"required": ["UID"], "allowed": ["UID"]},
        },
    }
    variants = [{"class": "C", "variant_id": "id", "interfaces": ["IObject", "I"]}]
    results = specification_evidence(
        {"data_classes": {"C": cls}}, variants, assets, tmp_path
    )
    assert results["global_interface_misses"] == 0
    assert results["field_pairs"] == 2
    assert results["infrastructure_fields"] == 1
    assert results["unit_field_pairs"] == 1
    assert results["invalid_unit_references"] == 0
    assert results["non_direct_field_pairs"] == 0
    del edges["Contains"]["Length"]
    edges["Implies"].clear()
    other = tmp_path / "changed"
    other.mkdir()
    results = specification_evidence(
        {"data_classes": {"C": cls}}, variants, assets, other
    )
    assert results["global_interface_misses"] == results["invalid_unit_references"] == 1


def test_coverage_rejects_an_extra_or_missing_meta_and_duplicate_documents(tmp_path):
    from test_owner_reconcile import example

    folder = example(tmp_path / "d")
    (folder / "other_Meta.xml").write_bytes((folder / "sheet_Meta.xml").read_bytes())
    with pytest.raises(ValueError, match="companion"):
        sc.reference_inputs(folder)
    (folder / "other_Data.xml").write_bytes((folder / "sheet_Data.xml").read_bytes())
    with pytest.raises(ValueError, match="duplicate"):
        sc.read_references(folder)


def test_wrong_schema_version_in_both_halves_is_not_included(tmp_path):
    from test_owner_reconcile import example

    folder = example(tmp_path / "wrong")
    with pytest.raises(ValueError, match="no valid pairs"):
        sc.read_references(folder)


def test_directional_tool_inventory_retains_criteria_and_unscoped_edges(tmp_path):
    import csv

    import owner_baseline as ob
    from owner_resolution import scoped_declarations

    rows = [
        '<SPMapClassDef><IObject UID="tool"/></SPMapClassDef>',
        '<SPMapPropertyDef><IObject UID="prop" Name="column"/><IMapPropertyDef ProcessPropertyCriteria="convert"/></SPMapPropertyDef>',
        '<SPMapRelDef><IObject UID="rel"/></SPMapRelDef>',
        '<Rel><IRel DefUID="MapClassMapProperties" UID1="tool" UID2="prop"/></Rel>',
        '<Rel><IRel DefUID="MapClassToClass" UID1="tool" UID2="Published"/></Rel>',
        '<Rel><IRel DefUID="FromClassForMapRelDef" UID1="tool" UID2="rel"/></Rel>',
        '<Rel><IRel DefUID="MapPropertyToProperty" UID1="prop" UID2="A"/><IMapRel End2MapValue="Published"/></Rel>',
        '<Rel><IRel DefUID="MapPropertyToProperty" UID1="prop" UID2="B"/></Rel>',
        '<Rel><IRel DefUID="PropertyToMapProperty" UID1="B" UID2="prop"/></Rel>',
    ]
    graph = {
        "Realizes": {"Published": {"Base"}},
        "Implies": {"Base": {"Sub"}},
        "Exposes": {"Sub": {"A", "B"}},
    }

    def parse(items):
        return ob.xml_bytes(("<Container>" + "".join(items) + "</Container>").encode())

    result = scoped_declarations(parse(rows), graph, graph, tmp_path)
    assert result["scope_counts"] == {"class_target": 1, "unscoped": 1}
    assert result["with_handler"] == 2
    with (tmp_path / "property-routes.private.csv").open(
        encoding="utf-8-sig"
    ) as stream:
        data = list(csv.DictReader(stream))
    assert {row["attribute"]: row["global_interfaces"] for row in data} == {
        "A": "Sub",
        "B": "",
    }
    with pytest.raises(ValueError, match="missing tool member"):
        scoped_declarations(parse(rows[:1] + rows[2:]), graph, graph, tmp_path)


def test_required_flag_is_case_sensitive_and_cannot_be_inferred_from_allowed(tmp_path):
    import owner_baseline as ob
    from owner_resolution import realization_evidence

    spec = {
        "data_classes": {"C": {"required_interfaces": [], "allowed_interfaces": ["I"]}}
    }
    raw = b'<S><Rel><IRel DefUID="Realizes" UID1="C" UID2="I" IsRequired="True"/></Rel></S>'
    result = realization_evidence(ob.xml_bytes(raw), spec, tmp_path)
    assert result == {"required": 1, "missing_from_spec": 1}
    with pytest.raises(ValueError, match="required flag"):
        realization_evidence(ob.xml_bytes(raw.replace(b"True", b"?")), spec, tmp_path)


def test_an_enum_scope_is_not_its_own_child():
    types, edges = hierarchy()
    assert not sc.check_chain(types, edges, "I", [("Level1", "root")])


def test_an_artificial_parent_cannot_supply_the_missing_middle():
    types, edges = hierarchy()
    del types["left"]
    assert not sc.check_chain(types, edges, "I", [("Level2", "leaf")])


def test_two_base_lists_cannot_confer_a_level_unambiguously():
    types, edges = hierarchy()
    edges["BaseEnumListForEnumLevel"]["other"].add("sub")
    assert not sc.check_chain(types, edges, "I", [("Level2", "leaf")])


def test_full_offline_inventory_has_separate_schema_and_component_lookups(
    tmp_path, monkeypatch
):
    """Exercise the full file reader, definition join, reference scan, and reports."""
    import hashlib
    import io
    import json
    import zipfile

    from test_owner_reconcile import example

    ref = example(tmp_path / "input")
    for path in ref.glob("*.xml"):
        raw = path.read_text()
        path.write_text(
            raw.replace(
                'SoftwareVersion="10"', 'SoftwareVersion="10.00.31.0023"'
            ).replace('SchemaVersion="04"', 'SchemaVersion="04.02.17.01"'),
            encoding="utf8",
        )
    root = tmp_path / "mock"
    scripts = root / "scripts/sppid"
    scripts.mkdir(parents=True)
    (root / "assets").mkdir()
    mock = scripts / "owner_schema_check.py"
    monkeypatch.setattr(sc, "__file__", str(mock))
    variant = {"variant_id": "V", "class": "C", "interfaces": ["I"]}
    (root / "assets/pid-class-map.json").write_text(
        json.dumps({"variants": [variant], "total_variants": 1})
    )
    spec = {
        "data_classes": {
            "C": {
                "required_interfaces": ["I"],
                "allowed_interfaces": ["I"],
                "interface_attributes": {"I": {"required": [], "allowed": ["F"]}},
            }
        },
        "data_relations": {"Pair": {"allowed_endpoints": [["C", "C"]]}},
        "meta_classes": {"Doc": {}},
        "meta_relations": {},
        "data_container": {
            "fixed_attributes": {
                "SoftwareVersion": "10.00.31.0023",
                "SchemaVersion": "04.02.17.01",
            }
        },
    }
    monkeypatch.setattr(sc.xml_spec_check, "load_spec", lambda: spec)

    def obj(kind, uid, body=""):
        return f'<{kind}><IObject UID="{uid}"/>{body}</{kind}>'

    def link(k, a, b, opt="", extra=""):
        return f'<Rel><IRel DefUID="{k}" UID1="{a}" UID2="{b}" {opt}/>{extra}</Rel>'

    def document(parts):
        return (
            '<Container Scope="Schema" SchemaVersion="04.02.17.01">'
            + "".join(parts)
            + "</Container>"
        ).encode()

    data = [
        obj("ClassDef", "C"),
        obj("InterfaceDef", "I"),
        obj("PropertyDef", "F"),
        obj("RelDef", "Pair", '<IRel UID1="I" UID2="I"/>'),
        obj("EnumListType", "Root"),
        obj("EnumEnum", "Leaf"),
        link("Realizes", "C", "I", 'IsRequired="True"'),
        link("Exposes", "I", "F"),
        link("ScopedBy", "F", "Root"),
        link("Contains", "Root", "Leaf"),
    ]
    tool = document(
        [
            obj("SPMapClassDef", "tool"),
            obj("SPMapPropertyDef", "property"),
            obj("SPMapEnumDef", "SP_1_5"),
            obj("SPMapEnumDef", "SP_1_6"),
            link("MapClassToClass", "tool", "C"),
            link("MapClassMapProperties", "tool", "property"),
            link(
                "MapPropertyToProperty",
                "property",
                "F",
                extra='<IMapRel End2MapValue="C"/>',
            ),
            link("MapEnumListMapEnum", "L", "SP_1_5"),
            link("MapEnumListMapEnum", "L", "SP_1_6"),
            link("MapPropertyMapEnumList", "property", "L"),
            link("MapEnumToEnum", "SP_1_5", "Leaf"),
            link("MapEnumToEnum", "SP_1_6", "absent"),
        ]
    )
    paths = {
        "ef_schema": document(data + [obj("ClassDef", "Other")]),
        "pid_component": document(data),
        "doc_versioning": document([obj("ClassDef", "Doc")]),
    }
    for name, raw in paths.items():
        (tmp_path / name).write_bytes(raw)
    pins = {k: hashlib.sha256(v).hexdigest() for k, v in {**paths, "map": tool}.items()}
    (scripts / "owner_profile_v1.json").write_text(json.dumps(pins))
    conf = tmp_path / "config.json"
    conf.write_text(
        json.dumps(dict(profile="spf-owner-v2", plant="P01", **{k: k for k in paths}))
    )
    archives = []
    for idx in range(2):
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w") as inner:
            inner.writestr("sheet.pid", b"independent")
            inner.writestr("SPPIDDataMap.xml", tool)
        archive = tmp_path / f"{idx}.zip"
        with zipfile.ZipFile(archive, "w") as outer:
            outer.writestr(f"source-{idx}.zip", buffer.getvalue())
        archives.append(archive)
    levels = tmp_path / "levels.rs"
    levels.write_text(
        'pub const LEAF_LEVELS: [T; 1] = [\n    ("I", &[("F", "@Leaf")]),\n];'
    )
    dest = tmp_path / "out"
    result = sc.audit(conf, archives, ref, levels, dest)
    assert result["reference_pairs"] == result["matched_chains"] == 1
    assert result["unresolved_map_targets"] == {"SP_1": 1}
    assert result["map_resolution"]["unresolved_with_property_routes"] == 1
    assert result["contract"]["global_interface_misses"] == 0
    assert not result["ready_for_external_submission"]
    assert sc.has_issues(result)
    assert json.loads((dest / "summary.json").read_bytes()) == result
    with pytest.raises(ValueError, match="new independent"):
        sc.audit(conf, archives, ref, levels, dest)
    (tmp_path / "ef_schema").write_bytes(paths["pid_component"])
    with pytest.raises(ValueError, match="fingerprint"):
        sc.audit(conf, archives, ref, levels, tmp_path / "bad")
