"""#252 verification of one independent, pre-frozen candidate/configuration.

Call cross_format_audit.py --inventory FILE --digest SHA256 --candidate FULL_COMMIT.
Use one inventory per effective resource configuration. Never build pins from
the files under test. The inventory, freeze and drivers stay outside the checkout.

    {"schema":"pid252-candidate-v1", "candidate":"<full commit>",
     "freeze":{"path":"<absolute JSON file>","sha256":"<independent SHA-256>"},
     "trials":{"1-dwg":{"root":"<absolute directory>","driver":"<sha256>",
                         "summary":"<sha256>"}, "1-dxf":..., "2-dwg":..., "2-dxf":...}}

The #230 freeze contains commit, tree, plant, scope (sample or sq2), mode
(project, default or unconfigured), program, probe, reader and seed (each a
path/sha256 reference), fonts (root and files, relative name -> SHA-256),
and, for locked exports, symbols (root and files) and lock (path/sha256
of the offline paths manifest). program and probe are the same build.
The approved reader is the #257 independent DWG probe. No converter is run.

source is the root of the original paired dwg/ and dxf/ directories.
inputs is their frozen list {alias.ext: sha256}. frames maps each alias to
{parent: source_sha256, previous: prior_alias, sheet: original_frame}.
predecessors is a path/sha256 reference to the independently sealed split
(sources[].source_sha256, sheets[].stem and .sheet). Use explicit aliases
for prior sheets too. Identity is checked by full frame, never by number alone.

Each trial root contains driver.json (cmd, extra, rc, log,
round, format, candidate, mode, freeze_sha256 and program_sha256), driver.log,
summary.json and out/. cmd uses the #231 arguments. extra records the effective
PID_PLOT_FONTS and, for a locked library, OCS_PID_SYM_LOCK and
OCS_PID_SYM_LOCK_SHA256. mode=default means an explicitly frozen default
resource set. Use unconfigured for the no-library rejection control.
A failed drawing must have no leftover output. Log the actual driver flags
and pins at launch. Never manufacture a missing driver from output hashes.
Exit 0 covers only raw identity in this inventory. Exit 1 includes valid
differences, drift and incomplete conversions. Exit 2 means invalid evidence.
The report always keeps the engineering decision OPEN. No engineering
acceptance or release authorization is implied.
"""

import math
import re
import subprocess
from pathlib import Path

from artifact_audit import FORMATS, SUFFIXES, need, pair, read
from artifact_pid_diff import first_byte
from cross_format_batch import (
    HASH,
    LABEL,
    ROUNDS,
    Trial,
    _tree_digest,
    check_index,
    checked,
    match_frame,
    verify_file,
)

SCHEMA = "pid252-candidate-v1"
COMMIT = re.compile(r"[0-9a-f]{40}")
ROOT = Path(__file__).resolve().parents[2]


def compare_files(left, right):
    """Compare raw bytes even when the lengths and Coverage match."""
    need(set(left) == set(right) == set(SUFFIXES), "missing or extra file")
    result = {}
    for suffix in SUFFIXES:
        a, b = (checked(files[suffix]).read_bytes() for files in (left, right))
        result[suffix] = {"first": first_byte(a, b), "sizes": [len(a), len(b)]}
    return result


def _reference(ref):
    return verify_file(Path(ref["path"]), ref["sha256"])


def _resource(ref):
    root = checked(ref["root"], True)
    files = _tree_digest(root)
    need(files and files == ref["files"], "resource directory changed")
    return root


def _git_tree(commit):
    need(isinstance(commit, str) and COMMIT.fullmatch(commit), "full commit required")
    try:
        tree = subprocess.check_output(
            [
                "git",
                "--no-optional-locks",
                "-C",
                str(ROOT),
                "rev-parse",
                commit + "^{commit}",
                commit + "^{tree}",
            ],
            stderr=subprocess.PIPE,
            timeout=20,
            text=True,
        ).splitlines()
    except subprocess.CalledProcessError as err:
        raise ValueError("candidate commit is unavailable") from err
    need(
        len(tree) == 2 and tree[0] == commit and COMMIT.fullmatch(tree[1]), "commit object required"
    )
    return tree[1]


