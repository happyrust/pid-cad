"""Read-only #282 follow-up: identify candidates without authorizing release."""

from __future__ import annotations

import argparse
import io
import re
import sys
import unicodedata
import zipfile
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree as ET

import pair282 as qa

require = qa.require


def by_key(rows, key):
    out = {}
    for row in rows:
        uid = row[key]
        require(isinstance(uid, str) and uid.strip() and uid not in out, "ambiguous or missing key")
        out[uid] = row
    return out


def words(values):
    return {
        t
        for v in values
        if (t := re.sub(r"[\W_]+", "", unicodedata.normalize("NFKC", v)).upper()) and len(t) >= 3
    }


def resolve(frames, refs, records, earlier):
    """Keep an old candidate only for comparison when registered numbers conflict."""
    lookup = by_key(records, "SP_ID")
    require(
        len(lookup) == len(refs) and set(lookup) == {r["uid"] for r in refs.values()},
        "registry and reference identity sets differ",
    )
    numbers, loose = defaultdict(list), defaultdict(list)
    for token, ref in refs.items():
        raw = lookup[ref["uid"]]["DRAWINGNUMBER"]
        require(isinstance(raw, str) and raw.strip(), "missing registry number")
        numbers[raw].append(token)
        loose[raw.replace("-", "")].append(token)
    inverse = defaultdict(list)
    matches = {}
    for token, frame in frames.items():
        num = frame.get("number") or ""
        exact = numbers.get(num, [])
        options = exact or loose.get(num.replace("-", ""), [])
        old = earlier.get(token)
        flags = {"revision_pending"}
        target = None
        if frame["kind"] != "process":
            basis = "scope_pending"
            flags.add(basis)
        elif len(options) > 1:
            basis = "ambiguous"
            flags.add(basis)
        elif len(options) == 1:
            target = options[0]
            basis = "exact" if exact else "separator"
            if not exact:
                flags.add("separator_review")
            if old and old != target:
                flags.add("changed_candidate")
        elif old and old in refs and num:
            basis = "number_conflict"
            flags.add(basis)
        else:
            basis = "unmatched"
            flags.add(basis)
        support = 0
        if target:
            reference = refs[target]
            support = len(words(frame["labels"]) & words(reference["labels"]))
            if support < 2:
                flags.add("content_pending")
            flags.update(reference.get("issues", []))
            inverse[target].append(token)
        matches[token] = {
            "ref": target,
            "basis": basis,
            "old": old,
            "number_options": sorted(options),
            "common_text": support,
            "flags": sorted(flags),
            "approved": False,
        }
    for group in inverse.values():
        if len(group) > 1:
            for token in group:
                matches[token]["flags"].append("shared")
    return matches


def owner_rule(typ, rid, model, published, cls, edges, mates, model_class):
    """Secondary diagnostic only. Never rewrite either identity or infer a physical connection."""
    if not all((typ, rid, model, published, cls)):
        return "owner_conflict"
    if typ == "46":
        names = {
            "PipeRun": ("PIDPipingBranchPoint", "Piping"),
            "SignalRun": ("PIDSignalBranchPoint", "Signal"),
        }
        expected, prefix = names.get(model_class, (None, None))
        if cls != expected or published != rid + ".BPT":
            return "owner_conflict"
        allowed = {prefix + suffix for suffix in ("TapOrFitting", "End1Conn", "End2Conn")}
        related = [
            (role, left, right)
            for role, left, right in edges
            if {left, right} == {published, model} and role in allowed
        ]
        if len(related) != 1 or related[0][1:] != (published, model):
            return "owner_conflict"
        return "branch"
    if typ == "39":
        mate = mates.get(model)
        if (
            cls != "PIDBranchPoint"
            or not mate
            or mate == model
            or mates.get(mate) != model
            or published != min(model, mate)
        ):
            return "owner_conflict"
        return "direct" if published == model else "paired_opc"
    return "direct" if typ in ("9", "13") and published == model else "owner_conflict"


