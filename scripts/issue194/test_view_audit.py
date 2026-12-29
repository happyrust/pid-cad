"""Synthetic records for the #269 offline view audit. No project data required."""
import math
import struct

import pytest

from view_audit import audit_records, pose, inspect_symbol


def record(kind, body):
    return kind, struct.pack("<HI", kind, len(body)) + body


def field(name, value):
    integer = type(value) is int
    encoded = name.encode() + b"\0" + struct.pack("<i" if integer else "<d", value)
    return struct.pack("<HH", 3 if integer else 5, len(encoded) + 4) + encoded


def binding(oid, number, *angles):
    data = struct.pack("<12xI9x", oid) + b"_ConnectPoint\0"
    data += field("ForeignKey", number) + field("Type", 1) + field("MaxConnectedLines", 1)
    data += field("AngleCount", len(angles))
    for i, angle in enumerate(angles, 1):
        data += field(f"A{i}", math.radians(angle))
    return record(0x89, data)


def point(oid, x, y, page=6):
    return record(0x5E, struct.pack("<III6xdd", oid, page, 8, x, y))


BASE = record(0xBD, struct.pack("<16xdd12x", .010, .020))
SHORT = record(0xBD, bytes(16))
POINTS = [point(12, .014, .020), point(48, .010, .017)]
LINKS = [binding(48, 1, 270), binding(12, 2, 0, 45)]


def inspect(props, points=POINTS, links=LINKS, info=(BASE,), shown=(17,), extra=()):
    records = [("Sheet6", points), ("PSMcluster0", list(info) + list(links)), *extra]
    return audit_records(records, props, set(shown))


def test_absent_declaration_preserves_raw_evidence_without_admitting_ports():
    missing = inspect({})
    zero = inspect({"_ConnectPoints": 0})
    assert missing["declared"] is None and zero["declared"] == 0
    for report in (missing, zero):
        assert report["catalogue"] == {"error": "undeclared points", "page": None, "ports": []}
        assert [p["number"] for p in report["points"]] == [2, 1]
        assert report["origin_mm"] == [10, 20]
        assert report["display_pages"] == [17]
        assert report["point_pages"] == [6]
        assert report["release_authorized"] is False


def test_binding_uses_object_id_and_keeps_original_numbers_and_multiple_angles():
    report = inspect({"_ConnectPoints": "2"}, links=[binding(48, 1, 270), binding(12, 5, 0, 45)])
    assert [p["number"] for p in report["points"]] == [5, 1]
    assert report["catalogue"]["page"] == 6
    assert [p["number"] for p in report["catalogue"]["ports"]] == [1, 5]
    assert "number_gap" in report["issues"]
    assert report["points"][0]["at"] == [4, 0]
    assert report["points"][0]["angles"] == [0, 45]
    assert report["points"][1]["at"] == [0, -3]
    assert all(p["direction"] == "unknown" for p in report["points"])


@pytest.mark.parametrize("info", [(), (SHORT,), (BASE, BASE)])
def test_unknown_origin_never_becomes_preview_zero(info):
    report = inspect({"_ConnectPoints": 2}, info=info)
    assert report["origin_lengths"] == [len(raw) for _, raw in info]
    assert report["origin_mm"] is None
    assert report["catalogue"]["error"] == "unconfirmed origin"
    assert all(p["at"] is None for p in report["points"])
    assert report["points"][0]["source_mm"] == [14, 20]


def test_empty_alternate_and_multi_view_annotation_do_not_invent_a_point():
    report = inspect({}, [], [], shown=(6, 14), extra=(("Sheet14", []),))
    assert report["display_pages"] == [6, 14]
    assert report["point_pages"] == report["points"] == []
    assert report["catalogue"] == {"error": None, "page": None, "ports": []}


