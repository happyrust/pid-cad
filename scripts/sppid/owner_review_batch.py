"""Read frozen SPF XML pairs or full five-file candidates. Offline diagnostics only.

Exit 1 retains review items, 2 rejects incomplete evidence. No network or publication.
"""

import argparse
import hashlib
import itertools
import json
import re
import struct
import sys
from collections import Counter
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.parsers import expat

import owner_baseline as baseline
import owner_observations as audit
import owner_schema_check as schema
import pid_candidate
import xml_spec_check
from owner_values import FieldIndex

BASE = Path(__file__).resolve().parents[2]
CANDIDATE = "f0a141d70b34ceb079ffcc6072ce6ec2656d3a0f"
PARSER = "b89a1ee862a4607422168d1a860b5a79b64d5147"
# Git object for the public dependency's src/publish/codelist_values.rs at PARSER.
LEVELS_BLOB = "962a4d20fbdb5fd6a5b4d5693ae70e267cbafb55"
# Public Git blobs on the candidate. Re-lock these together on a version change.
REPOSITORY_FILES = {
    "pid-class-map.json": "a6938bdee736a52be0e1a0d132deec4bcc56bb8e",
    "pid-publish-spec.json": "624bfc2d716a474e971037f8b77abccbe15cd861",
    "pid-valve-types.json": "b7496450bc8d43688eecdbde5d790e7d82865b8c",
    "owner_profile_v1.json": "737c297d94317eba8154986af9de28a45e5f6436",
}
VERSIONS = {
    "schema": ("Schema", "04.02.17.01", "10.00.00.0113"),
    "map": ("ToolSchema", "07.01.00.00", "10.00.36.0023"),
}


def read_json(path):
    raw = pid_candidate.read_file(path)
    return json.loads(raw.decode("utf-8-sig"), object_pairs_hook=schema.unique_fields)


def definition(raw, name, pin):
    if hashlib.sha256(raw).hexdigest() != pin:
        raise ValueError("definition_pin")
    doc = baseline.xml_bytes(raw)
    key = "map" if name == "map" else "schema"
    if (
        tuple(doc.get(k) for k in ("Scope", "SchemaVersion", "SoftwareVersion"))
        != VERSIONS[key]
    ):
        raise ValueError("definition_version")
    return doc


def locked_bytes(path, expected):
    raw = pid_candidate.read_file(path)
    oid = hashlib.sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest()
    if oid != expected:
        raise ValueError("source_revision")
    return raw


def locked_json(path):
    raw = locked_bytes(path, REPOSITORY_FILES[path.name])
    return json.loads(raw.decode("utf-8-sig"), object_pairs_hook=schema.unique_fields)


def checked_source(path):
    source = locked_bytes(path, LEVELS_BLOB)
    locked_bytes(
        path.with_name("catalog.rs"), "461c7a104abba3c3a0575a941fd2af7eab756c5e"
    )
    locked_bytes(
        path.with_name("unit_values.rs"), "e3fc8fea66cafecaf247951a8e14dd8a5de9971e"
    )
    rules = schema.rules_from_source(path)
    if pid_candidate.read_file(path) != source:
        raise ValueError("source_changed")
    text = source.decode("utf-8")

    def declaration(name):
        return (
            text.split("pub const " + name + ":", 1)[1]
            .split("=", 1)[1]
            .split(";", 1)[0]
        )

    constants = dict(
        re.findall(r'\("([^"]+)",\s*"([^"]+)"\)', declaration("DRAWING_CONSTANTS"))
    )
    special = set(re.findall(r'"(@[^"]+)"', declaration("SPECIALTY_ITEM")))
    if len(special) != 2 or set(constants) != {"DocType", "DocCategory"}:
        raise ValueError("constant_inventory")
    return rules, constants, special


def check_profile_versions(profile):
    if (profile["map_software"], profile["tool_schema"], profile["schema"]) != (
        VERSIONS["map"][2],
        VERSIONS["map"][1],
        VERSIONS["schema"][1],
    ):
        raise ValueError("valve_profile_revision")


