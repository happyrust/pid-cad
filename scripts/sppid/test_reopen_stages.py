"""F2 controls for the short-span evidence and compact author graphs."""
from copy import deepcopy
import json

import pytest

import audit_reopen_ports as audit
from reopen_stages import inventory


def fixture(reverse=False):
    short = [[103.0, 100.0], [104.5, 100.0]]
    line = [[10.0, 12.0], [10.0, 8.0]]
    ends = [dict(point=short[0], peer="A:连接点2"), dict(point=short[1], peer="B:连接点1")]
    if reverse:
        ends.reverse()
    parts = [dict(handle="C", run_tag="", start=ends[0], end=ends[1]),
             dict(handle="D", run_tag="", start=dict(point=line[0], peer=None),
                  end=dict(point=line[1], peer=None))]
    fittings = [dict(handle="A", run_tag="", ports={"连接点1": None, "连接点2": "C"}),
                dict(handle="B", run_tag="", ports={"连接点1": "C", "连接点2": None})]
    graph = dict(version=1, pipe_lines=[], pipe_runs=[], pipe_segments=parts,
                 connectors=[], fittings=fittings)
    snapshot = dict(table=graph, authors=[dict(handle=h, type="VALVE", role="fitting",
                                             owner="", ports="连接点1,连接点2") for h in ("A", "B")]
                    + [dict(handle=h, type="PIPE_SEGMENT", role="pipe_segment", owner="",
                            ports="") for h in ("C", "D")])
    rows = [dict(entity_handle=int(s["handle"], 16), layer="11", start=s["start"]["point"],
                 end=s["end"]["point"]) for s in parts]
    raw = dict(lines=[dict(handle=h, start=row["start"], end=row["end"])
                      for h, row in zip(("C", "D"), rows)], authors=[])
    snapshot["lines"] = raw["lines"]
    probe = dict(units_per_mm=1.0, pipe_layers=["11"], recognized=deepcopy(rows), before=raw,
                 after=snapshot, symbols=[dict(entity_handle=h, member_handles=[],
                                             sppid_class="PIDPipingComponent", known=True)
                                          for h in (10, 11)], reported=2)
    return probe, [dict(handle="C", path=short, ends=["left.right", "right.left"])]


@pytest.mark.parametrize("reverse", [False, True])
def test_verified_short_is_added_only_with_two_reciprocal_valves(reverse):
    probe, pairs = fixture(reverse)
    counts = inventory(probe, pairs, {"A": "left", "B": "right"})
    assert counts["eligible"] == 1 and counts["short"] == counts["retained_short"] == 1


@pytest.mark.parametrize("fault", ["unbound", "lost", "one_way", "changed", "same_owner",
                                    "not_a_valve", "swap", "duplicate", "unknown", "reused"])
def test_short_evidence_cannot_be_replaced_by_counts(fault):
    probe, pairs = fixture()
    after = probe["after"]
    table = after["table"]
    link = table["pipe_segments"][0]
    if fault in ("unbound", "lost"):
        link["start"]["peer"] = link["end"]["peer"] = None
        for f in table["fittings"]:
            f["ports"] = dict.fromkeys(f["ports"])
        if fault == "lost":
            table["pipe_segments"].pop(0)
            probe["reported"] = 1
    elif fault == "one_way":
        link["start"]["peer"] = None
    elif fault == "changed":
        link["end"]["point"] = [104.45, 100]
    elif fault == "same_owner":
        link["end"]["peer"] = "A:连接点1"
        table["fittings"][0]["ports"]["连接点1"] = "C"
        table["fittings"][1]["ports"]["连接点1"] = None
    elif fault == "not_a_valve":
        after["authors"][1]["type"] = "FITTING"
    elif fault == "swap":
        link["start"]["peer"], link["end"]["peer"] = link["end"]["peer"], link["start"]["peer"]
    elif fault == "duplicate":
        table["pipe_segments"].append(deepcopy(link))
    elif fault == "unknown":
        pairs.clear()
    else:
        table["pipe_segments"][1]["end"]["peer"] = "A:连接点2"
    with pytest.raises(ValueError):
        inventory(probe, pairs, {"A": "left", "B": "right"})


