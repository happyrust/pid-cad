"""Synthetic controls for the station-level #241 audit. No pilot material."""

from copy import deepcopy

import pytest
from first_sheet_stages import (
    admission,
    author_ports,
    compare_link,
    plotted_strokes,
    read_parts,
    source_join,
)


def stroke(length=1.5, layer="PIPE", handle=10):
    return {
        "start": [0, 0],
        "end": [length, 0],
        "layer": layer,
        "entity_handle": handle,
    }


def test_author_length_gate_and_member_exclusion_are_independent():
    for scale in [0.5, 1.0, 5.0]:
        assert admission(stroke(1.999 * scale), scale, ["pipe"], set()) == "short"
        assert admission(stroke(2.0 * scale), scale, ["pipe"], set()) == "eligible"
        assert admission(stroke(2.001 * scale), scale, ["pipe"], {10}) == "member"
    assert admission(stroke(layer="signal"), 1, ["PIPE"], set()) == "layer"
    assert admission(stroke(layer="PIPE_NEW"), 1, ["PIPE"], set()) == "short"
    for bad in (float("nan"), 0, -1):
        with pytest.raises(ValueError):
            admission(stroke(), bad, ["PIPE"], set())


def test_unbound_ink_never_counts_as_a_valve_model():
    p = [[0, 0], [1.5, 0]]
    assert compare_link(p, p[::-1])
    assert not compare_link(p, [[0, 0], [1, 0], [1.5, 0]])
    assert not compare_link(p, [[0, 0], [1.5011, 0]])
    assert plotted_strokes(p, {"g": p}, {}) == "unbound"
    assert plotted_strokes(p, {"g": p[::-1]}, {"g": {"role": "Connector"}}) == "bound"
    assert plotted_strokes(p, {}, {}) == "missing"
    for lines, attrs in [({"a": p, "b": p}, {}), ({"g": p}, {"g": {"role": "Symbol"}})]:
        with pytest.raises(ValueError):
            plotted_strokes(p, lines, attrs)


def test_endpoints_must_refer_back_to_the_same_fitting_and_port():
    t = {
        "fittings": [{"handle": "1", "ports": {"p": "A", "q": None}}],
        "pipe_segments": [
            {
                "handle": "A",
                "start": {"peer": "1:p", "point": [0, 0]},
                "end": {"point": [1, 0]},
            }
        ],
    }
    assert author_ports(t, {"1": "V01"}) == {"V01": {"p": [0, 0]}}
    for bad in ("2:p", "1:q", None):
        x = deepcopy(t)
        x["pipe_segments"][0]["start"]["peer"] = bad
        with pytest.raises(ValueError):
            author_ports(x, {"1": "V01"})
    x = deepcopy(t)
    x["pipe_segments"].append(x["pipe_segments"][0])
    with pytest.raises(ValueError):
        author_ports(x, {"1": "V01"})
    t["pipe_segments"].append(
        {"handle": "A", "start": {"point": [1, 0]}, "end": {"point": [2, 0]}}
    )
    assert author_ports(t, {"1": "V01"})["V01"]["p"] == [0, 0]


def test_truncated_and_reordered_author_chunks_are_rejected():
    header = ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"]
    parts = ['part=0:{"pipe_', 'part=1:segments": []}']
    assert read_parts(header + parts)["pipe_segments"] == []
    for bad in [parts[::-1], parts[:1], parts + parts, ["part=3:{}"]]:
        with pytest.raises(ValueError):
            read_parts(header + bad)
    with pytest.raises(ValueError):
        read_parts(header + ['{"pipe_segments":[],"pipe_segments":[]}'])


def test_candidate_must_be_shared_by_the_two_physical_sides():
    p = [[0, 0], [1.5, 0]]
    a = {"handle": "A", "near": p[0], "far": p[1]}
    b = {"handle": "A", "near": p[1], "far": p[0]}
    assert source_join([a], [b], p) == "A"
    for wrong in [[], [dict(b, handle="B")], [dict(b, far=[0, 1])], [b, b]]:
        with pytest.raises(ValueError):
            source_join([a], wrong, p)


