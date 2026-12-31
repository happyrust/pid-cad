"""#244 synthetic cleaning tee and gauge root. No project drawing or PID seed."""

import json
import re
from xml.etree import ElementTree as ET

import pytest
from first_sheet_components import line_key, source_meetings
from first_sheet_ports import relations
from first_sheet_source import branches, bubbles, crossed, extract, one, require
from first_sheet_stages import author_ports, compare_link, dxf_table

# One vertical line has two independent owners. The 1 mm stem above the
# crossed body only locates the gauge. It is not a fourth process line.
TEE = [
    ((99, 104), (101, 104)),
    ((99, 104), (99, 102)),
    ((99, 102), (97, 102)),
    ((97, 102), (97, 100)),
    ((97, 100), (99, 100)),
    ((99, 100), (101, 100)),
    ((101, 100), (103, 100)),
    ((103, 100), (103, 102)),
    ((103, 102), (101, 102)),
    ((101, 102), (101, 104)),
]
ROOT = [
    ((99, 134), (101, 134)),
    ((99, 130), (101, 130)),
    ((99, 130), (101, 134)),
    ((99, 134), (101, 130)),
]
PIPES = {
    "left": ((97, 101), (65, 101)),
    "right": ((103, 101), (135, 101)),
    "up": ((100, 104), (100, 130)),
}
STEM = ((100, 134), (100, 135))
LINE = "100-FW-12345-A1"
LABELS = [((70, 102), 0), ((112, 102), 0), ((99, 111), 90)]


def draw(path, reverse=False, change=None):
    ezdxf = pytest.importorskip("ezdxf")
    require(not path.exists(), "synthetic output exists")
    doc = ezdxf.new("R2010", units=ezdxf.units.MM)
    ms = doc.modelspace()
    ids = {"gauge": ms.add_circle((100, 138), 3).dxf.handle}
    # A legacy loose line needs a process port or a valid nearby line label
    # before recover_fittings runs. Give each isolated arm the same service.
    for point, rotation in LABELS:
        ms.add_text(
            LINE,
            dxfattribs={"insert": point, "height": 1.2, "rotation": rotation},
        )
    for value, at, height in [
        ("PG", (99, 138.4), 1.2),
        ("321", (98.8, 136.4), 1.2),
        ("QT-123", (98, 97), 2),
        ("QT-123", (170, 62), 2),
        ("清管三通", (170, 59.5), 2),
    ]:
        h = ms.add_text(value, dxfattribs={"insert": at, "height": height}).dxf.handle
        if value == "QT-123":
            ids["drawing" if at == (98, 97) else "schedule"] = h

    strokes = {f"tee{i}": p for i, p in enumerate(TEE)}
    strokes.update({f"root{i}": p for i, p in enumerate(ROOT)})
    strokes.update(PIPES, stem=STEM)
    strokes.update(change or {})
    items = strokes.items()
    for key, path_points in (reversed(items) if reverse else items):
        if path_points:
            points = path_points[::-1] if reverse else path_points
            ids[key] = ms.add_line(*points).dxf.handle
    doc.saveas(path)
    return ids


def observe(path):
    texts, circles, lines, ink = extract(path)
    labels = [(t["at"], t["rotation"], t["text"]) for _, t in texts if line_key(t["text"])]
    expected = [(point, angle, LINE) for point, angle in LABELS]
    require(sorted(labels) == sorted(expected), "wrong source line labels")
    tee, root = branches(texts, lines, crossed(lines), bubbles(texts, circles))

    # The pilot observation records ten handles. Check the complete multiset of
    # expected strokes too, including the middle piece of the bottom edge.
    def strokes(paths):
        return sorted(sorted(pair) for pair in paths)

    contour = strokes(ink[h]["points"] for h in tee["outline"])
    require(contour == strokes(TEE), "damaged tee outline")
    return tee, root


def check_source(path, ids):
    """Freeze the source independently of pair-mode results and the stored table."""
    tee, root = observe(path)
    require(
        tee["tag"] == "QT-123"
        and tee["drawing"] == ids["drawing"]
        and tee["table"] == ids["schedule"]
        and root["gauge"] == ids["gauge"],
        "wrong source identity",
    )
    require(set(tee["outline"]) == {ids[f"tee{i}"] for i in range(10)}, "wrong tee strokes")
    actual = {s["handle"]: (s["near"], s["far"]) for s in tee["arms"]}
    require(actual == {ids[k]: p for k, p in PIPES.items()}, "wrong source arms")
    require(set(root["members"]) == {ids[f"root{i}"] for i in range(4)}, "wrong root strokes")
    for side, key, points in [("upper", "stem", STEM), ("lower", "up", PIPES["up"][::-1])]:
        hit = one(root["sides"][side]["adjacent"], "ambiguous root stroke")
        require((hit["handle"], hit["near"], hit["far"]) == (ids[key], *points), "wrong root arm")
    return tee, root


