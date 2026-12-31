"""Synthetic regression tests for the read-only #285 evidence checker."""
import copy
import hashlib
import json
import runpy
import tempfile
import unittest
from pathlib import Path


VERIFY = runpy.run_path(str(Path(__file__).resolve().parents[2] / "docs/handoff/issue-285/verify-r8.py"))


def sample():
    symbol = dict(layer="gate", known=True, sppid_class="PIDPipingComponent", symbol_path="gate.sym",
                  variant_id="V1", entity_handle=7, member_handles=[7, 8], tag=None, at=[1, 2],
                  source_block="shape synthetic")
    source = dict(handle=7, members=[7, 8], labels=[], family="gate", tag="", known=True,
                  symbol="gate.sym", variant="V1", valve_hold="old", at=[1, 2], hash="a" * 64)
    body = dict(body=[7, 8], state="conflict", reason="old", at=[1, 2], text=[], raw=[],
                alternatives=[9], symbol="gate.sym", variant="V1", views=[{}])
    other = dict(body=[], state="disputed", text=[9], raw=["GLV1234B"], alternatives=[7])
    control = dict(symbols=[symbol], sources=[source], valve_review=[body, other], frame={"revision": "a"})
    run = copy.deepcopy(control)
    run["symbols"][0]["layer"] = "unresolved-valve"
    reason = "阀型和位号待核"
    run["sources"][0].update(family="unresolved-valve", known=False, symbol="", variant="", valve_hold=reason)
    run["valve_review"][0].update(symbol=None, variant=None, views=[], reason=reason)
    decision = {"pass": "first", "anchor": 7, "members": [7, 8], "conflict": [[9, "GLV1234B", 3]],
                "sheet": "S", "dwg": "a" * 64, "dxf": "b" * 64, "decision": None,
                "case": "unassigned conflicting text"}
    return control, run, {"S": {7: decision}}


