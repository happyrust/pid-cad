"""Generated records exercise the parser without copying private symbols."""

import io
import math
import struct
from zipfile import ZipFile

import pytest

from observations import eligible, read_ports, records, rows


def record(kind, body):
    return struct.pack("<HI", kind, len(body)) + body


def stream(*items):
    return struct.pack("<II", 0x6C90F544, len(items)) + b"".join(items)


def text_field(name, value):
    body = b"\x01" + name.encode() + b"\0" + value.encode() + b"\0"
    return struct.pack("<HH", 0x8010, 4 + len(body)) + body


def field(name, value):
    is_int = type(value) is int
    data = name.encode() + b"\0" + struct.pack("<i" if is_int else "<d", value)
    return struct.pack("<HH", 3 if is_int else 5, 4 + len(data)) + data


def point(oid, x):
    return record(0x5E, struct.pack("<III6xdd", oid, 6, 8, x, 0))


def binding(oid, number, extra=b""):
    body = struct.pack("<12xI9x", oid) + b"_ConnectPoint\0"
    body += (
        field("MaxConnectedLines", 1)
        + field("AngleCount", 1)
        + field("A1", math.pi if number == 1 else 0.0)
    )
    return record(0x89, body + field("ForeignKey", number) + text_field("Type", "1") + extra)


ORIGIN = stream(record(0xBD, struct.pack("<16xdd12x", 0, 0)))


def test_point_links_follow_identifiers_not_storage_order():
    sheet = stream(point(8, 0.004), point(14, -0.001))
    dyn = stream(binding(8, 2), binding(14, 1))
    origin, points, lines = read_ports(sheet, dyn, ORIGIN)
    assert origin == [0, 0] and not lines
    assert [(p["number"], p["at_mm"], p["angle_deg"], p["raw_type"]) for p in points] == [
        (1, [-1, 0], 180, "1"),
        (2, [4, 0], 0, "1"),
    ]


@pytest.mark.parametrize(
    "other",
    [
        binding(8, 1),
        binding(3, 2),
        binding(14, 2),
        binding(8, 2, field("ForeignKey", 3)),
        binding(8, 2, field("AngleCount", 2)),
    ],
)
def test_invalid_or_duplicated_links_are_rejected(other):
    with pytest.raises(ValueError):
        read_ports(stream(point(8, 0.004), point(14, -0.001)), stream(binding(14, 1), other), ORIGIN)


@pytest.mark.parametrize("damaged", [ORIGIN[:-1], ORIGIN + b"x", bytes(8)])
def test_reject_truncated_and_unaccounted_records(damaged):
    with pytest.raises(ValueError):
        list(records(damaged))


def test_both_ports_share_a_run_and_size_with_distinct_segments():
    pts = [("1", "1", "size"), ("2", "2", "size")]
    links = [("1", "End", "left", "main"), ("2", "Start", "right", "main")]
    assert eligible(pts, links, "size")
    assert not eligible(pts, links, "other")
    for other in (
        ("1", "Start", "right", "main"),
        ("2", "End", "right", "main"),
        ("2", "Start", "left", "main"),
        ("2", "Start", "right", "other"),
    ):
        assert not eligible(pts, [links[0], other], "size")


def test_saveplant_quotes_and_duplicate_fields():
    data = io.BytesIO()
    with ZipFile(data, "w") as output:
        output.writestr(
            "T_Table_0.xml",
            (
                "<DATA>\r\n<ROW XmlRowID=1 Name='test' K='3' />\r\n"
                "<ROW XmlRowID=2 Name='test' Name='x' K='4' />\r\n</DATA>"
            ).encode("utf16"),
        )
    with ZipFile(data) as saved:
        items = rows(saved, "Table", ("Name", "K"))
        assert next(items) == {"Name": "test", "K": "3"}
        with pytest.raises(ValueError):
            next(items)


def test_sheet_walk_skips_retired_objects_and_reaches_the_last_active_record():
    from drawing_check import active

    obsolete = record(0x80FA, b"past")
    live = record(0x00FA, b"live")
    stream = struct.pack("<II", 0x6C90F544, 1) + obsolete + live
    assert list(active(stream)) == [(0xFA, live)]
    with pytest.raises(ValueError, match="count"):
        list(active(stream[: -len(live)]))
    with pytest.raises(ValueError, match="truncated"):
        list(active(stream[:-1]))
