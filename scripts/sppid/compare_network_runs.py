"""Compare #264 evidence across builds without promoting an unresolved case to approved."""
from collections import defaultdict
from pathlib import Path
import argparse
import math
import sys

import phase1_network_audit as audit

pair = audit.pair


def physical_sides(target):
    """Return pipe-end properties by physical side, independently of UID and vertex order."""
    if target.get("state") != "recorded":
        return {"state": target.get("state", "missing")}
    valve = target["review"]
    symbols = [g for g in target["geometry"] if g[2] == "SYMBOL" and g[1] in valve["graphic_oids"]]
    if len(symbols) != 1:
        raise ValueError("valve geometry is not unique")
    sym = symbols[0]
    center, axis = sym[3], sym[4][:2]
    if len(axis) != 2 or not all(math.isfinite(v) for v in axis) or math.hypot(*axis) < 1e-9:
        raise ValueError("unknown valve direction")
    vertical = abs(axis[1]) > abs(axis[0])
    result = {"model": valve["model"], "diameter": valve["diameter"], "issues": sorted(valve["issues"]),
              "axis": "vertical" if vertical else "horizontal", "ports": []}
    lines = [g for g in target["geometry"] if g[2] in ("LINE", "POLY")]
    for b in valve["bindings"]:
        candidates = [g for g in lines if g[1] == b.get("graphic_oid")]
        if len(candidates) != 1:
            raise ValueError("unmapped pipe graphic")
        line = candidates[0]
        vertices = line[3:5] if line[2] == "LINE" else line[3]
        if len(vertices) < 2 or b["pipe_end"] not in ("1", "2"):
            raise ValueError("missing terminal")
        contact = vertices[0 if b["pipe_end"] == "1" else -1]
        delta = contact[1] - center[1] if vertical else contact[0] - center[0]
        if not math.isfinite(delta) or abs(delta) < 1e-9:
            raise ValueError("ambiguous physical side")
        side = ("upper" if delta > 0 else "lower") if vertical else ("right" if delta > 0 else "left")
        if any(port["side"] == side for port in result["ports"]):
            raise ValueError("more than one valve port on the same side")
        other = b.get("other_end") or {}
        result["ports"].append({"side": side, "port_number": b.get("port_number"),
                                "line": b["line"], "port_dn": b["diameter"],
                                "pipe_dn": b["segment_diameter"], "check": b["size_check"],
                                "opposite": other.get("owner_class") or other.get("class")})
    result["ports"].sort(key=lambda r: (r["side"], pair.compact(r)))
    return result


def read_case(folder, sample, stem, role):
    """Rebuild the connector-to-graphic mapping from this export's Data XML only."""
    base = folder / ("rep%d" % sample["round"]) / stem / sample["flow"] / sample["format"]
    bundle = (base / "direct" if role == "direct" else
              base / ("edit-%02d" % sample["edit"]["index"]) / "bundle")
    data = pair.data_xml(bundle / "out" / (stem + "_Data.xml"))
    ids = defaultdict(list)
    for oid, owner, _ in data["links"].values():
        ids[owner].append(oid)
    target = sample[role]["target"]
    if target["state"] == "recorded":
        for binding in target["review"]["bindings"]:
            oids = ids[binding["connector"]]
            if len(oids) != 1:
                raise ValueError("ambiguous connector representation")
            binding["graphic_oid"] = oids[0]
            port = pair.name_row(data, binding["port"])["name"]
            binding["port_number"] = port if port.isdecimal() else None
    return physical_sides(target)


def summarize_routes(folder, case):
    stem = audit.safe_token(case["identity"]["stem"])
    flows = case["identity"]["flows"]
    if sorted(flows) != (["ordinary", "reviewed"] if stem == "A00" else ["ordinary"]):
        raise ValueError("missing or invalid workflow")
    routes = {}
    for trial in case["samples"]:
        key = trial["round"], trial["format"], trial["flow"]
        if key in routes:
            raise ValueError("duplicated trial")
        routes[key] = {"status": trial["status"], "baseline_changes": trial.get("baseline_changes"),
                       "guard": trial.get("control_error"), "direct": read_case(folder, trial, stem, "direct")}
        if "edited" in trial:
            routes[key]["edited"] = read_case(folder, trial, stem, "edited")
        elif trial["status"] == "single_edit":
            raise ValueError("missing edit")
    expected = {(n, f, flow) for n in (1, 2) for f in ("dwg", "dxf") for flow in case["identity"]["flows"]}
    if not expected or set(routes) != expected:
        raise ValueError("incomplete route set")
    by_flow = {}
    for flow in sorted(case["identity"]["flows"]):
        variants = [r for (_, _, k), r in routes.items() if k == flow]
        if any(r != variants[0] for r in variants):
            raise ValueError("physical-side disagreement between runs or formats")
        by_flow[flow] = variants[0]
    return by_flow


def loops_in(batch):
    output = {}
    for fmt in ("dwg", "dxf"):
        root = batch / ("full-" + fmt) / "out"
        files = sorted(root.glob("*_Data.xml"))
        if not files:
            raise ValueError("empty corpus")
        bound = audit.load_json(batch / ("receipt-" + fmt + ".json"))["bindings"]
        if {file.name for file in files} != {stem + "_Data.xml" for stem in bound}:
            raise ValueError("incomplete corpus")
        entries = {}
        for file in files:
            data = pair.data_xml(file)
            for issue in audit.co_ref_deltas(data):
                if issue["kind"] == "PIDPipingConnector":
                    entries.setdefault(file.name, []).append(issue)
        output[fmt] = entries
    if output["dwg"] != output["dxf"]:
        raise ValueError("self-reference sets differ by format")
    return output["dwg"]


