"""Synthetic project sources only. No external catalogue, backup or publisher."""

from copy import deepcopy
import json
from pathlib import Path
import sys
from xml.etree import ElementTree as ET

import pytest

import check_valve_profile as check
from catalog import EXPECTED_COUNT, digest
from engineering import ARCHIVE, STANDARD, VALVE_PROFILE, component_type, identity


@pytest.fixture
def project(tmp_path, monkeypatch):
    """Isolate binding from OLE decoding and project map/field checks."""
    symbols = tmp_path / "Symbols"
    resources = tmp_path / "SmartPlant Resources"
    resources.mkdir()
    for path in (tmp_path / "ItemTagFormat.xml", tmp_path / "ItemTagValidation.xml",
                 tmp_path / "ObjectAttrValidation.xml", resources / "SPPIDDataMap.xml"):
        path.write_text("<test/>", encoding="utf-8")
    monkeypatch.setattr(check, "check_fields", lambda *args: None)
    monkeypatch.setattr(check, "check_map", lambda *args: None)
    monkeypatch.setattr(check, "source_properties", json.loads)

    def synthetic_ports(n):
        return [dict(number=i + 1, oid=100 + i, at=[i, 0.5], angles=[0, 180],
                     native_type="1", capacity=1, direction="unknown") for i in range(n)]

    def decode(raw, sheets, count):
        assert sheets == {6} and json.loads(raw)["_ConnectPoints"] == count
        return [0, 0], synthetic_ports(count), 6

    monkeypatch.setattr(check, "connections", decode)
    index = ET.Element("Catalog")
    entries = []
    for family in VALVE_PROFILE["valves"]:
        for view in family["views"]:
            path = view["path"]
            native = family["component_type"]
            points = family["ports"]
            attrs = dict(ItemType="PipingComp", Class="6", Subclass="1", Type=str(native),
                         CatalogItem="\\" + path.replace("/", "\\"))
            ET.SubElement(index, "CICatalogItem", **attrs)
            props = {"_Item Type": "PipingComp", "PipingCompClass": 6, "PipingCompSubclass": 1,
                     "PipingCompType": native, "ConnectionType": view["connection_type"],
                     "_ConnectPoints": points}
            kind, evidence = component_type(path, props, attrs)
            raw = json.dumps(props).encode()
            target = symbols / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(raw)
            entries.append(dict(id=identity(STANDARD, path), path=path, index=attrs,
                                kind="PipingComp", role="element", type_code=kind, valve=evidence,
                                usage=1, sha256=digest(raw), source_ports=points, port_sheet=6,
                                error=None, marks=[{"sheet_ref": 6}], origin_mm=[0, 0],
                                view_sha256=digest(b'[{"sheet_ref":6}]'), ports=synthetic_ports(points)))
    ET.ElementTree(index).write(symbols / "CatalogIndex.xml", encoding="utf-8")
    types = ["VALVE"] + [f["kind"] for f in VALVE_PROFILE["valves"]]
    for i in range(EXPECTED_COUNT - len(entries)):
        path = f"Unrelated/{i}.sym"
        entries.append({"path": path, "id": identity(STANDARD, path)})
    return tmp_path, dict(schema="autopid.library.v1", standard_id=STANDARD,
                          archive=ARCHIVE, types=types, entries=entries)


def cli(monkeypatch, capsys, *args, ok):
    monkeypatch.setattr(sys, "argv", ["check_valve_profile.py", *map(str, args)])
    if ok:
        check.main()
    else:
        with pytest.raises(SystemExit) as err:
            check.main()
        assert err.value.code == 2
    captured = capsys.readouterr()
    output = captured.out + captured.err
    assert "Traceback" not in output and "PRIVATE" not in output
    assert all(str(arg) not in output for arg in args if isinstance(arg, Path))
    if ok:
        return json.loads(captured.out)
    assert not captured.out and captured.err
    return captured.err


def save(root, data):
    path = root / "PRIVATE.json"
    path.write_text(json.dumps(data), encoding="utf-8")
    return path