def test_single_nonempty_graph_matches_fragmented():
    probe, _ = fixture()
    table = probe["after"]["table"]
    raw = json.dumps(table, ensure_ascii=False, separators=(",", ":"))
    assert len(raw.encode()) < 2000
    header = ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"]
    assert audit.parse_parts(header + [raw]) == table
    assert audit.parse_parts(header + ["part=0:" + raw[:70], "part=1:" + raw[70:]]) == table


@pytest.mark.parametrize("bad", [[], ["{}"], ["[]"], ['{"version":1,"version":1}'],
                                ['{"version":1,"pipe_segments":[NaN]}'], ['{"pipe_segments":{}}'],
                                ['{"version":1,"pipe_segments":[]}', "part=0:{}"],
                                ["part=1:{}"], ["part=0:", "part=1:{}"]])
def test_single_graph_still_fails_closed(bad):
    with pytest.raises(ValueError):
        audit.parse_parts(["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY", *bad])


@pytest.mark.parametrize("length", [1999, 2000, 2001])
def test_compact_limit_is_in_utf8_bytes(length):
    header = ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"]
    graph = '{"version":1,"pipe_segments":[],"tag":"阀"}'
    size = len(graph.encode())
    raw = graph[:-2] + "x" * (length - size) + '"}'
    if length <= 2000:
        assert audit.parse_parts(header + [raw]) == json.loads(raw)
    else:
        with pytest.raises(ValueError):
            audit.parse_parts(header + [raw])


@pytest.mark.parametrize("bad", ["NaN", "Infinity", "-Infinity", "1e400", "-1e400"])
@pytest.mark.parametrize("chunked", [False, True])
def test_invalid_coordinates_are_never_evidence(bad, chunked):
    header = ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"]
    start = '{"version":1,"pipe_segments":[{"point":['
    end = bad + ',1]}]}'
    with pytest.raises(ValueError):
        audit.parse_parts(header + (["part=0:" + start, "part=1:" + end]
                                    if chunked else [start + end]))


@pytest.mark.parametrize("fault", ["member", "duplicate_source", "source_change", "alias",
                                    "wrong_face", "wrong_handle", "peer_number", "unmapped"])
def test_requires_an_independent_short_source_and_face(fault):
    probe, pairs = fixture()
    names = {"A": "left", "B": "right"}
    if fault == "member":
        probe["symbols"][0]["member_handles"] = [12]
    elif fault == "duplicate_source":
        probe["recognized"].append(deepcopy(probe["recognized"][0]))
    elif fault == "source_change":
        probe["before"]["lines"][0]["start"] = [103.04, 100]
    elif fault == "alias":
        names["B"] = "left"
    elif fault == "wrong_face":
        pairs[0]["ends"][0] = "left.left"
    elif fault == "wrong_handle":
        probe["recognized"][0]["entity_handle"] = 17
    elif fault == "peer_number":
        table = probe["after"]["table"]
        table["fittings"][0]["ports"] = {"连接点1": "C", "连接点2": None}
        table["pipe_segments"][0]["start"]["peer"] = "A:连接点1"
    else:
        probe["symbols"][0]["known"] = False
    with pytest.raises(ValueError):
        inventory(probe, pairs, names)


@pytest.mark.parametrize("level,expected", [
    (0, "promotion"), (1, "presave"), (2, "write"), (3, "cold_open"), (4, "publication"),
])
@pytest.mark.parametrize("state", ["empty", "absent", "segment_missing", "wrong_peer"])
def test_first_difference_cannot_be_hidden_by_later_recovery(level, expected, state):
    from reopen_stages import first_difference
    chain = ["bound"] * 5
    chain[level] = state
    assert first_difference(*chain) == expected


def test_repeated_promotion_is_an_independent_control():
    from reopen_stages import first_difference
    assert first_difference(*(["bound"] * 5)) is None
    assert first_difference("empty", "empty", "empty", "empty", "empty") == "promotion"