def case_identity(item, manifest):
    if item["stem"] == "A00" and "first_source" in manifest:
        return dict(item, first_source=manifest["first_source"])
    return item


def inspect(folder, trusted):
    audit.verify(folder, trusted)
    cases = audit.private_inputs(folder / "cases.json")
    a = audit.load_json(folder / "sourceA" / "cases.json")
    b = audit.load_json(folder / "sourceB" / "cases.json")
    audit.stable_scope(a, b)
    inputs = {}
    for sheet, row in a["sources"].items():
        inputs[sheet] = {k: row[k] for k in ("source", "dwg", "dxf")}
    if len(inputs) != 93 or inputs.keys() != b["sources"].keys():
        raise ValueError("changed process sheet selection")
    for sheet, row in b["sources"].items():
        if any(row[k] != value for k, value in inputs[sheet].items()):
            raise ValueError("mismatched sheet inputs")
    result = {}
    for item in cases["samples"]:
        token = audit.safe_token(item["token"])
        obj = audit.load_json(folder / "result" / (token + ".json"))
        if token in result or obj["identity"] != item:
            raise ValueError("ambiguous case mapping")
        identity = case_identity(item, cases)
        result[token] = {"identity": identity, "flows": summarize_routes(folder, obj)}
    if len(result) != 9 or "A00" not in result or sum(bool(x["identity"].get("priority")) for x in result.values()) != 1:
        raise ValueError("expected eight candidates and a separate first drawing")
    return {"cases": result, "inputs": inputs, "loops": loops_in(folder), "programs": cases["programs"],
            "resources": cases["resources"], "seal": trusted,
            "baseline_seal": cases.get("baseline_seal"),
            "new_conflicts": a.get("new_conflicts", [])}


def local_signature(valve):
    """Adjacent split points may change the far end without losing a valve port."""
    return {**valve, "ports": [{key: value for key, value in p.items()
                                if key not in {"opposite", "port_number"}}
                               for p in valve.get("ports", [])]}


def compare(old, new):
    if (old["resources"] != new["resources"] or old["cases"].keys() != new["cases"].keys()
            or old.get("inputs") != new.get("inputs")):
        raise ValueError("incomparable runs")
    if new.get("baseline_seal") and new["baseline_seal"] != old.get("seal"):
        raise ValueError("wrong fixed baseline")
    changed, blocked, drift, lost, peer, numbers, incomplete = [], [], [], [], [], [], []
    for token, item in new["cases"].items():
        before = old["cases"][token]
        if item["identity"] != before["identity"] or before["flows"].keys() != item["flows"].keys():
            raise ValueError("case or input version changed")
        for flow, record in item["flows"].items():
            key = [token, flow]
            if before["flows"][flow] != record:
                changed.append(key)
            if record["status"] != "single_edit":
                blocked.append(key)
                continue
            direct, edited = record["direct"], record["edited"]
            for valve in (direct, edited):
                if (valve.get("state") or valve.get("issues") or len(valve.get("ports", [])) != 2
                        or len({end.get("port_number") for end in valve["ports"] if end.get("port_number")}) != 2
                        or any(not end.get("line") or end.get("check") != "equivalent"
                               for end in valve.get("ports", []))):
                    if key not in incomplete:
                        incomplete.append(key)
            if local_signature(direct) != local_signature(edited):
                drift.append(key)
            if len(direct.get("ports", [])) > len(edited.get("ports", [])):
                lost.append(key)
            left = {p["side"]: p for p in direct.get("ports", [])}
            right = {p["side"]: p for p in edited.get("ports", [])}
            for side in sorted(left.keys() & right.keys()):
                if left[side].get("opposite") != right[side].get("opposite"):
                    peer.append([*key, side])
                if left[side].get("port_number") != right[side].get("port_number"):
                    numbers.append([*key, side])
    return {"changed_from_prior": changed, "blocked": blocked, "route_drift": drift, "lost_endpoint": lost,
            "old_loops": sum(map(len, old["loops"].values())),
            "new_loops": sum(map(len, new["loops"].values())), "affected_drawings": len(new["loops"]),
            "peer_changes": peer, "port_number_changes": numbers, "unresolved": incomplete,
            "new_conflicts": len(new.get("new_conflicts", [])), "engineering_approved": False}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for flag in ("old", "new", "out"):
        p.add_argument("--" + flag, type=Path, required=True)
    for flag in ("old-seal", "new-seal"):
        p.add_argument("--" + flag, required=True)
    args = p.parse_args()
    old, new = inspect(args.old, args.old_seal), inspect(args.new, args.new_seal)
    result = compare(old, new)
    out = audit.fresh(args.out)
    pair.dump(out / "comparison.json", {"before": old, "after": new, "result": result})
    print("affected drawings", result["affected_drawings"], "self references", result["new_loops"],
          "blocked workflows", len(result["blocked"]), "different endpoints", len(result["route_drift"]),
          "seal", audit.seal(out))
    return int(any(result[k] for k in ("new_loops", "blocked", "route_drift", "peer_changes",
                                       "port_number_changes", "unresolved", "new_conflicts")))


if __name__ == "__main__":
    sys.exit(main())
