"""Unit contracts only. No actual SPPID process, file receipt or plant is used."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys

import pytest
sys.path.insert(0, str(Path(__file__).resolve().parent))

import precheck_and_receipt as gate
from test_build_submission_round1 import _make_strict_vendor_sample


@pytest.fixture
def bundle(tmp_path, monkeypatch):
    monkeypatch.delenv("OCS_PID_SPPID_RUNNER", raising=False)
    folder = tmp_path / "input"
    _make_strict_vendor_sample(folder, stem="A")
    return folder


def _replace(path, old, new):
    raw = path.read_bytes()
    assert old in raw
    path.write_bytes(raw.replace(old, new))


def _fixture_runner(monkeypatch, case):
    # Simulate the two documented PS1 output schemas in memory, not an
    # acceptance result. Reports are scoped to the unit test temp directory.
    calls = []

    def stub(cmd, **kwargs):
        assert cmd[0] == "unit-test-only"
        stage = cmd[1]
        calls.append(stage)
        if case == "timeout":
            raise subprocess.TimeoutExpired(cmd, 1)
        src = Path(cmd[cmd.index("--in") + 1])
        out = Path(cmd[cmd.index("--out") + 1])
        key = "opened" if stage == "open" else "published"
        rows = [{"file": f.name, key: True} for f in src.glob("*.pid")]
        mode = "dry_run" if case == "dry" or case == "mixed" and stage == "publish" else "controlled_vm"
        if case == "unknown":
            mode = "unrecognised"
        if case == "fail-open" and stage == "open":
            rows[0]["opened"] = False
        if case == "change-pid" and stage == "open":
            (src / "A.pid").write_bytes(b"changed")
        if case == "change-xml" and stage == "publish":
            _replace(src / "A_Data.xml", b"E-0201", b"E-0202")
        if stage == "publish":
            for f in src.glob("*.xml"):
                (out / f.name).write_bytes(f.read_bytes())
            if case == "wrong-plant":
                _replace(out / "A_Data.xml", b'Plant="P01"', b'Plant="P02"')
            if case == "wrong-project":
                for f in out.glob("*.xml"):
                    _replace(f, b'Project=""', b'Project="other"')
            if case == "wrong-docname":
                _replace(out / "A_Data.xml", b'DocName="A"', b'DocName="B"')
            if case == "wrong-meta-uid":
                _replace(out / "A_Meta.xml", b"11111111222222223333333344444444", b"A" * 32)
            if case == "wrong-meta-file":
                _replace(out / "A_Meta.xml", b'Name="A.pid"', b'Name="B.pid"')
            if case == "wrong-version":
                _replace(out / "A_Meta.xml", b'DocRevision="0"', b'DocRevision="4"')
            if case == "major-revision":
                _replace(out / "A_Meta.xml", b'MajorRev_ForRevise="0"', b'MajorRev_ForRevise="2"')
            if case == "minor-revision":
                _replace(out / "A_Meta.xml", b'MinorRev_ForRevise=""', b'MinorRev_ForRevise="4"')
            if case == "file-uid":
                _replace(out / "A_Meta.xml", b"AAAD12345678-9ABC", b"AAAD12345678-9ABD")
            if case == "version-uid":
                _replace(out / "A_Meta.xml", b"55555555666666667777777788888888", b"C" * 32)
            if case == "revision-uid":
                _replace(out / "A_Meta.xml", b"66666666777777778888888899999999", b"D" * 32)
            if case == "pipeline-uid":
                _replace(out / "A_Data.xml", b"44444444555555556666666677777777", b"A" * 32)
            if case == "relation-id":
                _replace(out / "A_Data.xml", b'UID="DRC-11111111', b'UID="DRC-1111111A')
            if case == "missing-meta":
                (out / "A_Meta.xml").unlink()
            if case == "malformed-data":
                (out / "A_Data.xml").write_bytes(b"<")
            if case == "extra-data":
                (out / "B_Data.xml").write_bytes((src / "A_Data.xml").read_bytes())
            if case == "unpublished":
                rows[0]["published"] = False
            if case == "numeric":
                rows[0]["published"] = 1
            if case == "extra-row":
                rows.append({"file": "B.pid", "published": True})
            if case == "duplicate":
                rows.insert(0, {"file": "A.pid", "published": False})
            if case == "wrong-name":
                rows[0]["file"] = "B.pid"
        if stage == "publish" and case in ("ok", "wrong-evidence", "wrong-log", "evidence-no-log",
                                                   "self-log", "reused-xml", "stale-pid", "no-run-id"):
            import hashlib
            def sha(f):
                return hashlib.sha256(f.read_bytes()).hexdigest()
            log = out / "spf-publish.log"
            log.write_bytes(b"test fixture exercising evidence binding")
            receipt = {"source":"SPPID_SPF","run_id":"test-only", "log_sha256":sha(log),
                       "pids":{f.name:sha(f) for f in src.glob("*.pid")},
                       "outputs":{f.name:sha(f) for f in out.glob("*.xml")}}
            if case == "self-log":
                log.write_bytes((out / "A_Data.xml").read_bytes())
                receipt["log_sha256"] = sha(log)
            if case == "reused-xml":
                # Same file under a second name cannot prove an independent publication.
                (out / "A_Data.xml").unlink()
                (out / "A_Data.xml").hardlink_to(src / "A_Data.xml")
            if case == "stale-pid":
                receipt["pids"]["A.pid"] = "0" * 64
            if case == "no-run-id":
                receipt["run_id"] = " "
            if case == "wrong-evidence":
                receipt["outputs"]["A_Meta.xml"] = "0"*64
            if case == "wrong-log":
                log.write_bytes(b"other log")
            if case == "evidence-no-log":
                log.unlink()
            (out/"spf-evidence.json").write_text(json.dumps(receipt))
        payload = {"mode": mode, "files": rows}
        if case == "no-mode":
            del payload["mode"]
        if case == "bad-row":
            rows.append("not a result")
        path = out / (stage + "-result.json")
        if not (case == "no-publish-receipt" and stage == "publish"):
            txt = "{" if case == "malformed-result" else json.dumps(payload)
            if case == "duplicate-mode":
                txt = '{"mode":"dry_run",' + txt[1:]
            if case == "duplicate-flag":
                txt = txt.replace(f'"{key}": true', f'"{key}": false, "{key}": true')
            path.write_text(txt, encoding="utf-8")
        return subprocess.CompletedProcess(cmd, 0, "", "")

    monkeypatch.setattr(gate.subprocess, "run", stub)
    return calls


def _run(bundle, **kwargs):
    return gate.run_precheck(bundle, runner_path="unit-test-only", plant="P01", **kwargs)


@pytest.mark.parametrize("case", [
    "wrong-evidence", "wrong-log", "evidence-no-log",
    "self-log", "reused-xml", "stale-pid", "no-run-id", "copy-only",
    "dry", "mixed", "unknown", "no-mode", "duplicate", "no-publish-receipt", "fail-open",
    "unpublished", "numeric", "wrong-name", "extra-row", "bad-row", "wrong-meta-uid",
    "wrong-docname", "wrong-meta-file", "wrong-version", "wrong-plant", "wrong-project",
    "missing-meta", "extra-data", "malformed-data", "malformed-result", "timeout",
    "change-pid", "change-xml", "major-revision", "minor-revision", "file-uid",
    "version-uid", "revision-uid", "pipeline-uid", "relation-id",
])
def test_runner_must_not_enable_handoff(bundle, monkeypatch, case):
    calls = _fixture_runner(monkeypatch, case)
    rc, report = _run(bundle)
    assert rc != 0
    assert report["ready_for_external_submission"] is False
    assert report["sppid_c1_d_precheck_status"] != "verified_passed"
    if case in {"major-revision", "minor-revision", "file-uid", "version-uid",
                "revision-uid", "pipeline-uid", "relation-id"}:
        assert report["gate3_sppid_publish_diff"]["total_diffs"] > 0
    if case == "dry":
        assert rc == 2
        assert report["sppid_c1_d_precheck_status"] == "unverified_dry_run"
        assert calls == ["open"]
    if case in {"fail-open", "change-pid", "unknown", "no-mode", "timeout", "malformed-result"}:
        assert calls == ["open"]


@pytest.mark.parametrize("case", ["missing-pid", "missing-data", "missing-meta", "empty-pid", "wrong-plant",
                                 "wrong-project", "wrong-uid", "wrong-name", "extra-pid", "extra-meta",
                                 "duplicate-uid", "malformed-data", "mixed-plant"])
def test_bad_input_never_calls_runner(bundle, monkeypatch, case):
    calls = _fixture_runner(monkeypatch, "ok")
    if case.startswith("missing"):
        suffix = {"missing-pid": ".pid", "missing-meta": "_Meta.xml", "missing-data": "_Data.xml"}[case]
        (bundle / ("A" + suffix)).unlink()
    if case == "empty-pid":
        (bundle / "A.pid").write_bytes(b"")
    if case == "wrong-plant":
        _replace(bundle / "A_Data.xml", b'Plant="P01"', b'Plant="P02"')
    if case == "wrong-project":
        _replace(bundle / "A_Meta.xml", b'Project=""', b'Project="other"')
    if case == "wrong-uid":
        _replace(bundle / "A_Meta.xml", b"11111111222222223333333344444444", b"A" * 32)
    if case == "wrong-name":
        _replace(bundle / "A_Meta.xml", b'DocName="A"', b'DocName="B"')
    if case == "extra-pid":
        (bundle / "other.pid").write_bytes((bundle / "A.pid").read_bytes())
    if case == "extra-meta":
        (bundle / "other_Meta.xml").write_bytes((bundle / "A_Meta.xml").read_bytes())
    if case == "duplicate-uid":
        _make_strict_vendor_sample(bundle, stem="B")
    if case == "malformed-data":
        (bundle / "A_Data.xml").write_bytes(b"<")
    if case == "mixed-plant":
        _replace(bundle / "A_Meta.xml", b'Plant="P01"', b'Plant="P02"')
        rc, report = gate.run_precheck(bundle, runner_path="unit-test-only")
    else:
        rc, report = _run(bundle)
    assert rc == 1
    assert report["ready_for_external_submission"] is False
    assert calls == []


def test_xml_only_static_can_never_authorize_handoff(bundle):
    (bundle / "A.pid").unlink()
    rc, report = gate.run_precheck(bundle, plant="P01", allow_unverified_sppid=True)
    assert rc == 0 and report["gate1_xml_spec"]["passed"]
    assert report["ready_for_external_submission"] is False


def test_controlled_mode_contract_only(bundle, monkeypatch):
    calls = _fixture_runner(monkeypatch, "ok")
    rc, report = _run(bundle)
    assert rc == 0 and report["ready_for_external_submission"] is True
    assert calls == ["open", "publish"]
    assert report["external_acceptance"] == "not_evaluated"


@pytest.mark.parametrize("kwargs", [{"plant": None}, {"plant": " "}, {"plant": "P01", "timeout_sec": 0}])
def test_requires_scope_and_timeout_before_calling_runner(bundle, monkeypatch, kwargs):
    calls = _fixture_runner(monkeypatch, "ok")
    rc, report = gate.run_precheck(bundle, runner_path="unit-test-only", **kwargs)
    assert rc == 1 and not calls
    assert report["ready_for_external_submission"] is False


def test_dry_run_cannot_be_overridden_by_static_flag(bundle, monkeypatch):
    calls = _fixture_runner(monkeypatch, "dry")
    rc, report = _run(bundle, allow_unverified_sppid=True)
    assert rc == 2 and calls == ["open"]
    assert report["ready_for_external_submission"] is False


def test_multiple_distinct_sheets_in_a_single_scope(bundle, monkeypatch):
    _make_strict_vendor_sample(bundle, stem="B")
    for doc in bundle.glob("B_*.xml"):
        _replace(doc, b"11111111222222223333333344444444", b"B" * 32)
    calls = _fixture_runner(monkeypatch, "ok")
    rc, report = _run(bundle)
    assert rc == 0 and calls == ["open", "publish"]
    assert report["gate2_sppid_open"]["opened_count"] == 2
    assert report["external_acceptance"] == "not_evaluated"


@pytest.mark.parametrize("case", ["duplicate-mode", "duplicate-flag"])
def test_conflicting_receipt_fields_do_not_grant_readiness(bundle, monkeypatch, case):
    calls = _fixture_runner(monkeypatch, case)
    rc, report = _run(bundle)
    assert rc == 1 and calls == ["open"]
    assert report["ready_for_external_submission"] is False


def test_mismatched_file_identity_in_input_never_reaches_runner(bundle, monkeypatch):
    calls = _fixture_runner(monkeypatch, "ok")
    _replace(bundle / "A_Meta.xml", b'Name="A.pid"', b'Name="B.pid"')
    rc, report = _run(bundle)
    assert rc == 1 and calls == []
    assert report["ready_for_external_submission"] is False
