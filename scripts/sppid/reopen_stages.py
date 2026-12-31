"""#264 F2 stage checks for isolated synthetic controls only."""
from collections import Counter
import math

from audit_reopen_ports import COMPONENT, load, network, only, pair, require, unique
from reopen_stage_build import BASE, JOINT
from first_sheet_stages import admission, author_ports, member_handles


def check_short(probe, pair, handles, members):
    """Allow only a pinned stroke between two distinct, reciprocal valve faces."""
    h, path = pair["handle"], pair["path"]
    require(len(path) == len(pair["ends"]) == 2 and math.dist(*path) > 0, "bad pair")
    names = unique((name, key) for key, name in handles.items())
    graph = probe["after"]["table"]
    live = author_ports(graph, handles)
    authors = unique((a["handle"], a) for a in probe["after"]["authors"])
    require(h in authors and authors[h]["role"] == "pipe_segment"
            and authors[h]["type"] == "PIPE_SEGMENT" and int(h, 16) not in members,
            "unowned or borrowed stroke")
    row = only(s for s in probe["recognized"] if s.get("entity_handle") == int(h, 16))
    require(admission(row, probe["units_per_mm"], probe["pipe_layers"], members) == "short",
            "not a short stroke")
    drawn = [row["start"], row["end"]]
    require(drawn == path or drawn == path[::-1], "wrong short geometry")
    for snapshot in (probe["before"], probe["after"]):
        line = only(s for s in snapshot["lines"] if s["handle"] == h)
        require([line["start"], line["end"]] == drawn, "changed stroke")
    segment = only(s for s in graph["pipe_segments"] if s["handle"] == h)
    ends = [segment["start"], segment["end"]]
    require([s["point"] for s in ends] == drawn, "changed segment direction")
    owners = set()
    sides = {"left": (0, -1), "right": (0, 1), "lower": (1, -1), "upper": (1, 1)}
    for i, face in enumerate(pair["ends"]):
        alias, _, side = face.rpartition(".")
        require(alias in names and side in sides, "unknown face")
        owner = names[alias]
        dim, sign = sides[side]
        require((path[1 - i][dim] - path[i][dim]) * sign > 0
                and path[1 - i][1 - dim] == path[i][1 - dim], "wrong valve side")
        symbol = only(v for v in probe["symbols"] if v["entity_handle"] == int(owner, 16))
        require(symbol["sppid_class"] == "PIDPipingComponent" and symbol["known"]
                and owner in authors and authors[owner]["type"] == "VALVE"
                and authors[owner]["role"] == "fitting"
                and authors[owner]["ports"] == "连接点1,连接点2", "unknown valve")
        port = "连接点2" if sign > 0 else "连接点1"
        require(live[alias].get(port) == path[i]
                and only(e for e in ends if e["point"] == path[i])["peer"] == owner + ":" + port,
                "wrong valve endpoint")
        owners.add(owner)
    require(len(owners) == 2, "same valve on both sides")


def inventory(probe, pairs, handles):
    """Match every primary-pass span plus only explicitly expected short links."""
    members = member_handles(probe)
    links = unique((p["handle"], p) for p in pairs)
    for pair in pairs:
        check_short(probe, pair, handles, members)
    counts, expected = Counter(), Counter()
    for row in probe["recognized"]:
        gate = admission(row, probe["units_per_mm"], probe["pipe_layers"], members)
        counts[gate] += 1
        key = row.get("entity_handle")
        h = format(key, "X") if key is not None else None
        if gate == "short" and h in links:
            counts["retained_short"] += 1
        elif gate != "eligible":
            continue
        require(h is not None, "unanchored segment")
        expected[h, tuple(row["start"]), tuple(row["end"])] += 1
    found = Counter((s["handle"], tuple(s["start"]["point"]), tuple(s["end"]["point"]))
                    for s in probe["after"]["table"]["pipe_segments"])
    require(expected and expected == found and sum(found.values()) == probe["reported"],
            "wrong promoted inventory")
    return dict(counts)


def first_difference(promoted, presave, written, opened, published):
    """The repeat branch is a control. Later recovery cannot erase the first loss."""
    steps = ("promotion", "presave", "write", "cold_open", "publication")
    states = (promoted, presave, written, opened, published)
    return next((step for step, state in zip(steps, states) if state != "bound"), None)


