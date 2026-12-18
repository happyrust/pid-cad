"""Audit an authorised RefData archive locally without extracting its contents."""
import argparse
import hashlib
import io
import json
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree
from zipfile import BadZipFile, ZipFile

LIBRARY = "refdata~4~681.zip"
EXPECTED_BYTES = 6_129_918
EXPECTED_PREFIX = "87459747a657"
EXPECTED_COUNT = 728
GLOBE = {f"Piping/Valves/2 Way Common/Globe Valve Type {i}.sym": f"G{i}" for i in (1, 2)}
LABELS = {"G1": "截止阀一型", "G2": "截止阀二型"}
TITLES = {"equipment": "设备", "equipment components": "设备部件", "piping": "管道",
          "instrumentation": "仪表", "design": "设计"}
MAX_MEMBER = 16 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def norm(name):
    path = name.replace("\\", "/").lstrip("\\/")
    if not path or ":" in path or any(p in ("", ".", "..") for p in path.split("/")):
        raise ValueError("unsafe or ambiguous relative path")
    return path


def bounded(z, member):
    if member.file_size > MAX_MEMBER:
        raise ValueError("oversize reference member")
    return z.read(member)


def library_bytes(source):
    with ZipFile(source) as outer:
        inner = [m for m in outer.infolist() if m.filename.replace("\\", "/").split("/")[-1].lower() == LIBRARY]
        if len(inner) > 1:
            raise ValueError("multiple reference archives")
        if inner:
            return bounded(outer, inner[0])
    if source.stat().st_size > MAX_MEMBER:
        raise ValueError("expected a reference archive or one backup containing it")
    return source.read_bytes()


def role(path, kind):
    parts = path.lower().split("/")[:-1]
    if kind == "Label" or any(p.startswith("labels") for p in parts):
        return "label_template"
    if kind in ("_Gap", "ItemNote") or "gaps" in parts or parts[:1] == ["design"]:
        return "annotation"
    if kind in ("PipeRun", "SignalRun") or "routing" in parts or "signal line" in parts:
        return "line_style"
    if kind in ("OPC", "AreaBreak") or any("opc's" in p for p in parts):
        return "connector"
    if "segment breaks" in parts or not parts or parts[0] not in TITLES:
        return "unresolved"
    return "element"


def inventory(raw):
    indexed = defaultdict(list)
    rows = []
    with ZipFile(io.BytesIO(raw)) as z:
        files = [m for m in z.infolist() if not m.is_dir()]
        indices = [m for m in files if norm(m.filename).lower() == "catalogindex.xml"]
        if len(indices) > 1:
            raise ValueError("duplicate CatalogIndex")
        if indices:
            root = ElementTree.fromstring(bounded(z, indices[0]))
            for node in root.iter():
                item = node.get("CatalogItem")
                if item and item.lower().endswith(".sym"):
                    indexed[norm(item).casefold()].append({k: node.get(k) for k in
                        ("ItemType", "Class", "Subclass", "Type", "IsDefForType")})
        members = [m for m in files if m.filename.lower().endswith(".sym")]
        if len(members) > 4096 or sum(m.file_size for m in members) > 512 * 1024**2:
            raise ValueError("reference set exceeds audit limits")
        for m in members:
            path = norm(m.filename)
            if m.filename.startswith(("/", "\\")):
                raise ValueError("absolute source path")
            key = path.casefold()
            records = indexed.get(key, [])
            kind = records[0]["ItemType"] if len(records) == 1 else None
            family = GLOBE.get(path)
            data = bounded(z, m)
            label = LABELS.get(family)
            purpose = role(path, kind)
            name = path.split("/")[-1][:-4]
            rows.append(dict(path=path, name=name, family=family, label=label,
                             category="阀门" if family else TITLES.get(path.split("/")[0].lower()),
                             directory=path.rpartition("/")[0], role_hint=purpose, index=records,
                             sha256=digest(data), size=len(data), issues=[],
                             disposition="pending", graphic=False, placed=False, connected=False))
    if not rows:
        raise ValueError("no symbols")
    paths = Counter(r["path"].casefold() for r in rows)
    names = Counter(r["name"].casefold() for r in rows)
    hashes = Counter(r["sha256"] for r in rows)
    for row in rows:
        issues = row["issues"]
        if paths[row["path"].casefold()] != 1:
            issues.append("ambiguous_path")
        if names[row["name"].casefold()] > 1:
            issues.append("repeated_name")
        if hashes[row["sha256"]] > 1:
            issues.append("repeated_bytes")
        if len(row["index"]) != 1:
            issues.append("ambiguous_index" if row["index"] else "unindexed")
        if not row["size"]:
            issues.append("empty")
        if not row["label"]:
            issues.append("name_unreviewed")
        if row["role_hint"] == "unresolved":
            issues.append("role_unreviewed")
    rows.sort(key=lambda r: (r["path"], r["sha256"]))
    target = len(raw) == EXPECTED_BYTES and digest(raw).startswith(EXPECTED_PREFIX)
    target = target and len(paths) == len(rows) == EXPECTED_COUNT and len(indices) == 1
    missing = sorted(set(indexed) - set(paths))
    summary = dict(target_archive=target, inventoried=len(rows), distinct_paths=len(paths),
                   indexed=sum(bool(r["index"]) for r in rows), index_only=len(missing),
                   issues=dict(Counter(i for r in rows for i in r["issues"])),
                   families=[r["family"] for r in rows if r["family"]],
                   graphic=0, placed=0, connected=0, pending=len(rows))
    return dict(archive_sha256=digest(raw), summary=summary, rows=rows, index_only=missing)


