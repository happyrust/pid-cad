"""No private drawings are needed to exercise the review and approval gates."""
from pathlib import Path
from copy import deepcopy
import json
import struct
import sys
import uuid

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "docs/handoff/issue-266"))
import signal266 as audit


def implementation():
    import decisions266
    return decisions266


def properties(value="A" * 32, name="_SPID", code=1200, kind=31):
    pack = lambda *args: struct.pack("<" + "I"*len(args), *args)
    def text(s):
        return (s + "\0").encode("utf-16le")
    dictionary = pack(2, 8, 4) + text("tag") + pack(8194, len(name)+1) + text(name)
    dictionary += bytes(-len(dictionary) % 4)
    offset = 40 + len(dictionary)
    data = pack(2, code, 31, 2) + text("X") + pack(kind, len(value)+1) + text(value)
    section = pack(offset+len(data), 4, 0, 40, 1, offset, 8, offset+8, 8194, offset+20) + dictionary + data
    fmt = uuid.UUID("d5cdd505-2e9c-101b-9397-08002b2cf9ae").bytes_le
    return b"\xfe\xff"+bytes(22)+pack(1)+fmt+pack(48)+section


def test_native_unicode_dictionary_alignment_and_independent_identity():
    m = implementation()
    assert m.unicode_spid(properties()) == "A"*32
    assert m.unicode_spid(properties(name="Other")) is None
    assert m.unicode_spid(properties(code=1252)) is None
    assert m.document_id(None, "A"*32, "A"*32) == "unicode"
    with pytest.raises(ValueError):
        m.document_id("B"*32, "A"*32, "A"*32)
    with pytest.raises(ValueError):
        m.document_id(None, None, "A"*32)


@pytest.mark.parametrize("bad", [properties()[:-1], properties(kind=3), properties(value=""),
                                 properties(name="tag"), properties()[:44], bytes(4)])
def test_corrupt_dictionary_is_blocked(bad):
    with pytest.raises(ValueError):
        implementation().unicode_spid(bad)


def fixture():
    sources = {}
    for k in audit.ROUTES:
        sources[k] = [{"id": str(i), "kind": "CIRCLE" if i % 3 else "LINE",
                       "at": [i, 0], "style": "Continuous", "layer": "0"}
                      for i in range(1, 22)]
    items = []
    for n in range(7):
        paths = [[str(3*n+i) for i in (1, 2, 3)]]
        items.append({"location": f"C{n+1:02}", "category": "现场与控制功能",
                      "basis": "原图", "required": ["点表"],
                      "evidence": {k: deepcopy(paths) for k in sources},
                      "reference": "D"*32, "taps": ["manual.1"]})
    return sources, items


def decision(n=0):
    ids = [str(3*n+i) for i in (1, 2, 3)]
    return dict(location=f"C{n+1:02}", status="confirmed", reviewer="工程师",
                date="2026-12-01", document="I/O-10", revision="A", locator="第 3 页",
                reason="端子对照表和回路图一致", signal_type="electric", direction="A_to_B",
                loop="L-9", destination="same_sheet", routes={
                    k: dict(a=ids[0]+".3", b=ids[1]+".4", taps=[], strokes=[ids[2]])
                    for k in audit.ROUTES})


def test_blank_decisions_cannot_become_production_input():
    m = implementation()
    sources, items = fixture()
    form = m.blank(items)
    assert len(form) == 7 and all(r["status"] == "pending" for r in form)
    assert "manual" not in json.dumps(form)
    result, approved = m.adjudicate(sources, items, form)
    assert result["pending"] == 7 and not approved


def test_only_approved_sources_leave_audit():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = decision()
    rows[1] = dict(m.blank(items)[1], status="excluded", reviewer="设计", date="2026-12-01",
                   document="原图", revision="B", locator="A4", reason="引线")
    result, approved = m.adjudicate(sources, items, rows)
    assert (result["confirmed"], result["excluded"], result["pending"]) == (1, 1, 5)
    assert len(approved) == 1
    assert not any(token in json.dumps(approved) for token in ("manual", "D"*32, "reviewer", "locator"))
    rows = [decision(n) for n in range(7)]
    result, approved = m.adjudicate(sources, items, rows)
    assert result["pending"] == 0 and len(approved) == 7
    assert result["formal_acceptance"] is False


@pytest.mark.parametrize("bad", ["signal_type", "direction", "loop", "reviewer", "date",
                                 "revision", "locator", "document", "reason", "destination"])
def test_missing_decision_data(bad):
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = decision()
    rows[0][bad] = ""
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


