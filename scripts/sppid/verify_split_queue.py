"""Read-only #250 queue audit, including #247 refusals on ordered #283 controls.

Exit 0 for a complete technical queue, 1 for a consistent missing-valve-tag
or explicit capacity failure, 2 for missing, inconsistent or unsupported evidence. No handover.
"""
from __future__ import annotations

import argparse
from collections import Counter
import json
import math
from pathlib import Path
import re
import sys

from first_sheet_inputs import pairs
from phase1_tag_inventory import checked_groups
from verify_split_exports import SUFFIXES, digest, files, inventory, read, require, require_counts


PASSED = {"strict_vendor": "passed", "plot": "passed"}
NOT_RUN = {"strict_vendor": "not_run", "plot": "not_run"}
MISSING = re.compile(r"符号图元 [1-9][0-9]* 缺少阀门位号。")


def check_pins(records, required):
    """The pre-run #249 and #257 handoffs must be independent of the receipts under review."""
    if not required and all(pin is None for _, pin in records):
        return False
    for path, pin in records:
        require(path and isinstance(pin, str) and re.fullmatch("[0-9a-fA-F]{64}", pin)
                and not path.is_symlink() and path.is_file() and digest(path) == pin.lower(),
                "missing or changed intake record")
    return True


def same_record(a, b):
    # Python otherwise treats false and 0, or true and 1, as equal in nested containers.
    return json.dumps(a, sort_keys=True, allow_nan=False) == json.dumps(b, sort_keys=True, allow_nan=False)


def check_frame(sheet, outlines):
    bounds = sheet.get("bounds")
    require(isinstance(bounds, list) and len(bounds) == 4
            and all(type(x) in (int, float) and math.isfinite(x) for x in bounds)
            and bounds[0] < bounds[2] and bounds[1] < bounds[3], "invalid frame bounds")
    handles = sheet.get("frame_handles")
    require(isinstance(handles, list) and handles
            and all(type(h) is int and h > 0 for h in handles), "invalid frame outline")
    outline = frozenset(handles)
    require(len(handles) == len(outline) and outline not in outlines, "repeated frame outline")
    outlines.add(outline)


def check_freeze(manifest, freeze, prepared, commit, *, pinned=False):
    """Join a previously verified #249 freeze to this #257 selection by bytes, not file order."""
    if freeze is None and prepared is None and commit is None:
        return False
    require(freeze and prepared and commit and re.fullmatch("[a-f0-9]{40}", commit),
            "need a freeze, full preparation and candidate")
    frozen = read(freeze)
    require(frozen["tip"] == commit, "different candidate")
    require_counts(frozen["counts"], process=91)
    records = frozen["files"]
    masters = {records[f"master{i}"][1] for i in range(4)}
    require(len(masters) == 4, "reused masters")
    corpus = pairs((k[6:], row[1]) for k, row in records.items() if k.startswith("sheet/"))
    expected = Counter((pair["dwg"], pair["dxf"]) for pair in corpus.values())
    observed, kinds = Counter(), Counter()

    def by_master(plan):
        sources = plan["sources"]
        index = {s["source_sha256"]: s for s in sources}
        require(len(sources) == 4 and index.keys() == masters, "wrong masters")
        return index

    selection, preparation = read(manifest), read(prepared)
    process = by_master(selection)
    full = by_master(preparation)
    for key in sorted(masters):
        for field in ("outside", "unlocated", "external_blocks", "paper_space"):
            if pinned or field in full[key] or field in process[key]:
                require(isinstance(full[key].get(field), list)
                        and same_record(full[key][field], process[key].get(field)),
                        "different master observations")
        frames, choices = full[key]["sheets"], process[key]["sheets"]
        require(len(frames) == len(choices) > 0, "missing frame")
        outlines = set()
        for frame, selected in zip(frames, choices):
            kind = frame["sheet"]["kind"]
            if pinned:
                check_frame(frame["sheet"], outlines)
            require(frame["included"] is True and same_record(frame["sheet"], selected["sheet"])
                    and frame["stem"] == selected["stem"]
                    and selected["included"] is (kind == "process"), "frame identity changed")
            kinds[kind] += 1
            if kind == "process":
                require(frame["sha256"] == selected["sha256"], "different process drawing")
            if kind in ("process", "flow"):
                observed[frame["sha256"], frame["dxf_sha256"]] += 1
    require(kinds == {"process": 91, "flow": 1, "legend": 4} and observed == expected,
            "different scope or changed drawing pair")
    if pinned:
        require_counts(preparation, version=1, excluded=0)
        require(type(preparation.get("warnings")) is int and preparation["warnings"] >= 0,
                "missing preparation warnings")
        require_counts(selection, version=1, excluded=sum(kinds.values()) - kinds["process"],
                       warnings=preparation["warnings"])
    return pinned


