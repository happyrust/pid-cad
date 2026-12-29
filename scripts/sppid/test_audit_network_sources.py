"""Control cases for the #264 / #285 local source comparison."""
from copy import deepcopy

import pytest

import compare_network_runs as compare
import review_network_ends as review
import verify_working_network as working


def connection(peer):
    return dict(side="right", line="P", port_number="2", opposite=peer,
                port_dn="1 in", pipe_dn="25 mm", check="equivalent")


@pytest.mark.parametrize("peer", [None, "", "  "])
@pytest.mark.parametrize("kind", ["connected", "reducer"])
def test_unknown_peer_cannot_be_approved_even_when_the_values_match(peer, kind):
    end = connection(peer)
    if kind == "reducer":
        end.update(check="port_conflict", pipe_dn="50 mm")
    rule = dict(end, kind=kind, basis="view", reason="checked", transition="detail")
    with pytest.raises(ValueError, match="identity"):
        review.side_result(end, rule)


def test_unchanged_missing_peer_still_needs_review():
    valve = dict(axis="horizontal", ports=[dict(connection(None), side="left", port_number="1"),
                                          connection("PIDNozzle")])
    record = dict(direct=valve, edited=deepcopy(valve), status="single_edit")
    run = dict(resources="same", loops={}, cases={"A00": dict(identity="test", flows={"ordinary": record})})
    assert compare.compare(run, run)["unresolved"] == [["A00", "ordinary"]]


def test_one_sheet_cannot_supply_a_shared_replay_for_three_different_labels():
    item = dict(stem="F02-S009", name="GLV1234A")
    command = dict(key="R001", fmt="dwg", mode="strict", stem=item["stem"], handle="A",
                   old=item["name"], new="GLV1235A")
    working.validate_record(command, item, "R001", "dwg", "strict", "A")
    with pytest.raises(ValueError):
        working.validate_record(command, dict(item, name="GLV1234B"), "R002", "dwg", "strict", "B")


def test_current_inventory_needs_both_formats_and_exact_sheet_membership():
    inventory = {f"F04-S{n:03}.{fmt}": f"{n * 2 + j:064x}"
                 for n in range(1, 93) for j, fmt in enumerate(("dwg", "dxf"))}
    inputs = {name[:-4]: dict(source="c" * 64, dwg=value, dxf=inventory[name[:-4] + ".dxf"])
              for name, value in inventory.items() if name.endswith(".dwg")}
    compare.check_inputs(inputs, inventory)
    for bad in [dict(inventory, **{"F04-S001.dwg": "f" * 64}),
                {k: v for k, v in inventory.items() if k != "F04-S005.dxf"},
                {k.replace("S092", "S099"): v for k, v in inventory.items()}]:
        with pytest.raises(ValueError):
            compare.check_inputs(inputs, bad)
    with pytest.raises(ValueError):
        compare.check_inputs(inputs, None)
    compare.check_inputs(dict(inputs, F01=inputs["F04-S001"]), None)


def example():
    item = dict(name="BV12345A", handle="2F", stem="F04-S039", dwg="d" * 64, dxf="e" * 64)
    row = dict(body=[31, 32, 33], text=[47], raw=[item["name"]], at=[2, 4], axis_deg=0,
               state="paired", variant="ball", symbol="ball.sym", adjacent_faces=[40, 41],
               opposed_faces=True, overlapping_text=[], alternatives=[])
    source = dict(handle=31, tag=item["name"], members=[31, 32, 33], labels=[47], hash=item["dwg"],
                  variant="ball", symbol="ball.sym", nominal="3 in", at=[2, 4], bounds=[1, 3, 3, 5],
                  ignored=False, known=True, family="ball-valve", **{"class": "PIDPipingComponent"})
    symbol = dict(entity_handle=31, member_handles=[31, 32, 33], tag_handles=[47], tag=item["name"],
                  layer="ball-valve", sppid_class="PIDPipingComponent", variant_id="ball", symbol_path="ball.sym",
                  at=[2, 4], bbox=[1, 3.5, 3, 4.5], nominal_diameter="3 in", ports=[[1, 4], [3, 4]],
                  known=True)
    source["bounds"] = symbol["bbox"]
    return item, dict(valve_review=[row], sources=[source], symbols=[symbol], frame={"title": "test"})


