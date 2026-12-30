"""Independent review of valve reuse evidence. No writing or publishing."""

import json
import re
from collections import Counter
from dataclasses import dataclass, replace

import owner_observations
import owner_review_batch as batch
import pid_candidate as pc


class _Unavailable:
    """The original author record was not supplied in this evidence set."""


UNAVAILABLE = _Unavailable()


@dataclass(frozen=True)
class Source:
    """An independently locked valve instance, scoped to a single drawing."""

    uid: str
    tag: str
    variant: str
    bindings: tuple[tuple[int, str], ...]
    model_code: str
    diameter: str | None
    properties: dict | _Unavailable


FIELDS = ("ConstructionStatus", "ConstructionStatus2")
NEW = "@NewConstruction"
EXISTING = "@ExistingConstruction"


def status_map(variants):
    """Require a complete and unambiguous companion for each construction state."""
    pairs = {}
    for row in variants:
        if row["class"] != "PIDPipingComponent":
            continue
        key = row["variant_id"]
        values = row["codelist_values"]
        pair = tuple(values.get("IPBSItem." + field) for field in FIELDS)
        first, other = pair
        if (
            not key
            or key in pairs
            or first not in (NEW, EXISTING)
            or not isinstance(other, str)
            or not re.fullmatch(r"@[^@\s]+", other)
            or other in (NEW, EXISTING)
        ):
            raise ValueError("template")
        pairs[key] = pair
    distinct = set(pairs.values())
    if (
        len(distinct) != 2
        or len({p[0] for p in distinct}) != 2
        or len({p[1] for p in distinct}) != 2
    ):
        raise ValueError("ambiguous_status")
    return pairs


def locked_templates():
    """Read the version-locked product catalogue independently of the exported XML."""
    catalog = batch.locked_json(batch.BASE / "assets/pid-class-map.json")
    profile = batch.locked_json(batch.BASE / "assets/pid-valve-types.json")
    batch.check_profile_versions(profile)
    pairs = status_map(catalog["variants"])
    defaults = {v["kind"]: v["default_variant"] for v in profile["valves"]}
    if len(defaults) != len(profile["valves"]) or any(
        k not in pairs or pairs[k][0] != NEW for k in defaults.values()
    ):
        raise ValueError("default_variant")
    return pairs, defaults


def expected_pair(pairs, variant, properties):
    """Keep malformed source states visible without coercing them to booleans."""
    if variant not in pairs or not isinstance(properties, dict):
        raise ValueError("source")
    if properties.get("_sppid_class", "PIDPipingComponent") != "PIDPipingComponent":
        raise ValueError("source_class")
    if properties.get("_variant_id", variant) != variant:
        raise ValueError("source_variant")
    if "_source_reused" not in properties:
        return pairs[variant], "absent"
    marker = properties["_source_reused"]
    if marker is True:
        return next(pair for pair in pairs.values() if pair[0] == EXISTING), "reuse"
    return pairs[variant], "false" if marker is False else "invalid"


def check_edit(before, after, field, text):
    """Require an ordinary text edit to preserve all other JSON values and types."""
    if (
        not isinstance(before, dict)
        or not isinstance(after, dict)
        or not isinstance(text, str)
    ):
        raise TypeError("edit_input")
    if not isinstance(field, str) or not field.strip() or field == "_source_reused":
        raise ValueError("edit_field")
    expected = {**before, field: text}
    # Python equality conflates True with 1, also inside lists and dictionaries.
    if json.dumps(after, sort_keys=True, allow_nan=False) != json.dumps(
        expected, sort_keys=True, allow_nan=False
    ):
        raise ValueError("changed_properties")


def read_pair(node):
    """Require both status fields on the same instance, including empty checks."""
    items = node.findall("IPBSItem")
    if len(items) != 1:
        raise ValueError("status_host")
    pair = tuple(items[0].get(k) for k in FIELDS)
    if any(not value or not value.strip() for value in pair):
        raise ValueError("status_mismatch")
    return pair


