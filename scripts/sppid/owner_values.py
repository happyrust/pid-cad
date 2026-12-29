"""Offline field-level evidence for the locked SPF definitions (#184 / #190)."""

import re
from collections import Counter, defaultdict
from fractions import Fraction
from functools import lru_cache

import owner_resolution as resolution
import owner_schema_check as schema


def measure(field, text):
    """Return an exact quantity and its original unit. Never convert pressure bases."""
    number, _, unit = text.rpartition(" ")
    if field == "ReliefPressure":
        allowed = ("MPa", "MPag")
    elif field in ("NominalDiameter", "ProcessVessel_InternalDiameter"):
        allowed = ("mm", "in")
    else:
        raise ValueError("unknown_quantity")
    if unit not in allowed or len(text) > 80:
        raise ValueError("unit")
    part = re.fullmatch(r"(?:([1-9][0-9]*)[ -])?([0-9]+)/([0-9]+)", number)
    if part and unit == "in":
        whole, n, d = map(int, part.groups("0"))
        if not 0 < n < d:
            raise ValueError("fraction")
        value = whole + Fraction(n, d)
    elif re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", number):
        value = Fraction(number)
    else:
        raise ValueError("quantity")
    if value <= 0 or (unit == "in" and (value * 32).denominator != 1):
        raise ValueError("quantity")
    return value, unit


class FieldIndex:
    """Trace only forward edges. A target hit alone says nothing about its source field."""

    def __init__(self, global_schema, component, tool, variants):
        self.definitions = global_schema, component
        self.classify = lru_cache(maxsize=4096)(self._classify)
        self._cached_chain = lru_cache(maxsize=4096)(self._chain)
        self.variants = variants
        self.drawing_constants = {}
        self.specialty = set()
        self.handlers = set()
        self.origins = {}
        for node in tool:
            if node.tag.startswith("SPMap"):
                uid = (
                    node.find("IObject").get("UID")
                    if node.find("IObject") is not None
                    else None
                )
                if not uid or uid in self.origins:
                    raise ValueError("map_definition")
                self.origins[uid] = node.tag
                prop = node.find("IMapPropertyDef")
                if prop is not None and prop.get("ProcessPropertyCriteria"):
                    self.handlers.add(uid)

        edges = defaultdict(lambda: defaultdict(set))
        properties = defaultdict(set)
        counts = Counter()
        for rel in tool.findall("Rel"):
            link = rel.find("IRel")
            if link is None or len(rel.findall("IRel")) != 1:
                raise ValueError("map_relation")
            kind, left, right = (link.get(k) for k in ("DefUID", "UID1", "UID2"))
            if not kind or not left or not right:
                raise ValueError("map_endpoint")
            edges[kind][left].add(right)
            if kind == "MapEnumToEnum":
                counts[left, right] += 1
            elif kind == "MapPropertyToProperty":
                qualifier = rel.find("IMapRel")
                if len(rel.findall("IMapRel")) > 1:
                    raise ValueError("ambiguous_property_scope")
                if qualifier is not None and qualifier.get("End2MapValue"):
                    properties[left].add((qualifier.get("End2MapValue"), right))
        if not counts or max(counts.values()) > 1:
            raise ValueError("duplicate_or_empty_enum_map")
        rows = list(
            resolution.enum_rows(
                edges["MapEnumToEnum"],
                self.origins,
                global_schema[0],
                component[0],
                set(),
            )
        )
        resolution.trace_enum_sources(rows, edges)
        self.edges = rows
        self.property_routes = properties
        self.targets = set()
        self.unresolved = set()
        self.by_property = defaultdict(set)
        sources = defaultdict(set)
        missing_lists = []
        property_lists = edges["MapPropertyMapEnumList"]
        for prop, lists in property_lists.items():
            for group in lists:
                if self.origins.get(group) not in {
                    "SPMapEnumListDef",
                    "SPMapUoMListDef",
                }:
                    missing_lists.append(group)
                    continue
                for src in edges["MapEnumListMapEnum"].get(group, ()):
                    if (self.origins.get(group), self.origins.get(src)) in {
                        ("SPMapEnumListDef", "SPMapEnumDef"),
                        ("SPMapUoMListDef", "SPMapUoMDef"),
                    }:
                        sources[src].add(prop)
        owners = defaultdict(set)
        for cls, props in edges["MapClassMapProperties"].items():
            for prop in props:
                owners[prop].add(cls)
        self.list_stats = {
            "list_references": sum(map(len, property_lists.values())),
            "unresolved_list_references": len(missing_lists),
            "unresolved_lists": len(set(missing_lists)),
        }
        for row in rows:
            value = row["target"]
            if row["status"] != "resolved":
                self.unresolved.add(value)
                continue
            self.targets.add(value)
            for prop in sources[row["source"]]:
                if self.origins.get(prop) != "SPMapPropertyDef":
                    continue
                if (
                    len(owners[prop]) != 1
                    or self.origins.get(next(iter(owners[prop]))) != "SPMapClassDef"
                ):
                    continue
                for target, name in properties[prop]:
                    self.by_property[target, name, value].add(prop)

    def enum_expected(self, name):
        return any(
            types.get(scope) in {"EnumListType", "EnumListLevelType"}
            for types, graph in self.definitions
            for scope in graph["ScopedBy"].get(name, ())
        )

    def chain(self, iface, items):
        return self._cached_chain(iface, tuple(items))

    def _chain(self, iface, items):
        return all(
            schema.check_chain(*definition, iface, items)
            for definition in self.definitions
        )

    def _classify(self, obs):
        cls, iface, field, value = obs
        if value in self.unresolved:
            return "unresolved"
        if not all(
            iface in resolution.interface_set(edges, cls)
            for _, edges in self.definitions
        ) or not self.chain(iface, [(field, value)]):
            return "invalid_scope"
        paths = (
            self.by_property[cls, field, value] | self.by_property[iface, field, value]
        )
        if paths:
            return "field_handler" if paths & self.handlers else "field_route"
        if value in self.targets:
            return "target_only"
        return "variant_only" if obs in self.variants else "no_route"

    def group_fields(self, occurrences):
        """Only release field identifiers from the public contract, never raw values."""
        counts = Counter()
        for (cls, iface, field, value), n in occurrences.items():
            route = self.classify((cls, iface, field, value))
            counts[cls, iface, field, route] += n
        return [list(k) + [v] for k, v in sorted(counts.items())]

    def summarize(self, occurrences):
        status, combinations = Counter(), Counter()
        targets = set()
        indirect = set()
        for obs, count in occurrences.items():
            if type(count) is not int or count < 1:
                raise ValueError("invalid_count")
            label = self.classify(obs)
            status[label] += count
            combinations[label] += 1
            targets.add(obs[3])
            if obs[3] not in self.targets | self.unresolved:
                indirect.add(obs[3])
        return {
            "occurrences": sum(status.values()),
            "combinations": len(occurrences),
            "distinct_values": len(targets),
            "uses_by_route": dict(status),
            "combinations_by_route": dict(combinations),
            "no_target_values": len(indirect),
            "unresolved_values_used": len(targets & self.unresolved),
        }