@pytest.mark.parametrize("index", range(6))
def test_replaced_bytes_with_unchanged_native_type_are_rejected(project, index):
    root, data = project
    target = root / "Symbols" / data["entries"][index]["path"]
    target.write_bytes(target.read_bytes() + b" ")
    assert check.check_reference(root)["references"] == 6
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


def test_only_six_sources_are_read_and_unplaced_is_not_approved(project):
    root, data = project
    data["entries"][2]["usage"] = 0
    data["entries"].reverse()
    before = deepcopy(data)
    report = check.check_reference(root, catalogue=data)
    assert data == before
    assert report["references"] == report["bound_references"] == 6
    assert report["unused_references"] == 1
    assert report["released"] is False
    assert not (root / "Symbols" / "Unrelated").exists()


@pytest.mark.parametrize("change", [
    {"id": "bad"}, {"role": "placeholder"}, {"kind": "Nozzle"}, {"type_code": "VALVE_BALL"},
    {"sha256": "bad"}, {"source_ports": 6.0}, {"error": "PRIVATE"}, {"port_sheet": 7},
    {"usage": True}, {"usage": -1}, {"usage": 2**64}, {"valve": None}, {"ports": []},
    {"ports": [{"number": 1}] * 6},
])
def test_wrong_or_missing_binding_fails(project, change):
    root, data = project
    data["entries"][0].update(change)
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


@pytest.mark.parametrize("change", ["archive", "standard", "schema", "parent", "family", "missing",
                                   "duplicate", "alias", "foreign_id", "bad_index", "bool_code",
                                   "bool_point", "wrong_end", "no_sources"])
def test_unrelated_rows_cannot_supply_valve_evidence(project, change):
    root, data = project
    rows = data["entries"]
    if change == "archive":
        data["archive"] = "other"
    elif change == "standard":
        data["standard_id"] = "other"
    elif change == "schema":
        data["schema"] = "old"
    elif change == "parent":
        data["types"].remove("VALVE")
    elif change == "family":
        data["types"].remove("VALVE_GATE")
    elif change == "missing":
        del rows[1]
    elif change == "duplicate":
        rows[-1] = deepcopy(rows[0])
    elif change == "alias":
        rows[-1]["path"] = rows[0]["path"].replace("/", "\\")
    elif change == "foreign_id":
        rows[-1]["id"] = rows[0]["id"]
    elif change == "bad_index":
        rows[1]["index"]["Type"] = "28"
    elif change == "bool_code":
        rows[0]["valve"]["component_subclass"] = True
    elif change == "bool_point":
        rows[1]["ports"][0]["number"] = True
    elif change == "wrong_end":
        rows[1]["valve"]["connection_type"] = 10001
    elif change == "no_sources":
        rows[:6] = deepcopy(rows[6:12])
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


def test_cli_distinguishes_project_preview_and_binding(project, monkeypatch, capsys):
    root, data = project
    cat = save(root, data)
    previous = root / "previous.json"
    previous.write_bytes(cat.read_bytes())
    a = cli(monkeypatch, capsys, "--project", root, ok=True)
    b = cli(monkeypatch, capsys, "--project", root, "--previous", previous, "--candidate", cat, ok=True)
    c = cli(monkeypatch, capsys, "--project", root, "--catalogue", cat, ok=True)
    assert a["bound_references"] == b["bound_references"] == 0
    assert b["review"] == []
    assert c["bound_references"] == 6 and c["unused_references"] == 0
    assert c["bound_points"] == 20 and "bound_points" not in b
    assert all(row["released"] is False for row in (a, b, c))
    assert data["entries"][0]["sha256"] not in json.dumps(c)
    cli(monkeypatch, capsys, "--project", root, "--catalogue", cat, "--candidate", cat, ok=False)


def test_private_paths_and_parser_errors_do_not_escape(project, monkeypatch, capsys):
    root, data = project
    path = save(root, data)
    path.write_text('{"entries": [], "entries": [], "PRIVATE": 42}', encoding="utf-8")
    cli(monkeypatch, capsys, "--project", root, "--catalogue", path, ok=False)
    path = save(root, data)
    (root / "Symbols" / data["entries"][0]["path"]).unlink()
    cli(monkeypatch, capsys, "--project", root, "--catalogue", path, ok=False)
    cli(monkeypatch, capsys, "--project", root / "PRIVATE", ok=False)


