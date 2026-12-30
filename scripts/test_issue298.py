"""Black-box tests for the local #298 handoff check."""
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path

TOOL = Path(__file__).with_name("issue298.py")
BASE = "54797529ef6d83a124477365921fb6c7d210457b"
INDEX = "aa6cc30438c5480029a409fc20f99906cd112a5ab2a864d11bbfc59f6e643d07"


class CommandTest(unittest.TestCase):
    def check_cli(self, *args, code=0):
        result = subprocess.run(
            [sys.executable, "-B", str(TOOL), *args],
            capture_output=True, encoding="utf-8",
        )
        self.assertEqual(result.returncode, code, result.stderr or result.stdout[:1200])
        self.assertEqual(result.stderr, "")
        return json.loads(result.stdout)


class HandoffTest(CommandTest):
    def test_repository_is_pinned_and_cannot_approve_a_release(self):
        report = self.check_cli("repo", BASE)
        self.assertEqual(report["commit"], BASE)
        self.assertEqual(report["distribution"], "unverified")
        self.assertIn("assets/pid-fonts/Inter-LICENSE.txt", report["notices"])
        self.assertEqual(report["licenses"]["opencadkernel-constraints"], "LGPL-2.1-or-later")
        self.assertIsNone(report["licenses"]["OpenCADStudio"])
        self.assertEqual(report["package"], "unexamined")

    def test_static_inputs_differentiate_packaging_and_embedded_assets(self):
        report = self.check_cli("repo", BASE)
        self.assertEqual(report["tree"], "f83d00ab672337b979f628f66d236abefafa8959")
        self.assertEqual(report["lock_counts"], {"git": 21, "registry": 916, "path": 71})
        self.assertEqual(report["wix_files"],
                         ["OpenCADStudio.exe", "dwg.ico", "dwg_thumbnailer_win.dll", "dxf.ico"])
        self.assertTrue(report["gpl_rtf_words_match"])
        self.assertEqual(report["appstream_project_license"], "GPL-3.0-or-later")
        self.assertEqual(report["desktop_bin"], "autopid")
        self.assertEqual(len(report["embedded_lff"]), 27)
        self.assertEqual(report["font_table_matches"], 9)
        self.assertEqual(report["lff_unresolved"],
                         ["cyrillic_ii.lff", "ltypeshp.lff", "symbol.lff", "unicode.lff"])
        self.assertIn("CC BY-SA 4.0", report["color_book"])
        self.assertEqual(report["sibling_pins"]["iced"], "23604ff22ab0aad9e00b9327cb7b8546ed84db39")
        self.assertEqual(report["sibling_pins"]["cryoglyph"], "53ba3e879539d19ed8162942126a977ec896cc3b")
        self.assertEqual(report["sibling_pins"]["bevy"], "e8b3598ff5e5ec40e8ba84edd5750a1c0e4d4e59")
        self.assertTrue(report["windows_name_mismatch"])
        self.assertEqual(report["plugin_lock_counts"], {"git": 2, "path": 2, "registry": 319})
        old = self.check_cli("repo", "075d2f77181a685d80a967e5969c9843daff4ca9")
        self.assertEqual(old["notices"], report["notices"])
        self.assertNotEqual(old["tree"], report["tree"])

    def test_unpinned_names_and_unknown_modes_do_not_leak_arguments(self):
        for args in [("repo", "HEAD"), ("repo", "0" * 40), ("private-file", BASE), ()]:
            with self.subTest(mode=args[:1]):
                self.assertEqual(self.check_cli(*args, code=2),
                                 {"distribution": "unverified", "error": "invalid-input"})

    def test_index_binds_build_inputs_and_exposes_lock_scope(self):
        index = self.check_cli("index", BASE)
        self.assertEqual(index["project"]["Cargo.lock"],
                         "e5701c5c80b970c3318e2c57781da17efb6d0332d8117d7d9a740f625392e81e")
        for entry in ["src/main.rs", "scripts/build-autopid.ps1", ".cargo/config.toml",
                      "src/ui/style/pid_fonts.rs", "build.rs", "crates/ocs_plugin_api/build.rs",
                      "assets/fonts/symbol.lff", "web/discussions.json", "i18n.toml"]:
            self.assertIn(entry, index["project"])
        self.assertNotIn("scripts/issue298.py", index["project"])
        self.assertEqual(len(index["git_packages"]), 21)
        self.assertEqual(index["git_packages"]["oxidized-mdf@0.3.1"],
                         "b89a1ee862a4607422168d1a860b5a79b64d5147")
        self.assertEqual(len(index["registry_packages"]), 916)
        self.assertEqual(len(index["path_packages"]), 71)
        self.assertEqual(index["distribution"], "unverified")

    def test_source_reads_the_reviewed_project_files_and_no_external_roots(self):
        index = self.check_cli("index", BASE)
        self.assertTrue(any(k.startswith("docs/wiki/sysvars/") for k in index["project"]))
        self.assertRegex(index["index_sha256"], r"^[0-9a-f]{64}$")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "LICENSE").write_bytes(b"wrong license")
            (root / "private-client-note").write_bytes(b"private")
            (root / "assets").mkdir()
            (root / "assets/private-font.ttf").write_bytes(b"unlisted")
            (root / "packaging/windows").mkdir(parents=True)
            (root / "packaging/windows/AppIcon.ico").write_bytes(b"generated")
            report = self.check_cli("source", BASE, tmp, code=1)
            self.assertEqual(report["changed"], 1)
            self.assertEqual(report["extra_inputs"], 2)
            self.assertNotIn("private-font", json.dumps(report))
            self.assertEqual(report["missing"], len(index["project"]) - 1)
            self.assertEqual(report["index_sha256"], index["index_sha256"])
            self.assertEqual(report["distribution"], "unverified")
            self.assertNotIn(tmp, json.dumps(report))
            self.assertNotIn("private-client", json.dumps(report))

    def test_real_build_entry_and_source_generators_are_indexed(self):
        index = self.check_cli("index", BASE)
        project = index["project"]
        self.assertEqual(index["index_sha256"], INDEX)
        self.assertTrue(".github/workflows/pid-release.yml" in project)
        self.assertTrue(".github/ci/iced-wgpu-30.patch" in project)
        self.assertTrue(".github/ci/cryoglyph-wgpu-30.patch" in project)
        self.assertTrue(any(k.startswith(".github/actions/checkout-fork-deps/") for k in project))
        self.assertIn("scripts/pid-platform/gen_pid_tokens.py", project)
        self.assertIn("docs/wiki/sysvars/AFLAGS.md", project)
        self.assertIn("docs/automation/batch-bindings.md", project)
        self.assertFalse(any(k.endswith(".pen") for k in project))


