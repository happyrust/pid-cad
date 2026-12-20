"""Validate the owner-only deltas without relaxing the independent comparator."""

import argparse
import copy
import re
from collections import Counter
import json
from pathlib import Path
import xml.etree.ElementTree as ET
import owner_baseline as ob
from owner_schema_check import PROFILES


V2 = "spf-owner-v2"
V2_RULES = {"restored_name", "equipment_interfaces"}


def _check_profile(evidence, profile):
    if (
        profile not in PROFILES
        or evidence.get("profile") != profile
        or evidence.get("schema_version") != "04.02.17.01"
        or evidence.get("ready_for_external_submission") is not False
        or (profile == V2 and evidence.get("file_identity") != "synthetic_aaad")
        or (profile != V2 and "file_identity" in evidence)
    ):
        raise ValueError("missing or inconsistent candidate trace")


def _v2_edits(changes, profile):
    edits = {}
    for entry in changes:
        if entry["rule"] in V2_RULES:
            uid = entry["uid"]
            if profile != V2 or not uid or uid in edits:
                raise ValueError("duplicate or out-of-profile change")
            edits[uid] = entry
    return edits


def _check_placements(
    added, objects, owner, links, ref_links, changes, profile, counts
):
    """Match each recovered model, graphic and port to independent owner evidence."""
    ids = set()
    roots = set()
    expected = Counter()
    for row in changes:
        if row["rule"] != "stored_placement":
            continue
        uid, rep = row["uid"], row["representation"]
        if (
            uid not in added
            and uid in objects
            and objects[uid].tag == "PIDPipingConnector"
        ):
            if (
                profile != V2
                or rep not in added
                or rep in ids
                or objects[rep].tag != "PIDRepresentation"
                or uid in roots
            ):
                raise ValueError("invalid connector representation")
            ids.add(rep)
            roots.add(uid)
            expected["DrawingItems", rep, uid] += 1
            counts["restored_connector_representations"] += 1
            continue
        if (
            profile != V2
            or uid == rep
            or uid in ids
            or rep in ids
            or uid not in added
            or rep not in added
            or objects[uid].tag
            not in {
                "PIDNote",
                "PIDInstrument",
                "PIDInlineInstrument",
                "PIDControlSystemFunction",
                "PIDNozzle",
                "PIDMechanicalEquipment",
                "PIDProcessVessel",
            }
            or objects[rep].tag != "PIDRepresentation"
        ):
            raise ValueError("invalid recovered placement")
        ids.update((uid, rep))
        roots.add(uid)
        expected["DrawingItems", rep, uid] += 1
    actual = Counter()
    consumed = Counter()
    for key, n in links.items():
        kind, one, two, _, _ = key
        if kind == "EquipmentOcc_EquipmentOcc":
            continue
        if n != 1 or ref_links[key] != 1:
            raise ValueError("unexpected restored relationship")
        if kind == "DrawingItems":
            actual[kind, one, two] += n
        elif (
            kind == "DwgRepresentationComposition"
            and two in ids
            and objects[two].tag == "PIDRepresentation"
            and objects[one].tag == "PIDDrawing"
        ):
            actual["representation", two] += n
        elif (
            kind in ("PipingPortComposition", "SignalPortComposition")
            and two in roots
            and one in added
            and one not in ids
            and objects[one].tag == "PID" + kind.removesuffix("Composition")
        ):
            ids.add(one)
            counts["recovered_ports"] += 1
        elif (
            kind == "EquipmentComponentComposition"
            and one in roots
            and objects[one].tag == "PIDNozzle"
        ):
            pass
        else:
            raise ValueError("unexpected placement relationship")
        consumed[key] += n
    for kind, rep, uid in list(expected):
        expected["representation", rep] += 1
    if actual != expected or added != ids:
        raise ValueError("missing placement or composition")
    for uid in ids:
        item = objects[uid]
        if (
            uid not in owner
            or item.tag != owner[uid].tag
            or _fields(item) != _fields(owner[uid])
        ):
            raise ValueError("restored object differs from owner")
    return consumed


