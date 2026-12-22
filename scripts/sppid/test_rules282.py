"""Synthetic controls for independent #282 source rules and valve paths."""

import pytest
import rules282 as r


def test_suffix_not_part_of_serial():
    result = r.parts("BV0103201A")
    assert result == {
        "prefix": "BV",
        "digits": "0103201",
        "unit": "01",
        "section": "03",
        "equipment": "2",
        "serial": "01",
        "suffix": "A",
    }
    assert r.parts("GLV-0001002B")["section"] == "01"
    assert r.parts("BV0103201")["suffix"] == ""
    assert r.parts("BV34001")["serial"] is None
    assert r.parts("BV34001")["digits"] == "34001"
    assert r.parts("BV-0103201A/B") is None


@pytest.mark.parametrize(
    "word", ["", "1234567A", "BV123", "BV999999999", "BV 1234567!", "BV1234567AB", "BV-1234A and B"]
)
def test_not_an_entire_tag(word):
    assert r.parts(word) is None


def test_line_keeps_multidigit_pressure_and_insulation():
    line = r.line("80-PG-5501108-A10-EH50")
    assert line["pressure"] == "10" and line["material"] == "A"
    assert line["insulation"] == "EH" and line["thickness"] == "50"
    assert r.line("80 mm-PG-5501108-A10-EH50") == line
    assert r.line("80 in-PG-5501108-A10-EH50") is None
    assert r.line("50-TWO-2394-B11")["sequence"] == "2394"
    assert r.line("100-PG-0101103-B5-P40")["diameter"] == "100"


def test_per_legend_conflicts_are_visible():
    values = [
        {"family": f, "category": c, "code": code, "meaning": meaning}
        for f, c, code, meaning in [
            ("W", "material", "A", "A1"),
            ("F02", "material", "A", "A2"),
            ("F04", "material", "A", "A3"),
            ("F02", "valve", "PV", "one"),
            ("F02", "instrument", "PV", "two"),
            ("F02", "valve", "PSV", "one"),
            ("F02", "valve", "PSV", "two"),
        ]
    ]
    assert r.resolve(values, "F02", "material", "A") == ("local", ["A2"])
    assert r.resolve(values, "F01", "material", "A") == ("word", ["A1"])
    assert r.resolve(values, "F03", "valve", "PV") == ("unknown", [])
    assert r.resolve(values, "F02", "instrument", "PV") == ("local", ["two"])
    assert r.resolve(values, "F02", "valve", "PSV") == ("ambiguous", ["one", "two"])


def test_graph_port_identity_and_two_sides():
    cases = [
        ("DwgRepresentationComposition", "D", "R"),
        ("DrawingItems", "R", "V"),
        ("PipingPortComposition", "P1", "V"),
        ("PipingPortComposition", "P2", "V"),
        ("PipingEnd1Conn", "P1", "C1"),
        ("PipingEnd2Conn", "P2", "C2"),
        ("PipingConnectors", "C1", "L"),
        ("PipingConnectors", "C2", "L"),
    ]
    kinds = {
        "D": "PIDDrawing",
        "V": "PIDPipingComponent",
        "P1": "PIDPipingPort",
        "P2": "PIDPipingPort",
        "C1": "PIDPipingConnector",
        "C2": "PIDPipingConnector",
        "L": "PIDPipeline",
        "R": "PIDRepresentation",
    }
    assert r.topology(kinds, cases, "V")["state"] == "two_ends"
    assert r.topology(kinds, cases[:-3] + cases[-2:], "V")["state"] == "incomplete"
    assert r.topology(kinds, cases + [cases[4]], "V")["state"] == "ambiguous"
    loop = cases[:5] + [("PipingEnd2Conn", "P2", "C1")] + cases[6:]
    assert r.topology(kinds, loop, "V")["state"] == "same_connector"
    fitting = cases[:4] + [("PipingTapOrFitting", i, "C1") for i in ("P1", "P2")] + cases[6:]
    assert r.topology(kinds, fitting, "V")["state"] == "inline_tap"
    with pytest.raises(ValueError):
        r.topology(kinds, cases + [("DrawingItems", "R", "missing")], "V")