@pytest.mark.parametrize("damage", ["sheet", "label", "member", "symbol", "tag", "owner", "faces",
                                    "held", "overlap", "axis", "repeated", "number", "suffix"])
def test_source_join_rejects_substitutions(damage):
    import audit_network_sources as audit

    item, data = example()
    row, source, symbol = (data[k][0] for k in ("valve_review", "sources", "symbols"))
    audit.instance(data, item, "dwg")
    if damage == "sheet":
        source["hash"] = item["dxf"]
    elif damage == "label":
        row["text"] = [45]
    elif damage == "member":
        source["members"][-1] = 34
    elif damage == "symbol":
        symbol["entity_handle"] = 77
    elif damage == "tag":
        symbol["tag"] += "A"
    elif damage == "owner":
        data["sources"].append(dict(source, handle=78, tag="BV9999", labels=[], members=[32, 78]))
    elif damage == "faces":
        row["adjacent_faces"] = [31, 41]
    elif damage == "held":
        source["valve_hold"] = "unconfirmed"
    elif damage == "overlap":
        row["overlapping_text"] = [49]
    elif damage == "axis":
        row["axis_deg"] = None
    elif damage == "repeated":
        data["valve_review"].append(deepcopy(row))
    elif damage == "number":
        symbol["nominal_diameter"] = "2 in"
    elif damage == "suffix":
        row["raw"] = ["BV12345"]
    with pytest.raises(ValueError):
        audit.instance(data, item, "dwg")


def test_real_port_does_not_follow_a_flange_or_a_nearby_end():
    import audit_network_sources as audit

    body = [((-2, -1), (-2, 1)), ((2, -1), (2, 1)),
            ((-2, 1), (2, -1)), ((-2, -1), (2, 1))]
    faces = [((-2.5, -1), (-2.5, 1)), ((2.5, -1), (2.5, 1))]
    positions = {"left": [-2, 0], "right": [2, 0]}
    assert audit.locate_faces(positions, body, faces) == {"left": 0.5, "right": 0.5}
    with pytest.raises(ValueError):
        audit.locate_faces(dict(positions, right=[2.5, 0]), body, faces)
    with pytest.raises(ValueError):
        audit.locate_faces(dict(positions, right=[2.08064, 0]), body, faces)
    with pytest.raises(ValueError):
        audit.locate_faces(positions, body + [body[0]], faces)
    with pytest.raises(ValueError):
        audit.locate_faces(positions, body, faces[1:] * 2)
    assert audit.locate_faces(positions, body, []) == {}


def test_separate_work_items_for_same_sheet_and_first_modes():
    import phase1_network_audit as audit

    x = dict(token="R001", stem="F02-S009", flows=["ordinary"])
    y = dict(x, token="R002")
    a = dict(token="A00", stem="A00", flows=["ordinary", "reviewed"])
    assert audit.route_key(x, True) != audit.route_key(y, True)
    assert audit.route_key(x, False) == audit.route_key(y, False) == x["stem"]
    assert audit.route_key(a, True) == "A00"
    with pytest.raises(ValueError):
        audit.route_key(dict(x, token="../R001"), True)


def test_inventory_cannot_be_supplied_without_independent_digest(tmp_path):
    from argparse import Namespace
    path = tmp_path / "manifest.json"
    path.write_text('{"F01.dwg": "a"}')
    opts = Namespace(inventory=path, inventory_seal=compare.pair.fingerprint(path))
    assert compare.read_inventory(opts) == {"F01.dwg": "a"}
    path.write_text('{"F02.dwg": "b"}')
    with pytest.raises(ValueError):
        compare.read_inventory(opts)
    with pytest.raises(ValueError):
        compare.read_inventory(Namespace(inventory=path, inventory_seal=None))
    with pytest.raises(ValueError):
        compare.read_inventory(Namespace(inventory=None, inventory_seal="a" * 64))


