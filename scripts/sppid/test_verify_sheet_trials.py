"""Small synthetic records for the offline four-trial checker."""

import copy
import hashlib
import json

import pytest

import verify_sheet_trials as check


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data), encoding="utf-8")


def sha(data):
    return hashlib.sha256(data).hexdigest()


KEY = "F01-S001"


def trial(root, name, change=False, skip=False, failure=False, *, key=KEY, source=b"input"):
    folder = root / "outputs" / name / key
    audit = dict(id=key, trial=name, sha=sha(source), rc=int(failure), ok=not (skip or failure))
    if failure:
        write(folder / "summary.json", dict(files_failed=1, files_converted=0, errors=["oid"]))
    else:
        hashes = {}
        out = folder / "out"
        out.mkdir(parents=True, exist_ok=True)
        for suffix in check.SUFFIXES:
            blob = b"y" if change and suffix == ".pid" else b"x"
            (out / (key + suffix)).write_bytes(blob)
            hashes[key + suffix] = sha(blob)
        v = dict(
            xml_rep_count=2, matched_graphic_oids=2, matched_model_uids=2,
            matched_representation_uids=2, missing_graphic_oids_in_pid=[],
            missing_model_uids_in_pid=[], mismatched_links=[], spid_matches_doc_uid=True,
            a_level_index_consistent=True, b_level_pdf_bytes=1, b_level_pdf_on_page=1,
        )
        write(folder / "summary.json", dict(
            files_converted=1, files_failed=0, errors=[], files_sha256=hashes,
            checks_by_sheet={key: dict(strict_vendor="passed", plot="passed")},
            sheets=[dict(drawing_name=key, pid_verification=v, skipped_items=[{}] if skip else [])],
            variant_resolution=dict(unmapped_class_variant=0),
        ))
        audit.update(files=hashes, xml=True, reloaded=True, listed=True, extra=0,
                     links=2, skipped=int(skip), unmapped=0)
        (folder / "strict.log").write_text("checked 2 file(s), 0 violation(s)\n", encoding="utf-8")
    write(folder / "audit.json", audit)


@pytest.fixture
def evidence(tmp_path):
    for directory, ext in (("direct", ".dwg"), ("sheets", ".dxf")):
        (tmp_path / directory).mkdir()
        (tmp_path / directory / (KEY + ext)).write_bytes(b"input")
    write(tmp_path / "approved" / "F01.json", {"source": "F01", "frames": [
        dict(key=KEY, derived_sha256=sha(b"input")),
    ]})
    write(tmp_path / "four-audit.json", {KEY: {}})
    for name in check.TRIALS:
        trial(tmp_path, name)
    return tmp_path


def test_identical(evidence):
    assert check.verify(evidence)["counts"] == {"matched": 1}
    assert check.main([evidence]) == 0


@pytest.mark.parametrize("changed,skipped,expected", [
    (("r1",), False, "unstable"),
    (("r1", "r2"), False, "different"),
    ((), True, "review"),
])
def test_distinct_outcomes(evidence, changed, skipped, expected):
    for name in check.TRIALS:
        trial(evidence, name, change=name in changed, skip=skipped)
    assert check.verify(evidence)["counts"] == {expected: 1}
    assert check.main([evidence]) == 1


def test_failed_trial_cannot_leave_outputs(evidence):
    folder = evidence / "outputs" / "r2" / KEY
    trial(evidence, "r2", failure=True)
    assert check.main([evidence]) == 2
    (folder / "out").rename(folder / "saved")
    assert check.verify(evidence)["counts"] == {"failed": 1}


@pytest.mark.parametrize("piece", ["bundle", "input", "skip", "receipt", "log", "extra", "duplicate", "inventory"])
def test_corrupt_evidence_is_rejected(evidence, piece):
    folder = evidence / "outputs" / "r1" / KEY
    receipt = folder / "summary.json"
    if piece == "bundle":
        (folder / "out" / (KEY + ".pid")).write_bytes(b"changed")
    elif piece == "input":
        (evidence / "sheets" / (KEY + ".dxf")).write_bytes(b"changed")
    elif piece == "log":
        (folder / "strict.log").write_bytes(b"")
    elif piece == "extra":
        (folder / "out" / "old.xml").write_bytes(b"x")
    elif piece == "duplicate":
        receipt.write_text('{"ok":true,"ok":false}', encoding="utf-8")
    elif piece == "inventory":
        write(evidence / "four-audit.json", {})
    else:
        data = check.load(receipt)
        sheet = data["sheets"][0]
        if piece == "skip":
            sheet["skipped_items"] = [{}]
        else:
            sheet["pid_verification"]["mismatched_links"] = [1]
        write(receipt, data)
    assert check.main([evidence]) == 2