def test_duplicate_keys_do_not_pass_even_if_last_value_is_correct(project, monkeypatch, capsys):
    root, data = project
    path = save(root, data)
    original = path.read_text(encoding="utf-8")
    path.write_text('{"schema":"PRIVATE",' + original[1:], encoding="utf-8")
    cli(monkeypatch, capsys, "--project", root, "--catalogue", path, ok=False)


@pytest.mark.parametrize("origin", ["catalogue", "index"])
def test_case_only_alias_never_becomes_a_second_source(project, origin):
    root, data = project
    first = data["entries"][0]
    alias = first["path"].swapcase()
    if origin == "catalogue":
        data["entries"][-1] = dict(path=alias, id=identity(STANDARD, alias))
    else:
        path = root / "Symbols" / "CatalogIndex.xml"
        index = ET.parse(path)
        ET.SubElement(index.getroot(), "CICatalogItem", CatalogItem=alias)
        index.write(path, encoding="utf-8")
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


@pytest.mark.parametrize("change", [
    {"direction": "in"}, {"capacity": True}, {"angles": [360]},
    {"at": [0, float("inf")]}, {"at": [False, 0]}, {"at": [1]},
    {"number": 1.0}, {"native_type": 6},
])
def test_port_cannot_claim_more_than_the_loader_accepts(project, change):
    root, data = project
    data["entries"][0]["ports"][0].update(change)
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


@pytest.mark.parametrize("field", ["index", "valve", "type_code", "port_sheet", "source_ports"])
def test_missing_typed_declaration_is_not_inferred(project, field):
    root, data = project
    del data["entries"][0][field]
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


@pytest.mark.parametrize("part", ["catalogue", "parent", "source"])
def test_reparse_point_rejected_before_read(project, part, monkeypatch, capsys):
    from types import SimpleNamespace

    root, data = project
    catalogue = save(root, data)
    link = {"catalogue": catalogue, "parent": root / "Symbols",
            "source": root / "Symbols" / data["entries"][0]["path"]}[part]
    original = Path.lstat
    visited = []

    def lstat(path):
        info = original(path)
        if path != link:
            return info
        visited.append(path)
        return SimpleNamespace(st_mode=info.st_mode, st_file_attributes=check.stat.FILE_ATTRIBUTE_REPARSE_POINT)

    monkeypatch.setattr(Path, "lstat", lstat)
    monkeypatch.setattr(check, "source_properties", lambda _: pytest.fail("read linked source"))
    cli(monkeypatch, capsys, "--project", root, "--catalogue", catalogue, ok=False)
    assert visited == [link]


def test_unknown_flag_does_not_reveal_private_path(project, monkeypatch, capsys):
    root, data = project
    cli(monkeypatch, capsys, "--project", root, "--typo", save(root, data), ok=False)


def test_explicit_null_catalogue_is_not_a_project_only_success(project, monkeypatch, capsys):
    root, _ = project
    cli(monkeypatch, capsys, "--project", root, "--catalogue", save(root, None), ok=False)


@pytest.mark.parametrize("field,value", [
    ("at", [0.25, 0.5]), ("capacity", 2), ("angles", [180, 0]),
    ("native_type", "2"), ("oid", 101), ("oid", 100.0),
])
def test_valid_looking_port_changed_since_source(project, field, value):
    root, data = project
    data["entries"][0]["ports"][0][field] = value
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


@pytest.mark.parametrize("field,value", [
    ("origin_mm", [1, 0]), ("origin_mm", [False, 0]), ("marks", []),
    ("marks", [{"sheet_ref": 6.0}]),
])
def test_invalid_source_context_is_not_a_binding(project, field, value):
    root, data = project
    data["entries"][0][field] = value
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


def test_non_reviewed_entry_cannot_borrow_typed_evidence(project):
    root, data = project
    data["entries"][-1]["valve"] = deepcopy(data["entries"][0]["valve"])
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