def output_files(folder, expected):
    # A refusal before staging can leave the output directory uncreated.
    if not expected and not folder.exists() and not folder.is_symlink():
        return {}
    require(folder.is_dir(), "missing output directory")
    return files(folder, expected)


def frozen_inputs(manifest, ledger, recognized):
    """#257 works on process-only manifests. Never infer the roster from file counts."""
    report = read(ledger)
    require(report["inputs"]["manifest"] == digest(manifest)
            and report["inputs"]["recognized"] == digest(recognized), "unrelated preflight")
    frames = [f for source in read(manifest)["sources"] for f in source["sheets"]]
    require(all(f["included"] is (f["sheet"]["kind"] == "process") for f in frames),
            "expected process-only selection")
    names = [f["stem"] + ".dwg" for f in frames if f["included"]]
    require(names and len(set(n.casefold() for n in names)) == len(names)
            and all(not re.search(r'[:/\\\x00-\x1f]', n) and Path(n).name == n for n in names),
            "unsafe or repeated name")
    drawings = manifest.parent / "drawings"
    require(drawings.is_dir() and not drawings.is_symlink(), "missing or linked drawings")
    entries = list(drawings.iterdir())
    require({p.name for p in entries} == set(names)
            and all(p.is_file() and not p.is_symlink() and p.stat().st_size > 0 for p in entries),
            "unlisted or missing split input")
    checked_groups(report)
    counts = inventory(manifest, ledger, recognized)
    require(len(set(report["hashes"].values())) == len(names), "repeated split drawing bytes")
    rows = read(recognized)
    require([r["name"] for r in rows] == names, "changed recognition order")
    # S01 omits source. If supplied, the version must match even for excluded and pending inputs.
    if any("source" in r for r in rows):
        require(all(r.get("source") == report["hashes"][r["name"]] for r in rows),
                "incomplete or different recognition inputs")
    return counts, report["hashes"]


def preflight(desktop, counts, hashes, recognized, control):
    rows = read(desktop / "recognized.json")
    require(isinstance(rows, list) and rows, "empty recognition")
    names = [r["name"] for r in rows]
    require(all(n in counts for n in names), "unknown drawing")
    if control:
        require(len(names) == len(set(names)) == 3 and all(counts[n] == 0 for n in names),
                "control must contain three eligible inputs")
        for r in rows:
            require(r["strict"] is True and r["error"] is None and r["source"] == hashes[r["name"]],
                    "stale control recognition")
            require_counts(r, duplicates=0)
    else:
        require(digest(desktop / "recognized.json") == digest(recognized), "another recognition")
    excluded = [f"{n} · {counts[n]} 处重号" for n in names if counts[n]]
    selected = [n for n in names if not counts[n]]
    require(selected, "no eligible sheets")
    return names, selected, excluded


def check_coverage(sheet, pdf):
    """Match the converter's A/B claims and PDF size. No native reader is implied."""
    checks = sheet["pid_verification"]
    for key in ("xml_rep_count", "a_level_normalized_entities", "b_level_cad_entities",
                "b_level_pdf_primitives", "b_level_pdf_on_page"):
        require(type(checks[key]) is int and checks[key] > 0, "invalid A/B count")
    n = checks["xml_rep_count"]
    require_counts(checks, matched_graphic_oids=n, matched_model_uids=n,
                   matched_representation_uids=n, b_level_pdf_bytes=pdf.stat().st_size)
    require(checks["spid_matches_doc_uid"] is True and checks["a_level_index_consistent"] is True
            and all(checks[k] == [] for k in ("missing_graphic_oids_in_pid",
                                               "missing_model_uids_in_pid", "mismatched_links")),
            "failed cross-file check")


