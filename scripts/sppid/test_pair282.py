"""#282. Synthetic cases only. No project assets are used for development."""

import shutil

import pair282 as qa
import pytest


def write(p, data):
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(data if isinstance(data, bytes) else data.encode())
    return p


def test_no_implicit_input_promotion_or_empty_corpus(tmp_path):
    source = write(tmp_path / "source/A.dwg", "first")
    hand = write(tmp_path / "ref/answer.dxf", "second")
    pins = {qa.sha(source)}
    denied = {qa.sha(hand)}
    assert qa.check_input(source, pins, denied) == qa.sha(source)
    for item in [hand, write(tmp_path / "source/B.dwg", "second")]:
        with pytest.raises(ValueError):
            qa.check_input(item, pins | denied, denied)
    write(source, "changed")
    with pytest.raises(ValueError):
        qa.check_input(source, pins, denied)
    with pytest.raises(ValueError):
        qa.check_input(write(tmp_path / "source/empty.dwg", ""), pins, denied)


def test_link_and_overlap_protection(tmp_path):
    a = write(tmp_path / "in/a.pid", "x")
    b = tmp_path / "copy.pid"
    b.hardlink_to(a)
    with pytest.raises(ValueError):
        qa.regular(b)
    with pytest.raises(ValueError):
        qa.disjoint([tmp_path / "in", tmp_path / "in/run"])


def test_bad_manifests(tmp_path):
    for value in ['{"duplicate":1,"duplicate":2}', '{"n":NaN}', '{"n":Infinity}']:
        with pytest.raises(ValueError):
            qa.load(write(tmp_path / "bad.json", value))
    path = write(tmp_path / "pin.json", '{"a":4}')
    pin = qa.sha(path)
    assert qa.pinned(path, pin) == {"a": 4}
    with pytest.raises(ValueError):
        qa.pinned(write(path, '{"a":5}'), pin)


def make_plan(tmp_path):
    raw = {}
    refs = set()
    plan = {"sources": []}
    count = 0
    for i, n in enumerate((1, 31, 11, 61), 1):
        src = write(tmp_path / "orig" / f"F{i:02}.dwg", f"raw{i}")
        key = qa.sha(src)
        raw[key] = src
        rows = []
        for j in range(1, n + 1):
            count += 1
            stem = "F01" if i == 1 else f"F{i:02}-S{j:03}"
            q = {}
            for folder, ext, field in (("drawings", ".dwg", "sha256"), ("derived", ".dxf", "dxf_sha256")):
                p = write(tmp_path / folder / (stem + ext), f"{stem}{ext}")
                q[field] = qa.sha(p)
            rows.append(
                dict(
                    q,
                    stem=stem,
                    included=True,
                    sheet={
                        "kind": "process" if count <= 93 else "legend",
                        "handles": [1, count + 1],
                        "range": [0, count],
                    },
                )
            )
        plan["sources"].append({"source_sha256": key, "sheets": rows})
    return plan, raw, refs


def test_complete_plan(tmp_path):
    plan, raw, refs = make_plan(tmp_path)
    sheets = qa.sheet_index(plan, tmp_path, raw, refs)
    assert len(sheets) == 104
    assert sum(s["kind"] == "process" for s in sheets.values()) == 93
    assert len({s["parent"] for s in sheets.values()}) == 4


@pytest.mark.parametrize(
    "change",
    [
        "parent",
        "sheet",
        "token",
        "kind",
        "omitted",
        "traversal",
        "original",
        "derived",
        "leak",
        "duplicate",
        "empty_frame",
    ],
)
def test_sheet_conservation_and_source_provenance(tmp_path, change):
    plan, raw, refs = make_plan(tmp_path)
    src, other = plan["sources"][:2]
    row = src["sheets"][0]
    if change == "parent":
        src["source_sha256"] = other["source_sha256"]
    if change == "sheet":
        other["sheets"].pop()
    if change == "token":
        row["stem"] = "F02-S003"
    if change == "kind":
        row["sheet"]["kind"] = "notes"
    if change == "omitted":
        row["included"] = False
    if change == "traversal":
        row["stem"] = "../source"
    if change == "original":
        write(raw[src["source_sha256"]], "swapped")
    if change == "derived":
        write(tmp_path / "derived/F01.dxf", "swapped")
    if change == "leak":
        refs.add(row["dxf_sha256"])
    if change == "duplicate":
        row["sha256"] = other["sheets"][0]["sha256"]
        shutil.copyfile(tmp_path / "drawings/F02-S001.dwg", tmp_path / "drawings/F01.dwg")
    if change == "empty_frame":
        row["sheet"]["handles"] = []
    with pytest.raises(ValueError):
        qa.sheet_index(plan, tmp_path, raw, refs)


def test_bootstrap_does_not_let_same_name_or_parser_clear_quarantine():
    assert qa.status(False, True, False, []) == ["backup_version"]
    assert qa.status(True, False, False, []) == ["backup_version"]
    assert qa.status(True, True, True, []) == ["historical_review"]
    assert qa.status(True, True, False, ["broken"]) == ["broken"]
    assert qa.status(True, True, False, []) == []