@pytest.mark.parametrize("reverse", [False, True])
def test_independent_contacts(tmp_path, reverse):
    path = tmp_path / "specialty.dxf"
    ids = draw(path, reverse)
    check_source(path, ids)


@pytest.mark.parametrize(
    "change, reason",
    [
        ({"tee5": None}, "cleaning tee evidence"),
        ({"tee5": ((99, 100), (100.8, 100))}, "damaged tee outline"),
        ({"tee5": TEE[4]}, "damaged tee outline"),
        ({"left": None}, "cleaning tee evidence"),
        ({"right": None}, "cleaning tee evidence"),
        ({"up": None}, "cleaning tee evidence"),
        ({"duplicate": ((97, 101), (85, 101))}, "cleaning tee evidence"),
        ({"left": ((97, 95), (97, 107))}, "cleaning tee evidence"),
        ({"right": ((103, 101), (110, 106))}, "cleaning tee evidence"),
        ({"right": ((103, 101), (104, 101))}, "cleaning tee evidence"),
        ({"left": ((97, 101), (105, 101))}, "cleaning tee evidence"),
        ({"root3": None}, "gauge root shape"),
        ({"stem": None}, "gauge root arms"),
        ({"stem": ((100, 134), (103, 135))}, "gauge root arms"),
        ({"stem": ((100, 134), (100, 134.6))}, "unrelated gauge stem"),
        ({"up": ((100, 104), (100, 129))}, "gauge root arms"),
        ({"duplicate": ((100, 130), (100, 120))}, "gauge root arms"),
    ],
)
def test_incomplete_or_competing_source(tmp_path, change, reason):
    path = tmp_path / "specialty.dxf"
    draw(path, change=change)
    with pytest.raises(ValueError, match=reason):
        observe(path)


def test_a_leader_and_a_crossing_do_not_steal_an_existing_arm(tmp_path):
    path = tmp_path / "nearby.dxf"
    ids = draw(path, change={"leader": ((103, 101), (110, 106)), "cross": ((80, 95), (80, 110))})
    tee, _ = observe(path)
    assert {arm["handle"] for arm in tee["arms"]} == {ids[k] for k in PIPES}
    _, _, _, ink = extract(path)
    assert source_meetings((80, 101), ink)["classification"] == "interior_crossing"


def test_four_ends_and_an_interior_stay_unresolved():
    strokes = [(0, 6), (-7, 0), (5, 0), (0, -3)]
    ink = {k: {"points": [(0, 0), p]} for k, p in enumerate(strokes)}
    ink["through"] = {"points": [(-4, -4), (4, 4)]}
    status = source_meetings((0, 0), ink)
    assert (status["classification"], status["end"], status["interior"]) == ("competing", 4, 1)


# Explicit contract for this synthetic XRecord only. The three face numbers
# here do not determine the numbering of a real tee in a published XML.
FACES = {"连接点1": "left", "连接点2": "right", "连接点3": "up"}


def table(ids):
    # Project the single labelled run, including both directions of registration.
    run = LINE + "-01"
    return {
        "pipe_lines": [dict(handle="A00", tag=LINE, runs=[run])],
        "pipe_runs": [
            dict(handle="A01", tag=run, line_tag=LINE, segments=[ids[k] for k in PIPES])
        ],
        "fittings": [
            {
                "handle": ids["tee0"],
                "run_tag": run,
                "fitting_type": "shape_cleaning_tee",
                "tag": "QT-123",
                "ports": {port: ids[name] for port, name in FACES.items()},
            },
            {
                "handle": ids["root0"],
                "run_tag": run,
                "fitting_type": "shape_gauge_root",
                "ports": {"连接点1": ids["up"], "连接点2": None},
            },
        ],
        "pipe_segments": [
            {
                "handle": ids[name],
                "run_tag": run,
                "start": {"point": PIPES[name][0], "peer": ids["tee0"] + ":" + port},
                "end": {
                    "point": PIPES[name][1],
                    "peer": ids["root0"] + ":连接点1" if name == "up" else None,
                },
            }
            for port, name in FACES.items()
        ],
    }