def graph_states(graph, spec):
    """Return one state per *source* endpoint, including a missing third slot."""
    require(type(graph["version"]) is int and graph["version"] == 1, "unknown graph version")
    fits = unique((v["handle"], v) for v in graph["fittings"])
    require(set(fits) == set(spec["owners"]), "changed fitting inventory")
    segments = unique((s["handle"], s) for s in graph["pipe_segments"])
    spans = unique((h, [a, b]) for h, a, b in spec["spans"])
    require(segments.keys() <= spans.keys(), "extra segment")
    refs = author_ports(graph, {h: h for h in fits})
    claimed = {(h, "连接点" + str(n)) for h, n, _, _ in spec["ports"]}
    require(len(claimed) == len(spec["ports"]), "duplicate control slot")
    for h, item in segments.items():
        drawn = [item[side]["point"] for side in ("start", "end")]
        require(drawn == spans[h] or drawn == spans[h][::-1], "span changed")
        for side in ("start", "end"):
            peer = item[side]["peer"]
            if peer is not None:
                key = tuple(peer.split(":"))
                require(key in claimed and key[0] in fits and fits[key[0]]["run_tag"] == item["run_tag"],
                        "unexpected peer or run")
    states = []
    for h, n, segment, point in spec["ports"]:
        port = "连接点" + str(n)
        slots = fits[h]["ports"]
        require(h in spec["owners"] and point in spans[segment], "invalid control tip")
        if segment not in segments:
            states.append("segment_missing")
        elif port not in slots:
            states.append("absent")
        elif slots[port] is None:
            states.append("empty")
        elif slots[port] != segment or refs[h].get(port) != point:
            states.append("wrong_peer")
        else:
            states.append("bound")
    return states


def check_source(probe, spec):
    """Trace only the expected synthetic bodies and the unmodified source strokes."""
    require(probe["units_per_mm"] == 1 and not probe["before"]["stored"]
            and not probe["before"]["authors"], "wrong scale or prior author graph")
    symbols = unique((format(s["entity_handle"], "X"), s) for s in probe["symbols"])
    require({h for h, s in symbols.items() if s["sppid_class"] == spec["cls"]}
            == set(spec["owners"]), "missing or extra target")
    for h, tag in zip(spec["owners"], spec["tags"], strict=True):
        symbol = symbols[h]
        require(symbol["known"] and symbol["tag"] == tag
                and set(symbol.get("member_handles", ())) ==
                {int(s, 16) for s in (spec["members"] or [h])}, "changed source body")
    for h, n, _, point in spec["ports"]:
        require(symbols[h]["ports"][n - 1] == point, "different face or port order")
    raw = unique((s["handle"], [s["start"], s["end"]]) for s in probe["before"]["lines"])
    recognized = unique((format(s["entity_handle"], "X"), [s["start"], s["end"]])
                        for s in probe["recognized"])
    require(len(spec["spans"]) == len(recognized), "extra or missing recognized span")
    authors = unique((a["handle"], a) for a in probe["after"]["authors"])
    require(set(authors) == symbols.keys() | recognized.keys()
            and not symbols.keys() & recognized.keys(), "unexpected authority or role overlap")
    for h in spec["owners"]:
        a = authors[h]
        require(a["role"] == "fitting" and a["tag"] == (symbols[h]["tag"] or "")
                and a["source"] == "auto", "changed fitting identity")
    for h in recognized:
        require(authors[h]["role"] == "pipe_segment" and authors[h]["type"] == "PIPE_SEGMENT",
                "wrong segment author")
    for h, a, b in spec["spans"]:
        require(raw[h] == ([b, a] if spec["reverse"] else [a, b])
                and recognized[h] in ([a, b], [b, a]), "wrong source or recognized stroke")
    pairs, names = [], {}
    if spec["kind"] == "short":
        h, a, b = only(spec["spans"])
        names = dict(zip(spec["owners"], ("left", "right"), strict=True))
        pairs = [dict(handle=h, path=[a, b], ends=["left.right", "right.left"])]
    require(raw == unique((s["handle"], [s["start"], s["end"]]) for s in probe["after"]["lines"]),
            "promotion altered a source line")
    return inventory(probe, pairs, names)