def _symbols(ref, lock):
    root = _resource(ref)
    expected = read(_reference(lock))["paths"]
    need(isinstance(expected, dict) and expected, "empty symbol list")

    def canonical(files):
        result = {}
        for key, digest in files.items():
            name = key.replace("\\", "/").casefold()
            need(
                name.endswith(".sym")
                and all(
                    p and p not in (".", "..") and ":" not in p and p.rstrip(" .") == p
                    for p in name.split("/")
                )
                and name not in result
                and HASH.fullmatch(digest),
                "ambiguous symbol pin",
            )
            result[name] = digest
        return result

    need(canonical(ref["files"]) == canonical(expected), "symbol lock mismatch")
    return root


def _frame_index(freeze, stems):
    previous = read(_reference(freeze["predecessors"]))["sources"]
    old = {}
    for parent in previous:
        digest = parent["source_sha256"]
        need(HASH.fullmatch(digest) and digest not in old, "ambiguous parent")
        rows = parent["sheets"]
        old[digest] = {row["stem"]: row["sheet"] for row in rows}
        need(len(old[digest]) == len(rows), "duplicate prior frame")
    frames = freeze["frames"]
    need(set(frames) == set(stems), "frame list differs from inputs")
    result, seen = {}, set()
    parents, aliases = {}, {}
    for stem in stems:
        current = frames[stem]
        parent = current["parent"]
        need(parent in old, "wrong source drawing")
        # The anonymized prefix identifies a parent, not a sheet number.
        need(
            parents.setdefault(stem[:3], parent) == parent
            and aliases.setdefault(parent, stem[:3]) == stem[:3],
            "parent alias drift",
        )
        sheet = current["sheet"]
        prior = match_frame(sheet, old[parent])
        need(
            prior == current["previous"]
            and LABEL.fullmatch(prior)
            and prior[:3] == stem[:3]
            and (parent, prior) not in seen,
            "invalid predecessor",
        )
        bounds = sheet["bounds"]
        need(
            isinstance(bounds, list)
            and len(bounds) == 4
            and all(type(v) in (int, float) and math.isfinite(v) for v in bounds)
            and bounds[0] < bounds[2]
            and bounds[1] < bounds[3]
            and all(
                isinstance(sheet[k], list) and len(set(sheet[k])) == len(sheet[k])
                for k in ("handles", "frame_handles")
            )
            and "revision" in sheet
            and "kind" in sheet
            and "title" in sheet,
            "incomplete source frame",
        )
        result[stem] = prior, sheet
        seen.add((parent, prior))
    return result


def _count(summary, name, expected):
    need(type(summary[name]) is int and summary[name] == expected, "wrong batch count")


