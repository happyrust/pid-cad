"""Check #285 R8 against sealed local valve_candidates exports. Print totals only."""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import math
import re
import sys
from collections import Counter
from pathlib import Path


def check(ok, message):
    if not ok:
        raise ValueError(message)


def unique(pairs):
    obj = dict(pairs)
    check(len(obj) == len(pairs), "Duplicate JSON field")
    return obj


def invalid_number(_):
    raise ValueError("Invalid JSON number")


def finite(value):
    result = float(value)
    check(math.isfinite(result), "Invalid JSON number")
    return result


def decode(data):
    return json.loads(data.decode("utf-8-sig"), object_pairs_hook=unique,
                      parse_constant=invalid_number, parse_float=finite)


def load(path):
    return decode(path.read_bytes())


def pinned(path, digest):
    data = path.read_bytes()
    check(hashlib.sha256(data).hexdigest() == digest, "Frozen evidence changed")
    return decode(data)


def separate(control, first, second):
    check(not (control.samefile(first) or control.samefile(second) or first.samefile(second)),
          "Repeated evidence file")


def check_run(folder, digest, version, names):
    records = pinned(folder / "seal.json", digest)
    check(isinstance(records, dict), "Invalid run manifest")
    files = unique([(name.replace("\\", "/"), value) for name, value in records.items()])
    check(files.keys() == names | {"version.json"}, "Unexpected run files")
    check(files["version.json"] == version, "Run version mismatch")
    pinned(folder / "version.json", version)
    return files


def compare_files(paths, digests):
    separate(*paths)
    data = [path.read_bytes() for path in paths]
    if digests is not None:
        for raw, digest in zip(data, digests, strict=True):
            check(hashlib.sha256(raw).hexdigest() == digest, "Frozen evidence changed")
    control, first, second = data
    check(first == second, "Repeat drift")
    return decode(control), decode(first)


def read_table(path):
    columns = ("sheet first_pass recovered missing conflict gate_blank gate_tagged gate_suffix "
               "bodies paired held blank text_only").split()
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream)
        check(reader.fieldnames == columns, "Wrong count table columns")
        rows = list(reader)
    for row in rows:
        check(None not in row and re.fullmatch(r"[A-Za-z0-9_-]+", row["sheet"]), "Invalid sheet name")
        check(all(re.fullmatch("[0-9]+", row[key] or "") for key in columns[1:]), "Invalid count")
    return rows


def register_input(seen, sheet):
    hashes = {row["hash"] for row in sheet["sources"]}
    check(len(hashes) == 1, "Missing or mixed input identities")
    digest = hashes.pop()
    check(isinstance(digest, str) and re.fullmatch("[0-9a-f]{64}", digest), "Invalid input identity")
    check(digest not in seen, "Reused drawing or input format")
    seen.add(digest)
    return digest


PREFIXES = {"gate": "GV", "ball-valve": "BV", "globe-valve": "GLV"}
VALVE_LAYERS = set(PREFIXES) | {"unresolved-valve"}
# Recovery and provisional objects use generic source families in this export.
SOURCE_FAMILIES = {"shape recovered valve": "VALVE", "shape labelled pipe gap": "FITTING"}


def positive_handle(value):
    return type(value) is int and value > 0


def handles(values):
    check(isinstance(values, list) and all(map(positive_handle, values))
          and len(set(values)) == len(values), "Invalid or repeated handle")
    return values


def point(value):
    check(isinstance(value, list) and len(value) == 2
          and all(type(x) in (int, float) and math.isfinite(x) for x in value), "Invalid point")
    return value


def check_pair(row, key, kind, lettering):
    check(not row.get("overlapping_text"), "Overlapping text accepted")
    for alt in row["alternatives"]:
        other = lettering[alt]
        check(not other["body"] and other["state"] == "disputed" and key in other["alternatives"],
              "Competing label not retained for review")
        candidate = re.fullmatch(r"(BV|GV|GLV)[0-9]{4,8}[A-Z]?", "".join(other["raw"]).strip().upper())
        check(candidate and candidate[1] != PREFIXES[kind], "Unresolved same-family competition")


