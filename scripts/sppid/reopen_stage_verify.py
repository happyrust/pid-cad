"""Read back two sealed #264 synthetic rounds without running a converter."""
import argparse
from pathlib import Path
import sys

from audit_reopen_ports import load, network, only, pair, require, unique
from reopen_stage_build import BASE, build_options, digest, pin
from reopen_stage_capture import CASES, FORMATS, different, saved_graphs, tool_sources
from reopen_stages import compare


def read(path):
    return load(path.read_bytes())


def process(folder, name):
    body = read(folder / (name + ".json"))
    receipt = read(folder / (name + ".process.json"))
    source = folder / ("case.dxf" if name == "capture" else "saved/saved." + name)
    start, end = receipt.get("started"), receipt.get("ended")
    require(type(start) is int and type(end) is int and 0 <= start < end
            and type(body["pid"]) is int and body["pid"] > 0
            and type(receipt.get("pid")) is int and type(receipt.get("code")) is int
            and receipt == dict(pid=body["pid"], code=0, stderr="", started=start, ended=end,
                                label=name, source=digest(source), output=digest(folder / (name + ".json"))),
            "wrong process receipt")
    return body


def check_inputs(folder, kind, reverse, spec, probe):
    import ezdxf

    source = folder / "case.dxf"
    require(spec["kind"] == kind and spec["reverse"] is reverse
            and read(folder / "inputs.json") ==
            dict(kind=kind, reverse=reverse, source=digest(source)), "wrong source binding")
    doc = ezdxf.readfile(source)
    space = doc.modelspace()
    require(doc.dxfversion == "AC1032" and all(not e.has_xdata("PID_AUTHOR") for e in space),
            "expected unpromoted R2018 source")
    lines = unique((e.dxf.handle, [list(e.dxf.start)[:2], list(e.dxf.end)[:2]])
                   for e in space.query("LINE"))
    require(lines == unique((e["handle"], [e["start"], e["end"]])
                            for e in probe["before"]["lines"]), "different input geometry")
    expected = {"short": (2, 1, 2), "normal": (2, 1, 2), "root": (1, 1, 1),
                "tee": (1, 3, 3), "poly": (1, 2, 2)}
    require(tuple(len(spec[k]) for k in ("owners", "spans", "ports")) == expected[kind],
            "wrong control size")
    for h, a, b in spec["spans"]:
        require(lines[h] == ([b, a] if reverse else [a, b]), "incorrect CAD direction")
    if kind in ("short", "normal"):
        inserts = list(space.query("INSERT"))
        labels = unique((int(e.dxf.handle, 16), e.dxf.text) for e in space.query("TEXT"))
        require(labels == unique((only(s["tag_handles"]), s["tag"]) for s in probe["symbols"]),
                "source label does not match its recognized valve")
        length = 1.5 if kind == "short" else 4
        _, a, b = spec["spans"][0]
        require(a == [103, 100] and b == [103 + length, 100]
                and [e.dxf.handle for e in inserts] == spec["owners"]
                and [list(e.dxf.insert)[:2] for e in inserts] == [[100, 100], [106 + length, 100]]
                and all(e.dxf.name == "BALL VALVE TYPE 2" for e in inserts), "wrong valve control")
    elif kind == "poly":
        body = doc.entitydb[spec["owners"][0]]
        require(body.dxftype() == "LWPOLYLINE" and not body.has_arc and not body.closed
                and list(body.get_points("xy")) ==
                [(17, 18), (17, 22), (23, 18), (23, 22), (17, 18)]
                and len(spec["members"]) == 2 and spec["members"][0] == body.dxf.handle
                and lines[spec["members"][1]] in ([[20, 19], [20, 21]], [[20, 21], [20, 19]]),
                "wrong polyline or mark")
    else:
        require(len(spec["members"]) == len(set(spec["members"])) == (4 if kind == "root" else 10)
                and all(h in lines for h in spec["members"]), "wrong loose body")


def review_case(folder, kind, reverse, head=BASE):
    spec = read(folder / "spec.json")
    probe = process(folder, "capture")
    check_inputs(folder, kind, reverse, spec, probe)
    cold = {fmt: process(folder, fmt) for fmt in FORMATS}
    times = [read(folder / (k + ".process.json")) for k in ("capture", *FORMATS)]
    require(all(a["ended"] <= b["started"] for a, b in zip(times, times[1:])),
            "cold process predates save")
    paths = {fmt: folder / "saved" / ("saved." + fmt) for fmt in FORMATS}
    graphs, chunks = saved_graphs(paths, probe["presave"])
    seals = {fmt: digest(p) for fmt, p in paths.items()}
    require(read(folder / "written.json") == dict(graphs=graphs, chunks=chunks, seals=seals),
            "saved evidence mismatch")
    result = compare(folder, spec, probe, graphs, cold, replay=True, head=head)
    require(pair.compact(result) == pair.compact(read(folder / "result.json")), "false case summary")
    return result


