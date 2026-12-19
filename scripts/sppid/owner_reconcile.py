"""Offline, read-only reconciliation of an independent owner release and a candidate.

The strict comparison never uses a name remap or allowances. An additional
Data-only comparison explains UID churn. Neither can authorize submission.
"""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import hashlib
from html import escape
import json
from pathlib import Path
import sys
from xml.etree import ElementTree as ET

import owner_baseline as ob
import xml_diff
import xml_spec_check
from precheck_and_receipt import _xml_signature, check_unique_records


def _materials(backups):
    if len(backups) != 2 or ob.digest(backups[0]) == ob.digest(backups[1]):
        raise ValueError("need two independent backup inputs")
    return tuple(ob.digest(p) for p in backups)


def _signed_shapes(d, m):
    for root in (d, m):
        for e in root.iter():
            if e.text is not None and not e.text.strip():
                e.text = None
            if e.tail is not None and not e.tail.strip():
                e.tail = None
    return _xml_signature(d), _xml_signature(m)


def _meta(data):
    return data.with_name(data.name[:-9] + "_Meta.xml")


def _format_problems(path, kind, raw, spec, plant):
    return Counter(
        v.code
        for v in xml_spec_check.check_xml_bytes(
            path.name, kind, raw, spec, strict=True, expected_plant=plant
        )
    )


def _pair(data, spec):
    meta = _meta(data)
    raw, companion = data.read_bytes(), meta.read_bytes()
    d, m = ob.xml_bytes(raw), ob.xml_bytes(companion)
    ob.identity(d, m)
    check_unique_records(d)
    check_unique_records(m)
    violations = {
        "data": _format_problems(data, "data", raw, spec, d.get("Plant")),
        "meta": _format_problems(meta, "meta", companion, spec, d.get("Plant")),
    }
    return d, m, [hashlib.sha256(x).hexdigest() for x in (raw, companion)], violations


def _meta_fields(root):
    values = {("Container", "", k): v for k, v in root.attrib.items()}
    for obj in root:
        name = obj.tag if obj.tag != "Rel" else obj.find("IRel").get("DefUID")
        for iface in obj:
            for attr, value in iface.attrib.items():
                values[name, iface.tag, attr] = value
    return values


def _field_counts(rows):
    return Counter(
        (
            row.kind,
            row.target if row.kind in ("ADDED_REL", "MISSING_REL") else row.location,
        )
        for row in rows
    )


def _endpoint_check(doc, pipes):
    endpoints = defaultdict(Counter)
    for (key, uid1, uid2), rel in doc.rels.items():
        if key == "PipingConnectors" and uid2 in pipes:
            endpoints[uid2][uid1, tuple(sorted(rel.extra_attrs.items()))] += 1
    return endpoints


def compare_pair(owner, candidate, spec=None):
    spec = spec or xml_spec_check.load_spec()
    d, m, ref_sha, ref_problems = _pair(owner, spec)
    g, n, out_sha, out_problems = _pair(candidate, spec)
    reference = xml_diff.parse_data_xml(owner)
    actual = xml_diff.parse_data_xml(candidate)
    strict = xml_diff.diff_data_docs(reference, actual, strict_pipeline_uid=True)
    diagnostic = xml_diff.diff_data_docs(reference, actual)
    uid_map = xml_diff._align_pipeline_uids(reference, actual)
    old = _endpoint_check(reference, set(uid_map.values()))
    new = _endpoint_check(actual, set(uid_map))
    link_mismatch = sum(
        not new[uid] or new[uid] != old[other] for uid, other in uid_map.items()
    )
    rel_uid = sum(
        reference.rels[k].rel_uid != actual.rels[k].rel_uid
        for k in reference.rels.keys() & actual.rels.keys()
    )
    meta1, meta2 = _meta_fields(m), _meta_fields(n)
    different = [
        ".".join(filter(None, k))
        for k in sorted(meta1.keys() | meta2.keys())
        if meta1.get(k) != meta2.get(k)
    ]
    sd, sm = _signed_shapes(d, m)
    gd, gm = _signed_shapes(g, n)
    source = sd == gd
    meta_equal = sm == gm
    fields = _field_counts(diagnostic)
    header = sorted(
        k for k in d.attrib.keys() | g.attrib.keys() if d.get(k) != g.get(k)
    )

    def census(root):
        return Counter(
            x.tag if x.tag != "Rel" else "Rel." + x.find("IRel").get("DefUID")
            for x in root
        )

    counts1, counts2 = census(d), census(g)
    return {
        "reference_sha256": ref_sha,
        "candidate_sha256": out_sha,
        "bytes_equal": ref_sha == out_sha,
        "data_equal": source,
        "meta_equal": meta_equal,
        "content_equal": source and meta_equal,
        "strict_data_diffs": len(strict),
        "relation_uid_diffs": rel_uid,
        "data_header_changes": header,
        "meta_changes": different,
        "diagnostic_data_diffs": len(diagnostic),
        "matched_pipeline_names": len(uid_map),
        "pipeline_endpoint_mismatches": link_mismatch,
        "class_counts_equal": counts1 == counts2,
        "reference_violations": ref_problems,
        "candidate_violations": out_problems,
        "reference_counts": dict(counts1),
        "candidate_counts": dict(counts2),
        "fields": [
            [kind, field, number] for (kind, field), number in sorted(fields.items())
        ],
        "strict_categories": dict(Counter(row.kind for row in strict)),
        "content_unexplained": not (source and meta_equal),
    }