def test_cross_page_reused_id_does_not_borrow_an_attribute():
    extra = [("Sheet17", [point(12, .022, .020, page=17)])]
    report = inspect({"_ConnectPoints": 2}, extra=extra)
    assert "reused_oid" in report["issues"]
    assert [p["number"] for p in report["points"]] == [None, 1, None]
    assert report["point_pages"] == [6, 17]
    assert not report["release_authorized"]


@pytest.mark.parametrize("links,reason", [
    (LINKS[:1], "unbound_point"),
    (LINKS + [binding(12, 3, 90)], "multiple_attributes"),
    (LINKS + [binding(99, 9, 90)], "orphan_attribute"),
    ([binding(48, 1, 0), binding(12, 1, 0)], "duplicate_number"),
])
def test_bad_bindings_keep_diagnostic_and_block_permission(links, reason):
    report = inspect({"_ConnectPoints": 2}, links=links)
    assert reason in report["issues"]
    assert report["release_authorized"] is False


def test_two_valid_pages_without_a_matching_view_stay_ambiguous():
    report = inspect({"_ConnectPoints": 2}, links=LINKS + [binding(3, 1), binding(4, 2)],
                     extra=[("Sheet8", [point(3, .01, .02, 8), point(4, .02, .02, 8)])])
    assert report["catalogue"]["error"] == "non-unique or missing connection view"
    assert report["point_pages"] == [6, 8]


@pytest.mark.parametrize("rotation,flip_x,expected", [
    (0, False, [(0, -3, 270), (4, 0, 0)]),
    (90, False, [(3, 0, 0), (0, 4, 90)]),
    (180, False, [(0, 3, 90), (-4, 0, 180)]),
    (270, False, [(-3, 0, 180), (0, -4, 270)]),
    (0, True, [(0, -3, 270), (-4, 0, 180)]),
    (90, True, [(3, 0, 0), (0, -4, 270)]),
    (180, True, [(0, 3, 90), (4, 0, 0)]),
    (270, True, [(-3, 0, 180), (0, 4, 90)]),
])
def test_asymmetric_pose_preserves_keys_and_does_not_assign_flow(rotation, flip_x, expected):
    src = inspect({"_ConnectPoints": 2})["catalogue"]["ports"]
    transformed = [pose(p, rotation, flip_x) for p in src]
    assert [(*p["at"], p["angles"][0]) for p in transformed] == expected
    assert [(p["number"], p["oid"], p["direction"]) for p in transformed] == [
        (1, 48, "unknown"), (2, 12, "unknown")]
    assert transformed[1]["angles"][1] == (rotation + (135 if flip_x else 45)) % 360
    assert src[1]["at"] == [4, 0] and src[1]["angles"] == [0, 45]


def test_point_order_is_independent_of_host_traversal_and_storage_order():
    a = inspect({"_ConnectPoints": 2})["catalogue"]["ports"]
    b = inspect({"_ConnectPoints": 2}, POINTS[::-1], LINKS[::-1])["catalogue"]["ports"]
    assert a == b
    left_to_right = sorted(a, key=lambda p: p["at"][0])
    assert [p["number"] for p in reversed(left_to_right)] != [1, 2]
    assert [p["number"] for p in a] == [1, 2]


def test_input_lock_is_checked_before_invoking_reader(tmp_path):
    sample = tmp_path / "synthetic.sym"
    sample.write_bytes(b"not an OLE file")
    with pytest.raises(ValueError, match="identity"):
        inspect_symbol(sample, "0" * 64, tmp_path / "missing-reader")


@pytest.mark.parametrize("declared", [None, "", -1, False, 1.5, " 2"])
def test_invalid_declaration_is_not_silently_converted_to_zero(declared):
    with pytest.raises(ValueError, match="declaration"):
        inspect({"_ConnectPoints": declared})


def test_missing_link_field_does_not_erase_other_raw_points():
    damaged = record(0x89, struct.pack("<12xI9x", 48) + b"_ConnectPoint\0" + field("Type", 1))
    report = inspect({"_ConnectPoints": 2}, links=[damaged, LINKS[1]])
    assert "invalid_attribute" in report["issues"]
    assert [p["number"] for p in report["points"]] == [2, None]
    assert report["catalogue"]["error"] and not report["catalogue"]["ports"]


