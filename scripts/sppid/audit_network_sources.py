"""Reconcile sealed #285 source instances with #264 observations, offline only.

This checks a historical join, never a new export or engineering approval.
The private report contains source handles and locations. Keep it isolated.
"""
import argparse
from collections import Counter
import hashlib
import math
from pathlib import Path
import re
import subprocess
import sys

import compare_network_runs as compare
import phase1_network_audit as audit
import verify_working_network as working

pair = audit.pair
REVISION = "f0a141d70b34ceb079ffcc6072ce6ec2656d3a0f"
HISTORY = "097216f3eccf8660815d623423a0c8bbe7666618"
ORDER = ("R007", "R008", "R001", "R002", "R003", "R005", "R004", "R006", "A00")
TYPES = {"ball-valve": "Ball valve", "globe-valve": "Globe valve"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sealed(path, expected):
    path = audit.checked(path)
    require(path.is_file() and path.stat().st_nlink == 1, "missing or shared evidence")
    raw = path.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == working.clean_input(expected), "receipt mismatch")
    return pair.readjson(raw.decode("utf-8-sig"))


def only(items):
    result, = items
    return result


def instance(data, item, fmt):
    """Use the original text handle, then follow its owner into both independent lists."""
    h = int(item["handle"], 16)
    name = item["name"]
    row = only(r for r in data["valve_review"] if h in r["text"] or name in r["raw"])
    require(row["text"] == [h] and row["raw"] == [name] and row["state"] == "paired"
            and not row["overlapping_text"] and not row["alternatives"], "unresolved label")
    body, faces = row["body"], row["adjacent_faces"]
    require(body and all(type(v) is int and v > 0 for v in [*body, *faces])
            and len(set([h, *body, *faces])) == 1 + len(body) + len(faces),
            "ambiguous body or face")
    owner = only(r for r in data["sources"] if r["handle"] == body[0] or h in r["labels"]
                 or r["tag"] == name or set(body).intersection(r["members"]))
    symbol = only(r for r in data["symbols"] if r.get("entity_handle") == body[0]
                  or h in r.get("tag_handles", []) or r.get("tag") == name)
    require(owner["hash"] == item[fmt] and owner["labels"] == symbol["tag_handles"] == [h]
            and symbol["tag"] == owner["tag"] == name and not owner.get("valve_hold")
            and owner["known"] and not owner["ignored"] and symbol["known"], "wrong source or hold")
    require(owner["handle"] == symbol["entity_handle"] == body[0]
            and owner["members"] == sorted(body) and symbol["member_handles"] == body
            and symbol["at"] == row["at"] == owner["at"] and symbol["bbox"] == owner["bounds"],
            "changed ownership or extent")
    require(not any(s["class"] == "PIDPipingComponent" and set(faces).intersection(s["members"])
                    for s in data["sources"]), "external stroke claimed by component")
    require(owner["class"] == symbol["sppid_class"] == "PIDPipingComponent"
            and owner["family"] == symbol["layer"] and owner["family"] in TYPES
            and owner["variant"] == symbol["variant_id"] == row["variant"]
            and owner["symbol"] == symbol["symbol_path"] == row["symbol"]
            and (symbol.get("nominal_diameter") or "") == owner["nominal"], "changed symbol identity")
    angle = row["axis_deg"]
    require(type(angle) is int and angle % 90 == 0, "unknown physical axis")
    axis = "vertical" if angle % 180 else "horizontal"
    lo, bottom, hi, top = symbol["bbox"]
    require(hi > lo and top > bottom and hi - lo != top - bottom
            and (top - bottom > hi - lo) == (axis == "vertical"), "geometry contradicts axis")
    # These are candidate positions on a drawing, not physical port numbers.
    index = int(axis == "vertical")
    points = symbol["ports"]
    require(points and all(len(p) == 2 and all(math.isfinite(x) for x in p) for p in points),
            "missing geometric candidates")
    directions = ("lower", "upper") if index else ("left", "right")
    extremes = (min(p[index] for p in points), max(p[index] for p in points))
    require(extremes[0] < row["at"][index] < extremes[1], "one-sided geometric candidates")
    ends = {side: only(p for p in points if p[index] == value)
            for side, value in zip(directions, extremes)}
    shared = sorted({h for s in data["sources"] for h in faces if h in s["members"]})
    return dict(frame=data["frame"], row=row, shared_outer_strokes=shared,
                source={k: v for k, v in owner.items()
                                                     if k not in ("hash", "path", "ink", "context")},
                symbol=symbol, axis=axis, positions=ends)


