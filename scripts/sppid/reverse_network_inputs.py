"""Create isolated control/reversed DXF pairs for a private, handle-based selection.

The manifest contains a SHA-256 for each source and an entity handle, never a
cached conclusion. Only straight, constant-width, two-vertex entities qualify.
"""
import argparse
from pathlib import Path
import struct
import os
import sys

import phase1_network_audit as audit
import run_network_audit as runner

pair = audit.pair


def reversed_bytes(raw, handle):
    """Exchange only the XY coordinate payloads in an R2000+ ASCII or binary DXF."""
    if raw.startswith(b"AutoCAD Binary DXF"):
        from ezdxf.lldxf.tagger import binary_tags_loader
        tags = list(binary_tags_loader(raw))
        matches = [i for i, t in enumerate(tags) if t.code == 5 and t.value == handle]
        if len(matches) != 1:
            raise ValueError("expected a unique source handle")
        first = matches[0]
        stop = next(j for j in range(first + 1, len(tags)) if tags[j].code == 0)
        values = [t for t in tags[first:stop] if t.code in (10, 20, 11, 21)]
        if [t.code for t in values] not in ([10, 20, 10, 20], [10, 20, 11, 21]):
            raise ValueError("expected two XY pairs")
        marker = b"\x05\x00" + handle.encode("ascii") + b"\x00"
        if raw.count(marker) != 1:
            raise ValueError("ambiguous binary handle")
        pos = raw.index(marker) + len(marker)
        offsets = []
        for t in values:
            pos = raw.index(struct.pack("<Hd", t.code, t.value), pos)
            offsets.append(pos + 2)
            pos += 10
        out = bytearray(raw)
        for a, b in zip(offsets[:2], offsets[2:]):
            out[a:a + 8], out[b:b + 8] = raw[b:b + 8], raw[a:a + 8]
        return bytes(out)
    lines = raw.splitlines(keepends=True)
    indices = [i for i in range(1, len(lines), 2)
               if lines[i].strip() == handle.encode("ascii") and lines[i - 1].strip() == b"5"]
    if len(indices) != 1:
        raise ValueError("expected a unique source handle")
    k = indices[0]
    stop = next(j for j in range(k + 1, len(lines), 2) if lines[j].strip() == b"0")
    values = [j + 1 for j in range(k + 1, stop, 2)
              if lines[j].strip() in (b"10", b"20", b"11", b"21")]
    if [int(lines[i - 1]) for i in values] not in ([10, 20, 10, 20], [10, 20, 11, 21]):
        raise ValueError("expected two XY pairs")
    for a, b in zip(values[:2], values[2:]):
        lines[a], lines[b] = lines[b], lines[a]
    return b"".join(lines)


def ends(entity):
    if entity.dxftype() == "LWPOLYLINE":
        if entity.closed or len(entity) != 2 or any(p[4] or p[2] != p[3] for p in entity):
            raise ValueError("closed, tapered or non-linear polyline")
        return [tuple(map(float, p)) for p in entity.get_points("xy")]
    if entity.dxftype() == "LINE" and entity.dxf.start.z == entity.dxf.end.z:
        return [tuple(entity.dxf.start)[:2], tuple(entity.dxf.end)[:2]]
    raise ValueError("unsupported source entity")


def evidence(out, stem, args, name):
    data = pair.data_xml(out / (stem + "_Data.xml"))
    pair.check_meta(out / (stem + "_Meta.xml"), data, stem)
    audit.verify_xml(out, runner.CHECKER, args.plant)
    probe = args.programs / "pid193_probe.exe"
    binary = pair.binary_probe(out / (stem + ".pid"), data, probe, args.env)
    if binary["extra_model_links"]:
        raise ValueError("unaccounted model links")
    graphics = {r[1]: r for r in binary["geometry"]}
    ids = {owner: oid for oid, owner, _ in data["links"].values()}
    loops = []
    for row in audit.co_ref_deltas(data):
        if row["kind"] != "PIDPipingConnector":
            continue
        g = graphics[ids[row["connector"]]]
        if g[2] != "LINE":
            raise ValueError("new self-reference geometry needs independent review")
        points = [[round(x * 1000, 5) for x in xy] for xy in g[3:5]]
        loops.append({"points": points, "kind": data["kinds"][row["endpoint"]]})
    result = {"loops": loops, "bindings": binary["links"]}
    if name:
        valve = audit.measure(out, probe, name, stem, out.parent / "summary.json")
        result["valve"] = valve["target"]
        result["signature"] = audit.relation_signature(valve)
    return result


