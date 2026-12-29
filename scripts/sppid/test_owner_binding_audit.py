"""Synthetic document, graphic and model identity cases for #184."""

import copy
import json
import struct
from xml.etree import ElementTree as ET

import owner_binding_audit as audit
import pid_candidate as pc
import pytest
from test_pid_candidate import (
    BODY,
    attributes,
    pack_record,
    psm,
    summary,
    symbol_fixture,
    xml_pair,
)
from test_xml_spec_check import DOC_UID, NOTE_UID, REP_UID

STEM = "SYNTH-001"
OTHER_MODEL = "3A" * 16
OTHER_REP = "4B" * 16
TAG = "AB-001A"


def twin(*, shared=False, tag=TAG):
    """Two distinct placements of the same symbol. Optionally share one model."""
    data, meta = xml_pair()
    root = ET.fromstring(data)
    note = root.find("PIDNote")
    item = note.find("IObject")
    item.set("Name", tag)
    note.clear()
    note.tag = "PIDInlineInstrument"
    note.append(item)
    spec = pc.xml_spec_check.load_spec()["data_classes"][note.tag]
    for key in spec["required_interfaces"]:
        if key != "IObject":
            required = spec["interface_attributes"][key]["required"]
            ET.SubElement(note, key, {attr: "" for attr in required})
    if not shared:
        second = copy.deepcopy(note)
        second.find("IObject").set("UID", OTHER_MODEL)
        root.insert(list(root).index(note) + 1, second)
    rep = root.find("PIDRepresentation")
    second = copy.deepcopy(rep)
    second.find("IObject").set("UID", OTHER_REP)
    second.find("IDrawingRepresentation").set("GraphicOID", "102")
    root.insert(list(root).index(rep) + 1, second)
    target = NOTE_UID if shared else OTHER_MODEL
    for rel in root.findall("Rel"):
        child = copy.deepcopy(rel)
        edge = child.find("IRel")
        if edge.get("DefUID") == "DrawingItems":
            edge.attrib.update(UID1=OTHER_REP, UID2=target)
        else:
            edge.set("UID2", OTHER_REP)
        root.append(child)
    streams = symbol_fixture(BODY)
    placement = bytearray(streams["Sheet6"][14:])
    struct.pack_into("<I", placement, 0, 102)
    streams["Sheet6"] = psm(streams["Sheet6"][8:], pack_record(0xCE, placement))
    streams["Unclustered Dynamic Attributes"] = psm(
        attributes(tag=tag, kind="Instrument"), second_row(model=target, tag=tag)
    )
    return root, ET.fromstring(meta), streams


def second_row(**kw):
    row = bytearray(attributes(oid=102, rep=OTHER_REP, kind="Instrument", **kw))
    struct.pack_into("<I", row, 6, 68)
    return bytes(row)


def xml(node):
    node = copy.deepcopy(node)
    for rel in node.findall("Rel"):
        edge = rel.find("IRel")
        if edge.get("DefUID") in ("DrawingItems", "DwgRepresentationComposition"):
            prefix = "DRI" if edge.get("DefUID") == "DrawingItems" else "DRC"
            rel.find("IObject").set(
                "UID", f"{prefix}-{edge.get('UID1')}-{edge.get('UID2')}"
            )
    for record in node:
        record.text = "\n      "
        record.tail = "\n   "
        for item in record:
            item.tail = "\n      "
        record[-1].tail = "\n   "
    node[-1].tail = "\n  "
    raw = ET.tostring(node, encoding="utf-8").replace(b"\n", b"\r\n")
    return b'\xef\xbb\xbf<?xml version ="1.0" encoding="UTF-8"?>\r\n' + raw + b"\r\n"


def check(root, meta, streams, doc=DOC_UID):
    return audit.review(xml(root), xml(meta), STEM, "P01", doc, streams, summary())


def test_matching_same_tag_does_not_merge_models():
    result = check(*twin())
    assert result["representations"] == result["represented_models"] == 2
    assert result["shared_models"] == 0
    assert result["same_name_groups"] == 1 and result["same_name_models"] == 2
    assert result["review_models"] == 2 and not result["delivery_approved"]
    assert TAG not in json.dumps(result) and NOTE_UID not in json.dumps(result)


def test_shared_model_counts_both_representations_once_per_host():
    root, meta, streams = twin(shared=True)
    result = check(root, meta, streams)
    assert result["representations"] == 2
    assert result["shared_models"] == result["represented_models"] == 1
    assert result["shared_representations"] == 2 and not result["same_name_groups"]
    assert result["review_models"] == 0 and not result["delivery_approved"]


