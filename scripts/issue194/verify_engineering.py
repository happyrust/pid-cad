"""Read-only cross-check of the engineering delivery against its independent inputs."""
import argparse
from collections import Counter
import hashlib
import io
import json
from pathlib import Path
from zipfile import ZipFile
from xml.etree import ElementTree

from catalog import bounded, digest, library_bytes, norm
from observations import ARCHIVE, DRAWINGS, member, require, rows
from properties import source_properties
from run_paths import check_run


def by_name(pairs):
    result = {}
    for path, item in pairs:
        require(path and path not in result, "duplicate or absent source")
        result[path] = item
    return result


def project_files(backup, other, media):
    ref = library_bytes(backup)
    require(digest(ref) == ARCHIVE and ref == library_bytes(other), "reference archives disagree")
    with ZipFile(io.BytesIO(ref)) as lib:
        symbols = by_name((norm(i.filename), digest(bounded(lib, i))) for i in lib.infolist()
                          if i.filename.lower().endswith(".sym"))
        index = lib.read("CatalogIndex.xml")
    with ZipFile(backup) as a, ZipFile(other) as b:
        drawings = a.read(member(a, "PlantData~2~711.zip", 48 * 1024**2))
        require(digest(drawings) == DRAWINGS and drawings == b.read(
            member(b, "PlantData~2~711.zip", 48 * 1024**2)), "drawing sets disagree")
        with ZipFile(io.BytesIO(drawings), metadata_encoding="gb18030") as d:
            papers = by_name((Path(i.filename).name, digest(bounded(d, i))) for i in d.infolist()
                             if i.filename.lower().endswith(".pid"))
        maps = []
        for backup_zip in (a, b):
            data = backup_zip.read(member(backup_zip, "RefData~4~804.zip", 16 * 1024**2))
            with ZipFile(io.BytesIO(data)) as z:
                maps.append(z.read("SPPIDDataMap.xml"))
        drawing_ids = {r["SP_ID"] for r in rows(a, "Drawing", ("SP_ID",))}
        live, stock = Counter(), Counter()
        for r in rows(a, "Representation", ("SP_DrawingID", "FileName")):
            v = r["FileName"]
            if v.lower().endswith(".sym"):
                path = v.lstrip("\\").replace("\\", "/").replace("~~", "'")
                (live if r["SP_DrawingID"] in drawing_ids else stock)[path] += 1
    with ZipFile(media, metadata_encoding="gb18030") as z:
        base = "/03-reference-data/SQPlant/"
        items = by_name((i.filename.split(base, 1)[1], i) for i in z.infolist()
                        if base in i.filename and not i.is_dir())
        exact = {k[len("Symbols/"):]: digest(bounded(z, i)) for k, i in items.items()
                 if k.startswith("Symbols/") and k.lower().endswith(".sym")}
        require(symbols == exact, "S1 original files differ")
        require(index == bounded(z, items["Symbols/CatalogIndex.xml"]), "S1 index mismatch")
        require(maps[0] == maps[1] == bounded(z, items["SmartPlant Resources/SPPIDDataMap.xml"]),
                "M1 does not match this project")
        observed = by_name((Path(i.filename).name, digest(bounded(z, i))) for i in z.infolist()
                           if "/05-sample-pid/SQPlant/" in i.filename and i.filename.lower().endswith(".pid"))
        kinds = {k: source_properties(bounded(z, items["Symbols/" + k])).get("_Item Type") for k in symbols}
    indexed = by_name((norm(e.attrib["CatalogItem"]), e.attrib["ItemType"])
                      for e in ElementTree.fromstring(index).iter("CICatalogItem"))
    require(all(indexed[k] == kinds[k] for k in symbols.keys() & indexed.keys()), "S1 class mismatch")
    return symbols, indexed, live, stock, papers, observed, kinds


