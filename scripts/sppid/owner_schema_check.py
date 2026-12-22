"""Audit the two backup maps and supplied owner schema against published evidence.

Inputs remain private. This command records offline evidence, never a live receipt.
"""

import argparse
import hashlib
import itertools
import json
import re
import sys
from collections import defaultdict
from pathlib import Path
from xml.etree import ElementTree as ET

import owner_baseline as ob
import owner_resolution as evidence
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
        r"pub const LEAF_LEVELS:.*?;\s*(\d+)\s*\]\s*=\s*\[(.*?)\n\];", text, re.DOTALL
    )
    if not header:
        raise ValueError("unrecognized LEAF_LEVELS declaration")
    rules = [
        (name, tuple(re.findall(r'\(\s*"(\w+)"\s*,\s*"@([^"]+)"', items)))
        for name, items in re.findall(
            r'\(\s*"(\w+)"\s*,\s*&\[(.*?)\]\s*,?\s*\)', header[2], re.DOTALL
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


def unique_fields(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate profile key")
        result[key] = value
    return result


def single_path(types, children, root, uid):
    """Follow the selected ancestry only, ignoring parents outside this scope."""
    parents = defaultdict(set)
    for parent in reachable(children, {root}):
        for child in children.get(parent, ()):
            parents[child].add(parent)
    seen = set()
    while uid != root:
        if uid in seen or types.get(uid) not in {"EnumListType", "EnumEnum"}:
            return False
        seen.add(uid)
        if len(parents[uid]) != 1:
            return False
        uid = next(iter(parents[uid]))
    return not parents[root]


def check_chain(types, edges, interface, items):
    if not items:
        return False
    seen = set()
    previous = None
    for field, uid in items:
        if (
            types.get(uid) not in {"EnumListType", "EnumEnum"}
            or field not in edges["Exposes"].get(interface, ())
            or field in seen
        ):
            return False
        seen.add(field)
        scopes = edges["ScopedBy"].get(field, set())
        if len(scopes) != 1:
            return False
        roots = {
            base
            for base, levels in edges["BaseEnumListForEnumLevel"].items()
            if levels & scopes
        }
        if len(roots) > 1:
            return False
        if not roots and types.get(next(iter(scopes))) == "EnumListLevelType":
            return False
        root = next(iter(roots or scopes))
        if root == uid or not single_path(types, edges["Contains"], root, uid):
            return False
        if previous is not None and uid not in edges["Contains"].get(previous, ()):
            return False
        previous = uid
    return True


def reference_inputs(folder):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("invalid reference directory")
    files = sorted(folder.rglob("*_Data.xml"))
    companions = {p.with_name(p.name[:-9] + "_Meta.xml") for p in files}
    if set(folder.rglob("*_Meta.xml")) != companions:
        raise ValueError("unpaired reference companion")
    inputs = set(files) | companions
    if any(
        f.is_symlink() or not f.resolve().is_relative_to(folder.resolve())
        for f in inputs
    ):
        raise ValueError("linked reference input")
    return {p: ob.digest(p) for p in sorted(inputs)}


def read_references(folder):
    inputs = reference_inputs(folder)
    documents, values, failures = set(), set(), []
    versions = xml_spec_check.load_spec()["data_container"]["fixed_attributes"]
    for number, data in enumerate(
        (p for p in inputs if p.name.endswith("_Data.xml")), 1
    ):
        try:
            root = ob.xml_bytes(data.read_bytes())
            meta = ob.xml_bytes(
                data.with_name(data.name[:-9] + "_Meta.xml").read_bytes()
            )
            _, uid = ob.identity(root, meta)
        except (ValueError, OSError, ob.expat.ExpatError, ET.ParseError):
            failures.append(number)
            continue
        key = uid.casefold()
        if key in documents:
            raise ValueError("duplicate reference document identity")
        documents.add(key)
        if root.get("Plant") != "P01" or any(
            root.get(k) != versions[k] for k in ("SchemaVersion", "SoftwareVersion")
        ):
            failures.append(number)
            continue
        for e in root.iter():
            values.update(v[1:] for v in e.attrib.values() if v.startswith("@"))
    seen = len(inputs) // 2 - len(failures)
    if seen == 0:
        raise ValueError("no valid pairs")
    if inputs != reference_inputs(folder):
        raise ValueError("reference changed")
    return values, failures, seen


def audit(config, backups, reference, source, output):
    if output.exists() or output.resolve().is_relative_to(reference.resolve()):
        raise ValueError("choose a new independent output directory")
    input_hashes = {p: ob.digest(p) for p in [source, config, *backups]}
    conf = json.loads(config.read_text("utf-8-sig"), object_pairs_hook=unique_fields)
    if not isinstance(conf, dict) or set(conf) != {
        "profile",
        "plant",
        "ef_schema",
        "pid_component",
        "doc_versioning",
    }:
        raise ValueError("invalid or extra profile keys")
    check_profile(conf)
    if any(not isinstance(v, str) or not v.strip() for v in conf.values()):
        raise ValueError("expected non-empty profile strings")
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
    definitions = {k: path.read_bytes() for k, path in paths.items()}
    if any(hashlib.sha256(b).hexdigest() != digest[k] for k, b in definitions.items()):
        raise ValueError("schema changed during read")
    assets = {k: schema(body) for k, body in definitions.items()}
    ids, all_edges = assets["ef_schema"]
    pids, pedges = assets["pid_component"]
    spec = xml_spec_check.load_spec()
    for role, kind in [("data", "pid_component"), ("meta", "doc_versioning")]:
        component_types = assets[kind][0]
        for suffix, t in [("classes", "ClassDef"), ("relations", "RelDef")]:
            if any(component_types.get(uid) != t for uid in spec[role + "_" + suffix]):
                raise ValueError("unresolved " + role + " " + suffix)
    definition_root = ob.xml_bytes(definitions["ef_schema"])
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
    rules = rules_from_source(source)
    chain_rows = []
    for idx, (iface, items) in enumerate(rules, 1):
        ok = [
            check_chain(*assets[k], iface, items)
            for k in ("ef_schema", "pid_component")
        ]
        chain_rows.append([idx, iface, len(items), *ok])
    values, failures, seen = read_references(reference)
    if any(ob.digest(p) != digest[k] for k, p in paths.items()):
        raise ValueError("schema changed")
    if any(ob.digest(p) != original for p, original in input_hashes.items()):
        raise ValueError("configuration, backup or source changed")
    summary = {
        "profile": conf["profile"],
        "scope": "offline_installation",
        "sha256": digest,
        "ready_for_external_submission": False,
        "reference_pairs": seen,
        "invalid_pairs": failures,
        "enum_values": len(values),
        "missing_enum_values": len(values - (set(ids) & set(pids))),
        "distinct_nodes": len({node for _, steps in rules for _, node in steps}),
        "matched_chains": sum(all(r[3:]) for r in chain_rows),
        "chains": len(rules),
        "distinct_edges": len(
            {
                (a, b)
                for _, steps in rules
                for (_, a), (_, b) in itertools.pairwise(steps)
            }
        ),
        "global_endpoint_pairs": len(endpoint_rows),
        "component_only_misses": sum(not row[4] for row in endpoint_rows),
    }
    output.mkdir(parents=True, exist_ok=False)
    decisions = evidence.mapping_evidence(raw, map_edges, ids, pids, values, output)
    summary["targets"] = decisions["target_count"]
    summary["map_resolution"] = decisions
    summary["tool_map"] = evidence.scoped_declarations(
        ob.xml_bytes(raw), all_edges, pedges, output
    )
    summary["required_interfaces"] = evidence.realization_evidence(
        definition_root, spec, output
    )
    summary["unresolved_map_targets"] = decisions["unresolved_by_source"]
    catalog = Path(__file__).resolve().parents[2] / "assets" / "pid-class-map.json"
    variants = json.loads(catalog.read_bytes())
    if len(variants["variants"]) != variants["total_variants"]:
        raise ValueError("incomplete class variant inventory")
    summary["contract"] = evidence.specification_evidence(
        spec, variants["variants"], assets, output
    )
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


def has_issues(result):
    return bool(
        result["invalid_pairs"]
        or result["missing_enum_values"]
        or result["chains"] != result["matched_chains"]
        or result["required_interfaces"]["missing_from_spec"]
        or result["contract"]["invalid_variants"]
        or result["contract"]["global_interface_misses"]
        or result["contract"]["invalid_unit_references"]
        or result["contract"]["non_direct_field_pairs"]
        or result["unresolved_map_targets"]
    )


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
    return int(has_issues(result))


if __name__ == "__main__":
    raise SystemExit(main())
