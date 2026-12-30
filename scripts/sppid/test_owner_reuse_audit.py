"""B-line status-pair checks for the #271 editing and re-export contract."""

import copy
import json
from xml.etree import ElementTree as ET

import owner_reuse_audit as audit
import owner_review_batch as batch
import pytest

FIELDS = ("ConstructionStatus", "ConstructionStatus2")
NEW = ("@NewConstruction", "@synthetic-new")
USED = ("@ExistingConstruction", "@synthetic-existing")


def template(key, pair):
    return {
        "variant_id": key,
        "class": "PIDPipingComponent",
        "codelist_values": {
            "IPBSItem." + k: v for k, v in zip(FIELDS, pair, strict=True)
        },
    }


def catalog():
    return [template("new", NEW), template("old", USED)]


def test_no_borrowed_companions_or_last_wins():
    assert audit.status_map(catalog()) == {"new": NEW, "old": USED}
    for bad in (
        ("new", USED),
        ("ambiguous", (NEW[0], USED[1])),
        ("bad", (USED[0], "")),
        ("other", (USED[0], "@other")),
    ):
        with pytest.raises(ValueError):
            audit.status_map([*catalog(), template(*bad)])


@pytest.mark.parametrize(
    "state", [True, False, None, "true", "false", "TRUE", "1", " true ", 1, 0, {}, []]
)
def test_only_typed_true_can_override_new(state):
    expected, status = audit.expected_pair(
        audit.status_map(catalog()), "new", {"_source_reused": state}
    )
    assert expected == (USED if state is True else NEW)
    assert status == (
        "reuse" if state is True else "false" if state is False else "invalid"
    )


def test_absence_false_and_invalid_do_not_reset_an_existing_template():
    for attrs in ({}, {"_source_reused": False}, {"_source_reused": "true"}):
        assert audit.expected_pair(audit.status_map(catalog()), "old", attrs)[0] == USED
    assert audit.expected_pair(audit.status_map(catalog()), "new", {}) == (
        NEW,
        "absent",
    )


def test_missing_catalogue_fields_and_unknown_variants_are_not_default_new():
    rows = catalog()
    del rows[1]["codelist_values"]["IPBSItem.ConstructionStatus2"]
    with pytest.raises(ValueError):
        audit.status_map(rows)
    with pytest.raises(ValueError):
        audit.expected_pair(audit.status_map(catalog()), "unknown", {})


def data(pair=NEW):
    root = ET.Element("Container", DocUID="doc")
    doc = ET.SubElement(root, "PIDDrawing")
    ET.SubElement(doc, "IObject", UID="doc")
    valve = ET.SubElement(root, "PIDPipingComponent")
    ET.SubElement(valve, "IObject", UID="model", Name="V001B")
    ET.SubElement(valve, "IPBSItem", dict(zip(FIELDS, pair, strict=True)))
    ET.SubElement(valve, "IPipingComponent", PipModelCode="")
    ET.SubElement(valve, "IPipeCrossSectionItem", NominalDiameter="50 mm")
    rep = ET.SubElement(root, "PIDRepresentation")
    ET.SubElement(rep, "IObject", UID="rep")
    ET.SubElement(rep, "IDrawingRepresentation", GraphicOID="91")
    for kind, left, right in (
        ("DwgRepresentationComposition", "doc", "rep"),
        ("DrawingItems", "rep", "model"),
    ):
        rel = ET.SubElement(root, "Rel")
        ET.SubElement(rel, "IObject", UID="key-" + kind)
        ET.SubElement(rel, "IRel", DefUID=kind, UID1=left, UID2=right)
    return root


def source(**kw):
    row = {
        "uid": "model",
        "tag": "V001B",
        "variant": "new",
        "bindings": ((91, "rep"),),
        "model_code": "",
        "diameter": "50 mm",
        "properties": {},
    }
    row.update(kw)
    return audit.Source(**row)


def compare(a, b, expected=None):
    return audit.compare_formats(
        a, b, "doc", [expected or source()], audit.status_map(catalog())
    )