def locate_faces(positions, body, faces):
    """Only a body face midpoint can locate a candidate. Exterior strokes remain separate."""
    def middle(segment):
        a, b = segment
        return tuple((x + y) / 2 for x, y in zip(a, b))

    vertical = set(positions) == {"upper", "lower"}
    index = int(vertical)
    require(vertical or set(positions) == {"left", "right"}, "invalid axis")
    gaps = {}
    for side, point in positions.items():
        sign = 1 if side in {"right", "upper"} else -1
        matching = [s for s in body if math.dist(middle(s), point) < 1e-5
                    and abs(s[0][index] - s[1][index]) < 1e-5]
        require(len(matching) == 1, "candidate not centered on a unique face")
        if faces:
            outward = [s for s in faces if sign * (middle(s)[index] - point[index]) > 1e-5]
            require(len(outward) == 1, "ambiguous exterior stroke")
            p, q = outward[0]
            other = 1 - index
            require(abs(p[index] - q[index]) < 1e-5 and
                    min(p[other], q[other]) < point[other] < max(p[other], q[other]),
                    "exterior stroke does not span the axis")
            gaps[side] = math.dist(point, middle(outward[0]))
    return gaps


def original_segments(entities):
    """Read only straight lines and unbulged polyline edges from the isolated drawing."""
    for e in entities:
        if e.dxftype() == "LINE":
            yield e, tuple(e.dxf.start)[:2], tuple(e.dxf.end)[:2]
        elif e.dxftype() == "LWPOLYLINE":
            points = list(e.get_points("xyb"))
            for a, b in zip(points, points[1:]):
                if not a[2]:
                    yield e, tuple(a[:2]), tuple(b[:2])


def priority_context(entities, sides, faces, *, twin=False):
    """Trace the source strokes at each outer face, without adding network edges."""
    edges = list(original_segments(entities))
    face_centers = [tuple((x + y) / 2 for x, y in zip(a, b)) for a, b in faces]
    left, right = sorted(face_centers)

    def adjacent(point, direction):
        for entity, a, b in edges:
            if abs(a[1] - b[1]) > 1e-5 or math.dist(a, b) < 1e-5:
                continue
            for near, far in ((a, b), (b, a)):
                if math.dist(point, near) < 1e-5 and direction * (far[0] - near[0]) > 0:
                    yield entity, far

    runs = list(adjacent(right, 1))
    require(len(runs) == 1, "ambiguous right stroke")
    main, far = runs[0]
    left_runs = list(adjacent(left, -1))
    context = dict(right_length=math.dist(right, far),
                   left_strokes=[dict(kind=e.dxftype(), length=math.dist(left, p)) for e, p in left_runs])
    if sides == "R007":
        if twin:
            require(len(left_runs) == 1, "control stroke count changed")
        else:
            require(len(left_runs) == 2 and {e.dxftype() for e, _ in left_runs} == {"LINE", "LWPOLYLINE"}
                    and math.dist(left_runs[0][1], left_runs[1][1]) < 1e-5, "missing overlapping pair")
        gaps = sorted((abs(p[1] - right[1]), e.dxf.layer == main.dxf.layer)
                      for e, a, b in edges if abs(a[0] - b[0]) < 1e-5
                      for p in (a, b) if right[0] < p[0] < far[0])
        require(gaps and gaps[0][0] > 1e-5, "branch gap changed")
        context["gap"], context["same_layer"] = gaps[0]
    else:
        start, pivot = only(left_runs)
        turns = []
        for entity, a, b in edges:
            if entity.dxf.layer != start.dxf.layer or abs(a[0] - b[0]) > 1e-5:
                continue
            for near, end in ((a, b), (b, a)):
                if math.dist(near, pivot) > 1e-5:
                    continue
                for other, p, q in edges:
                    if (other.dxf.layer == start.dxf.layer and abs(p[1] - q[1]) < 1e-5
                            and abs(p[1] - end[1]) < 1e-5 and min(p[0], q[0]) < end[0] < max(p[0], q[0])):
                        turns.append((math.dist(near, end), math.dist(p, q)))
        context["vertical_length"], context["interior_run"] = only(turns)
    return context


