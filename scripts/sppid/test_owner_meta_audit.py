"""Only use invented document and plant identities for the direct writer."""

import hashlib
import json
import re
from xml.etree import ElementTree as ET

import owner_observations as observations
import pid_candidate as pc
import pytest
from test_pid_candidate import xml_pair
from test_xml_spec_check import DOC_UID, NOTE_UID, REP_UID

STEM = "SYNTH-001"
PLANT = "P01"
DATE = "2026/11/20"
ROLES = {
    "DocumentVersion": "dv",
    "DocumentRevision": "dr",
    "File": "file",
    "VersionedDoc": "rel-vd",
    "RevisedDocument": "rel-rd",
    "FileComposition": "rel-fc",
}


def reference_id(role, plant=PLANT, doc=DOC_UID):
    # Separate streaming implementation of the frozen writer's byte layout.
    digest = hashlib.sha256()
    digest.update(b"ocs/pid-publish/meta-" + ROLES[role].encode())
    for text in (plant, doc):
        digest.update(b"\x1f")
        digest.update(text.encode())
    token = digest.digest()[:16].hex().upper()
    if role in ("File", "FileComposition"):
        return (
            f"AAAD{token[:8]}-{token[8:12]}-{token[12:16]}-{token[16:20]}-{token[20:]}"
        )
    return token


def direct_pair():
    data, meta = xml_pair()
    tree = ET.fromstring(meta)
    for node in tree:
        key = node.find("IRel").get("DefUID") if node.tag == "Rel" else node.tag
        old = node.find("IObject").get("UID")
        meta = meta.replace(old.encode(), reference_id(key).encode())
    for ending in (" Version", " Revision"):
        meta = meta.replace(b' Name="SYNTH-001"', f' Name="{STEM}{ending}"'.encode(), 1)
    return data, meta.replace(b'FilePath="out"', b'FilePath=""')


def review(data, meta, *, doc=DOC_UID, plant=PLANT, date=DATE):
    import owner_meta_audit as audit

    return audit.review_direct(
        data, meta, stem=STEM, plant=plant, document=doc, version_date=date
    )


def mutate_id(meta, role, *, plant="OTHER", doc=DOC_UID):
    old = reference_id(role).encode()
    new = reference_id(role, plant, doc).encode()
    assert old in meta and old != new
    return meta.replace(old, new)


def test_direct_writer_and_unwitnessed_date_are_distinct():
    data, meta = direct_pair()
    result = review(data, meta)
    assert result["derived_ids"] == 6
    assert result["date_confirmed"]
    assert result["path"] == "empty"
    assert not result["delivery_approved"]
    assert not review(data, meta, date=None)["date_confirmed"]
    for value in (STEM, PLANT, DOC_UID, DATE, *map(reference_id, ROLES)):
        assert value not in json.dumps(result)


@pytest.mark.parametrize("role", ROLES)
@pytest.mark.parametrize("dependency", ["plant", "doc"])
def test_consistent_foreign_identifier_including_all_references(role, dependency):
    data, meta = direct_pair()
    args = {} if dependency == "plant" else {"plant": PLANT, "doc": "6B" * 16}
    altered = mutate_id(meta, role, **args)
    # General structural review deliberately allows identifiers from other writers.
    pc.check_pair(data, altered, STEM, PLANT)
    observations.identity(
        ET.fromstring(data), ET.fromstring(altered), DOC_UID, STEM, PLANT
    )
    with pytest.raises(ValueError, match="direct_uid"):
        review(data, altered)


def test_whole_well_formed_envelope_cannot_be_replaced():
    data, meta = direct_pair()
    for role in ROLES:
        meta = mutate_id(meta, role)
    with pytest.raises(ValueError, match="direct_uid"):
        review(data, meta)


