"""Create an auditable R1 review table without interpreting external program codes."""
import argparse
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path

from observations import require
from review_queue import csv_cell
from run_paths import check_run


def single(fields, name):
    values = [f[1] for f in fields if len(f) > 1 and f[0] == name]
    require(len(values) == 1 and values[0].strip(), "invalid rule field " + name)
    return values[0]


def inspect_rules(rules):
    seen = set()
    links = []
    checks = []
    for rule in rules:
        require(rule.get("enabled") is False, "review cannot enable a native rule")
        fields = rule["fields"]
        number = single(fields, "Rule ID")
        require(number.isdecimal() and int(number) not in seen, "duplicate or invalid rule ID")
        seen.add(int(number))
        name = single(fields, "Name")
        left = single(fields, "Left Connect Point Type")
        right = single(fields, "Right Connect Point Type")
        # A filter belongs to its own side. Rules using other selectors leave it blank.
        side, filters = None, {"Left Item": [], "Right Item": []}
        for f in fields:
            if not f:
                continue
            if f[0] in filters:
                side = f[0]
            elif f[0] == "Begin Placement Object":
                side = None
            elif f[0] == "Filter Name" and len(f) > 1 and side:
                filters[side].append(f[1])
        links.append([number, name, " | ".join(filters["Left Item"]), left,
                      " | ".join(filters["Right Item"]), right, len(rule["checks"]),
                      "待核", "", "", ""])
        for seq, check in enumerate(rule["checks"], 1):
            cols = ("CriterionID", "Left Property Name", "Right Property Name", "Copy", "Compare",
                    "Colinear Copy", "Colinear Compare", "NonCol Copy", "NonCol Compare", "Status", "Severity")
            require(all(k in check for k in cols), "incomplete consistency condition")
            checks.append([number, seq, *(check[k] for k in cols), "待核", "", "", ""])
    return links, checks


def report(base):
    raw = (base / "rules.json").read_bytes()
    summary = json.loads((base / "summary.json").read_bytes())
    links, checks = inspect_rules(json.loads(raw))
    require(len(links) == summary["rules"] == 111 and len(checks) == summary["checks"] == 1001,
            "R1 counts differ from the supported baseline")
    out = base / "review" / "rules"
    require(out.parent.is_dir() and out.parent.resolve().parent == base, "invalid review directory")
    out.mkdir(exist_ok=False)
    result = {"rules": len(links), "checks": len(checks), "enabled": 0,
              "sha256": hashlib.sha256(raw).hexdigest(), "checks_per_rule": dict(Counter(r[6] for r in links))}
    for name, header, records in (
        ("relations", ["规则号", "原名", "左侧筛选", "左侧连接点原码", "右侧筛选", "右侧连接点原码", "检查数"], links),
        ("conditions", ["规则号", "项次", "条件号", "左属性", "右属性", "复制原码", "比较原码",
                        "共线复制", "共线比较", "非共线复制", "非共线比较", "状态原码", "严重度原码"], checks),
    ):
        with (out / (name + ".csv")).open("x", encoding="utf-8-sig", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(header + ["核验状态", "判定依据", "正例编号", "反例编号"])
            writer.writerows([csv_cell(value) for value in row] for row in records)
    (out / "counts.json").write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf8")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("delivery", type=Path)
    args = parser.parse_args()
    base = args.delivery.resolve()
    repo = Path(__file__).resolve().parents[2]
    check_run(parser, base / "review" / "rules", repo)
    require(not base.is_relative_to(repo), "private report must be outside the checkout")
    result = report(base)
    print("rules", result["rules"], "conditions", result["checks"], "enabled", result["enabled"])


if __name__ == "__main__":
    main()