@pytest.mark.parametrize("key,value", [
    ("a", "3.1"), ("b", "1.3"), ("b", "1.4"), ("b", "2.0"), ("taps", ["1.3"]),
    ("taps", ["2.4"]), ("taps", ["4.1"]), ("strokes", ["2"]), ("strokes", []),
    ("a", "0001.3"), ("a", "D"*32+".3"), ("strokes", ["3", "3"]), ("a", "9.3")])
def test_invalid_port_path_and_scope(key, value):
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = decision()
    rows[0]["routes"]["dwg"][key] = value
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


@pytest.mark.parametrize("defect", ["duplicate", "missing", "other", "reference", "order",
                                  "date", "direction", "tamper", "incomplete"])
def test_stale_wrong_or_malformed_decision(defect):
    m = implementation()
    sources, items = fixture()
    rows = [decision(n) for n in range(7)]
    if defect == "duplicate":
        rows[1] = rows[0]
    elif defect == "missing":
        rows.pop()
    elif defect == "other":
        rows[2]["location"] = "C00"
    elif defect == "reference":
        rows[3]["uid"] = "F" * 32
    elif defect == "order":
        rows[0]["routes"]["dxf"].update(a="2.4", b="1.3")
    elif defect == "date":
        rows[0]["date"] = "2025-02-29"
    elif defect == "direction":
        rows[0]["direction"] = "from_drawing_order"
    elif defect == "tamper":
        rows[0]["routes"]["dwg"]["model_id"] = "manual"
    else:
        del rows[1]["routes"]["dwg"]
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_tap_role_and_reuse():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = decision()
    for key in audit.ROUTES:
        items[0]["evidence"][key][0].append("4")
        rows[0]["routes"][key]["taps"] = ["4.3", "4.4"]
    result, approved = m.adjudicate(sources, items, rows)
    assert len(approved[0]["routes"]["dwg"]["taps"]) == 2
    rows[1] = decision(1)
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_database_and_onsite_differences_are_not_misreported():
    m = implementation()
    assert m.site_summary(None, {})["status"] == "unavailable"
    record = {"source": "screenshot", "raw_summary_received": False, "direct_session": False,
              "visible_candidates": 2, "matched": 1, "unread_or_duplicate": 0, "differences": 0,
              "unread": 0, "metrics": {"drawings": [94, 94]}}
    assert m.site_summary(record, {"drawings": 94})["status"] == "transcribed"
    for err in [dict(matched=2), dict(unread=1), dict(metrics={"drawings": [93,94]}),
                dict(raw_summary_received=True), dict(metrics={}), dict(direct_session=True)]:
        with pytest.raises(ValueError):
            m.site_summary(dict(record, **err), {"drawings": 94})


def test_explicit_exclusion_requires_evidence_and_no_relation():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = dict(decision(), status="excluded")
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_identity_read_is_strict_even_if_first_decoder_succeeded():
    with pytest.raises(ValueError):
        implementation().document_id("", "B"*32, "A"*32)


def test_identifier_must_not_be_a_reference_key():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = dict(decision(), loop="D"*32)
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_scope_and_evidence_seal_are_checked(tmp_path):
    m = implementation()
    bundle = tmp_path / "bundle"
    bundle.mkdir()
    audit.write(bundle / "request.json", {"form": 1})
    receipt = audit.seal(bundle)
    audit.verify(bundle, receipt)
    (bundle / "request.json").write_bytes(b"{}")
    with pytest.raises(ValueError):
        audit.verify(bundle, receipt)


def test_site_summary_text_requires_identity_and_all_rows():
    m = implementation()
    values = {"drawings": 94, "project_loops": 0}
    text = ("visible_candidates=2 matched=1 unread_or_duplicate=0\n"
            "drawings actual=94 backup=94\nproject_loops actual=0 backup=0\n"
            "differences=0 unread=0\n")
    assert m.parse_summary(text, values)["status"] == "original"
    for invalid in [text + "STOP\n", text + text, text.replace("matched=1", "matched=2"),
                    text.replace("actual=94", "actual=4"), text.replace("unread=0", "unread=1"),
                    text.replace("project_loops actual=0 backup=0\n", "")]:
        with pytest.raises(ValueError):
            m.parse_summary(invalid, values)


def test_unknown_loop_cannot_clear_hold():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = dict(decision(), loop="待核")
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_wrong_route_approval_is_not_exported():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = decision()
    rows[0]["routes"]["dxf"]["strokes"] = ["6"]
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


