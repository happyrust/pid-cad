"""Synthetic controls for the offline forward-publish assessment."""

from xml.etree import ElementTree as ET

import forward_publish_review as review
import pytest


def item(kind, uid, name="", payload=""):
    return f'<{kind}><IObject UID="{uid}" Name="{name}"/>{payload}</{kind}>'


def edge(kind, a, b, uid="e"):
    return f'<Rel><IObject UID="{uid}"/><IRel DefUID="{kind}" UID1="{a}" UID2="{b}"/></Rel>'


def drawing(*items):
    return ET.fromstring(
        '<Container DocUID="D">'
        + item("PIDDrawing", "D", "drawing")
        + "".join(items)
        + "</Container>"
    )


def pipe(tag="100 mm-PG-123-A"):
    return item("PIDPipeline", "line", tag)


def run():
    return item(
        "PIDPipingConnector",
        "segment",
        "100 mm-PG-123-A-100 mm-A--",
        '<IPipeCrossSectionItem NominalDiameter="100 mm"/><IPipingSpecifiedItem PipingMaterialsClass="A"/>',
    )


def test_membership_requires_real_run_and_correct_direction():
    result = review.inspect(
        drawing(pipe(), run(), edge("PipingConnectors", "segment", "line"))
    )
    assert result["counts"] == {"PIDPipeline": 1}
    assert result["lines_without_members"] == 0
    assert result["tagged"][0]["line_diameters"] == ["100 mm"]
    result = review.inspect(drawing(pipe(), run()))
    assert result["lines_without_members"] == 1
    assert "unattached_pipeline" in result["holds"]
    with pytest.raises(ValueError):
        review.inspect(
            drawing(pipe(), run(), edge("PipingConnectors", "line", "segment"))
        )


def test_same_tag_in_two_classes_is_separate_but_duplicates_cannot_be_merged():
    part = item("PIDPipingComponent", "v1", "P-007")
    other = item("PIDInstrument", "i1", "P-007")
    inv = review.inspect(drawing(part, other, item("PIDSignalPort", "s", "1")))
    assert sum(inv["counts"].values()) == 2
    assert not inv["duplicates"]
    extra = item("PIDPipingComponent", "v2", "P-007")
    duplicate = review.inspect(drawing(part, other, extra))
    assert duplicate["duplicates"] == 1 and duplicate["duplicate_items"] == 2
    assert "duplicate_tag" in duplicate["holds"]


def test_foreign_uid_or_many_parents_rejected():
    with pytest.raises(ValueError):
        review.inspect(drawing(pipe(), edge("PipingConnectors", "missing", "line")))
    with pytest.raises(ValueError):
        review.inspect(
            drawing(
                pipe(),
                run(),
                item("PIDPipeline", "line2", "L2"),
                edge("PipingConnectors", "segment", "line"),
                edge("PipingConnectors", "segment", "line2", "other"),
            )
        )


def test_blank_equipment_and_missing_pressure_are_never_accepted():
    root = drawing(
        item("PIDMechanicalEquipment", "p"),
        item(
            "PIDInlineInstrument",
            "i",
            "PSV-001",
            '<INamedInstrument MeasuredVariable="PSV" InstrTagSequenceNo="001"/>',
        ),
    )
    result = review.inspect(root)
    assert {
        "equipment_without_tag",
        "missing_set_pressure",
        "unrepresented_tag",
    } <= set(result["holds"])


def test_silent_loss_of_attribute_and_missing_scope_rejected():
    rec = review.inspect(
        drawing(
            item(
                "PIDInlineInstrument",
                "i",
                "PSV-001",
                '<IPressureReliefItem ReliefPressure="1.1 MPa"/>',
            )
        )
    )
    assert "tag_fields_inconsistent" in rec["holds"]
    assert "missing_set_pressure" not in rec["holds"]
    assert rec["tagged"][0]["pressure"] == "1.1 MPa"
    with pytest.raises(ValueError):
        review.assess({}, [])
    with pytest.raises(ValueError):
        review.assess({"only": rec}, ["only", "missing"])


def test_rejected_identity_cannot_be_overridden_by_an_empty_list():
    bad = review.inspect(drawing(pipe()))
    rep = review.assess({"S1": bad}, ["S1"])
    assert rep["held"] == 1 and rep["eligible"] == 0 and not rep["external_acceptance"]
    assert rep["sheets"] == 1 and rep["tag_count"] == 1
    with pytest.raises(ValueError):
        review.assess({"S1": bad}, ["S1", "S1"])


