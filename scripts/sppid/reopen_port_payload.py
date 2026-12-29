"""Narrow #264 payload cross-check for the sealed AC1032 saves.

Read the project's AC18-compressed object pages, the marked graph fragments
and the multiset of framed XDATA fields. No general DWG interpretation, object
mutation, external tools, partial decoding or recovery of damaged data.
"""
from collections import Counter
import struct

from audit_network_sources import require

PAGE = 0x7400


def expand(src, limit=PAGE):
    """AC18 LZ operands. Insist on exact length and the writer's final marker."""
    pos = 0
    dst = bytearray()

    def byte():
        nonlocal pos
        require(pos < len(src), "truncated page")
        pos += 1
        return src[pos - 1]

    def length(n, mask):
        if n:
            return n
        while not (extra := byte()):
            mask += 255
            require(mask <= limit, "oversize length")
        return mask + extra

    while True:
        op = byte()
        if op == 0x11:
            require(len(dst) == limit and src[pos:] == b"\0\0", "wrong page boundary")
            return bytes(dst)
        if op < 16:
            literals = length(op, 15) + 3
        else:
            if op >= 64:
                count = (op >> 4) - 1
                distance = 1 + ((op >> 2) & 3) + (byte() << 2)
                literals = op & 3
            else:
                mask = 31 if op >= 32 else 7
                count = length(op & mask, mask) + 2
                low = byte()
                base = 1 if op >= 32 else 0x4000 + ((op & 8) << 11)
                distance = base + (low >> 2) + (byte() << 6)
                literals = low & 3
            require(0 < distance <= len(dst) and len(dst) + count <= limit, "invalid copy")
            for _ in range(count):
                dst.append(dst[-distance])
        require(pos + literals <= len(src) and len(dst) + literals <= limit, "truncated literals")
        dst.extend(src[pos:pos + literals])
        pos += literals


def objects(raw):
    require(raw.startswith(b"AC1032") and len(raw) <= 1024 * 1024, "unsupported archive")
    pos = 256
    data = bytearray()
    while pos + 32 <= len(raw):
        header = [n ^ (0x4164536B ^ pos) for n in struct.unpack_from("<8I", raw, pos)]
        kind, section, n, size, start, high = header[:6]
        if kind != 0x4163043B:
            break
        require(0 < n <= size - 32 and size % 32 == 0 and pos + size <= len(raw), "bad data page")
        if section == 9:
            require(start == len(data) and not high and len(data) < 16 * PAGE, "wrong object page")
            data.extend(expand(raw[pos + 32:pos + 32 + n]))
        pos += size
    require(data, "no object pages")
    return bytes(data)


def align(data, prefix):
    """The XRecord and XDATA streams can start at different bit offsets."""
    bits = int.from_bytes(data, "big")
    mask = (1 << (8 * len(data))) - 1
    choices = []
    for i in range(8):
        aligned = ((bits << i) & mask).to_bytes(len(data), "big")
        if prefix in aligned:
            choices.append(aligned)
    require(len(choices) == 1, "absent or ambiguous payload framing")
    return choices[0]


def graph_parts(data):
    header = "kind=graph_data"
    marker = struct.pack("<HH", 1, len(header)) + header.encode("utf-16le")
    buf = align(data, marker)
    require(buf.count(marker) == 1, "multiple graph markers")
    p = buf.index(marker)
    require(p >= 4, "truncated length")
    end = p + int.from_bytes(buf[p - 4:p], "little")
    require(p < end <= len(buf), "invalid graph length")
    parts = []
    while p < end:
        require(p + 4 <= end, "truncated graph header")
        code, n = struct.unpack_from("<HH", buf, p)
        p += 4
        require(code == 1 and 0 < n <= 2048 and p + 2 * n <= end, "invalid graph fragment")
        parts.append(buf[p:p + 2 * n].decode("utf-16le"))
        p += 2 * n
    return parts


def owner_map(left, right):
    """Only the IDs allocated for the invisible line and run markers can vary."""
    mapping = {}
    for group in ("pipe_lines", "pipe_runs"):
        for a, b in zip(left[group], right[group], strict=True):
            src, dst = a["handle"], b["handle"]
            require(src and dst and src not in mapping and dst not in mapping.values(),
                    "ambiguous line or run")
            mapping[src] = dst
    expected = dict(left)
    for group in ("pipe_lines", "pipe_runs"):
        expected[group] = [dict(item, handle=mapping[item["handle"]]) for item in left[group]]
    require(expected == right, "DWG topology differs beyond owner handles")
    return mapping


def frame(values):
    result = bytearray()
    for s in values:
        content = s.encode("utf-16le")
        result.extend(struct.pack("<BH", 0, len(content) // 2))
        result.extend(content)
    return bytes(result)


def check_authors(data, rows, mapping):
    def convert(value):
        if value.startswith("owner="):
            handle = value[6:]
            require(handle in mapping, "unexpected owner")
            return "owner=" + mapping[handle]
        return value

    expected = Counter(frame(map(convert, values)) for values in rows)
    require(data.count("type=".encode("utf-16le")) == len(rows)
            and data.count("props=".encode("utf-16le")) == len(rows)
            and all(data.count(b) == n for b, n in expected.items()), "different author fields")


def compare(raw, rows, graph, parse_parts):
    payload = objects(raw)
    other = parse_parts(graph_parts(payload))
    mapping = owner_map(graph, other)
    check_authors(align(payload, "props=".encode("utf-16le")), rows, mapping)
    return sum(a != b for a, b in mapping.items())
