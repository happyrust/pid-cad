"""Synthetic controls only. No access to either the engineering corpus or a converter."""

import hashlib
import json
import math
import struct

import cross_format_audit as audit
import pytest
from cross_format_angles import (
    angle_evidence,
    arc_points,
    choose_degrees,
    lettered,
    ordered_matches,
    stage_controls,
)
from cross_format_batch import (
    FORMATS,
    SUFFIXES,
    check_driver,
    check_index,
    match_frame,
    rollup,
    verify_file,
)
from cross_format_dwg import BitReader, crc16, decompress, handle_map


def test_angle_with_no_inverse_and_the_two_neighbors():
    rad = 0.049
    d, step = choose_degrees(rad)
    assert d == 2.807493196141034 and step is None
    assert math.radians(math.nextafter(d, -math.inf)) == math.nextafter(rad, -math.inf)
    assert math.radians(d) == math.nextafter(rad, math.inf)
    assert angle_evidence(rad, d) == "gap"
    assert choose_degrees(math.radians(d))[0] == d


def test_search_recovers_invertible_angle():
    d, step = choose_degrees(0.1)
    assert step == -1 and math.radians(d) == 0.1
    assert angle_evidence(0.1, d) == "recovered"
    assert angle_evidence(0.0, 0.0) == "exact"


@pytest.mark.parametrize("deg", [math.nan, math.inf, 1.0, 0.0])
def test_bad_angle_or_true_rotation_rejected(deg):
    with pytest.raises(ValueError):
        angle_evidence(0.049, deg)


def test_one_ulp_can_change_sampling_and_visible_geometry():
    end = 7 * (math.tau / 48)
    d, step = choose_degrees(end)
    assert step is None and d == 52.5
    a = arc_points(0, 0, 100, 0, end)
    b = arc_points(0, 0, 100, 0, math.radians(d))
    assert (len(a), len(b)) == (8, 9)
    assert stage_controls()["arc"]["deviation_mm"] == pytest.approx(0.21410767614)
    assert stage_controls()["arc"]["vertices"] == [8, 9]


def test_same_angle_can_share_an_axis_in_the_plot():
    assert lettered(math.radians(0.05))[0] == "horizontal"
    assert lettered(-math.pi / 2 - 1e-14)[0] == "vertical"
    assert lettered(math.radians(0.13))[0] == "original"
    assert lettered(math.radians(89.96))[0] == "tenth"


def test_duplicate_arcs_conserve_multiplicity_and_order():
    paired = ordered_matches([b"a", b"b", b"a"], [(3, b"a"), (6, b"b"), (9, b"a")])
    assert paired == [3, 6, 9]
    for earlier in [
        [(3, b"a"), (6, b"b")],
        [(9, b"a"), (6, b"b"), (3, b"a")],
        [(3, b"a"), (4, b"a"), (6, b"b"), (9, b"a")],
    ]:
        with pytest.raises(ValueError):
            ordered_matches([b"a", b"b", b"a"], earlier)


def test_old_same_number_wrong_frame_cannot_replace_predecessor():
    current = {
        "number": "A",
        "title": "B",
        "revision": "C",
        "bounds": [0, 0, 10, 10],
        "kind": "process",
        "frame_handles": [33],
        "handles": [33, 49],
    }
    stale = dict(current, bounds=[0, 0, 11, 10], frame_handles=[34])
    assert match_frame(current, {"F02-S021": current, "F02-S029": stale}) == "F02-S021"
    for old in ({"F02-S029": stale}, {"F02-S021": current, "F02-S029": current}):
        with pytest.raises(ValueError):
            match_frame(current, old)


def receipt(names):
    return {k: hashlib.sha256(k.encode()).hexdigest() for k in names}


def test_every_suffix_and_raw_hash_required():
    stems = ["F01", "F02-S001"]
    proofs = receipt([s + ext for s in stems for ext in SUFFIXES])
    check_index(proofs, stems)
    for bad in (
        dict(proofs, extra="a" * 64),
        dict(proofs, **{"F01.pid": "g" * 64}),
        {k: v for k, v in proofs.items() if k != "F01_Data.xml"},
    ):
        with pytest.raises(ValueError):
            check_index(bad, stems)


