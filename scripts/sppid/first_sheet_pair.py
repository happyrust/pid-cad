"""#241. One synthetic link between two distinct blocks with explicit connection points.

Use the stage probe in a private temporary directory. Neither the pilot nor a seed
is required. Exit 1 reports an observed difference, 2 an invalid test condition.
"""

from __future__ import annotations

import argparse
import json
import math
import subprocess
from pathlib import Path
from xml.etree import ElementTree as ET

from first_sheet_source import one, require, save_new
from first_sheet_stages import author_ports, compare_link

TAGS = ("BV12340A", "BV12341A")


def xml_sides(xml, stored):
    """Validate port -> component and port -> connector relations without guessing by UID."""
    root = ET.fromstring(xml)
    uids = set()

    def items(kind, n):
        objects = root.findall(kind)
        require(len(objects) == n, "wrong synthetic XML object count")
        result = {}
        for obj in objects:
            identity = one(obj.findall("IObject"), "missing identity")
            key = identity.get("UID")
            require(key and key not in uids, "missing or duplicate UID")
            uids.add(key)
            result[key] = identity.get("Name")
        return result

    bodies = items("PIDPipingComponent", 2)
    require(set(bodies.values()) == set(TAGS), "missing valve name")
    connectors = items("PIDPipingConnector", stored)
    ports = items("PIDPipingPort", 2 * stored)
    links = root.findall("./Rel/IRel")
    owners = {}
    roles = {}
    for link in links:
        kind, port, obj = (link.get(k) for k in ("DefUID", "UID1", "UID2"))
        if kind == "PipingPortComposition":
            require(
                port in ports and obj in bodies and port not in owners,
                "wrong composition",
            )
            owners[port] = bodies[obj]
        elif kind in ("PipingEnd1Conn", "PipingEnd2Conn"):
            require(
                port in ports and obj in connectors and port not in roles,
                "wrong endpoint",
            )
            roles[port] = kind
    require(set(owners) == set(ports) == set(roles), "incomplete XML linkage")
    require(len(set(roles.values())) == len(ports), "duplicate connector end")
    sides = {owners[port]: number for port, number in ports.items()}
    require(
        sides == (dict(zip(TAGS, ("2", "1"))) if stored else {}), "wrong valve or port"
    )
    return sides


def make(path, gap, reverse=False):
    import ezdxf

    require(
        not path.exists() and path.suffix == ".dxf" and 1 <= gap <= 4,
        "invalid synthetic input",
    )
    doc = ezdxf.new("R2010")
    doc.layers.add("11")
    block = doc.blocks.new("BALL VALVE TYPE 2")
    for a, b in [
        ((-3, -2), (3, -2)),
        ((3, -2), (3, 2)),
        ((3, 2), (-3, 2)),
        ((-3, 2), (-3, -2)),
    ]:
        block.add_line(a, b)
    for x in (-3, 3):
        block.add_point((x, 0))
    ms = doc.modelspace()
    # Stagger labels to keep ownership unambiguous for every length.
    for x, tag, at in [
        (100, TAGS[0], (95, 104)),
        (106 + gap, TAGS[1], (105 + gap, 93.5)),
    ]:
        ms.add_blockref(block.name, (x, 100), dxfattribs={"layer": "11"})
        ms.add_text(tag, dxfattribs={"insert": at, "height": 2.5, "layer": "11"})
    tips = [(103, 100), (103 + gap, 100)]
    line = ms.add_line(*(tips[::-1] if reverse else tips), dxfattribs={"layer": "11"})
    doc.saveas(path)
    return line.dxf.handle, tips


def run_sample(exe, output, gap, reverse):
    output.mkdir()
    path = output / "case.dxf"
    handle, tips = make(path, gap, reverse)
    result = subprocess.run(
        [str(exe), "pair", str(path)],
        cwd=output,
        check=True,
        capture_output=True,
        timeout=90,
    )
    q = json.loads(result.stdout)
    require(math.isclose(q["units_per_mm"], 1), "unexpected synthetic scale")
    hit = one(
        (s for s in q["recognized"] if compare_link(tips, [s["start"], s["end"]])),
        "missing link",
    )
    require(hit.get("entity_handle") == int(handle, 16), "wrong synthetic handle")
    topo = q["topology"]
    require(len(topo["fittings"]) == 2, "expected two fittings")
    fitted = {v["handle"]: v.get("tag") for v in topo["fittings"]}
    require(set(fitted.values()) == set(TAGS), "unrelated valve")
    require(len(q["recognized"]) == 1 and len(q["symbols"]) == 2, "unrelated candidate")
    for symbol, tag, tip in zip(
        sorted(q["symbols"], key=lambda s: s["at"][0]), TAGS, tips
    ):
        require(
            symbol["tag"] == fitted[format(symbol["entity_handle"], "X")] == tag
            and symbol["sppid_class"] == "PIDPipingComponent"
            and len(symbol["ports"]) == 2
            and list(tip) in symbol["ports"]
            and int(handle, 16) not in symbol["member_handles"],
            "changed valve anchor",
        )
    live = author_ports(topo, fitted)
    n = sum(map(len, live.values()))
    observed = [
        s
        for s in topo["pipe_segments"]
        if compare_link(tips, [s["start"]["point"], s["end"]["point"]])
    ]
    require(len(observed) == len(topo["pipe_segments"]) <= 1, "unexpected segment set")
    if observed:
        require(observed[0]["handle"] == handle, "foreign line in table")
    for label in ("direct", "author"):
        xml = q.pop(label + "_xml")
        sides = xml_sides(xml, 1 if label == "direct" else len(observed))
        if label == "author":
            require(n == len(sides), "author XML differs from table")
            for tag, number in sides.items():
                require(set(live[tag]) == {"连接点" + number}, "wrong table port")
        (output / (label + ".xml")).write_bytes(xml.encode("utf-8"))
    direct = q["direct"]
    author = q["author"]
    require(
        direct["piping_connectors"] == 1
        and direct["piping_ports"] == direct["endpoint_connections"] == 2,
        "direct control did not bind both ends",
    )
    require(
        len(observed) == author["piping_connectors"]
        and n == author["piping_ports"] == author["endpoint_connections"],
        "separate table-to-XML change",
    )
    if n == 2:
        for tag, pt in zip(TAGS, tips):
            require(
                math.dist(one(live[tag].values(), "port count"), pt) < 1e-6,
                "wrong owner",
            )
    save_new(output / "trace.json", q)
    return {
        "mm": gap,
        "reverse": reverse,
        "direct": 2,
        "author": n,
        "stored": len(observed),
        "difference": n != 2,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    exe = args.probe.resolve(strict=True)
    args.output.mkdir()
    results = [
        run_sample(exe, args.output / f"trial-{i}-{int(reverse)}", gap, reverse)
        for i, gap in enumerate((1.5, 1.999, 2.0, 2.001))
        for reverse in (False, True)
    ]
    save_new(args.output / "results.json", results)
    differences = sum(r["difference"] for r in results)
    print("synthetic cases", len(results), "different endpoint counts", differences)
    return int(bool(differences))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (
        OSError,
        ValueError,
        KeyError,
        subprocess.SubprocessError,
        ET.ParseError,
    ) as exc:
        print(
            "invalid control",
            type(exc).__name__,
            str(exc) if type(exc) is ValueError else "",
        )
        raise SystemExit(2) from exc
