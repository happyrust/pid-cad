"""Read-only #272 review of R1 and independently supplied valve observations."""
import argparse
from collections import Counter
import csv
from fractions import Fraction
import json
from pathlib import Path
import re

from observations import require
from rule_queue import inspect_rules
from valve_profile import VALVE_PROFILE


KINDS = {row["kind"] for row in VALVE_PROFILE["valves"]}
SIZE = "公称直径"
NOMINAL = "NominalDiameter"
POINT = "PipingPoint1.NominalDiameter"
# Condition numbers are local to a relation. These strings are observations,
# including status and severity. No code here interprets a copy direction.
FOCUS = {
    "87": [POINT, NOMINAL, "0", "0", "0", "0", "0", "0", "1", "8"],
    "94": [NOMINAL, NOMINAL, "0", "0", "0", "0", "0", "0", "1", "7"],
}


def review_rules(rules):
    links, checks = inspect_rules(rules)
    require(len(links) == 111 and len(checks) == 1001, "unexpected R1 counts")
    relations = []
    for number, name, left, lp, right, rp, count, *_ in links:
        require(number.isascii() and number == str(int(number)), "invalid rule number")
        if number == "112":
            require((name, left, lp, right, rp, count) == (
                "Piping Comp To Process Pipe Run", "Piping Component", "1",
                "Process Pipe Run", "-1", 23), "unexpected R1 relation")
            reason = "component_run_pending"
        elif not count:
            reason = "no_conditions"
        elif not left or not right:
            reason = "selector_unverified"
        else:
            reason = "other_relation_pending"
        relations.append({"rule": number, "count": count, "reason": reason})

    conditions = []
    seen = set()
    focus = {}
    for number, seq, criterion, *fields in checks:
        raw = fields[:10]
        require(all(isinstance(v, str) and v.strip() for v in [criterion, *raw]),
                "missing condition field")
        require(criterion.isascii() and criterion.isdecimal() and criterion == str(int(criterion)), "invalid criterion")
        key = (number, int(criterion))
        require(key not in seen, "duplicate criterion")
        seen.add(key)
        diameter = any("diameter" in v.lower() for v in raw[:2])
        if number == "112" and diameter:
            focus[criterion] = raw
            reason = "valve_size_pending"
        elif diameter:
            reason = "other_diameter_pending"
        else:
            reason = "other_property_pending"
        conditions.append({"rule": number, "sequence": seq, "criterion": criterion,
                           "reason": reason})
    require(focus == FOCUS, "unexpected R1 diameter evidence")
    return {"relations": relations, "conditions": conditions, "enabled": 0,
            "automatic_inheritance": False, "released": False}


def size(value):
    """Compare exact nominal values in one unit only. No dictionary approval."""
    if not isinstance(value, str) or len(value) > 64:
        return None
    metric = re.fullmatch(r"DN([0-9]+)|([0-9]+) mm", value)
    if metric:
        mm = int(metric[1] or metric[2])
        return ("mm", mm) if 0 < mm < 5000 else None
    inch = re.fullmatch(r'([0-9]+(?:\.[0-9]+)?)(?: in|")', value)
    if inch:
        amount = Fraction(inch[1])
    else:
        mixed = re.fullmatch(r'(?:([1-9][0-9]*)[- ])?([0-9]+)/([0-9]+)(?: in|")', value)
        if not mixed or not 0 < int(mixed[2]) < int(mixed[3]):
            return None
        amount = int(mixed[1] or 0) + Fraction(int(mixed[2]), int(mixed[3]))
    ticks = amount * 32
    if ticks.denominator == 1 and 0 < ticks <= 2**32 - 1 - 5000:
        return "in", int(ticks)
    return None


def marks(props):
    values = props.get("__overrides", [])
    require(isinstance(values, list) and all(isinstance(v, str) for v in values),
            "invalid override marks")
    return set(values)


def compare_snapshots(expected, observed):
    """Compare two props objects at the same intended edit state."""
    issues = []
    absent = object()
    for key, reason in [(SIZE, "diameter_changed"), ("_source_reused", "reuse_changed")]:
        a, b = expected.get(key, absent), observed.get(key, absent)
        if type(a) is not type(b) or a != b:
            issues.append(reason)
    if marks(expected) != marks(observed):
        issues.append("override_changed")
    return issues