@pytest.mark.parametrize("state", [True, False, "true", "TRUE", "false", "0", 1, None])
def test_source_marker_can_only_be_confirmed_by_a_typed_boolean(state):
    row = source(properties={"_source_reused": state})
    document = data(USED if state is True else NEW)
    report = compare(document, copy.deepcopy(document), row)
    assert report["review"] == int(type(state) is not bool)
    assert report["existing"] == int(state is True)
    assert not report["delivery_approved"]
    assert "V001" not in json.dumps(report)
    with pytest.raises(ValueError, match="status_mismatch"):
        compare(document, data(NEW if state is True else USED), row)


def test_absence_keeps_template_and_valid_override_is_not_a_mismatch():
    assert compare(data(), data())["markers"] == {"absent": 1}
    assert (
        compare(data(USED), data(USED), source(properties={"_source_reused": True}))[
            "overrides"
        ]
        == 1
    )
    assert compare(data(USED), data(USED), source(variant="old"))["overrides"] == 0
    with pytest.raises(ValueError, match="status_mismatch"):
        compare(data(USED), data(USED))


@pytest.mark.parametrize("key", FIELDS)
@pytest.mark.parametrize("bad", [None, "", " ", "true", "@unrecognized", "inverted"])
def test_missing_empty_wrong_or_crossed_member_fails_even_in_both_formats(key, bad):
    x = data()
    pair = x.find("PIDPipingComponent/IPBSItem")
    if bad is None:
        del pair.attrib[key]
    else:
        pair.set(key, USED[FIELDS.index(key)] if bad == "inverted" else bad)
    with pytest.raises(ValueError, match="status_mismatch"):
        compare(x, copy.deepcopy(x))


@pytest.mark.parametrize(
    "case", ["missing", "duplicate", "missing_both", "wrong_host", "missing_class"]
)
def test_invalid_status_host_must_not_disappear_from_denominator(case):
    x = data()
    item = x.find("PIDPipingComponent")
    status = item.find("IPBSItem")
    if case == "duplicate":
        item.append(copy.deepcopy(status))
    elif case == "missing_both":
        status.clear()
    elif case == "missing_class":
        item.tag = "PIDInstrument"
    else:
        item.remove(status)
        if case == "wrong_host":
            x.find("PIDDrawing").append(status)
    with pytest.raises(ValueError):
        compare(x, x)


@pytest.mark.parametrize(
    "case",
    [
        "document",
        "model",
        "representation",
        "graphic",
        "suffix",
        "missing_model_code",
        "blank_diameter",
        "duplicated",
        "missing_link",
        "extra_binding",
        "wrong_owner",
    ],
)
def test_cross_format_cannot_be_reconciled_by_name(case):
    x = data()
    obj = x.find("PIDPipingComponent")
    if case == "document":
        x.set("DocUID", "elsewhere")
    elif case == "model":
        obj.find("IObject").set("UID", "new_model")
        x.find("Rel/IRel[@DefUID='DrawingItems']").set("UID2", "new_model")
    elif case == "representation":
        for e in x.iter():
            for k, v in e.attrib.items():
                if v == "rep":
                    e.set(k, "new_rep")
    elif case == "graphic":
        x.find("PIDRepresentation/IDrawingRepresentation").set("GraphicOID", "92")
    elif case == "suffix":
        obj.find("IObject").set("Name", "V001")
    elif case == "missing_model_code":
        del obj.find("IPipingComponent").attrib["PipModelCode"]
    elif case == "blank_diameter":
        obj.find("IPipeCrossSectionItem").set("NominalDiameter", "")
    elif case == "duplicated":
        x.append(copy.deepcopy(obj))
    elif case == "missing_link":
        x.remove(x.find("Rel/IRel[@DefUID='DrawingItems']/.."))
    elif case == "extra_binding":
        x.append(copy.deepcopy(x.find("Rel")))
    else:
        x.find("Rel/IRel[@DefUID='DwgRepresentationComposition']").set("UID1", "other")
    with pytest.raises(ValueError):
        compare(data(), x)