def _check_links(added, objects, owner, changes, profile):
    expected = Counter()
    children = set()
    for row in changes:
        if row["rule"] != "equipment_part_of":
            continue
        child, parent = row["child"], row["parent"]
        key = (
            "EquipmentOcc_EquipmentOcc",
            child,
            parent,
            f"E2E-{child}-{parent}",
            None,
        )
        if (
            profile != V2
            or child == parent
            or child in children
            or owner[key] != 1
            or any(
                uid not in objects or objects[uid].tag != "PIDMechanicalEquipment"
                for uid in (child, parent)
            )
        ):
            raise ValueError("unverified equipment membership")
        children.add(child)
        expected[key] += 1
    if expected != added:
        raise ValueError("unexpected added relationship")


_FIELD_SOURCES = {
    ("IObject", "Name"): (
        "T_PLANTITEM.ITEMTAG",
        {
            "PIDProcessVessel",
            "PIDInlineInstrument",
            "PIDInstrument",
            "PIDControlSystemFunction",
        },
    ),
    ("IObject", "Description"): ("T_PLANTITEM.NAME", {"PIDProcessVessel"}),
    ("ISpecifiedMatlItem", "LongMaterialDescription"): (
        "T_MODELITEM.DESCRIPTION",
        {"PIDProcessVessel"},
    ),
    ("IProcessVessel", "ProcessVessel_InternalDiameter"): (
        "T_VESSEL.DIAMETERINTERNAL",
        {"PIDProcessVessel"},
    ),
    ("INamedEquipment", "EquipSeqNo"): (
        "T_EQUIPMENT.TAGSEQUENCENO",
        {"PIDProcessEquipment"},
    ),
    ("IPipingSpecifiedItem", "PipingMaterialsClass"): (
        "T_PIPERUN.PIPINGMATERIALSCLASS",
        {"PIDPipingConnector"},
    ),
    ("INamedPipingConnector", "PipingConnectorSeqNo"): (
        "T_PIPERUN.TAGSEQUENCENO",
        {"PIDPipingConnector"},
    ),
}


def _engineering_fields(changes, old, new, owner, profile):
    seen = set()
    for row in changes:
        if row["rule"] != "engineering_field":
            continue
        uid, iface, field = row["uid"], row["interface"], row["field"]
        key = (uid, iface, field)
        source, classes = _FIELD_SOURCES.get((iface, field), (None, ()))
        if (
            profile != V2
            or key in seen
            or not source
            or row["source"] != source
            or any(
                uid not in items or items[uid].tag not in classes
                for items in (old, new, owner)
            )
            or old[uid].tag != owner[uid].tag
            or row["after"] == row["before"]
        ):
            raise ValueError("unverified engineering field")
        seen.add(key)
        before = old[uid].find(iface)
        current = new[uid].find(iface)
        ref = owner[uid].find(iface)
        if (
            current is None
            or ref is None
            or current.get(field) != row["after"]
            or ref.get(field) != row["after"]
            or (before.get(field) if before is not None else None)
            not in (row["before"], "" if row["before"] is None else row["before"])
        ):
            raise ValueError("field trace does not match the three documents")
        if field == "Name":
            names = (
                ("INamedEquipment", "EquipPrefix", "EquipSeqNo")
                if old[uid].tag == "PIDProcessVessel"
                else ("INamedInstrument", "MeasuredVariable", "InstrTagSequenceNo")
            )
            parts = old[uid].find(names[0])
            if (
                parts is None
                or not all(parts.get(name) for name in names[1:])
                or row["before"] != f"{parts.get(names[1])}-{parts.get(names[2])}"
            ):
                raise ValueError("only a composed tag may be replaced")
        elif not row["after"] or (
            not source.startswith("T_PIPERUN.") and row["before"] is not None
        ):
            raise ValueError("unexpected field overwrite")
        if before is None:
            if iface != "ISpecifiedMatlItem":
                raise ValueError("unexpected interface")
            before = ET.SubElement(old[uid], iface)
        if row["after"] is None:
            before.attrib.pop(field)
        else:
            before.set(field, row["after"])