def test_union_cross_format_is_separate_from_rerun():
    stems = ["F01", "F02-S001"]
    a = receipt([s + ext for s in stems for ext in SUFFIXES])
    b = {**a, **{f"F01{s}": "1" * 64 for s in (".pid", ".pidplot.pdf", "_Coverage.json")}}
    runs = {(n, f): dict(a if f == "dwg" else b) for n in (1, 2) for f in FORMATS}
    report = rollup(runs, stems)
    assert report["affected"] == ["F01"]
    assert report["identical_files"] == 7
    assert report["xml_equal"] == 4
    assert report["repeat_equal"] == {"dwg": 10, "dxf": 10}
    runs[2, "dxf"]["F01.pid"] = "2" * 64
    with pytest.raises(ValueError):
        rollup(runs, stems)


def test_round_and_configuration_are_proven_by_driver(tmp_path):
    cmd = [
        "pid_convert",
        "input",
        "--seed-pid",
        "seed",
        "--sym-dir",
        "project",
        "--verify-plot",
        "--out",
        str(tmp_path / "round2"),
    ]
    check_driver({"rc": 0, "cmd": cmd, "extra": {}}, cmd)
    for wrong in [
        cmd[:-1] + [str(tmp_path / "round1")],
        cmd[:4] + cmd[6:],
        ["old"] + cmd[1:],
        cmd + ["--class-map", "other"],
    ]:
        with pytest.raises(ValueError):
            check_driver({"rc": 0, "cmd": wrong, "extra": {}}, cmd)
    with pytest.raises(ValueError):
        check_driver({"rc": 0, "cmd": cmd, "extra": {"OCS_PID_SYM_DIR": "wrong"}}, cmd)


def test_same_length_swap_and_truncation_rejected(tmp_path):
    a = b"pdf123"
    digest = hashlib.sha256(a).hexdigest()
    path = tmp_path / "a.pdf"
    path.write_bytes(a)
    verify_file(path, digest)
    for wrong in (b"pdf124", b"pdf12", b""):
        path.write_bytes(wrong)
        with pytest.raises(ValueError):
            verify_file(path, digest)
    path.unlink()
    with pytest.raises(ValueError):
        verify_file(path, digest)


def coverage(n, other=1):
    return json.dumps({"pid_verification": {"b_level_pdf_bytes": n}, "x": other}).encode()


def test_coverage_size_is_evidence_only_for_length():
    assert audit.check_coverage(coverage(3), coverage(3), [3, 3]) is None
    assert audit.check_coverage(coverage(3), coverage(4), [3, 4]) == coverage(3).index(b"3")
    for wrong in [coverage(3), coverage(4, 2), coverage(4) + b" ", coverage(4.0)]:
        with pytest.raises(ValueError):
            audit.check_coverage(coverage(3), wrong, [3, 4])


def test_cannot_claim_success_on_unexplained_bytes_or_direct_binding():
    rec = {"fields": [{"name": "vertex[1].y", "abs": 1e-16}], "bound": False, "unknown_bytes": 0}
    stream = {"records": [rec], "unknown_bytes": 0, "path": ["Sheet6"], "bytes": 1}
    pid = {"streams": [stream], "unmapped": 0, "first": 20}
    audit.validate_pid(pid)
    for obj, key, wrong in [
        (pid, "unmapped", 1),
        (stream, "unknown_bytes", 1),
        (rec, "bound", True),
        (rec, "unknown_bytes", 1),
        (rec["fields"][0], "name", "insertion.x"),
        (rec["fields"][0], "abs", 1e-5),
    ]:
        saved = obj[key]
        obj[key] = wrong
        with pytest.raises(ValueError):
            audit.validate_pid(pid)
        obj[key] = saved


def test_unaligned_angle_bits_and_modular_handle_bounds():
    encoded = struct.pack("<d", 0.049)
    buf = (int.from_bytes(encoded, "big") << 5).to_bytes(9, "big")
    reader = BitReader(buf)
    assert reader.bits(3) == 0
    assert reader.double() == 0.049
    with pytest.raises(ValueError):
        reader.bits(6)
    assert crc16(b"123456789") == 0x7E6C
    with pytest.raises(ValueError):
        handle_map(b"\x00\x05\x84")


