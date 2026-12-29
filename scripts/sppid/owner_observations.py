"""Independent offline checks of SPF object identities, roles and field use."""

import re
from collections import Counter

import owner_baseline as baseline
import pid_candidate
import xml_spec_check
from owner_values import measure
from precheck_and_receipt import check_unique_records

SPEC = xml_spec_check.load_spec()


def identity(data, meta, doc, stem, plant):
    for root, kind in ((data, "data"), (meta, "meta")):
        check_unique_records(root)
        fixed = SPEC[kind + "_container"]["fixed_attributes"]
        if root.tag != "Container" or any(
            root.get(field) != fixed[field]
            for field in (
                "Scope",
                "CompSchema",
                "SoftwareVersion",
                "SchemaVersion",
                "ToolID",
                "ToolSignature",
            )
        ):
            raise ValueError("version")
    if not doc or not stem or not plant or baseline.identity(data, meta) != (stem, doc):
        raise ValueError("document_identity")
    if (
        data.get("Plant") != plant
        or not data.get("ToolSignature")
        or (data.get("ToolSignature") != meta.get("ToolSignature"))
    ):
        raise ValueError("tool_or_plant")
    if any(
        k not in root.attrib for k in ("Project", "Version") for root in (data, meta)
    ):
        raise ValueError("missing_identity_field")
    if {node.get("UID") for node in data.findall("*/IObject")} & {
        node.get("UID") for node in meta.findall("*/IObject")
    }:
        raise ValueError("reused_document_identity")


def lineage(expected, observed):
    """Independent source / title block / predecessor pins, never inferred from Meta."""
    fields = ("source", "frame", "predecessor")
    for row in (expected, observed):
        if (
            not isinstance(row, dict)
            or set(row) != set(fields)
            or any(
                not isinstance(row.get(key), str)
                or not re.fullmatch("[a-f0-9]{64}", row[key])
                for key in fields
            )
        ):
            raise ValueError("unverified_lineage")
    return [key for key in fields if expected[key] != observed[key]]


def attribute_link(raw, oid, tag):
    parsed = pid_candidate.attribute(raw)
    if (
        not parsed
        or parsed[0] != oid
        or parsed[1].get(b"ItemTag", b"") != tag.encode("utf-8")
    ):
        raise ValueError("pid_link")


def check_edges(kinds, edges, contract, gaps):
    issues = Counter()
    slots, owners, points = Counter(), Counter(), Counter()
    port_roles = Counter()
    for (kind, left, right), n in Counter(edges).items():
        if n > 1:
            issues["duplicate_edge"] += n - 1
        if left not in kinds or right not in kinds:
            issues["dangling"] += n
            continue
        pair = [kinds[left], kinds[right]]
        if left == right or pair not in contract.get(kind, {}).get(
            "allowed_endpoints", ()
        ):
            issues["direction"] += n
        elif (kind, *pair) in gaps:
            issues["component_endpoint"] += n
        if kind in (
            "PipingEnd1Conn",
            "PipingEnd2Conn",
            "SignalEnd1Conn",
            "SignalEnd2Conn",
        ):
            slots[kind, right] += 1
        if kind in (
            "PipingEnd1Conn",
            "PipingEnd2Conn",
            "PipingTapOrFitting",
            "SignalEnd1Conn",
            "SignalEnd2Conn",
            "SignalTapOrFitting",
        ) and kinds[left] in {"PIDPipingPort", "PIDSignalPort"}:
            port_roles[left] += 1
        if kind in (
            "PipingConnectors",
            "PipingPortComposition",
            "SignalPortComposition",
            "DrawingItems",
            "ProcessPointCollection",
        ):
            owners[kind, left] += 1
        if kind == "ProcessPointCollection":
            points[right] += 1
            if left != right + ".PPT":
                issues["point_identity"] += 1
    composition = {
        "PIDPipingPort": "PipingPortComposition",
        "PIDSignalPort": "SignalPortComposition",
    }
    for uid, cls in kinds.items():
        if cls in composition and not owners[composition[cls], uid]:
            issues["missing_owner"] += 1
    for reason, values in (
        ("duplicate_end", slots),
        ("multiple_owners", owners),
        ("multiple_points", points),
        ("multiple_port_roles", port_roles),
    ):
        extra = sum(n - 1 for n in values.values())
        if extra:
            issues[reason] += extra
    return issues


def excluded_names(data):
    return sum(
        node.get("Name", "").strip().upper() == "XF00"
        for node in data.findall("*/IObject")
    )


def units(data, fields):
    """Separate absent interfaces, absent attributes, empty values and units."""
    result = Counter()
    for obj in data:
        for cls, iface, field in fields:
            if cls != obj.tag:
                continue
            node = obj.find(iface)
            if node is None:
                result[field + ".absent_interface"] += 1
                continue
            value = node.get(field)
            state = "missing" if value is None else "empty" if value == "" else "value"
            result[field + "." + state] += 1
            if state != "value":
                continue
            try:
                _, unit = measure(field, value)
            except ValueError:
                result["review"] += 1
                continue
            result[field + "." + unit] += 1
            if field == "ReliefPressure":
                tag = baseline.attr(obj.find("IObject"), "Name")
                if (
                    unit != "MPa"
                    or cls != "PIDInlineInstrument"
                    or not re.fullmatch(r"PSV-?[0-9]+[A-Z]?", tag)
                ):
                    result["review"] += 1
    return result