def check_table(data, ids):
    """Check both sides of each claim, then join to the independent LINE inventory."""
    owners = {ids["tee0"]: "tee", ids["root0"]: "root"}
    live = author_ports(data, owners)
    fittings = {row["handle"]: row for row in data["fittings"]}
    require(set(fittings) == set(owners), "unexpected fitting")
    for h, fitting in fittings.items():
        if h == ids["root0"]:
            require(fitting["fitting_type"] == "shape_gauge_root", "wrong gauge fitting")
            require(set(fitting["ports"]) == {"连接点1", "连接点2"}, "wrong root port set")
        elif h == ids["tee0"]:
            require(
                fitting["fitting_type"] == "shape_cleaning_tee" and fitting["tag"] == "QT-123",
                "wrong tee fitting",
            )
            require(set(fitting["ports"]) == set(FACES), "wrong tee port set")
    segments = data["pipe_segments"]
    require(len(segments) == 3, "process line count")
    for port, name in FACES.items():
        line = one((s for s in segments if s["handle"] == ids[name]), "wrong process line")
        a, b = PIPES[name]
        start, end = line["start"], line["end"]
        if tuple(end["point"]) == a:
            start, end = end, start
        require((tuple(start["point"]), tuple(end["point"])) == (a, b), "wrong span")
        require(start.get("peer") == ids["tee0"] + ":" + port, "wrong tee face")
        far = ids["root0"] + ":连接点1" if name == "up" else None
        require(end.get("peer") == far, "wrong far owner")
        for endpoint in (start, end):
            if endpoint.get("peer"):
                owner = endpoint["peer"].split(":")[0]
                require(fittings[owner]["run_tag"] == line["run_tag"], "wrong run")
    require(set(live["tee"]) == set(FACES) and set(live["root"]) == {"连接点1"}, "wrong ports")

    # Each arm in this DXF has its own identical label. An unlabelled run
    # can be legitimate elsewhere, but cannot account for this fixture.
    run = one(data.get("pipe_runs", []), "missing or duplicate run")
    require(
        run["tag"] and all(s["run_tag"] == run["tag"] for s in segments),
        "unregistered run",
    )
    host = one(data.get("pipe_lines", []), "missing or duplicate line")
    require(
        host["tag"] == run["line_tag"] == LINE and host["runs"] == [run["tag"]],
        "wrong line registration",
    )
    require(
        sorted(run["segments"]) == sorted(ids[k] for k in PIPES),
        "wrong registered segments",
    )
    # Promotion creates two new, distinct owner markers for this fresh input.
    used = {int(h, 16) for h in ids.values()}
    for record in (host, run):
        h = record.get("handle")
        require(isinstance(h, str) and re.fullmatch(r"[0-9a-fA-F]{1,16}", h), "bad owner marker")
        marker = int(h, 16)
        require(marker and marker not in used, "reused owner marker")
        used.add(marker)


@pytest.mark.parametrize("reverse", [False, True])
def test_stored_fixture_reopens_with_the_same_physical_arms(tmp_path, reverse):
    ezdxf = pytest.importorskip("ezdxf")
    source, saved = tmp_path / "source.dxf", tmp_path / "fixture.dxf"
    ids = draw(source, reverse)
    before = check_source(source, ids)
    assert dxf_table(source) is None
    t = table(ids)
    if reverse:
        t["fittings"].reverse()
        t["pipe_segments"].reverse()
        for s in t["pipe_segments"]:
            s["start"], s["end"] = s["end"], s["start"]
    doc = ezdxf.readfile(source)
    extension = doc.modelspace().block_record.new_extension_dict()
    rec = extension.add_xrecord("PID_AUTHOR_TOPOLOGY")
    raw = json.dumps(t, ensure_ascii=False)
    tags = ["kind=graph_data", "key=PID_AUTHOR_TOPOLOGY"]
    tags.extend(f"part={i}:{raw[k:k + 100]}" for i, k in enumerate(range(0, len(raw), 100)))
    rec.reset([(1, value) for value in tags])
    doc.saveas(saved)
    assert check_source(saved, ids) == before
    restored = dxf_table(saved)
    assert restored == json.loads(raw)
    check_table(restored, ids)