def test_word_reader_rejects_wrong_container(tmp_path):
    file = tmp_path / "test.doc"
    file.write_bytes(b"not doc")
    with pytest.raises(ValueError):
        r.read_word(file)


def test_aligned_legend_labels_keep_provenance_and_do_not_merge_sections():
    labels = [
        ["工艺及仪表符号标识", 88, 9, "TEXT", "A"],
        ["压力等级代号", 22, 30, "TEXT", "B"],
        ["11 2.5MPa", 33.3, 22.6, "TEXT", "C"],
        ["PV 清管阀", 6.9, 65, "TEXT", "D"],
        ["PV", 25.9, 45.2, "TEXT", "E"],
        ["压力调节阀", 28.9, 45.2, "TEXT", "F"],
        ["PSV 安全阀", 6.9, 66, "TEXT", "G"],
        ["PSV 梭式泄压阀", 6.9, 67, "TEXT", "H"],
    ]
    values = r.legend_rules("A", "sheet", labels, [0, 0, 100, 100], "process")
    assert r.resolve(values, "A", "pressure", "11") == ("local", ["2.5MPa"])
    assert r.resolve(values, "A", "valve", "PV") == ("local", ["清管阀"])
    assert r.resolve(values, "A", "instrument", "PV") == ("local", ["压力调节阀"])
    assert r.resolve(values, "A", "valve", "PSV")[0] == "ambiguous"
    assert next(v["anchors"] for v in values if v["category"] == "instrument") == ["E", "F"]
    assert r.resolve(values, "B", "pressure", "11") == ("unknown", [])


def test_different_pressure_mapping_and_width():
    water = [
        ["11", 28, 67.4, "TEXT", "1"],
        ["1.6MPa", 32.8, 67.4, "TEXT", "2"],
        ["BV", 10.7, 64.6, "TEXT", "3"],
        ["球阀", 15.5, 64.7, "TEXT", "4"],
    ]
    values = r.legend_rules("B", "s", water, [0, 0, 100, 100], "water")
    assert r.resolve(values, "B", "pressure", "11") == ("local", ["1.6MPa"])
    assert r.resolve(values, "B", "valve", "BV") == ("local", ["球阀"])
    assert r.parts("BV34001")["unit"] is None
    with pytest.raises(ValueError):
        r.legend_rules("B", "s", water, [0, 0, 0, 100], "water")


def test_ambiguous_alignment_does_not_pick_first():
    labels = [
        ["11", 28, 67.4, "TEXT", "1"],
        ["1.6MPa", 32.8, 67.4, "TEXT", "2"],
        ["2.5MPa", 32.8, 67.4, "TEXT", "3"],
    ]
    assert (
        r.resolve(r.legend_rules("B", "s", labels, [0, 0, 100, 100], "water"), "B", "pressure", "11")[0]
        == "ambiguous"
    )


def test_word_table_and_suffix_rules_keep_text():
    data = [
        "序号|设备符号|设备名称|序号|设备符号|设备名称||1|AC|空气冷却器|2|BV|球阀||",
        "相同规格型号的阀门，在阀门序号后加A/B/C/……区分。",
        "常压（Class150）|0||1.0MPa（Class150）|1||",
    ]
    rules = r.word_rules(data)
    assert r.resolve(rules, "other", "valve", "BV") == ("word", ["球阀"])
    assert r.resolve(rules, "other", "pressure", "0")[1] == ["常压（Class150）"]
    assert any(z["category"] == "suffix" and z["meaning"] == data[1] for z in rules)


