"""Synthetic cases for the read-only #280 inventory."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


def row(group, path, data, kind="PipingComp"):
    return {
        "path": path,
        "kind": kind,
        "id": hashlib.sha256(f"{group}\0{path}".encode()).hexdigest(),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def sample():
    return {
        "sources": 4,
        "different_content": 3,
        "groups": {
            "First/Symbols": [
                row("First/Symbols", " A.sym", b"a"),
                row("First/Symbols", "A.sym", b"b"),
            ],
            "Trial/Symbols": [
                row("Trial/Symbols", "A.sym", b"c"),
                row("Trial/Symbols", "B.sym", b"a"),
            ],
        },
        "conflicts": {"a.sym": sorted(hashlib.sha256(x).hexdigest() for x in (b"b", b"c"))},
    }


def full_sample():
    """Independent #267 denominators with artificial paths, bytes and uses."""
    first = "First/Symbols"
    groups = {first: [], "Trial/Symbols": [], "Extra/Set": []}
    catalogue = {"schema": "autopid.library.v1", "standard_id": "fake", "entries": []}
    for kind, role, total, live in (
        ("PipingComp", "element", 537, 236), ("OPC", "connector", 7, 3),
        ("Label", "label_template", 129, 37), ("SignalRun", "line_style", 21, 7),
        ("ItemNote", "annotation", 33, 13), (None, "placeholder", 1, 0),
    ):
        for j in range(total):
            i = len(groups[first])
            path = f"part-{i}.sym"
            data = str(i).encode()
            groups[first].append(row(first, path, data, kind))
            catalogue["entries"].append(dict(row("fake", path, data, kind), role=role,
                                               usage=int(j < live), stock=int(j >= live)))
    for i in range(728, 6168):
        group = "Trial/Symbols" if i < 2833 else "Extra/Set"
        path = f"part-{i - 728}.sym"
        groups[group].append(row(group, path, str(i % 2833).encode()))
    conflicts = {f"part-{i}.sym": sorted([groups[first][i]["sha256"],
                                          groups["Trial/Symbols"][i]["sha256"]])
                 for i in range(728)}
    manifest = {"groups": groups, "sources": 6168, "different_content": 2833, "conflicts": conflicts}
    return manifest, catalogue