def test_moved_source_and_swapped_handle_cannot_borrow_a_valid_table(tmp_path):
    path = tmp_path / "changed.dxf"
    ids = draw(path, change={"left": ((97, 101), (64, 101))})
    check_table(table(ids), ids)
    with pytest.raises(ValueError, match="wrong source arms"):
        check_source(path, ids)
    path = tmp_path / "original.dxf"
    ids = draw(path)
    ids["left"], ids["right"] = ids["right"], ids["left"]
    with pytest.raises(ValueError, match="wrong source arms"):
        check_source(path, ids)


def test_reciprocal_but_crossed_assignment(tmp_path):
    ids = draw(tmp_path / "swap.dxf")
    t = table(ids)
    t["fittings"][0]["ports"].update({"连接点1": ids["right"], "连接点2": ids["left"]})
    left, right, _ = t["pipe_segments"]
    left["start"]["peer"], right["start"]["peer"] = right["start"]["peer"], left["start"]["peer"]
    with pytest.raises(ValueError, match="wrong tee face"):
        check_table(t, ids)


def test_synchronized_loss(tmp_path):
    ids = draw(tmp_path / "loss.dxf")
    t = table(ids)
    t["fittings"][0]["ports"]["连接点3"] = None
    t["fittings"][1]["ports"]["连接点1"] = None
    t["pipe_segments"].pop()
    with pytest.raises(ValueError, match="process line count"):
        check_table(t, ids)


def test_wrong_bridge_with_the_original_tee_tip_and_root_claim(tmp_path):
    ids = draw(tmp_path / "bridge.dxf")
    t = table(ids)
    t["pipe_segments"][2]["end"]["point"] = (100, 134)
    with pytest.raises(ValueError, match="wrong span"):
        check_table(t, ids)


def test_root_keeps_its_own_run(tmp_path):
    ids = draw(tmp_path / "host.dxf")
    t = table(ids)
    t["fittings"][1]["run_tag"] = "unrelated"
    with pytest.raises(ValueError, match="wrong run"):
        check_table(t, ids)


def test_reused_line_cannot_replace_another_arm(tmp_path):
    ids = draw(tmp_path / "reused.dxf")
    t = table(ids)
    t["fittings"][0]["ports"]["连接点3"] = ids["right"]
    t["fittings"][1]["ports"]["连接点1"] = ids["right"]
    t["pipe_segments"][2]["handle"] = ids["right"]
    with pytest.raises(ValueError, match="wrong process line"):
        check_table(t, ids)


def test_no_return_link_or_stolen_root_slot(tmp_path):
    ids = draw(tmp_path / "peer.dxf")
    t = table(ids)
    t["pipe_segments"][2]["end"]["peer"] = None
    with pytest.raises(ValueError, match="missing reciprocal binding"):
        check_table(t, ids)
    t = table(ids)
    t["pipe_segments"][1]["end"]["peer"] = ids["root0"] + ":连接点1"
    with pytest.raises(ValueError, match="reused fitting port"):
        check_table(t, ids)


def check_recognition(symbols, ids):
    """Pair-mode symbol inventory for this drawing, before any author claims."""
    gauge = one((s for s in symbols if s["layer"] == "bubble"), "missing gauge")
    require(
        gauge["sppid_class"] == "PIDInstrument"
        and gauge["tag"] == "PG-321"
        and gauge["entity_handle"] == int(ids["gauge"], 16),
        "wrong gauge",
    )
    # Anchor and member can refer to the same stroke inside one symbol.
    # No other symbol owns that stroke or any of the three process lines.
    reserved = {int(ids[k], 16): None for k in PIPES}
    reserved[int(ids["gauge"], 16)] = gauge
    for layer, kind, body, points in [
        ("cleaning-tee", "PIDPipingComponent", "tee", [(97, 101), (103, 101), (100, 104)]),
        ("root-valve", "PIDInlineInstrument", "root", [(100, 130), (100, 134)]),
    ]:
        item = one((s for s in symbols if s["layer"] == layer), "missing or competing body")
        count = 10 if body == "tee" else 4
        members = [int(ids[body + str(i)], 16) for i in range(count)]
        reserved.update(dict.fromkeys(members, item))
        require(item["sppid_class"] == kind, "wrong class")
        require(item["entity_handle"] == int(ids[body + "0"], 16), "wrong anchor")
        require(sorted(item["member_handles"]) == sorted(members), "wrong members")
        require([tuple(p) for p in item["ports"]] == points, "wrong recognized ports")
        if body == "tee":
            reserved[int(ids["drawing"], 16)] = item
            require(
                item["tag"] == "QT-123" and item["tag_handles"] == [int(ids["drawing"], 16)],
                "wrong tee label",
            )

    for symbol in symbols:
        claims = [symbol.get("entity_handle"), *symbol.get("member_handles", [])]
        claims.extend(symbol.get("tag_handles", []))
        require(all(reserved.get(h, symbol) is symbol for h in claims), "shared source")