def test_label_change_cannot_be_substituted_by_another_target():
    import phase1_network_audit as runner

    item = dict(name="GLV1234A", stem="F02-S009", token="R001", handle="9AF")
    receipt = dict(token="R001", handle="9AF", old="GLV1234A", new="GLV1235A")
    assert runner.check_target_edit(item, receipt) == ("GLV1234A", "GLV1235A")
    for fault in (dict(token="R002"), dict(old="GLV1234B"), dict(new="GLV1234A"),
                  dict(handle="9AE"), dict(new="BV1235A"), dict(new="")):
        with pytest.raises(ValueError):
            runner.check_target_edit(item, dict(receipt, **fault))


def test_source_join_distinguishes_missing_port_and_missing_peer():
    import audit_network_sources as audit

    item, data = example()
    source = audit.instance(data, item, "dwg")
    value = dict(axis="horizontal", model="Ball valve", diameter="3 in", ports=[connection(None)])
    sides = audit.join_sides(source, value)
    assert sides["left"]["state"] == "unrecorded"
    assert sides["right"]["state"] == "missing_peer"
    assert sides["right"]["historical_port"]["opposite"] is None
    for bad in (dict(model="Globe valve"), dict(axis="vertical"), dict(diameter="1 in"),
                dict(ports=value["ports"] * 2)):
        with pytest.raises(ValueError):
            audit.join_sides(source, dict(value, **bad))


def test_mismatched_strict_guard_counts_and_changed_identity_are_rejected():
    import audit_network_sources as audit

    h1 = dict(handle=10, members=[10], labels=[11], at=[1, 2])
    h2 = dict(handle=20, members=[20], labels=[21], at=[3, 4])
    group = {"class": "PIDInstrument", "tag": "PI1101A", "hits": [h1, h2]}
    expected = {("PIDInstrument", "PI1101A")}
    guard = dict(rejected=True, duplicates=2)
    audit.guard_groups([group], guard, expected)
    for bad in (dict(guard, duplicates=1), dict(guard, rejected=False)):
        with pytest.raises(ValueError):
            audit.guard_groups([group], bad, expected)
    for bad in (dict(group, hits=[h1, h1]), dict(group, tag="PI1101B"),
                dict(group, hits=[h1]), dict(group, hits=[h1, dict(h2, labels=[11])])):
        with pytest.raises(ValueError):
            audit.guard_groups([bad], guard, expected)


def test_seal_disallows_duplicate_keys_and_modified_inputs(tmp_path):
    import audit_network_sources as audit

    path = tmp_path / "one.json"
    path.write_text('{"A": 1}')
    digest = audit.pair.fingerprint(path)
    assert audit.sealed(path, digest) == {"A": 1}
    path.write_text('{"A": 1, "A": 1}')
    with pytest.raises(ValueError):
        audit.sealed(path, digest)
    with pytest.raises(audit.pair.AuditError):
        audit.sealed(path, audit.pair.fingerprint(path))


def test_current_trial_does_not_reuse_sheet_level_proof():
    sample = dict(token="R001", stem="F02-S009", handle="A", name="GLV1234A")
    good = dict(token="R001", old="GLV1234A", new="GLV1235A", handle="A", index=0)
    trial = dict(status="single_edit", edit=good, evidence_key="R001", saved="a" * 64,
                 cold=dict(saved="a" * 64, program="b" * 64, verified=True))
    compare.check_current_trial(sample, trial, "b" * 64)
    for bad in (dict(evidence_key="F02-S009"), dict(evidence_key="R002"), dict(cold=None),
                dict(cold=dict(trial["cold"], saved="d" * 64)), dict(edit=dict(good, handle="B")),
                dict(cold=dict(trial["cold"], verified=False)), dict(edit=dict(good, token="R003")),
                dict(cold=dict(trial["cold"], program="c" * 64))):
        with pytest.raises(ValueError):
            compare.check_current_trial(sample, dict(trial, **bad), "b" * 64)