def test_detect_first_loss_and_keep_nonunique_observations_unresolved():
    from first_sheet_stages import trace_span

    p = {"path": [[0, 0], [1.5, 0]], "handle": "A"}
    obs = {
        "lines": [{"handle": "A", "start": [0, 0], "end": [1.5, 0]}],
        "authors": [],
        "table": {"pipe_segments": []},
    }
    q = {
        "before": obs,
        "after": obs,
        "symbols": [],
        "units_per_mm": 1,
        "pipe_layers": ["PIPE"],
        "recognized": [stroke()],
    }
    assert trace_span(p, q)["first"] == "length"
    assert trace_span(p, dict(q, recognized=[]))["first"] == "recognition"
    assert trace_span(p, dict(q, recognized=[stroke(layer="dash")]))["first"] == "layer"
    assert (
        trace_span(p, dict(q, symbols=[{"member_handles": [10]}]))["first"]
        == "unresolved"
    )
    assert (
        trace_span(p, dict(q, recognized=[stroke(handle=12)]))["first"] == "unresolved"
    )
    with pytest.raises(ValueError):
        trace_span(p, dict(q, recognized=[stroke(), stroke()]))
    kept = dict(
        obs,
        table={
            "pipe_segments": [
                {"handle": "A", "start": {"point": [1.5, 0]}, "end": {"point": [0, 0]}}
            ]
        },
    )
    assert trace_span(p, dict(q, after=kept))["first"] == "retained"


def test_replay_does_not_prove_author_topology():
    from first_sheet_stages import matched_sides

    sig = {"V01.upper": {"tip": [2, 3], "port": "连接点2"}}
    export = {
        "alignment": {
            "rows": [
                {
                    "id": "V01",
                    "side": "upper",
                    "path": [[2, 3], [2, 8]],
                    "binding": {"port_number": "2", "role": "End1"},
                },
                {
                    "id": "V02",
                    "side": "left",
                    "path": [[1, 2], [0, 2]],
                    "binding": {"port_number": "1", "role": "End2"},
                },
            ]
        }
    }
    assert matched_sides(sig, export) == {"only_table": [], "only_export": ["V02.left"]}
    export["alignment"]["rows"][0]["binding"]["role"] = "End2"
    assert matched_sides(sig, export)["only_export"] == ["V02.left"]
    export["alignment"]["rows"][0]["binding"]["port_number"] = "1"
    with pytest.raises(ValueError):
        matched_sides(sig, export)


def test_missing_port_reverse_direction_is_rejected_even_with_shared_handles():
    from first_sheet_stages import author_ports

    a = {"handle": "A", "ports": {"p": None}}
    b = {
        "handle": "P",
        "start": {"peer": "A:p", "point": [1, 0]},
        "end": {"point": [2, 0]},
    }
    with pytest.raises(ValueError):
        author_ports({"fittings": [a], "pipe_segments": [b]}, {"A": "V01"})
    with pytest.raises(ValueError):
        author_ports({"fittings": [a, a], "pipe_segments": []}, {"A": "V01"})


def test_two_blocks_have_distinct_ports_and_a_single_reversible_source(tmp_path):
    ezdxf = pytest.importorskip("ezdxf")
    from first_sheet_pair import make

    for reverse in (False, True):
        path = tmp_path / f"pair-{reverse}.dxf"
        h, tips = make(path, 1.5, reverse)
        doc = ezdxf.readfile(path)
        space = doc.modelspace()
        assert len(space.query("INSERT")) == len(space.query("TEXT")) == 2
        assert len(space.query("LINE")) == 1
        assert len(doc.blocks.get("BALL VALVE TYPE 2").query("POINT")) == 2
        steps = [
            tuple(doc.entitydb[h].dxf.start)[:2],
            tuple(doc.entitydb[h].dxf.end)[:2],
        ]
        assert steps == (tips[::-1] if reverse else tips)
        with pytest.raises(ValueError):
            make(path, 1.5, reverse)


