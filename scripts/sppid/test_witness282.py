"""Synthetic regression cases for the #282 source and proof comparison."""

from collections import Counter
from copy import deepcopy

import pair282 as qa
import pytest
import witness282 as w


def source(*texts):
    return [[s, 10.0, 20.0, "TEXT", str(n), str(n), "", "0"] for n, s in enumerate(texts, 1)]


@pytest.mark.parametrize(
    "text,kind",
    [
        ("PU-12345", "tag"),
        ("PSV1234567A", "tag"),
        ("SV-12345A/B", "group"),
        ("X-12345A/B/C/D", "group"),
        ("1234567B", "suffix"),
        ("1234567", "numeric"),
        ("80-AA-1234567-X2", "line"),
        ("100-WTR-1234567-A1-K99", "line"),
        ("2026.12.22", None),
        ("12345", None),
        ("123456789", None),
        ("10 MPa", None),
        ("P-12345 injection", None),
        ("X-12345A/", None),
        ("X-12345A/B/", None),
        ("阀门", None),
        ("X-１２３４５", "tag"),
    ],
)
def test_source_clues_are_full_text_only(text, kind):
    assert w.classify(text) == kind


def test_title_number_never_becomes_an_object():
    assert not w.clues(source("D-12345", "P-99999"), "D-12345", "P-99999")


def test_distinct_handles_and_occurrences():
    text = source("PV-12345", "PV-12345")
    hits = w.clues(text, "D", "T")
    assert [v["handle"] for v in hits] == ["1", "2"]
    assert [v["text"] for v in hits] == ["PV-12345", "PV-12345"]
    assert not any(v.get("approved") for v in hits)


@pytest.mark.parametrize("index,value", [(0, 0), (1, float("inf")), (2, True), (3, "LINE"), (4, "")])
def test_incomplete_source_rejected(index, value):
    data = source("PC-12345")
    data[0][index] = value
    with pytest.raises(ValueError):
        w.clues(data, "D", "T")


def test_repeated_handles_rejected_even_on_ignored_text():
    data = source("PC-12345", "Title")
    data[1][4] = data[0][4]
    with pytest.raises(ValueError):
        w.clues(data, "D", "Title")


def test_separators_cannot_erase_suffix_or_zeroes():
    assert w.key("PV-00123A") == w.key("PV00123A")
    assert w.key("PV-00123A") != w.key("PV-123A")
    assert w.key("PV-00123A") != w.key("PV-00123B")
    assert w.key("PV-00123A/B") != w.key("PV-00123AB")
    assert w.key("PV-00123A") != w.key("pv-00123A")


def test_repeats_are_reviewed_and_not_silently_merged():
    clues = w.clues(source("PV-12345", "PV-12345", "PV12346", "PV12347"), "D", "T")
    actual = {"M1": "PV12345", "M2": "PV12346", "M3": "PV-12346"}
    before = deepcopy(clues)
    result = w.compare(clues, actual)
    assert Counter(r["status"] for r in result["rows"]) == {"multiple": 3, "absent": 1}
    assert not result["approved"] and clues == before


def test_normalized_name_is_not_an_engineering_approval():
    clues = w.clues(source("PV-12345", "SV-12346", "P-12347A/B", "1234567A"), "D", "T")
    result = w.compare(clues, {"M1": "PV12345", "M2": "SV-12346", "M3": "P-12347A"})
    assert [r["status"] for r in result["rows"]] == ["separator", "literal", "absent", "partial"]
    assert result["unused"] == ["M3"]
    assert not result["approved"]


def test_unknown_classification_rejected():
    row = w.clues(source("X-12345"), "D", "T")[0]
    row["kind"] = "numeric"
    with pytest.raises(ValueError):
        w.compare([row], {})


def test_blind_status_cannot_be_derived_from_a_filename():
    assert w.exposure({"X", "Y"}, {"X", "Y", "Pilot"}) == {
        "known": 2,
        "seen": 2,
        "unseen": 0,
        "blind_verified": False,
    }
    assert w.exposure({"X", "Y"}, {"X"})["blind_verified"] is False
    with pytest.raises(ValueError):
        w.exposure(set(), {"X"})