def test_shared_trial_receipt_is_invalid_for_new_object_scope():
    import phase1_network_audit as audit

    sample = dict(token="R001", stem="F02-S009", handle="A", name="GLV1234A",
                  dwg="a" * 64, dxf="b" * 64)
    edit = dict(token="R001", handle="A", old="GLV1234A", new="GLV1235B", dwg="a" * 64, dxf="b" * 64)
    assert audit.pinned_edit(sample, edit) == ("GLV1234A", "GLV1235B")
    for bad in (dict(token="R002"), dict(dwg="c" * 64), dict(dxf="c" * 64), dict(handle="B")):
        with pytest.raises(ValueError):
            audit.pinned_edit(sample, dict(edit, **bad))


def test_new_scope_refuses_a_different_object_on_the_same_sheet():
    import recheck_network_sources as current

    item = dict(token="R001", name="GLV1234A", stem="F02-S009", handle="AB",
                dwg="a" * 64, dxf="b" * 64)
    row = dict(key="R001", stem="F02-S009", mode="strict", fmt="dwg", handle="AB",
               old="GLV1234A", new="GLV1235A", rc=1)
    assert current.edit_receipt(item, "R001", "dwg", row)["handle"] == "AB"
    for bad in (dict(key="R002"), dict(stem="F02-S014"), dict(mode="working"), dict(rc=0),
                dict(handle="AC"), dict(fmt="dxf"), dict(old="GLV1234B")):
        with pytest.raises(ValueError):
            current.edit_receipt(item, "R001", "dwg", dict(row, **bad))


def test_peer_drift_and_completeness_are_independent():
    import recheck_network_sources as current

    before = dict(model="Ball valve", axis="horizontal", diameter="1 in", ports=[connection(None)], issues=[])
    after = dict(before, ports=[connection("PIDNozzle")])
    assert current.side_deltas(before, after) == {"right": ["opposite"]}
    assert current.side_deltas(before, dict(before, ports=[])) == {"right": ["lost"]}
    assert current.side_deltas(after, dict(after, diameter="2 in")) == {
        "left": ["diameter"], "right": ["diameter"]}
    assert current.side_deltas(before, before) == {}
    with pytest.raises(ValueError):
        current.side_deltas(before, dict(before, axis="vertical", ports=[]))


def test_repeated_evidence_and_shared_or_changed_receipts_are_rejected(tmp_path):
    import recheck_network_sources as current

    first = tmp_path / "one"
    second = tmp_path / "two"
    first.mkdir()
    second.mkdir()
    for other, digest in ((first, "b" * 64), (second, "a" * 64)):
        with pytest.raises(ValueError):
            current.independent(first, other, "a" * 64, digest)
    current.independent(first, second, "a" * 64, "b" * 64)


def test_ambiguous_adjoining_face_is_not_an_external_port():
    import audit_network_sources as audit

    positions = {"left": [-2, 0], "right": [2, 0]}
    body = [((-2, -1), (-2, 1)), ((2, -1), (2, 1))]
    for wrong in (((2.5, 1), (2.5, 3)), ((2.4, -1), (2.6, 1)), ((2.5, 0), (2.5, 0))):
        with pytest.raises(ValueError):
            audit.locate_faces(positions, body, [((-2.5, -1), (-2.5, 1)), wrong])


def test_source_must_not_share_outer_stroke_with_another_symbol():
    import audit_network_sources as audit

    item, data = example()
    data["sources"].append(dict(data["sources"][0], handle=40, tag="BV12345B", labels=[48], members=[40]))
    with pytest.raises(ValueError):
        audit.instance(data, item, "dwg")


def test_new_round_must_reject_missing_peer_identity_and_replaced_program():
    import recheck_network_sources as current

    valve = dict(ports=[connection("PIDNozzle")])
    before = {"2": dict(uid="port1", owner_uid="A", owner_class="PIDNozzle")}
    after = {"2": dict(uid="port2", owner_uid="B", owner_class="PIDNozzle")}
    assert current.compare_owners(before, after, valve) == ["right"]
    assert current.compare_owners(before, before, valve) == []
    with pytest.raises(ValueError):
        current.compare_owners(before, {}, valve)
    with pytest.raises(ValueError):
        compare.check_current_trial(dict(token="R007"), dict(evidence_key="R007", status="ok"), "c" * 64)