def test_hints_are_never_substituted_for_source_and_unmatched_is_neutral():
    result = r.compare_valve(
        {"type": "Ball valve", "diameter": "4 in", "state": "two_ends", "lines": ["L", "L"]}, []
    )
    assert result["status"] == "unpaired" and not result["approved"]
    a = {"type": "Ball valve", "diameter": "4 in", "state": "two_ends", "lines": ["L", "L"]}
    b = {**a, "state": "inline_tap"}
    assert r.compare_valve(a, [b])["attachment"] == "different"
    assert r.compare_valve(a, [b])["lines"] == "same"
    assert r.compare_valve(a, [b, b])["status"] == "ambiguous"
    assert r.compare_valve(a, [{**a, "diameter": "6 in"}])["diameter"] == "different"
    assert r.compare_valve(a, [{**a, "lines": ["L", ""]}])["lines"] == "unknown"
    assert r.compare_valve(a, [{**a, "lines": ["K", "K"]}])["lines"] == "different"


def test_duplicate_candidates_never_force_an_attachment():
    with pytest.raises(ValueError):
        r.topology(
            {"C": "PIDPipingComponent", "P": "PIDPipingPort", "K": "PIDPipeline"},
            [("PipingPortComposition", "P", "C"), ("PipingEnd1Conn", "P", "K")],
            "C",
        )


def test_no_manual_acceptance_when_both_empty():
    item = {"type": "", "diameter": "", "state": "incomplete", "lines": []}
    rec = r.compare_valve(item, [item])
    assert all(rec[q] == "unknown" for q in ("type", "diameter", "attachment", "lines"))
    assert rec["approved"] is False


def test_local_legend_present_twice_is_one_meaning_with_two_sources():
    row = {"category": "valve", "code": "BV", "meaning": "球阀", "family": "F01"}
    assert r.resolve([row, row], "F01", "valve", "BV") == ("local", ["球阀"])
    assert r.resolve([row], "F02", "valve", "BV") == ("unknown", [])


def test_source_suffix_catalogue_keeps_different_lengths_and_occurrences():
    labels = [
        ["BV-0103201A", 1, 2, "TEXT", "1"],
        ["BV0103201B", 3, 4, "TEXT", "2"],
        ["BV34001", 4, 5, "TEXT", "3"],
        ["80-PG-0103201-A10-EH50", 6, 7, "TEXT", "4"],
        ["1.虚线表示已建，实线表示新建。", 5, 8, "MTEXT", "5"],
    ]
    data = r.annotations(labels)
    assert [x["suffix"] for x in data["tags"]] == ["A", "B", ""]
    assert [x["handle"] for x in data["tags"]] == ["1", "2", "3"]
    assert data["tags"][2]["serial"] is None
    assert data["lines"][0]["pressure"] == "10"
    assert data["notes"][0]["handle"] == "5"
    with pytest.raises(ValueError):
        r.annotations(labels + [labels[1]])


def test_matched_valve_requires_same_full_tag_and_one_candidate():
    assert r.tag_key("BV-0103201A") == "BV0103201A"
    assert r.tag_key("BV-0103201A") != r.tag_key("BV-0103201B")
    assert r.tag_key("BV34001") != r.tag_key("BV0034001")
    assert r.tag_key("BV12345A/B") is None
    assert r.tag_key("bv0103201") is None


def test_legend_has_to_witness_layout():
    assert r.layout(["设备代号", "连接线图例代号", "仪表代号", "阀门编号"]) == "water"
    assert r.layout(["主要设备及阀门代号", "后缀代号", "介质代号"]) == "process"
    assert r.layout(["设备代号", "球阀"]) is None


def test_valve_result_keeps_serial_and_name_when_graph_is_incomplete():
    from xml.etree import ElementTree as et

    doc = et.fromstring(
        '<Container><PIDPipingComponent><IObject UID="a" Name="BV-0103201A"/>'
        '<IPipingComponent PipModelCode="Ball valve"/><IPipeCrossSectionItem NominalDiameter="4 in"/>'
        "</PIDPipingComponent></Container>"
    )
    got = r.valve_view(doc, {"BV"})[0]
    assert (got["name"], got["type"], got["diameter"], got["state"]) == (
        "BV-0103201A",
        "Ball valve",
        "4 in",
        "incomplete",
    )
    assert got["ports"] == 0 and got["lines"] == [] and got["uid"] == "a"