def test_group_split_must_exclude_seen_and_neighbours():
    groups = [{"A", "B"}, {"C"}, {"D"}]
    qa.partition(groups, {"A", "B"}, {"C", "D"})
    for held, dev in [
        ({"A"}, {"B", "C", "D"}),
        ({"A", "B"}, {"B", "C", "D"}),
        (set(), {"A", "B", "C", "D"}),
        ({"A", "B"}, {"D"}),
    ]:
        with pytest.raises(ValueError):
            qa.partition(groups, held, dev)


def test_bind_exact_group_even_if_cardinality_is_unchanged():
    approved = {
        "a": {"ref": "R001", "uid": "one", "revision": "1"},
        "b": {"ref": "R002", "uid": "two", "revision": "1"},
    }
    assert qa.diff(approved, approved) == []
    assert qa.diff(approved, {"a": approved["b"], "b": approved["a"]}) == ["a", "b"]
    assert qa.diff(approved, {"a": approved["a"]}) == ["b"]


def test_detect_relation_deletion_rebind_and_text_even_with_clean_receipts():
    data = {
        "kinds": {"r": "PIDRepresentation", "m": "Valve"},
        "records": {"a": {"v": "b"}},
        "links": {"r": [5, "m", "r"]},
        "edges": {("DrawingItems", "r", "m"): "rel"},
    }
    pid = {"geometry": [["S", 5, "TEXT", "V"]], "uda": [[5, "m", "r"]]}
    baseline = qa.components(data, {}, pid)
    assert qa.diff(baseline, qa.components(dict(data, edges={}), {}, pid)) == [
        "relation_count",
        "relations",
    ]
    assert "bindings" in qa.diff(baseline, qa.components(dict(data, links={"r": [7, "m", "r"]}), {}, pid))
    assert "texts" in qa.diff(
        baseline, qa.components(data, {}, dict(pid, geometry=[["S", 5, "TEXT", "T"]]))
    )
    assert "objects" in qa.diff(baseline, qa.components(dict(data, records={}), {}, pid))
    assert "meta" in qa.diff(baseline, qa.components(data, {"version": 2}, pid))


def test_xml_relationship_deletion_and_wrong_target(tmp_path):
    base = (
        '<Container DocName="X" Plant="P01" DocUID="d" CompSchema="PIDComponent">'
        '<PIDDrawing><IObject UID="d"/></PIDDrawing><Valve><IObject UID="v"/></Valve>'
        '<PIDRepresentation><IObject UID="r"/><IDrawingRepresentation GraphicOID="2"/></PIDRepresentation>'
        '<Rel><IObject UID="first"/><IRel DefUID="DwgRepresentationComposition" UID1="d" UID2="r"/></Rel>'
    )
    edge = '<Rel><IObject UID="second"/><IRel DefUID="DrawingItems" UID1="r" UID2="v"/></Rel>'
    p = tmp_path / "X_Data.xml"
    assert qa.pair.data_xml(write(p, base + edge + "</Container>"))["links"]["r"] == [2, "v", "r"]
    for invalid in [
        "",
        edge.replace('UID2="v"', 'UID2="d"'),
        edge + edge,
        edge.replace('UID2="v"', 'UID2="x"'),
    ]:
        with pytest.raises(ValueError):
            qa.pair.data_xml(write(p, base + invalid + "</Container>"))


def test_artifact_set_and_recomputed_bytes(tmp_path):
    files = {f"A{s}": qa.sha(write(tmp_path / f"A{s}", s)) for s in qa.SUFFIXES}
    assert qa.bundle(tmp_path, "A", files) == files
    write(tmp_path / "A.pid", "different")
    with pytest.raises(ValueError):
        qa.bundle(tmp_path, "A", files)
    (tmp_path / "A.pid").unlink()
    with pytest.raises(ValueError):
        qa.bundle(tmp_path, "A", files)
    write(tmp_path / "A.pid", ".pid")
    write(tmp_path / "extra", "x")
    with pytest.raises(ValueError):
        qa.bundle(tmp_path, "A", files)


def test_untrusted_report_cannot_overwrite_sources(tmp_path):
    p = write(tmp_path / "source.json", "unchanged")
    with pytest.raises(FileExistsError):
        qa.save(p, {})
    assert p.read_text() == "unchanged"


def test_unreadable_xml_and_wrong_meta(tmp_path):
    for value in (b"\0", b"<!DOCTYPE x><x/>", b"<x>"):
        with pytest.raises((qa.expat.ExpatError, ValueError)):
            qa.ob.xml_bytes(value)
    with pytest.raises(ValueError):
        qa.ob.identity(qa.ob.xml_bytes(b"<Container/>"), qa.ob.xml_bytes(b"<Container/>"))