@pytest.mark.parametrize("field,value", [
    ("drawing_name", "F01-S999"),
    ("skipped_items", ""),
    ("matched_graphic_oids", True),
    ("files_converted", True),
    ("unmapped_class_variant", -1),
])
def test_wrong_sheet_or_invalid_fields(evidence, field, value):
    path = evidence / "outputs" / "directB" / KEY / "summary.json"
    receipt = check.load(path)
    sheet = receipt["sheets"][0]
    for target in (receipt, receipt["variant_resolution"], sheet, sheet["pid_verification"]):
        if field in target:
            target[field] = value
            break
    write(path, receipt)
    assert check.main([evidence]) == 2


def test_source_file_cannot_be_swapped(evidence):
    path = evidence / "approved" / "F01.json"
    manifest = check.load(path)
    manifest["source"] = "F02"
    write(path, manifest)
    assert check.main([evidence]) == 2


def test_duplicate_completed_attempt_is_ambiguous(evidence):
    trial(evidence, "directA_retry")
    assert check.main([evidence]) == 2


def locked_case(tmp_path, layout=(2, 1, 1, 1)):
    """Freeze the expected source-side inventory before making any run receipts."""
    originals = tmp_path / "originals"
    originals.mkdir()
    sources = []
    for n, count in enumerate(layout, 1):
        name = f"F{n:02}"
        master = originals / f"master-{n}.dwg"
        master.write_bytes(f"master {n}".encode())
        frames = []
        for j in range(1, count + 1):
            key = f"{name}-S{j:03}"
            frames.append(dict(key=key, bounds=[100*j, 0, 100*j + 80, 40],
                               kind="process" if j == 1 else "legend",
                               dwg_sha256=sha((key + ".dwg").encode()),
                               derived_sha256=sha((key + ".dxf").encode())))
        sources.append(dict(source=name, file=master.name, source_sha256=sha(master.read_bytes()),
                            frames=frames))
    baseline = tmp_path / "locked.json"
    write(baseline, dict(schema=1, sources=sources))
    pin = sha(baseline.read_bytes())

    run = tmp_path / "trials"
    inventory = {}
    for sub in ("direct", "sheets"):
        (run / sub).mkdir(parents=True)
    for source in sources:
        name = source["source"]
        frames = copy.deepcopy(source["frames"])
        write(run / "approved" / (name + ".json"),
              dict(source=name, source_sha256=source["source_sha256"], frames=frames))
        for row in frames:
            key = row["key"]
            inventory[key] = {}
            for sub, ext in (("direct", ".dwg"), ("sheets", ".dxf")):
                (run / sub / (key + ext)).write_bytes((key + ext).encode())
            for pos, phase in enumerate(check.TRIALS):
                trial(run, phase, key=key, source=(key + (".dwg" if pos < 2 else ".dxf")).encode())
    write(run / "four-audit.json", inventory)
    return run, baseline, originals, pin


def verify_locked(case):
    run, baseline, originals, pin = case
    return check.main([run, "--baseline", baseline, "--baseline-sha256", pin, "--originals", originals])


@pytest.mark.parametrize("keep_files", [True, False])
def test_joint_omission_is_rejected_even_when_inventory_agrees(tmp_path, keep_files):
    case = locked_case(tmp_path)
    run, *_ = case
    manifest = run / "approved" / "F01.json"
    m = check.load(manifest)
    del m["frames"][0]
    write(manifest, m)
    inventory = check.load(run / "four-audit.json")
    del inventory[KEY]
    write(run / "four-audit.json", inventory)
    if not keep_files:
        for sub, suffix in (("direct", ".dwg"), ("sheets", ".dxf")):
            (run / sub / (KEY + suffix)).rename(tmp_path / ("removed" + suffix))
        for trial_name in check.TRIALS:
            (run / "outputs" / trial_name / KEY).rename(tmp_path / trial_name)
    assert verify_locked(case) == 2
    # A legacy self-consistent diagnostic cannot certify completeness.
    if not keep_files:
        assert check.verify(run)["scope_verified"] is False


