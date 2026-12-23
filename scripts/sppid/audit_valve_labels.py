"""Read-only valve label evidence for #264. Never writes editable P&ID models."""

import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import re
import sys
from xml.etree.ElementTree import ParseError

import phase1_network_audit as network


# Match the original line in full. A second suffix, embedded code or unknown
# note stays unresolved. The raw text and its identity always survive.
_BASE = r"(?:BV|GLV)[0-9]{3,8}"
_SINGLE = re.compile(rf"({_BASE}[A-Z]?)(?:(\(利旧\)|（利旧）)|[ \t]+([1-9][0-9]*(?:/[1-9][0-9]*)?[\"″]))?")
_BASE_CASE = re.compile(rf"{_BASE}[A-Z]?", re.IGNORECASE | re.ASCII)
_GROUP = re.compile(rf"({_BASE})([A-Z])((?:/[A-Z])+|~[A-Z])")


def candidate(text):
    """Keep split prefixes and case variants visible without matching longer codes."""
    return bool(re.match(r"^(?:BV|GLV)(?=[^A-Z]|$)", text, re.ASCII | re.IGNORECASE))


def interpret(text):
    """Return reporting candidates, without inferring which symbol owns them."""
    single = _SINGLE.fullmatch(text)
    if single:
        tag, reuse, size = single.groups()
        if reuse:
            return "reuse", (tag,)
        if size:
            return "size", (tag,)
        return ("plain" if network.TAG.fullmatch(tag) else "short"), (tag,)
    group = _GROUP.fullmatch(text)
    if group:
        root, start, more = group.groups()
        if more[0] == "~":
            if more[1] > start:
                return "range", tuple(root + chr(i) for i in range(ord(start), ord(more[1]) + 1))
        else:
            letters = (start + more).split("/")
            if len(set(letters)) == len(letters):
                return "list", tuple(root + letter for letter in letters)
    return None


def _candidates(text):
    result = interpret(text)
    if result:
        return result
    if _BASE_CASE.fullmatch(text):
        return "case", (text.upper(),)
    return "unresolved", ()


def _status(kind, peers, raw_count, single_counts, related):
    if kind == "unresolved":
        return "unresolved"
    if len(peers) > 1:
        return "collision"
    if kind in ("range", "list"):
        return "combined"
    count = single_counts[0]
    if related[0] > 1:
        return "multiple_models"
    if related[0] and not raw_count and not count:
        return "variant_only"
    if kind in ("reuse", "size", "case"):
        if raw_count:
            return "case_preserved" if kind == "case" else "annotated"
        return "base_only" if count else "unmatched"
    return "same_name" if count else "unmatched"


def compare(raw, models):
    """Compare (sheet, handle, text) with (sheet, name) for each piping component."""
    items = []
    identities = set()
    owners = defaultdict(set)
    counts = Counter((sheet, text) for sheet, text in models)
    alternatives = Counter()
    for (sheet, text), amount in counts.items():
        for tag in _candidates(text)[1]:
            alternatives[sheet, tag] += amount
    for sheet, handle, text in raw:
        if not sheet.strip() or not re.fullmatch("[a-fA-F0-9]{1,16}", handle) or not int(handle, 16):
            raise ValueError("missing source or invalid handle")
        identity = (sheet, int(handle, 16))
        if identity in identities:
            raise ValueError("repeated source entity")
        identities.add(identity)
        kind, tags = _candidates(text)
        for tag in tags:
            owners[sheet, tag].add(handle)
        items.append((sheet, handle, text, kind, tags))

    result = []
    for sheet, handle, text, kind, tags in items:
        peers = sorted({h for tag in tags for h in owners[sheet, tag]})
        same = counts[sheet, text]
        singles = [counts[sheet, tag] for tag in tags]
        related = [alternatives[sheet, tag] for tag in tags]
        result.append({
            "sheet": sheet, "handle": handle, "text": text, "kind": kind, "tags": list(tags),
            "peers": peers, "raw_models": same, "single_models": singles,
            "related_models": related, "status": _status(kind, peers, same, singles, related),
            "approved": False,
        })
    return result


def observe(source, data):
    """Collect full text labels from a single split DXF and its direct Data export."""
    import ezdxf

    stem = source.stem
    if source.suffix.lower() != ".dxf" or data.name != stem + "_Data.xml":
        raise ValueError("wrong input names")
    parsed = network.pair.data_xml(data)
    if parsed["header"]["DocName"] != stem:
        raise ValueError("wrong exported document")
    labels = []
    try:
        drawing = ezdxf.readfile(source)
    except ezdxf.DXFError as error:
        raise ValueError("invalid DXF") from error
    for item in drawing.modelspace():
        if item.dxftype() in ("TEXT", "MTEXT", "ATTRIB"):
            text = item.plain_text().strip()
            if candidate(text):
                labels.append((stem, item.dxf.handle, text))
    models = [(stem, parsed["records"][uid]["fields"]["IObject"].get("Name", "").strip())
              for uid, kind in parsed["kinds"].items() if kind == "PIDPipingComponent"]
    return compare(labels, models)


def _fingerprints(files):
    result = []
    for file in files:
        with network.checked(file).open("rb") as stream:
            result.append(hashlib.file_digest(stream, "sha256").hexdigest())
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args(argv)
    try:
        files = (args.source, args.data)
        digests = _fingerprints(files)
        rows = observe(*files)
        if digests != _fingerprints(files):
            raise ValueError("input changed during scan")
        counts = dict(Counter(row["status"] for row in rows))
        payload = {"approved": False, "inputs": digests, "rows": rows, "counts": counts}
        with network.checked(args.out).open("x", encoding="utf-8") as stream:
            json.dump(payload, stream, ensure_ascii=False, indent=2)
    except (OSError, ValueError, KeyError, ImportError, ParseError, network.pair.AuditError) as error:
        print("Invalid input or output:", type(error).__name__, file=sys.stderr)
        return 2
    print(json.dumps(counts, sort_keys=True))
    complete = rows and all(r["status"] == "same_name" and r["kind"] == "plain" for r in rows)
    return 0 if complete else 1


if __name__ == "__main__":
    sys.exit(main())
