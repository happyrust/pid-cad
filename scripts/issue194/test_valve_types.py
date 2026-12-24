"""The identifier is a library path, never a tag or a display name."""

import pytest

import engineering


def valve(family, number, native):
    path = f"Piping/Valves/2 Way Common/{family} Valve Type {number}.sym"
    props = dict(PipingCompClass="6", PipingCompSubclass="1", PipingCompType=str(native),
                 ConnectionType=str(10002 - number), _ConnectPoints=6 if native == 18 else 2)
    props["_Item Type"] = "PipingComp"
    index = dict(ItemType="PipingComp", Class="6", Subclass="1", Type=str(native),
                 CatalogItem=path.replace("/", "\\"))
    return path, props, index


@pytest.mark.parametrize("family,native,code", [
    ("Gate", 18, "VALVE_GATE"), ("Globe", 28, "VALVE_GLOBE"), ("Ball", 23, "VALVE_BALL"),
])
@pytest.mark.parametrize("number", [1, 2])
def test_distinct_types_and_views_keep_identity_and_declaration(family, native, code, number):
    path, props, index = valve(family, number, native)
    key = engineering.identity(engineering.STANDARD, path)
    kind, evidence = engineering.component_type(path, props, index)
    assert kind == code
    assert evidence["component_type"] == native
    assert evidence["connection_type"] == 10002 - number
    assert key == engineering.identity(engineering.STANDARD, path)
    assert not {"ModelCode", "PipModelCode", "NominalDiameter"} & evidence.keys()


@pytest.mark.parametrize("field,value", [
    ("PipingCompClass", "4"), ("PipingCompSubclass", "7"), ("PipingCompType", "23"),
    ("ConnectionType", "10001"), ("_ConnectPoints", 2), ("_Item Type", "Nozzle"),
    ("PipingCompType", None),
])
def test_changed_same_name_is_not_retyped(field, value):
    path, props, index = valve("Gate", 2, 18)
    props[field] = value
    with pytest.raises(ValueError):
        engineering.component_type(path, props, index)


def test_missing_wrong_or_swapped_reference_is_rejected():
    path, props, index = valve("Gate", 2, 18)
    for bad in (None, dict(index, Type="28"), dict(index, Subclass="3"),
                dict(index, CatalogItem="other.sym"), dict(index, ItemType="Nozzle")):
        with pytest.raises(ValueError):
            engineering.component_type(path, props, bad)


def test_other_shapes_are_not_auto_admitted():
    path, props, index = valve("Gate", 2, 18)
    for different in (path.replace("Gate", " Gate"), path.replace("2.sym", "2 - Clamp.sym")):
        assert engineering.component_type(different, props, index) == ("VALVE", None)
    assert engineering.component_type("Other.sym", {"_Item Type": "Nozzle"}, None) == ("NOZZLE", None)
    assert engineering.component_type("Empty.sym", {}, None) == (None, None)


def test_project_fields_distinguish_empty_required_and_optional():
    from xml.etree import ElementTree as ET
    from valve_profile import check_fields

    profile = engineering.VALVE_PROFILE
    fmt = ET.fromstring('<F><Entity ITEMTYPE="PipingComp"><Attribute '
                        'ItemTagFormat="(PipingComponentCode)(TagSequenceNo)"/></Entity></F>')
    check = ET.fromstring('<V><Entity ItemType="PipingComp" Format="(PipingComponentCode)(TagSequenceNo)"/></V>')
    attr = ET.fromstring('<A><Entity ITEMTYPE="PipingComp" IsSpecial="No"><General/></Entity></A>')
    fields = attr.find("./Entity/General")
    for group, flag in (("required", "Yes"), ("optional", "No")):
        for key in profile[group]:
            ET.SubElement(fields, "AttributeFormat", Name=key, IsRequired=flag)
    check_fields(fmt, check, attr, profile)
    for key in ("NominalDiameter", "ModelCode"):
        row = fields.find(f"AttributeFormat[@Name='{key}']")
        original = row.get("IsRequired")
        row.set("IsRequired", "No" if original == "Yes" else "Yes")
        with pytest.raises(ValueError):
            check_fields(fmt, check, attr, profile)
        row.set("IsRequired", original)
    check.find("Entity").set("Format", "(ModelCode)(TagSequenceNo)")
    with pytest.raises(ValueError):
        check_fields(fmt, check, attr, profile)


def test_diameter_dictionary_requires_the_exact_code_and_unit():
    from valve_profile import check_size

    for code, name in [(25, "25 mm"), (5016, '1/2"'), (5048, '1-1/2"'), (5064, '2"')]:
        check_size(str(code), name)
    for code, name in [(25, '25"'), (5016, "16 mm"), (5016, '1/0"'), (5048, '1-3/4"'), (0, "0 mm")]:
        with pytest.raises(ValueError):
            check_size(str(code), name)


def test_wrong_map_and_reverse_only_edge_fail_closed():
    from xml.etree import ElementTree as ET
    from valve_profile import check_map

    profile = engineering.VALVE_PROFILE
    contents = """<Container SoftwareVersion="10.00.36.0023" SchemaVersion="07.01.00.00">
    <SPMapClassDef><IObject UID="a" Name="PipingComp"/></SPMapClassDef>
    <SPMapPropertyDef><IObject UID="b" Name="PipingCompType"/></SPMapPropertyDef>
    <Rel><IRel UID1="a" UID2="PIDPipingComponent" DefUID="MapClassToClass"/></Rel>
    <Rel><IRel UID1="a" UID2="b" DefUID="MapClassMapProperties"/></Rel>
    <Rel><IRel UID1="PipModelCode" UID2="b" DefUID="PropertyToMapProperty"/></Rel></Container>"""
    tree = ET.fromstring(contents)
    with pytest.raises(ValueError, match="PipModelCode"):
        check_map(tree, profile)
    tree.set("SoftwareVersion", "wrong")
    with pytest.raises(ValueError, match="version"):
        check_map(tree, profile)


def test_valve_preview_does_not_edit_or_silently_rebind_legacy_catalogue():
    from copy import deepcopy
    path, props, index = valve("Gate", 2, 18)
    entry = dict(path=path, id=engineering.identity(engineering.STANDARD, path),
                 type_code="VALVE", role="element", sha256="one", view_sha256="first")
    old = dict(schema="autopid.library.v1", standard_id=engineering.STANDARD,
               archive=engineering.ARCHIVE, entries=[entry])
    before = deepcopy(old)
    updated = deepcopy(old)
    row = updated["entries"][0]
    row["type_code"], row["valve"] = engineering.component_type(path, props, index)
    assert engineering.changed_valve_entries(old, updated) == [path]
    assert engineering.changed_valve_entries(updated, updated) == []
    assert old == before
    updated["entries"].append(deepcopy(row))
    with pytest.raises(ValueError):
        engineering.changed_valve_entries(old, updated)
    with pytest.raises(ValueError):
        engineering.changed_valve_entries(old, dict(old, standard_id="wrong"))
