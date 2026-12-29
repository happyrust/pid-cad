"""Independent #272 expectations for the built-in gate in the #271 reuse regression."""
import json
from pathlib import Path
from xml.etree import ElementTree

from valve_inheritance import SIZE, unique_fields


FLAGS = {"absent": None, "false": False, "string": "true",
         "true": True, "missing": True, "cleared": True}
GRADES = {"before": "A", "edit": "B", "undo": "A", "redo": "B"}


def _status_pair(number):
    source = Path(__file__).resolve().parents[2] / "assets" / "pid-class-map.json"
    rows = json.loads(source.read_bytes())["variants"]
    row, = [r for r in rows if r["variant_id"] == "PIDPipingComponent#" + number]
    codes = row["codelist_values"]
    return tuple(codes["IPBSItem." + key] for key in ("ConstructionStatus", "ConstructionStatus2"))


NEW = _status_pair("11")
EXISTING = _status_pair("46")


def check_props(actual, case, phase, *, historical=False):
    expected = {"_sppid_class": "PIDPipingComponent", "_variant_id": "PIDPipingComponent#11",
                "管道等级": GRADES[phase]}
    if case != "missing":
        expected.update({SIZE: "50 mm", "__overrides": [SIZE]})
    if case == "cleared":
        expected.update({SIZE: "", "_nominal_diameter": "50 mm"})
    flag = FLAGS[case]
    if flag is not None:
        if historical and phase in ("edit", "redo") and isinstance(flag, bool):
            flag = str(flag).lower()
        expected["_source_reused"] = flag
    # Python equality alone treats true as equal to the number 1.
    if json.dumps(actual, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError("unexpected author property value, type or override")


def check_xml(raw, tag, case, phase, *, historical=False):
    root = ElementTree.fromstring(raw)
    valve, = list(root.iter("PIDPipingComponent"))
    identity, = valve.findall("IObject")
    status, = valve.findall("IPBSItem")
    section, = valve.findall("IPipeCrossSectionItem")
    if not tag or identity.get("Name") != tag:
        raise ValueError("unexpected component identity")
    reused = FLAGS[case] is True and not (historical and GRADES[phase] == "B")
    pair = status.get("ConstructionStatus"), status.get("ConstructionStatus2")
    if pair != (EXISTING if reused else NEW) or not all(pair):
        raise ValueError("unexpected publication status pair")
    size = {"missing": None, "cleared": ""}.get(case, "50 mm")
    if section.get("NominalDiameter") != size:
        raise ValueError("unexpected nominal diameter presence or value")


def read_ascii_gate(raw):
    """Read the single inline PID_AUTHOR record in these synthetic AC1032 DXFs."""
    lines = raw.decode("utf-8-sig").splitlines()
    pairs = [(int(code), value) for code, value in zip(lines[::2], lines[1::2], strict=True)]
    start, = [i for i, entry in enumerate(pairs) if entry == (1001, "PID_AUTHOR")]
    fields = []
    for group, value in pairs[start + 1:]:
        if group != 1000:
            break
        fields.append(value.split("=", 1))
    record = unique_fields(fields)
    if not record.get("tag") or record.get("type") != "VALVE":
        raise ValueError("expected a tagged gate")
    return record["tag"], json.loads(record["props"], object_pairs_hook=unique_fields)