def test_filter_header_does_not_imply_which_page_is_drawn():
    def header(page, word):
        return record(0x57, struct.pack("<9IH", 52, 0, 0, 2, page, 1, 1, 0, 1, word))

    report = inspect({"_ConnectPoints": 2}, info=[BASE, header(6, 0), header(17, 9)])
    assert report["filter_headers"] == [
        {"page": 6, "mismatches": []}, {"page": 17, "mismatches": [36]}]
    assert report["display_pages"] == [17] and report["catalogue"]["page"] == 6


def test_wrong_sheet_and_repeated_stream_are_rejected():
    with pytest.raises(ValueError, match="sheet"):
        inspect({}, points=[point(1, 1, 2, page=22)])
    with pytest.raises(ValueError, match="duplicate stream"):
        inspect({}, extra=[("Sheet6", [])])


def test_missing_metadata_and_empty_declaration_are_not_equivalent():
    no_link = inspect({}, links=[])
    assert no_link["issues"] == ["missing_declaration", "unbound_point"]
    zero = inspect({"_ConnectPoints": 0})
    assert "explicit_zero_with_records" in zero["issues"]
    assert "missing_declaration" not in zero["issues"]


def test_unresolved_pose_cannot_be_used_to_recover_a_port():
    missing = inspect({}, info=[SHORT])["points"][0]
    with pytest.raises(ValueError, match="unresolved"):
        pose(missing, 90, False)
    for angle, flip in [(45, False), (90, 1), (True, False)]:
        with pytest.raises(ValueError, match="pose"):
            pose(missing, angle, flip)


def test_safe_summary_omits_source_data_and_keeps_observation_counts():
    from view_audit import summary

    report = inspect({})
    report["rust"] = {"raw_count": 5, "displayed": [
        {"sheet_ref": 17, "primitive": {"Text": {"text": "private note"}}},
        {"sheet_ref": 17, "primitive": {"Line": {}}}], "view_sha256": "private digest"}
    brief = summary(report)
    assert brief["display_pages"] == [17] and brief["point_pages"] == [6]
    assert brief["visible"] == {"Text": 1, "Line": 1}
    assert brief["raw_points"] == 2 and brief["catalogue_points"] == 0
    assert brief["declared"] is None and brief["release_authorized"] is False
    assert "private" not in str(brief) and "oid" not in str(brief)


def test_unchanged_catalogue_can_have_incomplete_diagnostic_evidence():
    report = inspect({"_ConnectPoints": 2}, info=[BASE, SHORT])
    assert report["origin_mm"] is None
    assert report["catalogue"]["error"] is None
    assert "unconfirmed_origin" in report["issues"]
    assert not report["release_authorized"]


def test_no_quoted_markup_or_object_data_in_summary(monkeypatch, tmp_path, capsys):
    import json
    import sys
    import view_audit

    sample = tmp_path / "private.sym"
    reader = tmp_path / "reader"
    reader.write_bytes(b"local reader")
    report = inspect({})
    report["rust"] = {"displayed": [{"primitive": {"Line": {"secret": "private-data"}}}]}
    argv = ["view_audit.py", str(sample), "--reader", str(reader), "--reader-sha256",
            view_audit.digest(reader.read_bytes()), "--sha256", "0" * 64]
    monkeypatch.setattr(sys, "argv", argv)
    monkeypatch.setattr(view_audit, "inspect_symbol", lambda *args: report)
    view_audit.main()
    text = capsys.readouterr().out
    assert "private" not in text and "sha256" not in text
    assert json.loads(text)["visible"] == {"Line": 1}
    monkeypatch.setattr(sys, "argv", argv + ["--private-details"])
    view_audit.main()
    private = json.loads(capsys.readouterr().out)
    assert private["rust"] == report["rust"]
    assert private["reader_sha256"] == view_audit.digest(reader.read_bytes())
    assert len(private["diagnostic_poses"]) == 8
    assert "diagnostic_poses" not in json.loads(text)