def lookalikes(data, item, focus):
    """List competing shapes without letting a distance or a truncated tag choose the owner."""
    target = focus["row"]
    matches = []
    if item["token"] not in ("R007", "R008"):
        return matches
    for other in data["valve_review"]:
        if (other == target or other["state"] != "paired" or other["variant"] != target["variant"]
                or len(other["body"]) != len(target["body"]) or len(other["text"]) != 1):
            continue
        require(not set(other["body"] + other["text"]).intersection(target["body"] + target["text"]),
                "overlapping control")
        dx, dy = (other["at"][i] - target["at"][i] for i in (0, 1))
        label = only(other["raw"])
        require(label != item["name"], "indistinguishable control tag")
        matches.append(dict(label=label, handle=other["text"][0], body=other["body"], at=other["at"],
                            axis=other["axis_deg"], faces=other["adjacent_faces"],
                            same_column=abs(dx) < 1e-5, same_row=abs(dy) < 1e-5,
                            same_prefix=label[:-1] == item["name"][:-1]))
    return sorted(matches, key=lambda r: r["handle"])


def inspect_controls(entities, item, source):
    """Use a second horizontal assembly and its branch solely as negative controls."""
    controls = source["lookalikes"]
    if not controls:
        require(item["token"] not in ("R007", "R008"), "missing control set")
        return {}
    rows = [r for r in controls if r["axis"] in (0, 180) and len(r["faces"]) == 2]
    if item["token"] == "R007":
        twin = only(r for r in rows if r["same_prefix"] and r["same_column"])
        x, y = source["row"]["at"]
        vertical = [r for r in controls if r["axis"] in (90, 270) and not r["faces"]]
        pairs = [(a, b) for a in vertical for b in vertical if a != b and a["at"][0] > x
                 and abs(a["at"][0] - b["at"][0]) < 1e-5
                 and abs((b["at"][1] - a["at"][1]) - (twin["at"][1] - y)) < 1e-5]
        lower, upper = only(pairs)
        selected = [twin, lower, upper]
    else:
        # Neighboring graphics are counterexamples to substituting the same symbol.
        selected = [r for r in rows if r["same_row"]]
        require(selected, "missing aligned control")
    claimed = set(source["row"]["body"] + source["row"]["text"])
    for r in selected:
        glyph = entities[r["handle"]]
        require(glyph.dxftype() in ("TEXT", "MTEXT", "ATTRIB") and
                glyph.plain_text().strip().upper() == r["label"] and
                Counter(entities[h].dxftype() for h in r["body"]) == {"LINE": 6, "CIRCLE": 1}
                and not claimed.intersection([*r["body"], r["handle"]]), "wrong control graphic")
        claimed.update([*r["body"], r["handle"]])
    result = dict(competing_shapes=len(controls), controls=selected)
    if item["token"] == "R007":
        outer = [(p, q) for _, p, q in original_segments([entities[h] for h in twin["faces"]])]
        result["twin_shape"] = priority_context(entities.values(), "R007", outer, twin=True)
    return result


def original_changes(entities, changes, missing):
    """Cross-check each changed text and added stroke against the sealed split DXF."""
    used = set()
    for record in changes:
        old, new = only(record["before"]), only(record["after"])
        label = entities[record["handle"]]
        require(label.dxftype() in ("TEXT", "MTEXT", "ATTRIB")
                and label.plain_text().strip().upper() == only(new["raw"]).strip().upper(),
                "wrong control label")
        added = set(new["body"]) - set(old["body"])
        require(not used.intersection(added) and set(new["body"]) <= entities.keys(),
                "missing or reused addition")
        if added:
            require(len({entities[h].dxf.layer for h in added}) == 1,
                    "added strokes are not a pair on one layer")
            old_lines = list(original_segments([entities[h] for h in old["body"]]))
            extra = list(original_segments([entities[h] for h in added]))
            require(len(extra) == 2 and old_lines, "incomplete straight pair")
            require(all(any(math.dist(point, end) < 1e-5 for _, a, b in old_lines for end in (a, b))
                        for _, p, q in extra for point in (p, q)), "unattached added stroke")
            for h in added:
                e = entities[h]
                require(e.dxftype() == "LINE" or (e.dxftype() == "LWPOLYLINE" and len(e) == 2
                        and not e.closed and not any(pt[0] for pt in e.get_points("b"))),
                        "not an independent straight stroke")
        used.update(added)
    require(all(set(row["body"]) <= entities.keys() for row in missing), "missing held geometry")
    return len(used)