def prepare(config, map_path, levels):
    profile = read_json(config)
    schema.check_profile(profile)
    parts = ("ef_schema", "pid_component", "doc_versioning")
    if set(profile) != {"plant", "profile", *parts}:
        raise ValueError("profile")
    if profile["profile"] != "spf-owner-v2":
        raise ValueError("profile")
    pins = locked_json(Path(__file__).with_name("owner_profile_v1.json"))
    if locked_json(BASE / "assets/pid-publish-spec.json") != audit.SPEC:
        raise ValueError("contract_revision")
    assets = {}
    endpoints = {}
    for key in parts:
        raw = pid_candidate.read_file(config.parent / profile[key])
        root = definition(raw, key, pins[key])
        if key == "ef_schema":
            endpoints = {
                node.find("IObject").get("UID"): node.find("IRel")
                for node in root.findall("RelDef")
            }
        assets[key] = schema.schema(raw)
        del root, raw
    tool = definition(pid_candidate.read_file(map_path), "map", pins["map"])
    spec = audit.SPEC
    for kind, component in (("data", "pid_component"), ("meta", "doc_versioning")):
        for group, expected in (("classes", "ClassDef"), ("relations", "RelDef")):
            if any(
                assets[component][0].get(uid) != expected
                for uid in spec[kind + "_" + group]
            ):
                raise ValueError("unresolved_contract")
    definitions = (assets["ef_schema"], assets["pid_component"])
    gaps = set()
    pairs = 0
    for name, rule in spec["data_relations"].items():
        rel = endpoints[name]
        required = rel.get("UID1"), rel.get("UID2")
        for pair in rule["allowed_endpoints"]:
            pairs += 1
            if not all(schema.endpoints(definitions[0][1], required, pair)):
                raise ValueError("global_endpoint")
            if not all(schema.endpoints(definitions[1][1], required, pair)):
                gaps.add((name, *pair))
    unit_fields = set()
    for cls, info in spec["data_classes"].items():
        for iface, attrs in info["interface_attributes"].items():
            for name in attrs["allowed"]:
                scopes = []
                for types, graph in definitions:
                    units = {
                        s
                        for s in graph["ScopedBy"].get(name, ())
                        if types.get(s) == "UoMListType"
                    }
                    if units:
                        (group,) = units
                        (default,) = graph["HasDefaultSI"][group]
                        if (
                            default not in graph["Contains"][group]
                            or types.get(default) != "UoMEnum"
                        ):
                            raise ValueError("unit_default")
                        scopes.append((group, default))
                if scopes:
                    if len(scopes) != 2 or scopes[0] != scopes[1]:
                        raise ValueError("unit_scope")
                    unit_fields.add((cls, iface, name))

    catalog = locked_json(BASE / "assets/pid-class-map.json")
    if len({v["variant_id"] for v in catalog["variants"]}) != len(
        catalog["variants"]
    ) or (len(catalog["variants"]) != catalog["total_variants"]):
        raise ValueError("variant_inventory")
    variants = {
        (v["class"], *field.split(".", 1), val.removeprefix("@"))
        for v in catalog["variants"]
        for field, val in v["codelist_values"].items()
        if "." in field
    }
    index = FieldIndex(*definitions, tool, variants)
    rules, index.drawing_constants, index.specialty = checked_source(levels)
    layouts = {}
    for iface, items in rules:
        if not index.chain(iface, items):
            raise ValueError("level_chain")
        names = tuple(name for name, _ in items)
        other = layouts.get(iface, ())
        if not (names[: len(other)] == other or other[: len(names)] == names):
            raise ValueError("level_layout")
        layouts[iface] = max(names, other, key=len)
    blocked = [r for r in index.edges if r["status"] != "resolved"]
    stats = {
        "drawing_constants": len(index.drawing_constants),
        **index.list_stats,
        "tool_classes": sum(t == "SPMapClassDef" for t in index.origins.values()),
        "tool_properties": sum(t == "SPMapPropertyDef" for t in index.origins.values()),
        "tool_relations": sum(t == "SPMapRelDef" for t in index.origins.values()),
        "specialty_codes": len(index.specialty),
        "profile": profile["profile"],
        "chains": len(rules),
        "variants": len(catalog["variants"]),
        "nodes": len({uid for _, seq in rules for _, uid in seq}),
        "links": len(
            {(a, b) for _, seq in rules for (_, a), (_, b) in itertools.pairwise(seq)}
        ),
        "endpoint_pairs": pairs,
        "component_gaps": len(gaps),
        "unit_fields": len(unit_fields),
        "edges": len(index.edges),
        "targets": len(index.targets | index.unresolved),
        "unresolved": len(index.unresolved),
        "unresolved_with_routes": len(
            {row["target"] for row in blocked if row["forward_property_routes"]}
        ),
        "property_routes": sum(len(s) for s in index.property_routes.values()),
        "handler_routes": sum(
            len(s) for p, s in index.property_routes.items() if p in index.handlers
        ),
        "unit_edges": sum(r["source_kind"] == "SPMapUoMDef" for r in index.edges),
    }
    return stats, (index, layouts, unit_fields, gaps)


