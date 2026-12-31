"""Offline audit of an existing #267 libraries.json. No native files are opened."""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def is_digest(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value)


def relative(value):
    require(isinstance(value, str) and not any(ord(c) < 32 or c in ":\\" for c in value)
            and all(part not in {"", ".", ".."} for part in value.split("/")),
            "expected an exact relative path")


def differing(rows, key, value):
    buckets = defaultdict(list)
    for row in rows:
        buckets[key(row)].append(row)
    return {
        k: [r["id"] for r in items]
        for k, items in sorted(buckets.items())
        if len({value(r) for r in items}) > 1
    }


def differences(rows, legacy):
    def path(r):
        return r["path"]

    def name(r):
        return path(r).rsplit("/", 1)[-1]

    def content(r):
        return r["sha256"]

    folded = differing(rows, lambda r: path(r).casefold(), content)
    by_id = {r["id"]: content(r) for r in rows}
    current = {k: sorted({by_id[i] for i in ids}) for k, ids in folded.items()}
    # #267 only included selected archive subdirectories in its conflict map.
    require(isinstance(legacy, dict), "invalid legacy conflicts")
    for k, values in legacy.items():
        relative(k)
        require(k == k.casefold() and isinstance(values, list) and len(values) >= 2
                and all(is_digest(v) for v in values) and values == sorted(set(values)),
                "invalid legacy conflict")

    def excess(left, right):
        return {k: sorted(delta) for k, v in left.items() if (delta := set(v) - set(right.get(k, [])))}

    additional, unsubstantiated = excess(current, legacy), excess(legacy, current)
    return {
        "same_path_new_content": differing(rows, path, content),
        "folded_path_conflicts": folded,
        "same_name_new_content": differing(rows, lambda r: name(r).casefold(), content),
        "same_content_new_path": differing(rows, content, path),
        "same_content_new_name": differing(rows, content, name),
        "kind_disagreement": differing(rows, content, lambda r: r["kind"]),
    }, {
        "reported": legacy,
        "changed_keys": sorted(additional.keys() | unsubstantiated.keys()),
        "additional": additional,
        "unsubstantiated": unsubstantiated,
    }


# #194 catalogue vocabulary, used solely to classify metadata.
ROLES = {
    **dict.fromkeys(("Vessel", "Exchanger", "PipingComp", "Instrument", "EquipmentOther",
                     "Nozzle", "Mechanical", "System", "InstrLoop"), "element"),
    "OPC": "connector",
    "Label": "label_template",
    "PipeRun": "line_style",
    "SignalRun": "line_style",
    "ItemNote": "annotation",
    "AreaBreak": "annotation",
    "_Gap": "annotation",
    "Package": "annotation",
}


def serialized(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"),
                      allow_nan=False).encode()


def library_metadata(label):
    require(isinstance(label, dict) and set(label) == {"revision", "types", "resources"},
            "invalid library metadata")
    revision, types, assets = label["revision"], label["types"], label["resources"]
    require(revision is None or isinstance(revision, str) and revision.strip(), "invalid revision")
    if types is not None:
        require(isinstance(types, list) and all(isinstance(t, str) and t.strip() for t in types)
                and len(set(types)) == len(types), "invalid declared types")
        types = sorted(types)
    if assets is not None:
        require(isinstance(assets, list), "invalid resources")
        paths = set()
        for asset in assets:
            require(isinstance(asset, dict) and set(asset) == {"path", "sha256", "role"}
                    and is_digest(asset["sha256"]) and isinstance(asset["role"], str)
                    and asset["role"].strip(), "invalid resource")
            path = asset["path"]
            relative(path)
            require(path not in paths and not path.lower().endswith(".sym"), "ambiguous resource")
            paths.add(path)
        assets = sorted(assets, key=lambda a: a["path"])
    return {"revision": revision, "types": types, "resources": assets}


def kind_status(kind, types):
    if kind is None or not kind.strip():
        return "missing_kind"
    if kind not in ROLES:
        return "unsupported"
    if types is None:
        return "unverified"
    return "declared" if kind in types else "missing_dependency"


