"""Strict offline controls review. Only explicit, independently reviewed source decisions can leave this module."""
from collections import Counter
from datetime import date
import io
import re
import struct
import uuid


ROUTES = ("dwg", "dxf")
LOCATIONS = {f"C{i:02}" for i in range(1, 8)}
UNRESOLVED = {"", "-", "?", "unknown", "tbd", "none", "null", "pending", "待核", "未知", "待定",
              "待确认", "不确定", "不明", "未确认", "待补", "undefined", "n/a"}


def check(ok, message):
    if not ok:
        raise ValueError(message)


def unicode_spid(raw):
    """Read the user-defined property set, including padded CP1200 dictionary strings."""
    def u32(buf, pos):
        check(0 <= pos <= len(buf) - 4, "short property")
        return struct.unpack_from("<I", buf, pos)[0]

    check(raw[:2] == b"\xfe\xff" and len(raw) >= 28, "invalid property header")
    count = u32(raw, 24)
    check(count in (1, 2) and len(raw) >= 28 + count * 20, "invalid sections")
    fmt = uuid.UUID("d5cdd505-2e9c-101b-9397-08002b2cf9ae").bytes_le
    offsets = [u32(raw, off + 16) for off in range(28, 28 + count * 20, 20)
               if raw[off:off + 16] == fmt]
    if not offsets:
        return None
    check(len(offsets) == 1, "duplicate user section")
    start = offsets[0]
    size = u32(raw, start)
    check(start >= 28 + count * 20 and 8 <= size <= len(raw) - start, "bad section extent")
    s = raw[start:start + size]
    num = u32(s, 4)
    check(num <= (size - 8) // 8, "bad property count")
    entries = {u32(s, i): u32(s, i + 4) for i in range(8, 8 + 8 * num, 8)}
    check(len(entries) == num and len(set(entries.values())) == num, "duplicate property")
    check(all(8 + num * 8 <= v <= size - 4 and v % 4 == 0 for v in entries.values()), "bad offsets")
    if 0 not in entries:
        return None
    check(1 in entries and u32(s, entries[1]) == 2, "missing code page")
    if u32(s, entries[1] + 4) & 65535 != 1200:
        return None

    def boundary(offset):
        return min((i for i in entries.values() if i > offset), default=size)

    def wide(offset, units, end):
        after = offset + 2 * units
        check(0 < units and after <= end, "invalid UTF-16 length")
        text = s[offset:after].decode("utf-16le")
        check(text.endswith("\0") and "\0" not in text[:-1], "invalid UTF-16 terminator")
        return text[:-1]

    names = {}
    pos = entries[0]
    limit = boundary(pos)
    total = u32(s, pos)
    check(total <= num, "bad name count")
    pos += 4
    for _ in range(total):
        key, units = u32(s, pos), u32(s, pos + 4)
        pos += 8
        label = wide(pos, units, limit)
        check(label and label not in names and key in entries and key not in names.values()
              and key > 1, "invalid property dictionary")
        names[label] = key
        pos = (pos + units * 2 + 3) & ~3
    if "_SPID" not in names:
        return None
    pos = entries[names["_SPID"]]
    check(u32(s, pos) == 31, "expected VT_LPWSTR")
    value = wide(pos + 8, u32(s, pos + 4), boundary(pos))
    check(value and value == value.strip(), "empty or ambiguous _SPID")
    return value


def document_id(probe, custom, expected):
    check(bool(probe or custom) and all(v == expected for v in (probe, custom) if v),
          "missing or inconsistent document identity")
    return "both" if probe and custom else "unicode" if custom else "probe"


def native_identity(pid, raw, data):
    import olefile
    with olefile.OleFileIO(io.BytesIO(pid.read_bytes())) as package:
        stream = "\x05DocumentSummaryInformation"
        custom = unicode_spid(package.openstream(stream).read()) if package.exists(stream) else None
        method = document_id(raw["doc_uid"], custom, data["header"]["DocUID"])
        raw["doc_uid"] = custom or raw["doc_uid"]
        symbols = {}
        for oid, site in raw.get("sites", []):
            path = ["JSite" + str(site), "JProperties"]
            if not package.exists(path):
                continue
            content = package.openstream(path).read().lower()
            names = [s for s in ("ESD Interlock.sym", "Turn off the system signal.sym")
                     if any(s.lower().encode(enc) in content for enc in ("ascii", "utf-16le"))]
            if names:
                check(len(names) == 1 and oid not in symbols, "ambiguous functional symbol")
                symbols[oid] = names[0]
    return method, symbols


def blank(items):
    return [{"location": item["location"], "status": "pending", "reviewer": "", "date": "",
             "document": "", "revision": "", "locator": "", "reason": "", "signal_type": "",
             "direction": "", "loop": "", "destination": "",
             "routes": {k: {"a": "", "b": "", "taps": [], "strokes": []} for k in ROUTES}}
            for item in sorted(items, key=lambda r: r["location"])]


def filled(text):
    return (isinstance(text, str) and text == text.strip() and text.casefold() not in UNRESOLVED
            and len(text) <= 1024 and not any(ord(c) < 32 for c in text))


def has_width(entity):
    """Width may be stored on the polyline or its individual vertices."""
    return bool(entity.get("width")) or any(
        start or end for start, end in entity.get("vertex_widths", ())
    )


def adjudicate(sources, items, rows):
    manifest = {i["location"]: i for i in items}
    check(len(items) == len(rows) == 7 and set(manifest) == {x["location"] for x in rows} == LOCATIONS,
          "expected each location exactly once")
    entities = {k: {p["id"]: p for p in sources[k]} for k in ROUTES}
    used, strokes = {k: set() for k in ROUTES}, {k: set() for k in ROUTES}
    totals = dict(confirmed=0, excluded=0, pending=0, formal_acceptance=False)
    export = []
    for row in sorted(rows, key=lambda p: p["location"]):
        loc = row["location"]
        template = blank([row])[0]
        check(row.keys() == template.keys(), loc + " unexpected fields")
        check(set(row["routes"]) == set(ROUTES) and all(
            row["routes"][k].keys() == template["routes"][k].keys() for k in ROUTES),
              loc + " invalid route fields")
        action = row["status"]
        check(action in ("pending", "confirmed", "excluded"), loc + " invalid status")
        totals[action] += 1
        if action == "pending":
            continue
        check(all(filled(row[k]) for k in ("reviewer", "document", "revision", "locator", "reason", "date")),
              loc + " missing independent evidence")
        when = date.fromisoformat(row["date"])
        check(when.isoformat() == row["date"] and when <= date.today(), loc + " invalid date")
        if action == "excluded":
            check(row["routes"] == template["routes"] and not any(row[k] for k in
                  ("signal_type", "direction", "loop", "destination")), loc + " exclusion carries connection")
            continue
        check(row["signal_type"] in ("electric", "software_data") and
              row["direction"] in ("A_to_B", "B_to_A", "bidirectional"),
              loc + " invalid type or direction")
        check(all(filled(row[k]) and not re.search(r"(?i)[a-f0-9]{32}|[/\\]|[<>]", row[k])
                  for k in ("loop", "destination")), loc + " missing loop or destination")
        normalized = {}
        for k in ROUTES:
            route = row["routes"][k]
            check(route.keys() == template["routes"][k].keys() and
                  isinstance(route["taps"], list) and isinstance(route["strokes"], list),
                  loc + " invalid route")
            allowed = set().union(*manifest[loc]["evidence"][k])
            # A closed outline can localize a system function. It cannot form a connection.
            anchors = allowed | set(manifest[loc].get("exclude", {}).get(k, []))
            points = [route["a"], route["b"], *route["taps"]]
            ports = []
            for point in points:
                match = re.fullmatch(r"([1-9A-F][0-9A-F]{0,15})\.([1-9][0-9]{0,3})", point)
                check(match and match[1] in anchors and point not in used[k], loc + " wrong or reused point")
                anchor = entities[k][match[1]]
                check((anchor["kind"] in ("CIRCLE", "INSERT") and match[1] in allowed)
                      or (anchor["kind"] == "LWPOLYLINE" and anchor.get("closed"))
                      or (anchor["kind"] == "TEXT" and match[1] in allowed and
                          re.fullmatch(r"[0-9][oO0]{2}[0-9]", anchor["text"].strip())),
                      loc + " wrong host geometry")
                used[k].add(point)
                ports.append(match[1])
            check(ports[0] != ports[1] and set(ports[:2]).isdisjoint(ports[2:]), loc + " same host")
            check(all(n == 2 for n in Counter(ports[2:]).values()),
                  loc + " incomplete or ambiguous tap host")
            check(route["strokes"], loc + " missing path")
            for h in route["strokes"]:
                check(h in allowed and h not in strokes[k] and h not in ports, loc + " reused segment")
                entity = entities[k][h]
                check(entity["kind"] in ("LINE", "LWPOLYLINE") and not entity.get("closed")
                      and not has_width(entity) and not any(entity.get("bulges", [])),
                      loc + " invalid path geometry")
                strokes[k].add(h)
            normalized[k] = dict(route, taps=sorted(route["taps"]))
        check(normalized["dwg"] == normalized["dxf"], loc + " route disagreement")
        export.append({**{k: row[k] for k in ("location", "signal_type", "direction", "loop", "destination")},
                       "routes": normalized})
    return totals, export


def site_summary(record, expected):
    if record is None:
        return {"status": "unavailable"}
    check("screenshot" in record["source"].lower() and record["raw_summary_received"] is False and
          record["direct_session"] is False and record["matched"] == 1 and record["visible_candidates"] >= 1
          and record["unread_or_duplicate"] == record["differences"] == record["unread"] == 0,
          "invalid site result")
    check(record["metrics"] == {k: [v, v] for k, v in expected.items()}
          and all(type(x) is int for pair in record["metrics"].values() for x in pair),
          "site or backup discrepancy")
    return {"status": "transcribed", "matches": len(expected), "raw": False}


def parse_summary(text, expected):
    """Only the aggregate summary exported by the field kit is accepted."""
    lines = [s.strip() for s in text.splitlines() if s.strip()]
    check(len(lines) == len(expected) + 2 and
          re.fullmatch(r"visible_candidates=[1-9]\d* matched=1 unread_or_duplicate=0", lines[0])
          and lines[-1] == "differences=0 unread=0", "invalid site summary")
    seen = set()
    for line in lines[1:-1]:
        match = re.fullmatch(r"([a-z_]+) actual=(\d+) backup=(\d+)", line)
        check(match and match[1] not in seen and match[1] in expected
              and int(match[2]) == int(match[3]) == expected[match[1]], "site summary discrepancy")
        seen.add(match[1])
    return {"status": "original", "matches": len(seen), "raw": True}