def test_truncated_and_invalid_compression_do_not_yield_evidence():
    assert decompress(b"\x01abcd\x11", 4) == b"abcd"
    for damaged in (b"", b"\x01ab", b"\x40\x80", b"\x01abcde"):
        with pytest.raises(ValueError):
            decompress(damaged, 9)


def test_public_row_is_an_allowlist():
    private = "customer-name-DO-NOT-EMIT"
    result = {
        "files": {k: {"first": None, "sizes": [12, 12], "path": private} for k in SUFFIXES},
        "bindings": 2,
        "raw_equal": True,
        "decoded": 0,
        "matches": [{"angle": {"handle": 10032, "rad": private}}],
        "pid": {"streams": [], "customer": private},
        "pdf": None,
    }
    row = json.dumps(audit.public_row(result))
    assert private not in row and "10032" not in row


def test_missing_evidence_is_invalid_and_silent_about_private_paths(tmp_path, capsys):
    root = tmp_path / "secret-client-name"
    rc = audit.main(["--inventory", str(root), "--digest", "0" * 64])
    output = capsys.readouterr()
    assert rc == 2 and not output.out and "secret-client-name" not in output.err


def test_private_output_never_overwrites_a_prior_file(tmp_path):
    inventory = tmp_path / "pinned.json"
    report = tmp_path / "prior.json"
    inventory.write_bytes(b"{}")
    report.write_bytes(b"keep")
    assert (
        audit.main(["--inventory", str(inventory), "--digest", "0" * 64, "--detail", str(report)])
        == 2
    )
    assert report.read_bytes() == b"keep"


def test_controls_cli_is_standalone(capsys):
    assert audit.main(["--controls"]) == 0
    assert json.loads(capsys.readouterr().out)["arc"]["vertices"] == [8, 9]


def test_changed_fields_cannot_be_hidden_by_rounding():
    from cross_format_angles import Page

    page = Page.from_frame([0, 0, 420, 297])
    a, b = 100.0, math.nextafter(100.0, math.inf)
    assert round(a, 6) == round(b, 6)
    assert page.point((12.0, a)) != page.point((12.0, b))
    assert Page.from_frame([0, 0, 126000.0008, 89100.0]).units == 100


def test_reject_driver_on_failed_run_or_multiple_commands():
    with pytest.raises(ValueError):
        check_driver({"rc": 1, "args": ["exe"]}, ["exe"])
    with pytest.raises(ValueError):
        check_driver({"rc": 0, "args": ["exe"], "cmd": ["exe"]}, ["exe"])


def test_duplicate_json_key_cannot_hide_report_drift():
    from artifact_audit import pair

    corrupt = b'{"pid_verification":{"b_level_pdf_bytes":3,"b_level_pdf_bytes":4}}'
    with pytest.raises((ValueError, pair.AuditError)):
        audit.check_coverage(corrupt, coverage(4), [4, 4])


def test_input_frame_requires_nonempty_geometry_and_entity_handles():
    incomplete = {
        "number": "A",
        "title": "B",
        "revision": None,
        "bounds": [],
        "frame_handles": [],
        "handles": [],
    }
    with pytest.raises(ValueError):
        match_frame(incomplete, {"F01": incomplete})


def test_real_translation_or_matrix_scale_rejected():
    import artifact_audit as prior

    with pytest.raises(ValueError):
        prior.changed_lines(b"1 0 0 1 42 32 Tm", b"1 0 0 1 43 32 Tm")
    with pytest.raises(ValueError):
        prior.changed_lines(b"1 0 0 1 42 32 Tm", b"1.1 0 0 1 42 32 Tm")


def test_block_mirror_applies_to_the_baseline():
    from cross_format_angles import Page, text_pose, transform

    page = Page(1.0, (0.0, 0.0))
    block = {10: 0, 20: 0}
    ins = {10: 10, 20: 10, 41: -1, 42: 1}
    text = {10: 1, 20: 2, 40: 2}
    xycs = text_pose(text, page, 0, transform(ins, block, 0))
    assert xycs[0] == pytest.approx(0.009)
    assert xycs[2] == -1
    assert text_pose(text, page, 0)[2] == 1