def _snapshot(folder):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("expected a regular directory")
    files = {}
    for p in sorted(folder.rglob("*")):
        if p.is_symlink() or not p.resolve().is_relative_to(folder):
            raise ValueError("linked or external source")
        if p.is_file() and p.name.lower().endswith((".pid", "_data.xml", "_meta.xml")):
            files[p] = ob.digest(p)
    return files


def _index(files, label, issues):
    by_uid = defaultdict(list)
    members = {p for p in files if p.name.endswith("_Data.xml")}
    companions = {_meta(p) for p in members}
    for path in files:
        if path not in members | companions and not path.name.lower().endswith(".pid"):
            issues.append([label, "unexpected_companion"])
    for i, p in enumerate(sorted(members), 1):
        code = f"R{i:03}" if label == "reference" else f"C{i:03}"
        if _meta(p) not in files:
            issues.append([code, "missing_meta"])
            continue
        try:
            m = ob.xml_bytes(_meta(p).read_bytes())
            _, uid = ob.meta_identity(m)
            by_uid[uid.casefold()].append((code, p))
        except (OSError, ValueError, ET.ParseError, ob.expat.ExpatError):
            issues.append([code, "invalid_meta"])
    for rows in by_uid.values():
        if len(rows) > 1:
            issues.append([rows[0][0], "duplicate_document_identity"])
    return {k: v[0] for k, v in by_uid.items() if len(v) == 1}


def _report(dest, summary, rows):
    keys = (
        "sample",
        "bytes_equal",
        "content_equal",
        "data_equal",
        "meta_equal",
        "strict_data_diffs",
        "diagnostic_data_diffs",
        "relation_uid_diffs",
        "pipeline_endpoint_mismatches",
        "class_counts_equal",
        "pid_in_backup",
    )
    ob.write_csv(
        dest / "sheets.csv", keys, ([row.get(k) for k in keys] for row in rows)
    )
    ob.write_csv(
        dest / "fields.csv",
        ("sample", "kind", "field", "count"),
        ([row["sample"], *item] for row in rows for item in row["fields"]),
    )
    ob.write_csv(
        dest / "meta.csv",
        ("sample", "field"),
        ([row["sample"], key] for row in rows for key in row["meta_changes"]),
    )
    ob.write_csv(dest / "issues.csv", ("sample", "issue"), summary["issues"])
    for name, payload in [("summary.json", summary), ("details.private.json", rows)]:
        (dest / name).write_text(
            json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
        )
    parts = [
        '<!doctype html><html lang="zh"><meta charset="utf-8"><title>SPF 文件对账</title>',
        "<style>body{font:16px/1.6 system-ui;color:#183534;margin:4%}table{border-collapse:collapse;width:100%}"
        "td,th{text-align:left;border-bottom:1px solid #ccc;padding:6px}th{background:#daeae6;position:sticky;top:0}</style>",
        "<h1>SPF 历史文件对账</h1><p>仅供诊断，未授权外部送测。严格比较保留所有身份。按名比较单列管线差异。</p>",
        "<p>可比 {compared} 对　原始字节相同 {bytes_equal} 对　双文件内容相同 {content_equal} 对　"
        "候选严格格式通过 {strict_format_pairs} 对</p>".format(**summary),
        '<p><a href="fields.csv">字段</a>　<a href="meta.csv">版本</a>　<a href="issues.csv">输入异常</a></p>',
        "<table><tr><th>图</th><th>严格 Data 差异</th><th>按名差异</th><th>Meta 差异字段</th><th>内容相同</th></tr>",
    ]
    for row in rows:
        cells = [
            row["sample"],
            row["strict_data_diffs"],
            row["diagnostic_data_diffs"],
            len(row["meta_changes"]),
            "是" if row["content_equal"] else "否",
        ]
        parts.append(
            "<tr>" + "".join(f"<td>{escape(str(x))}</td>" for x in cells) + "</tr>"
        )
    (dest / "index.html").write_text(
        "".join(parts) + "</table></html>", encoding="utf-8"
    )