def test_empty_tag_on_shared_model_is_one_hold():
    result = check(*twin(shared=True, tag=""))
    assert result["blank_representations"] == 2 and result["blank_models"] == 1
    assert result["review_models"] == 1 and not result["same_name_groups"]


def test_swap_same_name_keeps_all_counts_but_is_rejected():
    root, meta, streams = twin()
    a, b = root.findall("Rel/IRel[@DefUID='DrawingItems']")
    a.set("UID2", OTHER_MODEL)
    b.set("UID2", NOTE_UID)
    pair = pc.check_pair(xml(root), xml(meta), STEM, "P01")
    assert pair.names[NOTE_UID] == pair.names[OTHER_MODEL] == TAG
    with pytest.raises(ValueError, match="pid_binding"):
        check(root, meta, streams)


@pytest.mark.parametrize(
    "case",
    [
        "truncated",
        "wrong_tag",
        "blank",
        "wrong_model",
        "missing",
        "duplicate",
        "swapped_rep",
    ],
)
def test_shared_second_binding_must_survive_individual_check(case):
    root, meta, streams = twin(shared=True)
    first = attributes(tag=TAG, kind="Instrument")
    row = second_row(model=NOTE_UID, tag=TAG)
    if case in ("truncated", "wrong_tag", "blank"):
        row = second_row(
            model=NOTE_UID,
            tag={"truncated": TAG[:-1], "wrong_tag": "AB-001B", "blank": ""}[case],
        )
    elif case == "wrong_model":
        row = second_row(model=OTHER_MODEL, tag=TAG)
    elif case == "missing":
        streams["Unclustered Dynamic Attributes"] = psm(first)
    elif case == "duplicate":
        streams["Unclustered Dynamic Attributes"] = psm(first, row, row)
    else:
        row = row.replace(OTHER_REP.encode(), REP_UID.encode())
    if case not in ("missing", "duplicate"):
        streams["Unclustered Dynamic Attributes"] = psm(first, row)
    with pytest.raises(ValueError):
        check(root, meta, streams)


@pytest.mark.parametrize("defn", ["DwgRepresentationComposition", "DrawingItems"])
@pytest.mark.parametrize("case", ["reverse", "duplicate", "missing", "dangling"])
def test_orphan_or_extra_edge_is_never_covered_by_another_representation(case, defn):
    root, meta, streams = twin(shared=True)
    rel = root.findall(f"Rel/IRel[@DefUID='{defn}']/..")[-1]
    link = rel.find("IRel")
    if case == "missing":
        root.remove(rel)
    elif case == "duplicate":
        other = copy.deepcopy(rel)
        other.find("IObject").set("UID", "67" * 16)
        root.append(other)
    elif case == "reverse":
        link.attrib.update(UID1=link.get("UID2"), UID2=link.get("UID1"))
    else:
        link.set("UID2", "88" * 16)
    with pytest.raises(ValueError):
        check(root, meta, streams)


def test_unrepresented_model_is_not_an_orphan_representation():
    root, meta, streams = twin(shared=True)
    note = copy.deepcopy(root.find("PIDInlineInstrument"))
    note.find("IObject").set("UID", OTHER_MODEL)
    root.insert(1, note)
    result = check(root, meta, streams)
    assert result["unrepresented_models"] == 1
    assert result["shared_models"] == 1
    assert result["represented_models"] == 1


@pytest.mark.parametrize(
    "case", ["document", "meta", "oid", "removed_rep", "graphic", "tag_case"]
)
def test_document_and_graphics_are_checked_on_current_bytes(case):
    root, meta, streams = twin(shared=True)
    doc = DOC_UID
    if case == "document":
        doc = OTHER_MODEL
    elif case == "meta":
        edge = meta.find("Rel/IRel[@DefUID='VersionedDoc']")
        edge.attrib.update(UID1=edge.get("UID2"), UID2=edge.get("UID1"))
    elif case == "oid":
        root.findall("PIDRepresentation/IDrawingRepresentation")[-1].set(
            "GraphicOID", "101"
        )
    elif case == "removed_rep":
        root.remove(root.findall("PIDRepresentation")[-1])
    elif case == "graphic":
        streams["Sheet6"] = symbol_fixture(BODY)["Sheet6"]
    else:
        root.find("PIDInlineInstrument/IObject").set("Name", TAG.lower())
    with pytest.raises(ValueError):
        check(root, meta, streams, doc)


