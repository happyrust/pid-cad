"""Private, directional evidence for the offline owner schema audit."""

from collections import Counter, defaultdict

import owner_baseline as ob


def enum_rows(paths, origin, global_types, component_types, observed):
    """Keep one row per distinct forward edge, including multiple uses of a target."""
    allowed = {
        "SPMapEnumDef": {"EnumEnum", "EnumListType"},
        "SPMapUoMDef": {"UoMEnum"},
    }
    for source, targets in sorted(paths.items()):
        kind = origin.get(source)
        for target in sorted(targets):
            ef, pid = global_types.get(target), component_types.get(target)
            if kind not in allowed:
                status = "invalid_source"
            elif len(targets) > 1:
                status = "ambiguous_source"
            elif not ef and not pid:
                status = "missing_both"
            elif not ef:
                status = "missing_global"
            elif not pid:
                status = "missing_component"
            elif ef != pid or ef not in allowed[kind]:
                status = "type_mismatch"
            else:
                status = "resolved"
            yield {
                "source": source,
                "target": target,
                "source_kind": kind,
                "global_kind": ef,
                "component_kind": pid,
                "status": status,
                "observed": target in observed,
            }


def export_rows(dest, name, rows):
    """Write private detail tables using fixed column names."""
    rows = list(rows)
    if not rows:
        raise ValueError("empty " + name)
    header = list(rows[0])
    ob.write_csv(
        dest / (name + ".private.csv"), header, ([r[k] for k in header] for r in rows)
    )


def _invert(paths):
    by_target = defaultdict(set)
    for name, targets in paths.items():
        for target in targets:
            by_target[target].add(name)
    return by_target


def trace_enum_sources(rows, edges):
    """Trace tool-side membership separately from the existence of a publish target."""
    enum_lists = _invert(edges["MapEnumListMapEnum"])
    fields = _invert(edges["MapPropertyMapEnumList"])
    owners = _invert(edges["MapClassMapProperties"])
    for row in rows:
        lists = enum_lists[row["source"]]
        properties = {name for key in lists for name in fields[key]}
        classes = {owner for field in properties for owner in owners[field]}
        routes = {
            (src, dest)
            for src in properties
            for dest in edges["MapPropertyToProperty"].get(src, ())
        }
        row.update(
            tool_lists="|".join(sorted(lists)),
            tool_fields="|".join(sorted(properties)),
            tool_classes="|".join(sorted(classes)),
            forward_property_routes=len(routes),
        )


def mapping_evidence(raw, edges, global_types, component_types, observed, output):
    """Count forward links separately from distinct targets and actual occurrences."""
    doc = ob.xml_bytes(raw)
    origin = {}
    for element in doc:
        if not element.tag.startswith("SPMap"):
            continue
        uid = ob.attr(element.find("IObject"), "UID")
        if not uid or uid in origin:
            raise ValueError("missing or duplicate tool definition")
        origin[uid] = element.tag
    links = Counter(
        (r.get("UID1"), r.get("UID2"))
        for r in doc.findall("Rel/IRel")
        if r.get("DefUID") == "MapEnumToEnum"
    )
    if not links or any(not a or not b or n != 1 for (a, b), n in links.items()):
        raise ValueError("missing or duplicate forward enum mapping")
    rows = list(
        enum_rows(
            edges["MapEnumToEnum"], origin, global_types, component_types, observed
        )
    )
    if len(links) != len(rows):
        raise ValueError("forward mapping count changed")
    trace_enum_sources(rows, edges)
    export_rows(output, "enum-edges", rows)
    problems = [r for r in rows if r["status"] != "resolved"]
    return {
        "forward_edges": len(rows),
        "target_count": len({r["target"] for r in rows}),
        "status_counts": dict(Counter(r["status"] for r in rows)),
        "unresolved_edges": len(problems),
        "unresolved_with_property_routes": sum(
            r["forward_property_routes"] > 0 for r in problems
        ),
        "unresolved_targets": len({r["target"] for r in problems}),
        "unresolved_targets_in_reference": len(
            {r["target"] for r in problems if r["observed"]}
        ),
        "unresolved_by_source": dict(
            Counter(r["source"].rsplit("_", 1)[0] for r in problems)
        ),
    }


def interface_set(edges, cls):
    pending = list(edges["Realizes"].get(cls, ()))
    found = set()
    while pending:
        item = pending.pop()
        if item not in found:
            found.add(item)
            pending.extend(edges["Implies"].get(item, ()))
    return found


