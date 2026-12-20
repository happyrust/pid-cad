"""Review historical XML fields against the explicit publish targets in two candidate Maps."""

from __future__ import annotations

import argparse
import hashlib
import json
import zipfile
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.parsers import expat

import owner_baseline as ob


def property_paths(raw):
    """Index forward property edges without projecting a property onto every class."""
    doc = ob.xml_bytes(raw)
    definitions = {}
    owners = defaultdict(set)
    classes = defaultdict(set)
    for node in doc:
        if node.tag not in {"SPMapClassDef", "SPMapPropertyDef"}:
            continue
        key = ob.attr(node.find("IObject"), "UID")
        if not key.strip() or key in definitions:
            raise ValueError("missing or ambiguous map definition")
        definitions[key] = node

    def definition(key, tag):
        if key not in definitions or definitions[key].tag != tag:
            raise ValueError("missing or unexpected definition type")
        return definitions[key]

    targets = defaultdict(list)
    for edge in doc.findall("Rel/IRel"):
        kind = edge.get("DefUID")
        if kind not in ("MapClassMapProperties", "MapClassToClass"):
            continue
        left, right = edge.get("UID1"), edge.get("UID2")
        definition(left, "SPMapClassDef")
        if not right or not right.strip():
            raise ValueError("empty target")
        if kind == "MapClassMapProperties":
            definition(right, "SPMapPropertyDef")
            owners[right].add(left)
        else:
            classes[left].add(right)
    skipped = 0
    for relation in doc.findall("Rel"):
        links = relation.findall("IRel")
        if not any(link.get("DefUID") == "MapPropertyToProperty" for link in links):
            continue
        if len(links) != 1:
            raise ValueError("ambiguous relation")
        key, name = links[0].get("UID1"), links[0].get("UID2")
        prop = definition(key, "SPMapPropertyDef")
        if len(owners[key]) != 1 or not name or not name.strip():
            raise ValueError("ambiguous property owner or target")
        owner = next(iter(owners[key]))
        qualifiers = relation.findall("IMapRel")
        if len(qualifiers) > 1:
            raise ValueError("ambiguous property scope")
        target = ob.attr(relation.find("IMapRel"), "End2MapValue")
        if not target.strip():
            skipped += 1
            continue
        source_class = ob.attr(definitions[owner].find("IObject"), "Name")
        source_field = ob.attr(prop.find("IObject"), "Name")
        handler = ob.attr(prop.find("IMapPropertyDef"), "ProcessPropertyCriteria")
        targets[target, name].append(
            (
                "class_target" if target in classes[owner] else "other_target",
                source_class,
                source_field,
                handler.split(",")[0].strip(),
            )
        )
    if not targets:
        raise ValueError("no explicitly scoped property targets")
    return targets, skipped


def point_checks(doc):
    """Count per-endpoint degree and direction, even when global counts are equal."""
    points, pipes = (
        [ob.attr(n.find("IObject"), "UID") for n in doc.findall(tag)]
        for tag in ("PIDProcessPoint", "PIDPipingConnector")
    )
    point_set, pipe_set = set(points), set(pipes)
    if (
        len(point_set | pipe_set) != len(points) + len(pipes)
        or "" in point_set | pipe_set
    ):
        raise ValueError("missing or ambiguous endpoint")
    outgoing, incoming = Counter(), Counter()
    errors = arcs = uid_errors = 0
    for edge in doc.findall("Rel/IRel"):
        if edge.get("DefUID") != "ProcessPointCollection":
            continue
        arcs += 1
        a, b = edge.get("UID1"), edge.get("UID2")
        if a not in point_set or b not in pipe_set:
            errors += 1
        else:
            uid_errors += a != b + ".PPT"
            outgoing[a] += 1
            incoming[b] += 1
    return Counter(
        points=len(points),
        connectors=len(pipes),
        links=arcs,
        unexpected_point_uid=uid_errors,
        invalid_direction_or_endpoint=errors,
        point_degree_errors=sum(outgoing[x] != 1 for x in points),
        connector_degree_errors=sum(incoming[x] != 1 for x in pipes),
    )


def classify(counts, targets):
    """Keep several interfaces or source paths distinct. Scope does not prove the interface."""
    interfaces = defaultdict(set)
    for c, interface, key in counts:
        interfaces[c, key].add(interface)
    for (c, interface, key), values in sorted(counts.items()):
        options = targets.get((c, key), [])
        if not options:
            label = "no_scoped_target"
        elif len(options) != 1 or len(interfaces[c, key]) != 1:
            label = "ambiguous"
        else:
            label = options[0][0]
        yield (
            c,
            interface,
            key,
            values["empty"],
            values["nonempty"],
            label,
            len(options),
        )


