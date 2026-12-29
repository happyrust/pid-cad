"""Private terminology worksheet. Never consume sign-off fields as CAD permissions."""
import argparse
from collections import Counter
import csv
from io import BytesIO
import json
from pathlib import Path, PurePosixPath
from xml.etree import ElementTree
from zipfile import ZipFile

from catalog import digest, library_bytes, norm, bounded, GLOBE
from catalogue import ROLE, CATEGORIES, aliases, ROLE_BY_TYPE, ELEMENTS
from engineering import STANDARD, identity, role_counts, component_type, title
from properties import source_properties
from observations import ARCHIVE, DRAWINGS, member, rows, require
from review_queue import CHECKS, REASONS, csv_cell
from run_paths import check_run


def reconcile(standard, entries, live, stock):
    paths = set()
    for row in entries:
        path = row["path"]
        require(path not in paths and identity(standard, path) == row["id"], "identity mismatch")
        paths.add(path)
        require(row["role"] in ROLE and type(row["usage"]) is int and type(row["stock"]) is int
                and row["usage"] == live.get(path, 0) and row["stock"] == stock.get(path, 0),
                "reference mismatch")
        require(row["role"] != "placeholder" or not row["usage"], "placeholder in use")
    ranked = sorted((e for e in entries if e["usage"]), key=lambda e: (-e["usage"], e["path"]))
    return ranked, dict(references=sum(live.values()), stock=sum(stock.values()),
                        missing={p: live[p] for p in sorted(live.keys() - paths)},
                        directories=len({PurePosixPath(p).parent for p in paths}),
                        roles=role_counts(entries), top_100=sum(e["usage"] for e in ranked[:100]),
                        top_roles=Counter(e["role"] for e in ranked[:100]))


def audit(catalog, primary, alternate):
    require(catalog["standard_id"] == STANDARD and catalog["schema"] == "autopid.library.v1"
            and catalog["archive"] == ARCHIVE, "wrong standard or archive")
    raw = library_bytes(primary)
    require(not primary.samefile(alternate) and raw == library_bytes(alternate)
            and digest(raw) == ARCHIVE, "source archives disagree")
    with ZipFile(primary) as z:
        require(digest(z.read(member(z, "PlantData~2~711.zip", 48 * 1024**2))) == DRAWINGS,
                "wrong drawings")
        ids = [r["SP_ID"] for r in rows(z, "Drawing", ("SP_ID",))]
        require(len(set(ids)) == len(ids) == 94, "drawing identity mismatch")
        by_drawing = {key: Counter() for key in ids}
        stock = Counter()
        for row in rows(z, "Representation", ("SP_DrawingID", "FileName")):
            if row["FileName"].lower().endswith(".sym"):
                by_drawing.get(row["SP_DrawingID"], stock)[norm(row["FileName"].replace("~~", "'"))] += 1
    live = Counter()
    for counts in by_drawing.values():
        live.update(counts)
    entries = catalog["entries"]
    with ZipFile(BytesIO(raw)) as z:
        members = {norm(m.filename): m for m in z.infolist() if m.filename.lower().endswith(".sym")}
        require(len(members) == len(entries) == 728 and set(members) == {e["path"] for e in entries},
                "source path mismatch")
        index = {norm(node.attrib["CatalogItem"]): node.attrib
                 for node in ElementTree.fromstring(z.read("CatalogIndex.xml")).iter("CICatalogItem")}
        for e in entries:
            path = e["path"]
            data = bounded(z, members[path])
            require(digest(data) == e["sha256"], "source bytes changed")
            props = source_properties(data)
            kind = props.get("_Item Type")
            role = ROLE_BY_TYPE.get(kind, "element" if kind in ELEMENTS else "placeholder")
            code, _ = component_type(path, props, index.get(path))
            require((e["role"], e["code"], e["kind"], e["type_code"], e["index"], e["title"]) ==
                    (role, str(props.get("aabbcc_code", "")), kind, code, index.get(path), title(path)),
                    "catalogue metadata mismatch")
    ranked, summary = reconcile(STANDARD, entries, live, stock)
    require(len(ranked) == 296 and summary["directories"] == 73 and summary["references"] == 52289
            and summary["stock"] == 913 and len(summary["missing"]) == 2
            and sum(summary["missing"].values()) == 19 and summary["top_100"] == 50413,
            "reference baseline changed")
    return ranked, summary