def test_changed_peer_and_missing_third_slot_are_separate_from_missing_segment():
    from reopen_stages import graph_states

    probe, _ = fixture()
    g = probe["after"]["table"]
    c, d = g["pipe_segments"]
    a, b = c["start"]["point"], c["end"]["point"]
    x, y = d["start"]["point"], d["end"]["point"]
    spec = dict(owners=["A", "B"], spans=[["C", a, b], ["D", x, y]],
                ports=[["A", 2, "C", a], ["B", 1, "C", b], ["A", 3, "D", x]])
    assert graph_states(g, spec) == ["bound", "bound", "absent"]
    g["fittings"][0]["ports"]["连接点3"] = None
    assert graph_states(g, spec) == ["bound", "bound", "empty"]
    c["start"]["peer"], c["end"]["peer"] = c["end"]["peer"], c["start"]["peer"]
    assert graph_states(g, spec) == ["wrong_peer", "wrong_peer", "empty"]
    g["pipe_segments"].pop()
    assert graph_states(g, spec)[2] == "segment_missing"


def test_two_sided_graph_check_rejects_unknown_ends():
    from reopen_stages import graph_states

    probe, _ = fixture()
    g = probe["after"]["table"]
    c, d = g["pipe_segments"]
    a, b = c["start"]["point"], c["end"]["point"]
    x, y = d["start"]["point"], d["end"]["point"]
    spec = dict(owners=["A", "B"], spans=[["C", a, b], ["D", x, y]],
                ports=[["A", 2, "C", a], ["B", 1, "C", b]])
    for peer in ("E:连接点1", "A:连接点2", "A:连接点1"):
        d["start"]["peer"] = peer
        with pytest.raises(ValueError):
            graph_states(g, spec)


@pytest.mark.parametrize("kind,count", [("short", 2), ("normal", 2), ("root", 1), ("tee", 3), ("poly", 2)])
def test_cad_controls_are_unauthored_and_reversible(tmp_path, kind, count):
    ezdxf = pytest.importorskip("ezdxf")
    from reopen_stage_controls import make

    for reverse in (False, True):
        folder = tmp_path / str(int(reverse))
        spec = make(folder, kind, reverse)
        doc = ezdxf.readfile(folder / "case.dxf")
        assert doc.dxfversion == "AC1032"
        ms = doc.modelspace()
        assert all(not item.has_xdata("PID_AUTHOR") for item in ms)
        assert len(spec["ports"]) == count
        assert not set(spec["owners"]) & {h for h, _, _ in spec["spans"]}
        for h, a, b in spec["spans"]:
            line = doc.entitydb[h]
            assert line.dxftype() == "LINE"
            assert [tuple(line.dxf.start)[:2], tuple(line.dxf.end)[:2]] == (
                [b, a] if reverse else [a, b])
        with pytest.raises(FileExistsError):
            make(folder, kind, reverse)


@pytest.mark.parametrize("fault", ["wrong_class", "missing_slot", "short_without_author"])
def test_short_author_cannot_borrow_the_correct_graph(fault):
    probe, pairs = fixture()
    rows = probe["after"]["authors"]
    if fault == "wrong_class":
        rows[2]["type"] = "INSTRUMENT"
    elif fault == "missing_slot":
        rows[0]["ports"] = "连接点1"
    else:
        rows.pop(2)
    with pytest.raises(ValueError):
        inventory(probe, pairs, {"A": "left", "B": "right"})


