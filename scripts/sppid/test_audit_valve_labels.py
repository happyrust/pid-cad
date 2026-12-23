"""Sheet-scoped evidence for #264, with synthetic labels only."""

import pytest

import audit_valve_labels as audit


@pytest.mark.parametrize(("text", "kind", "tags"), [
    ("BV00121A", "plain", ("BV00121A",)),
    ("GLV00401B（利旧）", "reuse", ("GLV00401B",)),
    ("BV00001(利旧)", "reuse", ("BV00001",)),
    ('BV00201A  1"', "size", ("BV00201A",)),
    ("BV00201A  1″", "size", ("BV00201A",)),
    ("GLV00201A 3/4″", "size", ("GLV00201A",)),
    ("BV00201A/B/D", "list", ("BV00201A", "BV00201B", "BV00201D")),
    ("BV00201A~C", "range", ("BV00201A", "BV00201B", "BV00201C")),
    ("BV123", "short", ("BV123",)),
])
def test_only_whole_labels_with_supported_notes(text, kind, tags):
    assert audit.interpret(text) == (kind, tags)


@pytest.mark.parametrize("text", [
    "PLV00121", "FBV00121", "GV00121", "50-PG-0000001-X1", "PG-00121",
    "阀门BV00201A", "BV00201A 备用", "BV00201AA", "BV00201A/B/A", "BV00201A/A",
    "BV00201D~B", "BV00201D~D", "BV00201A/123", "BV00201A~C/D", "BV00201A 1/0″",
    "BV00201(利旧）", "BV00201A (新建)", "BV00201A~", "GLV123456789", "BV-12345",
    "BV12", "BV０１２３４", "BV 00201A", "BV00201A\nBV00202A", "bv00201a",
])
def test_no_partial_match_or_unknown_suffix_removal(text):
    assert audit.interpret(text) is None


def test_no_cross_sheet_match_and_no_collapse_of_two_distinct_objects():
    raw = [("X", "A", "BV00201A"), ("X", "B", 'BV00201A  1"'), ("Y", "C", "BV00201A")]
    out = [("X", "BV00201A"), ("X", 'BV00201A  1"'), ("Z", "BV00201A")]
    rows = audit.compare(raw, out)
    assert [r["peers"] for r in rows] == [["A", "B"], ["A", "B"], ["C"]]
    assert [r["raw_models"] for r in rows] == [1, 1, 0]
    assert [r["single_models"] for r in rows] == [[1], [1], [0]]
    assert [r["status"] for r in rows] == ["collision", "collision", "unmatched"]


def test_grouped_label_does_not_establish_individual_valve_ownership():
    raw = [("X", "AA", "BV00001A~C"), ("X", "AB", "GLV00002（利旧）")]
    out = [("X", "BV00001A~C"), ("X", "BV00001B"), ("X", "GLV00002（利旧）")]
    grouped, reuse = audit.compare(raw, out)
    assert grouped["status"] == "combined"
    assert grouped["single_models"] == [0, 1, 0]
    assert reuse["status"] == "annotated"
    assert reuse["single_models"] == [0]


def test_unique_match_remains_an_observation_only():
    raw = [("X", "1", "GLV01234"), ("Y", "2", "BV00202(利旧)"), ("Z", "3", "BV01234")]
    out = [("X", "GLV01234"), ("Y", "BV00202"), ("Z", "BV01234"), ("Z", "BV01234")]
    report = audit.compare(raw, out)
    assert [r["status"] for r in report] == ["same_name", "base_only", "multiple_models"]
    assert all(r["approved"] is False for r in report)


def test_unsupported_valve_label_survives_and_is_not_shortened():
    row, = audit.compare([("X", "A", "BV01234EL")], [("X", "BV01234E"), ("X", "BV01234EL")])
    assert row["status"] == "unresolved"
    assert row["raw_models"] == 1
    assert row["tags"] == []


@pytest.mark.parametrize("raw", [
    [("X", "B", "BV00201"), ("X", "b", "GLV00202")],
    [("X", "ABC", "BV00201"), ("X", "0abc", "BV00201")],
    [("X", "", "BV00201")], [("", "A", "BV00201")], [("X", "ZZ", "BV00201")],
])
def test_bad_provenance_is_rejected(raw):
    with pytest.raises(ValueError):
        audit.compare(raw, [])


def test_same_handle_is_local_to_a_drawing_and_group_overlap_is_visible():
    raw = [("X", "A", "BV00001A/B"), ("X", "C", "BV00001B/C"), ("Y", "A", "BV00001A")]
    a, c, y = audit.compare(raw, [])
    assert a["peers"] == c["peers"] == ["A", "C"]
    assert y["peers"] == ["A"]


def test_duplicate_on_one_model_side_is_not_unique():
    raw = [("X", "A", "BV00001A（利旧）")]
    out = [("X", "BV00001A（利旧）"), ("X", "BV00001A")]
    assert audit.compare(raw, out)[0]["status"] == "multiple_models"