@pytest.mark.parametrize(
    "before,after",
    [
        (b"SYNTH-001 Version", b"SYNTH-001 Revision"),
        (b"SYNTH-001 Revision", b"SYNTH-001 Version"),
        (b"SYNTH-001 Version", b"SYNTH-002 Version"),
        (b"SYNTH-001.pid", b"SYNTH-002.pid"),
        (b'Description=""', b'Description="text"'),
        (b'DocRevision="0"', b'DocRevision="1"'),
        (b'DocVersion="1"', b'DocVersion="2"'),
        (b'MajorRev_ForRevise="0"', b'MajorRev_ForRevise="1"'),
        (b'MinorRev_ForRevise=""', b'MinorRev_ForRevise="1"'),
        (b'FilePath=""', b'FilePath=" "'),
        (b'FilePath=""', b'FilePath="out"'),
        (b'FilePath=""', b'FilePath="C:out"'),
        (b'FilePath=""', b'FilePath="/elsewhere"'),
        (b' FilePath=""', b""),
    ],
)
def test_exact_direct_fields(before, after):
    data, meta = direct_pair()
    assert meta.count(before) == 1
    with pytest.raises(ValueError):
        review(data, meta.replace(before, after))


@pytest.mark.parametrize(
    "change", [b"2026/11/31", b"2026/02/29", b"2026/1/01", b"", b"2026/01/00"]
)
def test_invalid_date_even_before_external_verification(change):
    data, meta = direct_pair()
    with pytest.raises(ValueError):
        review(data, meta.replace(DATE.encode(), change), date=None)


def test_another_valid_date_does_not_match_the_independent_pin():
    data, meta = direct_pair()
    with pytest.raises(ValueError, match="direct_date"):
        review(data, meta, date="2026/11/21")


@pytest.mark.parametrize("key", ["Version", "Project"])
def test_two_consistent_nondefault_headers_do_not_fit_the_offline_profile(key):
    a, b = direct_pair()
    field = (key + '=""').encode()
    replacement = (key + '="unexpected"').encode()
    assert field in a and field in b
    with pytest.raises(ValueError):
        review(a.replace(field, replacement), b.replace(field, replacement))


@pytest.mark.parametrize("field", ["plant", "doc"])
def test_caller_must_supply_expected_identity(field):
    with pytest.raises(ValueError):
        review(*direct_pair(), **{field: "CD" * 16})


def test_descriptor_change_is_not_confused_with_date_change():
    a, b = direct_pair()
    with pytest.raises(ValueError):
        review(
            a, b.replace(b'Name="SYNTH-001 Version"', b'Name="SYNTH-001"'), date=None
        )


def test_foreign_identifiers_are_still_valid_for_the_general_reader():
    a, b = xml_pair()
    pc.check_pair(a, b, STEM, PLANT)
    with pytest.raises(ValueError):
        review(a, b)


@pytest.mark.parametrize("role", ["VersionedDoc", "RevisedDocument", "FileComposition"])
@pytest.mark.parametrize(
    "change", ["missing", "duplicate", "swapped", "extra_name", "extra_order", "nested"]
)
def test_relation_profile(role, change):
    data, meta = direct_pair()
    (record,) = [
        part
        for part in re.findall(rb"   <Rel>.*?</Rel>", meta, re.DOTALL)
        if role.encode() in part
    ]
    replacement = {
        "missing": b"",
        "duplicate": record + b"\r\n" + record,
        "swapped": re.sub(
            rb'UID1="([^"]+)" UID2="([^"]+)"', rb'UID1="\2" UID2="\1"', record
        ),
        "extra_name": record.replace(b"<IObject ", b'<IObject Name="Other" '),
        "extra_order": record.replace(b"<IRel ", b'<IRel OrderValue="1" '),
        "nested": record.replace(b"</Rel>", b'<IFile FilePath="other" /></Rel>'),
    }[change]
    assert replacement != record and meta.count(record) == 1
    with pytest.raises(ValueError):
        review(data, meta.replace(record, replacement))