def version_names(meta):
    # A version or revision can have a display name distinct from DocName.
    return sum(
        meta.find(role + "/IObject").get("Name") != meta.get("DocName")
        for role in ("DocumentVersion", "DocumentRevision")
    )


def valid_chain(element, layouts, index):
    fields = layouts.get(element.tag, ())
    terms = []
    for pos, field in enumerate(fields):
        raw = element.get(field)
        if not raw:
            continue
        if len(terms) != pos or not raw.startswith("@"):
            return False
        terms.append((field, raw[1:]))
    return not terms or index.chain(element.tag, tuple(terms))


def portable_geometry(data, edges):
    """Reconstruct the one-way drawing -> representation -> model chain."""
    document = data.get("DocUID")
    reps = {}
    oids = set()
    for rep in data.findall("PIDRepresentation"):
        oid = baseline.attr(rep.find("IDrawingRepresentation"), "GraphicOID")
        if (
            not re.fullmatch(r"[0-9]{1,10}", oid)
            or not 0 < int(oid) <= 0xFFFFFFFF
            or int(oid) in oids
        ):
            raise ValueError("graphic_oid")
        uid = rep.find("IObject").get("UID")
        oids.add(int(oid))
        reps[uid] = int(oid)
    ownership = Counter()
    binding = {}
    for name, left, right in edges:
        if name == "DwgRepresentationComposition":
            if left != document:
                raise ValueError("foreign_drawing")
            ownership[right] += 1
        if name == "DrawingItems":
            if left in binding:
                raise ValueError("multiple_models")
            binding[left] = right
    if ownership != Counter(reps.keys()) or binding.keys() != reps.keys():
        raise ValueError("representation_chain")
    return {oid: (uid, binding[uid]) for uid, oid in reps.items()}


def literal_enums(element, index):
    # Only two named fields on IDocument are emitted as literals by the pinned parser.
    return sum(
        bool(raw)
        and not raw.startswith("@")
        and index.enum_expected(field)
        and not (
            element.tag == "IDocument" and index.drawing_constants.get(field) == raw
        )
        for field, raw in element.attrib.items()
    )


def file_location(meta):
    from pathlib import PureWindowsPath

    file = meta.find("File/IFile")
    path = None if file is None else file.get("FilePath")
    if path is None:
        return "missing"
    if path == "":
        return "empty"
    value = PureWindowsPath(path)
    if value.drive and not value.root:
        return "drive_relative"
    return "absolute" if value.root else "relative"


def observe(data, meta, index, layouts, unit_fields, gaps):
    """Count each use. Per-value membership cannot establish a complete type vector."""
    objects = {e.find("IObject").get("UID"): e for e in data if e.tag != "Rel"}
    edges = [
        tuple(edge.get(k) for k in ("DefUID", "UID1", "UID2"))
        for edge in data.findall("Rel/IRel")
    ]
    kinds = {uid: obj.tag for uid, obj in objects.items()}
    holds = check_edges(kinds, edges, SPEC["data_relations"], gaps)
    roles = Counter(name for name, _, _ in edges)
    links = portable_geometry(data, edges)
    values = Counter()
    states = units(data, unit_fields)
    holds["unit_or_host"] += states["review"]
    holds["excluded_name"] += excluded_names(data)
    holds.update(constants(data, index.drawing_constants, index.specialty))
    for obj in objects.values():
        for iface in obj:
            holds["literal_enum"] += literal_enums(iface, index)
            if not valid_chain(iface, layouts, index):
                holds["invalid_chain"] += 1
            for field, raw in iface.attrib.items():
                if raw.startswith("@"):
                    values[obj.tag, iface.tag, field, raw[1:]] += 1
    location = file_location(meta)
    return {
        "objects": len(objects),
        "relations": len(edges),
        "bindings": len(links),
        "roles": dict(roles),
        "holds": dict(+holds),
        "units": dict(states),
        "file_path": location,
        "version_names_differ": version_names(meta),
    }, values


def placed_views(streams, valve_oids):
    """Recover actual valve references by placement. Embedded paths stay in memory."""
    views = {}
    for kind, body in pid_candidate.live(streams, "Sheet6"):
        if kind != 0xCE:
            continue
        oid = pid_candidate.u32(body)
        if oid not in valve_oids:
            continue
        if oid in views or len(body) != 113:
            raise ValueError("placement")
        site = pid_candidate.u32(body, 29)
        views[oid] = pid_candidate.check_site(streams[f"JSite{site}/JProperties"])
    if views.keys() != valve_oids:
        raise ValueError("missing_placement")
    return views