class InventoryTests(unittest.TestCase):
    def test_counts_source_identities_separately_from_content(self):
        from .inventory import audit

        report = audit(sample())
        self.assertEqual(report["counts"], {"sources": 4, "different_content": 3, "libraries": 2})
        self.assertEqual([s["path"] for s in report["sources"]], [" A.sym", "A.sym", "A.sym", "B.sym"])
        self.assertIs(report["approved"], False)

    def test_rejects_untraceable_records_and_does_not_trust_totals(self):
        from .inventory import audit

        for key, value in (("id", "0" * 64), ("sha256", "bad"), ("kind", 1),
                           ("path", "../A.sym"), ("path", "A.png"), ("path", "x\\A.sym"),
                           ("approved", True)):
            data = sample()
            item = data["groups"]["First/Symbols"][0]
            if key == "path":
                item.update(row("First/Symbols", value, b"a"))
            else:
                item[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                audit(data)
        data = sample()
        items = data["groups"]["First/Symbols"]
        items.append(items[0])
        with self.assertRaises(ValueError):
            audit(data)
        for field in ("sources", "different_content"):
            data = sample()
            data[field] += 1
            self.assertEqual(audit(data)["incorrect_totals"], [field])
            data[field] = True
            with self.assertRaises(ValueError):
                audit(data)

    def test_conflicts_aliases_and_moves_have_independent_groupings(self):
        from .inventory import audit

        data = sample()
        data["groups"]["Extra/Set"] = [
            row("Extra/Set", "a.sym", b"d"),
            row("Extra/Set", "sub/A.sym", b"b"),
            row("Extra/Set", "sub/ X.sym", b"e"),
            row("Extra/Set", " X.sym", b"f"),
            row("Extra/Set", "sub/B.sym", b"a", "Instrument"),
        ]
        result = audit(data)
        diffs = result["differences"]
        self.assertEqual(list(diffs["same_path_new_content"]), ["A.sym"])
        self.assertEqual(list(diffs["folded_path_conflicts"]), ["a.sym"])
        self.assertIn(" X.sym", [r["path"] for r in result["sources"]])
        self.assertEqual(list(diffs["same_name_new_content"]), [" x.sym", "a.sym"])
        a, b = (hashlib.sha256(x).hexdigest() for x in (b"a", b"b"))
        self.assertEqual(list(diffs["same_content_new_name"]), [a])
        self.assertEqual(set(diffs["same_content_new_path"]), {a, b})
        self.assertEqual(list(diffs["kind_disagreement"]), [a])
        self.assertEqual(len(diffs["folded_path_conflicts"]["a.sym"]), 3)
        self.assertEqual(result["legacy"]["changed_keys"], ["a.sym"])
        self.assertEqual(result["legacy"]["reported"], data["conflicts"])
        self.assertEqual(audit(sample())["legacy"]["changed_keys"], [])
        data["conflicts"] = {"a.sym": ["bad", "bad"]}
        with self.assertRaises(ValueError):
            audit(data)

    def test_types_and_resources_are_scoped_to_the_named_revision(self):
        from .inventory import audit

        data = sample()
        extra = "Extra/Set"
        data["groups"][extra] = [
            row(extra, "blank.sym", b"blank", None),
            row(extra, "empty.sym", b"empty", "  "),
            row(extra, "other.sym", b"other", "Custom"),
            row(extra, "note.sym", b"note", "ItemNote"),
        ]
        rule = {"path": "rules.rul", "sha256": "a" * 64, "role": "rule"}
        labels = {
            "First/Symbols": {"revision": "A", "types": ["PipingComp"], "resources": [rule]},
            "Trial/Symbols": {"revision": "B", "types": [], "resources": []},
            extra: {"revision": None, "types": None, "resources": None},
        }
        result = audit(data, labels)
        libraries = result["libraries"]
        first, trial = libraries["First/Symbols"], libraries["Trial/Symbols"]
        self.assertEqual(first["revision"], "A")
        self.assertEqual(first["resources"], [rule])
        self.assertEqual(first["status"], {"declared": 2})
        self.assertEqual(trial["resources"], [])
        self.assertEqual(trial["status"], {"missing_dependency": 2})
        self.assertIsNone(libraries[extra]["resources"])
        self.assertIsNone(libraries[extra]["revision"])
        self.assertEqual(libraries[extra]["status"], {"missing_kind": 2, "unsupported": 1, "unverified": 1})
        self.assertEqual(libraries[extra]["roles"], {"annotation": 1, "unknown": 3})
        self.assertEqual(result["counts"]["sources"], 8)
        self.assertIs(result["approved"], False)
        self.assertIsNone(audit(sample())["libraries"]["Trial/Symbols"]["types"])
        for bad in ({"B": labels[extra]}, {"Trial/Symbols": dict(trial, approved=True)},
                    {extra: dict(labels[extra], resources=[rule, rule])},
                    {extra: dict(labels[extra], types=["PipingComp", "PipingComp"])},
                    {extra: dict(labels[extra], resources=[dict(rule, path="X.sym")])}):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                audit(data, bad)

    def test_first_library_comparison_keeps_replacements_and_case_collisions_visible(self):
        from .inventory import audit

        data = sample()
        group = "Trial/Symbols"
        data["groups"][group] += [
            row(group, "a.sym", b"b"), row(group, " A.sym", b"a", "Label")
        ]
        report = audit(data, first="First/Symbols")
        diff = report["libraries"][group]["vs_first"]
        self.assertEqual(diff, {"added": ["B.sym", "a.sym"], "absent": [],
                                "content_changed": ["A.sym"], "kind_changed": [" A.sym"],
                                "identical": 0})
        self.assertEqual(report["libraries"][group]["case_collisions"], [["A.sym", "a.sym"]])
        self.assertEqual(report["libraries"]["First/Symbols"]["vs_first"]["identical"], 2)
        copy = json.loads(json.dumps(data))
        copy["groups"][group].reverse()
        self.assertEqual(audit(copy, first="First/Symbols"), report)
        self.assertIsNone(audit(data)["libraries"][group]["vs_first"])
        with self.assertRaises(ValueError):
            audit(data, first="Unknown")

    def test_frozen_catalogue_identity_and_usage_are_checked_separately(self):
        from .inventory import check_first

        data, catalog = full_sample()
        first = data["groups"]["First/Symbols"]
        result = check_first(first, catalog)
        self.assertTrue(result["matches"])
        self.assertEqual(result["usage"], {"on_drawing": 296, "sample": 431, "excluded": 1})
        first[0]["sha256"] = "a" * 64
        first[1]["kind"] = "OPC"
        result = check_first(first, catalog)
        self.assertFalse(result["matches"])
        self.assertEqual(result["differences"]["content_changed"], ["part-0.sym"])
        self.assertEqual(result["differences"]["kind_changed"], ["part-1.sym"])
        data, catalog = full_sample()
        first = data["groups"]["First/Symbols"]
        entries = catalog["entries"]
        entries[236]["usage"] = 1
        self.assertFalse(check_first(first, catalog)["matches"])
        entries[0]["usage"] = 0
        entries[-1]["usage"] = 1
        with self.assertRaises(ValueError):
            check_first(first, catalog)
        entries[-1]["usage"] = 0
        entries[0]["usage"] = True
        with self.assertRaises(ValueError):
            check_first(first, catalog)
        entries[0]["usage"] = 0
        entries.append(entries[0])
        with self.assertRaises(ValueError):
            check_first(first, catalog)

    def test_auxiliary_changes_and_kind_dependencies_do_not_change_the_symbol_counts(self):
        from .inventory import audit

        def asset(path, value, role):
            return dict(path=path, sha256=value * 64, role=role)

        first = [asset("A.xml", "1", "index"), asset("B.rul", "2", "rule")]
        trial = [asset("A.xml", "3", "index"), asset("C.rul", "4", "rule")]
        labels = {
            "First/Symbols": dict(revision="1", types=["PipingComp"], resources=first),
            "Trial/Symbols": dict(revision="2", types=["Vessel"], resources=trial),
        }
        result = audit(sample(), labels, first="First/Symbols")
        studied = result["libraries"]["Trial/Symbols"]
        self.assertEqual(studied["resources_vs_first"], {
            "added": ["C.rul"], "absent": ["B.rul"], "content_changed": ["A.xml"],
            "role_changed": [], "identical": 0,
        })
        self.assertEqual(studied["types_vs_first"], {"added": ["Vessel"], "absent": ["PipingComp"]})
        self.assertEqual(result["counts"]["sources"], 4)
        self.assertEqual(result["counts"]["different_content"], 3)
        labels["First/Symbols"]["resources"] = None
        studied = audit(sample(), labels, first="First/Symbols")["libraries"]["Trial/Symbols"]
        self.assertIsNone(studied["resources_vs_first"])
        self.assertEqual(studied["status"], {"missing_dependency": 2})

    def test_legacy_subset_is_expected_but_unknown_claims_stay_visible(self):
        from .inventory import audit

        data = sample()
        data["groups"]["Other/Set"] = [row("Other/Set", "a.sym", b"d")]
        extra = audit(data)["legacy"]
        self.assertEqual(extra["unsubstantiated"], {})
        self.assertEqual(extra["additional"], {"a.sym": [hashlib.sha256(b"d").hexdigest()]})
        data["conflicts"]["orphan.sym"] = ["0" * 64, "1" * 64]
        actual = audit(data)["legacy"]
        self.assertEqual(actual["unsubstantiated"], {"orphan.sym": ["0" * 64, "1" * 64]})
        self.assertEqual(actual["reported"], data["conflicts"])

    def test_review_lists_keep_unknowns_separate_from_confirmed_absence(self):
        from .inventory import audit

        data = sample()
        group = "Trial/Symbols"
        entries = data["groups"][group]
        entries[0]["kind"] = None
        entries[1]["kind"] = "NewKind"
        result = audit(data, {group: dict(revision="B", types=[], resources=[])})
        self.assertEqual(result["reported_counts"], {"sources": 4, "different_content": 3})
        self.assertEqual(result["review"]["missing_kind"], [entries[0]["id"]])
        self.assertEqual(result["review"]["unsupported"], [entries[1]["id"]])
        self.assertEqual(result["review"]["missing_dependency"], [])
        self.assertEqual(result["review"]["unverified_resources"], ["First/Symbols"])
        self.assertEqual(result["review"]["unverified_revision"], ["First/Symbols"])
        self.assertEqual(len(result["review"]["unverified"]), 2)


class FileTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.source = root / "libraries.json"
        self.catalog = root / "catalog.json"
        self.scope = root / "scope.json"
        self.output = root / "result.json"
        self.source.write_text(json.dumps(sample()), encoding="utf8")

    def test_offline_report_retains_mismatches_without_claiming_verification(self):
        from .inventory import run

        original = self.source.read_bytes()
        self.assertFalse(run(self.source, self.output))
        result = json.loads(self.output.read_bytes())
        self.assertEqual(result["target_differences"], {"sources": -6164, "different_content": -2830})
        self.assertIsNone(result["first_check"])
        self.assertFalse(result["approved"])
        self.assertEqual(self.source.read_bytes(), original)
        self.assertEqual(result["inputs"], {"libraries": hashlib.sha256(original).hexdigest()})

    def test_snapshot_pins_and_first_scope_at_full_scale(self):
        from .inventory import run

        data, catalog = full_sample()
        self.source.write_text(json.dumps(data), encoding="utf8")
        self.catalog.write_text(json.dumps(catalog), encoding="utf8")
        scope = {
            "libraries_sha256": hashlib.sha256(self.source.read_bytes()).hexdigest(),
            "first": "First/Symbols",
            "catalog_sha256": hashlib.sha256(self.catalog.read_bytes()).hexdigest(),
            "labels": {"First/Symbols": {"revision": "A", "types": None, "resources": None}},
        }
        self.scope.write_text(json.dumps(scope), encoding="utf8")
        self.assertTrue(run(self.source, self.output, self.scope, self.catalog))
        result = json.loads(self.output.read_bytes())
        self.assertEqual(result["target_differences"], {})
        self.assertEqual(result["legacy"]["changed_keys"], [])
        self.assertEqual(result["libraries"]["First/Symbols"]["revision"], "A")
        self.assertTrue(result["first_check"]["matches"])
        self.assertFalse(result["approved"])
        repeat = self.output.with_name("repeat.json")
        self.assertTrue(run(self.source, repeat, self.scope, self.catalog))
        self.assertEqual(repeat.read_bytes(), self.output.read_bytes())
        for file in (self.source, self.catalog):
            previous = file.read_bytes()
            file.write_bytes(previous + b" ")
            failed = self.output.with_name("failed.json")
            with self.assertRaises(ValueError):
                run(self.source, failed, self.scope, self.catalog)
            self.assertFalse(failed.exists())
            file.write_bytes(previous)
        with self.assertRaises(ValueError):
            run(self.source, failed, None, self.catalog)

    def test_refuses_duplicate_keys_overwrite_and_checkout_output(self):
        from .inventory import run

        bad = json.dumps(sample()).replace('{"sources":', '{"sources": 0, "sources":')
        self.source.write_text(bad, encoding="utf8")
        with self.assertRaises(ValueError):
            run(self.source, self.output)
        self.assertFalse(self.output.exists())
        self.source.write_text(json.dumps(sample()), encoding="utf8")
        self.output.write_bytes(b"kept")
        with self.assertRaises(FileExistsError):
            run(self.source, self.output)
        self.assertEqual(self.output.read_bytes(), b"kept")
        with self.assertRaises(ValueError):
            run(self.source, Path(__file__))
        with self.assertRaises(ValueError):
            run(self.source, self.source)

    def test_cli_separates_pending_from_invalid_and_keeps_details_private(self):
        command = [sys.executable, "-B", str(Path(__file__).with_name("inventory.py")),
                   "--libraries", str(self.source), "--out", str(self.output)]
        pending = subprocess.run(command, capture_output=True, text=True)
        self.assertEqual(pending.returncode, 1)
        self.assertIn("pending", pending.stdout)
        self.assertNotIn("First", pending.stdout)
        before = self.output.read_bytes()
        invalid = subprocess.run(command, capture_output=True, text=True)
        self.assertEqual(invalid.returncode, 2)
        self.assertNotIn(str(self.source.parent), invalid.stderr + invalid.stdout)
        self.assertEqual(self.output.read_bytes(), before)

    def test_full_scale_false_legacy_claim_cannot_pass_on_counts_alone(self):
        from .inventory import run

        data, catalog = full_sample()
        data["conflicts"]["orphan.sym"] = ["2" * 64, "3" * 64]
        self.source.write_text(json.dumps(data), encoding="utf8")
        self.catalog.write_text(json.dumps(catalog), encoding="utf8")
        scope = {"libraries_sha256": hashlib.sha256(self.source.read_bytes()).hexdigest(),
                 "first": "First/Symbols", "labels": {},
                 "catalog_sha256": hashlib.sha256(self.catalog.read_bytes()).hexdigest()}
        self.scope.write_text(json.dumps(scope), encoding="utf8")
        self.assertFalse(run(self.source, self.output, self.scope, self.catalog))
        result = json.loads(self.output.read_bytes())
        self.assertEqual(result["pending"], ["legacy_conflicts"])
        self.assertEqual(list(result["legacy"]["unsubstantiated"]), ["orphan.sym"])
        self.assertEqual(result["target_differences"], {})
        self.assertTrue(result["first_check"]["matches"])

    def test_comparison_pairs_only_exact_library_names_and_keeps_old_revision(self):
        from .inventory import run

        old_file = self.source.with_name("old.json")
        old_scope = self.scope.with_name("old-scope.json")
        old_file.write_bytes(self.source.read_bytes())
        old = sample()
        new = sample()
        first = "First/Symbols"
        new["groups"][first][1] = row(first, "A.sym", b"replacement", "Label")
        new["groups"].pop("Trial/Symbols")
        new["groups"]["trial/Symbols"] = [row("trial/Symbols", "B.sym", b"a")]
        new["sources"] = 3
        new["different_content"] = 2
        new["conflicts"] = {}
        self.source.write_text(json.dumps(new), encoding="utf8")
        for file, scope, rev in ((old_file, old_scope, "R1"), (self.source, self.scope, "R2")):
            resource = dict(role="rule", path="r.rul", sha256=rev[-1] * 64)
            labels = {first: dict(revision=rev, types=["Label"] if rev == "R2" else [],
                                  resources=[resource])}
            binding = dict(libraries_sha256=hashlib.sha256(file.read_bytes()).hexdigest(),
                           first=first, labels=labels, catalog_sha256=None)
            scope.write_text(json.dumps(binding), encoding="utf8")
        self.assertFalse(run(self.source, self.output, self.scope,
                             previous=old_file, previous_scope=old_scope))
        delta = json.loads(self.output.read_bytes())["version_changes"]
        self.assertEqual(delta["added"], ["trial/Symbols"])
        self.assertEqual(delta["absent"], ["Trial/Symbols"])
        diff = delta["common"][first]
        self.assertEqual(diff["revision"], ["R1", "R2"])
        self.assertEqual(diff["symbols"]["content_changed"], ["A.sym"])
        self.assertEqual(diff["symbols"]["kind_changed"], ["A.sym"])
        self.assertEqual(diff["resources"]["content_changed"], ["r.rul"])
        self.assertEqual(diff["types"]["added"], ["Label"])
        self.assertEqual(old, json.loads(old_file.read_bytes()))
        failed = self.output.with_name("failed.json")
        with self.assertRaises(ValueError):
            run(self.source, failed, self.scope, previous=old_file, previous_scope=self.scope)
        with self.assertRaises(ValueError):
            run(self.source, failed, previous_scope=old_scope)

    def test_nonstandard_json_and_invalid_windows_paths_are_rejected(self):
        from .inventory import run

        data = sample()
        for path in ("secret\tname.sym", "bad\npath.sym", "bad\rpath.sym"):
            data["groups"]["First/Symbols"][0] = row("First/Symbols", path, b"a")
            self.source.write_text(json.dumps(data), encoding="utf8")
            with self.subTest(path=path), self.assertRaises(ValueError):
                run(self.source, self.output)
            self.assertFalse(self.output.exists())

        manifest, catalog = full_sample()
        catalog["ignored"] = float("nan")
        self.source.write_text(json.dumps(manifest), encoding="utf8")
        self.catalog.write_text(json.dumps(catalog), encoding="utf8")
        binding = dict(first="First/Symbols", labels={},
                       libraries_sha256=hashlib.sha256(self.source.read_bytes()).hexdigest(),
                       catalog_sha256=hashlib.sha256(self.catalog.read_bytes()).hexdigest())
        self.scope.write_text(json.dumps(binding), encoding="utf8")
        with self.assertRaises(ValueError):
            run(self.source, self.output, self.scope, self.catalog)
        self.assertFalse(self.output.exists())

    def test_same_revision_with_different_bytes_is_flagged_for_review(self):
        from .inventory import run

        previous = self.source.with_name("prev.json")
        previous.write_bytes(self.source.read_bytes())
        prior = self.scope.with_name("prior.json")
        first = "First/Symbols"
        new = sample()
        new["groups"][first][0] = row(first, " A.sym", b"new")
        new["different_content"] = 4
        self.source.write_text(json.dumps(new), encoding="utf8")
        for file, dest in ((previous, prior), (self.source, self.scope)):
            labels = {first: dict(revision="1", types=[], resources=[])}
            dest.write_text(json.dumps(dict(first=first, labels=labels, catalog_sha256=None,
                                             libraries_sha256=hashlib.sha256(file.read_bytes()).hexdigest())),
                            encoding="utf8")
        run(self.source, self.output, self.scope, previous=previous, previous_scope=prior)
        result = json.loads(self.output.read_bytes())
        self.assertEqual(result["version_changes"]["same_revision_drift"], [first])
        self.assertIn("same_revision_drift", result["pending"])
        self.assertEqual(result["version_changes"]["common"][first]["symbols"]["content_changed"],
                         [" A.sym"])

    def test_invalid_inputs_are_rejected_before_writing(self):
        from .inventory import run

        with self.assertRaises(ValueError):
            run(self.source, self.output.parent / ".." / self.output.name)
        self.assertFalse(self.output.exists())
        with self.assertRaises(ValueError):
            run(self.source, self.output.with_name("result.json:metadata"))
        (self.output.parent / ".git").mkdir()
        with self.assertRaises(ValueError):
            run(self.source, self.output.parent / ".git" / "private.json")