def test_attachment_method_retains_open_and_inline_distinction():
    kinds = {
        "V": "PIDPipingComponent",
        "P": "PIDPipingPort",
        "Q": "PIDPipingPort",
        "C": "PIDPipingConnector",
        "L": "PIDPipeline",
    }
    edges = [("PipingPortComposition", p, "V") for p in ("P", "Q")]
    edges.extend([("PipingTapOrFitting", p, "C") for p in ("P", "Q")])
    edges.append(("PipingConnectors", "C", "L"))
    assert r.topology(kinds, edges, "V")["state"] == "inline_tap"
    edges.append(("PipingConnectors", "C", "L"))
    assert r.topology(kinds, edges, "V")["state"] == "ambiguous"


def test_same_number_manual_cannot_overrule_original():
    assert r.reference_status("ABC-01", "ABC-01", False) == "same"
    assert r.reference_status("ABC-01", "ABD-01", False) == "unmatched"
    assert r.reference_status("ABC-01", "ADC-01", True) == "confirmed_typo"
    assert r.reference_status("ABC-01", "ABC01", False) == "separator"
    assert r.reference_status("ABC-01", "ABC-02", True) == "unmatched"
    assert r.reference_status("ABC-01", "", True) == "unmatched"


def test_preserve_unknown_layout_and_no_word_override():
    record = {"kind": "legend", "bounds": [0, 0, 100, 100], "parent": "q"}
    data = {"labels": [["球阀", 30, 40, "TEXT", "H"]]}
    got = r.catalogue([], {"F01": record}, {"F01": data})
    assert got["sheets"]["F01"]["layout"] is None
    assert not got["rules"]
    assert not got["approved"]


def test_mixed_or_changed_sources_fail_closed():
    with pytest.raises(ValueError):
        r.catalogue([], {"F01": {"kind": "flow", "parent": "q"}}, {})
    with pytest.raises(ValueError):
        r.catalogue([], {"F01": {"kind": "unknown", "parent": "q"}}, {"F01": {"labels": []}})


def test_document_identity_is_exact_and_unique():
    for good in ("doc1", b"doc1"):
        r.check_generated_identity([{"property_name": "_SPID", "value": good}], "doc1")
    for bad in (
        [],
        [{"property_name": "_SPID", "value": "doc2"}],
        [{"property_name": "_SPID", "value": "doc1"}] * 2,
    ):
        with pytest.raises(ValueError):
            r.check_generated_identity(bad, "doc1")


def test_reference_anchor_is_explicit_and_not_a_global_typo_rule():
    assert r.reference_status("ABC-01", "ADC-01", False) == "unmatched"
    assert r.reference_status("ABC-01", "ADC-01", True) == "confirmed_typo"
    assert r.reference_status("ABC-01", "ABD-01", True) == "unmatched"
    assert r.reference_status("ABC-01", "A1C-01", True) == "unmatched"