def check_valve(row, symbol, source):
    kind = symbol["layer"]
    state = row["state"]
    check(state in {"paired", "missing", "conflict", "disputed", "provisional"}, "Invalid review state")
    check(source["family"] == SOURCE_FAMILIES.get(symbol["source_block"], kind), "Source family mismatch")
    check((state == "provisional") == (symbol["source_block"] == "shape labelled pipe gap"),
          "Incorrect pipe gap status")
    check(symbol["known"] is True and source["known"] is (kind != "unresolved-valve"),
          "Incorrect recognition status")
    check(point(symbol["at"]) == point(row["at"]) == point(source["at"]), "Valve location mismatch")
    check(handles(symbol["member_handles"]) == row["body"] and source["members"] == sorted(row["body"]),
          "Valve body mismatch")
    check(symbol.get("tag_handles", []) == row["text"] == source["labels"], "Text owner mismatch")
    check((row["variant"] or "") == source["variant"] and (row["symbol"] or "") == source["symbol"],
          "Review choice mismatch")
    if kind != "unresolved-valve":
        check(symbol["variant_id"] == row["variant"] and symbol["symbol_path"] == row["symbol"],
              "Recognition choice mismatch")
    if state != "paired":
        check(source.get("valve_hold") and source["valve_hold"] == row["reason"], "Incorrect hold reason")
    tag = symbol["tag"]
    check((tag is None or (isinstance(tag, str) and tag)) and (tag or "") == source["tag"]
          and bool(tag) == bool(row["text"]), "Inconsistent valve tag")
    if tag:
        # Only the three tight forms and these annotations occur in frozen R8.
        prefix = PREFIXES.get(kind)
        check(prefix and re.fullmatch(prefix + r"[0-9]{4,8}[A-Z]?", tag), "Unexpected valve type or tag")
        check(re.fullmatch(tag + r'(?:\(利旧\)|（利旧）| +[0-9]")?', "".join(row["raw"]).strip().upper()),
              "Tag does not match original lettering")


def check_links(sheet):
    """Reconcile the three records for every valve, including unchanged controls."""
    symbols = {}
    symbol_labels = Counter()
    source_labels = Counter()
    for symbol in sheet["symbols"]:
        key = symbol.get("entity_handle")
        if key is not None:
            check(positive_handle(key), "Invalid symbol handle")
            symbols.setdefault(key, []).append(symbol)
        symbol_labels.update(handles(symbol.get("tag_handles", [])))
    sources = {}
    for source in sheet["sources"]:
        key = source["handle"]
        check(positive_handle(key) and key not in sources, "Invalid or repeated source")
        sources[key] = source
        handles(source["members"])
        source_labels.update(handles(source["labels"]))

    lettering = {}
    bodies = {}
    for row in sheet["valve_review"]:
        body = handles(row["body"])
        labels = handles(row["text"])
        handles(row["alternatives"])
        check(isinstance(row["raw"], list) and len(labels) == len(row["raw"])
              and all(isinstance(word, str) and word.strip() for word in row["raw"]), "Missing original lettering")
        for handle in labels:
            check(handle not in lettering, "Repeated valve text owner")
            check(symbol_labels[handle] == source_labels[handle] == int(bool(body)), "Incorrect text ownership")
            lettering[handle] = row
        if body:
            key = body[0]
            check(key not in bodies and len(symbols.get(key, [])) == 1 and key in sources,
                  "Missing or ambiguous valve symbol")
            bodies[key] = row
            check_valve(row, symbols[key][0], sources[key])
        else:
            check(labels and row["state"] in {"orphan", "disputed", "excluded"}, "Invalid text-only record")

    check(bodies.keys() == {s.get("entity_handle") for s in sheet["symbols"] if s.get("layer") in VALVE_LAYERS},
          "Valve missing from review")
    for row in sheet["valve_review"]:
        refs = lettering if row["body"] else bodies
        check(all(h in refs for h in row["alternatives"]), "Missing alternative")
        if row["state"] == "paired":
            key = row["body"][0]
            check_pair(row, key, symbols[key][0]["layer"], lettering)
    return sources


