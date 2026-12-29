"""Targeted #264 exports and independent reopens of sealed historical saves only.

The working-copy and strict-save commands are never run here. No label is edited.
Raw command arguments, paths, identities and seal digests stay in the private run.
"""
import argparse
from collections import Counter
import os
import re
from pathlib import Path
import subprocess
import sys

import audit_network_sources as source
import compare_network_runs as compare
import phase1_network_audit as audit
import verify_working_network as working

pair = audit.pair
require = source.require
PROGRAMS = ("pid_convert", "pid193_probe", "pid264_reopen")
FLOWS = (*source.ORDER, "A00+")


def edit_receipt(item, flow, fmt, row):
    """The archived receipt describes an earlier technical edit, never a new approval."""
    token = audit.route_key(item, True)
    require(flow in FLOWS and token == flow.rstrip("+") and fmt in working.FORMATS
            and row["rc"] == int(flow in working.BLOCKED), "wrong historical trial")
    working.validate_record(row, item, flow, fmt, "strict", item["handle"])
    return dict(row, token=token)


def side_deltas(before, after):
    """Compare the numbered ports on physical sides, including a missing far end."""
    for value in (before, after):
        working.classify(value, value)
    require(before["axis"] == after["axis"], "physical axis changed")
    changed = {}
    for side in working.SIDES[before["axis"]]:
        a, b = [next((p for p in v["ports"] if p["side"] == side), None) for v in (before, after)]
        fields = [k for k in ("model", "diameter", "issues") if before[k] != after[k]]
        if (a is None) != (b is None):
            fields.append("lost" if b is None else "added")
        elif a is not None:
            fields.extend(k for k in sorted(a.keys() | b.keys()) if a.get(k) != b.get(k))
        if fields:
            changed[side] = fields
    return changed


def independent(first, second, a, b):
    require(not first.samefile(second) and working.clean_input(a) != working.clean_input(b),
            "reused round")


def programs(args):
    """Never run an executable selected by an evidence file."""
    receipt = source.sealed(args.tools, args.tools_seal)
    root = Path(__file__).resolve().parents[2]
    require(receipt["revision"] == source.REVISION and set(receipt["programs"]) == set(PROGRAMS)
            and receipt["source"] == pair.fingerprint(root / "examples/pid264_reopen.rs")
            and receipt["lock"] == pair.fingerprint(root / "Cargo.lock"),
            "unknown candidate tools")
    paths = {k: audit.checked(args.programs / (k + ".exe")) for k in PROGRAMS}
    for k, path in paths.items():
        require(pair.fingerprint(path) == working.clean_input(receipt["programs"][k]),
                "untrusted executable")
    return paths, receipt["programs"]


def resource_inventory(resources, seed, symbols, expected_seed):
    """Project the frozen per-file receipt into the offline writer format, without new approvals."""
    require(Path(resources["seed"]) == seed and Path(resources["symbols"]) == symbols
            and pair.fingerprint(audit.checked(seed)) == expected_seed, "different pinned project")
    table = resources["fingerprints"]
    require(sum(d == expected_seed for d in table.values()) == 1, "no unique seed")
    for digest in table.values():
        working.clean_input(digest)
    expected = {}
    for raw, digest in table.items():
        if digest == expected_seed:
            require(raw == seed.name, "wrong seed key")
            continue
        relative = raw.replace("\\", "/")
        parts = relative.split("/")
        require(relative.lower().endswith(".sym") and all(
            part not in ("", ".", "..") and ":" not in part and part.rstrip(" .") == part for part in parts),
            "unsafe project resource")
        norm = relative.lower()
        require(norm not in expected, "repeated symbol")
        expected[norm] = digest
    inventory = {}
    for file in sorted(symbols.rglob("*")):
        audit.checked(file)
        if file.is_dir():
            continue
        rel = file.relative_to(symbols).as_posix()
        require(rel.lower() in expected and file.resolve().is_relative_to(symbols.resolve()),
                "unlisted local resource")
        h = expected.pop(rel.lower())
        require(pair.fingerprint(file) == h, "changed source symbol")
        inventory[rel] = h
    require(inventory and not expected, "missing project symbol")
    return dict(paths=inventory)


