"""Read all twelve first-sheet valves from a sealed #264 run, without granting approval."""
import argparse
from collections import Counter, defaultdict
from pathlib import Path
import os
import sys

import compare_network_runs as comparison
import phase1_network_audit as audit

pair = audit.pair


def compare_sides(direct, edited):
    """Keep missing ports separate from pipes that lost their opposite end."""
    directions = {"horizontal": ("left", "right"), "vertical": ("lower", "upper")}
    if direct.get("axis") not in directions or direct["axis"] != edited.get("axis"):
        raise ValueError("missing or changed valve axis")
    sides = directions[direct["axis"]]

    def positions(item):
        ports = item["ports"]
        result = {p["side"]: p for p in ports}
        if len(result) != len(ports) or not result.keys() <= set(sides):
            raise ValueError("invalid physical sides")
        numbers = [p.get("port_number") for p in ports]
        if not all(numbers) or len(numbers) != len(set(numbers)):
            raise ValueError("missing or ambiguous port number")
        return result

    before, after = positions(direct), positions(edited)
    result = {}
    for side in sides:
        a, b = before.get(side), after.get(side)
        if a is None:
            state = "unrecorded" if b is None else "added_port"
        elif b is None:
            state = "lost_port"
        elif a.get("opposite") and not b.get("opposite"):
            state = "lost_peer"
        else:
            state = "same" if a == b else "changed"
        result[side] = state
    return result


def reconcile_names(source, names, edit=None):
    """Require a bijection with the original text handles, including the single approved test edit."""
    if not source or not all(source.values()) or len(set(source.values())) != len(source):
        raise ValueError("ambiguous text handles")
    expected = {handle: name for name, handle in source.items()}
    if edit is not None:
        old, new = edit
        if old not in source or new in source or not audit.TAG.fullmatch(new):
            raise ValueError("invalid test edit")
        expected[source[old]] = new
    if Counter(names) != Counter(expected.values()):
        raise ValueError("missing, doubled or unexpected valve")
    return expected


def check_routes(samples):
    expected = {(n, fmt, mode) for n in (1, 2) for fmt in ("dwg", "dxf")
                for mode in ("ordinary", "reviewed")}
    keys = [(row["round"], row["format"], row["flow"]) for row in samples]
    if (len(keys) != len(expected) or set(keys) != expected
            or any(row["status"] != "single_edit" for row in samples)):
        raise ValueError("need all eight successful pilot trials")



def read_valves(bundle, source, probe, edit=None):
    """Reconstruct the whole group from this bundle's Data, Meta and live graphic bindings."""
    data = pair.data_xml(bundle / "A00_Data.xml")
    pair.check_meta(bundle / "A00_Meta.xml", data, "A00")
    if data["header"]["DocName"] != "A00":
        raise ValueError("wrong first drawing")
    binary = pair.binary_probe(bundle / "A00.pid", data, probe, os.environ.copy())
    if binary["extra_model_links"]:
        raise ValueError("unaccounted graphic bindings")
    names = reconcile_names(source, [v["name"] for v in audit.valve_rows(data)], edit)
    graphics = defaultdict(list)
    for oid, owner, _ in data["links"].values():
        graphics[owner].append(oid)
    result = {}
    for handle, name in names.items():
        target = audit.endpoints(data, binary, name)
        if target["state"] != "recorded":
            raise ValueError("unresolved first drawing valve")
        review = target["review"]
        ids = set(review["graphic_oids"])
        for binding in review["bindings"]:
            oid, = graphics[binding["connector"]]
            ids.add(oid)
            binding["graphic_oid"] = oid
            number = pair.name_row(data, binding["port"])["name"]
            if not number.isdecimal():
                raise ValueError("missing port number")
            binding["port_number"] = number
        target["geometry"] = [g for g in binary["geometry"] if g[1] in ids]
        result[handle] = comparison.physical_sides(target)
    return result


