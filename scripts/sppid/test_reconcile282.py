"""Synthetic counterexamples for #282 supplement. No engineering documents required."""

import pytest
import reconcile282 as rc


def example():
    return (
        {"F01": {"number": "PX-010", "kind": "process", "labels": ["XV-01", "ABC-2", "L-402"]}},
        {"R001": {"uid": "doc", "labels": ["L-402", "XV-01", "ABC-2"]}},
        [{"SP_ID": "doc", "DRAWINGNUMBER": "PX-010", "VERSION": None, "REVISION": None}],
    )


@pytest.mark.parametrize(
    "code, expected",
    [
        ("PX-010", "exact"),
        ("PX010", "separator"),
        ("PY-010", "number_conflict"),
        ("PX-01O", "number_conflict"),
        ("PX0100", "number_conflict"),
    ],
)
def test_number_evidence_cannot_confirm_release(code, expected):
    frames, refs, db = example()
    frames["F01"]["number"] = code
    out = rc.resolve(frames, refs, db, {"F01": "R001"})
    assert out["F01"]["basis"] == expected
    assert not out["F01"]["approved"]
    assert "revision_pending" in out["F01"]["flags"]


def test_duplicate_frames_and_missing_reference_remain_visible():
    frames, refs, db = example()
    frames["F02"] = dict(frames["F01"])
    frames["F03"] = dict(frames["F01"], kind="legend")
    frames["F04"] = dict(frames["F01"], number=None)
    out = rc.resolve(frames, refs, db, {})
    assert set(out) == set(frames)
    assert "shared" in out["F01"]["flags"] and "shared" in out["F02"]["flags"]
    assert out["F03"]["ref"] is None and "scope_pending" in out["F03"]["flags"]
    assert out["F04"]["ref"] is None


def test_collision_and_silent_renumbering():
    frames, refs, db = example()
    refs["R002"] = {"uid": "other", "labels": []}
    db.append(dict(db[0], SP_ID="other", DRAWINGNUMBER="PX010"))
    frames["F01"]["number"] = "PX-0-10"
    row = rc.resolve(frames, refs, db, {"F01": "R001"})["F01"]
    assert not row["ref"] and "ambiguous" in row["flags"]
    frames["F01"]["number"] = "PX010"
    row = rc.resolve(frames, refs, db, {"F01": "R001"})["F01"]
    assert row["ref"] == "R002" and "changed_candidate" in row["flags"]
    assert "content_pending" in row["flags"]
    with pytest.raises(ValueError):
        rc.resolve(frames, refs, db + [db[0]], {})


@pytest.mark.parametrize(
    "kind,model,owner,roles,expected",
    [
        ("46", "run", "r.BPT", ["PipingTapOrFitting"], "branch"),
        ("46", "run", "r.BPT", [], "owner_conflict"),
        ("46", "run", "other.BPT", ["PipingTapOrFitting"], "owner_conflict"),
        ("46", "run", "r.BPT", ["SignalTapOrFitting"], "owner_conflict"),
        ("46", "run", "r.BPT", ["PipingTapOrFitting", "PipingEnd1Conn"], "owner_conflict"),
        ("39", "z", "a", [], "paired_opc"),
        ("39", "z", "v", [], "owner_conflict"),
        ("39", "a", "a", [], "direct"),
        ("13", "a", "a", [], "direct"),
        ("13", "a", "b", [], "owner_conflict"),
    ],
)
def test_directional_owner(kind, model, owner, roles, expected):
    edges = [(name, owner, model) for name in roles]
    result = rc.owner_rule(
        kind,
        "r",
        model,
        owner,
        "PIDBranchPoint" if kind == "39" else "PIDPipingBranchPoint",
        edges,
        {"a": "z", "z": "a"},
        "PipeRun",
    )
    assert result == expected
    if kind == "46" and expected == "branch":
        assert (
            rc.owner_rule(
                kind, "r", model, owner, "PIDPipingBranchPoint", [(roles[0], model, owner)], {}, "PipeRun"
            )
            == "owner_conflict"
        )
    if kind == "39":
        assert (
            rc.owner_rule(kind, "r", model, owner, "PIDBranchPoint", [], {"a": "z", "z": "x"}, "PipeRun")
            == "owner_conflict"
        )