@pytest.mark.parametrize("raw,expected", [("80", "0"), ("c102", "1"), ("c21a34", "2551"),
                                         ("3e6466", "-1"), ("3d4c3266", "-2551")])
def test_oracle_numeric_codes(raw, expected):
    from backup266 import integer
    assert integer(bytes.fromhex(raw)) == expected


@pytest.mark.parametrize("raw", ["", "c1", "c100", "c10209", "3e0066", "c066"])
def test_unread_or_fractional_numbers_are_not_codes(raw):
    from backup266 import integer
    with pytest.raises(ValueError):
        integer(bytes.fromhex(raw))


def test_xml_table_checks_row_sequence_and_nulls():
    import io
    import zipfile
    from backup266 import xml_rows
    for number in (1, 2):
        memory = io.BytesIO()
        with zipfile.ZipFile(memory, "w") as z:
            content = f"<DATA>\n<ROW XmlRowID={number} SP_ID='i' SignalType='{{null}}' />\n</DATA>"
            z.writestr("SPPID/T_SignalRun_0.xml", content.encode("utf16"))
        with zipfile.ZipFile(memory) as z:
            if number == 1:
                assert list(xml_rows(z, "signalrun")) == [{"SP_ID": "i", "SIGNALTYPE": None}]
            else:
                with pytest.raises(ValueError):
                    list(xml_rows(z, "signalrun"))


def test_exp_truncated_null_and_wrong_header():
    from backup266 import exp_rows
    header = b'INSERT INTO "T" ("X") VALUES (:1)\n' + struct.pack("<5H", 1, 2, 22, 0, 0)
    row = header + b'\xfe\xff\x00\x00\xff\xff'
    assert list(exp_rows(row, "T", {"X"})) == [{"X": None}]
    for raw in (row[:-2], row+row, header+b'\x04\x00\x01', header+b'\xfe\xff\xff\xff'):
        with pytest.raises(ValueError):
            list(exp_rows(raw, "T", {"X"}))


def test_machine_output_filters_tainted_fields_and_missing_inputs(tmp_path, monkeypatch):
    from types import SimpleNamespace
    m = implementation()
    sources, items = fixture()
    report = tmp_path / "review"
    report.mkdir()
    capture = tmp_path / "source"
    capture.mkdir()
    native = {"dwg": "a"*64, "dxf": "b"*64}
    audit.write(capture / "source.json", {"inputs": native})
    digest = audit.seal(capture)
    monkeypatch.setattr(audit, "read_source", lambda *args: (sources, {"inputs": native}))
    audit.write(report / "review.json", {"format": "signal266-review-2",
                "reference_identity": "matched", "capture": digest,
                "inputs": {"identity_tool": audit.sha(audit.HERE / "decisions266.py"),
                           "database_tool": audit.sha(audit.HERE / "backup266.py")}})
    audit.write(report / "assignments.json", {"capture": digest, "items": items})
    seal = audit.seal(report)
    rows = m.blank(items)
    rows[0] = decision()
    source = tmp_path / "decisions.json"
    submitted = {"format": "signal266-decisions-1", "capture": digest, "report": seal, "items": rows}
    audit.write(source, submitted)
    args = SimpleNamespace(command="decide", capture=capture, report=report,
                           report_digest=seal, decisions=source, decisions_digest=audit.sha(source),
                           out=tmp_path / "decision")
    assert audit.decision_step(args) == 3
    for k in ("dwg", "dxf"):
        obj = audit.read(args.out / (k+"-reviewed-signals.json"))
        assert obj["source_sha256"] == native[k]
        assert len(obj["signals"]) == 1
        assert set(obj["signals"][0]) == {"a", "b", "strokes", "taps", "location", "loop",
                                          "direction", "signal_type", "destination"}
        assert "D"*32 not in json.dumps(obj) and "manual" not in json.dumps(obj)
    args.out = tmp_path / "wrong"
    source.write_text("{}", encoding="utf-8")
    with pytest.raises(ValueError):
        audit.decision_step(args)
    assert not args.out.exists()


def test_missing_spid_cannot_be_matched_against_empty_doc():
    with pytest.raises(ValueError):
        implementation().document_id(None, "", "")


def test_dedicated_function_locator_can_be_used_but_not_as_a_signal_stroke():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = decision()
    for k in audit.ROUTES:
        sources[k][0].update(kind="LWPOLYLINE", closed=True)
        items[0]["exclude"] = {"dwg": ["1"], "dxf": ["1"]}
        items[0]["evidence"][k] = [["2", "3"]]
    assert m.adjudicate(sources, items, rows)[0]["confirmed"] == 1
    for k in audit.ROUTES:
        rows[0]["routes"][k]["strokes"] = ["1"]
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


