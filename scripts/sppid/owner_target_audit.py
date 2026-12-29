"""Offline audit of unresolved forward SPF targets. Never infer a replacement.

Each output record identifies its original edge(s) by one-based row number in
the sorted enum-edges table. Identifiers and observed values stay local.
"""

import argparse
import hashlib
import json
import sys
from collections import Counter, defaultdict
from functools import lru_cache
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.parsers import expat

import owner_resolution as resolution
import owner_review_batch as batch
import owner_schema_check as schema
import pid_candidate

ENUM = "SPMapEnumDef"
UNIT = "SPMapUoMDef"
LISTS = {ENUM: "SPMapEnumListDef", UNIT: "SPMapUoMListDef"}
ROOTS = {ENUM: "EnumListType", UNIT: "UoMListType"}


def directory(tool):
    forward = defaultdict(lambda: defaultdict(set))
    backward = defaultdict(lambda: defaultdict(set))
    unqualified = set()
    for relation in tool.findall("Rel"):
        rel = relation.find("IRel")
        kind, left, right = (rel.get(k) for k in ("DefUID", "UID1", "UID2"))
        if not kind or not left or not right:
            raise ValueError("empty_endpoint")
        if kind == "MapPropertyToProperty":
            context = relation.find("IMapRel")
            if context is None or not context.get("End2MapValue", "").strip():
                unqualified.add(left)
        forward[kind][left].add(right)
        backward[kind][right].add(left)
    return forward, backward, unqualified


def field_roots(graph, name):
    scopes = graph["ScopedBy"].get(name, ())
    if len(scopes) != 1:
        return set()
    roots = {
        base
        for base, levels in graph["BaseEnumListForEnumLevel"].items()
        if levels.intersection(scopes)
    }
    return roots or set(scopes)


def duplicate_codes(tool, rev):
    """Compare populated tool codes only within the same source list."""
    owners = defaultdict(set)
    for node in tool.findall(ENUM):
        uid = node.find("IObject").get("UID")
        for item in node.findall("IMapEnumDef"):
            code = item.get("MapEnumNumber", "").strip()
            if code:
                for group in rev["MapEnumListMapEnum"].get(uid, ()):
                    owners[group, code].add(uid)
    return {uid for ids in owners.values() if len(ids) > 1 for uid in ids}


