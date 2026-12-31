"""Recheck two DWG and two derived DXF trials per sheet in an offline evidence folder.

ROOT alone is a diagnostic. For scope verification supply --require-baseline,
--baseline, --baseline-sha256 and --originals from an independent intake.
A match is a file-level result, never an engineering judgement.
Exit 1 denotes a recorded failure, skip or difference.
Exit 2 denotes missing, corrupt or inconsistent evidence.
"""

import argparse
import hashlib
import json
import math
import re
import stat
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


def reject_link(path):
    require(not path.is_symlink() and not (
        path.exists() and getattr(path.lstat(), "st_file_attributes", 0)
        & stat.FILE_ATTRIBUTE_REPARSE_POINT
    ), "linked evidence path")


def safe(root, *parts):
    path = root
    for part in parts:
        path = path / part
        reject_link(path)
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


def checked_path(path):
    """Reject links before following any paths from a supplied inventory."""
    path = Path(path).absolute()
    for part in (*reversed(path.parents), path):
        reject_link(part)
    return path.resolve(strict=True)


def independent_scope(root, baseline, baseline_sha256, originals):
    """Read a previously pinned source-side register, never derive it from the run."""
    require(baseline and originals and isinstance(baseline_sha256, str)
            and re.fullmatch("[0-9a-fA-F]{64}", baseline_sha256), "incomplete source freeze")
    path, masters = checked_path(baseline), checked_path(originals)
    require(path.is_file() and path.stat().st_nlink == 1 and masters.is_dir()
            and not path.is_relative_to(root) and not path.is_relative_to(masters)
            and not root.is_relative_to(masters) and not masters.is_relative_to(root),
            "expected separate source, register and trial locations")
    raw = path.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == baseline_sha256.lower(), "source register changed")
    data = json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique_fields)
    require(type(data["schema"]) is int and data["schema"] == 1
            and isinstance(data["sources"], list) and data["sources"], "invalid source register")

    expected = {}
    files = set()
    hashes = set()
    for source in data["sources"]:
        token = source["source"]
        require(re.fullmatch("F[0-9]{2}", token) and token not in expected, "duplicate or invalid source")
        name = source["file"]
        require(isinstance(name, str) and name.casefold().endswith(".dwg")
                and not re.search(r'[:/\\\x00-\x1f]', name) and name.casefold() not in files,
                "invalid or repeated original filename")
        files.add(name.casefold())
        original = checked_path(masters / name)
        require(original.parent == masters and original.is_file() and original.stat().st_size > 0
                and original.stat().st_nlink == 1, "invalid original")
        sha = source["source_sha256"]
        require(digest(original) == sha and sha not in hashes, "changed or repeated original")
        hashes.add(sha)
        frames = index_frames(source)
        expected[token] = (sha, frames)
    # This input directory contains only the registered, flat master DWG set.
    actual = list(masters.iterdir())
    require(len(actual) == len(files) and {p.name.casefold() for p in actual} == files,
            "different original set")
    return expected


def index_frames(manifest):
    source = manifest["source"]
    rows = manifest["frames"]
    require(isinstance(rows, list) and rows, "empty frame register")
    by_key = {}
    for row in rows:
        key = row["key"]
        require(re.fullmatch(r"F[0-9]{2}-S[0-9]{3}[A-Z]?", key) and key.startswith(source + "-")
                and key not in by_key, "duplicate or misplaced frame")
        bounds = row["bounds"]
        require(isinstance(bounds, list) and len(bounds) == 4
                and all(type(x) in (float, int) and math.isfinite(x) for x in bounds)
                and bounds[0] < bounds[2] and bounds[1] < bounds[3], "invalid frame bounds")
        require(isinstance(row["kind"], str) and row["kind"].strip(), "missing frame class")
        dwg, dxf = row["dwg_sha256"], row["derived_sha256"]
        require(all(re.fullmatch("[0-9a-f]{64}", h) for h in (dwg, dxf)), "invalid split digest")
        by_key[key] = (bounds, row["kind"], dwg, dxf)
    return by_key


def exact_entries(folder, names, directories=False):
    require(folder.is_dir(), "missing evidence directory")
    entries = list(folder.iterdir())
    require({p.name for p in entries} == names, "missing or additional evidence")
    for item in entries:
        reject_link(item)
        if directories:
            require(item.is_dir(), "unexpected evidence type")
        else:
            require(item.is_file() and item.stat().st_nlink == 1 and item.stat().st_size > 0,
                    "empty, linked or invalid evidence file")