def check_log(cli, report, *, empty_retry=False):
    """Compare the captured stdout and stderr with the receipt, not just the exit code."""
    lines = (cli / "command.log").read_text(encoding="utf-8-sig").splitlines()
    require([line for line in lines if line.startswith("convert error: ")]
            == ["convert error: " + e for e in report["errors"]], "CLI errors differ")
    require(not any("panicked" in line or line.startswith("error:") for line in lines), "CLI abort")
    summaries = [line for line in lines if line.startswith("pid_convert:")]
    expected = (f"pid_convert: converted={report['files_converted']} failed={report['files_failed']} "
                f"pid_written={report['pid_files_written']} pdf_plotted={report['pdf_files_plotted']} "
                f"items={report['total_items_written']} relations={report['total_relations_written']} ")
    variants = "0" if empty_retry else "[0-9]+"
    require(len(summaries) == 1 and re.fullmatch(
        re.escape(expected) + f"variant_exact={variants} variant_fallback={variants} handover_ready=false",
        summaries[0]), "wrong CLI totals")


CAPACITY_STAGES = ("frames", "graphics", "shared", "attributes", "loose")


def capacity_refusal(reason, stage):
    """Check reported #247 arithmetic. Actual seed occupancy needs independent verification."""
    if stage == "frames":
        match = re.fullmatch(r"检测到 ([0-9]+) 个图框。为防止编号耗尽和跨幅误连，请先自动分幅，再逐张导出。", reason)
        return match is not None and int(match[1]) > 1
    if stage == "loose":
        return re.fullmatch(
            r"图纸编号余量不足，仍有 [1-9][0-9]* 条散线或标注未写入。请按已核图幅拆分后重新导出。", reason
        ) is not None
    if stage == "attributes":
        match = re.fullmatch(r"属性编号容量不足，请先分幅。需要 ([0-9]+)，属性段 ([0-9]+) 可用 ([0-9]+)", reason)
        return (match is not None and int(match[2]) < 2**19
                and int(match[3]) <= 8191 and int(match[1]) > int(match[3]))
    match = re.fullmatch(
        r"图形编号容量不足，请先分幅。图形需要 ([0-9]+)，属性需要 ([0-9]+)，"
        r"图纸段 \[((?:[0-9]+(?:, [0-9]+)*)?)\] 可用 ([0-9]+)，起始编号 ([0-9]+)", reason)
    if not match or stage not in ("graphics", "shared"):
        return False
    graphics, attributes, room, start = (int(match[i]) for i in (1, 2, 4, 5))
    segments = {int(s) for s in match[3].split(", ")} if match[3] else set()
    if start >= 2**32 or any(s >= 2**19 for s in segments):
        return False
    # Count only reachable slots. An unavailable segment ends the run and
    # offset zero in every segment is reserved. Occupancy can reduce this upper bound.
    segment, offset = divmod(start, 8192)
    if segments:
        end = segment
        while end in segments:
            end += 1
    else:
        end = 2**19
    limit = max(0, (end - segment) * 8191 - max(0, offset - 1))
    if stage == "shared":
        return graphics <= room <= limit and graphics + attributes > room
    return room <= limit and graphics > room


def check_capacity_retry(cli, problems, hashes, initial, batch):
    """The retry must be just the failed input, against the same still-occupied destination."""
    retry = cli / "retry"
    require(len(problems) == 1 and retry.is_dir() and not retry.is_symlink()
            and all(p.is_file() and not p.is_symlink() for p in retry.iterdir())
            and {p.name for p in retry.iterdir()} == {"summary.json", "command.log", "rc.json"},
            "missing or mixed retry evidence")
    stem, reason = next(iter(problems.items()))
    name = stem + ".dwg"
    rc = read(retry / "rc.json")
    require_counts(rc, rc=1)
    for record in (batch, rc):
        require(record.get("review_only", False) is False and record.get("handover_ready", False) is False,
                "review copy or handover claim")
    seed = batch.get("seed_sha256")
    require(isinstance(seed, str) and re.fullmatch("[0-9a-f]{64}", seed)
            and rc.get("seed_sha256") == seed and rc.get("before") == initial,
            "different seed or pre-retry outputs")
    require(rc.get("cancelled", False) is False and rc["input"] == str(cli / "in" / name)
            and rc["sha256"] == hashes[name] and rc["out"] == str(cli / "out"), "different retry")
    report = read(retry / "summary.json")
    require_counts(report, files_converted=0, files_failed=1, pid_files_written=0, pdf_files_plotted=0,
                   strict_pairs_checked=0, plots_checked=0, total_items_written=0, total_relations_written=0)
    require(report["errors"] == [f"{stem}: {reason}"] and report["checks_by_sheet"] == {stem: NOT_RUN}
            and report["sheets"] == [] and report["files_sha256"] == {} and report["handover_ready"] is False
            and report.get("cancelled", False) is False and report.get("review_only", False) is False,
            "unexpected retry result")
    # The CLI merges variants only from published sheets.
    variants = report.get("variant_resolution")
    require(isinstance(variants, dict) and variants.get("fallback_by_class") == {}, "bad retry variants")
    require_counts(variants, exact_variant_id=0, symbol_path_match=0, structural_default=0,
                   class_default_fallback=0, unmapped_class_variant=0)
    check_log(retry, report, empty_retry=True)