def test_an_extra_live_root_binding_cannot_hide_in_another_stream():
    root, meta, streams = twin(shared=True)
    old = streams["PSMcluster0"]
    streams["PSMcluster0"] = (
        struct.pack("<II", 0x6C90F544, 3)
        + old[8:]
        + attributes(tag=TAG, kind="Instrument")
    )
    with pytest.raises(ValueError):
        check(root, meta, streams)


@pytest.mark.parametrize("shared", [False, True])
def test_parent_counts_use_the_model_not_the_tag_or_representation(shared):
    root, meta, streams = twin(shared=shared)
    expected = {}
    for node in root.findall("PIDInlineInstrument"):
        node.find("IInstrument").set("ProcFunc", "@SYNTH")
        expected[node.find("IObject").get("UID"), "ProcFunc"] = "SYNTH"
    report = audit.review(
        xml(root), xml(meta), STEM, "P01", DOC_UID, streams, summary(), parents=expected
    )
    uses = report["parents"]["ProcFunc"]
    assert uses["hosts"] == (1 if shared else 2)
    assert uses["representations"] == 2
    assert uses["shared"] == int(shared)
    assert uses["same_name"] == (0 if shared else 2)
    assert "SYNTH" not in json.dumps(report)


@pytest.mark.parametrize(
    "case", ["wrong_host", "wrong_value", "wrong_field", "unmarked"]
)
def test_parent_witness_must_be_on_the_exact_host(case):
    root, meta, streams = twin()
    value = "SYNTH" if case == "unmarked" else "@SYNTH"
    root.find("PIDInlineInstrument/IInstrument").set("ProcFunc", value)
    uid = OTHER_MODEL if case == "wrong_host" else NOTE_UID
    field = "FluidSystem" if case == "wrong_field" else "ProcFunc"
    expected = "OTHER" if case == "wrong_value" else "SYNTH"
    with pytest.raises(ValueError, match="parent_witness"):
        audit.review(
            xml(root),
            xml(meta),
            STEM,
            "P01",
            DOC_UID,
            streams,
            summary(),
            parents={(uid, field): expected},
        )


@pytest.mark.parametrize("location", ["PSMcluster1", "Sheet6"])
def test_extra_active_binding_in_root_chains_is_rejected(location):
    root, meta, streams = twin(shared=True)
    old = streams.get(location, psm())
    count = struct.unpack_from("<I", old, 4)[0]
    streams[location] = (
        struct.pack("<II", 0x6C90F544, count + 1)
        + old[8:]
        + attributes(tag=TAG, kind="Instrument")
    )
    with pytest.raises(ValueError, match="root_binding"):
        check(root, meta, streams)


def test_deleted_and_nested_rows_are_not_another_live_placement():
    root, meta, streams = twin(shared=True)
    row = attributes(tag=TAG, kind="Instrument")
    streams["JSite999/PSMcluster0"] = psm(row)
    streams["PSMcluster0"] += struct.pack("<H", 0x8089) + row[2:]
    assert check(root, meta, streams)["representations"] == 2


def test_existing_good_result_cannot_hide_replaced_pid_bytes():
    root, meta, streams = twin(shared=True)
    assert check(root, meta, streams)["representations"] == 2
    streams["Unclustered Dynamic Attributes"] = psm(
        attributes(tag=TAG, kind="Instrument"), second_row(model=NOTE_UID, tag=TAG[:-1])
    )
    with pytest.raises(ValueError, match="item_tag"):
        check(root, meta, streams)


@pytest.mark.parametrize("key", ["ItemTag", "DrawingID", "ModelID", "DrawingItemType"])
def test_duplicate_native_field_is_invalid_even_when_equal(key):
    root, meta, streams = twin(shared=True)
    row = bytearray(second_row(model=NOTE_UID, tag=TAG))
    start = row.index(key.encode() + b"\0") - 5
    size = struct.unpack_from("<H", row, start + 2)[0]
    row.extend(row[start : start + size])
    struct.pack_into("<I", row, 2, len(row) - 6)
    struct.pack_into("<H", row, 24, len(row) - 26)
    streams["Unclustered Dynamic Attributes"] = psm(
        attributes(tag=TAG, kind="Instrument"), bytes(row)
    )
    with pytest.raises(ValueError, match="attribute_field"):
        check(root, meta, streams)


