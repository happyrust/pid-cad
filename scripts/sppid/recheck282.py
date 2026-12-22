"""Issue 282: independently recheck sealed drawings without loading a hand-drawn answer.

This is a diagnostic. It never certifies engineering acceptance or blind status.
"""

from __future__ import annotations

import argparse
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree

import olefile
import pair282 as qa
import reconcile282 as rc
import rules282 as rules
import witness282 as witness

require = qa.require
ENDS = {"PipingEnd1Conn", "PipingEnd2Conn", "PipingTapOrFitting"}


def paths(edges):
    """Build a reverse index from XML edges, retaining multiplicity and unlabeled ends."""
    owners, ports, connectors, pipelines = (defaultdict(list) for _ in range(4))
    for relation, first, second in edges:
        require(first and second and relation, "missing identity")
        if relation == "PipingPortComposition":
            owners[first].append(second)
            ports[second].append(first)
        elif relation in ENDS:
            connectors[first].append((relation, second))
        elif relation == "PipingConnectors":
            pipelines[first].append(second)
    result = {}
    for uid, items in ports.items():
        sides = []
        conflict = len(items) > 2
        for port in sorted(set(items)):
            conflict |= len(owners[port]) != 1 or len(connectors[port]) > 1
            for rel, segment in sorted(connectors[port]):
                lines = pipelines[segment]
                conflict |= len(lines) > 1
                sides.append([port, rel, segment, lines[0] if len(lines) == 1 else None])
        if conflict:
            state = "multiple"
        elif len(sides) < 2:
            state = "one" if sides else "none"
        else:
            taps = sum(rel == "PipingTapOrFitting" for _, rel, _, _ in sides)
            same = sides[0][2] == sides[1][2]
            if taps == 2:
                state = "inline" if same else "separate_taps"
            elif taps:
                state = "mixed"
            else:
                state = "same_segment" if same else "distinct"
        result[uid] = {
            "state": state,
            "line_ids": [x[3] for x in sides],
            "sides": sides,
            "ports": sorted(set(items)),
        }
    return result


def tag_index(positions):
    index = defaultdict(list)
    seen = set()
    for loc in positions:
        handle = loc["handle"]
        require(handle and handle not in seen, "repeated source handle")
        seen.add(handle)
        key = rules.tag_key(loc["text"].strip())
        if key:
            index[key].append(handle)
    return dict(index)


def title_state(source, reported, labels):
    number = source["number"]
    title = source["title"]
    require(number and title and number in labels and title in labels, "missing source text")
    require(reported.get("drawing_number") == number, "drawing number changed")
    name = reported.get("drawing_title", "")
    if name is None:
        name = ""
    require(isinstance(name, str), "bad title")
    if not name.strip():
        return "missing"
    require(
        name == title or (name.endswith(" " + title) and name[: -(len(title) + 1)] in labels),
        "unsupported title",
    )
    return "present"


def defects(path, hits, model, diameter, graphics):
    flags = []
    if path["state"] != "distinct":
        flags.append("connection")
    elif len(path["line_ids"]) != 2 or not all(path["line_ids"]):
        flags.append("line")
    if not diameter.strip():
        flags.append("diameter")
    if len(graphics) != 1:
        flags.append("drawing")
    if hits != 1:
        flags.append("tag")
    if not model.strip():
        flags.append("type")
    return flags


def exposure_set(lock, roster, additional):
    require(lock["sheets"] and roster and additional, "empty exposure inventory")
    digests = set(additional) | set(lock["pilot"].values()) | set(lock["denied"])
    for view in (lock["sheets"], roster):
        for item in view.values():
            digests.update(item[k] for k in ("dwg", "dxf", "parent"))
    require(all(re.fullmatch("[a-f0-9]{64}", s) for s in digests), "invalid digest")
    return digests


def screen(folder, known):
    """Reject exact reuse, but do not infer independence from different bytes."""
    require(
        all(isinstance(h, str) and re.fullmatch("[0-9a-f]{64}", h) for h in known), "bad exposure digest"
    )
    files = list(qa.corpus.files(folder))
    require(known and files and all(p.suffix.lower() == ".dwg" for p in files), "DWG-only batch required")
    seen = {}
    overlap = []
    for p in files:
        with qa.regular(p).open("rb") as f:
            require(re.fullmatch(rb"AC[0-9]{4}", f.read(6)), "invalid drawing header")
        h = qa.sha(p)
        require(h not in seen, "duplicate input")
        name = p.relative_to(folder).as_posix()
        seen[h] = name
        if h in known:
            overlap.append(name)
    require(
        files == list(qa.corpus.files(folder))
        and all(qa.sha(qa.regular(folder / name)) == h for h, name in seen.items()),
        "changed batch",
    )
    return {"files": seen, "overlap": sorted(overlap), "approved": False, "blind_verified": False}


def eligible(code):
    """Current frozen revision only. Superseded ordinals must not silently re-enter."""
    if code == "F01":
        return True
    match = re.fullmatch(r"(F0[234])-S([0-9]{3})", code)
    return bool(match and 1 <= int(match[2]) <= {"F02": 23, "F03": 11, "F04": 61}[match[1]])


def validate(roster, source, receipts):
    require(len(roster) == 96 and set(roster) == set(source), "current roster required")
    require(
        Counter(v["kind"] for v in roster.values()) == {"legend": 4, "flow": 1, "process": 91},
        "unapproved scope",
    )
    require(len({v["parent"] for v in roster.values()}) == 4, "parent mismatch")
    selected = {k for k, v in roster.items() if v["kind"] in {"flow", "process"}}
    require(set(receipts) == selected, "missing or unexpected output")
    parents = {}
    for k, v in roster.items():
        require(parents.setdefault(k[:3], v["parent"]) == v["parent"], "inconsistent source parent")
        require(eligible(k), "invalid sheet key")
        require(
            v["dxf"] == source[k]["input"] and v["kind"] == source[k]["kind"] and v["n"] == source[k]["n"],
            "source changed",
        )
        if k in selected:
            require(receipts[k]["input"] == v["dwg"] and receipts[k]["rc"] == 0, "wrong trial")
    return sorted(selected)