def compare_paths(first, items, field="kind"):
    before = {s["path"]: s for s in first}
    after = {s["path"]: s for s in items}
    common = before.keys() & after.keys()
    changed = {p for p in common if before[p]["sha256"] != after[p]["sha256"]}
    retyped = {p for p in common if before[p][field] != after[p][field]}
    return {
        "added": sorted(after.keys() - before.keys()),
        "absent": sorted(before.keys() - after.keys()),
        "content_changed": sorted(changed),
        f"{field}_changed": sorted(retyped),
        "identical": len(common - changed - retyped),
    }


def compare_metadata(before, after):
    types = assets = None
    if before.get("types") is not None and after["types"] is not None:
        old, new = set(before["types"]), set(after["types"])
        types = {"added": sorted(new - old), "absent": sorted(old - new)}
    if before.get("resources") is not None and after["resources"] is not None:
        assets = compare_paths(before["resources"], after["resources"], "role")
    return types, assets


def describe_libraries(sources, labels, first):
    by_group = defaultdict(list)
    for r in sources:
        by_group[r["group"]].append(r)
    require(isinstance(labels, dict) and labels.keys() <= by_group.keys(), "unmatched library")
    require(first is None or isinstance(first, str) and first in by_group, "unknown first library")
    libraries = {}
    for group, items in by_group.items():
        metadata = library_metadata(labels.get(group, dict(revision=None, types=None, resources=None)))
        # A reproducible inventory fingerprint is independent of a vendor revision label.
        metadata["inventory_sha256"] = digest(serialized(items))
        for r in items:
            r["role"] = ROLES.get(r["kind"], "unknown")
            r["status"] = kind_status(r["kind"], metadata["types"])
        folded = defaultdict(list)
        for r in items:
            folded[r["path"].casefold()].append(r["path"])
        metadata.update(
            case_collisions=[v for v in folded.values() if len(v) > 1],
            vs_first=compare_paths(by_group[first], items) if first else None,
            sources=len(items),
            different_content=len({r["sha256"] for r in items}),
            roles=dict(Counter(r["role"] for r in items)),
            status=dict(Counter(r["status"] for r in items)),
        )
        libraries[group] = metadata
    baseline = libraries.get(first, {})
    for metadata in libraries.values():
        metadata["types_vs_first"], metadata["resources_vs_first"] = compare_metadata(
            baseline, metadata)
    return libraries


def audit(manifest, labels=None, first=None):
    require(isinstance(manifest, dict) and set(manifest) == {
        "sources", "different_content", "groups", "conflicts"}, "invalid #267 manifest")
    groups = manifest["groups"]
    require(isinstance(groups, dict) and groups, "missing groups")
    sources = []
    seen = set()
    for group, items in sorted(groups.items()):
        relative(group)
        require(isinstance(items, list) and items, "empty or invalid group")
        for item in items:
            require(isinstance(item, dict) and set(item) == {"path", "sha256", "id", "kind"},
                    "invalid symbol record")
            path, kind = item["path"], item["kind"]
            relative(path)
            require(path.lower().endswith(".sym") and is_digest(item["sha256"])
                    and (kind is None or isinstance(kind, str)), "invalid symbol metadata")
            key = digest(f"{group}\0{path}".encode())
            require(key == item["id"] and key not in seen, "wrong or repeated source identity")
            seen.add(key)
            sources.append(dict(item, group=group))
    sources.sort(key=lambda s: (s["group"], s["path"]))
    counts = {
        "libraries": len(manifest["groups"]),
        "sources": len(sources),
        "different_content": len({s["sha256"] for s in sources}),
    }
    totals = ("sources", "different_content")
    require(all(type(manifest[k]) is int and manifest[k] >= 0 for k in totals), "invalid totals")
    diffs, legacy = differences(sources, manifest["conflicts"])
    libraries = describe_libraries(sources, {} if labels is None else labels, first)
    review = {
        status: [r["id"] for r in sources if r["status"] == status]
        for status in ("missing_kind", "unsupported", "missing_dependency", "unverified")
    }
    for field in ("resources", "revision", "types"):
        review["unverified_" + field] = [k for k, v in libraries.items() if v[field] is None]
    return {
        "reported_counts": {k: manifest[k] for k in totals},
        "libraries": libraries,
        "review": review,
        "differences": diffs,
        "legacy": legacy,
        "approved": False,
        "sources": sources,
        "counts": counts,
        "incorrect_totals": [k for k in totals if manifest[k] != counts[k]],
    }


