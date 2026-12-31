"""Check an authorised project and optionally bind its six reviewed valve sources.

Supply a frozen catalogue for source binding, or a catalogue pair for a change
preview. These offline diagnostics never grant placement or release approval.
"""

import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import stat
import sys
from xml.etree import ElementTree as ET

from catalog import EXPECTED_COUNT, MAX_MEMBER, digest, norm
from engineering import STANDARD, changed_valve_entries, component_type, connections, identity
from observations import ARCHIVE, require
from properties import source_properties
from valve_profile import VALVE_PROFILE, check_fields, check_map

CATALOGUE_LIMIT = 64 * 1024**2  # src/pid/engineering.rs


def _regular_file(path):
    # Check parents before opening the leaf. A linked Symbols directory may
    # otherwise point outside the explicitly authorised reference tree.
    path = path.absolute()
    for item in (*reversed(path.parents), path):
        info = item.lstat()
        require(not stat.S_ISLNK(info.st_mode) and
                not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                "linked input")
    require(stat.S_ISREG(info.st_mode), "expected a regular file")
    return path


def _catalogue_rows(catalogue, profile):
    require(isinstance(catalogue, dict) and catalogue.get("schema") == "autopid.library.v1" and
            catalogue.get("standard_id") == STANDARD and catalogue.get("archive") == ARCHIVE,
            "wrong catalogue version")
    kinds = catalogue.get("types")
    required = {"VALVE", *(family["kind"] for family in profile["valves"])}
    require(isinstance(kinds, list) and all(isinstance(k, str) for k in kinds)
            and required.issubset(kinds), "missing type dependency")
    entries = catalogue.get("entries")
    require(isinstance(entries, list) and len(entries) == EXPECTED_COUNT, "incomplete catalogue")
    paths = {v["path"] for f in profile["valves"] for v in f["views"]}
    folded = {path.casefold() for path in paths}
    ids = {identity(STANDARD, path) for path in paths}
    selected = {}
    for row in entries:
        require(isinstance(row, dict) and isinstance(row.get("path"), str), "missing catalogue path")
        path = row["path"]
        # Detect Windows aliases without folding the actual source identity.
        if norm(path).casefold() not in folded and row.get("id") not in ids:
            require(row.get("valve") is None and row.get("type_code") != "VALVE_GATE",
                    "valve evidence outside reviewed set")
            continue
        require(path in paths and path not in selected and row.get("id") == identity(STANDARD, path),
                "ambiguous valve identity")
        selected[path] = row
    require(selected.keys() == paths, "missing valve")
    return selected


def _finite(value):
    return type(value) in (int, float) and math.isfinite(value)


def _position(at):
    return isinstance(at, list) and len(at) == 2 and all(map(_finite, at))


def _valid_point(point, number):
    if not isinstance(point, dict):
        return False
    at, angles = point.get("at"), point.get("angles")
    return (type(point.get("number")) is int and point["number"] == number
            and point.get("direction") == "unknown" and isinstance(point.get("native_type"), str)
            and type(point.get("capacity")) is int and 0 <= point["capacity"] < 2**32
            and type(point.get("oid")) is int and _position(at)
            and isinstance(angles, list) and all(_finite(a) and 0 <= a < 360 for a in angles))


def _bind_type(row, props, kind, evidence):
    require(row.get("kind") == "PipingComp" and row.get("role") == "element" and
            row.get("type_code") == kind and component_type(row["path"], props, row.get("index"))
            == (kind, evidence), "inconsistent type or index")
    declared = row.get("valve")
    require(declared == evidence and all(type(v) is int for v in declared.values()),
            "inconsistent native class or end style")
    require(type(row.get("usage")) is int and 0 <= row["usage"] < 2**64, "invalid usage")


