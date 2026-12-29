"""Pilot-only source/geometry controls. No geometric match grants a port or a tap."""

from __future__ import annotations

import math
import re

from first_sheet_source import one, require


def registration(source, native, tolerance):
    """Fit one positive uniform scale and translation. No rotation or local warping."""
    require(
        len(source) == len(native) >= 3 and math.isfinite(tolerance) and tolerance >= 0,
        "insufficient landmarks",
    )
    for point in [*source, *native]:
        require(len(point) == 2 and all(map(math.isfinite, point)), "bad landmark")

    def mean(points):
        return tuple(math.fsum(values) / len(points) for values in zip(*points))

    a, b = mean(source), mean(native)
    offsets = [(x - a[0], y - a[1]) for x, y in source]
    xx = math.fsum(x * x for x, y in offsets)
    yy = math.fsum(y * y for x, y in offsets)
    xy = math.fsum(x * y for x, y in offsets)
    require(xx * yy - xy * xy > (xx + yy) ** 2 * 1e-10, "degenerate landmarks")
    scale = math.fsum(x * (p - b[0]) + y * (q - b[1]) for (x, y), (p, q) in zip(offsets, native)) / (
        xx + yy
    )
    require(0 < scale < math.inf, "bad sheet scale")
    shift = [u - scale * v for u, v in zip(b, a)]
    worst = max(math.dist([scale * v + u for v, u in zip(p, shift)], q) for p, q in zip(source, native))
    require(worst <= tolerance, "landmark residual")
    return dict(scale=scale, shift=shift, max_error=worst)


def locate(frame, pt):
    require(len(pt) == 2 and all(map(math.isfinite, pt)), "bad location")
    return [(v - u) / frame["scale"] for v, u in zip(pt, frame["shift"])]


def align_branches(before, after, tolerance):
    """Reject either form of ambiguous station match. Leave unmatched points explicit."""
    require(0 <= tolerance < math.inf, "invalid station tolerance")
    same, lost = {}, []
    for point in [*before.values(), *after.values()]:
        require(len(point) == 2 and all(map(math.isfinite, point)), "nonfinite station")
    for k, p in before.items():
        candidates = [j for j, q in after.items() if math.dist(p, q) <= tolerance]
        if not candidates:
            lost.append(k)
            continue
        selected = one(candidates, "branch position is ambiguous")
        require(selected not in same.values(), "branch station already assigned")
        same[k] = selected
    return dict(same=same, lost=sorted(lost), added=sorted(set(after) - set(same.values())))


def face_contact(site, side, points, tolerance):
    """Points start at the endpoint under review. Record differences without snapping."""
    dim, sign = {"lower": (1, -1), "upper": (1, 1), "left": (0, -1), "right": (0, 1)}[side]
    require(0 <= tolerance < math.inf and len(points) >= 2, "invalid stroke")
    tip, other = points[:2]
    distance = math.dist(tip, other)
    require(0 < distance < math.inf, "degenerate pipe arm")
    neighbors = site["adjacent"]
    state = "absent" if not neighbors else "unique" if len(neighbors) == 1 else "competition"
    return dict(
        station_gap=math.dist(tip, site["station"]),
        lateral=abs(tip[1 - dim] - site["station"][1 - dim]),
        axis=abs(other[1 - dim] - tip[1 - dim]) <= tolerance,
        outward=(other[dim] - tip[dim]) * sign > 0,
        source=state,
        candidates=[
            dict(
                handle=e["handle"],
                near_gap=math.dist(e["near"], tip),
                far_gap=math.dist(e["far"], points[-1]),
            )
            for e in neighbors
        ],
    )


def stem_identity(source, actual, edit=None):
    """Reassociate per drawing using complete tags and original handles, never a reused OID."""
    expected = {v["id"]: v for v in source}
    tags = {v["tag"] for v in source}
    require(
        expected
        and len(tags) == len(expected) == len(source) == len(actual)
        and set(expected) == {r["id"] for r in actual},
        "different valve scope",
    )
    if edit:
        old, new = edit
        require(
            old in tags
            and new not in tags
            and re.fullmatch(r"(?:BV|GLV)\d{4,8}[A-Z]?", new)
            and re.sub("[A-Z]$", "", old) == re.sub("[A-Z]$", "", new),
            "invalid pilot edit",
        )
    used = set()
    for row in actual:
        v = expected[row["id"]]
        name = edit[1] if edit and v["tag"] == edit[0] else v["tag"]
        handles = {v["text"], *v["members"]}
        require(
            len(handles) == len(v["members"]) + 1
            and not used.intersection(handles)
            and row["source_text"] == v["text"]
            and sorted(row["source_members"]) == sorted(v["members"])
            and row["axis"] == v["axis"]
            and row["full_tag"] == name,
            "different source assignment",
        )
        used.update(handles)


