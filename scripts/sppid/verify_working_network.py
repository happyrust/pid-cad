"""Re-read paired working and strict exports for the fixed nine-object cohort.

This is a local technical regression. It cannot issue engineering approval.
Only run an independently trusted, explicitly supplied graphic probe.
"""
import argparse
from collections import Counter
import hashlib
from pathlib import Path
import re
import sys

import audit_first_valves as first
import phase1_network_audit as audit
import run_network_audit as runner
import verify_network_matrix as matrix

pair = audit.pair
FLOWS = ("R007", "R008", "A00", "A00+", "R001", "R002", "R003", "R004", "R005", "R006")
FORMATS = ("dwg", "dxf")
BLOCKED = frozenset(("R001", "R002", "R003", "R005"))
SIDES = {"horizontal": ("left", "right"), "vertical": ("lower", "upper")}


def clean_input(digest):
    if not isinstance(digest, str) or not re.fullmatch("[a-f0-9]{64}", digest):
        raise ValueError("invalid independent receipt")
    return digest


def classify(before, after):
    """An absent port stays unrecorded even when both runs agree."""
    if before != after or before.get("axis") not in SIDES:
        raise ValueError("valve, physical side or connection changed")
    if not before.get("model") or not isinstance(before.get("ports"), list):
        raise ValueError("unidentified model or missing port list")
    fields = {"side", "port_number", "line", "port_dn", "pipe_dn", "opposite", "check"}
    if any(not isinstance(p, dict) or not fields <= p.keys() for p in before["ports"]):
        raise ValueError("missing physical-side evidence")
    return first.compare_sides(before, after)


def check_repeats(rounds):
    expected = {f"{key}-{fmt}" for key in FLOWS for fmt in FORMATS}
    if set(rounds) != {"1", "2"} or any(set(items) != expected for items in rounds.values()):
        raise ValueError("incomplete rounds or workflow coverage")
    sides = Counter()
    counts = Counter()
    for rep, items in rounds.items():
        for key in FLOWS:
            for fmt in FORMATS:
                name = f"{key}-{fmt}"
                row = items[name]
                if row != rounds["1"][name] or set(row) != {"working", "strict", "direct"}:
                    raise ValueError("repeat result changed")
                peer = items[key + "-dwg"]
                for route, item in row.items():
                    if route == "strict" and key in BLOCKED:
                        if item != {"status": "blocked_duplicate"}:
                            raise ValueError("duplicate protection changed")
                        counts["duplicate_refusals"] += 1
                        continue
                    if "status" in item or "engineering_approved" in item:
                        raise ValueError("unexpected route status or approval")
                    if type(item.get("bindings")) is not int or item["bindings"] <= 0:
                        raise ValueError("missing model links")
                    if item["bindings"] != row["direct"]["bindings"] or item["bindings"] != peer[route]["bindings"]:
                        raise ValueError("graphic count changed")
                    for suffix in ("_Data.xml", "_Meta.xml"):
                        value = item.get("hashes", {}).get(suffix)
                        if clean_input(value) != peer[route]["hashes"].get(suffix):
                            raise ValueError("XML changed between formats")
                    if item.get("value") != peer[route].get("value"):
                        raise ValueError("cross-format side difference")
                    state = classify(row["direct"]["value"], item["value"])
                    if route != "direct":
                        counts[route + "_exports"] += 1
                    if (rep, fmt, route) == ("1", "dwg", "working"):
                        sides.update(state.values())
    if sum(sides.values()) != 20 or set(sides) - {"same", "unrecorded"}:
        raise ValueError("incomplete or changed physical sides")
    return {**counts, "sides": dict(sides), "engineering_approved": False}


def graph(data, new, old):
    # Use the graphic and its endpoint number, not regenerated model UIDs.
    by_uid = {}
    for oid, uid, _ in data["links"].values():
        by_uid.setdefault(uid, []).append(oid)

    def label(uid):
        name = data["records"][uid]["fields"].get("IObject", {}).get("Name", "")
        return data["kinds"][uid], old if name == new else name, tuple(sorted(by_uid.get(uid, [])))

    def endpoint(uid):
        parent, _, slot = uid.rpartition(".")
        if uid not in by_uid and parent in by_uid:
            return label(parent), slot
        return label(uid), None

    objects = Counter(label(uid) for uid in by_uid)
    links = Counter((kind, endpoint(a), endpoint(b)) for kind, a, b in data["edges"]
                    if kind.startswith("Piping") or "Nozzle" in kind)
    return objects, links


