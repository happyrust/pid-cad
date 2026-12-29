"""Validate a fixed batch of ignored Rust tests. No process launcher or default policy."""

import re
import sys
from typing import Callable, NamedTuple


class Rejected(Exception):
    """The request, listing, or execution receipt did not match the approved batch."""


class Capture(NamedTuple):
    returncode: int
    stdout: bytes
    stderr: bytes = b""
    # The trusted adapter returns the original tuple only after this invocation.
    invoked_args: tuple[str, ...] | None = None


Invoke = Callable[[tuple[str, ...]], Capture]
_NAME = re.compile(r"[A-Za-z_][A-Za-z_0-9]*(?:::[A-Za-z_][A-Za-z_0-9]*)+")
_FLAGS = ("--ignored", "--exact", "--test-threads=1", "--format=pretty", "--color=never")


def _names(values: object, label: str) -> tuple[str, ...]:
    # Never split, strip, shorten, or drop a filter. An empty positional filter
    # can match every test. Snapshot mutable requests before the first callback.
    if type(values) not in (tuple, list) or not values:
        raise Rejected(f"{label}必须是非空名单")
    names = tuple(values)
    for index, name in enumerate(names, 1):
        if type(name) is not str or not _NAME.fullmatch(name):
            raise Rejected(f"{label}第 {index} 项不是完整测试名")
    if len(set(names)) != len(names):
        raise Rejected(f"{label}有重名")
    return names


def _capture(invoke: Invoke, args: tuple[str, ...], stage: str) -> str:
    try:
        result = invoke(args)
    except Exception:
        # A backend exception can include local paths and raw diagnostics.
        raise Rejected(f"{stage}调用失败") from None
    if (
        type(result) is not Capture
        or result.invoked_args is not args
        or type(result.returncode) is not int
        or result.returncode != 0
        or type(result.stderr) is not bytes
        or result.stderr != b""
        or type(result.stdout) is not bytes
    ):
        raise Rejected(f"{stage}未取得无错误的完整输出")
    try:
        return result.stdout.decode("ascii").replace("\r\n", "\n")
    except UnicodeDecodeError:
        raise Rejected(f"{stage}输出格式不受支持") from None


def guarded_run(
    *,
    approved: tuple[str, ...],
    requested: list[str] | tuple[str, ...],
    invoke: Invoke,
    approved_total: int | None = None,
) -> int:
    """Check the whole batch, then invoke one exact name at a time in policy order.

    The trusted caller supplies the independently approved total for the pinned
    binary, including ordinary and ignored tests, and binds each fresh capture to
    its input tuple. This module has no shell, subprocess or file access.
    """
    if type(approved) is not tuple:
        raise Rejected("核准名单必须是独立固定的元组")
    policy = _names(approved, "核准名单")
    request = _names(requested, "申请名单")
    if set(request) != set(policy):
        raise Rejected("申请名单与本批核准名单不完全一致")

    if type(approved_total) is not int or not len(policy) <= approved_total <= sys.maxsize:
        raise Rejected("缺少有效的独立核准总数，已停止列名和执行")
    expected_filtered = approved_total - 1

    # Build fresh tuples per batch. Even an equal tuple from an earlier call
    # cannot bind a cached capture to the current listing or execution.
    calls = tuple((*_FLAGS, name) for name in policy)
    for index, args in enumerate(calls, 1):
        stage = f"第 {index} 项列名"
        listing = _capture(invoke, ("--list", *args), stage)
        expected = f"{args[-1]}: test\n\n1 test, 0 benchmarks\n"
        if listing != expected:
            raise Rejected(f"{stage}必须唯一命中核准全名并有完整汇总")

    for index, args in enumerate(calls, 1):
        stage = f"第 {index} 项执行"
        report = _capture(invoke, args, stage)
        receipt = (
            rf"\nrunning 1 test\ntest {re.escape(args[-1])} \.\.\. ok\n\n"
            r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
            rf"{expected_filtered} filtered out; finished in [0-9]+(?:\.[0-9]+)?s\n\n"
        )
        if not re.fullmatch(receipt, report):
            raise Rejected(f"{stage}回执不符，后续项目已停止")
    return len(calls)


if __name__ == "__main__":
    raise SystemExit("此模块没有直接运行入口。合成验证请运行 test_guarded_libtest.py")
