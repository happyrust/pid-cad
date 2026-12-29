"""CLI-level isolation checks for #282. Only synthetic input and detached output."""

import hashlib
import json

import pytest
import recheck282 as audit


def stamp(value):
    return hashlib.sha256(value.encode()).hexdigest()


def place(path, content):
    path.write_text(json.dumps(content), encoding="utf-8")
    return audit.qa.sha(path)


def sealed(stock, path):
    pins = {}
    for role, obj in stock.items():
        pins[role] = place(path / (role + ".json"), obj)
    digest = place(path / "pins.json", pins)
    args = ["--pins", path / "pins.json", "--pins-sha", digest, "--out", path / "result.json"]
    for role in stock:
        args += ["--" + role, path / (role + ".json")]
    return list(map(str, args))


def drawing(label):
    return {k: stamp(label + k) for k in ("parent", "dwg", "dxf")}


def frames(historical=False):
    rows = {}
    for family, count in enumerate((1, 31 if historical else 23, 11, 61), 1):
        for number in range(1, count + 1):
            key = f"F{family:02}" + (f"-S{number:03}" if family > 1 else "")
            kind = "legend" if family == 2 and number <= 4 else "process"
            if family == 3 and number == 1:
                kind = "flow"
            prefix = "old" if historical and family == 2 else "same"
            rows[key] = {
                **drawing(prefix + key),
                "parent": stamp(prefix + str(family)),
                "kind": kind,
                "n": 1,
            }
    return rows


@pytest.fixture
def intake(tmp_path):
    batch = tmp_path / "batch"
    batch.mkdir()
    (batch / "first.dwg").write_bytes(b"AC1032new")
    stock = {
        "roster": frames(),
        "prior": {
            "pilot": {"dwg": stamp("first"), "dxf": stamp("other")},
            "sheets": frames(historical=True),
            "reserved": sorted(frames(historical=True)),
            "denied": [stamp("restricted")],
            "approved": False,
            "blind_verified": False,
        },
        "extra": [stamp("known")],
    }
    return stock, batch


def screen_args(intake):
    stock, batch = intake
    return ["--intake", str(batch), *sealed(stock, batch.parent)]


def reject(args, out):
    assert audit.main(args) == 2
    assert not out.exists()


@pytest.mark.parametrize("seen", [False, True])
def test_intake_never_certifies_even_without_overlap(tmp_path, intake, seen):
    stock, batch = intake
    if seen:
        stock["roster"]["F01"]["parent"] = audit.qa.sha(batch / "first.dwg")
    args = screen_args(intake)
    assert audit.main(args) == 1
    out = tmp_path / "result.json"
    original = out.read_bytes()
    result = audit.qa.load(out)
    assert result["approved"] is result["blind_verified"] is False
    assert result["overlap"] == (["first.dwg"] if seen else [])
    assert audit.main(args) == 2
    assert out.read_bytes() == original


@pytest.mark.parametrize("role", ["source", "rules", "receipts"])
def test_reject_proof_inputs_in_intake(tmp_path, intake, role):
    args = screen_args(intake) + ["--" + role, str(tmp_path / "unused")]
    reject(args, tmp_path / "result.json")


@pytest.mark.parametrize("problem", ["empty_pilot", "empty_denied", "wrong_extra", "partial_pilot"])
def test_reject_incomplete_exposure_sources(tmp_path, intake, problem):
    stock, _ = intake
    if problem == "empty_pilot":
        stock["prior"]["pilot"] = {}
    elif problem == "partial_pilot":
        del stock["prior"]["pilot"]["dxf"]
    elif problem == "empty_denied":
        stock["prior"]["denied"] = []
    else:
        stock["extra"] = {stamp("misleading"): False}
    reject(screen_args(intake), tmp_path / "result.json")