def test_move_boundary_without_changing_inputs(tmp_path):
    case = locked_case(tmp_path)
    manifest = case[0] / "approved" / "F01.json"
    data = check.load(manifest)
    data["frames"][0]["bounds"] = [0, 0, 80, 40]
    write(manifest, data)
    assert check.verify(case[0])["scope_verified"] is False
    assert verify_locked(case) == 2


def test_pinned_scope_reordering_and_diagnostic_compatibility(tmp_path, capsys):
    case = locked_case(tmp_path, (3, 1))
    run, baseline, originals, pin = case
    path = run / "approved" / "F01.json"
    doc = check.load(path)
    doc["frames"].reverse()
    write(path, doc)
    inventory = check.load(run / "four-audit.json")
    write(run / "four-audit.json", dict(reversed(inventory.items())))
    assert verify_locked(case) == 0
    out = capsys.readouterr()
    assert str(tmp_path) not in out.out and pin not in out.out
    report = json.loads(out.out)
    assert report["scope_verified"] is True and report["counts"] == {"matched": 4}
    assert check.main([run]) == 0
    diag = capsys.readouterr()
    assert json.loads(diag.out)["scope_verified"] is False and "diagnostic" in diag.err.lower()
    assert check.main([run, "--require-baseline"]) == 2
    assert check.main([run, "--baseline", baseline, "--originals", originals]) == 2


@pytest.mark.parametrize("what", ["wrong_pin", "missing_file", "changed_master", "self_reference",
                                  "parent_inside_run", "missing_pin", "partial", "missing_register"])
def test_external_scope_is_not_optional_for_acceptance(tmp_path, what, capsys):
    case = locked_case(tmp_path, (1,))
    run, baseline, masters, pin = case
    if what == "wrong_pin":
        # Even harmless reserialization needs a new independent handoff digest.
        baseline.write_bytes(b" " + baseline.read_bytes())
    elif what == "missing_file":
        (masters / "master-1.dwg").unlink()
    elif what == "changed_master":
        (masters / "master-1.dwg").write_bytes(b"untrusted")
    elif what == "self_reference":
        baseline = baseline.rename(run / "locked.json")
    elif what == "parent_inside_run":
        masters = masters.rename(run / "masters")
    elif what == "missing_pin":
        pin = ""
    elif what == "partial":
        assert check.main([run, "--originals", masters]) == 2
        return
    else:
        baseline.unlink()
    assert verify_locked((run, baseline, masters, pin)) == 2
    captured = capsys.readouterr()
    assert not captured.out and str(tmp_path) not in captured.err and case[-1] not in captured.err


@pytest.mark.parametrize("mutation", [
    "extra_frame", "extra_source", "source_changed", "wrong_kind", "extra_dwg", "extra_dxf",
    "wrong_dwg", "wrong_dxf", "unlisted_output", "no_bounds", "extra_inventory",
])
def test_bidirectional_source_frame_and_file_checks(tmp_path, mutation):
    case = locked_case(tmp_path, (2,))
    run = case[0]
    path = run / "approved" / "F01.json"
    data = check.load(path)
    row = data["frames"][0]
    if mutation == "extra_frame":
        data["frames"].append(dict(row, key="F01-S009"))
    elif mutation == "extra_source":
        write(run / "approved" / "F02.json", dict(source="F02", frames=[]))
    elif mutation == "source_changed":
        data["source_sha256"] = sha(b"foreign")
    elif mutation == "wrong_kind":
        row["kind"] = "legend"
    elif mutation in ("extra_dwg", "extra_dxf"):
        folder, ext = ("direct", ".dwg") if mutation == "extra_dwg" else ("sheets", ".dxf")
        (run / folder / ("F01-S009" + ext)).write_bytes(b"extra")
    elif mutation in ("wrong_dwg", "wrong_dxf"):
        # Update both local receipts and the verified run's input, leaving
        # the independent, pre-run original inventory intact.
        dwg = mutation == "wrong_dwg"
        folder, ext = ("direct", ".dwg") if dwg else ("sheets", ".dxf")
        (run / folder / (KEY + ext)).write_bytes(b"changed")
        row["dwg_sha256" if dwg else "derived_sha256"] = sha(b"changed")
        for phase in (check.TRIALS[:2] if dwg else check.TRIALS[2:]):
            audit = run / "outputs" / phase / KEY / "audit.json"
            write(audit, dict(check.load(audit), sha=sha(b"changed")))
    elif mutation == "unlisted_output":
        (run / "outputs" / "directA" / "F01-S009").mkdir()
    elif mutation == "no_bounds":
        del row["bounds"]
    else:
        index = run / "four-audit.json"
        write(index, {**check.load(index), "F01-S009": {}})
    write(path, data)
    assert verify_locked(case) == 2


