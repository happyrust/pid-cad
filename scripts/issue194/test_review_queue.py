import hashlib
import json
from pathlib import Path

import pytest

from review_queue import queue, write_report, evidence_state, csv_cell


def assets(tmp_path):
    catalog = {"reviewed": {"inline_mm": [{"source": {"symbol_sha256": "a"}, "angle_deg": 0,
                                           "nominal": "2in", "family": "G2"}]}, "entries": []}
    ledger = []
    for index, role in enumerate(["element", "connector", "label_template", "line_style", "annotation", "placeholder"]):
        key = str(index + 1) * 64
        item = dict(id=key, title="名称", role=role, sha256=chr(97 + index), path="folder/" + key + ".sym",
                    view_sha256="view", ports=[], usage=5 if index == 0 else 0,
                    error="unconfirmed origin" if index == 3 else None)
        catalog["entries"].append(item)
        if role == "placeholder":
            continue
        row = dict(id=key, source=item["sha256"], geometry="view", role=role, usage=item["usage"],
                   sample_required=not item["usage"])
        if not item["usage"]:
            row.update(file=key + ".dxf", sha256=hashlib.sha256(b"sample").hexdigest())
            (tmp_path / row["file"]).write_bytes(b"sample")
        ledger.append(row)
    return catalog, ledger


def test_review_keeps_proofs_and_permissions_separate(tmp_path):
    c, ledger = assets(tmp_path)
    result = queue(c, ledger, tmp_path)
    assert len(result) == 6
    assert sum(r["sample"] != "" for r in result) == 4
    assert result[0]["scope"] == 'G2 0° 2in'
    assert result[0]["state"] == "限定规格"
    assert result[-1]["state"] == "排除"
    assert result[3]["state"] == "待补证"
    assert all("verified" not in r for r in result)


@pytest.mark.parametrize("bad", ["repeat", "removed", "extra", "tamper", "mismatch", "traversal", "usage"])
def test_evidence_cannot_be_reassigned(tmp_path, bad):
    c, ledger = assets(tmp_path)
    if bad == "repeat":
        ledger.append(ledger[0])
    if bad == "removed":
        ledger.pop()
    if bad == "extra":
        ledger.append(dict(ledger[0], id="9" * 64))
    if bad == "tamper":
        (tmp_path / ledger[1]["file"]).write_bytes(b"changed")
    if bad == "mismatch":
        ledger[1]["source"] = "other"
    if bad == "traversal":
        ledger[1]["file"] = "../other.dxf"
    if bad == "usage":
        ledger[1]["usage"] += 1
    with pytest.raises(ValueError):
        queue(c, ledger, tmp_path)


def test_no_formula_cells_or_hidden_exceptions():
    assert csv_cell("  =HYPERLINK(1)") == "'  =HYPERLINK(1)"
    assert csv_cell("+5") == "'+5"
    assert csv_cell("普通") == "普通"
    assert evidence_state("element", "unknown", "G2", 2) == "待补证"
    assert evidence_state("placeholder", "unknown", "", 0) == "排除"


def test_verification_creates_a_new_report_only(tmp_path):
    c, ledger = assets(tmp_path)
    rows = queue(c, ledger, tmp_path)
    out = tmp_path / "report"
    write_report(rows, out, "f" * 64)
    assert len((out / "review.csv").read_text(encoding="utf-8-sig").splitlines()) == 7
    with pytest.raises(FileExistsError):
        write_report(rows, out, "f" * 64)
    assert json.loads((out / "counts.json").read_bytes())["release_authorized"] is False