def test_trace_two_distinct_ends_and_unsupported_state():
    import xml.etree.ElementTree as et

    def mk(names, edges):
        root = et.Element("Container")
        for tag, uid, name in names:
            q = et.SubElement(root, tag)
            et.SubElement(q, "IObject", UID=uid, Name=name)
        for rel, a, b in edges:
            q = et.SubElement(root, "Rel")
            et.SubElement(q, "IRel", DefUID=rel, UID1=a, UID2=b)
        return root

    names = [
        ("PIDPipingComponent", "V", "BV0103201A"),
        ("PIDPipingPort", "P1", "1"),
        ("PIDPipingPort", "P2", "2"),
        ("PIDPipingConnector", "C1", ""),
        ("PIDPipingConnector", "C2", ""),
        ("PIDPipeline", "L", "100 mm-PG-0101103-B5-P40"),
    ]
    edges = [
        ("PipingPortComposition", "P1", "V"),
        ("PipingPortComposition", "P2", "V"),
        ("PipingEnd1Conn", "P1", "C1"),
        ("PipingEnd2Conn", "P2", "C2"),
        ("PipingConnectors", "C1", "L"),
        ("PipingConnectors", "C2", "L"),
    ]
    v = r.valve_view(mk(names, edges), {"BV"})[0]
    assert v["state"] == "two_ends" and len(v["lines"]) == 2 and v["lines"][0] == v["lines"][1]
    assert r.witnessed(v, {"100-PG-0101103-B5-P40"}) is True
    assert r.witnessed(v, {"100-PG-0101103-B4-P40"}) is False
    assert r.witnessed({**v, "state": "same_connector"}, {"100-PG-0101103-B5-P40"}) is False
    assert r.witnessed({**v, "lines": ["", ""]}, {""}) is False


def test_one_reference_is_not_enough_when_source_repeats():
    tag = {
        "name": "BV0101101A",
        "key": "BV0101101A",
        "type": "Ball valve",
        "diameter": "8 in",
        "state": "two_ends",
        "lines": ["L", "L"],
    }
    src = [{"text": "BV0101101A", "handle": "1"}]
    assert r.join([tag], [tag], src)[0]["comparison"]["status"] == "paired"
    assert r.join([tag], [tag], src * 2)[0]["comparison"]["status"] == "ambiguous"
    assert r.join([tag, tag], [tag], src)[0]["comparison"]["status"] == "ambiguous"
    assert r.join([tag], [tag], [])[0]["comparison"]["status"] == "no_source"
    assert r.join([tag], [], src)[0]["comparison"]["status"] == "unpaired"
    other = {**tag, "name": "BV0101101B", "key": "BV0101101B"}
    assert r.join([tag], [other], src)[0]["comparison"]["status"] == "unpaired"


def test_process_layout_state_table_is_separate_from_instrument_letter():
    values = r.legend_rules(
        "X",
        "A",
        [["NC", 62.2, 8.9, "TEXT", "1"], ["常关", 63.7, 8.9, "TEXT", "2"]],
        [0, 0, 100, 100],
        "process",
    )
    assert r.resolve(values, "X", "state", "NC") == ("local", ["常关"])
    assert r.resolve(values, "X", "function", "NC") == ("unknown", [])


def test_shifted_state_column_and_provenance():
    rows = [
        ["NC", 61, 43.7, "TEXT", "h"],
        ["常关", 62.5, 43.7, "TEXT", "k"],
        ["FC", 67.9, 46, "TEXT", "u"],
        ["失效关", 69.4, 46, "TEXT", "v"],
    ]
    values = r.legend_rules("L", "left", rows, [0, 0, 100, 100], "process")
    assert r.resolve(values, "L", "state", "NC") == ("local", ["常关"])
    assert r.resolve(values, "L", "state", "FC") == ("local", ["失效关"])
    assert {tuple(q["anchors"]) for q in values} == {("h", "k"), ("u", "v")}


def test_no_cross_family_fallback_for_new_valve_codes():
    catalog = {
        "sheets": {"S": {"kind": "process", "family": "A", "lines": [], "tags": []}},
        "rules": [
            {"family": "B", "category": "valve", "code": "ZZ", "meaning": "X"},
            {"family": "A", "category": "valve", "code": "BV", "meaning": "Y"},
            {"family": "W", "category": "valve", "code": "CV", "meaning": "Z"},
        ],
    }
    assert r.valve_codes(catalog, "S") == {"BV", "CV"}