def status_pairs(doc, observed):
    """Count co-emission without retaining object identities or interpreting empty codes."""
    for node in doc:
        if node.tag == "Rel":
            continue
        for interface in node.findall("IPBSItem"):
            a, b = (
                interface.get("ConstructionStatus"),
                interface.get("ConstructionStatus2"),
            )
            if a is not None or b is not None:
                observed[node.tag][a, b] += 1


def status_rows(observed, variants):
    """Compare complete pairs within class, with separate checks for missing codes."""
    local = defaultdict(set)
    for variant in variants:
        codes = variant.get("codelist_values", {})
        a, b = (
            codes.get("IPBSItem." + k)
            for k in ("ConstructionStatus", "ConstructionStatus2")
        )
        if a and b:
            local[variant["class"]].add((a, b))
    for tag, pairs in sorted(observed.items()):
        forward, reverse = defaultdict(set), defaultdict(set)
        incomplete = unknown = total = 0
        for (a, b), n in pairs.items():
            total += n
            if not a or not a.strip() or not b or not b.strip():
                incomplete += n
                continue
            forward[a].add(b)
            reverse[b].add(a)
            if (a, b) not in local[tag]:
                unknown += n
        yield (
            tag,
            total,
            incomplete,
            sum(map(len, forward.values())),
            unknown,
            sum(len(v) > 1 for v in forward.values()),
            sum(len(v) > 1 for v in reverse.values()),
        )


TYPE_FIELDS = {
    "IEquipment": "EqType",
    "IEquipmentComponent": "ProcessEqCompType",
    "IPipingComponent": "PipingComponentType",
    "IInstrument": "InstrumentType",
}


def type_vector(interface, attributes):
    """Compare observed field/value tuples, never synthesize missing intermediate levels."""
    prefix = TYPE_FIELDS[interface]
    return tuple(
        sorted(
            (name, value)
            for name, value in attributes.items()
            if name == prefix
            or (
                name.startswith(prefix)
                and name[len(prefix) :].isascii()
                and name[len(prefix) :].isdigit()
            )
        )
    )


def type_counts(doc, observed):
    for node in doc:
        if node.tag == "Rel":
            continue
        for interface in node:
            if interface.tag in TYPE_FIELDS:
                vector = type_vector(interface.tag, interface.attrib)
                if vector:
                    observed[node.tag, interface.tag][vector] += 1


def type_rows(observed, variants):
    catalog = defaultdict(set)
    for variant in variants:
        for interface in TYPE_FIELDS:
            data = {
                k.split(".", 1)[1]: v
                for k, v in variant.get("codelist_values", {}).items()
                if k.startswith(interface + ".")
            }
            vector = type_vector(interface, data)
            if vector:
                catalog[variant["class"], interface].add(vector)
    for (cls, interface), counts in sorted(observed.items()):
        expected = catalog[cls, interface]
        missing = counts.keys() - expected
        complete = 0
        if interface == "IEquipment":
            complete = sum(
                n
                for vector, n in counts.items()
                if all(dict(vector).get(f"EqType{i}", "").strip() for i in range(1, 7))
            )
        yield (
            cls,
            interface,
            TYPE_FIELDS[interface],
            sum(counts.values()),
            len(counts),
            len(expected),
            len(missing),
            sum(counts[k] for k in missing),
            len(expected - counts.keys()),
            sum(
                n
                for vector, n in counts.items()
                if any(not v.strip() for _, v in vector)
            ),
            complete,
        )


