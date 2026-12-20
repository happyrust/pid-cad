
"""Read a local PIDComponent.xml and audit the relationship endpoints in exported Data XML."""
from collections import Counter, defaultdict
import argparse
import json
from pathlib import Path
import xml.etree.ElementTree as ET
import zipfile


def schema_tree(path):
    if path.suffix.casefold() != ".zip":
        return ET.parse(path).getroot()
    with zipfile.ZipFile(path) as archive:
        hits = [f for f in archive.infolist()
                if f.filename.replace("\\", "/").casefold().endswith("/04.02/pidcomponent.xml")]
        if len(hits) != 1 or hits[0].file_size > 64 * 1024 * 1024:
            raise ValueError("expected one 04.02/PIDComponent.xml in the native archive")
        return ET.fromstring(archive.read(hits[0]))


def object_rows(root):
    rows = {}
    for obj in root:
        identity = obj.find("IObject")
        if identity is None or not identity.get("UID"):
            continue
        uid = identity.get("UID")
        if uid in rows:
            raise ValueError("duplicate object UID")
        rows[uid] = obj
    return rows


def version_pair(version):
    return ".".join((version or "").split(".")[:2])


def definitions(schema):
    definitions_by_name = {}
    parents = defaultdict(set)
    for node in schema:
        edge = node.find("IRel")
        if edge is None:
            continue
        a, b = edge.get("UID1"), edge.get("UID2")
        if not a or not b:
            raise ValueError("incomplete schema edge")
        if edge.get("DefUID") in {"Realizes", "Implies"}:
            parents[a].add(b)
        rule = node.find("IRelDef")
        if rule is not None:
            name = node.find("IObject").get("UID")
            if not name or name in definitions_by_name:
                raise ValueError("ambiguous relation definition")
            definitions_by_name[name] = (a, b, rule.get("Max1"), rule.get("Max2"))
    if not definitions_by_name:
        raise ValueError("missing native relation definitions")
    return definitions_by_name, parents


def inherited(parents, kind):
    found = set()
    queue = [kind]
    while queue:
        item = queue.pop()
        if item in found:
            continue
        found.add(item)
        queue.extend(parents.get(item, ()))
    return found


def audit(schema, drawing):
    """Upper bounds and endpoint interfaces. Missing engineering connections need separate evidence."""
    rules, parents = definitions(schema)
    items = object_rows(drawing)
    if not items:
        raise ValueError("drawing contains no identified objects")
    types = {item.tag: inherited(parents, item.tag) for item in items.values()}
    violations, counts, slots, seen = [], Counter(), Counter(), set()
    if version_pair(schema.get("SchemaVersion")) != version_pair(drawing.get("SchemaVersion")):
        violations.append("different schema families")
    for edge in drawing.iter("IRel"):
        name, a, b = (edge.get(key) for key in ("DefUID", "UID1", "UID2"))
        if not (name and a and b):
            violations.append("incomplete relationship")
            continue
        counts[name] += 1
        if (name, a, b) in seen:
            violations.append(f"{name} duplicate relationship")
        seen.add((name, a, b))
        if name not in rules:
            violations.append(f"{name} missing definition")
            continue
        first, second, max1, max2 = rules[name]
        for side, uid, required, limit, opposite in [(1, a, first, max1, b), (2, b, second, max2, a)]:
            if uid not in items:
                violations.append(f"{name} end {side} missing object")
            elif required not in types[items[uid].tag]:
                violations.append(f"{name} end {side} {items[uid].tag} lacks {required}")
            if limit not in (None, "*"):
                key = (name, side, opposite)
                slots[key] += 1
                if slots[key] > int(limit):
                    violations.append(f"{name} end {side} exceeds {limit}")
    if not counts:
        violations.append("no relationships")
    return {"schema_version": schema.get("SchemaVersion"), "data_version": drawing.get("SchemaVersion"),
            "objects": len(items), "relations": dict(sorted(counts.items())),
            "violations": dict(sorted(Counter(violations).items())),
            "exact_schema_version": bool(schema.get("SchemaVersion")) and
                                    schema.get("SchemaVersion") == drawing.get("SchemaVersion"),
            "scope": "relationship interfaces, existing endpoints and maximum cardinalities",
            "engineering_acceptance": False}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("schema", type=Path)
    p.add_argument("data", type=Path, nargs="+")
    options = p.parse_args()
    schema = schema_tree(options.schema)
    reports = [audit(schema, ET.parse(path).getroot()) for path in options.data]
    print(json.dumps(reports, ensure_ascii=False, indent=2))
    return int(any(row["violations"] for row in reports))


if __name__ == "__main__":
    raise SystemExit(main())