def specification_evidence(spec, variants, assets, output):
    """Verify contract membership. A component-only gap is recorded independently."""
    classes = spec["data_classes"]
    global_ids, global_edges = assets["ef_schema"]
    component_ids, component_edges = assets["pid_component"]
    allowed = {c: interface_set(global_edges, c) for c in classes}
    component = {c: interface_set(component_edges, c) for c in classes}
    interfaces, fields, catalog = [], [], []
    for cls, details in sorted(classes.items()):
        permitted = set(details["allowed_interfaces"])
        required = set(details["required_interfaces"])
        if (
            not required <= permitted
            or not set(details["interface_attributes"]) <= permitted
        ):
            raise ValueError("inconsistent interface contract")
        for iface in sorted(permitted):
            interfaces.append(
                {
                    "class": cls,
                    "interface": iface,
                    "required_by_spec": iface in required,
                    "global": iface in allowed[cls]
                    and (iface == "IObject" or global_ids.get(iface) == "InterfaceDef"),
                    "component": iface in component[cls]
                    and (
                        iface == "IObject" or component_ids.get(iface) == "InterfaceDef"
                    ),
                }
            )
            attributes = details["interface_attributes"].get(iface, {})
            mandatory = set(attributes.get("required", ()))
            names = attributes.get("allowed", ())
            if not mandatory.issubset(names):
                raise ValueError("missing required attribute in allowed set")
            for name in names:
                scopes = global_edges["ScopedBy"].get(name, ())
                units = sorted(x for x in scopes if global_ids.get(x) == "UoMListType")
                defaults = {
                    uid
                    for x in units
                    for uid in global_edges["HasDefaultSI"].get(x, ())
                }
                valid_unit = not units or (
                    len(units) == len(defaults) == 1
                    and defaults <= global_edges["Contains"].get(units[0], set())
                    and global_ids.get(next(iter(defaults))) == "UoMEnum"
                )
                fields.append(
                    {
                        "class": cls,
                        "interface": iface,
                        "field": name,
                        "required_by_spec": name in mandatory,
                        "infrastructure": iface == "IObject"
                        and name in {"Name", "UID", "Description"},
                        "unit_references_valid": valid_unit,
                        "global": name in global_edges["Exposes"].get(iface, ()),
                        "component": name in component_edges["Exposes"].get(iface, ()),
                        "unit_scope": "|".join(units),
                        "default_si": "|".join(sorted(defaults)),
                    }
                )
    ids = set()
    for row in variants:
        cls = row["class"]
        key = row["variant_id"]
        if not key or key in ids or cls not in classes or not row["interfaces"]:
            raise ValueError("incomplete, duplicate or unknown class variant")
        ids.add(key)
        actual = set(row["interfaces"])
        catalog.append(
            {
                "variant": key,
                "class": cls,
                "global": actual <= allowed[cls],
                "component": actual <= component[cls],
                "spec": set(classes[cls]["required_interfaces"])
                <= actual
                <= set(classes[cls]["allowed_interfaces"]),
            }
        )
    export_rows(output, "class-interfaces", interfaces)
    export_rows(output, "class-fields", fields)
    export_rows(output, "class-variants", catalog)
    return {
        "classes": len(classes),
        "variants": len(catalog),
        "invalid_variants": sum(not r["global"] or not r["spec"] for r in catalog),
        "interface_pairs": len(interfaces),
        "global_interface_misses": sum(not r["global"] for r in interfaces),
        "component_interface_misses": sum(not r["component"] for r in interfaces),
        "field_pairs": len(fields),
        "infrastructure_fields": sum(r["infrastructure"] for r in fields),
        "non_direct_field_pairs": sum(
            not r["global"] and not r["infrastructure"] for r in fields
        ),
        "invalid_unit_references": sum(not r["unit_references_valid"] for r in fields),
        "unit_field_pairs": sum(bool(r["unit_scope"]) for r in fields),
    }