def test_binding_requires_live_unique_identity():
    links = {"R": (3, "M", "R")}
    live = {3: [77]}
    attrs = {3: [("M", "R", "Symbol")]}
    w.check_links(links, live, attrs)
    for bad in [{}, {3: [77, 77]}, {4: [77]}]:
        with pytest.raises(ValueError):
            w.check_links(links, bad, attrs)
    for bad in [{}, {3: [("N", "R", "Symbol")]}, {3: attrs[3] * 2}, {3: [("M", "S", "Symbol")]}]:
        with pytest.raises(ValueError):
            w.check_links(links, live, bad)


def test_stale_or_incomplete_output_roster_is_rejected():
    with pytest.raises(ValueError):
        w.proof_files("F01", {"F01.pid": "a" * 64})
    expected = {"F01" + ext: "a" * 64 for ext in w.SUFFIXES}
    assert len(w.proof_files("F01", expected)) == 5
    for bad in [{**expected, "extra": "a" * 64}, {**expected, "F01.pid": "X" * 64}]:
        with pytest.raises(ValueError):
            w.proof_files("F01", bad)


def make_model():
    from xml.etree.ElementTree import fromstring

    return fromstring("""
    <Container DocUID="D" DocName="F01" Plant="A">
      <PIDDrawing><IObject UID="D" Name="F01"/></PIDDrawing>
      <PIDRepresentation><IObject UID="R"/><IDrawingRepresentation GraphicOID="7"/></PIDRepresentation>
      <PIDInstrument><IObject UID="M" Name="PT-12345"/></PIDInstrument>
      <PIDProcessPoint><IObject UID="N"/></PIDProcessPoint>
      <Rel><IObject UID="L"/><IRel DefUID="DrawingItems" UID1="R" UID2="M"/></Rel>
      <Rel><IObject UID="K"/><IRel DefUID="DwgRepresentationComposition" UID1="D" UID2="R"/></Rel>
      <Rel><IObject UID="J"/><IRel DefUID="Example" UID1="M" UID2="N"/></Rel>
    </Container>
    """)


def test_drawing_is_not_a_model_and_direction_is_preserved():
    result = w.model_view(make_model(), "F01")
    assert result["names"] == {"M": "PT-12345"}
    assert result["edges"] == [("Example", "M", "N")]
    assert result["links"] == {"R": (7, "M", "R")}
    assert result["classes"] == {"M": "PIDInstrument", "N": "PIDProcessPoint"}


@pytest.mark.parametrize(
    "change", ["owner", "missing", "duplicate", "target", "document", "oid", "reverse"]
)
def test_model_rejects_invalid_wiring(change):
    doc = make_model()
    if change == "owner":
        doc[4].find("IRel").set("UID2", "R")
    elif change == "missing":
        doc.remove(doc[5])
    elif change == "duplicate":
        doc.append(deepcopy(doc[2]))
    elif change == "target":
        doc[6].find("IRel").set("UID2", "X")
    elif change == "document":
        doc.set("DocUID", "M")
    elif change == "oid":
        doc[1].find("IDrawingRepresentation").set("GraphicOID", "1.5")
    else:
        doc[5].find("IRel").attrib.update(UID1="R", UID2="D")
    with pytest.raises(ValueError):
        w.model_view(doc, "F01")


def test_relationship_removal_and_reassignment_change_expected_view():
    doc = make_model()
    result = w.model_view(doc, "F01")
    doc.remove(doc[6])
    with pytest.raises(ValueError):
        w.check_model(w.model_view(doc, "F01"), result["links"], 2, 1)
    doc = make_model()
    doc[4].find("IRel").set("UID2", "N")
    with pytest.raises(ValueError):
        w.check_model(w.model_view(doc, "F01"), result["links"], 2, 1)