def digest(data):
    return hashlib.sha256(data).hexdigest()


class DeliveryTest(CommandTest):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.zip = self.folder / "private-name.zip"
        self.receipt = self.folder / "local.json"

    def verify(self, expected=1):
        report = self.check_cli("verify", self.receipt, self.zip, code=expected)
        self.assertEqual(report["distribution"], "unverified")
        self.assertNotIn("private", json.dumps(report))
        return report

    def test_exe_by_itself_does_not_cover_a_delivery(self):
        data = b"synthetic program"
        with zipfile.ZipFile(self.zip, "w") as target:
            target.writestr("autopid.exe", data)
        self.receipt.write_text(json.dumps({
            "commit": BASE, "tree": "f83d00ab672337b979f628f66d236abefafa8959",
            "package_sha256": digest(self.zip.read_bytes()),
            "index_sha256": "0" * 64,
            "files": {"autopid.exe": {"role": "program", "sha256": digest(data),
                                      "review": "pending"}},
        }))
        report = self.verify()
        self.assertIn("incomplete-roles", report["issues"])
        self.assertIn("unreviewed-file", report["issues"])
        self.assertIn("source-mismatch", report["issues"])

    def test_names_roles_and_digests_must_be_unambiguous(self):
        with zipfile.ZipFile(self.zip, "w") as z:
            z.writestr("private.txt", b"safe")
        good = {
            "commit": BASE, "tree": "f83d00ab672337b979f628f66d236abefafa8959",
            "package_sha256": digest(self.zip.read_bytes()), "index_sha256": "0" * 64,
            "files": {"private.txt": {"role": "program", "sha256": digest(b"safe"),
                                      "review": "pending"}},
        }
        bad = [dict(good, files=[]), dict(good, commit="HEAD"), dict(good, tree=True),
               dict(good, package_sha256=1), dict(good, local_path="private"),
               dict(good, files={"a": {"role": "untrusted"}})]
        for case in bad:
            self.receipt.write_text(json.dumps(case))
            self.verify(expected=2)
        self.receipt.write_text('{"files": {}, ' + json.dumps(good)[1:])
        self.verify(expected=2)

    def bundle(self, modify=None, omit=(), extra=None):
        reference = {
            "gpl": "LICENSE", "inter": "assets/pid-fonts/Inter-LICENSE.txt",
            "jetbrains": "assets/pid-fonts/JetBrainsMono-OFL.txt",
            "authors": "assets/pid-fonts/JetBrainsMono-AUTHORS.txt",
            "phosphor": "assets/icons/ui/LICENSE-phosphor.txt",
            "mpl": "vendor/opencadkernel/LICENSE",
            "lgpl": "vendor/opencadkernel/crates/opencadkernel-constraints/LICENSE",
            "ssi-mit": "vendor/opencadkernel/crates/opencadkernel-ssi/LICENSE-MIT",
            "ssi-apache": "vendor/opencadkernel/crates/opencadkernel-ssi/LICENSE-APACHE",
        }
        files = {role: (TOOL.parents[1] / path).read_bytes() for role, path in reference.items()}
        files.update({
            "program": b"synthetic opaque bytes",
            "source-access": f"Local retrieval example {BASE} {INDEX}".encode(),
            "third-party": b"Synthetic component record. CC BY-SA 4.0",
            "changes": f"Modified example 2026-12-31 {BASE}".encode(),
            "build": b"Example build steps", "install": b"Example install steps",
        })
        files.update(modify or {})
        manifest = {}
        with zipfile.ZipFile(self.zip, "w", compression=zipfile.ZIP_DEFLATED) as target:
            for role, content in files.items():
                if role in omit:
                    continue
                name = "autopid.exe" if role == "program" else f"notices/{role}.txt"
                target.writestr(name, content)
                manifest[name] = {"sha256": digest(content), "role": role, "review": "reviewed"}
            if extra is not None:
                if isinstance(extra, str) and "\\" in extra:
                    # Windows normalizes constructor arguments before writing.
                    literal = zipfile.ZipInfo("placeholder")
                    literal.filename = extra
                    extra = literal
                target.writestr(extra, b"unlisted")
        record = {
            "commit": BASE, "tree": "f83d00ab672337b979f628f66d236abefafa8959",
            "index_sha256": INDEX,
            "package_sha256": digest(self.zip.read_bytes()), "files": manifest,
        }
        self.receipt.write_text(json.dumps(record), encoding="utf8")
        return record

    def test_rehashed_substituted_notice_still_fails(self):
        self.bundle(modify={"gpl": b"GNU GENERAL PUBLIC LICENSE Version 3"})
        self.assertIn("notice-mismatch", self.verify()["issues"])

    def test_matching_synthetic_bytes_have_no_release_authority(self):
        self.bundle()
        result = self.verify(expected=0)
        self.assertEqual(result["package"], "matched-evidence-only")
        self.assertEqual(result["rebuild"], "unverified")
        self.assertEqual(result["lff_unresolved_count"], 4)
        self.assertEqual(result["issues"], [])

    def test_duplicate_unsafe_or_non_regular_zip_members_rejected(self):
        link = zipfile.ZipInfo("private-link")
        link.create_system = 3
        link.external_attr = 0o120777 << 16
        with warnings.catch_warnings():
            warnings.filterwarnings("ignore", message="Duplicate name:")
            for extra in ["autopid.exe", "AUTOPID.EXE", "../private", "X" + ":/private",
                          "/private", "private\\x", "con.txt", "alias. ", link]:
                with self.subTest(member=str(extra)):
                    self.bundle(extra=extra)
                    self.verify(expected=2)

    def test_unlisted_or_rejected_files_and_unrelated_receipts_fail(self):
        self.bundle(extra="private.bin")
        self.assertIn("file-list-mismatch", self.verify()["issues"])
        self.bundle(omit={"mpl"})
        self.assertIn("incomplete-roles", self.verify()["issues"])
        record = self.bundle()
        record["files"]["autopid.exe"]["review"] = "rejected"
        record["package_sha256"] = "9" * 64
        record["tree"] = "1" * 40
        record["files"]["autopid.exe"]["sha256"] = "0" * 64
        self.receipt.write_text(json.dumps(record))
        self.assertEqual(set(self.verify()["issues"]), {
            "source-mismatch", "package-mismatch", "file-mismatch", "unreviewed-file",
        })

    def test_receipt_cannot_label_blank_or_stale_text_as_evidence(self):
        self.bundle(modify={"build": b"  \n", "changes": b"Wrong project 2023-02-04",
                            "source-access": BASE.encode(), "install": b"\x00binary",
                            "third-party": b""})
        self.assertTrue({"missing-text", "change-reference", "access-reference"}
                        <= set(self.verify()["issues"]))

    def test_multiple_programs_and_unapproved_resource_types_do_not_pass(self):
        record = self.bundle(extra="private.dll")
        record["files"]["private.dll"] = {"role": "program", "sha256": digest(b"unlisted"),
                                          "review": "reviewed"}
        self.receipt.write_text(json.dumps(record))
        self.assertIn("ambiguous-role", self.verify()["issues"])
        record["files"]["private.dll"]["role"] = "resource"
        self.receipt.write_text(json.dumps(record))
        self.assertIn("unsupported-file", self.verify()["issues"])

    def test_artifact_checks_original_bytes_and_rebuild_separately(self):
        native = self.folder / "private-installer.msi"
        rebuilt = self.folder / "private-copy.msi"
        native.write_bytes(b"opaque candidate")
        rebuilt.write_bytes(b"other build")
        expected = digest(native.read_bytes())
        report = self.check_cli("artifact", BASE, native, expected, rebuilt, code=1)
        self.assertEqual(report["artifact"], "match")
        self.assertEqual(report["rebuild_bytes"], "different")
        self.assertEqual(report["distribution"], "unverified")
        self.assertEqual(report["package"], "unexamined")
        self.assertNotIn("private", json.dumps(report))
        self.assertEqual(self.check_cli("artifact", BASE, native, expected)["rebuild_bytes"],
                         "not-provided")
        self.assertEqual(self.check_cli("artifact", BASE, native, "a" * 64, code=1)["artifact"],
                         "mismatch")
        rebuilt.write_bytes(native.read_bytes())
        self.assertEqual(self.check_cli("artifact", BASE, native, expected, rebuilt)["rebuild_bytes"],
                         "equal")
        self.check_cli("artifact", BASE, native, expected, native, code=2)
        self.check_cli("artifact", "0" * 40, native, expected, code=2)

    def test_calendar_dates_and_access_references_cannot_be_placeholders(self):
        self.bundle(modify={
            "changes": f"{BASE} 2026-02-30".encode(),
            "source-access": f"{BASE} {INDEX}0".encode(),
            "third-party": b"test",
        })
        issues = self.verify()["issues"]
        self.assertIn("change-reference", issues)
        self.assertIn("access-reference", issues)
        self.assertIn("attribution-reference", issues)

    def test_directory_links_or_receipt_aliases_are_not_followed(self):
        root = self.folder / "data"
        root.mkdir()
        nested = self.folder / "links"
        try:
            nested.symlink_to(root, target_is_directory=True)
        except OSError:
            # Same boundary on Windows machines without developer mode.
            if sys.platform != "win32":
                raise
            subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", str(nested), str(root)],
                           check=True, capture_output=True)
        (root / "sample.exe").write_bytes(b"opaque")
        try:
            self.check_cli("artifact", BASE, nested / "sample.exe", digest(b"opaque"), code=2)
        finally:
            if nested.is_symlink():
                nested.unlink()
            else:
                nested.rmdir()

    def test_corrupt_member_does_not_print_private_paths_or_partial_results(self):
        record = self.bundle()
        contents = bytearray(self.zip.read_bytes())
        with zipfile.ZipFile(self.zip) as z:
            member = z.getinfo("autopid.exe")
            offset = member.header_offset + 30 + len(member.filename)
            contents[offset] = 0xff
        self.zip.write_bytes(contents)
        record["package_sha256"] = digest(contents)
        self.receipt.write_text(json.dumps(record))
        self.verify(expected=2)

    def test_bad_data_does_not_expose_private_paths(self):
        self.zip.write_bytes(b"opaque")
        self.receipt.write_text("[]")
        self.verify(expected=2)
        self.receipt.write_bytes(b"\xff")
        self.verify(expected=2)
        self.check_cli("source", BASE, self.folder / "missing-private", code=2)

    def test_supplied_source_directory_must_match_pinned_index(self):
        record = self.bundle()
        with tempfile.TemporaryDirectory() as missing:
            result = self.check_cli("verify", self.receipt, self.zip, missing, code=1)
            self.assertEqual(result["package"], "matched-evidence-only")
            self.assertEqual(result["source"]["missing"], 3673)
            self.assertEqual(result["issues"], ["source-files-mismatch"])
            self.assertNotIn(missing, json.dumps(result))
        record["commit"] = "075d2f77181a685d80a967e5969c9843daff4ca9"
        self.receipt.write_text(json.dumps(record))
        self.assertIn("source-mismatch", self.verify()["issues"])

    def test_text_receipt_does_not_supply_source_or_owner_review(self):
        self.bundle()
        result = self.verify(0)
        self.assertEqual(result["source"], "not-provided")
        self.assertEqual(result["owner_review"], "unverified")
        self.assertEqual(result["provenance"], "unverified")

    def test_freeform_text_cannot_hide_controls_or_an_unreviewed_addition(self):
        self.bundle(modify={"build": b"example\x0c"})
        self.assertIn("missing-text", self.verify()["issues"])
        record = self.bundle(extra="private.txt")
        record["files"]["private.txt"] = {
            "role": "resource", "sha256": digest(b"unlisted"), "review": "pending",
        }
        self.receipt.write_text(json.dumps(record))
        self.assertIn("unreviewed-file", self.verify()["issues"])

    def test_file_status_must_refer_to_the_real_bytes_even_for_rehashed_packages(self):
        record = self.bundle(modify={"inter": b"wrong", "phosphor": b"MIT"})
        self.assertIn("notice-mismatch", self.verify()["issues"])
        record["files"]["notices/inter.txt"]["sha256"] = (
            "262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a"
        )
        self.receipt.write_text(json.dumps(record))
        self.assertIn("file-mismatch", self.verify()["issues"])

    def test_damaged_record_control_characters_and_extensions_fail_closed(self):
        record = self.bundle()
        record["files"]["private.exe"] = {"role": "resource", "review": "reviewed",
                                           "sha256": "0" * 64}
        self.receipt.write_text(json.dumps(record))
        self.assertIn("file-list-mismatch", self.verify()["issues"])
        self.bundle(modify={"install": b"example\x01", "build": b"example\x1a"})
        self.assertIn("missing-text", self.verify()["issues"])
        self.bundle(modify={"changes": f"wrong 1990-01-01 {BASE}".encode()})
        self.assertIn("change-reference", self.verify()["issues"])

    def test_manifest_must_name_the_accepted_bytes_and_case(self):
        self.bundle(modify={"program": b""})
        self.assertIn("empty-file", self.verify()["issues"])
        record = self.bundle()
        record["files"]["AutoPID.exe"] = record["files"].pop("autopid.exe")
        self.receipt.write_text(json.dumps(record))
        self.assertIn("file-list-mismatch", self.verify()["issues"])
        record = self.bundle()
        record["files"]["autopid.exe"]["review"] = "approved"
        self.receipt.write_text(json.dumps(record))
        self.verify(2)

    def test_unsupported_archive_or_overlong_member_is_not_read(self):
        self.bundle()
        self.zip.write_bytes(b"not-an-archive")
        self.verify(2)
        self.bundle(extra="name" * 257)
        self.verify(2)