def test_content_identity_does_not_cover_an_extra_artifact():
    stems = ["F01"]
    complete = receipt(["F01" + suffix for suffix in SUFFIXES])
    runs = {(n, f): complete.copy() for n in (1, 2) for f in FORMATS}
    runs[1, "dwg"]["F01.extra"] = "0" * 64
    with pytest.raises(ValueError):
        rollup(runs, stems)


def test_lz_copy_and_zero_length_reference():
    assert decompress(b"\x01abcd\x4c\x00", 7) == b"abcdabc"
    with pytest.raises(ValueError):
        decompress(b"\x01abcd\x4c\x00", 6)


def test_dwg_rejects_wrong_versions_and_partial_maps():
    from cross_format_dwg import Drawing

    for data in (b"", b"AC1015", b"AC1032"):
        with pytest.raises(ValueError):
            Drawing(data)


def test_dxf_duplicate_angle_rejected():
    from cross_format_sources import dxf_records

    source = b"0\nSECTION\n2\nENTITIES\n0\nARC\n50\n10\n50\n11\n0\nENDSEC\n"
    with pytest.raises(ValueError):
        list(dxf_records(source))


def test_dwg_primitive_lengths_and_default_coordinates():
    with pytest.raises(ValueError):
        BitReader(b"\xff").compressed()
    assert BitReader(b"\x00").defaulted(2.5) == 2.5
    assert BitReader(b"\x40").compressed() == 1.0
    assert BitReader(b"\x80").compressed() == 0.0
    with pytest.raises(ValueError):
        BitReader(b"\x00").bits(65)
    with pytest.raises(ValueError):
        BitReader(struct.pack("<d", math.inf)).double()