def guard_overlap(sheets, guards):
    """Count overlaps by full text and member set. A normalized tag may occur more than once."""
    groups = labels = 0
    for stem, sheet in guards.items():
        by_text = {record["handle"]: only(record["after"]) for record in sheets[stem]}
        for group in sheet["groups"]:
            count = 0
            for hit in group["hits"]:
                for h in set(hit["labels"]) & by_text.keys():
                    require(set(by_text[h]["body"]) == set(hit["members"]), "different duplicate body")
                    count += 1
            groups += bool(count)
            labels += count
    return dict(groups=groups, labels=labels)


def check_dxf(path, item, source, location, changes):
    """Check the actual scoped drawing, independently of the candidate's interpretation."""
    import ezdxf

    require(pair.fingerprint(audit.checked(path)) == item["dxf"], "wrong DXF")
    drawing = ezdxf.readfile(path)
    text = only(x for x in audit.source_valves(drawing)
                if x["handle"] == item["handle"] or x["name"] == item["name"])
    require(text["handle"] == item["handle"] and text["name"] == item["name"]
            and math.dist(text["point"], location[:2]) < 1e-5, "original text changed")
    entities = {int(e.dxf.handle, 16): e for e in drawing.modelspace()}
    row = source["row"]
    body = [entities[h] for h in row["body"]]
    faces = [entities[h] for h in row["adjacent_faces"]]
    kinds = Counter(e.dxftype() for e in body)
    expected = {"LINE": 6, "CIRCLE": 1} if source["source"]["family"] == "ball-valve" else {"LINE": 4}
    require(kinds == expected and len({e.dxf.layer for e in body}) == 1
            and all(e.dxftype() == "LINE" for e in faces)
            and row["opposed_faces"] == (len(faces) == 2), "invalid source geometry")
    lines = [(p, q) for _, p, q in original_segments(body)]
    outer = [(p, q) for _, p, q in original_segments(faces)]
    points = [p for line in lines for p in line]
    bbox = [op(p[i] for p in points) for op in (min, max) for i in (0, 1)]
    require(math.dist(bbox, source["symbol"]["bbox"]) < 1e-5, "source bounds changed")
    offsets = locate_faces(source["positions"], lines, outer)
    result = dict(members=dict(kinds), external_faces=len(faces), offsets=offsets,
                  added_strokes_on_sheet=original_changes(entities, changes, source["missing_tags"]))
    if item["token"] in ("R007", "R008"):
        result["context"] = priority_context(entities.values(), item["token"], outer)
        result["controls"] = inspect_controls(entities, item, source)
    return result


def join_sides(source, value):
    """Preserve a missing far end separately from an absent valve port."""
    working.classify(value, value)
    require(source["axis"] == value["axis"] and TYPES[source["source"]["family"]] == value["model"]
            and (source["source"]["nominal"] or None) == (value["diameter"] or None),
            "source and historical valve differ")
    by_side = {p["side"]: p for p in value["ports"]}
    result = {}
    for side, position in source["positions"].items():
        record = by_side.get(side)
        state = "unrecorded" if record is None else "with_peer" if record["opposite"] else "missing_peer"
        result[side] = dict(candidate_position=position, historical_port=record, state=state)
    return result


def unlabeled(data, target):
    """List source holds separately. Export OIDs are not original entity handles."""
    rows = []
    occupied = set(target["body"] + target["adjacent_faces"] + target["text"])
    for row in data["valve_review"]:
        if row["state"] != "missing":
            continue
        body = row["body"]
        require(body and not row["raw"] and not row["text"] and not occupied.intersection(body),
                "missing-tag body overlaps target")
        owner = only(s for s in data["sources"] if s["handle"] == body[0])
        require(not owner["tag"] and bool(owner.get("valve_hold")) and owner["members"] == sorted(body),
                "unconfirmed missing-tag source")
        rows.append(dict(body=body, variant=row["variant"], axis=row["axis_deg"], symbol=row["symbol"]))
    return sorted(rows, key=lambda z: z["body"])


