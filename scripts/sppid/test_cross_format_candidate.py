"""Independent five-file comparisons. No converter or real drawing paths."""

import hashlib
import json
import subprocess
from functools import lru_cache
from pathlib import Path

import cross_format_audit as audit
import cross_format_candidate as candidate
import pytest
from cross_format_batch import FORMATS, SUFFIXES


def test_candidate_option_must_not_relabel_the_historical_archive(tmp_path, capsys):
    inventory = tmp_path / "private-project.json"
    inventory.write_text(json.dumps({"candidate": "a" * 40}), encoding="utf-8")
    args = [
        "--inventory",
        str(inventory),
        "--digest",
        hashlib.sha256(inventory.read_bytes()).hexdigest(),
        "--candidate",
        "b" * 40,
    ]
    assert audit.main(args) == 2
    reply = capsys.readouterr()
    assert not reply.out and "private-project" not in reply.err


def test_default_profile_cannot_accept_unknown_candidate(tmp_path, capsys):
    inventory = tmp_path / "another-private-project.json"
    inventory.write_text(json.dumps({"candidate": "b" * 40}), encoding="utf-8")
    assert (
        audit.main(
            [
                "--inventory",
                str(inventory),
                "--digest",
                hashlib.sha256(inventory.read_bytes()).hexdigest(),
            ]
        )
        == 2
    )
    reply = capsys.readouterr()
    assert not reply.out and "another-private-project" not in reply.err


def test_candidate_profile_has_no_historical_count_or_sheet_allowlist(tmp_path):
    from cross_format_candidate import compare_files

    by_format = {}
    for fmt in FORMATS:
        folder = tmp_path / fmt
        folder.mkdir()
        by_format[fmt] = {}
        for ext in SUFFIXES:
            path = folder / ("F03-S004" + ext)
            path.write_bytes(b"identical" if ext != ".pidplot.pdf" else b"PDF-" + fmt.encode())
            by_format[fmt][ext] = path
    report = compare_files(*(by_format[f] for f in FORMATS))
    assert report[".pidplot.pdf"] == {"first": 5, "sizes": [7, 7]}
    assert report["_Coverage.json"]["first"] is None
    assert sum(v["first"] is not None for v in report.values()) == 1
    by_format["dxf"][".pidplot.pdf"].write_bytes(b"PDF-dwg")
    assert all(row["first"] is None for row in compare_files(*by_format.values()).values())
    by_format["dxf"]["_Data.xml"].write_bytes(b"identical ")
    assert compare_files(*by_format.values())["_Data.xml"]["first"] == 9


def test_incomplete_comparison_fails(tmp_path):
    from cross_format_candidate import compare_files

    path = Path(tmp_path / "part")
    path.write_bytes(b"partial")
    with pytest.raises(ValueError):
        compare_files({".pid": path}, {".pid": path})


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def write(path, value):
    raw = value if isinstance(value, bytes) else json.dumps(value, sort_keys=True).encode()
    path.parent.mkdir(exist_ok=True, parents=True)
    path.write_bytes(raw)
    return digest(raw)


def pin(path, value):
    return {"path": str(path), "sha256": write(path, value)}


@lru_cache(maxsize=1)
def identity():
    def git(key):
        return subprocess.check_output(
            ["git", "--no-optional-locks", "rev-parse", key], cwd=candidate.ROOT, text=True
        ).strip()

    return git("HEAD"), git("HEAD^{tree}")