def test_self_provided_digest_and_cross_project_cannot_satisfy_source_pin(tmp_path):
    roots = {k: tmp_path / k for k in ("1", "2", "3")}
    manifest = {}
    for k, files in {
        "1": ["A.dwg", "A.dxf", "a.pid", "b.pid", "a.xml", "b.xml", "ref/A.dxf", "a.pdf"],
        "2": [f"{i}.dwg" for i in range(4)] + [f"{i}.pid" for i in range(471)],
        "3": ["A.zip", "B.zip"],
    }.items():
        manifest[k] = []
        for name in files:
            p = write(roots[k] / name, k + name)
            manifest[k].append({"rel": name, "size": p.stat().st_size, "sha256": qa.sha(p)})
    raw, pilot, denied = qa.verify_sources(manifest, roots)
    assert len(raw) == 4 and qa.sha(roots["1"] / "ref/A.dxf") in denied
    assert pilot["dxf"] == roots["1"] / "A.dxf"
    target = roots["1"] / "A.dxf"
    write(target, "1ref/A.dxf")
    with pytest.raises(ValueError):
        qa.verify_sources(manifest, roots)
    manifest["1"][1].update(size=target.stat().st_size, sha256=qa.sha(target))
    with pytest.raises(ValueError):
        qa.verify_sources(manifest, roots)


@pytest.mark.parametrize(
    "change",
    [
        "holdout",
        "omission",
        "keys",
        "transfer",
        "candidate",
        "collision",
        "crossround",
        "seed",
        "pin",
        "origin",
        "tamper",
    ],
)
def test_independent_rounds_fail_closed(tmp_path, change):
    first = tmp_path / "r1"
    second = tmp_path / "r2"
    sheet = {"F01": {"dwg": "d", "dxf": "x", "kind": "process"}}
    locked = {
        "sheets": sheet,
        "reserved": ["F01"],
        "pilot": {"dwg": "p", "dxf": "q"},
        "denied": ["hand"],
        "candidate": {"seed": "blank", "probe": "probe"},
        "catalog": "inputs",
    }
    cases = {"Pilot": locked["pilot"], **sheet}

    def build(folder):
        rows = {}
        for k, row in cases.items():
            for ext in ["dwg", "dxf"]:
                dest = folder / k / ext
                write(dest / "marker", folder.name)
                key = f"{k}/{ext}"
                rows[key] = {
                    "input": row[ext],
                    "key": key,
                    "rc": 0,
                    "out": {"objects": 2, "relations": 3},
                    "round": folder.name,
                }
        return {"round": folder.name, "lock": qa.signature(locked), "rows": rows}

    a, b = build(first), build(second)
    assert not qa.compare_runs(locked, a, b)["unstable"]
    if change == "holdout":
        locked["reserved"] = []
        a["lock"] = b["lock"] = qa.signature(locked)
    elif change == "omission":
        b["rows"].pop("F01/dxf")
    elif change == "keys":
        b["rows"]["Pilot/dwg"]["key"] = "F01/dwg"
    elif change == "transfer":
        b["rows"]["F01/dwg"]["input"] = "hand"
    elif change == "candidate":
        locked["candidate"]["probe"] = "new"
    elif change == "collision":
        locked["denied"].append("d")
        a["lock"] = b["lock"] = qa.signature(locked)
    elif change == "crossround":
        b["rows"]["F01/dwg"] = a["rows"]["F01/dwg"]
    elif change == "seed":
        locked["candidate"]["seed"] = "hand"
        a["lock"] = b["lock"] = qa.signature(locked)
    elif change == "pin":
        a["lock"] = "fake"
    elif change == "origin":
        b = a
    elif change == "tamper":
        b["rows"]["F01/dwg"]["out"]["relations"] -= 1
        assert qa.compare_runs(locked, a, b)["unstable"] == {"F01/dwg": ["relations"]}
        return
    with pytest.raises(ValueError):
        qa.compare_runs(locked, a, b)


def test_crosswalk_preserves_both_denominators_and_flags_reference_only_items():
    src = {
        "A": {
            "kind": "process",
            "title": "Reactor south",
            "number": "T01",
            "revision": "A",
            "labels": ["V-100", "V-101"],
        },
        "B": {"kind": "legend", "title": "Legend", "labels": []},
        "C": {"kind": "process", "title": "", "labels": []},
    }
    ref = {
        "R1": {
            "number": "T01",
            "title": "Reactor south 01",
            "labels": ["V100", "V101"],
            "revision": "B",
            "issues": ["backup_version"],
        },
        "R2": {"number": "T02", "title": "Other", "labels": ["V102"], "revision": "A", "issues": []},
    }
    answer = qa.propose_pairs(src, ref)
    assert list(answer["sheets"]) == list(src)
    assert answer["by_reference"] == {"R1": ["A"], "R2": []}
    assert set(answer["sheets"]["A"]["issues"]) == {"different_revision", "backup_version"}
    assert not answer["sheets"]["A"]["approved"]
    assert "exclusion_approval_pending" in answer["sheets"]["B"]["issues"]
    assert "no_match" in answer["sheets"]["C"]["issues"]
    src["D"] = src["A"]
    assert "multiple_frames" in qa.propose_pairs(src, ref)["sheets"]["A"]["issues"]
    ref["R2"]["labels"] = ["V101", "V100"]
    assert qa.propose_pairs(src, ref)["sheets"]["A"]["ref"] is None


