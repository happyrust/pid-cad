"""Untrusted response CSVs, using only invented data and no real sign-off."""
import csv

import pytest

from engineering import STANDARD, identity
from review_queue import csv_cell
from terms import worksheet


def baseline():
    entries = []
    for i in range(100):
        path = f"Piping/{i:03}/ Sample.sym"
        entries.append(dict(path=path, title="同名", code="SAME", role="element",
                            kind="PipingComp", type_code="FITTING", usage=100 - i, stock=0,
                            index={}, error=None, marks=[{}], id=identity(STANDARD, path),
                            sha256="e" * 64))
    return [{k: csv_cell(v) for k, v in row.items()}
            for row in worksheet(entries, "c" * 64)]


def filled(rows):
    for i, row in enumerate(rows):
        row.update(工程定名=f"合成用例{i}", 复核人="测试占位人员", 证据编号=f"TEST-{i}")
    return rows


def test_numeric_reviewer_identifier_does_not_imply_authorization(tmp_path):
    rows = baseline()
    filled(rows[:1])
    rows[0]["复核人"] = "007"
    result = inspect(tmp_path, rows)
    assert result["complete"] == 1 and result["pending"] == 99 and not result["approved"]


def write_csv(path, rows, columns=None):
    with path.open("w", encoding="utf-8-sig", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=columns or list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    return path


def inspect(tmp_path, receipt):
    from check_terms import check
    file = write_csv(tmp_path / "returned.csv", receipt)
    before = file.read_bytes()
    result = check(baseline(), file)
    assert file.read_bytes() == before
    assert result["approved"] is False
    return result


def test_pending_original_never_passes(tmp_path):
    report = inspect(tmp_path, baseline())
    assert report["complete"] == 0
    assert report["pending"] == 100
    assert report["invalid"] == 0


def test_realistic_reorder_and_shared_names_are_not_rebinding(tmp_path):
    rows = filled(baseline())
    report = inspect(tmp_path, rows[::-1])
    assert report["complete"] == 100 and report["pending"] == report["invalid"] == 0
    assert report == inspect(tmp_path, rows)


@pytest.mark.parametrize("field,value", [
    ("身份", "0" * 64), ("库版本", "a" * 64), ("原件版本", "b" * 64),
    ("标准", "other"), ("原路径", "Piping/000/Sample.sym"),
    ("用途", "注释"), ("中文候选", "已改名"), ("接管", "放行"),
    ("排名", "2"), ("术语状态", "已批准"),
])
def test_wrong_source_or_modified_scope_is_invalid(tmp_path, field, value):
    rows = filled(baseline())
    rows[0][field] = value
    with pytest.raises(ValueError):
        inspect(tmp_path, rows)


@pytest.mark.parametrize("kind", ["duplicate", "missing", "extra", "swapped"])
def test_exactly_one_record_per_source(tmp_path, kind):
    rows = filled(baseline())
    if kind == "duplicate":
        rows[1] = rows[0].copy()
    if kind == "missing":
        rows.pop()
    if kind == "extra":
        rows.append(rows[1].copy())
    if kind == "swapped":
        rows[1]["身份"], rows[0]["身份"] = rows[0]["身份"], rows[1]["身份"]
    with pytest.raises(ValueError):
        inspect(tmp_path, rows)


@pytest.mark.parametrize("field,value", [
    ("工程定名", ""), ("工程定名", "English only"), ("复核人", ""),
    ("复核人", "未签字"), ("复核人", "\u200b"), ("复核人", "　"), ("复核人", "待签"), ("证据编号", ""),
    ("证据编号", "  "), ("证据编号", "待补"), ("证据编号", "=1+1"), ("证据编号", "无依据"),
    ("工程定名", "＝公式"), ("复核人", "测试\n人员"),
])
def test_incomplete_responses_are_never_counted(tmp_path, field, value):
    rows = baseline()
    filled(rows[:2])
    rows[0][field] = value
    report = inspect(tmp_path, rows)
    assert (report["complete"], report["pending"], report["invalid"]) == (1, 98, 1)
    assert report["problems"][0]["rank"] == 1
    assert field in report["problems"][0]["fields"]


@pytest.mark.parametrize("damage", ["duplicate-header", "missing-header", "extra-cell", "short-row"])
def test_reject_malformed_spreadsheets(tmp_path, damage):
    from check_terms import check
    rows = filled(baseline())
    file = write_csv(tmp_path / "returned.csv", rows)
    lines = file.read_text(encoding="utf-8-sig").splitlines()
    if damage == "duplicate-header":
        lines[0] += ",身份"
    if damage == "missing-header":
        lines[0] = lines[0].replace("复核人,", "")
    if damage == "extra-cell":
        lines[1] += ",1"
    if damage == "short-row":
        lines[1] = lines[1].rsplit(",", 1)[0]
    file.write_text("\n".join(lines), encoding="utf8")
    with pytest.raises(ValueError):
        check(baseline(), file)


def test_reordered_columns_allowed(tmp_path):
    from check_terms import check
    rows = filled(baseline())
    path = write_csv(tmp_path / "returned.csv", rows, list(reversed(rows[0])))
    assert check(baseline(), path)["complete"] == 100


def test_cli_reports_only_counts_and_ranks(tmp_path, monkeypatch, capsys):
    import json
    import check_terms

    monkeypatch.setattr(check_terms, "reference", lambda path: baseline())
    file = tmp_path / "reply.csv"
    args = ["--catalog", "unused", "--receipt", str(file)]
    for rows, code in [(baseline(), 1), (filled(baseline()), 0),
                       (filled(baseline())[:-1], 2)]:
        write_csv(file, rows)
        assert check_terms.main(args) == code
        raw = capsys.readouterr().out
        assert not json.loads(raw)["approved"]
        assert all(s not in raw for s in ["TEST-", "测试占位人员", "合成用例", rows[0]["身份"]])
    file.write_bytes(b"\xff\xfe")
    assert check_terms.main(args) == 2
    assert not json.loads(capsys.readouterr().out)["approved"]


def test_reference_rebuild_checks_standard_identity_and_version(tmp_path):
    import json
    from catalog import digest
    from check_terms import check, reference
    from observations import ARCHIVE

    entries = []
    for i in range(728):
        path = f"Piping/X{i:03}.sym"
        entries.append(dict(path=path, title="合成图例", code="", role="element", type_code="FITTING",
                            usage=50314 if i == 0 else int(i < 100), stock=0, index={}, error=None,
                            marks=[], id=identity(STANDARD, path), sha256="d" * 64))
    catalog = dict(schema="autopid.library.v1", archive=ARCHIVE, standard_id=STANDARD,
                   entries=entries, reviewed={"inline_mm": []})
    path = tmp_path / "catalog.json"
    path.write_bytes(json.dumps(catalog).encode())
    rows = reference(path)
    assert len(rows) == 100 and all(r["库版本"] == digest(path.read_bytes()) for r in rows)
    receipt = write_csv(tmp_path / "top.csv", rows)
    assert check(rows, receipt)["pending"] == 100
    path.write_bytes(path.read_bytes() + b"\n")
    with pytest.raises(ValueError, match="库版本"):
        check(reference(path), receipt)
    entries[600]["path"] = "Piping/x600.sym"
    path.write_bytes(json.dumps(catalog).encode())
    with pytest.raises(ValueError, match="身份"):
        reference(path)
    catalog["standard_id"] = "another"
    path.write_bytes(json.dumps(catalog).encode())
    with pytest.raises(ValueError, match="标准"):
        reference(path)