def test_control_change_is_keyed_by_label_handle_even_when_tags_match():
    import audit_network_sources as source

    item, new = example()
    old = deepcopy(new)
    old["valve_review"][0]["body"] = [31]
    new["sources"].append(dict(new["sources"][0], labels=[48], members=[32, 33], handle=32))
    result = source.mapping_changes(old, new)
    assert len(result) == 1 and result[0]["handle"] == 47 and result[0]["hold"] is False
    new["sources"][-1]["labels"] = [47]
    with pytest.raises(ValueError):
        source.mapping_changes(old, new)


def test_dispute_requires_explicit_hold():
    import audit_network_sources as source

    _, old = example()
    new = deepcopy(old)
    new["valve_review"][0]["state"] = "disputed"
    with pytest.raises(ValueError):
        source.mapping_changes(old, new)
    new["sources"][0]["valve_hold"] = "review"
    assert source.mapping_changes(old, new)[0]["hold"] is True


def test_cannot_substitute_archived_working_copy_or_cross_first_modes():
    import recheck_network_sources as current

    item = dict(token="A00", name="BV1234A", handle="A", stem="A00")
    row = dict(key="A00+", stem="A00", mode="strict", fmt="dxf", handle="A",
               old="BV1234A", new="BV1234B", rc=0)
    assert current.edit_receipt(item, "A00+", "dxf", row)["token"] == "A00"
    for wrong in (dict(mode="working"), dict(key="A00"), dict(rc=1)):
        with pytest.raises(ValueError):
            current.edit_receipt(item, "A00+", "dxf", dict(row, **wrong))


def test_altered_capture_or_missing_round_cannot_pass():
    import recheck_network_sources as current

    with pytest.raises(ValueError):
        current.compare_rechecks({}, {}, {})
    with pytest.raises(ValueError):
        current.compare_rechecks(dict.fromkeys(current.FLOWS), {}, {})


def test_unverified_cold_receipt_cannot_override_a_blocked_route():
    trial = dict(status="blocked_duplicate", evidence_key="R002")
    compare.check_current_trial(dict(token="R002"), trial, "f" * 64)
    with pytest.raises(ValueError):
        compare.check_current_trial(dict(token="R002"), dict(trial, cold={"verified": True}), "f" * 64)


def test_missing_tag_is_a_failed_export_even_when_expected(tmp_path):
    import recheck_network_sources as current

    root = tmp_path / "direct"
    root.mkdir()
    (root / "command.log").write_text("convert error: F00: 符号图元 123 缺少阀门位号。\n", encoding="utf-8")
    compare.pair.dump(root / "summary.json", dict(files_failed=1, files_converted=0, pid_files_written=0,
                      pdf_files_plotted=0, files_sha256={}, errors=["F00: 符号图元 123 缺少阀门位号。"]))
    assert current.refusal(root, "direct", 1)["reason"] == "missing_valve_tag"
    assert current.refusal(root, "direct", 42)["reason"] == "unexpected_failure"
    (root / "out").mkdir()
    (root / "out/residual.xml").write_bytes(b"unexpected")
    with pytest.raises(ValueError):
        current.refusal(root, "direct", 1)


def test_unexplained_failure_never_counts_as_a_guard(tmp_path):
    import recheck_network_sources as current

    root = tmp_path / "cold"
    root.mkdir()
    (root / "command.log").write_text("Error: panic", encoding="utf-8")
    assert current.refusal(root, "cold", 1)["reason"] == "unexpected_failure"
    (root / "command.log").write_text("Error: 符号图元 123 缺少阀门位号。", encoding="utf-8")
    assert current.refusal(root, "cold", 1)["reason"] == "missing_valve_tag"
    with pytest.raises(ValueError):
        current.refusal(root, "cold", 0)


def test_no_current_export_cannot_reuse_either_history_or_a_cold_copy():
    import recheck_network_sources as current

    source = {"positions": {"left": [1, 0], "right": [2, 0]}}
    blocked = dict(reason="missing_valve_tag", status="refused")
    result = current.current_sides(source, blocked)
    assert set(result) == {"left", "right"}
    assert all(r["state"] == "not_exported" and r["current_port"] is None for r in result.values())


