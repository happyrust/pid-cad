"""Read the OLE property dictionary by property ID, including Unicode keys."""

import io
import struct

from observations import require


def properties(data):
    if not data:
        return {}
    require(data[:2] == b"\xfe\xff", "invalid property set")
    (total,) = struct.unpack_from("<I", data, 24)
    if total == 1:
        return {}
    require(total == 2, "unexpected property count")
    (start,) = struct.unpack_from("<I", data, 64)
    size, count = struct.unpack_from("<II", data, start)
    require(8 + 8 * count <= size <= len(data) - start, "invalid property section")
    section = data[start : start + size]
    offsets = dict(struct.unpack_from("<II", section, 8 + 8 * i) for i in range(count))
    require(len(offsets) == count, "duplicated property ID")
    if 0 not in offsets:
        return {}
    (codepage,) = struct.unpack_from("<H", section, offsets[1] + 4)
    wide = codepage == 1200
    pos = offsets[0]
    (entries,) = struct.unpack_from("<I", section, pos)
    pos += 4
    result = {}
    for _ in range(entries):
        key, length = struct.unpack_from("<II", section, pos)
        pos += 8
        end = pos + length * (2 if wide else 1)
        require(length and end <= size, "short dictionary name")
        label = section[pos:end].decode("utf-16le" if wide else "latin1").rstrip("\0")
        pos = (end + 3) & ~3 if wide else end
        if key not in offsets:
            continue
        p = offsets[key]
        kind, value = struct.unpack_from("<II", section, p)
        if kind in (30, 31):
            finish = p + 8 + value * (2 if kind == 31 else 1)
            require(finish <= size, "short property value")
            value = section[p + 8 : finish].decode("utf-16le" if kind == 31 else "latin1").rstrip("\0")
        elif kind not in (2, 3, 19):
            continue
        require(label not in result, "duplicated property name")
        result[label] = value
    return result


def source_properties(data):
    import olefile

    with olefile.OleFileIO(io.BytesIO(data)) as doc:
        name = "\x05DocumentSummaryInformation"
        return properties(doc.openstream(name).read()) if doc.exists(name) else {}