def test_root_directory_accounts_for_extra_numeric_clusters():
    class Package:
        def listdir(self):
            return [["PSMcluster1"], ["PSMclustertable"], ["JSite2", "PSMcluster0"]]

        def openstream(self, path):
            import io

            if path == ["PSMclustertable"]:
                return io.BytesIO(b"index")
            assert path == ["PSMcluster1"]
            return io.BytesIO(psm(attributes(tag=TAG, kind="Instrument")))

        def get_size(self, path):
            return len(self.openstream(path).getvalue())

    extra = audit.extra_roots(Package(), {})
    assert set(extra) == {"PSMcluster1"}
    with pytest.raises(ValueError, match="root_binding"):
        audit.check_other_roots(extra)


def test_empty_or_damaged_native_input_cannot_be_a_verified_pair():
    root, meta, _ = twin(shared=True)
    with pytest.raises(ValueError, match="compound_file"):
        audit.review_bytes(b"bad", xml(root), xml(meta), STEM, "P01", DOC_UID)


def test_unrepresented_parent_cannot_borrow_its_namesakes_graphic():
    root, meta, streams = twin(shared=True)
    extra = copy.deepcopy(root.find("PIDInlineInstrument"))
    extra.find("IObject").set("UID", OTHER_MODEL)
    extra.find("IInstrument").set("ProcFunc", "@SYNTH")
    root.insert(1, extra)
    report = audit.review(
        xml(root),
        xml(meta),
        STEM,
        "P01",
        DOC_UID,
        streams,
        summary(),
        parents={(OTHER_MODEL, "ProcFunc"): "SYNTH"},
    )
    group = report["parents"]["ProcFunc"]
    assert (
        group["hosts"] == group["unrepresented"] == 1 and group["representations"] == 0
    )
    assert not report["delivery_approved"]


def test_physically_missing_second_symbol_fails_even_for_one_shared_host():
    root, meta, streams = twin(shared=True)
    streams["Sheet6"] = symbol_fixture(BODY)["Sheet6"]
    with pytest.raises(ValueError, match="missing_graphic"):
        check(root, meta, streams)


@pytest.mark.parametrize(
    "change",
    ["none", "same_tag_wrong_model", "missing_owner", "missing_item", "wrong_tag"],
)
def test_shared_model_beside_another_model_with_the_same_name(change):
    """Check the third placement independently, even though all names agree."""
    root, meta, streams = twin()
    rep_id = "5C" * 16
    rep = copy.deepcopy(root.find("PIDRepresentation"))
    rep.find("IObject").set("UID", rep_id)
    rep.find("IDrawingRepresentation").set("GraphicOID", "103")
    root.insert(2, rep)
    for link in list(root.findall("Rel")):
        edge = link.find("IRel")
        if REP_UID not in (edge.get("UID1"), edge.get("UID2")):
            continue
        rel = copy.deepcopy(link)
        current = rel.find("IRel")
        if current.get("DefUID") == "DrawingItems":
            if change == "missing_item":
                continue
            current.set("UID1", rep_id)
        else:
            if change == "missing_owner":
                continue
            current.set("UID2", rep_id)
        root.append(rel)
    placement = bytearray(symbol_fixture(BODY)["Sheet6"][14:])
    struct.pack_into("<I", placement, 0, 103)
    item = bytearray(
        attributes(
            oid=103,
            rep=rep_id,
            model=OTHER_MODEL if change == "same_tag_wrong_model" else NOTE_UID,
            tag=TAG[:-1] if change == "wrong_tag" else TAG,
            kind="Instrument",
        )
    )
    struct.pack_into("<I", item, 6, 69)
    for stream, record in (
        ("Sheet6", pack_record(0xCE, placement)),
        ("Unclustered Dynamic Attributes", item),
    ):
        streams[stream] = (
            struct.pack("<II", 0x6C90F544, 3) + streams[stream][8:] + record
        )
    if change == "none":
        result = check(root, meta, streams)
        assert result["representations"] == 3 and result["represented_models"] == 2
        assert result["shared_models"] == 1 and result["shared_representations"] == 2
        assert result["same_name_groups"] == 1 and result["review_models"] == 2
        assert not result["delivery_approved"]
    else:
        reason = {"same_tag_wrong_model": "pid_binding", "wrong_tag": "item_tag"}.get(
            change, "xml_binding"
        )
        with pytest.raises(ValueError, match=reason):
            check(root, meta, streams)