def _summary(summary, stems, plant, frames, out, rc):
    rows = summary["sheets"]
    need(
        isinstance(rows, list) and isinstance(summary["files_sha256"], dict),
        "malformed output lists",
    )
    sheets = {row["drawing_name"]: row for row in rows}
    need(len(rows) == len(sheets) and set(sheets) <= set(stems), "unexpected sheet")
    checks = summary["checks_by_sheet"]
    need(set(checks) == set(stems), "missing status")
    failed = set(stems) - set(sheets)
    need(type(rc) is int and rc == int(bool(failed)), "inconsistent process status")
    errors = summary["errors"]
    need(
        isinstance(errors, list)
        and len(errors) == len(failed)
        and all(isinstance(e, str) and e.partition(": ")[2].strip() for e in errors)
        and {e.partition(": ")[0] for e in errors} == failed,
        "unaccounted rejection",
    )
    _count(summary, "files_failed", len(failed))
    for key in ("files_converted", "pid_files_written", "pdf_files_plotted"):
        _count(summary, key, len(sheets))
    for key, field in (("strict_pairs_checked", "strict_vendor"), ("plots_checked", "plot")):
        need(
            all(v[field] in ("passed", "failed", "not_run") for v in checks.values()), "bad status"
        )
        _count(summary, key, sum(v[field] != "not_run" for v in checks.values()))
    for key in ("total_items_written", "total_relations_written"):
        need(all(type(s[key]) is int and s[key] >= 0 for s in rows), "invalid totals")
        _count(summary, key, sum(s[key] for s in rows))
    files = summary["files_sha256"]
    check_index(files, sheets)
    need(
        set(files) == {p.name for p in checked(out, True).iterdir()}, "extra file or partial output"
    )
    bindings, docs = {}, set()
    for stem, row in sheets.items():
        doc = row["doc_uid"]
        title = row["title_block"]
        sheet = frames[stem][1]
        need(
            isinstance(doc, str)
            and doc.strip()
            and doc.casefold() not in docs
            and row["skipped_items"] == []
            and row["plant"] == plant
            and checks[stem]["strict_vendor"] == checks[stem]["plot"] == "passed"
            and title["drawing_number"] == sheet["number"]
            and title.get("revision") == sheet.get("revision"),
            "invalid or skipped sheet",
        )
        docs.add(doc.casefold())
        verification = row["pid_verification"]
        count = verification["xml_rep_count"]
        for field in (
            "xml_rep_count",
            "a_level_normalized_entities",
            "b_level_cad_entities",
            "b_level_pdf_primitives",
            "b_level_pdf_bytes",
            "b_level_pdf_on_page",
        ):
            need(
                type(verification[field]) is int and verification[field] > 0,
                "missing binding, drawing or plot evidence",
            )
        bindings[stem] = count
    for name, digest in files.items():
        verify_file(out / name, digest)
    for stem, row in sheets.items():
        need(
            pair.compact(read(out / (stem + "_Coverage.json"))) == pair.compact(row),
            "Coverage differs from original receipt",
        )
    return sheets, bindings, sorted(failed)


