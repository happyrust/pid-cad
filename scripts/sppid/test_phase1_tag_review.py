"""Private source drawings are never needed to test the review handoff."""
import copy
import csv
import hashlib
import json
from pathlib import Path
import sys

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))
try:
    from phase1_tag_inventory import evaluate
    from phase1_tag_review import build_rows, check_review, main, write_rows
finally:
    sys.path.pop(0)


def hit(h):
    return {"handle": h, "members": [h], "labels": [h + 10], "at": [3.0, 5.0]}


def sample():
    return evaluate([
        {"name": name, "sha256": hashlib.sha256(name.encode()).hexdigest(),
         "groups": [{"class": "PIDInstrument", "tag": tag, "hits": [hit(1), hit(2)]}]}
        for name, tag in [("A.dwg", "PT-001"), ("B.dwg", "PT-001")]])


def fill(row):
    row.update(decision="true_duplicate", reviewer="工艺", scope="同图同类",
               evidence_ref="核准清单第 3 条", proposed_action="按清单复核改号")


def test_priority_is_bound_to_source_bytes_not_filename(tmp_path):
    report = sample()
    renamed = tmp_path / "unrelated-name.dwg"
    renamed.write_bytes(b"B.dwg")
    rows = build_rows(report, [renamed])
    assert [r["sheet"] for r in rows] == ["B.dwg", "A.dwg"]
    assert [r["priority"] for r in rows] == ["#264", ""]
    assert rows[0]["group_id"] != rows[1]["group_id"]
    assert [r["group_id"] for r in build_rows(report, [renamed])] == [
        r["group_id"] for r in rows]
    assert "0x1" in rows[0]["sources"] and "0xB" in rows[0]["sources"]
    renamed.write_bytes(b"not a drawing in this report")
    with pytest.raises(ValueError):
        build_rows(report, [renamed])


def test_shared_bubble_evidence_is_distinct_from_edit_ownership():
    x = [hit(1), hit(2)]
    for i, t in enumerate(x):
        t["labels"] = []
        t["borrowed"] = [{"circle": 40 + i, "labels": [80, 81]}]
    report = evaluate([{"name": "A.dwg", "sha256": "a" * 64,
                        "groups": [{"class": "PIDInlineInstrument", "tag": "PV-1", "hits": x}]}])
    row, = build_rows(report, [])
    assert row["source_kind"] == "shared_bubble"
    assert "0x28" in row["sources"] and "0x29" in row["sources"]
    assert "0x50" in row["sources"] and "0x51" in row["sources"]
    assert row["decision"] == ""


def test_spreadsheet_safe_text_and_order_independent_roundtrip(tmp_path):
    report = sample()
    report["groups"][0]["tag"] = "=1+1"
    rows = build_rows(report, [])
    assert rows[0]["tag"].startswith("'=")
    changed = copy.deepcopy(rows[::-1])
    fill(changed[0])
    p = tmp_path / "review.csv"
    write_rows(p, changed)
    before = p.read_bytes()
    with pytest.raises(FileExistsError):
        write_rows(p, rows)
    assert p.read_bytes() == before
    out = check_review(rows, p)
    assert out["awaiting"] == 1 and out["submitted"] == 1
    assert out["held_groups"] == 2 and out["held_sheets"] == 2
    assert all(g["action"] == "hold" for g in out["groups"])


@pytest.mark.parametrize("bad", ["missing", "duplicate", "wrong_sheet", "relabel",
                                 "version", "invented", "overlong", "no_reviewer",
                                 "unknown", "formula", "partial", "moved"])
def test_not_reusable_with_different_evidence_or_incomplete_decision(tmp_path, bad):
    rows = build_rows(sample(), [])
    other = copy.deepcopy(rows)
    fill(other[0])
    if bad == "missing":
        other.pop()
    elif bad == "duplicate":
        other[1] = other[0]
    elif bad == "wrong_sheet":
        other[0]["sheet"] = "B.dwg"
    elif bad == "relabel":
        other[0]["sources"] += " 0xE"
    elif bad == "version":
        other[0]["source_sha256"] = "b" * 64
    elif bad == "invented":
        other[0]["decision"] = "approved"
    elif bad == "no_reviewer":
        other[0]["reviewer"] = " "
    elif bad == "partial":
        other[0]["decision"] = ""
    elif bad == "unknown":
        other[0]["group_id"] = "a" * 64
    elif bad == "formula":
        other[0]["evidence_ref"] = "  =1+1"
    elif bad == "moved":
        report = sample()
        report["groups"][0]["hits"][0]["at"][0] += 1
        rows = build_rows(report, [])
    p = tmp_path / "review.csv"
    write_rows(p, other)
    if bad == "overlong":
        p.write_bytes(p.read_bytes().rstrip() + b",extra\r\n")
    with pytest.raises(ValueError):
        check_review(rows, p)