FIELDS = {
    "drawing": "SP_ID NAME DRAWINGNUMBER REVISION VERSION",
    "representation": "SP_ID SP_DRAWINGID SP_MODELITEMID GRAPHICOID REPRESENTATIONTYPE",
    "modelitem": "SP_ID ITEMTYPENAME",
    "opc": "SP_ID SP_PAIREDWITHID",
}
CENSUS = {"drawing": 94, "representation": 81187, "modelitem": 89017, "opc": 1770}


def project(archive, table, count):
    """Read a bounded SavePlant table. Repair only known exporter syntax defects."""
    name = f"sppid/t_{table}_0.xml"
    hits = [e for e in archive.infolist() if e.filename.casefold() == name]
    require(len(hits) == 1 and 0 < hits[0].file_size <= 128 * 1024**2, "bad or ambiguous backup table")
    fields = FIELDS[table].split()
    items = []
    with archive.open(hits[0]) as raw, io.TextIOWrapper(raw, encoding="utf-16") as stream:
        require(stream.readline().strip() == "<DATA>", "bad SavePlant header")
        for line in stream:
            line = line.strip()
            if line == "</DATA>":
                require(not stream.read().strip() and len(items) == count, "trailing or incomplete table")
                return by_key(items, "SP_ID")
            if not line:
                continue
            require(
                line.startswith("<ROW ") and line.endswith("/>") and len(items) < count, "bad table row"
            )
            row = re.sub(r"^(<ROW\s+XmlRowID=)(\d+)(?=\s)", r"\1'\2'", line)
            row = re.sub(r"&(?!#\d+;|#x[\da-fA-F]+;|amp;|apos;|quot;|lt;|gt;)", "&amp;", row)
            try:
                node = ET.fromstring(row)
            except ET.ParseError as exc:
                raise ValueError("bad XML row") from exc
            parsed = {k.upper(): None if v == "{null}" else v for k, v in node.attrib.items()}
            require(
                len(parsed) == len(node.attrib)
                and not len(node)
                and parsed.get("XMLROWID") == str(len(items) + 1)
                and set(fields) <= parsed.keys(),
                "missing fields or nonconsecutive rows",
            )
            items.append({k: parsed[k] for k in fields})
    raise ValueError("missing table end")


def read_registry(packs):
    require(len(packs) == 2 and qa.sha(packs[0]) != qa.sha(packs[1]), "expected different backup packages")
    results = []
    for path in packs:
        with zipfile.ZipFile(qa.regular(path)) as archive:
            if any(v.filename.casefold() == "sppid/t_drawing_0.xml" for v in archive.infolist()):
                results.append({k: project(archive, k, n) for k, n in CENSUS.items()})
    require(len(results) == 1, "expected one SavePlant snapshot")
    return results[0]


def reverse_kind(typ, model_class, live_type, item_type):
    if typ == "13" and live_type == 250 and item_type == "Symbol":
        return {"PipeRun": "pipe_aux", "SignalRun": "signal_aux"}.get(model_class, "unexpected")
    if (typ, model_class, live_type, item_type) == ("200", "PipeRun", 206, "Symbol"):
        return "pipe_symbol"
    if (
        typ == "45"
        and model_class == "AreaBreak"
        and live_type == 132
        and item_type in ("AreaBreak", "BoundedShape")
    ):
        return "area_break"
    return "unexpected"


def identity_class(typ, graphic, role, model, cls):
    if typ == "9":
        return (
            graphic == 250
            and role == "Connector"
            and (model, cls) in {("PipeRun", "PIDPipingConnector"), ("SignalRun", "PIDSignalConnector")}
        )
    if typ == "46":
        return graphic == 94 and role == "Symbol"
    if typ == "39":
        return graphic == 206 and role == "Symbol" and model == "OPC"
    if typ != "13" or role != "Symbol":
        return False
    if graphic == 250:
        return model == "PipeRun" and cls == "PIDPipingConnector"
    expected = {
        "Instrument": {"PIDInstrument", "PIDInlineInstrument", "PIDControlSystemFunction"},
        "PipingComp": {"PIDPipingComponent"},
        "ItemNote": {"PIDNote"},
        "Nozzle": {"PIDNozzle"},
        "Mechanical": {"PIDMechanicalEquipment"},
        "Vessel": {"PIDProcessVessel"},
        "EquipmentOther": {"PIDProcessEquipment"},
        "Exchanger": {"PIDHeatTransferEquipment"},
        "Valve": {"PIDValve"},
    }
    return graphic == 206 and cls in expected.get(model, set())


