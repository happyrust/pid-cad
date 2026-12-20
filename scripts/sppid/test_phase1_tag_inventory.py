"""Test the private duplicate inventory without including project drawings."""
import copy
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))
try:
    from phase1_tag_inventory import compare, evaluate, load
finally:
    sys.path.pop(0)


def hit(handle, label):
    return {"handle": handle, "members": [handle], "labels": [label], "at": [2.0, 3.0]}


def sample():
    return [{"name": "S01.dwg", "sha256": "7" * 64, "groups": [
        {"class": "PIDInstrument", "tag": "PT-1", "hits": [hit(1, 5), hit(2, 6), hit(3, 7)]}
    ]}, {"name": "S02.dwg", "sha256": "8" * 64, "groups": []}]


def test_group_is_not_excess_or_count_of_owners():
    report = evaluate(sample())
    assert report["summary"]["groups"] == 1
    assert report["summary"]["hits"] == 3
    assert report["summary"]["excess"] == 2
    assert report["summary"]["blocked"] == 1
    assert report["summary"]["sheets"] == 2
    assert report["groups"][0]["evidence"] == "distinct_sources"
    assert report["groups"][0]["status"] == "review"


@pytest.mark.parametrize("second,reason", [
    (hit(1, 6), "shared_object"),
    (hit(2, 5), "shared_label"),
    ({"handle": None, "members": [], "labels": [], "at": [1., 2.]}, "incomplete"),
    ({"handle": 2, "members": [1], "labels": [6], "at": [1., 2.]}, "overlap"),
])
def test_evidence_does_not_authorize_release(second, reason):
    rows = sample()
    rows[0]["groups"][0]["hits"][1] = second
    g = evaluate(rows)["groups"][0]
    assert g["evidence"] == reason
    assert g["status"] == "review"


@pytest.mark.parametrize("bad", ["missing", "duplicate", "different", "count", "extra"])
def test_fail_closed_baseline(bad):
    rows = sample()
    hashes = {r["name"]: r["sha256"] for r in rows}
    ui = [{"name": r["name"], "duplicates": 2 if i == 0 else 0, "strict": True, "error": None}
          for i, r in enumerate(rows)]
    compare(evaluate(rows), hashes, ui)
    if bad == "missing":
        rows.pop()
    elif bad == "duplicate":
        rows.append(copy.deepcopy(rows[0]))
    elif bad == "different":
        rows[1]["sha256"] = "1" * 64
    elif bad == "count":
        ui[0]["duplicates"] = 1
    else:
        ui.append(dict(ui[1]))
    with pytest.raises(ValueError):
        compare(evaluate(rows), hashes, ui)


@pytest.mark.parametrize("bad", ["class", "tag", "hit", "nan", "repeat"])
def test_no_silent_data_loss(bad):
    rows = sample()
    g = rows[0]["groups"][0]
    if bad in ("class", "tag"):
        g[bad] = " "
    elif bad == "hit":
        g["hits"] = [hit(1, 5)]
    elif bad == "nan":
        g["hits"][0]["at"][1] = float("nan")
    else:
        rows[0]["groups"].append(copy.deepcopy(g))
    with pytest.raises(ValueError):
        evaluate(rows)


def test_duplicate_json_key_rejected(tmp_path):
    p = tmp_path / "bad.json"
    p.write_text('{"count":0,"count":1}', encoding="utf-8")
    with pytest.raises(ValueError):
        load(p)


def test_empty_report_cannot_hide_conflicts(tmp_path):
    from phase1_tag_inventory import main
    import hashlib
    import json

    rows = sample()
    ui = []
    drawings = tmp_path / "drawings"
    drawings.mkdir()
    sheets = []
    for idx, row in enumerate(rows):
        src = drawings / row["name"]
        src.write_bytes(f"source {idx}".encode())
        row["sha256"] = hashlib.sha256(src.read_bytes()).hexdigest()
        sheets.append({"stem": src.stem, "sha256": row["sha256"], "included": True})
        ui.append({"name": src.name, "duplicates": 2 if idx == 0 else 0, "strict": True, "error": None})
    manifest = tmp_path / "sheets.json"
    manifest.write_text(json.dumps({"sources": [{"sheets": sheets}]}), encoding="utf8")
    inventory = tmp_path / "inventory.json"
    inventory.write_text(json.dumps(rows), encoding="utf8")
    recognized = tmp_path / "recognized.json"
    recognized.write_text(json.dumps(ui), encoding="utf8")
    output = tmp_path / "review.json"
    args = ["--manifest", str(manifest), "--inventory", str(inventory),
            "--recognized", str(recognized), "--out", str(output)]
    assert main(args) == 3
    prior = output.read_bytes()
    with pytest.raises(SystemExit) as exc:
        main(args)
    assert exc.value.code == 2 and output.read_bytes() == prior
    rows[0]["groups"] = []
    inventory.write_text(json.dumps(rows), encoding="utf8")
    args[-1] = str(tmp_path / "hidden.json")
    with pytest.raises(SystemExit) as exc:
        main(args)
    assert exc.value.code == 2 and not Path(args[-1]).exists()
    ui[0]["duplicates"] = 0
    recognized.write_text(json.dumps(ui), encoding="utf8")
    assert main(args) == 0
    (drawings / "S01.dwg").write_bytes(b"changed")
    args[-1] = str(tmp_path / "tampered.json")
    with pytest.raises(SystemExit) as exc:
        main(args)
    assert exc.value.code == 2 and not Path(args[-1]).exists()


