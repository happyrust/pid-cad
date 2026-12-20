import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from precheck_and_receipt import evaluate_receipt


@pytest.mark.parametrize("case", [
    "ok", "reverse", "mixed", "mixed_reverse", "same", "extra", "missing",
    "duplicate_manifest", "bad_row", "missing_digest", "conflicting_status",
    "unexpected_status", "duplicate_key", "duplicate_archetype",
])
def test_pilot_receipt_is_unambiguous(tmp_path, case):
    slots = [{"slot": str(i), "archetype_key": f"kind-{i}"} for i in range(8)]
    manifest = {"package_kind": "converted_pilot", "manifest_sha256": "d" * 64, "slots": slots}
    rows = [{"slot": s["slot"], "status": "accepted"} for s in slots]
    reply = {"manifest_sha256": "d" * 64, "results": rows}
    if case.startswith("mixed"):
        rows.append({"slot": "0", "status": "rejected"})
    if case.endswith("reverse"):
        rows.reverse()
    if case == "same":
        rows.append(rows[0])
    if case == "extra":
        rows.append({"slot": "unknown", "status": "accepted"})
    if case == "missing":
        rows.pop()
    if case == "duplicate_manifest":
        slots.append(slots[0])
    if case == "bad_row":
        rows.append(None)
    if case == "missing_digest":
        manifest.pop("manifest_sha256")
    if case == "conflicting_status":
        rows[0]["accepted"] = False
    if case == "unexpected_status":
        rows[0]["status"] = "acceptd"
    if case == "duplicate_archetype":
        slots[1]["archetype_key"] = slots[0]["archetype_key"]
    m, r = tmp_path / "manifest.json", tmp_path / "receipt.json"
    m.write_text(json.dumps(manifest), encoding="utf-8")
    raw = json.dumps(reply)
    if case == "duplicate_key":
        raw = raw.replace('"status": "accepted"', '"status":"rejected","status":"accepted"', 1)
    r.write_text(raw, encoding="utf-8")
    code, result = evaluate_receipt(m, r)
    valid = case in ("ok", "reverse")
    assert code == (0 if valid else 2 if case == "missing" else 1)
    assert bool(result.get("all_archetypes_accepted")) == valid
    assert ("phase1-external-acceptance-complete" in result.get("next_round_actions", [])) == valid
