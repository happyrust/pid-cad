"""Independent capture checks on synthetic files, never on a local project."""
import csv
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from .inventory import run
from .test_inventory import full_sample


def write_json(path, data):
    payload = json.dumps(data, sort_keys=True).encode()
    path.write_bytes(payload)
    return hashlib.sha256(payload).hexdigest()


class CaptureTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        root = Path(work.name)
        self.left, self.right = root / "a.json", root / "b.json"
        self.libraries, self.scope = root / "libraries.json", root / "scope.json"
        self.catalog = root / "catalog.json"
        self.data, self.frozen = full_sample()
        for n, item in enumerate(self.frozen["entries"]):
            item["index"] = (
                {"ItemType": item["kind"], "CatalogItem": item["path"]} if n < 578 else None
            )
            item["stock"] = 913 if n == 1 else 0
        self.frozen["entries"][0]["usage"] += 52270 - 296
        self.labels = {}
        self.inputs = self.libraries, self.scope, self.catalog, self.left, self.right

    def render(self):
        scope = {"first": "First/Symbols", "labels": self.labels,
                 "catalog_sha256": write_json(self.catalog, self.frozen),
                 "libraries_sha256": write_json(self.libraries, self.data)}
        write_json(self.scope, scope)
        for dest in (self.left, self.right):
            run(self.libraries, dest, self.scope, self.catalog)

    def test_identical_reports_must_come_from_distinct_files_and_replay(self):
        from .verify_capture import verify_pair

        self.render()
        result = verify_pair(*self.inputs)
        self.assertEqual(result["counts"]["sources"], 6168)
        self.assertIs(result["approved"], False)
        with self.assertRaises(ValueError):
            verify_pair(*self.inputs[:-1], self.left)
        self.right.write_bytes(self.left.read_bytes() + b" ")
        with self.assertRaises(ValueError):
            verify_pair(*self.inputs)
        altered = json.loads(self.left.read_bytes())
        altered["differences"]["same_path_new_content"] = {}
        for file in (self.left, self.right):
            write_json(file, altered)
        with self.assertRaises(ValueError):
            verify_pair(*self.inputs)

    def test_counts_alone_cannot_prove_first_usage_stock_or_index(self):
        from .verify_capture import verify_pair

        for field, replacement in (("usage", 100), ("stock", 4), ("index", None)):
            with self.subTest(field=field):
                row = self.frozen["entries"][0]
                before = row[field]
                try:
                    row[field] = replacement
                    self.render()
                    with self.assertRaises(ValueError):
                        verify_pair(*self.inputs)
                finally:
                    row[field] = before
                    self.left.unlink(missing_ok=True)
                    self.right.unlink(missing_ok=True)

    def test_equal_reports_with_a_pending_baseline_are_rejected(self):
        from .verify_capture import verify_pair

        self.data["sources"] -= 1
        self.render()
        with self.assertRaises(ValueError):
            verify_pair(*self.inputs)

    def capture(self):
        folder = self.scope.parent
        manifest, inventory = folder / "m.csv", folder / "i.csv"
        extra = folder / "extra.sym"
        extra.write_bytes(b"501")
        standalone = self.data["groups"]["Extra/Set"].pop()
        standalone["path"] = extra.name
        standalone["sha256"] = hashlib.sha256(extra.read_bytes()).hexdigest()
        standalone["id"] = hashlib.sha256(b"Extra/Set\0extra.sym").hexdigest()
        with inventory.open("w", newline="", encoding="utf-8-sig") as stream:
            writer = csv.writer(stream)
            writer.writerow(["Rel", "Name", "KB"])
            writer.writerow(["Extra/Set/extra.sym", "extra.sym", "1"])
        with manifest.open("w", newline="", encoding="utf-8-sig") as stream:
            writer = csv.writer(stream)
            writer.writerow(["Rel", "Ext", "Bytes", "SHA256"])
            for group, items in self.data["groups"].items():
                for item in items:
                    path = f"Capture/{group}/{item['path']}"
                    writer.writerow([path, ".sym", "3", item["sha256"]])
            writer.writerow(["Capture/Sibling/info.xml", ".xml", "15", "1" * 64])
        self.data["groups"]["Extra/Set"].append(standalone)
        self.pins = folder / "pins.json"
        self.freeze(manifest, inventory, extra)
        return manifest, inventory, extra

    def freeze(self, manifest, inventory, extra):
        libraries_pin = hashlib.sha256(json.dumps(self.data, sort_keys=True).encode()).hexdigest()
        catalog_pin = hashlib.sha256(json.dumps(self.frozen, sort_keys=True).encode()).hexdigest()
        scope = {"first": "First/Symbols", "labels": self.labels, "catalog_sha256": catalog_pin,
                 "libraries_sha256": libraries_pin}
        write_json(self.pins, {
            "libraries_sha256": libraries_pin,
            "scope_sha256": hashlib.sha256(json.dumps(scope, sort_keys=True).encode()).hexdigest(),
            "manifest_sha256": hashlib.sha256(manifest.read_bytes()).hexdigest(),
            "inventory_sha256": hashlib.sha256(inventory.read_bytes()).hexdigest(),
            "extra_sha256": hashlib.sha256(extra.read_bytes()).hexdigest(),
            "catalog_sha256": catalog_pin,
        })

    def test_origin_verification_catches_a_replacement_despite_unchanged_totals(self):
        from .verify_capture import verify_capture

        files = self.capture()
        self.render()
        summary = verify_capture(*self.inputs, *files, self.pins)
        self.assertEqual(summary["capture_rows"], [6167, 1])
        self.assertIs(summary["approved"], False)
        manifest, _, extra = files
        extra.write_bytes(b"502")
        self.freeze(*files)
        with self.assertRaises(ValueError):
            verify_capture(*self.inputs, *files, self.pins)
        extra.write_bytes(b"501")
        raw = manifest.read_bytes()
        manifest.write_bytes(raw.replace(b"part-0.sym", b" part-0.sym", 1))
        self.freeze(*files)
        with self.assertRaises(ValueError):
            verify_capture(*self.inputs, *files, self.pins)
        manifest.write_bytes(raw.replace(b"part-1.sym", b"../part-1.sym", 1))
        self.freeze(*files)
        with self.assertRaises(ValueError):
            verify_capture(*self.inputs, *files, self.pins)
        manifest.write_bytes(raw + raw.splitlines(keepends=True)[1])
        self.freeze(*files)
        with self.assertRaises(ValueError):
            verify_capture(*self.inputs, *files, self.pins)

    def test_cli_and_inventory_metadata_are_checked_without_reporting_private_names(self):
        files = self.capture()
        self.render()
        args = [sys.executable, "-B", "-m", "scripts.issue280.verify_capture", "--pins", str(self.pins)]
        for k, f in zip(("libraries", "scope", "catalog", "left", "right",
                         "manifest", "inventory", "extra"), self.inputs + files, strict=True):
            args.extend(["--" + k, str(f)])
        result = subprocess.run(args, cwd=Path(__file__).resolve().parents[2],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0)
        self.assertTrue(result.stdout.strip(), "CLI must print a verification result")
        self.assertEqual(json.loads(result.stdout)["capture_rows"], [6167, 1])
        inventory = files[1]
        inventory.write_bytes(inventory.read_bytes().replace(b",1\r\n", b",9\r\n"))
        self.freeze(*files)
        result = subprocess.run(args, cwd=Path(__file__).resolve().parents[2],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)
        self.assertNotIn(str(inventory.parent), result.stdout + result.stderr)
        self.assertNotIn("extra.sym", result.stdout + result.stderr)

    def test_rejects_misbound_index_even_if_all_counts_stay_fixed(self):
        from .verify_capture import verify_pair

        a, b = self.frozen["entries"][:2]
        a["index"], b["index"] = b["index"], a["index"]
        self.render()
        with self.assertRaises(ValueError):
            verify_pair(*self.inputs)

    def test_rejects_changed_capture_prefix_with_identical_group_path_and_content(self):
        from .verify_capture import verify_capture

        files = self.capture()
        self.render()
        manifest, _, _ = files
        manifest.write_bytes(manifest.read_bytes().replace(b"Capture/", b"Changed/"))
        with self.assertRaises(ValueError):
            verify_capture(*self.inputs, *files, self.pins)

    def test_rejects_same_bytes_with_replaced_types_or_foreign_rules(self):
        from .verify_capture import verify_capture

        files = self.capture()
        rule = {"path": "rule.rul", "role": "rule", "sha256": "a" * 64}
        self.labels["Trial/Symbols"] = dict(revision="1", types=["Label"], resources=[rule])
        self.render()
        with self.assertRaises(ValueError):
            verify_capture(*self.inputs, *files, self.pins)
        self.left.unlink()
        self.right.unlink()
        self.labels.clear()
        self.data["groups"]["Trial/Symbols"][0]["kind"] = "Label"
        self.render()
        with self.assertRaises(ValueError):
            verify_capture(*self.inputs, *files, self.pins)

    def test_pin_consistency_cannot_hide_missing_or_misassigned_auxiliary_index(self):
        from .verify_capture import verify_capture

        files = self.capture()
        manifest, _, _ = files
        with manifest.open("a", newline="", encoding="utf-8") as stream:
            writer = csv.writer(stream)
            writer.writerow(["Capture/First/Symbols/CatalogIndex.xml", ".xml", "125", "a" * 64])
            writer.writerow(["Capture/Trial/Symbols/rules.rul", ".rul", "78", "b" * 64])
        index = {"path": "CatalogIndex.xml", "role": "index", "sha256": "a" * 64}
        rule = {"path": "rules.rul", "role": "rule", "sha256": "b" * 64}
        for left, right in (([], [rule]), ([index, rule], []), ([index], [dict(rule, sha256="c" * 64)]),
                            ([dict(index, role="other")], [rule]), ([index], [rule])):
            with self.subTest(left=left, right=right):
                self.labels = {
                    "First/Symbols": dict(revision=None, types=None, resources=left),
                    "Trial/Symbols": dict(revision=None, types=None, resources=right),
                }
                self.freeze(*files)
                self.render()
                try:
                    if left == [index] and right == [rule]:
                        result = verify_capture(*self.inputs, *files, self.pins)
                        self.assertEqual((result["indexes"], result["direct_resources"]), (1, 2))
                    else:
                        with self.assertRaises(ValueError):
                            verify_capture(*self.inputs, *files, self.pins)
                finally:
                    self.left.unlink(missing_ok=True)
                    self.right.unlink(missing_ok=True)