def test_proof_rejects_non_text_hash_and_path():
    expected = {"F01" + ext: "a" * 64 for ext in w.SUFFIXES}
    with pytest.raises(ValueError):
        w.proof_files("F01", {**expected, "F01.pid": None})
    with pytest.raises(ValueError):
        w.proof_files("../F01", {"../F01" + ext: "a" * 64 for ext in w.SUFFIXES})


def test_side_changes_of_source_must_not_drop_sheets():
    assert w.membership(
        {"a": {"scope": "process"}, "b": {"scope": "flow"}, "c": {"scope": "excluded"}},
        {"a", "b", "c"},
        (1, 1, 1),
    ) == ["a", "b"]
    for value in ("pending", "excluded", "principle"):
        with pytest.raises(ValueError):
            w.membership(
                {"a": {"scope": "process"}, "b": {"scope": value}, "c": {"scope": "excluded"}},
                {"a", "b", "c"},
                (1, 1, 1),
            )


def test_duplicate_order_or_wrong_control_is_not_a_pass():
    with pytest.raises(ValueError):
        w.check_links({"A": (7, "M", "R"), "B": (7, "N", "S")}, {7: [1]}, {7: [("M", "R", "Symbol")]})
    with pytest.raises(ValueError):
        w.check_links(
            {"A": (7, "M", "R"), "B": (8, "N", "R")},
            {7: [1], 8: [1]},
            {7: [("M", "R", "Symbol")], 8: [("N", "R", "Symbol")]},
        )


def test_actual_five_proof_names_are_not_guessed():
    suffixes = [".pid", ".pidplot.pdf", "_Coverage.json", "_Data.xml", "_Meta.xml"]
    expected = {"F02-S010" + s: "b" * 64 for s in suffixes}
    assert w.proof_files("F02-S010", expected) == set(expected)
    incorrect = {k: v for k, v in expected.items() if not k.endswith(".pdf")}
    incorrect["F02-S010_wrong.pdf"] = "b" * 64
    with pytest.raises(ValueError):
        w.proof_files("F02-S010", incorrect)


def test_serialized_bindings_and_owner_reassignment():
    view = w.model_view(make_model(), "F01")
    w.check_model(view, {"R": [7, "M", "R"]}, 2, 1)
    for links in ({"R": [7, "N", "R"]}, {"R": [7, "M", "Q"]}, {"R": [8, "M", "R"]}, {"Q": [7, "M", "R"]}):
        with pytest.raises(ValueError):
            w.check_model(view, links, 2, 1)


def test_wrong_kind_or_caption_cannot_switch_input():
    rows = {"F01": {"scope": "flow", "source_number": "D", "source_title": "T"}}
    labels = source("D", "T", "P-12345")
    for value in [{"kind": "process", "labels": labels}, {"kind": "flow", "labels": labels[1:]}]:
        with pytest.raises(ValueError):
            w.source_view({"F01": value}, rows, set(rows))


def test_unit_rendering_keeps_line_size_grade_and_tail():
    assert w.line_key("80 mm-AA-1234567-X2") == "80-AA-1234567-X2"
    assert w.line_key("80 mm-AA-1234567-X2-K09") == "80-AA-1234567-X2-K09"
    for bad in ["80 in-AA-1234567-X2", "80-AA-1234567-X2 extra", "X-12345", "80 mm-AA-1234567-X2-"]:
        assert w.line_key(bad) is None
    inputs = w.clues(source("80-AA-1234567-X2", "80-AA-1234567-X3"), "D", "T")
    names = {"P": "80 mm-AA-1234567-X2", "Q": "80 mm-AA-1234567-X3"}
    result = w.compare(inputs, names, {"P": "PIDPipeline", "Q": "PIDPipingConnector"})
    assert [s["status"] for s in result["rows"]] == ["unit_hint", "absent"]
    assert result["unused"] == ["Q"] and not result["approved"]


def test_unit_clues_must_not_conflate_duplicate_lines():
    inputs = w.clues(source("80-AA-1234567-X2", "80-AA-1234567-X2"), "D", "T")
    names = {"P": "80 mm-AA-1234567-X2"}
    result = w.compare(inputs, names, {"P": "PIDPipeline"})
    assert all(row["status"] == "multiple" for row in result["rows"])