@pytest.mark.parametrize(
    "before,after",
    [
        (b"<DocumentRevision>", b"<DocumentRevision>text"),
        (b"</DocumentVersion>", b"</DocumentVersion>text"),
        (b"<DocumentVersion>", b'<DocumentVersion attr="x">'),
        (b"<File>", b'<File FilePath="other">'),
        (b"<IFileComposition />", b"<IFileComposition /><IFileComposition />"),
        (
            b'<IFile FilePath="" />',
            b'<IFile FilePath=""><IFile FilePath="other" /></IFile>',
        ),
        (
            b' Name="SYNTH-001 Version"',
            b' Name="SYNTH-001 Version" Description="unexpected"',
        ),
        (b'<IFile FilePath="" />', b'<IFile FilePath="">other</IFile>'),
        (b'<IFile FilePath="" />', b'<IFile FilePath="" />extra'),
        (b' DocVersionDate="2026/11/20"', b""),
    ],
)
def test_extra_content_or_omission(before, after):
    data, meta = direct_pair()
    assert meta.count(before) == 1
    with pytest.raises(ValueError):
        review(data, meta.replace(before, after))


def test_valid_leap_day_with_and_without_date_pin():
    data, meta = direct_pair()
    on_leap_day = meta.replace(DATE.encode(), b"2024/02/29")
    assert review(data, on_leap_day, date="2024/02/29")["date_confirmed"]
    assert not review(data, on_leap_day, date=None)["date_confirmed"]


def test_non_ascii_and_escaped_fields_bind_to_decoded_text():
    data, meta = direct_pair()
    plant = "\u5408\u6210&A"
    for role in ROLES:
        meta = mutate_id(meta, role, plant=plant)

    def set_plant(raw):
        return raw.replace(b'Plant="P01"', b'Plant="&#x5408;&#x6210;&amp;A"')

    assert review(set_plant(data), set_plant(meta), plant=plant)["derived_ids"] == 6


@pytest.mark.parametrize("new", [b' Name="UNRELATED"', b' Name=""', b""])
def test_data_drawing_name_binds_to_file_identity(new):
    data, meta = direct_pair()
    marker = b' Name="SYNTH-001"'
    assert data.count(marker) == 1
    with pytest.raises(ValueError):
        review(data.replace(marker, new), meta)


def test_same_identity_does_not_prove_the_data_content():
    data, meta = direct_pair()
    updated = data.replace(b'DocTitle="SYNTH"', b'DocTitle="OTHER"')
    assert data != updated
    assert review(data, meta) == review(updated, meta)
    assert not review(updated, meta)["delivery_approved"]


@pytest.mark.parametrize("invalid", [b" ", b"  ", b"&#x9;"])
def test_login_fields_cannot_hold_whitespace_in_direct_profile(invalid):
    data, meta = direct_pair()
    for key in (b"LoginPWD", b"LoginUser"):
        marker = key + b'=""'
        assert data.count(marker) == 1
        with pytest.raises(ValueError):
            review(data.replace(marker, key + b'="' + invalid + b'"'), meta)


@pytest.mark.parametrize("role", ["File", "FileComposition"])
def test_guid_is_not_a_windows_little_endian_field(role):
    from uuid import UUID

    data, meta = direct_pair()
    old = reference_id(role)
    altered = "AAAD" + str(UUID(bytes_le=UUID(old[4:]).bytes)).upper()
    assert old != altered and old.encode() in meta
    with pytest.raises(ValueError, match="direct_uid"):
        review(data, meta.replace(old.encode(), altered.encode()))


def direct_rep(oid, model, *, plant=PLANT, stem=STEM, suffix=""):
    h = hashlib.sha256(b"ocs/pid-publish/object")
    for part in (plant, stem, f"rep:{model}:{oid}{suffix}"):
        h.update(b"\x1f")
        h.update(part.encode("utf-8"))
    return h.hexdigest()[:32].upper()


def sealed(data, meta, *, original=None, stem=STEM, plant=PLANT):
    import owner_meta_audit as audit

    before, original_meta = original if original is not None else (data, meta)
    return audit.review_sealed(
        data,
        meta,
        stem=stem,
        plant=plant,
        document=DOC_UID,
        data_sha256=hashlib.sha256(before).hexdigest(),
        meta_sha256=hashlib.sha256(original_meta).hexdigest(),
    )


