"""Checks for the #193 offline replay contract. No engineering assets required."""
import importlib.util
import sys
from argparse import Namespace
from pathlib import Path

import pytest


SOURCE = Path(__file__).resolve().parents[2] / "docs/handoff/issue-193/pair193.py"
spec = importlib.util.spec_from_file_location("pair193", SOURCE)
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def make_run(folder, *, seed="seed-1", receiver="test", content=b"test", reviewed=False):
    folder.mkdir()
    report = {
        "contract": "pid193-pair-1", "public_smoke": True, "drawing": "piped",
        "plant": "QA01", "receiver": receiver, "inputs_sha256": {"seed": seed}, "routes": {},
        "differences": {"different_or_unverified": []},
    }
    if reviewed:
        report["reviewed_new_receiver"] = True
    for ext in audit.ROUTES:
        dest = folder / ext / "out"
        dest.mkdir(parents=True)
        pid = dest / "piped.pid"
        pid.write_bytes(content if ext == "dwg" else b"test")
        report["routes"][ext] = {"checksums": {".pid": audit.fingerprint(pid)}}
    audit.dump(folder / "report.json", report)
    (folder / "index.html").write_text("fixture", encoding="utf-8")
    audit.dump(folder / "manifest.json", {"format": "pid193-manifest-1", "files": audit.inventory(folder)})
    return audit.fingerprint(folder / "manifest.json")


@pytest.mark.parametrize("change", [{"seed": "other"}, {"receiver": "other"}])
def test_replay_requires_the_same_case_and_resources(tmp_path, change):
    one, two = tmp_path / "a", tmp_path / "b"
    seals = [make_run(one), make_run(two, **change)]
    with pytest.raises(audit.AuditError, match="different run inputs"):
        audit.repeat_diff(one, two, seals)


def test_ordinary_and_reviewed_runs_cannot_share_a_receipt(tmp_path):
    a, b = tmp_path / "first", tmp_path / "second"
    seals = [make_run(a), make_run(b, reviewed=True)]
    with pytest.raises(audit.AuditError, match="engineering decisions"):
        audit.repeat_diff(a, b, seals)


def test_replay_requires_independent_intact_runs(tmp_path):
    one, two = tmp_path / "a", tmp_path / "b"
    seals = [make_run(one), make_run(two)]
    with pytest.raises(audit.AuditError, match="independent"):
        audit.repeat_diff(one, one, seals)
    assert all(not r["changed"] for r in audit.repeat_diff(one, two, seals).values())
    (one / "dwg/out/piped.pid").write_bytes(b"changed after sealing")
    with pytest.raises(audit.AuditError, match="missing/changed"):
        audit.repeat_diff(one, two, seals)


def test_replay_keeps_unexplained_pid_changes(tmp_path):
    one, two = tmp_path / "a", tmp_path / "b"
    seals = [make_run(one), make_run(two, content=b"changed at source")]
    result = audit.repeat_diff(one, two, seals)
    assert result["dwg"]["changed"] == [".pid"]
    assert result["dxf"]["changed"] == []


