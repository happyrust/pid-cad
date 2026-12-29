"""B-line comparison of current PID records with the Data/Meta pair.

This diagnostic is for sealed platform samples. A model may have several
representations or none. No identity is derived from a name.
"""

import io
from collections import Counter

import owner_baseline
import owner_observations
import pid_candidate as pc


def check_other_roots(streams):
    """The frozen writer uses the dynamic stream. Refuse unaccounted root bindings."""
    for name in streams:
        if "/" in name or not name.startswith(("Sheet", "PSMcluster")):
            continue
        for kind, body in pc.live(streams, name):
            if kind != 0x89:
                continue
            parsed = pc.attribute(body)
            if parsed is None:
                continue
            _, fields = parsed
            role = fields.get(b"DrawingItemType")
            if role in (b"Symbol", b"Connector") or (
                not role and fields.get(b"ModelID") and fields.get(b"DrawingID")
            ):
                raise ValueError("root_binding")


def parent_use(drawing, expected, counts, blanks, repeated):
    """Count a sealed (model UID, field) once, even with several placements."""
    if not expected:
        return {}
    models = {
        obj.find("IObject").get("UID"): obj
        for obj in drawing
        if obj.tag not in ("Rel", "PIDDrawing", "PIDRepresentation")
    }
    groups = {}
    for (uid, field), value in expected.items():
        obj = models.get(uid)
        if obj is None or field not in ("ProcFunc", "FluidSystem") or not value:
            raise ValueError("parent_witness")
        allowed = owner_observations.SPEC["data_classes"][obj.tag][
            "interface_attributes"
        ]
        hits = [
            i.get(field)
            for i in obj
            if field in allowed.get(i.tag, {}).get("allowed", ()) and field in i.attrib
        ]
        if hits != ["@" + value]:
            raise ValueError("parent_witness")
        group = groups.setdefault(field, Counter())
        group.update(
            hosts=1,
            representations=counts[uid],
            unrepresented=int(not counts[uid]),
            shared=int(counts[uid] > 1),
            blank=int(uid in blanks),
            same_name=int(uid in repeated),
        )
    return {field: dict(group) for field, group in groups.items()}


def review(data, meta, stem, plant, document, streams, properties, *, parents=None):
    """Check every placement before counting distinct represented models."""
    pair = pc.check_pair(data, meta, stem, plant)
    drawing = owner_baseline.xml_bytes(data)
    owner_observations.identity(
        drawing,
        owner_baseline.xml_bytes(meta),
        document,
        stem,
        plant,
    )
    check_other_roots(streams)
    pc.check_binary(streams, properties, pair)
    multiplicity = Counter(model for _, model in pair.links.values())
    tags = Counter(pair.names[m] for m in multiplicity if pair.names[m].strip())
    blanks = {m for m in multiplicity if not pair.names[m].strip()}
    repeated = {m for m in multiplicity if tags[pair.names[m]] > 1}
    shared = {m for m, count in multiplicity.items() if count > 1}
    return {
        "representations": len(pair.links),
        "represented_models": len(multiplicity),
        "unrepresented_models": len(pair.names) - len(multiplicity),
        "shared_models": len(shared),
        "shared_representations": sum(multiplicity[m] for m in shared),
        "same_name_groups": sum(n > 1 for n in tags.values()),
        "same_name_models": len(repeated),
        "blank_representations": sum(multiplicity[m] for m in blanks),
        "blank_models": len(blanks),
        "review_models": len(blanks | repeated),
        "parents": parent_use(drawing, parents, multiplicity, blanks, repeated),
        "delivery_approved": False,
    }


def extra_roots(package, known):
    """Read additional top-level record chains outside the legacy reader's set."""
    extra = {}
    for path in package.listdir():
        if len(path) != 1:
            continue
        name = path[0]
        if name in known or not name.startswith(("PSMcluster", "Sheet")):
            continue
        size = package.get_size(path)
        pc.require(name not in extra and 0 < size <= pc.LIMIT, "root_size")
        buf = package.openstream(path).read()
        pc.require(len(buf) == size, "root_size")
        # The writer also creates a cluster index. It isn't a record chain.
        if name == "PSMclustertable" and not buf.startswith(b"\x44\xf5\x90\x6c"):
            continue
        extra[name] = buf
    return extra


def review_bytes(pid, data, meta, stem, plant, document, *, parents=None):
    """Review one in-memory triple. The caller supplies independent identity pins."""
    streams, properties = pc.read_compound(pid)
    import olefile

    try:
        with olefile.OleFileIO(
            io.BytesIO(pid), raise_defects=olefile.DEFECT_INCORRECT
        ) as package:
            streams.update(extra_roots(package, streams))
    except pc.Invalid:
        raise
    except Exception as exc:
        raise pc.Invalid("compound_file") from exc
    return review(
        data, meta, stem, plant, document, streams, properties, parents=parents
    )
