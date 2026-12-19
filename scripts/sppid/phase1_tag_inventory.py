"""Compare a private recognition inventory with a frozen sheet list and UI replay.

Exit 0 means the observations match and no duplicate remains, 3 means review
is required and 2 indicates inconsistent evidence. Never merge objects here.
"""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import re


def require(value, why):
    if not value:
        raise ValueError(why)


def load(path):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs), "duplicate JSON key")
        return obj
    return json.loads(path.read_bytes(), object_pairs_hook=unique)


def evidence(hits):
    borrowed_sets = []
    ambiguous = False
    incomplete = False
    for item in hits:
        sources = item.get("borrowed", [])
        require(isinstance(sources, list), "invalid bubble list")
        ids = set()
        for source in sources:
            require(isinstance(source, dict), "invalid bubble source")
            circle, text = source["circle"], source["labels"]
            require(type(circle) is int and circle > 0 and isinstance(text, list) and
                    all(type(h) is int and h > 0 for h in text) and
                    len(set(text)) == len(text) and circle not in text, "invalid bubble handles")
            ids.update([circle, *text])
            incomplete |= not text
            ambiguous |= len(text) != 2
        ambiguous |= len(sources) > 1
        borrowed_sets.append(ids)
    owners, labels, handles = [], [], []
    for obj in hits:
        xy = obj["at"]
        require(isinstance(xy, list) and len(xy) == 2 and all(
            type(v) in (int, float) and math.isfinite(v) for v in xy), "invalid source position")
        handle = obj["handle"]
        members, text = obj["members"], obj["labels"]
        require(isinstance(members, list) and isinstance(text, list), "expected handle arrays")
        ids = members + text + ([] if handle is None else [handle])
        require(all(type(v) is int and v > 0 for v in ids), "invalid handle")
        handles.append(handle)
        owners.append(set(members) | ({handle} if handle else set()))
        labels.append(set(text))
    if (incomplete or any(not x for x in owners) or
            any(not own and not bubble for own, bubble in zip(labels, borrowed_sets))):
        return "incomplete"
    primary = [h for h in handles if h is not None]
    if len(primary) > len(set(primary)):
        return "shared_object"
    for cells, reason in [(labels, "shared_label"), (owners, "overlap")]:
        seen = set()
        for group in cells:
            if not seen.isdisjoint(group):
                return reason
            seen.update(group)
    if any(borrowed_sets):
        for i, ids in enumerate(borrowed_sets):
            if any(ids & other for other in borrowed_sets[:i]):
                return "shared_bubble"
            if any(ids & own for own in owners + labels):
                return "overlap"
        return "ambiguous_bubble" if ambiguous else "borrowed_sources"
    return "distinct_sources"


def evaluate(rows):
    require(isinstance(rows, list) and rows, "empty inventory")
    groups, counts, hashes = [], {}, {}
    for sheet in rows:
        name, digest = sheet["name"], sheet["sha256"]
        require(isinstance(name, str) and name and Path(name).name == name and
                "/" not in name and "\\" not in name and name not in counts, "invalid or repeated sheet")
        require(re.fullmatch("[a-fA-F0-9]{64}", digest), "missing drawing digest")
        hashes[name] = digest.lower()
        counts[name] = 0
        seen = set()
        require(isinstance(sheet["groups"], list), "invalid groups")
        for item in sheet["groups"]:
            cls, tag, hits = item["class"], item["tag"], item["hits"]
            require(all(isinstance(t, str) and t.strip() == t and t for t in (cls, tag)),
                    "empty or untrimmed identity")
            require((cls, tag) not in seen, "repeated group")
            seen.add((cls, tag))
            require(isinstance(hits, list) and len(hits) >= 2, "invalid group")
            counts[name] += len(hits) - 1
            groups.append({"sheet": name, "class": cls, "tag": tag, "hits": hits,
                           "evidence": evidence(hits), "status": "review"})
    summary = {"sheets": len(rows), "blocked": sum(v > 0 for v in counts.values()),
               "groups": len(groups), "hits": sum(len(g["hits"]) for g in groups),
               "excess": sum(counts.values()),
               "by_evidence": dict(Counter(g["evidence"] for g in groups)),
               "by_class": dict(Counter(g["class"] for g in groups))}
    return {"summary": summary, "hashes": hashes, "counts": counts, "groups": groups}


def compare(report, hashes, ui):
    require(isinstance(ui, list) and len(ui) == len(hashes), "UI scope changed")
    require(report["hashes"] == hashes, "drawing versions or scope differ")
    counts = {}
    for row in ui:
        name, n = row["name"], row["duplicates"]
        require(name not in counts and type(n) is int and n >= 0, "invalid UI row")
        require(row["strict"] is True and row["error"] is None, "invalid recognition")
        counts[name] = n
    require(counts == report["counts"], "compare every file, not just totals")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ["manifest", "inventory", "recognized", "out"]:
        parser.add_argument("--" + arg, required=True, type=Path)
    a = parser.parse_args(argv)
    try:
        manifest = load(a.manifest)
        hashes = {}
        for source in manifest["sources"]:
            for row in source["sheets"]:
                if not row["included"]:
                    continue
                name = row["stem"] + ".dwg"
                require(name not in hashes and Path(name).name == name and "/" not in name and
                        "\\" not in name, "invalid manifest entry")
                path = a.manifest.parent / "drawings" / name
                hashes[name] = hashlib.sha256(path.read_bytes()).hexdigest()
                require(hashes[name] == row["sha256"].lower(), "drawing changed")
        report = evaluate(load(a.inventory))
        compare(report, hashes, load(a.recognized))
        report["inputs"] = {k: hashlib.sha256(v.read_bytes()).hexdigest()
                            for k, v in vars(a).items() if k != "out"}
        with a.out.open("x", encoding="utf-8") as f:
            json.dump(report, f, ensure_ascii=False, indent=2, allow_nan=False)
        print(json.dumps(report["summary"], sort_keys=True))
        return 3 if report["groups"] else 0
    except (OSError, ValueError, KeyError, TypeError, OverflowError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    raise SystemExit(main())
