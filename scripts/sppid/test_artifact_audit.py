import json
from pathlib import Path

import artifact_audit as audit
import pytest


def test_first_byte_preserves_signed_zero_and_length():
    assert audit.first_byte(b"same", b"same") is None
    assert audit.first_byte(b"\x00\x00", b"\x00\x80") == 1
    assert audit.first_byte(b"xy", b"xyz") == 2
    assert audit.first_byte(b"xyz", b"xy") == 2


def test_inventory_keeps_historical_identity():
    assert len(audit.HISTORY) == 10
    assert audit.HISTORY["F02-S029A"][0] == "F02-S029"
    assert audit.HISTORY["F04-S029"][0] == "F04-S028"
    assert audit.HISTORY["F04-S048"][0] == "F04-S048"
    assert len(set(audit.CASES)) == 15
    assert len(list(audit.trials())) == 120


def test_immutable_receipt(tmp_path):
    out = tmp_path / "out"
    out.mkdir()
    names = ["F01" + s for s in audit.SUFFIXES]
    for name in names:
        (out / name).write_bytes(b"abcdef")
    receipt = {name: audit.sha(out / name) for name in names}
    assert audit.check_files(out, "F01", receipt) == receipt
    (out / names[1]).write_bytes(b"abcdeg")
    with pytest.raises(ValueError):
        audit.check_files(out, "F01", receipt)
    (out / names[1]).unlink()
    with pytest.raises(ValueError):
        audit.check_files(out, "F01", receipt)


@pytest.mark.parametrize("offset,name", [(0, "direction.cos"), (8, "direction.sin")])
def test_psm_keeps_first_record_offset_and_double_bits(offset, name):
    import struct

    from artifact_pid_diff import sheet_delta

    body = bytearray(60)
    struct.pack_into("<I", body, 0, 101)
    struct.pack_into("<H", body, 18, 1)
    struct.pack_into("<dd", body, 40, 1.0, 0.0)
    a = struct.pack("<IIHI", 0x6C90F544, 1, 77, len(body)) + body
    b = bytearray(a)
    b[14 + 40 + offset] ^= 1
    delta = sheet_delta(a, b)
    (rec,) = delta["records"]
    assert rec["offset"] == 8 and rec["first"] == 14 + 40 + offset
    assert rec["oid"] == 101 and rec["fields"][0]["name"] == name
    assert rec["fields"][0]["abs"] > 0 and delta["unknown_bytes"] == 0
    b[15] ^= 1
    assert sheet_delta(a, b)["unknown_bytes"] == 1


def test_polyline_y_field_and_bad_record_length():
    import struct

    from artifact_pid_diff import sheet_delta

    payload = bytearray(56)
    struct.pack_into("<I", payload, 18, 2)
    a = struct.pack("<IIHI", 0x6C90F544, 1, 132, len(payload)) + payload
    b = bytearray(a)
    b[14 + 48] = 1
    assert sheet_delta(a, b)["records"][0]["fields"][0]["name"] == "vertex[1].y"
    with pytest.raises(ValueError):
        sheet_delta(a, b[:-1])


def test_duplicate_or_nonfinite_json_is_rejected(tmp_path):
    f = tmp_path / "file.json"
    f.write_bytes(b'{"x":false,"x":true}')
    with pytest.raises(ValueError):
        audit.read(f)
    f.write_bytes(b'{"x":NaN}')
    with pytest.raises(ValueError):
        audit.read(f)


def test_coverage_pdf_size_only(tmp_path):
    paths = [tmp_path / n for n in ("a", "b")]
    for path, count in zip(paths, (100, 101)):
        audit.save(path, {"pid_verification": {"b_level_pdf_bytes": count, "links": 2}})
    assert audit.coverage_delta(*paths) == [100, 101]
    paths[1].write_text('{"pid_verification":{"b_level_pdf_bytes":101,"links":1}}')
    with pytest.raises(ValueError):
        audit.coverage_delta(*paths)


