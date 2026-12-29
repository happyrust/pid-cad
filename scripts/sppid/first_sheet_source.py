"""Freeze independent source observations for the pilot before reading any export.

Only the isolated DXF is accepted. All distances here describe the plotted pilot in
drawing units. They do not set production tolerances or establish connectivity.
The detailed report is private. A drawing with another convention needs review.
"""

from __future__ import annotations

import argparse
import itertools
import json
import math
import re
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path

from verify_split_exports import digest


@dataclass(frozen=True)
class Edge:
    handle: str
    a: tuple[float, float]
    b: tuple[float, float]
    kind: str

    @property
    def middle(self):
        return tuple((x + y) / 2 for x, y in zip(self.a, self.b))

    @property
    def length(self):
        return math.dist(self.a, self.b)

    def ends(self):
        return ((self.a, self.b), (self.b, self.a))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def one(rows, why):
    values = list(rows)
    require(len(values) == 1, why)
    return values[0]


def unique_assignment(cost):
    """Solve a small injective matching. None means the pair is inadmissible."""
    require(
        cost and len(cost) <= 12 and all(len(row) == len(cost[0]) for row in cost),
        "invalid matching scope",
    )
    require(
        len(cost[0]) <= 24
        and all(v is None or (math.isfinite(v) and v >= 0) for row in cost for v in row),
        "invalid matching cost",
    )

    @lru_cache(None)
    def choose(i, used):
        if i == len(cost):
            return 0.0, (), 1
        best, selected, count = math.inf, (), 0
        for j, value in enumerate(cost[i]):
            if value is None or used & (1 << j):
                continue
            rest, ids, n = choose(i + 1, used | (1 << j))
            if n == 0:
                continue
            total = value + rest
            if math.isclose(total, best, abs_tol=1e-7):
                count += n
            elif total < best:
                best, selected, count = total, (j,) + ids, n
        return best, selected, count

    _, indices, n = choose(0, 0)
    require(n == 1, "no unique complete matching")
    return indices


def contacts(edges, face, axis):
    """Keep close stubs, duplicates and offsets visible, even where nothing joins."""
    rows = []
    for e in edges:
        for near, far in e.ends():
            dx, dy = far[0] - near[0], far[1] - near[1]
            axial = dx * axis[0] + dy * axis[1]
            gap = math.dist(face, near)
            if axial > 0.15 and abs(dx * axis[1] - dy * axis[0]) <= 0.06 and gap <= 0.25:
                rows.append(
                    dict(
                        handle=e.handle,
                        kind=e.kind,
                        near=near,
                        far=far,
                        gap=gap,
                        length=e.length,
                        touches=gap <= 1e-5,
                    )
                )
    return sorted(rows, key=lambda r: (r["gap"], r["handle"]))


def extract(path):
    import ezdxf

    doc = ezdxf.readfile(path)
    texts, circles, edges, ink = [], [], [], {}
    for e in doc.modelspace():
        layer = doc.layers.get(e.dxf.layer)
        if layer.is_off() or layer.is_frozen() or not layer.dxf.plot or e.dxf.get("invisible", 0):
            continue
        h, kind = e.dxf.handle, e.dxftype()
        row = {"type": kind, "layer": e.dxf.layer}
        if kind in ("TEXT", "CIRCLE"):
            at = e.dxf.insert if kind == "TEXT" else e.dxf.center
            row["at"] = (at.x, at.y)
            if kind == "TEXT":
                aligned = e.dxf.align_point if e.dxf.hasattr("align_point") else at
                row.update(
                    text=e.dxf.text,
                    align=(aligned.x, aligned.y),
                    height=e.dxf.height,
                    rotation=e.dxf.rotation,
                )
                texts.append((h, row))
            else:
                row["radius"] = e.dxf.radius
                circles.append((h, row))
        elif kind in ("LINE", "LWPOLYLINE"):
            if kind == "LINE":
                if abs(e.dxf.start.z) > 1e-8 or abs(e.dxf.end.z) > 1e-8:
                    continue
                points = [(v.x, v.y) for v in (e.dxf.start, e.dxf.end)]
            else:
                if e.closed or e.has_arc or abs(e.dxf.elevation) > 1e-8 or e.dxf.extrusion.z != 1.0:
                    continue
                points = [(float(x), float(y)) for x, y in e.get_points("xy")]
            row["points"] = points
            edges.extend(Edge(h, a, b, kind) for a, b in zip(points, points[1:]) if a != b)
        else:
            continue
        require(h not in ink, "duplicate source handle")
        ink[h] = row
    return texts, circles, edges, ink