def direction_check(forward, reverse):
    """The source orientation changes End1/End2, never the physical port number."""
    require(forward["kind"] == reverse["kind"] and forward["reverse"] is False
            and reverse["reverse"] is True and forward["rows"]
            and forward.get("writer") == reverse.get("writer"), "wrong direction control")
    for a, b in zip(forward["rows"], reverse["rows"], strict=True):
        keys = ("owner", "number", "point", "segment", "promoted", "repeated", "presave")
        require(all(a[key] == b[key] for key in keys), "different physical side")
        for u, v in [(a["direct"], b["direct"]), (a["published"], b["published"])] + [
                (a["formats"][fmt]["exported"], b["formats"][fmt]["exported"]) for fmt in FORMATS]:
            if u is None or v is None:
                require(u is v, "reversal changed availability")
            else:
                require({u["slot"], v["slot"]} == {"1", "2"} and dict(u, slot=v["slot"]) == v,
                        "reversal changed endpoint")
        for fmt in FORMATS:
            x, y = a["formats"][fmt], b["formats"][fmt]
            require(dict(x, exported=y["exported"]) == y, "reversal changed stage diagnosis")


def check_layout(folder):
    """Only the specified captures, saved bytes and detached XML belong to a round."""
    def contents(path, dirs, files):
        entries = list(network.checked(path).iterdir())
        require({p.name for p in entries} == dirs | files
                and all(network.checked(p).is_dir() if p.name in dirs
                        else network.checked(p).is_file() and p.stat().st_nlink == 1
                        for p in entries), "unexpected evidence layout")

    cases = {f"{kind}-{rev}" for kind in CASES for rev in (0, 1)}
    contents(folder, cases, {"build.json", "tools.json", "manifest.json", "summary.json"})
    for name in cases:
        expected = {"case.dxf", "spec.json", "inputs.json", "written.json", "result.json",
                    "direct.xml", "promoted.xml", "dxf.xml", "dwg.xml"}
        expected.update(stage + suffix for stage in ("capture", *FORMATS)
                        for suffix in (".json", ".process.json"))
        if name in {"short-0", "short-1", "normal-0", "normal-1"}:
            expected.add("geometry.dxf")
        contents(folder / name, {"saved"}, expected)
        contents(folder / name / "saved", set(), {"saved.dxf", "saved.dwg"})


def review(folder, seal, build):
    check_layout(folder)
    network.verify(folder, seal)
    require(pair.compact(read(folder / "build.json")) == pair.compact(build)
            and read(folder / "tools.json") == tool_sources(),
            "different capture version")
    results = []
    for kind in CASES:
        both = [review_case(folder / f"{kind}-{int(rev)}", kind, rev, build["head"])
                for rev in (False, True)]
        direction_check(*both)
        results.extend(both)
    require(pair.compact(results) == pair.compact(read(folder / "summary.json")),
            "false round summary")
    network.verify(folder, seal)
    check_layout(folder)
    return results


def verify(first, second, stamps, exe, receipt, proof=None):
    require(len(stamps) == 2 and stamps[0] != stamps[1], "same round")
    for folder in (first, second):
        require(folder.is_absolute() and ".." not in folder.parts
                and not folder.drive.startswith("\\\\"), "invalid evidence path")
        network.checked(folder)
    require(not first.is_relative_to(second) and not second.is_relative_to(first),
            "overlapping rounds")
    build = pin(exe, receipt, proof)
    a, b = (review(path, stamp, build) for path, stamp in zip((first, second), stamps))
    require(pair.compact(a) == pair.compact(b) and build == pin(exe, receipt, proof),
            "two rounds differ")
    for kind in CASES:
        for rev in (0, 1):
            name = f"{kind}-{rev}"
            for stage in ("capture", *FORMATS):
                file = name + "/" + stage + ".process.json"
                require(digest(first / file) != digest(second / file), "reused process output")
    return a


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    build_options(parser)
    parser.add_argument("--first", type=Path, required=True)
    parser.add_argument("--second", type=Path, required=True)
    parser.add_argument("--seals", nargs=2, required=True)
    args = parser.parse_args()
    try:
        results = verify(args.first, args.second, args.seals, args.probe,
                         args.receipt_sha256, args.joint_evidence)
        print("verified two synthetic rounds, cases per round", len(results),
              "different cases", sum(map(different, results)))
        return int(any(map(different, results)))
    except Exception as error:
        print("incomplete round verification", type(error).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
