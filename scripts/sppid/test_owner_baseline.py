"""Offline fixtures only. No owner data, database, VMware or live runner."""

from __future__ import annotations

import io
import json
from pathlib import Path
import shutil
import sys
import zipfile

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import owner_baseline as ob
from test_build_submission_round1 import _make_strict_vendor_sample


def _backup(path, pid, marker):
    def nested(items):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            for name, data in items.items():
                z.writestr(name, data)
        return buf.getvalue()

    with zipfile.ZipFile(path, "w") as z:
        z.writestr("format", marker)
        z.writestr("set.zip", nested({"plant/A.pid": pid}))
        z.writestr(
            "templates.zip",
            nested({"empty.igr": b"template", "blank.pid": b"excluded"}),
        )
        z.writestr("reference.zip", nested({"SPPIDDataMap.xml": b"<Container/>"}))


@pytest.fixture
def inputs(tmp_path):
    root = tmp_path / "set"
    _make_strict_vendor_sample(root, stem="A")
    doc = ob.xml_bytes((root / "A_Data.xml").read_bytes()).get("DocUID")
    pid = (doc + " control").encode("utf-16le")
    (root / "A.pid").write_bytes(pid)
    _backup(root / "one.zip", pid, b"one")
    _backup(root / "two.zip", pid, b"two")
    return root


def test_matches_non_template_archives_without_granting_permission(inputs, tmp_path):
    s = ob.baseline(inputs, tmp_path / "out")
    assert s["included"] == s["backup_drawings"] == 1, s
    assert s["ready_for_external_submission"] is False
    assert s["source_rechecked"] is True
    assert s["alignment"]["map_copies_equal"]
    assert "doc_uid" not in (tmp_path / "out" / "summary.json").read_text()
    assert (
        json.loads((tmp_path / "out" / "private.json").read_text())["rows"][0]["id"]
        == "H001"
    )


def test_dedup_and_ignore_unrelated_zip_only_when_selected(inputs, tmp_path):
    extra = inputs / "copy"
    extra.mkdir()
    for f in [inputs / "A.pid", inputs / "A_Meta.xml", inputs / "A_Data.xml"]:
        shutil.copyfile(f, extra / f.name)
    (inputs / "other.zip").write_bytes(b"do not open me")
    with pytest.raises(ValueError):
        ob.baseline(inputs, tmp_path / "ambiguous")
    r = ob.baseline(inputs, tmp_path / "new", [inputs / "one.zip", inputs / "two.zip"])
    assert (r["included"], r["unique_pairs"], r["pair_copies"]) == (1, 1, 2)
    with pytest.raises(ValueError):
        ob.baseline(inputs, tmp_path / "same", [inputs / "one.zip"] * 2)


@pytest.mark.parametrize(
    "change", ["data", "summary", "pid", "ambiguous_pid", "xml_name", "version"]
)
def test_exclusions_do_not_join_usable_rows(inputs, tmp_path, change):
    data = inputs / "A_Data.xml"
    meta = inputs / "A_Meta.xml"
    if change == "data":
        data.write_bytes(b"\0" + data.read_bytes())
    if change == "summary":
        meta.write_bytes(meta.read_bytes().replace(b'Name="A.pid"', b'Name="B.pid"'))
    if change == "pid":
        with (inputs / "A.pid").open("ab") as f:
            f.write(b"x")
    if change == "ambiguous_pid":
        (inputs / "b").mkdir()
        (inputs / "b" / "A.pid").write_bytes(b"another")
    if change == "xml_name":
        data.write_bytes(data.read_bytes().replace(b'DocName="A"', b'DocName="B"'))
    if change == "version":
        meta.write_bytes(
            meta.read_bytes().replace(b'DefUID="VersionedDoc"', b'DefUID="Broken"')
        )
    s = ob.baseline(inputs, tmp_path / "out")
    assert not s["included"] and not s["classes"] and s["exclusions"]
    assert not s["ready_for_external_submission"]


def test_no_overwrite_or_missing_companion(inputs, tmp_path):
    with pytest.raises(ValueError):
        ob.baseline(inputs, inputs / "out")
    with pytest.raises(FileExistsError):
        ob.baseline(inputs, tmp_path)
    (inputs / "A_Meta.xml").unlink()
    with pytest.raises(ValueError):
        ob.baseline(inputs, tmp_path / "out")


