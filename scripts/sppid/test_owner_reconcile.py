"""Owner acceptance is strict even when name-based diagnostics look clean."""

import pytest

import owner_reconcile as ar


def example(root, uid="P", data="", revision="0", rel_id="R", note=""):
    root.mkdir(exist_ok=True)
    attrs = 'Plant="P01" Project="" DocUID="D" DocName="sheet" Version="" SoftwareVersion="10" SchemaVersion="04" ToolID="PID"'
    drawing = '<PIDDrawing><IObject UID="D"/></PIDDrawing>'
    pipe = f'<PIDPipeline><IObject UID="{uid}" Name="line"/><IFluidSystem {data}/></PIDPipeline>'
    child = '<PIDPipingConnector><IObject UID="C"/></PIDPipingConnector>'
    link = f'<Rel><IObject UID="{rel_id}"/><IRel UID1="C" UID2="{uid}" DefUID="PipingConnectors"/></Rel>'
    version = f'<DocumentVersion><IObject UID="V"/><IDocumentVersion DocRevision="{revision}"/></DocumentVersion>'
    rev = '<DocumentRevision><IObject UID="I"/></DocumentRevision>'
    file = '<File><IObject UID="F" Name="sheet.pid"/></File>'
    edges = "".join(
        f'<Rel><IObject UID="M{i}"/><IRel UID1="{a}" UID2="{b}" DefUID="{t}"/></Rel>'
        for i, (a, b, t) in enumerate(
            [
                ("D", "V", "VersionedDoc"),
                ("I", "D", "RevisedDocument"),
                ("F", "V", "FileComposition"),
            ]
        )
    )
    for role, text in [
        ("Data", drawing + pipe + child + link + note),
        ("Meta", version + rev + file + edges),
    ]:
        (root / f"sheet_{role}.xml").write_text(
            f"<Container {attrs}>{text}</Container>", encoding="utf-8"
        )
    return root


def test_independent_diagnostics(tmp_path):
    first = example(tmp_path / "a", data="")
    other = example(tmp_path / "b", uid="Q", rel_id="R2", data="")
    row = ar.compare_pair(first / "sheet_Data.xml", other / "sheet_Data.xml")
    assert row["strict_data_diffs"] == 4 and row["diagnostic_data_diffs"] == 0
    assert not row["content_equal"] and row["meta_equal"]
    assert not row["bytes_equal"]


@pytest.mark.parametrize(
    "edit", [dict(revision="2"), dict(rel_id="bad"), dict(data='FluidSystem=""')]
)
def test_revision_relation_id_and_empty_values(tmp_path, edit):
    a = example(tmp_path / "a", data="")
    b = example(tmp_path / "b", **({"data": ""} | edit))
    row = ar.compare_pair(a / "sheet_Data.xml", b / "sheet_Data.xml")
    assert not row["content_equal"]
    if "rel_id" in edit:
        assert row["relation_uid_diffs"] == 1
    if "revision" in edit:
        assert not row["meta_equal"]


def test_duplicate_edges_cannot_disappear_in_dictionary(tmp_path):
    rel = '<Rel><IObject UID="R2"/><IRel UID1="C" UID2="P" DefUID="PipingConnectors"/></Rel>'
    a = example(tmp_path / "a", data="")
    b = example(tmp_path / "b", data="", note=rel)
    with pytest.raises(ValueError, match="duplicate"):
        ar.compare_pair(a / "sheet_Data.xml", b / "sheet_Data.xml")


def test_no_self_compare_no_missing_pair_no_authorization(tmp_path):
    a = example(tmp_path / "a", data="")
    b = example(tmp_path / "b", data="")
    with pytest.raises(ValueError):
        ar.run(a, a, tmp_path / "self")
    ok = ar.run(a, b, tmp_path / "audit")
    assert not ok["ready_for_external_submission"]
    assert ok["content_equal"] == 1
    assert ok["strict_format_pairs"] == 0
    (b / "sheet_Meta.xml").unlink()
    result = ar.run(a, b, tmp_path / "incomplete")
    assert result["issues"] and not result["compared"]
    assert not result["ready_for_external_submission"]


def test_swapped_meta_or_duplicate_doc(tmp_path):
    a = example(tmp_path / "a", data="")
    b = example(tmp_path / "b", data="")
    for p in list(b.glob("*.xml")):
        (b / ("other_" + p.name.split("_", 1)[-1])).write_bytes(p.read_bytes())
    assert ar.run(a, b, tmp_path / "dups")["issues"]
    f = b / "sheet_Meta.xml"
    f.write_text(f.read_text().replace('DocUID="D"', 'DocUID="X"'))
    with pytest.raises(ValueError):
        ar.compare_pair(a / "sheet_Data.xml", b / "sheet_Data.xml")


def test_order_and_indentation_are_separate_from_original_bytes(tmp_path):
    first = example(tmp_path / "a")
    second = example(tmp_path / "b")
    x = second / "sheet_Data.xml"
    x.write_bytes(x.read_bytes().replace(b"><", b">\n  <"))
    row = ar.compare_pair(first / x.name, x)
    assert row["content_equal"] and not row["bytes_equal"]


def test_missing_or_extra_document_and_linked_record_are_not_clean(tmp_path):
    a = example(tmp_path / "a")
    b = example(tmp_path / "b")
    (b / "orphan_Meta.xml").write_bytes((b / "sheet_Meta.xml").read_bytes())
    result = ar.run(a, b, tmp_path / "orphan")
    assert result["issues"] and not result["ready_for_external_submission"]
    (b / "orphan_Meta.xml").unlink()
    duplicate = b / "sheet_Data.xml"
    duplicate.unlink()
    duplicate.hardlink_to(a / duplicate.name)
    result = ar.run(a, b, tmp_path / "hardlink")
    assert result["issues"] and result["compared"] == 0


def test_rule_fingerprints_in_exporter_and_checker_agree_when_paired():
    import json
    import os
    import re
    from pathlib import Path

    root = os.environ.get("OCS_SPF_TEST_PID_PARSE")
    if not root:
        pytest.skip("paired workspace not selected")
    rust = (Path(root) / "src/publish/owner.rs").read_text(encoding="utf8")
    pins = json.loads(
        Path(ar.__file__).with_name("owner_profile_v1.json").read_text(encoding="utf8")
    )
    for key, name in [
        ("map", "MAP"),
        ("ef_schema", "EF"),
        ("pid_component", "PID"),
        ("doc_versioning", "DOC"),
    ]:
        match = re.search(rf'const {name}: &str =\s*"([a-f0-9]{{64}})"', rust)
        assert match and match[1] == pins[key]
