"""Synthetic regression cases for the profile-scoped owner XML checks."""

from collections import Counter
import copy
import xml.etree.ElementTree as ET

import pytest

import owner_delta_check as check
import owner_schema_check as schema


def test_profiles_are_explicit_and_plant_bound():
    for name in ("spf-owner-v1", "spf-owner-v2"):
        schema.check_profile({"profile": name, "plant": "P01"})
    for name, plant in (
        ("spf-owner-v3", "P01"),
        ("spf-owner-v2", "P02"),
        (None, "P01"),
    ):
        with pytest.raises(ValueError):
            schema.check_profile({"profile": name, "plant": plant})


def test_profile_trace_is_explicit():
    v1 = {
        "profile": "spf-owner-v1",
        "schema_version": "04.02.17.01",
        "ready_for_external_submission": False,
    }
    v2 = dict(v1, profile="spf-owner-v2", file_identity="synthetic_aaad")
    for info in (v1, v2):
        check._check_profile(info, info["profile"])
    for trace, requested in (
        (v2, v1["profile"]),
        (v1, v2["profile"]),
        (dict(v1, file_identity="synthetic_aaad"), v1["profile"]),
        (dict(v2, file_identity="vendor"), v2["profile"]),
        (dict(v2, ready_for_external_submission=True), v2["profile"]),
        (dict(v2, schema_version="04.02.10.02"), v2["profile"]),
        (dict(v2, profile="unknown"), "unknown"),
    ):
        with pytest.raises(ValueError):
            check._check_profile(trace, requested)


def make_meta():
    root = ET.fromstring("""<Container DocUID="D">
      <DocumentVersion><IObject UID="V"/><IDocumentVersion DocVersionDate=""/></DocumentVersion>
      <DocumentRevision><IObject UID="R"/></DocumentRevision>
      <Rel><IObject UID="VD"/><IRel UID1="D" UID2="V" DefUID="VersionedDoc"/></Rel>
      <Rel><IObject UID="RD"/><IRel UID1="R" UID2="D" DefUID="RevisedDocument"/></Rel>
      <File><IObject UID="0123456789ABCDEF0123456789ABCDEF"/><IFile FilePath=""/></File>
      <Rel><IObject UID="ABCDEF0123456789ABCDEF0123456789"/><IRel
       UID1="0123456789ABCDEF0123456789ABCDEF" UID2="V" DefUID="FileComposition"/></Rel>
    </Container>""")
    out = copy.deepcopy(root)
    out.find("File/IObject").set("UID", "AAAD01234567-89AB-CDEF-0123456789ABCDEF")
    out[-1].find("IRel").set("UID1", out.find("File/IObject").get("UID"))
    out[-1].find("IObject").set("UID", "AAADABCDEF01-2345-6789-ABCDEF0123456789")
    return root, out


def test_meta_preserves_every_other_value_and_rejects_reuse():
    base, out = make_meta()
    seen = set()
    check._check_meta(base, out, "spf-owner-v2", seen)
    assert len(seen) == 2
    with pytest.raises(ValueError):
        check._check_meta(*make_meta(), "spf-owner-v2", seen)
    with pytest.raises(ValueError):
        check._check_meta(*make_meta(), "spf-owner-v1", set())
    check._check_meta(base, copy.deepcopy(base), "spf-owner-v1", set())


@pytest.mark.parametrize(
    "path,key,value",
    [
        ("File/IObject", "UID", "AAAD01234567-89AB-CDEF-0123456789ABCDE0"),
        ("File/IFile", "FilePath", "unexpected"),
        ("DocumentVersion/IDocumentVersion", "DocVersionDate", "2020"),
        ("DocumentRevision/IObject", "UID", "revision"),
        (".//IRel[@DefUID='FileComposition']", "UID1", "V"),
        (".//IRel[@DefUID='FileComposition']", "UID2", "D"),
        (".//IRel[@DefUID='VersionedDoc']", "UID1", "wrong"),
        ("Rel[last()]/IObject", "UID", "AAADABCDEF01-2345-6789-ABCDEF0123456780"),
    ],
)
def test_meta_rejects_changed_identity_or_content(path, key, value):
    base, out = make_meta()
    out.find(path).set(key, value)
    with pytest.raises(ValueError):
        check._check_meta(base, out, "spf-owner-v2", set())