def mapping_changes(before, after):
    """Report holds and member changes on controls in the same sheets, by full text handle."""
    def index(data):
        groups = {}
        for r in data["valve_review"]:
            for text in r["text"]:
                groups.setdefault(text, []).append({field: r[field] for field in (
                    "body", "text", "raw", "adjacent_faces", "state", "axis_deg", "variant", "at")})
        return groups

    old, new = index(before), index(after)
    changes = []
    for h in sorted(old.keys() | new.keys()):
        if old.get(h) == new.get(h):
            continue
        prior, now = only(old[h]), only(new[h])
        owner = only(r for r in after["sources"] if h in r["labels"])
        symbol = only(r for r in after["symbols"] if h in r.get("tag_handles", []))
        hold = now["state"] == "disputed"
        require(now["text"] == prior["text"] == [h] and now["raw"] == prior["raw"]
                and prior["state"] == "paired" and now["state"] in {"paired", "disputed"}
                and owner["handle"] == symbol["entity_handle"] == now["body"][0]
                and owner["members"] == sorted(now["body"]) and owner["known"] and not owner["ignored"]
                and bool(owner.get("valve_hold")) == hold, "ambiguous change or hold")
        require((set(prior["body"]) == set(now["body"]) if hold else
                 set(prior["body"]) < set(now["body"]) and len(now["body"]) == len(prior["body"]) + 2),
                "unexpected changed body")
        changes.append(dict(handle=h, before=old[h], after=new[h], hold=hold))
    return changes


def compare_sources(base, seal, item):
    st = item["stem"]
    prior, current, changes = None, None, None
    for fmt in working.FORMATS:
        rel = f"first-{fmt}.json" if st == "A00" else f"{fmt}/{st}.json"
        paths = [f"{wave}/{rel}" for wave in ("ctl", "P1", "P2")]

        def mapped(data):
            found = instance(data, item, fmt)
            found["lookalikes"] = lookalikes(data, item, found)
            found["missing_tags"] = unlabeled(data, found["row"])
            return found

        raw = [sealed(base / p, seal["artifacts"][p]) for p in paths]
        before, one, two = map(mapped, raw)
        delta = mapping_changes(raw[0], raw[1])
        occupied = set(one["row"]["body"] + one["row"]["text"] + one["row"]["adjacent_faces"])
        require(all(not occupied.intersection(x["after"][0]["body"] + [x["handle"]]) for x in delta),
                "changed sample needs new assessment")
        require(changes is None or changes == delta, "different source changes by format")
        changes = delta
        require(seal["artifacts"][paths[1]] == seal["artifacts"][paths[2]] and one == two,
                "different repeated mapping")
        require(prior is None or (prior == before and current == one), "different mapping by format")
        require(before["frame"] == one["frame"] and before["row"]["text"] == one["row"]["text"]
                and before["row"]["raw"] == one["row"]["raw"]
                and before["row"]["at"] == one["row"]["at"]
                and before["axis"] == one["axis"]
                and before["source"]["family"] == one["source"]["family"]
                and before["source"]["nominal"] == one["source"]["nominal"]
                and set(before["row"]["body"]) <= set(one["row"]["body"]), "control identity drift")
        prior, current = before, one
    return current, dict(added_members=sorted(set(current["row"]["body"]) - set(prior["row"]["body"])),
                         changed_controls=prior["lookalikes"] != current["lookalikes"],
                         prior_missing=len(prior["missing_tags"]), current_missing=len(current["missing_tags"]),
                         sheet_changes=changes,
                         changed_candidates=prior["symbol"]["ports"] != current["symbol"]["ports"],
                         changed_bounds=prior["symbol"]["bbox"] != current["symbol"]["bbox"])


def check_provenance(seal, history):
    """Verify the frozen code against Git objects, including the pre-ledger historical build."""
    def git(*args):
        return subprocess.check_output(["git", "--no-optional-locks", *args],
                                       cwd=Path(__file__).resolve().parents[2], stderr=subprocess.DEVNULL)

    require(git("rev-parse", REVISION + "^").decode().strip() == seal["baseline"], "wrong control")
    changed = git("diff", "--name-only", seal["baseline"], REVISION, "--", "*.rs").decode().splitlines()
    require(set(changed) == set(seal["code"]) and changed, "missing source code receipts")
    for name in changed:
        data = git("show", REVISION + ":" + name)
        require(hashlib.sha256(data).hexdigest() == seal["code"][name], "source code mismatch")
    tree = history["tree"]
    require(re.fullmatch("[a-f0-9]{40}", tree) and history["verified"] is True
            and history["engineering"] is False and history["release"] is False
            and history["base"] == git("rev-parse", HISTORY + "^").decode().strip(),
            "wrong historical verification")
    docs = git("diff", "--name-only", tree, HISTORY).decode().splitlines()
    require(set(docs) == {"docs/handoff/issue-264/integration-20261223.md",
                          "docs/plans/2026-11-20-phase1-dwg-to-smart-pid/readings.md"},
            "historical build differs from the published scope")