@pytest.mark.parametrize("fault", ["pid", "nonzero", "warning", "missing", "timing", "source", "output", "format"])
def test_process_record_is_part_of_the_chain(tmp_path, fault):
    from reopen_stage_verify import process

    (tmp_path / "dxf.json").write_text('{"pid":12}')
    path = tmp_path / "dxf.process.json"
    from reopen_stage_capture import digest

    (tmp_path / "saved").mkdir()
    source = tmp_path / "saved/saved.dxf"
    source.write_bytes(b"sample")
    rec = dict(pid=12, code=0, stderr="", label="dxf", started=1, ended=2,
               source=digest(source), output=digest(tmp_path / "dxf.json"))
    path.write_text(json.dumps(rec))
    assert process(tmp_path, "dxf") == {"pid": 12}
    if fault == "pid":
        rec["pid"] = 11
    elif fault == "nonzero":
        rec["code"] = 1
    elif fault == "warning":
        rec["stderr"] = "e8"
    elif fault == "format":
        rec["label"] = "dwg"
    elif fault == "timing":
        rec["ended"] = 1
    elif fault in ("source", "output"):
        rec[fault] = "other"
    else:
        rec.pop("code")
    path.write_text(json.dumps(rec))
    with pytest.raises(ValueError):
        process(tmp_path, "dxf")


def test_duplicate_or_nested_round_is_rejected_before_launch(tmp_path):
    from reopen_stage_verify import verify

    for a, b, stamps in ((tmp_path, tmp_path, ["x", "y"]),
                         (tmp_path, tmp_path / "next", ["x", "y"]),
                         (tmp_path / "a", tmp_path / "b", ["same", "same"])):
        with pytest.raises(ValueError):
            verify(a, b, stamps, tmp_path / "not-a-probe", "unused")


@pytest.mark.parametrize("fault", ["slot", "owner", "peer", "size", "segment", "empty",
                                    "stage", "published", "reused", "absent", "direct"])
def test_direction_comparison_preserves_identity_and_absence(fault):
    from reopen_stage_verify import direction_check

    def case(rev):
        record = dict(slot="2" if rev else "1", peer=["Valve", "C", "2"], dn="DN25", pipe_dn="DN25")
        route = dict(exported=record, written="bound", opened="bound", first=None)
        row = dict(owner="A", number=1, point=[1, 2], segment="B", promoted="bound",
                   repeated="bound", presave="bound", direct=record, published=deepcopy(record),
                   formats=dict(dxf=deepcopy(route), dwg=deepcopy(route)))
        return dict(kind="short", reverse=rev, rows=[row])

    a, b = case(False), case(True)
    direction_check(a, b)
    row = b["rows"][0]
    dx = row["formats"]["dxf"]
    if fault == "slot":
        dx["exported"]["slot"] = "1"
    elif fault == "peer":
        row["direct"]["peer"][1] = "D"
    elif fault == "size":
        dx["exported"]["dn"] = "DN32"
    elif fault == "empty":
        row["presave"] = "empty"
    elif fault == "stage":
        dx["first"] = "write"
    elif fault == "reused":
        b["reverse"] = False
    elif fault == "absent":
        dx["exported"] = None
    else:
        row[fault] = None
    with pytest.raises(ValueError):
        direction_check(a, b)


def test_wrong_or_changed_receipt_rejected(tmp_path):
    from reopen_stage_capture import BASE, ROOT, digest, pin

    exe = tmp_path / "pid264_stages.exe"
    exe.write_bytes(b"mock, never run")
    meta = dict(tool=digest(exe), source=digest(ROOT / "examples/pid264_stages.rs"),
                head=BASE, cargo=digest(ROOT / "Cargo.lock"), engineering_approved=False,
                release=False, fresh=False)
    receipt = tmp_path / "program.json"
    receipt.write_text(json.dumps(meta))
    stamp = digest(receipt)
    assert pin(exe, stamp) == meta
    for key, val in (("head", "other"), ("source", "x"), ("cargo", "x"), ("release", True),
                     ("engineering_approved", True), ("fresh", True), ("tool", "x")):
        receipt.write_text(json.dumps(dict(meta, **{key: val})))
        with pytest.raises(ValueError):
            pin(exe, digest(receipt))
        with pytest.raises(ValueError):
            pin(exe, stamp)
    receipt.write_text(json.dumps(meta))
    exe.write_bytes(b"replaced")
    with pytest.raises(ValueError):
        pin(exe, stamp)