def test_borrowed_bubbles_keep_their_own_text_and_remain_blocked():
    rows = sample()
    hits = rows[0]["groups"][0]["hits"]
    for i, item in enumerate(hits):
        item["labels"] = []
        item["borrowed"] = [{"circle": 20 + i, "labels": [40 + 2 * i, 41 + 2 * i]}]
    report = evaluate(rows)
    assert report["groups"][0]["evidence"] == "borrowed_sources"
    assert report["summary"]["blocked"] == 1
    assert report["counts"]["S01.dwg"] == 2
    assert report["groups"][0]["status"] == "review"
    assert all(not h["labels"] for h in hits)
    hits[1]["borrowed"][0]["labels"] = [40, 41]
    assert evaluate(rows)["groups"][0]["evidence"] == "shared_bubble"
    hits[1]["borrowed"][0]["labels"] = [42, 43]
    hits[1]["borrowed"][0]["circle"] = 20
    assert evaluate(rows)["groups"][0]["evidence"] == "shared_bubble"


@pytest.mark.parametrize("source", [
    {"circle": 0, "labels": [5, 6]},
    {"circle": 3, "labels": [5, 5]},
    {"circle": True, "labels": [6]},
    {"circle": 3, "labels": [3]},
    {"circle": 3, "labels": "bad"},
])
def test_invalid_borrowed_handles_cannot_establish_identity(source):
    rows = sample()
    rows[0]["groups"][0]["hits"][0]["borrowed"] = [source]
    with pytest.raises(ValueError):
        evaluate(rows)


def test_missing_or_competing_bubble_sources_need_review():
    rows = sample()
    hit = rows[0]["groups"][0]["hits"][0]
    hit["labels"] = []
    hit["borrowed"] = [{"circle": 11, "labels": []}]
    assert evaluate(rows)["groups"][0]["evidence"] == "incomplete"
    hit["borrowed"] = [{"circle": 11, "labels": [21, 22]},
                       {"circle": 12, "labels": [23, 24]}]
    assert evaluate(rows)["groups"][0]["evidence"] == "ambiguous_bubble"
    hit["borrowed"] = [{"circle": 11, "labels": [21, 22, 23]}]
    assert evaluate(rows)["groups"][0]["evidence"] == "ambiguous_bubble"


def test_review_delta_is_version_bound_and_never_releases_unresolved_groups():
    from phase1_tag_inventory import review_delta
    baseline = evaluate(sample())
    current = copy.deepcopy(sample())
    current[0]["groups"].clear()
    result = review_delta(evaluate(current), baseline)
    assert result["summary"] == {"new": 0, "removed": 1, "changed": 0, "unchanged": 0}
    assert result["affected_sheets"] == [current[0]["name"]]
    assert result["rows"][0]["after"] is None
    assert result["rows"][0]["action"] == "verify_removal"
    current = copy.deepcopy(sample())
    current[0]["groups"][0]["hits"][0]["at"][0] += 0.25
    result = review_delta(evaluate(current), baseline)
    assert result["summary"]["changed"] == 1
    assert result["rows"][0]["action"] == "hold"
    assert result["rows"][0]["before"]["hits"] != result["rows"][0]["after"]["hits"]
    current[0]["sha256"] = "e" * 64
    with pytest.raises(ValueError):
        review_delta(evaluate(current), baseline)


def test_review_delta_detects_new_and_reordered_owners():
    from phase1_tag_inventory import review_delta
    current = sample()
    previous = copy.deepcopy(current)
    previous[0]["groups"].clear()
    added = review_delta(evaluate(current), evaluate(previous))
    assert added["summary"]["new"] == 1
    assert added["rows"][0]["action"] == "hold"
    previous = copy.deepcopy(current)
    previous[0]["groups"][0]["hits"].reverse()
    same = review_delta(evaluate(current), evaluate(previous))
    assert same["summary"]["unchanged"] == 1
    assert same["affected_sheets"] == []
    assert same["rows"][0]["action"] == "hold"


def test_review_delta_rejects_forged_or_incomplete_baseline():
    from phase1_tag_inventory import review_delta
    current = evaluate(sample())
    for field in ("counts", "groups", "summary", "hashes"):
        previous = copy.deepcopy(current)
        previous[field].clear()
        with pytest.raises(ValueError):
            review_delta(current, previous)
    previous = copy.deepcopy(current)
    previous["groups"][0]["status"] = "approved"
    with pytest.raises(ValueError):
        review_delta(current, previous)