def audit_cli(cli, selected, hashes, capacity=None):
    """CLI continues after a per-sheet failure, so account for every input."""
    source = files(cli / "in", set(selected))
    require(source == {n: hashes[n] for n in selected}, "CLI input version changed")
    expected = {"in", "summary.json", "command.log", "rc.json"}
    if capacity:
        expected.add("retry")
    require({p.name for p in cli.iterdir()} - {"out"} == expected, "unexpected CLI batch output")
    report = read(cli / "summary.json")
    require(report.get("cancelled", False) is False and report.get("review_only", False) is False,
            "not a completed CLI run")
    require(report["handover_ready"] is False, "technical receipt claimed handover")
    errors = report["errors"]
    require(isinstance(errors, list), "invalid diagnostic list")
    problems = {}
    for message in errors:
        stem, sep, reason = message.partition(": ")
        known = capacity_refusal(reason, capacity) if capacity else MISSING.fullmatch(reason)
        require(sep and known and stem not in problems, "unclassified or repeated failure")
        problems[stem] = reason
    rc = read(cli / "rc.json")
    require(rc.get("cancelled", False) is False and rc.get("review_only", False) is False
            and rc.get("handover_ready", False) is False, "cancelled or nontechnical command")
    require_counts(rc, rc=int(bool(errors)))
    check_log(cli, report)
    stems = {Path(n).stem for n in selected}
    require(problems.keys() <= stems, "foreign failure")
    if capacity:
        check_capacity_retry(cli, problems, hashes, report["files_sha256"], rc)
    good = stems - problems.keys()
    checks = {s: NOT_RUN if s in problems else PASSED for s in stems}
    require(report["checks_by_sheet"] == checks, "incomplete CLI attempts")
    size = len(good)
    require_counts(report, files_converted=size, files_failed=len(errors), pid_files_written=size,
                   pdf_files_plotted=size, strict_pairs_checked=size, plots_checked=size)
    require(isinstance(report["sheets"], list) and len(report["sheets"]) == size, "wrong CLI count")
    sheets = {s["drawing_name"]: s for s in report["sheets"]}
    require(sheets.keys() == good, "wrong CLI successes")
    ids = [s["doc_uid"] for s in sheets.values()]
    require(all(isinstance(i, str) and i.strip() for i in ids) and len(set(ids)) == size,
            "missing or reused document identity")
    written = output_files(cli / "out", {s + ext for s in good for ext in SUFFIXES})
    require(report["files_sha256"] == written, "CLI files disagree with receipt")
    require(len({s["plant"] for s in sheets.values()}) <= 1
            and all(isinstance(s["plant"], str) and s["plant"].strip() for s in sheets.values()),
            "missing or mixed plants")
    for stem, sheet in sheets.items():
        actual = read(cli / "out" / (stem + "_Coverage.json"))
        require(actual == sheet, "stale coverage")
        for item in (sheet, actual):
            check_coverage(item, cli / "out" / (stem + ".pidplot.pdf"))
            for k in ("total_items_written", "total_relations_written"):
                require(type(item[k]) is int and item[k] >= 0, "bad coverage count")
            require(item["skipped_items"] == [] and item.get("working_copy") is None
                    and item.get("receiver_review") is None, "skipped or nonstandard sheet")
    require_counts(report, total_items_written=sum(s["total_items_written"] for s in sheets.values()),
                   total_relations_written=sum(s["total_relations_written"] for s in sheets.values()))
    return problems, sheets, written