def bundle(folder, stem, tag, probe, edit=None):
    if {p.name for p in folder.iterdir()} != {stem + s for s in matrix.SUFFIXES}:
        raise ValueError("missing or extra export")
    audit.verify_xml(folder, runner.CHECKER, "P01")
    item = audit.measure(folder, probe, tag, stem, None if edit else folder.parent / "summary.json")
    data = pair.data_xml(folder / (stem + "_Data.xml"))
    if item["target"]["state"] != "recorded" or audit.co_ref_deltas(data):
        raise ValueError("missing target or repeated endpoint")
    if sum(r["name"] == tag for r in audit.valve_rows(data)) != 1:
        raise ValueError("ambiguous test target")
    value = matrix.reversed_sides(folder, stem, {"valve": item["target"]})
    result = dict(value=value, hashes=item["hashes"], bindings=item["binding_count"],
                  render=item["render"])
    old, new = edit or (None, None)
    return result, graph(data, new, old)


def texts(path):
    import ezdxf

    doc = ezdxf.readfile(path)
    return {e.dxf.handle: e.dxf.text if e.dxftype() == "TEXT" else e.text
            for e in doc.modelspace() if e.dxftype() in ("TEXT", "MTEXT")}


def validate_record(row, item, key, fmt, route, handle):
    if (row["key"], row["fmt"], row["mode"], row["stem"], row["handle"], row["old"]) != (
            key, fmt, route, item["stem"], handle, item["name"]):
        raise ValueError("source or label changed")
    if (not audit.TAG.fullmatch(row["new"]) or not audit.TAG.fullmatch(row["old"])
            or row["old"].startswith("BV") != row["new"].startswith("BV")
            or row["new"] == row["old"]):
        raise ValueError("invalid test edit")


def validate_conflicts(groups, before, after):
    """Count only owners of the reported class, while protecting all namesakes."""
    classes = {"VALVE": "PIDPipingComponent", "CONTROL_FUNCTION": "PIDControlSystemFunction",
               "INSTRUMENT": "PIDInstrument"}

    def owners(data, name):
        by_uid = {}
        for oid, uid, rep in data["links"].values():
            by_uid.setdefault(uid, []).append((oid, rep))
        return {uid: (data["kinds"][uid], sorted(by_uid.get(uid, [])))
                for uid, row in data["records"].items()
                if row["fields"].get("IObject", {}).get("Name") == name}

    seen, claimed = set(), set()
    for group in groups:
        name, kind = group["tag"], group["type_code"]
        handles = group["source_handles"]
        if (kind not in classes or not name or (kind, name) in seen
                or len(handles) < 2 or len(set(handles)) != len(handles)
                or any(not re.fullmatch("[0-9A-F]+", h) for h in handles)
                or claimed.intersection(handles)):
            raise ValueError("invalid duplicate group or repeated source")
        seen.add((kind, name))
        claimed.update(handles)
        left = owners(before, name)
        if left != owners(after, name):
            raise ValueError("a namesake changed model or representation")
        matches = [links for cls, links in left.values() if cls == classes[kind]]
        if (len(matches) != len(handles) or any(len(links) != 1 for links in matches)
                or len({links[0][0] for links in matches}) != len(handles)
                or len({links[0][1] for links in matches}) != len(handles)):
            raise ValueError("ambiguous or missing duplicate model")
    return len(claimed)


