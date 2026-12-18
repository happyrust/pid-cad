"""Small synthetic records for the offline four-trial checker."""

import hashlib
import json

import pytest

import verify_sheet_trials as check


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data), encoding="utf-8")


def sha(data):
    return hashlib.sha256(data).hexdigest()


KEY = "F01-S001"


def trial(root, name, change=False, skip=False, failure=False):
    folder = root / "outputs" / name / KEY
    audit = dict(id=KEY, trial=name, sha=sha(b"input"), rc=int(failure), ok=not (skip or failure))
    if failure:
        write(folder / "summary.json", dict(files_failed=1, files_converted=0, errors=["oid"]))
    else:
        hashes = {}
        out = folder / "out"
        out.mkdir(parents=True, exist_ok=True)
        for suffix in check.SUFFIXES:
            blob = b"y" if change and suffix == ".pid" else b"x"
            (out / (KEY + suffix)).write_bytes(blob)
            hashes[KEY + suffix] = sha(blob)
        v = dict(
            xml_rep_count=2, matched_graphic_oids=2, matched_model_uids=2,
            matched_representation_uids=2, missing_graphic_oids_in_pid=[],
            missing_model_uids_in_pid=[], mismatched_links=[], spid_matches_doc_uid=True,
            a_level_index_consistent=True, b_level_pdf_bytes=1, b_level_pdf_on_page=1,
        )
        write(folder / "summary.json", dict(
            files_converted=1, files_failed=0, errors=[], files_sha256=hashes,
            checks_by_sheet={KEY: dict(strict_vendor="passed", plot="passed")},
            sheets=[dict(drawing_name=KEY, pid_verification=v, skipped_items=[{}] if skip else [])],
            variant_resolution=dict(unmapped_class_variant=0),
        ))
        audit.update(files=hashes, xml=True, reloaded=True, listed=True, extra=0,
                     links=2, skipped=int(skip), unmapped=0)
        (folder / "strict.log").write_text("checked 2 file(s), 0 violation(s)\n", encoding="utf-8")
    write(folder / "audit.json", audit)


@pytest.fixture
def evidence(tmp_path):
    for directory, ext in (("direct", ".dwg"), ("sheets", ".dxf")):
        (tmp_path / directory).mkdir()
        (tmp_path / directory / (KEY + ext)).write_bytes(b"input")
    write(tmp_path / "approved" / "F01.json", {"source": "F01", "frames": [
        dict(key=KEY, derived_sha256=sha(b"input")),
    ]})
    write(tmp_path / "four-audit.json", {KEY: {}})
    for name in check.TRIALS:
        trial(tmp_path, name)
    return tmp_path


def test_identical(evidence):
    assert check.verify(evidence)["counts"] == {"matched": 1}
    assert check.main([evidence]) == 0


@pytest.mark.parametrize("changed,skipped,expected", [
    (("r1",), False, "unstable"),
    (("r1", "r2"), False, "different"),
    ((), True, "review"),
])
def test_distinct_outcomes(evidence, changed, skipped, expected):
    for name in check.TRIALS:
        trial(evidence, name, change=name in changed, skip=skipped)
    assert check.verify(evidence)["counts"] == {expected: 1}
    assert check.main([evidence]) == 1


def test_failed_trial_cannot_leave_outputs(evidence):
    folder = evidence / "outputs" / "r2" / KEY
    trial(evidence, "r2", failure=True)
    assert check.main([evidence]) == 2
    (folder / "out").rename(folder / "saved")
    assert check.verify(evidence)["counts"] == {"failed": 1}


@pytest.mark.parametrize("piece", ["bundle", "input", "skip", "receipt", "log", "extra", "duplicate", "inventory"])
def test_corrupt_evidence_is_rejected(evidence, piece):
    folder = evidence / "outputs" / "r1" / KEY
    receipt = folder / "summary.json"
    if piece == "bundle":
        (folder / "out" / (KEY + ".pid")).write_bytes(b"changed")
    elif piece == "input":
        (evidence / "sheets" / (KEY + ".dxf")).write_bytes(b"changed")
    elif piece == "log":
        (folder / "strict.log").write_bytes(b"")
    elif piece == "extra":
        (folder / "out" / "old.xml").write_bytes(b"x")
    elif piece == "duplicate":
        receipt.write_text('{"ok":true,"ok":false}', encoding="utf-8")
    elif piece == "inventory":
        write(evidence / "four-audit.json", {})
    else:
        data = check.load(receipt)
        sheet = data["sheets"][0]
        if piece == "skip":
            sheet["skipped_items"] = [{}]
        else:
            sheet["pid_verification"]["mismatched_links"] = [1]
        write(receipt, data)
    assert check.main([evidence]) == 2

@pytest.mark.parametrize("field,value", [
    ("drawing_name", "F01-S999"),
    ("skipped_items", ""),
    ("matched_graphic_oids", True),
    ("files_converted", True),
    ("unmapped_class_variant", -1),
])
def test_wrong_sheet_or_invalid_fields(evidence, field, value):
    path = evidence / "outputs" / "directB" / KEY / "summary.json"
    receipt = check.load(path)
    sheet = receipt["sheets"][0]
    for target in (receipt, receipt["variant_resolution"], sheet, sheet["pid_verification"]):
        if field in target:
            target[field] = value
            break
    write(path, receipt)
    assert check.main([evidence]) == 2


def test_source_file_cannot_be_swapped(evidence):
    path = evidence / "approved" / "F01.json"
    manifest = check.load(path)
    manifest["source"] = "F02"
    write(path, manifest)
    assert check.main([evidence]) == 2


def test_duplicate_completed_attempt_is_ambiguous(evidence):
    trial(evidence, "directA_retry")
    assert check.main([evidence]) == 2