def check_occupied(desktop, paths, ui):
    """The existing ordered control retries an occupied output only after some success."""
    retry_path = desktop / "occupied.json"
    if not ui["inputs"]:
        require(not retry_path.exists(), "unexpected retry")
        return
    retry = read(retry_path)
    require_counts(retry, selected=len(paths), eligible=len(paths), files=0, pid=0, pdf=0,
                   items=0, relations=0, skipped=0, strict_checks=0, plot_checks=0)
    target = desktop / "out" / (paths[0].stem + "_Data.xml")
    require(retry.get("cancelled", False) is False and retry.get("handover_ready", False) is False
            and retry["queue"] == ui["queue"] and retry["history"] == ui["history"]
            and retry["review_only"] is False and retry["strict"] is False and retry["readback"] is False
            and retry["error"] == retry["failure"] and isinstance(retry["failure"], str)
            and retry["failure"] == f"输出目标已存在，拒绝覆盖：{target}"
            and all(retry[k] == [] for k in ("inputs", "checks", "artifacts", "excluded"))
            and retry["notes"] == ["未执行 " + str(p) for p in paths], "unsafe occupied retry")


def compare_files(desktop, cli, ui, done, written, control):
    expected = {p.stem + ext for p in done for ext in SUFFIXES}
    folder = desktop / "out"
    if control:
        expected.add("previous.pid")
    require(folder.resolve() != (cli / "out").resolve(), "shared output directory")
    delivered = output_files(folder, expected)
    # Different filenames (even in the other run) must not share an artifact.
    for root, artifacts in ((folder, delivered), (cli / "out", written)):
        require(all((root / name).stat().st_nlink == 1 for name in artifacts), "linked output")
    if control:
        require((folder / "previous.pid").read_bytes() == b"keep previous", "previous file changed")
        del delivered["previous.pid"]
    receipt = {}
    require(isinstance(ui["artifacts"], list), "missing artifact list")
    for raw, sha in ui["artifacts"]:
        p = Path(raw)
        require(p.parent == folder and p.name not in receipt, "foreign or repeated artifact")
        receipt[p.name] = sha
    require(receipt == delivered, "desktop receipt mismatch")
    for name, sha in delivered.items():
        require(written[name] == sha, "different output bytes")
    return len(delivered)


