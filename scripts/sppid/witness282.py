"""Independent #282 audit of frozen source annotations and sealed proof artifacts.

Source text occurrences are evidence, never a count of engineering objects.
Do not read the reference project, change a model or grant approval here.
"""

from __future__ import annotations

import argparse
import math
import re
import sys
import unicodedata
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree

import forward282 as fw
import pair282 as qa
import reconcile282 as rc

require = qa.require
SUFFIXES = qa.SUFFIXES
PATTERNS = {
    "tag": r"[A-Za-z]{1,6}-?[0-9]{4,8}[A-Za-z]?",
    "group": r"[A-Za-z]{1,6}-?[0-9]{4,8}[A-Za-z](?:/[A-Za-z])+",
    "line": r"[0-9]{2,4}-[A-Za-z]{1,6}-[0-9]{4,8}(?:-[A-Za-z0-9]{1,8}){1,4}",
    "suffix": r"[0-9]{6,8}[A-Za-z]",
    "numeric": r"[0-9]{6,8}",
}


def classify(text):
    value = unicodedata.normalize("NFKC", text).strip()
    return next((k for k, pattern in PATTERNS.items() if re.fullmatch(pattern, value)), None)


def key(text):
    """Secondary text clue only. Keep slash groups, case, suffixes and leading zeros."""
    return re.sub(r"[- ]", "", unicodedata.normalize("NFKC", text).strip())


def line_key(text):
    """Accept the explicit millimetre rendering only, retaining all line segments."""
    s = re.sub(r"^([0-9]{2,4}) mm-", r"\1-", text)
    return s if re.fullmatch(PATTERNS["line"], s) else None


PROJECT_FIELDS = {"工程编号", "项目编号", "工程号", "项目号", "工程代号", "项目代号"}


def clues(labels, number, title):
    seen = set()
    result = []
    for label in labels:
        require(isinstance(label, list) and len(label) == 8, "invalid CAD label")
        text, x, y, entity, handle, owner, attrib, layer = label
        require(
            all(isinstance(v, str) for v in (text, entity, handle, owner, attrib, layer))
            and text.strip()
            and handle.strip()
            and owner.strip()
            and entity in {"TEXT", "MTEXT", "ATTRIB"}
            and all(type(v) in (int, float) and math.isfinite(v) for v in (x, y))
            and handle not in seen,
            "invalid source occurrence",
        )
        seen.add(handle)
        if entity == "ATTRIB" and attrib.strip() in PROJECT_FIELDS:
            continue
        kind = classify(text)
        if kind and text not in (number, title):
            result.append({"kind": kind, "text": text, "handle": handle, "xy": [x, y], "entity": entity})
    return result


def compare(source, names, classes=None):
    """One record per source occurrence. Never pair duplicates by list order."""
    by_key, by_line = defaultdict(list), defaultdict(list)
    for uid, name in names.items():
        require(isinstance(name, str) and name.strip() and uid, "missing model name")
        by_key[key(name)].append(uid)
        if classes is not None and classes.get(uid) == "PIDPipeline":
            line = line_key(name)
            if line:
                by_line[line].append(uid)
    multiplicity = Counter(key(s["text"]) for s in source)
    seen, used = set(), set()
    rows = []
    for s in source:
        text = s["text"]
        require(s["kind"] in PATTERNS and classify(text) == s["kind"], "classification changed")
        require(s["handle"] not in seen, "source occurrence reused")
        seen.add(s["handle"])
        k = key(text)
        is_line = s["kind"] == "line"
        if is_line and classes is not None:
            hits = sorted(by_line.get(line_key(text), []))
        else:
            hits = sorted(by_key.get(k, []))
        if s["kind"] in {"suffix", "numeric"}:
            status = "partial"
            hits = []
        elif not hits:
            status = "absent"
        elif len(hits) > 1 or multiplicity[k] > 1:
            status = "multiple"
        elif is_line and text != names[hits[0]] and classes is not None:
            status = "unit_hint"
        else:
            status = "literal" if text == names[hits[0]] else "separator"
        used.update(hits)
        rows.append({**s, "status": status, "models": hits})
    return {"rows": rows, "unused": sorted(names.keys() - used), "approved": False}


def exposure(known, observed):
    require(known, "empty source inventory")
    return {
        "known": len(known),
        "seen": len(known & observed),
        "unseen": len(known - observed),
        "blind_verified": False,
    }


