"""Only synthetic receipts and public code names. Never run a product binary."""

from pathlib import Path
import subprocess
import sys

import pytest

import check_valve_product as check


def receipt(names=check.CASES, label="OpenCADStudio"):
    lines = [f"Running unittests src/lib.rs (target/debug/deps/{label}-0123456789abcdef.exe)",
             f"running {len(names)} tests"]
    lines += [f"test {name} ... ok" for name in names]
    lines += [f"test result: ok. {len(names)} passed; 0 failed; 0 ignored; 0 measured; "
              "23 filtered out; finished in 1.25s"]
    return "\n".join(lines)


def test_exact_command_excludes_every_private_test():
    argv = check.command()
    assert argv[:6] == ["cargo", "test", "--offline", "--locked", "--lib", "--"]
    assert "--exact" in argv and "--test-threads=1" in argv
    assert set(a for a in argv if "::" in a) == set(check.CASES)
    assert len(check.CASES) == len(set(check.CASES))
    assert not any("ignored" in a or a in check.PRIVATE for a in argv)


def test_product_receipt_and_full_gate_with_additional_results():
    assert check.verify(receipt(), 0) == len(check.CASES)
    extra = receipt((*check.CASES, "unrelated::case", check.PRIVATE[0]))
    extra = extra.replace(f"{check.PRIVATE[0]} ... ok", f"{check.PRIVATE[0]} ... ignored, private")
    extra = extra.replace(f"{len(check.CASES)+2} passed; 0 failed; 0 ignored",
                          f"{len(check.CASES)+1} passed; 0 failed; 1 ignored")
    assert check.verify(extra, 0) == len(check.CASES)


@pytest.mark.parametrize("bad", [
    lambda: receipt(check.CASES[:-1]),
    lambda: receipt(label="valve271_native"),
    lambda: receipt().replace(" ... ok", " ... FAILED", 1),
    lambda: receipt().replace(" ... ok", " ... ignored", 1),
    lambda: receipt().replace("result: ok.", "result: FAILED."),
    lambda: receipt().replace("0 failed", "1 failed"),
    lambda: receipt().replace("0 ignored", "1 ignored"),
    lambda: receipt().replace("0 measured", "1 measured"),
    lambda: receipt().replace("running ", "no result ", 1),
    lambda: receipt().replace("src/lib.rs", "src/example.rs"),
    lambda: receipt().replace(check.CASES[0], check.CASES[1]),
    lambda: receipt().replace(check.CASES[0], "prefix::" + check.CASES[0]),
    lambda: receipt() + "\n" + receipt(),
    lambda: "\n".join(receipt().splitlines()[:-1]),
    lambda: receipt((*check.CASES, check.PRIVATE[1])),
])
def test_no_credit_for_mismatch_or_incomplete_run(bad):
    with pytest.raises(ValueError):
        check.verify(bad(), 0)


def test_cli_rejects_failure_without_echoing_private_input(tmp_path):
    log = tmp_path / "private.log"
    log.write_text(receipt() + "\nDO_NOT_ECHO", encoding="utf-8")
    for args in ([], ["--exit-code", "101"]):
        r = subprocess.run([sys.executable, "-B", str(Path(check.__file__)),
                            "--log", str(log), *args], capture_output=True, check=False)
        assert r.returncode != 0
        assert b"DO_NOT_ECHO" not in r.stderr + r.stdout
        assert str(log).encode() not in r.stderr + r.stdout


@pytest.mark.parametrize("inject", [
    "test unrelated::case ... FAILED",
    "test unexpected::case ... ok",
    "Running unittests src/main.rs (target/debug/autopid.exe)",
    "running 0 tests",
])
def test_contradictory_rows_are_not_silently_discarded(inject):
    text = receipt().replace("test result:", inject + "\ntest result:")
    with pytest.raises(ValueError):
        check.verify(text, 0)


def test_exit_and_full_windows_log(tmp_path):
    log = tmp_path / "raw.log"
    text = receipt().replace("src/lib.rs", "src\\lib.rs").replace(
        "target/debug/deps", r"E:\isolated cache\debug\build\deps")
    log.write_bytes(text.replace("\n", "\r\n").encode("utf-8-sig"))
    r = subprocess.run([sys.executable, "-B", str(Path(check.__file__)),
                        "--log", str(log), "--exit-code", "0"], capture_output=True, check=False)
    assert r.returncode == 0
    assert str(len(check.CASES)).encode() in r.stdout
    assert str(log).encode() not in r.stdout
    with pytest.raises(ValueError):
        check.verify(text, 101)


def test_selected_functions_are_real_public_product_tests():
    root = Path(__file__).resolve().parents[2]
    modules = {
        "app::commands::pidprops::tests": "src/app/commands/pidprops.rs",
        "io::pid_publish::tests": "src/io/pid_publish/mod.rs",
        "pid::engineering::valve_tests": "src/pid/engineering/valve_tests.rs",
        "io::pid_convert::valve_properties::tests": "src/io/pid_convert/valve_properties/tests.rs",
        "io::pid_convert::export::valve_roundtrip": "src/io/pid_convert/valve_properties/roundtrip.rs",
        "pid::engineering::tests": "src/pid/engineering.rs",
        "io::pid_publish::names::tests": "src/io/pid_publish/names.rs",
        "io::pid_publish_check::tests": "src/io/pid_publish_check.rs",
    }
    for full in check.CASES + check.PRIVATE:
        module, name = full.rsplit("::", 1)
        code = (root / modules[module]).read_text(encoding="utf-8-sig")
        before, found, _ = code.partition(f"fn {name}()")
        assert found
        marker = before.rsplit("#[test]", 1)
        assert len(marker) == 2 and "fn " not in marker[1]
        assert ("#[ignore" in marker[1]) == (full in check.PRIVATE)


def test_shared_gate_can_include_an_expected_panic():
    text = receipt((*check.CASES, "other::case"))
    text = text.replace("other::case ... ok", "other::case - should panic ... ok")
    assert check.verify(text, 0) == len(check.CASES)


@pytest.mark.parametrize("text", [
    receipt() + "\ntest other::case ... FAILED",
    "test some::case ... ok\n" + receipt(),
    receipt().replace(check.CASES[0], check.CASES[0] + " - should panic"),
    receipt().replace("1.25s", "..s"),
    receipt() + "\nerror: test failed, to rerun pass --lib",
])
def test_stray_or_malformed_results_rejected(text):
    with pytest.raises(ValueError):
        check.verify(text, 0)


def test_receipt_requires_unchanged_types_after_reopen_and_both_edit_paths():
    required = {
        "app::commands::pidprops::tests::inserted_gate_keeps_reuse_after_disk_reopen",
        "app::commands::pidprops::tests::valve_grade_edits_survive_undo_redo_and_reexport",
        check.PROPERTIES + "reused_valve_grade_edit_preserves_boolean_and_override_semantics",
        check.ENGINEERING + "reloaded_project_preserves_author_suffix_and_explicit_clears",
    }
    assert required <= set(check.CASES)
    for name in required:
        incomplete = tuple(case for case in check.CASES if case != name)
        with pytest.raises(ValueError, match="missing required product test"):
            check.verify(receipt(incomplete), 0)