def test_source_text_excludes_reference_and_keeps_tags(tmp_path):
    import ezdxf

    doc = ezdxf.new()
    doc.modelspace().add_text("V-100")
    doc.modelspace().add_mtext("Sample")
    target = tmp_path / "sample.dxf"
    doc.saveas(target)
    assert qa.source_text(target) == ["Sample", "V-100"]


def test_snapshot_does_not_accept_link_or_missing_input(tmp_path):
    p = write(tmp_path / "input/x.dwg", "a")
    (tmp_path / "alias").hardlink_to(p)
    with pytest.raises(ValueError):
        qa.catalog({"1": p.parent})


def test_same_scale_pdf_and_envelope_reject_white_or_truncated(tmp_path):
    import fitz

    out = tmp_path / "a.pdf"
    with fitz.open() as doc:
        page = doc.new_page(width=100, height=120)
        doc.save(out)
        with pytest.raises(ValueError):
            qa.pdf_evidence(out)
        page.insert_text((8, 20), "Valve A")
        out2 = tmp_path / "b.pdf"
        doc.save(out2)
        a = qa.pdf_evidence(out2)
        assert a[:2] == [2500, 3000]
        page.insert_text((8, 60), "Valve B")
        out3 = tmp_path / "c.pdf"
        doc.save(out3)
        assert qa.pdf_evidence(out3) != a
    write(out3, out3.read_bytes()[:120])
    with pytest.raises((ValueError, RuntimeError, fitz.FileDataError)):
        qa.pdf_evidence(out3)


def test_three_way_identity_is_not_a_substring_search():
    refs = {
        "R001": {"uid": "abc", "pid": "p1", "issues": ["backup_version"]},
        "R002": {"uid": "def", "pid": "p2", "issues": []},
    }
    changes = qa.attach_native(refs, [("ABC", "p1"), ("DEF", "new")])
    assert changes["R001"]["issues"] == ["backup_version"]
    assert changes["R002"]["issues"] == ["native_version"]
    assert not refs["R002"]["issues"]
    for sample in [
        [("abc", "p1"), ("AbC", "p1")],
        [("abc", "p1"), ("prefixdef", "p2")],
        [("abc", "p1"), ("def", "p2"), ("extra", "p3")],
    ]:
        with pytest.raises(ValueError):
            qa.attach_native(refs, sample)


def test_revision_and_release_metadata_do_not_overrule_primary_evidence():
    refs = {"R1": {"uid": "X", "pid": "p", "issues": ["historical_review"]}}
    rows = qa.attach_native(refs, [("x", "p")])
    assert rows["R1"]["issues"] == ["historical_review"]
    assert not rows["R1"]["approved"]


def test_nonempty_conflicting_title_is_never_an_approved_identity():
    src = {
        "A": {
            "kind": "process",
            "title": "plant south",
            "number": "T01",
            "revision": "1",
            "labels": ["HV-100", "HV-101"],
        }
    }
    ref = {
        "R1": {
            "number": "T01",
            "title": "west",
            "labels": ["HV100", "HV101"],
            "revision": "1",
            "issues": [],
        },
        "R2": {"number": "T02", "title": "plant south", "labels": [], "revision": "1", "issues": []},
    }
    row = qa.propose_pairs(src, ref)["sheets"]["A"]
    assert "title_conflict" in row["issues"]
    assert not row["approved"]


def test_pinned_receipt_is_checked_against_saved_generation_not_fresh_summary(tmp_path):
    path = write(tmp_path / "receipt", '{"rc":0}')
    seal = qa.sha(path)
    assert qa.pinned(path, seal) == {"rc": 0}
    with pytest.raises(ValueError):
        qa.pinned(write(path, '{"rc":1}'), seal)


@pytest.mark.parametrize("key", [4, 0x2002])
def test_document_property_rejects_fake_uid_outside_identity_field(key):
    import struct

    raw = bytearray(232)
    raw[:2] = b"\xfe\xff"
    raw[48:64] = bytes.fromhex("05d5cdd59c2e1b10939708002b2cf9ae")
    struct.pack_into("<I", raw, 24, 2)
    struct.pack_into("<I", raw, 64, 68)
    struct.pack_into("<8I", raw, 68, 164, 3, 0, 32, 1, 60, key, 68)
    struct.pack_into("<III", raw, 100, 1, key, 6)
    raw[112:124] = "_SPID\x00".encode("utf-16le")
    struct.pack_into("<IIII", raw, 128, 2, 1200, 31, 33)
    raw[144:210] = ("A" * 32 + "\x00").encode("utf-16le")
    assert qa.document_property(raw) == "A" * 32
    for pos, value in [
        (64, 555),
        (68, 11),
        (72, 99999),
        (76, 2),
        (80, 2048),
        (100, 2),
        (104, 7),
        (108, 200),
        (112, 0),
        (136, 30),
        (140, 88888),
        (144, 0),
    ]:
        changed = raw.copy()
        struct.pack_into("<I", changed, pos, value)
        with pytest.raises(ValueError):
            qa.document_property(changed)
    with pytest.raises(ValueError):
        qa.document_property(raw[:90])