def check_links(links, live, attrs):
    require(links and len({v[0] for v in links.values()}) == len(links), "missing or duplicate OID")
    require(len({v[2] for v in links.values()}) == len(links), "repeated representation")
    for key_id, (oid, model, rid) in links.items():
        require(key_id == rid and type(oid) is int and oid > 0, "invalid representation identity")
        require(len(live.get(oid, [])) == 1, "missing or duplicate graphic")
        data = attrs.get(oid, [])
        require(
            len(data) == 1
            and len(data[0]) == 3
            and data[0][2] in {"Symbol", "Connector", "AreaBreak", "BoundedShape"}
            and tuple(data[0][:2]) == (model, rid),
            "wrong owner or representation",
        )


def proof_files(code, expected):
    require(re.fullmatch(r"F[0-9]{2}(?:-S[0-9]{3})?", code), "invalid proof ID")
    names = {code + suffix for suffix in SUFFIXES}
    require(set(expected) == names, "wrong artifact roster")
    require(
        all(isinstance(s, str) and re.fullmatch("[0-9a-f]{64}", s) for s in expected.values()), "bad digest"
    )
    return names


def membership(rows, ids, counts=(93, 1, 10)):
    require(set(rows) == ids and len(ids) == sum(counts), "incomplete sheet roster")
    require(
        Counter(v["scope"] for v in rows.values()) == dict(zip(("process", "flow", "excluded"), counts)),
        "scope drift",
    )
    return sorted(k for k, v in rows.items() if v["scope"] in ("process", "flow"))


def single(node, tag):
    children = node.findall(tag)
    require(len(children) == 1, "missing or repeated XML interface")
    return children[0]


def model_view(doc, code):
    """Independently walk XML identities, directed edges and representation owners."""
    uid = doc.get("DocUID")
    require(uid and doc.get("DocName") == code, "wrong drawing")
    nodes, representations, names, classes, edges = {}, {}, {}, {}, []
    for item in doc:
        obj = single(item, "IObject")
        token = obj.get("UID")
        require(token and token not in nodes, "duplicate or absent object ID")
        nodes[token] = item.tag
        if item.tag == "Rel":
            rel = single(item, "IRel")
            edges.append(tuple(rel.get(key) for key in ("DefUID", "UID1", "UID2")))
        elif item.tag == "PIDDrawing":
            require(token == uid, "unrelated document")
        elif item.tag == "PIDRepresentation":
            raw = single(item, "IDrawingRepresentation").get("GraphicOID")
            require(isinstance(raw, str) and re.fullmatch(r"[0-9]+", raw), "invalid graphic ID")
            representations[token] = int(raw)
        else:
            classes[token] = item.tag
            name = obj.get("Name")
            if name and name.strip():
                names[token] = name
    require(
        nodes.get(uid) == "PIDDrawing" and classes and representations, "empty model or missing drawing"
    )
    require(len(set(representations.values())) == len(representations), "graphic ID reused")
    owners, composition, business = {}, set(), []
    for definition, a, b in edges:
        require(definition and a in nodes and b in nodes, "absent relation endpoint")
        if definition == "DwgRepresentationComposition":
            require(a == uid and b in representations and b not in composition, "wrong composition")
            composition.add(b)
        elif definition == "DrawingItems":
            require(a in representations and a not in owners and b in classes, "invalid graphic ownership")
            owners[a] = b
        else:
            require(a in classes and b in classes, "invalid model endpoints")
            business.append((definition, a, b))
    require(owners.keys() == representations.keys() == composition, "orphan representation")
    require(len(business) == len(set(business)), "duplicate relationship")
    return {
        "names": names,
        "classes": classes,
        "edges": sorted(business),
        "links": {rid: (oid, owners[rid], rid) for rid, oid in representations.items()},
    }


def check_model(view, links, expected_objects, expected_relations):
    require(
        len(view["classes"]) == expected_objects
        and len(view["edges"]) == expected_relations
        and all(type(v[0]) is int for v in links.values())
        and view["links"] == {rid: tuple(data) for rid, data in links.items()},
        "disagreement on model, relationship or ownership",
    )