def run(reference, candidate, output, backups=None):
    if reference.is_symlink() or candidate.is_symlink() or output.is_symlink():
        raise ValueError("linked top-level directory")
    ref, gen, dest = (
        reference.resolve(strict=True),
        candidate.resolve(strict=True),
        output.resolve(),
    )
    if any(
        path.is_relative_to(other)
        for path, other in [(ref, gen), (gen, ref), (dest, gen), (dest, ref)]
    ):
        raise ValueError("separate input and output directories required")
    if dest.exists():
        raise ValueError("output must be new")
    before, after = _snapshot(ref), _snapshot(gen)
    issues = []
    a = _index(before, "reference", issues)
    b = _index(after, "candidate", issues)
    if not a or not b:
        issues.append(["all", "empty_input"])
    hashes = None
    archive_digests = _materials(backups) if backups else None
    if backups:
        one, two = (ob.archive(path)[0] for path in backups)
        if not one or one != two or ob.digest(backups[0]) == ob.digest(backups[1]):
            raise ValueError("need two distinct agreeing backup archives")
        hashes = one
    spec = xml_spec_check.load_spec()
    rows = []
    for key, (code, path) in a.items():
        if key not in b:
            issues.append([code, "missing_candidate"])
            continue
        other = b[key][1]
        if any(x.samefile(y) for x, y in [(path, other), (_meta(path), _meta(other))]):
            issues.append([code, "shared_input"])
            continue
        try:
            row = compare_pair(path, other, spec)
        except (ET.ParseError, ob.expat.ExpatError, OSError, ValueError) as err:
            issues.append([code, "invalid_pair_" + type(err).__name__])
            continue
        row["sample"] = code
        if hashes is not None:
            pid = path.with_name(path.name[:-9] + ".pid")
            row["pid_in_backup"] = pid in before and before[pid] == hashes.get(
                pid.name.casefold()
            )
        rows.append(row)
    for k in b.keys() - a.keys():
        issues.append([b[k][0], "unexpected_candidate"])
    if not rows:
        issues.append(["all", "no_pairs"])
    if (
        (backups and archive_digests != _materials(backups))
        or before != _snapshot(ref)
        or after != _snapshot(gen)
    ):
        raise ValueError("inputs changed during comparison")
    summary = {
        "compared": len(rows),
        "reference_documents": len(a),
        "candidate_documents": len(b),
        "issues": sorted(issues),
        "ready_for_external_submission": False,
        "mode": "history_only",
        "external_acceptance": "not_evaluated",
        "original_spf_republish": "unverified",
        "pid_in_backup": sum(r.get("pid_in_backup", False) for r in rows)
        if hashes is not None
        else None,
        **{
            k: sum(r[k] for r in rows)
            for k in (
                "bytes_equal",
                "data_equal",
                "meta_equal",
                "content_equal",
                "class_counts_equal",
                "strict_data_diffs",
                "diagnostic_data_diffs",
                "pipeline_endpoint_mismatches",
                "relation_uid_diffs",
            )
        },
        "diagnostic_data_equal": sum(not r["diagnostic_data_diffs"] for r in rows),
        "strict_format_pairs": sum(
            not any(row["candidate_violations"].values()) for row in rows
        ),
        "reference_format_pairs": sum(
            not any(row["reference_violations"].values()) for row in rows
        ),
        "unexplained_documents": sum(row["content_unexplained"] for row in rows),
        "approved_exceptions": 0,
        "strict_data_format": sum(
            not row["candidate_violations"]["data"] for row in rows
        ),
        "strict_meta_format": sum(
            not row["candidate_violations"]["meta"] for row in rows
        ),
        "backup_sha256": archive_digests,
        "spec_sha256": ob.digest(xml_spec_check.DEFAULT_SPEC_PATH),
    }
    dest.mkdir(parents=True, exist_ok=False)
    _report(dest, summary, rows)
    return summary


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for k in ("reference", "candidate", "out"):
        p.add_argument("--" + k, type=Path, required=True)
    p.add_argument("--backups", nargs=2, type=Path)
    args = p.parse_args()
    try:
        report = run(args.reference, args.candidate, args.out, args.backups)
    except (OSError, ValueError, ob.zipfile.BadZipFile) as err:
        print(str(err), file=sys.stderr)
        return 2
    print(json.dumps(report, ensure_ascii=False))
    if not report["compared"]:
        return 2
    if (
        report["issues"]
        or report["pid_in_backup"] not in (None, report["compared"])
        or report["unexplained_documents"]
        or report["strict_format_pairs"] != report["compared"]
        or report["reference_format_pairs"] != report["compared"]
        or report["bytes_equal"] != report["compared"]
    ):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