def _file_id(uid):
    if not re.fullmatch("[0-9A-F]{32}", uid or ""):
        raise ValueError("invalid original file identity")
    return f"AAAD{uid[:8]}-{uid[8:12]}-{uid[12:16]}-{uid[16:]}"


def _check_meta(base, actual, profile, seen):
    """Recompute the three allowed substitutions before comparing the entire tree."""
    expected = copy.deepcopy(base)
    if profile == V2:
        file = expected.find("File/IObject")
        rels = [
            e
            for e in expected.findall("Rel")
            if e.find("IRel").get("DefUID") == "FileComposition"
        ]
        if file is None or len(rels) != 1:
            raise ValueError("missing or ambiguous FileComposition")
        rel = rels[0]
        target = rel.find("IRel")
        if target.get("UID1") != file.get("UID"):
            raise ValueError("broken file reference")
        for obj in (file, rel.find("IObject")):
            uid = _file_id(obj.get("UID"))
            if uid in seen:
                raise ValueError("reused synthetic file identity")
            seen.add(uid)
            obj.set("UID", uid)
        target.set("UID1", file.get("UID"))
    if ET.canonicalize(ET.tostring(expected)) != ET.canonicalize(ET.tostring(actual)):
        raise ValueError("meta changed beyond profile")


def _apply_name(previous, obj, owner, name):
    if (
        obj.tag
        not in ("PIDPipingComponent", "PIDPipingConnector", "PIDInlineInstrument")
        or owner is None
        or owner.tag != obj.tag
        or previous.find("IObject").get("Name") is not None
        or not isinstance(name, str)
        or not name.strip()
        or obj.find("IObject").get("Name") != name
        or owner.find("IObject").get("Name") != name
    ):
        raise ValueError("unverified name change")
    previous.find("IObject").set("Name", name)


# Exactly the empty interfaces that can be removed or added by each variant.
_MECHANICAL = "PIDMechanicalEquipment"
_HEAT = "PIDHeatTransferEquipment"
_PD = {"IPositiveDisplacementPump", "IPositiveDisplacementPumpOcc"}
_EQUIPMENT = {
    "Pump": (_MECHANICAL, _PD, set()),
    "Driver": (_MECHANICAL, {"IElectricMotor", "IElectricMotorOcc"}, set()),
    "Compressor": (
        _MECHANICAL,
        _PD | {"IEquipmentDriver", "IPumpOcc"},
        {
            "ICompressor",
            "ICompressorOcc",
            "IGasTransferMachine",
            "IGasTransferMachineOcc",
            "IPositiveDisplacementCompressor",
            "IPositiveDisplacementCompressorOcc",
            "IReciprocatingCompressor",
            "IReciprocatingCompressorOcc",
        },
    ),
    "Agitator": (_MECHANICAL, set(), {"IMixingEquipment", "IMixingEquipmentOcc"}),
    "Exchanger": (
        _HEAT,
        set(),
        {"IAirCooledExchanger", "IShellAndTubeHeatExchangerOcc"},
    ),
    "Boiler": (_HEAT, set(), {"IBoiler", "IBoilerOcc"}),
}


def _check_equipment(previous, obj, owner, variant):
    if variant not in _EQUIPMENT:
        raise ValueError("unknown equipment variant")
    cls, removed, added = _EQUIPMENT[variant]
    before, after = Counter(_fields(previous)), Counter(_fields(obj))
    if (
        owner is None
        or any(o.tag != cls for o in (previous, obj, owner))
        or before - after != Counter((k, ()) for k in removed)
        or after - before != Counter((k, ()) for k in added)
        or _fields(obj) != _fields(owner)
        or [e.tag for e in obj] != [e.tag for e in owner]
    ):
        raise ValueError("unverified equipment interface edit")
    return len(removed) + len(added)