def test_title_similarity_is_not_number_evidence():
    frames, refs, db = example()
    frames["F01"]["number"] = ""
    assert rc.resolve(frames, refs, db, {})["F01"]["basis"] == "unmatched"


def test_incomplete_roster_is_rejected():
    frames, refs, db = example()
    with pytest.raises(ValueError):
        rc.resolve(frames, refs, [], {})
    with pytest.raises(ValueError):
        rc.resolve(frames, refs, [dict(db[0], SP_ID="foreign")], {})


def test_repeated_keys_and_unsafe_output_fail(tmp_path):
    p = tmp_path / "raw.json"
    p.write_text('{"a":1,"a":2}', encoding="utf8")
    with pytest.raises(ValueError):
        rc.qa.load(p)
    with pytest.raises(ValueError):
        rc.qa.disjoint([tmp_path, tmp_path / "run"])


def test_xml_table_rejects_duplicate_keys_bad_census_and_missing_columns():
    import io
    import zipfile

    def parse(rows, count=2):
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w") as z:
            z.writestr("sppid/t_opc_0.xml", ("<DATA>\n" + rows + "\n</DATA>\n").encode("utf-16"))
        with zipfile.ZipFile(buffer) as z:
            return rc.project(z, "opc", count)

    one = '<ROW XmlRowID=1 SP_ID="a" SP_pairedWithID="b"/>'
    two = '<ROW XmlRowID=2 SP_ID="b" SP_pairedWithID="a"/>'
    assert set(parse(one + "\n" + two)) == {"a", "b"}
    for rows in (
        one,
        one + "\n" + one,
        one + "\n" + two.replace('SP_ID="b"', 'SP_ID="a"'),
        one + "\n" + two.replace(' SP_pairedWithID="a"', ""),
        one + "\n" + two.replace("=2", "=3"),
    ):
        with pytest.raises(ValueError):
            parse(rows)


def test_unknown_or_unsafe_entries_fail(tmp_path):
    fake = tmp_path / "blob"
    fake.write_text("v1", encoding="utf-8")
    seal = rc.qa.sha(fake)
    fake.write_text("v2", encoding="utf-8")
    with pytest.raises(ValueError):
        rc.qa.check_input(fake, {seal}, set())


def test_independent_reverse_exceptions_keep_their_roles():
    assert rc.reverse_kind("13", "PipeRun", 250, "Symbol") == "pipe_aux"
    assert rc.reverse_kind("13", "SignalRun", 250, "Symbol") == "signal_aux"
    assert rc.reverse_kind("200", "PipeRun", 206, "Symbol") == "pipe_symbol"
    assert rc.reverse_kind("45", "AreaBreak", 132, "BoundedShape") == "area_break"
    assert rc.reverse_kind("13", "SignalRun", 206, "Symbol") == "unexpected"
    assert rc.reverse_kind("200", "PipeRun", 250, "Symbol") == "unexpected"


def test_markers_do_not_escape_missing_representation():
    data = {"links": {"rep": [12, "object", "rep"]}, "kinds": {"object": "PIDValve"}, "edges": {}}
    table = {"rep": {"SP_MODELITEMID": "object", "GRAPHICOID": "12", "REPRESENTATIONTYPE": "13"}}
    live = {12: [206]}
    attrs = {12: [("object", "rep", "Symbol")]}
    assert rc.audit_links(data, table, live, attrs, {}, {"object": "Valve"})["forward"] == {"direct": 1}
    for updated in [
        {},
        {12: [("fake", "rep", "Symbol")]},
        {12: [("object", "other", "Symbol")]},
        {12: [("object", "rep", "Symbol")] * 2},
    ]:
        result = rc.audit_links(data, table, live, updated, {}, {"object": "Valve"})
        assert "direct" not in result["forward"]
    bad = rc.audit_links(data, table, {}, attrs, {}, {"object": "Valve"})
    assert bad["forward"] == {"missing_graphic": 1}


