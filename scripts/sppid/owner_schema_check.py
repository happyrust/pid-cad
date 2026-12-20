"""Audit the two backup maps and supplied owner schema against published evidence.

Inputs remain private. This command records offline evidence, never a live receipt.
"""

import argparse
import hashlib
import json
from collections import Counter, defaultdict
from pathlib import Path
import re
import sys
from xml.etree import ElementTree as ET

import owner_baseline as ob
import xml_spec_check


PROFILES = ("spf-owner-v1", "spf-owner-v2")


def check_profile(conf):
    if conf.get("profile") not in PROFILES or conf.get("plant") != "P01":
        raise ValueError("wrong profile or plant")


def schema(raw):
    root = ob.xml_bytes(raw)
    if root.get("Scope") != "Schema" or root.get("SchemaVersion") != "04.02.17.01":
        raise ValueError("not the verified 0402 schema")
    types = {}
    edges = defaultdict(lambda: defaultdict(set))
    for node in root:
        if node.tag == "Rel":
            link = node.find("IRel")
            if link is not None:
                edges[link.get("DefUID")][link.get("UID1")].add(link.get("UID2"))
        else:
            uid = ob.attr(node.find("IObject"), "UID")
            if uid:
                if uid in types and types[uid] != node.tag:
                    raise ValueError("conflicting definitions")
                types[uid] = node.tag
    return types, edges


def reachable(edges, seeds):
    pending = list(seeds)
    found = set()
    while pending:
        item = pending.pop()
        if item not in found:
            found.add(item)
            pending.extend(edges.get(item, ()))
    return found


def endpoints(edges, rel, classes):
    return [
        required in reachable(edges["Implies"], edges["Realizes"].get(cls, ()))
        for required, cls in zip(rel, classes, strict=True)
    ]


def rules_from_source(path):
    text = path.read_text("utf-8")
    header = re.search(
        r"pub const LEAF_LEVELS:.*?;\s*(\d+)\s*\]\s*=\s*\[(.*?)\n\];", text, re.S
    )
    if not header:
        raise ValueError("unrecognized LEAF_LEVELS declaration")
    rules = [
        (name, tuple(re.findall(r'\(\s*"(\w+)"\s*,\s*"@([^"]+)"', items)))
        for name, items in re.findall(
            r'\(\s*"(\w+)"\s*,\s*&\[(.*?)\]\s*,?\s*\)', header[2], re.S
        )
    ]
    if (
        not rules
        or len(set(rules)) != int(header[1])
        or len(rules) != int(header[1])
        or not all(p for _, p in rules)
    ):
        raise ValueError("incomplete or duplicate LEAF_LEVELS")
    return rules


def check_chain(types, edges, interface, items):
    seen = set()
    for field, uid in items:
        if (
            uid not in types
            or field not in edges["Exposes"].get(interface, ())
            or field in seen
        ):
            return False
        seen.add(field)
        scopes = edges["ScopedBy"].get(field, set())
        if not scopes:
            return False
        roots = {
            base
            for base, levels in edges["BaseEnumListForEnumLevel"].items()
            if levels & scopes
        }
        if uid not in reachable(edges["Contains"], roots | scopes):
            return False
    return all(
        b in edges["Contains"].get(a, ()) for (_, a), (_, b) in zip(items, items[1:])
    )