@pytest.mark.parametrize("problem", ["wrong_pin", "changed_roster", "nested_output", "mixed", "hardlink"])
def test_reject_invalid_boundaries(tmp_path, intake, problem):
    _, batch = intake
    args = screen_args(intake)
    out = tmp_path / "result.json"
    if problem == "wrong_pin":
        args[args.index("--pins-sha") + 1] = "1" * 64
    elif problem == "changed_roster":
        place(tmp_path / "roster.json", {"other": drawing("other")})
    elif problem == "nested_output":
        out = batch / "nested.json"
        args[args.index("--out") + 1] = str(out)
    elif problem == "mixed":
        (batch / "extra").mkdir()
        (batch / "extra" / "answers.xml").write_bytes(b"unreadable")
    else:
        (tmp_path / "alias").hardlink_to(batch / "first.dwg")
    reject(args, out)


def test_reject_post_screen_pin_drift(tmp_path, intake, monkeypatch):
    args = screen_args(intake)
    real_screen = audit.screen

    def changing_batch(folder, known):
        result = real_screen(folder, known)
        place(tmp_path / "extra.json", [stamp("drift")])
        return result

    monkeypatch.setattr(audit, "screen", changing_batch)
    reject(args, tmp_path / "result.json")


@pytest.mark.parametrize("bad", ["lost_old", "lost_current", "aliased", "claimed_blind", "wrong_parent"])
def test_reject_partial_or_aliased_roster(tmp_path, intake, bad):
    stock, _ = intake
    if bad == "lost_old":
        stock["prior"]["sheets"].pop("F02-S030")
    elif bad == "lost_current":
        stock["roster"].pop("F02-S023")
    elif bad == "claimed_blind":
        stock["prior"]["blind_verified"] = True
    elif bad == "wrong_parent":
        stock["roster"]["F02-S006"]["parent"] = stamp("unrelated")
    else:
        stock["roster"]["F02-S006"]["dwg"] = stock["roster"]["F01"]["dwg"]
    reject(screen_args(intake), tmp_path / "result.json")


@pytest.mark.parametrize("fault", ["missing", "duplicate", "wrong_key"])
def test_intake_reserved_frames_must_match_history(tmp_path, intake, fault):
    prior = intake[0]["prior"]
    if fault == "missing":
        prior.pop("reserved")
    elif fault == "duplicate":
        prior["reserved"].append("F01")
    else:
        prior["reserved"][-1] = "F99"
    reject(screen_args(intake), tmp_path / "result.json")


def proof_args(path, invalid=None):
    stock = frames()
    labels = {k: {"input": r["dxf"], "kind": r["kind"], "n": 1, "labels": []} for k, r in stock.items()}
    files = {suffix: stamp("synthetic") for suffix in audit.qa.SUFFIXES}
    receipts = {
        k: {"input": r["dwg"], "rc": 0, "files": {k + suffix: h for suffix, h in files.items()}}
        for k, r in stock.items()
        if r["kind"] != "legend"
    }
    sheets = {k: {"family": k[:3], "kind": r["kind"]} for k, r in stock.items()}
    rules = {"approved": False, "sheets": sheets, "rules": []}
    folder = path / "proof"
    folder.mkdir()
    for name in receipts:
        (folder / name / "out").mkdir(parents=True)
    if invalid == "rc":
        receipts["F01"]["rc"] = False
    elif invalid == "rules":
        rules["approved"] = 0
    elif invalid == "family":
        rules["sheets"]["F04-S061"]["family"] = "F03"
    elif invalid == "legend":
        rules["sheets"]["F04-S061"]["kind"] = "legend"
    elif invalid == "wrong_input":
        receipts["F01"]["input"] = stock["F01"]["dxf"]
    elif invalid == "missing":
        del receipts["F01"]
    elif invalid == "extra_folder":
        (folder / "other").mkdir()
    docs = {"roster": stock, "source": labels, "rules": rules, "receipts": receipts}
    rules["inputs"] = [
        stamp("conventions"),
        stamp(json.dumps(labels)),
        stamp(json.dumps(stock)),
    ]
    if invalid == "source_pin":
        rules["inputs"][1] = stamp("different set of annotations")
    if invalid == "roster_pin":
        rules["inputs"][2] = stamp("earlier edition")
    args = ["--proof", str(folder), *sealed(docs, path)]
    if invalid in {"extra", "prior"}:
        args += ["--" + invalid, str(path / "wrong-mode")]
    return args