def scoped_declarations(doc, global_edges, component_edges, output):
    """Trace tool class, property, and relationship definitions without guessing a target."""
    definitions = {}
    tags = ("SPMapClassDef", "SPMapPropertyDef", "SPMapRelDef")
    for element in doc:
        if element.tag in tags:
            uid = ob.attr(element.find("IObject"), "UID")
            if not uid or uid in definitions:
                raise ValueError("invalid tool definition identity")
            definitions[uid] = element

    groups = {
        name: defaultdict(set)
        for name in (
            "MapClassToClass",
            "MapClassMapProperties",
            "FromClassForMapRelDef",
            "ToClassForMapRelDef",
        )
    }
    paths = defaultdict(list)
    owners = defaultdict(set)
    for relation in doc.findall("Rel"):
        edges = relation.findall("IRel")
        if len(edges) != 1:
            raise ValueError("ambiguous tool relation")
        edge = edges[0]
        kind, left, right = (edge.get(key) for key in ("DefUID", "UID1", "UID2"))
        if kind not in groups and kind != "MapPropertyToProperty":
            continue
        if not left or not right or left not in definitions:
            raise ValueError("missing mapping endpoint")
        if kind == "MapPropertyToProperty":
            if (
                definitions[left].tag != "SPMapPropertyDef"
                or len(relation.findall("IMapRel")) > 1
            ):
                raise ValueError("invalid tool property scope")
            paths[left].append(
                (ob.attr(relation.find("IMapRel"), "End2MapValue"), right)
            )
        else:
            if definitions[left].tag != "SPMapClassDef":
                raise ValueError("invalid tool class")
            if kind != "MapClassToClass":
                expected = (
                    "SPMapPropertyDef"
                    if kind == "MapClassMapProperties"
                    else "SPMapRelDef"
                )
                if right not in definitions or definitions[right].tag != expected:
                    raise ValueError("missing tool member")
            if kind == "MapClassMapProperties":
                owners[right].add(left)
            groups[kind][left].add(right)

    def exposes(graph, cls, field):
        interfaces = interface_set(graph, cls)
        # Map property qualifiers can designate an interface directly.
        if cls in graph["Exposes"]:
            interfaces.add(cls)
        return sorted(i for i in interfaces if field in graph["Exposes"].get(i, ()))

    def ends(kind, uid):
        return sorted(k for k, v in groups[kind].items() if uid in v)

    inventory, routes, counts = [], [], Counter()
    for uid, item in sorted(definitions.items()):
        kind = item.tag
        counts[kind] += 1
        if kind == "SPMapPropertyDef" and len(owners[uid]) != 1:
            raise ValueError("ambiguous or missing tool property owner")
        owner = next(iter(owners[uid])) if owners[uid] else uid
        processor = ob.attr(item.find("IMapPropertyDef"), "ProcessPropertyCriteria")
        inventory.append(
            {
                "kind": kind,
                "uid": uid,
                "name": ob.attr(item.find("IObject"), "Name"),
                "owner": owner,
                "target_classes": "|".join(sorted(groups["MapClassToClass"][owner])),
                "property_routes": len(paths[uid]),
                "processor": processor,
                "from_classes": "|".join(ends("FromClassForMapRelDef", uid)),
                "to_classes": "|".join(ends("ToClassForMapRelDef", uid)),
            }
        )
        for cls, field in sorted(paths[uid]):
            if not cls:
                status = "unscoped"
            elif cls in groups["MapClassToClass"][owner]:
                status = "class_target"
            else:
                status = "other_target"
            interfaces = exposes(global_edges, cls, field) if cls else []
            component = exposes(component_edges, cls, field) if cls else []
            routes.append(
                {
                    "source_class": owner,
                    "source_property": uid,
                    "target": cls,
                    "attribute": field,
                    "scope": status,
                    "global_interfaces": "|".join(interfaces),
                    "component_interfaces": "|".join(component),
                    "processor": processor,
                }
            )
    export_rows(output, "map-definitions", inventory)
    export_rows(output, "property-routes", routes)
    return {
        "declarations": dict(counts),
        "property_routes": len(routes),
        "scope_counts": dict(Counter(row["scope"] for row in routes)),
        "with_handler": sum(bool(r["processor"]) for r in routes),
        "no_direct_global_exposure": sum(not r["global_interfaces"] for r in routes),
        "multiple_global_exposures": sum("|" in r["global_interfaces"] for r in routes),
    }


def realization_evidence(root, spec, output):
    """The required flag in the publishing schema is independent of sample frequency."""
    rows = []
    for rel in root.findall("Rel/IRel"):
        cls, iface = rel.get("UID1"), rel.get("UID2")
        if rel.get("DefUID") != "Realizes" or cls not in spec["data_classes"]:
            continue
        if rel.get("IsRequired", "False") not in {"False", "True"}:
            raise ValueError("invalid required flag")
        if rel.get("IsRequired") == "True":
            rows.append(
                {
                    "class": cls,
                    "interface": iface,
                    "required_by_spec": iface
                    in spec["data_classes"][cls]["required_interfaces"],
                }
            )
    export_rows(output, "required-interfaces", rows)
    return {
        "required": len(rows),
        "missing_from_spec": sum(not r["required_by_spec"] for r in rows),
    }