def test_reversed_or_removed_edge_stays_unverified():
    table = {"rep": {"SP_MODELITEMID": "run", "GRAPHICOID": "12", "REPRESENTATIONTYPE": "46"}}
    args = (table, {12: [94]}, {12: [("run", "rep", "Symbol")]}, {}, {"run": "PipeRun"})
    data = {
        "links": {"rep": [12, "rep.BPT", "rep"]},
        "kinds": {"rep.BPT": "PIDPipingBranchPoint"},
        "edges": {("PipingTapOrFitting", "rep.BPT", "run"): "r"},
    }
    assert rc.audit_links(data, *args)["forward"] == {"branch": 1}
    for raw in [{}, {("PipingTapOrFitting", "run", "rep.BPT"): "r"}]:
        assert rc.audit_links(dict(data, edges=raw), *args)["forward"] == {"owner_conflict": 1}


def test_only_tagged_root_rows_are_in_scope():
    import struct

    def f(tag, body):
        return struct.pack("<HH", tag, len(body) + 4) + body

    row = bytes(20) + f(0, b"\0P&IDAttributes\0")
    element = f(0x8010, b"\1DrawingItemType\0Symbol\0")
    assert rc.drawing_role(row + element) == "Symbol"
    with pytest.raises(ValueError):
        rc.drawing_role(row + element + element)


def test_failure_on_wrong_document_and_changed_source():
    frames, refs, db = example()
    frames["F01"]["number"] = "QX010"
    row = rc.resolve(frames, refs, db, {"F01": "R001"})["F01"]
    assert row["ref"] is None and "number_conflict" in row["flags"]


def test_auxiliary_owner_is_diagnostic_only():
    view = {"links": {"r": [12, "v", "r"]}, "kinds": {"v": "PIDValve"}, "edges": {}}
    rows = {
        "r": {"SP_MODELITEMID": "v", "GRAPHICOID": "12", "REPRESENTATIONTYPE": "13"},
        "aux": {"SP_MODELITEMID": "run", "GRAPHICOID": "13", "REPRESENTATIONTYPE": "13"},
    }
    attrs = {12: [("v", "r", "Symbol")], 13: [("run", "aux", "Symbol")]}
    result = rc.audit_links(view, rows, {12: [206], 13: [250]}, attrs, {}, {"v": "Valve", "run": "PipeRun"})
    assert result["reverse"] == {"pipe_aux": 1}
    assert not result["approved"]
    attrs[13] = [("wrong", "aux", "Symbol")]
    assert rc.audit_links(view, rows, {12: [206], 13: [250]}, attrs, {}, {"v": "Valve", "run": "PipeRun"})[
        "reverse"
    ] == {"unexpected": 1}


@pytest.mark.parametrize("tamper", ["wrong_role", "wrong_type", "bad_zip", "blank", "deleted"])
def test_missing_or_changed_business_relationship_does_not_pass(tamper):
    data = {"links": {"r": [19, "v", "r"]}, "kinds": {"v": "PIDValve"}, "edges": {}}
    table = {"r": {"SP_MODELITEMID": "v", "GRAPHICOID": "19", "REPRESENTATIONTYPE": "13"}}
    live = {19: [206]}
    attrs = {19: [("v", "r", "Symbol")]}
    if tamper == "wrong_role":
        attrs[19] = [("v", "r", "AreaBreak")]
    if tamper == "wrong_type":
        live[19] = [77]
    if tamper == "bad_zip":
        table["r"]["SP_MODELITEMID"] = "other"
    if tamper == "blank":
        attrs[19] = [("", "r", "Symbol")]
    if tamper == "deleted":
        attrs.clear()
    result = rc.audit_links(data, table, live, attrs, {}, {"v": "Valve"})
    assert result["forward"].get("direct", 0) == 0