def review_coverage(
    data, links, reviews, valve_oids, *, profile=None, variants=None, views=None
):
    """Keep model/diameter provenance separate from the materialized XML."""
    if not isinstance(reviews, list):
        raise TypeError("reviews_missing")
    objects = {
        v.find("IObject").get("UID"): v for v in data.findall("PIDPipingComponent")
    }
    checked, seen = set(), set()
    counts = Counter()
    for row in reviews:
        uid = row["uid"]
        if uid not in objects or uid in checked:
            raise ValueError("coverage_uid")
        checked.add(uid)
        obj = objects[uid]
        if (row["tag"] or "") != baseline.attr(obj.find("IObject"), "Name"):
            raise ValueError("coverage_tag")
        if not isinstance(row["graphic_oids"], list) or not row["graphic_oids"]:
            raise ValueError("coverage_graphics")
        for graphic in row["graphic_oids"]:
            if (
                type(graphic) is not int
                or graphic in seen
                or graphic not in links
                or links[graphic][1] != uid
            ):
                raise ValueError("coverage_binding")
            if profile is not None and (
                not isinstance(row.get("reference"), str)
                or views is None
                or views.get(graphic) != row["reference"].replace("\\", "/")
            ):
                raise ValueError("placed_view")
            seen.add(graphic)
        for source, iface, field in (
            ("model", "IPipingComponent", "PipModelCode"),
            ("diameter", "IPipeCrossSectionItem", "NominalDiameter"),
        ):
            before = row[source + "_value"]
            if profile is not None:
                origin = row.get(source + "_source")
                if origin not in {
                    "missing",
                    "recognition",
                    "author",
                    "override",
                    "external",
                } or ((origin == "missing") != (before is None)):
                    raise ValueError("coverage_origin")
                counts[source + ".source." + origin] += 1
            after = obj.find(iface)
            value = after.get(field) if after is not None else None

            def state(v):
                return "missing" if v is None else "empty" if not v.strip() else "value"

            if row[source] != state(before) or (
                before != value and (before, value) != (None, "")
            ):
                raise ValueError("coverage_field")
            counts[source + "." + state(before) + "_to_" + state(value)] += 1
        if not isinstance(row["issues"], list) or not isinstance(
            row["unverified_required"], list
        ):
            raise TypeError("coverage_review")
        pending = bool(
            row["issues"]
            or row["unverified_required"]
            or row["model"] != "value"
            or row["diameter"] != "value"
        )
        if (
            profile is not None
            and row["model"] == "value"
            and row["model_value"] != row.get("candidate")
        ):
            counts["model_conflict"] += 1
            pending = True
        if profile is not None and not variant_confirmed(row, obj, profile, variants):
            counts["unconfirmed_variant"] += 1
            pending = True
        if pending:
            counts["pending"] += 1
    if seen != valve_oids:
        raise ValueError("coverage_scope")
    counts["reviewed"] = len(checked)
    return counts


def constants(data, drawing, special):
    """Compare the two explicit parser constants without guessing missing codes."""
    issues = Counter()
    for key, expected in drawing.items():
        if baseline.attr(data.find("PIDDrawing/IDocument"), key) != expected:
            issues["drawing_constants"] += 1
    for obj in data.findall("PIDPipingComponent/IPipingComponent"):
        value = obj.get("CommoditySpecialtyType")
        if value and value not in special:
            issues["specialty"] += 1
    return issues


def version_record(meta, expected):
    """Classify paths without following or exporting their values."""
    version = meta.find("DocumentVersion/IDocumentVersion")
    record = {
        "revision": version.get("DocRevision"),
        "version": version.get("DocVersion"),
        "date": version.get("DocVersionDate"),
        "path": file_location(meta),
    }
    revision = meta.find("DocumentRevision/IDocumentRevision")
    if revision is None or revision.get("MajorRev_ForRevise") != record["revision"]:
        raise ValueError("revision_conflict")
    if expected != record or not all(record.values()):
        raise ValueError("version_record")


def variant_confirmed(row, obj, profile, variants):
    expected = "/".join(profile[k] for k in ("map_software", "tool_schema", "schema"))
    if row.get("profile_version") != expected or not isinstance(
        row.get("reference"), str
    ):
        return False
    ref = row["reference"].replace("\\", "/")
    family = next((f for f in profile["valves"] if f["kind"] == row.get("kind")), None)
    if not family:
        return False
    if (row.get("native_type"), row.get("leaf"), row.get("candidate")) != (
        family["component_type"],
        family["leaf"],
        family["description"],
    ):
        return False
    if not any(
        v["path"] == ref and v["connection_type"] == row.get("connection_type")
        for v in family["views"]
    ):
        return False
    found = [
        v
        for v in variants
        if v["variant_id"] == row.get("variant")
        and v["class"] == obj.tag
        and ref in {s.replace("\\", "/") for s in v["symbol_paths"]}
    ]
    if len(found) != 1:
        return False
    iface = obj.find("IPipingComponent")
    for level in (1, 2, 3):
        key = "PipingComponentType" + str(level)
        val = found[0]["codelist_values"].get("IPipingComponent." + key)
        if not val or iface is None or val != iface.get(key):
            return False
    return True