def lock_inventory(pins, joined):
    path = audit.checked(Path(pins["mapping"]).parent / "project-resources.json")
    proof = source.sealed(path, joined["project_seal"])
    return resource_inventory(proof, Path(pins["seed"]), audit.checked(Path(pins["symbols"])),
                              pins["resources"]["seed"])


def material(pins):
    """Only use local resources explicitly pinned by the sealed F2 run."""
    values = {}
    for k, name in (("fonts", "fonts"), ("symbols", "sym_dir"), ("seed", "seed"), ("mapping", "class_map")):
        path = Path(pins[k])
        require(path.is_absolute() and (os.name != "nt" or path.drive.upper() in ("D:", "E:")),
                "unsafe resource location")
        path = audit.checked(path)
        digest = pair.snapshot_dir(path) if k in ("fonts", "symbols") else pair.fingerprint(path)
        require(digest == working.clean_input(pins["resources"][name]), "changed resource")
        values[k] = path
    return values


def commands(paths, res, pins, item, flow, fmt, old, dest):
    stem = audit.safe_token(item["stem"])
    original = audit.checked(Path(pins["inputs"][stem][fmt]))
    require(original.name == stem + "." + fmt and pair.fingerprint(original) == item[fmt],
            "changed input")
    direct = dest / "direct"
    cmd = [paths["pid_convert"], original, "--plant", "P01", "--seed-pid", res["seed"],
           "--sym-dir", res["symbols"], "--class-map", res["mapping"], "--verify-plot",
           "--out", direct / "out", "--summary-json", direct / "summary.json"]
    if flow == "A00+":
        cmd.extend(["--reviewed-new-receiver", pins["receiver"]])
    yield "direct", list(map(str, cmd))
    if flow not in working.BLOCKED:
        saved = audit.checked(old / flow / fmt / "strict/result" / ("saved." + fmt))
        yield "cold", list(map(str, [paths["pid264_reopen"], saved, stem, res["seed"], res["symbols"],
                                     dest / "cold/out"]))


def run_once(cmd, folder, env):
    audit.fresh(folder)
    with (folder / "command.log").open("xb") as log:
        proc = subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                              shell=False, cwd=folder, env=env, timeout=900)
    pair.dump(folder / "rc.json", {"args": cmd, "rc": proc.returncode})
    return proc.returncode


def execute(args, joined, pins):
    paths, hashes = programs(args)
    resources = material(pins)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("OCS_PID_", "PID_PLOT_", "SPPID_"))}
    env.update(PID_PLOT_FONTS=str(resources["fonts"]), RUST_MIN_STACK="67108864")
    old = args.history / "live92" / ("round" + args.round)
    records = audit.load_json(old / "routes.json")
    root = audit.fresh(args.out)
    lock = root / "symbol-inventory.json"
    pair.dump(lock, lock_inventory(pins, joined))
    digest = pair.fingerprint(lock)
    env.update(OCS_PID_SYM_LOCK=str(lock), OCS_PID_SYM_LOCK_SHA256=digest)
    pair.dump(root / "run.json", dict(round=args.round, mapping=args.mapping_seal, symbol_lock=digest,
                                     history=args.history_seal, tools=args.tools_seal, programs=hashes))
    counts = Counter()
    for flow in FLOWS:
        item = joined["instances"][flow.rstrip("+")]["identity"]
        audit.fresh(root / flow)
        for fmt in working.FORMATS:
            dest = audit.fresh(root / flow / fmt)
            row = edit_receipt(item, flow, fmt, records[f"{flow}-{fmt}-strict"])
            audit.pinned_edit(item, dict(row, **{
                ext: pair.fingerprint(Path(pins["inputs"][item["stem"]][ext])) for ext in working.FORMATS}))
            for mode, cmd in commands(paths, resources, pins, item, flow, fmt, old, dest):
                if mode == "cold":
                    require(pair.fingerprint(Path(cmd[1])) == row["saved"], "wrong archived save")
                rc = run_once(cmd, dest / mode, env)
                counts[mode + ("_refused" if rc else "")] += 1
        print("captured", flow, flush=True)
    programs(args)
    material(pins)
    require(source.sealed(lock, digest) == lock_inventory(pins, joined), "resource drift")
    audit.verify(old, pins["rounds"][args.round])
    require(counts["direct"] + counts["direct_refused"] == 20 and
            counts["cold"] + counts["cold_refused"] == 12, "incomplete trials")
    print("technical trials", dict(counts), "seal", audit.seal(root))
    return int(bool(counts["direct_refused"] or counts["cold_refused"]))


