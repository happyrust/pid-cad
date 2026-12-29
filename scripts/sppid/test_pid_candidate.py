"""Offline contract for the native candidate preflight. All fixtures are synthetic."""

from pathlib import Path
import struct
import sys

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import pid_candidate as candidate
from test_xml_spec_check import DOC_UID, NOTE_UID, REP_UID, valid_data_bytes, valid_meta_bytes


def xml_pair():
    return valid_data_bytes(), valid_meta_bytes().replace(b"SYNTH-001_Data.xml", b"SYNTH-001.pid")


def test_target_plant_is_independent_of_consistent_xml_headers():
    data, meta = xml_pair()
    with pytest.raises(candidate.Invalid, match="target_plant"):
        candidate.check_pair(data, meta, "SYNTH-001", "OTHER")
    pair = candidate.check_pair(data, meta, "SYNTH-001", "P01")
    assert pair.document == DOC_UID
    assert pair.links == {101: (REP_UID, NOTE_UID)}


@pytest.mark.parametrize("old, new", [
    (NOTE_UID, REP_UID),
    (REP_UID, DOC_UID),
])
def test_relations_must_have_the_right_roles(old, new):
    data, meta = xml_pair()
    marker = f'UID2="{old}"'.encode()
    assert marker in data
    with pytest.raises(candidate.Invalid):
        candidate.check_pair(data.replace(marker, f'UID2="{new}"'.encode()), meta, "SYNTH-001", "P01")


def test_reject_meta_with_wrong_file_source():
    data, meta = xml_pair()
    marker = b'UID1="AAAD12345678-9ABC-4DEF-8000-112233445566"'
    assert marker in meta
    meta = meta.replace(marker, f'UID1="{DOC_UID}"'.encode())
    with pytest.raises(candidate.Invalid, match="xml_structure"):
        candidate.check_pair(data, meta, "SYNTH-001", "P01")


def pack_record(kind, body):
    return struct.pack("<HI", kind, len(body)) + body


def psm(*items):
    return struct.pack("<II", 0x6C90F544, len(items)) + b"".join(items)


def site_properties(name="a.sym"):
    absolute = ("\\\\LOCAL\\PID\\Ref\\Symbols\\" + name + "\0").encode("utf-16le")
    relative = ("\\" + name + "\0\0").encode("utf-16le")
    return b"OLES" + bytes(12) + absolute + bytes(6) + relative


def symbol_fixture(strokes):
    site, server, holder, info, section, sheet = 20, 21, 22, 23, 24, 25
    placement = bytearray(113)
    struct.pack_into("<I", placement, 0, 101)
    placement[14:25] = bytes.fromhex("100000001c4c000001000b")
    struct.pack_into("<I", placement, 29, site)
    placement[33:37] = b"\x02\x00\xa7\x50"
    struct.pack_into("<7d", placement, 37, 1., 0., 0., 1., 0., 0., 1.)
    struct.pack_into("<II", placement, 105, sheet, server)
    definition = bytearray(28 + 14 * len(strokes))
    struct.pack_into("<II", definition, 0, sheet, section)
    struct.pack_into("<I", definition, 24, len(strokes))
    lines = []
    for j, coords in enumerate(strokes):
        struct.pack_into("<I", definition, 28 + 14 * j, 30 + j)
        line = struct.pack("<IIIHIdddd", 30 + j, sheet, 8, 0, 1, *coords)
        lines.append(pack_record(0x18, line))
    rel = struct.pack("<I32xII", site, holder, info)
    flavor = struct.pack("<I38x", holder) + "Sheets".encode("utf-16le") + struct.pack("<I", section)
    return {
        "Sheet6": psm(pack_record(0xCE, placement)),
        "PSMcluster0": psm(pack_record(0x4A, struct.pack("<III", server, 0, 0)), pack_record(0xEC, rel)),
        "JSite20/JProperties": site_properties(),
        "JSite21/PSMcluster0": psm(
            pack_record(0xED, flavor), pack_record(0xBD, struct.pack("<II", info, holder)),
            pack_record(0x86, struct.pack("<II", section, holder)),
            pack_record(0x114, definition), *lines),
    }


CROSS = [(-.002, -.002, .002, .002), (-.002, .002, .002, -.002)]
BODY = [(-.004, 0, .002, .002), (.002, .002, 0, .003)]


def test_reject_fixed_fallback_even_with_valid_placement_and_site():
    with pytest.raises(candidate.Invalid, match="placeholder"):
        candidate.check_symbols(symbol_fixture(CROSS), {101})
    counts = candidate.check_symbols(symbol_fixture(BODY), {101})
    assert counts == (1, 1)


def attributes(oid=101, model=NOTE_UID, rep=REP_UID, doc=DOC_UID, kind="Note", tag=""):
    def field(key, value):
        raw = key.encode() + b"\0" + value.encode() + b"\0"
        return struct.pack("<HHB", 0x8010, len(raw) + 5, 1) + raw

    content = struct.pack("<HHB", 0, 20, 0) + b"P&IDAttributes\0"
    content += field("DrawingNo", doc) + field("ModelID", model) + field("DrawingID", rep)
    content += field("DrawingItemType", "Symbol") + field("ModelItemType", kind)
    if tag:
        content += field("ItemTag", tag)
    return pack_record(0x89, struct.pack("<I8xI2xH", 67, oid, len(content)) + content)


def summary(plant="P01", doc=DOC_UID):
    return [{"property_name": "_SPID", "value": doc},
            {"property_name": "_PlantName", "value": plant.encode() + b"\0"}]


