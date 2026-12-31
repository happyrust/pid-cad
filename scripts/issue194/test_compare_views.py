"""Offline #269 controls. All identifiers, numbers and geometry here are synthetic."""

from copy import deepcopy
import hashlib
import json
import struct
import sys

import pytest

import compare_views as cv


def fixture():
    return dict(
        source_sha256="a" * 64, origin_mm=[10, 20], origin_records=[{"length": 46}],
        item_type="private item", declared=2, reader_sha256="e" * 64,
        filter_records=_filters(_filter_record()),
        sheet_records={6: {"005e": 2}, 24: {"0059": 1, "004d": 1}},
        attributes=2,
        issues=[], release_authorized=False, display_pages=[24], point_pages=[6],
        sheet_circles=[dict(page=6, oid=80, layer_ref=13, center_mm=[10, 20], radius_mm=1)],
        filter_headers=[dict(page=6, mismatches=[36])],
        points=[dict(page=6, oid=i, number=i, source_mm=[x, 20], at=[x - 10, 0],
                     angles=[angle], direction="unknown", native_type="1", capacity=1)
                for i, x, angle in ((2, 12, 0), (1, 8, 180))],
        catalogue=dict(page=6, error=None, ports=[{"number": 1}, {"number": 2}]),
        rust=dict(complete=True, unit="m", raw_count=2, displayed=[
            dict(sheet_ref=24, primitive={"Circle": {"center": [.01, .02], "radius": .002}},
                 style={"width_mm": .25}, lettering=None),
            dict(sheet_ref=24, primitive={"Text": {"at": [.02, .03], "text": "private text"}},
                 style=None, lettering={"anchor_code": 1})]))


def compare(change):
    a = fixture()
    b = deepcopy(a)
    b["source_sha256"] = "b" * 64
    change(b)
    return cv.compare(a, b)


def test_byte_identical_and_metadata_only_pairs_never_grant_acceptance():
    a = fixture()
    report = cv.compare(a, deepcopy(a))
    assert report["same_bytes"] and not report["changes"]
    assert not report["release_authorized"] and not report["vendor_verified"]
    b = compare(lambda _: None)
    assert not b["same_bytes"] and not b["changes"] and not b["vendor_verified"]


def test_equal_page_header_does_not_hide_a_partial_bitmap_change():
    def streams(tail):
        payload = struct.pack("<9IH", 3, 0, 0, 2, 6, 1, 1, 0, 1, 0) + tail
        rec = struct.pack("<HI", 0x57, len(payload)) + payload
        return [("PSMcluster0", [(0x57, rec)]), ("Sheet6", [(0x57, rec)])]
    a, b = fixture(), fixture()
    a["filter_records"] = cv.filter_records(streams(b"\xff\x01\x00\x01"))
    b["filter_records"] = cv.filter_records(streams(b"\xff\x01\x00\x03"))
    b["source_sha256"] = "b" * 64
    assert len(a["filter_records"]) == 1
    assert cv.compare(a, b)["changes"] == ["filter_records"]


def test_page_move_preserves_point_binding_and_distinguishes_unchanged_geometry():
    def change(b):
        b["display_pages"] = [6]
        for item in b["rust"]["displayed"]:
            item["sheet_ref"] = 6
    assert compare(change)["changes"] == ["display_pages", "display_page_membership"]


def test_redrawn_radius_and_hidden_circle_are_separate():
    shown = compare(lambda r: r["rust"]["displayed"][0]["primitive"]["Circle"].update(radius=.009))
    hidden = compare(lambda r: r["sheet_circles"][0].update(radius_mm=9))
    assert "display_geometry" in shown["changes"] and "raw_circles" not in shown["changes"]
    assert hidden["changes"] == ["raw_circles"]


def test_origin_vs_source_point_order_and_original_key_assignment():
    def shift(b):
        b["origin_mm"][0] += 1
        for point in b["points"]:
            point["at"][0] -= 1
    assert compare(shift)["changes"] == ["origin_mm", "point_offsets"]
    assert compare(lambda b: b["points"].reverse())["changes"] == ["point_order"]

    def swap(b):
        for point in b["points"]:
            point["number"] = 3 - point["number"]
    assert compare(swap)["changes"] == ["point_numbers"]
    assert compare(lambda b: b["points"][0].update(angles=[90]))["changes"] == ["point_angles"]
    assert compare(lambda b: b["points"][0].update(source_mm=[0, 0]))["changes"] == ["point_coordinates"]