def test_representation_must_belong_to_the_right_sheet_and_model():
    good = drawing(
        item("PIDPipingComponent", "t", "BV001"),
        item("PIDRepresentation", "r", "", '<IDrawingRepresentation GraphicOID="12"/>'),
        edge("DwgRepresentationComposition", "D", "r", "a"),
        edge("DrawingItems", "r", "t", "b"),
    )
    assert not review.inspect(good)["holds"]
    good.find("Rel/IRel").set("UID1", "t")
    with pytest.raises(ValueError):
        review.inspect(good)


def test_exclude_labels_from_inventory_without_erasing_empty_sheets():
    result = review.inspect(
        drawing(
            item("PIDPipingPort", "s", "1"),
            item("PIDSignalConnector", "z"),
            item("PIDBranchPoint", "b", "123"),
            item("PIDPipingConnector", "r", "100 mm-PG-123-A"),
        )
    )
    assert not result["tagged"] and "no_tagged_objects" in result["holds"]


def test_pressure_prefix_or_unit_is_not_a_matching_rule():
    root = drawing(
        item(
            "PIDInlineInstrument",
            "x",
            "PSV-014",
            '<INamedInstrument MeasuredVariable="PSV" InstrTagSequenceNo="014"/><IPressureReliefItem ReliefPressure="1.0 MPa"/>',
        )
    )
    result = review.inspect(root)
    assert "missing_set_pressure" not in result["holds"]
    assert "tag_fields_inconsistent" not in result["holds"]
    root.find("PIDInlineInstrument/INamedInstrument").set("InstrTagSequenceNo", "14")
    assert "tag_fields_inconsistent" in review.inspect(root)["holds"]


def test_invalid_sheet_or_inconsistent_evidence_never_writes_a_report(tmp_path):
    import json

    source = tmp_path / "case"
    source.mkdir()
    names = tmp_path / "sheets.json"
    dest = tmp_path / "report.json"
    args = [
        "--root",
        str(source),
        "--sheets",
        str(names),
        "--probe",
        str(tmp_path / "reader"),
        "--plant",
        "P01",
        "--out",
        str(dest),
    ]
    for cases in [[], [".."], ["a", "a"], ["a"], ["a", "A"], ["a/b"]]:
        names.write_text(json.dumps(cases))
        assert review.main(args) == 2
        assert not dest.exists()


def test_bad_pressure_or_wrong_equipment_segments_cannot_pass():
    for value in [
        "-1 MPa",
        "0 MPa",
        "1.2",
        "1.0 kPa",
        "1-3 MPa",
        "NaN MPa",
        "1.1 MPag",
    ]:
        attrs = '<INamedInstrument MeasuredVariable="PSV" InstrTagSequenceNo="007"/>'
        attrs += f'<IPressureReliefItem ReliefPressure="{value}"/>'
        result = review.inspect(
            drawing(item("PIDInlineInstrument", "i", "PSV-007", attrs))
        )
        assert "check_pressure_unit_or_value" in result["holds"]
    eq = item(
        "PIDProcessVessel",
        "eq",
        "V-01B",
        '<INamedEquipment EquipPrefix="V" EquipSeqNo="01" EquipSuff="A"/>',
    )
    assert "tag_fields_inconsistent" in review.inspect(drawing(eq))["holds"]


def test_same_file_inventory_not_fresh_evidence(tmp_path):
    from pathlib import Path

    root = tmp_path / "batch"
    data = root / "sheet" / "out"
    data.mkdir(parents=True)
    for suffix in review.SUFFIXES:
        (data / ("sheet" + suffix)).write_bytes(b"irrelevant")
    (data.parent / "summary.json").write_text('{"files_sha256": {}}')
    with pytest.raises(ValueError, match="manifest"):
        review.verify_sheet(data.parent, "sheet", Path("none"), "P01")


def test_unpaired_issued_line_and_blank_safety_tag_are_visible():
    unnamed = item(
        "PIDInlineInstrument",
        "i",
        "",
        '<INamedInstrument MeasuredVariable="PSV" InstrTagSequenceNo="007"/>',
    )
    report = review.inspect(drawing(unnamed, pipe()))
    assert set(report["holds"]) >= {
        "instrument_sequence_without_tag",
        "unattached_pipeline",
    }


def test_public_outputs_do_not_include_original_values(tmp_path, monkeypatch, capsys):
    import json

    root = tmp_path / "batch"
    root.mkdir()
    names = tmp_path / "sheets.json"
    names.write_text('["sheet"]')
    path = tmp_path / "private.json"
    fake = review.inspect(drawing(item("PIDProcessEquipment", "A", "P-222")))

    def audit(*_):
        return {
            "sheets": {"sheet": fake},
            "summary": review.assess({"sheet": fake}, ["sheet"]),
        }

    monkeypatch.setattr(review, "audit", audit)
    args = [
        "--root",
        str(root),
        "--sheets",
        str(names),
        "--plant",
        "P01",
        "--probe",
        "probe",
        "--out",
        str(path),
    ]
    assert review.main(args) == 1
    initial = path.read_bytes()
    assert json.loads(initial)["sheets"]["sheet"]["tagged"][0]["tag"] == "P-222"
    assert "P-222" not in capsys.readouterr().out
    assert review.main(args) == 2 and path.read_bytes() == initial