def check_raw(record, saved):
    """Compare the independent drawing observations to both original entity extracts."""
    body = handles(record["members"])
    text = handles(record["texts"])
    marks = handles(record["marks"])
    check(body and positive_handle(record["key"]) and body[0] == record["key"]
          and set(marks) <= set(body), "Invalid observed body")
    check(record["geometry"] == ("marked" if marks else "plain"), "Wrong transverse mark")
    check(positive_handle(saved["key"]) and saved["key"] == record["key"] and saved["sheet"] == record["sheet"]
          and saved["control"] is True and saved["marked"] is bool(marks), "Wrong drawing observation")
    check(type(saved["body_count"]) is int and type(saved["text_count"]) is int
          and saved["body_count"] == len(body) and saved["text_count"] == len(text), "Wrong raw count")
    for fmt in ("raw_dwg", "raw_dxf"):
        entities = saved[fmt]
        check([int(e["5"], 16) for e in entities] == body + text, "Raw owner mismatch")
        check([e["0"] for e in entities] == ["LINE"] * len(body) + ["TEXT"] * len(text),
              "Raw entity type mismatch")
        check([e["1"].strip() for e in entities[len(body):]] == record["words"], "Raw lettering mismatch")


def load_originals(root, version, names):
    # Read paths only from the checked sheet list and fixed names. The version
    # file is already authenticated against the independent run receipt.
    seal = pinned(root / "raw-seal.json", version["sealed"])
    dxf = pinned(root / "dxf-seal.json", seal["dxf_seal"])
    observations = pinned(root / "dxf-originals.json", dxf["observations"])
    inputs = dxf["per_input"]
    check(set(inputs) == {Path(n).stem + "." + fmt for n in names for fmt in ("dwg", "dxf")},
          "Unexpected original drawing set")
    records = {}
    for record in observations:
        if record["control"]:
            targets = records.setdefault(record["sheet"], {})
            check(record["key"] not in targets, "Duplicate original observation")
            targets[record["key"]] = record
    check(set(seal["raw"]) <= names and len(seal["raw"]) == 90, "Wrong raw drawing set")
    seen = set()
    for name, digest in seal["raw"].items():
        sheet = Path(name).stem
        extract = pinned(root / "raw-paired" / name, digest)
        check(extract["source"] == [inputs[sheet + "." + fmt] for fmt in ("dwg", "dxf")],
              "Wrong original drawing identities")
        for row in extract["rows"]:
            if row["control"]:
                key = (sheet, row["key"])
                check(key not in seen, "Duplicate raw control")
                seen.add(key)
                check_raw(records[sheet][row["key"]], row)
    check(len(seen) == 439 and seen == {(sh, key) for sh in records for key in records[sh]},
          "Incomplete set of original controls")
    return inputs, records


def check_controls(sheet, targets):
    seen = set()
    for symbol in sheet["symbols"]:
        if symbol["layer"] not in {"gate", "unresolved-valve"}:
            continue
        key = symbol["entity_handle"]
        check(key in targets and key not in seen, "Unrecorded original body")
        seen.add(key)
        record = targets[key]
        check(symbol["layer"] == ("gate" if record["marks"] else "unresolved-valve"),
              "Unproven gate classification")
        check(symbol["member_handles"] == record["members"] and symbol.get("tag_handles", []) == record["texts"],
              "Original ownership drift")
        check((symbol["tag"] or "") == "".join(record["words"]), "Original tag drift")
    check(seen == targets.keys(), "Original control absent from export")


