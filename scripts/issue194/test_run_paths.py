from pathlib import PureWindowsPath

import pytest

from run_paths import validate_paths


def environment():
    return dict(TEMP="D:/tests/run", TMP="d:/tests/run", TMPDIR=r"D:\tests\run")


@pytest.mark.parametrize("key,value", [
    ("TMP", ""), ("TEMP", "C:/tmp"), ("TMPDIR", "other"), ("TMP", "D:/other"),
    ("TMPDIR", r"\\server\drive"), ("TEMP", "D:tmp"),
])
def test_reject_unsafe_temp_before_writing(key, value):
    env = environment()
    env[key] = value
    with pytest.raises(ValueError):
        validate_paths("D:/out", "D:/repo", env, PureWindowsPath)


def test_reject_redirected_output_and_workspace():
    for blocked in ("D:/out", "D:/repo", "D:/tests/run"):
        def resolve(p):
            return "C:/private" if p == blocked else p
        with pytest.raises(ValueError):
            validate_paths("D:/out", "D:/repo", environment(), resolve)
    assert validate_paths("D:/out", "E:/repo", environment(), PureWindowsPath) == "D:/tests/run"