def fixture(tmp_path, *, profile="project", failure=(), sheets=("F03-S004",)):
    root = tmp_path / "private-project"
    commit, tree = identity()
    parent = digest(b"parent")
    prior = []
    freeze = {
        "commit": commit,
        "tree": tree,
        "plant": "TEST",
        "scope": "sample",
        "mode": profile,
        "source": str(root / "input"),
        "inputs": {},
        "frames": {},
        "program": pin(root / "pid_convert.exe", b"test only, never run"),
        "probe": pin(root / "pid193_probe.exe", b"synthetic independent probe"),
        "reader": pin(root / "read257b.exe", b"synthetic DWG reader"),
        "seed": pin(root / "seed.pid", b"test seed"),
        "fonts": {
            "root": str(root / "fonts"),
            "files": {"a.ttf": write(root / "fonts" / "a.ttf", b"font")},
        },
    }
    for i, stem in enumerate(sheets):
        frame = {
            "number": "PRIVATE-NUMBER-" + str(i),
            "title": "PRIVATE-TITLE",
            "revision": "R1",
            "bounds": [0, 0, 420, 297],
            "kind": "process",
            "frame_handles": [10 + i],
            "handles": [10 + i, 20 + i],
        }
        prior.append({"stem": stem, "sheet": frame})
        freeze["frames"][stem] = {"sheet": frame, "parent": parent, "previous": stem}
        for fmt in FORMATS:
            name = stem + "." + fmt
            freeze["inputs"][name] = write(root / "input" / fmt / name, name.encode())
    freeze["predecessors"] = pin(
        root / "old.json", {"sources": [{"source_sha256": parent, "sheets": prior}]}
    )
    env = {"PID_PLOT_FONTS": str(root / "fonts")}
    if profile != "unconfigured":
        syms = {"a.sym": write(root / "symbols" / "a.sym", b"one")}
        freeze["symbols"] = {"root": str(root / "symbols"), "files": syms}
        lock = freeze["lock"] = pin(root / "lock.json", {"paths": syms})
        env.update(OCS_PID_SYM_LOCK=lock["path"], OCS_PID_SYM_LOCK_SHA256=lock["sha256"])
    inventory = {
        "schema": candidate.SCHEMA,
        "candidate": commit,
        "freeze": pin(root / "freeze.json", freeze),
        "trials": {},
    }
    for n in (1, 2):
        for fmt in FORMATS:
            key = f"{n}-{fmt}"
            base = root / key
            out = base / "out"
            out.mkdir(parents=True)
            fail = [stem for stem in sheets if (key, stem) in failure or profile == "unconfigured"]
            cmd = [
                freeze["program"]["path"],
                str(root / "input" / fmt),
                "--plant",
                freeze["plant"],
                "--out",
                str(out),
                "--seed-pid",
                freeze["seed"]["path"],
                "--verify-plot",
                "--summary-json",
                str(base / "summary.json"),
            ]
            if profile != "unconfigured":
                cmd += ["--sym-dir", freeze["symbols"]["root"]]
            driver = {
                "cmd": cmd,
                "extra": env,
                "rc": int(bool(fail)),
                "log": write(base / "driver.log", b"log"),
                "round": n,
                "format": fmt,
                "candidate": commit,
                "mode": profile,
                "program_sha256": freeze["program"]["sha256"],
                "freeze_sha256": inventory["freeze"]["sha256"],
            }
            summary = {
                "errors": [stem + ": PRIVATE FAILURE" for stem in fail],
                "files_failed": len(fail),
                "sheets": [],
                "checks_by_sheet": {},
                "files_sha256": {},
            }
            for field in (
                "files_converted",
                "pid_files_written",
                "pdf_files_plotted",
                "total_items_written",
                "total_relations_written",
                "plots_checked",
                "strict_pairs_checked",
            ):
                summary[field] = len(sheets) - len(fail)
            for stem in sheets:
                state = "not_run" if stem in fail else "passed"
                summary["checks_by_sheet"][stem] = {"plot": state, "strict_vendor": state}
                if stem in fail:
                    continue
                row = {
                    "drawing_name": stem,
                    "doc_uid": "PRIVATE-ID-" + stem,
                    "plant": "TEST",
                    "title_block": {
                        "drawing_number": freeze["frames"][stem]["sheet"]["number"],
                        "revision": "R1",
                        "drawing_title": "PRIVATE-TITLE",
                    },
                    "skipped_items": [],
                    "total_items_written": 1,
                    "total_relations_written": 1,
                    "pid_verification": {
                        "b_level_pdf_bytes": 6,
                        "xml_rep_count": 1,
                        "a_level_normalized_entities": 1,
                        "b_level_cad_entities": 1,
                        "b_level_pdf_primitives": 1,
                        "b_level_pdf_on_page": 1,
                    },
                }
                summary["sheets"].append(row)
                for suffix in SUFFIXES:
                    name = stem + suffix
                    raw = {"_Coverage.json": row, ".pidplot.pdf": b"pdf001"}.get(
                        suffix, name.encode()
                    )
                    summary["files_sha256"][name] = write(out / name, raw)
            inventory["trials"][key] = {
                "root": str(base),
                "driver": write(base / "driver.json", driver),
                "summary": write(base / "summary.json", summary),
            }
    return inventory


def run_profile(tmp_path, inventory, *, commit=None, detail=None):
    path = tmp_path / "inventory.json"
    args = [
        "--inventory",
        str(path),
        "--digest",
        write(path, inventory),
        "--candidate",
        commit or inventory["candidate"],
    ]
    if detail is not None:
        args.extend(["--detail", str(detail)])
    return audit.main(args)


def change_record(entry, name, transform):
    path = Path(entry["root"]) / (name + ".json")
    data = json.loads(path.read_bytes())
    transform(data)
    entry[name] = write(path, data)


def change_freeze(inventory, transform):
    ref = inventory["freeze"]
    data = json.loads(Path(ref["path"]).read_bytes())
    transform(data)
    ref["sha256"] = write(Path(ref["path"]), data)


@pytest.fixture
def fake_decoders(monkeypatch):
    # Only synthetic raw files use stand-ins. Inventory, directory checks, hashes,
    # round pairing, Coverage and the CLI always run for real.
    import pid_candidate

    def read_back(trial, stem, paths, plant):
        assert plant == "TEST"
        assert json.loads(paths["_Coverage.json"].read_bytes()) == trial.sheets[stem]
        return {
            "links": 1,
            "geometry": [],
            "uda": [],
            "bound": set(),
            "representation_links": {},
            "business_edges": set(),
        }

    monkeypatch.setattr(audit, "read_back", read_back)
    monkeypatch.setattr(pid_candidate, "check_plot", lambda plot: None)