def face_matches(edge, center, dim, tol=0.035):
    a, b = edge.a, edge.b
    return (
        abs(a[dim] - b[dim]) <= tol
        and abs(edge.middle[1 - dim] - center[1 - dim]) <= tol
        and min(a[1 - dim], b[1 - dim]) < center[1 - dim] < max(a[1 - dim], b[1 - dim])
    )


def crossed(edges):
    """Require both diagonals of one rectangle and its two end faces."""
    diagonals = [
        e for e in edges if 1 < e.length < 7 and all(abs(x - y) > 0.4 for x, y in zip(e.a, e.b))
    ]
    for a, b in itertools.combinations(diagonals, 2):
        if a.handle == b.handle or math.dist(a.middle, b.middle) > 0.015:
            continue
        dx, dy = (abs(x - y) for x, y in zip(a.a, a.b))
        dim = int(dy > dx)
        if abs(max(dx, dy) - 2 * min(dx, dy)) > 0.04:
            continue
        if not all(
            any(math.dist(q, pt) < 0.015 for q in (b.a, b.b))
            for pt in ((a.a[0], a.b[1]), (a.b[0], a.a[1]))
        ):
            continue
        faces = [
            e
            for e in edges
            if face_matches(e, a.middle, dim)
            and abs(e.length - min(dx, dy)) < 0.025
            and abs(abs(e.middle[dim] - a.middle[dim]) - max(dx, dy) / 2) < 0.025
        ]
        if len(faces) == 2 and min(e.middle[dim] for e in faces) < a.middle[dim] < max(
            e.middle[dim] for e in faces
        ):
            yield a.middle, dim, [a.handle, b.handle], faces


def ball(circle, edges):
    """A small round mark alone does not identify a valve."""
    h, c = circle
    center, r = c["at"], c["radius"]
    if not 0.35 < r < 1.4:
        return None
    bodies = []
    for dim in (0, 1):
        faces = [
            e
            for e in edges
            if face_matches(e, center, dim)
            and 1.6 * r < e.length < 3 * r
            and 1.7 * r < abs(e.middle[dim] - center[dim]) < 3.6 * r
        ]
        bars, flanks = [], []
        for edge in faces:
            span = []
            for tip in (edge.a, edge.b):
                rays = [
                    f
                    for f in edges
                    for a, b in f.ends()
                    if math.dist(a, tip) < 0.035
                    and abs(math.dist(center, b) - r) < 0.04
                    and abs(a[0] - b[0]) > 0.2
                    and abs(a[1] - b[1]) > 0.2
                ]
                if len(rays) == 1:
                    span.append(rays[0])
            if len(span) == 2:
                bars.append(edge)
                flanks.extend(span)
        if (
            len(bars) == 2
            and len(set(flanks)) == 4
            and (bars[0].middle[dim] - center[dim]) * (bars[1].middle[dim] - center[dim]) < 0
        ):
            bodies.append((center, dim, [h] + [e.handle for e in flanks], bars))
    return one(bodies, "ambiguous ball body") if bodies else None