def test_missing_diameter_is_distinct_from_explicit_clear():
    x = data()
    del x.find("PIDPipingComponent/IPipeCrossSectionItem").attrib["NominalDiameter"]
    y = copy.deepcopy(x)
    y.find("PIDPipingComponent/IPipeCrossSectionItem").set("NominalDiameter", "")
    assert compare(x, x, source(diameter=None))["instances"] == 1
    assert compare(y, y, source(diameter=""))["instances"] == 1
    with pytest.raises(ValueError):
        compare(x, y, source(diameter=None))


def test_duplicate_or_empty_witness_is_not_a_complete_batch():
    for rows in ([], [source(), source()]):
        with pytest.raises(ValueError):
            audit.compare_formats(
                data(), data(), "doc", rows, audit.status_map(catalog())
            )


@pytest.mark.parametrize("bad", ["true", 1, False, None, {}, []])
def test_typed_edit_preserves_raw_fields_even_when_display_text_agrees(bad):
    original = {"_source_reused": True, "grade": "A", "type": 10001, "nested": [False]}
    edited = {**original, "grade": "B"}
    audit.check_edit(original, edited, "grade", "B")
    with pytest.raises(ValueError, match="changed_properties"):
        audit.check_edit(original, {**edited, "_source_reused": bad}, "grade", "B")
    with pytest.raises(ValueError, match="changed_properties"):
        audit.check_edit(original, {**edited, "nested": [0]}, "grade", "B")


def test_missing_or_explicit_false_cannot_replace_each_other():
    with pytest.raises(ValueError, match="changed_properties"):
        audit.check_edit({}, {"grade": "B", "_source_reused": False}, "grade", "B")


def test_undeclared_valve_does_not_pass_as_a_second_format():
    root = data()
    extra = copy.deepcopy(root.find("PIDPipingComponent"))
    extra.find("IObject").set("UID", "other")
    root.append(extra)
    with pytest.raises(ValueError, match="component_inventory"):
        compare(data(), root)


@pytest.mark.parametrize("field", ["_source_reused", "", None])
def test_edit_does_not_authorize_overwriting_marker(field):
    with pytest.raises((TypeError, ValueError)):
        audit.check_edit({"_source_reused": True}, {field: "true"}, field, "true")


def test_missing_nominal_interface_and_absent_diameter_are_different():
    x = data()
    valve = x.find("PIDPipingComponent")
    valve.remove(valve.find("IPipeCrossSectionItem"))
    with pytest.raises(ValueError):
        compare(x, x, source(diameter=None))


def test_exact_model_and_same_name_witnesses_are_distinct():
    x = data()
    second = data(USED)
    for child in second:
        if child.tag == "PIDDrawing":
            continue
        for e in child.iter():
            for k, v in e.attrib.items():
                if k in ("UID", "UID1", "UID2") and v != "doc":
                    e.set(k, v + "2")
                if k == "GraphicOID":
                    e.set(k, "92")
        x.append(child)
    sources = [
        source(),
        source(
            uid="model2", bindings=((92, "rep2"),), properties={"_source_reused": True}
        ),
    ]
    assert (
        audit.compare_formats(x, x, "doc", sources, audit.status_map(catalog()))[
            "existing"
        ]
        == 1
    )
    a, b = x.findall("PIDPipingComponent/IPBSItem")
    a.attrib, b.attrib = b.attrib, a.attrib
    with pytest.raises(ValueError, match="status_mismatch"):
        audit.compare_formats(x, x, "doc", sources, audit.status_map(catalog()))


@pytest.mark.parametrize(
    "kind", ["missing", "blank", "bad_model", "wrong_props", "bool_oid"]
)
def test_incomplete_source_is_rejected_even_if_outputs_agree(kind):
    a = data()
    record = source()
    if kind == "missing":
        del a.find("PIDPipingComponent/IObject").attrib["Name"]
        record = source(tag=None)
    elif kind == "blank":
        a.find("PIDPipingComponent/IObject").set("Name", " ")
        record = source(tag=" ")
    elif kind == "bad_model":
        del a.find("PIDPipingComponent/IPipingComponent").attrib["PipModelCode"]
        record = source(model_code=None)
    elif kind == "wrong_props":
        record = source(properties=None)
    else:
        a.find("PIDRepresentation/IDrawingRepresentation").set("GraphicOID", "1")
        record = source(bindings=((True, "rep"),))
    with pytest.raises(ValueError):
        compare(a, a, record)


