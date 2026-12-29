"""Read-only comparison of returned terminology rows against the frozen catalogue."""
import argparse
import csv
import json
from pathlib import Path
import re
import unicodedata

from catalog import digest
from engineering import STANDARD, identity
from observations import ARCHIVE, require
from review_queue import csv_cell
from terms import worksheet


FIELDS = ("工程定名", "复核人", "证据编号")
PLACEHOLDERS = {"-", "—", "无", "待核", "待审", "待签", "待补", "未签", "未填", "待定",
                "待提供", "待复核", "暂无", "未提供", "未签字", "待签字", "无依据", "无证据",
                "n/a", "none", "null", "tbd"}


def reference(catalog):
    """Use the already verified local catalogue as the trusted version, never the response."""
    require(catalog.is_file() and catalog.stat().st_size <= 64 * 1024**2, "目录文件不可用")
    raw = catalog.read_bytes()
    data = json.loads(raw)
    require(isinstance(data, dict) and data["schema"] == "autopid.library.v1" and data["archive"] == ARCHIVE
            and data["standard_id"] == STANDARD, "库来源或标准不符")
    entries = data["entries"]
    require(isinstance(entries, list) and len(entries) == 728 and len({e["id"] for e in entries}) == 728, "目录身份数量异常")
    for e in entries:
        require(e["id"] == identity(STANDARD, e["path"]) and type(e["usage"]) is int
                and e["usage"] >= 0 and (not e["usage"] or e["role"] != "placeholder"),
                "目录身份或引用异常")
    expected = [row for row in worksheet(entries, digest(raw), data["reviewed"]["inline_mm"])
                if row["批次"] == "高频"]
    require(len(expected) == 100 and sum(r["在图引用"] for r in expected) == 50413,
            "高频分母不符")
    return [{k: csv_cell(v) for k, v in row.items()} for row in expected]


def valid_field(field, value):
    text = unicodedata.normalize("NFKC", value).strip()
    if not text or text.casefold() in PLACEHOLDERS or text.startswith(("=", "+", "-", "@")):
        return False
    if any(unicodedata.category(c) in ("Cc", "Cf") for c in value):
        return False
    if field == "工程定名":
        return bool(re.search(r"[\u3400-\u4dbf\u4e00-\u9fff\U00020000-\U000323af]", text))
    return any(c.isalnum() for c in text)


def check(expected, receipt):
    """Match by full stable ID. Changed scope/metadata invalidates the whole response."""
    by_id = {r["身份"]: r for r in expected}
    require(len(by_id) == len(expected) == 100, "基准表须含 100 个不同身份")
    seen, pending, problems = set(), [], []
    with receipt.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.reader(stream, strict=True)
        columns = next(reader, [])
        require(len(columns) == len(expected[0]) and set(columns) == set(expected[0]),
                "列名重复、缺失或多余")
        for line, cells in enumerate(reader, 2):
            require(len(cells) == len(columns), f"第 {line} 行列数不符")
            row = dict(zip(columns, cells, strict=True))
            key = row["身份"]
            require(key in by_id, f"第 {line} 行身份不在高频表")
            require(key not in seen, f"第 {line} 行身份重复")
            seen.add(key)
            base = by_id[key]
            for field in base:
                if field not in FIELDS:
                    require(row[field] == base[field], f"第 {line} 行「{field}」与基准不符")
            rank = int(base["排名"])
            if not any(row[k].strip() for k in FIELDS):
                pending.append(rank)
                continue
            bad = [k for k in FIELDS if not valid_field(k, row[k])]
            if bad:
                problems.append(dict(rank=rank, fields=bad))
    require(len(seen) == len(by_id), f"缺少 {len(by_id) - len(seen)} 个身份")
    return dict(complete=len(seen) - len(pending) - len(problems), pending=len(pending),
                invalid=len(problems), pending_ranks=sorted(pending),
                problems=sorted(problems, key=lambda p: p["rank"]), approved=False)


def main(argv=None):
    parser = argparse.ArgumentParser(description="核对高频 100 项回填，仅检查字段，不签收")
    parser.add_argument("--catalog", type=Path, required=True, help="已核实的同版 catalog.json")
    parser.add_argument("--receipt", type=Path, required=True, help="高频 100 项 UTF-8 CSV 副本")
    args = parser.parse_args(argv)
    try:
        result = check(reference(args.catalog), args.receipt)
    except (OSError, UnicodeError, csv.Error, KeyError, TypeError, AttributeError, json.JSONDecodeError):
        result = dict(error="目录或回填表无法读取，请检查文件、格式和编码", approved=False)
    except ValueError as exc:
        result = dict(error=str(exc), approved=False)
    print(json.dumps(result, ensure_ascii=False))
    if "error" in result or result["invalid"]:
        return 2
    return 1 if result["pending"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