def test_inventory_only_reformats_the_pinned_tree(tmp_path):
    import recheck_network_sources as current

    symbols = tmp_path / "symbols"
    symbols.mkdir()
    seed = tmp_path / "seed.pid"
    seed.write_bytes(b"seed")
    entry = symbols / "a.sym"
    entry.write_bytes(b"sample")
    sig = compare.pair.fingerprint(seed)
    h = compare.pair.fingerprint(entry)

    def check(files):
        proof = dict(symbols=str(symbols), seed=str(seed), fingerprints=dict(files, **{"seed.pid": sig}))
        return current.resource_inventory(proof, seed, symbols, sig)

    assert check({"a.sym": h}) == {"paths": {"a.sym": h}}
    for entries in ({}, {"a.sym": h, "A.sym": h}, {"../a.sym": h}, {"a.sym": "a" * 64},
                    {"b.sym": h}, {"a.sym": h, "b.sym": h}, {"a.sym.": h}, {"x/../a.sym": h}):
        with pytest.raises(ValueError):
            check(entries)
    entry.write_bytes(b"replaced")
    with pytest.raises(ValueError):
        check({"a.sym": h})


def test_guard_result_keeps_id_separate_from_a_source_handle(tmp_path):
    import recheck_network_sources as current

    log = tmp_path / "command.log"
    log.write_text("Error: 符号图元 321：请指定唯一的项目符号库锁版依据，或提供已核实的清单和摘要。", encoding="utf8")
    assert current.refusal(tmp_path, "cold", 1)["reason"] == "missing_symbol_lock"
    log.write_text("Error: 符号图元 321 缺少阀门位号。", encoding="utf8")
    assert current.refusal(tmp_path, "cold", 1)["reported"] == ["321"]
    log.write_text("Error: 符号图元 321 缺少阀门位号。 panicked", encoding="utf8")
    assert current.refusal(tmp_path, "cold", 1)["reason"] == "unexpected_failure"


def paired_recheck():
    import recheck_network_sources as current

    sides = {"left": [-1, 0], "right": [1, 0]}
    obj = dict(positions=sides, axis="horizontal", source=dict(family="ball-valve", nominal="1 in"))
    item = dict(source=obj)
    joined = dict(instances={k.rstrip("+"): item for k in current.FLOWS})
    route = dict(value=dict(model="Ball valve", diameter="1 in", axis="horizontal", issues=[],
                            ports=[connection("PIDNozzle")]), peers={"2": {}}, bindings=1,
                 hashes={k: "a" * 64 for k in working.matrix.SUFFIXES})
    refusal = dict(status="refused", rc=1, reason="missing_valve_tag", reported=["321"])
    records = {}
    for f in current.FLOWS:
        observed = dict(direct=route if f in ("R004", "A00", "A00+") else refusal)
        if f not in current.working.BLOCKED:
            observed["cold"] = deepcopy(observed["direct"])
        records[f] = {fmt: deepcopy(observed) for fmt in working.FORMATS}
    return records, joined


def test_blocked_current_results_have_no_exported_sides():
    import recheck_network_sources as current

    records, joined = paired_recheck()
    result = current.compare_rechecks(records, deepcopy(records), joined)
    assert result["outcomes"] == dict(direct=12, cold=12, direct_refused=28, cold_refused=12)
    assert result["counts"] == dict(not_exported=14, unrecorded=3, with_peer=3)
    assert not result["engineering_approved"]
    assert not result["approved_reexports"]
    assert all(not s["current_port"] for s in result["current_sides"]["R007"].values())


@pytest.mark.parametrize("damage", ["cause", "flow", "format", "digest", "missing", "extra", "owner"])
def test_mixed_run_rejects_inconsistent_delivery(damage):
    import recheck_network_sources as current

    records, joined = paired_recheck()
    if damage == "cause":
        records["R007"]["dxf"]["direct"]["reason"] = "unknown"
    elif damage == "flow":
        del records["A00+"]
    elif damage == "format":
        del records["R008"]["dwg"]
    elif damage == "digest":
        records["R004"]["dxf"]["direct"]["hashes"]["_Data.xml"] = "c" * 64
    elif damage == "missing":
        del records["R007"]["dxf"]["cold"]
    elif damage == "extra":
        records["R001"]["dwg"]["cold"] = {}
    elif damage == "owner":
        records["A00"]["dwg"]["direct"]["peers"]["2"] = {"owner_uid": "another"}
    with pytest.raises(ValueError):
        current.compare_rechecks(records, deepcopy(records), joined)