def test_valid_looking_strings_are_still_invalid_flags():
    for text in ("true", "True", " 1 ", "@ExistingConstruction", "利旧"):
        props = {"_source_reused": text}
        result = compare(data(), data(), source(properties=props))
        assert result["markers"] == {"invalid": 1} and result["review"] == 1
        with pytest.raises(ValueError, match="status_mismatch"):
            compare(data(USED), data(USED), source(properties=props))


def test_default_and_existing_pairs_from_locked_product_catalogue():
    pairs, defaults = audit.locked_templates()
    assert len(pairs) == 78 and len(set(pairs.values())) == 2
    assert set(defaults) == {"VALVE_GATE", "VALVE_GLOBE", "VALVE_BALL"}
    for kind, existing in (
        ("VALVE_GATE", "46"),
        ("VALVE_GLOBE", "34"),
        ("VALVE_BALL", "14"),
    ):
        code = defaults[kind]
        assert pairs[code][0] == audit.NEW
        assert (
            audit.expected_pair(pairs, code, {"_source_reused": True})[0]
            == pairs["PIDPipingComponent#" + existing]
        )


@pytest.mark.parametrize(
    "bad", ["both", "flip", "missing", "string", "false", "inverted"]
)
def test_comparing_the_two_formats_alone_cannot_confirm_the_pair(bad):
    row = source(properties={"_source_reused": True})
    a = data(USED)
    if bad == "both":
        a = data(NEW)
    elif bad == "flip":
        a = data(tuple(reversed(USED)))
    elif bad == "missing":
        del a.find("PIDPipingComponent/IPBSItem").attrib["ConstructionStatus2"]
    elif bad == "string":
        a = data(("true", USED[1]))
    elif bad == "false":
        a = data((USED[0], "false"))
    else:
        a = data((USED[0], NEW[1]))
    with pytest.raises(ValueError):
        compare(a, copy.deepcopy(a), row)


def test_both_formats_with_an_unknown_source_must_stay_unconfirmed():
    a = data()
    result = compare(a, a, source(properties=audit.UNAVAILABLE))
    assert result["markers"] == {"unavailable": 1}
    assert result["review"] == 1 and not result["delivery_approved"]
    assert (
        compare(data(USED), data(USED), source(properties=audit.UNAVAILABLE))[
            "existing"
        ]
        == 1
    )
    with pytest.raises(ValueError, match="status_mismatch"):
        compare(data(USED), a, source(properties=audit.UNAVAILABLE))
    with pytest.raises(ValueError, match="status_mismatch"):
        compare(
            data((NEW[0], USED[1])),
            data((NEW[0], USED[1])),
            source(properties=audit.UNAVAILABLE),
        )


@pytest.mark.parametrize(
    "change", ["false", "empty", "missing", "nontext", "old_value"]
)
def test_phase_marker_drift_is_detected_independently_of_xml(change):
    props = {
        "_source_reused": True,
        "grade": "A",
        "connection": 10001,
        "__overrides": ["diameter"],
    }
    after = {**props, "grade": "B"}
    if change == "missing":
        del after["_source_reused"]
    elif change == "old_value":
        after["grade"] = "A"
    else:
        after["_source_reused"] = {"false": False, "empty": "", "nontext": 1}[change]
    with pytest.raises(ValueError, match="changed_properties"):
        audit.check_edit(props, after, "grade", "B")


@pytest.mark.parametrize(
    "bad", ["@", "@@", "@new code", "@ new", "@old\ntext", "@NewConstruction"]
)
def test_invalid_companion_shape_must_not_enter_the_lookup(bad):
    with pytest.raises(ValueError):
        audit.status_map([template("new", (NEW[0], bad)), template("old", USED)])


def test_malformed_extra_representation_record_does_not_disappear():
    x = data()
    duplicate = copy.deepcopy(x.find("PIDRepresentation/IDrawingRepresentation"))
    x.find("PIDRepresentation").append(duplicate)
    with pytest.raises(ValueError):
        compare(x, x)


