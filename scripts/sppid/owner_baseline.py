"""Build a conservative, local-only historical publication baseline. No live runner or network."""

from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import re
import zipfile
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.parsers import expat

import xml_spec_check


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def xml_bytes(raw):
    if len(raw) > 320 * 1024**2:
        raise ValueError("oversize")
    parser = expat.ParserCreate()

    def reject(*_):
        raise ValueError("entity declaration")

    parser.StartDoctypeDeclHandler = reject
    parser.ExternalEntityRefHandler = reject
    parser.Parse(raw, True)
    return ET.fromstring(raw)


def archive_name(entry):
    name = entry.filename.replace("\\", "/").split("/")[-1]
    if not entry.flag_bits & 0x800:
        try:
            name = name.encode("cp437").decode("gb18030")
        except UnicodeError:
            pass
    return name.casefold()


def read_entry(z, entry, budget):
    if entry.file_size > 256 * 1024**2 or entry.file_size > budget[0]:
        raise ValueError("archive exceeds read limit")
    budget[0] -= entry.file_size
    return z.read(entry)


def archive(path):
    """The template archive also contains .pid files. Never use them as drawings."""
    groups, maps = [], []
    budget = [1500 * 1024**2]
    with zipfile.ZipFile(path) as outer:
        for entry in outer.infolist():
            if not archive_name(entry).endswith(".zip"):
                continue
            with zipfile.ZipFile(io.BytesIO(read_entry(outer, entry, budget))) as inner:
                entries = inner.infolist()
                pids = [e for e in entries if archive_name(e).endswith(".pid")]
                if pids and not any(archive_name(e).endswith(".igr") for e in entries):
                    if len(set(map(archive_name, pids))) != len(pids):
                        raise ValueError("ambiguous PID names inside archive")
                    groups.append(
                        {
                            archive_name(e): hashlib.sha256(
                                read_entry(inner, e, budget)
                            ).hexdigest()
                            for e in pids
                        }
                    )
                for e in entries:
                    if archive_name(e) == "sppiddatamap.xml":
                        maps.append(read_entry(inner, e, budget))
    if len(groups) != 1:
        raise ValueError("expected one drawing archive distinct from template sets")
    return groups[0], maps


def attr(node, key):
    return node.get(key, "") if node is not None else ""


def meta_identity(m):
    obj = m.find("File/IObject")
    name = m.get("DocName", "")
    doc = m.get("DocUID", "")
    file_id = attr(obj, "UID")
    ver = attr(m.find("DocumentVersion/IObject"), "UID")
    rev = attr(m.find("DocumentRevision/IObject"), "UID")
    expected = Counter(
        [
            ("VersionedDoc", doc, ver),
            ("RevisedDocument", rev, doc),
            ("FileComposition", file_id, ver),
        ]
    )
    actual = Counter(
        (attr(e, "DefUID"), attr(e, "UID1"), attr(e, "UID2"))
        for e in m.findall("Rel/IRel")
    )
    if (
        not all((name, doc, file_id, ver, rev, m.get("Plant", "").strip()))
        or any(
            len(m.findall(t)) != 1
            for t in ("DocumentVersion", "DocumentRevision", "File")
        )
        or attr(obj, "Name") != name + ".pid"
        or expected != actual
    ):
        raise ValueError("invalid_meta_chain")
    return name, doc


def identity(d, m):
    name, doc = meta_identity(m)
    if any(
        d.get(k, "") != m.get(k, "")
        for k in (
            "DocUID",
            "DocName",
            "Version",
            "Plant",
            "Project",
            "SoftwareVersion",
            "SchemaVersion",
            "ToolID",
        )
    ):
        raise ValueError("cross_pair_identity")
    if (
        len(d.findall("PIDDrawing/IObject")) != 1
        or attr(d.find("PIDDrawing/IObject"), "UID") != doc
    ):
        raise ValueError("drawing_identity")
    return name, doc


def grouped(files, hashes):
    by_name = defaultdict(dict)
    for path in files:
        match = re.fullmatch(r"(.+)_(data|meta)\.xml", path.name, re.I)
        if not match:
            raise ValueError("unexpected XML filename")
        key = (path.parent, match[1].casefold())
        kind = match[2].lower()
        if kind in by_name[key]:
            raise ValueError("ambiguous case-folded filename")
        by_name[key][kind] = path
    pairs = defaultdict(list)
    for item in by_name.values():
        if set(item) != {"data", "meta"}:
            raise ValueError("orphan XML")
        a, b = item["data"], item["meta"]
        pairs[hashes[a], hashes[b]].append((a, b))
    return pairs


