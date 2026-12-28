"""#241. Separate recognition, author admission, reciprocal ports and visible PID ink.

Use only the #240 sealed pilot in the authorized evidence directory. No inference
of engineering intent. A coordinate match on its own is never a connection.
"""

from __future__ import annotations

import json
import math
import struct

import pid_candidate as pid
from first_sheet_source import one, require
from first_sheet_trace import locate

EPS = 0.001


def compare_link(a, b):
    """Two complete endpoints in source units. Do not clip a longer polyline."""
    if len(a) != 2 or len(b) != 2:
        return False
    for path in (a, b):
        require(
            all(len(p) == 2 and all(map(math.isfinite, p)) for p in path)
            and math.dist(*path) > EPS,
            "bad trace",
        )
    return any(all(math.dist(x, y) <= EPS for x, y in zip(a, q)) for q in (b, b[::-1]))


def source_join(left, right, path):
    """A short stroke must belong to the observations at both facing sides."""

    def candidates(rows, ends):
        return [
            s["handle"]
            for s in rows
            if math.dist(s["near"], ends[0]) <= EPS
            and math.dist(s["far"], ends[1]) <= EPS
        ]

    return one(
        (
            x
            for x in candidates(left, path)
            for y in candidates(right, path[::-1])
            if x == y
        ),
        "no unique shared source stroke",
    )


def admission(row, scale, layers, members):
    """Mirror only the initial candidate filter in promote.rs, lines 929-945."""
    require(scale > 0 and math.isfinite(scale), "invalid scale")
    names = {v.strip().upper() for v in layers}
    name = row["layer"].strip().upper()
    if name not in names and not ("PIPE" in names and name.startswith("PIPE")):
        return "layer"
    length = math.dist(row["start"], row["end"])
    require(math.isfinite(length), "invalid span")
    if length < 2.0 * scale:
        return "short"
    if row.get("entity_handle") in members:
        return "member"
    return "eligible"


def pid_lines(path, frame):
    """Include unbound Sheet6 strokes, which the connector-only audit omits."""
    streams, _ = pid.read_compound(pid.read_file(path))
    index = pid.objects(pid.live(streams, "Sheet6"))
    result = {}
    for oid, (kind, blob) in index.items():
        if kind not in (0x18, 0x84):
            continue
        pid.check_sheet_geometry(kind, blob)
        start = 18 if kind == 0x18 else 24
        result[str(oid)] = [
            locate(frame, p) for p in struct.iter_unpack("<dd", blob[start:])
        ]
    return result


def plotted_strokes(path, lines, attrs):
    hits = [oid for oid, points in lines.items() if compare_link(path, points)]
    if not hits:
        return "missing"
    key = one(hits, "multiple matching strokes")
    if key not in attrs:
        return "unbound"
    require(attrs[key]["role"] == "Connector", "non-connector at station")
    return "bound"


def read_parts(tags):
    """Independent DXF XRecord check. Reject missing chunks and duplicate JSON keys."""
    require(
        len(tags) >= 3 and tags[:2] == ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"],
        "bad XRecord",
    )

    def unique(pairs):
        d = dict(pairs)
        require(len(d) == len(pairs), "duplicate field")
        return d

    chunks = []
    for i, t in enumerate(tags[2:]):
        if len(tags) == 3 and not t.startswith("part="):
            chunks.append(t)
        else:
            prefix, sep, value = t.partition(":")
            require(prefix == f"part={i}" and sep and value, "bad XRecord sequence")
            chunks.append(value)
    obj = json.loads("".join(chunks), object_pairs_hook=unique)
    require(
        isinstance(obj, dict) and isinstance(obj.get("pipe_segments"), list),
        "bad topology",
    )
    return obj