def port_owners(data, tag):
    """Preserve peer identities even when their classes coincide."""
    target = source.only(x for x in audit.valve_rows(data) if x["name"] == tag)
    owners = {}
    for pipe in pair.topology(data)["segments"]["Piping"]:
        for slot, port in pipe["ends"].items():
            if port.get("owner_uid") != target["uid"]:
                continue
            number = pair.name_row(data, port["uid"])["name"]
            peer = pipe["ends"].get({"1": "2", "2": "1"}[slot]) or {}
            require(number and number not in owners, "ambiguous numbered peer")
            owners[number] = {k: peer.get(k) for k in ("uid", "class", "owner_uid", "owner_class", "owner_label")}
    return owners


def object_delta(before, after):
    """Count changes in model records independently from representation bindings."""
    delta = Counter(after["kinds"].values())
    delta.subtract(before["kinds"].values())
    return {k: n for k, n in sorted(delta.items()) if n}


def binding_delta(before, after, old, new):
    """Count changes by class and normalized name while preserving the original graph check."""
    def signatures(data):
        rows = Counter()
        for _, uid, _ in data["links"].values():
            tag = pair.ident(pair.name_row(data, uid))
            rows[(data["kinds"][uid], old if tag == new else tag)] += 1
        return rows

    left, right = signatures(before), signatures(after)
    return {k: dict(Counter(cls for (cls, _) in rows.elements()))
            for k, rows in (("added", right - left), ("removed", left - right))}


def changed_peer_fields(before, after, value):
    """Separate a different UID from a changed port type or changed owner name."""
    return {p["side"]: sorted(k for k in before[n].keys() | after[n].keys()
                              if before[n].get(k) != after[n].get(k))
            for p in value["ports"] if (n := p["port_number"]) in before and n in after
            and before[n] != after[n]}


def compare_owners(before, after, valve):
    numbers = {p["port_number"]: p["side"] for p in valve["ports"]}
    require(len(numbers) == len(valve["ports"]) and set(after) == set(numbers), "unmapped peer")
    return [numbers[n] for n in sorted(before.keys() & after.keys()) if before[n] != after[n]]


def refusal(folder, mode, rc):
    """Retain a clean refusal as a finding. No failed route can supply a port."""
    require(type(rc) is int and rc != 0 and mode in ("cold", "direct"), "missing failure status")
    allowed = {"command.log", "rc.json", "out"}
    if mode == "direct":
        allowed.add("summary.json")
    require({p.name for p in folder.iterdir()} <= allowed, "extra output after refusal")
    out = folder / "out"
    require(not out.exists() or (out.is_dir() and not any(out.iterdir())), "partial delivery")
    message = (folder / "command.log").read_text(encoding="utf-8", errors="replace")
    pattern = r"符号图元\s*([0-9]+)\s*缺少阀门位号"
    matches = re.findall(pattern, message)
    known = rc == 1 and len(matches) == 1 and "panicked" not in message
    lock = rc == 1 and "请指定唯一的项目符号库锁版依据" in message and "panicked" not in message
    if mode == "direct":
        summary = audit.load_json(folder / "summary.json")
        require(summary["files_failed"] == 1 and not summary["files_converted"]
                and not summary["pid_files_written"] and not summary["pdf_files_plotted"]
                and not summary["files_sha256"], "failed conversion left a delivery")
        errors = summary["errors"]
        known = known and len(errors) == 1 and re.findall(pattern, pair.compact(errors)) == matches
        lock = lock and len(errors) == 1 and "请指定唯一的项目符号库锁版依据" in pair.compact(errors)
    reason = "missing_valve_tag" if known else "missing_symbol_lock" if lock else "unexpected_failure"
    return dict(status="refused", rc=rc, reason=reason, reported=matches)


