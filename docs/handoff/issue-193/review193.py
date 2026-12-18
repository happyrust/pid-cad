"""Prepare and count local engineering decisions against a sealed pair of runs."""
import argparse
from collections import Counter
from pathlib import Path
import sys

import pair193 as audit


def template(report, digest):
    return {
        "repeat_sha256": digest,
        "items": [],
        "extras": [],
        "candidates": {
            route: [
                {k: obj[k] for k in ("uid", "class", "item_tag", "name")}
                for obj in report["routes"][route]["topology"]["business_objects"]
            ] for route in audit.ROUTES
        },
        "review": {route: report["routes"][route]["topology"]["review"] for route in audit.ROUTES},
    }


def counts(report, decisions, digest):
    audit.require(decisions["repeat_sha256"] == digest, "review belongs to another batch")
    items = decisions["items"]
    audit.require(isinstance(items, list) and items, "missing original drawing inventory")
    result = {route: Counter() for route in audit.ROUTES}
    seen, used = set(), {r: set() for r in audit.ROUTES}
    pending = 0
    for item in items:
        key = item["source"].strip()
        audit.require(key and key not in seen and item["expected"].strip(), "missing or duplicate source")
        seen.add(key)
        for route in audit.ROUTES:
            row = item[route]
            status, uid = row["status"], row["uid"].strip()
            audit.require(status in ("correct", "wrong", "missed", "pending"), "invalid decision")
            if uid:
                audit.require(uid in report["routes"][route]["records"], "unknown output UID")
                audit.require(uid not in used[route], "duplicate output UID")
                used[route].add(uid)
            if status != "pending":
                audit.require(bool(uid) == (status != "missed"), "decision and UID disagree")
                audit.require(item["evidence"].strip() and item["reference"].strip(), "missing evidence")
        if any(item[r]["status"] == "pending" for r in audit.ROUTES):
            pending += 1
        else:
            for route in audit.ROUTES:
                result[route][item[route]["status"]] += 1
    for extra in decisions["extras"]:
        route, uid = extra["route"], extra["uid"].strip()
        audit.require(route in audit.ROUTES and uid in report["routes"][route]["records"]
                      and uid not in used[route] and extra["evidence"].strip(), "invalid extra")
        used[route].add(uid)
        result[route]["extra"] += 1
    return len(items) - pending, pending, result


def route_coverage(report, decisions):
    """Keep one-sided decisions visible without changing the common comparison set."""
    rows = {}
    for route in audit.ROUTES:
        outcomes = [item[route] for item in decisions["items"]]
        counts_by_status = Counter(row["status"] for row in outcomes)
        assigned = {row["uid"].strip() for row in outcomes}
        assigned.update(row["uid"].strip() for row in decisions["extras"] if row["route"] == route)
        # The editable template is not authoritative. Only compare business candidates
        # from the sealed output, never all XML records (which also include relations).
        candidates = report["routes"][route]["topology"]["business_objects"]
        unlisted = sorted({obj["uid"] for obj in candidates} - assigned)
        rows[route] = counts_by_status, unlisted
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("repeat_sha256")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--decisions", type=Path)
    args = parser.parse_args()
    summary, report = audit.verify_repeat(args.folder, args.repeat_sha256)
    audit.require(report["public_smoke"] is False, "public fixtures cannot establish engineering accuracy")
    out = args.out.resolve()
    audit.require(args.folder.resolve() not in out.parents, "keep decisions outside the sealed runs")
    if not args.decisions:
        audit.dump(out, template(report, args.repeat_sha256))
        return 0
    decisions = audit.readjson(args.decisions.read_bytes())
    n, pending, rows = counts(report, decisions, args.repeat_sha256)
    routes = route_coverage(report, decisions)
    incomplete = any(unlisted for _, unlisted in routes.values())
    changes = any(r["changed"] for r in summary["routes"].values())
    diff = any(summary["route_differences"])
    defects = any(c["wrong"] or c["missed"] or c["extra"] for c in rows.values())
    needs_review = pending or changes or diff or defects or incomplete
    with out.open("x", encoding="utf-8") as f:
        print("# 首图双格式工程复核\n", file=f)
        print(f"两路共同裁决 {n} 项，待核 {pending} 项。额外识别另计。\n", file=f)
        print("| 输入 | 正确 | 错识 | 漏识 | 额外识别 |\n|---|---:|---:|---:|---:|", file=f)
        for route, c in rows.items():
            print(f"| {route.upper()} | {c['correct']} | {c['wrong']} | {c['missed']} | {c['extra']} |", file=f)
        print("\n## 各路独立核对\n", file=f)
        print("逐路保留单边已裁决的结果。未归项指封存的业务候选中，既未关联原图清单、"
              "也未列为额外识别的对象，不直接判为多识。\n", file=f)
        print("| 输入 | 正确 | 错识 | 漏识 | 待核 | 未归项 |\n|---|---:|---:|---:|---:|---:|", file=f)
        for route, (status, unlisted) in routes.items():
            print(f"| {route.upper()} | {status['correct']} | {status['wrong']} | {status['missed']} | "
                  f"{status['pending']} | {len(unlisted)} |", file=f)
        for route, (_, unlisted) in routes.items():
            if unlisted:
                print(f"\n{route.upper()} 未归项 UID（仅限本机）\n", file=f)
                for uid in unlisted:
                    print("    " + audit.compact(uid), file=f)
        print("\n跨轮变化" + ("待复核。" if changes else "未见未解释差异。"), file=f)
        print("双路产物" + ("存在差异或渲染待核。" if diff else "未见未解释差异。"), file=f)
        tied = n and not incomplete and not pending and not changes and not diff and rows["dwg"] == rows["dxf"]
        print("已裁决项统计持平。" if tied else "格式优劣待工程复核。", file=f)
        if needs_review:
            print("先核对上述缺陷、未归项或差异，再复验受影响项和直接依赖。", file=f)
        print("按 #240 逐项扩测。仅凭同版、同格式且已独立验收的首图证据扩测相应项目。"
              "仍需核对原图清单完整性，本报告不自动放行。", file=f)
        print("受管项目与目标接收另行验收。\n\n复跑记录 SHA-256 `" + args.repeat_sha256 + "`", file=f)
    return 3 if needs_review else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (KeyError, ValueError, OSError, TypeError, AttributeError) as error:
        print("BLOCKED:", error, file=sys.stderr)
        sys.exit(2)