def output(capsys):
    msg = capsys.readouterr()
    assert "PRIVATE" not in msg.out + msg.err and "private-project" not in msg.out + msg.err
    return json.loads(msg.out)


@pytest.mark.parametrize("profile", ["project", "default"])
def test_new_version_can_report_zero_differences_without_approval(
    tmp_path, fake_decoders, capsys, profile
):
    inv = fixture(tmp_path, profile=profile)
    assert run_profile(tmp_path, inv) == 0
    report = output(capsys)
    assert report["candidate"] == inv["candidate"] and report["scope"] == "sample"
    assert report["approved"] is False and report["status"] == "OPEN"
    assert report["affected"] == [] and report["verdict"] == "IDENTICAL"
    assert report["mode"] == profile
    assert [row["identical_files"] for row in report["rounds"].values()] == [5, 5]


@pytest.mark.parametrize(
    "fault",
    [
        "wrong_candidate",
        "wrong_commit",
        "wrong_tree",
        "missing_trial",
        "duplicate_trial",
        "swapped_round",
        "bad_program",
        "wrong_mode",
        "wrong_lock",
        "wrong_seed",
        "wrong_driver_hash",
        "wrong_driver_candidate",
        "stale_receipt",
        "unexpected_flag",
        "wrong_source",
        "wrong_frame",
        "repeated_frame",
        "missing_inputs",
        "bad_probe",
        "missing_file",
        "same_size_swap",
        "wrong_plant",
        "extra_output",
        "skipped",
        "bad_check",
        "zero_links",
        "mixed_count",
        "extra_resource",
        "bad_lock_file",
        "empty_manifest",
        "unpaired",
        "wrong_population",
        "wrong_revision",
        "duplicate_document",
        "duplicate_label",
        "nonzero_rc",
        "fake_count",
        "boolean_round",
        "wrong_reader",
        "replaced_log",
        "duplicate_frame",
        "reversed_format",
    ],
)
def test_invalid_seals_rejected_before_decoding(tmp_path, capsys, monkeypatch, fault):
    inv = fixture(tmp_path, sheets=("F03-S004", "F03-S009"))
    monkeypatch.setattr(audit, "read_back", lambda *args: pytest.fail("unqualified files probed"))
    trials = inv["trials"]
    entry = trials["2-dxf"]
    base = Path(entry["root"])
    root = base.parent

    def driver(**values):
        change_record(entry, "driver", lambda v: v.update(values))

    def summary(**values):
        change_record(entry, "summary", lambda v: v.update(values))

    def row(**values):
        change_record(entry, "summary", lambda v: v["sheets"][0].update(values))

    commit = None
    if fault == "wrong_candidate":
        commit = "0" * 40
    elif fault == "wrong_commit":
        change_freeze(inv, lambda v: v.update(commit="b" * 40))
    elif fault == "wrong_tree":
        change_freeze(inv, lambda v: v.update(tree="1" * 40))
    elif fault == "missing_trial":
        trials.pop("2-dxf")
    elif fault == "duplicate_trial":
        trials["1-dxf"] = entry
    elif fault == "swapped_round":
        trials["1-dxf"], trials["2-dxf"] = entry, trials["1-dxf"]
    elif fault == "bad_program":
        driver(program_sha256="a" * 64)
    elif fault == "wrong_mode":
        driver(mode="default")
    elif fault == "wrong_lock":
        change_record(
            entry, "driver", lambda v: v["extra"].update(OCS_PID_SYM_LOCK_SHA256="b" * 64)
        )
    elif fault == "wrong_seed":
        change_record(entry, "driver", lambda v: v["cmd"].__setitem__(7, "other.pid"))
    elif fault == "wrong_driver_hash":
        entry["driver"] = "a" * 64
    elif fault == "wrong_driver_candidate":
        driver(candidate="c" * 40)
    elif fault == "stale_receipt":
        entry["summary"] = "0" * 64
    elif fault == "unexpected_flag":
        change_record(entry, "driver", lambda v: v["cmd"].extend(["--class-map", "other"]))
    elif fault == "wrong_source":
        write(root / "input" / "dwg" / "F03-S004.dwg", b"changed")
    elif fault == "wrong_frame":
        change_freeze(inv, lambda v: v["frames"]["F03-S004"]["sheet"].update(frame_handles=[42]))
    elif fault == "repeated_frame":
        change_freeze(inv, lambda v: v["frames"].update({"F03-S009": v["frames"]["F03-S004"]}))
    elif fault == "missing_inputs":
        (root / "input" / "dwg" / "F03-S004.dwg").unlink()
    elif fault == "bad_probe":
        write(root / "pid193_probe.exe", b"new probe")
    elif fault == "missing_file":
        (base / "out" / "F03-S004.pid").unlink()
    elif fault == "same_size_swap":
        write(base / "out" / "F03-S004.pidplot.pdf", b"pdf002")
    elif fault == "wrong_plant":
        row(plant="OTHER")
    elif fault == "extra_output":
        write(base / "out" / "other.pid", b"leftover")
    elif fault == "skipped":
        row(skipped_items=["opaque"])
    elif fault == "bad_check":
        change_record(
            entry, "summary", lambda v: v["checks_by_sheet"]["F03-S004"].update(plot="failed")
        )
    elif fault == "zero_links":
        row(pid_verification={"xml_rep_count": 0})
    elif fault == "mixed_count":
        summary(pdf_files_plotted=1)
    elif fault == "extra_resource":
        write(root / "fonts" / "other.ttf", b"other")
    elif fault == "bad_lock_file":
        write(root / "lock.json", {"paths": {"a.sym": "a" * 64}})
    elif fault == "empty_manifest":
        change_freeze(inv, lambda v: v.update(inputs={}))
    elif fault == "unpaired":
        change_freeze(inv, lambda v: v["inputs"].pop("F03-S004.dwg"))
    elif fault == "wrong_population":
        change_freeze(inv, lambda v: v.update(scope="sq2"))
    elif fault == "wrong_revision":
        change_record(
            entry, "summary", lambda v: v["sheets"][0]["title_block"].update(revision="R2")
        )
    elif fault == "duplicate_document":
        row(doc_uid="PRIVATE-ID-F03-S009")
    elif fault == "duplicate_label":
        row(drawing_name="F03-S009")
    elif fault == "nonzero_rc":
        driver(rc=1)
    elif fault == "fake_count":
        summary(files_failed=False)
    elif fault == "boolean_round":
        change_record(trials["1-dwg"], "driver", lambda v: v.update(round=True))
    elif fault == "wrong_reader":
        write(root / "read257b.exe", b"other reader")
    elif fault == "replaced_log":
        write(base / "driver.log", b"other")
    elif fault == "duplicate_frame":

        def duplicate(freeze):
            ref = freeze["predecessors"]
            data = json.loads(Path(ref["path"]).read_bytes())
            rows = data["sources"][0]["sheets"]
            rows.append(dict(rows[0], stem="F03-S042"))
            ref["sha256"] = write(Path(ref["path"]), data)

        change_freeze(inv, duplicate)
    elif fault == "reversed_format":
        driver(format="dwg")
    else:
        pytest.fail("missing control")
    assert run_profile(tmp_path, inv, commit=commit) == 2
    msg = capsys.readouterr()
    assert not msg.out and "private-project" not in msg.err