def test_native_conflict_does_not_license_approval():
    a = {"R001": {"pid": "A", "uid": "ID", "issues": ["backup_version"]}}
    result = qa.attach_native(a, [("ID", "B")])
    assert result["R001"]["issues"] == ["backup_version", "native_version"]
    assert result["R001"]["approved"] is False


def test_extra_dictionary_name_must_not_shadow_identity():
    import struct

    raw = bytearray(260)
    raw[:2] = b"\xfe\xff"
    raw[48:64] = bytes.fromhex("05d5cdd59c2e1b10939708002b2cf9ae")
    struct.pack_into("<I", raw, 24, 2)
    struct.pack_into("<I", raw, 64, 68)
    struct.pack_into("<8I", raw, 68, 192, 3, 0, 32, 1, 84, 4, 92)
    struct.pack_into("<III", raw, 100, 2, 4, 6)
    raw[112:124] = "_SPID\x00".encode("utf-16le")
    struct.pack_into("<II", raw, 124, 5, 6)
    raw[132:144] = "OTHER\x00".encode("utf-16le")
    struct.pack_into("<IIII", raw, 152, 2, 1200, 31, 33)
    raw[168:234] = ("C" * 32 + "\x00").encode("utf-16le")
    assert qa.document_property(raw) == "C" * 32
    raw[132:144] = "_SPID\x00".encode("utf-16le")
    with pytest.raises(ValueError):
        qa.document_property(raw)


def test_strict_property_section_identity():
    import struct

    raw = bytearray(232)
    raw[:2] = b"\xfe\xff"
    struct.pack_into("<I", raw, 24, 2)
    struct.pack_into("<I", raw, 64, 68)
    struct.pack_into("<8I", raw, 68, 164, 3, 0, 32, 1, 60, 4, 68)
    struct.pack_into("<III", raw, 100, 1, 4, 6)
    raw[112:124] = "_SPID\x00".encode("utf-16le")
    struct.pack_into("<IIII", raw, 128, 2, 1200, 31, 33)
    raw[144:210] = ("A" * 32 + "\x00").encode("utf-16le")
    with pytest.raises(ValueError):
        qa.document_property(raw)


@pytest.mark.parametrize(
    "bad", ["stale", "extra", "log", "summary", "key", "wrong_input", "wrong_lock", "partial", "status"]
)
def test_replay_checks_failed_route_evidence_and_seal(tmp_path, bad):
    lock = {"denied": ["denied"]}
    folder = tmp_path / "r1/Pilot/dwg"
    src = write(folder / "Pilot.dwg", "original")
    fp = qa.sha(src)
    sm = write(
        folder / "summary.json",
        '{"files_converted":0,"files_failed":1,"sheets":[],"errors":["plot"],"files_sha256":{}}',
    )
    log = write(folder / "convert.log", "failed")
    receipt = {
        "rc": 1,
        "input": fp,
        "key": "Pilot/dwg",
        "round": "r1",
        "lock": qa.signature(lock),
        "summary": qa.sha(sm),
        "log": qa.sha(log),
    }
    saved = folder / "receipt.json"
    qa.save(saved, receipt)
    seal = qa.sha(saved)

    def read():
        return qa.read_trial(lock, tmp_path, "r1", "Pilot/dwg", fp, tmp_path, seal)

    assert read()["rc"] == 1
    if bad == "extra":
        write(folder / "out/A.pid", "residual")
    elif bad == "stale":
        seal = "other"
    elif bad == "log":
        write(log, "ok")
    elif bad == "summary":
        write(sm, "{}")
    elif bad == "wrong_input":
        write(src, "other")
    else:
        if bad == "partial":
            receipt["summary"] = qa.sha(write(sm, '{"files_converted":1,"files_failed":0}'))
        elif bad == "status":
            receipt["rc"] = True
        elif bad == "key":
            receipt["key"] = "Pilot/dxf"
        elif bad == "wrong_lock":
            receipt["lock"] = "changed"
        saved.unlink()
        qa.save(saved, receipt)
        seal = qa.sha(saved)
    with pytest.raises(ValueError):
        read()


def test_reject_unknown_tools_and_extra_route_directories(tmp_path):
    obj = tmp_path / "folder"
    write(obj / "one" / "data", "a")
    qa.exact_names(obj, {"one"})
    write(obj / "two" / "extra", "z")
    with pytest.raises(ValueError):
        qa.exact_names(obj, {"one"})