def review(inputs, backups, output):
    inputs, output = inputs.resolve(strict=True), output.resolve()
    if output.is_relative_to(inputs):
        raise ValueError("output inside input")
    output.mkdir(parents=True, exist_ok=False)
    history = output / "historical"
    base = ob.baseline(inputs, history, backups)
    if not base["included"] or not base["alignment"]["map_copies_equal"]:
        raise ValueError("need usable samples and two identical Maps")
    index = json.loads((history / "private.json").read_text(encoding="utf-8"))
    raw = ob.archive(backups[0])[1]
    if len(raw) != 1 or hashlib.sha256(raw[0]).hexdigest() != base["maps"][0]["digest"]:
        raise ValueError("Map changed")
    targets, skipped = property_paths(raw[0])
    checks, samples, counts = Counter(), [], defaultdict(Counter)
    observed = defaultdict(Counter)
    types = defaultdict(Counter)
    for record in index["rows"]:
        if record["flags"]:
            continue
        path = (inputs / record["data_path"]).resolve(strict=True)
        if not path.is_relative_to(inputs):
            raise ValueError("external input")
        body = path.read_bytes()
        if hashlib.sha256(body).hexdigest() != record["data"]:
            raise ValueError("drawing changed")
        doc = ob.xml_bytes(body)
        status_pairs(doc, observed)
        type_counts(doc, types)
        metrics = point_checks(doc)
        checks.update(metrics)
        samples.append((record["id"], *metrics.values()))
        for node in doc:
            if node.tag == "Rel":
                continue
            for interface in node:
                for key, value in interface.attrib.items():
                    counts[node.tag, interface.tag, key][
                        "nonempty" if value.strip() else "empty"
                    ] += 1
    if sorted(ob.digest(b) for b in backups) != sorted(index["archive_sha256"]):
        raise ValueError("backup changed")
    if len(samples) != base["included"] or len(counts) != base["field_count"]:
        raise ValueError("population mismatch")
    fields = list(classify(counts, targets))
    ob.write_csv(
        output / "scoped-fields.csv",
        [
            "class",
            "observed_interface",
            "attribute",
            "empty",
            "nonempty",
            "scope",
            "paths",
        ],
        fields,
    )
    ob.write_csv(output / "point-links.csv", ["sample", *checks.keys()], samples)
    ob.write_csv(
        output / "paths.private.csv",
        ["target_class", "attribute", "scope", "tool_class", "tool_field", "processor"],
        [
            (c, k, *route)
            for (c, k), routes in sorted(targets.items())
            for route in sorted(routes)
        ],
    )
    variants = json.loads(
        (
            Path(__file__).resolve().parents[2] / "assets" / "pid-class-map.json"
        ).read_text(encoding="utf-8")
    )["variants"]
    vectors = list(type_rows(types, variants))
    ob.write_csv(
        output / "type-vectors.csv",
        [
            "class",
            "interface",
            "family",
            "observed",
            "distinct_vectors",
            "local_vectors",
            "unlisted_vectors",
            "unlisted_observations",
            "unobserved_local_vectors",
            "includes_blank",
            "equipment_levels_1_to_6",
        ],
        vectors,
    )
    pairs = list(status_rows(observed, variants))
    ob.write_csv(
        output / "status-pairs.csv",
        [
            "class",
            "observations",
            "incomplete",
            "distinct_complete_pairs",
            "not_in_local_variants",
            "multiple_second_codes",
            "multiple_first_codes",
        ],
        pairs,
    )
    result = dict(
        kind="historical_map_candidates_only",
        type_observations=sum(row[3] for row in vectors),
        type_class_vectors=sum(row[4] for row in vectors),
        type_vectors_outside_catalog=sum(row[6] for row in vectors),
        type_observations_outside_catalog=sum(row[7] for row in vectors),
        equipment_levels_1_to_6=sum(row[10] for row in vectors),
        authoritative_hierarchy_confirmed=False,
        status_observations=sum(row[1] for row in pairs),
        status_incomplete=sum(row[2] for row in pairs),
        status_class_pairs=sum(row[3] for row in pairs),
        status_outside_variants=sum(row[4] for row in pairs),
        status_ambiguous_by_class=sum(row[5] + row[6] for row in pairs),
        included=len(samples),
        excluded=base["unique_pairs"] - len(samples),
        field_counts=dict(Counter(row[5] for row in fields)),
        process_point_other_target_fields=sum(
            row[0] == "PIDProcessPoint" and row[5] == "other_target" for row in fields
        ),
        process_point_other_target_empty=sum(
            row[3]
            for row in fields
            if row[0] == "PIDProcessPoint" and row[5] == "other_target"
        ),
        process_point_other_target_nonempty=sum(
            row[4]
            for row in fields
            if row[0] == "PIDProcessPoint" and row[5] == "other_target"
        ),
        target_pairs=len(targets),
        property_paths=sum(map(len, targets.values())),
        unscoped_edges=skipped,
        process_point_checks=dict(checks),
        interface_confirmed=False,
        effective_map_confirmed=False,
        ready_for_external_submission=False,
    )
    (output / "scope-summary.json").write_text(
        json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs", type=Path, required=True)
    parser.add_argument("--backups", type=Path, nargs=2, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        result = review(args.inputs, args.backups, args.out)
    except (
        ValueError,
        OSError,
        RuntimeError,
        zipfile.BadZipFile,
        expat.ExpatError,
        ET.ParseError,
    ) as exc:
        print("No valid report:", type(exc).__name__)
        return 2
    print(
        "Historical diagnostics only:",
        result["field_counts"],
        "external sign-off: false",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
