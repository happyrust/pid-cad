"""Provenance checks for the sealed #264 and #231 direct-export batches.

No discovery of alternate candidates. All private path and digest information
comes from the caller's separately pinned inventory and the original receipts.
"""

import os
import re
import stat
import subprocess
from dataclasses import dataclass
from pathlib import Path

from artifact_audit import FORMATS, SUFFIXES, need, pair, read, sha

REVISION = "097216f3eccf8660815d623423a0c8bbe7666618"
GROUPS = ("A", "B", "C")
ROUNDS = (1, 2)
CONTROL = "F03-S003"
LABEL = re.compile(r"F0[1-4](?:-S[0-9]{3})?")
HASH = re.compile(r"[0-9a-f]{64}")
FRAME_FIELDS = ("number", "title", "revision", "bounds", "kind", "frame_handles", "handles")


def checked(path, directory=False):
    path = Path(path)
    need(path.is_absolute() and ".." not in path.parts, "absolute evidence path required")
    for p in [*reversed(path.parents), path]:
        need(
            not p.is_symlink()
            and not (
                getattr(p.lstat(), "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
            ),
            "linked evidence",
        )
    if directory:
        need(path.is_dir(), "missing evidence directory")
    else:
        st = path.stat()
        need(
            stat.S_ISREG(st.st_mode) and st.st_size > 0 and st.st_nlink == 1,
            "missing, shared or empty evidence",
        )
    return path


def verify_file(path, digest):
    try:
        need(
            isinstance(digest, str) and HASH.fullmatch(digest) and sha(checked(path)) == digest,
            "file does not match pinned digest",
        )
    except OSError as err:
        raise ValueError("missing evidence file") from err
    return path


def check_driver(driver, expected):
    key = "cmd" if "cmd" in driver else "args"
    need(
        type(driver["rc"]) is int
        and driver["rc"] == 0
        and not driver.get("extra")
        and driver[key] == expected
        and not ("cmd" in driver and "args" in driver),
        "wrong program, input, resource, destination or round",
    )


def check_index(files, stems):
    expected = {s + suffix for s in stems for suffix in SUFFIXES}
    need(len(expected) == 5 * len(stems) and set(files) == expected, "incomplete bundle index")
    need(all(isinstance(v, str) and HASH.fullmatch(v) for v in files.values()), "bad digest")


def rollup(runs, stems):
    need(set(runs) == {(n, f) for n in ROUNDS for f in FORMATS}, "missing or mixed trials")
    for files in runs.values():
        check_index(files, stems)
    for fmt in FORMATS:
        need(runs[1, fmt] == runs[2, fmt], "same format unstable across rounds")
    left, right = (runs[1, fmt] for fmt in FORMATS)
    by_type = {sf: sorted(k for k in stems if left[k + sf] != right[k + sf]) for sf in SUFFIXES}
    affected = sorted(set().union(*by_type.values()))
    return {
        "affected": affected,
        "by_type": by_type,
        "identical_sheets": len(stems) - len(affected),
        "identical_files": len(left) - sum(map(len, by_type.values())),
        "xml_equal": 2 * len(stems) - sum(len(by_type[s]) for s in SUFFIXES if s.endswith(".xml")),
        "repeat_equal": {f: len(runs[1, f]) for f in FORMATS},
    }


def match_frame(current, old):
    need(
        all(current.get(k) for k in ("number", "frame_handles", "bounds", "handles")),
        "incomplete frame",
    )
    hits = [k for k, v in old.items() if all(current.get(f) == v.get(f) for f in FRAME_FIELDS)]
    need(len(hits) == 1, "missing or ambiguous frame predecessor")
    return hits[0]


@dataclass(frozen=True)
class Trial:
    root: Path
    files: dict
    bindings: dict
    sheets: dict
    probe: Path

    def paths(self, stem):
        return {
            sf: verify_file(self.root / "out" / (stem + sf), self.files[stem + sf])
            for sf in SUFFIXES
        }


def _tree_digest(folder):
    checked(folder, True)
    values = {}

    def fail(error):
        raise ValueError("cannot enumerate resource directory") from error

    for root, dirs, files in os.walk(folder, followlinks=False, onerror=fail):
        for d in dirs:
            checked(Path(root) / d, True)
        for file in files:
            p = checked(Path(root) / file)
            values[str(p.relative_to(folder))] = sha(p)
    return values


class Evidence:
    """This profile audits the December 23 archive, never a worktree's current binaries."""

    def __init__(self, inventory, digest):
        self.inventory = read(verify_file(inventory, digest))
        v = self.inventory
        need(v["candidate"] == REVISION, "wrong release")
        self.ship = checked(v["ship"], True)
        self.coord = checked(v["coord"], True)
        self.reader = checked(v["reader"], True)
        self.previous = checked(v["previous"])
        self.src = self.ship / "source92"
        self.live = self.ship / "live92"
        self._qualify()
        self.trials = {
            (g, n, f): self._trial(g, n, f) for g in GROUPS for n in ROUNDS for f in FORMATS
        }
        self.reports = {}
        for group in GROUPS:
            trials = {(n, f): self.trials[group, n, f] for n in ROUNDS for f in FORMATS}
            self.reports[group] = rollup({k: t.files for k, t in trials.items()}, self.stems)
        self.check_scope()
        self.frames = self._frames()

    def pinned(self, name, path):
        return read(verify_file(path, self.inventory["digests"][name]))

    def _qualify(self):
        final = self.pinned("final", self.coord / "finalchecks.json")
        coord = read(verify_file(self.coord / "pins.json", final["files"]["pins.json"]))
        self.executables = read(
            verify_file(self.coord / "exe-pins.json", final["files"]["exe-pins.json"])
        )
        self.materials = coord["materials"]
        self.sets = coord["sets"]

        def material(path):
            return read(verify_file(path, self.materials[str(path)]))

        remote = material(self.ship / "ship-remote.json")
        sealed = material(self.ship / "ship-verified.json")
        need(
            remote["commit"] == coord["head"] == final["commit"] == REVISION
            and remote["branch"] == "fix/pid-export-geometry"
            and remote["tree"] == final["tree"]
            and remote["base"] == sealed["base"]
            and sealed["verified"] is True,
            "archive candidate or integration tree changed",
        )

        def sealed_json(rel):
            return read(verify_file(self.ship / rel, sealed["files"][rel.replace("/", "\\")]))

        self._check_commit(remote, sealed)
        self.inputs = sealed_json("source92/manifest.json")
        self.stems = sorted({Path(k).stem for k in self.inputs})
        need(
            len(self.stems) == 92
            and all(LABEL.fullmatch(s) for s in self.stems)
            and set(self.inputs) == {s + "." + f for s in self.stems for f in FORMATS}
            and self.inputs == self.sets["selected"]
            and len(set(self.sets["parents"])) == 4,
            "not the paired 92-sheet input manifest",
        )
        self.cross = sealed_json("live92/current-cross.json")
        source_pins = sealed_json("source92/pins.json")
        build = sealed_json("int02-tools.json")
        can = sealed_json("live92/candidate.json")["pins"]
        need(
            build["rc"] == 0
            and can["candidate"] == build["tree"] == sealed["tree"]
            and can["roster"] == sha(self.src / "pins.json")
            and can["labels"] == source_pins["manifest.json"] == sha(self.src / "manifest.json"),
            "incorrect source or candidate",
        )
        pins = sealed_json("live92/pins-v2.json")
        programs = sealed_json("live92/program-ids.json")
        self.tools = {}
        for name in ("pid_convert.exe", "pid193_probe.exe"):
            need(
                programs[name] == can[name] == pins["programs"][Path(name).stem],
                "inconsistent executable pins",
            )
            path = self.coord / "programs" / name
            self.tools["A", name] = verify_file(self.ship / "int02-tools" / name, programs[name])
            self.tools["B", name] = verify_file(path, self.executables[str(path)])
            self.tools["C", name] = path

        self.seed = verify_file(Path(pins["seed"]), pins["resources"]["seed"])
        need(sha(self.seed) == self.materials[str(self.seed)] == can["seed.pid"], "seed mismatch")
        archives = [Path(k) for k in self.materials if Path(k).name == "seed.zip"]
        need(len(archives) == 1, "ambiguous automatic template archive")
        self.blank = verify_file(archives[0], self.materials[str(archives[0])])
        self.symbols = Path(pins["symbols"])
        for name, size in (("fonts", 6), ("symbols", 728)):
            root = Path(pins[name])
            actual = _tree_digest(root)
            need(len(actual) == size and actual == self.sets[name], "resource tree mismatch")
            key = "sym_dir" if name == "symbols" else name
            need(pair.snapshot_dir(root) == pins["resources"][key], "resource snapshot drift")
        helper = self.pinned("reader", self.reader / "seal.json")
        self.read_dwg = verify_file(self.reader / "read257b.exe", helper["read257b.exe"])
        verify_file(self.reader / "read257b.rs", helper["read257b.rs"])
        need(
            self.pinned("reader_source", self.reader / "initial-source.json")["pins"]
            == source_pins,
            "different reader input generation",
        )
        self.tools_digest = {p: sha(p) for p in [*self.tools.values(), self.read_dwg]}
        verify_file(Path(pins["mapping"]), pins["resources"]["class_map"])
        need(
            self.sets["selected"] == material(self.src / "manifest.json")
            and source_pins == material(self.src / "pins.json"),
            "different input receipts",
        )

    @staticmethod
    def _check_commit(remote, sealed):
        # ship-1223 built a source tree before the two documentation updates.
        # Its identity is not the obsolete input-tree.txt from the aborted build.
        root = Path(__file__).resolve().parents[2]

        def git(*args):
            return (
                subprocess.check_output(
                    ["git", "--no-optional-locks", "-C", str(root), *args],
                    stderr=subprocess.PIPE,
                    timeout=20,
                )
                .decode()
                .strip()
            )

        need(
            git("rev-parse", REVISION + "^{tree}") == remote["tree"]
            and git("rev-parse", REVISION + "^") == remote["base"]
            and re.fullmatch(r"[0-9a-f]{40}", sealed["tree"]),
            "release identity mismatch",
        )
        changed = git("diff", "--name-only", sealed["tree"], REVISION).splitlines()
        need(
            set(changed)
            <= {
                "docs/handoff/issue-264/integration-20261223.md",
                "docs/plans/2026-11-20-phase1-dwg-to-smart-pid/readings.md",
            },
            "built source tree differs from release",
        )

    def _trial(self, group, n, fmt):
        is_ship = group == "A"
        mode = "project" if group == "C" else "default"
        name = f"live{n}-{fmt}" if is_ship else f"collection-{mode}-{n}-{fmt}"
        root = (self.live if is_ship else self.coord) / name
        log = "rc.json" if is_ship else "driver.json"
        receipt = "strict.json" if is_ship else "checked.json"
        driver = self.pinned(name + "/driver", root / log)
        index = self.pinned(name + "/index", root / receipt)
        summary = read(verify_file(root / "summary.json", index["receipt"]))
        cmd = [self.tools[group, "pid_convert.exe"], self.src / fmt, "--plant", "P01"]
        output = ["--out", root / "out"]
        seed = ["--seed-pid", self.blank if group == "B" else self.seed]
        if is_ship:
            cmd += [*seed, "--verify-plot", *output]
        else:
            verify_file(root / "driver.log", driver["log"])
            cmd += [*output, *seed, "--verify-plot"]
        cmd += ["--summary-json", root / "summary.json"]
        if group == "C":
            cmd += ["--sym-dir", self.symbols]
        check_driver(driver, list(map(str, cmd)))
        files = index["files"]
        check_index(files, self.stems)
        need(
            files == summary["files_sha256"]
            and set(files) == {p.name for p in checked(root / "out", True).iterdir()},
            "output set differs from receipt",
        )
        need(
            not summary["errors"]
            and summary["files_failed"] == 0
            and all(
                summary[k] == 92
                for k in (
                    "files_converted",
                    "pid_files_written",
                    "pdf_files_plotted",
                    "strict_pairs_checked",
                    "plots_checked",
                )
            ),
            "incomplete direct conversion",
        )
        need(
            set(summary["checks_by_sheet"]) == set(self.stems)
            and all(
                v["plot"] == v["strict_vendor"] == "passed"
                for v in summary["checks_by_sheet"].values()
            ),
            "missing strict or plot check",
        )
        sheets = {r["drawing_name"]: r for r in summary["sheets"]}
        need(
            len(summary["sheets"]) == 92
            and set(sheets) == set(self.stems)
            and all(not s["skipped_items"] and s["plant"] == "P01" for s in sheets.values()),
            "skipped, repeated or missing sheet",
        )
        need(
            set(index["bindings"]) == set(sheets)
            and all(type(v) is int and v > 0 for v in index["bindings"].values())
            and sum(index["bindings"].values()) == 22276,
            "binding receipt drift",
        )
        return Trial(root, files, index["bindings"], sheets, self.tools[group, "pid193_probe.exe"])

    def check_scope(self):
        allowed = {r[0] for r in self.cross["pid"]}
        pdf = {r[0] for r in self.cross["pdf"]}
        coverage = {r[0] for r in self.cross["report"]}
        need(
            len(allowed) == 9
            and len(pdf) == 2
            and pdf == coverage
            and pdf < allowed
            and not self.cross["xml"]
            and CONTROL in self.stems
            and CONTROL not in allowed,
            "archive focus list changed",
        )
        self.selected = sorted(allowed) + [CONTROL]
        for g, report in self.reports.items():
            changes = report["by_type"]
            need(
                set(changes[".pid"]) == allowed
                and set(changes[".pidplot.pdf"]) == pdf
                and set(changes["_Coverage.json"]) == (coverage if g != "C" else {"F02-S020"})
                and report["xml_equal"] == 184
                and set(report["affected"]) == allowed,
                "unexplained difference outside pinned profile",
            )
        base = self.trials["A", 1, "dwg"]
        need(all(v.bindings == base.bindings for v in self.trials.values()), "binding count drift")
        need(len({t.root.resolve() for t in self.trials.values()}) == 12, "duplicate trial")
        need(
            len(self.cross["pid"]) == 9
            and len(self.cross["report"]) == 2
            and len(self.cross["pdf"]) == 2
            and all(count == 0 for _, count in self.cross["pdf"]),
            "invalid archived count",
        )

    def _frames(self):
        previous = self.pinned("previous", self.previous)
        old = {s["stem"]: s["sheet"] for d in previous["sources"] for s in d["sheets"]}
        need(
            len(old) == 104 == sum(len(d["sheets"]) for d in previous["sources"])
            and all(LABEL.fullmatch(k) for k in old),
            "bad prior split",
        )
        first = self.trials["A", 1, "dwg"]
        frames = {}
        for n in ROUNDS:
            paths = list((self.live / f"ui{n}").glob("AutoPID-sheets-*/sheets.json"))
            need(len(paths) == 1, "ambiguous current split")
            data = self.pinned(f"frame{n}", paths[0])
            parents = data["sources"]
            need(
                sorted(x["source_sha256"] for x in parents) == self.sets["parents"]
                and sum(len(x["sheets"]) for x in parents) == 96,
                "different parent drawings",
            )
            for st in self.selected:
                title = first.sheets[st]["title_block"]
                need(
                    all(t.sheets[st]["title_block"] == title for t in self.trials.values()),
                    "title drift across trials",
                )
                hits = [
                    x
                    for src in parents
                    for x in src["sheets"]
                    if x["sheet"].get("number") == title["drawing_number"]
                    and x["sheet"].get("revision") == title.get("revision")
                ]
                need(len(hits) == 1 and hits[0]["included"], "ambiguous current frame")
                name = hits[0]["stem"]
                need(Path(name).name == name and name not in (".", ".."), "invalid split name")
                current = hits[0]["sheet"]
                verify_file(
                    paths[0].parent / "drawings" / (name + ".dwg"), self.inputs[st + ".dwg"]
                )
                prior = match_frame(current, old)
                need(prior[:3] == st[:3], "wrong parent group")
                entry = prior, current
                need(n == 1 or frames[st] == entry, "frame disagreement between rounds")
                frames[st] = entry
        need(len({v[0] for v in frames.values()}) == len(frames), "reused predecessor")
        for suffix in ("dwg", "dxf"):
            for stem in self.selected:
                self.source(stem, suffix)
        return frames

    def source(self, stem, fmt):
        need(stem in self.selected and fmt in FORMATS, "outside sealed sample")
        name = f"{stem}.{fmt}"
        return verify_file(self.src / fmt / name, self.inputs[name])

    def verify_tools(self):
        for p, digest in self.tools_digest.items():
            verify_file(p, digest)