def test_binary_identity_is_independent_of_file_names_and_xml():
    data, meta = xml_pair()
    xml = candidate.check_pair(data, meta, "SYNTH-001", "P01")
    streams = symbol_fixture(BODY)
    streams["Unclustered Dynamic Attributes"] = psm(attributes())
    with pytest.raises(candidate.Invalid, match="pid_identity"):
        candidate.check_binary(streams, summary("OTHER"), xml)
    with pytest.raises(candidate.Invalid, match="pid_identity"):
        candidate.check_binary(streams, summary(doc=NOTE_UID), xml)
    with pytest.raises(candidate.Invalid, match="pid_identity"):
        candidate.check_binary(streams, summary() + summary(), xml)
    assert candidate.check_binary(streams, summary(), xml) == (1, 1)


@pytest.mark.parametrize("rows", [
    [], [attributes(model=REP_UID)], [attributes(rep=DOC_UID)],
    [attributes(doc=NOTE_UID)], [attributes(oid=202)], [attributes(), attributes()],
])
def test_pid_attribute_rows_must_match_both_ends_and_document(rows):
    streams = symbol_fixture(BODY)
    streams["Unclustered Dynamic Attributes"] = psm(*rows)
    xml = candidate.check_pair(*xml_pair(), "SYNTH-001", "P01")
    with pytest.raises(candidate.Invalid, match="pid_binding"):
        candidate.check_binary(streams, summary(), xml)


@pytest.mark.parametrize("kind, pos, number", [
    ("Sheet6", 29, 999), ("Sheet6", 105, 999), ("Sheet6", 109, 999),
    ("JSite21/PSMcluster0", 24, 0), ("JSite21/PSMcluster0", 42, 30),
])
def test_dangling_or_empty_definition_never_counts_as_drawn(kind, pos, number):
    streams = symbol_fixture(BODY)
    buf = bytearray(streams[kind])
    at = 14 if kind == "Sheet6" else buf.index(struct.pack("<II", 25, 24))
    struct.pack_into("<I", buf, at + pos, number)
    streams[kind] = bytes(buf)
    with pytest.raises(candidate.Invalid):
        candidate.check_symbols(streams, {101})


def test_missing_graphic_cannot_be_covered_by_an_attribute():
    streams = symbol_fixture(BODY)
    streams["Sheet6"] = psm()
    with pytest.raises(candidate.Invalid, match="missing_graphic"):
        candidate.check_symbols(streams, {101})


def test_file_check_rejects_renamed_text_and_never_exposes_names(tmp_path, capsys):
    path = tmp_path / "SYNTH-001.pid"
    path.write_bytes(b"not a compound file")
    data, meta = xml_pair()
    (tmp_path / "SYNTH-001_Data.xml").write_bytes(data)
    (tmp_path / "SYNTH-001_Meta.xml").write_bytes(meta)
    before = {p.name: p.read_bytes() for p in tmp_path.iterdir()}
    assert candidate.main([str(path), "--plant", "P01"]) == 2
    output = capsys.readouterr()
    assert "compound_file" in output.out
    assert "SYNTH" not in output.out and "P01" not in output.out
    assert not output.err
    assert before == {p.name: p.read_bytes() for p in tmp_path.iterdir()}


def test_symbol_with_a_corrupt_geometry_kind_cannot_count_as_a_placement():
    streams = symbol_fixture(BODY)
    drawing = bytearray(streams["Sheet6"])
    struct.pack_into("<H", drawing, 8, 0xFA)
    streams["Sheet6"] = bytes(drawing)
    streams["Unclustered Dynamic Attributes"] = psm(attributes())
    xml = candidate.check_pair(*xml_pair(), "SYNTH-001", "P01")
    with pytest.raises(candidate.Invalid, match="graphic_type"):
        candidate.check_binary(streams, summary(), xml)


def test_distinct_sites_cannot_borrow_the_same_definition():
    streams = symbol_fixture(BODY)
    placement = bytearray(streams["Sheet6"][14:])
    struct.pack_into("<I", placement, 0, 102)
    struct.pack_into("<I", placement, 29, 120)
    streams["Sheet6"] = psm(streams["Sheet6"][8:], pack_record(0xCE, placement))
    streams["JSite120/JProperties"] = site_properties("b.sym")
    rel = struct.pack("<I32xII", 120, 22, 23)
    top = bytearray(streams["PSMcluster0"]) + pack_record(0xEC, rel)
    struct.pack_into("<I", top, 4, 3)
    streams["PSMcluster0"] = bytes(top)
    with pytest.raises(candidate.Invalid, match="symbol_reuse"):
        candidate.check_symbols(streams, {101, 102})


@pytest.mark.parametrize("rows", [
    list(reversed(CROSS)),
    [(c, d, a, b) for a, b, c, d in CROSS],
])
def test_reordered_placeholder_still_fails(rows):
    with pytest.raises(candidate.Invalid, match="placeholder"):
        candidate.check_symbols(symbol_fixture(rows), {101})


@pytest.mark.parametrize("condition", ["zero_geometry", "unknown_record", "bad_site",
                                       "bad_child_owner", "zero_reference"])
def test_invalid_symbol_properties_and_geometry_are_rejected(condition):
    strokes = [(0., 0., 0., 0.)] if condition == "zero_geometry" else BODY
    streams = symbol_fixture(strokes)
    buf = bytearray(streams["JSite21/PSMcluster0"])
    index = buf.index(struct.pack("<II", 30, 25))
    if condition == "unknown_record":
        struct.pack_into("<H", buf, index - 6, 0xFFF)
    if condition == "bad_site":
        streams["JSite20/JProperties"] = b"OLES"
    if condition == "bad_child_owner":
        struct.pack_into("<I", buf, index + 4, 999)
    if condition == "zero_reference":
        struct.pack_into("<I", buf, index - 14 * len(strokes) - 6, 0)
    streams["JSite21/PSMcluster0"] = bytes(buf)
    with pytest.raises(candidate.Invalid):
        candidate.check_symbols(streams, {101})