def test_foreign_field_cannot_hide_a_missing_status_member():
    x = data()
    item = x.find("PIDPipingComponent")
    del item.find("IPBSItem").attrib["ConstructionStatus2"]
    item.find("IPipingComponent").set("ConstructionStatus2", NEW[1])
    with pytest.raises(ValueError, match="status_mismatch"):
        compare(x, x)


def test_same_extra_component_in_both_outputs_needs_an_explicit_scope():
    x = data()
    extra = copy.deepcopy(x.find("PIDPipingComponent"))
    extra.find("IObject").set("UID", "outside")
    x.append(extra)
    with pytest.raises(ValueError, match="component_inventory"):
        compare(x, x)
    pairs = audit.status_map(catalog())
    result = audit.compare_formats(
        x, x, "doc", [source()], pairs, other_components={"outside"}
    )
    assert result["instances"] == result["unreviewed_components"] == 1
    for bad in ({"model", "outside"}, {"outside", "ghost"}):
        with pytest.raises(ValueError, match="component_inventory"):
            audit.compare_formats(x, x, "doc", [source()], pairs, other_components=bad)


@pytest.mark.parametrize("field", ["uid", "rep", "document"])
def test_whitespace_identity_is_invalid_even_with_matching_records(field):
    x = data()
    row = source()
    doc = "doc"
    if field == "document":
        doc = " "
        x.set("DocUID", doc)
        x.find("PIDDrawing/IObject").set("UID", doc)
        x.find("Rel/IRel[@DefUID='DwgRepresentationComposition']").set("UID1", doc)
    elif field == "uid":
        x.find("PIDPipingComponent/IObject").set("UID", " ")
        x.find("Rel/IRel[@DefUID='DrawingItems']").set("UID2", " ")
        row = source(uid=" ")
    else:
        x.find("PIDRepresentation/IObject").set("UID", " ")
        x.find("Rel/IRel[@DefUID='DrawingItems']").set("UID1", " ")
        x.find("Rel/IRel[@DefUID='DwgRepresentationComposition']").set("UID2", " ")
        row = source(bindings=((91, " "),))
    with pytest.raises(ValueError):
        audit.compare_formats(x, x, doc, [row], audit.status_map(catalog()))


def test_original_variant_is_independent_of_both_format_projections():
    with pytest.raises(ValueError, match="source_variant"):
        compare(data(), data(), source(properties={"_variant_id": "old"}))


def snapshots(record, pair):
    """Synthetic author JSON and XML, with two wire encodings and no CAD I/O."""
    rows = []
    for phase, grade in (("before", "A"), ("edit", "B"), ("undo", "A"), ("redo", "B")):
        for fmt in ("dwg", "dxf"):
            attrs = {**record.properties, "管道等级": grade}
            serialized = json.dumps(
                attrs, ensure_ascii=fmt == "dwg", sort_keys=fmt == "dxf"
            )
            props = json.loads(serialized.encode("utf-8"))
            doc = data(pair)
            size = doc.find("PIDPipingComponent/IPipeCrossSectionItem")
            if record.diameter is None:
                del size.attrib["NominalDiameter"]
            else:
                size.set("NominalDiameter", record.diameter)
            raw = ET.tostring(doc, encoding="utf-8", short_empty_elements=fmt == "dwg")
            rows.append((phase, fmt, props, ET.fromstring(raw)))
    return rows


def cycle(record, rows, pairs=None):
    return audit.compare_grade_cycle(
        "doc", record, pairs or audit.status_map(catalog()), rows, "B"
    )


@pytest.mark.parametrize(
    "family,number", [("VALVE_GATE", "46"), ("VALVE_GLOBE", "34"), ("VALVE_BALL", "14")]
)
@pytest.mark.parametrize(
    "supplied,marker",
    [
        ({"_source_reused": True}, "reuse"),
        ({"_source_reused": False}, "false"),
        ({"_source_reused": "true"}, "invalid"),
        ({}, "absent"),
    ],
)
def test_locked_three_family_four_phase_matrix(family, number, supplied, marker):
    pairs, defaults = audit.locked_templates()
    base = defaults[family]
    expected = (
        pairs["PIDPipingComponent#" + number] if marker == "reuse" else pairs[base]
    )
    props = {
        **supplied,
        "_sppid_class": "PIDPipingComponent",
        "_variant_id": base,
        "_valve_kind": family,
        "ConnectionType": 10001,
        "_legacy_valve_faces": False,
        "__overrides": ["公称直径"],
        "公称直径": "50 mm",
        "管道等级": "A",
    }
    record = source(variant=base, properties=props)
    result = cycle(record, snapshots(record, expected), pairs)
    assert result["projections"] == 8 and result["instances"] == 1
    assert result["markers"] == {marker: 1}
    assert result["existing"] == int(marker == "reuse")
    assert result["review"] == int(marker == "invalid")
    assert not result["delivery_approved"]