class LockedInputsTest(CommandTest):
    def test_only_pinned_crates_are_read_and_invalid_bytes_never_count_as_a_license(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory / "private.crate").write_bytes(b"unrelated")
            (directory / "serde-1.0.228.crate").write_bytes(b"wrong archive")
            result = self.check_cli("registry", BASE, directory, code=1)
            self.assertEqual(result["counts"]["locked"], 916)
            self.assertEqual(result["counts"]["changed"], 1)
            self.assertEqual(result["counts"]["missing"], 915)
            self.assertEqual(result["counts"]["matched"], 0)
            self.assertEqual(result["counts"]["no_notice_name"], 0)
            self.assertEqual(result["counts"]["notice_files"], 0)
            self.assertEqual(result["records"]["serde@1.0.228"], {"state": "changed"})
            self.assertEqual(result["distribution"], "unverified")
            self.assertNotIn("private", json.dumps(result))

    def test_git_lock_scope_is_strict_and_unknown_caches_are_ignored(self):
        with tempfile.TemporaryDirectory() as folder:
            records = self.check_cli("git-deps", BASE, folder, code=1)
            self.assertEqual(records["counts"], {"locked": 21, "matched": 0, "missing": 21})
            self.assertEqual(records["records"]["pid-parse@0.11.8"]["state"], "missing")
            self.assertEqual(records["distribution"], "unverified")
            self.assertNotIn(folder, json.dumps(records))

