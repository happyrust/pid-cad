"""#264 offline provenance and publication checks. The mock executable is never run."""
import hashlib
import json
from pathlib import PureWindowsPath

import pytest

import reopen_stage_capture as capture
import reopen_stages as stages


JOINT = "6747ce958171aabb78ba88b85ba94b4a04d23294"
TREE = "6837f687a9c42a1424d844b70d7f142ecc3baa33"
PARENT = "7a70fa33a1b709936258b0c0d5445a4b64dec8e9"
NAME = "pid264_stages"
ARTIFACT = "probe-example-" + NAME + ".json"


def encoded(obj):
    return json.dumps(obj).encode()


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def sample(tmp_path, monkeypatch, fault=None):
    """Supply independent fake Git objects so this suite works in shallow checkouts."""
    import reopen_stage_build as build

    fixture = tmp_path / "repo"
    (fixture / "examples").mkdir(parents=True)
    parser = "a" * 40
    lock = f'[[package]]\nname = "pid-parse"\nsource = "git+file:///test#{parser}"\n'
    source = {"examples/pid264_stages.rs": b"fn main() {}", "Cargo.lock": lock.encode(),
              "Cargo.toml": b"[package]"}
    for file, data in source.items():
        (fixture / file).write_bytes(data)
    monkeypatch.setattr(build, "ROOT", fixture)
    monkeypatch.setattr(build, "git_identity", lambda: (TREE, PARENT))
    monkeypatch.setattr(build, "git_blob", lambda file: source[file])
    directory = tmp_path / "copy"
    directory.mkdir()
    name = NAME + ".exe"
    exe = directory / name
    root = PureWindowsPath(r"E:\build\sample")
    cache = PureWindowsPath(r"E:\pool\demo")
    plan = f"Worktree {root} / cache {cache} / 27 path packages"
    program = cache / "debug/examples" / name
    binary = b"not a real program"
    pins = {k: sha(v).upper() for k, v in source.items() if k.startswith("Cargo.")}
    deps = dict(head=JOINT, tree=TREE, pool=str(cache), pins=pins, parser=parser)
    bound = dict(version=JOINT, tree=TREE, programs={NAME: sha(binary).upper()})
    artifact = dict(reason="compiler-artifact", manifest_path=str(root / "Cargo.toml"),
                    package_id="path+" + root.as_uri() + "#OpenCADStudio@0.1.0",
                    target=dict(name=NAME, kind=["example"], crate_types=["bin"], edition="2021",
                                src_path=str(root / "examples" / (NAME + ".rs")),
                                doc=False, doctest=False, test=False),
                    profile=dict(opt_level="0", debuginfo=0, debug_assertions=True,
                                 overflow_checks=True, test=False),
                    features=["default"], filenames=[str(program), str(program.with_suffix(".pdb"))],
                    executable=str(program), fresh=False)
    version = f"{JOINT} {TREE} {PARENT}"
    end = encoded(dict(reason="build-finished", success=True))
    extra = []
    if fault == "old_head":
        bound["version"] = capture.BASE
    elif fault == "deps_head":
        deps["head"] = capture.BASE
    elif fault == "wrong_tree":
        bound["tree"] = "f" * 40
    elif fault == "coordinated_tree":
        deps["tree"] = bound["tree"] = "f" * 40
        version = version.replace(TREE, deps["tree"])
    elif fault == "parent":
        version = version.replace(PARENT, JOINT)
    elif fault == "pool":
        deps["pool"] += "-other"
    elif fault == "detached_exe":
        bound["programs"][NAME] = sha(b"unrelated")
    elif fault in ("Cargo.lock", "Cargo.toml"):
        deps["pins"][fault] = "A" * 64
    elif fault == "parser":
        deps["parser"] = "b" * 40
    elif fault == "source_blob":
        source["examples/pid264_stages.rs"] += b"changed"
    elif fault == "fresh":
        artifact["fresh"] = True
    elif fault == "numeric_fresh":
        artifact["fresh"] = 0
    elif fault == "profile":
        artifact["profile"]["test"] = True
    elif fault == "features":
        artifact["features"] = ["default", "extra"]
    elif fault == "name":
        artifact["target"]["name"] = "unrelated"
    elif fault == "kind":
        artifact["target"]["kind"] = ["bin"]
    elif fault == "other_root":
        artifact["target"]["src_path"] = str(root.parent / "other/examples/pid264_stages.rs")
    elif fault == "manifest":
        artifact["manifest_path"] = str(root.parent / "Cargo.toml")
    elif fault == "package":
        artifact["package_id"] += "-unrelated"
    elif fault == "output":
        artifact["executable"] = str(cache / name)
    elif fault == "duplicate_file":
        artifact["filenames"].append(str(program))
    elif fault == "duplicate_target":
        extra.append(encoded(artifact))
    elif fault == "bad_end":
        end = encoded(dict(reason="build-finished", success=False))
    elif fault == "missing_end":
        end = b""
    elif fault == "spliced":
        extra.append(end)
    elif fault == "invalid_json":
        extra.append(b'{"reason":"compiler-artifact"')
    elif fault == "duplicate_key":
        extra.append(b'{"reason":"compiler-artifact","reason":"other"}')
    lines = [plan.encode(), b"warning: a build warning", *extra, encoded(artifact), end]
    if fault == "early_finish":
        lines[-2:] = lines[-2:][::-1]
    if fault == "detached_artifact":
        artifact["fresh"] = True
    cargo = [f"plan verified {JOINT}", f"probe queued active=0 cargo build --example {NAME} --message-format=json",
             "probe rc=0     Finished dev", "PASS"]
    raw = {"deps.json": encoded(deps), "version.txt": version.encode(), "cargo.txt":
           "\n".join("2026-12-31T00:00:00Z " + t for t in cargo).encode(),
           "probe.exit": b"0\n", ARTIFACT: encoded(artifact), "bound.json": encoded(bound),
           "probe.log": b"\n".join(lines), "plan.log": plan.encode(), name: binary}
    if fault == "exit":
        raw["probe.exit"] = b"1\n"
    elif fault == "other_plan":
        raw["plan.log"] = plan.replace("sample", "different").encode()
    elif fault == "other_cargo":
        raw["cargo.txt"] = raw["cargo.txt"].replace(JOINT.encode(), capture.BASE.encode())
    elif fault == "old_program":
        raw[name] = b"some other binary"
    for file, data in raw.items():
        (directory / file).write_bytes(data)
    seals = {file: sha(data) for file, data in raw.items()}
    program_info = dict(head=JOINT, source=capture.digest(fixture / "examples/pid264_stages.rs"),
                        cargo=capture.digest(fixture / "Cargo.lock"), tool=seals[name],
                        log=seals["probe.log"], fresh=False, engineering_approved=False, release=False)
    if fault == "false_log":
        program_info["log"] = sha(b"another log")
    elif fault == "masquerade":
        program_info["head"] = capture.BASE
    elif fault == "unknown_version":
        program_info["head"] = "b" * 40
    elif fault == "fake_approval":
        program_info["engineering_approved"] = 0
    elif fault == "missing_pin":
        del seals["probe.exit"]
    elif fault == "extra_pin":
        seals["../extra"] = sha(b"")
    receipt = directory / "program.json"
    receipt.write_bytes(encoded(program_info))
    manifest = tmp_path / "original-hashes.json"
    manifest.write_bytes(encoded(seals))
    return exe, capture.digest(receipt), (manifest, capture.digest(manifest))


