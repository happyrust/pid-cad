"""Compare first-sheet nozzle evidence, equipment and network branches independently."""

from __future__ import annotations

import math
from collections import defaultdict

from first_sheet_source import one, require


def assignment(expected, observed, tolerance):
    """One and only one measured point per site, with no point used twice."""
    require(len(expected) == len(observed) and 0 <= tolerance < math.inf, "different site scope")
    used = [
        one(
            (j for j, p in enumerate(observed) if math.dist(pt, p) <= tolerance),
            "absent or ambiguous position",
        )
        for pt in expected
    ]
    require(len(set(used)) == len(expected), "borrowed the same position")
    return used


def unique_arms(edges):
    if len(edges) != 3 or len({e[0] for e in edges}) != 3:
        return False
    directions = []
    for _, p, q in edges:
        length = math.dist(p, q)
        if not math.isfinite(length) or length < 1e-9:
            return False
        ray = ((q[0] - p[0]) / length, (q[1] - p[1]) / length)
        if any(sum(a * b for a, b in zip(ray, v)) > 0.9999 for v in directions):
            return False
        directions.append(ray)
    return True


def nozzle_review(nozzles, receiver, expected):
    problems = []
    if len(nozzles) != expected:
        problems.append("count")
    if any(n["host"] != receiver or not receiver for n in nozzles):
        problems.append("host")
    links = [p for n in nozzles for p in n["ports"]]
    if (
        any(len(n["ports"]) != 1 for n in nozzles)
        or any(p["role"] not in ("End1", "End2") for p in links)
        or len({p["port"] for p in links}) != len(links)
    ):
        problems.append("port")
    if len({p.get("segment") for p in links}) != len(links):
        problems.append("shared_segment")
    return problems


def check_neck_sources(sites, candidates):
    require(
        len(sites) == len(candidates)
        and len({n["neck"] for n in sites}) == len(sites)
        and len({n["neck_handle"] for n in candidates}) == len(candidates),
        "duplicate or missing neck",
    )
    by = {n["neck_handle"]: n for n in candidates}
    checks = []
    for s in sites:
        c = by.get(int(s["neck"], 16))
        checks.append(
            bool(
                c
                and s["unique"]
                and len(s["outgoing"]) == 1
                and c["wall_handle"] == int(s["wall"], 16)
                and c["flange_handles"] == [int(h, 16) for h in s["flanges"]]
                and c["outward_candidates"] == 1
                and c["outward_handle"] == int(s["outgoing"][0]["handle"], 16)
                and math.dist(s["root"], c["root"]) < 1e-6
                and math.dist(s["station"], c["pipe_side"]) < 1e-6
            )
        )
    return checks


def inspect(source, report, snapshot, coverage, xml):
    """Record observations separately from any engineering approval."""
    source_equipment = source["receiver"]
    nozzles = report["nozzles"]
    sites = source_equipment["nozzles"]
    expected = len(sites) if report["reviewed"] else 0
    vessel = one(report["equipment"], "receiver not unique")["uid"] if expected else None
    if not expected:
        require(not report["equipment"], "unreviewed receiver")
    problems = nozzle_review(nozzles, vessel, expected)
    review = coverage.get("receiver_review")
    checks = None
    if review:
        require(expected and review["inlet_requires_review"], "changed inlet status")
        checks = check_neck_sources(sites, review["candidates"])
    by_model = defaultdict(list)
    for oid, attrs in snapshot["attrs"].items():
        by_model[attrs["model"]].append(oid)

    def pipe(uid):
        return snapshot["lines"][one(by_model[uid], "ambiguous connector graphic")]

    def arm(uid, side):
        pts = pipe(uid)
        require(side in ("1", "2") and len(pts) >= 2, "invalid connector")
        sequence = pts if side == "1" else pts[::-1]
        return uid, sequence[0], sequence[1]

    network = []
    for b in report["branches"]:
        arms = [arm(uid, side) for uid, side, line in b["ends"]]
        network.append(
            dict(
                point=b["uid"],
                arms=arms,
                distinct=unique_arms(arms),
                max_gap_m=max((math.dist(a[1], c[1]) for a in arms for c in arms), default=0.0),
            )
        )
    links = []
    for item in report["specialty"]:
        ports = item["ports"]
        arms = [arm(p["segment"], p["role"][-1]) for p in ports if p["role"] in ("End1", "End2")]
        links.append(
            dict(
                graphic=item["graphic"],
                class_name=xml["kinds"][item["uid"]],
                kind="tee"
                if "cleaning tee" in item["placement"]["symbol"].lower()
                else "root_candidate",
                tag=item["tag"],
                arms=arms,
                distinct=unique_arms(arms),
            )
        )
    observations = []
    for nozzle in nozzles:
        for port in nozzle["ports"]:
            if port["role"] in ("End1", "End2"):
                uid, tip, other = arm(port["segment"], port["role"][-1])
                observations.append(
                    dict(
                        oid=nozzle["graphic"],
                        position=nozzle["placement"]["at"],
                        pipe=uid,
                        tip=tip,
                        next_point=other,
                        port=port["port_number"],
                    )
                )
    return dict(
        host=vessel,
        checks=checks,
        issues=problems,
        contacts=observations,
        network=network,
        parts=links,
        inlet="pending",
        engineering_approved=False,
    )