class ValveAudit(unittest.TestCase):
    def test_control(self):
        control, run, ledger = sample()
        counts, _ = VERIFY["inspect"](control, run)
        self.assertEqual(counts["conflict"], 1)
        VERIFY["check_decisions"](ledger, "S", run, "dwg")

    def test_false_decisions(self):
        for name, value in (("dwg", "0" * 64), ("dxf", "a" * 64), ("decision", "approved"),
                            ("members", [8, 7]), ("case", "marked without text"),
                            ("conflict", [[9, "GLV1234A", 3]]), ("anchor", 8), ("sheet", "T")):
            with self.subTest(name=name), self.assertRaises(ValueError):
                _, run, ledger = sample()
                ledger["S"][7][name] = value
                VERIFY["check_decisions"](ledger, "S", run, "dwg")

    def test_same_substitution_on_both_sides(self):
        for key, value in (("tag_handles", [11]), ("at", [0, 0]), ("member_handles", [7, 5])):
            with self.subTest(key=key), self.assertRaises(ValueError):
                before, after, _ = sample()
                for obj in (before, after):
                    obj["symbols"][0][key] = value
                VERIFY["inspect"](before, after)

    def test_unchanged_tag_must_come_from_the_same_text(self):
        before, _, _ = sample()
        before["symbols"][0].update(tag="GV12345B", tag_handles=[9])
        before["sources"][0].update(tag="GV12345B", labels=[9], valve_hold=None)
        before["valve_review"].pop()
        before["valve_review"][0].update(state="paired", text=[9], raw=["GV12345B"], alternatives=[])
        VERIFY["inspect"](before, before)
        for tag in ("XF00", "GV12345", "GV12345A", "GLV12345B"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                copy_ = copy.deepcopy(before)
                copy_["symbols"][0]["tag"] = tag
                copy_["sources"][0]["tag"] = tag
                VERIFY["inspect"](copy_, copy_)

    def test_source_collision(self):
        before, _, _ = sample()
        before["symbols"].append(copy.deepcopy(before["symbols"][0]))
        with self.assertRaises(ValueError):
            VERIFY["inspect"](before, before)

    def test_repeated_lettering(self):
        before, _, _ = sample()
        before["valve_review"].append(copy.deepcopy(before["valve_review"][1]))
        with self.assertRaises(ValueError):
            VERIFY["inspect"](before, before)

    def test_unique_json_fields_and_control_seal(self):
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / "control.json"
            file.write_bytes(b'{"revision": 1}')
            digest = hashlib.sha256(file.read_bytes()).hexdigest()
            self.assertEqual(VERIFY["pinned"](file, digest), {"revision": 1})
            file.write_bytes(b'{"revision": 2}')
            with self.assertRaises(ValueError):
                VERIFY["pinned"](file, digest)
            for data in [b'{"revision":1,"revision":2}', b'{"n":NaN}']:
                with self.subTest(data=data), self.assertRaises(ValueError):
                    file.write_bytes(data)
                    VERIFY["load"](file)

    def test_reused_files(self):
        with tempfile.TemporaryDirectory() as directory:
            f = Path(directory) / "file"
            g = Path(directory) / "other"
            f.write_text("{}", encoding="utf-8")
            g.write_bytes(f.read_bytes())
            with self.assertRaises(ValueError):
                VERIFY["separate"](f, g, f)
            with self.assertRaises(ValueError):
                VERIFY["separate"](f, g, g)

    def test_same_input_cannot_fill_two_slots(self):
        _, run, _ = sample()
        seen = set()
        VERIFY["register_input"](seen, run)
        with self.assertRaises(ValueError):
            VERIFY["register_input"](seen, run)

    def test_mixed_source_hashes(self):
        _, run, _ = sample()
        run["sources"].append({"hash": "b" * 64})
        with self.assertRaises(ValueError):
            VERIFY["register_input"](set(), run)

    def test_hardlinked_runs_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            control, first, second = [base / name for name in ("control", "first", "second")]
            control.write_text("{}", encoding="utf-8")
            first.write_text("{}", encoding="utf-8")
            try:
                second.hardlink_to(first)
            except OSError:
                self.skipTest("Filesystem has no hard link support")
            with self.assertRaises(ValueError):
                VERIFY["separate"](control, first, second)

    def test_invalid_file_numbers(self):
        with self.assertRaises(ValueError):
            VERIFY["decode"](b'{"x": 1e999}')
        for bad in (True, 0, -1, 9.0):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                baseline, current, _ = sample()
                for obj in (baseline, current):
                    obj["valve_review"][1]["text"] = [bad]
                VERIFY["inspect"](baseline, current)

    def test_sealed_run_rejects_substitution_or_ambiguous_name(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            version = root / "version.json"
            version.write_bytes(b'{"code":"one"}')
            seal = root / "seal.json"

            def digest(path):
                return hashlib.sha256(path.read_bytes()).hexdigest()

            names = {"dwg/S.json", "dxf/S.json"}
            manifest = {"version.json": digest(version), "dwg\\S.json": "a" * 64, "dxf/S.json": "b" * 64}
            seal.write_text(json.dumps(manifest), encoding="utf-8")
            expected = digest(seal)
            version_id = digest(version)
            self.assertEqual(VERIFY["check_run"](root, expected, version_id, names)["dwg/S.json"], "a" * 64)
            version.write_bytes(b'{"code":"two"}')
            with self.assertRaises(ValueError):
                VERIFY["check_run"](root, expected, version_id, names)
            version.write_bytes(b'{"code":"one"}')
            for change in ({"dwg/S.json": "a" * 64}, {"unlisted": "c" * 64}, {"version.json": "1" * 64}):
                with self.subTest(change=change):
                    seal.write_text(json.dumps({**manifest, **change}), encoding="utf-8")
                    with self.assertRaises(ValueError):
                        VERIFY["check_run"](root, expected, version_id, names)
                    with self.assertRaises(ValueError):
                        VERIFY["check_run"](root, digest(seal), version_id, names)
            manifest.pop("dxf/S.json")
            seal.write_text(json.dumps(manifest), encoding="utf-8")
            with self.assertRaises(ValueError):
                VERIFY["check_run"](root, digest(seal), version_id, names)

    def test_frozen_pair_content_protected_on_both_sides(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            paths = [root / name for name in ("original", "a", "b")]
            for path in paths:
                path.write_bytes(b'{"v": 1}')
            digests = [hashlib.sha256(path.read_bytes()).hexdigest() for path in paths]
            self.assertEqual(VERIFY["compare_files"](paths, digests), ({"v": 1}, {"v": 1}))
            for changed in ((0,), (1,), (2,), (0, 1, 2)):
                with self.subTest(changed=changed):
                    for i, path in enumerate(paths):
                        path.write_bytes(b'{"v": 2}' if i in changed else b'{"v": 1}')
                    with self.assertRaises(ValueError):
                        VERIFY["compare_files"](paths, digests)

    def test_table_schema_is_complete(self):
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / "summary.csv"
            for header in ("sheet", "sheet,paired,paired", "sheet,unrecognized"):
                file.write_text(header + "\n", encoding="utf-8")
                with self.subTest(schema=header), self.assertRaises(ValueError):
                    VERIFY["read_table"](file)

    def test_review_declares_all_recognized_valves(self):
        before, _, _ = sample()
        before["valve_review"] = []
        with self.assertRaises(ValueError):
            VERIFY["inspect"](before, before)

    def test_handle_types_must_match_even_when_equal_in_python(self):
        for field, key, value in (("symbols", "entity_handle", 7.0), ("sources", "handle", 7.0),
                                  ("symbols", "member_handles", [7.0, 8]), ("sources", "members", [7, 8.0]),
                                  ("symbols", "at", [True, 2]), ("valve_review", "at", [True, 2])):
            with self.subTest(field=field, key=key), self.assertRaises(ValueError):
                before, _, _ = sample()
                before[field][0][key] = value
                VERIFY["inspect"](before, before)

    def test_dangling_or_repeated_alternative(self):
        for index, values in ((0, [8]), (1, [8]), (0, [9, 9]), (1, [7, 7])):
            with self.subTest(index=index, values=values), self.assertRaises(ValueError):
                before, _, _ = sample()
                before["valve_review"][index]["alternatives"] = values
                VERIFY["inspect"](before, before)

    def test_paired_other_family_has_an_independent_text_owner(self):
        before, _, _ = sample()
        before["symbols"][0].update(tag="GV12345A", tag_handles=[10])
        before["sources"][0].update(tag="GV12345A", labels=[10], valve_hold=None)
        body, other = before["valve_review"]
        body.update(state="paired", text=[10], raw=["GV12345A"])
        VERIFY["inspect"](before, before)
        for change in ({"raw": ["GV12345B"]}, {"state": "orphan"}, {"alternatives": []}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                corrupted = copy.deepcopy(before)
                corrupted["valve_review"][1].update(change)
                VERIFY["inspect"](corrupted, corrupted)
        for field, value in (("symbols", {"entity_handle": 11, "tag_handles": [10]}),
                             ("sources", {"handle": 11, "members": [11], "labels": [10]})):
            with self.subTest(field=field), self.assertRaises(ValueError):
                corrupted = copy.deepcopy(before)
                corrupted[field].append(value)
                VERIFY["inspect"](corrupted, corrupted)

    def test_review_and_inventory_cannot_select_different_symbols(self):
        for field, key, value in (("sources", "known", False), ("sources", "family", "ball-valve"),
                                  ("valve_review", "symbol", "other.sym"), ("valve_review", "variant", "V2"),
                                  ("valve_review", "state", "unknown"), ("valve_review", "reason", "changed")):
            with self.subTest(field=field, key=key), self.assertRaises(ValueError):
                before, _, _ = sample()
                before[field][0][key] = value
                VERIFY["inspect"](before, before)

    def test_decision_handle_types(self):
        for key, value in (("members", [7.0, 8]), ("anchor", 7.0), ("conflict", [[9.0, "GLV1234B", 3]])):
            with self.subTest(key=key), self.assertRaises(ValueError):
                _, run, ledger = sample()
                ledger["S"][7][key] = value
                VERIFY["check_decisions"](ledger, "S", run, "dwg")

    def test_originals_compare_both_raw_formats_and_keep_suffix(self):
        observation = dict(key=7, sheet="S", control=True, members=[7, 8], marks=[8], texts=[9],
                           geometry="marked", words=["GV1234A"])
        raw = [{"0": "LINE", "5": h} for h in ("7", "8")]
        raw.append({"0": "TEXT", "5": "9", "1": "GV1234A"})
        saved = dict(key=7, sheet="S", control=True, marked=True, body_count=2, text_count=1,
                     raw_dwg=raw, raw_dxf=copy.deepcopy(raw))
        VERIFY["check_raw"](observation, saved)
        for fmt in ("raw_dwg", "raw_dxf"):
            for index, field, value in ((0, "5", "8"), (1, "0", "TEXT"), (2, "1", "GV1234"),
                                        (2, "5", "A"), (2, "0", "ATTRIB")):
                with self.subTest(fmt=fmt, field=field, index=index), self.assertRaises(ValueError):
                    changed = copy.deepcopy(saved)
                    changed[fmt][index][field] = value
                    VERIFY["check_raw"](observation, changed)
        for field, value in (("marks", []), ("marks", [11]), ("geometry", "plain"), ("texts", [9.0])):
            with self.subTest(field=field), self.assertRaises(ValueError):
                VERIFY["check_raw"]({**observation, field: value}, saved)

    def test_original_set_includes_controls_with_and_without_tags(self):
        before, run, _ = sample()
        record = dict(key=7, members=[7, 8], texts=[], words=[], marks=[])
        VERIFY["check_controls"](run, {7: record})
        with self.assertRaises(ValueError):
            VERIFY["check_controls"](run, {})
        with self.assertRaises(ValueError):
            VERIFY["check_controls"](before, {7: record})
        record.update(marks=[8])
        VERIFY["check_controls"](before, {7: record})
        before["symbols"][0].update(tag="GV12345A", tag_handles=[9])
        record.update(texts=[9], words=["GV12345A"])
        VERIFY["check_controls"](before, {7: record})
        for field, value in (("members", [7]), ("texts", []), ("words", ["GV12345B"]), ("marks", [])):
            with self.subTest(field=field), self.assertRaises(ValueError):
                VERIFY["check_controls"](before, {7: {**record, field: value}})

    def test_raw_drawing_members_and_whole_lettering(self):
        control, run, _ = sample()
        raw = (b"0\nSECTION\n2\nENTITIES\n0\nLINE\n5\n7\n0\nLINE\n5\n8\n"
               b"0\nMTEXT\n5\n9\n3\nGLV12\n1\n34B\n0\nENDSEC\n0\nEOF\n")
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            for fmt in ("dwg", "dxf"):
                (folder / fmt).mkdir()
            drawing = folder / "dxf/S.dxf"
            original = folder / "dwg/S.dwg"
            original.write_bytes(b"synthetic")
            drawing.write_bytes(raw)
            pins = {"S.dwg": hashlib.sha256(b"synthetic").hexdigest(),
                    "S.dxf": hashlib.sha256(raw).hexdigest()}
            entities = VERIFY["drawing_entities"](folder, "S", pins, run)
            self.assertEqual(VERIFY["drawing_style"](run["valve_review"][0], "unresolved-valve", entities),
                             "plain-cross")
            self.assertEqual(VERIFY["drawing_style"](control["valve_review"][0], "gate", entities),
                             "marked-cross")
            for bad in (raw.replace(b"34B", b"34A"), raw.replace(b"5\n8", b"5\n7"),
                        raw.replace(b"5\n9", b"5\nA"), raw.replace(b"0\nENDSEC", b"0\nEOF"),
                        raw.replace(b"MTEXT", b"ATTRIB"), raw.replace(b"5\n9", b"5\n9\n67\n1")):
                with self.subTest(change=bad), self.assertRaises(ValueError):
                    drawing.write_bytes(bad)
                    VERIFY["drawing_entities"](folder, "S", {**pins, "S.dxf": hashlib.sha256(bad).hexdigest()}, run)
            for path in (original, drawing):
                with self.subTest(path=path.name), self.assertRaises(ValueError):
                    drawing.write_bytes(raw)
                    path.write_bytes(b"other content")
                    VERIFY["drawing_entities"](folder, "S", pins, run)
                original.write_bytes(b"synthetic")

    def test_style_keeps_gaps_distinct_from_body_geometry(self):
        row = dict(state="provisional", body=[7], text=[7])
        self.assertEqual(VERIFY["drawing_style"](row, "ball-valve", {7: "TEXT"}), "labelled-gap")
        with self.assertRaises(ValueError):
            VERIFY["drawing_style"](row, "ball-valve", {7: "LINE"})
        row.update(state="paired", body=[1, 2, 3])
        kinds = {1: "LINE", 2: "CIRCLE", 3: "LINE"}
        self.assertEqual(VERIFY["drawing_style"](row, "ball-valve", kinds), "CIRCLE+LINE")
        with self.assertRaises(ValueError):
            VERIFY["drawing_style"](row, "gate", kinds)

    def test_no_approval_or_engineering_rate_from_candidate_totals(self):
        _, run, _ = sample()
        totals, styles = VERIFY["breakdown"](run, {7: "LINE", 8: "LINE", 9: "TEXT"})
        self.assertEqual(totals["held"], 1)
        self.assertEqual(totals["conflict"], 1)
        self.assertEqual(totals["text_disputed"], 1)
        self.assertEqual(styles["unresolved-valve", "plain-cross", 2]["blank"], 1)
        self.assertEqual(VERIFY["UNVERIFIED"]["auto_confirmed"], 0)
        self.assertEqual(VERIFY["UNVERIFIED"]["pair_accuracy"], "NA")
        self.assertEqual(VERIFY["UNVERIFIED"]["wrong_class"], "NA")


if __name__ == "__main__":
    unittest.main()
