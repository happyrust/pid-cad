import hashlib
from pathlib import Path
import tempfile
import unittest

from scripts.shx_audit import audit, local


class FontAudit(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.dirs = []
        for label in ("drawing", "package-1", "fonts", "support"):
            folder = self.root / label
            folder.mkdir()
            self.dirs.append((label, folder))
        self.row = dict(name="example.shx", location="fonts", source="self",
                        version="1", license="fixture", distribution="local-only",
                        sha256=hashlib.sha256(b"test").hexdigest())

    def check_files(self, *rows):
        return audit(["EXAMPLE.shx", "example.SHX"], self.dirs, list(rows))

    def test_missing_then_replaced(self):
        self.assertEqual(self.check_files()["issues"], [["example.shx", "missing"]])
        path = self.root / "fonts" / "Example.Shx"
        path.write_bytes(b"test")
        self.assertEqual(self.check_files()["issues"][0][-1], "unregistered")
        result = self.check_files(self.row)
        self.assertFalse(result["issues"])
        self.assertEqual(result["fonts"][0]["copies"][0]["status"], "local-only")
        self.assertNotIn(str(self.root), str(result))
        path.write_bytes(b"other")
        self.assertEqual(self.check_files(self.row)["issues"][0][-1], "changed")

    def test_priority_and_license_are_per_copy(self):
        for _, folder in reversed(self.dirs):
            (folder / "example.shx").write_bytes(b"test")
        result = self.check_files(self.row)
        self.assertEqual(len(result["issues"]), 3)
        self.assertEqual([c["location"] for c in result["fonts"][0]["copies"]],
                         [label for label, _ in self.dirs])
        (self.root / "drawing" / "example.shx").write_bytes(b"different")
        result = self.check_files(self.row)
        self.assertEqual(result["fonts"][0]["first"], "drawing")
        self.assertIn(["example.shx", "conflict"], result["issues"])

    def test_unknown_unused_and_invalid(self):
        self.assertIn(["example.shx", "fonts", "unused-record"], self.check_files(self.row)["issues"])
        (self.root / "fonts" / "example.shx").write_bytes(b"test")
        result = self.check_files(dict(self.row, distribution="unknown"))
        self.assertEqual(result["issues"][0][-1], "unknown")
        for change in ({"name": "../a.shx"}, {"version": ""}, {"license": None},
                       {"sha256": "short"}, {"distribution": "yes"}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.check_files(dict(self.row, **change))
        with self.assertRaises(ValueError):
            self.check_files(self.row, self.row)

    def test_unsafe_input(self):
        for bad in ("relative", "//example/share", str(self.root / ".." / "other")):
            with self.assertRaises(ValueError):
                local(Path(bad))
        (self.root / "drawing" / "example.shx").mkdir()
        with self.assertRaises(ValueError):
            self.check_files()