def test_archive_difference_stops_baseline(inputs, tmp_path):
    _backup(inputs / "two.zip", b"different", b"second")
    with pytest.raises(ValueError):
        ob.baseline(inputs, tmp_path / "out")


def test_dtd_not_allowed():
    with pytest.raises(ValueError):
        ob.xml_bytes(b'<!DOCTYPE x [<!ENTITY ext "abc">]><x>&ext;</x>')


def test_graph_reports_wrong_parent_and_unresolved_target():
    root = ob.xml_bytes(b"""<Container DocUID="D"><PIDDrawing><IObject UID="D"/></PIDDrawing>
        <PIDRepresentation><IObject UID="R"/><IDrawingRepresentation GraphicOID="1"/></PIDRepresentation>
        <Rel><IRel UID1="R" UID2="D" DefUID="DwgRepresentationComposition"/></Rel>
        <Rel><IRel UID1="R" UID2="missing" DefUID="DrawingItems"/></Rel></Container>""")
    defects = ob.graph(root)[3]
    assert defects["nonlocal_relation"] == defects["wrong_drawing_composition"] == 1
    assert (
        defects["invalid_graphic_owner"]
        == defects["representation_without_unique_owner"]
        == 1
    )


def test_measurement_suffixes_are_not_converted():
    assert ob.observed_unit("1.5 MPag") == "MPag"
    assert ob.observed_unit("1.5 MPa") == "MPa"
    assert ob.observed_unit("5 in") == "in"
    assert ob.observed_unit("@enum") is None
    assert ob.observed_unit("LINE 5 mm") is None


def test_case_compare_refuses_ambiguous_names_and_retains_empty(tmp_path):
    import owner_case_compare as cc

    a = ob.xml_bytes(
        b'<Container><V><IObject Name="P" UID="1"/><I X="" Y="a"/></V><V><IObject Name="dup"/></V><V><IObject Name="dup"/></V></Container>'
    )
    b = ob.xml_bytes(
        b'<Container><V><IObject Name="P" UID="2"/><I Y="b" Z="1"/></V><V><IObject Name="dup"/></V></Container>'
    )
    r = cc.compare(a, b, tmp_path / "e")
    assert r["matched_names"] == 1 and r["unmatched_keys"] == 1
    assert r["comparison"] == {"only_owner": 1, "changed": 1, "only_candidate": 1}
    assert r["ready_for_external_submission"] is False
    with pytest.raises(FileExistsError):
        cc.compare(a, b, tmp_path / "e")


def test_repeated_attributes_preserve_multiplicity(tmp_path):
    import owner_case_compare as cc

    a = ob.xml_bytes(
        b'<Container><A><IObject Name="x"/><I A="y"/><I A="y"/></A></Container>'
    )
    b = ob.xml_bytes(b'<Container><A><IObject Name="x"/><I A="y"/></A></Container>')
    assert cc.compare(a, b, tmp_path / "set")["comparison"] == {"changed": 1}


def test_graph_duplicate_oid():
    root = ob.xml_bytes(
        b'<Container><PIDRepresentation><IObject UID="a"/><IDrawingRepresentation GraphicOID="7"/></PIDRepresentation><PIDRepresentation><IObject UID="b"/><IDrawingRepresentation GraphicOID="7"/></PIDRepresentation></Container>'
    )
    assert ob.graph(root)[3]["extra_occurrences_of_graphic_oid"] == 1


def test_rejects_same_document_under_different_stem(inputs, tmp_path):
    for f in inputs.glob("A_*.xml"):
        f.rename(f.with_name(f.name.replace("A_", "B_")))
    assert (
        ob.baseline(inputs, tmp_path / "out")["exclusions"]["file_stem_mismatch"] == 1
    )


def test_spreadsheet_output_escapes_formula(tmp_path):
    import csv

    f = tmp_path / "summary.csv"
    ob.write_csv(f, ["field"], [["=SUM(A1)"], [" @val"], ["-not-a-number"], [12]])
    with f.open(encoding="utf-8-sig") as s:
        assert [r[0] for r in csv.reader(s)][1:] == [
            "'=SUM(A1)",
            "' @val",
            "'-not-a-number",
            "12",
        ]