def instances(drawing, document):
    """Index a prevalidated Data tree by explicit owner and representation links."""
    if (
        not isinstance(document, str)
        or not document.strip()
        or drawing.get("DocUID") != document
        or pc.single(drawing, "PIDDrawing/IObject").get("UID") != document
    ):
        raise ValueError("document")
    objects = {}
    edges = []
    for obj in drawing:
        uid = pc.single(obj, "IObject").get("UID")
        if not uid or not uid.strip() or uid in objects:
            raise ValueError("object_identity")
        objects[uid] = obj
        if obj.tag == "PIDRepresentation":
            pc.single(obj, "IDrawingRepresentation")
        if obj.tag == "Rel":
            edge = pc.single(obj, "IRel")
            edges.append(tuple(edge.get(k) for k in ("DefUID", "UID1", "UID2")))
    links = owner_observations.portable_geometry(drawing, edges)
    bindings = {}
    for oid, (rep, model) in links.items():
        if model not in objects or objects[model].tag in (
            "PIDDrawing",
            "PIDRepresentation",
            "Rel",
        ):
            raise ValueError("model_link")
        bindings.setdefault(model, []).append((oid, rep))
    return objects, bindings


def compare_formats(dwg, dxf, document, sources, pairs, *, other_components=()):
    """Compare one locked stage. Explicitly account for non-target piping components.

    Supply Data trees after structural validation and a separately frozen inventory.
    The result counts target models once, even with several representations.
    """
    groups = [instances(d, document) for d in (dwg, dxf)]
    inventories = [
        {uid for uid, obj in objects.items() if obj.tag == "PIDPipingComponent"}
        for objects, _ in groups
    ]
    if inventories[0] != inventories[1]:
        raise ValueError("component_inventory")
    seen = set()
    markers = Counter()
    existing = overrides = 0
    for source in sources:
        if (
            not isinstance(source.tag, str)
            or not source.tag.strip()
            or not isinstance(source.model_code, str)
            or any(
                type(oid) is not int or not 0 < oid <= 0xFFFFFFFF or not rep
                for oid, rep in source.bindings
            )
        ):
            raise ValueError("source_identity")
        if not source.uid or source.uid in seen or not source.bindings:
            raise ValueError("source_identity")
        seen.add(source.uid)
        if source.variant not in pairs:
            raise ValueError("source")
        if source.properties is UNAVAILABLE:
            expected, marker = None, "unavailable"
        else:
            expected, marker = expected_pair(pairs, source.variant, source.properties)
        markers[marker] += 1
        for objects, bindings in groups:
            obj = objects.get(source.uid)
            if (
                obj is None
                or obj.tag != "PIDPipingComponent"
                or sorted(bindings.get(source.uid, ())) != sorted(source.bindings)
                or obj.find("IObject").get("Name") != source.tag
            ):
                raise ValueError("valve_identity")
            observed = read_pair(obj)
            if expected is None:
                if observed not in pairs.values():
                    raise ValueError("status_mismatch")
                expected = observed
            if observed != expected:
                raise ValueError("status_mismatch")
            if (
                pc.single(obj, "IPipingComponent").get("PipModelCode")
                != source.model_code
                or pc.single(obj, "IPipeCrossSectionItem").get("NominalDiameter")
                != source.diameter
            ):
                raise ValueError("valve_properties")
        existing += int(expected[0] == EXISTING)
        overrides += int(marker == "reuse" and expected != pairs[source.variant])
    if not seen:
        raise ValueError("empty_sources")
    outside = set(other_components)
    if seen & outside or seen | outside != inventories[0]:
        raise ValueError("component_inventory")
    return {
        "instances": len(seen),
        "unreviewed_components": len(outside),
        "new": len(seen) - existing,
        "existing": existing,
        "markers": dict(markers),
        "review": markers["invalid"] + markers["unavailable"],
        "overrides": overrides,
        "delivery_approved": False,
    }