def main():
    import ezdxf

    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("run", "targets", "programs", "fonts", "symbols", "mapping", "seed", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--run-seal", required=True)
    args = parser.parse_args()
    for key, value in vars(args).items():
        if isinstance(value, Path):
            setattr(args, key, audit.checked(value))
    audit.verify(args.run, args.run_seal)
    approved = audit.private_inputs(args.run / "cases.json")
    args.expected = approved["resource_hashes"]
    frozen = runner.frozen(args)
    if frozen["candidate"] != approved["candidate"] or frozen["resources"] != approved["resources"]:
        raise ValueError("wrong candidate or resource set")
    if os.name == "nt" and any(Path(os.environ.get(k, "")).drive.upper() not in ("D:", "E:")
                               for k in ("TEMP", "TMP", "TMPDIR")):
        raise ValueError("non-system scratch required")
    args.env = {k: v for k, v in os.environ.items() if not k.upper().startswith(
        ("OCS_PID_", "PID_PLOT_", "SPPID_"))}
    args.env.update(PID_PLOT_FONTS=str(args.fonts), RUST_MIN_STACK="67108864")
    entries = audit.load_json(args.targets)
    if not entries or len(set((v["stem"], v["handle"]) for v in entries)) != len(entries):
        raise ValueError("empty or duplicate reversal targets")
    audit.fresh(args.out)
    results = []
    for i, record in enumerate(entries):
        stem, handle = audit.safe_token(record["stem"]), record["handle"]
        folder = audit.fresh(args.out / ("pair-%03d" % (i + 1)))
        source = args.run / "inputs" / ("first/dxf" if stem == "A00" else "derived") / (stem + ".dxf")
        if pair.fingerprint(source) != record["source"]:
            raise ValueError("wrong drawing version")
        token = record.get("token")
        selected = [s for s in approved["samples"] if s["stem"] == stem and s["token"] == token]
        if token and len(selected) != 1:
            raise ValueError("unresolved target identity")
        label = selected[0]["name"] if token else None
        original = ezdxf.readfile(source)
        before = ends(original.entitydb[handle])
        raw = source.read_bytes()
        changed = reversed_bytes(raw, handle)
        if raw == changed or reversed_bytes(changed, handle) != raw:
            raise ValueError("invalid or irreversible orientation change")
        args.plant = audit.load_json(args.run / "full-dxf" / "out" / (stem + "_Coverage.json"))["plant"] \
            if stem != "A00" else audit.load_json(
                args.run / "rep1/A00/ordinary/dxf/direct/out/A00_Coverage.json")["plant"]
        pair_result = {}
        for flag, content in (("control", raw), ("flipped", changed)):
            dst = audit.fresh(folder / flag)
            path = dst / source.name
            path.write_bytes(content)
            readback = ezdxf.readfile(path)
            if ends(readback.entitydb[handle]) != (before if flag == "control" else before[::-1]):
                raise ValueError("entity vertex mismatch")
            if [e.dxf.handle for e in readback.modelspace()] != [e.dxf.handle for e in original.modelspace()]:
                raise ValueError("source identity changed")
            runner.convert(args, path, dst / "direct")
            pair_result[flag] = evidence(dst / "direct/out", stem, args, label)
            if path.read_bytes() != content:
                raise ValueError("input changed by converter")
        results.append({"source": record, "observed": pair_result})
        print("checked pair", i + 1, flush=True)
    if runner.frozen(args) != frozen:
        raise ValueError("candidate drift")
    pair.dump(args.out / "observed.json", results)
    print("diagnostic seal", audit.seal(args.out))


if __name__ == "__main__":
    sys.exit(main())