def test_cli_does_not_release_even_a_fully_filled_sheet(tmp_path):
    ledger = tmp_path / "ledger.json"
    ledger.write_text(json.dumps(sample()), encoding="utf8")
    csvfile = tmp_path / "input.csv"
    assert main(["--ledger", str(ledger), "--out", str(csvfile)]) == 3
    with csvfile.open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(f))
    for row in rows:
        fill(row)
    review = tmp_path / "filled.csv"
    write_rows(review, rows)
    out = tmp_path / "result.json"
    assert main(["--ledger", str(ledger), "--review", str(review), "--out", str(out)]) == 3
    result = json.loads(out.read_text(encoding="utf8"))
    assert result["submitted"] == 2 and result["held_groups"] == 2
    assert result["ledger_sha256"] == hashlib.sha256(ledger.read_bytes()).hexdigest()
    assert result["review_sha256"] == hashlib.sha256(review.read_bytes()).hexdigest()
    report = sample()
    report["groups"][0]["hits"][0]["labels"] = [91]
    ledger.write_text(json.dumps(report), encoding="utf8")
    invalid = tmp_path / "invalid.json"
    with pytest.raises(SystemExit) as error:
        main(["--ledger", str(ledger), "--review", str(review), "--out", str(invalid)])
    assert error.value.code == 2 and not invalid.exists()


def test_reject_repeated_headers_and_malformed_counts(tmp_path):
    rows = build_rows(sample(), [])
    path = tmp_path / "headers.csv"
    write_rows(path, rows)
    path.write_bytes(path.read_bytes().replace(b"evidence_ref", b"reviewer"))
    with pytest.raises(ValueError):
        check_review(rows, path)
    report = sample()
    report["counts"]["A.dwg"] = True
    with pytest.raises(ValueError):
        build_rows(report, [])


def test_reject_ambiguous_sources_and_duplicate_priority(tmp_path):
    p = tmp_path / "control.dwg"
    p.write_bytes(b"A.dwg")
    report = sample()
    with pytest.raises(ValueError):
        build_rows(report, [p, p])
    report["hashes"]["B.dwg"] = report["hashes"]["A.dwg"]
    with pytest.raises(ValueError):
        build_rows(report, [p])


def test_reject_malformed_or_contradictory_receipts():
    for field in ("groups", "hits", "blocked"):
        report = sample()
        report["summary"][field] = float(report["summary"][field])
        with pytest.raises(ValueError):
            build_rows(report, [])
    report = sample()
    report["groups"][0]["action"] = "release"
    with pytest.raises(ValueError):
        build_rows(report, [])


def test_review_from_previous_batch_rejected_even_when_group_unchanged(tmp_path):
    report = sample()
    rows = build_rows(report, [])
    path = tmp_path / "control.csv"
    write_rows(path, rows)
    # A fresh drawing with no observed duplicates still changes the scope.
    report["hashes"]["C.dwg"] = "c" * 64
    report["counts"]["C.dwg"] = 0
    report["summary"]["sheets"] += 1
    with pytest.raises(ValueError):
        check_review(build_rows(report, []), path)


def test_incomplete_identity_may_be_reviewed_but_never_marks_an_object_safe(tmp_path):
    report = sample()
    group = report["groups"][0]
    group["hits"][0]["handle"] = None
    group["hits"][0]["members"] = []
    group["evidence"] = "incomplete"
    report["summary"]["by_evidence"] = {"incomplete": 1, "distinct_sources": 1}
    rows = build_rows(report, [])
    fill(rows[0])
    path = tmp_path / "control.csv"
    write_rows(path, rows)
    assert check_review(rows, path)["held_groups"] == 2