def test_non_finite_or_singular_placement_fails_even_with_a_body():
    for value in (float("nan"), 0.0, float("inf")):
        streams = symbol_fixture(BODY)
        entry = bytearray(streams["Sheet6"])
        struct.pack_into("<d", entry, 14 + 37, value)
        streams["Sheet6"] = bytes(entry)
        with pytest.raises(candidate.Invalid, match="symbol_transform"):
            candidate.check_symbols(streams, {101})


def test_wrong_tag_for_right_model_fails():
    streams = symbol_fixture(BODY)
    streams["Unclustered Dynamic Attributes"] = psm(attributes(tag="V-01"))
    xml = candidate.check_pair(*xml_pair(), "SYNTH-001", "P01")
    with pytest.raises(candidate.Invalid, match="item_tag"):
        candidate.check_binary(streams, summary(), xml)


@pytest.mark.parametrize("bits", [b"<!DOCTYPE Container>", b"<!ENTITY X 'unsafe'>"])
def test_reject_declarations_before_xml_validation(bits):
    data, meta = xml_pair()
    with pytest.raises(candidate.Invalid, match="xml_declaration"):
        candidate.check_pair(data.replace(b"<Container ", bits + b"<Container "), meta,
                             "SYNTH-001", "P01")


def test_xml_pair_cannot_include_private_credentials():
    data, meta = xml_pair()
    with pytest.raises(candidate.Invalid):
        candidate.check_pair(data.replace(b'LoginPWD=""', b'LoginPWD="example"'), meta,
                             "SYNTH-001", "P01")


def test_truncated_shape_does_not_pass_merely_because_type_is_supported():
    streams = symbol_fixture(BODY)
    buf = bytearray(streams["JSite21/PSMcluster0"])
    at = buf.index(struct.pack("<II", 30, 25))
    struct.pack_into("<H", buf, at - 6, 0x61)
    streams["JSite21/PSMcluster0"] = bytes(buf)
    with pytest.raises(candidate.Invalid, match="geometry_length"):
        candidate.check_symbols(streams, {101})


def test_missing_or_tampered_relative_site_path_must_fail():
    streams = symbol_fixture(BODY)
    properties = b"OLES" + bytes(12) + "\\\\LOCAL\\PID\\Ref\\Symbols\\a.sym\0".encode("utf-16le")
    streams["JSite20/JProperties"] = properties + bytes(6) + "\\b.sym\0\0".encode("utf-16le")
    with pytest.raises(candidate.Invalid, match="symbol_site"):
        candidate.check_symbols(streams, {101})


def test_same_symbol_can_have_two_placements():
    streams = symbol_fixture(BODY)
    other = bytearray(streams["Sheet6"][14:])
    struct.pack_into("<I", other, 0, 102)
    streams["Sheet6"] = psm(streams["Sheet6"][8:], pack_record(0xCE, other))
    assert candidate.check_symbols(streams, {101, 102}) == (2, 1)


def test_missing_pid_tag_is_detected_when_the_model_has_one():
    xml = candidate.Pair(DOC_UID, "P01", {101: (REP_UID, NOTE_UID)}, {NOTE_UID: "V-001"},
                         {NOTE_UID: "PIDNote"})
    streams = symbol_fixture(BODY)
    streams["Unclustered Dynamic Attributes"] = psm(attributes())
    with pytest.raises(candidate.Invalid, match="item_tag"):
        candidate.check_binary(streams, summary(), xml)


def test_matrix_discriminator_cannot_be_silently_changed():
    streams = symbol_fixture(BODY)
    entry = bytearray(streams["Sheet6"])
    entry[14 + 33:14 + 37] = b"\0" * 4
    streams["Sheet6"] = bytes(entry)
    with pytest.raises(candidate.Invalid, match="symbol_header"):
        candidate.check_symbols(streams, {101})


def test_wrong_model_type_on_an_otherwise_bound_object_is_invalid():
    streams = symbol_fixture(BODY)
    streams["Unclustered Dynamic Attributes"] = psm(attributes(kind="Instrument"))
    xml = candidate.check_pair(*xml_pair(), "SYNTH-001", "P01")
    with pytest.raises(candidate.Invalid, match="model_type"):
        candidate.check_binary(streams, summary(), xml)


def test_file_consistency_does_not_hide_unnamed_equipment():
    pair = candidate.Pair(DOC_UID, "P01", {101: (REP_UID, NOTE_UID)}, {NOTE_UID: ""},
                          {NOTE_UID: "PIDMechanicalEquipment"})
    assert candidate.equipment_review(pair) == {"unlabeled_equipment": 1,
                                                 "equipment_without_business_relations": 1}
    assert candidate.equipment_review(candidate.check_pair(*xml_pair(), "SYNTH-001", "P01")) == {
        "unlabeled_equipment": 0, "equipment_without_business_relations": 0,
    }


@pytest.mark.parametrize("value", [float("nan"), float("inf"), 0.0, -1.0])
def test_symbol_circles_must_have_a_finite_positive_radius(value):
    streams = symbol_fixture(BODY)
    b = bytearray(streams["JSite21/PSMcluster0"])
    pos = b.index(struct.pack("<II", 30, 25))
    b[pos - 6:pos + 50] = pack_record(
        0x59, struct.pack("<IIIHIdddB", 30, 25, 8, 0, 1, 0., 0., value, 1)
    )
    streams["JSite21/PSMcluster0"] = bytes(b)
    with pytest.raises(candidate.Invalid, match="circle_geometry"):
        candidate.check_symbols(streams, {101})