def graph(root):
    """Measure links within each published document, keeping nonlocal endpoints explicit."""
    classes, rels, defects = Counter(), Counter(), Counter()
    fields = defaultdict(Counter)
    objects, oids, endpoints = {}, Counter(), Counter()
    representations = set()
    for node in root:
        if node.tag == "Rel":
            continue
        uid = attr(node.find("IObject"), "UID")
        if not uid or uid in objects:
            defects["missing_or_duplicate_object_uid"] += 1
        objects[uid] = node.tag
        classes[node.tag] += 1
        for interface in node:
            for key, value in interface.attrib.items():
                fields[node.tag, interface.tag, key][
                    "nonempty" if value.strip() else "empty"
                ] += 1
        if node.tag == "PIDRepresentation":
            representations.add(uid)
            oid = attr(node.find("IDrawingRepresentation"), "GraphicOID")
            if not oid:
                defects["missing_graphic_oid"] += 1
            else:
                oids[oid] += 1
    defects["extra_occurrences_of_graphic_oid"] += sum(n - 1 for n in oids.values())
    owned = Counter()
    for node in root.findall("Rel"):
        arcs = node.findall("IRel")
        if len(arcs) != 1:
            defects["unexpected_relation_shape"] += 1
            continue
        arc = arcs[0]
        key = attr(arc, "DefUID")
        x, y = attr(arc, "UID1"), attr(arc, "UID2")
        if not key or not x or not y:
            defects["incomplete_relation"] += 1
        rels[key, objects.get(x, "[external]"), objects.get(y, "[external]")] += 1
        if x not in objects or y not in objects:
            defects["nonlocal_relation"] += 1
        if key == "DwgRepresentationComposition" and (
            x != root.get("DocUID") or y not in representations
        ):
            defects["wrong_drawing_composition"] += 1
        if key == "DrawingItems":
            if (
                x not in representations
                or not y
                or y not in objects
                or objects.get(y) in ("PIDRepresentation", "PIDDrawing")
            ):
                defects["invalid_graphic_owner"] += 1
            else:
                owned[x] += 1
        for uid in (x, y):
            if uid in representations:
                endpoints[uid, key] += 1
    for key in ("DwgRepresentationComposition", "DrawingItems"):
        defects["representation_degree_" + key] += sum(
            endpoints[uid, key] != 1 for uid in representations
        )
    defects["representation_without_unique_owner"] += sum(
        owned[uid] != 1 for uid in representations
    )
    return classes, rels, fields, +defects


def write_csv(path, header, rows):
    with path.open("x", newline="", encoding="utf-8-sig") as f:
        w = csv.writer(f)
        w.writerow(header)
        for row in rows:
            w.writerow(
                [
                    "'" + x
                    if isinstance(x, str)
                    and x.lstrip().startswith(("=", "+", "-", "@"))
                    else x
                    for x in row
                ]
            )


def catalog_maps(raw):
    """Count candidate map edges. These do not establish which plugin was active."""
    root = xml_bytes(raw)
    edges = defaultdict(lambda: defaultdict(set))
    for link in root.findall("Rel/IRel"):
        edges[link.get("DefUID")][link.get("UID1")].add(link.get("UID2"))
    class_fields = defaultdict(set)
    for c, names in edges["MapClassToClass"].items():
        for p in edges["MapClassMapProperties"][c]:
            for cl in names:
                class_fields[cl].update(edges["MapPropertyToProperty"][p])
    return edges, class_fields


def observed_unit(value):
    """Only count measured numeric suffixes, never infer a conversion."""
    match = re.fullmatch(
        r"\s*[+-]?(?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?\s+([A-Za-z%°²³/.\-0-9]+)\s*",
        value,
    )
    return match[1] if match else None


