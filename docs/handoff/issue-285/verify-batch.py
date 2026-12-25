"""Compare private #285 probe exports. Reads local files only, prints aggregates only."""
from __future__ import annotations

import argparse
import csv
import json
from collections import Counter
from pathlib import Path


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def check(ok, message):
    if not ok:
        raise ValueError(message)


def normalized(value):
    if isinstance(value, float):
        return round(value, 5)
    if isinstance(value, list):
        return [normalized(x) for x in value]
    if isinstance(value, dict):
        return {k: normalized(v) for k, v in value.items() if k not in {"hash", "path", "ink", "shape", "context"}}
    return value


def index(rows, key):
    result = {}
    for row in rows:
        value = key(row)
        check(value not in result, "Duplicate source identifier")
        result[value] = row
    return result


def inspect(before, after):
    totals = Counter()
    get_rows = lambda q: index((x for x in q["valve_review"] if x["body"]), lambda x: x["body"][0])
    get_sources = lambda q: index(q["sources"], lambda x: x["handle"])
    bodies, old = get_rows(after), get_rows(before)
    sources, prior = get_sources(after), get_sources(before)
    check(bodies.keys() == old.keys(), "Body set changed")
    check(before["frame"] == after["frame"], "Sheet identity changed")
    check(before["orphans"] == after["orphans"], "Orphans changed")
    only = lambda q: [x for x in q["valve_review"] if not x["body"]]
    check(only(before) == only(after), "Text-only review changed")
    totals["text_only"] = len(only(after))
    owner = Counter(i for s in sources.values() for i in s["members"])
    occupied = {i for s in prior.values() for i in s["members"]}
    symbols = lambda q: index((v for v in q["symbols"] if v.get("entity_handle") is not None), lambda v: v["entity_handle"])
    current, control = symbols(after), symbols(before)
    check(current.keys() == control.keys(), "Symbol set changed")
    for key, v in current.items():
        z = control[key]
        diff = {k for k in v.keys() | z.keys() if v.get(k) != z.get(k)}
        check(not diff or key in bodies, "Other symbol changed")
        check(diff <= {"member_handles", "bbox", "ports"}, "Label, type or attribute changed")
        if diff & {"bbox", "ports"}:
            check(len(z["member_handles"]) == 1 and len(v["member_handles"]) == 7, "Unexpected extent change")
            totals["ring_bounds"] += 1
        check(v.get("tag") != "XF00", "Non-tag became an identifier")
    for key, row in bodies.items():
        ref = old[key]
        src = sources[key]
        check(all(row[k] == ref[k] for k in ("text", "raw", "variant", "symbol", "at")), "Valve identity changed")
        check(row["text"] == src["labels"], "Incomplete text provenance")
        check(sorted(row["body"]) == src["members"], "Body and mapping disagree")
        check(all(owner[i] == 1 for i in row["body"]), "Repeated member ownership")
        held = row["state"] != "paired"
        check(bool(src.get("valve_hold")) == held, "Missing or unexpected hold")
        if ref["state"] != "paired":
            check(row == ref, "Prior review changed")
        elif held:
            totals["new_holds"] += 1
        if current[key]["layer"] == "gate" and current[key]["tag"]:
            check(row == ref and current[key] == control[key], "Gate regression")
            totals["tagged_gate"] += 1
        if row["body"] != ref["body"]:
            wanted, found = set(ref["body"]), set(row["body"])
            check(wanted < found and not ((found - wanted) & occupied), "A stroke was reassigned")
            totals["extended_bodies"] += 1
            totals["extra_strokes"] += len(found - wanted)
        totals["held" if held else "suggested"] += 1
        totals["bodies"] += 1
    return totals, normalized([after["frame"], after["valve_review"], [sources[k] for k in sorted(bodies)], [current[k] for k in sorted(bodies)]])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("control", type=Path)
    parser.add_argument("first", type=Path)
    parser.add_argument("second", type=Path)
    args = parser.parse_args()
    folders = [args.control, args.first, args.second]
    sheets = sorted(f.name for f in (args.first / "dwg").glob("*.json"))
    check(len(sheets) == 92, "Expected 92 development drawings")
    for base in folders:
        for fmt in ("dwg", "dxf"):
            check(sorted(f.name for f in (base / fmt).glob("*.json")) == sheets, "Input set drift")
            pilot = read(base / f"first-{fmt}.json")
            check(pilot == read(args.control / f"first-{fmt}.json"), "Pilot regression")
            check(len(pilot["sources"]) == 51 and len(pilot["valve_review"]) == 12, "Pilot count")
            check(all(v["state"] == "paired" for v in pilot["valve_review"]), "Pilot review")
            check(sum("Transmitter.sym" in (v.get("symbol_path") or "") for v in pilot["symbols"]) == 4, "Pilot instruments")
    totals = Counter()
    sheet_counts = {}
    for file in sheets:
        signature = None
        for fmt in ("dwg", "dxf"):
            path = args.first / fmt / file
            check(path.read_bytes() == (args.second / fmt / file).read_bytes(), "Repeat drift")
            summary, values = inspect(read(args.control / fmt / file), read(path))
            if signature is None:
                signature = values
                totals.update(summary)
                sheet_counts[path.stem] = summary
            else:
                check(signature == values, "Cross-format drift")
    with Path(__file__).with_name("batch-b.csv").open(encoding="utf-8-sig") as stream:
        table = index(csv.DictReader(stream), lambda row: row["sheet"])
    check(table.keys() == sheet_counts.keys(), "Count table is incomplete")
    for sheet, counts in sheet_counts.items():
        for key in ("bodies", "text_only", "new_holds", "extended_bodies", "extra_strokes", "suggested", "held"):
            check(int(table[sheet][key]) == counts[key], "Published counts drifted")
    print("Verified 92 drawings in both formats and both rounds")
    print(json.dumps(totals, sort_keys=True))


if __name__ == "__main__":
    main()
