"""Evaluate #264 side-specific engineering evidence separately from repeatability."""
import argparse
from collections import Counter
from pathlib import Path
import sys

import compare_network_runs as comparison
import phase1_network_audit as audit


def side_result(end, decision):
    """Open, reduced and excluded sides require explicit independent evidence."""
    if not decision or decision.get("kind") == "pending":
        return "pending"
    if not isinstance(decision.get("basis"), str) or not decision["basis"].strip() or not decision.get("reason", "").strip():
        raise ValueError("missing decision evidence")
    kind = decision["kind"]
    if kind == "open":
        return "accepted" if end is None else "unexpected_connection"
    if kind not in {"connected", "reducer"}:
        raise ValueError("unknown physical-side decision")
    if end is None:
        return "missing_connection"
    for key in ("line", "port_number", "opposite"):
        if not isinstance(decision.get(key), str) or not decision[key].strip():
            raise ValueError("incomplete connection identity")
        if decision[key] != end.get(key):
            return "wrong_" + key
    for key in ("pipe_dn", "port_dn"):
        expected = audit.nominal(decision.get(key))
        if not expected:
            raise ValueError("missing nominal size")
        if audit.nominal(end.get(key)) != expected:
            return "wrong_" + key
    if kind == "connected":
        return "accepted" if end.get("check") == "equivalent" else "size_conflict"
    if not decision.get("transition") or end.get("check") not in {"port_conflict", "valve_conflict"}:
        return "unverified_reducer"
    return "accepted"


def evaluate_flow(record, decision):
    if record["status"] != "single_edit":
        return {"status": record["status"]}
    direct, edited = record["direct"], record["edited"]
    if direct != edited:
        return {"status": "route_drift"}
    if direct.get("state") or direct.get("axis") not in ("vertical", "horizontal"):
        return {"status": "unverified_target"}
    if not decision:
        return {"status": "pending"}
    if decision.get("model") != direct.get("model") or not decision.get("model"):
        return {"status": "wrong_type"}
    if not audit.nominal(decision.get("diameter")) or (
            audit.nominal(decision["diameter"]) != audit.nominal(direct.get("diameter"))):
        return {"status": "wrong_size"}
    sides = {"lower", "upper"} if direct["axis"] == "vertical" else {"left", "right"}
    if set(decision["sides"]) != sides:
        raise ValueError("both physical sides must be decided")
    ports = {p["side"]: p for p in direct["ports"]}
    if (len(ports) != len(direct["ports"]) or not ports.keys() <= sides
            or len({p["port_number"] for p in ports.values()}) != len(ports)):
        return {"status": "ambiguous_port"}
    results = {s: side_result(ports.get(s), decision["sides"][s]) for s in sorted(sides)}
    if any(x != "accepted" for x in results.values()):
        return {"status": "unresolved", "sides": results}
    allowed = set(decision.get("explained_issues", []))
    if allowed != set(direct["issues"]):
        return {"status": "unexplained_issue", "sides": results}
    if allowed and not decision.get("explanation", "").strip():
        raise ValueError("missing issue disposition")
    return {"status": "accepted", "sides": results}


def assess(current, approvals=None, evidence=None):
    """A template, an incomplete matrix and a changed source cannot authorize a release."""
    if not current.get("cases"):
        raise ValueError("empty case set")
    if approvals is None:
        approvals = {"cases": {}, "run_seal": current["seal"]}
    if approvals["run_seal"] != current["seal"] or not approvals["cases"].keys() <= current["cases"].keys():
        raise ValueError("wrong candidate or sample")
    results = {}
    for token, case in current["cases"].items():
        item = approvals["cases"].get(token)
        expected = {"ordinary", "reviewed"} if token == "A00" else {"ordinary"}
        if not case["flows"] or not set(case["flows"]) <= expected:
            raise ValueError("invalid workflow")
        if item:
            if (item["identity"] != case["identity"] or not item.get("reviewer", "").strip()
                    or not item.get("revision", "").strip() or not item.get("finding", "").strip()
                    or not item.get("basis") or not evidence):
                raise ValueError("missing or mismatched signed review")
            if item.get("decision") not in ("confirmed", "excluded", "wrong_revision"):
                raise ValueError("unresolved decision")
            if item["decision"] in ("excluded", "wrong_revision"):
                # A reference exclusion requires a source-specific basis. The current
                # physical sides and edit workflow still need independent review.
                if not item.get("exclusion_basis") or item["exclusion_basis"] not in evidence:
                    raise ValueError("missing revision or exclusion record")
            if set(item["flows"]) != set(case["flows"]):
                raise ValueError("partial review")
            references = [item["basis"]]
            for flow in item["flows"].values():
                for side in flow["sides"].values():
                    references.append(side["basis"])
                    if side.get("kind") == "reducer":
                        references.append(side.get("transition"))
            if any(not ref or ref not in evidence for ref in references):
                raise ValueError("unsealed reference")
        results[token] = {flow: evaluate_flow(data, item["flows"][flow] if item else None)
                          for flow, data in case["flows"].items()}
    statuses = Counter(flow["status"] for case in results.values() for flow in case.values())
    complete = (len(current["cases"]) == 9 and set(results.get("A00", {})) == {"ordinary", "reviewed"}
                and statuses == {"accepted": 10} and not current["loops"] and not current.get("new_conflicts"))
    return {"cases": results, "statuses": dict(statuses), "all_sides_reviewed": complete,
            "run_seal": current["seal"]}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("run", "out"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--seal", required=True)
    parser.add_argument("--review", type=Path)
    parser.add_argument("--review-seal")
    comparison.add_inventory_options(parser)
    args = parser.parse_args(argv)
    if bool(args.review) != bool(args.review_seal):
        parser.error("review directory and independent receipt are both required")
    current = comparison.inspect(args.run, args.seal, comparison.read_inventory(args))
    decisions = evidence = None
    if args.review:
        audit.verify(args.review, args.review_seal)
        decisions = audit.load_json(args.review / "review.json")
        evidence = set(audit.inventory(args.review)) - {"review.json"}
    result = assess(current, decisions, evidence)
    result["review_seal"] = args.review_seal
    out = audit.fresh(args.out)
    audit.pair.dump(out / "sides.json", result)
    print("flow status", result["statuses"], "seal", audit.seal(out))
    return int(not result["all_sides_reviewed"])


if __name__ == "__main__":
    sys.exit(main())