def verify(manifest: Path, ledger: Path, recognized: Path, desktop: Path, cli: Path,
           fail_at: int | None = None, freeze: Path | None = None,
           prepared: Path | None = None, commit: str | None = None,
           capacity: str | None = None, *, freeze_sha256: str | None = None,
           prepared_sha256: str | None = None, ledger_sha256: str | None = None,
           require_frozen_scope: bool = False) -> dict:
    """Report scope and ordinal positions only. Do not expose filenames or failure text."""
    require(not require_frozen_scope or fail_at is None, "control cannot prove full scope")
    pinned = check_pins(((freeze, freeze_sha256), (prepared, prepared_sha256),
                         (ledger, ledger_sha256)), require_frozen_scope)
    frozen = check_freeze(manifest, freeze, prepared, commit, pinned=pinned)
    counts, hashes = frozen_inputs(manifest, ledger, recognized)
    control = fail_at is not None
    names, selected, excluded = preflight(desktop, counts, hashes, recognized, control)
    if capacity is not None:
        require(capacity in CAPACITY_STAGES and type(fail_at) is int and 1 <= fail_at <= 3,
                "capacity diagnostics require a failed three-sheet control")
    errors, sheets, written = audit_cli(cli, selected, hashes, capacity)
    ui = read(desktop / "actual.json")
    require(ui["review_only"] is False and ui.get("cancelled", False) is False
            and ui.get("handover_ready", False) is False
            and ui["excluded"] == excluded, "unexpected selection or cancellation")
    if control:
        paths = [Path(p) for p in ui["queue"]]
        require([p.name for p in paths] == selected and all(
            p.is_absolute() and not p.is_symlink() and digest(p) == hashes[p.name] for p in paths
        ), "control source changed")
    else:
        require("queue" not in ui and not (desktop / "occupied.json").exists(),
                "ordered control mixed into full run")
        require(read(desktop / "exclusions.json") == excluded, "preflight exclusions changed")
        paths = [manifest.parent / "drawings" / n for n in selected]
    stop = next((i for i, p in enumerate(paths) if p.stem in errors), len(paths))
    first = stop + 1 if errors else 0
    attempted = first or len(paths)
    done = paths[:stop]
    pending = paths[attempted:]
    failure = None
    if errors:
        p = paths[stop]
        failure = f"{p} 导出失败 · {errors[p.stem]}"
    require(ui["failure"] == failure and ui.get("error", failure) == failure
            and ui["strict"] is (not errors) and ui["readback"] is (not errors), "wrong first error")
    require(ui["inputs"] == [[str(p), hashes[p.name]] for p in done], "wrong published prefix")
    require(ui["checks"] == [[str(p), NOT_RUN if p.stem in errors else PASSED] for p in paths[:attempted]],
            "wrong desktop attempts")
    require(ui["notes"] == (["未执行 " + str(p) for p in pending] + ["已排除 " + e for e in excluded]),
            "exclusions and unattempted sheets differ")
    require_counts(ui, selected=len(names), eligible=len(selected), files=5 * stop, pid=stop, pdf=stop,
                   strict_checks=stop, plot_checks=stop,
                   items=sum(sheets[p.stem]["total_items_written"] for p in done),
                   relations=sum(sheets[p.stem]["total_relations_written"] for p in done),
                   skipped=sum(len(sheets[p.stem]["skipped_items"]) for p in done))
    if control or "history" in ui:
        history = ui["history"]
        if done:
            require(history == [str(p) for p in done], "wrong published history")
        else:
            # #283 snapshots the most recent batch, which may predate a first-item refusal.
            # Overlap is ambiguous without an independent before-state.
            require(history is None or (isinstance(history, list) and all(
                isinstance(raw, str) and Path(raw).is_absolute() and ".." not in Path(raw).parts
                and Path(raw) not in paths for raw in history)), "ambiguous history after first refusal")
    if control:
        require(type(fail_at) is int and fail_at == first and len(errors) <= 1, "wrong control case")
        require(ui["error"] == failure, "control error mismatch")
        check_occupied(desktop, paths, ui)
    matched = compare_files(desktop, cli, ui, done, written, control)
    unattempted = {p.name for p in pending}
    rows = []
    for i, name in enumerate(names, 1):
        stem = Path(name).stem
        if counts[name]:
            ui_state = cli_state = "excluded"
        else:
            cli_state = "failed" if stem in errors else "written"
            ui_state = "unattempted" if name in unattempted else cli_state
        rows.append(dict(position=i, desktop=ui_state, cli=cli_state))
    details = {"capacity": capacity, "retry_unchanged_files": len(written)} if capacity else {}
    return dict(**details, scope="control" if control else "process", frozen_scope=frozen and not control,
                desktop_out_present=(desktop / "out").is_dir(), cli_out_present=(cli / "out").is_dir(),
                selected=len(names), eligible=len(selected),
                excluded=len(excluded), first_failure=first, unattempted=len(pending),
                cli_written=len(sheets), desktop_written=len(done), desktop_failed=int(bool(errors)),
                cli_failed=len(errors), cli_files=len(written), desktop_files=matched,
                cli_bindings=sum(s["pid_verification"]["xml_rep_count"] for s in sheets.values()),
                desktop_bindings=sum(sheets[p.stem]["pid_verification"]["xml_rep_count"] for p in done),
                matched_files=matched, complete=not errors, handover_ready=False, rows=rows)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("manifest", "ledger", "recognized", "desktop", "cli"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--fail-at", type=int, help="ordered three-sheet control only, 0 for success")
    parser.add_argument("--freeze", type=Path)
    parser.add_argument("--prepared", type=Path)
    parser.add_argument("--commit")
    for name in ("freeze", "prepared", "ledger"):
        parser.add_argument("--" + name + "-sha256", help="digest from the independent intake")
    parser.add_argument("--require-frozen-scope", action="store_true",
                        help="require the pinned complete process queue, not an ordered control")
    parser.add_argument("--capacity", choices=CAPACITY_STAGES,
                        help="only for failed #247 ordered controls with a matching single-sheet retry")
    args = parser.parse_args(argv)
    try:
        result = verify(**vars(args))
    except (ValueError, KeyError, TypeError, OSError, AttributeError, IndexError, OverflowError, RecursionError):
        print("Missing, inconsistent or unsupported queue evidence.", file=sys.stderr)
        return 2
    if not result["frozen_scope"] and result["scope"] == "process":
        print("Diagnostic only. Complete input scope not verified.", file=sys.stderr)
    print(json.dumps(result, sort_keys=True))
    return int(not result["complete"])


if __name__ == "__main__":
    raise SystemExit(main())
