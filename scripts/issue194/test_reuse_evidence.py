"""Synthetic oracles for the fixed editor and the separate pre-fix controls."""
from xml.etree import ElementTree as ET

import pytest

from reuse_evidence import EXISTING, FLAGS, GRADES, NEW, check_props, check_xml


def sample(case, phase):
    props = {"_variant_id": "PIDPipingComponent#11", "_sppid_class": "PIDPipingComponent",
             "管道等级": "A" if phase in ("before", "undo") else "B"}
    if case != "absent":
        props["_source_reused"] = {"string": "true", "false": False}.get(case, True)
    if case != "missing":
        props["公称直径"] = "" if case == "cleared" else "50 mm"
        props["__overrides"] = ["公称直径"]
    if case == "cleared":
        props["_nominal_diameter"] = "50 mm"
    root = ET.Element("PIDPipingComponent")
    ET.SubElement(root, "IObject", Name="G-A")
    pair = NEW if case in ("absent", "string", "false") else EXISTING
    ET.SubElement(root, "IPBSItem", ConstructionStatus=pair[0], ConstructionStatus2=pair[1])
    size = ET.SubElement(root, "IPipeCrossSectionItem")
    if case != "missing":
        size.set("NominalDiameter", props["公称直径"])
    return props, root


@pytest.mark.parametrize("case", FLAGS)
@pytest.mark.parametrize("phase", GRADES)
def test_fixed_state(case, phase):
    assert EXISTING[0] == "@ExistingConstruction" and NEW[0] == "@NewConstruction"
    assert EXISTING[1] and NEW[1] and EXISTING[1] != NEW[1]
    props, root = sample(case, phase)
    check_props(props, case, phase)
    check_xml(ET.tostring(root), "G-A", case, phase)


@pytest.mark.parametrize("phase", ["edit", "redo"])
def test_old_failure_must_fail_the_fixed_oracle(phase):
    props, root = sample("true", phase)
    props["_source_reused"] = "true"
    root.find("IPBSItem").attrib.update(ConstructionStatus=NEW[0], ConstructionStatus2=NEW[1])
    raw = ET.tostring(root)
    check_props(props, "true", phase, historical=True)
    check_xml(raw, "G-A", "true", phase, historical=True)
    with pytest.raises(ValueError):
        check_props(props, "true", phase)
    with pytest.raises(ValueError):
        check_xml(raw, "G-A", "true", phase)


@pytest.mark.parametrize("key,value", [("_source_reused", 1), ("_source_reused", None),
                                       ("__overrides", []), ("公称直径", "50 mm"),
                                       ("_nominal_diameter", ""), ("管道等级", "A")])
def test_corrupt_cleared_author(key, value):
    props, _ = sample("cleared", "redo")
    props[key] = value
    with pytest.raises(ValueError):
        check_props(props, "cleared", "redo")


@pytest.mark.parametrize("fault", ["pair", "tag", "missing", "refill", "duplicate", "new"])
def test_bad_publication(fault):
    _, root = sample("cleared", "undo")
    if fault == "pair":
        root.find("IPBSItem").set("ConstructionStatus2", NEW[1])
    if fault == "tag":
        root.find("IObject").set("Name", "G")
    if fault == "missing":
        root.find("IPipeCrossSectionItem").attrib.clear()
    if fault == "refill":
        root.find("IPipeCrossSectionItem").set("NominalDiameter", "50 mm")
    if fault == "duplicate":
        ET.SubElement(root, "IPBSItem")
    if fault == "new":
        root.find("IPBSItem").set("ConstructionStatus", NEW[0])
    with pytest.raises(ValueError):
        check_xml(ET.tostring(root), "G-A", "cleared", "undo")


@pytest.mark.parametrize("case", ["true", "cleared", "missing"])
@pytest.mark.parametrize("phase", GRADES)
def test_separate_dxf_expectations(case, phase):
    import json
    from reuse_evidence import read_ascii_gate

    props, _ = sample(case, phase)
    raw = ("1001\nPID_AUTHOR\n1000\ntype=VALVE\n1000\ntag=G-A\n1000\nprops="
           + json.dumps(props, ensure_ascii=False) + "\n0\nENDSEC\n").encode()
    tag, stored = read_ascii_gate(raw)
    assert tag == "G-A"
    check_props(stored, case, phase)
    with pytest.raises(ValueError):
        read_ascii_gate(raw + raw)
    with pytest.raises(ValueError):
        read_ascii_gate(raw.replace(b"tag=G-A", b"tag=G-A\n1000\ntag=G-B"))