@pytest.mark.parametrize(
    "bad",
    [
        "extra",
        "prior",
        "wrong_input",
        "missing",
        "extra_folder",
        "rules",
        "rc",
        "family",
        "legend",
        "source_pin",
        "roster_pin",
    ],
)
def test_reject_invalid_proof_before_reading_artifacts(tmp_path, bad, monkeypatch):
    def no_read(*args):
        pytest.fail("invalid scope must be rejected before any artifact is read")

    monkeypatch.setattr(audit, "inspect", no_read)
    reject(proof_args(tmp_path, bad), tmp_path / "result.json")


def test_reject_wrong_mode_even_if_pins_are_well_formed(tmp_path, intake):
    args = screen_args(intake)
    with pytest.raises(SystemExit) as exc:
        audit.main([*args, "--proof", str(tmp_path)])
    assert exc.value.code == 2
    assert not (tmp_path / "result.json").exists()


@pytest.mark.parametrize("swap", ["insert", "replace", "add_folder", "stable"])
def test_check_whole_batch_after_first_sheet(tmp_path, swap, monkeypatch):
    args = proof_args(tmp_path)
    root = tmp_path / "proof"
    receipts = audit.qa.load(tmp_path / "receipts.json")
    for name, row in receipts.items():
        for file in row["files"]:
            path = root / name / "out" / file
            path.write_bytes(b"synthetic")

    def changing(*args):
        if args[1] == "F02-S005" and swap in ("insert", "replace"):
            folder = root / "F01" / "out"
            path = folder / ("extra.xml" if swap == "insert" else "F01.pid")
            path.write_bytes(b"changed")
        if args[1] == "F04-S061" and swap == "add_folder":
            (root / "extra").mkdir()
        return {}

    monkeypatch.setattr(audit, "inspect", changing)
    out = tmp_path / "result.json"
    if swap == "stable":
        assert audit.main(args) == 1
        report = audit.qa.load(out)
        assert len(report["sheets"]) == 92
        assert report["approved"] is report["blind_verified"] is False
    else:
        reject(args, out)


def repin(path, args, role, doc):
    pins = audit.qa.load(path / "pins.json")
    pins[role] = place(path / (role + ".json"), doc)
    args[args.index("--pins-sha") + 1] = place(path / "pins.json", pins)


@pytest.mark.parametrize("wrong", ["empty", "foreign"])
def test_reject_malformed_receipt_list_before_inspection(tmp_path, monkeypatch, wrong):
    args = proof_args(tmp_path)
    receipts = audit.qa.load(tmp_path / "receipts.json")
    receipts["F01"]["files"] = {} if wrong == "empty" else {"other.pid": stamp("other")}
    repin(tmp_path, args, "receipts", receipts)
    monkeypatch.setattr(audit, "inspect", lambda *args: pytest.fail("opened an unbound bundle"))
    reject(args, tmp_path / "result.json")


def test_intake_file_swap_detected_before_reporting(tmp_path, intake, monkeypatch):
    args = screen_args(intake)
    real = audit.qa.sha

    def change_after_read(path):
        value = real(path)
        if path.name == "first.dwg":
            path.write_bytes(b"AC1032other")
        return value

    monkeypatch.setattr(audit.qa, "sha", change_after_read)
    reject(args, tmp_path / "result.json")


def test_intake_rejects_header_without_body(tmp_path, intake):
    (intake[1] / "first.dwg").write_bytes(b"AC1032")
    reject(screen_args(intake), tmp_path / "result.json")


def test_exactly_rehashed_empty_pdf_is_not_a_proof(tmp_path, monkeypatch):
    import fitz

    folder = tmp_path / "out"
    folder.mkdir()
    files = {}
    for suffix in audit.qa.SUFFIXES:
        path = folder / ("F01" + suffix)
        if path.suffix == ".pdf":
            with fitz.open() as doc:
                doc.new_page()
                doc.save(str(path))
        else:
            path.write_bytes(b"not consulted")
        files[path.name] = audit.qa.sha(path)
    monkeypatch.setattr(audit.qa.pair, "data_xml", lambda *_: pytest.fail("empty page accepted"))
    with pytest.raises(ValueError, match="empty PDF"):
        audit.inspect(folder, "F01", {}, [], {"files": files}, set())