def test_joint_build_requires_both_external_seals(tmp_path, monkeypatch):
    exe, rec, proof = sample(tmp_path, monkeypatch)
    assert capture.pin(exe, rec, proof)["head"] == JOINT
    with pytest.raises(ValueError):
        capture.pin(exe, rec)
    with pytest.raises(ValueError):
        capture.pin(exe, "0" * 64, proof)
    with pytest.raises(ValueError):
        capture.pin(exe, rec, (proof[0], "0" * 64))
    (exe.parent / "probe.log").write_bytes(b"changed")
    with pytest.raises(ValueError):
        capture.pin(exe, rec, proof)


@pytest.mark.parametrize("fault", [
    "old_head", "deps_head", "wrong_tree", "coordinated_tree", "parent", "pool",
    "detached_exe", "Cargo.lock", "Cargo.toml", "parser", "source_blob", "fresh", "numeric_fresh",
    "profile", "features", "name", "kind", "other_root", "manifest", "package", "output",
    "duplicate_file", "duplicate_target", "bad_end", "missing_end", "spliced", "invalid_json",
    "duplicate_key", "early_finish", "detached_artifact", "exit", "other_plan", "other_cargo",
    "old_program", "false_log", "masquerade", "unknown_version", "fake_approval", "missing_pin",
    "extra_pin",
])
def test_joint_rejects_resealed_conflicts(tmp_path, monkeypatch, fault):
    exe, rec, proof = sample(tmp_path, monkeypatch, fault)
    with pytest.raises(ValueError):
        capture.pin(exe, rec, proof)
    if fault == "masquerade":
        with pytest.raises(ValueError):
            capture.pin(exe, rec)