def test_synthetic_virtual_catalog_only_accepts_independent_assets(tmp_path):
    expected = {"a": "abc", "b": "def"}
    assert qa.check_resource_set(expected, {"ab", "cd"}) == expected
    with pytest.raises(ValueError):
        qa.check_resource_set(expected, {"abc"})
    with pytest.raises(ValueError):
        qa.check_resource_set({}, set())


def test_output_denial_for_ambiguous_candidate_and_conflicting_dxf():
    refs = {
        "R001": {"uid": "A", "native": "pid1", "path": "Q.pid"},
        "R002": {"uid": "B", "native": "pid2", "path": "T.pid"},
    }
    native = {"pid1": "T", "pid2": "T"}
    candidates = qa.companion_names(refs, native, {"Q", "T"})
    assert not candidates["R001"]["approved"] and not candidates["R002"]["approved"]
    assert candidates["R001"]["status"] == "ambiguous"
    missing = qa.companion_names(refs, {"pid1": "q", "pid2": "X"}, {"Q"})
    assert missing["R002"]["status"] == "missing"
    assert missing["R001"]["status"] == "exact"


def test_pilot_version_identifiers_are_not_same_as_engineering_revision():
    assert qa.compare_revision("0", "0") == "same_label"
    assert qa.compare_revision("A", "B") == "different_revision"
    assert qa.compare_revision("", "") == "unverified_revision"
    assert qa.compare_revision(None, "C") == "unverified_revision"


def test_companion_alias_is_checked_against_tag_evidence_and_empty_export():
    ref = {
        "R1": {"path": "a.pid", "native": "X", "labels": ["AA100", "AA101"]},
        "R2": {"path": "b.pid", "native": "Y", "labels": ["BB100", "BB101"]},
    }
    exports = {
        "a": {"labels": ["AA100", "AA101"], "issues": []},
        "old": {"labels": [], "issues": ["empty_dxf"]},
    }
    mapping = qa.companion_review(ref, {"X": "a", "Y": "old"}, exports)
    assert mapping["R1"]["tag_evidence"] == "unique"
    assert mapping["R2"]["status"] == "alias"
    assert "empty_dxf" in mapping["R2"]["issues"]
    exports["old"]["labels"] = ["AA100", "AA101", "BB100", "BB101"]
    assert qa.companion_review(ref, {"X": "a", "Y": "old"}, exports)["R1"]["tag_evidence"] == "ambiguous"
    exports["a"]["labels"] = ["BB100"]
    assert "tag_conflict" in qa.companion_review(ref, {"X": "a", "Y": "old"}, exports)["R1"]["issues"]


def test_tampered_source_scope_cannot_promote_output(tmp_path):
    p = write(tmp_path / "input.dwg", "raw")
    expect = {"source": str(p), "source_sha256": qa.sha(p)}
    qa.check_parent(expect, {qa.sha(p): p})
    q = write(tmp_path / "other.dwg", "other")
    with pytest.raises(ValueError):
        qa.check_parent(dict(expect, source=str(q)), {qa.sha(p): p})
    with pytest.raises(ValueError):
        qa.check_parent(dict(expect, source_sha256=qa.sha(q)), {qa.sha(p): p})


def test_isolated_tool_tree_refuses_late_answers(tmp_path):
    write(tmp_path / "pid-fonts/theme.ttf", "font")
    write(tmp_path / "sym/object.sym", "symbol")
    for n in ("seed.pid", "pid_convert.exe", "pid193_probe.exe", "pid-class-map.json"):
        write(tmp_path / n, n)
    qa.tool_roots(tmp_path)
    write(tmp_path / "answer.pid", "secret")
    with pytest.raises(ValueError):
        qa.tool_roots(tmp_path)
    (tmp_path / "answer.pid").unlink()
    write(tmp_path / "sym/answer.xml", "other")
    with pytest.raises(ValueError):
        qa.tool_roots(tmp_path)


def test_reference_renames_match_native_and_old_empty_issues_stay():
    refs = {"R1": {"path": "a.pid", "native": "x", "issues": ["historical_review"]}}
    assert qa.companion_names(refs, {"x": "alias"}, {"alias"})["R1"]["status"] == "alias"
    assert refs["R1"]["issues"] == ["historical_review"]


def test_underreported_artifact_hashes_are_rejected_even_if_identity_unchanged(tmp_path):
    for ext in qa.SUFFIXES:
        write(tmp_path / ("X" + ext), "artifact")
    expected = {p.name: qa.sha(p) for p in tmp_path.iterdir()}
    assert qa.bundle(tmp_path, "X", expected) == expected
    for name in expected:
        with pytest.raises(ValueError):
            qa.bundle(tmp_path, "X", {k: v for k, v in expected.items() if k != name})


