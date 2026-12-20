"""Compare a historical object set with a separate candidate for manual investigation."""

from __future__ import annotations
import argparse
import json
from pathlib import Path
from collections import Counter, defaultdict
from xml.parsers import expat
from xml.etree import ElementTree as ET

import owner_baseline as base


def load_pair(data, meta):
    a, b = base.xml_bytes(data.read_bytes()), base.xml_bytes(meta.read_bytes())
    base.identity(a, b)
    return a


def named(doc):
    rows = defaultdict(list)
    for item in doc:
        if item.tag in (
            "Rel",
            "PIDDrawing",
            "PIDRepresentation",
            "PIDPipingPort",
            "PIDSignalPort",
            "PIDProcessPoint",
        ):
            continue
        name = base.attr(item.find("IObject"), "Name").strip()
        if name:
            rows[item.tag, name].append(item)
    return rows


def properties(item):
    # Repeated interfaces and attributes are multisets, not last-write-wins.
    result = defaultdict(Counter)
    for t in item:
        for k, v in t.attrib.items():
            if t.tag == "IObject" and k in ("Name", "UID"):
                continue
            result[t.tag, k][v] += 1
    return result


def counts(doc):
    return Counter(
        "Rel." + base.attr(e.find("IRel"), "DefUID") if e.tag == "Rel" else e.tag
        for e in doc
    )


def compare(original, candidate, out):
    out.mkdir(parents=True, exist_ok=False)
    left, right = named(original), named(candidate)
    matched = Counter()
    values = Counter()
    names = Counter()
    private = []
    for cls, name in sorted(set(left) | set(right)):
        a, b = left.get((cls, name), []), right.get((cls, name), [])
        if len(a) != 1 or len(b) != 1:
            state = (
                "ambiguous"
                if len(a) > 1 or len(b) > 1
                else "only_owner"
                if a
                else "only_candidate"
            )
            names[cls, state] += 1
            private.append([cls, name, state, "", "", "", ""])
            continue
        matched[cls] += 1
        x, y = properties(a[0]), properties(b[0])
        for key in sorted(set(x) | set(y)):
            state = (
                "only_owner"
                if key not in y
                else "only_candidate"
                if key not in x
                else "equal"
                if x[key] == y[key]
                else "changed"
            )
            values[cls, *key, state] += 1
            if state != "equal":
                private.append(
                    [
                        cls,
                        name,
                        state,
                        *key,
                        json.dumps(x.get(key), ensure_ascii=False, sort_keys=True),
                        json.dumps(y.get(key), ensure_ascii=False, sort_keys=True),
                    ]
                )
    aa, bb = counts(original), counts(candidate)
    base.write_csv(
        out / "shape.csv",
        ["class_or_relation", "owner", "candidate", "delta"],
        ([k, aa[k], bb[k], bb[k] - aa[k]] for k in sorted(set(aa) | set(bb))),
    )
    base.write_csv(
        out / "attributes.csv",
        ["class", "interface", "attribute", "status", "count"],
        ([*k, n] for k, n in sorted(values.items())),
    )
    base.write_csv(
        out / "name-review.csv",
        ["class", "status", "distinct_names"],
        ([*k, n] for k, n in sorted(names.items())),
    )
    base.write_csv(
        out / "details.private.csv",
        [
            "class",
            "name",
            "status",
            "interface",
            "attribute",
            "owner_values",
            "candidate_values",
        ],
        private,
    )
    total = Counter()
    for (_, _, _, state), n in values.items():
        total[state] += n
    summary = dict(
        mode="diagnostic_only",
        ready_for_external_submission=False,
        same_doc_uid=original.get("DocUID") == candidate.get("DocUID"),
        matched_names=sum(matched.values()),
        matched_by_class=matched,
        comparison=total,
        unmatched_keys=sum(names.values()),
        owner_observations=base.graph(original)[3],
        candidate_observations=base.graph(candidate)[3],
    )
    (out / "comparison.json").write_text(
        json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf8"
    )
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for f in ("owner-data", "owner-meta", "candidate-data", "candidate-meta", "out"):
        parser.add_argument("--" + f, type=Path, required=True)
    a = parser.parse_args()
    try:
        pairs = [a.owner_data, a.owner_meta, a.candidate_data, a.candidate_meta]
        if len({p.resolve(strict=True) for p in pairs}) != 4:
            raise ValueError("four separate inputs required")
        hashes = [base.digest(p) for p in pairs]
        original = load_pair(a.owner_data, a.owner_meta)
        candidate = load_pair(a.candidate_data, a.candidate_meta)
        if hashes != [base.digest(p) for p in pairs]:
            raise ValueError("inputs changed")
        result = compare(original, candidate, a.out)
    except (ValueError, OSError, expat.ExpatError, ET.ParseError) as e:
        print("Comparison unavailable:", type(e).__name__)
        return 2
    print(
        "Unique same-class names:", result["matched_names"], "external sign-off: false"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
