"""#264 F2 synthetic capture. No input CAD, templates, projects or external resources."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import time

import audit_reopen_ports as audit
import reopen_port_payload as payload
from audit_reopen_ports import load, network, pair, require, unique
from reopen_stage_build import BASE, ROOT, build_options, digest, pin
from reopen_stage_controls import make

CASES = ("short", "normal", "root", "tee", "poly")
FORMATS = ("dxf", "dwg")


def execute(folder, exe, label, *args):
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("OCS_", "PID_", "SPPID_"))}
    source = args[1]
    expected = folder / ("case.dxf" if label == "capture" else "saved/saved." + label)
    require(label in ("capture", *FORMATS) and source == expected, "wrong input for process")
    input_digest = digest(source)
    started = time.monotonic_ns()
    with (folder / (label + ".json")).open("xb") as out:
        with subprocess.Popen([str(exe), *args], cwd=folder, stdin=subprocess.DEVNULL,
                              stdout=out, stderr=subprocess.PIPE, env=env) as proc:
            try:
                _, err = proc.communicate(timeout=90)
            except subprocess.TimeoutExpired:
                proc.kill()
                _, err = proc.communicate()
                pair.dump(folder / (label + ".timeout.json"),
                          dict(pid=proc.pid, code=proc.returncode, stderr=err.hex()))
                raise
    ended = time.monotonic_ns()
    pair.dump(folder / (label + ".process.json"),
              dict(pid=proc.pid, code=proc.returncode, stderr=err.hex(), label=label,
                   started=started, ended=ended, source=input_digest,
                   output=digest(folder / (label + ".json"))))
    require(digest(source) == input_digest, "changed process input")
    require(proc.returncode == 0 and not err, "stage process failed or wrote diagnostics")
    capture = load((folder / (label + ".json")).read_bytes())
    require(proc.pid == capture["pid"], "wrong stage process")
    return capture


def fields(rows):
    return unique((a["handle"], {k: a[k] for k in (
        "type", "tag", "owner", "ports", "role", "props", "source")}) for a in rows)


def dxf_bytes(path):
    import ezdxf

    doc = ezdxf.readfile(path)
    require(doc.dxfversion == "AC1032", "unexpected DXF version")
    space = doc.modelspace()
    record = space.block_record.get_extension_dict()["PID_AUTHOR_TOPOLOGY"]
    require(record.dxftype() == "XRECORD" and all(v.code == 1 for v in record.tags),
            "invalid topology encoding")
    tags = [v.value for v in record.tags]
    authors, rows = [], []
    for e in space:
        if not e.has_xdata("PID_AUTHOR"):
            continue
        data = e.get_xdata("PID_AUTHOR")
        require(all(x.code == 1000 and "=" in x.value for x in data), "invalid author encoding")
        rows.append([x.value for x in data])
        props = unique(s.split("=", 1) for s in rows[-1])
        require(set(props) <= {"tag", "tag_source", "tag_status", "props", "type", "ports",
                               "owner", "topology"} and props["tag_status"] != "duplicated"
                and props["tag_source"] != "manual", "unexpected or edited author")
        authors.append(dict(handle=e.dxf.handle, type=props["type"], tag=props["tag"],
                            role=props.get("topology", ""), owner=props.get("owner", ""),
                            ports=props.get("ports", ""), props=props["props"],
                            source=props["tag_source"]))
    return audit.parse_parts(tags), fields(authors), rows, len(tags) - 2


def saved_graphs(paths, snapshot):
    """Read both formats directly before launching any cold process."""
    table, authors, rows, n = dxf_bytes(paths["dxf"])
    require(authors == fields(snapshot["authors"]), "DXF changed author fields")
    raw = paths["dwg"].read_bytes()
    objects = payload.objects(raw)
    pieces = payload.graph_parts(objects)
    dwg = audit.parse_parts(pieces)
    # These unlabelled controls have no invisible line or run owners.
    require(not table["pipe_lines"] and not table["pipe_runs"], "unexpected run markers")
    payload.check_authors(payload.align(objects, "props=".encode("utf-16le")), rows, {})
    return {"dxf": table, "dwg": dwg}, {"dxf": n, "dwg": len(pieces) - 2}


def collect(folder, exe, kind, reverse):
    spec = make(folder, kind, reverse)
    pair.dump(folder / "spec.json", spec)
    spec = load((folder / "spec.json").read_bytes())
    source = folder / "case.dxf"
    original = digest(source)
    dest = folder / "saved"
    probe = execute(folder, exe, "capture", "capture", source, dest)
    require(digest(source) == original, "source modified")
    paths = {fmt: network.checked(dest / ("saved." + fmt)) for fmt in FORMATS}
    seals = {fmt: digest(path) for fmt, path in paths.items()}
    graphs, chunks = saved_graphs(paths, probe["presave"])
    pair.dump(folder / "written.json", dict(graphs=graphs, chunks=chunks, seals=seals))
    opens = {fmt: execute(folder, exe, fmt, "open", path) for fmt, path in paths.items()}
    require(seals == {fmt: digest(path) for fmt, path in paths.items()}
            and original == digest(source), "mutated case files")
    pair.dump(folder / "inputs.json", dict(source=original, kind=kind, reverse=reverse))
    return spec, probe, graphs, opens


def tool_sources():
    files = ["reopen_stage_capture", "reopen_stage_controls", "reopen_stages", "audit_reopen_ports",
             "reopen_port_payload", "first_sheet_pair", "first_sheet_stages", "phase1_network_audit",
             "reopen_stage_verify", "reopen_stage_build", "first_sheet_source", "audit_network_sources"]
    result = {name: digest(Path(__file__).with_name(name + ".py")) for name in files}
    result["pair193"] = digest(network.SOURCE)
    return result


def run(exe, seal, out, proof=None):
    from reopen_stages import compare
    from reopen_stage_verify import check_inputs, direction_check

    require(out.is_absolute() and ".." not in out.parts and not out.drive.startswith("\\\\"),
            "invalid destination")
    receipt = pin(exe, seal, proof)
    require(not out.is_relative_to(exe.parent) and not out.is_relative_to(ROOT),
            "keep evidence separate from tools and sources")
    folder = network.fresh(out)
    pair.dump(folder / "build.json", receipt)
    sources = tool_sources()
    pair.dump(folder / "tools.json", sources)
    results = []
    for kind in CASES:
        for reverse in (False, True):
            path = folder / f"{kind}-{int(reverse)}"
            data = collect(path, exe, kind, reverse)
            check_inputs(path, kind, reverse, data[0], data[1])
            result = compare(path, *data, head=receipt["head"])
            pair.dump(path / "result.json", result)
            results.append(result)
        direction_check(*results[-2:])
    require(receipt == pin(exe, seal, proof) and sources == tool_sources(), "tool changed during run")
    pair.dump(folder / "summary.json", results)
    stamp = network.seal(folder)
    network.verify(folder, stamp)
    return results, stamp


def different(result):
    return (not result["repeat_equal"] or any(not all(check.values()) for check in result["checks"].values())
            or any(row["promoted"] != "bound" or row["repeated"] != "bound"
                   or row["publication_delta"] or any(x["first"] for x in row["formats"].values())
                   for row in result["rows"]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    build_options(parser)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        results, stamp = run(args.probe, args.receipt_sha256, args.out, args.joint_evidence)
        print("synthetic cases", len(results), "different", sum(map(different, results)))
        print("local manifest", stamp)
        return int(any(map(different, results)))
    except Exception as error:
        print("incomplete synthetic capture", type(error).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