def observe_body(body, edges):
    center, dim, diagonal, bars = body
    sides = {}
    members = sorted(set(diagonal + [e.handle for e in bars]))
    for face in bars:
        sign = 1 if face.middle[dim] > center[dim] else -1
        side = (("left", "right"), ("lower", "upper"))[dim][sign > 0]
        axis = (0, sign) if dim else (sign, 0)
        extra = [
            e
            for e in edges
            if face_matches(e, center, dim)
            and abs(e.length - face.length) < 0.04
            and 0.05 < (e.middle[dim] - face.middle[dim]) * sign < 0.4 * face.length
        ]
        require(len(extra) <= 1, "multiple outside faces")
        outer = extra[0] if extra else face
        adjacent = contacts([e for e in edges if e.handle not in members], outer.middle, axis)
        sides[side] = dict(
            face=face.handle,
            face_point=face.middle,
            station=outer.middle,
            extra=outer.handle if extra else None,
            adjacent=adjacent,
        )
    require(len(sides) == 2, "ambiguous body axis")
    return dict(center=center, axis="vertical" if dim else "horizontal", members=members, sides=sides)


def pair_bodies(texts, bodies, prefix, edges):
    labels = sorted(
        [(h, t) for h, t in texts if re.fullmatch(prefix + r"\d{4,8}[A-Z]?", t["text"])],
        key=lambda row: (-row[1]["at"][1], row[1]["at"][0]),
    )
    require(len({t["text"] for _, t in labels}) == len(labels), "duplicate valve text")
    costs = []
    for _, t in labels:
        # Capture leader candidates with the same local writing height, without
        # substituting a neighbouring tag when a body is missing.
        row = []
        for center, *_ in bodies:
            d = min(math.dist(center, point) for point in (t["at"], t["align"]))
            row.append(d if d <= t["height"] * 5 else None)
        costs.append(row)
    assignment = unique_assignment(costs)
    result = []
    for (h, t), j, costs_for_label in zip(labels, assignment, costs):
        row = observe_body(bodies[j], edges)
        row.update(
            text=h,
            tag=t["text"],
            family=prefix,
            distance=costs_for_label[j],
            candidates=sum(d is not None for d in costs_for_label),
        )
        result.append(row)
    return result


def bubbles(texts, circles):
    seen, result = set(), []
    for h, c in circles:
        center, r = c["at"], c["radius"]
        if r < 2.0:
            continue
        local = [(k, t) for k, t in texts if math.dist(t["at"], center) < r * 1.5]
        local.sort(key=lambda z: -z[1]["at"][1])
        require(
            len(local) == 2
            and local[0][1]["at"][1] > center[1] > local[1][1]["at"][1]
            and all(k not in seen for k, _ in local),
            "ambiguous two-row bubble",
        )
        seen.update(k for k, _ in local)
        raw = [t["text"] for _, t in local]
        result.append(
            dict(
                circle=h,
                center=center,
                radius=r,
                tag="-".join(raw),
                raw=raw,
                labels=[k for k, _ in local],
            )
        )
    return sorted(result, key=lambda x: (-x["center"][1], x["center"][0]))


def schedule(texts, description):
    ref, desc = one(
        ((k, t) for k, t in texts if t["text"].strip().endswith(description)), "schedule description"
    )
    at, size = desc["at"], desc["height"]
    key, row = one(
        (
            (h, t)
            for h, t in texts
            if abs(t["at"][0] - at[0]) < 3 * size and 0.6 * size < t["at"][1] - at[1] < 2.5 * size
        ),
        "schedule text",
    )
    paper, other = one(
        ((h, t) for h, t in texts if t["text"] == row["text"] and h != key), "drawing occurrence"
    )
    return dict(description=ref, table=key, drawing=paper, tag=row["text"].strip(), at=other["at"])