def _bind_points(row, raw, count):
    points = row.get("ports")
    require(type(row.get("source_ports")) is int and row["source_ports"] == count and
            row.get("error") is None and type(row.get("port_sheet")) is int and row["port_sheet"] == 6
            and isinstance(points, list) and len(points) == count and
            all(_valid_point(p, i) for i, p in enumerate(points, 1)), "unresolved point declaration")
    # Reuse the catalogue generator's sheet selection without inferring flow.
    marks = row.get("marks")
    require(isinstance(marks, list) and marks and
            all(isinstance(m, dict) and type(m.get("sheet_ref")) is int for m in marks),
            "missing display sheet")
    # native.decode_view hashes the displayed marks in canonical JSON order.
    display = json.dumps(marks, sort_keys=True, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    require(row.get("view_sha256") == digest(display.encode("utf-8")), "inconsistent display manifest")
    origin, decoded, page = connections(raw, {m["sheet_ref"] for m in marks}, count)
    require(page == row["port_sheet"] and _position(row.get("origin_mm"))
            and row["origin_mm"] == origin and points == decoded, "source points changed")


class _SourceError(ValueError):
    """Only a profile identifier and a fixed stage may cross the CLI boundary."""


def check_reference(project, profile=VALVE_PROFILE, *, catalogue=None):
    require(profile["standard"] == STANDARD, "wrong standard")
    rows = _catalogue_rows(catalogue, profile) if catalogue is not None else {}
    check_fields(*(ET.parse(_regular_file(project / name)).getroot() for name in
                   ("ItemTagFormat.xml", "ItemTagValidation.xml", "ObjectAttrValidation.xml")), profile)
    check_map(ET.parse(_regular_file(project / "SmartPlant Resources" / "SPPIDDataMap.xml")).getroot(), profile)
    library = project / "Symbols"
    index = defaultdict(list)
    for row in ET.parse(_regular_file(library / "CatalogIndex.xml")).iter("CICatalogItem"):
        index[norm(row.get("CatalogItem", "")).casefold()].append(row.attrib)
    checked = set()
    for family in profile["valves"]:
        for number, view in enumerate(family["views"], 1):
            path = view["path"]
            stage = "index"
            try:
                matches = index[path.casefold()]
                require(path not in checked and len(matches) == 1, "ambiguous or absent source")
                stage = "source"
                with _regular_file(library / path).open("rb") as stream:
                    raw = stream.read(MAX_MEMBER + 1)
                require(0 < len(raw) <= MAX_MEMBER, "invalid source size")
                if rows:
                    stage = "source revision"
                    require(rows[path].get("sha256") == digest(raw), "different source bytes")
                stage = "native type"
                props = source_properties(raw)
                kind, evidence = component_type(path, props, matches[0])
                require(kind == family["kind"] and evidence is not None, "wrong valve type")
                if rows:
                    stage = "catalogue declaration"
                    _bind_type(rows[path], props, kind, evidence)
                    stage = "points"
                    _bind_points(rows[path], raw, family["ports"])
            except Exception as exc:
                raise _SourceError(f"{family['kind']} view {number} ({stage})") from exc
            checked.add(path)
    require(len(checked) == 6, "missing reviewed valve")
    report = dict(references=len(checked), fields=len(profile["required"]) + len(profile["optional"]),
                  required=len(profile["required"]), mappings=len(profile["valves"]),
                  bound_references=len(rows), released=False)
    if rows:
        report["bound_points"] = sum(len(row["ports"]) for row in rows.values())
        report["unused_references"] = sum(row["usage"] == 0 for row in rows.values())
    return report


def _read_catalogue(path):
    def unique(pairs):
        result = dict(pairs)
        require(len(pairs) == len(result), "duplicate key")
        return result

    def invalid_constant(_):
        raise ValueError("non-JSON constant")

    with _regular_file(path).open("rb") as stream:
        raw = stream.read(CATALOGUE_LIMIT + 1)
    require(len(raw) <= CATALOGUE_LIMIT, "oversize catalogue")
    value = json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique, parse_constant=invalid_constant)
    require(isinstance(value, dict), "expected a catalogue")
    return value


class _SinglePath(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest) is not None:
            parser.error("duplicate input")
        setattr(namespace, self.dest, values)


class _Parser(argparse.ArgumentParser):
    def error(self, message):
        # argparse includes unknown arguments verbatim, including private paths.
        self.print_usage(file=sys.stderr)
        self.exit(2, "Supply --project alone, with --catalogue, or with --previous and --candidate.\n")


def main():
    parser = _Parser(prog="check_valve_profile.py", description=__doc__, allow_abbrev=False)
    parser.add_argument("--project", type=Path, action=_SinglePath, required=True)
    parser.add_argument("--catalogue", type=Path, action=_SinglePath,
                        help="bind the six originals to this frozen catalogue")
    parser.add_argument("--previous", type=Path, action=_SinglePath, help="previous locked catalogue for preview only")
    parser.add_argument("--candidate", type=Path, action=_SinglePath, help="proposed catalogue for preview only")
    args = parser.parse_args()
    if bool(args.previous) != bool(args.candidate) or (args.catalogue and args.previous):
        parser.error("incompatible inputs")
    try:
        catalogue = _read_catalogue(args.catalogue) if args.catalogue else None
        result = check_reference(args.project, catalogue=catalogue)
        if args.previous:
            changed = changed_valve_entries(_read_catalogue(args.previous), _read_catalogue(args.candidate))
            result["review"] = [dict(kind=family["kind"], view=i)
                                for family in VALVE_PROFILE["valves"]
                                for i, view in enumerate(family["views"], 1) if view["path"] in changed]
    except _SourceError as exc:
        parser.exit(2, f"Valve evidence not verified for {exc}.\n")
    except Exception:
        # OLE and XML decoders may include sensitive paths and values in errors.
        parser.exit(2, "Valve evidence not verified. Check project, catalogue and sources locally.\n")
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