def audit_links(data, table, live, attrs, mates, models):
    """Match by document, representation UID, graphic OID and owner, preserving both directions."""
    edges = defaultdict(list)
    for edge in data["edges"]:
        edges[frozenset(edge[1:])].append(edge)
    forward = Counter()
    reverse = Counter()
    notices = []
    recorded = set()
    for rid, (oid, published, rep) in data["links"].items():
        require(oid not in recorded and rid == rep, "duplicate graphic or detached representation")
        recorded.add(oid)
        row = table.get(rid)
        attributes = attrs.get(oid, [])
        if not row or str(oid) != row["GRAPHICOID"]:
            state = "registry_conflict"
        elif len(live.get(oid, [])) != 1:
            state = "missing_graphic"
        elif len(attributes) != 1 or attributes[0][:2] != (row["SP_MODELITEMID"], rid):
            state = "attribute_conflict"
        elif not identity_class(
            row["REPRESENTATIONTYPE"],
            live[oid][0],
            attributes[0][2],
            models.get(row["SP_MODELITEMID"]),
            data["kinds"][published],
        ):
            state = "role_conflict"
        else:
            model = row["SP_MODELITEMID"]
            state = owner_rule(
                row["REPRESENTATIONTYPE"],
                rid,
                model,
                published,
                data["kinds"][published],
                edges.get(frozenset((model, published)), []),
                mates,
                models.get(model),
            )
        forward[state] += 1
        if state != "direct":
            notices.append([rid, oid, state])
    seen = set(data["links"])
    for oid, items in attrs.items():
        if oid in recorded:
            continue
        for mid, rid, role in items:
            reg = table.get(rid)
            if reg and reg["GRAPHICOID"] == str(oid):
                seen.add(rid)
            typ = reg["REPRESENTATIONTYPE"] if reg else None
            if (
                not reg
                or reg["SP_MODELITEMID"] != mid
                or reg["GRAPHICOID"] != str(oid)
                or len(items) != 1
                or len(live.get(oid, [])) != 1
            ):
                state = "unexpected"
            else:
                state = reverse_kind(typ, models.get(mid), live[oid][0], role)
            reverse[state] += 1
            notices.append([rid, oid, state])
    # Count from the registry too. Iterating only native rows misses a deleted
    # auxiliary graphic when it was never bound by the published document.
    annotations = 0
    for rid, reg in table.items():
        if reg["REPRESENTATIONTYPE"] == "12":
            require(reg["SP_MODELITEMID"] is None and rid not in seen, "invalid annotation")
            annotations += 1
        elif rid not in seen:
            reverse["missing_attribute"] += 1
            notices.append([rid, int(reg["GRAPHICOID"]), "missing_attribute"])
    return {
        "forward": dict(forward),
        "reverse": dict(reverse),
        "annotations": annotations,
        "notices": notices,
        "approved": False,
    }


def native_view(path):
    """Only root graphic records and live P&IDAttributes rows carry this drawing's IDs."""
    import olefile

    live = defaultdict(list)
    attrs = defaultdict(list)
    with olefile.OleFileIO(qa.regular(path)) as doc:
        for stream in doc.listdir():
            name = stream[0]
            if len(stream) != 1 or not re.fullmatch(
                r"Sheet\d+|PSMcluster\d+|Unclustered Dynamic Attributes", name
            ):
                continue
            raw = doc.openstream(stream).read()
            require(raw[:4] == bytes.fromhex("44f5906c"), "unexpected cluster header")
            for typ, body in qa.live_records(raw):
                if name.startswith("Sheet") and len(body) >= 4:
                    live[int.from_bytes(body[:4], "little")].append(typ)
                if typ != 0x89 or not body[25:].startswith(b"P&IDAttributes\0"):
                    continue
                item = qa.attribute_identity(body)
                if not item:
                    continue
                oid, mid, rid = item
                role = drawing_role(body)
                if role in ("Symbol", "Connector", "AreaBreak", "BoundedShape"):
                    attrs[oid].append((mid, rid, role))
    return live, attrs


