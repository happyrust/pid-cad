"""Read-only DWG object evidence for #252, limited to the frozen AC1027/AC1032 layout.

Decode only model-space ARC, TEXT and INSERT numeric fields. No conversion,
object repair, section guessing or writes. Validate each object against its
handle and CRC. The independently pinned reader checks the decoded geometry.
"""

import math
import struct
from dataclasses import dataclass

from artifact_audit import need

MAX_SECTION = 80 * 1024 * 1024


def decompress(block, size):
    """Decode a bounded AC18 literal/back-reference page."""
    need(0 < size <= MAX_SECTION, "invalid page size")
    i = 0
    result = bytearray()

    def byte():
        nonlocal i
        need(i < len(block), "truncated compressed page")
        i += 1
        return block[i - 1]

    def length(mask, op):
        if op & mask:
            return op & mask
        count = mask
        while True:
            value = byte()
            if value:
                return count + value
            count += 255
            need(count <= size, "invalid run length")

    def literal(count):
        nonlocal i
        need(i + count <= len(block) and len(result) + count <= size, "invalid literal")
        result.extend(block[i : i + count])
        i += count

    while len(result) < size:
        op = byte()
        if op < 16:
            literal(length(15, op) + 3)
            continue
        need(op != 17, "early end of compressed page")
        if op >= 64:
            count = (op >> 4) - 1
            distance = (byte() << 2) + ((op >> 2) & 3) + 1
            tail = op & 3
        else:
            count = length(31 if op >= 32 else 7, op) + 2
            word = byte() | (byte() << 8)
            base = 1 if op >= 32 else 0x4000 + ((op & 8) << 11)
            distance = (word >> 2) + base
            tail = word & 3
        need(0 < distance <= len(result) and len(result) + count <= size, "invalid back reference")
        chunk = result[-distance:][:count]
        result.extend((chunk * ((count + distance - 1) // distance))[:count])
        literal(tail)
    return bytes(result)


def _system_page(data, key):
    marker = struct.pack("<I", key)
    need(data.count(marker) == 1, "ambiguous DWG system page")
    pos = data.index(marker)
    size, compressed, mode = struct.unpack_from("<III", data, pos + 4)
    need(
        mode == 2 and size <= 4_000_000 and pos + 20 + compressed <= len(data),
        "unsupported system page",
    )
    return decompress(data[pos + 20 : pos + 20 + compressed], size)


def _sections(data):
    need(data[:6] in (b"AC1027", b"AC1032"), "unsupported DWG revision")
    page_map = _system_page(data, 0x41630E3B)
    section_map = _system_page(data, 0x4163003B)
    pages = {}
    i, start = 0, 256
    while i < len(page_map):
        key, length = struct.unpack_from("<iI", page_map, i)
        i += 24 if key < 0 else 8
        if key > 0:
            need(key not in pages, "duplicate DWG page")
            pages[key] = start, length
        start += length
    (count,) = struct.unpack_from("<I", section_map)
    need(count <= 200, "unexpected DWG section count")
    pos, sections = 20, {}
    for _ in range(count):
        size, n, unit, _, compression, _, secured = struct.unpack_from("<Q6I", section_map, pos)
        name = section_map[pos + 32 : pos + 96].partition(b"\0")[0]
        pos += 96
        need(n < 10000 and pos + 16 * n <= len(section_map), "bad section table")
        if name not in (b"AcDb:AcDbObjects", b"AcDb:Handles"):
            pos += 16 * n
            continue
        need(name not in sections and not secured and compression == 2, "unsupported section")
        need(
            0 < unit <= 0x7400 and 0 < size <= MAX_SECTION and n == (size + unit - 1) // unit,
            "invalid section extent",
        )
        out = bytearray()
        for _ in range(n):
            key, compressed, offset = struct.unpack_from("<IIQ", section_map, pos)
            pos += 16
            need(key in pages and offset == len(out), "bad section offset")
            addr, available = pages[key]
            end = addr + 32 + compressed
            need(compressed + 32 <= available and end <= len(data), "truncated section page")
            out.extend(decompress(data[addr + 32 : end], unit))
        sections[name] = bytes(out[:size])
    need(len(sections) == 2, "required DWG section missing")
    return sections[b"AcDb:AcDbObjects"], sections[b"AcDb:Handles"]


def _modular(data, pos, signed=False):
    value = 0
    for shift in range(0, 63, 7):
        need(pos < len(data), "truncated modular integer")
        byte = data[pos]
        pos += 1
        if not byte & 128:
            if signed and byte & 64:
                return -(value | ((byte & 63) << shift)), pos
            return value | (byte << shift), pos
        value |= (byte & 127) << shift
    raise ValueError("oversize modular integer")


def handle_map(data):
    result = {}
    pos = 0
    while pos < len(data):
        need(pos + 2 <= len(data), "truncated handle chunk")
        size = int.from_bytes(data[pos : pos + 2], "big")
        end = pos + size
        need(2 <= size <= 2048 and end + 2 <= len(data), "invalid handle chunk")
        if size == 2:
            break
        pos += 2
        handle = offset = 0
        while pos < end:
            delta, pos = _modular(data, pos)
            distance, pos = _modular(data, pos, True)
            handle += delta
            offset += distance
            need(pos <= end and handle not in result and offset >= 0, "invalid handle entry")
            result[handle] = offset
        pos += 2
    need(result, "empty DWG handle map")
    return result


def crc16(data):
    crc = 0xC0C1
    for value in data:
        crc ^= value
        for _ in range(8):
            crc = (crc >> 1) ^ (0xA001 if crc & 1 else 0)
    return crc


class BitReader:
    """MSB-first bit stream with little-endian double payloads."""

    def __init__(self, data, limit=None):
        self.data = data
        self.end = len(data) * 8 if limit is None else limit
        self.pos = 0

    def bits(self, n=1):
        need(0 <= n <= 64 and self.pos + n <= self.end, "truncated DWG field")
        start = self.pos // 8
        self.pos += n
        end = (self.pos + 7) // 8
        word = int.from_bytes(self.data[start:end], "big")
        return (word >> (end * 8 - self.pos)) & ((1 << n) - 1)

    def skip(self, n):
        need(0 <= n <= self.end - self.pos, "truncated DWG payload")
        self.pos += n

    def raw(self, n):
        return self.bits(8 * n).to_bytes(n, "big")

    def integer(self, width):
        code = self.bits(2)
        if code == 0:
            return int.from_bytes(self.raw(width), "little")
        if code == 1:
            return self.bits(8)
        need(code == 2 or width == 2, "reserved integer encoding")
        return 0 if code == 2 else 256

    def handle(self):
        return self.bits(8 * (self.bits(8) & 15))

    def double(self):
        (value,) = struct.unpack("<d", self.raw(8))
        need(math.isfinite(value), "non-finite coordinate")
        return value

    def compressed(self):
        code = self.bits(2)
        need(code < 3, "reserved double encoding")
        return self.double() if code == 0 else float(code == 1)

    def defaulted(self, default):
        code = self.bits(2)
        if not code:
            return default
        if code == 3:
            return self.double()
        ref = struct.pack("<d", default)
        if code == 2:
            raw = self.raw(6)
            packed = raw[2:] + raw[:2] + ref[6:]
        else:
            packed = self.raw(4) + ref[4:]
        (value,) = struct.unpack("<d", packed)
        need(math.isfinite(value), "non-finite defaulted coordinate")
        return value

    def vector(self):
        return self.compressed(), self.compressed(), self.compressed()

    def common(self):
        # Object handles are in a separate stream after the main bit payload.
        while size := self.integer(2):
            self.handle()
            self.skip(8 * size)
        if self.bits():
            self.skip(8 * int.from_bytes(self.raw(self.bits(3)), "little"))
        self.skip(2)  # entity mode
        self.integer(4)  # reactor count
        self.skip(2)  # extension dictionary, data store
        color = self.integer(2)
        if color & 0x8000 and not color & 0x4000:
            self.integer(4)
        if color & 0x2000:
            self.integer(4)
        self.compressed()  # linetype scale
        self.skip(2 + 2 + 8 + 2 + 3)  # linetype, material, shadow, plot style, visuals
        self.integer(2)  # invisibility
        self.skip(8)  # line weight


@dataclass(frozen=True)
class Entity:
    kind: str
    point: tuple
    angle: float
    angle_bit: int
    end: float | None = None
    end_bit: int | None = None
    radius: float | None = None
    height: float | None = None
    alignment: tuple | None = None
    axes: tuple | None = None
    justification: tuple | None = None
    normal: tuple = (0.0, 0.0, 1.0)


def _fields(reader, kind, start):
    r = reader
    r.common()
    if kind == 17:
        pt = r.vector()
        radius = r.compressed()
        if not r.bits():
            r.compressed()
        normal = (0.0, 0.0, 1.0) if r.bits() else r.vector()
        angle_at = start + r.pos
        angle = r.compressed()
        end_at = start + r.pos
        return Entity("ARC", pt, angle, angle_at, r.compressed(), end_at, radius, normal=normal)
    if kind == 7:
        pt = r.vector()
        flags = r.bits(2)
        x = 1.0 if flags in (1, 3) else r.double()
        y = x
        if flags in (0, 1):
            y = r.defaulted(x)
            r.defaulted(x)
        at = start + r.pos
        angle = r.compressed()
        return Entity("INSERT", pt, angle, at, axes=(x, y), normal=r.vector())
    need(kind == 1, "DWG entity type mismatch")
    flags = r.bits(8)
    z = 0.0 if flags & 1 else r.double()
    x, y = r.double(), r.double()
    aligned = None if flags & 2 else (r.defaulted(x), r.defaulted(y))
    normal = (0.0, 0.0, 1.0) if r.bits() else r.vector()
    if not r.bits():
        r.compressed()
    if not flags & 4:
        r.double()
    at = start + r.pos
    angle = 0.0 if flags & 8 else r.double()
    height = r.double()
    if not flags & 16:
        r.double()
    if not flags & 32:
        r.integer(2)
    justification = (0 if flags & 64 else r.integer(2), 0 if flags & 128 else r.integer(2))
    return Entity(
        "TEXT",
        (x, y, z),
        angle,
        at,
        height=height,
        alignment=aligned,
        justification=justification,
        normal=normal,
    )


class Drawing:
    def __init__(self, data):
        self.objects, handles = _sections(data)
        self.offsets = handle_map(handles)

    def entity(self, handle, kind):
        need(handle in self.offsets, "DWG handle missing")
        start = self.offsets[handle]
        data = self.objects
        (size,) = struct.unpack_from("<H", data, start)
        pos = start + 2
        if size & 0x8000:
            size = (size & 0x7FFF) | (int.from_bytes(data[pos : pos + 2], "little") << 15)
            pos += 2
        handles, pos = _modular(data, pos)
        end = pos + size
        need(
            end + 2 <= len(data) and 0 < size <= MAX_SECTION and handles < 8 * size,
            "invalid DWG object extent",
        )
        need(
            crc16(data[start:end]) == int.from_bytes(data[end : end + 2], "little"),
            "DWG object CRC mismatch",
        )
        r = BitReader(data[pos:end], 8 * size - handles)
        prefix = r.bits(2)
        need(prefix == 0, "unsupported DWG object type")
        type_code = r.bits(8)
        need(r.handle() == handle, "DWG handle mismatch")
        value = _fields(r, type_code, pos * 8)
        need(value.kind == kind, "unexpected DWG entity type")
        return value