@pytest.mark.parametrize("what", ["duplicate_source", "duplicate_row", "wrong_parent",
                                  "zero_width", "nan", "boolean", "bad_schema", "duplicate_key",
                                  "absolute", "dotdot", "windows_path", "wrong_master_hash"])
def test_bad_external_register_rejected_even_if_pinned(tmp_path, what):
    run, baseline, masters, _ = locked_case(tmp_path, (1,))
    doc = check.load(baseline)
    parent = doc["sources"][0]
    row = parent["frames"][0]
    if what == "duplicate_source":
        doc["sources"].append(parent)
    elif what == "duplicate_row":
        parent["frames"].append(row)
    elif what == "wrong_parent":
        row["key"] = "F02-S001"
    elif what in ("zero_width", "nan", "boolean"):
        row["bounds"][0] = {"zero_width": 180, "nan": float("nan"), "boolean": True}[what]
    elif what == "bad_schema":
        doc["schema"] = True
    elif what == "absolute":
        parent["file"] = str(masters / parent["file"])
    elif what == "dotdot":
        parent["file"] = "../originals/master-1.dwg"
    elif what == "windows_path":
        parent["file"] = r"..\originals\master-1.dwg"
    elif what == "wrong_master_hash":
        parent["source_sha256"] = "0" * 64
    write(baseline, doc)
    if what == "duplicate_key":
        baseline.write_bytes(b'{"schema":0,' + baseline.read_bytes()[1:])
    assert verify_locked((run, baseline, masters, sha(baseline.read_bytes()))) == 2


def test_trusted_source_order_and_filename_do_not_select_the_sheet(tmp_path):
    run, baseline, masters, _ = locked_case(tmp_path, (2, 1))
    doc = check.load(baseline)
    doc["sources"].reverse()
    doc["sources"][-1]["frames"].reverse()
    write(baseline, doc)
    pin = sha(baseline.read_bytes())
    assert verify_locked((run, baseline, masters, pin)) == 0
    # Assign two rows to one another's valid boundary, keeping both sets unchanged.
    p = run / "approved" / "F01.json"
    data = check.load(p)
    a, b = data["frames"]
    a["bounds"], b["bounds"] = b["bounds"], a["bounds"]
    write(p, data)
    assert verify_locked((run, baseline, masters, pin)) == 2


def test_independent_pin_is_hex_and_legacy_failure_stays_visible(tmp_path, capsys):
    run, baseline, masters, pin = locked_case(tmp_path, (1,))
    assert verify_locked((run, baseline, masters, pin.upper())) == 0
    capsys.readouterr()
    (run / "outputs" / "r2" / KEY).rename(tmp_path / "retained")
    trial(run, "r2", failure=True, source=(KEY + ".dxf").encode())
    assert verify_locked((run, baseline, masters, pin)) == 1
    report = json.loads(capsys.readouterr().out)
    assert report["scope_verified"] is True and report["counts"] == {"failed": 1}


def test_strict_retry_after_empty_attempt_is_unambiguous(tmp_path):
    case = locked_case(tmp_path, (1,))
    run = case[0]
    attempt = run / "outputs" / "r1" / KEY
    attempt.rename(tmp_path / "saved-attempt")
    attempt.mkdir()
    trial(run, "r1_retry", source=(KEY + ".dxf").encode())
    assert verify_locked(case) == 0
    (attempt / "partial.pid").write_bytes(b"stale")
    assert verify_locked(case) == 2


@pytest.mark.parametrize("what", ["extra_master", "nested_master", "duplicate_master_bytes",
                                  "receipt_alias", "input_alias", "different_parent"])
