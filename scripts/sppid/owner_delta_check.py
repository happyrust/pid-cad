"""Validate the owner-only deltas without relaxing the independent comparator."""

import argparse
from collections import Counter
import json
from pathlib import Path
import xml.etree.ElementTree as ET
import owner_baseline as ob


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


def _compare_doc(p, q, ref, counts):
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
    if ET.canonicalize(from_file=_pair(p)[1]) != ET.canonicalize(from_file=_pair(q)[1]):
        raise ValueError("meta changed beyond encoding")
    if out_links - old_links or out_objects.keys() - old_objects.keys():
        raise ValueError("unexpected new relations or objects")
    coverage = json.loads(q.with_name(q.name[:-9] + "_Coverage.json").read_text("utf8"))
    evidence = coverage["owner_candidate"]
    if (
        evidence["profile"] != "spf-owner-v1"
        or evidence["ready_for_external_submission"] is not False
    ):
        raise ValueError("missing candidate trace")
    pins = json.loads(
        Path(__file__).with_name("owner_profile_v1.json").read_text("utf8")
    )
    if any(evidence.get(key + "_sha256") != digest for key, digest in pins.items()):
        raise ValueError("unverified candidate inputs")
    rules = Counter(c["rule"] for c in evidence["changes"])
    allowed = {
        "no_oper_fluid_code",
        "note_target_not_pbs_item",
        "integral_mpa",
        "unresolved_extension",
        "mixed_source_unresolved",
    }
    if set(rules) - allowed:
        raise ValueError("unknown candidate rule")
    traces = Counter()
    dropped = {}
    for entry in evidence["changes"]:
        kind = entry["rule"]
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
        previous = old_objects[uid]
        if obj.tag != previous.tag:
            raise ValueError("class changed")
        if _fields(previous) == _fields(obj):
            continue
        if obj.tag == "PIDInlineInstrument":
            field = "ReliefPressure"
            before = previous.find("IPressureReliefItem")
            after = obj.find("IPressureReliefItem")
            v = after.get(field)
            if (
                not v.endswith(" MPa")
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
    if any(traces.values()) or any(any(c.values()) for c in dropped.values()):
        raise ValueError("difference and coverage evidence disagree")
    counts["byte_checked_files"] += 2


def validate(reference, before, after, default=None, app=None):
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
        _compare_doc(old[uid], new[uid], original[uid], totals)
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
    result = {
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
    print(json.dumps(validate(**vars(p.parse_args())), indent=2))