def profile(dest, documents, map_bytes, rules):
    classes = rules["data_classes"]
    rel_spec = rules["data_relations"]
    variants = json.loads(
        (
            Path(__file__).resolve().parents[2] / "assets" / "pid-class-map.json"
        ).read_text(encoding="utf-8")
    )
    known = defaultdict(set)
    for v in variants["variants"]:
        for key, value in v.get("codelist_values", {}).items():
            known[v["class"], key].add(value)
    map_hashes = [hashlib.sha256(b).hexdigest() for b in map_bytes]
    maps_match = len(map_hashes) == 2 and map_hashes[0] == map_hashes[1]
    if maps_match:
        edges, props = catalog_maps(map_bytes[0])
    else:
        edges, props = {}, {}
    mapped_classes = {
        name for names in edges.get("MapClassToClass", {}).values() for name in names
    }
    relations = Counter()
    attrs = defaultdict(Counter)
    versions = Counter()
    objects = Counter()
    enum_counts = Counter()
    units = Counter()
    measured = Counter()
    for d, m in documents:
        versions[
            (
                m.get("SoftwareVersion", ""),
                m.get("SchemaVersion", ""),
                attr(m.find("DocumentVersion/IDocumentVersion"), "DocRevision"),
                attr(m.find("DocumentVersion/IDocumentVersion"), "DocVersion"),
            )
        ] += 1
        lookup = {attr(t.find("IObject"), "UID"): t.tag for t in d if t.tag != "Rel"}
        for node in d:
            if node.tag == "Rel":
                a = node.find("IRel")
                relations[
                    attr(a, "DefUID"),
                    lookup.get(attr(a, "UID1"), "[external]"),
                    lookup.get(attr(a, "UID2"), "[external]"),
                ] += 1
                continue
            objects[node.tag] += 1
            for interface in node:
                for key, value in interface.attrib.items():
                    k = node.tag, interface.tag, key
                    attrs[k]["occurrences"] += 1
                    if value.startswith("@"):
                        in_catalog = value in known[node.tag, interface.tag + "." + key]
                        enum_counts[(*k, value, in_catalog)] += 1
                        attrs[k]["enum"] += 1
                    if key not in ("UID", "Name", "NoteText", "Description"):
                        suffix = observed_unit(value)
                        if suffix:
                            measured[(*k, suffix)] += 1
                    if key.lower().endswith(("uom", "unit", "units")):
                        units[k] += 1
    write_csv(
        dest / "unit-patterns.csv",
        ["class", "interface", "attribute", "value_suffix", "count"],
        ([*k, n] for k, n in sorted(measured.items())),
    )
    unmapped_classes = sorted(set(objects) - mapped_classes)
    outside_spec = sorted(set(objects) - set(classes))
    unsupported = []
    for (k, x, y), n in sorted(relations.items()):
        if [x, y] not in rel_spec.get(k, {}).get("allowed_endpoints", []):
            unsupported.append([k, x, y, n])
    col_status = Counter()

    def fieldrows():
        for (c, t, k), v in sorted(attrs.items()):
            official = k in classes.get(c, {}).get("interface_attributes", {}).get(
                t, {}
            ).get("allowed", [])
            linked = k in props.get(c, set())
            col_status["spec_meets" if official else "spec_not_listed"] += 1
            col_status[
                "map_same_class_attribute" if linked else "map_no_direct_edge"
            ] += 1
            yield [c, t, k, v["occurrences"], v["enum"], official, linked]

    write_csv(
        dest / "alignment.csv",
        [
            "class",
            "interface",
            "attribute",
            "count",
            "enum_values",
            "in_local_spec",
            "direct_class_attribute_in_candidate_map",
        ],
        fieldrows(),
    )
    write_csv(
        dest / "enum_values.private.csv",
        ["class", "interface", "attribute", "value", "seen_in_local_variants", "count"],
        ([*k, n] for k, n in sorted(enum_counts.items())),
    )
    write_csv(
        dest / "versions.csv",
        ["software", "schema", "revision", "version", "drawings"],
        ([*k, n] for k, n in sorted(versions.items())),
    )
    write_csv(
        dest / "relation_gaps.csv",
        ["definition", "source_class", "target_class", "count"],
        unsupported,
    )
    return dict(
        map_copies_equal=maps_match,
        observed_class_count=len(objects),
        schema_class_gaps=outside_spec,
        no_direct_class_map=unmapped_classes,
        field_alignment=dict(col_status),
        distinct_relation_shapes=len(relations),
        unlisted_relation_shapes=len(unsupported),
        enum_like_fields=len({k[:3] for k in enum_counts}),
        distinct_enum_entries=len(enum_counts),
        enum_entries_not_in_local_variants=sum(not k[-1] for k in enum_counts),
        explicit_unit_keys=len(units),
        measured_shapes=len(measured),
        measured_values=sum(measured.values()),
        observed_version_combinations=len(versions),
        map_edges={k: sum(map(len, v.values())) for k, v in edges.items()},
    )