# (entries, on-drawing entries) from #267, checked against the frozen #268 scope.
FIRST_SCOPE = {
    "element": (537, 236), "connector": (7, 3), "label_template": (129, 37),
    "line_style": (21, 7), "annotation": (33, 13), "placeholder": (1, 0),
}


def check_first(items, catalog):
    require(isinstance(catalog, dict) and catalog.get("schema") == "autopid.library.v1"
            and isinstance(catalog.get("standard_id"), str) and catalog["standard_id"].strip()
            and isinstance(catalog.get("entries"), list), "invalid first catalogue")
    standard = catalog["standard_id"]
    seen, roles, live, usage = set(), Counter(), Counter(), Counter()
    for entry in catalog["entries"]:
        require(isinstance(entry, dict) and
                {"id", "path", "sha256", "kind", "role", "usage"} <= entry.keys(),
                "incomplete first entry")
        path, kind, role, n = (entry[k] for k in ("path", "kind", "role", "usage"))
        relative(path)
        require(path.lower().endswith(".sym") and path not in seen and is_digest(entry["sha256"])
                and entry["id"] == digest(f"{standard}\0{path}".encode()), "invalid first identity")
        seen.add(path)
        require(type(n) is int and n >= 0 and isinstance(role, str) and role in FIRST_SCOPE,
                "invalid first usage")
        if role == "placeholder":
            require(kind is None and n == 0, "invalid placeholder")
            usage["excluded"] += 1
        else:
            require(isinstance(kind, str) and ROLES.get(kind) == role, "invalid first role")
            usage["on_drawing" if n else "sample"] += 1
        roles[role] += 1
        live[role] += int(n > 0)
    diff = compare_paths(catalog["entries"], items)
    distribution = {k: (roles[k], live[k]) for k in FIRST_SCOPE}
    return {
        "usage": dict(usage), "by_role": distribution, "differences": diff,
        "matches": distribution == FIRST_SCOPE and len(items) == diff["identical"] == 728,
    }


TARGET = {"sources": 6168, "different_content": 2833}


def unique_keys(pairs):
    result = {}
    for k, v in pairs:
        require(k not in result, "duplicate JSON key")
        result[k] = v
    return result


def local_path(file, *, output=False):
    path = file.absolute()
    if os.name == "nt":
        require(len(path.drive) == 2 and path.drive.upper() != "C:", "use a local non-system drive")
    require(".." not in path.parts and all(":" not in p for p in path.parts[1:]),
            "ambiguous path")
    for part in [*reversed(path.parents), path]:
        try:
            info = part.lstat()
        except FileNotFoundError:
            continue
        require(not stat.S_ISLNK(info.st_mode)
                and not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                "linked path")
    if output:
        require(path.parent.is_dir() and not path.is_relative_to(Path(__file__).resolve().parents[2])
                and all(not (p / ".git").exists() for p in path.parents), "use external evidence")
    else:
        require(path.is_file(), "expected local manifest file")
    return path


def reject_constant(_):
    raise ValueError("invalid JSON constant")


def read_input(file, name, inputs):
    data = local_path(file).read_bytes()
    inputs[name] = digest(data)
    return json.loads(data, object_pairs_hook=unique_keys, parse_constant=reject_constant)


def load_snapshot(libraries, scope, inputs, prefix=""):
    manifest = read_input(libraries, prefix + "libraries", inputs)
    binding = {"first": None, "labels": {}, "catalog_sha256": None}
    if scope is not None:
        binding = read_input(scope, prefix + "scope", inputs)
        require(isinstance(binding, dict) and set(binding) == {
            "libraries_sha256", "first", "catalog_sha256", "labels"}
            and binding["libraries_sha256"] == inputs[prefix + "libraries"]
            and isinstance(binding["first"], str) and isinstance(binding["labels"], dict),
            "invalid scope or wrong manifest revision")
        require(binding["catalog_sha256"] is None or is_digest(binding["catalog_sha256"]),
                "invalid catalogue pin")
    report = audit(manifest, binding["labels"], binding["first"])
    return report, manifest["groups"], binding