@pytest.mark.parametrize("diameter", ["50 mm", None, ""])
def test_gate_manual_missing_and_cleared_diameter_across_all_stages(diameter):
    pairs, defaults = audit.locked_templates()
    props = {
        "管道等级": "A",
        "_source_reused": True,
        "_variant_id": defaults["VALVE_GATE"],
    }
    if diameter is not None:
        props.update({"公称直径": diameter, "__overrides": ["公称直径"]})
    if diameter == "":
        props["_nominal_diameter"] = "50 mm"
    record = source(variant=props["_variant_id"], properties=props, diameter=diameter)
    rows = snapshots(record, pairs["PIDPipingComponent#46"])
    assert cycle(record, rows, pairs)["projections"] == 8
    for _, _, _, doc in rows:
        fields = doc.find("PIDPipingComponent/IPipeCrossSectionItem")
        if diameter == "":
            del fields.attrib["NominalDiameter"]
        else:
            fields.set("NominalDiameter", "")
    with pytest.raises(ValueError, match="valve_properties"):
        cycle(record, rows, pairs)


@pytest.mark.parametrize("phase", ["before", "edit", "undo", "redo"])
@pytest.mark.parametrize(
    "drift", ["type", "pair", "both", "override", "grade", "absent", "one_format"]
)
def test_rejected_even_when_both_reexports_repeat_a_bad_stage(phase, drift):
    record = source(
        properties={"管道等级": "A", "_source_reused": True, "__overrides": []}
    )
    rows = snapshots(record, USED)
    for stage, fmt, props, doc in rows:
        if stage != phase or (drift == "one_format" and fmt == "dwg"):
            continue
        if drift in ("type", "both", "one_format"):
            props["_source_reused"] = "true"
        if drift in ("pair", "both"):
            doc.find("PIDPipingComponent/IPBSItem").attrib.update(
                zip(FIELDS, NEW, strict=True)
            )
        if drift == "override":
            props["__overrides"].append("管道等级")
        if drift == "grade":
            props["管道等级"] = "wrong"
        if drift == "absent":
            del props["_source_reused"]
    with pytest.raises(ValueError, match="changed_properties|status_mismatch"):
        cycle(record, rows)


@pytest.mark.parametrize(
    "change", ["missing", "duplicate", "unknown", "extra", "unknown_fmt"]
)
def test_cycle_needs_exactly_one_of_each_phase_and_format(change):
    record = source(properties={"管道等级": "A"})
    rows = snapshots(record, NEW)
    if change == "missing":
        rows.pop()
    elif change == "duplicate":
        rows[0] = rows[1]
    elif change == "extra":
        rows.append(rows[-1])
    elif change == "unknown_fmt":
        rows[0] = ("before", "xml", *rows[0][2:])
    else:
        rows[0] = ("other", *rows[0][1:])
    with pytest.raises(ValueError, match="cycle_inventory"):
        cycle(record, rows)


@pytest.mark.parametrize(
    "props", [audit.UNAVAILABLE, {}, {"管道等级": False}, {"管道等级": "B"}]
)
def test_cycle_cannot_infer_an_edit_without_a_distinct_original_grade(props):
    with pytest.raises(ValueError, match="grade_source"):
        cycle(source(properties=props), [])


@pytest.mark.parametrize("bad_class", ["PIDInstrument", "", None])
def test_mismatched_declared_author_class_cannot_confirm_a_valve(bad_class):
    row = source(properties={"_sppid_class": bad_class, "_source_reused": True})
    with pytest.raises(ValueError, match="source_class"):
        compare(data(USED), data(USED), row)