class Candidate:
    """Read all trials only from the supplied freeze. No history-based selectors."""

    def __init__(self, inventory, digest, candidate):
        self.inventory = read(verify_file(inventory, digest))
        v = self.inventory
        need(v["schema"] == SCHEMA and candidate == v["candidate"], "wrong inventory")
        freeze = self.freeze = read(_reference(v["freeze"]))
        need(
            freeze["commit"] == candidate and _git_tree(candidate) == freeze["tree"], "wrong build"
        )
        self.revision = candidate
        self.plant = freeze["plant"]
        need(
            isinstance(self.plant, str) and self.plant.strip() == self.plant and self.plant,
            "bad plant",
        )
        self.mode = freeze["mode"]
        need(self.mode in ("default", "project", "unconfigured"), "unknown resources")
        self.scope = freeze["scope"]
        self.inputs = freeze["inputs"]
        need(
            isinstance(self.inputs, dict) and len(self.inputs) == len(set(self.inputs.values())),
            "duplicated source material",
        )
        self.stems = sorted({Path(k).stem for k in self.inputs})
        need(
            self.stems
            and all(LABEL.fullmatch(stem) for stem in self.stems)
            and set(self.inputs) == {stem + "." + fmt for stem in self.stems for fmt in FORMATS},
            "missing or unpaired inputs",
        )
        need(
            self.scope == "sample"
            or (
                self.scope == "sq2"
                and len(self.stems) == 92
                and len({row["parent"] for row in freeze["frames"].values()}) == 4
            ),
            "invalid scope",
        )
        self.src = checked(freeze["source"], True)
        self.frames = _frame_index(freeze, self.stems)
        for fmt in FORMATS:
            names = {stem + "." + fmt for stem in self.stems}
            need(names == {p.name for p in checked(self.src / fmt, True).iterdir()}, "input drift")
            for stem in self.stems:
                self.source(stem, fmt)
        self.program, self.probe, self.read_dwg, self.seed = (
            _reference(freeze[k]) for k in ("program", "probe", "reader", "seed")
        )
        need(
            len({self.program, self.probe, self.read_dwg}) == 3
            and len({freeze[k]["sha256"] for k in ("program", "probe", "reader")}) == 3,
            "probe substitution",
        )
        need(
            self.program.name.lower() in ("pid_convert", "pid_convert.exe")
            and self.probe.name.lower() in ("pid193_probe", "pid193_probe.exe")
            and self.read_dwg.name.lower() in ("read257b", "read257b.exe"),
            "unrecognized program or independent probe",
        )
        self.env = {"PID_PLOT_FONTS": str(_resource(freeze["fonts"]))}
        self.symbols = None
        if self.mode != "unconfigured":
            lock = freeze["lock"]
            self.symbols = _symbols(freeze["symbols"], lock)
            self.env.update(OCS_PID_SYM_LOCK=lock["path"], OCS_PID_SYM_LOCK_SHA256=lock["sha256"])
        else:
            need("symbols" not in freeze and "lock" not in freeze, "unexpected library")
        entries = v["trials"]
        need(set(entries) == {f"{n}-{f}" for n in ROUNDS for f in FORMATS}, "incomplete matrix")
        self.trials, self.failed = {}, {}
        for n in ROUNDS:
            for f in FORMATS:
                entry = entries[f"{n}-{f}"]
                self.trials[n, f], self.failed[n, f] = self._trial(entry, n, f)
        roots = {t.root.resolve() for t in self.trials.values()}
        need(len(roots) == len(self.trials), "reused round directory")
        for stem in self.stems:
            titles = {
                pair.compact(t.sheets[stem]["title_block"])
                for t in self.trials.values()
                if stem in t.sheets
            }
            need(len(titles) <= 1, "inconsistent title block")
        if self.mode == "unconfigured":
            need(
                all(not trial.files for trial in self.trials.values()),
                "unconfigured export succeeded",
            )

    def source(self, stem, fmt):
        need(stem in self.stems and fmt in FORMATS, "unexpected input")
        name = stem + "." + fmt
        return verify_file(self.src / fmt / name, self.inputs[name])

    def verify_tools(self):
        for key, path in (("probe", self.probe), ("reader", self.read_dwg)):
            need(_reference(self.freeze[key]) == path, "wrong independent reader")

    def _trial(self, entry, n, fmt):
        root = checked(entry["root"], True)
        driver = read(verify_file(root / "driver.json", entry["driver"]))
        need(
            type(driver["round"]) is int
            and driver["round"] == n
            and driver["format"] == fmt
            and driver["candidate"] == self.revision
            and driver["freeze_sha256"] == self.inventory["freeze"]["sha256"]
            and driver["mode"] == self.mode
            and driver["program_sha256"] == self.freeze["program"]["sha256"],
            "wrong program, release, round, format or library",
        )
        summary = read(verify_file(root / "summary.json", entry["summary"]))
        cmd = [
            self.program,
            self.src / fmt,
            "--plant",
            self.plant,
            "--out",
            root / "out",
            "--seed-pid",
            self.seed,
            "--verify-plot",
            "--summary-json",
            root / "summary.json",
        ]
        if self.symbols:
            cmd += ["--sym-dir", self.symbols]
        need(
            driver["cmd"] == list(map(str, cmd))
            and "args" not in driver
            and driver["extra"] == self.env,
            "driver or resource mismatch",
        )
        verify_file(root / "driver.log", driver["log"])
        sheets, bindings, failed = _summary(
            summary, self.stems, self.plant, self.frames, root / "out", driver["rc"]
        )
        return Trial(root, summary["files_sha256"], bindings, sheets, self.probe), failed