def inspect(folder, seal, probe):
    import ezdxf

    audit.verify(folder, seal)
    manifest = audit.private_inputs(folder / "cases.json")
    if pair.fingerprint(audit.checked(probe)) != manifest["programs"]["pid193_probe"]:
        raise ValueError("wrong graphic probe")
    first, = [c for c in manifest["samples"] if c["token"] == "A00"]
    evidence = audit.load_json(folder / "result/A00.json")
    if (first != evidence["identity"] or first["stem"] != "A00"
            or sorted(first["flows"]) != ["ordinary", "reviewed"]):
        raise ValueError("wrong pilot sample")
    check_routes(evidence["samples"])
    for fmt in ("dwg", "dxf"):
        original = folder / "inputs/first" / fmt / ("A00." + fmt)
        if pair.fingerprint(original) != first[fmt]:
            raise ValueError("wrong first drawing input")
    source = {}
    dxf = folder / "inputs/first/dxf/A00.dxf"
    for v in audit.source_valves(ezdxf.readfile(dxf)):
        if v["name"] in source or v["handle"] in source.values():
            raise ValueError("repeated original label or handle")
        source[v["name"]] = v["handle"]
    if (len(source) != 12 or first["name"] not in source
            or source[first["name"]] != manifest["first_source"]["handle"]):
        raise ValueError("incomplete or unpinned pilot")
    observations = {}
    for row in evidence["samples"]:
        fmt, mode = row["format"], row["flow"]
        path = folder / ("rep%d" % row["round"]) / "A00" / mode / fmt
        if row["source"] != first[fmt] or pair.fingerprint(path / ("A00." + fmt)) != first[fmt]:
            raise ValueError("changed replay input")
        edit = audit.load_json(path / "edit.json")
        if (edit != row["edit"] or type(edit["index"]) is not int or edit["index"] < 0
                or edit["index"] >= 12):
            raise ValueError("inconsistent edit")
        replay = path / ("edit-%02d" % edit["index"]) / "bundle"
        if pair.fingerprint(replay / ("saved." + fmt)) != row["saved"]:
            raise ValueError("wrong saved drawing")
        direct = read_valves(path / "direct/out", source, probe)
        edited = read_valves(replay / "out", source, probe, (edit["old"], edit["new"]))
        if edit["old"] == first["name"]:
            raise ValueError("pilot valve must be an unchanged control")
        current = {"edit": edit, "direct": direct, "edited": edited}
        if observations.setdefault(mode, current) != current:
            raise ValueError("pilot disagrees across formats or trials")
    audit.verify(folder, seal)
    if pair.fingerprint(audit.checked(probe)) != manifest["programs"]["pid193_probe"]:
        raise ValueError("changed graphic probe")
    return {"source": source, "sample": first, "pin": manifest["first_source"],
            "candidate": manifest["candidate"], "resources": manifest["resources"],
            "observations": observations}


def summarize(observations):
    if set(observations) != {"ordinary", "reviewed"}:
        raise ValueError("incomplete flow set")
    results = {}
    seen = None
    for mode, record in observations.items():
        before, after = record["direct"], record["edited"]
        if (len(before) != 12 or before.keys() != after.keys()
                or (seen is not None and before.keys() != seen)):
            raise ValueError("incomplete valve set")
        seen = before.keys()
        sides = {h: compare_sides(v, after[h]) for h, v in before.items()}
        counts = Counter(s for row in sides.values() for s in row.values())
        changed = [h for h, v in before.items()
                   if any(v[key] != after[h][key] for key in ("model", "diameter", "issues"))]
        results[mode] = {"sides": sides, "counts": dict(counts), "changed_valves": sorted(changed)}
    return results


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("first", "second", "probe", "out"):
        parser.add_argument("--" + key, required=True, type=Path)
    for key in ("first-seal", "second-seal"):
        parser.add_argument("--" + key, required=True)
    args = parser.parse_args(argv)
    try:
        if args.first.samefile(args.second):
            raise ValueError("need independent replay folders")
        target = audit.checked(args.out)
        if any(audit.checked(p) in (target, *target.parents) for p in (args.first, args.second)):
            raise ValueError("output overlaps sealed evidence")
        a = inspect(args.first, args.first_seal, args.probe)
        b = inspect(args.second, args.second_seal, args.probe)
        if a != b:
            raise ValueError("pilot differs between runs")
        result = summarize(a["observations"])
        out = audit.fresh(target)
        pair.dump(out / "pilot.json", {"first_seal": args.first_seal, "second_seal": args.second_seal,
                                       "data": a, "results": result, "engineering_approved": False})
        print("pilot seal", audit.seal(out))
        for mode, stats in result.items():
            print(mode, stats["counts"])
        return int(any(s["counts"] != {"same": 24} or s["changed_valves"] for s in result.values()))
    except (ValueError, OSError, KeyError, TypeError, IndexError, pair.AuditError, ImportError) as exc:
        print("invalid pilot evidence or dependency:", type(exc).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
