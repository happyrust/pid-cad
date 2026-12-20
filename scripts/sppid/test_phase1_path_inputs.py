"""Regressions for the offline #230 dependency snapshot and its CLI."""
import json
import os
from pathlib import Path
import subprocess
import sys

import pytest


@pytest.fixture
def tree(tmp_path, monkeypatch):
    for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        monkeypatch.delenv(key, raising=False)
    monkeypatch.setenv("GIT_CONFIG_NOSYSTEM", "1")
    monkeypatch.setenv("GIT_CONFIG_GLOBAL", str(tmp_path / "empty-config"))
    monkeypatch.setenv("GIT_CONFIG_COUNT", "0")
    root = tmp_path / "local"
    root.mkdir()
    subprocess.run(["git", "init", "-q", "--template="], cwd=root, check=True)
    (root / "Cargo.toml").write_text('[package]\nname="local"\n', encoding="utf8")
    (root / ".gitignore").write_text("target/\n", encoding="utf8")
    (root / "src").mkdir()
    (root / "src/lib.rs").write_bytes(b"abc")
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    subprocess.run(["git", "-c", "user.name=Local", "-c", "user.email=local@example.invalid",
                    "-c", "commit.gpgsign=false", "-c", f"core.hooksPath={tmp_path / 'none'}",
                    "commit", "-qm", "fixture"], cwd=root, check=True)
    return root


def run_cli(root, *args, code=0):
    tool = Path(__file__).with_name("phase1_path_inputs.py")
    proc = subprocess.run([sys.executable, "-B", str(tool), "--dep", str(root),
                           *map(str, args)], capture_output=True)
    assert proc.returncode == code, proc.stderr.decode(errors="replace")
    return json.loads(proc.stdout) if proc.stdout else None


def test_same_head_is_not_a_content_pin(tree, tmp_path):
    record = tmp_path / "before.json"
    changed = tree / "src/lib.rs"
    changed.write_bytes(b"def")
    extra = tree / "src/extra.rs"
    extra.write_bytes(b"added")
    assert run_cli(tree, "--record", record) == {"local": 4}
    original = record.read_bytes()
    run_cli(tree, "--record", record, code=2)
    (tree / "target").mkdir()
    (tree / "target/build.log").write_bytes(b"not a source")
    run_cli(tree, "--check", record)
    changed.write_bytes(b"ghi")
    extra.unlink()
    (tree / "src/new.rs").write_bytes(b"new")
    diff = run_cli(tree, "--check", record, code=1)
    assert diff == {"local": {"version": False,
                              "files": ["src/extra.rs", "src/lib.rs", "src/new.rs"]}}
    assert record.read_bytes() == original


def test_rejects_wrong_scope_and_internal_output(tree, tmp_path):
    other = tmp_path / "copy"
    other.mkdir()
    (other / "Cargo.toml").write_bytes(b"[package]\n")
    record = tmp_path / "before.json"
    run_cli(tree, "--dep", other, "--record", record)
    run_cli(tree, "--check", record, code=2)
    run_cli(tree, "--dep", tree, "--check", record, code=2)
    run_cli(tree, "--record", tree / "snapshot.json", code=2)
    assert not (tree / "snapshot.json").exists()


def test_duplicate_json_keys_fail_closed(tree, tmp_path):
    record = tmp_path / "invalid.json"
    record.write_bytes(b'{"local": {}, "local": {}}')
    run_cli(tree, "--check", record, code=2)


@pytest.mark.parametrize("mutation", ["incomplete", "digest", "misc", "null", "unsafe"])
def test_corrupt_record_is_invalid_not_source_drift(tree, tmp_path, mutation):
    record = tmp_path / "before.json"
    run_cli(tree, "--record", record)
    saved = json.loads(record.read_bytes())
    scope = saved["local"]
    if mutation == "incomplete":
        scope["files"].pop("Cargo.toml")
    elif mutation == "digest":
        scope["files"]["src/lib.rs"] = "invalid"
    elif mutation == "misc":
        scope["approved"] = True
    elif mutation == "null":
        scope["version"] = False
    else:
        scope["files"]["../other"] = "a" * 64
    record.write_text(json.dumps(saved), encoding="utf8")
    run_cli(tree, "--check", record, code=2)


def test_rejects_new_commit_even_if_file_contents_are_identical(tree, tmp_path):
    record = tmp_path / "before.json"
    run_cli(tree, "--record", record)
    subprocess.run(["git", "-c", "user.name=Local", "-c", "user.email=local@example.invalid",
                    "-c", "commit.gpgsign=false", "-c", f"core.hooksPath={tmp_path / 'none'}",
                    "commit", "--allow-empty", "-qm", "same contents"], cwd=tree, check=True)
    assert run_cli(tree, "--check", record, code=1) == {
        "local": {"files": [], "version": True}}


def test_deleted_tracked_file_and_restoration(tree, tmp_path):
    record = tmp_path / "before.json"
    (tree / "src/lib.rs").unlink()
    run_cli(tree, "--record", record)
    run_cli(tree, "--check", record)
    (tree / "src/lib.rs").write_bytes(b"abc")
    assert run_cli(tree, "--check", record, code=1)["local"]["files"] == ["src/lib.rs"]


def test_non_git_tree_and_linked_directory(tmp_path):
    root = tmp_path / "local"
    root.mkdir()
    (root / "Cargo.toml").write_bytes(b"[package]\n")
    record = tmp_path / "before.json"
    run_cli(root, "--record", record)
    run_cli(root, "--check", record)
    target = tmp_path / "linked"
    target.mkdir()
    link = root / "assets"
    if os.name == "nt":
        subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                        "New-Item -ItemType Junction -Path $env:QA_LINK -Target $env:QA_TARGET"],
                       env={**os.environ, "QA_LINK": str(link), "QA_TARGET": str(target)},
                       capture_output=True, check=True)
    else:
        link.symlink_to(target, target_is_directory=True)
    try:
        run_cli(root, "--check", record, code=2)
    finally:
        if os.name == "nt":
            link.rmdir()
        else:
            link.unlink()
    assert target.is_dir()