@pytest.mark.parametrize(
    "field,value",
    [
        ("strict_pairs_checked", 0),
        ("plots_checked", True),
        ("checks_by_sheet", {"D": {"strict_vendor": "failed", "plot": "passed"}}),
        ("checks_by_sheet", {"X": {"strict_vendor": "passed", "plot": "passed"}}),
        ("checks_by_sheet", {"D": {"strict_vendor": "passed", "plot": "failed"}}),
    ],
)
def test_failed_or_wrong_sheet_receipt_cannot_override_readback(field, value):
    good = {
        "strict_pairs_checked": 1,
        "plots_checked": 1,
        "checks_by_sheet": {"D": {"strict_vendor": "passed", "plot": "passed"}},
    }
    review.check_receipt(good, "D")
    with pytest.raises(ValueError):
        review.check_receipt({**good, field: value}, "D")


def test_nonfinite_pressure_is_not_accepted():
    value = "9" * 400 + " MPa"
    attrs = '<INamedInstrument MeasuredVariable="PSV" InstrTagSequenceNo="024"/>'
    attrs += f'<IPressureReliefItem ReliefPressure="{value}"/>'
    assert (
        "check_pressure_unit_or_value"
        in review.inspect(drawing(item("PIDInlineInstrument", "i", "PSV-024", attrs)))[
            "holds"
        ]
    )


def test_reused_document_across_names_is_not_an_extra_sheet():
    inv = review.inspect(drawing(pipe()))
    with pytest.raises(ValueError, match="reused document"):
        review.assess({"A": inv, "B": inv}, ["A", "B"])


def test_tag_not_in_document_representations_is_a_hold():
    data = drawing(
        item("PIDPipingComponent", "x", "GV002"),
        item("PIDPipingComponent", "z", "GV009"),
        item("PIDRepresentation", "r", "", '<IDrawingRepresentation GraphicOID="23"/>'),
        edge("DwgRepresentationComposition", "D", "r", "e1"),
        edge("DrawingItems", "r", "z", "e2"),
    )
    assert review.inspect(data)["holds"]["unrepresented_tag"] == 1


@pytest.mark.parametrize("bad", [None, False, {}, 0, ""])
def test_only_a_list_can_certify_that_nothing_was_skipped(bad):
    with pytest.raises(ValueError):
        review.check_coverage({"skipped_items": bad})
    review.check_coverage({"skipped_items": []})
    review.check_coverage({"skipped_items": [{"reason": "unrecognized"}]})


@pytest.mark.parametrize("bad", ["", "   ", ".", "..", "a/b", "a\\b", "a:stream", "D."])
def test_sheet_stem_is_an_unambiguous_local_file_name(bad):
    with pytest.raises(ValueError):
        review.check_scope([bad])
    review.check_scope(["D-1", "第二张"])


@pytest.mark.parametrize("bad", [["A", "a"], ["same", "same"], [], [None], ["A", 1]])
def test_scope_cannot_be_empty_or_ambiguous_on_windows(bad):
    with pytest.raises(ValueError):
        review.check_scope(bad)


def test_safety_pressure_on_an_unconfirmed_instrument_is_held():
    data = drawing(
        item(
            "PIDInstrument",
            "i",
            "PSV-001",
            '<INamedInstrument MeasuredVariable="PSV" InstrTagSequenceNo="001"/>'
            '<IPressureReliefItem ReliefPressure="1.250 MPa"/>',
        )
    )
    assert "check_pressure_owner" in review.inspect(data)["holds"]


def test_no_pressure_for_a_different_tag_or_blank_name():
    for tag in ("PI-001", ""):
        elem = item(
            "PIDInlineInstrument",
            "i",
            tag,
            '<INamedInstrument MeasuredVariable="PI" InstrTagSequenceNo="001"/>'
            '<IPressureReliefItem ReliefPressure="1.250 MPa"/>',
        )
        assert "check_pressure_owner" in review.inspect(drawing(elem))["holds"]


def test_duplicate_or_unrelated_pressure_does_not_reach_tagged_inventory():
    root = drawing(
        item(
            "PIDPipingComponent",
            "p",
            "T-1",
            '<IPressureReliefItem ReliefPressure="1.0 MPa"/>',
        )
    )
    assert "check_pressure_owner" in review.inspect(root)["holds"]