def connector_sources(model, probe, coverage):
    """Resolve the writer's rounded connector key against each oriented source span."""
    from audit_reopen_ports import PIPE, primary

    spans = probe["recognized"]
    candidates = {}
    for span in spans:
        a, b = span["start"], span["end"]
        for i in range(len(spans)):
            key = f"pipe_conn:{i}:{a[0]:.3f},{a[1]:.3f}->{b[0]:.3f},{b[1]:.3f}"
            uid = primary(coverage, key)
            require(uid not in candidates, "ambiguous rounded connector")
            candidates[uid] = (i, format(span["entity_handle"], "X"))
    wires = {u for u, rec in model.items() if rec[0] == PIPE}
    require(wires <= candidates.keys() and len(wires) == len(spans)
            and len({candidates[u][0] for u in wires}) == len(wires)
            and len({candidates[u][1] for u in wires}) == len(wires), "unknown connector or span")
    return {u: candidates[u][1] for u in wires}


def xml_ports(path, output, probe, author, *, replay=False):
    """Check XML identities against the source anchors before comparing logical ports."""
    from audit_reopen_ports import INLINE, PIPE, PORT, port_graph, primary, raw_model

    raw = output["xml"].encode("utf-8")
    network.checked(path)
    if not replay:
        with path.open("xb") as stream:
            stream.write(raw)
    require(path.read_bytes() == raw, "different XML snapshot")
    data = pair.data_xml(path)
    header = data["header"]
    coverage = dict(doc_uid=header["DocUID"], drawing_name="Synthetic", plant="P01")
    model, edges = raw_model(raw, data, coverage)
    expected = ("author_doc:" if author else "drawing:") + "Synthetic"
    require(primary(coverage, expected) == header["DocUID"], "different writer")
    owners = {}
    for index, symbol in enumerate(probe["symbols"]):
        cls = symbol["sppid_class"]
        if cls not in (COMPONENT, INLINE):
            continue
        h = format(symbol["entity_handle"], "X")
        x, y = symbol["at"]
        tag = symbol.get("tag") or ""
        key = f"author_sym:{h}" if author else f"sym:{cls}:{tag}:{index}:{x:.2f},{y:.2f}"
        uid = primary(coverage, key)
        require(uid in model and model[uid][0] == cls and model[uid][1] == tag
                and uid not in owners and h not in owners.values(), "wrong XML owner")
        owners[uid] = h
    require(set(owners) == {u for u, r in model.items() if r[0] in (COMPONENT, INLINE)},
            "added or missing XML owner")
    ports = port_graph(model, edges, owners)
    sources = connector_sources(model, probe, coverage)
    for row in ports.values():
        row["segment"] = sources[row["connector"]]
    counts = output["counts"]
    require(counts["piping_ports"] == len(ports) == counts["endpoint_connections"]
            == sum(r[0] == PORT for r in model.values())
            and counts["piping_connectors"] == sum(r[0] == PIPE for r in model.values()),
            "inconsistent XML totals")
    return ports


def by_side(rows, spec):
    """No matching by totals. Keep the role, far-end identity and both diameters."""
    keys = [(h, str(n)) for h, n, _, _ in spec["ports"]]
    require(rows.keys() <= set(keys), "unexpected owner or port")
    return [{k: v for k, v in rows[key].items() if k != "connector"} if key in rows else None
            for key in keys]


def check_valve_replay(spec, probe):
    """Replay uses drawing UIDs, so verify the paired authors independently of the XML."""
    from first_sheet_pair import TAGS

    require(spec["cls"] == COMPONENT and spec["tags"] == list(TAGS)
            and len(set(spec["owners"])) == 2, "wrong valve pair")
    labels = set()
    for h, tag in zip(spec["owners"], TAGS, strict=True):
        symbol = only(s for s in probe["symbols"] if s["entity_handle"] == int(h, 16))
        label = only(symbol["tag_handles"])
        a = only(a for a in probe["after"]["authors"] if a["handle"] == h)
        props = load(a["props"])
        require(type(label) is int and label > 0 and label not in labels
                and a["type"] == "VALVE" and a["role"] == "fitting" and a["source"] == "auto"
                and a["ports"] == "连接点1,连接点2" and props["_tag_handles"] == format(label, "X")
                and a["tag"] == symbol["tag"] == props["_source_tag"] == tag
                and props["_sppid_class"] == symbol["sppid_class"] == COMPONENT
                and not {"_canvas_tag", "_legend_mapping", "_tag_sync_pending"}.intersection(props),
                "unverified or edited valve author")
        labels.add(label)