def audit(config, backups, reference, source, output):
    if output.exists() or output.resolve().is_relative_to(reference.resolve()):
        raise ValueError("choose a new independent output directory")
    conf = json.loads(config.read_text("utf-8-sig"))
    if not isinstance(conf, dict) or set(conf) != {
        "profile",
        "plant",
        "ef_schema",
        "pid_component",
        "doc_versioning",
    }:
        raise ValueError("invalid or extra profile keys")
    check_profile(conf)
    paths = {
        k: config.parent / conf[k]
        for k in ("ef_schema", "pid_component", "doc_versioning")
    }
    digest = {k: ob.digest(p) for k, p in paths.items()}
    maps = [ob.archive(p) for p in backups]
    if (
        len(maps) != 2
        or ob.digest(backups[0]) == ob.digest(backups[1])
        or maps[0][0] != maps[1][0]
        or any(len(m) != 1 for _, m in maps)
        or maps[0][1] != maps[1][1]
    ):
        raise ValueError(
            "need two distinct backups with the same PID set and one identical map"
        )
    raw = maps[0][1][0]
    digest["map"] = hashlib.sha256(raw).hexdigest()
    pinned = json.loads(
        Path(__file__).with_name("owner_profile_v1.json").read_text("utf-8")
    )
    if digest != pinned:
        raise ValueError("owner asset fingerprint mismatch")
    assets = {k: schema(path.read_bytes()) for k, path in paths.items()}
    ids, all_edges = assets["ef_schema"]
    pids, pedges = assets["pid_component"]
    spec = xml_spec_check.load_spec()
    for role, kind in [("data", "pid_component"), ("meta", "doc_versioning")]:
        definitions = assets[kind][0]
        for suffix, t in [("classes", "ClassDef"), ("relations", "RelDef")]:
            if any(definitions.get(uid) != t for uid in spec[role + "_" + suffix]):
                raise ValueError("unresolved " + role + " " + suffix)
    definition_root = ob.xml_bytes(paths["ef_schema"].read_bytes())
    rels = {
        ob.attr(r.find("IObject"), "UID"): r.find("IRel")
        for r in definition_root.findall("RelDef")
    }
    endpoint_rows = []
    for name, s in spec["data_relations"].items():
        definition = rels[name]
        required = definition.get("UID1"), definition.get("UID2")
        for pair in s["allowed_endpoints"]:
            endpoint_rows.append(
                [
                    name,
                    *pair,
                    all(endpoints(all_edges, required, pair)),
                    all(endpoints(pedges, required, pair)),
                ]
            )
    if not all(row[3] for row in endpoint_rows):
        raise ValueError("allowed endpoint outside global schema")
    map_edges, _ = ob.catalog_maps(raw)
    unknown = Counter()
    targets = set()
    for uid, dests in map_edges["MapEnumToEnum"].items():
        for target in dests:
            targets.add(target)
            if target not in ids or target not in pids:
                unknown[uid.rsplit("_", 1)[0]] += 1
    rules = rules_from_source(source)
    chain_rows = []
    for idx, (iface, items) in enumerate(rules, 1):
        ok = [
            check_chain(*assets[k], iface, items)
            for k in ("ef_schema", "pid_component")
        ]
        chain_rows.append([idx, iface, len(items), *ok])
    values = set()
    failures = []
    seen = 0
    for file in sorted(reference.rglob("*_Data.xml")):
        try:
            root = ob.xml_bytes(file.read_bytes())
            meta = ob.xml_bytes(
                file.with_name(file.name[:-9] + "_Meta.xml").read_bytes()
            )
            ob.identity(root, meta)
        except (ValueError, OSError, ob.expat.ExpatError, ET.ParseError):
            failures.append(seen + len(failures) + 1)
            continue
        seen += 1
        for e in root.iter():
            values.update(v[1:] for v in e.attrib.values() if v.startswith("@"))
    if seen == 0:
        raise ValueError("no valid pairs")
    if any(ob.digest(p) != digest[k] for k, p in paths.items()):
        raise ValueError("schema changed")
    summary = dict(
        profile=conf["profile"],
        scope="offline_installation",
        sha256=digest,
        ready_for_external_submission=False,
        reference_pairs=seen,
        invalid_pairs=failures,
        enum_values=len(values),
        missing_enum_values=len(values - (set(ids) & set(pids))),
        targets=len(targets),
        unresolved_map_targets=dict(unknown),
        matched_chains=sum(all(r[3:]) for r in chain_rows),
        chains=len(rules),
        distinct_edges=len(
            {(a, b) for _, steps in rules for (_, a), (_, b) in zip(steps, steps[1:])}
        ),
        global_endpoint_pairs=len(endpoint_rows),
        component_only_misses=sum(not row[4] for row in endpoint_rows),
    )
    output.mkdir(parents=True)
    ob.write_csv(
        output / "chains.csv", ["id", "interface", "depth", "global", "pid"], chain_rows
    )
    ob.write_csv(
        output / "endpoints.csv",
        ["relationship", "from", "to", "global", "pid"],
        endpoint_rows,
    )
    (output / "summary.json").write_text(
        json.dumps(summary, indent=2) + "\n", encoding="utf-8"
    )
    return summary


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for arg in ("config", "reference", "levels", "out"):
        p.add_argument("--" + arg, required=True, type=Path)
    p.add_argument("--backups", nargs=2, type=Path, required=True)
    a = p.parse_args()
    try:
        result = audit(a.config, a.backups, a.reference, a.levels, a.out)
    except (
        OSError,
        ValueError,
        KeyError,
        ob.expat.ExpatError,
        ET.ParseError,
        ob.zipfile.BadZipFile,
    ) as exc:
        print(exc, file=sys.stderr)
        return 2
    print(json.dumps(result))
    return int(
        bool(
            result["invalid_pairs"]
            or result["missing_enum_values"]
            or result["chains"] != result["matched_chains"]
            or result["unresolved_map_targets"]
        )
    )


if __name__ == "__main__":
    raise SystemExit(main())