def classify(index, tool, spec, observations):
    """Join target identities, tool lists, scoped routes and actual uses separately."""
    fwd, rev, unqualified = directory(tool)
    collisions = duplicate_codes(tool, rev)
    types = index.origins
    defs = index.definitions
    legal = {
        (cls, iface, field)
        for cls, obj in spec["data_classes"].items()
        for iface, attrs in obj["interface_attributes"].items()
        for field in attrs["allowed"]
    }
    keys = defaultdict(set)
    for cls, iface, field in legal:
        keys[cls, field].add((cls, iface, field))
        keys[iface, field].add((cls, iface, field))

    @lru_cache(None)
    def scope_failure(owner, field, root):
        for kinds, graph in defs:
            if kinds.get(owner) not in {"ClassDef", "InterfaceDef"}:
                return "unknown_owner"
            if kinds.get(field) != "PropertyDef":
                return "unknown_property"
            candidates = resolution.interface_set(graph, owner) | {owner}
            if not any(field in graph["Exposes"].get(i, ()) for i in candidates):
                return "unexposed"
            if field_roots(graph, field) != {root}:
                return "wrong_root"
            (level,) = graph["ScopedBy"][field]
            if level != root and kinds.get(level) != "EnumListLevelType":
                return "wrong_level"
        return None

    @lru_cache(None)
    def ambiguous_path(kind, node):
        """Follow the entire tool-side parent chain, including the first node."""
        visited = set()
        while True:
            parents = rev[kind].get(node, ())
            if node in visited or len(parents) > 1:
                return True
            if not parents:
                return False
            visited.add(node)
            (node,) = parents

    @lru_cache(None)
    def member(root, value):
        return (
            value not in index.unresolved
            and value != root
            and all(
                schema.single_path(kinds, graph["Contains"], root, value)
                for kinds, graph in defs
            )
        )

    assignments = Counter()
    by_value = Counter()
    by_literal = Counter()
    totals = Counter()
    for (cls, iface, field, raw), n in observations.items():
        if type(n) is not int or n < 1 or not isinstance(raw, str):
            raise ValueError("bad_observation")
        if raw.startswith("@"):
            by_value[raw[1:]] += n
        else:
            by_literal[raw] += n
        if (cls, iface, field) not in legal or not raw:
            continue
        totals[cls, iface, field] += n
        if raw.startswith("@") and all(
            kinds.get(cls) == "ClassDef"
            and kinds.get(iface) == "InterfaceDef"
            and iface in resolution.interface_set(g, cls)
            for kinds, g in defs
        ):
            value = raw[1:]
            roots = field_roots(defs[0][1], field)
            if len(roots) == 1 and index.chain(iface, [(field, value)]):
                root = next(iter(roots))
                if not scope_failure(iface, field, root) and member(root, value):
                    assignments[root, value] += n

    def valid_root(root, kind):
        return kind in ROOTS and all(k.get(root) == ROOTS[kind] for k, _ in defs)

    def covered_unit(source, target):
        lists = rev["MapEnumListMapEnum"].get(source, ())
        if len(lists) != 1:
            return False
        group = next(iter(lists))
        roots = fwd["MapEnumListToEnumList"].get(group, ())
        if types.get(group) != LISTS[UNIT] or len(roots) != 1:
            return False
        root = next(iter(roots))
        return valid_root(root, UNIT) and all(
            k.get(target) == "UoMEnum" and target in g["Contains"].get(root, ())
            for k, g in defs
        )

    def parent_context(parent, group, root):
        """Check the direction and identity of both lists before crediting a parent."""
        parent_lists = rev["MapEnumListMapEnum"].get(parent, set())
        mapped = fwd["MapEnumToEnum"].get(parent, set())
        if parent in collisions or len(mapped) > 1 or len(parent_lists) > 1:
            return "ambiguous", None
        if types.get(parent) != ENUM or not parent_lists:
            return "source_gap", None
        (parent_list,) = parent_lists
        targets = fwd["MapEnumListToEnumList"].get(parent_list, set())
        if len(targets) > 1:
            return "ambiguous", None
        if types.get(parent_list) != LISTS[ENUM] or targets != {root}:
            return "source_gap", None
        if parent_list != group:
            above = rev["MapEnumListMapEnumList"].get(group, set())
            if above != {parent_list}:
                return "source_gap", None
        if not mapped:
            return "unmapped", None
        (value,) = mapped
        if not member(root, value):
            return "scope_gap", None
        return "mapped", (root, value)

    records = []
    observed_parents = set()
    unit_counts = Counter(edges=0, covered=0, held=0)
    grouped = defaultdict(list)
    for ordinal, row in enumerate(index.edges, 1):
        source, target = row["source"], row["target"]
        if row["source_kind"] == UNIT:
            unit_counts["edges"] += 1
            ok = row["status"] == "resolved" and covered_unit(source, target)
            unit_counts["covered" if ok else "held"] += 1
        if target in index.unresolved:
            grouped[target].append((ordinal, row))
    if set(grouped) != index.unresolved:
        raise ValueError("target_count")

    for target, items in sorted(grouped.items()):
        sources = {row["source"] for _, row in items}
        kinds = {types.get(s) for s in sources}
        kind = "enum" if kinds == {ENUM} else "unit" if kinds == {UNIT} else "unknown"
        source_gap = kind == "unknown"
        ambiguous = len(sources) > 1
        groups = set()
        props = set()
        parents = set()
        parent_values = set()
        parent_states = set()
        roots = set()
        owners = set()
        routes = set()
        scoped = set()
        contract = set()
        inverse = 0
        failures = Counter()
        for source in sources:
            origin = types.get(source)
            lists = rev["MapEnumListMapEnum"].get(source, ())
            groups.update(lists)
            source_gap |= not lists
            ambiguous |= len(lists) > 1 or len(fwd["MapEnumToEnum"][source]) > 1
            inverse += int(source in fwd["EnumToMapEnum"].get(target, ()))
            upstream = rev["MapEnumMapEnum"].get(source, ())
            parents.update(upstream)
            ambiguous |= source in collisions or ambiguous_path(
                "MapEnumMapEnum", source
            )
            for group in lists:
                local_props = rev["MapPropertyMapEnumList"].get(group, ())
                local_roots = fwd["MapEnumListToEnumList"].get(group, ())
                props.update(local_props)
                source_gap |= not local_props
                ambiguous |= len(local_roots) > 1 or ambiguous_path(
                    "MapEnumListMapEnumList", group
                )
                if (
                    origin not in LISTS
                    or types.get(group) != LISTS[origin]
                    or not local_roots
                    or not all(valid_root(r, origin) for r in local_roots)
                ):
                    source_gap = True
                    continue
                roots.update(local_roots)
                if len(local_roots) == 1 and len(upstream) == 1:
                    (root,) = local_roots
                    (parent,) = upstream
                    state, pair = parent_context(parent, group, root)
                    parent_states.add(state)
                    source_gap |= state == "source_gap"
                    ambiguous |= state == "ambiguous"
                    if pair is not None:
                        parent_values.add(pair)
        for prop in props:
            classes = rev["MapClassMapProperties"].get(prop, ())
            owners.update(classes)
            ambiguous |= len(classes) > 1
            source_gap |= (
                prop in unqualified
                or types.get(prop) != "SPMapPropertyDef"
                or not classes
                or any(types.get(c) != "SPMapClassDef" for c in classes)
            )
            class_targets = {
                target_class
                for c in classes
                for target_class in fwd["MapClassToClass"].get(c, ())
            }
            for name in fwd["MapPropertyToProperty"].get(prop, ()):
                qualifiers = {
                    q for q, attr in index.property_routes.get(prop, ()) if attr == name
                }
                if not qualifiers:
                    source_gap = True
                ambiguous |= len(qualifiers) > 1
                for qualifier in qualifiers:
                    # A handler may target another class. Keep the alternate path
                    # for review without confirming a class from its name.
                    if class_targets and qualifier not in class_targets:
                        ambiguous = True
                    route = (prop, qualifier, name)
                    routes.add(route)
                    contract.update(keys.get((qualifier, name), ()))
                    if len(roots) == 1:
                        reason = scope_failure(qualifier, name, next(iter(roots)))
                        if reason is None:
                            scoped.add(route)
                        else:
                            failures[reason] += 1
        ambiguous |= len(roots) > 1
        if ambiguous or source_gap:
            parent_values.clear()
            scoped.clear()
        if ambiguous:
            bucket = "ambiguous"
        elif source_gap:
            bucket = "source_gap"
        elif not routes:
            bucket = "no_forward_route"
        elif not scoped:
            bucket = "scope_gap"
        elif scoped != routes:
            bucket = "partial_scope"
        else:
            bucket = "scoped_route"
        observed_parents.update(pair for pair in parent_values if assignments[pair])
        hits = {
            "direct": by_value[target],
            "literal": by_literal[target],
            "parent": sum(assignments[pair] for pair in parent_values),
            "field": sum(totals[k] for k in contract),
            "scope": sum(n for (root, _), n in assignments.items() if root in roots),
        }
        records.append(
            {
                "edges": [n for n, _ in items],
                "kind": kind,
                "status": sorted({r["status"] for _, r in items}),
                "bucket": bucket,
                "sources": len(sources),
                "lists": len(groups),
                "roots": len(roots),
                "properties": len(props),
                "owners": len(owners),
                "routes": len(routes),
                "scoped_routes": len(scoped),
                "scope_failures": dict(failures),
                "conditional_routes": sum(p in index.handlers for p, _, _ in routes),
                "inverse_edges": inverse,
                "parents": len(parents),
                "mapped_parents": len(parent_values),
                "parent_evidence": sorted(parent_states),
                "contract_fields": len(contract),
                "source_gap": source_gap,
                "ambiguous": ambiguous,
                "priority": next(
                    (label for label, count in hits.items() if count), "unseen"
                ),
                **{label + "_hits": count for label, count in hits.items()},
                "needs_site": True,
            }
        )
    return {
        "unresolved": len(records),
        "records": records,
        "buckets": dict(Counter(r["bucket"] for r in records)),
        "priority": dict(Counter(r["priority"] for r in records)),
        "units": dict(unit_counts),
        "observed_parents": len(observed_parents),
        "parent_occurrences": sum(assignments[pair] for pair in observed_parents),
        "delivery_approved": False,
    }