def test_tm_rows_preserve_numeric_precision_and_reject_placement():
    x = b"1 0 0 1 5 6 Tm\n"
    y = b"1.0000000000000002 0 0 1 5 6 Tm\n"
    assert audit.changed_lines(x, y)[0]["args"] == [(0, 1.0, 1.0000000000000002)]
    for replacement in (b"1 0 0 1 5 7 Tm\n", b"1 0 0 1 5 6 cm\n", b"2 0 0 1 5 6 Tm\n"):
        with pytest.raises(ValueError):
            audit.changed_lines(x, replacement)


def test_render_and_content_are_independent(tmp_path):
    fitz = pytest.importorskip("fitz")
    pytest.importorskip("PIL")
    files = [tmp_path / n for n in ("a.pdf", "b.pdf")]
    for name in files:
        with fitz.open() as doc:
            page = doc.new_page(width=180, height=90)
            page.draw_line((10, 10), (100, 10))
            doc.save(name)
    assert audit.pdf_delta(files)["changed"] == 0


@pytest.mark.parametrize("wrong", ["input", "candidate", "key", "options", "summary", "log"])
def test_wrong_version_format_or_route_rejected(tmp_path, wrong):
    key = ("default", "r1", "F01", "dwg")
    d = tmp_path / "trial"
    d.mkdir()
    for name in ("F01.dwg", "summary.json", "convert.log"):
        (d / name).write_bytes(b"{}")
    digest = audit.sha(d / "F01.dwg")
    frozen = tmp_path / "frozen"
    receipt = {
        "key": key,
        "input": digest,
        "candidate": {"exe": "trusted"},
        "options": audit.options("default", frozen),
        "summary": digest,
        "log": digest,
    }
    receipt[wrong] = {
        "input": "other",
        "candidate": {"exe": "other"},
        "key": ("default", "r2", "F01", "dwg"),
        "options": audit.options("project", frozen),
        "summary": "forged",
        "log": "bad",
    }[wrong]
    audit.save(d / "receipt.json", receipt)
    with pytest.raises(ValueError):
        audit.check_receipt(d, key, {"exe": "trusted"}, {"F01": {"dwg": digest}}, frozen)


def test_wrong_digest_rejected_before_parsing(tmp_path):
    folder = tmp_path / "evidence"
    folder.mkdir()
    (folder / "manifest.json").write_bytes(b"invalid")
    rc = audit.main(
        [
            "verify",
            "--root",
            str(folder),
            "--frozen",
            str(tmp_path / "frozen"),
            "--digest",
            "0" * 64,
            "--report",
            str(tmp_path / "report"),
        ]
    )
    assert rc == 2
    assert not (tmp_path / "report").exists()


def test_missing_or_extra_bundle_rejected(tmp_path):
    names = ["F01" + s for s in audit.SUFFIXES]
    for name in names:
        (tmp_path / name).write_bytes(b"x")
    hashes = {n: audit.sha(tmp_path / n) for n in names}
    (tmp_path / "extra.pid").write_bytes(b"x")
    with pytest.raises(ValueError):
        audit.check_files(tmp_path, "F01", hashes)
    (tmp_path / "extra.pid").unlink()
    (tmp_path / names[0]).write_bytes(b"")
    with pytest.raises(ValueError):
        audit.check_files(tmp_path, "F01", hashes)


def test_misbound_uda_is_rejected(monkeypatch):
    payload = {
        "contract": "pid193-probe-1",
        "doc_uid": "D",
        "attrs": [[3, "wrong", "r"]],
        "graphics": [["Sheet6", 3, "POLY"]],
    }
    monkeypatch.setattr(audit.pair, "run_tool", lambda *args: json.dumps(payload))
    data = {"header": {"DocUID": "D"}, "links": {"r": [3, "model", "r"]}}
    with pytest.raises(ValueError):
        audit.pair.binary_probe(Path("a.pid"), data, Path("probe"), {})


