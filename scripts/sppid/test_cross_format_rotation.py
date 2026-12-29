"""Small, public controls for a cross-format direction change. No customer files."""

import math

import cross_format_audit as audit
import pytest
from cross_format_angles import choose_degrees, lettered


def plot_pair(tmp_path, *, alter=False, directions=None):
    fitz = pytest.importorskip("pymupdf")
    pytest.importorskip("PIL")
    if directions is None:
        angle = 0.0018
        degrees, step = choose_degrees(angle)
        assert step is None and degrees == 0.10313240312354818
        angles = (angle, math.radians(degrees))
        # Plotting consumes the angle decoded from the PID direction vector.
        directions = [lettered(math.atan2(math.sin(v), math.cos(v)))[1:] for v in angles]
    paths = []
    for index, (cos, sin) in enumerate(directions):
        width = 0.75
        lead = cos * width
        if alter and index:
            lead = math.nextafter(lead, math.inf)
        raw = f"BT /helv 10 Tf\n{lead} {sin * width} {-sin} {cos} 32 40 Tm\n(X) Tj ET\n"
        path = tmp_path / f"{index}.pdf"
        with fitz.open() as doc:
            page = doc.new_page(width=120, height=90)
            page.insert_text((32, 40), "X")
            doc.update_stream(page.get_contents()[0], raw.encode(), compress=False)
            doc.save(path, no_new_id=True, deflate=False)
        paths.append(path)
    return paths, [(0, (0, 0), *directions)] if directions[0] != directions[1] else []


def test_hidden_width_change_is_not_explained_by_source_rotation(tmp_path):
    paths, turned = plot_pair(tmp_path, alter=True)
    with pytest.raises(ValueError, match="matrix scale"):
        audit._pdf(paths, turned)


def test_original_direction_change_accounts_for_both_columns(tmp_path):
    paths, turned = plot_pair(tmp_path)
    result = audit._pdf(paths, turned)
    assert result["gray"]["changed"] == result["changed"] == 0
    assert result["objects"][0]["tm"][0]["record"] == 0
    assert paths[0].read_bytes() != paths[1].read_bytes()


@pytest.mark.parametrize(
    ("bad", "reason"),
    [
        (b"0.7500000000000001 0 0 1 4 5 Tm\n", "scale"),
        (b"0.75 0 0 1.0000000000000002 4 5 Tm\n", "direction"),
        (b"0.75 0 0 1 4 6 Tm\n", "translation"),
        (b"0.75 0 0 1.0 4 5 Tm\n", "spelling"),
        (b"0.75 0 0 1 4 5 Tm\r\n", "spelling"),
        (b"0.75 0 NaN 1 4 5 Tm\n", "number"),
    ],
)
def test_same_raster_cannot_clear_other_matrix_edits(bad, reason):
    with pytest.raises(ValueError, match=reason):
        audit.check_text_matrix([b"0.75 0 0 1 4 5 Tm\n", bad], [(1.0, 0.0)] * 2)


@pytest.mark.parametrize("source", [1.054e-12, 0.002296, 1.57075055, 0.049])
def test_degree_field_loses_information_even_with_an_exact_decimal(source):
    from fractions import Fraction

    from cross_format_angles import degree_collision

    degrees, _ = choose_degrees(source)
    # Independently round the exact dyadic product using the locked conversion factor.
    factor = Fraction.from_float(float.fromhex("0x1.1df46a2529d39p-6"))
    decoded = float(Fraction(degrees) * factor)
    assert decoded != source
    assert degree_collision(source, degrees) is True
    assert choose_degrees(decoded)[0] == degrees
    assert degree_collision(decoded, degrees) is False
    with pytest.raises(ValueError):
        degree_collision(source, math.nextafter(degrees, math.inf))