def _index(folder):
    index = {}
    if not folder.is_dir() or folder.is_symlink():
        raise ValueError("not a regular input")
    paths = sorted(folder.rglob("*_Data.xml"))
    if set(folder.rglob("*_Meta.xml")) != {_pair(p)[1] for p in paths}:
        raise ValueError("missing or extra Meta")
    for p in paths:
        if any(
            f.is_symlink() or not f.resolve().is_relative_to(folder.resolve())
            for f in _pair(p)
        ):
            raise ValueError("linked input")
        uid = next(ET.iterparse(p, events=("start",)))[1].get("DocUID")
        if not uid or uid in index:
            raise ValueError("missing or duplicate drawing")
        index[uid] = p
    if not index:
        raise ValueError("no drawings")
    return index


def _parts(tree):
    objects = {}
    rels = Counter()
    for x in tree:
        uid = x.find("IObject").get("UID")
        if x.tag == "Rel":
            r = x.find("IRel")
            rels[
                (
                    r.get("DefUID"),
                    r.get("UID1"),
                    r.get("UID2"),
                    uid,
                    r.get("OrderValue"),
                )
            ] += 1
        elif uid in objects:
            raise ValueError("duplicate object")
        else:
            objects[uid] = x
    return objects, rels


def _fields(x):
    return sorted((e.tag, tuple(sorted(e.attrib.items()))) for e in x)


def _pair(p):
    return (p, p.with_name(p.name[:-9] + "_Meta.xml"))


def _owner_bytes(p):
    b = p.read_bytes()
    return (
        b.startswith(b"\xef\xbb\xbf")
        and not b[3:].startswith(b"\xef\xbb\xbf")
        and b.endswith(b"\r\n")
        and not b.endswith(b"\r\n\r\n")
        and not any(k in b.replace(b"\r\n", b"") for k in (b"\r", b"\n"))
    )