def test_failure_and_skips_do_not_become_matches():
    assert audit.assess(audit.FAILED, None) == "failed"
    assert audit.assess(audit.CONTROL, None) == "unexpected"
    good = {
        "record_check": True,
        "pdf": {"changed": 0},
        "pid": {"unmapped": 0},
        "skipped": 5,
        "changed": [],
    }
    assert audit.assess(audit.SKIPS[0], good) == "skipped"
    assert audit.assess(audit.CONTROL, good) == "unexpected"


def test_independent_decoder_must_confirm_changed_oid():
    states = [
        {"geometry": [["Sheet6", 3, "POLY", [[0, y], [1, 2]]]], "bound": {8}}
        for y in (1.0, 1.0000000000000002)
    ]
    rec = {
        "type": 132,
        "oid": 3,
        "fields": [{"name": "vertex[0].y", "left": 1.0, "right": 1.0000000000000002}],
    }
    report = {"streams": [{"records": [rec]}]}
    assert audit.graphic_changes(states, report)
    assert rec["bound"] is False
    rec["oid"] = 8
    assert not audit.graphic_changes(states, report)


def test_duplicate_trial_and_missing_input_are_invalid(tmp_path):
    expected = {"/".join(k) for k in audit.trials()}
    for key in audit.trials():
        tmp_path.joinpath(*key).mkdir(parents=True)
    inputs = tmp_path / "inputs"
    inputs.mkdir()
    for stem in audit.CASES:
        for fmt in audit.FORMATS:
            (inputs / (stem + "." + fmt)).write_bytes(b"input")
    audit.validate_layout(tmp_path, expected)
    extra = tmp_path / "project" / "r1" / "F01" / "dwg_retry"
    extra.mkdir()
    with pytest.raises(ValueError):
        audit.validate_layout(tmp_path, expected)
    extra.rmdir()
    (inputs / "F01.dxf").unlink()
    with pytest.raises(ValueError):
        audit.validate_layout(tmp_path, expected)


def test_xref_distinguishes_offsets_from_object_stream_indices(tmp_path):
    path = tmp_path / "p.pdf"
    content = b"1 0 obj\n2 0 obj\nstartxref\n8\n%%EOF"
    path.write_bytes(content)

    class FakePdf:
        inner = b"3 0 <<>>"
        ordinal = 0

        def xref_get_key(self, idx, key):
            return (
                "key",
                {"Index": "[0 4]", "W": "[1 3 2]", "Type": "/ObjStm", "N": "1", "First": "4"}[key],
            )

        def xref_length(self):
            return 4

        def xref_stream(self, idx):
            if idx == 1:
                return self.inner
            return (
                bytes(6)
                + bytes.fromhex("01 000000 0000  01 000008 0000  02 000001")
                + self.ordinal.to_bytes(2, "big")
            )

    doc = FakePdf()
    audit.check_xref(doc, 2, path)
    doc.ordinal = 1
    with pytest.raises(ValueError, match="object index"):
        audit.check_xref(doc, 2, path)
    doc.ordinal = 0
    path.write_bytes(b"9" + content[1:])
    with pytest.raises(ValueError, match="direct PDF offset"):
        audit.check_xref(doc, 2, path)


def test_private_baseline_is_independent(tmp_path, monkeypatch):
    pins = tmp_path / "private.json"
    audit.save(pins, {"exe": "trusted"})
    monkeypatch.setenv("PID265_PINS", str(pins))
    assert audit.trusted_pins() == {"exe": "trusted"}
    monkeypatch.setenv("PID265_PINS", str(Path(audit.__file__).resolve()))
    with pytest.raises(ValueError, match="outside"):
        audit.trusted_pins()
    monkeypatch.setenv("PID265_PINS", str(pins))
    with pytest.raises(ValueError, match="independent"):
        audit.resources(tmp_path)