def sealed_pair():
    data, meta = direct_pair()
    return data.replace(REP_UID.encode(), direct_rep(101, NOTE_UID).encode()), meta


@pytest.mark.parametrize("field", ["data", "meta"])
def test_seal_rejects_another_well_formed_revision_with_same_identity(field):
    data, meta = sealed_pair()
    x = (
        data.replace(b'DocTitle="SYNTH"', b'DocTitle="OTHER"')
        if field == "data"
        else data
    )
    y = meta.replace(DATE.encode(), b"2024/02/29") if field == "meta" else meta
    assert review(x, y, date=None) == review(data, meta, date=None)
    assert (x, y) != (data, meta)
    with pytest.raises(ValueError, match="direct_pin"):
        sealed(x, y, original=(data, meta))


def test_seal_and_identity_have_different_evidence():
    data, meta = sealed_pair()
    result = sealed(data, meta)
    assert result["derived_ids"] == 6 and result["representations"] == 1
    assert result["xml_bytes_matched"] and not result["delivery_approved"]
    assert not result["date_confirmed"]
    assert not {"representations", "xml_bytes_matched"}.intersection(review(data, meta))
    for raw in (data, meta):
        assert hashlib.sha256(raw).hexdigest() not in json.dumps(result)


@pytest.mark.parametrize(
    "change", ["foreign", "model", "oid", "stem", "plant", "salt", "padding"]
)
def test_consistent_graph_change_does_not_establish_representation_identity(change):
    data, meta = sealed_pair()
    old = direct_rep(101, NOTE_UID)
    foreign = "CD" * 16
    different = {
        "foreign": foreign,
        "model": direct_rep(101, foreign),
        "oid": direct_rep(102, NOTE_UID),
        "stem": direct_rep(101, NOTE_UID, stem="ANOTHER"),
        "plant": direct_rep(101, NOTE_UID, plant="P02"),
        "salt": direct_rep(101, NOTE_UID, suffix="#1"),
        "padding": old,
    }[change]
    changed = data.replace(old.encode(), different.encode())
    if change == "padding":
        changed = changed.replace(b'GraphicOID="101"', b'GraphicOID="0101"')
    assert changed != data
    review(changed, meta)
    with pytest.raises(ValueError, match="direct_representation"):
        sealed(changed, meta)


@pytest.mark.parametrize("shared", [False, True])
def test_matching_names_do_not_replace_identity_and_shared_models_are_allowed(shared):
    from test_owner_binding_audit import OTHER_MODEL, OTHER_REP, twin, xml

    root, _, _ = twin(shared=shared)
    _, meta = direct_pair()
    right = NOTE_UID if shared else OTHER_MODEL
    first = direct_rep(101, NOTE_UID).encode()
    second = direct_rep(102, right).encode()
    data = (
        xml(root).replace(REP_UID.encode(), first).replace(OTHER_REP.encode(), second)
    )
    assert sealed(data, meta)["representations"] == 2
    changed = data.replace(second, direct_rep(101, right, stem="WRONG").encode())
    review(changed, meta)
    with pytest.raises(ValueError, match="direct_representation"):
        sealed(changed, meta)


def test_reserved_object_requires_the_first_free_representation_id():
    from test_owner_binding_audit import OTHER_MODEL, OTHER_REP, twin, xml

    root, _, _ = twin()
    _, meta = direct_pair()
    reserved = direct_rep(101, NOTE_UID)
    data = (
        xml(root)
        .replace(OTHER_MODEL.encode(), reserved.encode())
        .replace(OTHER_REP.encode(), direct_rep(102, reserved).encode())
    )
    first = data.replace(
        REP_UID.encode(), direct_rep(101, NOTE_UID, suffix="#1").encode()
    )
    assert sealed(first, meta)["representations"] == 2
    skipped = data.replace(
        REP_UID.encode(), direct_rep(101, NOTE_UID, suffix="#2").encode()
    )
    with pytest.raises(ValueError, match="direct_representation"):
        sealed(skipped, meta)