def test_unknown_files_cannot_hide_a_partial_delivery(tmp_path):
    import recheck_network_sources as current

    (tmp_path / "command.log").write_text("Error: 符号图元 123 缺少阀门位号。", encoding="utf-8")
    (tmp_path / "other.pid").write_bytes(b"wrong place")
    with pytest.raises(ValueError):
        current.refusal(tmp_path, "cold", 1)


def test_mismatched_error_receipts_cannot_confirm_refusal(tmp_path):
    import recheck_network_sources as current

    (tmp_path / "command.log").write_text("convert error: F00: 符号图元 123 缺少阀门位号。", encoding="utf-8")
    compare.pair.dump(tmp_path / "summary.json", dict(files_failed=1, files_converted=0, pid_files_written=0,
                      pdf_files_plotted=0, files_sha256={}, errors=["F00: 符号图元 124 缺少阀门位号。"]))
    assert current.refusal(tmp_path, "direct", 1)["reason"] == "unexpected_failure"


def test_different_peer_uid_is_not_silently_equated_with_the_same_peer_class():
    import recheck_network_sources as current

    v = dict(ports=[connection("PIDNozzle")])
    a = {"2": dict(uid="A", owner_uid="X", owner_class="PIDNozzle")}
    b = {"2": dict(uid="B", owner_uid="Y", owner_class="PIDNozzle")}
    assert current.changed_peer_fields(a, b, v) == {"right": ["owner_uid", "uid"]}


def test_net_object_counts_do_not_cancel_different_classes():
    import recheck_network_sources as current

    left = dict(kinds={"s1": "PIDPipingPort", "s2": "PIDPipingPort", "s3": "PIDPipingConnector"})
    right = dict(kinds={"s1": "PIDPipingPort", "s2": "PIDPipingConnector", "s3": "PIDPipingConnector"})
    assert current.object_delta(left, right) == {"PIDPipingPort": -1, "PIDPipingConnector": 1}


def test_confirmed_missing_tag_cannot_identify_the_target_from_an_export_number():
    import audit_network_sources as source

    item, data = example()
    row = dict(data["valve_review"][0], state="missing", body=[7, 8], raw=[], text=[], adjacent_faces=[])
    data["valve_review"].append(row)
    data["sources"].append(dict(data["sources"][0], tag="", labels=[], handle=7,
                                members=[7, 8], valve_hold="missing"))
    missing = source.unlabeled(data, data["valve_review"][0])
    assert len(missing) == 1 and missing[0]["body"] == [7, 8]
    row["body"].append(31)
    with pytest.raises(ValueError):
        source.unlabeled(data, data["valve_review"][0])


def test_no_guard_exception_for_unconfirmed_or_partial_import():
    import recheck_network_sources as current

    observations, joined = paired_recheck()
    for fmt in working.FORMATS:
        observations["R008"][fmt]["direct"]["reason"] = "unexpected_failure"
    with pytest.raises(ValueError):
        current.compare_rechecks(observations, deepcopy(observations), joined)


def test_equal_program_hash_cannot_substitute_unverified_round_identity():
    import recheck_network_sources as current

    records, joined = paired_recheck()
    second = deepcopy(records)
    second["R007"]["dwg"]["direct"]["reported"] = ["another"]
    with pytest.raises(ValueError):
        current.compare_rechecks(records, second, joined)


def test_no_direct_or_cold_results_are_accepted_from_legacy_sheet_folders(tmp_path):
    item = dict(token="R001", stem="F02-S009", name="GLV1234A", handle="A", flows=["ordinary"],
                dwg="a" * 64, dxf="b" * 64)
    trial = dict(round=1, format="dwg", flow="ordinary", status="single_edit", evidence_key=item["stem"])
    with pytest.raises(ValueError, match="wrong object"):
        compare.summarize_routes(tmp_path, dict(identity=item, samples=[trial]), (item, "c" * 64))