def drawing_role(body):
    import struct

    at = 20 + int.from_bytes(body[22:24], "little")
    found = []
    while at + 4 <= len(body):
        typ, n = struct.unpack_from("<HH", body, at)
        if n < 6 or typ not in (0x8010, 3, 11) or at + n > len(body):
            break
        if typ == 0x8010:
            key, _, value = body[at + 5 : at + n].partition(b"\0")
            if key == b"DrawingItemType":
                require(value.endswith(b"\0") and b"\0" not in value[:-1], "bad item type")
                found.append(value[:-1].decode("ascii"))
        at += n
    require(len(found) <= 1, "duplicate item type")
    return found[0] if found else ""


def group_registry(tables):
    """Separate the backup's sentinel drawing 0. Never use a detached object as a live graphic."""
    grouped = {uid: {} for uid in tables["drawing"]}
    oids = {uid: set() for uid in grouped}
    attached, detached = set(), set()
    for rid, row in tables["representation"].items():
        doc, mid = row["SP_DRAWINGID"], row["SP_MODELITEMID"]
        graphic, typ = row["GRAPHICOID"], row["REPRESENTATIONTYPE"]
        require(doc in grouped or doc == "0", "unregistered drawing")
        if typ != "12":
            require(mid in tables["modelitem"], "unknown model item")
        if doc == "0":
            require(typ in {"39", "13"}, "unexpected detached role")
        else:
            require(
                isinstance(graphic, str)
                and re.fullmatch(r"[1-9][0-9]*", graphic)
                and graphic not in oids[doc],
                "missing or duplicate drawing graphic",
            )
            oids[doc].add(graphic)
            grouped[doc][rid] = row
        if typ == "39":
            require(
                tables["modelitem"][mid]["ITEMTYPENAME"] == "OPC"
                and mid not in attached
                and mid not in detached,
                "invalid OPC representation",
            )
            if doc == "0":
                require(graphic is None, "detached OPC has a graphic")
                detached.add(mid)
            else:
                attached.add(mid)
    mates = tables["opc"]
    require(set(mates) == attached | detached, "incomplete OPC representations")
    for mid, row in mates.items():
        mate = row["SP_PAIREDWITHID"]
        require(
            mate in (detached if mid in attached else attached) and mates[mate]["SP_PAIREDWITHID"] == mid,
            "nonreciprocal OPC",
        )
    return grouped


def gather_links(refs, root, tables):
    """Project each drawing independently. Keep attributes that were not published."""
    grouped = group_registry(tables)
    mates = {k: v["SP_PAIREDWITHID"] for k, v in tables["opc"].items()}
    models = {k: v["ITEMTYPENAME"] for k, v in tables["modelitem"].items()}
    audit = {}
    for key, ref in refs.items():
        pid = qa.regular(root / ref["path"])
        require(pid.is_relative_to(root) and qa.sha(pid) == ref["pid"], "untrusted PID")
        data = qa.regular(pid.with_name(pid.stem + "_Data.xml"))
        meta = qa.regular(pid.with_name(pid.stem + "_Meta.xml"))
        require(qa.sha(data) == ref["Data"] and qa.sha(meta) == ref["Meta"], "untrusted XML")
        doc = qa.pair.data_xml(data, native=True)
        uid = doc["header"]["DocUID"]
        require(uid == ref["uid"] and uid in grouped, "document mismatch")
        qa.verify_project_pid(pid, uid)
        qa.ob.identity(qa.ob.xml_bytes(data.read_bytes()), qa.ob.xml_bytes(meta.read_bytes()))
        graph, attrs = native_view(pid)
        audit[key] = audit_links(doc, grouped[uid], graph, attrs, mates, models)
        require(
            qa.sha(pid) == ref["pid"] and qa.sha(data) == ref["Data"] and qa.sha(meta) == ref["Meta"],
            "reference changed during review",
        )
    return audit


