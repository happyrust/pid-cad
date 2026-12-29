"""Verify two independent #264 runs and the controlled reversal pairs locally.

Exit 0 certifies repeatability only. Engineering dispositions remain separate.
"""
import argparse
from collections import Counter
from copy import deepcopy
from pathlib import Path
import sys

import compare_network_runs as compare
import phase1_network_audit as audit

pair = audit.pair
SUFFIXES = (".pid", ".pidplot.pdf", "_Data.xml", "_Meta.xml", "_Coverage.json")


def delivery(root, fmt, stems):
    report = audit.load_json(root / ("receipt-" + fmt + ".json"))
    batch = root / ("full-" + fmt)
    actual = batch / "out"
    expected = {stem + ext for stem in stems for ext in SUFFIXES}
    if (set(report["bindings"]) != set(stems) or set(report["files"]) != expected
            or {p.name for p in actual.iterdir()} != expected
            or report["receipt"] != pair.fingerprint(batch / "summary.json")):
        raise ValueError("batch scope or receipt changed")
    for key, expected_hash in report["files"].items():
        if pair.fingerprint(audit.checked(actual / key)) != expected_hash:
            raise ValueError("batch output does not match its receipt")
    return report


def repeat(first, second):
    for key in ("programs", "resources", "inputs", "cases", "loops", "new_conflicts", "baseline_seal"):
        if first[key] != second[key]:
            raise ValueError("different repeat " + key)
    if first["loops"]:
        raise ValueError("repeated endpoints")


def reversed_sides(out, stem, observed):
    data = pair.data_xml(out / (stem + "_Data.xml"))
    oids = {}
    for oid, uid, _ in data["links"].values():
        oids.setdefault(uid, []).append(oid)
    target = deepcopy(observed["valve"])
    for end in target["review"]["bindings"]:
        ids = oids.get(end["connector"], [])
        if len(ids) != 1:
            raise ValueError("ambiguous reversal graphic")
        end["graphic_oid"] = ids[0]
        end["port_number"] = pair.name_row(data, end["port"])["name"]
    return compare.physical_sides(target)


def orientation(record, first, directory):
    from reverse_network_inputs import reversed_bytes

    source, runs = record["source"], record["observed"]
    stem = audit.safe_token(source["stem"])
    token = source.get("token")
    expected = first["inputs"].get(stem)
    if token:
        case = first["cases"][token]
        expected = case["identity"]
        if expected["stem"] != stem:
            raise ValueError("wrong reversal target")
    if not expected or source["source"] != expected["dxf"] or set(runs) != {"control", "flipped"}:
        raise ValueError("wrong reversal inputs")
    if (runs["control"]["bindings"] != runs["flipped"]["bindings"]
            or any(row["loops"] for row in runs.values())):
        raise ValueError("reversal binding or topology changed")
    original = directory / "control" / (stem + ".dxf")
    flipped = directory / "flipped" / (stem + ".dxf")
    if (pair.fingerprint(original) != source["source"]
            or reversed_bytes(original.read_bytes(), source["handle"]) != flipped.read_bytes()
            or reversed_bytes(flipped.read_bytes(), source["handle"]) != original.read_bytes()):
        raise ValueError("wrong reversal geometry")
    for mode, row in runs.items():
        out = directory / mode / "direct/out"
        data = pair.data_xml(out / (stem + "_Data.xml"))
        if audit.co_ref_deltas(data):
            raise ValueError("reversal has a repeated endpoint")
        if token and reversed_sides(out, stem, row) != case["flows"]["ordinary"]["direct"]:
            raise ValueError("physical side or peer changed")
    return token or "branch"


def check_reversal_inputs(entries):
    sources = [row["source"] for row in entries]
    identities = {(s["stem"], s["handle"]) for s in sources}
    if len(sources) != 8 or len(identities) != len(sources):
        raise ValueError("missing or duplicated reversal")
    if len({s["stem"] for s in sources if not s.get("token")}) != 4:
        raise ValueError("expected short pipes from four different drawings")


def check_cohort(cases, counts):
    """A rebuilt inventory can have fresh display tokens for the same priority case."""
    priority = [token for token, case in cases.items() if case["identity"].get("priority")]
    if (len(priority) != 1 or priority[0] in ("A00", "branch")
            or counts != {"A00": 2, priority[0]: 2, "branch": 4}):
        raise ValueError("wrong reversal cohort")


def verify(first, second, reversals, seals, inventory=None):
    roots = [audit.checked(p) for p in (first, second, reversals)]
    if any(p.samefile(q) for i, p in enumerate(roots) for q in roots[:i]):
        raise ValueError("independent evidence directories required")
    a, b = (compare.inspect(p, h, inventory) for p, h in zip(roots[:2], seals[:2]))
    repeat(a, b)
    result = {}
    raw = {}
    for fmt in ("dwg", "dxf"):
        left, right = (delivery(root, fmt, a["inputs"]) for root in roots[:2])
        if left["files"] != right["files"] or left["bindings"] != right["bindings"]:
            raise ValueError("batch results differ between runs")
        raw[fmt] = left["files"]
        result[fmt] = {"files": len(left["files"]), "bindings": sum(left["bindings"].values())}
    differences = [name for name in raw["dwg"] if raw["dwg"][name] != raw["dxf"][name]]
    result["format_differences"] = {
        suffix: sum(name.endswith(suffix) for name in differences) for suffix in SUFFIXES
    }
    audit.verify(reversals, seals[2])
    entries = audit.load_json(reversals / "observed.json")
    check_reversal_inputs(entries)
    counts = Counter(orientation(row, a, reversals / ("pair-%03d" % i))
                     for i, row in enumerate(entries, 1))
    check_cohort(a["cases"], counts)
    result["reversals"] = dict(counts)
    result["blocked_flows"] = sum(flow["status"] != "single_edit"
                                  for case in a["cases"].values() for flow in case["flows"].values())
    result["new_conflicts"] = len(a["new_conflicts"])
    result["seals"] = seals
    result["engineering_approved"] = False
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("first", "second", "reversals"):
        parser.add_argument("--" + key, type=Path, required=True)
        parser.add_argument("--" + key + "-seal", required=True)
    parser.add_argument("--out", type=Path, required=True)
    compare.add_inventory_options(parser)
    args = parser.parse_args(argv)
    try:
        result = verify(args.first, args.second, args.reversals,
                        [args.first_seal, args.second_seal, args.reversals_seal], compare.read_inventory(args))
        root = audit.fresh(args.out)
        pair.dump(root / "matrix.json", result)
        print("repeatability verified, blocked flows", result["blocked_flows"], "seal", audit.seal(root))
    except (ValueError, OSError, KeyError, TypeError, IndexError, pair.AuditError) as error:
        print("invalid evidence", type(error).__name__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