def test_absent_reverse_attribute_is_counted_even_without_a_published_link():
    view = {"links": {}, "kinds": {}, "edges": {}}
    rows = {
        "aux": {"SP_MODELITEMID": "run", "GRAPHICOID": "13", "REPRESENTATIONTYPE": "13"},
        "mark": {"SP_MODELITEMID": None, "GRAPHICOID": "41", "REPRESENTATIONTYPE": "12"},
    }
    for live in ({13: [250]}, {}):
        result = rc.audit_links(view, rows, live, {}, {}, {"run": "PipeRun"})
        assert result["reverse"] == {"missing_attribute": 1}
        assert result["notices"] == [["aux", 13, "missing_attribute"]]
        assert result["annotations"] == 1


def test_duplicated_or_displaced_reverse_rows_do_not_hide_a_missing_one():
    data = {"links": {}, "kinds": {}, "edges": {}}
    rows = {
        "a": {"SP_MODELITEMID": "run", "GRAPHICOID": "1", "REPRESENTATIONTYPE": "13"},
        "b": {"SP_MODELITEMID": "run", "GRAPHICOID": "2", "REPRESENTATIONTYPE": "13"},
    }
    attrs = {1: [("run", "a", "Symbol")], 2: [("run", "a", "Symbol")]}
    result = rc.audit_links(data, rows, {1: [250], 2: [250]}, attrs, {}, {"run": "PipeRun"})
    assert result["reverse"].get("unexpected") == 1
    assert result["reverse"].get("missing_attribute") == 1


def test_an_annotation_with_an_owner_must_not_be_silently_excluded():
    data = {"links": {}, "kinds": {}, "edges": {}}
    row = {"SP_MODELITEMID": "run", "GRAPHICOID": "1", "REPRESENTATIONTYPE": "12"}
    with pytest.raises(ValueError):
        rc.audit_links(data, {"r": row}, {}, {}, {}, {"run": "PipeRun"})


def test_reject_alternate_document_and_unrelated_opc():
    drawings = {"doc": {"SP_ID": "doc"}}
    paired = {"a": {"SP_PAIREDWITHID": "b"}, "b": {"SP_PAIREDWITHID": "a"}}
    reps = {
        "one": {
            "SP_DRAWINGID": "doc",
            "SP_MODELITEMID": "a",
            "REPRESENTATIONTYPE": "39",
            "GRAPHICOID": "1",
        },
        "two": {"SP_DRAWINGID": "0", "SP_MODELITEMID": "b", "REPRESENTATIONTYPE": "39", "GRAPHICOID": None},
    }
    tables = {
        "drawing": drawings,
        "opc": paired,
        "representation": reps,
        "modelitem": {k: {"ITEMTYPENAME": "OPC"} for k in paired},
    }
    assert rc.group_registry(tables) == {"doc": {"one": reps["one"]}}
    for k, changes in [
        ("one", {"SP_DRAWINGID": "wrong"}),
        ("two", {"SP_MODELITEMID": "a"}),
        ("two", {"SP_DRAWINGID": "doc"}),
    ]:
        with pytest.raises(ValueError):
            rc.group_registry(dict(tables, representation={**reps, k: dict(reps[k], **changes)}))
    with pytest.raises(ValueError):
        rc.group_registry(dict(tables, opc={"a": paired["a"], "b": {"SP_PAIREDWITHID": "b"}}))


def test_no_self_approved_receipt_or_overwrite(tmp_path, monkeypatch, capsys):
    paths = {name: tmp_path / name for name in ("sq1", "sq2", "sq3", "prior", "pins", "out")}
    for key in ("sq1", "sq2", "sq3", "prior"):
        paths[key].mkdir()
    rc.qa.save(paths["pins"], {"private": "original"})
    digest = rc.qa.sha(paths["pins"])
    args = [value for k, p in paths.items() for value in ("--" + k, str(p))] + ["--pins-sha", digest]

    def fake(prior, roots, pins):
        return {"approved": False, "blind_verified": False, "counts": {}, "forward": {}, "reverse": {}}

    monkeypatch.setattr(rc, "review", fake)
    assert rc.main(args) == 1
    prior = paths["out"].read_bytes()
    assert rc.main(args) == 2
    assert paths["out"].read_bytes() == prior
    paths["out"].unlink()
    paths["pins"].write_text('{"private":"changed"}', encoding="utf-8")
    assert rc.main(args) == 2 and not paths["out"].exists()
    assert "private" not in capsys.readouterr().err