def inspect(root, record, item, source, original, probe, key, fmt, mode):
    name = item["stem"]
    trial = root / mode
    rc = audit.load_json(trial / "rc.json")
    if rc["rc"] != record["rc"] or ("--working-copy" in rc["args"]) != (mode == "working"):
        raise ValueError("wrong replay route")
    if mode == "strict" and key in BLOCKED:
        msg = (trial / "command.log").read_text(encoding="utf8", errors="replace")
        result = trial / "result"
        if (record["rc"] != 1 or "TAG_DUPLICATED_BLOCKS_SAVE" not in msg
                or not result.is_dir() or any(result.iterdir())):
            raise ValueError("unexpected failure or residual output")
        return {"status": "blocked_duplicate"}, None
    out = trial / "result/out"
    edited = trial / "result" / ("saved." + fmt)
    if record["rc"] or pair.fingerprint(edited) != record["saved"]:
        raise ValueError("failed or replaced cold-open copy")
    old, new, handle = record["old"], record["new"], record["handle"]
    if fmt == "dxf":
        actual = texts(edited)
        expected = dict(original)
        expected[handle] = expected[handle].replace(old, new)
        if actual != expected or expected == original:
            raise ValueError("unrelated or missing text edit")
    else:
        with edited.open("rb") as left, source.open("rb") as right:
            if left.read(6) != right.read(6):
                raise ValueError("DWG version changed")
    report = audit.load_json(out / (name + "_Coverage.json"))
    if bool(report.get("receiver_review")) != (key == "A00+"):
        raise ValueError("unexpected receiver decision")
    if mode == "working":
        review = report["working_copy"]
        if (review["engineering_approved"] is not False or review["label_handle"] != handle
                or (review["old_tag"], review["new_tag"]) != (old, new)
                or len(review["source_conflicts"]) != record["groups"]
                or bool(review["source_conflicts"]) != (key in BLOCKED)):
            raise ValueError("working copy scope changed")
        if review["source_conflicts"]:
            file = name + "_Data.xml"
            validate_conflicts(review["source_conflicts"], pair.data_xml(root / "direct/out" / file),
                               pair.data_xml(out / file))
    elif report.get("working_copy") is not None:
        raise ValueError("working output substituted for a strict export")
    outcome, graph_data = bundle(out, name, new, probe, (old, new))
    if record["hashes"] != {name + k: h for k, h in outcome["hashes"].items()}:
        raise ValueError("changed result hashes")
    return outcome, graph_data


def check_pins(pins, stems):
    receipts = pins["rounds"]
    if set(receipts) != {"1", "2"} or len({clean_input(v) for v in receipts.values()}) != 2:
        # Each replay receipt includes its distinct, absolute output directory.
        raise ValueError("missing or reused round receipt")
    programs = pins["programs"]
    if (set(programs) != {"pid193_probe", "pid_convert", "pid_author_replay"}
            or clean_input(pins["probe"]) != programs["pid193_probe"]):
        raise ValueError("candidate mismatch")
    for digest in programs.values():
        clean_input(digest)
    if set(pins["inputs"]) != stems or any(set(row) != set(FORMATS) for row in pins["inputs"].values()):
        raise ValueError("missing or unexpected input")


def validate_commands(folder, paths, pins, sample, fmt, reviewed, records):
    # Never execute command text or program paths read from these receipts.
    base = Path(pins["program_dir"])
    source = paths[fmt]
    seed, symbols, mapping = (pins[k] for k in ("seed", "symbols", "mapping"))
    direct = folder / "direct"
    cmd = [base / "pid_convert.exe", source, "--plant", "P01", "--seed-pid", seed,
           "--sym-dir", symbols, "--class-map", mapping, "--verify-plot",
           "--out", direct / "out", "--summary-json", direct / "summary.json"]
    if reviewed:
        cmd += ["--reviewed-new-receiver", pins["receiver"]]
    info = audit.load_json(direct / "rc.json")
    if info["rc"] != 0 or info["args"] != list(map(str, cmd)):
        raise ValueError("wrong direct input, program, resources or receiver mode")
    if records["working"]["new"] != records["strict"]["new"]:
        raise ValueError("strict and working routes used different edits")
    for route, record in records.items():
        dest = folder / route
        cmd = [base / "pid_author_replay.exe"]
        if route == "working":
            cmd.append("--working-copy")
        cmd += [source, seed, symbols, dest / "result", sample["name"], record["new"]]
        if reviewed:
            cmd.append(pins["receiver"])
        if audit.load_json(dest / "rc.json")["args"] != list(map(str, cmd)):
            raise ValueError("wrong replay input, program, edit or receiver mode")


def verify_materials(pins):
    for tool, digest in pins["programs"].items():
        file = audit.checked(Path(pins["program_dir"]) / (tool + ".exe"))
        if pair.fingerprint(file) != digest:
            raise ValueError("different candidate executable")
    resources = {"seed": pair.fingerprint(audit.checked(Path(pins["seed"]))),
                 "class_map": pair.fingerprint(audit.checked(Path(pins["mapping"]))),
                 "sym_dir": pair.snapshot_dir(audit.checked(Path(pins["symbols"]))),
                 "fonts": pair.snapshot_dir(audit.checked(Path(pins["fonts"])))}
    if pins["resources"] != resources:
        raise ValueError("replay resources changed")


def check_cohort(samples):
    if samples["A00"]["stem"] != "A00" or any(
            item["flows"] != (["ordinary", "reviewed"] if key == "A00" else ["ordinary"])
            for key, item in samples.items()):
        raise ValueError("wrong number of sample workflows")
    origins = {(item["stem"], item.get("handle")) for item in samples.values()}
    if len(origins) != len(samples):
        raise ValueError("source object reused for two candidates")
    if any(item["stem"] == "A00" for key, item in samples.items() if key != "A00"):
        raise ValueError("first drawing must be separate")


