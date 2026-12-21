"""Offline review of generated PID/SmartPlant XML bundles for #184.

No reference drawings or tag schedules are inputs. 0 = local checks passed,
1 = engineering review required, 2 = invalid evidence. Never authorizes release.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.parsers import expat

import owner_baseline as ob
import xml_spec_check
from artifact_audit import pair
from precheck_and_receipt import check_unique_records
from verify_split_exports import SUFFIXES, read, require

EQUIPMENT = {
    "PIDProcessEquipment",
    "PIDMechanicalEquipment",
    "PIDProcessVessel",
    "PIDHeatTransferEquipment",
}
INSTRUMENTS = {"PIDControlSystemFunction", "PIDInstrument", "PIDInlineInstrument"}
BUSINESS = EQUIPMENT | INSTRUMENTS | {"PIDPipingComponent", "PIDPipeline"}


def field(element, interface, key):
    child = element.find(interface)
    return child.get(key, "").strip() if child is not None else ""


def inspect(root):
    """Count occurrences before grouping. Never merge objects by their printed name."""
    check_unique_records(root)
    objects = {field(e, "IObject", "UID"): e for e in root if e.tag != "Rel"}
    drawing = root.get("DocUID")
    require(
        drawing in objects
        and objects[drawing].tag == "PIDDrawing"
        and sum(o.tag == "PIDDrawing" for o in objects.values()) == 1,
        "drawing identity",
    )
    members = defaultdict(list)
    attached = set()
    reps = {uid for uid, obj in objects.items() if obj.tag == "PIDRepresentation"}
    graphic_owners = {}
    placed = set()
    for edge in root.findall("Rel/IRel"):
        a, b, k = (edge.get(f) for f in ("UID1", "UID2", "DefUID"))
        require(
            a in objects and b in objects and a != b,
            "foreign or self-referencing endpoint",
        )
        if k == "PipingConnectors":
            require(
                objects[a].tag == "PIDPipingConnector"
                and objects[b].tag == "PIDPipeline",
                "invalid line membership",
            )
            require(a not in attached, "run has more than one parent")
            members[b].append(a)
            attached.add(a)
        elif k == "DrawingItems":
            require(
                a in reps
                and b != drawing
                and b not in reps
                and a not in graphic_owners,
                "invalid model link",
            )
            graphic_owners[a] = b
        elif k == "DwgRepresentationComposition":
            require(a == drawing and b in reps, "invalid drawing link")
            placed.add(b)
    require(placed == reps == graphic_owners.keys(), "incomplete representation chain")
    drawn = set(graphic_owners.values())
    tagged = []
    keys = Counter()
    holds = Counter()
    warnings = Counter()
    for uid, obj in objects.items():
        cls = obj.tag
        if cls not in BUSINESS:
            continue
        tag = field(obj, "IObject", "Name")
        pressure = field(obj, "IPressureReliefItem", "ReliefPressure")
        if pressure and (
            cls != "PIDInlineInstrument" or not re.fullmatch(r"PSV-[0-9]+[A-Z]?", tag)
        ):
            holds["check_pressure_owner"] += 1
        if not tag:
            if cls in EQUIPMENT:
                holds["equipment_without_tag"] += 1
            elif cls == "PIDPipeline":
                holds["unnamed_pipeline"] += 1
            elif cls in INSTRUMENTS and field(
                obj, "INamedInstrument", "InstrTagSequenceNo"
            ):
                holds["instrument_sequence_without_tag"] += 1
            continue
        keys[cls, tag] += 1
        if cls != "PIDPipeline" and uid not in drawn:
            holds["unrepresented_tag"] += 1
        if cls in INSTRUMENTS:
            variable = field(obj, "INamedInstrument", "MeasuredVariable")
            sequence = field(obj, "INamedInstrument", "InstrTagSequenceNo")
            suffix = field(obj, "INamedInstrument", "InstrTagSuffix")
            if not variable or not sequence or tag != f"{variable}-{sequence}{suffix}":
                holds["tag_fields_inconsistent"] += 1
            if tag.upper().startswith("PSV"):
                if not pressure:
                    holds["missing_set_pressure"] += 1
                elif (
                    not re.fullmatch(r"[0-9]+(?:\.[0-9]+)? MPa", pressure)
                    or not math.isfinite(float(pressure.split()[0]))
                    or float(pressure.split()[0]) <= 0
                ):
                    holds["check_pressure_unit_or_value"] += 1
        if cls in EQUIPMENT:
            prefix = field(obj, "INamedEquipment", "EquipPrefix")
            seq = field(obj, "INamedEquipment", "EquipSeqNo")
            end = field(obj, "INamedEquipment", "EquipSuff")
            if not prefix or not seq or tag != f"{prefix}-{seq}{end}":
                holds["tag_fields_inconsistent"] += 1
        sizes = set()
        grades = set()
        if cls == "PIDPipeline":
            if not members[uid]:
                holds["unattached_pipeline"] += 1
            for run_uid in members[uid]:
                run = objects[run_uid]
                diameter = field(run, "IPipeCrossSectionItem", "NominalDiameter")
                grade = field(run, "IPipingSpecifiedItem", "PipingMaterialsClass")
                if diameter:
                    sizes.add(diameter)
                else:
                    warnings["run_without_diameter"] += 1
                if grade:
                    grades.add(grade)
                else:
                    warnings["run_without_grade"] += 1
            if len(sizes) > 1 or len(grades) > 1:
                warnings["mixed_line_attributes"] += 1
        direct = field(obj, "IPipeCrossSectionItem", "NominalDiameter")
        if cls in {"PIDInlineInstrument", "PIDPipingComponent"} and not direct:
            warnings["untagged_size"] += 1
        tagged.append(
            {
                "uid": uid,
                "kind": cls,
                "tag": tag,
                "pressure": pressure,
                "diameter": direct,
                "line_diameters": sorted(sizes),
                "line_grades": sorted(grades),
                "runs": sorted(members.get(uid, ())),
            }
        )
    if not tagged:
        holds["no_tagged_objects"] += 1
    dup = [n for n in keys.values() if n > 1]
    if dup:
        holds["duplicate_tag"] = len(dup)
    return {
        "doc_uid": drawing,
        "counts": dict(Counter(x["kind"] for x in tagged)),
        "tagged": tagged,
        "duplicates": len(dup),
        "duplicate_items": sum(dup),
        "lines_without_members": holds["unattached_pipeline"],
        "holds": dict(holds),
        "warnings": dict(warnings),
    }


def assess(results, expected):
    require(
        expected
        and len(set(expected)) == len(expected)
        and set(results) == set(expected),
        "incomplete sheet list",
    )
    require(
        len({rec["doc_uid"] for rec in results.values()}) == len(expected),
        "reused document UID",
    )
    held = sum(bool(rec["holds"]) for rec in results.values())

    def total(key):
        counts = Counter()
        for r in results.values():
            counts.update(r[key])
        return dict(sorted(counts.items()))

    return {
        "sheets": len(expected),
        "held": held,
        "eligible": len(expected) - held,
        "tag_count": sum(len(r["tagged"]) for r in results.values()),
        "counts": total("counts"),
        "holds": total("holds"),
        "warnings": total("warnings"),
        "external_acceptance": False,
    }


def check_receipt(summary, name):
    """Both recorded converter checks and the independent file checks must agree."""
    for field_name in ("strict_pairs_checked", "plots_checked"):
        value = summary.get(field_name)
        require(type(value) is int and value == 1, "invalid check count")
    require(
        summary.get("checks_by_sheet")
        == {name: {"strict_vendor": "passed", "plot": "passed"}},
        "missing or failed converter checks",
    )


def check_coverage(coverage):
    require(isinstance(coverage.get("skipped_items"), list), "invalid skip list")


def linked(path):
    return path.is_symlink() or (hasattr(path, "is_junction") and path.is_junction())


def verify_sheet(directory, name, probe, plant):
    """Re-read the exported PID and the XML, independently of conversion status."""
    folder = directory / "out"
    require(not linked(directory) and not linked(folder), "linked input")
    expected = {name + suffix for suffix in SUFFIXES}
    require(
        {p.name for p in folder.iterdir()} == expected, "unexpected bundle contents"
    )
    paths = [folder / f for f in sorted(expected)] + [directory / "summary.json"]
    require(
        all(
            x.is_file() and x.stat().st_nlink == 1 and not x.is_symlink() for x in paths
        ),
        "linked or missing artifact",
    )
    before = {x.name: pair.fingerprint(x) for x in paths}
    summary = read(directory / "summary.json")
    require(
        summary["files_sha256"] == {k: before[k] for k in expected},
        "stale output manifest",
    )
    check_receipt(summary, name)
    data = pair.data_xml(folder / (name + "_Data.xml"))
    require(
        data["header"]["DocName"] == name and data["header"]["Plant"] == plant,
        "wrong document or plant",
    )
    pair.check_meta(folder / (name + "_Meta.xml"), data, name)
    spec = xml_spec_check.load_spec()
    for role in ("Data", "Meta"):
        f = folder / (name + "_" + role + ".xml")
        require(
            not xml_spec_check.check_xml_bytes(
                f.name,
                role.lower(),
                f.read_bytes(),
                spec,
                strict=True,
                expected_plant=plant,
            ),
            "strict format failure",
        )
    coverage = read(folder / (name + "_Coverage.json"))
    require(
        (coverage["doc_uid"], coverage["drawing_name"], coverage["plant"])
        == (data["header"]["DocUID"], name, plant),
        "coverage identity mismatch",
    )
    check_coverage(coverage)
    pair.verify_counts(data, coverage, summary, folder / (name + ".pidplot.pdf"))
    binary = pair.binary_probe(folder / (name + ".pid"), data, probe, os.environ.copy())
    require(
        not binary["extra_model_links"]
        and binary["links"] == coverage["pid_verification"]["xml_rep_count"] > 0,
        "unverified model links",
    )
    d = ob.xml_bytes((folder / (name + "_Data.xml")).read_bytes())
    meta = ob.xml_bytes((folder / (name + "_Meta.xml")).read_bytes())
    ob.identity(d, meta)
    result = inspect(d)
    if coverage["skipped_items"]:
        result["holds"]["skipped_items"] = len(coverage["skipped_items"])
    if not (coverage.get("title_block", {}).get("revision") or "").strip():
        result["warnings"]["revision_not_confirmed"] = 1
    require(
        before == {x.name: pair.fingerprint(x) for x in paths},
        "artifact changed during inspection",
    )
    result.update(bindings=binary["links"], files=before)
    return result


def check_scope(expected):
    require(
        expected
        and all(
            isinstance(n, str)
            and n
            and n.strip() == n
            and not n.endswith(".")
            and not re.search(r'[<>:"/\\|?*\x00-\x1f]', n)
            for n in expected
        )
        and len({n.casefold() for n in expected}) == len(expected),
        "invalid drawing names",
    )


def audit(root, expected, probe, plant):
    require(root.is_dir() and not linked(root), "missing scope")
    check_scope(expected)
    require({p.name for p in root.iterdir()} == set(expected), "unexpected input set")
    probe_hash = pair.fingerprint(probe)
    sheets = {
        name: verify_sheet(root / name, name, probe, plant) for name in sorted(expected)
    }
    require(probe_hash == pair.fingerprint(probe), "changed PID reader")
    return {"summary": assess(sheets, expected), "sheets": sheets}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("root", "sheets", "probe", "out"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--plant", required=True)
    args = parser.parse_args(argv)
    try:
        require(
            not args.out.resolve().is_relative_to(args.root.resolve())
            and not args.out.exists(),
            "new external output required",
        )
        require(args.sheets.is_file() and not linked(args.sheets), "invalid scope file")
        scope_hash = pair.fingerprint(args.sheets)
        names = read(args.sheets)
        require(isinstance(names, list), "a list of sheet stems is required")
        report = audit(args.root, names, args.probe, args.plant)
        require(
            scope_hash == pair.fingerprint(args.sheets), "scope changed during review"
        )
        with args.out.open("x", encoding="utf8") as out:
            json.dump(report, out, ensure_ascii=False, indent=2, sort_keys=True)
        print(json.dumps(report["summary"], sort_keys=True))
        return int(bool(report["summary"]["held"]))
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        AttributeError,
        IndexError,
        OverflowError,
        ET.ParseError,
        expat.ExpatError,
        subprocess.SubprocessError,
    ) as error:
        print("Invalid forward evidence:", type(error).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