def test_holdout_screen_is_source_only_and_never_certifies(tmp_path):
    from hashlib import sha256

    bundle = tmp_path / "fresh"
    bundle.mkdir()
    raw = b"AC1032" + b"unseen"
    (bundle / "new.dwg").write_bytes(raw)
    prior = [{"sha256": sha256(b"another").hexdigest()}]
    catalog = {"1": prior, "2": [], "3": []}
    lock = {
        "sheets": {"frame": {"dwg": "a" * 64, "dxf": "b" * 64}},
        "denied": ["c" * 64],
        "pilot": {"dwg": "d" * 64, "dxf": "e" * 64},
    }
    result = rc.screen_sources(bundle, catalog, lock)
    assert result["blind_verified"] is False and result["approved"] is False
    assert result["files"] == [{"rel": "new.dwg", "size": len(raw), "sha256": sha256(raw).hexdigest()}]
    assert result["overlap"] == []
    catalog["2"] = result["files"]
    assert rc.screen_sources(bundle, catalog, lock)["overlap"] == ["new.dwg"]


@pytest.mark.parametrize("case", ["duplicate", "reference", "other", "empty", "misleading", "empty_dir"])
def test_reject_mixed_or_ambiguous_holdout_inputs(tmp_path, case):
    if case != "empty_dir":
        (tmp_path / "one.dwg").write_bytes(b"AC1032xx")
    if case == "duplicate":
        (tmp_path / "two.dwg").write_bytes(b"AC1032xx")
    if case == "reference":
        (tmp_path / "answer.pid").write_bytes(b"secret")
    if case == "other":
        (tmp_path / "answer.pdf").write_bytes(b"secret")
    if case == "empty":
        (tmp_path / "two.dwg").touch()
    if case == "misleading":
        (tmp_path / "spoof.dwg").write_bytes(b"not DWG")
    with pytest.raises(ValueError):
        rc.screen_sources(tmp_path, {"1": [], "2": [], "3": []}, {"sheets": {}, "pilot": {}, "denied": []})


def test_known_split_and_exports_cannot_be_fresh_holdouts(tmp_path):
    from hashlib import sha256

    raw = b"AC1032sample"
    (tmp_path / "renamed.dwg").write_bytes(raw)
    known = sha256(raw).hexdigest()
    for where in ("parent", "dwg", "dxf", "denied", "pilot"):
        lock = {
            "sheets": {"a": {where: known}},
            "denied": [known] if where == "denied" else [],
            "pilot": {"dwg": known} if where == "pilot" else {},
        }
        assert rc.screen_sources(tmp_path, {"1": [], "2": [], "3": []}, lock)["overlap"] == ["renamed.dwg"]


def test_version_or_revision_change_may_not_be_hidden_by_a_matching_title():
    frames, refs, registry = example()
    frames["F01"]["labels"].append("PX-010")
    refs["R001"]["title"] = "sample"
    registry[0].update(NAME="sample", VERSION="new")
    with pytest.raises(ValueError, match="changed version"):
        rc.alias_map(
            frames, refs, {"drawing": {"doc": registry[0]}}, {}, {"R001": {"pdf_words": [], "labels": []}}
        )


def example_inventory():
    from hashlib import sha256

    def digest(k):
        return sha256(str(k).encode()).hexdigest()

    original = {
        key: [{"sha256": digest((key, i)), "size": 1} for i in range(count)]
        for key, count in [("1", 8), ("2", 475), ("3", 2)]
    }
    lock = {
        "pilot": {"dwg": original["1"][0]["sha256"], "dxf": original["1"][1]["sha256"]},
        "sheets": {
            str(i): {
                "dwg": digest(("dwg", i)),
                "dxf": digest(("dxf", i)),
                "parent": original["2"][i % 4]["sha256"],
            }
            for i in range(104)
        },
        "approved": False,
        "blind_verified": False,
        "contract": "issue282-1",
        "denied": [original["2"][4]["sha256"]],
        "reserved": [str(i) for i in range(104)],
    }
    lock["denied"] = sorted(
        row["sha256"] for key, offset in (("1", 2), ("2", 4)) for row in original[key][offset:]
    )
    lock["catalog"] = rc.qa.signature(original)
    return original, lock


