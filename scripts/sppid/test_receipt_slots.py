import hashlib
import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_submission_converted import SLOT_DEFS
from precheck_and_receipt import audit_submission_packages, evaluate_receipt


def pilot(tmp_path, count=8, case="ok"):
    slots = [{"slot": name, "archetype_key": key} for name, _, key, _ in SLOT_DEFS[:count]]
    if case == "missing_middle":
        slots.pop(1)
    if case == "ninth":
        slots.append({"slot": "09-extra", "archetype_key": "C9"})
    if case == "unknown_slot":
        slots[-1]["slot"] = "08-other"
    if case == "duplicate_manifest":
        slots.append(slots[0])
    if case == "duplicate_archetype":
        slots[1]["archetype_key"] = slots[0]["archetype_key"]
    if case == "swapped_archetypes":
        slots[1]["archetype_key"], slots[0]["archetype_key"] = (
            slots[0]["archetype_key"], slots[1]["archetype_key"]
        )
    if case == "no_archetype":
        slots[-1].pop("archetype_key")
    canonical = json.dumps(slots, sort_keys=True, separators=(",", ":")).encode()
    common = {"package_kind": "converted_pilot", "round": "1B",
              "manifest_sha256": hashlib.sha256(canonical).hexdigest()}
    manifest = {**common, "precheck_passed": case != "precheck_failed", "slots": slots}
    rows = [{"slot": s["slot"], "status": "accepted"} for s in slots]
    reply = {**common, "results": rows}
    if case.startswith("mixed"):
        rows.append({"slot": rows[0]["slot"], "status": "rejected"})
    if case.endswith("reverse"):
        rows.reverse()
    if case == "same":
        rows.append(rows[0])
    if case == "extra":
        rows.append({"slot": "unknown", "status": "accepted"})
    if case == "missing":
        rows.pop()
    if case == "bad_row":
        rows.append(None)
    if case == "missing_digest":
        manifest.pop("manifest_sha256")
    if case == "stale_digest":
        slots[0]["files"] = [{"path": "changed.pid"}]
    if case == "old_receipt":
        reply["manifest_sha256"] = "e" * 64
    if case == "wrong_round":
        reply["round"] = "2"
    if case == "wrong_kind":
        reply["package_kind"] = "round2_bisect"
    if case == "wrong_both":
        manifest["round"] = reply["round"] = "2"
    if case == "conflicting_status":
        rows[0]["accepted"] = False
    if case == "unexpected_status":
        rows[0]["status"] = "acceptd"
    if case == "boolean":
        for row in rows:
            row.pop("status")
            row["accepted"] = True
    if case == "pending":
        rows[-1]["status"] = "pending"
    if case == "rejected":
        rows[-1]["status"] = "rejected"
    m, r = tmp_path / "submission-manifest.json", tmp_path / "receipt.json"
    m.write_text(json.dumps(manifest), encoding="utf-8")
    raw = json.dumps(reply)
    if case == "duplicate_key":
        raw = raw.replace('"status": "accepted"', '"status":"rejected","status":"accepted"', 1)
    r.write_text(raw, encoding="utf-8")
    return m, r


@pytest.mark.parametrize("case", [
    "ok", "reverse", "boolean", "mixed", "mixed_reverse", "same", "extra", "missing",
    "duplicate_manifest", "bad_row", "missing_digest", "conflicting_status",
    "unexpected_status", "duplicate_key", "duplicate_archetype", "stale_digest",
    "old_receipt", "wrong_round", "wrong_kind", "wrong_both", "missing_middle", "ninth",
    "unknown_slot", "swapped_archetypes", "no_archetype", "precheck_failed", "pending", "rejected",
])
def test_pilot_receipt_is_unambiguous(tmp_path, case):
    m, r = pilot(tmp_path, case=case)
    code, result = evaluate_receipt(m, r)
    valid = case in ("ok", "reverse", "boolean")
    pending = case in ("missing", "pending")
    assert code == (0 if valid or case == "rejected" else 2 if pending else 1)
    assert bool(result.get("all_archetypes_accepted")) == valid
    assert ("phase1-external-acceptance-complete" in result.get("next_round_actions", [])) == valid
    if pending:
        assert result["pending_slots"] == [SLOT_DEFS[-1][0]]
    if case == "rejected":
        assert result["next_round_actions"] == ["investigate-" + SLOT_DEFS[-1][0]]


@pytest.mark.parametrize("count", [5, 6, 7])
def test_legacy_pilots_keep_slot_results_but_cannot_complete_the_phase(tmp_path, count):
    code, result = evaluate_receipt(*pilot(tmp_path, count))
    assert code == 0 and result["channel_valid"]
    assert len(result["slot_statuses"]) == count
    assert all(result["archetype_acceptance"].values())
    assert not result["all_archetypes_accepted"]
    assert "phase1-external-acceptance-complete" not in result["next_round_actions"]


@pytest.mark.parametrize("case", [
    "mixed", "mixed_reverse", "same", "duplicate_key", "unexpected_status", "conflicting_status",
    "wrong_round", "wrong_kind", "swapped_archetypes", "missing", "stale_digest",
])
def test_package_audit_never_completes_ambiguous_receipts(tmp_path, case):
    pilot(tmp_path, case=case)
    rc, audit = audit_submission_packages(tmp_path)
    assert rc != 0
    assert not audit["audit_passed"]
    assert audit["packages"][0]["receipt_state"] != "completed"