def test_wrong_or_duplicate_round_keys_are_rejected(tmp_path):
    lock = {
        "sheets": {"F01": {"dwg": "1", "dxf": "2"}},
        "reserved": ["F01"],
        "pilot": {"dwg": "3", "dxf": "4"},
        "denied": ["x"],
        "candidate": {"seed": "p"},
    }
    assert len(qa.expected_inputs(lock)) == 4
    for store in (["F01", "F01"], ["F02"], []):
        with pytest.raises(ValueError):
            qa.expected_inputs(dict(lock, reserved=store))


def test_reordered_source_locations_are_not_detached(tmp_path):
    p = write(tmp_path / "copy.dwg", "cad")
    with pytest.raises(ValueError):
        qa.check_parent({"source": "relative.dwg", "source_sha256": qa.sha(p)}, {qa.sha(p): p})


def test_display_raster_rejects_single_color(tmp_path):
    import fitz

    p = tmp_path / "dark.pdf"
    with fitz.open() as doc:
        page = doc.new_page(width=30, height=30)
        page.draw_rect(page.rect, color=(0, 0, 0), fill=(0, 0, 0))
        doc.save(p)
    with pytest.raises(ValueError):
        qa.pdf_evidence(p)


def test_nonlocal_object_references_and_orphan_document_are_not_evidence(tmp_path):
    from xml.etree import ElementTree as ET

    xml = ET.fromstring(
        '<Container DocUID="d"><PIDDrawing><IObject UID="d"/></PIDDrawing>'
        '<Rel><IObject UID="u"/><IRel DefUID="DrawingItems" UID1="xx" UID2="missing"/>'
        "</Rel></Container>"
    )
    defects = qa.ob.graph(xml)[3]
    assert defects["invalid_graphic_owner"] == 1 and defects["nonlocal_relation"] == 1


def test_failure_signature_changes_only_for_known_route_and_nonce(tmp_path):
    a = tmp_path / "r1" / "F04-S001" / "dwg"
    b = tmp_path / "r2" / "F04-S001" / "dwg"

    def msg(path, nonce):
        return f"no face draws U+abcd in {path / 'out'}/.pid-stage-{nonce}/x.pdf"

    first = qa.failure_evidence([msg(a, "3" * 32)], a)
    second = qa.failure_evidence([msg(b, "5" * 32)], b)
    assert first["raw_error_digest"] != second["raw_error_digest"]
    assert first["error_digest"] == second["error_digest"]
    assert (
        first["error_digest"]
        != qa.failure_evidence([msg(b, "5" * 32).replace("abcd", "cdef")], b)["error_digest"]
    )
    assert first["error_digest"] != qa.failure_evidence([msg(b, "5" * 32) + " extra"], b)["error_digest"]
    assert (
        qa.failure_evidence(["other " + "a" * 32], a)["error_digest"]
        != qa.failure_evidence(["other " + "b" * 32], b)["error_digest"]
    )


def test_count_fields_and_content_digests_are_distinct():
    data = {
        "kinds": {"d": "PIDDrawing", "r": "PIDRepresentation", "v": "valve"},
        "records": {"d": {}, "v": {}, "r": {}},
        "links": {"r": [1, "v", "r"]},
        "edges": {("DrawingItems", "r", "v"): "a"},
    }
    values = qa.components(data, {}, {"geometry": [], "uda": []})
    assert values["object_count"] == 3 and values["relation_count"] == 1
    assert len(values["objects"]) == len(values["relations"]) == 64


def test_only_framed_live_attributes_are_evidence():
    import struct

    def field(tag, value):
        return struct.pack("<HH", tag, len(value) + 4) + value

    def envelope(code, row):
        return struct.pack("<HI", code, len(row)) + row

    header = struct.pack("<5I", 88, 0, 0, 5, 0) + field(0, b"\0P&IDAttributes\0")
    model = field(0x8010, b"\x01ModelID\0obj\0")
    drawing = field(0x8010, b"\x01DrawingID\0rep\0")
    row = header + model + drawing
    data = bytes(8) + envelope(0x8089, row) + envelope(0x89, row)
    assert list(qa.live_records(data)) == [(0x89, row)]
    assert qa.attribute_identity(row) == (5, "obj", "rep")
    assert qa.attribute_identity(bytes(4) + model) is None
    assert qa.attribute_identity(header + field(0x8010, b"\x01Comments\0ModelID\0")) is None
    with pytest.raises(ValueError):
        qa.attribute_identity(row + model)
    with pytest.raises(ValueError):
        list(qa.live_records(data[:-1]))


def test_log_path_difference_still_preserves_failure():
    locked = {
        "sheets": {"F01": {"dwg": "a", "dxf": "b"}},
        "reserved": ["F01"],
        "pilot": {"dwg": "c", "dxf": "d"},
        "candidate": {"seed": "blank"},
        "denied": [],
    }

    def capture(t):
        return {
            "round": t,
            "lock": qa.signature(locked),
            "rows": {
                k: {
                    "key": k,
                    "input": d,
                    "round": t,
                    "rc": 1,
                    "out": {"failed": True, "raw_error_digest": t, "error_digest": "missing-glyph"},
                }
                for k, d in qa.expected_inputs(locked).items()
            },
        }

    a, b = capture("r1"), capture("r2")
    c = qa.compare_runs(locked, a, b)
    assert len(c["issues"]) == 8 and len(c["stage_path_differences"]) == 4 and not c["unstable"]
    b["rows"]["F01/dwg"]["out"]["error_digest"] = "new failure"
    assert "F01/dwg" in qa.compare_runs(locked, a, b)["unstable"]