def pipeline_site(point, vertices, tolerance):
    """Measure endpoint, internal vertex, interior or ambiguous overlap in source units."""
    require(len(vertices) >= 2 and 0 <= tolerance < math.inf, "missing line")
    hits = set()
    nearest = math.inf
    for i, (a, b) in enumerate(zip(vertices, vertices[1:])):
        length = math.dist(a, b)
        require(0 < length < math.inf, "invalid segment")
        fraction = sum((u - v) * (w - v) for u, v, w in zip(point, a, b)) / length**2
        frac = min(1.0, max(0.0, fraction))
        distance = math.dist(point, [v + (w - v) * frac for v, w in zip(a, b)])
        require(math.isfinite(distance), "invalid station")
        nearest = min(nearest, distance)
        if distance <= tolerance:
            if math.dist(point, a) <= tolerance:
                hits.add(("vertex", i))
            elif math.dist(point, b) <= tolerance:
                hits.add(("vertex", i + 1))
            else:
                hits.add(("interior", i))
    if len(hits) == 1:
        kind, i = next(iter(hits))
        if kind == "vertex" and i in (0, len(vertices) - 1):
            kind = "end"
    else:
        kind = "multiple" if hits else "apart"
    return dict(state=kind, gap=nearest, hits=sorted(hits))


def line_observations(ink):
    """Retain all local, parallel projections. Labels alone do not establish pipe ownership."""
    measurements = []
    for handle, label in ink.items():
        if label["type"] != "TEXT":
            continue
        hit = re.fullmatch(r"(\d{2,3})-[A-Z]{2,3}-\d{5,8}-[A-Z]\d(?:-[A-Z]\d{2})?", label["text"])
        if not hit:
            continue
        dim = int(abs(math.sin(math.radians(label["rotation"]))) > 0.9)
        candidates = []
        for key, edge in ink.items():
            if edge["type"] not in ("LINE", "LWPOLYLINE"):
                continue
            for j, (start, end) in enumerate(zip(edge["points"], edge["points"][1:])):
                span = abs(end[dim] - start[dim])
                if abs(start[1 - dim] - end[1 - dim]) > 0.01 or span < 2 * label["height"]:
                    continue
                lo, hi = sorted([start[dim], end[dim]])
                anchors = [pt for pt in (label["at"], label["align"]) if lo <= pt[dim] <= hi]
                if not anchors:
                    continue
                offset = min(abs(pt[1 - dim] - start[1 - dim]) for pt in anchors)
                if offset <= label["height"]:
                    candidates.append(
                        dict(handle=key, index=j, offset=offset, span=span, points=[start, end])
                    )
        measurements.append(
            dict(
                text=handle,
                at=label["at"],
                raw=label["text"],
                dn=int(hit[1]),
                axis="vertical" if dim else "horizontal",
                candidates=candidates,
                candidate=candidates[0]["handle"] if len(candidates) == 1 else None,
                classification="single_geometry"
                if len(candidates) == 1
                else "competition"
                if candidates
                else "absent",
                engineering="pending",
            )
        )
    return sorted(measurements, key=lambda r: (-r["at"][1], r["at"][0]))


def inlet_evidence(inlet, valves):
    """Distance to every facing valve. Keep the shoulder outside the independent nozzle count."""
    observed = []
    for valve in valves:
        side = valve["sides"].get("right")
        if not side:
            continue
        tip = side["station"]
        delta = [x - y for x, y in zip(inlet["center"], tip)]
        if delta[0] >= 0:
            observed.append(
                dict(valve=valve["id"], delta=delta, gap=math.hypot(*delta), neighbors=side["adjacent"])
            )
    return dict(
        shoulder=inlet,
        candidates=sorted(observed, key=lambda v: v["gap"]),
        state="unresolved",
        added=False,
    )
