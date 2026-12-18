"""No draft grants access, even when all input files can be decoded."""
import json
from subprocess import CalledProcessError

import pytest

from catalog import GLOBE, digest
from native import build
from prepare import inspect_all, prepare, templates
from test_catalog import archive


def decode(_, data):
    if data == b"bad":
        raise CalledProcessError(2, "test-reader")
    return {"complete": data != b"partial", "unit": "m", "view_sha256": digest(data),
            "displayed": [] if data == b"empty" else [{"sheet_ref": 6, "primitive": {"Line": {}}}]}


def test_decode_counts_never_imply_admission():
    g1, g2 = GLOBE
    raw = archive({g1: "ok", g2: "ok", "Design/n.sym": "empty", "Piping/u.sym": "",
                   "Other/v.sym": "partial", "Other/b.sym": "bad"})
    report, views = inspect_all(raw, None, decode)
    assert report["summary"]["decoded"] == {
        "drawable": 2, "empty_file": 1, "empty_view": 1, "incomplete": 1, "error": 1}
    assert report["summary"]["pending"] == 6
    reviews, choices = templates(report)
    assert len(reviews["rows"]) == 6 and all(not r["evidence"] for r in reviews["rows"])
    assert set(views) == {"G1", "G2"} and len(choices["decisions"]) == 5
    assert choices["decisions"][0]["family"] == "G2" and choices["decisions"][0]["angle_deg"] == 0
    for d in choices["decisions"]:
        assert d["origin_mm"] is None and d["span_mm"] is None and d["sheet"] is None
        assert all(p["at_mm"] is None and p["kind"] is None for p in d["ports"])
    with pytest.raises(ValueError, match="target archive"):
        build(report, views, json.dumps(choices).encode())
    report["summary"]["target_archive"] = True
    with pytest.raises(ValueError):
        build(report, views, json.dumps(choices).encode())


def test_duplicate_paths_block_review():
    with pytest.raises(ValueError, match="collisions"):
        inspect_all(archive({"A.sym":"a", "a.sym":"b"}), None, decode)


def test_drafts_do_not_overwrite_existing_results(tmp_path):
    with pytest.raises(FileExistsError):
        prepare(tmp_path / "missing", None, tmp_path)


def test_untouched_drafts_stay_pending_during_a_partial_review():
    from catalog import reconcile
    report, _ = inspect_all(archive({"Design/Note.sym": "note", "Misc/U.sym": "unresolved"}), None, decode)
    report["summary"]["target_archive"] = True
    reviews, _ = templates(report)
    reviews["rows"][0].update(reason="checked", label="文字注释", requires_connection=False,
                              disposition="available", evidence={"graphic": "g", "placed": "p"})
    summary = reconcile(report, reviews)["summary"]
    assert (summary["available"], summary["pending"], summary["connected"]) == (1, 1, 0)
    for key, value in [("sha256", "other"), ("label", "invented"), ("evidence", {"connected": "p"})]:
        bad = json.loads(json.dumps(reviews))
        bad["rows"][1][key] = value
        with pytest.raises(ValueError):
            reconcile(report, bad)