def test_all_representations_of_one_valve_must_survive_the_cycle():
    original = source(
        properties={"管道等级": "A", "_source_reused": True},
        bindings=((91, "rep"), (92, "other")),
    )
    rows = snapshots(original, USED)
    for _, _, _, doc in rows:
        for node in doc.findall("PIDRepresentation") + doc.findall("Rel"):
            extra = copy.deepcopy(node)
            extra.find("IObject").set("UID", node.find("IObject").get("UID") + "-extra")
            if node.tag == "PIDRepresentation":
                extra.find("IObject").set("UID", "other")
                extra.find("IDrawingRepresentation").set("GraphicOID", "92")
            else:
                rel = extra.find("IRel")
                rel.set("UID1" if rel.get("UID1") == "rep" else "UID2", "other")
            doc.append(extra)
    result = cycle(original, reversed(rows))
    assert result["instances"] == result["existing"] == 1
    for stage, _, _, doc in rows:
        if stage == "redo":
            doc.findall("PIDRepresentation")[1].find("IDrawingRepresentation").set(
                "GraphicOID", "93"
            )
    with pytest.raises(ValueError, match="valve_identity"):
        cycle(original, rows)


def test_old_recognition_cannot_refill_a_cleared_diameter_on_redo():
    record = source(
        properties={
            "管道等级": "A",
            "_source_reused": True,
            "公称直径": "",
            "__overrides": ["公称直径"],
            "_nominal_diameter": "50 mm",
        },
        diameter="",
    )
    rows = snapshots(record, USED)
    for stage, _, _, doc in rows:
        if stage == "redo":
            doc.find("PIDPipingComponent/IPipeCrossSectionItem").set(
                "NominalDiameter", "50 mm"
            )
    with pytest.raises(ValueError, match="valve_properties"):
        cycle(record, rows)


def family_fixture(kind="VALVE_GLOBE", state="reuse", clear=False):
    """Independent inputs for ordinary grade edits and explicit diameter clearing."""
    profile = batch.locked_json(batch.BASE / "assets/pid-valve-types.json")
    (family,) = (f for f in profile["valves"] if f["kind"] == kind)
    variant = family["default_variant"]
    view = family["views"][0]
    attrs = {
        "_sppid_class": "PIDPipingComponent",
        "_variant_id": variant,
        "_valve_kind": kind,
        "_symbol_path": view["path"],
        "ConnectionType": view["connection_type"],
        "管道等级": "A",
        "公称直径": "50 mm",
        "__overrides": ["公称直径"],
    }
    if state != "absent":
        attrs["_source_reused"] = {"false": False, "string": "true"}.get(state, True)
    if clear or state == "cleared":
        attrs["_nominal_diameter"] = "50 mm"
    if state == "cleared":
        attrs["公称直径"] = ""
    if state == "missing":
        del attrs["公称直径"], attrs["__overrides"]
    row = source(variant=variant, diameter=attrs.get("公称直径"), properties=attrs)
    catalog_rows = batch.locked_json(batch.BASE / "assets/pid-class-map.json")[
        "variants"
    ]
    (model,) = (r for r in catalog_rows if r["variant_id"] == variant)
    pairs, _ = audit.locked_templates()
    old = "PIDPipingComponent#" + ("34" if kind == "VALVE_GLOBE" else "14")
    pair = pairs[old if attrs.get("_source_reused") is True else variant]
    records = snapshots(row, pair)
    for phase, _, saved, tree in records:
        piping = tree.find("PIDPipingComponent/IPipingComponent")
        for name, value in model["codelist_values"].items():
            if name.startswith("IPipingComponent."):
                piping.set(name.split(".")[1], value)
        if clear:
            saved["管道等级"] = "A"
            if phase in ("edit", "redo"):
                saved["公称直径"] = ""
                tree.find("PIDPipingComponent/IPipeCrossSectionItem").set(
                    "NominalDiameter", ""
                )
    return row, records


def compare_family(row, records, kind="VALVE_GLOBE", clear=False):
    return audit.compare_family_cycle(
        "doc",
        row,
        kind,
        records,
        field="公称直径" if clear else "管道等级",
        value="" if clear else "B",
    )