def check_proof(folder, token, expected, src):
    """Read actual artifacts against pinned per-sheet receipts and frozen source clues."""
    import olefile

    require(expected["rc"] == 0 and not expected["skipped"], "unsuccessful proof")
    digests = expected["files"]
    require(proof_files(token, digests) == {p.name for p in folder.iterdir()}, "unexpected files")
    for name, digest in digests.items():
        qa.check_input(folder / name, {digest}, set())
    prefix = folder / token
    pid = prefix.with_suffix(".pid")
    data_path = folder / (token + "_Data.xml")
    meta_path = folder / (token + "_Meta.xml")
    coverage = qa.load(folder / (token + "_Coverage.json"))
    data = qa.pair.data_xml(data_path)
    qa.pair.check_meta(meta_path, data, token)
    doc = ElementTree.parse(data_path).getroot()
    uid = doc.get("DocUID")
    require(
        coverage["doc_uid"] == uid
        and coverage["drawing_name"] == token
        and coverage["plant"] == doc.get("Plant"),
        "document mismatch",
    )
    view = model_view(doc, token)
    check_model(view, data["links"], expected["objects"], expected["relations"])
    check_edges(
        view,
        (
            (rel, a, b)
            for rel, a, b in data["edges"]
            if rel not in {"DrawingItems", "DwgRepresentationComposition"}
        ),
    )
    require(len(view["links"]) == expected["bindings"], "wrong representation count")
    require(
        not coverage["skipped_items"]
        and coverage["total_items_written"] == expected["objects"]
        and coverage["total_relations_written"] == expected["relations"],
        "coverage count mismatch",
    )
    with olefile.OleFileIO(pid) as ole:
        props = ole.get_userdefined_properties("\x05DocumentSummaryInformation")
        values = [row["value"] for row in props if row["property_name"] == "_SPID"]
        require(len(values) == 1 and values[0] in (uid, uid.encode("ascii")), "wrong PID drawing")
    live, attrs = rc.native_view(pid)
    check_links(view["links"], live, attrs)
    require(qa.pdf_evidence(folder / (token + ".pidplot.pdf")) == expected["pdf"], "PDF pixels changed")
    result = compare(src, view["names"], view["classes"])
    result["classes"] = dict(Counter(view["classes"].values()))
    result["model"] = qa.signature(view)
    result["counts"] = {k: len(view[k]) for k in ("names", "links", "classes", "edges")}
    result["title"] = coverage["title_block"].get("drawing_title") or ""
    result["number"] = coverage["title_block"].get("drawing_number") or ""
    for name, digest in digests.items():
        qa.check_input(folder / name, {digest}, set())
    return result


def source_view(source, rows, ids):
    """Complete all source-side extraction before consulting any generated content."""
    require(set(source) == ids, "source roster changed")
    view = {}
    for code in membership(rows, ids):
        item, row = source[code], rows[code]
        require(item["kind"] == row["scope"], "wrong source kind")
        number, title = row["source_number"], row["source_title"]
        texts = {q[0] for q in item["labels"]}
        require(number and title and number in texts and title in texts, "missing title anchor")
        view[code] = clues(item["labels"], number, title)
    return view


def check_source(item, origin, receipt):
    require(
        all(isinstance(origin[k], str) and re.fullmatch("[0-9a-f]{64}", origin[k]) for k in ("dwg", "dxf"))
        and item["kind"] == origin["kind"]
        and item["input"] == origin["dxf"]
        and receipt["input"] == origin["dwg"],
        "wrong DWG, derived DXF or source kind",
    )


def capture(path, origin):
    """Extract original CAD text and locations before opening any results or references."""
    import ezdxf

    digest = origin["dxf"]
    qa.check_input(path, {digest}, set())
    drawing = ezdxf.readfile(qa.regular(path))
    space = drawing.modelspace()
    require(len(space) == origin["count"], "wrong entity census")
    labels = []
    for entity in space:
        kind = entity.dxftype()
        parts = entity.attribs if kind == "INSERT" else [entity] if kind in ("TEXT", "MTEXT") else []
        for part in parts:
            text = part.plain_text().strip()
            if not text:
                continue
            pt = part.dxf.insert
            if kind == "TEXT":
                alignment = part.dxf.get("align_point")
                if alignment is not None and (alignment.x or alignment.y):
                    pt = alignment
            tag = part.dxf.get("tag", "") if kind == "INSERT" else ""
            labels.append(
                [text, pt.x, pt.y, part.dxftype(), part.dxf.handle, entity.dxf.handle, tag, part.dxf.layer]
            )
    require(labels and qa.sha(qa.regular(path)) == digest, "empty or changed source")
    require(len({v[4] for v in labels}) == len(labels), "duplicate CAD text handle")
    return {"kind": origin["kind"], "n": len(space), "labels": labels, "input": digest}


def validate_roster(lock, rows, source):
    require(not lock.get("approved") and not lock.get("blind_verified"), "unexpected approval")
    sheets = lock["sheets"]
    require(
        set(rows) == set(sheets) == set(source) == set(lock["reserved"])
        and len(rows) == len(lock["reserved"]),
        "wrong or duplicate inventory",
    )
    allowed = {
        "process": "process",
        "flow": "flow",
        "balance": "excluded",
        "principle": "excluded",
        "legend": "excluded",
    }
    for code, item in source.items():
        kind = item["kind"]
        require(
            kind in allowed
            and sheets[code]["kind"] == kind
            and rows[code]["scope"] == allowed[kind]
            and item["n"] == sheets[code]["count"],
            "unconfirmed scope or entity count",
        )


