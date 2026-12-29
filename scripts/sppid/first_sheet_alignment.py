"""Physical comparisons on one isolated pilot. Detailed data must stay local.

Registration is a single display transform. The 0.001 drawing unit comparison
is for detecting drift in the two serialized representations of this sheet.
It is never used to create relations, fill missing ends or adjudicate a line.
"""

from __future__ import annotations

import math
from collections import Counter

from first_sheet_equipment import unique_arms
from first_sheet_pid import row_evidence
from first_sheet_ports import side_delta
from first_sheet_source import one, require
from first_sheet_trace import (
    align_branches,
    face_contact,
    locate,
    pipeline_site,
    registration,
    stem_identity,
)

EPS = 0.001


def valve_capture(origin, records):
    """Check recognition against the sealed text, body, axis and supplementary strokes."""
    selected = one((r for r in records if r["raw"] == [origin["tag"]]), "non-unique recognition row")
    faces = [int(s["extra"], 16) for s in origin["sides"].values() if s["extra"]]
    require(
        selected["text"] == [int(origin["text"], 16)]
        and sorted(selected["body"]) == sorted(int(h, 16) for h in origin["members"])
        and selected["state"] == "paired"
        and selected["axis_deg"] == {"vertical": 90, "horizontal": 0}[origin["axis"]]
        and selected["opposed_faces"] == (len(faces) == 2)
        and sorted(selected["adjacent_faces"]) == sorted(faces),
        "recognition drift",
    )
    return selected


def pilot_frame(source, snapshot, labels):
    landmarks = []
    for n, b in enumerate(source["bubbles"], 1):
        if b["raw"][0] in {"PT", "TT"}:
            rec = one(labels[f"B{n:02d}"], "missing registration host")
            require(rec["kind"] == "PIDInstrument", "not an instrument")
            landmarks.append((b["center"], snapshot["placements"][str(rec["graphic"])]["at"]))
    require(len(landmarks) == 4, "incorrect pilot frame")
    frame = registration(*zip(*landmarks), 1e-7)
    require(abs(frame["scale"] - 0.001) < 1e-8, "unexpected pilot scale")
    return frame


def match_display(bubble, ink, snapshot, frame, candidates):
    """Only matching native child rows in the original bubble can establish a display host."""
    seen = []
    local = []
    texts = snapshot["texts"]
    center = bubble["center"]

    def near(t):
        return math.dist(locate(frame, t["pos"]), center) <= bubble["radius"]

    for key, t in texts.items():
        if near(t) and t["value"] in bubble["raw"] + [bubble["tag"]]:
            local.append(key)
    for candidate in candidates:
        oid = candidate["graphic"]
        r = row_evidence(bubble, ink, texts, oid, frame, EPS)
        owned = [
            key for key in local if texts[key]["owner"] == oid and texts[key]["value"] in bubble["raw"]
        ]
        if r["same_owner"] and r["ordered"] and len(owned) == 2:
            seen.append((candidate, owned))
    state = "ambiguous" if len(seen) > 1 else "unresolved" if not seen else "owned_rows"
    if len(seen) == 1 and len(local) != 2:
        state = "duplicate"
    result = dict(
        state=state, local_texts=local, candidates=len(candidates), owner=None, engineering="pending"
    )
    if len(seen) == 1:
        c, owned = seen[0]
        oid = c["graphic"]
        center_gap = math.dist(locate(frame, snapshot["placements"][str(oid)]["at"]), center)
        result.update(
            owner=oid,
            kind=c["kind"],
            children=owned,
            placement_gap=center_gap,
            center_aligned=center_gap <= EPS,
            row_delta=[
                math.dist(
                    ink[h]["at"],
                    locate(
                        frame,
                        one(
                            (texts[k]["pos"] for k in owned if texts[k]["value"] == raw),
                            "ambiguous text row",
                        ),
                    ),
                )
                for raw, h in zip(bubble["raw"], bubble["labels"])
            ],
        )
    return result