def check_xml(xml):
    """A single tee-to-root bridge and two open runs. XML alone has no XY evidence."""
    root = ET.fromstring(xml)
    kinds, names, items = {}, {}, {}
    for item in root:
        if item.find("IObject") is None and item.tag not in {
            "PIDPipingComponent",
            "PIDInlineInstrument",
            "PIDPipingConnector",
            "PIDPipingPort",
            "PIDPipeline",
            "PIDPipingBranchPoint",
            "PIDBranchPoint",
        }:
            continue
        identity = one(item.findall("IObject"), "bad identity")
        uid = identity.get("UID", "").strip()
        require(uid and uid not in kinds, "duplicate identity")
        kinds[uid], names[uid], items[uid] = item.tag, identity.get("Name"), item
    edges = [(e.get("DefUID"), e.get("UID1"), e.get("UID2")) for e in root.findall("Rel/IRel")]
    owners, usage, ends, lines = relations({"kinds": kinds, "edges": edges})
    tee = one((u for u, k in kinds.items() if k == "PIDPipingComponent"), "missing tee")
    valve = one((u for u, k in kinds.items() if k == "PIDInlineInstrument"), "missing root")
    runs = {u for u, k in kinds.items() if k == "PIDPipingConnector"}
    require(names[tee] == "QT-123" and len(runs) == 3, "wrong tee or line count")
    require(
        not any(k in {"PIDPipingBranchPoint", "PIDBranchPoint"} for k in kinds.values()),
        "unexpected junction",
    )
    pipeline = one((u for u, k in kinds.items() if k == "PIDPipeline"), "wrong pipeline count")
    require(
        line_key(names[pipeline]) == LINE and lines == dict.fromkeys(runs, pipeline),
        "wrong pipeline",
    )
    # BOM takes a nonblank ItemTag before Name. A matching Name alone
    # must not conceal a conflicting material identity on the same UID.
    for uid in (tee, pipeline):
        for plant in items[uid].findall("IPlantItem"):
            raw = plant.get("ItemTag", "").strip()
            if not raw:
                continue
            tag = raw.rstrip("-")
            if uid == tee:
                require("".join(tag.split()).upper() == names[tee], "wrong tee material tag")
            else:
                require(line_key(tag) == LINE, "wrong pipeline material tag")
    require(set(owners) == set(usage) and len(owners) == len(ends) == 4, "missing end or tap")
    arms = [p for p in owners if owners[p] == tee]
    root_port = one((p for p in owners if owners[p] == valve), "missing root port")
    require(sorted(names[p] or "" for p in arms) == ["1", "2", "3"], "wrong tee numbers")
    require(names[root_port] == "1", "wrong root number")
    require({usage[p][1] for p in arms} == runs, "loop or wrong bridge")
    role, run = usage[root_port]
    opposite = "End2" if role == "End1" else "End1"
    require(ends.get((run, opposite)) in arms, "missing opposite end")


# Independent projections of a pair-mode report. Neither is product output.
def symbols(ids):
    return [
        dict(
            layer="cleaning-tee",
            sppid_class="PIDPipingComponent",
            entity_handle=int(ids["tee0"], 16),
            tag="QT-123",
            tag_handles=[int(ids["drawing"], 16)],
            member_handles=[int(ids[f"tee{i}"], 16) for i in range(10)],
            ports=[p[0] for p in PIPES.values()],
        ),
        dict(
            layer="root-valve",
            sppid_class="PIDInlineInstrument",
            entity_handle=int(ids["root0"], 16),
            member_handles=[int(ids[f"root{i}"], 16) for i in range(4)],
            ports=[PIPES["up"][1], STEM[0]],
        ),
        dict(
            layer="bubble",
            sppid_class="PIDInstrument",
            tag="PG-321",
            entity_handle=int(ids["gauge"], 16),
        ),
    ]


def test_recognition_is_distinct_from_connected_ends(tmp_path):
    ids = draw(tmp_path / "source.dxf")
    data = symbols(ids)
    check_recognition(data[::-1], ids)
    for i, bad in [
        (0, {"ports": data[0]["ports"][:2]}),
        (0, {"member_handles": data[0]["member_handles"][:-1] + [int(ids["left"], 16)]}),
        (0, {"tag_handles": [int(ids["schedule"], 16)]}),
        (1, {"ports": data[1]["ports"][::-1]}),
        (1, {"entity_handle": int(ids["stem"], 16)}),
        (2, {"tag": "PG-322"}),
    ]:
        changed = list(data)
        changed[i] = dict(data[i], **bad)
        with pytest.raises(ValueError):
            check_recognition(changed, ids)