def history_inputs(root, receipt):
    stamps = {k.replace("\\", "/"): h for k, h in receipt["files"].items()}
    require(len(stamps) == len(receipt["files"]), "ambiguous receipt paths")
    source, live = root / "source92", root / "live92"
    hashes = sealed(source / "pins.json", stamps["source92/pins.json"])
    manifest = sealed(source / "manifest.json", hashes["manifest.json"])
    source_map = sealed(source / "source-map.json", hashes["source-map.json"])
    cases = sealed(source / "cases.json", hashes["cases.json"])
    pins = sealed(live / "pins-v2.json", stamps["live92/pins-v2.json"])
    candidate = sealed(live / "candidate.json", stamps["live92/candidate.json"])
    current = candidate["pins"]
    measured = sealed(live / "measured23.json", stamps["live92/measured23.json"])
    require(current["candidate"] == receipt["tree"] and current["roster"] == stamps["source92/pins.json"]
            and cases["samples"] == pins["samples"] == candidate["cases"]
            and cases["first_source"]["handle"] == pins["first_label"]
            and current["seed.pid"] == pins["resources"]["seed"]
            and current["mapping.json"] == pins["resources"]["class_map"]
            and all(current[name + ".exe"] == value for name, value in pins["programs"].items())
            and all(pins["rounds"][i] == measured["receipts"][i]["round"] for i in ("1", "2")),
            "wrong historical identity")
    samples = {s["token"]: dict(s) for s in pins["samples"]}
    require(len(pins["samples"]) == len(ORDER) and set(samples) == set(ORDER)
            and {k for k, x in samples.items() if x.get("priority")} == {"R007"}, "changed targets")
    working.check_pins(pins, {s["stem"] for s in samples.values()})
    working.check_cohort(samples)
    samples["A00"]["handle"] = pins["first_label"]
    for key, item in samples.items():
        stem = audit.safe_token(item["stem"])
        row = source_map[key]
        require(row["new"] == stem and row["original_handle"] == item["handle"]
                and row["current"] == item["dxf"] and row["all_texts_same"] is True
                and row["prior_texts"] == row["current_texts"], "changed original label")
        for fmt in working.FORMATS:
            path = audit.checked(Path(pins["inputs"][stem][fmt]))
            require(path.resolve().is_relative_to(root.resolve().parent)
                    and pair.fingerprint(path) == item[fmt], "untrusted input")
            if key != "A00":
                require(item[fmt] == manifest[f"{stem}.{fmt}"], "wrong drawing revision")
    groups = sealed(live / "group-proof.json", stamps["live92/group-proof.json"])["records"]
    require(len(groups) == 10 and sum(len(g["cross"]) for g in groups) == 1
            and all(len(g["same"]) == 2 for g in groups), "wrong duplicate cohort")
    return samples, source_map, pins, manifest, measured, groups, stamps, current["project-resources.json"]


def guard_groups(groups, guard, expected):
    actual = {(g["class"], g["tag"]) for g in groups}
    require(actual == expected and len(actual) == len(groups)
            and guard["rejected"] is bool(groups) and guard["duplicates"] == 2 * len(groups),
            "changed duplicate groups")
    claimed = set()
    for group in groups:
        hits = group["hits"]
        require(len(hits) == 2 and len({tuple(hit["at"]) for hit in hits}) == 2, "duplicate position")
        for hit in hits:
            members = set(hit["members"])
            labels = set(hit["labels"])
            require(hit["handle"] in members and labels and not claimed.intersection(members | labels),
                    "duplicate source ownership")
            claimed.update(members | labels)