def directional_path(frame, link):
    require(link["role"] in ("End1", "End2"), "no endpoint direction")
    vertices = link["segment_vertices"]
    ordered = vertices if link["role"] == "End1" else vertices[::-1]
    require(
        len(ordered) >= 2 and all(math.dist(a, b) > 0 for a, b in zip(ordered, ordered[1:])),
        "empty or degenerate path",
    )
    return [locate(frame, pt) for pt in ordered]


def align_sides(before, after):
    require((before["id"], before["side"]) == (after["id"], after["side"]), "different physical sides")
    left, right = before["binding"], after["binding"]
    flags = side_delta(left, right)
    shift = None
    if left and right:
        flags = [f for f in flags if f not in ("same", "segment_vertices")]
        p, q = before["path"], after["path"]
        if len(p) == len(q):
            shift = max(math.dist(a, b) for a, b in zip(p, q))
        if shift is None or shift > EPS:
            flags.append("geometry")
        if left["peer_class"] and not right["peer_class"]:
            flags.append("lost_peer")
        if right["peer_class"] and not left["peer_class"]:
            flags.append("added_peer")
    return dict(id=before["id"], side=before["side"], flags=flags or ["same"], max_distance=shift)


def branch_points(network, frame):
    require(len({r["point"] for r in network}) == len(network), "duplicate network point")
    rows = []
    for r in network:
        arms = [(uid, locate(frame, a), locate(frame, b)) for uid, a, b in r["arms"]]
        require(arms, "empty branch")
        worst = max(math.dist(a[1], b[1]) for a in arms for b in arms)
        rows.append(
            dict(
                key=r["point"],
                at=arms[0][1],
                arms=arms,
                distinct=unique_arms(arms),
                max_gap=worst,
                coincident=worst <= EPS,
                engineering="pending",
            )
        )
    return rows


def align_pilot(source, report, snapshot, network, edit=None):
    stem_identity(source["valves"], report["valves"], edit)
    frame = pilot_frame(source, snapshot, report["labels"])
    labels = {
        f"B{n:02d}": match_display(b, source["ink"], snapshot, frame, report["labels"][f"B{n:02d}"])
        for n, b in enumerate(source["bubbles"], 1)
    }
    geometry = branch_points(network, frame)
    for b in geometry:
        nearby = []
        for key, item in source["ink"].items():
            if "points" not in item:
                continue
            hit = pipeline_site(b["at"], item["points"], EPS)
            if hit["state"] != "apart":
                nearby.append(dict(handle=key, observation=hit))
        b["nearby"] = nearby
    rows = []
    for row in report["rows"]:
        entry = dict(
            id=row["id"],
            side=row["side"],
            binding=row["binding"],
            source=row["source"],
            path=None,
            engineering="pending",
        )
        if row["binding"]:
            entry["path"] = directional_path(frame, row["binding"])
            entry["contact"] = face_contact(row["source"], row["side"], entry["path"], EPS)
        rows.append(entry)
    return dict(
        rows=rows,
        reviewed=report["reviewed"],
        frame=frame,
        labels=labels,
        branches=geometry,
        approval=False,
    )


def compare_routes(before, after):
    def index(data):
        keyed = {(v["id"], v["side"]): v for v in data["rows"]}
        require(len(keyed) == len(data["rows"]) == 24, "missing or duplicate side")
        return keyed

    left, right = index(before), index(after)
    require(set(left) == set(right) and before["reviewed"] == after["reviewed"], "different scope")
    changes = []
    for k, r in sorted(left.items()):
        require(r["source"] == right[k]["source"], "different CAD observations")
        changes.append(align_sides(r, right[k]))

    def stations(table):
        return {r["key"]: r["at"] for r in table["branches"]}

    matches = align_branches(stations(before), stations(after), EPS)
    return dict(
        rows=changes,
        network=matches,
        totals=dict(Counter(flag for row in changes for flag in row["flags"])),
        approval=False,
    )
