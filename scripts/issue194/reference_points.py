"""Recheck native connector candidates without guessing which one the historical UI used."""

import argparse
import io
import json
import math
from pathlib import Path
import struct
from zipfile import ZipFile

from catalog import digest, inventory, library_bytes
from drawing_check import active
from native import encode
from observations import ARCHIVE, attributes, member, require
from port_review import ANGLE_PATH, candidates
from properties import source_properties
from run_paths import check_run


def sample(data):
    import olefile

    meta = source_properties(data)
    require(meta.get("_ConnectPoints") == 2, "expected a two-point source")
    with olefile.OleFileIO(io.BytesIO(data)) as doc:
        info = doc.openstream("SymbolInformationCluster").read()
        (base,) = [part for kind, part in active(info) if kind == 0xBD]
        origin = struct.unpack_from("<dd", base, 22)
        points = {}
        for kind, part in active(doc.openstream("Sheet6").read()):
            if kind == 0x5E:
                oid, page = struct.unpack_from("<II", part, 6)
                require(page == 6 and oid not in points and len(part) == 40, "invalid point")
                points[oid] = struct.unpack_from("<dd", part, 24)
        ports = {}
        seen = set()
        for name in ("Unclustered Dynamic Attributes", "PSMcluster0"):
            if not doc.exists(name):
                continue
            for kind, obj in active(doc.openstream(name).read()):
                if kind != 0x89 or b"_ConnectPoint\0" not in obj:
                    continue
                (oid,) = struct.unpack_from("<I", obj, 18)
                if oid not in points:
                    continue
                props = attributes(obj)
                number = props["ForeignKey"]
                require(
                    oid not in seen
                    and number not in ports
                    and number in (1, 2)
                    and props["AngleCount"] == 1,
                    "ambiguous binding",
                )
                seen.add(oid)
                position = [round((x - o) * 1000, 10) for x, o in zip(points[oid], origin)]
                ports[number] = dict(
                    number=number,
                    relative_mm=position,
                    type=str(props["Type"]),
                    angle_deg=round(math.degrees(props["A1"]), 8) % 360,
                )
    require(
        len(points) == len(ports) == 2 and ports[1]["relative_mm"] != ports[2]["relative_mm"],
        "expected two different points",
    )
    return dict(
        ports=[ports[1], ports[2]],
        item_type=meta["_Item Type"],
        flow_code=meta.get("InlineComp.FlowDirection"),
    )


def recheck(primary, alternate):
    raw = library_bytes(primary)
    require(digest(raw) == ARCHIVE and raw == library_bytes(alternate), "archive mismatch")
    require(not primary.samefile(alternate), "two separately exported backups required")
    with ZipFile(primary) as outer, ZipFile(alternate) as other:
        member(other, "Export.dmp", 160 * 1024**2)
        schema = outer.read(member(outer, "SPPID.ddt", 16 * 1024**2))[8:].decode("utf-16")
    labels = [
        s.split("~~|~~")[2]
        for s in schema.splitlines()
        if s.startswith("Insert<<|>>7<<|>>47~~|~~2~~|~~")
    ]
    require(labels == ["End 1 is upstream (Inlet)"], "missing independent flow definition")
    selected = candidates(inventory(raw)["rows"])
    require(
        len(selected["connector"]) == 7 and len(selected["angle_check"]) == 1,
        "unexpected reference candidates",
    )
    checks = []
    with ZipFile(io.BytesIO(raw)) as symbols:
        for kind, group in selected.items():
            for row in group:
                observed = sample(symbols.read(row["path"]))
                a, b = observed["ports"]
                if kind == "angle_check":
                    require(
                        row["path"] == ANGLE_PATH
                        and observed["item_type"] == "PipingComp"
                        and observed["flow_code"] == "2"
                        and a["type"] == b["type"] == "1"
                        and (a["angle_deg"], b["angle_deg"]) == (270, 0)
                        and a["relative_mm"][0] == b["relative_mm"][1] == 0
                        and a["relative_mm"][1] < 0 < b["relative_mm"][0],
                        "angle valve mismatch",
                    )
                    observed["inlet_number"] = 1
                else:
                    require(
                        observed["item_type"] == "OPC"
                        and a["type"] == b["type"] == "3"
                        and (a["angle_deg"], b["angle_deg"]) == (180, 0)
                        and a["relative_mm"][0] < b["relative_mm"][0],
                        "connector mismatch",
                    )
                checks.append(dict(path=row["path"], sha256=row["sha256"], **observed))
    return dict(
        archive_sha256=ARCHIVE,
        flow_definition=labels[0],
        checks=checks,
        original_catalog_ui_replayed=False,
        historical_connector_identified=False,
        automatic_admissions=0,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("primary", type=Path)
    parser.add_argument("alternate", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    root = args.out.resolve()
    repo = Path(__file__).resolve().parents[2]
    check_run(parser, root, repo)
    if root.is_relative_to(repo) or root.exists():
        parser.error("use a fresh private output folder")
    result = recheck(args.primary, args.alternate)
    root.mkdir(parents=True)
    payload = encode(result)
    (root / "points.json").write_bytes(payload)
    print(
        json.dumps(
            dict(
                samples=len(result["checks"]),
                ports=sum(len(row["ports"]) for row in result["checks"]),
                automatic_admissions=0,
                sha256=digest(payload),
            )
        )
    )


if __name__ == "__main__":
    main()