def test_accepted_subset_does_not_cover_rejected_sheets(tmp_path, fake_decoders, capsys):
    inv = fixture(tmp_path, sheets=("F03-S004", "F03-S009"), failure=[("1-dxf", "F03-S009")])
    assert run_profile(tmp_path, inv) == 1
    report = output(capsys)
    assert report["verdict"] == "INCOMPLETE"
    assert report["rounds"]["1"]["unpaired"] == ["F03-S009"]
    assert report["repeat"]["dxf"]["unpaired"] == ["F03-S009"]
    assert report["rounds"]["1"]["identical_files"] == 5
    assert report["rounds"]["2"]["identical_files"] == 10


def test_empty_unconfigured_group_never_counts_as_conversion(tmp_path, capsys):
    inv = fixture(tmp_path, profile="unconfigured")
    assert run_profile(tmp_path, inv) == 1
    report = output(capsys)
    assert report["verdict"] == "INCOMPLETE"
    assert all(row["complete"] == 0 and row["files"] == 0 for row in report["trials"].values())
    write(Path(inv["trials"]["1-dwg"]["root"]) / "out" / "F03-S004.pid", b"residue")
    assert run_profile(tmp_path, inv) == 2


def replace_file(entry, suffix, raw):
    name = "F03-S004" + suffix
    new = write(Path(entry["root"]) / "out" / name, raw)
    change_record(entry, "summary", lambda v: v["files_sha256"].update({name: new}))


def test_actual_equal_length_pair_is_still_a_difference(
    tmp_path, fake_decoders, capsys, monkeypatch
):
    inv = fixture(tmp_path)
    for key in ("1-dxf", "2-dxf"):
        replace_file(inv["trials"][key], ".pidplot.pdf", b"pdf002")
    monkeypatch.setattr(audit, "_gray", lambda *a: {"px": [1, 1], "changed": 0})
    monkeypatch.setattr(
        audit.prior, "pdf_delta", lambda *a: {"px": [1, 1], "changed": 0, "objects": []}
    )
    assert run_profile(tmp_path, inv) == 1
    report = output(capsys)
    assert report["verdict"] == "DIFFERENT"
    assert report["affected"] == ["F03-S004"]
    for group in report["rounds"].values():
        assert group["by_type"][".pidplot.pdf"] == ["F03-S004"]
        assert group["identical_files"] == 4 and group["identical_sheets"] == 0
        sheet = group["sheets"]["F03-S004"]
        assert sheet["equal_size_pdf_change"] is True
        assert sheet["first"][".pidplot.pdf"] == 5 and sheet["first"]["_Coverage.json"] is None
        assert "pdf" in sheet["unresolved"]


