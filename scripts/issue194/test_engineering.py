"""Synthetic tests, with no dependence on any private archive."""

from collections import Counter
import io
from zipfile import ZipFile

import pytest

from engineering import (
    audit_drawings,
    classify_paths,
    drawing_usage,
    extract_rules,
    identity,
    join_ports,
    role_counts,
    rows_by_source,
)


def test_path_identity_preserves_directory_spaces_and_library():
    assert identity("one", "a/ X.sym") != identity("one", "a/X.sym")
    assert identity("one", "a/X.sym") != identity("two", "a/X.sym")
    with pytest.raises(ValueError):
        identity("one", "../x.sym")


def test_catalog_cannot_override_actual_file_or_invent_a_symbol():
    a = {"a.sym": "one", "b.sym": "two"}
    b = {"b.sym": "two", "c.sym": "three"}
    assert classify_paths(a, b) == {"both": 1, "files_only": ["a.sym"], "index_only": ["c.sym"]}


def test_join_positions_by_object_id_and_keep_unknown_direction():
    p = {80: (1.0, 2.0), 91: (1.001, 2.0)}
    attrs = [(91, {"ForeignKey": 1, "Type": "2", "AngleCount": 1, "MaxConnectedLines": 1, "A1": 0}),
             (80, {"ForeignKey": 2, "Type": 1, "AngleCount": 1, "MaxConnectedLines": 1, "A1": 0})]
    result = join_ports((1.0, 2.0), p, attrs, 2)
    assert [r["at"] for r in result] == [[1.0, 0.0], [0, 0]]
    assert result[0]["direction"] == "unknown"
    with pytest.raises(ValueError):
        join_ports((1, 2), p, attrs[:1], 2)
    with pytest.raises(ValueError):
        join_ports((1, 2), p, attrs + attrs, 2)


def test_an_unplaced_stockpile_row_does_not_prove_an_instance():
    data = io.BytesIO()
    with ZipFile(data, "w") as z:
        z.writestr("T_Drawing_0.xml", "<DATA>\n<ROW XmlRowID=1 SP_ID='d'/>\n</DATA>".encode("utf-16"))
        z.writestr("T_Representation_0.xml", (
            "<DATA>\n<ROW XmlRowID=1 SP_DrawingID='d' FileName='\\A~~s\\ B.sym'/>\n"
            "<ROW XmlRowID=2 SP_DrawingID='none' FileName='stock.sym'/>\n</DATA>").encode("utf-16"))
    with ZipFile(data) as z:
        live, stock = drawing_usage(z)
    assert live == Counter({"A's/ B.sym": 1})
    assert stock == Counter({"stock.sym": 1})


def test_inventory_and_sample_targets_are_separate():
    entries = [
        {"role": "connector", "usage": 1},
        {"role": "connector", "usage": 0},
        {"role": "placeholder", "usage": 0},
    ]
    assert role_counts(entries)["connector"] == {"total": 2, "on_drawing": 1, "needs_sample": 1}
    assert role_counts(entries)["placeholder"]["needs_sample"] == 0


def test_references_and_revisions_are_multisets():
    assert audit_drawings({"a": "1", "b": "2", "e": "1"}, {"aa": "1", "b": "3", "e": "1"}) == {
        "identical_content": 2, "same_name_different_content": ["b"],
        "renamed": [{"from": "a", "to": "aa"}],
    }


def test_untrusted_rules_and_copies_are_never_executed():
    r = extract_rules('"Begin Rule"\n"Rule ID",1\n"Begin Consistency Check"\n"Copy",6\n'
                      '"End Consistency Check"\n"End Rule"\n')
    assert r[0]["checks"][0]["Copy"] == "6"
    assert r[0]["enabled"] is False
    with pytest.raises(ValueError):
        extract_rules('"Begin Rule"\n"Rule ID",1\n')


def test_repeated_source_in_one_library_is_never_overwritten():
    with pytest.raises(ValueError):
        rows_by_source([("a", "x"), ("a", "z")])
