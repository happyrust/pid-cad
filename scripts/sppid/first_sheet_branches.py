"""Measure changes to the three individual arms at each matched pilot branch."""

from __future__ import annotations

import math

from first_sheet_source import require

EPS = 0.001  # drawing units, same frame and tolerance as the physical-side check


def branch_fields(ends, xml):
    fields = {}
    for segment, end, _ in ends:
        require(segment not in fields and end in ("1", "2"), "reused or unidentified branch arm")
        parents = [b for rel, a, b in xml["edges"] if rel == "PipingConnectors" and a == segment]
        require(len(parents) <= 1, "ambiguous branch pipeline")
        line = None
        if parents:
            parent = parents[0]
            require(xml["kinds"][parent] == "PIDPipeline", "wrong line class")
            line = xml["records"][parent]["fields"].get("IObject", {}).get("Name")
            require(line, "unnamed branch pipeline")
        require(xml["kinds"][segment] == "PIDPipingConnector", "wrong arm class")
        dn = xml["records"][segment]["fields"].get("IPipeCrossSectionItem", {}).get("NominalDiameter")
        fields[segment] = dict(dn=dn, line=line, role="End" + end)
    return fields


def arm_table(branch, props):
    """Identify by outgoing ray at the station. Local IDs and list order may change."""
    require(
        branch["distinct"] and branch["coincident"] and len(branch["arms"]) == 3,
        "unresolved branch geometry",
    )
    result = {}
    for uid, start, other in branch["arms"]:
        dx, dy = (b - a for a, b in zip(start, other))
        if abs(dx) <= EPS and abs(dy) > EPS:
            side = "up" if dy > 0 else "down"
        elif abs(dy) <= EPS and abs(dx) > EPS:
            side = "right" if dx > 0 else "left"
        else:
            raise ValueError("unresolved pilot direction")
        require(side not in result and uid in props, "ambiguous branch arm")
        result[side] = dict(segment=uid, tip=start, next_vertex=other, **props[uid])
    require(
        len({r["segment"] for r in result.values()}) == len(props) == 3, "incomplete branch assignment"
    )
    return result


def inventory(audit, alignment, xml):
    raw = {row["uid"]: row["ends"] for row in audit["branches"]}
    result = {b["key"]: arm_table(b, branch_fields(raw[b["key"]], xml)) for b in alignment["branches"]}
    require(len(raw) == len(audit["branches"]) == len(result), "repeated or missing station")
    return result


def arm_delta(before, after):
    changes = []
    for side in sorted(set(before) | set(after)):
        a, b = before.get(side), after.get(side)
        if not (a and b):
            flags = ["lost" if a else "added"]
        else:
            flags = [k for k in ("line", "dn", "role") if a[k] != b[k]]
            flags.extend(k for k in ("tip", "next_vertex") if math.dist(a[k], b[k]) > EPS)
        if flags:
            changes.append(dict(direction=side, flags=flags, before=a, after=b))
    return changes


def compare_branches(before, after, network):
    """Removed and added branches are already reported by the station comparison."""
    changes = []
    for lhs, rhs in network["same"].items():
        delta = arm_delta(before[lhs], after[rhs])
        if delta:
            changes.append(dict(before=lhs, after=rhs, arms=delta))
    return changes