def baseline(inputs, dest, selected_archives=()):
    inputs, dest = inputs.resolve(strict=True), dest.resolve()
    if dest == inputs or dest.is_relative_to(inputs):
        raise ValueError("output must be outside the input directory")
    dest.mkdir(parents=True, exist_ok=False)
    files = sorted(
        p
        for p in inputs.rglob("*")
        if p.is_file() and p.suffix.lower() in (".zip", ".pid", ".xml")
    )
    if any(p.is_symlink() or not p.resolve().is_relative_to(inputs) for p in files):
        raise ValueError("linked or external input")
    if selected_archives:
        chosen = [p.resolve(strict=True) for p in selected_archives]
        if (
            len(chosen) != 2
            or len(set(chosen)) != 2
            or not all(p in files and p.suffix.lower() == ".zip" for p in chosen)
        ):
            raise ValueError(
                "select two distinct ZIP inputs inside the input directory"
            )
        files = [p for p in files if p.suffix.lower() != ".zip" or p in chosen]
    hashes = {p: digest(p) for p in files}
    pairs = grouped((p for p in files if p.suffix.lower() == ".xml"), hashes)
    backup_files = [p for p in files if p.suffix.lower() == ".zip"]
    if (
        len(backup_files) != 2
        or len({hashes[p] for p in backup_files}) != 2
        or not pairs
    ):
        raise ValueError(
            "expected two distinct backup exports and at least one publication pair"
        )
    (one, maps1), (two, maps2) = map(archive, backup_files)
    if one != two or not one:
        raise ValueError("backup drawing sets differ or empty")
    pids = defaultdict(dict)
    for p in files:
        if p.suffix.lower() == ".pid":
            pids[p.name.casefold()][hashes[p]] = p
    rules = xml_spec_check.load_spec()
    records, ids, names = [], Counter(), Counter()
    for n, (key, paths) in enumerate(sorted(pairs.items()), 1):
        a, b = paths[0]
        row = {
            "id": f"H{n:03}",
            "copies": len(paths),
            "data": key[0],
            "meta": key[1],
            "flags": [],
            "data_path": str(a.relative_to(inputs)),
            "meta_path": str(b.relative_to(inputs)),
        }
        records.append(row)
        try:
            m = xml_bytes(b.read_bytes())
            name, doc = meta_identity(m)
            if a.name[:-9].casefold() != name.casefold():
                row["flags"].append("file_stem_mismatch")
            row.update(
                doc_uid=doc,
                doc_name=name,
                software=m.get("SoftwareVersion"),
                schema=m.get("SchemaVersion"),
                version=attr(m.find("DocumentVersion/IDocumentVersion"), "DocVersion"),
                revision=attr(
                    m.find("DocumentVersion/IDocumentVersion"), "DocRevision"
                ),
            )
            ids[doc] += 1
            fname = (name + ".pid").casefold()
            names[fname] += 1
            row["backup"] = one.get(fname)
            if len(pids.get(fname, {})) == 1:
                pid_hash, pid = next(iter(pids[fname].items()))
                row["pid"] = pid_hash
                uid_bytes = pid.read_bytes()
                if not any(
                    v.encode(enc) in uid_bytes
                    for v in (doc.upper(), doc.lower())
                    for enc in ("utf-16le", "utf-8")
                ):
                    row["flags"].append("pid_uid_unconfirmed")
                if row["backup"] != pid_hash:
                    row["flags"].append("pid_digest_mismatch")
            else:
                row["flags"].append("missing_or_ambiguous_pid")
            a_raw = a.read_bytes()
            d = xml_bytes(a_raw)
            identity(d, m)
            for path, kind, body in ((a, "data", a_raw), (b, "meta", b.read_bytes())):
                problems = xml_spec_check.check_xml_bytes(
                    path.name,
                    kind,
                    body,
                    rules,
                    strict=True,
                    expected_plant=m.get("Plant"),
                )
                if problems:
                    row["flags"].append(kind + "_spec")
                    row[kind + "_codes"] = dict(Counter(v.code for v in problems))
            row["xml_identity_ok"] = True
        except (expat.ExpatError, ET.ParseError) as exc:
            row["flags"].append("xml_parse_error")
            row["location"] = [
                getattr(exc, "lineno", 0),
                getattr(exc, "offset", -1) + 1,
            ]
        except ValueError:
            row["flags"].append("identity_error")
    counts = Counter()
    classes, relations, findings = Counter(), Counter(), Counter()
    fields = defaultdict(Counter)
    for row in records:
        if row.get("doc_uid") and (
            ids[row["doc_uid"]] != 1
            or names[(row["doc_name"] + ".pid").casefold()] != 1
        ):
            row["flags"].append("ambiguous_document")
        if row["flags"]:
            counts.update(row["flags"])
            continue
        raw = (inputs / row["data_path"]).read_bytes()
        if hashlib.sha256(raw).hexdigest() != row["data"]:
            raise ValueError("input changed during read")
        c, rel, cols, issues = graph(xml_bytes(raw))
        classes.update(c)
        relations.update(rel)
        findings.update(issues)
        for k, vals in cols.items():
            fields[k].update(vals)
        row.update(
            objects=sum(c.values()),
            representations=c["PIDRepresentation"],
            relations=sum(rel.values()),
            observations=dict(issues),
        )

    def documents():
        for row in records:
            if not row["flags"]:
                yield (
                    xml_bytes((inputs / row["data_path"]).read_bytes()),
                    xml_bytes((inputs / row["meta_path"]).read_bytes()),
                )

    alignment = profile(
        dest, documents(), maps1 + maps2 if len(maps1) == len(maps2) == 1 else [], rules
    )
    if any(digest(f) != sha for f, sha in hashes.items()):
        raise ValueError("source change")
    maprows = []
    for pos, group in enumerate((maps1, maps2), 1):
        for raw in group:
            mp = xml_bytes(raw)
            maprows.append(
                {
                    "backup": pos,
                    "digest": hashlib.sha256(raw).hexdigest(),
                    "definitions": dict(Counter(n.tag for n in mp)),
                }
            )
    summary = dict(
        kind="owner_history_only",
        ready_for_external_submission=False,
        source_count=len(files),
        backup_drawings=len(one),
        unique_pairs=len(pairs),
        pair_copies=sum(map(len, pairs.values())),
        included=sum(not r["flags"] for r in records),
        xml_identity_ok=sum(r.get("xml_identity_ok", False) for r in records),
        exclusions=dict(counts),
        classes=dict(sorted(classes.items())),
        relations=dict(
            sorted(
                Counter(
                    {
                        k: sum(n for (rk, _, _), n in relations.items() if rk == k)
                        for k in {t[0] for t in relations}
                    }
                ).items()
            )
        ),
        field_count=len(fields),
        observations=dict(findings),
        maps=maprows,
        alignment=alignment,
        source_rechecked=True,
        unpaired_backup_names=len(set(one) - set(names)),
    )
    write_csv(
        dest / "pairs.csv",
        ["key", "copies", "exclusion", "representations", "relations"],
        (
            [
                r["id"],
                r["copies"],
                ";".join(r["flags"]),
                r.get("representations"),
                r.get("relations"),
            ]
            for r in records
        ),
    )
    write_csv(
        dest / "fields.csv",
        ["class", "interface", "attribute", "nonempty", "empty", "absent"],
        (
            [*k, v["nonempty"], v["empty"], classes[k[0]] - sum(v.values())]
            for k, v in sorted(fields.items())
        ),
    )
    write_csv(
        dest / "relations.csv",
        ["definition", "source_class", "target_class", "count"],
        ([*k, n] for k, n in sorted(relations.items())),
    )
    (dest / "private.json").write_text(
        json.dumps(
            {"rows": records, "archive_sha256": [hashes[z] for z in backup_files]},
            indent=2,
            ensure_ascii=False,
        )
        + "\n",
        encoding="utf-8",
    )
    (dest / "summary.json").write_text(
        json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument(
        "--backups",
        nargs=2,
        type=Path,
        metavar=("ZIP_A", "ZIP_B"),
        help="Select the two backup ZIP files when the inputs contain unrelated archives.",
    )
    args = parser.parse_args()
    try:
        s = baseline(args.inputs, args.out, args.backups or ())
    except (
        OSError,
        ValueError,
        zipfile.BadZipFile,
        RuntimeError,
        expat.ExpatError,
        ET.ParseError,
    ) as e:
        print("No valid report:", type(e).__name__)
        return 2
    print(
        "Historical baseline:",
        s["included"],
        "/",
        s["unique_pairs"],
        "external sign-off: false",
    )
    ok = (
        s["included"]
        and s["included"] == s["backup_drawings"] == s["unique_pairs"]
        and not s["observations"]
        and not s["unpaired_backup_names"]
        and s["alignment"]["map_copies_equal"]
        and not s["alignment"]["schema_class_gaps"]
        and not s["alignment"]["unlisted_relation_shapes"]
        and not s["alignment"]["enum_entries_not_in_local_variants"]
        and not s["alignment"]["field_alignment"].get("spec_not_listed")
    )
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