def current_sides(obj, direct):
    if direct.get("status") == "refused":
        return {s: dict(candidate_position=pos, state="not_exported", current_port=None)
                for s, pos in obj["positions"].items()}
    result = source.join_sides(obj, direct["value"])
    for side in result.values():
        side["current_port"] = side.pop("historical_port")
    return result


def check_output(folder, cmd, item, flow, mode, probe, row):
    receipt = audit.load_json(folder / "rc.json")
    require(receipt["args"] == cmd and type(receipt["rc"]) is int, "wrong invocation")
    if receipt["rc"]:
        return refusal(folder, mode, receipt["rc"]), None
    log = audit.checked(folder / "command.log")
    if mode == "cold":
        require(re.fullmatch(r"reopened in process [1-9][0-9]*", log.read_text("utf-8").strip()),
                "missing separate process")
    out = folder / "out"
    stem = item["stem"]
    report = audit.load_json(out / (stem + "_Coverage.json"))
    require(bool(report.get("receiver_review")) == (flow == "A00+")
            and report.get("working_copy") is None, "different export route")
    edit = (row["old"], row["new"]) if mode == "cold" else None
    tag = row["new"] if edit else item["name"]
    value, graph = working.bundle(out, stem, tag, probe, edit)
    data = pair.data_xml(out / (stem + "_Data.xml"))
    source.check_xml(data, tag, value["value"])
    labels = Counter(x["name"] for x in audit.valve_rows(data))
    require(labels[tag] == 1 and not labels[item["name"] if edit else row["new"]],
            "lost or duplicated target")
    if mode == "direct":
        summary = audit.load_json(folder / "summary.json")
        require(summary["files_sha256"] == {stem + k: v for k, v in value["hashes"].items()}
                and summary["files_converted"] == 1 and not summary["files_failed"]
                and not summary["errors"], "wrong direct receipt")
    return dict(value, peers=port_owners(data, tag)), graph


