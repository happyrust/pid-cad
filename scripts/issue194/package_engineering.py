"""Regenerate and cross-check a private catalogue and all review files before publication."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from observations import require
from review_queue import queue, write_report
from rule_queue import report
from run_paths import check_run
from verify_engineering import verify


def private_path(path, checkouts):
    require(not path.is_symlink(), "symlink export refused")
    path = path.resolve()
    require(path.parent.is_dir() and not path.exists(), "a new output directory is required")
    for checkout in checkouts:
        require(not path.is_relative_to(checkout.resolve()), "keep private data outside the checkout")
    for parent in path.parents:
        require(not (parent / ".git").exists(), "output belongs to a Git checkout")
    return path


def check_scope(catalog):
    # Profiles are derived from the two verified originals only. A copied file in
    # another class must not silently receive the same CAD authority.
    counts = Counter(e["sha256"] for e in catalog["entries"])
    for item in catalog["reviewed"]["inline_mm"]:
        require(counts[item["source"]["symbol_sha256"]] == 1, "ambiguous reviewed source")


def check_delivery(review, rules):
    require(review.get("release_authorized") is False and review.get("rows") == 728
            and review.get("sample_count") == 431, "unverified review output")
    require(rules.get("rules") == 111 and rules.get("checks") == 1001
            and rules.get("enabled") == 0, "rules require independent review")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("media", "primary", "alternate", "reader", "comparison", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    base = Path(__file__).resolve().parent
    checkout = base.parents[1]
    check_run(parser, args.out, checkout)
    source = Path(os.environ.get("PID_SOURCE_ROOT", checkout))
    out = private_path(args.out, [checkout, source])
    # Publish by renaming a validated sibling; never replace an existing output.
    with tempfile.TemporaryDirectory(dir=out.parent, prefix=".pid-review-") as temp:
        args.delivery = Path(temp) / "delivery"
        args.repeat = Path(temp) / "repeat"
        for folder in (args.delivery, args.repeat):
            subprocess.run([sys.executable, "-B", str(base / "engineering.py"),
                            "--media", args.media, "--primary", args.primary, "--alternate", args.alternate,
                            "--reader", args.reader, "--out", folder], check=True, stdout=subprocess.DEVNULL)
        audit = verify(args)
        require(audit.get("released") is False and audit.get("replayed") is True, "missing independent check")
        raw = (args.delivery / "catalog.json").read_bytes()
        catalog = json.loads(raw)
        check_scope(catalog)
        samples = args.delivery / "samples"
        ledger = json.loads((samples / "ledger.json").read_bytes())
        review = args.delivery / "review"
        write_report(queue(catalog, ledger, samples), review, hashlib.sha256(raw).hexdigest())
        from terms import generate
        generate(args.delivery / "catalog.json", args.primary, args.alternate, review / "terms")
        rules = report(args.delivery)
        counts = json.loads((review / "counts.json").read_bytes())
        check_delivery(counts, rules)
        for name in ("index.html", "review/index.html", "review/review.csv",
                     "review/rules/relations.csv", "review/rules/conditions.csv"):
            require((args.delivery / name).stat().st_size > 0, "missing review artifact")
        (args.delivery / "verification.json").write_text(
            json.dumps(audit, ensure_ascii=False, indent=2), encoding="utf8")
        (args.delivery / "README.md").write_bytes((base / "ENGINEERING.md").read_bytes())
        require(not out.exists() and not out.is_symlink(), "output occupied during verification")
        args.delivery.rename(out)
    print("Verified 728 sources, 431 fixtures, 111 relations and 1001 conditions. Release not authorised.")


if __name__ == "__main__":
    main()