def check_guards(base, seal, samples, manifest, prior):
    """Each target has its own source identity even when a whole sheet is blocked."""
    baseline = None
    focus = {item["stem"] for key, item in samples.items() if key != "A00"}
    for wave in ("P1", "P2"):
        for fmt in working.FORMATS:
            def evidence(suffix):
                name = f"evidence{wave}-{fmt}-{suffix}.json"
                return sealed(base / name, seal["receipts"][name])

            ledger = evidence("phase_one_tag_inventory")
            guards = evidence("valve_285_read_only_save_guard")
            roster = {k: v for k, v in manifest.items() if k.endswith("." + fmt)}
            require(len(ledger) == len(guards) == len(roster) == 92
                    and {q["name"]: q["sha256"] for q in ledger} == roster
                    and {q["file"] for q in guards} == roster.keys(), "incomplete guard inventory")
            selection = {}
            for stem in sorted(focus):
                file = stem + "." + fmt
                groups = only(r["groups"] for r in ledger if r["name"] == file)
                guard = only(r for r in guards if r["file"] == file)
                guard_groups(groups, guard, {(r["model_class"], r["tag"]) for r in prior if r["stem"] == stem})
                tokens = [k for k, s in samples.items() if s["stem"] == stem]
                require(all((k in working.BLOCKED) == bool(groups) for k in tokens)
                        and guard["rejected"] == bool(groups)
                        and all(samples[k]["name"] != g["tag"] for k in tokens for g in groups),
                        "target vs sheet duplicate scope changed")
                selection[stem] = dict(groups=groups, rejected=guard["rejected"], duplicates=guard["duplicates"])
            require(baseline is None or baseline == selection, "duplicate evidence differs")
            baseline = selection
    return baseline


def historical_routes(live, pins, samples, measured):
    """Follow both historical receipts back to each tested label, route and actual file."""
    trials = measured["formats"]
    counts = working.check_repeats(trials)
    for rep in ("1", "2"):
        folder = live / ("round" + rep)
        audit.verify(folder, pins["rounds"][rep])
        routes = audit.load_json(folder / "routes.json")
        require(len(routes) == len(working.FLOWS) * 4, "incomplete route receipts")
        for flow in working.FLOWS:
            item = samples[flow.rstrip("+")]
            require(audit.route_key(item, True) == flow.rstrip("+"), "unbound flow")
            stem = item["stem"]
            for fmt in working.FORMATS:
                key = f"{flow}-{fmt}"
                trial = folder / flow / fmt
                records = {mode: routes[f"{key}-{mode}"] for mode in ("strict", "working")}
                paths = {k: Path(v) for k, v in pins["inputs"][stem].items()}
                working.validate_commands(trial, paths, pins, item, fmt, flow == "A00+", records)
                for mode, record in records.items():
                    working.validate_record(record, item, flow, fmt, mode, item["handle"])
                for mode, outcome in trials[rep][key].items():
                    where = trial / mode
                    rc = audit.load_json(where / "rc.json")["rc"]
                    if outcome.get("status") == "blocked_duplicate":
                        result = where / "result"
                        require(rc == records[mode]["rc"] == 1 and result.is_dir() and not any(result.iterdir())
                                and "TAG_DUPLICATED_BLOCKS_SAVE" in (where / "command.log").read_text(
                                    encoding="utf-8", errors="replace"), "unproven duplicate refusal")
                        continue
                    require(rc == 0, "failed historical export")
                    out = where / "out" if mode == "direct" else where / "result" / "out"
                    if mode != "direct":
                        require(records[mode]["rc"] == 0 and pair.fingerprint(out.parent / ("saved." + fmt))
                                == records[mode]["saved"], "different saved document")
                    hashes = {stem + ext: outcome["hashes"][ext] for ext in working.matrix.SUFFIXES}
                    require({p.name: pair.fingerprint(p) for p in out.iterdir()} == hashes,
                            "replaced historical bundle")
                    cover = audit.load_json(out / (stem + "_Coverage.json"))
                    require(bool(cover.get("receiver_review")) == (flow == "A00+")
                            and bool(cover.get("working_copy")) == (mode == "working"),
                            "wrong historical route")
                    data = pair.data_xml(out / (stem + "_Data.xml"))
                    tag = item["name"] if mode == "direct" else records[mode]["new"]
                    check_xml(data, tag, outcome["value"])
    return counts