def test_reader_lock_mismatch_stops_before_reading_symbol(monkeypatch, tmp_path, capsys):
    import sys
    import view_audit

    sample = tmp_path / "sensitive-name.sym"
    reader = tmp_path / "reader"
    reader.write_bytes(b"wrong reader")
    monkeypatch.setattr(sys, "argv", ["audit", str(sample), "--reader", str(reader),
                                     "--reader-sha256", "0" * 64, "--sha256", "1" * 64])
    monkeypatch.setattr(view_audit, "inspect_symbol", lambda *a: pytest.fail("must not run"))
    with pytest.raises(SystemExit) as exc:
        view_audit.main()
    assert exc.value.code == 2
    captured = capsys.readouterr()
    assert not captured.out and sample.name not in captured.err


def test_empty_or_partial_geometry_cannot_report_a_valid_view(tmp_path, monkeypatch):
    import view_audit

    path = tmp_path / "data.sym"
    path.write_bytes(b"test")
    monkeypatch.setattr(view_audit, "source_properties", lambda _: {"_Item Type": "PipingComp"})
    for complete, message in [(False, "incomplete"), (True, "empty")]:
        monkeypatch.setattr(view_audit, "decode_view",
                            lambda *_: {"complete": complete, "displayed": []})
        with pytest.raises(ValueError, match=message):
            inspect_symbol(path, view_audit.digest(path.read_bytes()), path)


def test_retired_points_are_not_active_evidence():
    from drawing_check import active

    retired = record(0x805e, POINTS[0][1][6:])
    stream = struct.pack("<II", 0x6C90F544, 1) + retired[1] + POINTS[1][1]
    report = inspect({"_ConnectPoints": 1}, points=active(stream), links=LINKS[:1])
    assert [p["number"] for p in report["points"]] == [1]
    assert report["catalogue"]["page"] == 6


def test_length_check_is_per_filter_and_does_not_discard_safe_data():
    report = inspect({"_ConnectPoints": 2}, info=(BASE, record(0x57, bytes(16))))
    assert "short_filter_header" in report["issues"]
    assert report["filter_headers"] == [{"page": None, "mismatches": None}]
    assert len(report["points"]) == 2 and len(report["catalogue"]["ports"]) == 2


def test_missing_origin_keeps_source_points_but_prevents_synthetic_transform():
    report = inspect({"_ConnectPoints": 2}, info=(SHORT,))
    assert report["origin_mm"] is None
    assert report["catalogue"]["error"] and all(p["at"] is None for p in report["points"])


def test_declaration_mismatch_does_not_silently_select_a_subset():
    report = inspect({"_ConnectPoints": 1})
    assert "declared_count_mismatch" in report["issues"]
    assert len(report["points"]) == 2 and not report["catalogue"]["ports"]


def test_cross_sheet_duplicate_number_is_distinct_from_same_page_duplicate():
    report = inspect({"_ConnectPoints": 2}, links=LINKS + [binding(13, 1), binding(14, 2)],
                     shown=(6,), extra=[("Sheet8", [point(13, .01, .02, 8), point(14, .02, .02, 8)])])
    assert report["catalogue"]["page"] == 6
    assert not report["issues"] and report["point_pages"] == [6, 8]


def test_left_right_mirror_moves_angles_with_point_identity_not_screen_order():
    records = [point(20, .012, .02), point(40, .008, .02)]
    links = [binding(20, 2, 0), binding(40, 1, 180)]
    report = inspect({"_ConnectPoints": 2}, records, links)
    assert [p["number"] for p in report["points"]] == [2, 1]
    ports = report["catalogue"]["ports"]
    reflected = [pose(pt, 0, True) for pt in ports]
    assert [(p["number"], p["at"], p["angles"]) for p in reflected] == [
        (1, [2, 0], [0]), (2, [-2, 0], [180])]
    assert [p["number"] for p in sorted(reflected, key=lambda p: p["at"])] == [2, 1]