@pytest.mark.parametrize(
    "stem",
    [
        "../ABC",
        "a/b",
        r"a\b",
        "C:other",
        "file:stream",
        "A?",
        "NUL",
        "Lpt1.x",
        "..",
        ".",
        " ",
    ],
)
def test_file_identity_must_be_a_single_windows_stem(stem):
    d, m = direct_pair()
    data, meta = (raw.replace(STEM.encode(), stem.encode()) for raw in (d, m))
    import owner_meta_audit as audit

    with pytest.raises(ValueError, match="direct_stem"):
        audit.review_direct(data, meta, stem=stem, plant=PLANT, document=DOC_UID)


@pytest.mark.parametrize("stem", ["SYNTH.02", "A B", "\u5408\u6210-12A"])
def test_ordinary_stems_and_non_ascii_are_valid(stem):
    d, m = direct_pair()
    data, meta = (raw.replace(STEM.encode(), stem.encode()) for raw in (d, m))
    data = data.replace(REP_UID.encode(), direct_rep(101, NOTE_UID, stem=stem).encode())
    assert sealed(data, meta, stem=stem)["representations"] == 1


def test_non_xml_space_is_content():
    data, meta = direct_pair()
    changed = meta.replace(b"</File>", b"</File>&#160;")
    with pytest.raises(ValueError, match="direct_content"):
        review(data, changed)


@pytest.mark.parametrize("first,second", [(0, 1), (1, 2), (0, 2)])
def test_swapping_complete_meta_relations_changes_the_direct_writer_order(
    first, second
):
    data, meta = direct_pair()
    blocks = re.findall(rb"   <Rel>.*?</Rel>", meta, re.DOTALL)
    assert len(blocks) == 3
    blocks[first], blocks[second] = blocks[second], blocks[first]
    ordered = iter(blocks)
    other = re.sub(
        rb"   <Rel>.*?</Rel>", lambda _: next(ordered), meta, flags=re.DOTALL
    )
    assert other != meta
    pc.check_pair(data, other, STEM, PLANT)
    observations.identity(
        ET.fromstring(data), ET.fromstring(other), DOC_UID, STEM, PLANT
    )
    with pytest.raises(ValueError, match="direct_order"):
        review(data, other)


@pytest.mark.parametrize("pin", ["", None, True, 42, "f" * 63, "0" * 64])
def test_missing_or_unrelated_digest_cannot_verify_either_file(pin):
    import owner_meta_audit as audit

    data, meta = sealed_pair()
    for name in ("data_sha256", "meta_sha256"):
        args = {
            "data_sha256": hashlib.sha256(data).hexdigest(),
            "meta_sha256": hashlib.sha256(meta).hexdigest(),
        }
        args[name] = pin
        with pytest.raises(ValueError, match="direct_pin"):
            audit.review_sealed(
                data, meta, stem=STEM, plant=PLANT, document=DOC_UID, **args
            )


def test_editing_a_model_tag_leaves_the_meta_and_representation_unchanged():
    from test_owner_binding_audit import OTHER_MODEL, OTHER_REP, TAG, twin, xml

    root, _, _ = twin()
    _, meta = direct_pair()
    original = (
        xml(root)
        .replace(REP_UID.encode(), direct_rep(101, NOTE_UID).encode())
        .replace(OTHER_REP.encode(), direct_rep(102, OTHER_MODEL).encode())
    )
    marker = (' Name="' + TAG + '"').encode()
    assert original.count(marker) == 2
    changed = original.replace(marker, b' Name="AB-001B"', 1)
    assert original != changed and len(original) == len(changed)
    assert review(original, meta) == review(changed, meta)
    assert sealed(original, meta)["representations"] == 2
    with pytest.raises(ValueError, match="direct_pin"):
        sealed(changed, meta, original=(original, meta))