def test_raw_annotation_validation_and_duplicate_legend_guard():
    for entry in (
        ["BV0101101A", float("nan"), 2, "TEXT", "x"],
        ["BV0101101A", True, 2, "TEXT", "x"],
        ["foo", 0, 0, "X", ""],
    ):
        with pytest.raises(ValueError):
            r.annotations([entry])
    with pytest.raises(ValueError):
        r.legend_rules("F", "L", [["BV 球阀", 6.9, 65, "TEXT", "x"]] * 2, [0, 0, 100, 100], "process")


def test_ambiguous_inline_attachments_are_not_two_endpoint_proof():
    kinds = {
        "V": "PIDPipingComponent",
        "P": "PIDPipingPort",
        "Q": "PIDPipingPort",
        "C": "PIDPipingConnector",
        "B": "PIDPipingConnector",
    }
    edges = [("PipingPortComposition", p, "V") for p in ("P", "Q")] + [
        ("PipingTapOrFitting", "P", "C"),
        ("PipingTapOrFitting", "Q", "B"),
    ]
    assert r.topology(kinds, edges, "V")["state"] == "two_taps"


def test_xml_valve_check_conserves_candidates_and_rejects_name_reuse(tmp_path):
    auto = tmp_path / "a.xml"
    ref = tmp_path / "ref.xml"
    import hashlib

    def digest(p):
        return hashlib.sha256(p.read_bytes()).hexdigest()

    xml = '<Container DocUID="auto"><PIDPipingComponent><IObject UID="v" Name="BV0101101A"/><IPipingComponent PipModelCode="Ball valve"/><IPipeCrossSectionItem NominalDiameter="8 in"/></PIDPipingComponent></Container>'
    auto.write_text(xml, encoding="utf8")
    ref.write_text(xml.replace('DocUID="auto"', 'DocUID="ref"'), encoding="utf8")
    cat = {
        "rules": [{"family": "A", "category": "valve", "code": "BV", "meaning": "球阀"}],
        "sheets": {
            "A": {
                "family": "A",
                "kind": "process",
                "tags": [{"text": "BV0101101A", "handle": "1"}],
                "lines": [],
            }
        },
    }
    result = r.review_sheet(cat, "A", (auto, digest(auto), "auto"), (ref, digest(ref), "ref"))
    assert (
        len(result) == 1
        and result[0]["comparison"]["status"] == "paired"
        and result[0]["auto"]["state"] == "incomplete"
    )
    assert (
        r.review_sheet(cat, "A", (auto, digest(auto), "auto"), None)[0]["comparison"]["status"]
        == "unpaired"
    )
    with pytest.raises(ValueError):
        r.review_sheet(cat, "A", (auto, digest(auto), "auto"), (auto, digest(auto), "auto"))
    with pytest.raises(ValueError):
        r.review_sheet(cat, "A", (auto, "f" * 64, "auto"), None)
    with pytest.raises(ValueError):
        r.review_sheet(cat, "A", (auto, digest(auto), "wrong"), None)


def test_second_function_column_position():
    vals = r.legend_rules(
        "B",
        "s",
        [["T", 54, 44.8, "TEXT", "H"], ["变送器", 55.5, 44.8, "TEXT", "I"]],
        [0, 0, 100, 100],
        "process",
    )
    assert r.resolve(vals, "B", "function", "T") == ("local", ["变送器"])


def test_missing_source_output_is_never_promoted_with_hand_drawn_data():
    assert r.join([], [{"key": "BV0101001A"}], [{"text": "BV0101001A"}]) == []


def test_legend_raw_names_must_be_nonblank():
    with pytest.raises(ValueError):
        r.annotations([["   ", 0, 0, "TEXT", "A"]])


def test_single_legend_does_not_assign_a_status_to_other_sheets():
    data = [["(省略)", 64.6, 5.7, "TEXT", "A"], ["常开", 67.3, 5.7, "TEXT", "B"]]
    info = r.legend_rules("B", "s", data, [0, 0, 100, 100], "water")
    assert r.resolve(info, "B", "state", "(省略)") == ("local", ["常开"])
    assert r.resolve(info, "C", "state", "(省略)") == ("unknown", [])