def validate_inventory(catalog, lock):
    """Reject partial lists before using them to detect reused drawings."""
    require(
        isinstance(catalog, dict)
        and isinstance(lock, dict)
        and lock["contract"] == "issue282-1"
        and lock["catalog"] == qa.signature(catalog),
        "unrelated corpus",
    )
    require(lock["approved"] is False and lock["blind_verified"] is False, "wrong evidence stage")
    for key, count in qa.inventory_sizes(catalog).items():
        require(
            len(catalog[key]) == count
            and all(
                re.fullmatch("[0-9a-f]{64}", r["sha256"]) and isinstance(r["size"], int) and r["size"] >= 0
                for r in catalog[key]
            ),
            "invalid source inventory",
        )
    sheets = lock["sheets"]
    require(len(sheets) == 104 and sorted(sheets) == sorted(lock["reserved"]), "incomplete frame list")
    pilot = set(lock["pilot"].values())
    parents = {row["parent"] for row in sheets.values()}
    derived = {row[k] for row in sheets.values() for k in ("dwg", "dxf")}
    require(
        lock["pilot"].keys() == {"dwg", "dxf"}
        and len(pilot) == 2
        and len(parents) == 4
        and len(derived) == 208
        and all(re.fullmatch("[0-9a-f]{64}", x) for x in derived),
        "invalid source or split identifiers",
    )
    forbidden = set()
    for key, raw in (("1", pilot), ("2", parents)):
        seen = {r["sha256"] for r in catalog[key] if r["size"]}
        require(raw <= seen, "unrelated source or parent")
        forbidden.update(seen - raw)
    require(
        forbidden and set(lock["denied"]) == forbidden and forbidden.isdisjoint(derived | pilot | parents),
        "incomplete reference exclusion list",
    )


def check_dossier(prior, pins):
    """Verify independent #282 first-round evidence and source-only observations before comparing."""
    expected = {
        "frozen/inputs.json",
        "frozen/lock.json",
        "reports/pair-A-1.json",
        "reports/pair-A-2.json",
        "reports/direct-frame-records.json",
    }
    require(isinstance(pins, dict) and pins.keys() == expected, "missing prior evidence")
    records = {k: qa.pinned(prior / k, pins[k]) for k in sorted(expected)}
    a = records["reports/pair-A-1.json"]
    require(qa.signature(a) == qa.signature(records["reports/pair-A-2.json"]), "prior pair reports differ")
    catalog = records["frozen/inputs.json"]
    lock = records["frozen/lock.json"]
    validate_inventory(catalog, lock)
    require(a["candidates"]["approved"] is False, "wrong evidence stage")
    frames = records["reports/direct-frame-records.json"]
    require(
        frames == a["frames"] and frames.keys() == lock["sheets"].keys() and len(frames) == 104,
        "unexpected range of drawings",
    )
    for k, row in frames.items():
        pin = lock["sheets"][k]
        frame = {name: value for name, value in row.items() if name not in ("labels", "parent")}
        require(
            qa.signature(frame) == pin["frame"] and row["parent"] == pin["parent"],
            "source frame or parent mismatch",
        )
    require(
        sum(row["kind"] == "process" for row in frames.values()) == 93 and len(a["references"]) == 94,
        "wrong scope",
    )
    require(
        all(row["approved"] is False for row in a["candidates"]["sheets"].values())
        and all(row["approved"] is False for row in a["references"].values()),
        "untrusted release decision",
    )
    old = {k: v["ref"] for k, v in a["candidates"]["sheets"].items()}
    require(old.keys() == frames.keys(), "missing historical decision")
    return catalog, frames, a["references"], old