def test_reused_oid_cannot_collapse_multiple_rows():
    def change(b):
        b["points"].append(dict(b["points"][0], source_mm=[11, 11]))
        b["issues"] = ["reused_oid"]
    diff = compare(change)
    assert "point_identity" in diff["changes"]
    assert diff["after"]["raw_points"] == 3
    assert diff["after"]["unresolved"]


def test_unknown_and_zero_declarations_and_missing_origin_stay_distinct():
    a = fixture()
    a.update(declared=None, origin_mm=None, issues=["unconfirmed_origin"])
    a["catalogue"].update(error="unconfirmed origin", page=None, ports=[])
    b = deepcopy(a)
    b.update(declared=0, source_sha256="c" * 64)
    v = cv.compare(a, b)
    assert v["changes"] == ["declaration"]
    for side in ("before", "after"):
        assert v[side]["unresolved"] and not v[side]["origin_present"]
    assert not v["release_authorized"]


def test_style_and_anchor_changes_do_not_become_geometry():
    assert compare(lambda b: b["rust"]["displayed"][0]["style"].update(width_mm=.1))[
        "changes"] == ["display_style"]
    assert compare(lambda b: b["rust"]["displayed"][1]["lettering"].update(anchor_code=7))[
        "changes"] == ["lettering"]
    assert compare(lambda b: b["rust"]["displayed"].reverse())["changes"] == ["display_order"]


def test_reassignment_without_new_values_is_detected():
    def change(b):
        left, right = b["rust"]["displayed"]
        left["style"], right["style"] = right["style"], left["style"]
    assert "display_style" in compare(change)["changes"]


def test_invalid_evidence_never_reports_agreement():
    for field, value in [("complete", False), ("unit", "mm"), ("displayed", [])]:
        a = fixture()
        a["rust"][field] = value
        with pytest.raises(ValueError):
            cv.compare(a, fixture())
    with pytest.raises(ValueError):
        cv.compare(fixture(), dict(fixture(), release_authorized=True))
    with pytest.raises(ValueError):
        cv.compare(fixture(), dict(fixture(), display_pages=[6]))
    with pytest.raises(ValueError):
        cv.compare(fixture(), dict(fixture(), origin_mm=[float("inf"), 0]))


def test_public_output_contains_no_raw_evidence():
    def change(b):
        b["issues"] = ["private note"]
        b["points"][0].update(oid=123456, native_type="private id")
        b["rust"]["displayed"][0]["primitive"]["Circle"]["radius"] = .123456
    text = json.dumps(compare(change))
    assert all(word not in text for word in ("private", "123456", "sha256", "oid", "a" * 64, "b" * 64))


def test_cli_checks_both_pins_before_invoking_reader(tmp_path, monkeypatch, capsys):
    files = [tmp_path / name for name in ("secret1.sym", "secret2.sym", "reader")]
    for i, path in enumerate(files):
        path.write_bytes(bytes([i + 1]))
    pins = [hashlib.sha256(f.read_bytes()).hexdigest() for f in files]
    monkeypatch.setattr(cv, "inspect_bytes", lambda *_: pytest.fail("must check both sources first"))
    for idx in range(3):
        wrong = pins.copy()
        wrong[idx] = "0" * 64
        monkeypatch.setattr(sys, "argv", ["compare", str(files[0]), str(files[1]),
                            "--before-sha256", wrong[0], "--after-sha256", wrong[1],
                            "--reader", str(files[2]), "--reader-sha256", wrong[2]])
        with pytest.raises(SystemExit) as err:
            cv.main()
        output = capsys.readouterr()
        assert err.value.code == 2 and not output.out
        assert "secret" not in output.err and pins[0] not in output.err