def check_original(sources, item):
    for fmt in FORMATS:
        if pair.fingerprint(sources[fmt]) != clean_input(item[fmt]):
            raise ValueError("wrong input version")


def verify(left, right, pins, probe):
    left, right = audit.checked(left), audit.checked(right)
    if left.samefile(right):
        raise ValueError("independent rounds required")
    if not probe or pair.fingerprint(audit.checked(probe)) != clean_input(pins["probe"]):
        raise ValueError("untrusted graphic probe")
    samples = {s["token"]: s for s in pins["samples"]}
    if (len(pins["samples"]) != 9 or set(samples) != set(FLOWS) - {"A00+"}
            or {k for k, s in samples.items() if s.get("priority")} != {"R007"}):
        raise ValueError("cohort changed")
    check_pins(pins, {item["stem"] for item in samples.values()})
    verify_materials(pins)
    check_cohort(samples)
    selected_edits = {}
    formats = {}
    for rep, folder in (("1", left), ("2", right)):
        seal = clean_input(pins["rounds"][rep])
        audit.verify(folder, seal)
        records = audit.load_json(folder / "routes.json")
        if set(records) != {f"{k}-{fmt}-{m}" for k in FLOWS for fmt in FORMATS
                            for m in ("working", "strict")}:
            raise ValueError("unexpected replay inventory")
        items = {}
        for key in FLOWS:
            item = samples[key.rstrip("+")]
            name = audit.safe_token(item["stem"])
            handle = pins["first_label"] if name == "A00" else item["handle"]
            sources = {fmt: audit.checked(Path(pins["inputs"][name][fmt])) for fmt in FORMATS}
            check_original(sources, item)
            original = texts(sources["dxf"])
            if (original.get(handle, "").strip() != item["name"]
                    or sum(v.strip() == item["name"] for v in original.values()) != 1):
                raise ValueError("wrong source handle")
            for fmt in FORMATS:
                root = folder / key / fmt
                routed = {m: records[f"{key}-{fmt}-{m}"] for m in ("working", "strict")}
                validate_commands(root, sources, pins, item, fmt, key == "A00+", routed)
                edit = routed["working"]["new"]
                if selected_edits.setdefault(key, edit) != edit:
                    raise ValueError("test edit differs across formats or rounds")
                direct_dir = root / "direct/out"
                cover = audit.load_json(direct_dir / (name + "_Coverage.json"))
                if bool(cover.get("receiver_review")) != (key == "A00+"):
                    raise ValueError("direct receiver mode changed")
                direct, baseline = bundle(direct_dir, name, item["name"], probe)
                row = {"direct": direct}
                for mode in ("working", "strict"):
                    record = routed[mode]
                    validate_record(record, item, key, fmt, mode, handle)
                    result, actual = inspect(root, record, item, sources[fmt], original, probe,
                                             key, fmt, mode)
                    if actual is not None and actual != baseline:
                        raise ValueError("changed graphic owner or pipe graph")
                    row[mode] = result
                items[key + "-" + fmt] = row
            check_original(sources, item)
        audit.verify(folder, seal)
        formats[rep] = items
    verify_materials(pins)
    if pair.fingerprint(probe) != pins["probe"]:
        raise ValueError("probe changed")
    return {"summary": check_repeats(formats), "formats": formats}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("first", "second", "pins", "probe", "out"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--pins-sha256", required=True)
    args = parser.parse_args(argv)
    try:
        raw = audit.checked(args.pins).read_bytes()
        if hashlib.sha256(raw).hexdigest() != clean_input(args.pins_sha256):
            raise ValueError("wrong identity receipt")
        roots = (args.first.resolve(), args.second.resolve())
        if any(args.out.resolve().is_relative_to(folder) for folder in roots):
            raise ValueError("output inside sealed input")
        result = verify(args.first, args.second, pair.readjson(raw), args.probe)
        if args.pins.read_bytes() != raw:
            raise ValueError("input receipt changed during verification")
        dest = audit.fresh(args.out)
        pair.dump(dest / "working-network.json", result)
        print("technical checks", result["summary"], "seal", audit.seal(dest))
    except (OSError, KeyError, ValueError, TypeError, AttributeError, IndexError,
            pair.AuditError) as error:
        print("invalid or incomplete evidence", type(error).__name__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