def test_opaque_xml_difference_is_located_and_kept_open(tmp_path, fake_decoders, capsys):
    inv = fixture(tmp_path)
    for key in ("1-dxf", "2-dxf"):
        replace_file(inv["trials"][key], "_Data.xml", b"F03-S004_Data.xml ")
    assert run_profile(tmp_path, inv) == 1
    report = output(capsys)
    sheet = report["rounds"]["1"]["sheets"]["F03-S004"]
    assert sheet["first"]["_Data.xml"] == len("F03-S004_Data.xml")
    assert "xml" in sheet["unresolved"]


def test_same_format_drift_is_not_cross_format_difference(tmp_path, fake_decoders, capsys):
    inv = fixture(tmp_path)
    for key in ("2-dwg", "2-dxf"):
        replace_file(inv["trials"][key], "_Meta.xml", b"second")
    assert run_profile(tmp_path, inv) == 1
    report = output(capsys)
    assert report["verdict"] == "UNSTABLE" and report["affected"] == []
    assert all(group["changed"] == ["F03-S004_Meta.xml"] for group in report["repeat"].values())


def test_swap_of_expected_freeze_is_invalid_even_with_same_commit(tmp_path, monkeypatch, capsys):
    inv = fixture(tmp_path)
    change_freeze(inv, lambda f: f.update(scope="sample", extra_revision="untrusted"))
    monkeypatch.setattr(
        audit, "read_back", lambda *args: pytest.fail("wrong freeze reached a probe")
    )
    assert run_profile(tmp_path, inv) == 2
    assert not capsys.readouterr().out


def test_tree_id_cannot_be_used_as_a_commit():
    _, tree = identity()
    with pytest.raises(ValueError):
        candidate._git_tree(tree)


def test_byte_offset_of_repeat_drift_is_not_lost(tmp_path, fake_decoders, capsys):
    inv = fixture(tmp_path)
    for key in ("2-dwg", "2-dxf"):
        replace_file(inv["trials"][key], "_Meta.xml", b"F03-S004_Meta.xml ")
    assert run_profile(tmp_path, inv) == 1
    report = output(capsys)
    for fmt in FORMATS:
        assert report["repeat"][fmt]["first"] == {"F03-S004_Meta.xml": len("F03-S004_Meta.xml")}


def test_summary_receipt_does_not_excuse_swapped_coverage(
    tmp_path, fake_decoders, capsys, monkeypatch
):
    inv = fixture(tmp_path)
    entry = inv["trials"]["1-dwg"]

    def alter(row):
        row["sheets"][0]["total_items_written"] = 2
        row["total_items_written"] = 2

    change_record(entry, "summary", alter)
    monkeypatch.setattr(audit, "read_back", lambda *args: pytest.fail("unverified report"))
    assert run_profile(tmp_path, inv) == 2
    assert not capsys.readouterr().out


def test_unknown_stream_is_not_published_as_a_private_name():
    report = audit.pid_observations(
        {
            "first": 10,
            "unmapped": 2,
            "streams": [{"path": ["PRIVATE-STREAM"], "first": 2, "bytes": 1}],
        }
    )
    assert report["other_streams"] == 1 and report["unmapped"] == 2
    assert "PRIVATE" not in json.dumps(report)


def test_new_x_field_is_recorded_but_not_called_an_explained_legacy_y():
    rec = {
        "offset": 20,
        "oid": 812345123,
        "unknown_bytes": 0,
        "bound": True,
        "fields": [{"name": "vertex[2].x", "abs": 0.5, "left": 1.0, "right": 1.5}],
    }
    d = {
        "first": 52,
        "unmapped": 0,
        "streams": [
            {"path": ["Sheet6"], "first": 44, "bytes": 1, "unknown_bytes": 0, "records": [rec]}
        ],
    }
    summary = audit.pid_observations(d)
    assert summary["field"] == "vertex[2].x" and summary["first_sheet6"] == 44
    assert "812345123" not in json.dumps(summary)
    with pytest.raises(ValueError):
        audit.validate_pid(d)


@pytest.mark.parametrize(
    "key",
    [
        "a_level_normalized_entities",
        "b_level_cad_entities",
        "b_level_pdf_primitives",
        "b_level_pdf_on_page",
    ],
)
def test_zero_plot_evidence_rejected_with_fresh_receipt(tmp_path, key, capsys, fake_decoders):
    inv = fixture(tmp_path)
    entry = inv["trials"]["1-dwg"]

    def alter(summary):
        row = summary["sheets"][0]
        row["pid_verification"][key] = 0
        name = "F03-S004_Coverage.json"
        summary["files_sha256"][name] = write(Path(entry["root"]) / "out" / name, row)

    change_record(entry, "summary", alter)
    assert run_profile(tmp_path, inv) == 2
    assert not capsys.readouterr().out


