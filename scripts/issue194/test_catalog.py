"""Small public fixtures. The production inventory stays off Git."""
import io
from pathlib import Path
from zipfile import ZipFile

import pytest

from catalog import GLOBE, inventory, library_bytes, role


def archive(files):
    buf = io.BytesIO()
    with ZipFile(buf, "w") as z:
        for name, data in files.items():
            z.writestr(name, data)
    return buf.getvalue()


def test_reconcile_by_path_not_file_or_hash(tmp_path):
    first, second = GLOBE
    xml = """<catalog>
      <item CatalogItem="\\Piping\\Valves\\2 Way Common\\Globe Valve Type 1.sym" ItemType="PipingComp"/>
      <item CatalogItem="\\missing.sym" ItemType="Instrument"/>
    </catalog>"""
    inner = archive({"CatalogIndex.xml": xml, first: b"a", second: b"a",
                     "Other/Globe Valve Type 1.sym": b"", "Design/Labels/A.sym": b"x"})
    outer = tmp_path / "outer.zip"
    outer.write_bytes(archive({"Plant/RefData~4~681.zip": inner}))
    result = inventory(library_bytes(outer))
    assert result == inventory(inner)
    summary = result["summary"]
    assert summary["inventoried"] == summary["distinct_paths"] == 4
    assert summary["indexed"] == summary["index_only"] == 1
    assert summary["issues"]["repeated_name"] == summary["issues"]["repeated_bytes"] == 2
    assert summary["issues"]["empty"] == 1
    assert not summary["target_archive"]
    assert summary["families"] == ["G1", "G2"]
    assert not any(summary[k] for k in ("graphic", "placed", "connected"))
    assert all(r["disposition"] == "pending" for r in result["rows"])
    assert not list(tmp_path.glob("*.sym"))


def test_collisions_and_missing_evidence_are_visible():
    inv = inventory(archive({"A/X.sym": "a", "a/x.sym": "b"}))
    assert inv["summary"]["distinct_paths"] == 1
    assert inv["summary"]["issues"]["ambiguous_path"] == 2
    assert all("unindexed" in r["issues"] for r in inv["rows"])


@pytest.mark.parametrize("path", ["../foo.sym", "A/../foo.sym", "C:/foo.sym", "/foo.sym", "\\foo.sym"])
def test_invalid_path(path):
    with pytest.raises(ValueError):
        inventory(archive({path: "x"}))


def test_reject_ambiguous_backup(tmp_path):
    source = tmp_path / "backup.zip"
    source.write_bytes(archive({"A/RefData~4~681.zip": "a", "b/refdata~4~681.ZIP": "b"}))
    with pytest.raises(ValueError, match="multiple"):
        library_bytes(source)


@pytest.mark.parametrize("path,kind,want", [
    ("Design/Labels/N.sym", "Label", "label_template"),
    ("Piping/Routing/Process Lines/L.sym", "PipeRun", "line_style"),
    ("Piping/Gaps/X.sym", None, "annotation"),
    ("Piping/Piping OPC's/X.sym", None, "connector"),
    ("Piping/Segment Breaks/X.sym", None, "unresolved"),
    ("Piping/Valves/X.sym", "PipingComp", "element"),
])
def test_separate_purposes(path, kind, want):
    assert role(path, kind) == want


def review_case():
    row = inventory(archive({"Piping/Valves/Valve.sym": "valve"}))
    row["summary"]["target_archive"] = True
    decision = dict(path=row["rows"][0]["path"], sha256=row["rows"][0]["sha256"],
                    role="element", requires_connection=True, category="阀门", label="测试阀门",
                    disposition="available", reason="local test", evidence=dict(graphic="ref1",
                    placed="ref2", connected="ref3"))
    return row, dict(archive_sha256=row["archive_sha256"], rows=[decision])


def test_review_separates_graphic_placement_and_connection():
    from catalog import reconcile
    report, review = review_case()
    result = reconcile(report, review)["summary"]
    assert result["graphic"] == result["placed"] == result["connected"] == 1
    assert result["pending"] == 0
    report, review = review_case()
    review["rows"][0].update(disposition="preview", evidence={"graphic": "ref1"})
    result = reconcile(report, review)["summary"]
    assert result["graphic"] == 1 and result["placed"] == result["connected"] == 0
    assert result["preview"] == 1 and result["available"] == 0


@pytest.mark.parametrize("bad", [
    dict(evidence={}), dict(evidence={"placed":"yes"}), dict(evidence={"connected":"x"}),
    dict(evidence={"graphic":"","placed":"y","connected":"z"}), dict(disposition="inapplicable"),
    dict(role="annotation"), dict(sha256="other"), dict(path="other"), dict(requires_connection=False),
])
def test_inconsistent_decisions_are_refused(bad):
    from catalog import reconcile
    report, review = review_case()
    review["rows"][0].update(bad)
    with pytest.raises(ValueError):
        reconcile(report, review)