def test_reject_wrong_symbol_header_before_claiming_a_body():
    streams = symbol_fixture(BODY)
    data = bytearray(streams["Sheet6"])
    data[14 + 14] = 0xFF
    streams["Sheet6"] = bytes(data)
    with pytest.raises(candidate.Invalid, match="symbol_header"):
        candidate.check_symbols(streams, {101})


def drawing_with_stroke(kind, payload):
    streams = symbol_fixture(BODY)
    streams["Sheet6"] = psm(streams["Sheet6"][8:], pack_record(kind, payload))
    return streams


def sheet_stroke(flags=0):
    return struct.pack("<IIIHI", 102, 2, 7, flags, 1)


@pytest.mark.parametrize("kind, payload", [
    (0x18, sheet_stroke(1) + struct.pack("<4d", 1, 2, 3, 4)),
    (0x18, sheet_stroke() + struct.pack("<4d", 1, 2, 1, 2)),
    (0x18, sheet_stroke() + struct.pack("<4d", 1, 2, float("nan"), 4)),
    (0x18, sheet_stroke() + bytes(31)),
    (0x84, sheet_stroke() + struct.pack("<IBB4d", 2, 0, 1, 1, 2, 3, 4)),
    (0x84, sheet_stroke() + struct.pack("<IBB4d", 2, 1, 0, 1, 2, 3, 4)),
    (0x84, sheet_stroke() + struct.pack("<IBB4d", 3, 1, 1, 1, 2, 3, 4)),
    (0x84, sheet_stroke() + struct.pack("<IBB4d", 2, 1, 1, 1, 2, 1, 2)),
    (0x84, sheet_stroke() + struct.pack("<IBB4d", 2, 1, 1, 1, 2, float("inf"), 2)),
])
def test_sheet_lines_cannot_collapse_or_use_legacy_headers(kind, payload):
    with pytest.raises(candidate.Invalid, match="sheet_stroke"):
        candidate.check_symbols(drawing_with_stroke(kind, payload), {101})


def text_record(tail=1, length=1, glyph=0x9600, cosine=1, anchor=0x15):
    return sheet_stroke(0x10) + struct.pack(
        "<HHHH4d3xB", 1, tail, length, glyph, 1, 2, cosine, 0, anchor
    )


@pytest.mark.parametrize("payload", [
    text_record(tail=0), text_record(length=2), text_record(glyph=0xD800),
    text_record(cosine=0), text_record(cosine=float("nan")), text_record(anchor=0),
    text_record()[:-1],
])
def test_invalid_text_tail_or_layout_cannot_hide_behind_valid_symbols(payload):
    with pytest.raises(candidate.Invalid, match="sheet_text"):
        candidate.check_symbols(drawing_with_stroke(0x4D, payload), {101})


@pytest.mark.parametrize("kind, payload", [
    (0x18, sheet_stroke() + struct.pack("<4d", 1, 2, 3, 4)),
    (0x84, sheet_stroke() + struct.pack("<IBB6d", 3, 1, 1, 1, 2, 3, 4, 1, 2)),
    (0x4D, text_record(anchor=0x05)),
    (0x4D, text_record(anchor=0x15)),
    (0x4D, text_record(anchor=0x25)),
])
def test_sheet_stroke_and_grouped_chinese_text_with_three_anchors(kind, payload):
    assert candidate.check_symbols(drawing_with_stroke(kind, payload), {101}) == (1, 1)


def elliptical_arc(axis=(0.0, -0.02), ratio=0.5, direction=0, end=0.0):
    streams = symbol_fixture(BODY)
    cluster = bytearray(streams["JSite21/PSMcluster0"])
    pos = cluster.index(struct.pack("<II", 30, 25))
    arc = struct.pack("<IIIHI7dB", 30, 25, 8, 0, 1, 3.14, end, 0.1, 0.2, *axis, ratio, direction)
    cluster[pos - 6:pos + 50] = pack_record(0x7E, arc)
    streams["JSite21/PSMcluster0"] = bytes(cluster)
    return streams


@pytest.mark.parametrize("invalid", [
    {"axis": (0.0, 0.0)}, {"axis": (float("inf"), 2.0)}, {"ratio": 0.0},
    {"ratio": -0.5}, {"direction": 2}, {"end": float("nan")},
])
def test_elliptical_symbol_ends_require_valid_axes_and_angles(invalid):
    with pytest.raises(candidate.Invalid, match="ellipse_geometry"):
        candidate.check_symbols(elliptical_arc(**invalid), {101})


def test_elliptical_arc_keeps_vertical_axis_and_ratio_above_one():
    assert candidate.check_symbols(elliptical_arc(), {101}) == (1, 1)
    assert candidate.check_symbols(elliptical_arc(ratio=3.0, direction=1), {101}) == (1, 1)


def test_same_site_name_does_not_prove_a_matching_native_body():
    expected = {}
    candidate.check_symbols(symbol_fixture(BODY), {101}, inventory=expected)
    assert set(expected) == {"a.sym"}
    different = {}
    candidate.check_symbols(symbol_fixture([BODY[0], (0, 0, .001, .003)]), {101},
                            inventory=different)
    assert expected != different