@pytest.mark.parametrize("kind", ["end", "same", "zero", "owner", "role", "port", "foreign",
                                  "duplicate", "unbound", "ambiguous", "missing", "opc"])
def test_corrupt_database_relationships_blocked(kind):
    from backup266 import trace
    db = mini_db()
    assert len(trace(db, "d")["relations"]) == 2
    if kind == "end":
        db["connector"]["r"]["ENDOBJECT"] = "2"
    elif kind == "same":
        db["connector"]["r"]["SP_CONNECTITEM2ID"] = "ra"
    elif kind == "zero":
        db["signalrun"].clear()
    elif kind == "owner":
        db["instrument"].pop("a")
    elif kind == "role":
        db["relationship"]["r1"]["ITEM1LOCATION"] = "1"
    elif kind == "port":
        db["signalpoint"]["pa"]["SIGNALPOINTNUMBER"] = "0"
    elif kind == "foreign":
        db["representation"]["rb"]["SP_DRAWINGID"] = "other"
    elif kind == "duplicate":
        db["relationship"]["r3"] = db["relationship"]["r2"].copy()
    elif kind == "unbound":
        db["connector"].clear()
    elif kind == "ambiguous":
        db["signalpoint"]["pc"] = db["signalpoint"]["pa"].copy()
    elif kind == "missing":
        db["signalpoint"].clear()
    else:
        db["opc"]["b"] = {}
    with pytest.raises(ValueError):
        trace(db, "d")


def mini_db():
    def rep(host):
        return dict(SP_DRAWINGID="d", SP_MODELITEMID=host, GRAPHICOID=host)

    def point(host):
        return dict(SP_ID="p"+host, SP_PLANTITEMID=host, SIGNALPOINTNUMBER="1",
                    POINTINDEX="1", SIGNALPOINTUSAGE=None)

    def edge(n, host):
        return dict(SP_DRAWINGID="d", SP_ITEM1ID="r", SP_ITEM2ID="r"+host,
                    ITEM1LOCATION=str(n), ITEM2LOCATION="1")

    host = dict(LOOPTAGSUFFIX=None, CONTROLSCHEMEREFERENCE=None)
    return dict(drawing={"d": {}}, representation={"r": rep("s"), "ra": rep("a"), "rb": rep("b")},
                signalpoint={"pa": point("a"), "pb": point("b")}, signalrun={"s": {"SIGNALTYPE": "6"}},
                connector={"r": dict(SP_CONNECTITEM1ID="ra", SP_CONNECTITEM2ID="rb",
                                     STARTOBJECT="1", ENDOBJECT="1")},
                instrument={"a": host, "b": host},
                relationship={"r1": edge(0, "a"), "r2": edge(1, "b")}, opc={})


def test_no_source_approval_for_bare_segment_without_registered_host():
    m = implementation()
    sources, items = fixture()
    for k in audit.ROUTES:
        sources[k][0]["kind"] = "LINE"
    rows = m.blank(items)
    rows[0] = decision()
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_wide_text_is_aligned_and_conventional_identity_can_be_used():
    m = implementation()
    assert m.document_id("Z", None, "Z") == "probe"
    assert m.document_id("Z", "Z", "Z") == "both"


def test_cannot_authorize_wide_process_stroke_or_frame():
    m = implementation()
    for change in ({"width": 0.5}, {"closed": True}, {"bulges": [1.0]}):
        sources, items = fixture()
        rows = m.blank(items)
        rows[0] = decision()
        for key in audit.ROUTES:
            sources[key][2].update(kind="LWPOLYLINE", **change)
        with pytest.raises(ValueError):
            m.adjudicate(sources, items, rows)


def test_orphan_tap_is_not_accepted_as_complete_host():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = decision()
    for key in audit.ROUTES:
        items[0]["evidence"][key][0].append("4")
        rows[0]["routes"][key]["taps"] = ["4.3"]
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


@pytest.mark.parametrize("key,value", [("loop", "待确认"), ("destination", "不确定"),
                                         ("loop", "n/a"), ("loop", "undefined")])