def collect(args):
    qa.disjoint([args.lock, args.derived, args.out])
    require(not qa.corpus.checked(args.out).exists(), "new source output required")
    lock = qa.pinned(args.lock, args.lock_sha)
    sheets = lock["sheets"]
    require(
        len(sheets) == 104
        and set(sheets) == set(lock["reserved"])
        and len(lock["reserved"]) == 104
        and not lock["approved"]
        and not lock["blind_verified"],
        "invalid lock",
    )
    root = qa.corpus.checked(args.derived)
    roster = {code + ".dxf" for code in sheets}
    qa.exact_names(root, roster)
    captured = {}
    for code, origin in sorted(sheets.items()):
        require(re.fullmatch(r"F01|F0[234]-S[0-9]{3}", code), "invalid sheet code")
        require(origin["dxf"] not in lock["denied"], "reference source")
        captured[code] = capture(root / (code + ".dxf"), origin)
    qa.exact_names(root, roster)
    require(qa.sha(qa.regular(args.lock)) == args.lock_sha, "changed lock")
    qa.save(args.out, captured)
    require(qa.load(args.out) == captured, "source readback failed")
    print("source records", len(captured))
    return 0


def check_edges(view, expected):
    require(Counter(view["edges"]) == Counter(expected), "business relationship changed")


def audit(source, scope, evidence, lock, proof, batch):
    require(scope["approved"] is False and scope["blind_verified"] is False, "unexpected approval")
    require(evidence["approved"] is False and evidence["blind_verified"] is False, "untrusted release")
    rows = scope["rows"]
    known = set(rows)
    require(set(evidence["rows"]) == known | {"Pilot"} and "Pilot" not in known, "wrong proof roster")
    validate_roster(lock, rows, source)
    require(all(k == "F01" or re.fullmatch(r"F0[234]-S[0-9]{3}", k) for k in known), "bad sheet ID")
    for code, item in source.items():
        check_source(item, lock["sheets"][code], evidence["rows"][code]["proof" + batch])
    source_hits = source_view(source, rows, known)
    output = {}
    for code, occurrences in source_hits.items():
        routes = evidence["rows"][code]
        receipt = routes["proof" + batch]
        require(receipt == routes["proof1"] == routes["proof2"], "unstable output")
        require(not fw.compare(code, routes), "inconsistent forward evidence")
        result = check_proof(proof / code / "out", code, receipt, occurrences)
        require(result["number"] == rows[code]["source_number"], "number not supported by source")
        require(
            (not result["title"]) == (rows[code]["output_title"] == "missing")
            and result["title"] == (receipt["title_block"].get("drawing_title") or ""),
            "title differs from sealed report",
        )
        output[code] = result
    return {
        "rows": output,
        "approved": False,
        "source": qa.signature(source),
        "lock": qa.signature(lock),
        "scope": qa.signature(scope),
        "proof": qa.signature(evidence),
        "exposure": exposure(known, set(evidence["rows"])),
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    argv = sys.argv[1:] if argv is None else argv
    if argv[:1] == ["collect"]:
        parser.add_argument("--lock", type=Path, required=True)
        parser.add_argument("--lock-sha", required=True)
        parser.add_argument("--derived", type=Path, required=True)
        parser.add_argument("--out", type=Path, required=True)
        try:
            return collect(parser.parse_args(argv[1:]))
        except (ValueError, OSError, KeyError, IndexError, TypeError, AttributeError):
            print("invalid source capture", file=sys.stderr)
            return 2
    inputs = ("source", "scope", "evidence", "lock")
    for name in inputs:
        parser.add_argument("--" + name, type=Path, required=True)
        parser.add_argument("--" + name + "-sha", required=True)
    parser.add_argument("--proof", type=Path, required=True)
    parser.add_argument("--batch", choices=("1", "2"), required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        files = [(getattr(args, k), getattr(args, k + "_sha")) for k in inputs]
        qa.disjoint([*(p for p, _ in files), args.proof, args.out])
        require(not qa.corpus.checked(args.out).exists(), "new output required")
        require(args.proof.name == "proof" + args.batch, "wrong batch")
        docs = [qa.pinned(p, h) for p, h in files]
        result = audit(*docs, qa.corpus.checked(args.proof), args.batch)
        require(all(qa.sha(qa.regular(p)) == h for p, h in files), "input drift")
        qa.save(args.out, result)
        require(qa.load(args.out) == result, "output readback failed")
        print("verified", len(result["rows"]), "sheets, unsigned diagnostic")
        return 1
    except (ValueError, OSError, KeyError, TypeError, IndexError, AttributeError, ElementTree.ParseError):
        print("invalid or inconsistent input", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