def test_synthetic_probe_must_not_accept_nonfinite_length(tmp_path):
    pytest.importorskip("ezdxf")
    from first_sheet_pair import make

    for length in [0, -1, float("nan"), float("inf")]:
        with pytest.raises(ValueError):
            make(tmp_path / "case.dxf", length)


def test_synthetic_xml_needs_two_distinct_owners_and_both_connector_roles():
    from first_sheet_pair import xml_sides

    valves = """<PIDPipingComponent><IObject UID="L" Name="BV12340A"/></PIDPipingComponent>
    <PIDPipingComponent><IObject UID="R" Name="BV12341A"/></PIDPipingComponent>"""
    body = """<PIDPipingConnector><IObject UID="C"/></PIDPipingConnector>
    <PIDPipingPort><IObject UID="A" Name="2"/></PIDPipingPort>
    <PIDPipingPort><IObject UID="B" Name="1"/></PIDPipingPort>
    <Rel><IRel DefUID="PipingPortComposition" UID1="A" UID2="L"/></Rel>
    <Rel><IRel DefUID="PipingPortComposition" UID1="B" UID2="R"/></Rel>
    <Rel><IRel DefUID="PipingEnd1Conn" UID1="A" UID2="C"/></Rel>
    <Rel><IRel DefUID="PipingEnd2Conn" UID1="B" UID2="C"/></Rel>"""
    empty = f"<Container>{valves}</Container>"
    valid = f"<Container>{valves}{body}</Container>"
    assert xml_sides(empty, 0) == {}
    assert xml_sides(valid, 1) == {"BV12340A": "2", "BV12341A": "1"}
    assert xml_sides(
        valid.replace("End1", "End3").replace("End2", "End1").replace("End3", "End2"), 1
    ) == xml_sides(valid, 1)
    for bad in [
        valid.replace('UID2="L"', 'UID2="R"'),
        valid.replace('UID2="C"', 'UID2="X"'),
        valid.replace("End1", "End2"),
        valid.replace('UID1="B" UID2="C"', 'UID1="A" UID2="C"'),
        valid.replace('Name="2"', 'Name="1"'),
        valid.replace('UID="B"', 'UID="A"'),
        valid.replace('UID="C"', 'UID="R"'),
        valid.replace('Name="BV12341A"', 'Name="BV12340A"'),
        valid.replace("PipingPortComposition", "wrong"),
        empty,
    ]:
        with pytest.raises(ValueError):
            xml_sides(bad, 1)
    with pytest.raises(ValueError):
        xml_sides(valid, 0)


def test_line_inventory_requires_full_multiset_including_repeated_handles():
    from first_sheet_stages import inventory

    a = stroke(3)
    b = {"start": [1, 0], "end": [5, 0], "entity_handle": 10, "layer": "PIPE"}
    seg = {"handle": "A", "start": {"point": [0, 0]}, "end": {"point": [3, 0]}}
    seg2 = {"handle": "A", "start": {"point": [1, 0]}, "end": {"point": [5, 0]}}
    p = {
        "symbols": [],
        "recognized": [a, b, stroke(1.5, handle=21)],
        "units_per_mm": 1,
        "pipe_layers": ["PIPE"],
        "after": {"table": {"pipe_segments": [seg2, seg]}},
    }
    assert inventory(p) == {"eligible": 2, "short": 1}
    for bad in [[seg, seg], [seg], [seg, dict(seg2, handle="B")], [seg, seg2, seg]]:
        p["after"]["table"]["pipe_segments"] = bad
        with pytest.raises(ValueError):
            inventory(p)
    with pytest.raises(ValueError):
        inventory(dict(p, recognized=[stroke(1.5)]))