def test_name_restore_cannot_overwrite_or_contradict_owner():
    before = ET.fromstring(
        '<PIDPipingConnector><IObject UID="C"/></PIDPipingConnector>'
    )
    after = copy.deepcopy(before)
    after[0].set("Name", "from dump")
    for prior, owner, value in [
        (after, after, "from dump"),
        (before, before, "from dump"),
        (before, after, "wrong"),
        (before, None, "from dump"),
    ]:
        with pytest.raises(ValueError):
            check._apply_name(copy.deepcopy(prior), after, owner, value)
    check._apply_name(before, after, after, "from dump")
    assert check._fields(before) == check._fields(after)


def test_equipment_checks_empty_delta_variant_order_and_properties():
    before = ET.fromstring("""<PIDHeatTransferEquipment><IObject UID="E"/>
        <IEquipment EqType1="@EE790" EqType2="@EE797"/><IPBSItem/></PIDHeatTransferEquipment>""")
    after = copy.deepcopy(before)
    ET.SubElement(after, "IBoiler")
    ET.SubElement(after, "IBoilerOcc")
    assert check._check_equipment(before, after, after, "Boiler") == 2
    changed = copy.deepcopy(after)
    changed[-1].set("Extra", "1")
    reordered = copy.deepcopy(after)
    reordered.append(reordered[0])
    del reordered[0]
    wrong = copy.deepcopy(after)
    wrong[1].set("EqType1", "unexpected")
    for current, owner, variant in [
        (after, after, "Driver"),
        (after, before, "Boiler"),
        (after, reordered, "Boiler"),
        (changed, changed, "Boiler"),
        (wrong, wrong, "Boiler"),
        (after, None, "Boiler"),
        (before, before, "Boiler"),
    ]:
        with pytest.raises(ValueError):
            check._check_equipment(before, current, owner, variant)


def test_duplicate_or_v1_extra_changes_rejected():
    row = {"uid": "A", "after": "x", "rule": "restored_name"}
    assert check._v2_edits([row], "spf-owner-v2") == {"A": row}
    for records, profile in (([row, row], "spf-owner-v2"), ([row], "spf-owner-v1")):
        with pytest.raises(ValueError):
            check._v2_edits(records, profile)


def test_membership_requires_ordered_owner_pair_and_exact_trace():
    eq = ET.Element("PIDMechanicalEquipment")
    objs = {"A": eq, "B": eq, "I": ET.Element("PIDInstrument")}
    key = ("EquipmentOcc_EquipmentOcc", "A", "B", "E2E-A-B", None)
    links = Counter({key: 1})
    trace = {"rule": "equipment_part_of", "child": "A", "parent": "B"}
    check._check_links(links, objs, links, [trace], "spf-owner-v2")
    for delta, owner, rows, mode in [
        (links, links, [trace], "spf-owner-v1"),
        (links, links, [], "spf-owner-v2"),
        (links, links, [trace, trace], "spf-owner-v2"),
        (links, Counter(), [trace], "spf-owner-v2"),
        (links, links, [dict(trace, child="B", parent="A")], "spf-owner-v2"),
        (links, links, [dict(trace, parent="I")], "spf-owner-v2"),
        (Counter({key: 2}), links, [trace], "spf-owner-v2"),
    ]:
        with pytest.raises(ValueError):
            check._check_links(delta, objs, owner, rows, mode)


