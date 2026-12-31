"""#264 build provenance. All paths recorded by Cargo are data, never opened."""
import hashlib
import os
from pathlib import Path, PureWindowsPath
import re
import subprocess
import tomllib

from audit_reopen_ports import checked_bytes, load, network, only, pair, require, sealed_json

BASE = "075d2f77181a685d80a967e5969c9843daff4ca9"
JOINT = "6747ce958171aabb78ba88b85ba94b4a04d23294"
ROOT = Path(__file__).resolve().parents[2]
NAME = "pid264_stages"
EXAMPLE = "examples/" + NAME + ".rs"
ARTIFACT = "probe-example-" + NAME + ".json"
FILES = {ARTIFACT, "deps.json", "version.txt", "cargo.txt", "plan.log",
         "probe.exit", "bound.json", "probe.log", NAME + ".exe"}


def digest(path):
    path = network.checked(path)
    require(path.is_file() and path.stat().st_nlink == 1, "untrusted or shared file")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git_object(kind, obj):
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_NO_REPLACE_OBJECTS="1", GIT_NO_LAZY_FETCH="1")
    return subprocess.check_output(["git", "cat-file", kind, obj], cwd=ROOT, env=env,
                                   stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=15)


def git_identity():
    header = git_object("commit", JOINT).split(b"\n\n", 1)[0].splitlines()
    return tuple(only(line.split()[1].decode("ascii") for line in header if line.startswith(key))
                 for key in (b"tree ", b"parent "))


def git_blob(file):
    return git_object("blob", JOINT + ":" + file)


def check_sources(deps, receipt):
    for file in (EXAMPLE, "Cargo.lock", "Cargo.toml"):
        raw = git_blob(file)
        expected = hashlib.sha256(raw).hexdigest()
        require(digest(ROOT / file) == expected, "different candidate source")
        if file == EXAMPLE:
            require(receipt["source"] == expected, "wrong example")
        else:
            require(deps["pins"][file].lower() == expected, "different Cargo input")
        if file == "Cargo.lock":
            require(receipt["cargo"] == expected, "different lock file")
            parser = only(p for p in tomllib.loads(raw.decode())["package"]
                          if p["name"].replace("_", "-") == "pid-parse")
            require(parser["source"].endswith("#" + deps["parser"]), "different parser revision")


def build_paths(lines):
    line = only(s for s in lines if s.startswith("Worktree "))
    match = re.fullmatch(r"Worktree (.+) / cache (.+) / [1-9][0-9]* path packages", line)
    require(match, "invalid build plan")
    root, pool = map(PureWindowsPath, match.groups())
    for path in (root, pool):
        require(path.is_absolute() and path.drive.upper() == "E:" and ".." not in path.parts,
                "invalid recorded path")
    require(not root.is_relative_to(pool) and not pool.is_relative_to(root), "overlapping build paths")
    return root, pool


def check_artifact(artifact, root, pool):
    exe = pool / "debug/examples" / (NAME + ".exe")
    target = dict(name=NAME, kind=["example"], crate_types=["bin"], edition="2021",
                  src_path=str(root / EXAMPLE), doc=False, doctest=False, test=False)
    profile = dict(opt_level="0", debuginfo=0, debug_assertions=True, overflow_checks=True, test=False)
    expected = dict(reason="compiler-artifact", target=target, profile=profile, features=["default"],
                    package_id="path+" + root.as_uri() + "#OpenCADStudio@0.1.0",
                    manifest_path=str(root / "Cargo.toml"), executable=str(exe), fresh=False,
                    filenames=[str(exe), str(exe.with_suffix(".pdb"))])
    require(pair.compact(artifact) == pair.compact(expected), "wrong Cargo example or profile")


def check_cargo(files, deps):
    def lines(name):
        return files[name].decode("utf-8-sig").splitlines()

    require(lines("probe.exit") == ["0"], "failed build")
    transcript = [s.partition(" ")[2] for s in lines("cargo.txt")]
    require(len(transcript) == 4 and transcript[0] == "plan verified " + JOINT
            and re.fullmatch(r"probe queued active=[0-9]+ cargo build (?:--example \w+ )+--message-format=json",
                             transcript[1])
            and transcript[1].split().count(NAME) == 1 and transcript[2].startswith("probe rc=0 ")
            and transcript[3] == "PASS", "wrong build transcript")
    log = lines("probe.log")
    root, pool = build_paths(lines("plan.log"))
    require((root, pool) == build_paths(log) and str(pool) == deps["pool"], "wrong planned cache")
    records = [load(s) for s in log if s.lstrip().startswith("{")]
    finished = only(r for r in records if r["reason"] == "build-finished")
    require(records[-1] is finished and finished.get("success") is True, "bad build completion")
    item = only(r for r in records if r["reason"] == "compiler-artifact"
                and r["target"]["name"] == NAME)
    require(pair.compact(item) == pair.compact(load(files[ARTIFACT])), "different artifact receipt")
    check_artifact(item, root, pool)


def joint_build(exe, receipt, proof):
    manifest, seal = proof
    manifest = Path(manifest)
    require(manifest.is_absolute() and ".." not in manifest.parts
            and not manifest.drive.startswith("\\\\") and not manifest.is_relative_to(exe.parent)
            and not manifest.is_relative_to(ROOT), "expected an external evidence manifest")
    seals = sealed_json(manifest, seal)
    require(exe.name == NAME + ".exe" and set(seals) == FILES and seals[exe.name] == receipt["tool"]
            and seals["probe.log"] == receipt.get("log"), "incomplete build evidence")
    files = {name: checked_bytes(exe.with_name(name), seals[name]) for name in FILES - {exe.name}}
    bound, deps = load(files["bound.json"]), load(files["deps.json"])
    tree, parent = git_identity()
    require(files["version.txt"].decode("utf-8-sig").split() == [JOINT, tree, parent]
            and bound["version"] == deps["head"] == JOINT and bound["tree"] == deps["tree"] == tree
            and bound["programs"][NAME].lower() == receipt["tool"], "wrong candidate or executable")
    check_sources(deps, receipt)
    check_cargo(files, deps)
    return dict(receipt, tree=tree, parent=parent, evidence_sha256=seal)


def pin(exe, expected, proof=None):
    """Default to the legacy contract. Joint evidence selects exactly one additional revision."""
    require(exe.is_absolute() and ".." not in exe.parts and not exe.drive.startswith("\\\\")
            and exe.name in (NAME, NAME + ".exe"), "unknown probe")
    receipt = sealed_json(network.checked(exe).with_name("program.json"), expected)
    require(receipt["head"] == (BASE if proof is None else JOINT) and receipt["fresh"] is False
            and receipt["engineering_approved"] is False and receipt["release"] is False
            and receipt["tool"] == digest(exe) and receipt["source"] == digest(ROOT / EXAMPLE)
            and receipt["cargo"] == digest(ROOT / "Cargo.lock"), "different build")
    if proof is None:
        require(not any(exe.with_name(name).exists() for name in ("bound.json", ARTIFACT)),
                "joint materials cannot use the legacy contract")
        return receipt
    require(set(receipt) == {"head", "source", "cargo", "log", "tool", "fresh",
                             "engineering_approved", "release"}, "wrong receipt fields")
    return dict(joint_build(exe, receipt, proof), receipt_sha256=expected)


def build_options(parser):
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--receipt-sha256", required=True)
    parser.add_argument("--joint-evidence", nargs=2, metavar=("MANIFEST", "SHA256"),
                        help="independently pinned local build evidence for " + JOINT)
