"""Offline #247 controls. Exercise the same receipts as #250 without starting CAD."""
import contextlib
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest

from test_verify_split_queue import change, make_case, save
from verify_split_exports import digest, read
import verify_split_queue as queue


def graphics(needed=3, rows=1, available=2, start=8190, segments="0"):
    return (f"图形编号容量不足，请先分幅。图形需要 {needed}，属性需要 {rows}，"
            f"图纸段 [{segments}] 可用 {available}，起始编号 {start}")


def attributes(needed=2, available=1):
    return f"属性编号容量不足，请先分幅。需要 {needed}，属性段 3 可用 {available}"


def split(count=61):
    return f"检测到 {count} 个图框。为防止编号耗尽和跨幅误连，请先自动分幅，再逐张导出。"


def loose(count=1):
    return f"图纸编号余量不足，仍有 {count} 条散线或标注未写入。请按已核图幅拆分后重新导出。"


def case(root, stage="graphics", reason=None, position=2):
    """Retain a successful neighbour on each side of the failed single-sheet retry."""
    args = make_case(root, ("b",), control=position)
    args["capacity"] = stage
    cli, desktop = args["cli"], args["desktop"]
    reason = graphics() if reason is None else reason
    ui = read(desktop / "actual.json")
    error = f"{ui['queue'][position - 1]} 导出失败 · {reason}"
    change(desktop / "actual.json", failure=error, error=error)
    message = "b: " + reason
    change(cli / "summary.json", errors=[message])
    log = cli / "command.log"
    tail = log.read_text(encoding="utf8").splitlines()[-1]
    log.write_text(f"convert error: {message}\n{tail}\n", encoding="utf8")
    # Retry the same single input into the original directory. Keep original
    # receipts separate. The two neighbours must still match the earlier hashes.
    retry = cli / "retry"
    retry.mkdir()
    seed = hashlib.sha256(b"synthetic seed").hexdigest()
    change(cli / "rc.json", seed_sha256=seed)
    save(retry / "rc.json", dict(
        rc=1, input=str(cli / "in" / "b.dwg"), sha256=digest(cli / "in" / "b.dwg"),
        out=str(cli / "out"), seed_sha256=seed,
        before={f.name: digest(f) for f in (cli / "out").iterdir()}))
    save(retry / "summary.json", dict(
        files_converted=0, files_failed=1, files_sha256={}, pid_files_written=0, pdf_files_plotted=0,
        strict_pairs_checked=0, plots_checked=0, total_items_written=0, total_relations_written=0,
        checks_by_sheet={"b": {"strict_vendor": "not_run", "plot": "not_run"}},
        variant_resolution=dict(exact_variant_id=0, symbol_path_match=0, structural_default=0,
                                class_default_fallback=0, unmapped_class_variant=0, fallback_by_class={}),
        sheets=[], errors=[message], handover_ready=False))
    (retry / "command.log").write_text(
        f"convert error: {message}\n"
        "pid_convert: converted=0 failed=1 pid_written=0 pdf_plotted=0 items=0 relations=0 "
        "variant_exact=0 variant_fallback=0 handover_ready=false\n", encoding="utf8")
    return args


class CapacityQueueTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_refusal_and_single_sheet_retry(self):
        for slot in (1, 2, 3):
            for stage, reason in [("frames", split()), ("graphics", graphics()),
                                  ("attributes", attributes()), ("loose", loose()),
                                  ("shared", graphics(2, 1))]:
                with self.subTest(slot=slot, stage=stage):
                    args = case(self.root / str(slot) / stage, stage, reason, slot)
                    result = queue.verify(**args)
                    self.assertEqual(result["first_failure"], slot)
                    self.assertEqual(result["capacity"], stage)
                    self.assertEqual(result["desktop_files"], 5 * (slot - 1))
                    self.assertEqual(result["unattempted"], 3 - slot)
                    self.assertEqual(result["cli_files"], 10)
                    self.assertEqual(result["retry_unchanged_files"], 10)
                    self.assertFalse(result["complete"] or result["handover_ready"])
                    with self.assertRaises(ValueError):
                        queue.verify(**{**args, "capacity": None})

    def test_no_false_shortage_or_misclassification(self):
        invalid = [
            ("graphics", graphics(needed=2)), ("graphics", graphics(needed=1)),
            ("graphics", graphics(available=3)), ("graphics", graphics(start=8191)),
            ("graphics", graphics(start=8192, segments="0, 1", needed=8193, available=8192)),
            ("graphics", graphics(start=4294967295, segments="524287", needed=3, available=2)),
            ("graphics", graphics(start=4294967296)), ("graphics", graphics(segments="524288")),
            ("graphics", attributes()), ("graphics", loose()), ("graphics", split()),
            ("attributes", attributes(needed=1)), ("attributes", attributes(available=8192)),
            ("shared", graphics(1, 1)), ("shared", graphics(1, 0)),
            ("frames", split(1)), ("frames", split(0)), ("loose", loose(0)),
            ("graphics", "符号图元 98 缺少阀门位号。"), ("graphics", "写入失败"),
            ("graphics", graphics() + " 已取消"), ("other", graphics()),
        ]
        for index, (stage, reason) in enumerate(invalid):
            with self.subTest(index=index):
                with self.assertRaises(ValueError):
                    queue.verify(**case(self.root / str(index), stage, reason))

    def test_retry_cannot_hide_other_errors_or_change_old_files(self):
        for i, key in enumerate(("old", "neighbour", "retry_input", "hash", "dest", "cancelled",
                                 "failed_output", "stage", "io_error", "claims", "wrong_sheet",
                                 "wrong_slot", "rc", "log", "no_retry", "old_target", "new_table")):
            with self.subTest(key=key):
                args = case(self.root / str(i))
                cli, ui = args["cli"], args["desktop"]
                retry = cli / "retry"
                report = retry / "summary.json"
                rc = retry / "rc.json"
                if key == "old":
                    (ui / "out" / "previous.pid").write_bytes(b"modified")
                elif key == "neighbour":
                    (cli / "out" / "c.pid").write_bytes(b"modified")
                elif key == "retry_input":
                    change(rc, input=str(cli / "in" / "a.dwg"))
                elif key == "hash":
                    change(rc, sha256="0" * 64)
                elif key == "dest":
                    change(rc, out=str(ui / "out"))
                elif key == "cancelled":
                    change(rc, cancelled=True)
                elif key == "failed_output":
                    (cli / "out" / "b.pid").write_bytes(b"partial")
                elif key == "stage":
                    (cli / "out" / ".pid-stage-failed").mkdir()
                elif key == "io_error":
                    change(report, errors=["b: 写入失败"])
                elif key == "claims":
                    change(report, handover_ready=True)
                elif key == "wrong_sheet":
                    change(report, checks_by_sheet={"a": queue.NOT_RUN})
                elif key == "wrong_slot":
                    args["fail_at"] = 1
                elif key == "rc":
                    change(rc, rc=True)
                elif key == "log":
                    (retry / "command.log").write_text("error: cancelled", encoding="utf8")
                elif key == "no_retry":
                    retry.rename(cli.parent / "absent")
                elif key == "old_target":
                    change(ui / "occupied.json", files=1)
                elif key == "new_table":
                    (retry / "partial.csv").write_text("partial", encoding="utf8")
                with self.assertRaises((ValueError, OSError)):
                    queue.verify(**args)

    def test_capacity_diagnostics_never_grant_a_success(self):
        args = case(self.root)
        options = [s for k, v in args.items() for s in ("--" + k.replace("_", "-"), str(v))]
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(queue.main(options), 1)
        self.assertFalse(json.loads(out.getvalue())["handover_ready"])
        self.assertNotIn(str(self.root), out.getvalue())
        self.assertNotIn("b.dwg", out.getvalue())
        for mode in (0, None):
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                queue.verify(**make_case(self.root / str(mode), (), control=mode), capacity="graphics")

    def test_retry_must_pin_seed_and_neighbours_before_single_sheet_attempt(self):
        for i, kind in enumerate(("seed", "absent", "before", "both_receipts", "wrong_rc", "extra")):
            with self.subTest(kind=kind):
                args = case(self.root / str(i))
                cli = args["cli"]
                retry = cli / "retry" / "rc.json"
                before = read(retry)["before"]
                if kind == "seed":
                    change(retry, seed_sha256="0" * 64)
                elif kind == "absent":
                    change(cli / "rc.json", seed_sha256="")
                    change(retry, seed_sha256="")
                elif kind == "before":
                    before.pop("a.pid")
                    change(retry, before=before)
                elif kind == "both_receipts":
                    # An altered neighbour plus a reissued batch receipt must
                    # still disagree with the pre-retry inventory.
                    path = cli / "out" / "c.pid"
                    path.write_bytes(b"replaced")
                    summary = cli / "summary.json"
                    updated = read(summary)["files_sha256"]
                    updated[path.name] = digest(path)
                    change(summary, files_sha256=updated)
                elif kind == "wrong_rc":
                    change(retry, review_only=True)
                else:
                    before["b.pid"] = "0" * 64
                    change(retry, before=before)
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_retry_zero_publications_cannot_claim_variant_resolutions_or_review(self):
        cases = ("batch_review", "exact", "fallback", "extra_failure", "batch_handover", "retry_handover",
                 "exact_variant_id", "structural_default", "fallback_by_class", "no_variants")
        for i, kind in enumerate(cases):
            with self.subTest(kind=kind):
                args = case(self.root / str(i))
                cli = args["cli"]
                if kind == "batch_review":
                    change(cli / "rc.json", review_only=True)
                elif kind in ("exact_variant_id", "structural_default", "fallback_by_class", "no_variants"):
                    path = cli / "retry" / "summary.json"
                    summary = read(path)
                    if kind == "no_variants":
                        del summary["variant_resolution"]
                    else:
                        summary["variant_resolution"][kind] = {"Valve": 1} if kind == "fallback_by_class" else 1
                    save(path, summary)
                elif kind in ("batch_handover", "retry_handover"):
                    change((cli if kind == "batch_handover" else cli / "retry") / "rc.json",
                           handover_ready=True)
                else:
                    log = cli / "retry" / "command.log"
                    data = log.read_text(encoding="utf8")
                    if kind == "extra_failure":
                        data += "error: write failed\n"
                    else:
                        data = data.replace(f"variant_{kind}=0", f"variant_{kind}=1")
                    log.write_text(data, encoding="utf8")
                with self.assertRaises(ValueError):
                    queue.verify(**args)

    def test_shared_budget_requires_the_attribute_rows_to_make_the_difference(self):
        for i, reason in enumerate((graphics(3, 0), graphics(3, 1), graphics(3, 2))):
            with self.subTest(reason=reason):
                with self.assertRaises(ValueError):
                    queue.verify(**case(self.root / str(i), "shared", reason))

    def test_reported_room_never_crosses_a_gap_or_counts_a_segment_head(self):
        # Count reachable slots by enumeration, independently of the verifier.
        for segment, segments in [(0, (0,)), (0, (0, 2)), (0, (0, 1)), (3, (0, 3)),
                                  (1, (0,)), (524287, (524287,)), (524287, ())]:
            for offset in (0, 1, 516, 8190, 8191):
                start = segment * 8192 + offset
                # Empty cluster list denotes unsegmented storage up to u32::MAX.
                end = segment if segments else 2**19
                while end in segments:
                    end += 1
                room = sum(bool(n % 8192) for n in range(start, end * 8192))
                mapping = ", ".join(map(str, segments))
                with self.subTest(segments=segments, offset=offset):
                    def check(need, left):
                        return queue.capacity_refusal(graphics(need, 0, left, start, mapping), "graphics")

                    self.assertTrue(check(room + 1, room))
                    self.assertFalse(check(room, room))
                    self.assertFalse(check(room + 2, room + 1))
        self.assertTrue(queue.capacity_refusal(graphics(10520, 10107, 7676, 516), "graphics"))
        self.assertFalse(queue.capacity_refusal(graphics(7676, 10107, 7676, 516), "graphics"))