def sheet_values(data, index, layouts):
    """Verify each declared hierarchy on its host before aggregating values."""
    values = Counter()
    for obj in data:
        if obj.tag == "Rel":
            continue
        for iface in obj:
            if not batch.audit.valid_chain(iface, layouts, index):
                raise ValueError("level_chain")
            values.update(
                (obj.tag, iface.tag, name, raw)
                for name, raw in iface.attrib.items()
                if raw
            )
    return values


def uses(manifest, index, layouts):
    batch.check_manifest(manifest, batch.CANDIDATE)
    if manifest["mode"] != "xml":
        raise ValueError("expected_frozen_xml")
    values = Counter()
    names = set()
    docs = set()
    for row in manifest["sheets"]:
        if set(row) != {"doc_uid", "data", "data_sha256", "meta_sha256"}:
            raise ValueError("sheet")
        data, _ = batch.read_pair(row, manifest["plant"])
        doc = data.get("DocUID").casefold()
        name = data.get("DocName").casefold()
        if doc in docs or name in names:
            raise ValueError("duplicate_sheet")
        docs.add(doc)
        names.add(name)
        values.update(sheet_values(data, index, layouts))
    return values


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("config", "levels", "map", "manifest", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--manifest-sha256", required=True)
    args = parser.parse_args(argv)
    try:
        out = args.out
        if (
            not out.is_absolute()
            or ".." in out.parts
            or out.drive.startswith("\\\\")
            or out.exists()
            or any(
                p.is_symlink() or getattr(p, "is_junction", lambda: False)()
                for p in (out, *out.parents)
            )
        ):
            raise ValueError("output")
        raw = pid_candidate.read_file(args.manifest)
        if hashlib.sha256(raw).hexdigest() != args.manifest_sha256:
            raise ValueError("manifest_pin")
        manifest = json.loads(
            raw.decode("utf-8-sig"), object_pairs_hook=schema.unique_fields
        )
        batch.check_manifest(manifest, batch.CANDIDATE)
        stats, (index, layouts, *_) = batch.prepare(args.config, args.map, args.levels)
        values = uses(manifest, index, layouts)
        pin = batch.locked_json(Path(__file__).with_name("owner_profile_v1.json"))[
            "map"
        ]
        tool = batch.definition(pid_candidate.read_file(args.map), "map", pin)
        report = classify(index, tool, batch.audit.SPEC, values)
        if (
            stats["unresolved"] != report["unresolved"]
            or stats["unit_edges"] != report["units"]["edges"]
        ):
            raise ValueError("inventory")
        report.update(
            candidate=batch.CANDIDATE,
            parser=batch.PARSER,
            sheets=len(manifest["sheets"]),
            mode="offline_target_audit",
            unresolved_list_references=stats["unresolved_list_references"],
            component_gaps=stats["component_gaps"],
        )
        batch.verify_files(manifest)
        if raw != pid_candidate.read_file(args.manifest):
            raise ValueError("manifest_changed")
        with out.open("x", encoding="utf-8", newline="\n") as f:
            json.dump(report, f, indent=2, sort_keys=True)
            f.write("\n")
        print(
            json.dumps(
                {
                    k: report[k]
                    for k in (
                        "sheets",
                        "priority",
                        "buckets",
                        "unresolved",
                        "units",
                        "delivery_approved",
                    )
                },
                sort_keys=True,
            )
        )
        return int(
            bool(
                report["unresolved"]
                or report["units"]["held"]
                or stats["unresolved_list_references"]
                or stats["component_gaps"]
            )
        )
    except (
        StopIteration,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        OSError,
        AttributeError,
        ET.ParseError,
        expat.ExpatError,
        OverflowError,
        RecursionError,
    ):
        print("Invalid target audit evidence", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