@pytest.mark.parametrize("kind", capture.CASES)
def test_writer_is_decided_by_version_and_control(kind):
    direct = dict(xml="direct", counts=dict(piping_ports=2))
    changed = dict(direct, xml="changed")
    assert stages.publication_writer(capture.BASE, kind, direct, [changed] * 3) == "author"
    with pytest.raises(ValueError):
        stages.publication_writer("unknown", kind, direct, [direct] * 3)
    if kind in ("short", "normal"):
        assert stages.publication_writer(JOINT, kind, direct, [direct] * 3) == "replay"
        for bad in (changed, dict(direct, counts=dict(piping_ports=1)), dict(direct, extra=True)):
            for index in range(3):
                items = [direct] * 3
                items[index] = bad
                with pytest.raises(ValueError):
                    stages.publication_writer(JOINT, kind, direct, items)
    else:
        assert stages.publication_writer(JOINT, kind, direct, [changed] * 3) == "author"


@pytest.mark.parametrize("file", ["bound.json", "probe.log", ARTIFACT, "pid264_stages.exe",
                                  "Cargo.lock", "Cargo.toml", "examples/pid264_stages.rs"])
def test_later_replacement_cannot_reuse_the_seals(tmp_path, monkeypatch, file):
    import reopen_stage_build as build

    exe, rec, proof = sample(tmp_path, monkeypatch)
    accepted = capture.pin(exe, rec, proof)
    assert (accepted["tree"], accepted["parent"]) == (TREE, PARENT)
    assert (accepted["receipt_sha256"], accepted["evidence_sha256"]) == (rec, proof[1])
    path = (exe.parent if file in build.FILES else build.ROOT) / file
    path.write_bytes(path.read_bytes() + b" ")
    with pytest.raises(ValueError):
        capture.pin(exe, rec, proof)


def test_only_explicit_joint_mode_can_use_the_new_program(tmp_path, monkeypatch):
    import reopen_stage_verify as verify
    import sys

    exe, rec, proof = sample(tmp_path, monkeypatch)
    out = tmp_path / "out"
    entry = ["tool", "--probe", str(exe), "--receipt-sha256", rec]
    monkeypatch.setattr(capture, "collect", lambda *args: pytest.fail("unexpected execution"))
    monkeypatch.setattr(verify, "review", lambda *args: pytest.fail("unexpected comparison"))
    for options in ([], ["--joint-evidence", str(proof[0]), "0" * 64]):
        monkeypatch.setattr(sys, "argv", [*entry, *options, "--out", str(out)])
        assert capture.main() == 2 and not out.exists()
        monkeypatch.setattr(sys, "argv", [
            *entry, *options, "--first", str(tmp_path / "one"), "--second", str(tmp_path / "two"),
            "--seals", "1" * 64, "2" * 64,
        ])
        assert verify.main() == 2


def test_exact_replay_cannot_mask_a_cold_port_loss():
    direct = dict(xml="same", counts=dict(piping_ports=2))
    assert stages.publication_writer(JOINT, "normal", direct, [direct] * 3) == "replay"
    first = stages.first_difference("bound", "bound", "bound", "empty", "bound")
    assert first == "cold_open"
    row = dict(promoted="bound", repeated="bound", publication_delta=[],
               formats=dict(dxf=dict(first=first, masked=True), dwg=dict(first=None, masked=False)))
    assert capture.different(dict(repeat_equal=True, checks={}, rows=[row]))


@pytest.mark.parametrize("count", [0, 1, 2, 4])
def test_replay_requires_every_publication_once(count):
    with pytest.raises(ValueError):
        stages.publication_writer(JOINT, "short", {}, [{}] * count)


@pytest.mark.parametrize("fault", [
    "type", "ports", "source", "tag", "_source_tag", "_tag_handles", "_sppid_class",
    "_canvas_tag", "_legend_mapping", "_tag_sync_pending", "same_label", "wrong_owner",
])
def test_replay_needs_unedited_valve_owners(fault):
    from first_sheet_pair import TAGS

    spec = dict(owners=["A", "B"], tags=list(TAGS), cls="PIDPipingComponent")
    symbols, authors = [], []
    for i, (h, tag) in enumerate(zip(spec["owners"], spec["tags"], strict=True)):
        symbols.append(dict(entity_handle=int(h, 16), tag=tag, tag_handles=[12 + i],
                            sppid_class=spec["cls"]))
        props = dict(_source_tag=tag, _tag_handles=format(12 + i, "X"), _sppid_class=spec["cls"])
        authors.append(dict(handle=h, tag=tag, type="VALVE", role="fitting", source="auto",
                            ports="连接点1,连接点2", props=json.dumps(props)))
    probe = dict(symbols=symbols, after=dict(authors=authors))
    stages.check_valve_replay(spec, probe)
    a = authors[1]
    if fault == "same_label":
        symbols[1]["tag_handles"] = [12]
        a["props"] = json.dumps(dict(json.loads(a["props"]), _tag_handles="C"))
    elif fault == "wrong_owner":
        a["handle"] = "E"
    elif fault.startswith("_"):
        a["props"] = json.dumps(dict(json.loads(a["props"]), **{fault: "other"}))
    else:
        a[fault] = "other"
    with pytest.raises(ValueError):
        stages.check_valve_replay(spec, probe)
