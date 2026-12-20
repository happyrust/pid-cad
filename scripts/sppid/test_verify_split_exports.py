import json

import pytest

import verify_split_exports as check


def save(path, data):
    path.write_text(json.dumps(data), encoding="utf8")


@pytest.fixture()
def batch(tmp_path):
    manifest = tmp_path / "sheets.json"
    ledger = tmp_path / "review.json"
    ui, cli = tmp_path / "ui", tmp_path / "cli"
    for base in (ui, cli):
        (base / "out").mkdir(parents=True)
    drawings = tmp_path / "drawings"
    drawings.mkdir()
    source = tmp_path / "original.dwg"
    source.write_bytes(b"original")
    counts = {"a.dwg": 0, "b.dwg": 2}
    rows, frames, hashes = [], [], {}
    for name, count in counts.items():
        path = drawings / name
        path.write_bytes(name.encode())
        hashes[name] = check.digest(path)
        rows.append(dict(name=name, duplicates=count, strict=True, error=None))
        frames.append(dict(stem=path.stem, included=True, sha256=hashes[name], sheet=dict(kind="process")))
    save(manifest, dict(sources=[dict(source=str(source), source_sha256=check.digest(source), sheets=frames)]))
    save(ledger, dict(hashes=hashes, counts=counts, summary=dict(sheets=2, blocked=1, excess=2)))
    save(ui / "recognized.json", rows)
    (cli / "in").mkdir()
    (cli / "in" / "a.dwg").write_bytes(b"a.dwg")
    files = {}
    for ext in check.SUFFIXES:
        name = "a" + ext
        for base in (ui, cli):
            (base / "out" / name).write_bytes(name.encode())
        files[name] = check.digest(ui / "out" / name)
    save(ui / "actual.json", dict(selected=2, eligible=1, excluded=["b.dwg"], files=5, pid=1, pdf=1,
         strict=True, readback=True, failure=None, review_only=False,
         artifacts=[[str(ui / "out" / k), v] for k, v in files.items()]))
    save(cli / "summary.json", dict(files_converted=1, files_failed=0, errors=[], files_sha256=files,
         sheets=[dict(drawing_name="a")], checks_by_sheet={"a": dict(strict_vendor="passed", plot="passed")}))
    return manifest, ledger, ui, cli


def test_real_files_and_eligible_list_agree(batch):
    assert check.verify(*batch)["matched_files"] == 5


@pytest.mark.parametrize("case", ["missing", "extra", "changed", "original", "split", "subfolder",
                                  "review", "swapped", "replayed", "duplicate", "bad_check", "raw", "wrong_cli", "wrong_list"])
def test_rejects_stale_partial_or_wrong_scope(batch, case):
    manifest, ledger, ui, cli = batch
    path = ui / "out" / "a.pid"
    if case == "wrong_cli":
        (cli / "in" / "a.dwg").write_bytes(b"substituted")
    elif case == "wrong_list":
        receipt = check.read(ui / "actual.json")
        receipt["excluded"] = ["a.dwg"]
        save(ui / "actual.json", receipt)
    elif case == "missing":
        path.unlink()
    elif case == "extra":
        (cli / "out" / "b.pid").write_bytes(b"x")
    elif case == "changed":
        path.write_bytes(b"changed")
    elif case == "original":
        (manifest.parent / "original.dwg").write_bytes(b"edited")
    elif case == "split":
        (manifest.parent / "drawings" / "b.dwg").write_bytes(b"edited")
    elif case == "subfolder":
        (ui / "out" / "copy").mkdir()
    elif case == "swapped":
        report = check.read(ledger)
        report["counts"] = {"a.dwg": 2, "b.dwg": 0}
        save(ledger, report)
    elif case in ("review", "duplicate", "replayed"):
        receipt = check.read(ui / "actual.json")
        if case == "review":
            receipt["review_only"] = True
        elif case == "replayed":
            receipt["artifacts"][0][0] = str(cli / "out" / "a.pid")
        else:
            receipt["artifacts"].append(receipt["artifacts"][0])
        save(ui / "actual.json", receipt)
    else:
        report = check.read(cli / "summary.json")
        if case == "raw":
            other = cli / "out" / "a.pid"
            other.write_bytes(b"other")
            report["files_sha256"]["a.pid"] = check.digest(other)
        else:
            report["checks_by_sheet"]["a"]["plot"] = "failed"
        save(cli / "summary.json", report)
    with pytest.raises(ValueError):
        check.verify(*batch)
