"""Check #285 R8 against sealed local valve_candidates exports. Print totals only."""
from __future__ import annotations

import argparse
import csv
import json
from collections import Counter
from pathlib import Path


def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def check(ok, message):
    if not ok:
        raise ValueError(message)


def rounded(obj):
    if isinstance(obj, float):
        return round(obj, 5)
    if isinstance(obj, dict):
        return {k: rounded(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [rounded(v) for v in obj]
    return obj


def changed_keys(before, after):
    return {k for k in before.keys() | after.keys() if k not in before or k not in after or before[k] != after[k]}


def check_decisions(ledger, sheet, after):
    """Use the sealed local source decisions to detect substitutions within a sheet."""
    targets = ledger.get(sheet, {})
    seen = set()
    for row in after["symbols"]:
        key = row.get("entity_handle")
        if row["layer"] == "unresolved-valve":
            check(key in targets, "Unrecorded candidate")
        if key not in targets:
            continue
        check(key not in seen, "Repeated decision")
        seen.add(key)
        decision = targets[key]
        phase = decision["pass"]
        family = "gate" if phase == "marked-blank" else "unresolved-valve"
        check(row["layer"] == family and not row["tag"], "Decision applied to wrong family")
        check(sorted(row["member_handles"]) == sorted(decision["members"]), "Decision member drift")
        if phase != "marked-blank":
            check(("second pass" in row["source_block"]) == (phase == "recovery"), "Pass drift")
    check(seen == targets.keys(), "Missing decision target")
    reviewed = set()
    for row in after["valve_review"]:
        if not row["body"] or row["body"][0] not in targets:
            continue
        key = row["body"][0]
        reviewed.add(key)
        conflict = targets[key]["conflict"]
        check(row["state"] == ("conflict" if conflict else "missing"), "Decision state drift")
        check(sorted(row["alternatives"]) == sorted(c[0] for c in conflict), "Competing text drift")
    check(seen == reviewed, "Missing decision review")


def inspect(before, after):
    check(changed_keys(before, after) <= {"symbols", "sources", "valve_review"}, "Sheet or lettering changed")
    counts = Counter()
    changed = set()
    for old, row in zip(before["symbols"], after["symbols"], strict=True):
        if old == row:
            continue
        check(changed_keys(old, row) == {"layer"}, "Unexpected recognition change")
        check(old["layer"] == "gate" and row["layer"] == "unresolved-valve", "Unexpected family")
        check(row["known"] and row["sppid_class"] == "PIDPipingComponent", "Lost component")
        check(row["symbol_path"] and row["variant_id"], "Lost delivery guard")
        check(not row["tag"] and not row.get("tag_handles"), "Relabelled a numbered valve")
        key = row["entity_handle"]
        check(key is not None and key not in changed, "Duplicate unresolved body")
        changed.add(key)
        counts["recovered" if "second pass" in row["source_block"] else "first_pass"] += 1
    sources = {}
    owners = Counter()
    for old, row in zip(before["sources"], after["sources"], strict=True):
        h = row["handle"]
        check(h not in sources, "Repeated source")
        sources[h] = row
        owners.update(row["members"])
        if h not in changed:
            check(row == old, "Unrelated source changed")
            continue
        check(changed_keys(old, row) == {"family", "known", "symbol", "variant", "valve_hold"}, "Source drift")
        check(old["family"] == "gate" and row["family"] == "unresolved-valve", "Wrong inventory family")
        check(not row["known"] and not row["symbol"] and not row["variant"], "Unproven catalogue choice")
        check(not row["tag"] and not row["labels"] and row["valve_hold"], "Unresolved inventory unprotected")
    found = set()
    reviewed = set()
    for old, row in zip(before["valve_review"], after["valve_review"], strict=True):
        if not row["body"]:
            check(old == row, "Unclaimed text changed")
            counts["text_only"] += 1
            continue
        h = row["body"][0]
        check(h in sources and h not in reviewed, "Missing or repeated valve source")
        reviewed.add(h)
        src = sources[h]
        check(src["members"] == sorted(row["body"]) and src["labels"] == row["text"], "Incomplete provenance")
        check(all(owners[i] == 1 for i in row["body"]), "Shared source member")
        held = row["state"] != "paired"
        check(bool(src.get("valve_hold")) == held, "Incorrect hold")
        check(src["tag"] or held, "Unnumbered valve accepted")
        counts["bodies"] += 1
        counts["held" if held else "paired"] += 1
        counts["blank"] += int(not src["tag"])
        if h not in changed:
            check(row == old, "Unrelated review changed")
            if src["family"] == "gate":
                counts["gate_tagged" if src["tag"] else "gate_blank"] += 1
                counts["gate_suffix"] += int(bool(src["tag"]) and src["tag"][-1].isalpha())
            continue
        found.add(h)
        check(changed_keys(old, row) == {"views", "variant", "symbol", "reason"}, "Review provenance changed")
        check(not row["views"] and not row["symbol"] and not row["variant"], "Unproven view")
        check(row["state"] in ("missing", "conflict") and not row["text"], "Unexpected review state")
        check(row["reason"] == src["valve_hold"] and "阀型" in row["reason"] and "位号" in row["reason"], "Missing reason")
        counts[row["state"]] += 1
    check(changed == found, "Changed body absent from review")
    symbols = [v for v in after["symbols"] if v.get("entity_handle") in reviewed]
    check(len(symbols) == len(reviewed), "Missing valve symbol")
    inventory = [{k: v for k, v in sources[h].items() if k not in {"hash", "shape", "path"}} for h in sorted(reviewed)]
    return counts, rounded([after["frame"], symbols, inventory, after["valve_review"]])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("control", "first", "second"):
        parser.add_argument(field, type=Path)
    parser.add_argument("--decisions", type=Path, help="Private original-drawing review queue, never committed")
    args = parser.parse_args()
    check(len({p.resolve() for p in (args.control, args.first, args.second)}) == 3, "Expected independent runs")
    ledger = {}
    if args.decisions:
        records = load(args.decisions)
        check(Counter(r["pass"] for r in records) == Counter({"first": 324, "recovery": 1, "marked-blank": 12}),
              "Unexpected source decision counts")
        for decision in records:
            entries = ledger.setdefault(decision["sheet"], {})
            check(decision["anchor"] not in entries, "Duplicate source decision")
            entries[decision["anchor"]] = decision
    with Path(__file__).with_name("r8.csv").open(encoding="utf-8-sig") as stream:
        table = list(csv.DictReader(stream))
    names = {r["sheet"] + ".json" for r in table}
    check(len(table) == len(names) == 92, "Expected 92 unique sheets")
    check(set(ledger) <= {r["sheet"] for r in table}, "Unknown decision sheet")
    totals = Counter()
    for fmt in ("dwg", "dxf"):
        pilot = f"first-{fmt}.json"
        a = load(args.first / pilot)
        check(a == load(args.control / pilot) and (args.first / pilot).read_bytes() == (args.second / pilot).read_bytes(), "Pilot drift")
        check(len(a["sources"]) == 51 and len(a["symbols"]) == 45, "Pilot inventory")
        check(sum(s["layer"] == "ball-valve" for s in a["symbols"]) == 8, "Pilot ball valves")
        check(sum("Transmitter.sym" in (s.get("symbol_path") or "") for s in a["symbols"]) == 4, "Pilot transmitters")
        check(len(a["valve_review"]) == 12 and all(v["state"] == "paired" for v in a["valve_review"]), "Pilot valves")
        for folder in (args.control, args.first, args.second):
            check({p.name for p in (folder / fmt).glob("*.json")} == names, "Sheet set changed")
    for row in table:
        profiles = []
        for fmt in ("dwg", "dxf"):
            rel = Path(fmt) / (row["sheet"] + ".json")
            check((args.first / rel).read_bytes() == (args.second / rel).read_bytes(), "Repeat drift")
            current = load(args.first / rel)
            counts, profile = inspect(load(args.control / rel), current)
            if args.decisions:
                check_decisions(ledger, row["sheet"], current)
            profiles.append(profile)
            for k, v in row.items():
                if k != "sheet":
                    check(counts[k] == int(v), "Per-sheet count drift")
            if fmt == "dwg":
                totals.update(counts)
        check(profiles[0] == profiles[1], "Cross-format drift")
    check(totals == Counter(first_pass=324, recovered=1, missing=320, conflict=5, gate_blank=12,
                            gate_tagged=102, gate_suffix=69, bodies=3323, paired=2511, held=812,
                            blank=650, text_only=120), "Aggregate count drift")
    print("92 sheets, two formats, two runs, pilot unchanged", dict(totals))
    print("Source decisions checked:", sum(map(len, ledger.values())) if args.decisions else "not supplied")


if __name__ == "__main__":
    main()
