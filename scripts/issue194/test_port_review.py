"""The four ports here are arbitrary normalized test values, never native definitions."""
from copy import deepcopy

import pytest

from catalog import inventory
from port_review import ANGLE_PATH, compare, draft
from test_catalog import archive


def observations():
    report = inventory(archive({ANGLE_PATH: "valve", "Piping/Piping OPC's/A.sym": "x",
                                "Instrumentation/Instrument OPC's/A.sym": "x"}))
    report["summary"]["target_archive"] = True
    a = draft(report)
    a["source"] = "catalog"
    for row in a["samples"]:
        row.update(row["alternatives"][0])
        row["evidence"] = "catalog-record"
        row["ports"] = [dict(number=i, type="fixture", angle_deg=i*90, relative_mm=[i, 1]) for i in (1, 2)]
    b = deepcopy(a)
    b["source"] = "backup"
    for row in b["samples"]:
        row["evidence"] = "backup-record"
    a["samples"][1].update(inlet_number=1, flow_evidence="flow-record")
    return report, a, b


def test_reconciles_only_normalized_observations_without_granting_admission():
    report, a, b = observations()
    b["samples"][0]["ports"].reverse()
    b["samples"][0]["ports"][0]["angle_deg"] -= 360
    result = compare(report, a, b)
    assert result["matched_ports"] == 4 and result["automatic_admissions"] == 0
    assert all(not row["connected"] for row in report["rows"])
    assert all(row["path"] is None and not row["ports"] for row in draft(report)["samples"])


@pytest.mark.parametrize("bad", ["old", "wrong-hash", "duplicate-source", "shared-ref", "duplicate-kind",
                                  "angle", "coordinate", "type", "number", "duplicate-port", "nonfinite",
                                  "unit", "name-collision", "no-flow", "bad-inlet", "missing-port"])
def test_refuses_unsupported_observations(bad):
    report, a, b = observations()
    opc, valve = b["samples"]
    port = opc["ports"][0]
    if bad == "old":
        report["summary"]["target_archive"] = False
    elif bad == "wrong-hash":
        valve["sha256"] = "wrong"
    elif bad == "duplicate-source":
        b["source"] = "catalog"
    elif bad == "shared-ref":
        valve["evidence"] = "catalog-record"
    elif bad == "duplicate-kind":
        valve["sample"] = "connector"
    elif bad == "angle":
        port["angle_deg"] += 1
    elif bad == "coordinate":
        port["relative_mm"][1] += 0.01
    elif bad == "type":
        port["type"] = "unknown"
    elif bad == "number":
        port["number"] = True
    elif bad == "duplicate-port":
        port["number"] = 2
    elif bad == "nonfinite":
        port["relative_mm"][0] = float("nan")
    elif bad == "unit":
        b["unit"] = "m"
    elif bad == "name-collision":
        opc.update(opc["alternatives"][1])
    elif bad == "no-flow":
        a["samples"][1]["flow_evidence"] = ""
    elif bad == "bad-inlet":
        a["samples"][1]["inlet_number"] = 3
    else:
        valve["ports"].pop()
    with pytest.raises(ValueError):
        compare(report, a, b)


def test_optional_backup_flow_requires_matching_inlet_and_independent_reference():
    report, a, b = observations()
    b["samples"][1].update(inlet_number=1, flow_evidence="backup-flow")
    a["samples"].reverse()
    assert compare(report, a, b)["matched_ports"] == 4


@pytest.mark.parametrize("problem", ["flow-reused", "backup-inlet", "backup-flow-ref", "coincident", "area-break"])
def test_reject_inconsistent_or_unrelated_port_evidence(problem):
    report, catalog, backup = observations()
    connector, valve = catalog["samples"]
    if problem == "flow-reused":
        connector["evidence"] = valve["flow_evidence"]
        catalog["samples"].reverse()
    elif problem == "backup-inlet":
        backup["samples"][1]["inlet_number"] = 2
    elif problem == "backup-flow-ref":
        backup["samples"][1].update(inlet_number=1, flow_evidence=valve["flow_evidence"])
    elif problem == "coincident":
        for source in (catalog, backup):
            ports = source["samples"][1]["ports"]
            ports[1]["relative_mm"] = list(ports[0]["relative_mm"])
    else:
        row, = (r for r in report["rows"] if r["path"] == connector["path"])
        row["index"] = [{"ItemType": "AreaBreak"}]
    with pytest.raises(ValueError):
        compare(report, catalog, backup)