def test_a_different_inverse_breaks_the_other_representable_source():
    from fractions import Fraction

    before = 0.002296
    after = math.nextafter(before, math.inf)
    assert before != after
    d, _ = choose_degrees(before)
    assert choose_degrees(after)[0] == d
    assert math.radians(d) == after
    # Delay rounding until AFTER division. This repairs one original at the
    # expense of the other with the very same group 50.
    assert float(Fraction(d) * Fraction(math.pi) / 180) == before


def test_invisible_header_edit_cannot_be_charged_to_a_text_matrix(tmp_path):
    paths, turned = plot_pair(tmp_path)
    raw = paths[1].read_bytes()
    pos = raw.index(b"%", 1) + 1
    assert raw[pos] >= 128
    paths[1].write_bytes(raw[:pos] + bytes([raw[pos] ^ 1]) + raw[pos + 1 :])
    with pytest.raises(ValueError, match="PDF envelope"):
        audit._pdf(paths, turned)


def test_turn_trace_records_only_angular_evidence():
    from cross_format_audit import rotation_trace

    src = 0.002296
    deg, _ = choose_degrees(src)
    entry = {
        "kind": "TEXT",
        "code": 50,
        "rad": src.hex(),
        "degrees": deg.hex(),
        "read": math.radians(deg).hex(),
        "handle": 9001,
    }
    matched = [{"record": 0, "method": "text_pose", "angle": entry}]
    assert rotation_trace([entry], matched, [(0, (), (), ())]) == {
        "degree_collisions": 1,
        "source_gaps": 1,
        "text_records": [0],
        "insert_records": [],
        "predicted_tm_records": [0],
    }
    with pytest.raises(ValueError):
        rotation_trace([dict(entry, read=src.hex())], matched, [])


def test_shifted_whitespace_is_not_a_rotation_change():
    with pytest.raises(ValueError, match="spelling"):
        audit.check_text_matrix([b" 1 0 0 1 1 1 Tm", b"1 0 0 1 1 1 Tm "], [(1.0, 0.0)] * 2)


def text_sheet(poses):
    """Only an in-memory Sheet6 record chain, never a native drawing."""
    import struct

    out = struct.pack("<II", 0x6C90F544, len(poses))
    for i, pose in enumerate(poses):
        body = struct.pack("<I14xHHH", 10 + i, 1, 1, 1) + b"X\0"
        body += struct.pack("<dddd4x", *pose)
        out += struct.pack("<HI", 0x4D, len(body)) + body
    return out


def poses_from_group_50(angle, direct):
    from cross_format_angles import Page, text_pose, transform

    page = Page(1.0, (0.0, 0.0))
    text = {10: 0, 20: 0, 40: 2, 72: 4, 11: 0, 21: 1}
    if direct:
        return text_pose(text, page, angle)
    place = transform({10: 500, 20: 500, 41: -1, 42: 1}, {}, angle)
    return text_pose(text, page, 0.0, place)