def test_live_native_attributes_can_be_clustered_without_stealing_nested_records(monkeypatch, tmp_path):
    import io
    import struct

    import olefile

    def field(tag, value):
        return struct.pack("<HH", tag, len(value) + 4) + value

    def rec(tag, value):
        return struct.pack("<HI", tag, len(value)) + value

    def attr(oid, model):
        header = struct.pack("<5I", 88, 0, 0, oid, 0) + field(0, b"\0P&IDAttributes\0")
        return header + field(0x8010, b"\1ModelID\0" + model + b"\0") + field(0x8010, b"\1DrawingID\0r\0")

    header = bytes.fromhex("44f5906c01000000")
    streams = {
        ("Sheet6",): header + rec(0x4D, struct.pack("<I", 12)),
        ("Unclustered Dynamic Attributes",): header + rec(0x8089, attr(12, b"old")),
        ("PSMcluster7",): header + rec(0x89, attr(12, b"new")),
        ("JSite3", "Unclustered Dynamic Attributes"): header + rec(0x89, attr(12, b"wrong")),
    }

    class Reader:
        def __init__(self, _path):
            pass

        def __enter__(self):
            return self

        def __exit__(self, *args):
            pass

        def listdir(self):
            return list(map(list, streams))

        def openstream(self, path):
            return io.BytesIO(streams[(path,)] if isinstance(path, str) else streams[tuple(path)])

    monkeypatch.setattr(olefile, "OleFileIO", Reader)
    p = write(tmp_path / "probe.pid", "fixture")
    data = {"links": {"r": [12, "new", "r"]}}
    assert qa.native_bindings(p, data)["counts"] == {"confirmed": 1}
    streams[("PSMcluster8",)] = header + rec(0x89, attr(12, b"old"))
    assert qa.native_bindings(p, data)["counts"] == {"ambiguous": 1}
    streams.pop(("PSMcluster7",))
    assert qa.native_bindings(p, data)["counts"] == {"model_diff": 1}
    streams.pop(("Sheet6",))
    assert qa.native_bindings(p, data)["counts"] == {"graphic_unverified": 1}


def test_no_phantom_bindings_from_non_attribute_clusters():
    assert not qa.carries_identity("PSMcluster01", b"metadata without attribute fields")
    assert not qa.carries_identity("Sheet6", b"ModelID\0")
    assert qa.carries_identity("PSMcluster1", b"ModelID\0")
    assert qa.carries_identity("PSMcluster21", b"DrawingID\0")
    assert qa.carries_identity("Unclustered Dynamic Attributes", b"")
    with pytest.raises(ValueError):
        list(qa.live_records(bytes(8) + b"\x89\0\x0a\0\0\0ModelID\0"))


def test_related_model_stays_a_difference_and_deleted_edge_is_visible():
    data = {
        "edges": {("PipingTapOrFitting", "tap", "line"): "edge"},
        "kinds": {"line": "PIDPipingConnector", "tap": "PIDPipingBranchPoint"},
    }
    unresolved = {
        "rep": ["model_diff", 12, "tap", [(12, "line", "rep")]],
        "r2": ["model_diff", 23, "tap", [(23, "external", "r2")]],
        "r3": ["graphic_unverified", 2, "tap", []],
    }
    result = qa.binding_explanations(data, unresolved)
    assert result["counts"] == {"related_owner": 1, "owner_outside_document": 1, "graphic_unverified": 1}
    assert result["relations"]["rep"] == [["PipingTapOrFitting", "tap", "line", "edge"]]
    assert qa.binding_explanations(dict(data, edges={}), unresolved)["counts"]["unrelated_owner"] == 1
    assert unresolved["rep"][0] == "model_diff"


def test_replay_cannot_claim_a_pass_from_reusing_a_failure():
    assert qa.failure_evidence(["x"], qa.Path("here"))["failed"] is True
    for bad in ("", True, [""], [None], {}):
        with pytest.raises(ValueError):
            qa.failure_evidence(bad, qa.Path("here"))


def test_bad_top_level_cluster_table_is_not_a_graphic_chain():
    assert not qa.carries_identity("PSMclustertable", b"ModelID\0")
    assert not qa.carries_identity("PSMcluster1/other", b"ModelID\0")


def test_nonzero_result_still_cannot_count_as_formal_issue_approval():
    row = {"uid": "A", "pid": "abc", "issues": []}
    view = qa.attach_native({"R001": row}, [("A", "abc")])
    assert view["R001"]["approved"] is False
