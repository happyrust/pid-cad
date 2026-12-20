"""Prepare and check a local #257 engineering review without changing any gate.

Generate an editable CSV with --ledger and --out. Supply --review to check a
filled copy against the same ledger and priority drawings. Exit 3 means held,
2 means invalid evidence, 0 means no duplicate groups in the supplied report.
"""
import argparse
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path

from phase1_tag_inventory import checked_groups, load, require

FIXED = ("group_id", "priority", "sheet", "source_sha256", "class", "tag",
         "source_kind", "sources")
EDITABLE = ("decision", "scope", "evidence_ref", "reviewer", "proposed_action")
DECISIONS = {"same_object", "misassigned", "true_duplicate", "insufficient"}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def formula(text):
    return text.lstrip().startswith(("=", "+", "-", "@"))


def display(text):
    return "'" + text if formula(text) else text


def describe(hit):
    def handles(values):
        return ",".join(f"0x{h:X}" for h in values) or "-"

    primary = handles([hit["handle"]]) if hit["handle"] is not None else "-"
    lines = [f"owner={primary} at={hit['at']} members={handles(hit['members'])} "
             f"labels={handles(hit['labels'])}"]
    for source in hit.get("borrowed", []):
        lines.append(f"borrowed=0x{source['circle']:X} labels={handles(source['labels'])}")
    return " ".join(lines)


def build_rows(report, priority_drawings):
    groups = checked_groups(report)
    totals = report["summary"]
    require(all(type(n) is int for n in report["counts"].values()), "invalid count")
    for key in ("sheets", "blocked", "groups", "hits", "excess"):
        require(type(totals[key]) is int, "invalid summary")
    for key in ("by_evidence", "by_class"):
        require(all(type(n) is int for n in totals[key].values()), "invalid subtotal")
    hashes = report["hashes"]
    # The full drawing set matters when deciding the scope of a repeated tag.
    scope = hashlib.sha256(json.dumps(hashes, sort_keys=True).encode()).hexdigest()
    priority = set()
    for path in priority_drawings:
        sha = digest(path)
        matches = [name for name, value in hashes.items() if value == sha]
        require(len(matches) == 1 and report["counts"][matches[0]] > 0,
                "priority drawing missing, ambiguous or no longer blocked")
        require(matches[0] not in priority, "repeated priority drawing")
        priority.add(matches[0])
    rows = []
    for name, cls, tag in sorted(groups, key=lambda k: (k[0] not in priority, k)):
        group = groups[name, cls, tag]
        # The ordered tag text handles, member handles and coordinates all
        # belong to the source identity. Never key a decision by tag alone.
        require(group.get("action", "hold") == "hold", "inventory cannot release a group")
        raw = json.dumps([scope, group], sort_keys=True, allow_nan=False)
        row = {"group_id": hashlib.sha256(raw.encode()).hexdigest(),
               "priority": "#264" if name in priority else "",
               "sheet": display(name), "source_sha256": hashes[name],
               "class": display(cls), "tag": display(tag),
               "source_kind": group["evidence"],
               "sources": "\n".join(map(describe, group["hits"]))}
        row.update(dict.fromkeys(EDITABLE, ""))
        rows.append(row)
    return rows


def write_rows(path, rows):
    with path.open("x", encoding="utf-8-sig", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=FIXED + EDITABLE)
        writer.writeheader()
        writer.writerows(rows)


def check_review(rows, path):
    expected = {r["group_id"]: r for r in rows}
    decisions = {}
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream, strict=True)
        require(reader.fieldnames == list(FIXED + EDITABLE), "invalid review columns")
        for row in reader:
            require(None not in row and None not in row.values(), "wrong field count")
            key = row["group_id"]
            require(key in expected and key not in decisions, "unknown or repeated group")
            require(all(row[k] == expected[key][k] for k in FIXED), "source evidence changed")
            fields = {k: row[k].strip() for k in EDITABLE}
            if any(fields.values()):
                require(fields["decision"] in DECISIONS, "unknown or missing decision")
                require(all(fields.values()) and not any(map(formula, fields.values())),
                        "missing or unsafe review detail")
            decisions[key] = fields
    require(decisions.keys() == expected.keys(), "incomplete review sheet")
    counts = Counter(v["decision"] for v in decisions.values())
    return {"held_groups": len(rows), "held_sheets": len({r["sheet"] for r in rows}),
            "awaiting": counts[""], "submitted": len(rows) - counts[""],
            "groups": [{"group_id": k, **decisions[k], "action": "hold"} for k in expected]}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ledger", type=Path, required=True)
    parser.add_argument("--priority-dwg", type=Path, action="append", default=[])
    parser.add_argument("--review", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        before = digest(args.ledger)
        report = load(args.ledger)
        rows = build_rows(report, args.priority_dwg)
        if args.review:
            version = digest(args.review)
            result = check_review(rows, args.review)
            require(version == digest(args.review), "review changed while reading")
            result.update(ledger_sha256=before, review_sha256=version)
        require(before == digest(args.ledger), "ledger changed while reading")
        if args.review:
            with args.out.open("x", encoding="utf8") as f:
                json.dump(result, f, ensure_ascii=False, indent=2)
            print(f"submitted={result['submitted']} awaiting={result['awaiting']}")
        else:
            write_rows(args.out, rows)
        print(f"held={len(rows)} priority={sum(bool(row['priority']) for row in rows)}")
        return 3 if rows or report.get("delta", {}).get("affected_sheets") else 0
    except (OSError, KeyError, ValueError, TypeError, AttributeError, csv.Error) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    raise SystemExit(main())