def alias_map(frames, refs, tables, previous, artifacts):
    lookup = by_key(tables["drawing"].values(), "SP_ID")
    witnesses = {}
    for k, v in refs.items():
        uid = v["uid"]
        require(uid in lookup and lookup[uid]["NAME"] == v["title"], "wrong registry or drawing")
        # The frozen SavePlant snapshot has neither field. A populated value
        # signals a different batch, not authorization to reuse these results.
        require(
            lookup[uid]["VERSION"] is None and lookup[uid]["REVISION"] is None,
            "changed version or revision",
        )
        witnesses[k] = dict(v, labels=artifacts[k]["pdf_words"])
    result = resolve(frames, witnesses, list(lookup.values()), previous)
    for k, item in result.items():
        if not item["ref"]:
            continue
        number = frames[k]["number"]
        require(number in frames[k]["labels"], "source number not found in original view")
        ref = item["ref"]
        proof = artifacts[ref]
        item["dxf_words"] = len(words(frames[k]["labels"]) & words(proof["labels"]))
        item["registered_number"] = lookup[refs[ref]["uid"]]["DRAWINGNUMBER"]
        item["revision_label"] = qa.compare_revision(frames[k].get("revision"), refs[ref].get("revision"))
        if item["revision_label"] != "same_label":
            item["flags"].append(item["revision_label"])
    return result


def rebind_catalog(original, updated):
    """Link the current seven-item pilot inventory to the exact archived campaign."""
    require(
        qa.inventory_sizes(updated)["1"] == 7
        and updated["retired_copy"]["previous"] == qa.signature(original),
        "unrelated previous inventory",
    )
    return updated


def review(prior, roots, pins, *, current=None):
    qa.disjoint([prior, *roots.values()])
    catalog, frames, refs, earlier = check_dossier(prior, pins)
    if current is not None:
        catalog = rebind_catalog(catalog, current)
    qa.verify_sources(catalog, roots)
    tables = read_registry([roots["3"] / row["rel"] for row in catalog["3"]])
    old = qa.pinned(prior / "reports/pair-A-1.json", pins["reports/pair-A-1.json"])
    companions = old["exports"]["companion"]
    assets = old["exports"]["artifacts"]
    require(companions.keys() == refs.keys() and len(assets) == len(refs), "companion scope differs")
    pictures = {}
    for k, row in companions.items():
        require(
            len(row["candidates"]) == 1 and row["status"] in ("alias", "exact"), "unverified export alias"
        )
        pictures[k] = assets[row["candidates"][0]]
    require({row["candidates"][0] for row in companions.values()} == assets.keys(), "reused export alias")
    rows = alias_map(frames, refs, tables, earlier, pictures)
    links = gather_links(refs, roots["2"], tables)
    qa.verify_sources(catalog, roots)
    require(all(qa.sha(qa.regular(prior / k)) == v for k, v in pins.items()), "input drift")
    for k, record in links.items():
        registry = tables["drawing"][refs[k]["uid"]]
        record.update(
            frames=sorted(n for n, v in rows.items() if v["ref"] == k),
            number=registry["DRAWINGNUMBER"],
            version=registry["VERSION"],
            revision=registry["REVISION"],
        )
    inventory = Counter(row["basis"] for row in rows.values())
    forward = sum((Counter(x["forward"]) for x in links.values()), Counter())
    reverse = sum((Counter(x["reverse"]) for x in links.values()), Counter())
    detached = Counter(
        row["REPRESENTATIONTYPE"] for row in tables["representation"].values() if row["SP_DRAWINGID"] == "0"
    )
    return {
        "source": qa.signature(pins),
        "annotations": sum(x["annotations"] for x in links.values()),
        "detached": dict(detached),
        "version_missing": sum(r["version"] is None for r in links.values()),
        "revision_missing": sum(r["revision"] is None for r in links.values()),
        "sheets": rows,
        "references": links,
        "counts": dict(inventory),
        "forward": dict(forward),
        "reverse": dict(reverse),
        "approved": False,
        "blind_verified": False,
    }