def test_changed_members_require_independent_source_entities():
    from types import SimpleNamespace
    import audit_network_sources as source

    def obj(kind, text="BV12345A", layer="one", a=(1, 1), b=(-1, -1)):
        return SimpleNamespace(dxftype=lambda: kind, plain_text=lambda: text,
                               dxf=SimpleNamespace(layer=layer, start=a, end=b))

    entities = {10: obj("TEXT"), 11: obj("LINE"), 12: obj("LINE", b=(1, -1)),
                13: obj("LINE", a=(-1, 1)), 14: obj("LINE", a=(-1, 1), b=(1, -1))}
    before = dict(body=[11, 14], raw=["BV12345A"])
    after = dict(before, body=[11, 14, 12, 13])
    changes = [dict(handle=10, before=[before], after=[after])]
    assert source.original_changes(entities, changes, []) == 2
    for key, bad in ((10, obj("TEXT", text="BV12345B")), (12, obj("ARC")),
                     (13, obj("LINE", layer="other"))):
        with pytest.raises(ValueError):
            source.original_changes({**entities, key: bad}, changes, [])
    with pytest.raises(ValueError):
        source.original_changes(entities, changes * 2, [])
    with pytest.raises(ValueError):
        source.original_changes(entities, changes, [dict(body=[99])])


def test_overlap_with_a_duplicate_group_requires_matching_body_members():
    import audit_network_sources as source

    guard = {"A": dict(groups=[dict(hits=[dict(labels=[33], members=[41, 42])])])}
    change = dict(handle=33, after=[dict(body=[41, 42], raw=["BV1234"])])
    assert source.guard_overlap({"A": [change]}, guard) == dict(groups=1, labels=1)
    assert source.guard_overlap({"A": []}, guard) == dict(groups=0, labels=0)
    guard["A"]["groups"][0]["hits"][0]["members"] = [42, 43]
    with pytest.raises(ValueError):
        source.guard_overlap({"A": [change]}, guard)


def test_blocked_status_does_not_admit_reused_reopen_proof():
    item = dict(name="BV1234A", handle="2F", token="R008")
    with pytest.raises(ValueError):
        compare.check_current_trial(item, dict(status="blocked_duplicate", evidence_key="R008",
                                              saved="d" * 64), "e" * 64)


def test_object_reopen_rejects_mismatched_side_keys_and_zero_graphics():
    import recheck_network_sources as current

    records, joined = paired_recheck()
    for fmt in working.FORMATS:
        records["A00"][fmt]["cold"]["bindings"] = 0
    with pytest.raises(ValueError):
        current.compare_rechecks(records, deepcopy(records), joined)


def test_first_geometry_has_a_single_side_per_number():
    import recheck_network_sources as current

    a = connection("PIDNozzle")
    b = dict(a, side="left")
    with pytest.raises(ValueError):
        current.compare_owners({"2": {}}, {"2": {}}, dict(ports=[a, b]))


def test_both_new_strokes_can_be_on_their_own_layer_but_must_match_endpoints():
    from types import SimpleNamespace
    import audit_network_sources as source

    def entity(k, a, b, layer):
        return SimpleNamespace(dxftype=lambda: k, dxf=SimpleNamespace(layer=layer, start=a, end=b),
                               plain_text=lambda: "BV1234A")

    ents = {1: entity("TEXT", None, None, "text"),
            2: entity("LINE", (-1, -1), (1, 1), "body"),
            3: entity("LINE", (-1, 1), (1, -1), "body"),
            4: entity("LINE", (-1, -1), (-1, 1), "faces"),
            5: entity("LINE", (1, -1), (1, 1), "faces")}
    before = dict(raw=["BV1234A"], body=[2, 3])
    after = dict(before, body=[2, 3, 4, 5])
    change = dict(handle=1, before=[before], after=[after])
    assert source.original_changes(ents, [change], []) == 2
    ents[4].dxf.end = (-1, 1.5)
    with pytest.raises(ValueError):
        source.original_changes(ents, [change], [])