def inspect(entries, files, indexed, live, stock, kinds):
    table = by_name((r["path"], r) for r in entries)
    require(set(files) == set(table), "catalogue differs from native source list")
    counts = Counter()
    for key, r in table.items():
        require(r["sha256"] == files[key] and r["kind"] == kinds[key], "source identity changed")
        require(r["usage"] == live[key] and r["stock"] == stock[key], "unplaced references mixed with usage")
        require((key in indexed) == bool(r["index"]), "index mismatch")
        counts["files"] += 1
        counts["on_drawing"] += int(live[key] > 0)
        counts["needs_sample"] += int(live[key] == 0 and r["role"] != "placeholder")
        counts["excluded"] += int(r["role"] == "placeholder")
    counts["indexed"] = len(files.keys() & indexed.keys())
    counts["files_only"] = len(files.keys() - indexed.keys())
    counts["index_only"] = len(indexed.keys() - files.keys())
    counts["missing_paths"] = len(live.keys() - files.keys())
    counts["missing_uses"] = sum(live[k] for k in live.keys() - files.keys())
    counts["unplaced"] = sum(stock.values())
    counts["live"] = sum(live.values())
    return dict(counts)


def verify(args):
    require(not args.primary.samefile(args.alternate), "need separate backups")
    files, indexed, live, stock, papers, observed, kinds = project_files(
        args.primary, args.alternate, args.media)
    cat = (args.delivery / "catalog.json").read_bytes()
    payload = json.loads(cat)
    stats = inspect(payload["entries"], files, indexed, live, stock, kinds)
    require(payload["archive"] == ARCHIVE, "wrong archive")
    expected = dict(files=728, indexed=578, files_only=150, index_only=3, on_drawing=296,
                    needs_sample=431, excluded=1, missing_paths=2, missing_uses=19,
                    unplaced=913, live=52289)
    require(stats == expected, "baseline has changed")
    compare = [p for p in args.comparison.rglob("*") if p.is_file() and p.suffix.lower() == ".pid"]
    reference = Counter()
    for p in compare:
        with p.open("rb") as stream:
            reference[hashlib.file_digest(stream, "sha256").hexdigest()] += 1
    a, b = Counter(papers.values()), Counter(observed.values())
    agreement = dict(backup_media=sum((a & b).values()), backup_compare=sum((a & reference).values()),
                     media_compare=sum((b & reference).values()), three=sum((a & b & reference).values()))
    require(len(compare) == len(papers) == len(observed) == 94, "wrong comparison set")
    require(agreement == dict(backup_media=90, backup_compare=92, media_compare=88, three=88),
            "P1 drawing comparison changed")
    for name in ("catalog.json", "libraries.json", "summary.json", "resources.json", "rules.json"):
        left, right = args.delivery / name, args.repeat / name
        require(not left.samefile(right) and left.read_bytes() == right.read_bytes(),
                "repeat differs or same input " + name)
    ledger = json.loads((args.delivery / "samples/ledger.json").read_bytes())
    sample_dir = args.delivery / "samples"
    samples = by_name((r["id"], r) for r in ledger)
    for entry in payload["entries"]:
        if entry["role"] == "placeholder":
            require(entry["id"] not in samples, "empty placeholder cannot be placed")
            continue
        row = samples.pop(entry["id"])
        require(row["source"] == entry["sha256"] and row["geometry"] == entry["view_sha256"]
                and row["sample_required"] == (entry["usage"] == 0), "evidence differs from catalogue")
        if row["sample_required"]:
            require(row["file"] == entry["id"] + ".dxf"
                    and Path(row["file"]).name == row["file"]
                    and digest((sample_dir / row["file"]).read_bytes()) == row["sha256"],
                    "fixture missing or changed")
    require(not samples, "unreferenced evidence row")
    return {"baseline": stats, "versions": agreement, "replayed": True, "released": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ("primary", "alternate", "media", "delivery", "repeat", "comparison"):
        parser.add_argument("--" + k, type=Path, required=True)
    args = parser.parse_args()
    check_run(parser, args.delivery, Path(__file__).resolve().parents[2])
    print(json.dumps(verify(args), sort_keys=True))


if __name__ == "__main__":
    main()