def test_screen_cli_never_reads_answers(tmp_path, monkeypatch):
    prior = tmp_path / "prior"
    (prior / "frozen").mkdir(parents=True)
    fresh = tmp_path / "new"
    fresh.mkdir()
    (fresh / "test.dwg").write_bytes(b"AC1032xx")
    catalog, lock = example_inventory()
    pins = {}
    for key, value in (("frozen/inputs.json", catalog), ("frozen/lock.json", lock)):
        rc.qa.save(prior / key, value)
        pins[key] = rc.qa.sha(prior / key)
    index = tmp_path / "pins.json"
    rc.qa.save(index, pins)
    out = tmp_path / "result.json"
    args = [
        "--prior",
        str(prior),
        "--screen-dwg",
        str(fresh),
        "--pins",
        str(index),
        "--pins-sha",
        rc.qa.sha(index),
        "--out",
        str(out),
    ]
    monkeypatch.setattr(rc, "check_dossier", lambda *a: pytest.fail("prior answer report opened"))
    monkeypatch.setattr(rc, "read_registry", lambda *a: pytest.fail("backup opened"))
    assert rc.main(args) == 1
    assert rc.qa.load(out)["overlap"] == []
    assert not rc.qa.load(out)["blind_verified"]
    assert rc.main(args + ["--sq1", str(tmp_path)]) == 2


@pytest.mark.parametrize(
    "defect",
    [
        "empty",
        "missing_denied",
        "missing_parent",
        "missing_frame",
        "bad_pin",
        "wrong_stage",
        "missing_group",
        "duplicate",
    ],
)
def test_inventory_guard_cannot_ignore_incomplete_prior_inputs(defect):
    original, lock = example_inventory()
    rc.validate_inventory(original, lock)
    if defect == "empty":
        original["2"] = []
    elif defect == "missing_denied":
        lock["denied"] = []
    elif defect == "missing_parent":
        lock["sheets"]["2"]["parent"] = "0" * 64
    elif defect == "missing_frame":
        lock["reserved"].pop()
    elif defect == "bad_pin":
        original["3"][0]["sha256"] = "123"
    elif defect == "wrong_stage":
        lock["blind_verified"] = True
    elif defect == "missing_group":
        del original["1"]
    elif defect == "duplicate":
        lock["sheets"]["0"]["dxf"] = lock["sheets"]["1"]["dxf"]
    lock["catalog"] = rc.qa.signature(original)
    with pytest.raises(ValueError):
        rc.validate_inventory(original, lock)


def test_rejected_untyped_pins_are_not_a_python_traceback(tmp_path, capsys):
    index = tmp_path / "index"
    rc.qa.save(index, [])
    prior = tmp_path / "prior"
    prior.mkdir()
    args = [
        "--prior",
        str(prior),
        "--pins",
        str(index),
        "--pins-sha",
        rc.qa.sha(index),
        "--out",
        str(tmp_path / "report"),
    ]
    for key in ("sq1", "sq2", "sq3"):
        p = tmp_path / key
        p.mkdir()
        args.extend(["--" + key, str(p)])
    assert rc.main(args) == 2
    assert "invalid evidence" in capsys.readouterr().err
    assert not (tmp_path / "report").exists()


def test_label_change_keeps_the_candidate_and_records_a_version_warning():
    frames, refs, registry = example()
    refs["R001"].update(title="sample", revision="A")
    frames["F01"]["labels"].append("PX-010")
    frames["F01"]["revision"] = "B"
    registry[0].update(NAME="sample")
    item = rc.alias_map(
        frames, refs, {"drawing": {"doc": registry[0]}}, {}, {"R001": {"pdf_words": [], "labels": []}}
    )["F01"]
    assert item["ref"] == "R001" and item["revision_label"] == "different_revision"
    assert "different_revision" in item["flags"] and not item["approved"]