def test_reader_disguised_as_converter_rejected_before_decoding(tmp_path, monkeypatch, capsys):
    inv = fixture(tmp_path)

    def replace(freeze):
        ref = freeze["probe"]
        ref["sha256"] = write(Path(ref["path"]), Path(freeze["program"]["path"]).read_bytes())

    change_freeze(inv, replace)
    for entry in inv["trials"].values():
        change_record(entry, "driver", lambda v: v.update(freeze_sha256=inv["freeze"]["sha256"]))
    monkeypatch.setattr(audit, "read_back", lambda *args: pytest.fail("converter invoked"))
    assert run_profile(tmp_path, inv) == 2
    assert not capsys.readouterr().out


def test_candidate_input_must_be_explicit(tmp_path, capsys):
    inv = fixture(tmp_path)
    path = tmp_path / "input.json"
    assert audit.main(["--inventory", str(path), "--digest", write(path, inv)]) == 2
    assert not capsys.readouterr().out


def test_candidate_change_after_decoding_invalidates_the_verdict(
    tmp_path, fake_decoders, capsys, monkeypatch
):
    inv = fixture(tmp_path)
    original = audit.compare_candidate

    def tamper(obj):
        answer = original(obj)
        write(Path(inv["trials"]["1-dwg"]["root"]) / "out" / "F03-S004.pidplot.pdf", b"pdf002")
        return answer

    monkeypatch.setattr(audit, "compare_candidate", tamper)
    assert run_profile(tmp_path, inv, detail=tmp_path / "detail.json") == 2
    assert not capsys.readouterr().out and not (tmp_path / "detail.json").exists()


def test_unknown_layout_is_unresolved_not_a_silent_pass(
    tmp_path, fake_decoders, capsys, monkeypatch
):
    inv = fixture(tmp_path)
    for key in ("1-dxf", "2-dxf"):
        replace_file(inv["trials"][key], ".pid", b"opaque")
    monkeypatch.setattr(
        audit,
        "probe",
        lambda *args: {
            "first": 0,
            "streams": [{"path": ["Sheet6"], "missing": "left"}],
            "unmapped": 1,
        },
    )
    assert run_profile(tmp_path, inv) == 1
    result = output(capsys)
    assert result["unresolved"] == ["F03-S004"]
    assert result["rounds"]["1"]["sheets"]["F03-S004"]["unresolved"] == ["pid"]


def test_candidate_nonzero_pixels_keep_the_independent_raw_verdict(
    tmp_path, fake_decoders, capsys, monkeypatch
):
    inv = fixture(tmp_path)
    for key in ("1-dxf", "2-dxf"):
        replace_file(inv["trials"][key], ".pidplot.pdf", b"pdf002")
    monkeypatch.setattr(audit, "_gray", lambda *args: {"px": [1, 1], "changed": 1})
    monkeypatch.setattr(
        audit.prior, "pdf_delta", lambda *a: {"px": [1, 1], "changed": 1, "objects": []}
    )
    assert run_profile(tmp_path, inv) == 1
    result = output(capsys)
    assert result["unresolved"] == ["F03-S004"]
    row = result["rounds"]["1"]["sheets"]["F03-S004"]
    assert row["rgb"]["changed"] == row["gray"]["changed"] == 1
    assert row["first"][".pidplot.pdf"] == 5 and row["unresolved"] == ["pdf"]


def test_reversed_business_edge_and_swapped_link_are_distinct_from_xml_bytes(
    tmp_path, fake_decoders, capsys, monkeypatch
):
    inv = fixture(tmp_path)
    for key in ("1-dxf", "2-dxf"):
        replace_file(inv["trials"][key], "_Data.xml", b"other")
    before = audit.read_back

    def alternative(trial, stem, paths, plant):
        result = before(trial, stem, paths, plant)
        ends = ["PRIVATE_A", "PRIVATE_B"]
        if trial.root.name.endswith("dxf"):
            ends.reverse()
        result["business_edges"] = {("Flow", *ends)}
        result["representation_links"] = {"R": ends}
        return result

    monkeypatch.setattr(audit, "read_back", alternative)
    assert run_profile(tmp_path, inv) == 1
    r = output(capsys)["rounds"]["1"]["sheets"]["F03-S004"]
    assert r["business_edges"] == [1, 1] and not r["same_business_edges"]
    assert not r["same_bindings"] and set(r["unresolved"]) == {"binding", "business_edges", "xml"}


def test_public_report_never_contains_paths_or_raw_material(tmp_path, fake_decoders, capsys):
    inv = fixture(tmp_path)
    detail = tmp_path / "detail.json"
    assert run_profile(tmp_path, inv, detail=detail) == 0
    report = output(capsys)
    assert json.loads(detail.read_bytes())["index"] == report
    assert str(tmp_path) not in json.dumps(report)
    assert inv["freeze"]["sha256"] not in json.dumps(report)
    prior = detail.read_bytes()
    assert run_profile(tmp_path, inv, detail=detail) == 2
    assert detail.read_bytes() == prior


def test_refuse_private_output_in_other_worktree(tmp_path, fake_decoders, capsys):
    inv = fixture(tmp_path)
    (tmp_path / ".git").write_bytes(b"synthetic checkout")
    assert run_profile(tmp_path, inv, detail=tmp_path / "detail.json") == 2
    assert not (tmp_path / "detail.json").exists()
    assert not capsys.readouterr().out