def dxf_table(path):
    import ezdxf

    block = ezdxf.readfile(path).modelspace().block_record
    if not block.has_extension_dict:
        return None
    entries = block.get_extension_dict()
    if "PID_AUTHOR_TOPOLOGY" not in entries:
        return None
    tags = entries["PID_AUTHOR_TOPOLOGY"].tags
    require(all(t.code == 1 for t in tags), "unexpected XRecord data")
    return read_parts([t.value for t in tags])


def author_ports(table, handles):
    """Resolve the fitting's own port and the returning segment end as one pair.

    A polyline can carry several spans. Joining on segment handle alone overcounts.
    Manual edits can change the author tag while preserving the same fitting handle.
    """
    selected = [v for v in table["fittings"] if v["handle"] in handles]
    require(
        len(selected)
        == len(handles)
        == len({v["handle"] for v in selected})
        == len(set(handles.values())),
        "missing or repeated fitting",
    )
    result = {v: {} for v in handles.values()}
    index = {}
    for s in table["pipe_segments"]:
        for side in ("start", "end"):
            e = s[side]
            peer = e.get("peer")
            if not peer:
                continue
            h, sep, port = peer.partition(":")
            if h not in handles:
                continue
            require(sep and port and peer not in index, "reused fitting port")
            index[peer] = (s["handle"], e["point"])
    for v in selected:
        h = v["handle"]
        for port, segment in v["ports"].items():
            if segment is None:
                continue
            hit = index.pop(h + ":" + port, None)
            require(hit and hit[0] == segment, "missing reciprocal binding")
            result[handles[h]][port] = hit[1]
    require(not index, "unused return link")
    return result


def direct_pairs(result):
    """Use direct XML endpoints, native connector paths and both source sides."""
    groups = {}
    for row in result["alignment"]["rows"]:
        if row["binding"]:
            groups.setdefault(row["binding"]["segment"], []).append(row)
    joined = []
    for group in groups.values():
        if len(group) != 2:
            continue
        a, b = sorted(group, key=lambda r: r["id"])
        require(
            a["id"] != b["id"]
            and {r["binding"]["role"] for r in group} == {"End1", "End2"}
            and a["path"] == b["path"][::-1]
            and len(a["path"]) == 2,
            "not a two-valve link",
        )
        handle = source_join(
            a["source"]["adjacent"], b["source"]["adjacent"], a["path"]
        )
        joined.append(
            {
                "ends": [r["id"] + "." + r["side"] for r in (a, b)],
                "handle": handle,
                "path": a["path"],
            }
        )
    require(
        len(joined) == len({r["handle"] for r in joined}) == 3,
        "unexpected short pair set",
    )
    return sorted(joined, key=lambda r: r["ends"])


def complete_signature(table, handles, source):
    """Classify by physical axis and CAD tip, without assuming port order."""
    centers = {v["id"]: v for v in source["valves"]}
    portmap = author_ports(table, handles)
    seen = {}
    for alias, ports in portmap.items():
        obj = centers[alias]
        dim = int(obj["axis"] == "vertical")
        for port, pt in ports.items():
            delta = pt[dim] - obj["center"][dim]
            require(math.isfinite(delta) and abs(delta) > EPS, "ambiguous side")
            side = (("left", "right"), ("lower", "upper"))[dim][delta > 0]
            key = alias + "." + side
            require(key not in seen, "two tips on same side")
            seen[key] = {"port": port, "tip": pt}
    return seen


def table_signature(v, handles, source):
    authors = {r["handle"]: r for r in v["authors"]}
    require(
        len(authors) == len(v["authors"])
        and all(h in authors and authors[h]["role"] == "fitting" for h in handles),
        "missing or borrowed author",
    )
    return complete_signature(v["table"], handles, source)