@pytest.mark.parametrize("kind", ["VALVE_GLOBE", "VALVE_BALL"])
@pytest.mark.parametrize(
    "state", ["reuse", "false", "absent", "string", "missing", "cleared"]
)
def test_family_grade_cycle(kind, state):
    row, records = family_fixture(kind, state)
    result = compare_family(row, reversed(records), kind)
    assert result["projections"] == 8
    assert result["existing"] == int(state in ("reuse", "missing", "cleared"))
    assert result["review"] == int(state == "string")
    assert result["family"] == kind and result["scope"] == "synthetic_author"
    assert not result["delivery_approved"]


@pytest.mark.parametrize("kind", ["VALVE_GLOBE", "VALVE_BALL"])
def test_family_clear_cycle_preserves_the_original_recognition(kind):
    row, records = family_fixture(kind, clear=True)
    result = compare_family(row, records, kind, clear=True)
    assert result["existing"] == 1 and result["projections"] == 8
    assert row.properties["公称直径"] == row.properties["_nominal_diameter"] == "50 mm"


@pytest.mark.parametrize("phase", ["before", "edit", "undo", "redo"])
@pytest.mark.parametrize(
    "bad", ["other_family", "missing_type", "wrong_level", "missing_code"]
)
def test_both_formats_can_agree_on_the_wrong_family(phase, bad):
    row, records = family_fixture()
    _, swapped = family_fixture("VALVE_BALL")
    alternate = swapped[0][-1].find("PIDPipingComponent/IPipingComponent")
    for stage, _, _, tree in records:
        if stage == phase:
            piping = tree.find("PIDPipingComponent/IPipingComponent")
            if bad == "other_family":
                piping.set(
                    "PipingComponentType3", alternate.get("PipingComponentType3")
                )
            elif bad == "missing_type":
                del piping.attrib["PipingComponentType3"]
            elif bad == "wrong_level":
                piping.set("PipingComponentType1", "unmapped")
            else:
                del piping.attrib["CommoditySpecialtyType"]
    with pytest.raises(ValueError, match="family_fields"):
        compare_family(row, records)


@pytest.mark.parametrize(
    "bad", ["other_kind", "other_view", "type_changed", "no_selector", "wrong_diameter"]
)
def test_corrupt_source_is_not_proof_even_with_matching_saved_records(bad):
    row, records = family_fixture()
    other, _ = family_fixture("VALVE_BALL")
    for props in [row.properties, *(r[2] for r in records)]:
        if bad == "other_kind":
            props["_valve_kind"] = "VALVE_BALL"
        elif bad == "other_view":
            props["_symbol_path"] = other.properties["_symbol_path"]
        elif bad == "type_changed":
            props["ConnectionType"] = str(props["ConnectionType"])
        elif bad == "no_selector":
            props.pop("_variant_id", None)
        else:
            props["公称直径"] = "80 mm"
    with pytest.raises(ValueError, match="family_source"):
        compare_family(row, records)


@pytest.mark.parametrize("bad", ["restore", "omit", "undo", "marker", "lost_override"])
def test_clear_undo_and_redo_require_both_author_and_xml(bad):
    row, records = family_fixture(clear=True)
    for phase, _, saved, tree in records:
        if phase == ("undo" if bad == "undo" else "redo"):
            section = tree.find("PIDPipingComponent/IPipeCrossSectionItem")
            if bad == "omit":
                del section.attrib["NominalDiameter"]
            elif bad == "marker":
                saved["_source_reused"] = "true"
            elif bad == "lost_override":
                del saved["__overrides"]
            else:
                section.set("NominalDiameter", "" if bad == "undo" else "50 mm")
    with pytest.raises(ValueError, match="valve_properties|changed_properties"):
        compare_family(row, records, clear=True)


@pytest.mark.parametrize(
    "field, value", [("公称直径", "80 mm"), ("管道等级", "A"), ("_source_reused", "")]
)
def test_unrelated_edits_cannot_count_as_the_fixture(field, value):
    row, records = family_fixture()
    with pytest.raises(ValueError, match="family_edit"):
        audit.compare_family_cycle(
            "doc", row, "VALVE_GLOBE", records, field=field, value=value
        )