def test_distinct_path_with_leading_space_stays_distinct(project):
    root, data = project
    path = data["entries"][0]["path"].replace("/Gate", "/ Gate")
    data["entries"][-1] = dict(path=path, id=identity(STANDARD, path))
    assert check.check_reference(root, catalogue=data)["bound_references"] == 6


def test_replaced_source_traced_by_view_before_decode(project, monkeypatch, capsys):
    root, data = project
    first = data["entries"][0]
    (root / "Symbols" / first["path"]).write_bytes(b"PRIVATE")
    monkeypatch.setattr(check, "source_properties", lambda _: pytest.fail("opened changed revision"))
    err = cli(monkeypatch, capsys, "--project", root, "--catalogue", save(root, data), ok=False)
    assert "VALVE_GATE view 1" in err and "source revision" in err
    assert first["sha256"] not in err and first["path"] not in err


@pytest.mark.parametrize("flag", ["--catalogue", "--project"])
def test_duplicate_source_arguments_are_ambiguous(project, monkeypatch, capsys, flag):
    root, data = project
    cli(monkeypatch, capsys, flag, root / "PRIVATE", "--project", root, "--catalogue",
        save(root, data), ok=False)


def test_decoder_failure_is_private(project, monkeypatch, capsys):
    root, data = project

    def fail(*args):
        raise OSError("PRIVATE")

    monkeypatch.setattr(check, "connections", fail)
    err = cli(monkeypatch, capsys, "--project", root, "--catalogue", save(root, data), ok=False)
    assert "VALVE_GATE view 1" in err and "points" in err


def test_catalogue_claims_cannot_override_decoder_page(project, monkeypatch):
    root, data = project
    monkeypatch.setattr(check, "connections", lambda *a: ([0, 0], data["entries"][0]["ports"], 70))
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


@pytest.mark.parametrize("field,value", [
    ("view_sha256", "0" * 64), ("view_sha256", None), ("marks", [{"sheet_ref": 6, "primitive": {}}]),
])
def test_reviewed_display_manifest_must_match_its_declared_digest(project, field, value):
    root, data = project
    data["entries"][1][field] = value
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


def test_non_ascii_view_digest_uses_generator_encoding_and_sorted_keys(project):
    root, data = project
    row = data["entries"][0]
    row["marks"] = [{"sheet_ref": 6, "label": "é"}]
    row["view_sha256"] = digest('[{"label":"é","sheet_ref":6}]'.encode("utf-8"))
    assert check.check_reference(root, catalogue=data)["bound_references"] == 6


def test_only_reviewed_gate_paths_can_claim_a_dedicated_gate_type(project):
    root, data = project
    data["entries"][-1]["type_code"] = "VALVE_GATE"
    with pytest.raises(ValueError):
        check.check_reference(root, catalogue=data)


def test_preview_and_binding_cannot_be_combined(project, monkeypatch, capsys):
    root, data = project
    cat = save(root, data)
    cli(monkeypatch, capsys, "--project", root, "--catalogue", cat,
        "--previous", cat, "--candidate", cat, ok=False)


def test_preview_reports_impact_by_ordinal_without_source_identifiers(project, monkeypatch, capsys):
    root, data = project
    before = root / "PRIVATE-old.json"
    before.write_text(json.dumps(data), encoding="utf-8")
    data["entries"][3]["usage"] = 0
    result = cli(monkeypatch, capsys, "--project", root, "--previous", before, "--candidate",
                 save(root, data), ok=True)
    assert result["review"] == [{"kind": "VALVE_GLOBE", "view": 2}]
    assert result["bound_references"] == 0 and result["released"] is False


@pytest.mark.parametrize("token", ["NaN", "Infinity", "-Infinity"])
def test_non_json_constants_are_not_catalogue_evidence(project, monkeypatch, capsys, token):
    root, data = project
    path = save(root, data)
    path.write_text('{"PRIVATE":' + token + ',' + json.dumps(data)[1:], encoding="utf-8")
    cli(monkeypatch, capsys, "--project", root, "--catalogue", path, ok=False)