def inspect_round(folder, rep, seal, args, joined, pins, paths, hashes, res, measured):
    audit.verify(folder, seal)
    lock = folder / "symbol-inventory.json"
    require(audit.load_json(lock) == lock_inventory(pins, joined), "different symbol catalogue")
    require(audit.load_json(folder / "run.json") == dict(round=rep, mapping=args.mapping_seal,
            symbol_lock=pair.fingerprint(lock),
            history=args.history_seal, tools=args.tools_seal, programs=hashes), "unrelated run")
    require({p.name for p in folder.iterdir()} == {*FLOWS, "manifest.json", "run.json", "symbol-inventory.json"},
            "wrong routes")
    old = args.history / "live92" / ("round" + rep)
    records = audit.load_json(old / "routes.json")
    results = {}
    for flow in FLOWS:
        item = joined["instances"][flow.rstrip("+")]["identity"]
        stem = item["stem"]
        require({p.name for p in (folder / flow).iterdir()} == set(working.FORMATS), "wrong formats")
        rows = {fmt: edit_receipt(item, flow, fmt, records[f"{flow}-{fmt}-strict"]) for fmt in working.FORMATS}
        require(rows["dwg"]["new"] == rows["dxf"]["new"], "different archived label")
        inputs = {fmt: pair.fingerprint(Path(pins["inputs"][stem][fmt])) for fmt in working.FORMATS}
        details = {}
        for fmt in working.FORMATS:
            row = rows[fmt]
            audit.pinned_edit(item, dict(row, **inputs))
            dest = folder / flow / fmt
            expected = {"direct"} if flow in working.BLOCKED else {"direct", "cold"}
            require({p.name for p in dest.iterdir()} == expected, "missing or extraneous route")
            observations, graphs = {}, {}
            for mode, cmd in commands(paths, res, pins, item, flow, fmt, old, dest):
                obs, graphs[mode] = check_output(dest / mode, cmd, item, flow, mode, paths["pid193_probe"], row)
                if "status" in obs:
                    require(obs["reason"] == "missing_valve_tag", "unclassified export failure")
                    observations[mode] = obs
                    continue
                prior = "strict" if mode == "cold" else "direct"
                original = measured["formats"][rep][flow + "-" + fmt][prior]
                root = old / flow / fmt / prior
                xml = (root / "result" if mode == "cold" else root) / "out" / (stem + "_Data.xml")
                prior_peers = port_owners(pair.data_xml(xml), row["new"] if mode == "cold" else row["old"])
                if mode == "cold":
                    saved = pair.fingerprint(Path(cmd[1]))
                    require(saved == row["saved"], "changed archived copy")
                    historical = dict(status="single_edit", edit=row, evidence_key=dest.parent.name.rstrip("+"),
                                      saved=row["saved"], cold=dict(saved=saved, program=hashes["pid264_reopen"],
                                                                 verified=True))
                    compare.check_current_trial(item, historical, hashes["pid264_reopen"])
                obs.update(history_delta=side_deltas(original["value"], obs["value"]),
                           historical_peer_changes=compare_owners(prior_peers, obs["peers"], obs["value"]),
                           binding_delta=obs["bindings"] - original["bindings"],
                           file_changes=sorted(s for s, h in obs["hashes"].items() if original["hashes"][s] != h))
                observations[mode] = obs
            if graphs.get("cold") is not None and graphs["direct"] is not None:
                direct, cold = observations["direct"], observations["cold"]
                first, second = (pair.data_xml(dest / mode / "out" / (stem + "_Data.xml"))
                                 for mode in ("direct", "cold"))
                cold.update(object_delta=object_delta(first, second),
                            binding_changes=binding_delta(first, second, row["old"], row["new"]),
                            peer_fields=changed_peer_fields(direct["peers"], cold["peers"], cold["value"]))
                cold.update(direct_delta=side_deltas(direct["value"], cold["value"]),
                            direct_peer_changes=compare_owners(direct["peers"], cold["peers"], cold["value"]),
                            same_graph=graphs["direct"] == graphs["cold"])
            details[fmt] = observations
        results[flow] = details
    audit.verify(folder, seal)
    audit.verify(old, pins["rounds"][rep])
    return results


def compare_rechecks(one, two, joined):
    require(one == two and set(one) == set(FLOWS), "different or incomplete repeats")
    states, counts, cross, changed, refused = Counter(), Counter(), Counter(), {}, {}
    matrix = {}
    for flow in FLOWS:
        details = one[flow]
        expect = {"direct"} if flow in working.BLOCKED else {"direct", "cold"}
        require(set(details) == set(working.FORMATS) and all(set(v) == expect for v in details.values()),
                "missing or unexpected trials")
        obj = joined["instances"][flow.rstrip("+")]["source"]
        matrix[flow] = current_sides(obj, details["dwg"]["direct"])
        states.update(r["state"] for r in matrix[flow].values())
        for mode, row in details["dwg"].items():
            other = details["dxf"][mode]
            if "status" in row or "status" in other:
                require(row.get("status") == "refused" and row.get("reason") == "missing_valve_tag"
                        and row == other, "inconsistent refusal")
                refused[f"{flow}-{mode}"] = {fmt: details[fmt][mode] for fmt in working.FORMATS}
                counts[mode + "_refused"] += 4
                continue
            require(type(row["bindings"]) is int and row["bindings"] > 0
                    and all(row[k] == other[k] for k in ("value", "peers", "bindings"))
                    and all(set(r["hashes"]) == set(working.matrix.SUFFIXES) for r in (row, other))
                    and all(row["hashes"][key] == other["hashes"][key] for key in ("_Data.xml", "_Meta.xml")),
                    "cross-format identity or XML changed")
            cross.update(k for k in row["hashes"] if row["hashes"][k] != other["hashes"][k])
            counts[mode] += 4
            for fmt in working.FORMATS:
                obs = details[fmt][mode]
                findings = {k: obs[k] for k in ("history_delta", "historical_peer_changes", "direct_delta",
                                                "direct_peer_changes") if obs.get(k)}
                if obs.get("same_graph") is False:
                    findings["different_graph"] = True
                if findings:
                    changed[f"{flow}-{fmt}-{mode}"] = findings
    require(sum(states.values()) == 20 and counts["cold"] + counts["cold_refused"] == 24
            and counts["direct"] + counts["direct_refused"] == 40, "wrong coverage")
    measured_links = sum(obs["bindings"] for f in one.values() for values in f.values()
                         for obs in values.values() if "bindings" in obs)
    return dict(outcomes=dict(counts), current_sides=matrix, counts=dict(states), refusals=refused,
                checked_bindings=2 * measured_links,
                verified_files=5 * (counts["direct"] + counts["cold"]),
                cross_format_files_per_round=dict(cross), changes=changed,
                approved_reexports=0, engineering_approved=False)