def test_source_review_preserves_port_roles_and_missing_valve_tag():
    data = candidate.ET.fromstring("""
    <Root>
      <PIDPipingComponent><IObject UID="v"/><IPipingComponent PipModelCode="Ball valve"/>
        <IPipeCrossSectionItem NominalDiameter="2 in"/></PIDPipingComponent>
      <PIDPipingPort><IObject UID="a"/></PIDPipingPort>
      <PIDPipingPort><IObject UID="b"/></PIDPipingPort>
      <PIDPipingConnector><IObject UID="c"/></PIDPipingConnector>
      <Rel><IRel UID1="a" UID2="v" DefUID="PipingPortComposition"/></Rel>
      <Rel><IRel UID1="b" UID2="v" DefUID="PipingPortComposition"/></Rel>
      <Rel><IRel UID1="a" UID2="c" DefUID="PipingEnd2Conn"/></Rel>
      <Rel><IRel UID1="b" UID2="c" DefUID="PipingTapOrFitting"/></Rel>
    </Root>""")
    rows = candidate.valve_review(data, {201: ("rep", "v")})
    assert rows == [{"graphic": 201, "has_tag": False, "has_diameter": True,
                     "ports": 2, "end1": 0, "end2": 1, "tap": 1,
                     "unlinked_ports": 0}]
    data.remove(data[-1])
    assert candidate.valve_review(data, {201: ("rep", "v")})[0]["unlinked_ports"] == 1


def test_independent_census_requires_the_pinned_digest_and_ordered_geometry(tmp_path):
    import hashlib
    import json

    inventory = {}
    candidate.check_symbols(symbol_fixture(BODY), {101}, inventory=inventory)
    path = tmp_path / "source.json"
    path.write_text(json.dumps({"a.sym": {"parts": [{"signature": sig}
                                                    for sig in inventory["a.sym"]]}}))
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    candidate.compare_bodies(inventory, path, digest)
    with pytest.raises(candidate.Invalid, match="catalogue_revision"):
        candidate.compare_bodies(inventory, path, "0" * 64)
    with pytest.raises(candidate.Invalid, match="source_definition"):
        candidate.compare_bodies({"a.sym": inventory["a.sym"][::-1]}, path, digest)


def review_valve(model="", tag="V-001", level3="@{5F7F9234-BC29-11D6-BDBC-00104BCC2B69}"):
    root = candidate.ET.fromstring("""
    <Container>
      <PIDPipingComponent><IObject UID="V"/>
        <IPipingComponent PipingComponentType1="@{81CD9284-BC07-11D6-BDBC-00104BCC2B69}"
            PipingComponentType2="@{81CD92D2-BC07-11D6-BDBC-00104BCC2B69}"/>
      </PIDPipingComponent>
    </Container>""")
    root.find("PIDPipingComponent/IObject").set("Name", tag)
    part = root.find("PIDPipingComponent/IPipingComponent")
    if model is not None:
        part.set("PipModelCode", model)
    if level3:
        part.set("PipingComponentType3", level3)
    return root


@pytest.mark.parametrize("code", [None, "", "  "])
def test_gate_without_model_text_still_requires_review(code):
    data = review_valve(model=code)
    rows = candidate.valve_review(data, {117: ("r", "V")})
    assert len(rows) == 1
    assert rows[0]["graphic"] == 117 and rows[0]["ports"] == 0


def test_compound_reader_includes_the_document_service_and_reference_tables(monkeypatch):
    import io
    import types

    values = {
        "AppObject": b"service",
        "PSMspacemap/0x00000000": b"graphic",
        "PSMspacemap/0x00006000": b"attribute",
        "JSite188/AppObject": b"nested",
        "JSite188/PSMspacemap/0x00000000": b"nested",
        "PSMspacemap/0x00000000/unknown": b"unrelated",
    }

    class Reader:
        root = types.SimpleNamespace(clsid="synthetic")
        parsing_issues = []

        def __enter__(self):
            return self

        def __exit__(self, *args):
            pass

        def listdir(self):
            return [key.split("/") for key in values]

        def get_size(self, parts):
            return len(values["/".join(parts)])

        def openstream(self, parts):
            return io.BytesIO(values["/".join(parts)])

        def get_userdefined_properties(self, _):
            return []

    module = types.SimpleNamespace(OleFileIO=lambda *args, **kwargs: Reader(), DEFECT_INCORRECT=30)
    monkeypatch.setitem(sys.modules, "olefile", module)
    raw = bytes.fromhex("d0cf11e0a1b11ae1") + bytes(4088)
    streams, _ = candidate.read_compound(raw)
    assert streams == {name: values[name] for name in (
        "AppObject", "PSMspacemap/0x00000000", "PSMspacemap/0x00006000"
    )}


