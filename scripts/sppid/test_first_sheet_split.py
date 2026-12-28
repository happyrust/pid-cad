"""No vendor files needed. Test frame identity and independent rounds."""

from copy import deepcopy

import pytest
from first_sheet_split import integrity, prepare


def original():
    row = dict(
        included=True,
        sheet=dict(
            kind="process",
            frame_handles=[1, 2],
            duplicate=False,
            overlapping=False,
            crossing=[1, 4],
            shared=[],
            suspect_text=[],
            number="a",
        ),
    )
    return dict(warnings=1, sources=[dict(sheets=[row])])


def test_crossing_and_shared_are_diagnostic_not_exclusions():
    p = original()
    p["sources"][0]["sheets"][0]["sheet"]["shared"] = [1]
    m = integrity(p)
    assert m["sheets"] == m["warnings"] == m["crossing"] == m["shared"] == 1
    assert m["crossing_occurrences"] == 2
    p["warnings"] = 0
    with pytest.raises(ValueError):
        integrity(p)


def test_reused_frames_unaccounted_types_and_exclusions_rejected():
    for change in [
        dict(frame_handles=[2, 1]),
        dict(kind="unknown", frame_handles=[3]),
        dict(frame_handles=[2, 2]),
    ]:
        p = original()
        b = deepcopy(p["sources"][0]["sheets"][0])
        b["sheet"].update(change)
        p["sources"][0]["sheets"].append(b)
        p["warnings"] += 1
        with pytest.raises(ValueError):
            integrity(p)
    p = original()
    p["sources"][0]["sheets"][0]["included"] = False
    with pytest.raises(ValueError):
        integrity(p)


def test_same_preparation_cannot_become_two_rounds(tmp_path):
    p = tmp_path / "sheets.json"
    with pytest.raises(ValueError):
        prepare([p, p], {}, {})