def test_repeated_source_under_two_formats_fails_even_with_resealed_driver(
    tmp_path, monkeypatch, capsys
):
    inv = fixture(tmp_path)

    def wrong(freeze):
        folder = Path(freeze["source"])
        freeze["inputs"]["F03-S004.dxf"] = write(
            folder / "dxf" / "F03-S004.dxf", (folder / "dwg" / "F03-S004.dwg").read_bytes()
        )

    change_freeze(inv, wrong)
    for entry in inv["trials"].values():
        change_record(entry, "driver", lambda v: v.update(freeze_sha256=inv["freeze"]["sha256"]))
    monkeypatch.setattr(audit, "read_back", lambda *args: pytest.fail("wrong input reached probe"))
    assert run_profile(tmp_path, inv) == 2
    assert not capsys.readouterr().out


def reseal_frames(inv, transform):
    """Change the two frame records and update all synthetic references together."""

    def edit(freeze):
        ref = freeze["predecessors"]
        path = Path(ref["path"])
        previous = json.loads(path.read_bytes())
        rows = previous["sources"][0]["sheets"]
        for row in rows:
            transform(freeze["frames"][row["stem"]]["sheet"], row["sheet"])
        ref["sha256"] = write(path, previous)

    change_freeze(inv, edit)
    for entry in inv["trials"].values():
        change_record(entry, "driver", lambda d: d.update(freeze_sha256=inv["freeze"]["sha256"]))


@pytest.mark.parametrize(
    "fault",
    [
        "prior_boolean_bound",
        "prior_float_handle",
        "prior_boolean_handle",
        "missing_prior_revision",
        "missing_prior_title",
        "missing_current_revision",
        "boolean_kind",
        "empty_number",
        "negative_handle",
        "oversized_handle",
        "zero_outline",
        "repeated_outline",
    ],
)
def test_resealed_frame_identity_fails_before_any_trial(tmp_path, monkeypatch, fault):
    inv = fixture(tmp_path, sheets=("F03-S004", "F03-S009"))

    def mutate(current, prior):
        if fault == "prior_boolean_bound":
            prior["bounds"][0] = False
        elif fault == "prior_float_handle":
            prior["frame_handles"][0] = float(prior["frame_handles"][0])
        elif fault == "prior_boolean_handle":
            current["handles"][1] = 1
            prior["handles"][1] = True
        elif fault == "missing_prior_revision":
            current["revision"] = None
            prior.pop("revision")
        elif fault == "missing_prior_title":
            current["title"] = None
            prior.pop("title")
        elif fault == "missing_current_revision":
            current.pop("revision")
            prior["revision"] = None
        else:
            for sheet in (current, prior):
                if fault == "boolean_kind":
                    sheet["kind"] = False
                elif fault == "empty_number":
                    sheet["number"] = "  "
                elif fault == "negative_handle":
                    sheet["handles"][1] = -1
                elif fault == "oversized_handle":
                    sheet["handles"][1] = 2**64
                elif fault == "zero_outline":
                    sheet["frame_handles"] = [0]
                elif fault == "repeated_outline":
                    sheet["frame_handles"] = [10, 11] if sheet["handles"][0] == 10 else [11, 10]
                    sheet["handles"] = [10, 11, sheet["handles"][1]]
                else:
                    pytest.fail("unknown frame control")

    reseal_frames(inv, mutate)
    monkeypatch.setattr(
        candidate.Candidate, "_trial", lambda *args: pytest.fail("invalid frame reached trials")
    )
    path = tmp_path / "inventory.json"
    with pytest.raises(ValueError):
        candidate.Candidate(path, write(path, inv), inv["candidate"])


def test_nullable_frame_revision_and_numeric_bounds(tmp_path):
    inv = fixture(tmp_path)

    def mutate(current, prior):
        current["revision"] = prior["revision"] = None
        prior["bounds"][0] = 0.0

    reseal_frames(inv, mutate)
    freeze = json.loads(Path(inv["freeze"]["path"]).read_bytes())
    assert candidate._frame_index(freeze, ["F03-S004"])["F03-S004"][0] == "F03-S004"


@pytest.mark.parametrize("strict", ["not_run", "failed", "passed"])
@pytest.mark.parametrize("plot", ["not_run", "failed", "passed"])
def test_rejected_trial_preserves_possible_check_order(tmp_path, capsys, strict, plot):
    stem = "F03-S004"
    inv = fixture(tmp_path, profile="unconfigured")

    def change(summary):
        summary["checks_by_sheet"][stem].update(strict_vendor=strict, plot=plot)
        summary["strict_pairs_checked"] = int(strict != "not_run")
        summary["plots_checked"] = int(plot != "not_run")

    change_record(inv["trials"]["2-dxf"], "summary", change)
    rc = run_profile(tmp_path, inv)
    if strict != "passed" and plot != "not_run":
        assert rc == 2
        msg = capsys.readouterr()
        assert not msg.out and "PRIVATE" not in msg.err
    else:
        assert rc == 1
        report = output(capsys)
        assert report["verdict"] == "INCOMPLETE" and report["approved"] is False