def _compare_doc(p, q, ref, counts, profile, seen):
    for peers in zip(_pair(p), _pair(q), _pair(ref)):
        if any(f.samefile(g) for i, f in enumerate(peers) for g in peers[:i]):
            raise ValueError("non-independent comparison")
    old = ob.xml_bytes(p.read_bytes())
    new = ob.xml_bytes(q.read_bytes())
    owner = ob.xml_bytes(ref.read_bytes())
    if old.attrib != new.attrib:
        raise ValueError("container changed")
    old_objects, old_links = _parts(old)
    out_objects, out_links = _parts(new)
    ref_objects, ref_links = _parts(owner)
    if not all(_owner_bytes(f) for f in _pair(q)):
        raise ValueError("candidate byte format")
    meta = [ob.xml_bytes(_pair(f)[1].read_bytes()) for f in (p, q, ref)]
    for data, companion in zip((old, new, owner), meta):
        ob.identity(data, companion)
    _check_meta(meta[0], meta[1], profile, seen)
    coverage = json.loads(q.with_name(q.name[:-9] + "_Coverage.json").read_text("utf8"))
    evidence = coverage["owner_candidate"]
    _check_profile(evidence, profile)
    edits = _v2_edits(evidence["changes"], profile)
    _engineering_fields(
        evidence["changes"], old_objects, out_objects, ref_objects, profile
    )
    added = out_objects.keys() - old_objects.keys()
    extra = out_links - old_links
    restored = _check_placements(
        added,
        out_objects,
        ref_objects,
        extra,
        ref_links,
        evidence["changes"],
        profile,
        counts,
    )
    memberships = extra - restored
    _check_links(memberships, out_objects, ref_links, evidence["changes"], profile)
    if coverage["relationships"].get("EquipmentOcc_EquipmentOcc", 0) != sum(
        memberships.values()
    ):
        raise ValueError("equipment membership count mismatch")
    pins = json.loads(
        Path(__file__).with_name("owner_profile_v1.json").read_text("utf8")
    )
    if any(evidence.get(key + "_sha256") != digest for key, digest in pins.items()):
        raise ValueError("unverified candidate inputs")
    rules = Counter(c["rule"] for c in evidence["changes"])
    allowed = {
        "constrained_fluid_system",
        "stored_placement",
        "engineering_field",
        "equipment_part_of",
        "no_oper_fluid_code",
        "note_target_not_pbs_item",
        "integral_mpa",
        "unresolved_extension",
        "mixed_source_unresolved",
    }
    if set(rules) - allowed - V2_RULES:
        raise ValueError("unknown candidate rule")
    traces = Counter()
    dropped = {}
    for entry in evidence["changes"]:
        kind = entry["rule"]
        if kind == "constrained_fluid_system":
            if profile != V2:
                raise ValueError("fluid constraint requires v2")
            uid = entry["uid"]
            base = old_objects[uid]
            name = base.find("IObject").get("Name")
            matches = [
                o
                for o in ref_objects.values()
                if o.tag == "PIDPipeline" and o.find("IObject").get("Name") == name
            ]
            attached = Counter(
                {
                    one: n
                    for (rel, one, two, _, _), n in out_links.items()
                    if rel == "PipingConnectors" and two == uid
                }
            )
            if (
                base.tag != "PIDPipeline"
                or not name
                or len(matches) != 1
                or not attached
                or attached != Counter(entry["connectors"])
                or base.find("IFluidSystem").get("FluidSystem") != entry["before"]
                or not entry["after"]
                or entry["after"] == entry["before"]
                or matches[0].find("IFluidSystem").get("FluidSystem") != entry["after"]
                or out_objects[uid].find("IFluidSystem").get("FluidSystem")
                != entry["after"]
                or not all(
                    type(entry[f]) is int and entry[f] > 0
                    for f in ("source_code", "parent_code")
                )
            ):
                raise ValueError("invalid fluid constraint")
            base.find("IFluidSystem").set("FluidSystem", entry["after"])
            continue
        if kind in V2_RULES or kind in (
            "equipment_part_of",
            "stored_placement",
            "engineering_field",
        ):
            continue
        if kind == "mixed_source_unresolved":
            if entry["uid"] not in out_objects:
                raise ValueError("mixed source object not retained")
            continue
        if kind == "note_target_not_pbs_item":
            traces[kind, entry["note"], entry["target"]] += 1
        elif kind == "no_oper_fluid_code":
            if entry["uid"] in dropped:
                raise ValueError("duplicate pipeline trace")
            dropped[entry["uid"]] = Counter(entry["connectors"])
        else:
            traces[kind, entry["uid"], entry["before"]] += 1

    def pipeline_sets(objects, links):
        return Counter(
            (one, objects[two].find("IObject").get("Name"), order)
            for (kind, one, two, uid, order), number in links.items()
            if kind == "PipingConnectors"
            for _ in range(number)
        )

    if pipeline_sets(out_objects, out_links) != pipeline_sets(ref_objects, ref_links):
        raise ValueError("owner pipeline attachment changed")
    counts.update(rules)
    removed = old_objects.keys() - out_objects.keys()
    if any(old_objects[x].tag != "PIDPipeline" for x in removed):
        raise ValueError("non-pipeline object disappeared")
    counts["removed_pipelines"] += len(removed)
    if set(removed) != {
        e["uid"] for e in evidence["changes"] if e["rule"] == "no_oper_fluid_code"
    }:
        raise ValueError("unaccounted pipeline omission")
    for (kind, one, two, uid, order), number in (old_links - out_links).items():
        if kind == "PipingConnectors" and two in removed and one in out_objects:
            dropped[two][one] -= number
            counts["removed_connectors"] += number
        elif (
            kind == "PBSItemNotes"
            and two in out_objects
            and out_objects[two].tag == "PIDBranchPoint"
            and one in out_objects
        ):
            traces["note_target_not_pbs_item", one, two] -= number
            counts["removed_notes"] += number
        else:
            raise ValueError("unexpected removed relation")

    def notes(rows):
        return Counter({k: n for k, n in rows.items() if k[0] == "PBSItemNotes"})

    if notes(out_links) != notes(ref_links):
        raise ValueError("owner notes not conserved")
    counts["kept_notes"] += sum(notes(out_links).values())
    counts["kept_connections"] += sum(
        n for k, n in out_links.items() if k[0] == "PipingConnectors"
    )
    for uid, obj in out_objects.items():
        if uid in added:
            continue
        previous = old_objects[uid]
        if obj.tag != previous.tag:
            raise ValueError("class changed")
        change = edits.pop(uid, None)
        if change:
            if change["rule"] == "equipment_interfaces":
                counts["empty_interface_changes"] += _check_equipment(
                    previous, obj, ref_objects.get(uid), change["variant"]
                )
                continue
            _apply_name(previous, obj, ref_objects.get(uid), change["after"])
            counts["restored_" + obj.tag] += 1
        if _fields(previous) == _fields(obj):
            continue
        if obj.tag == "PIDInlineInstrument":
            field = "ReliefPressure"
            before = previous.find("IPressureReliefItem")
            after = obj.find("IPressureReliefItem")
            v = after.get(field)
            if (
                not v
                or not v.endswith(" MPa")
                or v[:-4] + ".0 MPa" != before.get(field)
                or ref_objects[uid].find("IPressureReliefItem").get(field) != v
            ):
                raise ValueError("unexpected pressure edit")
            traces["integral_mpa", uid, before.get(field)] -= 1
            before.set(field, v)
            counts["normalized_pressure"] += 1
        elif obj.tag == "PIDPipeline":
            fluid = previous.find("IFluidSystem")
            traces["unresolved_extension", uid, fluid.attrib.pop("FluidSystem")] -= 1
            counts["omitted_fluid_system"] += 1
        if _fields(previous) != _fields(obj):
            raise ValueError("unexpected field change")
    if edits or any(traces.values()) or any(any(c.values()) for c in dropped.values()):
        raise ValueError("difference and coverage evidence disagree")
    counts["byte_checked_files"] += 2