def nozzle_chains(wall, outward, height, lines):
    y = wall.middle[1]
    lo, hi = sorted([wall.a[0], wall.b[0]])
    result = []
    for neck in lines:
        for root, tip in neck.ends():
            if not (
                lo < root[0] < hi
                and abs(root[1] - y) < 0.01
                and abs(root[0] - tip[0]) < 0.01
                and 0.1 < outward * (tip[1] - y) < height
            ):
                continue
            bars = [bar for bar in lines if face_matches(bar, tip, 1, 0.01) and bar.length < height]
            inner = [e for e in bars if math.dist(e.middle, tip) < 0.01]
            if len(inner) != 1:
                continue
            outer = [
                e
                for e in bars
                if abs(e.length - inner[0].length) < 0.01
                and 0.01 < outward * (e.middle[1] - tip[1]) < e.length
            ]
            if len(outer) != 1:
                continue
            hits = [q for q in contacts(lines, outer[0].middle, (0, outward)) if q["gap"] < 0.01]
            result.append(
                dict(
                    wall=wall.handle,
                    direction=outward,
                    root=root,
                    neck=neck.handle,
                    flanges=[inner[0].handle, outer[0].handle],
                    station=outer[0].middle,
                    outgoing=hits,
                    unique=len(hits) == 1,
                )
            )
    return result


def equipment(texts, lines):
    item = schedule(texts, "收球筒")
    x, y = item["at"]
    horizontals = [
        e
        for e in lines
        if e.kind == "LINE"
        and abs(e.a[1] - e.b[1]) < 0.01
        and min(e.a[0], e.b[0]) < x < max(e.a[0], e.b[0])
    ]
    pairs = [
        (a, b)
        for a, b in itertools.permutations(horizontals, 2)
        if a.a[1] < y < b.a[1]
        and 2 < a.length / (b.a[1] - a.a[1]) < 9
        and abs(a.middle[0] - b.middle[0]) < 0.01
        and abs(a.length - b.length) < 0.01
    ]

    def vertical(x0):
        return [
            e
            for e in lines
            if abs(e.a[0] - x0) < 0.01
            and abs(e.b[0] - x0) < 0.01
            and min(e.a[1], e.b[1]) < y < max(e.a[1], e.b[1])
        ]

    lower, upper = one(
        ((a, b) for a, b in pairs if vertical(min(a.a[0], a.b[0])) and vertical(max(a.a[0], a.b[0]))),
        "barrel walls",
    )
    left, right = sorted((lower.a[0], lower.b[0]))
    height = upper.middle[1] - lower.middle[1]
    divider = one(vertical(left), "barrel divider")
    lid = one(vertical(right), "barrel lid")
    adjacent = [
        e
        for e in lines
        if left - 2 * height < e.middle[0] < left - 0.1
        and abs(e.a[0] - e.b[0]) < 0.01
        and 0.25 * height < e.length < height
        and min(e.a[1], e.b[1]) < y < max(e.a[1], e.b[1])
    ]

    def line_between(a, b):
        return [
            e
            for e in lines
            if any(math.dist(u, a) < 0.01 and math.dist(v, b) < 0.01 for u, v in e.ends())
        ]

    transitions = []
    for bar in adjacent:
        a, b = sorted((bar.a, bar.b), key=lambda z: z[1])
        sl = line_between(a, (left, lower.middle[1])) + line_between(b, (left, upper.middle[1]))
        if len(sl) == 2:
            transitions.append((bar, sl))
    inlet, slopes = one(transitions, "inlet shoulder")
    cap = one(
        (
            e
            for e in lines
            if right + 0.1 < e.middle[0] < right + 0.4 * height
            and abs(e.a[0] - e.b[0]) < 0.01
            and abs(e.length - lid.length) < 0.01
            and abs(e.middle[1] - lid.middle[1]) < 0.01
        ),
        "outer lid",
    )
    rims = [e for a in (lid.a, lid.b) for b in (cap.a, cap.b) for e in line_between(a, b)]
    require(len(rims) == 2, "lid outline")
    nozzles = nozzle_chains(lower, -1, height, lines) + nozzle_chains(upper, 1, height, lines)
    item.update(
        outline=[e.handle for e in [lower, upper, lid, cap, divider, inlet, *slopes, *rims]],
        nozzles=sorted(nozzles, key=lambda n: n["root"][0]),
        inlet=dict(
            edge=inlet.handle,
            center=inlet.middle,
            adjacent=contacts(lines, inlet.middle, (-1, 0)),
            engineering="pending",
        ),
    )
    return item