def verify(args, joined, pins):
    paths, hashes = programs(args)
    res = material(pins)
    independent(args.first, args.second, args.first_seal, args.second_seal)
    measured = source.sealed(args.history / "live92/measured23.json", joined["measured_seal"])
    rounds = [inspect_round(root, rep, seal, args, joined, pins, paths, hashes, res, measured)
              for root, rep, seal in ((args.first, "1", args.first_seal), (args.second, "2", args.second_seal))]
    summary = compare_rechecks(*rounds, joined)
    programs(args)
    material(pins)
    dest = audit.fresh(args.out)
    pair.dump(dest / "recheck.json", dict(summary=summary, results=rounds[0], mapping=args.mapping_seal,
                                         history=args.history_seal, programs=args.tools_seal,
                                         rounds=[args.first_seal, args.second_seal]))
    audit.seal(dest)
    print("technical readback", summary["outcomes"], summary["counts"],
          "changes on observed outputs", len(summary["changes"]), "engineering pending")
    return int(bool(summary["changes"] or summary["refusals"]))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("mapping", "history", "tools"):
        parser.add_argument("--" + name, type=Path, required=True)
        parser.add_argument("--" + name + "-seal", required=True)
    parser.add_argument("--programs", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--round", choices=("1", "2"))
    for name in ("first", "second"):
        parser.add_argument("--" + name, type=Path)
        parser.add_argument("--" + name + "-seal")
    args = parser.parse_args(argv)
    supplied = [args.first, args.first_seal, args.second, args.second_seal]
    if (args.round and any(supplied)) or (not args.round and not all(supplied)):
        parser.error("supply either --round for capture or two sealed runs for readback")
    try:
        args.out = audit.checked(args.out)
        require(all(not args.out.resolve().is_relative_to(p.resolve())
                    for p in (args.mapping, args.history, args.programs)), "overlapping directories")
        joined = source.reconcile(args)
        pins = source.sealed(args.history / "live92/pins-v2.json", joined["pins_seal"])
        inputs = [Path(pins[k]) for k in ("fonts", "symbols", "seed", "mapping")]
        inputs.extend(Path(p) for row in pins["inputs"].values() for p in row.values())
        require(all(not args.out.resolve().is_relative_to((p if p.is_dir() else p.parent).resolve())
                    for p in inputs), "output overlaps an isolated resource")
        if not args.round:
            require(all(not args.out.resolve().is_relative_to(p.resolve()) for p in (args.first, args.second)),
                    "output inside a run")
            return verify(args, joined, pins)
        return execute(args, joined, pins)
    except (OSError, ValueError, TypeError, KeyError, IndexError, AttributeError, ImportError,
            pair.AuditError, subprocess.SubprocessError) as error:
        print("invalid or incomplete recheck", type(error).__name__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
