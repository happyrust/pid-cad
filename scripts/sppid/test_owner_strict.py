"""Keep audit counts and identity evidence separate from name-based diagnostics."""

import json

import owner_reconcile as ar
from test_owner_reconcile import example


def test_four_strict_events_survive_a_clean_name_diagnostic(tmp_path):
    ref = example(tmp_path / "reference")
    other = example(tmp_path / "candidate", uid="Q", rel_id="R2")
    report = ar.run(ref, other, tmp_path / "report")
    assert report["strict_data_diffs"] == 4 and report["diagnostic_data_diffs"] == 0
    assert report["strict_by_kind"] == {
        "MISSING_OBJECT:PIDPipeline": 1,
        "ADDED_OBJECT:PIDPipeline": 1,
        "MISSING_REL:PipingConnectors": 1,
        "ADDED_REL:PipingConnectors": 1,
    }
    assert report["backup_subset"] is None
    [detail] = json.loads((tmp_path / "report/details.private.json").read_bytes())
    assert len(detail["strict_events"]) == 4
    assert len(detail["pipeline_evidence"]) == 1
    [line] = detail["pipeline_evidence"]
    assert line["candidate_uid"] == "Q" and line["reference_uid"] == "P"
    assert not line["matches_synthesis"] and line["same_endpoints"]
    assert line["reference_links"][0]["uid"] == "R"
    assert line["candidate_links"][0]["uid"] == "R2"
    assert "Q" not in report["strict_by_kind"]


def test_changed_relation_uid_is_retained_separately_and_cannot_vanish(tmp_path):
    ref = example(tmp_path / "reference")
    other = example(tmp_path / "candidate", rel_id="different", revision="3")
    row = ar.compare_pair(ref / "sheet_Data.xml", other / "sheet_Data.xml")
    assert row["strict_data_diffs"] == 0
    assert row["relation_uid_diffs"] == len(row["relation_identity"]) == 1
    assert row["relation_identity"][0]["candidate_uid"] == "different"
    assert row["meta_evidence"][0]["candidate"] == "3"
    assert not row["content_equal"]


def test_backup_subset_never_uses_unmatched_pairs_or_loses_their_counts():
    known = {
        "pid_in_backup": True,
        "strict_data_diffs": 5,
        "meta_equal": True,
        "bytes_equal": False,
        "data_equal": False,
        "content_equal": False,
        "strict_by_kind": {"A": 5},
    }
    extra = dict(
        known, pid_in_backup=False, strict_data_diffs=7, strict_by_kind={"B": 7}
    )
    assert ar.backup_summary([known, extra]) == {
        "compared": 1,
        "strict_data_diffs": 5,
        "strict_by_kind": {"A": 5},
        "data_equal": 0,
        "meta_equal": 1,
        "content_equal": 0,
        "bytes_equal": 0,
    }
    assert ar.backup_summary([extra])["compared"] == 0


def test_meta_provenance_checks_roles_and_does_not_exempt_generated_values(tmp_path):
    import uuid
    import xml.etree.ElementTree as ET

    from owner_delta_check import _file_id

    folder = example(tmp_path / "case")
    meta = ET.parse(folder / "sheet_Meta.xml").getroot()
    file_id = _file_id(uuid.uuid5(uuid.NAMESPACE_OID, "D/file").hex.upper())
    relation_id = _file_id(
        uuid.uuid5(uuid.NAMESPACE_OID, "D/rel/file-composition").hex.upper()
    )
    meta.find("File/IObject").set("UID", file_id)
    edge = next(
        n
        for n in meta.findall("Rel")
        if n.find("IRel").get("DefUID") == "FileComposition"
    )
    edge.find("IRel").set("UID1", file_id)
    edge.find("IObject").set("UID", relation_id)
    checks = ar.meta_origins(meta)
    assert checks["File"] == checks["FileComposition"] == "synthetic_owner_v2"
    assert checks["VersionedDoc"] == "unverified"
    edge.find("IObject").set("UID", file_id)
    assert ar.meta_origins(meta)["FileComposition"] == "unverified"


def test_changed_header_and_absent_values_are_retained(tmp_path):
    a, b = example(tmp_path / "a"), example(tmp_path / "b")
    for f in b.glob("*.xml"):
        f.write_text(f.read_text().replace('Project=""', 'Project="NEW"'))
    row = ar.compare_pair(a / "sheet_Data.xml", b / "sheet_Data.xml")
    assert row["data_header_evidence"] == [
        {"field": "Project", "reference": "", "candidate": "NEW"}
    ]
    assert not row["content_equal"]


def test_link_uid_differences_not_lost_when_endpoint_ids_both_change(tmp_path):
    a = example(tmp_path / "ref")
    b = example(tmp_path / "new", uid="Q", rel_id="R2")
    result = ar.run(a, b, tmp_path / "out")
    # Matching by name can give a linkage diagnostic only. The strict ledger
    # must still retain both objects and both directed links.
    assert result["relation_uid_diffs"] == 0
    assert result["diagnostic_links"] == {
        "paired": 1,
        "changed_uid": 1,
        "changed_attributes": 0,
        "reference_only": 0,
        "candidate_only": 0,
    }
    assert result["strict_data_diffs"] == 4
    assert result["approved_exceptions"] == 0
    data = b / "sheet_Data.xml"
    data.write_text(data.read_text().replace('UID1="C"', 'UID1="X"'))
    unmatched = ar.run(a, b, tmp_path / "other")
    assert unmatched["diagnostic_links"]["paired"] == 0
    assert unmatched["diagnostic_links"]["changed_uid"] == 0
    assert unmatched["diagnostic_links"]["reference_only"] == 1
    assert unmatched["diagnostic_links"]["candidate_only"] == 1
    assert unmatched["pipeline_endpoint_mismatches"] == 1


def test_role_date_and_path_are_strict_and_credentials_are_not_repeated(tmp_path):
    a, b = example(tmp_path / "ref"), example(tmp_path / "out")
    for f in b.glob("*.xml"):
        raw = f.read_text().replace(
            "<Container ", '<Container LoginPWD="sample-redact" '
        )
        raw = raw.replace(
            "<IDocumentVersion ", '<IDocumentVersion DocVersionDate="today" '
        )
        raw = raw.replace("</File>", '<IFile FilePath="x"/></File>')
        f.write_text(raw)
    dest = tmp_path / "audit"
    result = ar.run(a, b, dest)
    assert (
        result["meta_field_counts"]["DocumentVersion.IDocumentVersion.DocVersionDate"]
        == 1
    )
    assert result["meta_field_counts"]["File.IFile.FilePath"] == 1
    assert result["meta_field_counts"]["Container.LoginPWD"] == 1
    assert result["unexplained_documents"] == 1
    assert "sample-redact" not in (dest / "details.private.json").read_text()
    assert "sample-redact" not in (dest / "summary.json").read_text()


def test_shared_name_outside_difference_set_must_not_pair_ambiguous_lines(tmp_path):
    extra = (
        '<PIDPipeline><IObject UID="Both" Name="line"/><IFluidSystem/></PIDPipeline>'
    )
    a, b = (
        example(tmp_path / "a", note=extra),
        example(tmp_path / "b", uid="Q", note=extra),
    )
    result = ar.compare_pair(a / "sheet_Data.xml", b / "sheet_Data.xml")
    assert result["pipeline_evidence"] == []
    assert result["strict_data_diffs"] == 4
    assert result["diagnostic_data_diffs"] == 4
