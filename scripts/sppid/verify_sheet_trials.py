"""Recheck two DWG and two derived DXF trials per sheet in an offline evidence folder.

Run from any directory with python verify_sheet_trials.py <root>. Only the
sheet tokens and counts are printed. A match is a file-level result, never an
engineering judgement. Exit 1 denotes a recorded failure, skip or difference.
Exit 2 denotes missing, corrupt or inconsistent evidence.
"""

import hashlib
import json
import re
import sys
from collections import Counter
from pathlib import Path

SUFFIXES = (".pid", ".pidplot.pdf", "_Data.xml", "_Meta.xml", "_Coverage.json")
TRIALS = ("directA", "directB", "r1", "r2")


class EvidenceError(ValueError):
    pass


def require(condition, problem):
    if not condition:
        raise EvidenceError(problem)


def unique_fields(pairs):
    obj = {}
    for key, value in pairs:
        require(key not in obj, "duplicate JSON key")
        obj[key] = value
    return obj


def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"), object_pairs_hook=unique_fields)


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def safe(root, *parts):
    path = root.joinpath(*parts)
    require(path.resolve().is_relative_to(root), "path outside evidence directory")
    return path


def count_field(value, label):
    require(type(value) is int and value >= 0, label)
    return value


def check_trial(root, token, trial, extension):
    folder = safe(root, "outputs", trial, token)
    audit = load(safe(folder, "audit.json"))
    summary = load(safe(folder, "summary.json"))
    require(audit["id"] == token and audit["trial"] == trial, "wrong run identity")
    source = "direct" if extension == ".dwg" else "sheets"
    require(digest(safe(root, source, token + extension)) == audit["sha"], "input changed")
    out = safe(folder, "out")
    files = list(out.iterdir()) if out.is_dir() else []
    require(type(audit["rc"]) is int, "invalid return code")
    require(type(summary["errors"]) is list, "invalid error list")
    count_field(summary["files_failed"], "invalid failure count")
    count_field(summary["files_converted"], "invalid conversion count")
    if audit["rc"] != 0:
        require(
            not files and audit["ok"] is False and summary["files_failed"] == 1
            and summary["files_converted"] == 0 and summary["errors"]
            and not summary.get("files_sha256"),
            "failure record or output mismatch",
        )
        return None
    require(
        summary["files_converted"] == 1 and summary["files_failed"] == 0
        and not summary["errors"] and len(summary["sheets"]) == 1,
        "incomplete receipt",
    )
    expected = {token + suffix for suffix in SUFFIXES}
    require({f.name for f in files} == expected, "unexpected bundle contents")
    for f in files:
        require(f.is_file() and not f.is_symlink() and f.stat().st_size, "invalid output")
    hashes = {f.name: digest(f) for f in files}
    require(hashes == summary["files_sha256"] == audit["files"], "output changed")
    flags = summary["checks_by_sheet"][token]
    require(flags["strict_vendor"] == flags["plot"] == "passed", "unchecked output")
    log = safe(folder, "strict.log").read_text(encoding="utf-8-sig")
    require(log.strip() == "checked 2 file(s), 0 violation(s)", "strict XML check missing")
    sheet = summary["sheets"][0]
    require(sheet["drawing_name"] == token, "wrong sheet in receipt")
    require(type(sheet["skipped_items"]) is list, "invalid skipped items")
    v = sheet["pid_verification"]
    count = v["xml_rep_count"]
    require(type(count) is int and count > 0, "empty binding check")
    for field in ("matched_graphic_oids", "matched_model_uids", "matched_representation_uids"):
        require(count_field(v[field], "invalid binding count") == count, "incomplete bindings")
    for field in ("missing_graphic_oids_in_pid", "missing_model_uids_in_pid", "mismatched_links"):
        require(v[field] == [], "missing or mismatched link")
    require(
        v["spid_matches_doc_uid"] is True and v["a_level_index_consistent"] is True
        and v["b_level_pdf_bytes"] == (out / (token + ".pidplot.pdf")).stat().st_size
        and v["b_level_pdf_on_page"] > 0, "inconsistent reload or plot",
    )
    require(
        count_field(audit["links"], "invalid independent count") == count
        and count_field(audit["extra"], "invalid extra count") == 0
        and all(audit[k] is True for k in ("xml", "reloaded", "listed")),
        "independent checks incomplete",
    )
    skipped = len(sheet["skipped_items"])
    unmapped = count_field(
        summary["variant_resolution"]["unmapped_class_variant"], "invalid unmapped count"
    )
    require(skipped == audit["skipped"] and unmapped == audit["unmapped"], "skip count changed")
    require(audit["ok"] is (not skipped and not unmapped), "incorrect success flag")
    return hashes, count, skipped, unmapped


def verify_sheet(root, row):
    key = row["key"]
    require(re.fullmatch(r"F[0-9]{2}-S[0-9]{3}[A-Z]?", key), "invalid sheet token")
    require(
        digest(safe(root, "sheets", key + ".dxf")) == row["derived_sha256"],
        "derived file differs from frame manifest",
    )
    results = []
    for i, name in enumerate(TRIALS):
        retry = name + "_retry"
        if safe(root, "outputs", retry, key, "audit.json").is_file():
            require(not safe(root, "outputs", name, key, "audit.json").exists(), "ambiguous trial")
            name = retry
        results.append(check_trial(root, key, name, ".dwg" if i < 2 else ".dxf"))
    if any(x is None for x in results):
        return {"sheet": key, "status": "failed", "successful_trials": sum(x is not None for x in results)}
    dwg, again, dxf, repeated = results
    stable = dwg == again and dxf == repeated
    identical = dwg[0] == dxf[0]
    skips = max(x[2] for x in results)
    unknown = max(x[3] for x in results)
    status = "matched"
    if not stable:
        status = "unstable"
    elif skips or unknown:
        status = "review"
    elif not identical:
        status = "different"
    return {
        "sheet": key, "status": status, "repeatable": stable, "same_files": identical,
        "dwg_links": dwg[1], "dxf_links": dxf[1], "skipped": skips, "unmapped": unknown,
        "changed": [s for s in SUFFIXES if dwg[0][key + s] != dxf[0][key + s]],
    }


def verify(root):
    root = Path(root).resolve(strict=True)
    rows = []
    seen = set()
    inventory = load(safe(root, "four-audit.json"))
    for path in sorted(safe(root, "approved").glob("F*.json")):
        manifest = load(safe(root, "approved", path.name))
        require(manifest["source"] == path.stem, "wrong source identity")
        require(manifest["frames"], "empty source manifest")
        for row in manifest["frames"]:
            key = row["key"]
            require(key.startswith(path.stem + "-") and key not in seen, "duplicate or misplaced sheet")
            seen.add(key)
            rows.append(verify_sheet(root, row))
    require(isinstance(inventory, dict) and seen and seen == set(inventory),
            "sheet list differs from run inventory")
    return {"counts": dict(Counter(r["status"] for r in rows)), "sheets": rows}


def main(args):
    if len(args) != 1:
        print("Usage: verify_sheet_trials.py ROOT", file=sys.stderr)
        return 2
    try:
        result = verify(args[0])
    except (OSError, KeyError, TypeError, ValueError, IndexError, AttributeError) as exc:
        reason = str(exc) if isinstance(exc, EvidenceError) else type(exc).__name__
        print("Invalid evidence - " + reason, file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=True, indent=2))
    return int(any(s["status"] != "matched" for s in result["sheets"]))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
