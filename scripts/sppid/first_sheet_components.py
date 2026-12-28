"""Offline first-sheet checks for #243 and #244. No inference from drawing order."""

from __future__ import annotations

import math
import re
from collections import Counter

from first_sheet_equipment import assignment
from first_sheet_source import one, require
from first_sheet_trace import locate, pipeline_site

EPS = 0.001


def line_key(name):
    """The candidate renders the leading size as '100 mm-' instead of '100-'."""
    if not name:
        return None
    parsed = re.fullmatch(r"(\d{2,3})(?: mm)?(-[A-Z]{2,3}-\d{5,8}-[A-Z]\d(?:-[A-Z]\d{2})?)", name)
    return parsed[1] + parsed[2] if parsed else None


def identify_root(parts, frame, point):
    return one(
        (
            p
            for p in parts
            if "generic body" in p["placement"]["symbol"].lower()
            and math.dist(point, locate(frame, p["placement"]["at"])) <= EPS
        ),
        "missing or ambiguous gauge root",
    )


def pipe_arm(snapshot, link, frame):
    require(link["role"] in {"End1", "End2"}, "missing component endpoint")
    p = snapshot["lines"][link["segment_oid"]]
    require(len(p) >= 2 and math.dist(p[0], p[-1]) > 0, "degenerate component path")
    return [locate(frame, x) for x in (p if link["role"] == "End1" else p[::-1])]


def match_nozzles(sites, nozzles, vessel, snapshot, frame):
    """Use the actual pipe tips, not a symbol's offset insertion point."""
    measured = []
    for nozzle in nozzles:
        port = one(nozzle["ports"], "ambiguous nozzle port")
        measured.append(pipe_arm(snapshot, port, frame))
    pairing = assignment([s["station"] for s in sites], [p[0] for p in measured], EPS)
    result = []
    for index, (site, num) in enumerate(zip(sites, pairing), 1):
        obj = nozzles[num]
        link = obj["ports"][0]
        actual = measured[num]
        source = one(site["outgoing"], "ambiguous source neck")
        transform = obj["placement"]["transform"]
        sign = site["direction"]
        result.append(
            dict(
                id=index,
                source=site,
                oid=obj["graphic"],
                model=obj["uid"],
                host=obj["host"],
                host_confirmed=bool(vessel) and obj["host"] == vessel,
                path=actual,
                port=link,
                anchor=locate(frame, obj["placement"]["at"]),
                direction=abs(transform[0]) <= 1e-8
                and sign * transform[1] > 0
                and (actual[1][1] - actual[0][1]) * sign > 0
                and abs(actual[1][0] - actual[0][0]) <= EPS,
                tip_gap=math.dist(site["station"], actual[0]),
                far_gap=math.dist(source["far"], actual[-1]),
                engineering="pending",
            )
        )
    return result


def source_meetings(point, ink):
    """Report every source edge at a station. Multiple coincident ends stay ambiguous."""
    hits = []
    for key, s in ink.items():
        if "points" not in s:
            continue
        hit = pipeline_site(point, s["points"], EPS)
        if hit["state"] != "apart":
            hits.append(dict(handle=key, **hit))
    counts = Counter(x["state"] for x in hits)
    a, b = counts["interior"], counts["end"]
    if counts["multiple"] or counts["vertex"] or b > 1:
        state = "competing"
    elif a == 1 and b == 1:
        state = "end_on_interior"
    elif a > 1 and not b:
        state = "interior_crossing"
    else:
        state = "unresolved"
    return dict(classification=state, end=b, interior=a, observations=hits)


def trace_component(sites, item, snapshot, frame):
    """A real fitting, a network point and a mere three-line crossing are different observations."""
    ports = item["ports"]
    require(
        len(ports) == len({p["port"] for p in ports}) == len({p["segment"] for p in ports}),
        "reused specialty endpoint",
    )
    details = []
    matched = set()
    for link in ports:
        path = pipe_arm(snapshot, link, frame)
        candidates = [s for s in sites if math.dist(path[0], s["near"]) <= EPS]
        hit = None
        if len(candidates) == 1:
            hit = candidates[0]
            require(hit["handle"] not in matched, "two model endpoints reuse a stroke")
            matched.add(hit["handle"])
        details.append(
            dict(
                link=link,
                path=path,
                match=hit,
                competitors=len(candidates),
                far_gap=math.dist(hit["far"], path[-1]) if hit else None,
            )
        )
    return dict(
        oid=item["graphic"],
        model=item["uid"],
        sites=sites,
        recorded=len(ports),
        details=details,
        matches=len(matched),
        engineering="pending",
    )


def observe(source, report, snapshot, aligned):
    frame = aligned["frame"]
    valve_sites = source["receiver"]["nozzles"]
    root = identify_root(report["specialty"], frame, source["root"]["center"])
    tee = one(
        (part for part in report["specialty"] if "cleaning tee" in part["placement"]["symbol"].lower()),
        "missing cleaning tee",
    )
    root_sites = [
        one(s["adjacent"], "unresolved source root") for s in source["root"]["sides"].values()
    ]
    t = trace_component(source["tee"]["arms"], tee, snapshot, frame)
    r = trace_component(root_sites, root, snapshot, frame)
    if report["reviewed"]:
        vessel = one(report["equipment"], "missing receiver")
        nozzles = match_nozzles(valve_sites, report["nozzles"], vessel["uid"], snapshot, frame)
    else:
        require(not report["equipment"] and not report["nozzles"], "unexpected vessel")
        nozzles = []
    meetings = [
        dict(point=b["key"], **source_meetings(b["at"], source["ink"])) for b in aligned["branches"]
    ]
    return dict(tee=t, root=r, nozzles=nozzles, network=meetings, engineering_approved=False)