def test_deleting_one_non_text_stroke_does_not_change_lettering():
    changes = compare(lambda r: r["rust"]["displayed"].pop(0))["changes"]
    assert "display_geometry" in changes
    assert "lettering" not in changes


def test_raw_count_and_empty_auxiliary_page_changes_do_not_go_missing():
    a = fixture()
    a["rust"]["raw_count"] = 5
    a["sheet_records"] = {6: {"005e": 2}, 24: {"0059": 1, "004d": 1}}
    b = deepcopy(a)
    b["source_sha256"] = "b" * 64
    b["rust"]["raw_count"] = 6
    b["sheet_records"][30] = {}
    assert set(cv.compare(a, b)["changes"]) == {"retained_count", "sheet_records"}


def test_swapping_properties_between_duplicate_object_ids_cannot_hide_a_change():
    a = fixture()
    a["points"][1]["oid"] = a["points"][0]["oid"]
    a["issues"] = ["reused_oid"]
    b = deepcopy(a)
    b["source_sha256"] = "b" * 64
    for point in b["points"]:
        point["number"] = 3 - point["number"]
    result = cv.compare(a, b)
    assert result["changes"] and result["after"]["unresolved"]


def test_mixed_reader_identity_fails_even_for_equal_source_bytes():
    a = dict(fixture(), reader_sha256="1" * 64)
    b = dict(fixture(), reader_sha256="2" * 64)
    with pytest.raises(ValueError):
        cv.compare(a, b)


def test_cli_uses_two_pinned_buffers_and_rejects_reader_changed_during_comparison(
        tmp_path, monkeypatch, capsys):
    samples = [tmp_path / "before.sym", tmp_path / "after.sym"]
    reader = tmp_path / "reader"
    for path in [*samples, reader]:
        path.write_bytes(path.name.encode())
    pins = [hashlib.sha256(p.read_bytes()).hexdigest() for p in [*samples, reader]]
    monkeypatch.setattr(sys, "argv", ["compare", *map(str, samples), "--reader", str(reader),
                        "--reader-sha256", pins[2], "--before-sha256", pins[0],
                        "--after-sha256", pins[1]])
    seen = []

    def inspect(data, exe, *args, **kwargs):
        seen.append(data)
        assert exe == reader.resolve()
        if len(seen) == 1:
            reader.write_bytes(b"changed")
        return dict(fixture(), source_sha256=hashlib.sha256(data).hexdigest())

    monkeypatch.setattr(cv, "inspect_bytes", inspect)
    with pytest.raises(SystemExit) as err:
        cv.main()
    output = capsys.readouterr()
    assert err.value.code == 2 and not output.out and seen == [b"before.sym"]


@pytest.mark.parametrize("key", ["reader_sha256", "filter_records", "source_sha256",
                                 "sheet_records", "attributes"])
def test_missing_evidence_on_both_sides_is_not_agreement(key):
    a = fixture()
    a.pop(key, None)
    with pytest.raises(ValueError):
        cv.compare(a, deepcopy(a))


@pytest.mark.parametrize("pins", [[], ["bad"], ["1" * 64, "2" * 64], None, "0", [{}]])
def test_partial_or_invalid_filter_evidence_is_rejected(pins):
    with pytest.raises(ValueError):
        cv.compare(fixture(), dict(fixture(), filter_records=pins))


@pytest.mark.parametrize("key", ["source_sha256", "reader_sha256"])
def test_bad_pin_is_rejected_even_if_identical(key):
    a = dict(fixture(), **{key: "q" * 64})
    with pytest.raises(ValueError):
        cv.compare(a, deepcopy(a))


def test_no_filters_is_distinct_from_no_filter_evidence():
    a = dict(fixture(), filter_records=[], filter_headers=[])
    assert not cv.compare(a, deepcopy(a))["changes"]
    with pytest.raises(ValueError):
        cv.compare(a, dict(fixture(), filter_headers=[]))


def test_same_source_and_reader_with_different_views_is_inconsistent():
    a = fixture()
    b = deepcopy(a)
    b["rust"]["displayed"][0]["primitive"]["Circle"]["radius"] += .1
    with pytest.raises(ValueError):
        cv.compare(a, b)