XML = """<Container>
<PIDPipingComponent><IObject UID="T" Name="QT-123"/></PIDPipingComponent>
<PIDInlineInstrument><IObject UID="R"/></PIDInlineInstrument>
<PIDPipeline><IObject UID="L" Name="100 mm-FW-12345-A1"/></PIDPipeline>
<PIDPipingConnector><IObject UID="H"/></PIDPipingConnector>
<PIDPipingConnector><IObject UID="I"/></PIDPipingConnector>
<PIDPipingConnector><IObject UID="J"/></PIDPipingConnector>
<PIDPipingPort><IObject UID="A" Name="2"/></PIDPipingPort>
<PIDPipingPort><IObject UID="B" Name="3"/></PIDPipingPort>
<PIDPipingPort><IObject UID="C" Name="1"/></PIDPipingPort>
<PIDPipingPort><IObject UID="D" Name="1"/></PIDPipingPort>
<Rel><IRel DefUID="PipingConnectors" UID1="H" UID2="L"/></Rel>
<Rel><IRel DefUID="PipingConnectors" UID1="I" UID2="L"/></Rel>
<Rel><IRel DefUID="PipingConnectors" UID1="J" UID2="L"/></Rel>
<Rel><IRel DefUID="PipingPortComposition" UID1="A" UID2="T"/></Rel>
<Rel><IRel DefUID="PipingPortComposition" UID1="B" UID2="T"/></Rel>
<Rel><IRel DefUID="PipingPortComposition" UID1="C" UID2="T"/></Rel>
<Rel><IRel DefUID="PipingPortComposition" UID1="D" UID2="R"/></Rel>
<Rel><IRel DefUID="PipingEnd1Conn" UID1="A" UID2="H"/></Rel>
<Rel><IRel DefUID="PipingEnd2Conn" UID1="B" UID2="I"/></Rel>
<Rel><IRel DefUID="PipingEnd1Conn" UID1="C" UID2="J"/></Rel>
<Rel><IRel DefUID="PipingEnd2Conn" UID1="D" UID2="J"/></Rel>
</Container>"""


def test_publication_preserves_owners_without_assuming_tee_number_order():
    check_xml(XML)
    reordered = ET.fromstring(XML)
    reordered[:] = list(reordered)[::-1]
    check_xml(ET.tostring(reordered))
    swapped = XML.replace("End1", "Other").replace("End2", "End1").replace("Other", "End2")
    check_xml(swapped)
    for a, b in [
        ('UID1="D" UID2="R"', 'UID1="D" UID2="T"'),
        ('UID1="B" UID2="I"', 'UID1="B" UID2="J"'),
        ('UID="D" Name="1"', 'UID="C" Name="1"'),
        ('UID1="C" UID2="J"', 'UID1="D" UID2="J"'),
        ('UID="D" Name="1"', 'UID="D" Name="2"'),
        ('Name="3"', 'Name="2"'),
        ("PipingEnd2Conn", "PipingTapOrFitting"),
        ("End2Conn", "End1Conn"),
        ("PIDPipingComponent", "PIDPipingBranchPoint"),
    ]:
        assert a in XML
        with pytest.raises(ValueError):
            check_xml(XML.replace(a, b))


def check_pair(result, ids):
    """Manual pid_first_stage pair follow-up. Keep all four stages independent."""

    def recognized():
        require(result["units_per_mm"] == 1, "wrong scale")
        check_recognition(result["symbols"], ids)
        lines = result["recognized"]
        require(len(lines) == 3, "unexpected process line inventory")
        for name, ends in PIPES.items():
            rows = (s for s in lines if s.get("entity_handle") == int(ids[name], 16))
            row = one(rows, "missing or repeated source line")
            require(compare_link(ends, [row["start"], row["end"]]), "wrong source span")

    def published(path):
        check_xml(result[path + "_xml"])
        stats = result[path]
        require(
            stats["piping_ports"] == stats["endpoint_connections"] == 4
            and stats["piping_connectors"] == 3
            and stats["pipelines"] == 1
            and stats["piping_branch_points"] == 0,
            "inconsistent synthesis counts",
        )

    problems = {}
    for name, check in [
        ("recognition", recognized),
        ("direct", lambda: published("direct")),
        ("table", lambda: check_table(result["topology"], ids)),
        ("author", lambda: published("author")),
    ]:
        try:
            check()
        except (ValueError, KeyError, TypeError, ET.ParseError) as error:
            problems[name] = str(error) or type(error).__name__
    return problems


