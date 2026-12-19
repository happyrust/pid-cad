"""Synthetic fixtures, no project drawings or system fonts needed."""
import hashlib
import json
import importlib.util
from pathlib import Path

import pytest


spec = importlib.util.spec_from_file_location("trace_legend_plot", Path(__file__).with_name("trace_legend_plot.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


@pytest.mark.parametrize("shift", range(8))
def test_literal_checks_both_partial_bytes_and_ambiguity(shift):
    label = "abc\ue001"
    raw = label.encode("utf-16-le")
    bits = "1" * shift + "".join(f"{c:08b}" for c in raw) + "1" * (8 - shift)
    data = int(bits, 2).to_bytes(len(raw) + 1, "big")
    assert audit.dwg_literal(data, label) == {"state": "unique_literal", "bit_offset": shift}
    assert audit.dwg_literal(data * 2, label)["state"] == "ambiguous"
    for index in [shift, shift + 8 * len(raw) - 1]:
        changed = bytearray(data)
        changed[index // 8] ^= 1 << (7 - index % 8)
        assert audit.dwg_literal(changed, label)["state"] == "not_found_inconclusive"


def test_trace_and_reject_unrelated_evidence(tmp_path):
    stem = "F01-S004"
    text = 'x\\"字\ue123\uffc6'
    dwg = b"AC1032" + text.encode("utf-16-le")
    original = tmp_path / "original.dwg"
    original.write_bytes(dwg)
    dxf = f"0\nSECTION\n2\nENTITIES\n0\nTEXT\n5\nAB\n1\n{text}\n0\nENDSEC\n0\nEOF\n".encode()
    problem = stem + r''': no face draws '\u{e123}', 'ￆ' of the label "x\\\"字\u{e123}ￆ", which names Test'''
    report = {"files_failed": 1, "files_converted": 0, "files_sha256": {}, "errors": [problem]}
    a, b = tmp_path / "retry-dwg", tmp_path / "retry-dxf"
    for name, ext, data, folder in (("drawings", "dwg", dwg, a), ("derived", "dxf", dxf, b)):
        (tmp_path / name).mkdir()
        (folder / "out").mkdir(parents=True)
        for base in (tmp_path / name, folder):
            (base / f"{stem}.{ext}").write_bytes(data)
        (folder / "summary.json").write_text(json.dumps(report), encoding="utf-8")
    digest = hashlib.sha256(dwg).hexdigest()
    row = {"stem": stem, "sha256": digest, "dxf_sha256": hashlib.sha256(dxf).hexdigest(),
           "sheet": {"kind": "legend", "suspect_text": [171], "handles": [171]}}
    plan = tmp_path / "sheets.json"
    plan.write_text(json.dumps({"sources": [{"source_sha256": digest, "sheets": [row]}]}), encoding="utf-8")
    result = audit.trace(plan, original, stem, a, b)
    assert result["plot_missing_both"] == ["U+E123", "U+FFC6"]
    assert result["status"] == "plot_failed" and result["private_use"] == 1
    assert "字" not in str(result) and str(tmp_path) not in str(result)
    with pytest.raises(ValueError, match="label mismatch"):
        audit.plot_failure(problem, text + "2")
    with pytest.raises(ValueError, match="one matching"):
        audit.read_label(dxf * 2, 171)
    (b / "out" / "partial.pid").touch()
    with pytest.raises(ValueError, match="not empty"):
        audit.trace(plan, original, stem, a, b)
    original.write_bytes(b"changed")
    with pytest.raises(ValueError, match="digest mismatch"):
        audit.trace(plan, original, stem, a, b)