def inspect(folder, k, src, labels, receipt, prefixes):
    expected = receipt["files"]
    require({p.name for p in folder.iterdir()} == witness.proof_files(k, expected), "artifact roster")

    def stable():
        require(
            all(qa.sha(qa.regular(folder / name)) == digest for name, digest in expected.items()),
            "artifact changed",
        )

    stable()
    path = folder / (k + "_Data.xml")
    other = qa.pair.data_xml(path)
    qa.pair.check_meta(folder / (k + "_Meta.xml"), other, k)
    xml = ElementTree.parse(path).getroot()
    coverage = qa.load(folder / (k + "_Coverage.json"))
    require(coverage["doc_uid"] == xml.get("DocUID") and coverage["drawing_name"] == k, "document mismatch")
    require(not coverage["skipped_items"], "skipped output")
    view = witness.model_view(xml, k)
    witness.check_model(
        view, other["links"], coverage["total_items_written"], coverage["total_relations_written"]
    )
    witness.check_edges(
        view, [e for e in other["edges"] if e[0] not in ("DwgRepresentationComposition", "DrawingItems")]
    )
    pid = folder / (k + ".pid")
    with olefile.OleFileIO(pid) as doc:
        rules.check_generated_identity(
            doc.get_userdefined_properties("\x05DocumentSummaryInformation"), xml.get("DocUID")
        )
    witness.check_links(view["links"], *rc.native_view(pid))
    title = title_state(src, coverage["title_block"], [v[0] for v in labels])
    notes = rules.annotations(labels)
    locations = tag_index(notes["tags"])
    graph = paths(view["edges"])
    objects = {x.find("IObject").get("UID"): x for x in xml if x.tag == "PIDPipingComponent"}
    keys = Counter(rules.tag_key(n) for i, n in view["names"].items() if i in objects)
    by_model = defaultdict(list)
    for oid, mid, _ in view["links"].values():
        by_model[mid].append(oid)
    results = {}
    for uid, obj in objects.items():
        name = view["names"].get(uid, "")
        parts = rules.parts(name)
        if not parts or parts["prefix"] not in prefixes:
            continue
        key = rules.tag_key(name)
        handles = locations.get(key, [])
        route = graph.get(uid, {"state": "none", "line_ids": [], "sides": [], "ports": []})
        props = obj.find("IPipingComponent")
        size = obj.find("IPipeCrossSectionItem")
        model = props.get("PipModelCode", "") if props is not None else ""
        diameter = size.get("NominalDiameter", "") if size is not None else ""
        flags = defects(route, len(handles) if keys[key] == 1 else None, model, diameter, by_model[uid])
        if (
            route["state"] == "distinct"
            and "line" not in flags
            and not all(view["names"].get(line) for line in route["line_ids"])
        ):
            flags.append("line")
        results[uid] = {
            **route,
            "tag": name,
            "handles": handles,
            "type": model,
            "diameter": diameter,
            "flags": sorted(flags),
            "graphics": sorted(by_model[uid]),
        }
    stable()
    return {
        "title": title,
        "objects": len(view["classes"]),
        "relations": len(view["edges"]),
        "bindings": len(view["links"]),
        "items": results,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pins", type=Path, required=True)
    parser.add_argument("--pins-sha", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--roster", type=Path, required=True)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--proof", type=Path)
    modes.add_argument("--intake", type=Path)
    for arg in ("source", "rules", "receipts", "prior", "extra"):
        parser.add_argument("--" + arg, type=Path)
    args = parser.parse_args(argv)
    try:
        fields = ("prior", "extra") if args.intake else ("source", "rules", "receipts")
        inputs = {key: getattr(args, key) for key in ("roster", *fields)}
        require(all(inputs.values()), "missing input")
        qa.disjoint([args.pins, args.out, args.intake or args.proof, *inputs.values()])
        require(not qa.corpus.checked(args.out).exists(), "new output required")
        pins = qa.pinned(args.pins, args.pins_sha)
        require(set(pins) == set(inputs), "unexpected input set")
        docs = {k: qa.pinned(p, pins[k]) for k, p in inputs.items()}
        roster = docs["roster"]
        if args.intake:
            known = exposure_set(docs["prior"], roster, docs["extra"])
            result = screen(args.intake, known)
        else:
            catalog = docs["rules"]
            require(
                not catalog["approved"] and set(catalog["sheets"]) == set(roster), "rule inventory mismatch"
            )
            selected = validate(roster, docs["source"], docs["receipts"])
            require({p.name for p in args.proof.iterdir()} == set(selected), "unexpected proof folders")
            output = {}
            for k in selected:
                output[k] = inspect(
                    args.proof / k / "out",
                    k,
                    roster[k],
                    docs["source"][k]["labels"],
                    docs["receipts"][k],
                    rules.valve_codes(catalog, k),
                )
            result = {"sheets": output, "approved": False, "blind_verified": False}
        require(
            all(qa.sha(qa.regular(p)) == pins[k] for k, p in inputs.items())
            and qa.sha(qa.regular(args.pins)) == args.pins_sha,
            "input drift",
        )
        qa.save(args.out, result)
        require(qa.load(args.out) == result, "roundtrip")
        print("independent evidence written without approval")
        return 1
    except (ValueError, TypeError, IndexError, KeyError, OSError, ElementTree.ParseError, AttributeError):
        print("invalid or changed evidence", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