def test_split_bridge_with_four_legitimate_endpoint_roles():
    # Keep all four port claims and their numbers, but route two tee arms
    # to the same connector and leave the valve on an unrelated connector.
    wrong = XML.replace('UID1="C" UID2="J"', 'UID1="C" UID2="I"')
    with pytest.raises(ValueError, match="loop or wrong bridge"):
        check_xml(wrong)


def test_missing_author_links_stay_visible_with_unchanged_xml(tmp_path):
    ids = draw(tmp_path / "control.dxf")
    stats = dict(
        pipelines=1,
        piping_ports=4,
        endpoint_connections=4,
        piping_connectors=3,
        piping_branch_points=0,
    )
    control = dict(
        units_per_mm=1,
        symbols=symbols(ids),
        recognized=[
            dict(start=b, end=a, entity_handle=int(ids[k], 16))
            for k, (a, b) in PIPES.items()
        ],
        topology=table(ids),
        direct_xml=XML,
        author_xml=XML,
        direct=dict(stats),
        author=dict(stats),
    )
    assert check_pair(control, ids) == {}
    for item in control["topology"]["fittings"]:
        item["ports"] = {"连接点1": None, "连接点2": None}
    for line in control["topology"]["pipe_segments"]:
        for end in ("start", "end"):
            line[end]["peer"] = None
    assert check_pair(control, ids) == {"table": "wrong tee port set"}
    control["author_xml"] = XML.replace("PipingEnd1Conn", "PipingTapOrFitting")
    assert set(check_pair(control, ids)) == {"table", "author"}
    control["recognized"][0]["entity_handle"] = int(ids["stem"], 16)
    assert set(check_pair(control, ids)) == {"recognition", "table", "author"}
    control["direct"]["piping_connectors"] = 2
    assert set(check_pair(control, ids)) == {"recognition", "direct", "table", "author"}


@pytest.mark.parametrize("reverse", [False, True])
def test_same_wrong_host_on_both_ends(tmp_path, reverse):
    ids = draw(tmp_path / "host.dxf", reverse)
    t = table(ids)
    for row in t["pipe_segments"] + t["fittings"]:
        row["run_tag"] = "other"
    with pytest.raises(ValueError, match="unregistered run"):
        check_table(t, ids)


@pytest.mark.parametrize("reverse", [False, True])
def test_run_registration_must_return_to_the_three_source_lines(tmp_path, reverse):
    ids = draw(tmp_path / "registered.dxf", reverse)
    t = table(ids)
    t["pipe_runs"] = [dict(tag="other", line_tag="other", segments=[ids["left"]])]
    with pytest.raises(ValueError, match="unregistered run"):
        check_table(t, ids)


@pytest.mark.parametrize("reverse", [False, True])
def test_other_symbols_cannot_claim_the_root_or_its_arms(tmp_path, reverse):
    ids = draw(tmp_path / "borrow.dxf", reverse)
    tee, root, gauge = symbols(ids)
    for extra in [
        dict(root, layer="other", sppid_class="PIDPipingComponent"),
        dict(layer="other", entity_handle=int(ids["left"], 16)),
        dict(layer="other", entity_handle=int(ids["gauge"], 16)),
    ]:
        with pytest.raises(ValueError, match="shared source"):
            check_recognition([extra, tee, root, gauge], ids)
    for key in ("root0", "root3", "tee5", "up", "right", "left", "drawing"):
        with pytest.raises(ValueError, match="shared source"):
            check_recognition([tee, root, dict(gauge, tag_handles=[int(ids[key], 16)])], ids)
        stolen = dict(gauge, member_handles=[int(ids["gauge"], 16), int(ids[key], 16)])
        with pytest.raises(ValueError, match="shared source"):
            check_recognition([tee, root, stolen], ids)