def test_standalone_dwgs_validate_record_handle_crc_and_original_radians():
    from cross_format_dwg import Drawing

    # AC1032 ARC. The bit stream is deliberately not byte-aligned.
    value = 0.049
    bits = "00" + "00010001" + "00000001" + "00000011"
    bits += "10" + "0" + "10" + "10" + "10"  # EED, proxy, mode, reactors, flags
    bits += "10" + "01" + "0" * 17 + "10" + "0" * 8
    bits += "10" * 3 + "01" + "11"  # origin, unit radius, default thickness and normal
    bits += "00" + "".join(f"{c:08b}" for c in struct.pack("<d", value)) + "01"
    payload = int(bits.ljust((len(bits) + 7) // 8 * 8, "0"), 2).to_bytes(
        (len(bits) + 7) // 8, "big"
    )
    record = struct.pack("<HB", len(payload), 0) + payload
    drawing = object.__new__(Drawing)
    drawing.objects = record + struct.pack("<H", crc16(record))
    drawing.offsets = {3: 0, 4: 0}
    assert drawing.entity(3, "ARC").angle.hex() == value.hex()
    assert drawing.entity(3, "ARC").end == 1.0
    with pytest.raises(ValueError):
        drawing.entity(4, "ARC")
    with pytest.raises(ValueError):
        drawing.entity(3, "TEXT")
    drawing.objects = drawing.objects[:-1] + bytes([drawing.objects[-1] ^ 1])
    with pytest.raises(ValueError):
        drawing.entity(3, "ARC")


def test_two_point_arcs_are_indexed_as_lines():
    line = bytearray(50)
    struct.pack_into("<dddd", line, 18, 0.0, 0.0, 1.0, 2.0)
    raw = struct.pack("<IIHI", 0x6C90F544, 1, 0x18, len(line)) + line
    assert audit._series(raw) == {0: line[18:]}


def test_control_uses_unsnapped_custom_paper_width():
    from cross_format_angles import Page

    p = Page.from_frame([10000.0, 3000.0, 136000.0008, 92100.0])
    assert p.units == 100
    assert abs(p.point((10000.0, 3000.0))[0]) < 1.0e-15
    assert p.point((136000.0008, 92100.0))[0] == pytest.approx(1.260000008, abs=1.0e-14)


def test_no_files_outside_profile_are_read(tmp_path):
    from cross_format_batch import Evidence

    obj = object.__new__(Evidence)
    obj.selected = ["F01"]
    for st, ext in [("../F01", "dwg"), ("F01", "xml"), ("F99", "dwg")]:
        with pytest.raises(ValueError):
            obj.source(st, ext)


def test_real_coordinate_and_rotation_drift_not_masked_by_zero_pixels():
    from cross_format_angles import angle_evidence

    # Two close degree inputs can be below one pixel and still be wrong.
    with pytest.raises(ValueError):
        angle_evidence(0.049, math.degrees(0.049) + 1.0e-13)
    with pytest.raises(ValueError):
        audit._graphic_count([["Sheet6", 11, 0.1]], [["Sheet6", 11, 0.100001]])


def test_stable_total_does_not_allow_an_xml_change():
    names = ["F01" + suffix for suffix in SUFFIXES]
    a = receipt(names)
    b = dict(a)
    b["F01_Meta.xml"] = "1" * 64
    x = {(n, f): (a if f == "dwg" else b) for n in (1, 2) for f in FORMATS}
    result = rollup(x, ["F01"])
    assert result["xml_equal"] == 1
    assert result["affected"] == ["F01"]
    assert result["by_type"]["_Meta.xml"] == ["F01"]


def test_driver_receipt_and_round_count_are_mandatory():
    with pytest.raises(ValueError):
        rollup({(1, "dwg"): {}, (1, "dxf"): {}}, ["F01"])
    with pytest.raises(ValueError):
        check_driver({"rc": False, "cmd": ["tool"]}, ["tool"])


def test_unrelated_coverage_digit_is_not_the_pdf_length():
    other = b'{"pid_verification":{"b_level_pdf_bytes":3},"x":3}'
    with pytest.raises(ValueError):
        audit.check_coverage(other, other[:-2] + b"4}", [3, 3])


def test_authentic_gap_is_not_permission_to_change_edge_cases():
    for steps in (7, 14, 28):
        theta = steps * (math.tau / 48.0)
        d, _ = choose_degrees(theta)
        assert angle_evidence(theta, d) == "gap"
        assert len(arc_points(0, 0, 100, 0, theta)) + 1 == len(
            arc_points(0, 0, 100, 0, math.radians(d))
        )


def test_rejection_command_keeps_invalid_inventory_private(tmp_path, capsys):
    from cross_format_rejections import main

    p = tmp_path / "secret-project.json"
    assert main(["--inventory", str(p), "--digest", "0" * 64]) == 2
    response = capsys.readouterr()
    assert not response.out and "secret-project" not in response.err


def test_dwg_crc_and_two_byte_truncation_rejected():
    from cross_format_dwg import Drawing

    data = object.__new__(Drawing)
    data.objects = b"\x05\x00\x01\x00"
    data.offsets = {42: 0}
    with pytest.raises(ValueError):
        data.entity(42, "ARC")


def test_dxf_text_direction_and_two_legitimate_numeric_cases():
    from cross_format_sources import dxf_records

    tags = b"0\nSECTION\n2\nENTITIES\n0\nTEXT\n5\nAB\n50\n0.5\n0\nENDSEC\n0\nEOF\n"
    seen = [record for s, b, record in dxf_records(tags) if record[0] == b"TEXT"]
    assert len(seen) == 1
    assert seen[0][50] == b"0.5"
    assert angle_evidence(0.1, choose_degrees(0.1)[0]) == "recovered"
    assert angle_evidence(1.0, math.degrees(1.0)) == "exact"


def test_invalid_coverage_remains_invalid_with_same_pixel_count():
    a = coverage(5)
    with pytest.raises(ValueError):
        audit.check_coverage(a, a, [4, 4])


def test_identical_bytes_are_distinct_from_no_binding_evidence():
    good = {"first": None, "streams": [], "unmapped": 0}
    audit.validate_pid(good)
    with pytest.raises(ValueError):
        audit.validate_pid({**good, "unmapped": 1})


def test_page_shape_change_is_not_implicitly_accepted():
    from cross_format_angles import Page

    with pytest.raises(ValueError):
        Page.from_frame((0.0, 0.0, 20.0, 4.0))


def test_ledger_disallows_linked_raw_inputs(tmp_path):
    file = tmp_path / "seed.pid"
    file.write_bytes(b"raw")
    link = tmp_path / "another.pid"
    link.hardlink_to(file)
    with pytest.raises(ValueError):
        verify_file(link, hashlib.sha256(b"raw").hexdigest())
    assert file.read_bytes() == b"raw"