def test_restored_placements_require_matching_graphic_model_and_ports():
    objects = {
        uid: ET.Element(tag)
        for uid, tag in (
            ("d", "PIDDrawing"),
            ("m", "PIDInstrument"),
            ("rep", "PIDRepresentation"),
            ("p", "PIDSignalPort"),
        )
    }
    for uid, obj in objects.items():
        ET.SubElement(obj, "IObject", UID=uid)
    links = Counter(
        {
            ("DrawingItems", "rep", "m", "DRI-rep-m", None): 1,
            ("DwgRepresentationComposition", "d", "rep", "DRC-d-rep", None): 1,
            ("SignalPortComposition", "p", "m", "SPC-p-m", None): 1,
        }
    )
    rows = [{"rule": "stored_placement", "uid": "m", "representation": "rep"}]
    ids = {"m", "rep", "p"}

    def run(rels, ref, trace, profile="spf-owner-v2"):
        return check._check_placements(
            ids, objects, ref, rels, links, trace, profile, Counter()
        )

    assert run(links, objects, rows) == links
    with pytest.raises(ValueError):
        run(links, objects, rows, "spf-owner-v1")
    for key in links:
        with pytest.raises(ValueError):
            run(links - Counter({key: 1}), objects, rows)
    for trace in ([], rows + rows):
        with pytest.raises(ValueError):
            run(links, objects, trace)
    for uid in ids:
        ref = copy.deepcopy(objects)
        ref[uid][0].set("Name", "wrong")
        with pytest.raises(ValueError):
            run(links, ref, rows)


@pytest.mark.parametrize("new_name", ["registered", None])
def test_register_change_is_limited_to_a_derived_name(new_name):
    base = ET.fromstring(
        '<PIDInstrument><IObject UID="I" Name="TT-1"/><INamedInstrument MeasuredVariable="TT" InstrTagSequenceNo="1"/></PIDInstrument>'
    )
    after = copy.deepcopy(base)
    if new_name is None:
        after[0].attrib.pop("Name")
    else:
        after[0].set("Name", new_name)
    trace = {
        "rule": "engineering_field",
        "uid": "I",
        "source": "T_PLANTITEM.ITEMTAG",
        "field": "Name",
        "interface": "IObject",
        "before": "TT-1",
        "after": new_name,
    }
    for rows, current, profile in (
        ([trace, trace], after, "spf-owner-v2"),
        ([trace], after, "spf-owner-v1"),
        ([dict(trace, source="T_MODELITEM.DESCRIPTION")], after, "spf-owner-v2"),
        ([dict(trace, before="wrong")], after, "spf-owner-v2"),
        ([trace], base, "spf-owner-v2"),
    ):
        with pytest.raises(ValueError):
            check._engineering_fields(
                rows, {"I": copy.deepcopy(base)}, {"I": current}, {"I": after}, profile
            )
    check._engineering_fields(
        [trace], {"I": base}, {"I": after}, {"I": after}, "spf-owner-v2"
    )
    assert check._fields(base) == check._fields(after)


def test_missing_run_representation_is_checked_against_source_relationships():
    objects = {
        uid: ET.Element(tag)
        for uid, tag in (
            ("d", "PIDDrawing"),
            ("run", "PIDPipingConnector"),
            ("rep", "PIDRepresentation"),
        )
    }
    links = Counter(
        {
            ("DrawingItems", "rep", "run", "DRI-rep-run", None): 1,
            ("DwgRepresentationComposition", "d", "rep", "DRC-d-rep", None): 1,
        }
    )
    row = {"uid": "run", "representation": "rep", "rule": "stored_placement"}
    counts = Counter()
    assert (
        check._check_placements(
            {"rep"}, objects, objects, links, links, [row], "spf-owner-v2", counts
        )
        == links
    )
    assert counts["restored_connector_representations"] == 1
    with pytest.raises(ValueError):
        check._check_placements(
            {"rep"},
            objects,
            objects,
            links,
            links,
            [row, row],
            "spf-owner-v2",
            Counter(),
        )