def test_title_block_project_code_does_not_count_as_tag():
    labels = source("ZZ00001", "XX00002", "YY00003")
    for label, key in zip(labels, ("项目编号", "工程号", "设备位号")):
        label[3] = "ATTRIB"
        label[6] = key
    assert [r["text"] for r in w.clues(labels, "D", "T")] == ["YY00003"]


def test_no_promotion_even_if_all_source_text_is_matched():
    text = w.clues(source("SV-12345"), "D", "T")
    assert w.compare(text, {"A": "SV-12345"})["approved"] is False


def test_different_parent_or_source_cannot_be_relabelled():
    item = {"kind": "process", "input": "a" * 64, "labels": source("T", "D"), "n": 2}
    origin = {"kind": "process", "dxf": "a" * 64, "dwg": "b" * 64}
    receipt = {"input": "b" * 64}
    w.check_source(item, origin, receipt)
    for bad, source_lock, proof in [
        (dict(item, input="c" * 64), origin, receipt),
        (item, dict(origin, kind="legend"), receipt),
        (item, origin, dict(receipt, input="a" * 64)),
    ]:
        with pytest.raises(ValueError):
            w.check_source(bad, source_lock, proof)


def test_missing_source_documents_cannot_be_signed():
    with pytest.raises(ValueError):
        w.check_source(
            {"kind": "flow", "input": None},
            {"kind": "flow", "dxf": None, "dwg": "b" * 64},
            {"input": "b" * 64},
        )


def test_fractional_or_false_oid_never_matches():
    view = w.model_view(make_model(), "F01")
    for oid in (7.0, True):
        with pytest.raises(ValueError):
            w.check_model(view, {"R": [oid, "M", "R"]}, 2, 1)


def test_wrong_representation_key_rejected_even_if_oid_matches():
    with pytest.raises(ValueError):
        w.check_links({"S": (3, "M", "R")}, {3: [77]}, {3: [("M", "R", "Symbol")]})


def test_partial_number_not_bound_as_a_model():
    text = w.clues(source("1234567A", "1234567"), "D", "T")
    result = w.compare(text, {"M": "1234567", "N": "1234567A"})
    assert result["unused"] == ["M", "N"]
    assert not any(z["models"] for z in result["rows"])


def test_wrong_pinned_source_does_not_write_report(tmp_path):
    files = []
    for name in ("source", "scope", "evidence", "lock"):
        path = tmp_path / (name + ".json")
        path.write_text("{}", encoding="utf-8")
        files.extend(["--" + name, str(path), "--" + name + "-sha", "0" * 64])
    proof = tmp_path / "proof1"
    proof.mkdir()
    output = tmp_path / "report.json"
    assert w.main(files + ["--batch", "1", "--out", str(output), "--proof", str(proof)]) == 2
    assert not output.exists()


def test_reject_transposed_identity_or_unknown_role():
    for attrs in [[("M", "R", "unknown")], [("R", "M", "Symbol")]]:
        with pytest.raises(ValueError):
            w.check_links({"R": (7, "M", "R")}, {7: [77]}, {7: attrs})


def test_check_source_confirms_frame_identity_without_unit_guessing():
    origin = {"kind": "process", "dxf": "a" * 64, "dwg": "b" * 64}
    item = {"kind": "process", "input": "a" * 64}
    with pytest.raises(ValueError):
        w.check_source(item, origin, {"input": "c" * 64})
    assert w.line_key("80 mm-ABC-1234567-X9") != w.line_key("080 mm-ABC-1234567-X9")
    assert w.line_key("80 mm-ABC-1234567-X9") != w.line_key("80 mm-ABC-1234567-X8")


def test_non_cad_numeric_attribute_cannot_contaminate_tag_results():
    labels = source("P-12345", "ZZ012345")
    labels[1][3] = "ATTRIB"
    labels[1][6] = "工程编号"
    assert len(w.clues(labels, "D", "T")) == 1


