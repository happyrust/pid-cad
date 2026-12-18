"""Synthetic-only checks for catalogue routing, private property dictionaries and previews."""

import struct

import pytest

from catalogue import classify, preview, describe, render
from properties import properties


def prop_stream(wide, item):
    name = "_Item Type\0"
    key = name.encode("utf-16le" if wide else "ascii")
    names = struct.pack("<III", 1, 2, len(name)) + key
    names = names.ljust((len(names) + 3) // 4 * 4, b"\0")
    codepage = struct.pack("<II", 2, 1200 if wide else 1252)
    content = struct.pack("<II", 31, len(item) + 1) + (item + "\0").encode("utf-16le")
    section = struct.pack(
        "<8I", 40 + len(names) + len(content), 3, 0, 32, 2, 40 + len(names), 1, 32 + len(names)
    )
    return (
        b"\xfe\xff"
        + bytes(22)
        + struct.pack("<I", 2)
        + bytes(36)
        + struct.pack("<I", 68)
        + section
        + names
        + codepage
        + content
    )


@pytest.mark.parametrize("wide", [False, True])
def test_read_user_properties_in_both_dictionary_encodings(wide):
    data = prop_stream(wide, "Label")
    assert properties(data) == {"_Item Type": "Label"}
    with pytest.raises(ValueError):
        properties(data[:-1])


def test_empty_view_has_no_use_and_disagreement_stops_publication():
    row = {"displayed": 0, "index": []}
    assert classify(row, None) == "placeholder"
    row["index"] = [{"ItemType": "OPC"}]
    with pytest.raises(ValueError):
        classify(row, "PipingComp")


@pytest.mark.parametrize(
    "kind,expected",
    [
        ("Label", "label_template"),
        ("OPC", "connector"),
        ("PipeRun", "line_style"),
        ("SignalRun", "line_style"),
        ("PipingComp", "element"),
        ("ItemNote", "annotation"),
    ],
)
def test_role_comes_from_the_source_and_must_agree_with_the_index(kind, expected):
    assert classify({"displayed": 1, "index": [{"ItemType": kind}]}, kind) == expected


def test_preview_and_filename_treated_as_text():
    item = {
        "primitive": {"Text": {"at": [0, 0], "text": "<script>alert(1)</script>"}},
        "lettering": {"alignment": "Left", "height_m": 0.003, "rotation_rad": 0},
    }
    svg = preview({"displayed": [item]})
    assert "<script>" not in svg and "&lt;script&gt;" in svg
    row = dict(
        name="<img onerror='a'>",
        path="Piping/<script>.sym",
        directory="Piping",
        issues=[],
        index=[],
        sha256="f" * 64,
        view_sha256="a" * 64,
        displayed=1,
    )
    detail = describe(row, "PipingComp", 0, False)
    assert detail["status"] == "只读预览"
    html = render([(detail, svg)])
    assert "<img onerror" not in html and "Piping/<script>" not in html


def test_invalid_numeric_preview_fails_closed():
    with pytest.raises(ValueError):
        preview({"displayed": [{"primitive": {"Line": {"start": [float("nan"), 0], "end": [1, 1]}}}]})