def test_private_contents_cannot_become_a_summary_key():
    from view_audit import summary

    report = inspect({})
    report["rust"] = {"displayed": [{"primitive": {"secret-tag": {"text": "secret-text"}}}]}
    assert summary(report)["visible"] == {"other": 1}


def test_private_pose_matrix_only_uses_bound_raw_coordinates_and_keeps_catalogue_separate():
    from view_audit import pose_matrix

    report = inspect({})
    matrix = pose_matrix(report)
    assert len(matrix) == 8
    assert [(v["rotation_deg"], v["flip_x"]) for v in matrix] == [
        (angle, flip) for angle in (0, 90, 180, 270) for flip in (False, True)]
    assert [p["number"] for p in matrix[0]["points"]] == [2, 1]
    assert matrix[3]["points"][0]["at"] == [0, -4]
    assert matrix[3]["points"][0]["angles"] == [270, 225]
    assert matrix[3]["points"][0]["direction"] == "unknown"
    assert report["catalogue"]["ports"] == []
    assert pose_matrix(inspect({}, info=[SHORT])) == []
    assert pose_matrix(inspect({}, points=[], links=[])) == []
    assert pose_matrix(inspect({"_ConnectPoints": 2}, links=LINKS[:1])) == []
    assert pose_matrix(inspect({"_ConnectPoints": 2}, links=[binding(48, 1), binding(12, 1)])) == []


def test_filter_count_and_catalogue_failure_stay_distinct_from_an_observed_view():
    from view_audit import summary

    report = inspect({"_ConnectPoints": 2}, info=(BASE, record(0x57, bytes(16))))
    report["rust"] = {"displayed": [{"primitive": {"Line": {}}}]}
    result = summary(report)
    assert result["matching_headers"] == 0 and result["filter_count"] == 1
    assert result["display_pages"] == [17] and result["catalogue_page"] == 6
    assert result["catalogue_error"] is False
    assert result["release_authorized"] is False


def circle(oid, radius, x=.010, y=.020):
    return record(0x59, struct.pack("<III6xdddB", oid, 8, 11, x, y, radius, 0))


def test_sheet_circles_preserve_both_radii_and_their_streams_before_display_selection():
    from view_audit import summary

    streams = [("Sheet6", POINTS + [circle(70, .001)]),
               ("Sheet24", [circle(20, .002), circle(21, .002)]),
               ("PSMcluster0", LINKS + [circle(30, .003)]),
               ("SymbolInformationCluster", [BASE])]
    report = audit_records(streams, {"_ConnectPoints": 2}, {24})
    assert report["sheet_circles"] == [
        dict(page=6, oid=70, layer_ref=11, center_mm=[10, 20], radius_mm=1),
        dict(page=24, oid=20, layer_ref=11, center_mm=[10, 20], radius_mm=2),
        dict(page=24, oid=21, layer_ref=11, center_mm=[10, 20], radius_mm=2)]
    assert report["display_pages"] == [24] and report["catalogue"]["page"] == 6
    assert [p["number"] for p in report["catalogue"]["ports"]] == [1, 2]
    assert report["origin_records"] == [
        dict(stream="SymbolInformationCluster", length=50, word_12=0, word_14=0)]
    report["rust"] = {"displayed": [{"primitive": {"Circle": {}}}]}
    brief = summary(report)
    assert brief["visible"] == {"Circle": 1}
    assert "sheet_circles" not in brief and "origin_records" not in brief
    assert not report["release_authorized"]


