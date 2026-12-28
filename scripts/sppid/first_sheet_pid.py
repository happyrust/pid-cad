"""Read one isolated pilot PID without opening a sidecar, then check the frozen result.

The two phases run separately. Only this writer's Sheet6 profile is accepted.
Raw texts, IDs, symbol paths and placement matrices stay with the local evidence.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import struct
from collections import Counter, defaultdict
from pathlib import Path

import pid_candidate as pid
from first_sheet_source import one, require, save_new
from verify_split_exports import digest, read


def decode_text(raw):
    require(len(raw) >= 60, "short text record")
    v, tail, count = struct.unpack_from("<HHH", raw, 18)
    require((v, tail) == (1, 1) and len(raw) == 60 + 2 * count, "text payload length")
    x, y, cosine, sine = struct.unpack_from("<4d", raw, len(raw) - 36)
    require(
        all(map(math.isfinite, (x, y, cosine, sine)))
        and math.isclose(math.hypot(cosine, sine), 1.0, abs_tol=1e-8),
        "text transform",
    )
    return {
        "parent": pid.u32(raw, 4),
        "value": raw[24:-36].decode("utf-16le"),
        "pos": [x, y],
        "direction": [cosine, sine],
    }


def verify_owner(labels, attrs, texts):
    used, ids = {}, set()
    for oid, symbol, row, child in labels:
        require(
            oid not in ids
            and symbol in attrs
            and attrs[symbol]["role"] == "Symbol"
            and attrs[symbol]["row"] == row,
            "ambiguous label owner",
        )
        require(
            child in texts and child not in used and texts[child]["parent"] == oid,
            "broken or reused label child",
        )
        ids.add(oid)
        used[child] = symbol
    require(all(i in used or t["parent"] in (0, 6) for i, t in texts.items()), "orphan label")
    return used


def compare_inventory(standalone, sidecars):
    for field in ("document", "plant", "bindings"):
        require(standalone[field] == sidecars[field], "PID and XML differ: " + field)


def group_text(rows, display):
    full = "-".join(rows)
    required = Counter(rows)
    visible = Counter(display)
    if visible[full] > 1 or any(visible[t] > n for t, n in required.items()):
        return "duplicate"
    if visible[full]:
        return "duplicate" if any(visible[t] for t in rows) else "combined"
    return "rows" if required <= visible else "incomplete"


def standalone(path):
    """One PID in, file-only representation and label ownership out."""
    raw = pid.read_file(path.absolute())
    streams, props = pid.read_compound(raw)

    def prop(name):
        value = one(
            (r["value"] for r in props if r.get("property_name") == name), "native document identity"
        )
        return value.rstrip(b"\0").decode("ascii") if isinstance(value, bytes) else value

    doc = prop("_SPID")
    attrs, reps, rows = {}, set(), set()
    for kind, raw_row in pid.live(streams, "Unclustered Dynamic Attributes"):
        if kind != 0x89:
            continue
        parsed = pid.attribute(raw_row)
        if parsed is None:
            continue
        graphic, fields = parsed
        rep = fields[b"DrawingID"].decode("ascii")
        model = fields[b"ModelID"].decode("ascii")
        row = pid.u32(raw_row)
        require(
            doc
            and doc == fields[b"DrawingNo"].decode("ascii")
            and graphic > 0
            and graphic not in attrs
            and rep
            and rep not in reps
            and model
            and row > 0
            and row not in rows,
            "ambiguous native binding",
        )
        attrs[graphic] = dict(
            row=row,
            rep=rep,
            model=model,
            kind=fields[b"ModelItemType"].decode("ascii"),
            role=fields[b"DrawingItemType"].decode("ascii"),
            tag=fields.get(b"ItemTag", b"").decode("utf-8"),
        )
        reps.add(rep)
        rows.add(row)
    require(attrs, "no native rows")
    graphics = pid.objects(pid.live(streams, "Sheet6"))
    paths = {}
    pid.check_symbols(
        streams,
        attrs,
        {i: a["role"].encode() for i, a in attrs.items()},
        paths=paths,
        attribute_ids={i: a["row"] for i, a in attrs.items()},
    )
    labels, texts, placements, lines = [], {}, {}, {}
    for oid, (kind, data) in graphics.items():
        if kind == 0xFA:
            labels.append((oid, pid.u32(data, 16), pid.u32(data, 22), pid.u32(data, 34)))
        elif kind == 0x4D:
            texts[oid] = decode_text(data)
        elif kind == 0xCE:
            m = struct.unpack_from("<7d", data, 37)
            placements[oid] = dict(at=m[4:6], transform=m[:4], scale=m[6], symbol=paths[oid])
        elif kind in (0x18, 0x84) and oid in attrs:
            lines[oid] = list(struct.iter_unpack("<dd", data[18 if kind == 0x18 else 24 :]))
    ownership = verify_owner(labels, attrs, texts)
    for i, record in texts.items():
        record["owner"] = ownership.get(i)
    return dict(
        schema="pilot-pid-1",
        pid=hashlib.sha256(raw).hexdigest(),
        document=doc,
        plant=prop("_PlantName"),
        attrs=attrs,
        placements=placements,
        lines=lines,
        labels=labels,
        texts=texts,
    )


def binding_table(snapshot):
    return dict(
        document=snapshot["document"],
        plant=snapshot["plant"],
        bindings={
            int(i): {k: v[k] for k in ("model", "rep", "tag", "kind", "role")}
            for i, v in snapshot["attrs"].items()
        },
    )


def reconcile(snapshot, path, plant):
    """Only after freezing native readings, validate the actual Data and Meta in the set."""
    require(snapshot["pid"] == digest(path), "PID changed after native inspection")
    data = pid.read_file(path.with_name(path.stem + "_Data.xml").absolute())
    meta = pid.read_file(path.with_name(path.stem + "_Meta.xml").absolute())
    side = pid.check_pair(data, meta, path.stem, plant)
    bindings = {
        oid: dict(
            model=model,
            rep=rep,
            tag=side.names[model],
            kind=pid.MODEL_TYPES.get(side.classes[model], side.classes[model]),
            role="Connector"
            if side.classes[model] in ("PIDPipingConnector", "PIDSignalConnector")
            else "Symbol",
        )
        for oid, (rep, model) in side.links.items()
    }
    compare_inventory(
        binding_table(snapshot), dict(document=side.document, plant=side.plant, bindings=bindings)
    )
    return side


def row_evidence(bubble, ink, texts, owner, frame, tolerance):
    """Inspect two model-owned rows independently of any unbound copies at source positions."""
    require(
        0 <= tolerance < math.inf
        and len(bubble["labels"]) == len(bubble["raw"]) == 2
        and bubble["tag"] == "-".join(bubble["raw"]),
        "invalid source rows",
    )
    values = bubble["raw"]
    owned = {k: row for k, row in texts.items() if owner is not None and owner == row["owner"]}
    display = group_text(values, [row["value"] for row in owned.values()])
    positions = []
    for handle, value in zip(bubble["labels"], values):
        pt = ink[handle]["at"]
        predicted = [x * frame["scale"] + v for x, v in zip(pt, frame["shift"])]
        observations = []
        for key, row in texts.items():
            if row["value"] != value:
                continue
            deviation = math.dist(predicted, row["pos"]) / frame["scale"]
            observations.append(
                dict(text=key, owner=row["owner"], offset=deviation, at_source=deviation <= tolerance)
            )
        positions.append(dict(source=handle, rows=observations))
    counts = [sum(r["at_source"] for r in p["rows"]) for p in positions]
    levels = [[row["pos"][1] for row in owned.values() if row["value"] == v] for v in values]
    ordered = all(len(g) == 1 for g in levels) and levels[0][0] > levels[1][0]
    return dict(
        owner=owner,
        display=display,
        ordered=ordered,
        same_owner=owner is not None and display == "rows",
        positions=positions,
        position_matches=counts.count(1),
        ambiguous_locations=sum(n > 1 for n in counts),
        combined=[k for k, t in texts.items() if t["value"] == bubble["tag"]],
    )


def verify_labels(snapshot, side, source, reviewed, edit=None):
    """Expected owner names come solely from the earlier source observations."""
    labels = defaultdict(list)
    for t in snapshot["texts"].values():
        if t["owner"] is not None:
            labels[int(t["owner"])].append(t["value"])
    declared = defaultdict(list)
    for i, attr in snapshot["attrs"].items():
        if attr["role"] == "Symbol" and attr["tag"]:
            declared[attr["tag"]].append(int(i))

    def match(tag, rows, expected, required=True):
        records = []
        for oid in declared.get(tag, []):
            rep, model = side.links[oid]
            owned = labels.get(oid, [])
            records.append(
                dict(
                    graphic=oid,
                    model=model,
                    rep=rep,
                    kind=side.classes[model],
                    values=owned,
                    display=group_text(rows, owned)
                    if len(rows) > 1
                    else (
                        "single"
                        if owned.count(tag) == 1
                        else "duplicate"
                        if owned.count(tag) > 1
                        else "incomplete"
                    ),
                )
            )
        if required:
            require(len(records) == 1 and records[0]["kind"] in expected, "no unique typed host")
        return records

    result = {}
    for valve in source["valves"]:
        tag = valve["tag"]
        if edit and edit[0] == tag:
            tag = edit[1]
        records = match(tag, [tag], {"PIDPipingComponent"})
        require(records[0]["display"] == "single", "missing, borrowed or repeated valve caption")
        result[valve["id"]] = records
    equipment = source["receiver"]["tag"]
    if equipment.lower().startswith("%%u"):
        equipment = equipment[3:]
    result["receiver"] = match(equipment, [equipment], {"PIDProcessVessel"}, reviewed)
    if not reviewed:
        require(not result["receiver"], "ordinary run inherited a reviewed equipment")
    for n, bubble in enumerate(source["bubbles"], 1):
        scope = bubble["raw"][0] in {"PT", "TT"}
        result[f"B{n:02d}"] = match(bubble["tag"], bubble["raw"], {"PIDInstrument"}, scope)
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pid", type=Path)
    p.add_argument("snapshot", type=Path)
    p.add_argument("--verify", metavar="PLANT")
    p.add_argument("--snapshot-sha256")
    args = p.parse_args()
    if args.verify:
        require(digest(args.snapshot) == args.snapshot_sha256, "untrusted native snapshot")
        snapshot = read(args.snapshot)
        require(json.loads(json.dumps(standalone(args.pid))) == snapshot, "changed native evidence")
        side = reconcile(snapshot, args.pid, args.verify)
        print("bindings", len(side.links), "engineering unverified")
    else:
        snapshot = standalone(args.pid)
        save_new(args.snapshot, snapshot)
        print("symbols", len(snapshot["placements"]), "label links", len(snapshot["labels"]))


if __name__ == "__main__":
    main()
