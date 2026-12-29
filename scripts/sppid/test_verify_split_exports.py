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
    row = dict(drawing_name="a", doc_uid="doc-a", total_items_written=1, total_relations_written=1)
    files = {}
    for ext in check.SUFFIXES:
        name = "a" + ext
        for base in (ui, cli):
            artifact = base / "out" / name
            if ext == "_Coverage.json":
                save(artifact, row)
            else:
                artifact.write_bytes(name.encode())
        files[name] = check.digest(ui / "out" / name)
    save(ui / "actual.json", dict(selected=2, eligible=1, excluded=["b.dwg"], files=5, pid=1, pdf=1, items=1,
         strict=True, readback=True, failure=None, review_only=False,
         artifacts=[[str(ui / "out" / k), v] for k, v in files.items()]))
    save(cli / "summary.json", dict(files_converted=1, files_failed=0, errors=[], files_sha256=files,
         pid_files_written=1, pdf_files_plotted=1, strict_pairs_checked=1, plots_checked=1,
         total_items_written=1, total_relations_written=1, sheets=[row],
         checks_by_sheet={"a": dict(strict_vendor="passed", plot="passed")}))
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


@pytest.mark.parametrize("field,value", [
    ("files_converted", True), ("files_failed", False), ("errors", None), ("errors", {}),
    ("pid_files_written", 0), ("pdf_files_plotted", 0), ("strict_pairs_checked", 0),
    ("plots_checked", 0), ("plots_checked", True), ("total_items_written", 0),
    ("total_relations_written", 0), ("total_relations_written", True),
])
def test_rejects_inconsistent_cli_receipt_even_with_all_five_files(batch, field, value):
    path = batch[3] / "summary.json"
    receipt = check.read(path)
    receipt[field] = value
    save(path, receipt)
    with pytest.raises(ValueError):
        check.verify(*batch)


@pytest.mark.parametrize("case", ["old_sheet", "missing_count", "false_count", "invalid_sheet_count",
                                  "bad_total", "stale_desktop", "partial", "truncated", "same_output"])
def test_incomplete_or_stale_receipt_cannot_prove_split_delivery(batch, case):
    manifest, ledger, ui, cli = batch
    path = cli / "summary.json"
    receipt = check.read(path)
    if case == "old_sheet":
        receipt["sheets"][0]["doc_uid"] = "other-version"
    elif case == "missing_count":
        receipt.pop("plots_checked")
    elif case == "false_count":
        report = check.read(ui / "actual.json")
        report["eligible"] = True
        save(ui / "actual.json", report)
    elif case == "invalid_sheet_count":
        receipt["sheets"][0]["total_items_written"] = True
    elif case == "bad_total":
        report = check.read(ui / "actual.json")
        report["items"] += 1
        save(ui / "actual.json", report)
    elif case == "stale_desktop":
        report = check.read(ui / "actual.json")
        report.update(failure="stopped", strict=False, readback=False)
        save(ui / "actual.json", report)
    elif case == "partial":
        receipt.update(files_failed=1, errors=["other: failed"])
    elif case == "truncated":
        receipt["sheets"].clear()
    elif case == "same_output":
        # One output shared by two receipts is not independent entry evidence.
        for artifact in (cli / "out").iterdir():
            artifact.unlink()
            artifact.hardlink_to(ui / "out" / artifact.name)
    save(path, receipt)
    with pytest.raises(ValueError):
        check.verify(manifest, ledger, ui, cli)


def desktop_details(batch):
    manifest, ledger, ui, _ = batch
    path = ui / "actual.json"
    report = check.read(path)
    drawing = str(manifest.parent / "drawings" / "a.dwg")
    report.update(inputs=[[drawing, check.read(ledger)["hashes"]["a.dwg"]]],
                  checks=[[drawing, {"strict_vendor": "passed", "plot": "passed"}]],
                  strict_checks=1, plot_checks=1, notes=["已排除 b.dwg"], relations=1)
    return path, report


def test_detailed_desktop_receipt_matches_the_input_set(batch):
    path, receipt = desktop_details(batch)
    save(path, receipt)
    assert check.verify(*batch)["matched_files"] == 5


@pytest.mark.parametrize("case", ["partial", "old_input", "foreign", "unchecked", "missing",
                                  "pending", "wrong_total", "wrong_plot", "unexpected_error"])
def test_detailed_desktop_refuses_contradictory_success(batch, case):
    path, receipt = desktop_details(batch)
    if case == "partial":
        receipt["inputs"].clear()
    elif case == "old_input":
        receipt["inputs"][0][1] = "0" * 64
    elif case == "foreign":
        receipt["checks"][0][0] = str(batch[0].parent / "other" / "a.dwg")
    elif case == "unchecked":
        receipt["checks"][0][1]["plot"] = "not_run"
    elif case == "missing":
        del receipt["checks"]
    elif case == "pending":
        receipt["notes"].append("未执行 a.dwg")
    elif case == "wrong_total":
        receipt["relations"] = 0
    elif case == "wrong_plot":
        receipt["plot_checks"] = False
    elif case == "unexpected_error":
        receipt["error"] = "failed"
    save(path, receipt)
    with pytest.raises(ValueError):
        check.verify(*batch)


@pytest.mark.parametrize("suffix", check.SUFFIXES)
def test_matching_hashes_cannot_substitute_for_nonempty_outputs(batch, suffix):
    _, _, ui, cli = batch
    name = "a" + suffix
    for directory in (ui, cli):
        (directory / "out" / name).write_bytes(b"")
    empty = check.digest(ui / "out" / name)
    desktop = check.read(ui / "actual.json")
    for artifact in desktop["artifacts"]:
        if artifact[0] == str(ui / "out" / name):
            artifact[1] = empty
    save(ui / "actual.json", desktop)
    summary = check.read(cli / "summary.json")
    summary["files_sha256"][name] = empty
    save(cli / "summary.json", summary)
    with pytest.raises(ValueError):
        check.verify(*batch)
