"""Reconcile independent catalog and backup observations of the four historical ports."""
import argparse
import json
from pathlib import Path
from xml.etree.ElementTree import ParseError
from zipfile import BadZipFile

from catalog import digest, inventory, library_bytes
from native import number, pair


ANGLE_PATH = "Piping/Valves/Angle/Angle Check Valve.sym"


def candidates(rows):
    # The issue does not identify which of several similarly named connectors was checked.
    def is_opc(row):
        if row["role_hint"] != "connector":
            return False
        entries = row["index"]
        if entries:
            return len(entries) == 1 and entries[0]["ItemType"] == "OPC"
        return any(part.casefold().endswith("opc's") for part in row["directory"].split("/"))

    return {"connector": [r for r in rows if is_opc(r)],
            "angle_check": [r for r in rows if r["path"] == ANGLE_PATH]}


def draft(report):
    samples = []
    for kind, choices in candidates(report["rows"]).items():
        sample = dict(sample=kind, path=None, sha256=None, evidence=None, ports=[],
                      alternatives=[dict(path=r["path"], sha256=r["sha256"]) for r in choices])
        if kind == "angle_check":
            sample.update(inlet_number=None, flow_evidence=None)
        samples.append(sample)
    return dict(archive_sha256=report["archive_sha256"], source=None,
                unit="mm", angle_unit="deg", samples=samples)


def reference(value):
    if not isinstance(value, str) or not value.strip() or value.strip().casefold() in ("unknown", "未知"):
        raise ValueError("missing evidence reference or port type")
    return value.strip().casefold()


def normalize(report, observation, source):
    if (observation["source"] != source or observation["archive_sha256"] != report["archive_sha256"]
            or observation["unit"] != "mm" or observation["angle_unit"] != "deg"):
        raise ValueError("source, archive or unit mismatch")
    choices = candidates(report["rows"])
    result = {}
    references = set()
    flow_ref = inlet = None
    samples = observation["samples"]
    if not isinstance(samples, list) or len(samples) != 2:
        raise ValueError("one connector and one angle check required")
    for item in samples:
        kind = item["sample"]
        if kind not in choices or kind in result:
            raise ValueError("unknown or duplicate sample")
        matches = [r for r in choices[kind] if r["path"] == item["path"]
                   and r["sha256"] == item["sha256"] and r["size"] > 0]
        if len(matches) != 1:
            raise ValueError("sample path or hash mismatch")
        references.add(reference(item["evidence"]))
        points = {}
        if not isinstance(item["ports"], list) or not item["ports"]:
            raise ValueError("missing port observations")
        for port in item["ports"]:
            index = port["number"]
            if type(index) is not int or index < 0 or index in points:
                raise ValueError("invalid or duplicate port number")
            points[index] = (reference(port["type"]), pair(port["relative_mm"]), number(port["angle_deg"]) % 360)
        if kind == "angle_check":
            if len({tuple(p[1]) for p in points.values()}) != len(points):
                raise ValueError("coincident valve ports")
            inlet = item.get("inlet_number")
            if source == "catalog" or inlet is not None or item.get("flow_evidence") is not None:
                if type(inlet) is not int or inlet not in points:
                    raise ValueError("invalid inlet number")
                if source == "catalog" or item.get("flow_evidence") is not None:
                    flow_ref = reference(item.get("flow_evidence"))
        result[kind] = (item["path"], points)
    if flow_ref is not None:
        if flow_ref in references:
            raise ValueError("independent flow observation required")
        references.add(flow_ref)
    if sum(len(pts) for _, pts in result.values()) != 4:
        raise ValueError("expected four historical points in total")
    return result, references, inlet


def compare(report, catalog, backup):
    if not report["summary"]["target_archive"]:
        raise ValueError("target archive required")
    first, refs, inlet = normalize(report, catalog, "catalog")
    second, other, backup_inlet = normalize(report, backup, "backup")
    if refs & other:
        raise ValueError("source observations must be independent")
    if first != second or (backup_inlet is not None and backup_inlet != inlet):
        raise ValueError("port evidence differs")
    return dict(archive_sha256=report["archive_sha256"], matched_samples=2,
                matched_ports=4, automatic_admissions=0)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--catalog", required=True, type=Path)
    parser.add_argument("--backup", required=True, type=Path)
    args = parser.parse_args()
    try:
        report = inventory(library_bytes(args.archive))
        if args.catalog.samefile(args.backup):
            raise ValueError("two independent files required")
        first, second = args.catalog.read_bytes(), args.backup.read_bytes()
        result = compare(report, json.loads(first), json.loads(second))
        print(json.dumps(dict(**result, catalog_sha256=digest(first), backup_sha256=digest(second))))
    except (OSError, ValueError, TypeError, KeyError, BadZipFile, ParseError, RuntimeError, OverflowError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