@pytest.mark.parametrize(
    "fault",
    [
        "orphan",
        "layout",
        "shared",
        "crossing",
        "suspect_text",
        "duplicate",
        "overlapping",
        "missing_observation",
    ],
)
def test_resealed_ownership_cannot_disagree(tmp_path, fault):
    inv = fixture(tmp_path)

    def mutate(current, prior):
        if fault == "orphan":
            for sheet in (current, prior):
                sheet["frame_handles"] = [77]
        elif fault == "missing_observation":
            current["crossing"] = []
        elif fault == "layout":
            current["layout"], prior["layout"] = "one", "two"
        elif fault in ("duplicate", "overlapping"):
            current[fault], prior[fault] = False, 0
        else:
            current[fault], prior[fault] = [20], [10]

    reseal_frames(inv, mutate)
    freeze = json.loads(Path(inv["freeze"]["path"]).read_bytes())
    with pytest.raises(ValueError):
        candidate._frame_index(freeze, [*freeze["frames"]])


def test_same_outline_in_distinct_parents_is_valid(tmp_path):
    inv = fixture(tmp_path, sheets=("F03-S004", "F04-S009"))

    def mutate(freeze):
        ref = freeze["predecessors"]
        old = json.loads(Path(ref["path"]).read_bytes())
        source = old["sources"][0]
        second = source["sheets"].pop()
        alias = second["stem"]
        fr = freeze["frames"][alias]
        fr["parent"] = digest(b"second")
        for sheet in (fr["sheet"], second["sheet"]):
            sheet.update(frame_handles=[10], handles=[10, 20])
        old["sources"].append({"source_sha256": fr["parent"], "sheets": [second]})
        ref["sha256"] = write(Path(ref["path"]), old)

    change_freeze(inv, mutate)
    freeze = json.loads(Path(inv["freeze"]["path"]).read_bytes())
    assert len(candidate._frame_index(freeze, [*freeze["frames"]])) == 2


def test_title_review_is_separate_from_raw_identity(tmp_path, capsys, fake_decoders):
    inv = fixture(tmp_path)

    def mutate(current, prior):
        current["title"] = prior["title"] = "PRIVATE-SPLIT-TITLE"

    reseal_frames(inv, mutate)
    assert run_profile(tmp_path, inv) == 0
    report = output(capsys)
    assert report["verdict"] == "IDENTICAL" and not report["approved"]
    assert all(t["frame_title_differences"] == ["F03-S004"] for t in report["trials"].values())
    assert report["affected"] == []


def test_repeated_rejection_with_different_checks_is_visible(tmp_path, capsys):
    inv = fixture(tmp_path, profile="unconfigured")

    def update(summary):
        summary["checks_by_sheet"]["F03-S004"]["strict_vendor"] = "failed"
        summary["strict_pairs_checked"] = 1

    change_record(inv["trials"]["2-dwg"], "summary", update)
    assert run_profile(tmp_path, inv) == 1
    report = output(capsys)
    assert report["verdict"] == "INCOMPLETE"
    assert report["repeat"]["dwg"]["changed"] == []
    assert report["repeat"]["dwg"]["rejection_checks_changed"] == ["F03-S004"]
    assert report["repeat"]["dxf"]["rejection_checks_changed"] == []


@pytest.mark.parametrize(
    ("key", "value"),
    [
        ("crossing", [True]),
        ("shared", [0]),
        ("suspect_text", [11, 11]),
        ("layout", None),
        ("duplicate", 0),
        ("overlapping", "false"),
    ],
)
def test_matching_malformed_observations_are_not_evidence(tmp_path, key, value):
    inv = fixture(tmp_path)

    def mutate(current, prior):
        current[key] = prior[key] = value

    reseal_frames(inv, mutate)
    freeze = json.loads(Path(inv["freeze"]["path"]).read_bytes())
    with pytest.raises(ValueError):
        candidate._frame_index(freeze, [*freeze["frames"]])


def test_matching_full_observations_are_preserved(tmp_path, capsys, fake_decoders):
    inv = fixture(tmp_path)

    def mutate(current, prior):
        for sheet in (current, prior):
            sheet.update(
                layout="Model",
                crossing=[20],
                shared=[],
                suspect_text=[20],
                duplicate=False,
                overlapping=False,
            )

    reseal_frames(inv, mutate)
    assert run_profile(tmp_path, inv) == 0
    report = output(capsys)
    assert all(t["frame_title_differences"] == [] for t in report["trials"].values())
    assert report["approved"] is False


def test_unexpected_private_rejection_data_never_reaches_output(tmp_path, capsys):
    inv = fixture(tmp_path, profile="unconfigured")
    change_record(
        inv["trials"]["1-dxf"],
        "summary",
        lambda v: v["checks_by_sheet"]["F03-S004"].update(reason="PRIVATE-REASON"),
    )
    assert run_profile(tmp_path, inv) == 2
    msg = capsys.readouterr()
    assert not msg.out and "PRIVATE" not in msg.err