def test_mixed_case_needs_review_and_preserves_original_text():
    raw = [("A", "1", "GlV00201B"), ("A", "2", "GLV00201B"), ("B", "3", "GlV00201B")]
    a, b, c = audit.compare(raw, [("A", "GLV00201B"), ("B", "GLV00201B")])
    assert a["text"] == "GlV00201B" and a["kind"] == "case"
    assert a["peers"] == b["peers"] == ["1", "2"]
    assert c["tags"] == ["GLV00201B"]
    assert c["raw_models"] == 0 and c["single_models"] == [1]
    assert c["status"] == "base_only"


def test_case_selection_is_ascii_only_and_keeps_suspicious_valve_text():
    assert audit.candidate("GlV00201B")
    assert audit.candidate("BV")
    assert audit.candidate("BV00201EL")
    assert not audit.candidate("FBV00201")
    assert not audit.candidate("PG-02002")
    assert not audit.candidate("BⅤ00201")


def test_consistent_return_is_not_signoff(tmp_path, monkeypatch):
    import json

    source, export, target = (tmp_path / x for x in ("a.dxf", "a_Data.xml", "r.json"))
    source.write_bytes(b"original")
    export.write_bytes(b"diagram")
    args = [str(source), str(export), "--out", str(target)]
    monkeypatch.setattr(
        audit, "observe", lambda *_: audit.compare([("a", "A", "BV00001")], [("a", "BV00001")])
    )
    assert audit.main(args) == 0
    result = json.loads(target.read_text(encoding="utf8"))
    assert result["approved"] is False and result["counts"] == {"same_name": 1}
    assert len(set(result["inputs"])) == 2 and all(len(x) == 64 for x in result["inputs"])
    assert audit.main(args) == 2
    assert json.loads(target.read_text(encoding="utf8")) == result


@pytest.mark.parametrize("raw", [[], [("a", "A", "BV101")], [("a", "A", "BV00201A/B")]])
def test_no_complete_single_names_remains_open(raw, tmp_path, monkeypatch):
    source, export, target = (tmp_path / x for x in ("a.dxf", "a_Data.xml", "r.json"))
    source.write_bytes(b"original")
    export.write_bytes(b"diagram")
    monkeypatch.setattr(audit, "observe", lambda *_: audit.compare(raw, [("a", "BV101")]))
    assert audit.main([str(source), str(export), "--out", str(target)]) == 1


def test_replaced_source_and_missing_input_leave_no_report(tmp_path, monkeypatch):
    source, export, target = (tmp_path / x for x in ("a.dxf", "a_Data.xml", "r.json"))
    source.write_bytes(b"original")
    args = [str(source), str(export), "--out", str(target)]
    assert audit.main(args) == 2 and not target.exists()
    export.write_bytes(b"diagram")

    def replace(*_):
        source.write_bytes(b"changed")
        return []

    monkeypatch.setattr(audit, "observe", replace)
    assert audit.main(args) == 2 and not target.exists()


def test_plain_name_cannot_hide_a_second_annotated_model():
    raw = [("x", "A", "GLV00001")]
    made = [("x", "GLV00001"), ("x", "GLV00001（利旧）")]
    row, = audit.compare(raw, made)
    assert row["status"] == "multiple_models"
    assert row["related_models"] == [2]
    assert row["raw_models"] == 1


def test_combined_model_overlap_does_not_certify_a_plain_name():
    row, = audit.compare([("x", "A", "BV00002B")], [("x", "BV00002B"), ("x", "BV00002A~D")])
    assert row["status"] == "multiple_models"
    assert row["related_models"] == [2]


def test_annotated_or_mixed_case_model_does_not_count_as_a_literal_match():
    row, = audit.compare([("x", "A", "GLV00002B")], [("x", "GlV00002B")])
    assert row["related_models"] == [1]
    assert row["status"] == "variant_only"
    assert row["single_models"] == [0]


@pytest.mark.parametrize("label", ["BV 123", "GLV-123", "BV00123AB", "BV０１２３４", "BV/GLV"])
def test_incomplete_or_unsupported_text_is_visible(label):
    assert audit.candidate(label)
    assert audit.interpret(label) is None


@pytest.mark.parametrize("label", ["BODY", "FBV00001", "GLVENDOR"])
def test_no_partial_valve_inside_another_device_code(label):
    assert not audit.candidate(label)


def test_bad_document_and_wrong_inputs_refused_without_writing(tmp_path):
    export = tmp_path / "one_Data.xml"
    export.write_text("<Container>", encoding="utf8")
    source = tmp_path / "one.dxf"
    source.write_text("bad", encoding="utf8")
    path = tmp_path / "report.json"
    assert audit.main([str(source), str(export), "--out", str(path)]) == 2
    assert not path.exists()
    other = tmp_path / "second.dxf"
    other.write_text("other", encoding="utf8")
    assert audit.main([str(other), str(export), "--out", str(path)]) == 2
    assert not path.exists()