def check_xml(data, tag, value):
    """Rebuild end relations by port number. Historical physical sides come from the PID probe."""
    target = only(x for x in audit.valve_rows(data) if x["name"] == tag)
    require(len(target["links"]) == 1 and target["model"] == value["model"]
            and (target["dn"] or None) == (value["diameter"] or None), "changed model or representation")
    segments = pair.topology(data)["segments"]["Piping"]
    found = {}
    for pipe in segments:
        for slot, port in pipe["ends"].items():
            if port.get("owner_uid") != target["uid"]:
                continue
            number = pair.name_row(data, port["uid"])["name"]
            far = pipe["ends"].get({"1": "2", "2": "1"}[slot]) or {}
            line = pair.ident(pair.name_row(data, pipe["line_uid"])) if pipe["line_uid"] else None
            require(number and number not in found, "ambiguous port")
            found[number] = (port.get("dn"), pipe.get("dn"), line, far.get("owner_class") or far.get("class"))
    expected = {p["port_number"]: (p["port_dn"], p["pipe_dn"], p["line"], p["opposite"])
                for p in value["ports"]}
    require(found == expected and len(expected) == len(value["ports"]), "changed port or opposite end")


def reconcile(args):
    base, root = (audit.checked(p) for p in (args.mapping, args.history))
    seal = sealed(base / "P-evidence/sealed.json", args.mapping_seal)
    history = sealed(root / "ship-verified.json", args.history_seal)
    check_provenance(seal, history)
    samples, source_map, pins, manifest, measured, groups, stamps, project_seal = history_inputs(root, history)
    roster = {key[:-4]: dict(dwg=h, dxf=manifest[key[:-4] + ".dxf"])
              for key, h in manifest.items() if key.endswith(".dwg")}
    compare.check_inputs(roster, manifest)
    instances, routes, sheets = {}, {}, {}
    for key in ORDER:
        item = samples[key]
        instance_data, delta = compare_sources(base, seal, item)
        changes = delta.pop("sheet_changes")
        require(sheets.setdefault(item["stem"], changes) == changes, "inconsistent same-sheet evidence")
        shape = check_dxf(Path(pins["inputs"][item["stem"]]["dxf"]), item, instance_data,
                          source_map[key]["point"], changes)
        instances[key] = dict(identity=item, source=instance_data, control_delta=delta, original=shape,
                              previous_sheet=source_map[key]["old"])
        for flow in ([key, "A00+"] if key == "A00" else [key]):
            old = measured["formats"]["1"][flow + "-dwg"]["direct"]["value"]
            routes[flow] = dict(object=key, sides=join_sides(instance_data, old),
                                dependency="duplicate_scope" if flow in working.BLOCKED else "process_review")
    guards = check_guards(base, seal, samples, manifest, groups)
    overlaps = guard_overlap(sheets, guards)
    counts = historical_routes(root / "live92", pins, samples, measured)
    states = Counter(side["state"] for row in routes.values() for side in row["sides"].values())
    require(set(routes) == set(working.FLOWS) and sum(states.values()) == 20, "incomplete side matrix")
    missing = {record["identity"]["stem"]: record["source"]["missing_tags"] for record in instances.values()}
    strokes = {r["identity"]["stem"]: r["original"]["added_strokes_on_sheet"] for r in instances.values()}
    totals = Counter("held" if row["hold"] else "completed" for sheet in sheets.values() for row in sheet)
    require(len(sheets) == 7 and totals == {"held": 9, "completed": 35}, "source cohort changed")
    return dict(mapping_revision=REVISION, mapping_seal=args.mapping_seal, sheet_changes=sheets,
                change_counts=dict(totals), project_seal=project_seal, added_strokes=sum(strokes.values()),
                duplicate_overlap=overlaps,
                missing_by_sheet={k: len(v) for k, v in missing.items()},
                pins_seal=stamps["live92/pins-v2.json"], measured_seal=stamps["live92/measured23.json"],
                historical_revision=HISTORY, historical_seal=args.history_seal,
                instances=instances, routes=routes, mapping_guards=guards, historical_summary=counts,
                historical_sides=dict(states), current_exports_verified=False, engineering_approved=False)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("mapping", "history"):
        parser.add_argument("--" + name, type=Path, required=True)
        parser.add_argument("--" + name + "-seal", required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        if any(args.out.resolve().is_relative_to(p.resolve()) for p in (args.mapping, args.history)):
            raise ValueError("overlapping evidence roots")
        result = reconcile(args)
        dest = audit.fresh(args.out)
        pair.dump(dest / "sources-and-sides.json", result)
        audit.seal(dest)
        print("mapping", len(result["instances"]), "flows", len(result["routes"]),
              "historical sides", result["historical_sides"], "engineering pending")
    except (ValueError, KeyError, TypeError, AttributeError, OSError, IndexError, ImportError, pair.AuditError,
            subprocess.CalledProcessError) as error:
        print("invalid or incomplete evidence", type(error).__name__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