def validate(reference, before, after, default=None, app=None, profile="spf-owner-v1"):
    seen = set()
    original, old, new = map(_index, (reference, before, after))
    if old.keys() != new.keys() or old.keys() != original.keys():
        raise ValueError("drawing sets differ")
    totals = Counter()
    baseline = _index(default) if default else None
    platform = _index(app) if app else None
    for peer in (baseline, platform):
        if peer and peer.keys() != old.keys():
            raise ValueError("incomplete peer")
    for uid in sorted(old):
        _compare_doc(old[uid], new[uid], original[uid], totals, profile, seen)
        for theirs, ours, key in [
            (baseline, old, "default_bytes"),
            (platform, new, "platform_bytes"),
        ]:
            if not theirs:
                continue
            for a, b in zip(_pair(theirs[uid]), _pair(ours[uid])):
                if a.samefile(b) or ob.digest(a) != ob.digest(b):
                    raise ValueError("peer output changed or not independent")
                totals[key] += 1
    if profile == V2:
        totals["synthetic_meta_ids"] = len(seen)
    result = {
        "profile": profile,
        "compared": len(old),
        "counts": dict(totals),
        "ready_for_external_submission": False,
    }
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for option in ("reference", "before", "after", "default", "app"):
        p.add_argument(
            "--" + option,
            required=option in ("reference", "before", "after"),
            type=Path,
        )
    p.add_argument("--profile", choices=PROFILES, default="spf-owner-v1")
    print(json.dumps(validate(**vars(p.parse_args())), indent=2))