def screen_sources(root, catalog, lock):
    """Inventory a prospective DWG batch without opening any answer or interpreting CAD.

    Only exact byte reuse can be detected here. Family separation, absence of
    prior exposure and independent custody still require separate evidence.
    """
    known = {row["sha256"] for key in ("1", "2", "3") for row in catalog[key]}
    known.update(lock["pilot"].values())
    known.update(lock["denied"])
    for row in lock["sheets"].values():
        known.update(row[k] for k in ("dwg", "dxf", "parent") if k in row)
    paths = list(qa.corpus.files(root))
    require(paths and all(p.suffix.lower() == ".dwg" for p in paths), "DWG originals only")
    seen = set()
    files, overlap = [], []
    for path in paths:
        with qa.regular(path).open("rb") as handle:
            require(re.fullmatch(rb"AC[0-9]{4}", handle.read(6)), "not a DWG header")
        rel = path.relative_to(root).as_posix()
        digest = qa.sha(path)
        require(digest not in seen, "duplicate candidate content")
        seen.add(digest)
        files.append({"rel": rel, "size": path.stat().st_size, "sha256": digest})
        if digest in known:
            overlap.append(rel)
    require(
        paths == list(qa.corpus.files(root))
        and all(qa.sha(qa.regular(root / f["rel"])) == f["sha256"] for f in files),
        "candidate drift",
    )
    return {"files": files, "overlap": overlap, "approved": False, "blind_verified": False}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("prior", "pins", "out"):
        parser.add_argument("--" + key, required=True, type=Path)
    for key in ("sq1", "sq2", "sq3"):
        parser.add_argument("--" + key, type=Path)
    parser.add_argument(
        "--screen-dwg",
        type=Path,
        help="Instead of SQ1–3, screen a separate DWG-only directory for known byte copies",
    )
    parser.add_argument(
        "--current-index", type=Path, help="Pinned, re-catalogued inventory after pilot copy retirement"
    )
    parser.add_argument("--current-sha")
    parser.add_argument("--pins-sha", required=True, help="Externally recorded SHA-256 of the pins JSON")
    args = parser.parse_args(argv)
    try:
        prior = qa.corpus.checked(args.prior)
        out = qa.corpus.checked(args.out)
        require(not out.exists(), "new output required")
        roots = {str(i): p for i, p in enumerate((args.sq1, args.sq2, args.sq3), 1) if p}
        require(
            bool(args.current_index) == bool(args.current_sha), "current catalog requires external digest"
        )
        if args.screen_dwg:
            require(not args.current_index, "screen from the complete historical freeze")
            require(not roots, "separate holdout from source and reference trees")
            qa.disjoint([args.screen_dwg, prior, args.pins, out])
        else:
            require(len(roots) == 3, "supply all three source groups")
            roots = {k: qa.corpus.checked(v) for k, v in roots.items()}
            qa.disjoint([*roots.values(), prior, args.pins, out])
        pins = qa.pinned(args.pins, args.pins_sha)
        require(isinstance(pins, dict), "invalid pins")
        if args.screen_dwg:
            catalog = qa.pinned(prior / "frozen/inputs.json", pins["frozen/inputs.json"])
            lock = qa.pinned(prior / "frozen/lock.json", pins["frozen/lock.json"])
            validate_inventory(catalog, lock)
            result = screen_sources(qa.corpus.checked(args.screen_dwg), catalog, lock)
            result["source"] = qa.signature(pins)
        elif args.current_index:
            qa.disjoint([*roots.values(), prior, args.pins, args.current_index, out])
            current = qa.pinned(args.current_index, args.current_sha)
            result = review(prior, roots, pins, current=current)
            require(qa.sha(qa.regular(args.current_index)) == args.current_sha, "changed current index")
            result["current_index"] = args.current_sha
        else:
            result = review(prior, roots, pins)
        require(qa.pinned(args.pins, args.pins_sha) == pins, "receipt drift")
        qa.save(out, result)
        require(qa.load(out) == result, "unreadable evidence")
        if args.screen_dwg:
            print("screened", len(result["files"]), "known copies", len(result["overlap"]))
        else:
            print("sheets", result["counts"], "owners", result["forward"], "reverse", result["reverse"])
        # No professional signature or independent holdout is supplied by this diagnostic.
        return 1
    except (
        ValueError,
        AttributeError,
        KeyError,
        TypeError,
        OSError,
        IndexError,
        zipfile.BadZipFile,
        ET.ParseError,
        RuntimeError,
    ) as e:
        print("invalid evidence", type(e).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