def test_ambiguous_answers_must_stay_pending(key, value):
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0] = dict(decision(), **{key: value})
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_crossed_readback_ports_are_not_proof_of_direction():
    from backup266 import trace
    d = mini_db()
    d["connector"]["r"]["SP_CONNECTITEM1ID"] = "rb"
    d["relationship"]["r1"]["SP_ITEM2ID"] = "rb"
    d["connector"]["r"]["STARTOBJECT"] = "2"
    d["relationship"]["r1"]["ITEM2LOCATION"] = "2"
    d["signalpoint"]["extra"] = dict(d["signalpoint"]["pb"], SP_ID="extra",
                                      SIGNALPOINTNUMBER="2", POINTINDEX="2")
    with pytest.raises(ValueError):
        trace(d, "d")


def test_independently_pinned_handoff_must_match_bytes_and_route(tmp_path):
    import hashlib
    dwg = tmp_path / "original.dwg"
    dwg.write_bytes(b"AC1032-document")
    target = tmp_path / "reviewed.json"
    rows = [{"location": "C01", "signal_type": "electric", "direction": "A_to_B",
             "loop": "L-01", "destination": "same_sheet",
             "routes": decision()["routes"]}]
    trust = "c" * 64
    payload = audit.handoff("dwg", audit.sha(dwg), trust, rows)
    audit.write(target, payload)
    digest = hashlib.sha256(target.read_bytes()).hexdigest()
    audit.check_handoff(dwg, target, digest, trust, payload)
    with pytest.raises(ValueError):
        audit.check_handoff(dwg, target, digest, "e"*64, payload)
    for field, incorrect in (("route", "dxf"), ("source_sha256", "9"*64),
                             ("signals", []), ("reference", "slot")):
        target.write_bytes(audit.encoded(dict(payload, **{field: incorrect})))
        with pytest.raises(ValueError):
            audit.check_handoff(dwg, target, audit.sha(target), trust, payload)
    target.write_bytes(audit.encoded(payload))
    dwg.write_bytes(b"AC1032-changed")
    with pytest.raises(ValueError):
        audit.check_handoff(dwg, target, digest, trust, payload)


def test_raw_approval_cannot_carry_unknown_nested_fields():
    m = implementation()
    sources, items = fixture()
    rows = m.blank(items)
    rows[0]["routes"]["dwg"]["reference_uid"] = "test"
    with pytest.raises(ValueError):
        m.adjudicate(sources, items, rows)


def test_duplicate_or_forged_site_rows_never_verify():
    m = implementation()
    for entries in [dict(drawings=[True, True]), dict(drawings=[1.0, 1.0])]:
        record = {"source": "screenshot", "raw_summary_received": False, "direct_session": False,
                  "visible_candidates": 2, "matched": 1, "unread_or_duplicate": 0, "differences": 0,
                  "unread": 0, "metrics": entries}
        with pytest.raises(ValueError):
            m.site_summary(record, {"drawings": 1})


@pytest.mark.parametrize("vertex_widths", [
    [(0, 0.6), (0, 0)],
    [(0.6, 0), (0, 0)],
    [(0, 0), (0.6, 0.6)],
    [(0, 0), (0, 0)],
])
def test_vertex_widths_filter_signal_candidates_and_decisions(tmp_path, vertex_widths):
    """Per-vertex widths can be the only width on an open process polyline."""
    import ezdxf

    doc = ezdxf.new("R2018", units=4)
    line = doc.modelspace().add_lwpolyline(
        [(i, 0, start, end) for i, (start, end) in enumerate(vertex_widths)], format="xyse")
    file = tmp_path / "width.dxf"
    doc.saveas(file)
    entity, = audit.independent_dxf(file)
    assert entity["id"] == line.dxf.handle
    assert entity["width"] == 0
    wide = any(start or end for start, end in vertex_widths)
    assert bool(audit.strokes([entity])) == (not wide)
    sources, items = fixture()
    for route in audit.ROUTES:
        sources[route][2] = dict(entity, id="3")
    rows = audit.decisions.blank(items)
    rows[0] = decision()
    if wide:
        with pytest.raises(ValueError, match="invalid path geometry"):
            audit.decisions.adjudicate(sources, items, rows)
    else:
        totals, approved = audit.decisions.adjudicate(sources, items, rows)
        assert totals["confirmed"] == len(approved) == 1


def test_width_on_a_later_vertex_blocks_the_entire_path():
    sources, items = fixture()
    for route in audit.ROUTES:
        sources[route][2].update(kind="LWPOLYLINE", closed=False, width=0,
                                 points=[[0, 0], [1, 0], [2, 0]],
                                 vertex_widths=[[0, 0], [0.3, 0.3], [0, 0]])
    rows = audit.decisions.blank(items)
    rows[0] = decision()
    with pytest.raises(ValueError, match="invalid path geometry"):
        audit.decisions.adjudicate(sources, items, rows)