def test_different_rejects_masked_loss_or_extra_cold_difference():
    from reopen_stage_capture import different

    base = dict(rows=[dict(promoted="bound", repeated="bound", publication_delta=[],
                           formats=dict(dxf=dict(first=None), dwg=dict(first=None)))],
                repeat_equal=True, checks=dict(dxf=dict(read_equal=True), dwg=dict(write_equal=True)))
    assert not different(base)
    for key in ("promoted", "repeated", "publication_delta"):
        bad = deepcopy(base)
        bad["rows"][0][key] = "empty" if key != "publication_delta" else ["missing"]
        assert different(bad)
    bad = deepcopy(base)
    bad["checks"]["dxf"]["read_equal"] = False
    assert different(bad)
    bad = deepcopy(base)
    bad["rows"][0]["formats"]["dwg"]["first"] = "write"
    assert different(bad)


@pytest.mark.parametrize("fault", ["extra", "extra_dir", "extra_saved", "missing_xml", "wrong_kind",
                                    "lost_geometry", "missing_dwg", "extra_geometry"])
def test_known_round_layout_is_independent_of_the_received_manifest(tmp_path, fault):
    from reopen_stage_verify import check_layout

    for file in ("manifest.json", "summary.json", "build.json", "tools.json"):
        (tmp_path / file).touch()
    for kind in ("normal", "short", "tee", "root", "poly"):
        for reverse in ("0", "1"):
            case = tmp_path / (kind + "-" + reverse)
            (case / "saved").mkdir(parents=True)
            for name in ("case.dxf", "spec.json", "inputs.json", "written.json", "result.json",
                         "direct.xml", "promoted.xml", "dxf.xml", "dwg.xml", "saved/saved.dxf",
                         "saved/saved.dwg", "capture.json", "capture.process.json", "dwg.json",
                         "dwg.process.json", "dxf.json", "dxf.process.json"):
                (case / name).touch()
            if kind in ("normal", "short"):
                (case / "geometry.dxf").touch()
    check_layout(tmp_path)
    if fault == "extra":
        (tmp_path / "extra.txt").touch()
    elif fault == "extra_dir":
        (tmp_path / "root-1" / "unexpected").mkdir()
    elif fault == "extra_saved":
        (tmp_path / "root-1" / "saved" / "other.dwg").touch()
    elif fault == "extra_geometry":
        (tmp_path / "root-1" / "geometry.dxf").touch()
    elif fault == "wrong_kind":
        (tmp_path / "short-0").rename(tmp_path / "other")
    else:
        name = {"lost_geometry": "short-0/geometry.dxf", "missing_xml": "tee-1/dwg.xml",
                "missing_dwg": "normal-0/saved/saved.dwg"}[fault]
        (tmp_path / name).unlink()
    with pytest.raises(ValueError):
        check_layout(tmp_path)


@pytest.mark.parametrize("fault", ["ambiguous", "index", "unknown", "repeated", "direction"])
def test_connector_identity_is_not_the_order_of_xml_nodes(fault):
    from reopen_stages import connector_sources

    cfg = dict(plant="P01", drawing_name="Synthetic")
    probe = dict(recognized=[dict(entity_handle=10, start=[1, 2], end=[3, 4]),
                             dict(entity_handle=11, start=[5, 6], end=[7, 8])])
    first = audit.primary(cfg, "pipe_conn:1:1.000,2.000->3.000,4.000")
    second = audit.primary(cfg, "pipe_conn:0:5.000,6.000->7.000,8.000")
    model = {first: (audit.PIPE,), second: (audit.PIPE,)}
    assert connector_sources(model, probe, cfg) == {first: "A", second: "B"}
    if fault == "index":
        model[audit.primary(cfg, "pipe_conn:1:5.000,6.000->7.000,8.000")] = model.pop(second)
    elif fault == "repeated":
        probe["recognized"][1]["entity_handle"] = 10
    elif fault == "ambiguous":
        probe["recognized"][1].update(start=[1.0001, 2], end=[3, 4])
    elif fault == "direction":
        probe["recognized"][0].update(start=[3, 4], end=[1, 2])
    else:
        model["foreign"] = model.pop(first)
    with pytest.raises(ValueError):
        connector_sources(model, probe, cfg)