def publication_writer(head, kind, direct, outputs):
    """Freeze the expected export path before examining any observed UID."""
    require(head in (BASE, JOINT) and len(outputs) == 3, "invalid publication evidence")
    if head == JOINT and kind in ("short", "normal"):
        require(all(pair.compact(output) == pair.compact(direct) for output in outputs),
                "inexact replay of unedited valves")
        return "replay"
    return "author"


def compare(folder, spec, probe, graphs, opens, *, replay=False, head=BASE):
    """Keep each route independent. A published relation can mask an empty stored slot."""
    from reopen_stage_capture import fields, FORMATS

    require(set(graphs) == set(opens) == set(FORMATS), "missing or extra route")
    require(all(v["opened"]["stored"] is True for v in opens.values()), "missing cold graph")
    require(all(probe[t]["stored"] is True for t in ("after", "repeat", "presave")),
            "missing author snapshot")
    counts = check_source(probe, spec)
    direct = by_side(xml_ports(folder / "direct.xml", probe["direct"], probe, False, replay=replay), spec)
    require(all(direct), "incomplete direct reference")
    outputs = [probe["published"], *(opens[fmt]["output"] for fmt in FORMATS)]
    for obj in [probe["direct"], *outputs]:
        require(obj["counts"]["piping_connectors"] == len(spec["spans"]),
                "missing or extra XML segment")
    promoted = graph_states(probe["after"]["table"], spec)
    repeat = graph_states(probe["repeat"]["table"], spec)
    presave = graph_states(probe["presave"]["table"], spec)
    writer = publication_writer(head, spec["kind"], probe["direct"], outputs)
    author = writer == "author"
    if not author:
        check_valve_replay(spec, probe)
    published = by_side(xml_ports(folder / "promoted.xml", probe["published"], probe,
                                  author, replay=replay), spec)
    require(probe["after"] == probe["presave"] and probe["added_on_repeat"] == 0,
            "promotion had unexpected side effects")

    def changes(a, b):
        if b is None:
            return ["missing"]
        return [key for key in a if a[key] != b[key]]

    rows = []
    for i, (h, n, segment, point) in enumerate(spec["ports"]):
        expected = [(spec["cls"], owner, str(num)) for owner, num, seg, tip in spec["ports"]
                    if seg == segment and tip != point]
        require(direct[i]["peer"] == (only(expected) if expected else None), "wrong direct peer")
        _, a, b = only(span for span in spec["spans"] if span[0] == segment)
        start = b if spec["reverse"] else a
        require(direct[i]["segment"] == segment
                and direct[i]["slot"] == ("1" if point == start else "2"), "wrong direct end")
        require(direct[i]["line"] is None and not direct[i]["dn"] and not direct[i]["pipe_dn"],
                "unexpected size or line label")
        rows.append(dict(owner=h, number=n, segment=segment, point=point, direct=direct[i],
                         promoted=promoted[i], repeated=repeat[i], presave=presave[i],
                         published=published[i], publication_delta=changes(direct[i], published[i]),
                         formats={}))
    details = {}
    for fmt, cold in opens.items():
        opened = cold["opened"]
        table = graphs[fmt]
        written = graph_states(table, spec)
        read = graph_states(opened["table"], spec)
        exported = by_side(xml_ports(folder / (fmt + ".xml"), cold["output"], probe,
                                     author, replay=replay), spec)
        details[fmt] = dict(write_equal=probe["presave"]["table"] == table,
                            read_equal=table == opened["table"],
                            authors_equal=fields(probe["presave"]["authors"]) == fields(opened["authors"]),
                            lines_equal=probe["presave"]["lines"] == opened["lines"])
        for i, row in enumerate(rows):
            delta = changes(direct[i], exported[i])
            state = "changed" if delta else "bound"
            first = first_difference(promoted[i], presave[i], written[i], read[i], state)
            row["formats"][fmt] = dict(written=written[i], opened=read[i], exported=exported[i],
                                      delta=delta, first=first,
                                      masked=read[i] != "bound" and not delta)
    result = dict(kind=spec["kind"], reverse=spec["reverse"], inventory=counts, rows=rows,
                  repeat_equal=probe["after"] == probe["repeat"], checks=details,
                  engineering_approved=False, release=False)
    if head == JOINT:
        result["writer"] = writer
    return result
