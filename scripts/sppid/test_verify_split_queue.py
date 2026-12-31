"""Synthetic, offline #250 checks. No application or drawing reader is started."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

from phase1_tag_inventory import evaluate
from verify_split_exports import SUFFIXES, digest, read
import verify_split_queue as queue


def save(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")


def change(path, **values):
    save(path, {**read(path), **values})


def make_case(root, failures=("b",), *, control=None, eligible=None, blocked=None):
    """Use the two actual receipt layouts. CLI enumerates a flat directory in name order."""
    drawings, ui, cli = root / "drawings", root / "desktop", root / "cli"
    for folder in (drawings, ui / "out", cli / "out", cli / "in"):
        folder.mkdir(parents=True)
    master = root / "master.dwg"
    master.write_bytes(b"synthetic master")
    names = list(eligible or ["a", "b", "c"])
    blocked = ["dup"] if blocked is None else blocked
    if control and failures:
        names.remove(failures[0])
        names.insert(control - 1, failures[0])
    paths = {s: drawings / f"{s}.dwg" for s in [*blocked, *names]}
    frames, rows, groups = [], [], []
    for stem, path in paths.items():
        path.write_bytes(path.name.encode())
        sha = digest(path)
        frames.append(dict(stem=stem, included=True, sha256=sha, sheet=dict(kind="process")))
        hits = [dict(handle=n, members=[n], labels=[n+10], at=[n, 0]) for n in (1, 2)]
        dup = [{"class": "Valve", "tag": "T1", "hits": hits}] if stem in blocked else []
        groups.append(dict(name=path.name, sha256=sha, groups=dup))
        rows.append(dict(name=path.name, duplicates=len(dup), strict=True, error=None))
    frames.append(dict(stem="flow", included=False, sheet=dict(kind="flow")))
    manifest, ledger = root / "sheets.json", root / "ledger.json"
    save(manifest, dict(sources=[dict(source=str(master), source_sha256=digest(master), sheets=frames)]))
    full = root / "recognized.json"
    save(full, rows)
    inv = evaluate(groups)
    inv["inputs"] = dict(manifest=digest(manifest), recognized=digest(full))
    save(ledger, inv)
    if control is not None:
        capture = [dict(row, source=inv["hashes"][row["name"]]) for row in rows[len(blocked):]]
    else:
        capture = rows
    save(ui / "recognized.json", capture)

    def output(base, stem):
        binding = dict(
            xml_rep_count=2, matched_graphic_oids=2, matched_model_uids=2,
            matched_representation_uids=2, missing_graphic_oids_in_pid=[], missing_model_uids_in_pid=[],
            mismatched_links=[], spid_matches_doc_uid=True, a_level_index_consistent=True,
            a_level_normalized_entities=3, b_level_cad_entities=4, b_level_pdf_primitives=5,
            b_level_pdf_on_page=1, b_level_pdf_bytes=len((stem + ".pidplot.pdf").encode()))
        report = dict(drawing_name=stem, doc_uid="doc-" + stem, plant="TEST", pid_verification=binding,
                      total_items_written=ord(stem[-1]), total_relations_written=2, skipped_items=[])
        hashes = {}
        for suffix in SUFFIXES:
            f = base / "out" / (stem + suffix)
            if suffix == "_Coverage.json":
                save(f, report)
            else:
                f.write_bytes(f.name.encode())
            hashes[f.name] = digest(f)
        return report, hashes

    ok = dict(strict_vendor="passed", plot="passed")
    early = dict(strict_vendor="not_run", plot="not_run")
    problems = {s: f"符号图元 {ord(s[-1])} 缺少阀门位号。" for s in failures}
    published, errors, sheets, checks = {}, [], [], {}
    for s in sorted(names):
        (cli / "in" / paths[s].name).write_bytes(paths[s].read_bytes())
        checks[s] = early if s in problems else ok
        if s in problems:
            errors.append(f"{s}: {problems[s]}")
        else:
            sheet, hashes = output(cli, s)
            published.update(hashes)
            sheets.append(sheet)
    count = len(sheets)
    save(cli / "summary.json", dict(
        files_converted=count, files_failed=len(errors), errors=errors, sheets=sheets,
        pid_files_written=count, pdf_files_plotted=count, handover_ready=False,
        strict_pairs_checked=count, plots_checked=count, checks_by_sheet=checks,
        total_items_written=sum(r["total_items_written"] for r in sheets),
        total_relations_written=2 * count, files_sha256=published))
    save(cli / "rc.json", dict(rc=int(bool(errors))))
    lines = [f"convert error: {e}" for e in errors]
    lines.append(f"pid_convert: converted={count} failed={len(errors)} pid_written={count} "
                 f"pdf_plotted={count} items={sum(r['total_items_written'] for r in sheets)} "
                 f"relations={2 * count} variant_exact=0 variant_fallback=0 handover_ready=false")
    (cli / "command.log").write_text("\n".join(lines) + "\n", encoding="utf8")

    stop = next((i for i, s in enumerate(names) if s in problems), len(names))
    done, pending = names[:stop], names[stop + 1:]
    first = names[stop] if problems else None
    error = f"{paths[first]} 导出失败 · {problems[first]}" if first else None
    artifacts = []
    for s in done:
        _, hashes = output(ui, s)
        artifacts.extend([[str(ui / "out" / key), value] for key, value in hashes.items()])
    excluded = [] if control is not None else [f"{s}.dwg · 1 处重号" for s in blocked]
    if control is None:
        save(ui / "exclusions.json", excluded)
    notes = [f"未执行 {paths[s]}" for s in pending] + [f"已排除 {e}" for e in excluded]
    details = dict(
        selected=len(capture), eligible=len(names), excluded=excluded, review_only=False,
        items=sum(ord(s[-1]) for s in done), relations=2 * stop, files=5 * stop, pid=stop, pdf=stop,
        artifacts=artifacts, failure=error, strict=not problems, readback=not problems,
        strict_checks=stop, plot_checks=stop,
        checks=[[str(paths[s]), checks[s]] for s in names[:stop + 1]],
        inputs=[[str(paths[s]), digest(paths[s])] for s in done], notes=notes, skipped=0)
    if control is not None:
        (ui / "out" / "previous.pid").write_bytes(b"keep previous")
        details.update(queue=[str(paths[s]) for s in names], error=error,
                       history=[str(paths[s]) for s in done] or None)
        if done:
            occupied = dict(details, error=f"输出目标已存在，拒绝覆盖：{ui / 'out' / (done[0] + '_Data.xml')}",
                            strict=False, readback=False, strict_checks=0, plot_checks=0,
                            files=0, pid=0, pdf=0, items=0, relations=0, artifacts=[],
                            inputs=[], checks=[], notes=[f"未执行 {paths[s]}" for s in names])
            occupied["failure"] = occupied["error"]
            save(ui / "occupied.json", occupied)
    save(ui / "actual.json", details)
    return dict(manifest=manifest, ledger=ledger, recognized=full, desktop=ui, cli=cli,
                fail_at=control)


class SplitQueueTest(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.root = Path(root.name)

    def test_three_sheet_controls(self):
        for pos in (1, 2, 3, 0):
            with self.subTest(position=pos):
                args = make_case(self.root / str(pos), ("b",) if pos else (), control=pos)
                result = queue.verify(**args)
                self.assertEqual(result["eligible"], 3)
                self.assertEqual(result["desktop_files"], (pos - 1) * 5 if pos else 15)
                self.assertEqual(result["unattempted"], 3 - pos if pos else 0)
                self.assertEqual(result["cli_files"], 10 if pos else 15)
                self.assertEqual(result["first_failure"], pos)
                self.assertFalse(result["handover_ready"])
                self.assertEqual(result["scope"], "control")

    def test_process_queue(self):
        cases = [(), ("a",), ("b",), ("c",), ("a", "c"), ("a", "b", "c")]
        for i, failures in enumerate(cases):
            with self.subTest(failures=failures):
                result = queue.verify(**make_case(self.root / str(i), failures))
                self.assertEqual(result["scope"], "process")
                self.assertEqual((result["selected"], result["eligible"], result["excluded"]), (4, 3, 1))
                self.assertEqual(result["cli_failed"], len(failures))
                self.assertEqual(result["cli_files"], 5 * (3 - len(failures)))
                self.assertEqual(result["desktop_files"], 5 * (ord(failures[0]) - ord("a")) if failures else 15)
                self.assertFalse(result["handover_ready"])
                self.assertNotIn(str(self.root), json.dumps(result))
                self.assertEqual(result["rows"][0]["desktop"], "excluded")

    def test_cli_status_and_redaction(self):
        for i, failures in enumerate([(), ("b",)]):
            case = make_case(self.root / str(i), failures)
            argv = []
            for key, value in case.items():
                if value is not None:
                    argv.extend(["--" + key.replace("_", "-"), str(value)])
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(queue.main(argv), int(bool(failures)))
            self.assertFalse(json.loads(out.getvalue())["handover_ready"])
            self.assertNotIn(str(self.root), out.getvalue())
            self.assertNotIn("b.dwg", out.getvalue())
            self.assertNotIn("符号图元", out.getvalue())
            (case["cli"] / "summary.json").unlink()
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                self.assertEqual(queue.main(argv), 2)
            self.assertNotIn(str(self.root), err.getvalue())

    def test_known_failure_is_not_success(self):
        args = make_case(self.root)
        result = queue.verify(**args)
        self.assertEqual([r["desktop"] for r in result["rows"]],
                         ["excluded", "written", "failed", "unattempted"])
        self.assertEqual([r["cli"] for r in result["rows"]],
                         ["excluded", "written", "failed", "written"])
        self.assertFalse(result["complete"])
        self.assertEqual(result["matched_files"], 5)

    def test_reject_substitutions(self):
        for i, (target, field, new) in enumerate([
            ("actual", "failure", None), ("actual", "readback", True),
            ("actual", "review_only", True), ("actual", "files", 10),
            ("actual", "selected", 3), ("actual", "eligible", 2),
            ("actual", "strict_checks", 2), ("actual", "strict", True),
            ("actual", "checks", []), ("actual", "inputs", []), ("actual", "artifacts", []),
            ("actual", "notes", []), ("actual", "excluded", ["c.dwg · 1 处重号"]),
            ("actual", "items", 0), ("actual", "relations", False),
            ("actual", "skipped", 1), ("actual", "cancelled", True),
            ("summary", "handover_ready", True), ("summary", "errors", []),
            ("summary", "files_failed", True), ("summary", "files_converted", 3),
            ("summary", "strict_pairs_checked", 3), ("summary", "plots_checked", 3),
            ("summary", "checks_by_sheet", {}), ("summary", "files_sha256", {}),
            ("summary", "total_relations_written", 3), ("summary", "sheets", []),
            ("summary", "pdf_files_plotted", 1), ("summary", "total_items_written", False),
            ("summary", "errors", ["b: 请指定唯一的项目符号库锁版依据。"]),
            ("summary", "errors", ["b: 符号图元 12 缺少阀门位号。"]),
            ("rc", "rc", 0), ("rc", "rc", True), ("rc", "rc", 3),
        ]):
            with self.subTest(target=target, field=field, new=new):
                case = make_case(self.root / str(i))
                where = case["desktop" if target == "actual" else "cli"]
                change(where / (target + ".json"), **{field: new})
                with self.assertRaises(ValueError):
                    queue.verify(**case)

    def test_reject_extra_missing_and_stale_outputs(self):
        for i, (folder, path, value) in enumerate([
            ("desktop", "out/b.pid", b"failed"), ("desktop", "out/c.pid", b"pending"),
            ("desktop", "out/dup.pid", b"blocked"), ("desktop", "out/a.pid", None),
            ("desktop", "out/a.pidplot.pdf", b""), ("desktop", "out/a_Data.xml", b"x"),
            ("cli", "out/b.pid", b"bad"), ("cli", "out/c_Meta.xml", b"other"),
            ("cli", "out/loops.csv", b"not a full batch"), ("cli", "out/schedule.csv", b"table"),
            ("cli", "in/dup.dwg", b"blocked"), ("cli", "in/b.dwg", b"wrong"),
            ("cli", "command.log", b"convert error: other"), ("cli", "command.log", b"panicked"),
            ("cli", "rc.json", b'{"rc":0,"rc":1}'),
        ]):
            with self.subTest(folder=folder, path=path):
                args = make_case(self.root / str(i))
                file = args[folder] / path
                if value is None:
                    file.unlink()
                else:
                    file.write_bytes(value)
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_reject_occupied_retry_and_old_file_damage(self):
        for i, field in enumerate(["previous", "history", "checks", "notes", "failure", "files", "order"]):
            with self.subTest(field=field):
                args = make_case(self.root / str(i), control=2)
                ui = args["desktop"]
                if field == "previous":
                    (ui / "out" / "previous.pid").write_bytes(b"changed")
                elif field == "order":
                    args["fail_at"] = 1
                else:
                    change(ui / "occupied.json", **{field: 1 if field == "files" else ["changed"]})
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_reject_false_positive_even_with_matching_counts(self):
        cases = ["retry_wrong_target", "control_missing_proof", "orphan_retry", "wrong_history",
                 "other_control", "cli_cancelled", "cancelled_retry", "table_outside_out",
                 "hidden_stage", "cancellation_after_success", "aliased_input", "review_copy",
                 "bad_duplicate_group", "changed_version", "swapped_recognition", "unused_snapshot",
                 "unexpected_skip", "control_history_error", "wrong_queue_path", "wrong_multiplicity"]
        for i, kind in enumerate(cases):
            with self.subTest(case=kind):
                prefix = ("retry", "control", "cancelled", "wrong_history", "other_control", "wrong_queue")
                args = make_case(self.root / str(i), control=2 if kind.startswith(prefix) else None)
                ui, cli, manifest = args["desktop"], args["cli"], args["manifest"]
                actual, summary = ui / "actual.json", cli / "summary.json"
                report, receipt = read(summary), read(actual)
                if kind == "retry_wrong_target":
                    error = "输出目标已存在，拒绝覆盖：unrelated.pid"
                    change(ui / "occupied.json", failure=error, error=error)
                elif kind == "control_missing_proof":
                    (ui / "occupied.json").unlink()
                elif kind == "orphan_retry":
                    save(ui / "occupied.json", {})
                elif kind == "wrong_history":
                    change(actual, history=[])
                elif kind == "other_control":
                    args["fail_at"] = 3
                elif kind == "cli_cancelled":
                    change(summary, cancelled=True)
                elif kind == "cancelled_retry":
                    change(ui / "occupied.json", cancelled=True)
                elif kind == "table_outside_out":
                    (cli / "schedule.csv").write_bytes(b"partial BOM")
                elif kind == "hidden_stage":
                    (ui / "out" / ".pid-stage-0").mkdir()
                elif kind == "cancellation_after_success":
                    with (cli / "command.log").open("a", encoding="utf8") as f:
                        f.write("thread 'main' panicked at unexpected state\n")
                elif kind == "aliased_input":
                    (cli / "in" / "b.dwg").write_bytes(b"a.dwg")
                elif kind == "review_copy":
                    report["sheets"][1]["working_copy"] = {"edited": True}
                    coverage = cli / "out" / "c_Coverage.json"
                    save(coverage, report["sheets"][1])
                    report["files_sha256"][coverage.name] = digest(coverage)
                    save(summary, report)
                elif kind == "bad_duplicate_group":
                    change(args["ledger"], groups=[])
                elif kind == "changed_version":
                    (manifest.parent / "drawings" / "b.dwg").write_bytes(b"newer")
                elif kind == "swapped_recognition":
                    rows = read(args["recognized"])
                    rows[1], rows[2] = rows[2], rows[1]
                    save(args["recognized"], rows)
                    save(ui / "recognized.json", rows)
                    inputs = read(args["ledger"])["inputs"]
                    inputs["recognized"] = digest(args["recognized"])
                    change(args["ledger"], inputs=inputs)
                elif kind == "unused_snapshot":
                    change(actual, queue=["unrelated.dwg"])
                elif kind == "unexpected_skip":
                    report["sheets"][1]["skipped_items"] = [{"reason": "unexpected"}]
                    coverage = cli / "out" / "c_Coverage.json"
                    save(coverage, report["sheets"][1])
                    report["files_sha256"][coverage.name] = digest(coverage)
                    save(summary, report)
                elif kind == "control_history_error":
                    change(actual, error="stale")
                elif kind == "wrong_queue_path":
                    change(actual, queue=list(reversed(receipt["queue"])))
                elif kind == "wrong_multiplicity":
                    report["errors"] *= 2
                    save(summary, report)
                with self.assertRaises((ValueError, OSError)):
                    queue.verify(**args)

    def test_reject_covered_and_uncovered_receipt_tampering(self):
        cases = ["shared", "claimed", "foreign_failure", "wrong_stage", "hidden_failure", "mismatch",
                 "replayed_sheet", "late_claim", "same_doc", "not_run", "wrong_oid", "swapped_queue"]
        for i, kind in enumerate(cases):
            with self.subTest(case=kind):
                args = make_case(self.root / str(i))
                ui, cli = args["desktop"], args["cli"]
                actual, summary = ui / "actual.json", cli / "summary.json"
                report, receipt = read(summary), read(actual)
                if kind == "shared":
                    artifact = ui / "out" / "a.pid"
                    artifact.unlink()
                    artifact.hardlink_to(cli / "out" / "a.pid")
                elif kind == "claimed":
                    receipt["artifacts"][0][0] = str(cli / "out" / "a.pid")
                elif kind == "foreign_failure":
                    report["errors"] = ["x: 符号图元 98 缺少阀门位号。"]
                    (cli / "command.log").write_text("convert error: " + report["errors"][0], encoding="utf8")
                elif kind == "wrong_stage":
                    report["checks_by_sheet"]["b"]["plot"] = "failed"
                elif kind == "hidden_failure":
                    report["errors"].clear()
                elif kind == "mismatch":
                    report["sheets"][1]["total_relations_written"] = 5
                    report["total_relations_written"] = 7
                elif kind == "replayed_sheet":
                    report["sheets"][1] = report["sheets"][0]
                elif kind == "late_claim":
                    receipt["checks"].append(["c.dwg", {"strict_vendor": "passed", "plot": "passed"}])
                elif kind == "same_doc":
                    report["sheets"][1]["doc_uid"] = report["sheets"][0]["doc_uid"]
                    coverage = cli / "out" / "c_Coverage.json"
                    save(coverage, report["sheets"][1])
                    report["files_sha256"][coverage.name] = digest(coverage)
                elif kind == "not_run":
                    receipt["checks"][1][1]["strict_vendor"] = "failed"
                elif kind == "wrong_oid":
                    receipt["failure"] = receipt["failure"].replace("98", "123")
                elif kind == "swapped_queue":
                    receipt["checks"].reverse()
                save(summary, report)
                save(actual, receipt)
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_control_uses_only_frozen_eligible_drawings(self):
        for i, case in enumerate(("foreign", "changed", "blocked", "duplicate", "unapproved", "bad_source")):
            with self.subTest(case=case):
                args = make_case(self.root / str(i), control=2)
                capture = args["desktop"] / "recognized.json"
                rows = read(capture)
                if case == "foreign":
                    rows[1]["name"] = "unknown.dwg"
                elif case == "changed":
                    rows[1]["source"] = "0" * 64
                elif case == "blocked":
                    rows[1]["name"] = "dup.dwg"
                elif case == "duplicate":
                    rows[1] = rows[0]
                elif case == "unapproved":
                    rows[2]["strict"] = False
                elif case == "bad_source":
                    rows[1]["error"] = "source unavailable"
                save(capture, rows)
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_process_requires_manifest_and_review(self):
        for i, case in enumerate(("mixed", "alias", "hash", "group", "dropped", "strict", "extra",
                                  "new_revision", "reused", "linked", "repeated_input", "crosslinked")):
            with self.subTest(case=case):
                args = make_case(self.root / str(i))
                manifest, ledger = args["manifest"], args["ledger"]
                plan, inv = read(manifest), read(ledger)
                frames = plan["sources"][0]["sheets"]
                drawing = manifest.parent / "drawings" / "b.dwg"
                if case == "mixed":
                    frames[-1]["included"] = True
                elif case == "alias":
                    frames[1]["stem"] = "A"
                elif case == "hash":
                    inv["inputs"]["recognized"] = "0" * 64
                elif case == "group":
                    inv["groups"][0]["status"] = "approved"
                elif case == "dropped":
                    frames.pop(0)
                elif case == "strict":
                    inv["summary"]["blocked"] = True
                elif case == "extra":
                    (args["cli"] / "out" / "loops.csv").write_text("partial")
                elif case == "new_revision":
                    (manifest.parent / "master.dwg").write_bytes(b"updated")
                elif case == "reused":
                    inv["hashes"]["b.dwg"] = inv["hashes"]["a.dwg"]
                elif case == "linked":
                    first = args["desktop"] / "out" / "a.pid"
                    second = args["cli"] / "out" / "c.pid"
                    second.unlink()
                    second.hardlink_to(first)
                    summary = args["cli"] / "summary.json"
                    files = read(summary)["files_sha256"]
                    files[second.name] = digest(second)
                    change(summary, files_sha256=files)
                elif case == "repeated_input":
                    drawing.write_bytes(b"a.dwg")
                    frames[1]["sha256"] = inv["hashes"]["b.dwg"] = digest(drawing)
                    (args["cli"] / "in" / "b.dwg").write_bytes(b"a.dwg")
                elif case == "crosslinked":
                    inv["inputs"]["manifest"] = "0" * 64
                save(manifest, plan)
                if case != "crosslinked":
                    inv["inputs"]["manifest"] = digest(manifest)
                save(ledger, inv)
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_synthetic_91_is_not_a_real_roster(self):
        eligible = [f"tech{i:02}" for i in range(59)]
        blocked = [f"hold{i:02}" for i in range(32)]
        args = make_case(self.root, eligible[:42], eligible=eligible, blocked=blocked)
        report = queue.verify(**args)
        self.assertEqual((report["selected"], report["excluded"], report["eligible"]), (91, 32, 59))
        self.assertEqual((report["cli_failed"], report["cli_files"], report["desktop_files"]), (42, 85, 0))
        self.assertEqual((report["first_failure"], report["unattempted"]), (1, 58))
        self.assertEqual(report["rows"][32]["desktop"], "failed")
        self.assertEqual(report["rows"][-1]["desktop"], "unattempted")
        self.assertEqual(report["rows"][-1]["cli"], "written")
        self.assertFalse(report["complete"])
        self.assertFalse(report["handover_ready"])

    def test_cli_receipt_without_desktop_success_must_still_prove_coverage(self):
        for i, (key, bad) in enumerate([
            ("xml_rep_count", 0), ("matched_model_uids", 1), ("matched_graphic_oids", True),
            ("matched_representation_uids", 3), ("spid_matches_doc_uid", False),
            ("missing_graphic_oids_in_pid", [1]), ("missing_model_uids_in_pid", ["X"]),
            ("mismatched_links", ["wrong"]), ("a_level_index_consistent", False),
            ("a_level_normalized_entities", 0), ("b_level_cad_entities", 0),
            ("b_level_pdf_primitives", 0), ("b_level_pdf_on_page", 0), ("b_level_pdf_bytes", 1),
        ]):
            with self.subTest(field=key):
                args = make_case(self.root / str(i), ("a",))
                cli = args["cli"]
                summary = read(cli / "summary.json")
                row = summary["sheets"][0]
                row["pid_verification"][key] = bad
                coverage = cli / "out" / "b_Coverage.json"
                save(coverage, row)
                summary["files_sha256"][coverage.name] = digest(coverage)
                save(cli / "summary.json", summary)
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_mixed_or_incomplete_logs(self):
        for i, kind in enumerate(("count", "ready", "empty", "repeated", "exclusions", "cancel",
                                  "late", "missing", "duplicate_failure")):
            with self.subTest(case=kind):
                args = make_case(self.root / str(i), () if kind == "empty" else ("b",))
                log = args["cli"] / "command.log"
                text = log.read_text(encoding="utf8")
                if kind == "exclusions":
                    save(args["desktop"] / "exclusions.json", [])
                else:
                    text = {
                        "count": text.replace("converted=2", "converted=3"),
                        "ready": text.replace("handover_ready=false", "handover_ready=true"),
                        "empty": "", "repeated": text + text.splitlines()[-1] + "\n",
                        "cancel": text + "error: cancelled\n", "late": text + "pid_convert: failed\n",
                        "missing": text.splitlines()[0], "duplicate_failure": text + text.splitlines()[0],
                    }[kind]
                    log.write_text(text, encoding="utf8")
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_no_success_need_not_create_an_output_directory(self):
        for i, failures in enumerate([("a",), ("a", "b", "c")]):
            with self.subTest(failures=failures):
                args = make_case(self.root / str(i), failures)
                (args["desktop"] / "out").rmdir()
                if len(failures) == 3:
                    (args["cli"] / "out").rmdir()
                result = queue.verify(**args)
                self.assertEqual(result["desktop_files"], 0)
                self.assertEqual(result["unattempted"], 2)
                self.assertEqual(result["cli_files"], 5 * (3 - len(failures)))
                self.assertFalse(result["desktop_out_present"])
                self.assertFalse((args["desktop"] / "out").exists())

    def test_missing_directory_cannot_prove_success(self):
        args = make_case(self.root, ("b", "c"))
        for path in (args["desktop"] / "out").iterdir():
            path.unlink()
        (args["desktop"] / "out").rmdir()
        with self.assertRaises(ValueError):
            queue.verify(**args)

    def test_control_cannot_be_promoted_to_whole_run(self):
        args = make_case(self.root, (), control=0)
        result = queue.verify(**args)
        self.assertTrue(result["complete"])
        self.assertFalse(result["frozen_scope"])
        self.assertFalse(result["handover_ready"])
        args["fail_at"] = None
        with self.assertRaises(ValueError):
            queue.verify(**args)

    def frozen_queue(self, eligible_count=3, failures=()):
        """Synthetic masters and pair hashes only. Never open the locations listed by the freeze."""
        import hashlib

        def sha(s):
            return hashlib.sha256(s.encode()).hexdigest()

        commit = "7" * 40
        eligible = [f"tech{i:02}" for i in range(eligible_count)]
        blocked = [f"hold{i:02}" for i in range(91 - eligible_count)]
        args = make_case(self.root, failures, eligible=eligible, blocked=blocked)
        manifest, ledger = args["manifest"], args["ledger"]
        plan = read(manifest)
        frames = plan["sources"][0]["sheets"]
        for i in range(4):
            frames.append(dict(stem=f"legend{i}", included=False, sheet=dict(kind="legend")))
        for j, frame in enumerate(frames):
            frame["sheet"].update(bounds=[2*j, 0, 2*j+1, 1], frame_handles=[j+1])
        evidence = {}
        sources = []
        for i in range(4):
            master = self.root / f"source{i}.dwg"
            master.write_bytes(master.name.encode())
            evidence[f"master{i}"] = ["not-opened", digest(master)]
            sources.append(dict(source=str(master), source_sha256=digest(master),
                                outside=[], unlocated=[], paper_space=[], external_blocks=[],
                                sheets=frames[i * 24:(i + 1) * 24]))
        save(manifest, dict(version=1, warnings=0, excluded=5, sources=sources))
        pins = read(ledger)["inputs"]
        pins["manifest"] = digest(manifest)
        change(ledger, inputs=pins)
        prepared = self.root / "prepared.json"
        freeze = self.root / "freeze.json"
        for i, frame in enumerate(frames):
            frame["included"] = True
            frame.setdefault("sha256", sha("dwg" + str(i)))
            frame["dxf_sha256"] = sha("dxf" + str(i))
            if frame["sheet"]["kind"] != "legend":
                evidence[f"sheet/F01-S{i+1:03}.dwg"] = ["not-opened", frame["sha256"]]
                evidence[f"sheet/F01-S{i+1:03}.dxf"] = ["not-opened", frame["dxf_sha256"]]
        save(prepared, dict(version=1, warnings=0, excluded=0, sources=sources))
        save(freeze, dict(tip=commit, files=evidence, counts={"process": 91}))
        args.update(freeze=freeze, prepared=prepared, commit=commit)
        return args

    @staticmethod
    def pins(args):
        # In production the custodians pin each input before the queue is audited.
        return {key + "_sha256": digest(args[key]) for key in ("freeze", "prepared", "ledger")}

    def test_frozen_pair_link(self):
        args = self.frozen_queue(59)
        prepared = args["prepared"]
        sources = read(prepared)["sources"]
        result = queue.verify(**args, **self.pins(args))
        self.assertTrue(result["frozen_scope"])
        self.assertEqual((result["cli_files"], result["desktop_files"]), (295, 295))
        self.assertEqual(result["cli_bindings"], result["desktop_bindings"])
        self.assertFalse(result["handover_ready"])
        with self.assertRaises(ValueError):
            queue.verify(**{**args, "commit": "6" * 40})
        with self.assertRaises(ValueError):
            queue.verify(**{**args, "prepared": None})
        for kind in ("master", "wrong_pair", "flow", "moved", "dropped", "reused", "malformed"):
            with self.subTest(case=kind):
                copy = json.loads(json.dumps(sources))
                if kind == "master":
                    copy[0]["source_sha256"] = "6" * 64
                elif kind == "wrong_pair":
                    s = copy[0]["sheets"]
                    s[0]["dxf_sha256"], s[1]["dxf_sha256"] = s[1]["dxf_sha256"], s[0]["dxf_sha256"]
                elif kind == "flow":
                    copy[3]["sheets"][-5]["sheet"]["kind"] = "process"
                elif kind == "moved":
                    copy[1]["sheets"].append(copy[0]["sheets"].pop())
                elif kind == "dropped":
                    copy[3]["sheets"].pop()
                elif kind == "reused":
                    copy[3]["sheets"][-5]["sha256"] = copy[0]["sheets"][0]["sha256"]
                else:
                    copy[0]["sheets"][0]["included"] = 1
                change(prepared, sources=copy)
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_legacy_diagnostic_and_required_scope(self):
        args = self.frozen_queue()
        self.assertFalse(queue.verify(**args)["frozen_scope"])
        pins = self.pins(args)
        result = queue.verify(**args, **pins, require_frozen_scope=True)
        self.assertTrue(result["complete"] and result["frozen_scope"])
        self.assertFalse(result["handover_ready"])
        for missing in (*pins, "freeze", "prepared", "commit", "all", "control"):
            with self.subTest(missing=missing):
                case = dict(args, **pins)
                if missing == "all":
                    case = dict(args, require_frozen_scope=True)
                elif missing == "control":
                    case.update(fail_at=0, require_frozen_scope=True)
                else:
                    case.pop(missing)
                with self.assertRaises(ValueError):
                    queue.verify(**case)

    def test_frozen_inputs_cannot_change_together(self):
        args = self.frozen_queue()
        pins = self.pins(args)
        before = {k: args[k].read_bytes() for k in ("manifest", "ledger", "prepared", "freeze")}
        for kind in ("bounds", "frame_handles", "parent", "missing", "alias", "ledger"):
            with self.subTest(kind=kind):
                for key, raw in before.items():
                    args[key].write_bytes(raw)
                if kind == "alias":
                    frozen = read(args["freeze"])
                    rows = frozen["files"]
                    for ext in ("dwg", "dxf"):
                        a, b = "sheet/F01-S001." + ext, "sheet/F01-S002." + ext
                        rows[a], rows[b] = rows[b], rows[a]
                    save(args["freeze"], frozen)
                elif kind == "ledger":
                    ledger = read(args["ledger"])
                    ledger["groups"][0]["tag"] = "another-tag"
                    save(args["ledger"], ledger)
                else:
                    for key in ("manifest", "prepared"):
                        plan = read(args[key])
                        left, right = [src["sheets"] for src in plan["sources"][:2]]
                        if kind == "missing":
                            left.pop(0)
                        elif kind == "parent":
                            # Preserve the global queue order and every pair of file digests.
                            right.insert(0, left.pop())
                        else:
                            left[0]["sheet"][kind][0] = 300 if kind == "frame_handles" else -1
                        save(args[key], plan)
                    change(args["ledger"], inputs=dict(manifest=digest(args["manifest"]),
                                                       recognized=digest(args["recognized"])))
                with self.assertRaises(ValueError):
                    queue.verify(**args, **pins)
                if kind in ("parent", "bounds", "frame_handles"):
                    # Even a newly issued #257 report cannot supersede the old full preparation.
                    with self.assertRaises(ValueError):
                        queue.verify(**args, **dict(pins, ledger_sha256=digest(args["ledger"])))

    def test_frozen_structure_and_master_observations(self):
        args = self.frozen_queue()
        manifest, prepared = args["manifest"], args["prepared"]
        original = read(prepared)
        original["sources"].reverse()
        save(prepared, original)
        # Master order is immaterial before intake. The process queue order is not.
        self.assertTrue(queue.verify(**args, **self.pins(args))["frozen_scope"])
        before = {k: args[k].read_bytes() for k in ("manifest", "ledger", "prepared")}
        for field, value in (("bounds", [False, 0, 1, 1]), ("bounds", [0, 0, 0, 1]),
                             ("bounds", None), ("bounds", [0, 0, float("inf"), 1]),
                             ("frame_handles", []), ("frame_handles", [True]),
                             ("frame_handles", [1, 1]), ("frame_handles", [2]),
                             ("external_blocks", ["foreign"]), ("paper_space", [["other", 1]]),
                             ("outside", [1]), ("unlocated", [5]), ("excluded", 0),
                             ("version", True), ("warnings", 1)):
            with self.subTest(field=field, value=value):
                for key, raw in before.items():
                    args[key].write_bytes(raw)
                plan = read(manifest)
                source = plan["sources"][0]
                if field in ("bounds", "frame_handles"):
                    for path, index in ((manifest, 0), (prepared, -1)):
                        data = read(path)
                        data["sources"][index]["sheets"][0]["sheet"][field] = value
                        save(path, data)
                else:
                    (source if field in source else plan)[field] = value
                    save(manifest, plan)
                change(args["ledger"], inputs=dict(manifest=digest(manifest),
                                                   recognized=digest(args["recognized"])))
                with self.assertRaises(ValueError):
                    queue.verify(**args, **self.pins(args))

    def test_input_dir_and_optional_recognition_identity(self):
        args = make_case(self.root)
        capture = args["desktop"] / "recognized.json"
        hashes = read(args["ledger"])["hashes"]
        for version in ("correct", "wrong", "missing", "partial", "extra"):
            with self.subTest(version=version):
                rows = read(args["recognized"])
                for row in rows:
                    row["source"] = hashes[row["name"]]
                if version in ("wrong", "missing"):
                    rows[-1]["source"] = hashes[rows[0]["name"]] if version == "wrong" else None
                if version == "partial":
                    rows[-1].pop("source")
                if version == "extra":
                    (self.root / "drawings" / "orphan.dwg").write_bytes(b"unlisted")
                save(args["recognized"], rows)
                save(capture, rows)
                change(args["ledger"], inputs=dict(manifest=digest(args["manifest"]),
                                                   recognized=digest(args["recognized"])))
                if version == "correct":
                    self.assertEqual(queue.verify(**args)["first_failure"], 2)
                else:
                    with self.assertRaises(ValueError):
                        queue.verify(**args)

    def test_joint_omission_with_consistent_ledger_and_files(self):
        args = self.frozen_queue()
        pins = self.pins(args)
        # Omit a blocked input from every queue record. Published files and eligible count agree.
        name = "hold00.dwg"
        for key in ("manifest", "prepared"):
            plan = read(args[key])
            dropped = plan["sources"][0]["sheets"].pop(0)
            self.assertEqual(dropped["stem"] + ".dwg", name)
            save(args[key], plan)
        frozen = read(args["freeze"])
        for ext in ("dwg", "dxf"):
            del frozen["files"]["sheet/F01-S001." + ext]
        save(args["freeze"], frozen)
        rows = read(args["recognized"])[1:]
        save(args["recognized"], rows)
        ui = args["desktop"]
        save(ui / "recognized.json", rows)
        excluded = read(ui / "exclusions.json")[1:]
        save(ui / "exclusions.json", excluded)
        change(ui / "actual.json", selected=len(rows), excluded=excluded,
               notes=["已排除 " + e for e in excluded])
        report = read(args["ledger"])
        groups = [{"name": n, "sha256": sha,
                   "groups": [{k: g[k] for k in ("class", "tag", "hits")}
                              for g in report["groups"] if g["sheet"] == n]}
                  for n, sha in report["hashes"].items() if n != name]
        smaller = evaluate(groups)
        smaller["inputs"] = dict(manifest=digest(args["manifest"]), recognized=digest(args["recognized"]))
        save(args["ledger"], smaller)
        local = {k: v for k, v in args.items() if k not in ("freeze", "prepared", "commit")}
        with self.assertRaises(ValueError):
            queue.verify(**local)  # the omitted file is still present
        (self.root / "drawings" / name).unlink()
        result = queue.verify(**local)
        self.assertTrue(result["complete"])
        self.assertEqual((result["selected"], result["eligible"], result["frozen_scope"]), (90, 3, False))
        for case in (local, args, dict(args, **pins), dict(args, **self.pins(args))):
            with self.assertRaises(ValueError):
                queue.verify(**case, require_frozen_scope=True)

    def test_strict_cli_keeps_consistent_partial_failure_separate(self):
        args = self.frozen_queue(failures=("tech00", "tech02"))
        argv = ["--require-frozen-scope"]
        for key, value in {**args, **self.pins(args)}.items():
            if value is not None:
                argv.extend(["--" + key.replace("_", "-"), str(value)])
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(queue.main(argv), 1)
        result = json.loads(output.getvalue())
        self.assertTrue(result["frozen_scope"])
        self.assertFalse(result["complete"] or result["handover_ready"])
        self.assertEqual((result["desktop_failed"], result["unattempted"], result["cli_failed"]), (1, 2, 2))
        self.assertEqual(result["rows"][-1]["desktop"], "unattempted")
        self.assertEqual(result["rows"][-1]["cli"], "failed")
        self.assertNotIn("tech00", output.getvalue())
        with contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(queue.main(argv[:-2]), 2)

    def test_first_error_never_publishes_a_failed_or_pending_sheet(self):
        args = make_case(self.root, control=1)
        path = args["desktop"] / "actual.json"
        receipt = read(path)
        for old in (None, [str(self.root / "earlier.dwg")]):
            change(path, history=old)
            self.assertEqual(queue.verify(**args)["unattempted"], 2)
        alias = str(self.root / "other" / ".." / "drawings" / "a.dwg")
        for name in [*receipt["queue"], alias]:
            with self.subTest(name=Path(name).name):
                change(path, history=[name])
                with self.assertRaises(ValueError):
                    queue.verify(**args)
        receipt.pop("history")
        save(path, receipt)
        with self.assertRaises((ValueError, KeyError)):
            queue.verify(**args)

    def test_later_cli_failure_is_not_a_desktop_attempt(self):
        case = make_case(self.root, ("a", "c"))
        result = queue.verify(**case)
        self.assertEqual((result["desktop_failed"], result["unattempted"], result["cli_failed"]), (1, 2, 2))
        self.assertEqual(result["rows"][-1], dict(position=4, desktop="unattempted", cli="failed"))
        rc = case["cli"] / "rc.json"
        for key in ("review_only", "handover_ready"):
            with self.subTest(key=key):
                save(rc, {"rc": 1, key: True})
                with self.assertRaises(ValueError):
                    queue.verify(**case)

    def test_inventory_and_whole_batch_interoperability(self):
        """Use the existing #257 report producer and unmodified all-success checker."""
        import phase1_tag_inventory
        import verify_split_exports

        for i, failures in enumerate(((), ("b",))):
            with self.subTest(failures=failures):
                root = self.root / str(i)
                args = make_case(root, failures)
                seed = read(args["ledger"])
                inventory = root / "inventory.json"
                save(inventory, [
                    dict(name=name, sha256=sha,
                         groups=[{k: g[k] for k in ("class", "tag", "hits")}
                                 for g in seed["groups"] if g["sheet"] == name])
                    for name, sha in seed["hashes"].items()
                ])
                args["ledger"] = root / "checked.json"
                with contextlib.redirect_stdout(io.StringIO()):
                    rc = phase1_tag_inventory.main([
                        "--manifest", str(args["manifest"]), "--inventory", str(inventory),
                        "--recognized", str(args["recognized"]), "--out", str(args["ledger"]),
                    ])
                self.assertEqual(rc, 3)
                result = queue.verify(**args)
                self.assertEqual(result["cli_written"], 3 - len(failures))
                self.assertEqual(result["desktop_written"], 1 if failures else 3)
                self.assertEqual(result["desktop_failed"], len(failures))
                self.assertFalse(result["handover_ready"])
                args = {k: args[k] for k in ("manifest", "ledger", "desktop", "cli")}
                if failures:
                    with self.assertRaises(ValueError):
                        verify_split_exports.verify(**args)
                else:
                    self.assertEqual(verify_split_exports.verify(**args)["matched_files"], 15)