def check_scope(root, scope, inventory):
    """Check both directions, including files orphaned by a jointly shortened receipt."""
    approved = safe(root, "approved")
    exact_entries(approved, {name + ".json" for name in scope})
    keys = set()
    rows = []
    for token, (sha, frames) in scope.items():
        observed = load(approved / (token + ".json"))
        require(observed["source"] == token and observed["source_sha256"] == sha,
                "wrong source version")
        require(index_frames(observed) == frames, "changed frame, classification or split input")
        rows.extend(observed["frames"])
        keys.update(frames)
    require(isinstance(inventory, dict) and set(inventory) == keys, "unexpected trial inventory")
    for folder, ext in (("direct", ".dwg"), ("sheets", ".dxf")):
        exact_entries(safe(root, folder), {key + ext for key in keys})
    for row in rows:
        require(digest(safe(root, "direct", row["key"] + ".dwg")) == row["dwg_sha256"],
                "split DWG changed")
    outputs = safe(root, "outputs")
    phases = set(TRIALS) | {phase + "_retry" for phase in TRIALS}
    require({p.name for p in outputs.iterdir()} <= phases, "unknown trial directory")
    for phase in TRIALS:
        attempted = set()
        for name in (phase, phase + "_retry"):
            folder = safe(outputs, name)
            if not folder.exists():
                continue
            found = {p.name for p in folder.iterdir()}
            require(found <= keys, "unexpected trial")
            exact_entries(folder, found, directories=True)
            for key in found:
                # A retry may supersede an empty attempt, never a partial publication.
                if name == phase and not any((folder / key).iterdir()):
                    continue
                require(key not in attempted, "ambiguous trial")
                attempted.add(key)
        require(attempted == keys, "missing trial")
    return rows


def verify(root, *, baseline=None, baseline_sha256=None, originals=None, require_baseline=False):
    strict = require_baseline or any(v is not None for v in (baseline, baseline_sha256, originals))
    root = checked_path(root) if strict else Path(root).resolve(strict=True)
    scope = independent_scope(root, baseline, baseline_sha256, originals) if strict else None
    inventory = load(safe(root, "four-audit.json"))
    if strict:
        rows = check_scope(root, scope, inventory)
    else:
        rows = []
        seen = set()
        for path in sorted(safe(root, "approved").glob("F*.json")):
            manifest = load(safe(root, "approved", path.name))
            require(manifest["source"] == path.stem, "wrong source identity")
            require(manifest["frames"], "empty source manifest")
            for row in manifest["frames"]:
                key = row["key"]
                require(key.startswith(path.stem + "-") and key not in seen,
                        "duplicate or misplaced sheet")
                seen.add(key)
                rows.append(row)
        require(isinstance(inventory, dict) and seen and seen == set(inventory),
                "sheet list differs from run inventory")
    results = [verify_sheet(root, row) for row in rows]
    return {"scope_verified": strict, "counts": dict(Counter(r["status"] for r in results)),
            "sheets": results}


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("root", type=Path)
    parser.add_argument("--baseline", type=Path, help="independent source-side frame register")
    parser.add_argument("--baseline-sha256", help="prior digest supplied by the register custodian")
    parser.add_argument("--originals", type=Path, help="dedicated original DWG directory")
    parser.add_argument("--require-baseline", action="store_true", help="fail if any input is missing")
    try:
        options = parser.parse_args([str(arg) for arg in args])
    except SystemExit as exc:
        return exc.code
    try:
        result = verify(**vars(options))
    except (OSError, KeyError, TypeError, ValueError, IndexError, AttributeError,
            OverflowError, RecursionError) as exc:
        reason = str(exc) if isinstance(exc, EvidenceError) else type(exc).__name__
        print("Invalid evidence - " + reason, file=sys.stderr)
        return 2
    if not result["scope_verified"]:
        print("Diagnostic only: independent source scope not verified. Cannot accept.", file=sys.stderr)
    print(json.dumps(result, ensure_ascii=True, indent=2))
    return int(any(s["status"] != "matched" for s in result["sheets"]))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