@pytest.mark.parametrize(
    ("angles", "expected", "turns"),
    [
        (
            [(1.054e-12, True), (1.054e-12, True)],
            ["direction.sin", "direction.sin"],
            [],
        ),
        (
            [(0.0018, True), (1.57075055, False)],
            ["direction.sin", "direction.cos"],
            [0],
        ),
    ],
)
def test_two_record_direction_and_companion_files(tmp_path, angles, expected, turns):
    from artifact_pid_diff import first_byte, sheet_delta
    from cross_format_candidate import compare_files

    original, readback = [], []
    for value, direct in angles:
        degrees, _ = choose_degrees(value)
        original.append(poses_from_group_50(value, direct))
        readback.append(poses_from_group_50(math.radians(degrees), direct))
    assert [p[:2] for p in original] == [p[:2] for p in readback]
    left, right = text_sheet(original), text_sheet(readback)
    delta = sheet_delta(left, right)
    assert len(left) == len(right) and first_byte(left, right) is not None
    assert delta["unknown_bytes"] == 0
    assert [r["fields"][0]["name"] for r in delta["records"]] == expected
    assert all(len(r["fields"]) == 1 for r in delta["records"])
    directions = [
        [lettered(math.atan2(p[3], p[2])) for p in poses] for poses in (original, readback)
    ]
    assert [i for i, (x, y) in enumerate(zip(*directions)) if x != y] == turns
    pdfs, turned = plot_pair(tmp_path, directions=[p[0][1:] for p in directions])
    assert [v[0] for v in turned] == turns
    if turns:
        assert audit._pdf(pdfs, turned)["changed"] == 0
    else:
        assert pdfs[0].read_bytes() == pdfs[1].read_bytes()
    bundles = []
    for index, pid in enumerate((left, right)):
        files = {".pidplot.pdf": pdfs[index]}
        size = pdfs[index].stat().st_size
        for suffix, data in (
            (".pid", pid),
            ("_Data.xml", b"<data/>"),
            ("_Meta.xml", b"<meta/>"),
            ("_Coverage.json", b'{"pid_verification":{"b_level_pdf_bytes":%d}}' % size),
        ):
            files[suffix] = tmp_path / (str(index) + suffix)
            files[suffix].write_bytes(data)
        bundles.append(files)
    raw = compare_files(*bundles)
    row = audit.classify(0, 0, raw)
    assert not row["raw_equal"]
    different = {k for k, offset in row["first"].items() if offset is not None}
    assert different == ({".pid", ".pidplot.pdf", "_Coverage.json"} if turns else {".pid"})
    cov = [bundle["_Coverage.json"].read_bytes() for bundle in bundles]
    assert audit.check_coverage(*cov, row["pdf_bytes"]) == row["first"]["_Coverage.json"]
    with pytest.raises(ValueError):
        audit.check_coverage(cov[0], cov[1] + b" ", row["pdf_bytes"])


@pytest.mark.parametrize("index", [4, 5, 6, 7, 8, 9, 10, 11, 12])
def test_unrelated_probe_change_on_the_same_text_record_stays_unexplained(index):
    from artifact_pid_diff import sheet_delta

    poses = [poses_from_group_50(v, True) for v in (1.054e-12, 1.0540000000000002e-12)]
    sheets = [text_sheet([p]) for p in poses]
    rec = sheet_delta(*sheets)["records"][0]
    graphics = [
        ["Sheet6", 10, "TEXT", "X", 0.01, math.atan2(s, c), 1, x, y, c, 0.1, 0.1, 0]
        for x, y, c, s in poses
    ]
    audit.check_text_probe(graphics, sheets, rec)
    graphics[1][index] = math.nextafter(graphics[1][index], math.inf)
    with pytest.raises(ValueError, match="probe"):
        audit.check_text_probe(graphics, sheets, rec)


def test_xref_entry_must_follow_the_stream_displacement():
    # The free entry and object-stream indices do not move. A direct offset
    # changes only if the stream is physically before that object.
    left = bytes.fromhex("00000000ffff 010000100000 010000800000 020000020003")
    right = bytes.fromhex("00000000ffff 010000100000 0100007e0000 020000020003")
    audit.check_xref_shift(left, right, 0x50, -2)
    for pos in (0, 4, 9, 10, 12, 15, 16, 21, 23):
        bad = bytearray(right)
        bad[pos] ^= 1
        with pytest.raises(ValueError, match="xref"):
            audit.check_xref_shift(left, bad, 0x50, -2)


def test_probe_cannot_replace_the_same_label_in_both_outputs():
    from artifact_pid_diff import sheet_delta

    poses = [poses_from_group_50(v, True) for v in (1.054e-12, 1.0540000000000002e-12)]
    sheets = [text_sheet([p]) for p in poses]
    record = sheet_delta(*sheets)["records"][0]
    graphics = [
        ["Sheet6", 10, "TEXT", "Y", 0.01, math.atan2(s, c), 1, x, y, c, 0.1, 0.1, 0]
        for x, y, c, s in poses
    ]
    with pytest.raises(ValueError, match="probe"):
        audit.check_text_probe(graphics, sheets, record)
