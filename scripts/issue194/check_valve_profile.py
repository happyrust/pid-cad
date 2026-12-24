"""Read-only comparison of a project valve profile with its native references.

No drawings, database, executable modules, backup archives or publishing tools
are opened here. The caller supplies the already selected reference directory.
"""

import argparse
from collections import defaultdict
import json
from pathlib import Path
from xml.etree import ElementTree as ET

from catalog import norm
from engineering import STANDARD, changed_valve_entries, component_type
from observations import require
from properties import source_properties
from valve_profile import VALVE_PROFILE, check_fields, check_map


def check_reference(project, profile=VALVE_PROFILE):
    require(profile["standard"] == STANDARD, "wrong standard")
    check_fields(*(ET.parse(project / name).getroot() for name in
                   ("ItemTagFormat.xml", "ItemTagValidation.xml", "ObjectAttrValidation.xml")), profile)
    check_map(ET.parse(project / "SmartPlant Resources" / "SPPIDDataMap.xml").getroot(), profile)
    library = project / "Symbols"
    index = defaultdict(list)
    for row in ET.parse(library / "CatalogIndex.xml").iter("CICatalogItem"):
        index[norm(row.get("CatalogItem", ""))].append(row.attrib)
    checked = set()
    for family in profile["valves"]:
        for view in family["views"]:
            path = view["path"]
            require(path not in checked and len(index[path]) == 1, "ambiguous or absent source")
            kind, evidence = component_type(path, source_properties((library / path).read_bytes()), index[path][0])
            require(kind == family["kind"] and evidence is not None, "wrong valve type")
            checked.add(path)
    require(len(checked) == 6, "missing reviewed valve")
    return dict(references=len(checked), fields=len(profile["required"]) + len(profile["optional"]),
                required=len(profile["required"]), mappings=len(profile["valves"]), released=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--project", type=Path, required=True)
    parser.add_argument("--previous", type=Path, help="previous locked catalogue")
    parser.add_argument("--candidate", type=Path, help="proposed catalogue")
    args = parser.parse_args()
    if bool(args.previous) != bool(args.candidate):
        parser.error("supply both --previous and --candidate")
    result = check_reference(args.project)
    if args.previous:
        changed = changed_valve_entries(*(json.loads(p.read_text(encoding="utf-8-sig"))
                                         for p in (args.previous, args.candidate)))
        result["review"] = [dict(kind=family["kind"], view=i)
                            for family in VALVE_PROFILE["valves"]
                            for i, view in enumerate(family["views"], 1) if view["path"] in changed]
    print(json.dumps(result, sort_keys=True))
