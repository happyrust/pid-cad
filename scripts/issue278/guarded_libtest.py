"""Validate a fixed batch of ignored Rust tests. No process launcher or default policy."""

import re
from typing import Callable, NamedTuple


class Rejected(Exception):
    """The request, listing, or execution receipt did not match the approved batch."""


class Capture(NamedTuple):
    returncode: int
    stdout: bytes
    stderr: bytes = b""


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
) -> int:
    """Check the whole batch, then invoke one exact name at a time in policy order.

    The trusted caller owns the independent approval, pinned binary, environment,
    and transport. This module has no shell, subprocess or file access.
    """
    if type(approved) is not tuple:
        raise Rejected("核准名单必须是独立固定的元组")
    policy = _names(approved, "核准名单")
    request = _names(requested, "申请名单")
    if set(request) != set(policy):
        raise Rejected("申请名单与本批核准名单不完全一致")

    # Reuse the same immutable arguments in both phases. A partial match in the
    # last listing must prevent even the first test from running.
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
            r"[0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s\n\n"
        )
        if not re.fullmatch(receipt, report):
            raise Rejected(f"{stage}回执不符，后续项目已停止")
    return len(calls)


if __name__ == "__main__":
    raise SystemExit("此模块没有直接运行入口。合成验证请运行 test_guarded_libtest.py")
