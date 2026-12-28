"""Negative controls for the pilot PID-only reader and cross-file reconciliation."""

import struct

import pytest
from first_sheet_pid import compare_inventory, decode_text, group_text, verify_owner


def test_first_sheet_label_cannot_use_a_foreign_host_or_wrong_row():
    labels = [(18, 2, 100, 5)]
    attrs = {2: {"row": 100, "role": "Symbol"}}
    texts = {5: {"parent": 18, "value": "A"}}
    assert verify_owner(labels, attrs, texts) == {5: 2}
    for broken in [[(18, 3, 100, 5)], [(18, 2, 200, 5)], [(19, 2, 100, 5)], labels * 2, []]:
        with pytest.raises(ValueError):
            verify_owner(broken, attrs, texts)
    with pytest.raises(ValueError):
        verify_owner(labels, {2: {"row": 100, "role": "Connector"}}, texts)


def test_text_decoding_checks_parent_length_and_utf16():
    raw = bytearray(64)
    struct.pack_into("<I", raw, 4, 18)
    struct.pack_into("<HHH", raw, 18, 1, 1, 2)
    raw[24:28] = "AB".encode("utf-16le")
    struct.pack_into("<4d", raw, 28, 1.0, 2.0, 1.0, 0.0)
    raw[-1] = 5
    decoded = decode_text(raw)
    assert decoded["parent"] == 18 and decoded["value"] == "AB"
    with pytest.raises(ValueError):
        decode_text(raw[:-2])


def test_file_first_rejects_document_and_model_substitution():
    frozen = dict(
        document="DOC",
        plant="OFF",
        bindings={2: dict(rep="R", model="M", tag="BV1234A", kind="PipingComp")},
    )
    good = dict(document="DOC", plant="OFF", bindings=frozen["bindings"])
    compare_inventory(frozen, good)
    for field in ("model", "rep", "kind", "tag"):
        changed = {2: {**good["bindings"][2], field: "other"}}
        with pytest.raises(ValueError):
            compare_inventory(frozen, {**good, "bindings": changed})
    for bad in (dict(document="WRONG"), dict(plant="other"), dict(bindings={})):
        with pytest.raises(ValueError):
            compare_inventory(frozen, {**good, **bad})


def test_split_rows_must_come_from_one_owner():
    assert group_text(["PT", "123A"], ["PT", "123A"]) == "rows"
    assert group_text(["PT", "123A"], ["PT-123A"]) == "combined"
    assert group_text(["PT", "123A"], ["123A"]) == "incomplete"
    assert group_text(["PT", "123A"], ["PT", "123B"]) == "incomplete"
    assert group_text(["PT", "123A"], ["PT", "123A", "PT-123A"]) == "duplicate"


def test_exact_full_labels_and_geometry_cannot_borrow_nearby_text():
    from first_sheet_pid import row_evidence

    bubble = dict(raw=["PT", "101A"], tag="PT-101A", labels=["a", "b"])
    ink = {"a": {"at": [5, 6]}, "b": {"at": [5, 4]}}
    frame = dict(scale=0.001, shift=[0.1, 0.1])

    def native(s, y, owner):
        return {"owner": owner, "value": s, "pos": [0.105, 0.1 + 0.001 * y]}

    texts = {"1": native("PT", 6, 55), "2": native("101A", 4, 55)}
    r = row_evidence(bubble, ink, texts, 55, frame, 0.001)
    assert r["same_owner"] and r["ordered"] and r["display"] == "rows" and r["position_matches"] == 2
    texts["2"]["owner"] = 56
    assert not row_evidence(bubble, ink, texts, 55, frame, 0.001)["same_owner"]
    texts["2"]["owner"] = 55
    texts["3"] = native("101A", 4, None)
    assert row_evidence(bubble, ink, texts, 55, frame, 0.001)["ambiguous_locations"] == 1
    del texts["3"]
    texts["1"]["pos"], texts["2"]["pos"] = texts["2"]["pos"], texts["1"]["pos"]
    r = row_evidence(bubble, ink, texts, 55, frame, 0.001)
    assert not r["ordered"] and r["position_matches"] == 0
    texts["1"]["owner"] = None
    texts["2"]["owner"] = None
    assert not row_evidence(bubble, ink, texts, None, frame, 0.001)["same_owner"]


def test_document_plant_and_roles_checked_independently():
    from first_sheet_pid import binding_table

    native = dict(
        document="D",
        plant="P",
        attrs={"2": dict(tag="a", model="M", rep="R", kind="PipeRun", role="Connector")},
    )
    assert binding_table(native)["bindings"][2]["role"] == "Connector"
    with pytest.raises(ValueError):
        compare_inventory(
            binding_table(native),
            binding_table({**native, "attrs": {"2": {**native["attrs"]["2"], "role": "Symbol"}}}),
        )


def test_unassigned_foreign_or_duplicated_display_is_never_a_valid_row_pair():
    from first_sheet_pid import row_evidence

    frame = dict(scale=0.001, shift=[0.0, 0.0])
    bubble = dict(raw=["A", "B"], tag="A-B", labels=["1", "2"])
    ink = {"1": {"at": [0, 1]}, "2": {"at": [0, -1]}}
    texts = {
        "1": {"owner": 2, "value": "A", "pos": [0, 0.001]},
        "2": {"owner": 2, "value": "B", "pos": [0, -0.001]},
        "3": {"owner": 2, "value": "A-B", "pos": [0.0, 0.0]},
    }
    r = row_evidence(bubble, ink, texts, 2, frame, 1e-5)
    assert r["display"] == "duplicate" and not r["same_owner"]
    del texts["3"]
    texts["2"]["value"] = "C"
    assert row_evidence(bubble, ink, texts, 2, frame, 1e-5)["display"] == "incomplete"


def test_changed_or_borrowed_valve_caption_cannot_pass_on_attributes_alone():
    from types import SimpleNamespace

    from first_sheet_pid import verify_labels

    src = dict(valves=[dict(id="V01", tag="BV1234A")], receiver=dict(tag="R"), bubbles=[])
    rel = SimpleNamespace(links={1: ("rep", "obj")}, classes={"obj": "PIDPipingComponent"})
    row = dict(owner=1, value="BV1234A")
    attrs = {"1": dict(role="Symbol", tag="BV1234A")}
    assert (
        verify_labels(dict(attrs=attrs, texts={"child": row}), rel, src, False)["V01"][0]["display"]
        == "single"
    )
    for wrong in (
        {},
        {"child": dict(row, owner=2)},
        {"child": dict(row, value="BV1234B")},
        {"child": row, "duplicate": row},
    ):
        with pytest.raises(ValueError):
            verify_labels(dict(attrs=attrs, texts=wrong), rel, src, False)