def test_publication_distinguishes_shared_names_from_reused_uids():
    gauge = '<PIDInstrument><IObject UID="N" Name="QT-123"/></PIDInstrument>'
    control = XML.replace("</Container>", gauge + "</Container>")
    check_xml(control)
    check_xml(XML.replace("<Rel>", '<Rel><IObject UID="rel01"/>', 1))
    with pytest.raises(ValueError, match="duplicate identity"):
        check_xml(XML.replace("<Rel>", '<Rel><IObject UID="T"/>', 1))
    with pytest.raises(ValueError, match="duplicate identity"):
        check_xml(control.replace('UID="N"', 'UID="T"'))


def test_tee_material_tag_cannot_contradict_its_name():
    control = XML.replace(
        "<PIDPipingComponent>", '<PIDPipingComponent><IPlantItem ItemTag="QT-123"/>'
    )
    check_xml(control)
    check_xml(control.replace('ItemTag="QT-123"', 'ItemTag=" qt-123- "'))
    check_xml(control.replace('ItemTag="QT-123"', 'ItemTag=" "'))
    with pytest.raises(ValueError, match="wrong tee material tag"):
        check_xml(control.replace('ItemTag="QT-123"', 'ItemTag="ZZ-000"'))


def test_publication_rejects_a_different_pipeline():
    check_xml(XML.replace("100 mm-", "100-"))
    control = XML.replace("<PIDPipeline>", f'<PIDPipeline><IPlantItem ItemTag="{LINE}"/>')
    check_xml(control)
    with pytest.raises(ValueError, match="wrong pipeline material tag"):
        check_xml(control.replace(f'ItemTag="{LINE}"', 'ItemTag="100-FW-12346-A1"'))
    with pytest.raises(ValueError, match="wrong pipeline"):
        check_xml(XML.replace("FW-12345", "FW-12346"))


def test_publication_requires_all_three_connectors_on_the_same_line():
    link = '<Rel><IRel DefUID="PipingConnectors" UID1="H" UID2="L"/></Rel>'
    other = '<PIDPipeline><IObject UID="X" Name="100 mm-FW-12346-A1"/></PIDPipeline>'
    assert link in XML
    for replacement in ("", link * 2, other + link.replace('UID2="L"', 'UID2="X"')):
        with pytest.raises(ValueError):
            check_xml(XML.replace(link, replacement))


def test_relabelled_source_cannot_reuse_the_frozen_host(tmp_path):
    ezdxf = pytest.importorskip("ezdxf")
    path = tmp_path / "labels.dxf"
    ids = draw(path)
    doc = ezdxf.readfile(path)
    label = next(t for t in doc.modelspace().query("TEXT") if t.dxf.text == LINE)
    label.dxf.text = "100-FW-12346-A1"
    changed = tmp_path / "other.dxf"
    doc.saveas(changed)
    with pytest.raises(ValueError, match="source line labels"):
        check_source(changed, ids)


def test_line_run_and_segments_must_agree_with_the_source(tmp_path):
    ids = draw(tmp_path / "owners.dxf")
    t = table(ids)
    t["pipe_runs"][0]["segments"].reverse()
    check_table(t, ids)
    for key in ("pipe_runs", "pipe_lines"):
        for rows in ([], t[key] * 2):
            with pytest.raises(ValueError):
                check_table(dict(t, **{key: rows}), ids)
    for segments in ([ids["left"]] * 3, [ids["left"], ids["right"]], list(ids.values())):
        bad = dict(t["pipe_runs"][0], segments=segments)
        with pytest.raises(ValueError):
            check_table(dict(t, pipe_runs=[bad]), ids)
    t["pipe_lines"][0]["runs"] = []
    with pytest.raises(ValueError):
        check_table(t, ids)
    t = table(ids)
    t["pipe_runs"][0]["line_tag"] = t["pipe_lines"][0]["tag"] = "100-FW-12346-A1"
    with pytest.raises(ValueError):
        check_table(t, ids)


def test_owner_markers_cannot_reuse_a_source_or_each_other(tmp_path):
    ids = draw(tmp_path / "markers.dxf")
    t = table(ids)
    for key, other in [("pipe_lines", "pipe_runs"), ("pipe_runs", "pipe_lines")]:
        for h in ("", "0", ids["left"], ids["root0"], t[other][0]["handle"].lower()):
            row = dict(t[key][0], handle=h)
            with pytest.raises(ValueError, match="owner marker"):
                check_table(dict(t, **{key: [row]}), ids)


def test_nonblank_material_tag_cannot_normalize_to_no_bom_row():
    with pytest.raises(ValueError, match="wrong tee material tag"):
        check_xml(
            XML.replace("<PIDPipingComponent>", '<PIDPipingComponent><IPlantItem ItemTag="---"/>')
        )