@pytest.mark.parametrize("failure, message", [
    ("review-no-symbols", "project symbols"),
    ("review-wrong-tag", "receiver tag"),
    ("review-public", "engineering mode"),
    ("unapproved", "approved blank seed"),
    ("reference", "reference XML"),
    ("directory", "isolate the two"),
    ("public", "approved blank seed"),
    ("changed", "approved blank seed"),
    ("stem", "input stems"),
])
def test_engineering_case_rejected_before_conversion(tmp_path, monkeypatch, failure, message):
    def fixture(name, payload=b"fixture"):
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(payload)
        return path

    dwg = fixture("a/sheet.dwg", b"AC1032")
    dxf = fixture({"directory": "a/sheet.dxf", "stem": "b/other.dxf"}.get(failure, "b/sheet.dxf"),
                  b"0\nSECTION\n")
    seed = fixture("blank.pid", b"sample")
    digest = audit.fingerprint(seed)
    if failure == "public":
        digest = "8cccc7342c74af3acd2c6b25669554827c8521baf8b0e85444732667cbc2decf"
        original = audit.fingerprint
        monkeypatch.setattr(audit, "fingerprint", lambda path: digest if path == seed else original(path))
    if failure == "changed":
        seed.write_bytes(b"later")
    args = Namespace(dwg=dwg, dxf=dxf, plant="P01", receiver="TARGET", seed=seed,
                     fonts=fixture("fonts/font.ttf").parent, sym_dir=None, class_map=None,
                     reference_data=None if failure == "reference" else fixture("ref.xml"),
                     exe=fixture("exe"), probe=fixture("probe"), out=tmp_path / "out",
                     xml_check=SOURCE.parents[3] / "scripts/sppid/xml_spec_check.py",
                     blank_seed_sha256=None if failure == "unapproved" else digest, public_smoke=False)
    monkeypatch.setattr(audit, "run_tool", lambda *a, **k: pytest.fail("unexpected conversion"))
    if failure.startswith("review-"):
        args.reviewed_new_receiver = True
        args.public_smoke = failure == "review-public"
        args.sym_dir = None if failure == "review-no-symbols" else fixture("sym/test.sym").parent
        if failure == "review-wrong-tag":
            args.receiver = "--ignored"
    with pytest.raises(audit.AuditError, match=message):
        audit.convert(args)
    assert not args.out.exists()


@pytest.fixture
def review(monkeypatch):
    monkeypatch.setitem(sys.modules, "pair193", audit)
    mod = importlib.util.spec_from_file_location("review193", SOURCE.with_name("review193.py"))
    impl = importlib.util.module_from_spec(mod)
    mod.loader.exec_module(impl)
    return impl


def test_review_rejects_smoke_and_tampered_repeat(tmp_path, review, monkeypatch):
    seals = [make_run(tmp_path / folder) for folder in ("run-1", "run-2")]
    path = tmp_path / "repeat.json"
    audit.dump(path, {"manifests": seals, "routes": audit.repeat_diff(
        tmp_path / "run-1", tmp_path / "run-2", seals), "public_smoke": True, "route_differences": [[], []]})
    digest = audit.fingerprint(path)
    monkeypatch.setattr(sys, "argv", ["review193", str(tmp_path), digest, "--out", str(tmp_path / "review")])
    with pytest.raises(audit.AuditError, match="public fixtures"):
        review.main()
    path.write_text("{}", encoding="utf-8")
    with pytest.raises(audit.AuditError, match="digest mismatch"):
        audit.verify_repeat(tmp_path, digest)


def test_counts_only_common_adjudicated_items(review):
    report = {"routes": {r: {"records": {"1": {}, "2": {}, "3": {}}} for r in audit.ROUTES}}
    item = {"source": "A", "expected": "valve", "reference": "different", "evidence": "table",
            "dwg": {"uid": "1", "status": "correct"}, "dxf": {"uid": "", "status": "missed"}}
    pending = dict(item, source="B", dwg={"uid": "2", "status": "correct"},
                   dxf={"uid": "", "status": "pending"})
    decisions = {"repeat_sha256": "one", "items": [item, pending],
                 "extras": [{"route": "dxf", "uid": "3", "evidence": "duplicate"}]}
    n, unknown, rows = review.counts(report, decisions, "one")
    assert (n, unknown) == (1, 1)
    assert rows["dwg"] == {"correct": 1} and rows["dxf"] == {"missed": 1, "extra": 1}
    with pytest.raises(audit.AuditError, match="another batch"):
        review.counts(report, decisions, "two")
    for uid, message in [("1", "duplicate output"), ("4", "unknown output")]:
        pending["dwg"]["uid"] = uid
        with pytest.raises(audit.AuditError, match=message):
            review.counts(report, decisions, "one")