class ReceiptTest(CommandTest):
    def test_blank_receipt_is_pinned_but_never_pretends_to_be_reviewed(self):
        template = self.check_cli("template", BASE)
        self.assertEqual(template["index_sha256"], INDEX)
        self.assertIsNone(template["package_sha256"])
        self.assertEqual(template["files"]["LICENSE"]["sha256"],
                         "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986")
        self.assertEqual(len(template["files"]), 15)
        self.assertTrue(all(item["review"] == "pending" for item in template["files"].values()))
        self.assertTrue(all(item["sha256"] is None for item in template["files"].values()
                            if item["role"] in {"changes", "build", "install", "source-access",
                                               "third-party", "program"}))
        self.check_cli("template", "HEAD", code=2)

    def test_static_inventory_records_actual_workflow_differences(self):
        report = self.check_cli("repo", BASE)
        self.assertEqual(report["legacy_exe_references"],
                         [".github/workflows/pid-release.yml", ".github/workflows/release.yml"])
        self.assertEqual(report["desktop_script"], {
            "copy_exe": True, "writes_local_paths": True, "explicit_locked": False,
        })
        self.assertTrue(report["wix_license_dialog"])
        self.assertEqual(report["windows_installed_notice_files"], [])
        self.assertEqual(report["version"], "0.1.0")
        self.assertEqual(report["licenses"]["plugin-template-v2"], "GPL-3.0-only")
        self.assertEqual(report["licenses"]["my-plugin"], "GPL-3.0-only")
        self.assertEqual(report["open_items"], ["distribution", "source-access", "rebuild",
                                               "third-party-review", "embedded-fonts",
                                               "package-provenance"])

    def test_usage_exposes_modes_without_paths(self):
        help_text = self.check_cli("--help")["usage"]
        self.assertEqual(len(help_text), 8)
        self.assertTrue(any("verify" in line for line in help_text))
        self.assertNotIn(str(TOOL.parent), json.dumps(help_text))