def diagnose(case):
    """End1/End2 are supplied engineering sides, never inferred from point order."""
    props = case["props"]
    issues = []
    if SIZE in marks(props):
        issues.append("manual_protected")
    if case.get("kind") not in KINDS:
        issues.append("kind_unverified")
    if case.get("tag_status") != "unique":
        issues.append("tag_unverified")
    direct = size(props.get(SIZE))
    if SIZE not in props:
        issues.append("missing")
    elif isinstance(props[SIZE], str) and not props[SIZE].strip():
        issues.append("empty")
    elif direct is None:
        issues.append("valve_size_unverified")

    ends = case.get("ends")
    if not isinstance(ends, list) or len(ends) != 2:
        return issues + ["ends_unverified"]
    if {end.get("side") for end in ends} != {"End1", "End2"}:
        return issues + ["ends_unverified"]
    if any(end.get("medium") != "process" for end in ends):
        return issues + ["non_process"]
    if any(end.get("connected") is not True or end.get("role") not in ("main", "branch")
           or not isinstance(end.get("run"), str) or not end["run"].strip() for end in ends):
        return issues + ["topology_unverified"]
    a, b = ends
    x, y = size(a.get("diameter")), size(b.get("diameter"))
    if not x or not y:
        return issues + ["end_size_unverified"]
    if x[0] != y[0]:
        return issues + ["unit_mismatch"]
    if a["role"] != b["role"]:
        return issues + ["main_branch_conflict" if x != y else "main_branch_boundary"]
    if a["run"] != b["run"]:
        return issues + ["reducing_unverified" if x != y else "distinct_runs"]
    if x != y:
        return issues + ["same_run_conflict"]
    if direct and direct != x:
        issues.append("unit_mismatch" if direct[0] != x[0] else "valve_conflict")
    return issues or ["consistent"]


def review_replay(rows):
    """#271 typed projection. Candidate points cannot supply engineering ends."""
    require(isinstance(rows, list) and rows, "empty projection")
    counts = {kind: Counter() for kind in sorted(KINDS)}
    for row in rows:
        require(row["kind"] in KINDS and row["status"] in ("paired", "disputed", "provisional"),
                "unverified projection")
        require(isinstance(row["tag"], str) and row["tag"].strip(), "missing tag")
        value = row["nominal_diameter"]
        props = {} if value is None else {SIZE: value}
        findings = diagnose({"kind": row["kind"], "props": props, "tag_status": row["status"]})
        family = counts[row["kind"]]
        family.update(findings)
        family[row["status"]] += 1
        if "missing" in findings:
            family["missing_" + row["status"]] += 1
    return counts


def unique_fields(pairs):
    record = dict(pairs)
    require(len(record) == len(pairs), "duplicate JSON field")
    return record


def read_json(path):
    return json.loads(path.read_bytes(), object_pairs_hook=unique_fields)


def read_rules(path):
    if path.suffix.lower() == ".json":
        return read_json(path)
    from engineering import extract_rules
    raw = path.read_bytes()
    try:
        data = raw.decode("utf-8-sig")
    except UnicodeError:
        data = raw.decode("gb18030")
    return extract_rules(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--cases", type=Path)
    parser.add_argument("--replay", type=Path, help="#271 typed projection")
    parser.add_argument("--rows", action="store_true", help="include local R1 review index")
    args = parser.parse_args()
    try:
        result = review_rules(read_rules(args.source))
        for key in ("relations", "conditions"):
            result[key.removesuffix("s") + "_counts"] = Counter(row["reason"] for row in result[key])
            if not args.rows:
                del result[key]
        if args.replay:
            result["projection"] = review_replay(read_json(args.replay))
        if args.cases:
            cases = read_json(args.cases)
            require(isinstance(cases, list) and cases, "empty cases")
            findings = Counter()
            for case in cases:
                findings.update(diagnose(case))
                if "observed_props" in case:
                    findings.update(compare_snapshots(case["props"], case["observed_props"]))
            result.update(cases=len(cases), findings=findings)
    except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError, ImportError, csv.Error):
        parser.error("cannot verify offline inputs or parser dependencies")
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