def matched_sides(signature, export):
    """Compare the number on the physical side, not XML's start/end convention."""
    bindings = {
        r["id"] + "." + r["side"]: r
        for r in export["alignment"]["rows"]
        if r["binding"]
    }
    lost, extra = [], []
    for side in sorted(set(signature) | set(bindings)):
        if side not in signature:
            extra.append(side)
        elif side not in bindings:
            lost.append(side)
        else:
            row = bindings[side]
            rec = signature[side]
            require(
                rec["port"] == "连接点" + row["binding"]["port_number"]
                and math.dist(row["path"][0], rec["tip"]) <= EPS,
                "different port number or tip on the same side",
            )
    return {"only_table": lost, "only_export": extra}


def member_handles(probe):
    """Conservative comparison against all identified components, including unpromoted ones."""
    handles = set()
    for symbol in probe["symbols"]:
        handles.update(symbol.get("member_handles", []))
        if symbol.get("entity_handle") is not None:
            handles.add(symbol["entity_handle"])
    return handles


def trace_span(pair, probe):
    """Name the first documented loss only for an unambiguous two-ended source stroke."""
    path = pair["path"]
    source_id = pair["handle"]

    def raw(snapshot):
        return one(
            (
                line
                for line in snapshot["lines"]
                if line["handle"] == source_id
                and compare_link([line["start"], line["end"]], path)
            ),
            "source line changed",
        )

    raw(probe["before"])
    raw(probe["after"])
    members = member_handles(probe)
    candidates = [
        r for r in probe["recognized"] if compare_link([r["start"], r["end"]], path)
    ]
    require(len(candidates) <= 1, "ambiguous recognition")
    table = probe["after"]["table"]
    present = [
        s
        for s in table["pipe_segments"]
        if compare_link([s["start"]["point"], s["end"]["point"]], path)
    ]
    require(len(present) <= 1, "duplicate table path")
    if not candidates:
        return {"first": "recognition", "stored": bool(present)}
    item = candidates[0]
    scale = probe["units_per_mm"]
    handle = item.get("entity_handle")
    gate = admission(item, scale, probe["pipe_layers"], members)
    member = handle in members or int(source_id, 16) in members
    if present:
        first = "retained"
    elif gate == "short" and not member and handle == int(source_id, 16):
        first = "length"
    elif gate == "layer":
        first = "layer"
    else:
        first = "unresolved"
    return {
        "first": first,
        "stored": bool(present),
        "gate": gate,
        "member": member,
        "same_handle": handle == int(source_id, 16),
        "mm": math.dist(item["start"], item["end"]) / scale,
        "assigned": any(a["handle"] == source_id for a in probe["after"]["authors"]),
    }


def stable_body(source, recognition):
    """Require text, shape and source anchor agreement before joining author records."""
    result = {}
    for v in source["valves"]:
        matches = [
            s
            for s in recognition["symbols"]
            if s.get("tag") == v["tag"]
            and s["sppid_class"] == "PIDPipingComponent"
            and s["tag_handles"] == [int(v["text"], 16)]
            and sorted(s["member_handles"]) == sorted(int(h, 16) for h in v["members"])
        ]
        record = one(matches, "changed valve identity")
        anchor = format(record["entity_handle"], "X")
        require(anchor not in result, "borrowed body")
        result[anchor] = v["id"]
    return result


def inventory(probe):
    """Check the entire primary-pass multiset. An empty pass requires a separate fallback audit."""
    from collections import Counter

    members = member_handles(probe)
    counts, wanted = Counter(), Counter()
    for row in probe["recognized"]:
        gate = admission(row, probe["units_per_mm"], probe["pipe_layers"], members)
        counts[gate] += 1
        if gate == "eligible":
            require(
                row.get("entity_handle") is not None, "requires fallback handle audit"
            )
            wanted[
                format(row["entity_handle"], "X"),
                tuple(row["start"]),
                tuple(row["end"]),
            ] += 1
    require(wanted, "requires fallback audit")
    observed = Counter(
        (r["handle"], tuple(r["start"]["point"]), tuple(r["end"]["point"]))
        for r in probe["after"]["table"]["pipe_segments"]
    )
    require(observed == wanted, "stored inventory differs from eligible spans")
    return dict(counts)