def _filter_record(active=0, display=1, locate=1, tail=b""):
    payload = struct.pack("<9IH", 3, 0, 0, 2, 6, 1, 1, 0, active, 0)
    for value in (display, locate, 255, 255, 255, 255):
        payload += struct.pack("<BHB", 255, 1, value)
    payload += tail
    return struct.pack("<HI", 0x57, len(payload)) + payload


def _filters(*records):
    return cv.filter_records([("PSMcluster0", [(0x57, r) for r in records])])


@pytest.mark.parametrize(("edit", "expected"), [
    ({"active": 1 << 16}, "filter_active_word"),
    ({"display": 0}, "display_bitmap"),
    ({"locate": 0}, "locate_bitmap"),
    ({"tail": b"trailing"}, None),
])
def test_filter_deltas_do_not_turn_into_page_or_point_changes(edit, expected):
    a = dict(fixture(), filter_records=_filters(_filter_record()))
    b = dict(a, source_sha256="b" * 64, filter_records=_filters(_filter_record(**edit)))
    changes = cv.compare(a, b)["changes"]
    assert set(changes) == ({"filter_records", expected} if expected else {"filter_records"})


@pytest.mark.parametrize("size", [21, 44, 45, 46, 47, 49, 51])
def test_no_bitmap_claim_for_truncated_framing(size):
    record = _filter_record()[:size]
    a = dict(fixture(), filter_records=_filters(record))
    b = dict(a, source_sha256="c" * 64, filter_records=_filters(record[:-1] + b"\x12"))
    delta = cv.compare(a, b)["changes"]
    assert "filter_records" in delta
    assert not {"display_bitmap", "locate_bitmap"}.intersection(delta)


def test_new_object_ids_do_not_imply_new_point_angles_or_numbers():
    def change(b):
        for point in b["points"]:
            point["oid"] += 10
    assert compare(change)["changes"] == ["point_identity"]


def test_angles_still_follow_the_original_numbers_after_object_renumbering():
    def change(b):
        for point in b["points"]:
            point["oid"] += 10
            point["angles"] = [(point["angles"][0] + 180) % 360]
    assert set(compare(change)["changes"]) == {"point_identity", "point_angles"}


def test_bad_filter_pair_does_not_claim_matching_bitmaps():
    a = dict(fixture(), filter_records=_filters(_filter_record()))
    b = dict(a, source_sha256="b" * 64, filter_records=_filters(_filter_record()[:47]))
    assert set(cv.compare(a, b)["changes"]) == {"filter_records", "bitmap_framing"}


def test_no_comparison_from_unknown_raw_count():
    a = fixture()
    a["rust"].pop("raw_count")
    with pytest.raises(ValueError):
        cv.compare(a, deepcopy(a))


def test_order_tracks_unique_page_and_original_number_after_new_ids():
    def change(b):
        for point in b["points"]:
            point["oid"] += 20
        b["points"].reverse()
    assert set(compare(change)["changes"]) == {"point_identity", "point_order"}


def test_filter_comparison_follows_unique_page_when_records_move():
    a = fixture()
    first = _filter_record()
    second = bytearray(first)
    struct.pack_into("<I", second, 22, 24)
    a.update(filter_headers=[dict(page=6, mismatches=[]), dict(page=24, mismatches=[])],
             filter_records=_filters(first, second))
    b = dict(a, source_sha256="b" * 64, filter_headers=list(reversed(a["filter_headers"])),
             filter_records=_filters(second, _filter_record(locate=0)))
    assert "locate_bitmap" in cv.compare(a, b)["changes"]
    b["filter_records"] = _filters(second, first)
    assert set(cv.compare(a, b)["changes"]) == {"filter_records", "filter_headers"}


def test_unobserved_header_does_not_imply_an_active_word_change():
    a = dict(fixture(), filter_headers=[dict(page=None, mismatches=None)],
             filter_records=_filters(_filter_record()[:20]))
    b = dict(a, source_sha256="b" * 64, filter_records=_filters(_filter_record(active=1)))
    assert cv.compare(a, b)["changes"] == ["filter_records"]