def compare_grade_cycle(document, source, pairs, snapshots, edited_grade):
    """Check a single-valve grade edit against the original author and exact pair.

    Each independently collected record is (phase, format, author properties,
    validated Data tree). Phase order is irrelevant. Never infer the original
    marker from a later save or from agreement between the two XML documents.
    """
    field = "管道等级"
    if (
        not isinstance(source.properties, dict)
        or not isinstance(source.properties.get(field), str)
        or not isinstance(edited_grade, str)
        or edited_grade == source.properties[field]
    ):
        raise ValueError("grade_source")
    stages = _edit_stages(source.properties, snapshots, field, edited_grade)
    for dwg, dxf in stages.values():
        result = compare_formats(dwg, dxf, document, [source], pairs)
    return {**result, "projections": 2 * len(stages)}


def _edit_stages(original, snapshots, field, value):
    phases = {
        "before": original[field],
        "edit": value,
        "undo": original[field],
        "redo": value,
    }
    drawings = {}
    for phase, fmt, props, drawing in snapshots:
        key = (phase, fmt)
        if phase not in phases or fmt not in ("dwg", "dxf") or key in drawings:
            raise ValueError("cycle_inventory")
        check_edit(original, props, field, phases[phase])
        drawings[key] = drawing
    if len(drawings) != 2 * len(phases):
        raise ValueError("cycle_inventory")
    return {phase: (drawings[phase, "dwg"], drawings[phase, "dxf"]) for phase in phases}


def compare_family_cycle(document, source, kind, snapshots, *, field, value):
    """Check synthetic author projections for a locked default valve view.

    A grade change or explicit diameter clear is the only edit in one cycle.
    The caller must verify the drawing inputs and feed the independently
    reopened properties and validated Data trees for both formats.
    """
    pairs, defaults = locked_templates()
    profiles = batch.locked_json(batch.BASE / "assets/pid-valve-types.json")
    catalog = batch.locked_json(batch.BASE / "assets/pid-class-map.json")
    props = source.properties
    if (
        kind not in ("VALVE_GLOBE", "VALVE_BALL")
        or not isinstance(props, dict)
        or source.variant != defaults[kind]
        or props.get("_variant_id") != source.variant
        or props.get("_sppid_class") != "PIDPipingComponent"
        or props.get("_valve_kind") != kind
        or type(props.get("ConnectionType")) is not int
        or props.get("公称直径", props.get("_nominal_diameter")) != source.diameter
    ):
        raise ValueError("family_source")
    (family,) = (v for v in profiles["valves"] if v["kind"] == kind)
    if not any(
        view["path"] == props.get("_symbol_path")
        and view["connection_type"] == props["ConnectionType"]
        for view in family["views"]
    ):
        raise ValueError("family_source")

    # Construction status alone cannot distinguish a ball valve from a globe valve.
    (variant,) = (v for v in catalog["variants"] if v["variant_id"] == source.variant)
    codes = variant["codelist_values"]
    names = (
        "CommoditySpecialtyType",
        "PipingComponentType1",
        "PipingComponentType2",
        "PipingComponentType3",
    )
    expected = {name: codes["IPipingComponent." + name] for name in names}

    clearing = field == "公称直径" and value == ""
    if (
        not (clearing or field == "管道等级")
        or not isinstance(value, str)
        or not isinstance(props.get(field), str)
        or value == props[field]
    ):
        raise ValueError("family_edit")

    stages = _edit_stages(props, snapshots, field, value)
    for phase, (dwg, dxf) in stages.items():
        witness = source
        if clearing and phase in ("edit", "redo"):
            witness = replace(source, diameter="")
        result = compare_formats(dwg, dxf, document, [witness], pairs)
        for tree in (dwg, dxf):
            node = pc.single(tree, "PIDPipingComponent/IPipingComponent")
            if any(node.get(name) != code for name, code in expected.items()):
                raise ValueError("family_fields")
    return {
        **result,
        "family": kind,
        "scope": "synthetic_author",
        "projections": 2 * len(stages),
    }