def read_pair(row, plant):
    path = Path(row["data"])
    if not path.name.endswith("_Data.xml"):
        raise ValueError("file_role")
    stem = path.name[:-9]
    roots = []
    for kind, file in (("data", path), ("meta", path.with_name(stem + "_Meta.xml"))):
        raw = pid_candidate.read_file(file)
        if hashlib.sha256(raw).hexdigest() != row[kind + "_sha256"]:
            raise ValueError("file_pin")
        root = baseline.xml_bytes(raw)
        if xml_spec_check.check_xml_bytes(
            kind, kind, raw, audit.SPEC, strict=True, expected_plant=plant
        ):
            raise ValueError("strict_format")
        roots.append(root)
    audit.identity(*roots, row["doc_uid"], stem, plant)
    return roots


def check_manifest(manifest, revision):
    if set(manifest) != {"revision", "parser_revision", "plant", "sheets", "mode"}:
        raise ValueError("manifest_shape")
    if manifest["revision"] != revision:
        raise ValueError("revision")
    rows = manifest["sheets"]
    plant = manifest["plant"]
    mode = manifest["mode"]
    schema.check_profile({"profile": "spf-owner-v2", "plant": plant})
    if mode == "bundle" and revision != CANDIDATE:
        raise ValueError("bundle_revision")
    if (
        not isinstance(rows, list)
        or not rows
        or mode not in ("xml", "bundle")
        or not isinstance(plant, str)
        or not plant.strip()
        or manifest["parser_revision"] != PARSER
        or not re.fullmatch("[a-f0-9]{40}", manifest["revision"])
    ):
        raise ValueError("batch")


def source_record(row, pid_pin):
    """Compare the independent frame record to the expected predecessor and exact three files."""
    raw = pid_candidate.read_file(Path(row["observed"]))
    if hashlib.sha256(raw).hexdigest() != row["observed_sha256"]:
        raise ValueError("observed_pin")
    observed = json.loads(
        raw.decode("utf-8-sig"), object_pairs_hook=schema.unique_fields
    )
    fixed = {
        "revision": CANDIDATE,
        "doc_uid": row["doc_uid"],
        "pid_sha256": pid_pin,
        "data_sha256": row["data_sha256"],
        "meta_sha256": row["meta_sha256"],
    }
    if not isinstance(observed, dict) or any(
        observed.pop(k, None) != value for k, value in fixed.items()
    ):
        raise ValueError("source_binding")
    if audit.lineage(row["expected"], observed):
        raise ValueError("lineage")


def report(manifest, stats, checks):
    rows = manifest["sheets"]
    plant = manifest["plant"]
    mode = manifest["mode"]
    profile = locked_json(BASE / "assets/pid-valve-types.json")
    check_profile_versions(profile)
    variants = locked_json(BASE / "assets/pid-class-map.json")["variants"]
    names, documents, totals = set(), set(), Counter()
    details = []
    for ordinal, row in enumerate(rows, 1):
        fields = {"data", "data_sha256", "meta_sha256", "doc_uid"}
        if mode == "bundle":
            fields.update(
                (
                    "expected",
                    "observed",
                    "observed_sha256",
                    "receipt",
                    "receipt_sha256",
                    "catalogue",
                    "catalogue_sha256",
                    "version",
                )
            )
        if set(row) != fields:
            raise ValueError("invalid_sheet")
        data, meta = read_pair(row, plant)
        name, doc = data.get("DocName").casefold(), data.get("DocUID").casefold()
        if name in names or doc in documents:
            raise ValueError("duplicate_sheet")
        names.add(name)
        documents.add(doc)
        counts, values = audit.observe(data, meta, *checks)
        if mode == "bundle":
            audit.version_record(meta, row["version"])
            path = Path(row["data"])
            pid = path.with_name(path.name[:-9] + ".pid")
            pid_raw = pid_candidate.read_file(pid)
            source_record(row, hashlib.sha256(pid_raw).hexdigest())
            native = pid_candidate.inspect(
                pid,
                plant,
                catalogue=Path(row["catalogue"]),
                digest=row["catalogue_sha256"],
                receipt=Path(row["receipt"]),
                receipt_digest=row["receipt_sha256"],
            )
            if native["bindings"] != counts["bindings"]:
                raise ValueError("binding_count")
            counts["native_blockers"] = len(native["blocking_graphics"])
            counts["valve_reviews"] = len(native["valve_issues"])
            coverage_path = path.with_name(path.name[:-9] + "_Coverage.json")
            coverage = read_json(coverage_path)
            if coverage != next(
                x
                for x in read_json(Path(row["receipt"]))["sheets"]
                if x["drawing_name"] == pid.stem
            ):
                raise ValueError("coverage_changed")
            links = audit.portable_geometry(
                data,
                [
                    tuple(v.get(k) for k in ("DefUID", "UID1", "UID2"))
                    for v in data.findall("Rel/IRel")
                ],
            )
            valve_oids = {x["graphic"] for x in native["valves"]}
            views = (
                audit.placed_views(pid_candidate.read_compound(pid_raw)[0], valve_oids)
                if valve_oids
                else {}
            )
            # The writer elides empty arrays. A missing review for any placed valve still fails.
            counts["coverage"] = dict(
                audit.review_coverage(
                    data,
                    links,
                    coverage.get("valve_reviews", []),
                    valve_oids,
                    profile=profile,
                    variants=variants,
                    views=views,
                )
            )
            read_pair(row, plant)
        counts["ordinal"] = ordinal
        counts["classified_fields"] = checks[0].group_fields(values)
        totals.update(values)
        counts["fields"] = checks[0].summarize(values)
        details.append(counts)
    return {
        "mode": mode,
        "scope": "offline",
        "ready_for_external_submission": False,
        "source_revision": manifest["revision"],
        "parser_revision": PARSER,
        "candidate_release": False,
        "field_evidence": checks[0].summarize(totals),
        "schema": stats,
        "records": details,
        "sheets": len(details),
    }