def test_cannot_compare_through_ambiguous_page_numbers():
    a = fixture()
    a["points"][0]["number"] = 1
    a["issues"] = ["duplicate_number"]
    b = deepcopy(a)
    b["source_sha256"] = "f" * 64
    b["points"][0]["oid"] += 2
    assert cv.compare(a, b)["after"]["unresolved"]
    assert "point_order" not in cv.compare(a, b)["changes"]


def test_successful_cli_checks_pins_and_redacts_paths(tmp_path, monkeypatch, capsys):
    old, new, reader = (tmp_path / name for name in ("private-a.sym", "private-b.sym", "reader"))
    for path in (old, new, reader):
        path.write_bytes(path.name.encode())
    pins = [hashlib.sha256(p.read_bytes()).hexdigest().upper() for p in (old, new, reader)]
    monkeypatch.setattr(sys, "argv", ["compare", str(old), str(new), "--reader", str(reader),
                        "--reader-sha256", pins[2], "--before-sha256", pins[0],
                        "--after-sha256", pins[1]])
    seen = []

    def inspect(data, exe, observe):
        seen.append(data)
        assert exe == reader.resolve() and observe is cv.filter_records
        if len(seen) == 1:
            new.write_bytes(b"changed after both snapshots were pinned")
        report = fixture()
        report["source_sha256"] = hashlib.sha256(data).hexdigest()
        report.pop("reader_sha256")
        if len(seen) == 2:
            report["points"].reverse()
        return report

    monkeypatch.setattr(cv, "inspect_bytes", inspect)
    cv.main()
    output = capsys.readouterr()
    result = json.loads(output.out)
    assert not output.err and seen == [b"private-a.sym", b"private-b.sym"]
    assert not result["same_bytes"] and not result["release_authorized"]
    assert not result["vendor_verified"] and result["changes"] == ["point_order"]
    assert all(value.lower() not in output.out.lower() for value in [*pins, "private", "sha256"])


def test_object_renumbering_keeps_a_changed_key_on_a_surviving_object_visible():
    def change(b):
        b["points"][0]["oid"] += 10
        for p in b["points"]:
            p["number"] = 3 - p["number"]
    assert "point_numbers" in compare(change)["changes"]


def test_renumbered_ambiguous_rows_do_not_imply_a_known_order():
    a = fixture()
    a["points"][0]["oid"] = a["points"][1]["oid"]
    a["issues"] = ["reused_oid"]
    b = deepcopy(a)
    b["source_sha256"] = "b" * 64
    for p in b["points"]:
        p["oid"] += 10
    b["points"].reverse()
    assert "point_order" not in cv.compare(a, b)["changes"]


def test_no_private_data_from_reader_failure(tmp_path, monkeypatch, capsys):
    sample = tmp_path / "private-data.sym"
    exe = tmp_path / "private-exe"
    sample.write_bytes(b"sample")
    exe.write_bytes(b"reader")
    pin = hashlib.sha256(sample.read_bytes()).hexdigest()
    monkeypatch.setattr(sys, "argv", ["compare", str(sample), str(sample), "--reader", str(exe),
                        "--reader-sha256", hashlib.sha256(exe.read_bytes()).hexdigest(),
                        "--before-sha256", pin, "--after-sha256", pin])

    def fail(*args):
        raise cv.SubprocessError("PRIVATE EVIDENCE")

    monkeypatch.setattr(cv, "inspect_bytes", fail)
    with pytest.raises(SystemExit) as err:
        cv.main()
    output = capsys.readouterr()
    assert err.value.code == 2 and not output.out
    assert "private" not in output.err.lower() and pin not in output.err


def test_saved_page_keys_and_live_page_keys_compare_equal_across_digits():
    a = fixture()
    b = json.loads(json.dumps(a))
    assert not cv.compare(a, b)["changes"]
    assert not cv.compare(b, a)["changes"]


def test_ambiguous_sheet_counts_do_not_collapse_after_normalizing_keys():
    a = fixture()
    a["sheet_records"]["6"] = {}
    with pytest.raises(ValueError):
        cv.compare(a, deepcopy(a))