def version_changes(old_groups, new_groups, old, new):
    common = {}
    drift = []
    for group in sorted(old_groups.keys() & new_groups.keys()):
        before, after = old["libraries"][group], new["libraries"][group]
        types, resources = compare_metadata(before, after)
        same_revision = before["revision"] is not None and before["revision"] == after["revision"]
        if same_revision and (
            before["inventory_sha256"] != after["inventory_sha256"]
            or types is not None and before["types"] != after["types"]
            or resources is not None and before["resources"] != after["resources"]
        ):
            drift.append(group)
        common[group] = {
            "revision": [before["revision"], after["revision"]],
            "inventory_sha256": [before["inventory_sha256"], after["inventory_sha256"]],
            "symbols": compare_paths(old_groups[group], new_groups[group]),
            "types": types,
            "resources": resources,
        }
    return {
        "added": sorted(new_groups.keys() - old_groups.keys()),
        "absent": sorted(old_groups.keys() - new_groups.keys()),
        "common": common,
        "same_revision_drift": drift,
        "previous_counts": old["counts"],
        "previous_incorrect_totals": old["incorrect_totals"],
        "previous_unsubstantiated": old["legacy"]["unsubstantiated"],
    }


def build_report(libraries: Path, scope: Path | None = None, catalog: Path | None = None,
                 *, previous: Path | None = None, previous_scope: Path | None = None):
    """Compute the report without creating or replacing an evidence file."""
    require(previous is not None or previous_scope is None, "missing earlier manifest")
    inputs = {}
    report, groups, binding = load_snapshot(libraries, scope, inputs)
    first = binding["first"]
    check = changes = None
    if previous is not None:
        old, old_groups, _ = load_snapshot(previous, previous_scope, inputs, "previous_")
        changes = version_changes(old_groups, groups, old, report)
    report["version_changes"] = changes
    if catalog is None:
        require(binding["catalog_sha256"] is None, "missing pinned first catalogue")
    else:
        require(first is not None, "first catalogue requires a scope")
        frozen = read_input(catalog, "catalog", inputs)
        require(binding["catalog_sha256"] == inputs["catalog"], "wrong first catalogue revision")
        check = check_first(groups[first], frozen)
    report.update(schema="issue280.inventory.v1", inputs=inputs, first=first, first_check=check)
    report["target_differences"] = {
        k: report["counts"][k] - v for k, v in TARGET.items() if report["counts"][k] != v
    }
    checks = {
        "totals": report["incorrect_totals"],
        "target": report["target_differences"],
        "first": not check or not check["matches"],
        "legacy_conflicts": report["legacy"]["unsubstantiated"],
        "previous": changes and (changes["previous_incorrect_totals"]
                                 or changes["previous_unsubstantiated"]),
        "same_revision_drift": changes and changes["same_revision_drift"],
    }
    report["pending"] = [k for k, failed in checks.items() if failed]
    return report


def run(libraries: Path, output: Path, scope: Path | None = None, catalog: Path | None = None,
        *, previous: Path | None = None, previous_scope: Path | None = None):
    output = local_path(output, output=True)
    files = (libraries, scope, catalog, previous, previous_scope)
    require(all(file is None or file.absolute() != output for file in files), "output equals input")
    report = build_report(libraries, scope, catalog, previous=previous, previous_scope=previous_scope)
    payload = serialized(report)
    with output.open("xb") as stream:
        stream.write(payload)
    return not report["pending"]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--libraries", type=Path, required=True, help="frozen #267 libraries.json")
    parser.add_argument("--scope", type=Path, help="pinned library labels and first group")
    parser.add_argument("--catalog", type=Path, help="independent frozen first catalog.json")
    parser.add_argument("--previous", type=Path, help="earlier frozen #267 libraries.json")
    parser.add_argument("--previous-scope", type=Path, help="labels pinned to the earlier manifest")
    parser.add_argument("--out", type=Path, required=True, help="new private report outside Git")
    args = parser.parse_args()
    try:
        matched = run(args.libraries, args.out, args.scope, args.catalog,
                      previous=args.previous, previous_scope=args.previous_scope)
    except (OSError, ValueError, RecursionError):
        print("Invalid input, unsafe path or write failure. Check local files.", file=sys.stderr)
        return 2
    print("Counts and first catalogue match. Review differences separately."
          if matched else "Differences or pending checks.")
    return 0 if matched else 1


if __name__ == "__main__":
    sys.exit(main())