def verify_files(manifest):
    """Bind the final byte check to the external pins, including all five bundle members."""
    for row in manifest["sheets"]:
        data = Path(row["data"])
        stem = data.name[:-9]
        expected = {"_Data.xml": row["data_sha256"], "_Meta.xml": row["meta_sha256"]}
        if manifest["mode"] == "bundle":
            for key in ("receipt", "catalogue", "observed"):
                raw = pid_candidate.read_file(Path(row[key]))
                if hashlib.sha256(raw).hexdigest() != row[key + "_sha256"]:
                    raise ValueError("auxiliary_changed")
                if key == "receipt":
                    receipt = json.loads(
                        raw.decode("utf-8-sig"), object_pairs_hook=schema.unique_fields
                    )
            source_record(row, receipt["files_sha256"][stem + ".pid"])
            for suffix, pin in expected.items():
                if pin != receipt["files_sha256"][stem + suffix]:
                    raise ValueError("receipt_xml_drift")
            for suffix in (".pid", "_Coverage.json", ".pidplot.pdf"):
                expected[suffix] = receipt["files_sha256"][stem + suffix]
        for suffix, digest in expected.items():
            if (
                hashlib.sha256(
                    pid_candidate.read_file(data.with_name(stem + suffix))
                ).hexdigest()
                != digest
            ):
                raise ValueError("batch_changed")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("config", "map", "levels", "manifest", "out"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--manifest-sha256", required=True)
    args = parser.parse_args(argv)
    try:
        if (
            not args.out.is_absolute()
            or args.out.exists()
            or ".." in args.out.parts
            or args.out.drive.startswith("\\\\")
            or any(
                p.is_symlink() or getattr(p, "is_junction", lambda: False)()
                for p in args.out.parents
            )
        ):
            raise ValueError("output")
        raw = pid_candidate.read_file(args.manifest)
        if hashlib.sha256(raw).hexdigest() != args.manifest_sha256:
            raise ValueError("manifest_pin")
        manifest = json.loads(
            raw.decode("utf-8-sig"), object_pairs_hook=schema.unique_fields
        )
        check_manifest(manifest, args.revision)
        stats, checks = prepare(args.config, args.map, args.levels)
        result = report(manifest, stats, checks)
        verify_files(manifest)
        if raw != pid_candidate.read_file(args.manifest):
            raise ValueError("manifest_changed")
        with args.out.open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(result, stream, indent=2, sort_keys=True)
            stream.write("\n")
        print(
            json.dumps(
                {"sheets": result["sheets"], "ready_for_external_submission": False}
            )
        )
        return (
            1
            if (
                stats["unresolved"]
                or stats["component_gaps"]
                or stats.get("unresolved_list_references", 0)
                or any(
                    row["holds"]
                    or row.get("valve_reviews")
                    or row.get("coverage", {}).get("pending")
                    for row in result["records"]
                )
                or set(result["field_evidence"]["uses_by_route"]) - {"field_route"}
            )
            else 0
        )
    except (
        StopIteration,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        OSError,
        AttributeError,
        OverflowError,
        ET.ParseError,
        expat.ExpatError,
        struct.error,
        RecursionError,
    ):
        print("Invalid offline evidence", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