def linked_tag_fixture(cls, kind, tag, lines):
    streams = symbol_fixture(BODY)
    streams["Unclustered Dynamic Attributes"] = psm(attributes(tag=tag, kind=kind))
    streams["AppObject"] = struct.pack(
        "<I16sIHB", 1, bytes.fromhex("df429fd61777d111979008003655f302"), 1, 0, 1
    )
    sheet = [streams["Sheet6"][8:]]
    references = []
    for j, value in enumerate(lines):
        text_oid = 300 + 2 * j
        label_oid = text_oid + 1
        text = bytearray(text_record())
        struct.pack_into("<II", text, 0, text_oid, label_oid)
        text[12:14] = b"\x10\0"
        encoded = value.encode("utf-16le")
        text[22:26] = struct.pack("<H", len(encoded) // 2) + encoded
        label = bytearray(98)
        struct.pack_into("<IIIHHIHIH", label, 0, label_oid, 6, 0, 0, 2, 101, 1, 67, 1)
        struct.pack_into("<HHHI", label, 28, 1, 0xfffb, 1, text_oid)
        struct.pack_into("<IHHH", label, 40, 0, 7, 1, 48)
        sheet.extend((pack_record(0x4D, text), pack_record(0xFA, label)))
        references.append(struct.pack("<IH", label_oid, 249))
    streams["Sheet6"] = psm(*sheet)
    n = len(lines)
    streams["PSMspacemap/0x00000000"] = b"tseg" + struct.pack("<4H", 2, 0, 300 + 2 * n, 0) + b"".join(
        struct.pack("<4H", slot, form, n, n) + b"".join(references)
        for slot, form in ((67, 2), (101, 3))
    )
    pair = candidate.Pair(DOC_UID, "P01", {101: (REP_UID, NOTE_UID)}, {NOTE_UID: tag}, {NOTE_UID: cls})
    return streams, pair


@pytest.mark.parametrize("cls, kind, tag, lines, stale", [
    ("PIDPipingComponent", "PipingComp", "BV123A", ["BV123A"], ["BV123B"]),
    ("PIDPipingComponent", "PipingComp", "GLV123A", ["GlV123A(利旧)"], ["GLV123B(利旧)"]),
    ("PIDPipingComponent", "PipingComp", "BV123", ["BV123  4″"], ["BV1234  4″"]),
    ("PIDPipingComponent", "PipingComp", "BV123", ["BV123"], ["BV123A"]),
    ("PIDPipingComponent", "PipingComp", "GV1234B", ["GV", "1234B"], ["GV", "1234C"]),
    ("PIDPipingComponent", "PipingComp", "BV1234", ["BV 1234"], ["BV 12345"]),
    ("PIDPipingComponent", "PipingComp", "FBV1234", ["FBV1234 1/2″ （利旧）"], ["FBV1234 1/0″"]),
    ("PIDPipingComponent", "PipingComp", "ATV1234", ["ATV1234 (利旧)"], ["ATV1234(利旧）"]),
    ("PIDPipingComponent", "PipingComp", "GV1234", ["GV1234"], ["GV1234", "GV1234"]),
    ("PIDInstrument", "Instrument", "PI-900A", ["PI", "900A"], ["PI", "900B"]),
    ("PIDInstrument", "Instrument", "PT-901A", ["PT", "901A"], ["PT", "901B"]),
    ("PIDInlineInstrument", "Instrument", "PT-901A", ["PT901A"], ["PG901A"]),
    ("PIDInstrument", "Instrument", "PT-901A", ["PT-901A"], ["PT-901A", "901B"]),
])
def test_linked_tag_text_must_match_its_own_model(cls, kind, tag, lines, stale):
    streams, pair = linked_tag_fixture(cls, kind, tag, lines)
    assert candidate.check_binary(streams, summary(), pair) == (1, 1)
    bad, pair = linked_tag_fixture(cls, kind, tag, stale)
    with pytest.raises(candidate.Invalid, match="label_value"):
        candidate.check_binary(bad, summary(), pair)


@pytest.mark.parametrize("line, diameter, mismatch", [
    ("BV123 4″", "4 in", "8 in"),
    ('BV123 1/2" (利旧)', "1/2 in", "1/4 in"),
    ("BV123 1/2″", "0.5 in", "5 in"),
])
def test_attached_valve_size_must_agree_with_its_own_model(line, diameter, mismatch):
    streams, pair = linked_tag_fixture("PIDPipingComponent", "PipingComp", "BV123", [line])
    pair.diameters = {NOTE_UID: diameter, REP_UID: mismatch}
    assert candidate.check_binary(streams, summary(), pair) == (1, 1)
    pair.diameters[NOTE_UID] = mismatch
    with pytest.raises(candidate.Invalid, match="label_diameter"):
        candidate.check_binary(streams, summary(), pair)


def test_no_size_in_label_preserves_a_model_with_a_separate_diameter():
    streams, pair = linked_tag_fixture("PIDPipingComponent", "PipingComp", "BV123", ["BV123"])
    pair.diameters = {NOTE_UID: "4 in"}
    assert candidate.check_binary(streams, summary(), pair) == (1, 1)


def test_linked_tag_must_not_refer_back_to_another_object():
    streams, pair = linked_tag_fixture("PIDPipingComponent", "PipingComp", "BV123", ["BV123"])
    # The two required incoming edges still exist. A third object must not claim the label.
    streams["PSMspacemap/0x00006000"] = b"tseg" + struct.pack(
        "<4H4HIH", 1, 0, 13, 0, 12, 2, 1, 1, 301, 249
    )
    with pytest.raises(candidate.Invalid, match="label_reverse"):
        candidate.check_binary(streams, summary(), pair)


def test_off_page_destination_is_not_an_item_tag():
    streams, pair = linked_tag_fixture("PIDBranchPoint", "OPC", "12", ["TO DRAWING 12"])
    assert candidate.check_binary(streams, summary(), pair) == (1, 1)


def test_binding_and_label_owner_must_agree_even_for_equal_text():
    streams = symbol_fixture(BODY)
    rows = attributes()
    streams["Unclustered Dynamic Attributes"] = psm(rows)
    text = bytearray(text_record())
    struct.pack_into("<II", text, 0, 300, 301)
    text[12:14] = b"\x10\x00"
    label = bytearray(98)
    struct.pack_into("<IIIHHIHIH", label, 0, 301, 6, 0, 0, 2, 101, 1, 67, 1)
    struct.pack_into("<HHHI", label, 28, 1, 0xfffb, 1, 300)
    struct.pack_into("<IHHH", label, 40, 1, 7, 1, 48)
    smart = bytes.fromhex("df429fd61777d111979008003655f302")
    entry = smart + struct.pack("<IHB", 1, 0, 1)
    table = struct.pack("<I", 2) + bytes(16) + entry[16:] + entry
    streams["AppObject"] = table
    segment = "PSMspacemap/0x00000000"

    def edge(oid, tag=249):
        return struct.pack("<4HIH", oid, 2, 1, 1, 301, tag)

    header = b"tseg" + struct.pack("<4H", 2, 0, 302, 0)
    valid = header + edge(67) + edge(101)
    streams[segment] = valid

    def check():
        streams["Sheet6"] = psm(symbol_fixture(BODY)["Sheet6"][8:],
                                pack_record(0x4D, text), pack_record(0xFA, label))
        pair = candidate.check_pair(*xml_pair(), "SYNTH-001", "P01")
        return candidate.check_binary(streams, summary(), pair)
    assert check() == (1, 1)
    for bad in (b"", bytes(4), table[:-1], table + b"x", bytes([255]) * 4,
                table[:27] + bytes(16) + table[43:], table[:20] + bytes(4) + table[24:]):
        streams["AppObject"] = bad
        with pytest.raises(candidate.Invalid, match="label_"):
            check()
    streams["AppObject"] = table
    for broken in (valid[:-1], valid + b"x", b"", header + edge(67, 190) + edge(101),
                   header + edge(67) + edge(101, 181), header + edge(101) + edge(101),
                   header + edge(67) + struct.pack("<4HIH", 101, 3, 0, 1, 301, 249)):
        streams[segment] = broken
        with pytest.raises(candidate.Invalid, match="label_"):
            check()
    streams[segment] = valid
    for buf, offset in [(label, 16), (label, 22), (label, 34), (label, 40), (label, 44),
                        (text, 4)]:
        prior = bytes(buf)
        struct.pack_into("<I", buf, offset, 777)
        with pytest.raises(candidate.Invalid, match="label"):
            check()
        buf[:] = prior


def test_only_confirmed_valve_evidence_counts_and_tag_prefix_is_not_evidence():
    d = review_valve(model="", tag="GV-001", level3="")
    d.find("PIDPipingComponent/IPipingComponent").attrib.clear()
    assert candidate.valve_review(d, {7: ("r", "V")}) == []
    evidence = {7: "Piping/Valves/2 Way Common/Gate Valve Type 2.sym"}
    rows = candidate.valve_review(d, {7: ("r", "V")}, evidence)
    assert [r["graphic"] for r in rows] == [7]


def test_pinned_package_must_match_current_bytes(tmp_path):
    import json
    import hashlib
    file = tmp_path / "T.pid"
    fitz = pytest.importorskip("pymupdf")
    with fitz.open() as doc:
        doc.new_page().draw_line((20, 20), (120, 100))
        plot = doc.tobytes()
    row = {"drawing_name": "T", "plant": "P01", "doc_uid": "X",
           "pid_verification": {"b_level_pdf_bytes": len(plot)}}
    hashes = {}
    for suffix, content in ((".pid", b"p"), ("_Data.xml", b"d"), ("_Meta.xml", b"m"),
                            ("_Coverage.json", json.dumps(row).encode()), (".pidplot.pdf", plot)):
        name = "T" + suffix
        (tmp_path / name).write_bytes(content)
        hashes[name] = hashlib.sha256(content).hexdigest()
    report = {"files_sha256": hashes, "files_failed": 0, "files_converted": 1,
              "sheets": [row], "errors": [], "pid_files_written": 1, "pdf_files_plotted": 1,
              "plots_checked": 1, "strict_pairs_checked": 1,
              "checks_by_sheet": {"T": {"plot": "passed", "strict_vendor": "passed"}}}
    receipt = tmp_path / "batch.json"
    receipt.write_text(json.dumps(report))
    pin = hashlib.sha256(receipt.read_bytes()).hexdigest()
    candidate.check_receipt(file, receipt, pin, "P01", "X")
    with pytest.raises(candidate.Invalid, match="receipt"):
        candidate.check_receipt(file, receipt, "0" * 64, "P01", "X")
    for name in hashes:
        path = tmp_path / name
        original = path.read_bytes()
        path.write_bytes(b"wrong")
        with pytest.raises(candidate.Invalid, match="receipt"):
            candidate.check_receipt(file, receipt, pin, "P01", "X")
        path.write_bytes(original)


def test_inspect_rechecks_original_files_and_keeps_symbol_paths_separate(tmp_path, monkeypatch):
    pid = tmp_path / "SYNTH-001.pid"
    pid.write_bytes(b"synthetic pid")
    data, meta = xml_pair()
    pid.with_name("SYNTH-001_Data.xml").write_bytes(data)
    pid.with_name("SYNTH-001_Meta.xml").write_bytes(meta)
    streams = symbol_fixture(BODY)
    streams["Unclustered Dynamic Attributes"] = psm(attributes())
    monkeypatch.setattr(candidate, "read_compound", lambda _: (streams, summary()))
    result = candidate.inspect(pid, "P01")
    assert result["bindings"] == result["symbols"] == 1
    assert result["receipt"] == result["source_geometry"] == "NOT_CHECKED"
    assert not result["valves"] and not result["blocking_graphics"]
    def change(_):
        pid.write_bytes(b"changed pid")
        return streams, summary()
    monkeypatch.setattr(candidate, "read_compound", change)
    with pytest.raises(candidate.Invalid, match="file_changed"):
        candidate.inspect(pid, "P01")


def test_valve_reports_distinguish_blank_missing_and_conflicting_types():
    path = {201: "Piping/Valves/2 Way Common/Gate Valve Type 2.sym"}
    for model, reason in [(None, "model_missing"), ("", "model_empty"), ("Ball valve", "type_conflict")]:
        issues = []
        rows = candidate.valve_review(review_valve(model=model, tag=""),
                                      {201: ("rep", "V")}, path, issues=issues)
        assert len(rows) == len(issues) == 1
        assert set(issues[0]["reasons"]) == {reason, "missing_tag", "no_direct_diameter", "two_way_port_review"}


def test_duplicate_end_slot_is_refused_but_two_connectors_may_share_end_number():
    d = review_valve()
    for name, kind in (("C1", "PIDPipingConnector"), ("C2", "PIDPipingConnector"),
                       ("P1", "PIDPipingPort"), ("P2", "PIDPipingPort")):
        candidate.ET.SubElement(candidate.ET.SubElement(d, kind), "IObject", UID=name)
    for n in ("1", "2"):
        for rel, peer in [("PipingPortComposition", "V"), ("PipingEnd1Conn", "C" + n)]:
            edge = candidate.ET.SubElement(candidate.ET.SubElement(d, "Rel"), "IRel",
                                           UID1="P" + n, UID2=peer, DefUID=rel)
    assert candidate.valve_review(d, {9: ("r", "V")})[0]["end1"] == 2
    edge.set("UID2", "C1")
    with pytest.raises(candidate.Invalid, match="duplicate_end"):
        candidate.valve_review(d, {9: ("r", "V")})


@pytest.mark.parametrize("member, value", [(37, 2.0), (45, .5), (85, -.5)])
def test_placement_basis_cannot_hide_scale_or_shear(member, value):
    streams = symbol_fixture(BODY)
    data = bytearray(streams["Sheet6"])
    struct.pack_into("<d", data, 14 + member, value)
    streams["Sheet6"] = bytes(data)
    with pytest.raises(candidate.Invalid, match="symbol_transform"):
        candidate.check_symbols(streams, {101})


@pytest.mark.parametrize("fault", ["coverage", "pdf", "empty_page", "duplicate_uid",
                                   "repeated_key", "stale_counts", "status", "blank_uid"])
def test_receipt_with_matching_hashes_still_checks_coverage_and_plot(tmp_path, fault):
    import hashlib
    import json

    fitz = pytest.importorskip("pymupdf")
    pid = tmp_path / "S.pid"
    row = {"drawing_name": "S", "doc_uid": "X", "plant": "P01"}
    with fitz.open() as doc:
        page = doc.new_page()
        if fault != "empty_page":
            page.draw_line((20, 20), (120, 100))
        pdf = doc.tobytes() if fault != "pdf" else b"%PDF-1.7\n%%EOF"
    row["pid_verification"] = {"b_level_pdf_bytes": len(pdf) + int(fault == "stale_counts")}
    coverage = dict(row)
    if fault == "coverage":
        coverage["doc_uid"] = "Y"
    if fault == "blank_uid":
        row["doc_uid"] = " "
    hashes = {}
    for ext, data in ((".pid", b"pid"), ("_Data.xml", b"data"), ("_Meta.xml", b"meta"),
                      ("_Coverage.json", json.dumps(coverage).encode()), (".pidplot.pdf", pdf)):
        file = tmp_path / ("S" + ext)
        file.write_bytes(data)
        hashes[file.name] = hashlib.sha256(data).hexdigest()
    sheets = [row]
    if fault == "duplicate_uid":
        sheets.append(dict(row, drawing_name="T"))
        hashes.update({"T" + k[1:]: v for k, v in hashes.items()})
    report = {"files_failed": 0, "files_converted": len(sheets), "errors": [],
              "files_sha256": hashes, "sheets": sheets, "plots_checked": len(sheets),
              "strict_pairs_checked": len(sheets), "pdf_files_plotted": len(sheets),
              "pid_files_written": len(sheets),
              "checks_by_sheet": {"S": {"plot": "failed" if fault == "status" else "passed",
                                        "strict_vendor": "passed"}}}
    if fault == "duplicate_uid":
        report["checks_by_sheet"]["T"] = report["checks_by_sheet"]["S"]
    raw = json.dumps(report)
    if fault == "repeated_key":
        raw = '{"files_failed": 1,' + raw[1:]
    receipt = tmp_path / "summary.json"
    receipt.write_text(raw, encoding="utf-8")
    digest = hashlib.sha256(receipt.read_bytes()).hexdigest()
    with pytest.raises(candidate.Invalid):
        candidate.check_receipt(pid, receipt, digest, "P01", row["doc_uid"])


@pytest.mark.parametrize("fault", ["no_composition", "bad_peer", "reversed", "port_as_owner"])
def test_piping_roles_require_a_real_port_owner_and_connector(fault):
    d = review_valve()
    for name, kind in (("C", "PIDPipingConnector"), ("P", "PIDPipingPort")):
        candidate.ET.SubElement(candidate.ET.SubElement(d, kind), "IObject", UID=name)
    def relation(left, kind, right):
        candidate.ET.SubElement(candidate.ET.SubElement(d, "Rel"), "IRel",
                                UID1=left, UID2=right, DefUID=kind)

    if fault != "no_composition":
        relation("P", "PipingPortComposition", "P" if fault == "port_as_owner" else "V")
    if fault == "reversed":
        relation("C", "PipingEnd1Conn", "P")
    else:
        relation("P", "PipingEnd1Conn", "V" if fault == "bad_peer" else "C")
    with pytest.raises(candidate.Invalid):
        candidate.valve_review(d, {9: ("r", "V")})