def test_wrong_document_title_and_erased_rows_fail_before_proof():
    token = "F01"
    inputs = {token: {"kind": "process", "labels": source("X", "Y")}}
    with pytest.raises(ValueError):
        w.source_view(
            inputs, {token: {"scope": "process", "source_number": "D", "source_title": "T"}}, set(inputs)
        )


def test_header_cannot_be_a_witness_instead_of_a_model():
    doc = make_model()
    doc[4].find("IRel").set("UID2", "D")
    with pytest.raises(ValueError):
        w.model_view(doc, "F01")


def test_extract_preserves_independent_attribute_handles(tmp_path):
    import ezdxf

    drawing = ezdxf.new()
    ms = drawing.modelspace()
    ms.add_text("PT-10001", dxfattribs={"insert": (11, 12)})
    drawing.blocks.new("TITLE")
    block = ms.add_blockref("TITLE", (0, 0))
    attr = block.add_attrib("项目号", "ZZ12345", (5, 6))
    filename = tmp_path / "F01.dxf"
    drawing.saveas(filename)
    origin = {"dxf": qa.sha(filename), "kind": "process", "count": 2}
    result = w.capture(filename, origin)
    assert result["n"] == 2 and result["input"] == origin["dxf"]
    assert result["labels"][1][4:7] == [attr.dxf.handle, block.dxf.handle, "项目号"]
    assert result["labels"][0][1:3] == [11, 12]
    assert len(w.clues(result["labels"], "D", "T")) == 1
    with pytest.raises(ValueError):
        w.capture(filename, dict(origin, count=3))
    with pytest.raises(ValueError):
        w.capture(filename, dict(origin, dxf="a" * 64))


def test_sealed_inventory_does_not_allow_swaps_or_unknown_kinds():
    lock = {"sheets": {"F01": {"kind": "process", "count": 2}}, "reserved": ["F01"]}
    rows = {"F01": {"scope": "process"}}
    src = {"F01": {"kind": "process", "n": 2}}
    w.validate_roster(lock, rows, src)
    for bad in (dict(lock, reserved=["F01", "F01"]), dict(lock, reserved=["F02-S088"])):
        with pytest.raises(ValueError):
            w.validate_roster(bad, rows, src)
    for kind in ("legend", "unknown"):
        with pytest.raises(ValueError):
            w.validate_roster(lock, rows, {"F01": {"kind": kind, "n": 2}})
    with pytest.raises(ValueError):
        w.validate_roster(lock, rows, {"F01": {"kind": "process", "n": 1}})


def test_unknown_excluded_kind_is_not_authorized():
    item = {"kind": "other", "count": 2}
    with pytest.raises(ValueError):
        w.validate_roster(
            {"sheets": {"F01": item}, "reserved": ["F01"]},
            {"F01": {"scope": "excluded"}},
            {"F01": {"kind": "other", "n": 2}},
        )


def test_non_pipeline_is_never_a_matching_line():
    item = w.clues(source("100-AA-1234567-X2"), "D", "T")
    result = w.compare(item, {"M": "100-AA-1234567-X2"}, {"M": "PIDInstrument"})
    assert result["rows"][0]["status"] == "absent" and result["unused"] == ["M"]


def test_same_count_different_relations_are_not_equal():
    doc = make_model()
    a = w.model_view(doc, "F01")
    doc[6].find("IRel").attrib.update(UID1="N", UID2="M")
    b = w.model_view(doc, "F01")
    assert len(a["edges"]) == len(b["edges"])
    assert qa.signature(a) != qa.signature(b)
    with pytest.raises(ValueError):
        w.check_edges(b, [("Example", "M", "N")])


def test_blind_or_released_lock_rejected():
    roster = {"F01": {"kind": "flow", "count": 1}}
    for field in ("blind_verified", "approved"):
        with pytest.raises(ValueError):
            w.validate_roster(
                {"sheets": roster, "reserved": ["F01"], field: True},
                {"F01": {"scope": "flow"}},
                {"F01": {"kind": "flow", "n": 1}},
            )