def test_short_information_record_cannot_borrow_bytes_from_a_following_record_or_circle():
    info = record(0xBD, struct.pack("<12xHH", 0, 0))
    report = inspect({}, [], [], info=[info, record(0x89, bytes(42))],
                     extra=[("Sheet17", [circle(20, .002, x=.080)])])
    assert report["origin_records"] == [
        dict(stream="PSMcluster0", length=22, word_12=0, word_14=0)]
    assert report["origin_mm"] is None
    assert report["sheet_circles"][0]["center_mm"] == [80, 20]
    assert report["catalogue"]["error"] == "unconfirmed origin"


@pytest.mark.parametrize("bad", [record(0x59, bytes(42)), circle(50, float("nan")),
                                 circle(50, -.002), circle(50, .002, x=1e308)])
def test_unsupported_circle_does_not_erase_other_evidence(bad):
    report = inspect({"_ConnectPoints": 2}, extra=[("Sheet17", [bad, circle(60, .001)])])
    assert report["issues"] == ["unresolved_sheet_circle"]
    assert report["sheet_records"][17]["0059"] == 2
    assert [c["oid"] for c in report["sheet_circles"]] == [60]
    assert len(report["catalogue"]["ports"]) == 2
    assert not report["release_authorized"]


def test_info_header_words_are_observations_even_when_coordinate_bytes_are_absent():
    info = record(0xBD, struct.pack("<12xHHdd8x", 1, 0, .042, .021))
    report = inspect({}, [], [], info=[info, record(0xBD, bytes(4))])
    assert report["origin_records"] == [
        dict(stream="PSMcluster0", length=46, word_12=1, word_14=0),
        dict(stream="PSMcluster0", length=10, word_12=None, word_14=None)]
    assert report["origin_mm"] is None
    assert "unconfirmed_origin" in report["issues"]

def test_origin_translation_is_independent_of_circle_and_point_identity():
    a = inspect({"_ConnectPoints": 2}, extra=[("Sheet17", [circle(30, .001)])])
    shifted = record(0xBD, struct.pack("<16xdd12x", .011, .020))
    b = inspect({"_ConnectPoints": 2}, info=[shifted], extra=[("Sheet17", [circle(30, .001)])])
    assert a["sheet_circles"] == b["sheet_circles"]
    assert b["origin_mm"] == [11, 20]
    for old, new in zip(a["catalogue"]["ports"], b["catalogue"]["ports"], strict=True):
        x, y = old["at"]
        assert new == dict(old, at=[x - 1, y])


def test_key_swap_alone_swaps_end_assignment_without_moving_raw_points():
    a = inspect({"_ConnectPoints": 2})
    b = inspect({"_ConnectPoints": 2}, links=[binding(48, 2, 270), binding(12, 1, 0, 45)])
    assert [p["source_mm"] for p in a["points"]] == [p["source_mm"] for p in b["points"]]
    assert [p["number"] for p in b["catalogue"]["ports"]] == [1, 2]
    assert [p["oid"] for p in b["catalogue"]["ports"]] == [12, 48]
    assert [p["angles"] for p in b["catalogue"]["ports"]] == [[0, 45], [270]]
    assert all(p["direction"] == "unknown" for p in b["catalogue"]["ports"])


def test_active_circle_records_retain_near_equal_source_radii_without_display_rounding():
    from drawing_check import active

    a, b = .002, math.nextafter(.002, math.inf)
    retired = record(0x8059, circle(18, .007)[1][6:])
    sheet = struct.pack("<II", 0x6C90F544, 2) + retired[1] + circle(19, a)[1] + circle(20, b)[1]
    report = inspect({}, [], [], extra=[("Sheet17", active(sheet))])
    assert [c["radius_mm"] for c in report["sheet_circles"]] == [a * 1000, b * 1000]
    assert report["sheet_records"][17] == {"0059": 2}


def test_diagnostic_circle_allows_trailing_payload_bytes_like_the_pinned_reader():
    extended = record(0x59, circle(19, .001)[1][6:] + bytes(2))
    report = inspect({}, [], [], extra=[("Sheet17", [extended])])
    assert report["sheet_circles"][0]["radius_mm"] == 1
    assert not report["issues"]