def drawing_entities(root, sheet, inputs, export):
    """Read only the referenced model-space records of these pinned text DXFs."""
    for fmt in ("dwg", "dxf"):
        name = f"{sheet}.{fmt}"
        path = root / fmt / name
        if fmt == "dwg":
            with path.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
        else:
            raw = path.read_bytes()
            digest = hashlib.sha256(raw).hexdigest()
        check(digest == inputs[name], "Original drawing changed")

    needed = {h for row in export["valve_review"] for h in row["body"] + row["text"]}
    kinds = {}
    words = {}
    lines = iter(io.BytesIO(raw))
    entity = {}
    active = False
    for group, value in zip(lines, lines):
        code = group.strip()
        value = value.rstrip(b"\r\n")
        if code == b"0":
            if active and b"5" in entity:
                handle = int(entity[b"5"], 16)
                if handle in needed:
                    check(handle not in kinds and entity.get(b"67", b"0").strip() == b"0",
                          "Duplicate or paper-space entity")
                    kind = entity[b"0"].decode("ascii")
                    kinds[handle] = kind
                    if kind in ("TEXT", "MTEXT"):
                        words[handle] = (entity.get(b"3", b"") + entity[b"1"]).decode("utf-8")
            if active and value.strip() == b"ENDSEC":
                break
            entity = {code: value.strip()}
        elif code == b"2" and value.strip() == b"ENTITIES" and entity.get(b"0") == b"SECTION":
            active = True
        elif active and code in (b"5", b"1", b"67"):
            entity[code] = value
        elif active and code == b"3" and entity.get(b"0") == b"MTEXT":
            entity[code] = entity.get(code, b"") + value
    else:
        raise ValueError("Missing or incomplete DXF entity section")
    check(needed == kinds.keys(), "Missing drawing member")
    for row in export["valve_review"]:
        check([words.get(h) for h in row["text"]] == row["raw"], "Original inscription mismatch")
    return kinds


def drawing_style(row, family, entities):
    kinds = {entities[h] for h in row["body"]}
    if row["state"] == "provisional":
        check(kinds <= {"TEXT", "MTEXT"} and row["body"] == row["text"], "Incorrect gap reference")
        return "labelled-gap"
    if family in ("gate", "unresolved-valve"):
        check(kinds == {"LINE"}, "Unexpected cross member")
        return "marked-cross" if family == "gate" else "plain-cross"
    return "+".join(sorted(kinds))


# No signed engineering truth or automatic confirmations exist for this freeze.
UNVERIFIED = dict(verified=0, engineering_total="NA", auto_confirmed=0, manual_changes=0,
                  correct="NA", wrong_class="NA", wrong_pair="NA", missed="NA", justified_exclusions="NA",
                  recall="NA", auto_precision="NA", pair_accuracy="NA", auto_coverage="NA", miss_rate="NA")
COUNT_FIELDS = ("bodies tagged paired held blank missing disputed conflict provisional "
                "other_prefix_nearby tag_suffix").split()


def breakdown(sheet, entities):
    totals = Counter()
    styles = {}
    symbols = {s.get("entity_handle"): s for s in sheet["symbols"]}
    for row in sheet["valve_review"]:
        if not row["body"]:
            totals["text_" + row["state"]] += 1
            continue
        symbol = symbols[row["body"][0]]
        family = symbol["layer"]
        tag = symbol["tag"]
        style = drawing_style(row, family, entities)
        group = styles.setdefault((family, style, len(row["body"])), Counter())
        paired = row["state"] == "paired"
        for counts in (totals, group):
            counts["bodies"] += 1
            counts["tagged" if tag else "blank"] += 1
            counts[row["state"]] += 1
            counts["held"] += int(not paired)
            counts["other_prefix_nearby"] += int(paired and bool(row["alternatives"]))
            counts["tag_suffix"] += int(bool(tag) and tag[-1].isalpha())
    return totals, styles


def check_report(filename, rows):
    with Path(__file__).with_name(filename).open(encoding="utf-8-sig", newline="") as stream:
        actual = list(csv.reader(stream))
    expected = [list(rows[0])] + [[str(v) for v in row.values()] for row in rows]
    check(actual == expected, "Review breakdown changed")


def check_breakdowns(sheets, styles):
    check_report("r8-acceptance.csv", [
        dict(sheet=name, **{key: totals[key] for key in COUNT_FIELDS + ["text_orphan", "text_disputed"]},
             **UNVERIFIED)
        for name, totals in sheets.items()
    ])
    check_report("r8-styles.csv", [
        dict(family=family, style=style, members=members, **{key: counts[key] for key in COUNT_FIELDS})
        for (family, style, members), counts in sorted(styles.items())
    ])