def test_incomplete_or_linked_scope_is_not_independent(tmp_path, what):
    run, baseline, masters, pin = locked_case(tmp_path, (1, 1))
    if what == "extra_master":
        (masters / "extra.DWG").write_bytes(b"extra")
    elif what == "nested_master":
        (masters / "nested").mkdir()
        (masters / "nested" / "hidden.dwg").write_bytes(b"unaccounted")
    elif what == "duplicate_master_bytes":
        a, b = masters / "master-1.dwg", masters / "master-2.dwg"
        b.write_bytes(a.read_bytes())
        doc = check.load(baseline)
        doc["sources"][1]["source_sha256"] = sha(a.read_bytes())
        write(baseline, doc)
        pin = sha(baseline.read_bytes())
        path = run / "approved" / "F02.json"
        write(path, dict(check.load(path), source_sha256=sha(a.read_bytes())))
    elif what == "receipt_alias":
        (tmp_path / "linked.json").hardlink_to(baseline)
    elif what == "input_alias":
        (tmp_path / "linked.dwg").hardlink_to(run / "direct" / (KEY + ".dwg"))
    else:
        one, two = (run / "approved" / name for name in ("F01.json", "F02.json"))
        first, second = check.load(one), check.load(two)
        first["frames"], second["frames"] = second["frames"], first["frames"]
        write(one, first)
        write(two, second)
    assert verify_locked((run, baseline, masters, pin)) == 2


def test_partial_scope_never_falls_back_to_diagnostics(tmp_path, capsys):
    run, path, masters, pin = locked_case(tmp_path, (1,))
    for args in (["--baseline", path], ["--baseline-sha256", pin], ["--originals", masters],
                 ["--require-baseline"], ["--originals", masters, "--baseline-sha256", pin]):
        assert check.main([run, *args]) == 2
        assert not capsys.readouterr().out


@pytest.mark.parametrize("input_name", ["dwg", "dxf"])
def test_empty_split_is_not_a_valid_frozen_input(tmp_path, input_name):
    run, baseline, masters, _ = locked_case(tmp_path, (1,))
    folder, field = ("direct", "dwg_sha256") if input_name == "dwg" else ("sheets", "derived_sha256")
    (run / folder / (KEY + "." + input_name)).write_bytes(b"")
    doc = check.load(baseline)
    doc["sources"][0]["frames"][0][field] = sha(b"")
    write(baseline, doc)
    manifest = run / "approved" / "F01.json"
    data = check.load(manifest)
    data["frames"][0][field] = sha(b"")
    write(manifest, data)
    for phase in (check.TRIALS[:2] if input_name == "dwg" else check.TRIALS[2:]):
        audit = run / "outputs" / phase / KEY / "audit.json"
        write(audit, dict(check.load(audit), sha=sha(b"")))
    assert verify_locked((run, baseline, masters, sha(baseline.read_bytes()))) == 2


@pytest.mark.parametrize("field", ["rc", "id", "trial"])
def test_pinned_scope_does_not_excuse_inconsistent_trial(tmp_path, field):
    case = locked_case(tmp_path, (1,))
    audit = case[0] / "outputs" / "r2" / KEY / "audit.json"
    record = check.load(audit)
    record[field] = {"rc": False, "id": "F02-S004", "trial": "r1"}[field]
    write(audit, record)
    assert verify_locked(case) == 2


def test_standalone_cli_passes_arguments_and_never_silently_downgrades(tmp_path):
    import subprocess
    import sys
    from pathlib import Path

    run, baseline, originals, pin = locked_case(tmp_path, (1,))
    script = Path(check.__file__).resolve()

    def launch(*args):
        return subprocess.run(
            [sys.executable, "-I", "-B", "-X", "utf8", str(script), str(run), *map(str, args)],
            cwd=tmp_path, capture_output=True, encoding="utf-8", timeout=20,
        )

    diagnostic = launch()
    assert diagnostic.returncode == 0
    assert json.loads(diagnostic.stdout)["scope_verified"] is False
    assert "diagnostic" in diagnostic.stderr.lower()
    missing = launch("--require-baseline")
    assert missing.returncode == 2 and not missing.stdout
    strict = launch("--require-baseline", "--originals", originals,
                    "--baseline", baseline, "--baseline-sha256", pin)
    assert strict.returncode == 0
    assert json.loads(strict.stdout)["scope_verified"] is True
    for result in (diagnostic, missing, strict):
        assert str(tmp_path) not in result.stdout + result.stderr
        assert pin not in result.stdout + result.stderr