def review_draft(row):
    return dict(path=row["path"], sha256=row["sha256"], role=row["role_hint"],
                label=row["label"], category=row["category"], reason=None,
                requires_connection=None, disposition="pending", evidence={})


def reconcile(report, reviews):
    """Join private, per-source decisions without granting permissions to CAD."""
    if not report["summary"]["target_archive"]:
        raise ValueError("review requires the target archive")
    if reviews["archive_sha256"] != report["archive_sha256"]:
        raise ValueError("review refers to another archive")
    decisions = {}
    for decision in reviews["rows"]:
        key = decision["path"]
        if key in decisions:
            raise ValueError("duplicate review")
        decisions[key] = decision
    counts = Counter()
    for row in report["rows"]:
        review = decisions.pop(row["path"], None)
        if review is None or review == review_draft(row):
            counts["pending"] += 1
            continue
        role = review["role"]
        disposition = review["disposition"]
        if review["sha256"] != row["sha256"] or role not in (
                "element", "connector", "line_style", "label_template", "annotation"):
            raise ValueError("unmatched source or role")
        if disposition not in ("available", "preview", "pending", "inapplicable"):
            raise ValueError("invalid disposition")
        for field in ("reason", "category", "label"):
            if not isinstance(review[field], str) or not review[field].strip():
                raise ValueError("missing review detail")
        evidence = review["evidence"]
        if not isinstance(evidence, dict) or set(evidence) - {"graphic", "placed", "connected"}:
            raise ValueError("invalid review evidence")
        if any(not isinstance(value, str) or not value.strip() for value in evidence.values()):
            raise ValueError("missing evidence reference")
        needs = review["requires_connection"]
        if type(needs) is not bool or (needs and role not in ("element", "connector")):
            raise ValueError("invalid connection requirement")
        if row["family"] and (not needs or role != "element"):
            raise ValueError("globe valves require connection evidence")
        if ("placed" in evidence and "graphic" not in evidence
                or "connected" in evidence and (not needs or "placed" not in evidence)
                or disposition == "available" and ("placed" not in evidence or needs and "connected" not in evidence)
                or disposition == "preview" and ("graphic" not in evidence or "placed" in evidence)
                or disposition == "inapplicable" and (evidence or row["family"])
                or evidence and ("empty" in row["issues"] or "ambiguous_path" in row["issues"])):
            raise ValueError("inconsistent admission evidence")
        row.update({k: review[k] for k in ("label", "category", "reason", "role",
                   "requires_connection", "disposition", "evidence")})
        counts[disposition] += 1
        for kind in ("graphic", "placed", "connected"):
            row[kind] = kind in evidence
            counts[kind] += int(row[kind])
    if decisions:
        raise ValueError("unknown review path")
    for key in ("pending", "preview", "available", "inapplicable", "graphic", "placed", "connected"):
        report["summary"][key] = counts[key]
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--out", type=Path, required=True, help="New private directory outside the checkout")
    parser.add_argument("--reviews", type=Path, help="Private source decisions and local evidence references")
    args = parser.parse_args()
    try:
        out = args.out.resolve()
        if out.is_relative_to(Path(__file__).resolve().parents[2]):
            raise ValueError("keep private material outside this repository")
        report = inventory(library_bytes(args.archive))
        if args.reviews:
            reconcile(report, json.loads(args.reviews.read_text(encoding="utf-8")))
        out.mkdir(parents=True, exist_ok=False)
        (out / "inventory.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        print(json.dumps(report["summary"], ensure_ascii=False))
        if not report["summary"]["target_archive"]:
            return 2
        return 3 if args.reviews and report["summary"]["pending"] else 0
    except (KeyError, TypeError, ValueError, OSError, ElementTree.ParseError, BadZipFile, RuntimeError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    raise SystemExit(main())