def rounded(obj):
    if isinstance(obj, float):
        return round(obj, 5)
    if isinstance(obj, dict):
        return {k: rounded(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [rounded(v) for v in obj]
    return obj


def changed_keys(before, after):
    return {k for k in before.keys() | after.keys() if k not in before or k not in after or before[k] != after[k]}


def case_for(decision):
    if decision["conflict"]:
        return "unassigned conflicting text"
    if decision["pass"] == "marked-blank":
        return "marked without text"
    if decision["pass"] == "recovery":
        return "second pass"
    if decision["stem"]:
        return "transverse extension"
    if decision["side_contacts"] < 2:
        return "one or no axial contact"
    control = decision["same_shape_control"]
    if not control:
        return "no matching tagged control"
    if control[0] == decision["sheet"]:
        return "same sheet tagged other class"
    return "other sheet tagged other class"


def check_decisions(ledger, sheet, after, fmt):
    """Use the sealed local source decisions to detect substitutions within a sheet."""
    targets = ledger.get(sheet, {})
    digest = register_input(set(), after)
    original = {h: word for row in after["valve_review"] for h, word in zip(row["text"], row["raw"], strict=True)}
    seen = set()
    for row in after["symbols"]:
        key = row.get("entity_handle")
        if row["layer"] == "unresolved-valve":
            check(key in targets, "Unrecorded candidate")
        if key not in targets:
            continue
        check(key not in seen, "Repeated decision")
        seen.add(key)
        decision = targets[key]
        check(positive_handle(decision["anchor"]) and decision["anchor"] == key
              and decision["sheet"] == sheet, "Wrong decision anchor")
        check(decision[fmt] == digest and decision["dwg"] != decision["dxf"], "Decision input mismatch")
        check(decision["decision"] is None, "Original queue contains an adjudication")
        check(decision["case"] == case_for(decision), "Decision category mismatch")
        phase = decision["pass"]
        check(phase in ("first", "recovery", "marked-blank"), "Unknown decision phase")
        family = "gate" if phase == "marked-blank" else "unresolved-valve"
        check(row["layer"] == family and not row["tag"], "Decision applied to wrong family")
        check(row["member_handles"] == handles(decision["members"]), "Decision member drift")
        if phase != "marked-blank":
            check(("second pass" in row["source_block"]) == (phase == "recovery"), "Pass drift")
    check(seen == targets.keys(), "Missing decision target")
    reviewed = set()
    for row in after["valve_review"]:
        if not row["body"] or row["body"][0] not in targets:
            continue
        key = row["body"][0]
        reviewed.add(key)
        conflict = targets[key]["conflict"]
        for h, word, *_ in conflict:
            check(positive_handle(h) and h in original and original[h].strip() == word.strip(),
                  "Wrong competing inscription")
        check(row["state"] == ("conflict" if conflict else "missing"), "Decision state drift")
        check(sorted(row["alternatives"]) == sorted(c[0] for c in conflict), "Competing text drift")
    check(seen == reviewed, "Missing decision review")


def inspect(before, after):
    check(changed_keys(before, after) <= {"symbols", "sources", "valve_review"}, "Sheet or lettering changed")
    check_links(before)
    sources = check_links(after)
    counts = Counter()
    changed = set()
    for old, row in zip(before["symbols"], after["symbols"], strict=True):
        if old == row:
            continue
        check(changed_keys(old, row) == {"layer"}, "Unexpected recognition change")
        check(old["layer"] == "gate" and row["layer"] == "unresolved-valve", "Unexpected family")
        check(row["known"] and row["sppid_class"] == "PIDPipingComponent", "Lost component")
        check(row["symbol_path"] and row["variant_id"], "Lost delivery guard")
        check(not row["tag"] and not row.get("tag_handles"), "Relabelled a numbered valve")
        key = row["entity_handle"]
        check(key is not None and key not in changed, "Duplicate unresolved body")
        changed.add(key)
        counts["recovered" if "second pass" in row["source_block"] else "first_pass"] += 1
    owners = Counter(h for row in sources.values() for h in row["members"])
    for old, row in zip(before["sources"], after["sources"], strict=True):
        h = row["handle"]
        if h not in changed:
            check(row == old, "Unrelated source changed")
            continue
        check(changed_keys(old, row) == {"family", "known", "symbol", "variant", "valve_hold"}, "Source drift")
        check(old["family"] == "gate" and row["family"] == "unresolved-valve", "Wrong inventory family")
        check(not row["known"] and not row["symbol"] and not row["variant"], "Unproven catalogue choice")
        check(not row["tag"] and not row["labels"] and row["valve_hold"], "Unresolved inventory unprotected")
    found = set()
    reviewed = set()
    for old, row in zip(before["valve_review"], after["valve_review"], strict=True):
        if not row["body"]:
            check(old == row, "Unclaimed text changed")
            counts["text_only"] += 1
            continue
        h = row["body"][0]
        check(h in sources and h not in reviewed, "Missing or repeated valve source")
        reviewed.add(h)
        src = sources[h]
        check(all(owners[i] == 1 for i in row["body"]), "Shared source member")
        held = row["state"] != "paired"
        check(bool(src.get("valve_hold")) == held, "Incorrect hold")
        check(src["tag"] or held, "Unnumbered valve accepted")
        counts["bodies"] += 1
        counts["held" if held else "paired"] += 1
        counts["blank"] += int(not src["tag"])
        if h not in changed:
            check(row == old, "Unrelated review changed")
            if src["family"] == "gate":
                counts["gate_tagged" if src["tag"] else "gate_blank"] += 1
                counts["gate_suffix"] += int(bool(src["tag"]) and src["tag"][-1].isalpha())
            continue
        found.add(h)
        check(changed_keys(old, row) == {"views", "variant", "symbol", "reason"}, "Review provenance changed")
        check(not row["views"] and not row["symbol"] and not row["variant"], "Unproven view")
        check(row["state"] in ("missing", "conflict") and not row["text"], "Unexpected review state")
        check(row["reason"] == src["valve_hold"] and "阀型" in row["reason"] and "位号" in row["reason"],
              "Missing reason")
        counts[row["state"]] += 1
    check(changed == found, "Changed body absent from review")
    symbols = [v for v in after["symbols"] if v.get("entity_handle") in reviewed]
    check(len(symbols) == len(reviewed), "Missing valve symbol")
    inventory = [{k: v for k, v in sources[h].items() if k not in {"hash", "shape", "path"}}
                 for h in sorted(reviewed)]
    return counts, rounded([after["frame"], symbols, inventory, after["valve_review"]])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("control", "first", "second"):
        parser.add_argument(field, type=Path)
    parser.add_argument("--decisions", type=Path, help="Private original-drawing review queue, never committed")
    parser.add_argument("--pins", type=Path,
                        help="Independent SHA-256 values for controls, queue, version and two run manifests")
    parser.add_argument("--originals", type=Path,
                        help="R8 frozen observation directory with raw-seal.json (requires --pins)")
    parser.add_argument("--drawings", type=Path,
                        help="Frozen R8 drawing root with dwg/ and dxf/ (requires --originals)")
    args = parser.parse_args()
    check(not args.drawings or args.originals, "Drawings require the original observations")
    check(not args.originals or args.pins, "Originals require independently pinned runs")
    pins = load(args.pins) if args.pins else None
    if args.pins:
        check(isinstance(pins, dict) and set(pins) == {"control", "decisions", "version", "runs"}
              and isinstance(pins["control"], dict) and isinstance(pins["runs"], list)
              and len(pins["runs"]) == 2 and args.decisions,
              "Pinned verification requires a complete manifest and source decisions")
    check(len({p.resolve() for p in (args.control, args.first, args.second)}) == 3, "Expected independent runs")
    ledger = {}
    if args.decisions:
        records = pinned(args.decisions, pins["decisions"]) if pins else load(args.decisions)
        check(Counter(r["pass"] for r in records) == Counter({"first": 324, "recovery": 1, "marked-blank": 12}),
              "Unexpected source decision counts")
        for decision in records:
            entries = ledger.setdefault(decision["sheet"], {})
            check(decision["anchor"] not in entries, "Duplicate source decision")
            entries[decision["anchor"]] = decision
    table = read_table(Path(__file__).with_name("r8.csv"))
    names = {r["sheet"] + ".json" for r in table}
    check(len(table) == len(names) == 92, "Expected 92 unique sheets")
    check(set(ledger) <= {r["sheet"] for r in table}, "Unknown decision sheet")
    folders = (args.control, args.first, args.second)
    manifests = []
    if pins:
        expected = {f"{fmt}/{name}" for name in names for fmt in ("dwg", "dxf")}
        expected.update({"first-dwg.json", "first-dxf.json"})
        check(pins["control"].keys() == expected, "Incorrect control set")
        manifests.append(pins["control"])
        for name in ("version.json", "seal.json"):
            check(not (args.first / name).samefile(args.second / name), "Reused run metadata")
        for folder, digest in zip(folders[1:], pins["runs"], strict=True):
            manifests.append(check_run(folder, digest, pins["version"], expected))
        if args.originals:
            version = pinned(args.first / "version.json", pins["version"])
            inputs, controls = load_originals(args.originals, version, names)

    def compare(relative):
        paths = [folder / relative for folder in folders]
        digests = [manifest[relative.as_posix()] for manifest in manifests] if pins else None
        return compare_files(paths, digests)

    seen = set()
    totals = Counter()
    for fmt in ("dwg", "dxf"):
        pilot = f"first-{fmt}.json"
        original, a = compare(Path(pilot))
        check(a == original, "Pilot drift")
        register_input(seen, a)
        check_links(a)
        check(len(a["sources"]) == 51 and len(a["symbols"]) == 45, "Pilot inventory")
        check(sum(s["layer"] == "ball-valve" for s in a["symbols"]) == 8, "Pilot ball valves")
        check(sum("Transmitter.sym" in (s.get("symbol_path") or "") for s in a["symbols"]) == 4,
              "Pilot transmitters")
        check(len(a["valve_review"]) == 12 and all(v["state"] == "paired" for v in a["valve_review"]),
              "Pilot valves")
        for folder in (args.control, args.first, args.second):
            check({p.name for p in (folder / fmt).glob("*.json")} == names, "Sheet set changed")
    sheets = {}
    styles = {}
    for row in table:
        profiles = []
        for fmt in ("dwg", "dxf"):
            rel = Path(fmt) / (row["sheet"] + ".json")
            original, current = compare(rel)
            identity = register_input(seen, current)
            if args.originals:
                check(inputs[row["sheet"] + "." + fmt] == identity, "Original input substitution")
                check_controls(current, controls.get(row["sheet"], {}))
            counts, profile = inspect(original, current)
            if args.decisions:
                check_decisions(ledger, row["sheet"], current, fmt)
            profiles.append(profile)
            for k, v in row.items():
                if k != "sheet":
                    check(counts[k] == int(v), "Per-sheet count drift")
            if fmt == "dwg":
                totals.update(counts)
        check(profiles[0] == profiles[1], "Cross-format drift")
        if args.drawings:
            # Both formats already agree on every review row. Count once per sheet.
            name = row["sheet"]
            entities = drawing_entities(args.drawings, name, inputs, current)
            sheets[name], groups = breakdown(current, entities)
            for key, counts in groups.items():
                styles.setdefault(key, Counter()).update(counts)
    check(totals == Counter(first_pass=324, recovered=1, missing=320, conflict=5, gate_blank=12,
                            gate_tagged=102, gate_suffix=69, bodies=3323, paired=2511, held=812,
                            blank=650, text_only=120), "Aggregate count drift")
    if args.drawings:
        check_breakdowns(sheets, styles)
        print("184 drawing files, DXF members, raw lettering and both review tables verified")
    print("92 sheets, two formats, two runs, pilot unchanged", dict(totals))
    if args.originals:
        print("184 original identities, 439 raw controls including 102 tagged valves verified")
    print("Source decisions checked:", sum(map(len, ledger.values())) if args.decisions else "not supplied")
    if pins:
        print("Pinned controls, queue, version and both run manifests verified")
    else:
        print("Comparison only, no independent pins")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, TypeError, AttributeError, KeyError, IndexError, OSError, csv.Error, OverflowError):
        print("Rejected: invalid evidence or inconsistent results", file=sys.stderr)
        raise SystemExit(1) from None