def branches(texts, lines, crosses, instruments):
    tee = schedule(texts, "清管三通")
    at = tee["at"]
    local = [
        e for e in lines if math.dist(e.middle, at) < 14 and 0.8 < e.length < 2.7 and e.kind == "LINE"
    ]
    # A closed stepped outline is independently supported by a schedule entry
    # and three axial stubs. Do not count a bare three-way junction as a part.
    candidates = []
    for cap in local:
        x, y = cap.middle
        w = cap.length
        if abs(cap.a[1] - cap.b[1]) > 0.01 or y <= at[1]:
            continue
        anchors = [(x, y), (x - 1.5 * w, y - 1.5 * w), (x + 1.5 * w, y - 1.5 * w)]
        stubs = [
            [q for q in contacts(lines, pt, axis) if q["length"] > 2 * w and q["gap"] < 0.1 * w]
            for pt, axis in zip(anchors, [(0, 1), (-1, 0), (1, 0)])
        ]
        outline = [
            e
            for e in local
            if all(abs(a - x) < 1.6 * w and y - 2.1 * w < b < y + 0.1 * w for a, b in [e.a, e.b])
        ]
        if (
            all(len(s) == 1 for s in stubs)
            and len(outline) == 10
            and len({s[0]["handle"] for s in stubs}) == 3
        ):
            candidates.append(([s[0] for s in stubs], [e.handle for e in outline]))
    tee["arms"], tee["outline"] = one(candidates, "cleaning tee evidence")
    pg = one((b for b in instruments if b["raw"][0] == "PG"), "pressure indicator")
    foot = (pg["center"][0], pg["center"][1] - pg["radius"])
    bodies = [
        observe_body(b, lines)
        for b in crosses
        if b[1] == 1 and abs(b[0][0] - foot[0]) < 0.05 and 0.1 < foot[1] - b[0][1] < 5
    ]
    root = one(bodies, "gauge root shape")
    sides = root["sides"]
    for edge in sides.values():
        require(len(edge["adjacent"]) == 1 and edge["adjacent"][0]["gap"] < 0.06, "gauge root arms")
    require(math.dist(sides["upper"]["adjacent"][0]["far"], foot) < 0.06, "unrelated gauge stem")
    root["gauge"] = pg["circle"]
    return tee, root


def freeze(path):
    before = digest(path)
    texts, marks, edges, ink = extract(path)
    lines = [e for e in edges if len(ink[e.handle]["points"]) == 2]
    crosses = list(crossed(lines))
    round_bodies = [body for c in marks if (body := ball(c, edges))]
    valves = pair_bodies(texts, round_bodies, "BV", edges) + pair_bodies(texts, crosses, "GLV", edges)
    require(len(valves) == 12 and len(round_bodies) == 8, "different pilot population")
    consumed = [h for v in valves for h in [v["text"], *v["members"]]]
    require(len(set(consumed)) == len(consumed), "overlapping source evidence")
    for n, v in enumerate(valves, 1):
        v["id"] = f"V{n:02d}"
    instruments = bubbles(texts, marks)
    receiver = equipment(texts, lines)
    tee, root = branches(texts, lines, crosses, instruments)
    require(not set(root["members"]).intersection(consumed), "borrowed root valve")
    require(before == digest(path), "source changed")
    return dict(
        schema="pilot-source-1",
        dxf=before,
        ink=ink,
        valves=valves,
        bubbles=instruments,
        receiver=receiver,
        tee=tee,
        root=root,
        engineering_approved=False,
    )


def save_new(path, data):
    with path.open("x", encoding="utf-8", newline="\n") as dst:
        json.dump(data, dst, ensure_ascii=False, sort_keys=True, allow_nan=False, indent=2)
        dst.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dxf", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    data = freeze(args.dxf)
    save_new(args.output, data)
    print(
        "valves",
        len(data["valves"]),
        "sides",
        sum(len(v["sides"]) for v in data["valves"]),
        "bubbles",
        len(data["bubbles"]),
        "nozzle observations",
        len(data["receiver"]["nozzles"]),
    )


if __name__ == "__main__":
    main()