def worksheet(entries, revision, profiles=()):
    """Describe the existing #273 candidate filter and #194 scope without approving any row."""
    unique = Counter(e["sha256"] for e in entries)
    kinds = {"VALVE_BALL", "VALVE_GLOBE", "INSTRUMENT", "NOZZLE", "HEAT_EXCHANGER",
             "VESSEL", "FITTING", "EQUIPMENT"}
    codes = Counter(e["code"] for e in entries)
    names = Counter(e["title"] for e in entries)
    for rank, e in enumerate(sorted(entries, key=lambda e: (-e["usage"], e["path"])), 1):
        role, path = e["role"], PurePosixPath(e["path"])
        blank = role == "placeholder"
        issues = []
        if not e["index"]:
            issues.append("缺目录索引")
        if not e["code"]:
            issues.append("缺编码")
        elif codes[e["code"]] > 1:
            issues.append("编码共用")
        if names[e["title"]] > 1:
            issues.append("同名需核路径")
        if path.stem != path.stem.strip():
            issues.append("保留文件名空格")
        if e.get("error") and not blank:
            issues.append(REASONS.get(e["error"], "视图待核"))
        if not blank and e["title"] == path.stem.strip() and e["title"].isascii():
            issues.append("缺中文候选")
        if not blank:
            issues.append("待工程人员核对定名与适用范围")
        scope = "排除" if blank else "待核"
        mapping = role == "element" and e["usage"] and not e["error"] and e["type_code"] in kinds
        specs = []
        if mapping and e["path"] in GLOBE and unique[e["sha256"]] == 1 and e["type_code"] == "VALVE_GLOBE":
            for spec in profiles:
                if (spec["family"] == GLOBE[e["path"]] and spec["source"]["symbol_sha256"] == e["sha256"]
                        and spec["source"]["view"] == e["port_sheet"] == 6):
                    specs.append(f'{spec["family"]} {spec["angle_deg"]}° {spec["nominal"]}')
        limit = "仅核对既有规格 " + "、".join(specs) if specs else scope
        yield dict(排名=rank if e["usage"] else "", 批次="排除" if blank else
                   "补样" if not e["usage"] else "高频" if rank <= 100 else "其他实图",
                   用途=ROLE[role], 类别=CATEGORIES[path.parts[0]], 目录=str(path.parent),
                   中文候选="" if "缺中文候选" in issues else e["title"], 原名=path.stem,
                   别名=aliases(e["path"]), 编码=e["code"], 类型=e["type_code"] or "",
                   在图引用=e["usage"], 库存=e["stock"], 标准=STANDARD, 原路径=e["path"],
                   身份=e["id"], 原件版本=e["sha256"], 库版本=revision,
                   待审原因="、".join(issues), 核验内容=CHECKS[role], 可查="排除" if blank else "目录",
                   图形="排除" if blank else "预览" if e.get("marks") else "待核",
                   映射="仅候选" if mapping else "排除" if blank else "未列入候选",
                   放置=limit, 接管=limit, 导出=scope,
                   术语状态=scope, 工程定名="", 复核人="", 证据编号="")


def generate(catalog_path, primary, alternate, out):
    raw = catalog_path.read_bytes()
    catalog = json.loads(raw)
    ranked, summary = audit(catalog, primary, alternate)
    revision = digest(raw)
    data = list(worksheet(catalog["entries"], revision, catalog["reviewed"]["inline_mm"]))
    require([r["身份"] for r in data[:100]] == [e["id"] for e in ranked[:100]], "order mismatch")
    out.mkdir(exist_ok=False)
    for name, records in [("top100", data[:100]), ("all", data)]:
        with (out / (name + ".csv")).open("x", encoding="utf-8-sig", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(data[0].keys())
            writer.writerows([csv_cell(v) for v in r.values()] for r in records)
    (out / "counts.json").write_text(json.dumps(dict(summary, revision=revision, approved=False),
                                                ensure_ascii=False, indent=2), encoding="utf8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("catalog", "primary", "alternate", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[2]
    check_run(parser, args.out, repo)
    from package_engineering import private_path
    private_path(args.out, [repo])
    generate(args.catalog, args.primary, args.alternate, args.out)
