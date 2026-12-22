"""Read-only #282 evidence. Extract sources before opening automatic or hand-drawn results."""

from __future__ import annotations

import argparse
import hashlib
import math
import re
import struct
import sys
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree

import pair282 as qa

require = qa.require


def read_word(path):
    """Read main story pieces of an unencrypted Word 97-2003 binary document."""
    import olefile

    if not olefile.isOleFile(str(path)):
        raise ValueError("expected binary Word document")
    before = qa.sha(qa.regular(path))
    with olefile.OleFileIO(path) as doc:
        data = doc.openstream("WordDocument").read()
        require(len(data) >= 426 and data[:2] == b"\xec\xa5", "unsupported Word header")
        flags = struct.unpack_from("<H", data, 10)[0]
        require(not flags & 0x8100, "encrypted Word document")
        table = doc.openstream("1Table" if flags & 512 else "0Table").read()
    count = struct.unpack_from("<I", data, 76)[0]
    start, length = struct.unpack_from("<II", data, 418)
    require(length > 0 and start + length <= len(table), "invalid table")
    block = table[start : start + length]
    offset = 0
    while offset + 3 <= len(block) and block[offset] == 1:
        offset += 3 + struct.unpack_from("<H", block, offset + 1)[0]
    require(offset + 5 <= len(block) and block[offset] == 2, "missing piece table")
    size = struct.unpack_from("<I", block, offset + 1)[0]
    require(16 <= size <= len(block) - offset - 5 and (size - 4) % 12 == 0, "invalid pieces")
    block = block[offset + 5 : offset + 5 + size]
    n = (size - 4) // 12
    positions = struct.unpack_from("<" + str(n + 1) + "I", block)
    require(
        positions[0] == 0 and 0 < count <= positions[-1] and list(positions) == sorted(positions),
        "invalid story",
    )
    parts = []
    for i in range(n):
        if positions[i] >= count:
            break
        location = struct.unpack_from("<I", block, 4 * (n + 1) + i * 8 + 2)[0]
        compressed = bool(location & 0x40000000)
        pos = (location & 0x3FFFFFFF) // (2 if compressed else 1)
        length = (min(positions[i + 1], count) - positions[i]) * (1 if compressed else 2)
        require(pos + length <= len(data), "truncated text")
        parts.append(data[pos : pos + length].decode("cp1252" if compressed else "utf-16le"))
    require(before == qa.sha(qa.regular(path)), "document changed")
    return "".join(parts).replace("\x07", "|").replace("\x0b", "\r").split("\r")


def parts(text):
    """Keep nonstandard widths intact. Interpret the seven-digit form only."""
    m = re.fullmatch(r"([A-Z]{1,6})-?([0-9]{4,8})([A-Z]?)", text)
    if not m:
        return None
    prefix, digits, suffix = m.groups()
    unit = section = equipment = serial = None
    if len(digits) == 7:
        unit, section, equipment, serial = digits[:2], digits[2:4], digits[4], digits[5:]
    return {
        "prefix": prefix,
        "digits": digits,
        "unit": unit,
        "section": section,
        "equipment": equipment,
        "serial": serial,
        "suffix": suffix,
    }


def line(text):
    m = re.fullmatch(
        r"(?P<diameter>\d{1,4})(?: mm)?-(?P<medium>[A-Z]{1,6})-(?P<sequence>[0-9]{2,8})-"
        r"(?P<material>[A-Z])(?P<pressure>[0-9]{1,2})(?:-(?P<insulation>[A-Z]{1,3})(?P<thickness>[0-9]{2,3}))?",
        text,
    )
    return m.groupdict() if m else None


def resolve(values, family, category, code):
    """Only consult the local drawing family and the separately named Word fallback."""
    for key, basis in ((family, "local"), ("W", "word")):
        meanings = sorted(
            {
                v["meaning"]
                for v in values
                if (v["family"], v["category"], v["code"]) == (key, category, code)
            }
        )
        if meanings:
            return ("ambiguous" if len(meanings) > 1 else basis), meanings
    return "unknown", []


def topology(kinds, edges, uid):
    """Follow each port to the actual connector, keeping inline attachments distinct."""
    require(kinds.get(uid) == "PIDPipingComponent", "unexpected component")
    require(all(a in kinds and b in kinds for _, a, b in edges), "unresolved endpoint")
    ports = [a for r, a, b in edges if r == "PipingPortComposition" and b == uid]
    sides = []
    double = len(ports) != len(set(ports)) or len(ports) > 2
    for port in sorted(set(ports)):
        require(kinds[port] == "PIDPipingPort", "unexpected port")
        own = [b for r, a, b in edges if r == "PipingPortComposition" and a == port]
        paths = [
            (r, b)
            for r, a, b in edges
            if r in ("PipingEnd1Conn", "PipingEnd2Conn", "PipingTapOrFitting") and a == port
        ]
        double |= len(own) != 1 or len(paths) > 1
        for rel, c in paths:
            require(kinds[c] == "PIDPipingConnector", "unexpected pipe")
            lines = [b for r, a, b in edges if r == "PipingConnectors" and a == c]
            require(all(kinds[q] == "PIDPipeline" for q in lines), "unexpected pipeline")
            double |= len(lines) > 1
            sides.append({"port": port, "connector": c, "rel": rel, "lines": sorted(lines)})
    if double:
        state = "ambiguous"
    elif len(sides) != 2:
        state = "incomplete"
    elif all(x["rel"] == "PipingTapOrFitting" for x in sides):
        state = "inline_tap" if sides[0]["connector"] == sides[1]["connector"] else "two_taps"
    elif sides[0]["connector"] == sides[1]["connector"]:
        state = "same_connector"
    elif any(x["rel"] == "PipingTapOrFitting" for x in sides):
        state = "mixed"
    else:
        state = "two_ends"
    return {"state": state, "sides": sides, "ports": len(ports)}


def _record(family, sheet, category, code, meaning, *anchors):
    return {
        "family": family,
        "source": sheet,
        "category": category,
        "code": code,
        "meaning": meaning.strip(),
        "anchors": list(anchors),
    }


def _component(value):
    return "valve" if "阀" in value else "equipment"


def word_rules(texts):
    """Recognize numbering tables by header, not by page or absolute offsets."""
    rules = []
    for number, line_text in enumerate(texts, 1):
        raw = line_text.strip()
        cells = raw.split("||")
        header = re.sub(r"\s+", "", cells[0])

        def add(cat, code, value, number=number):
            if code.strip() and value.strip():
                rules.append(_record("W", "Word", cat, code.strip(), value, str(number)))

        if header.startswith("常压") and len(cells) > 1:
            for data in cells:
                row = data.split("|")
                if len(row) == 2 and row[1].isdigit():
                    add("pressure", row[1], row[0])
        if header.startswith(
            ("序号|设备符号|设备名称", "序号|介质代号|介质名称", "序号|材质代号|管线材质")
        ):
            for data in cells[1:]:
                fields = data.split("|")
                for offset in (0, 3):
                    row = fields[offset : offset + 3]
                    if len(row) != 3 or not row[0].strip().isdigit():
                        continue
                    category = (
                        "medium"
                        if "介质" in header
                        else "material"
                        if "材质" in header
                        else _component(row[2])
                    )
                    add(category, row[1], row[2])
        elif header.startswith(("单元代号|单元名称", "保温代号|保温型式", "单体代号|单体名称")) or (
            len(cells) > 1 and "单体代号|单体名称" in cells[1]
        ):
            section = "单体代号" in raw
            for data in cells[2 if section else 1 :]:
                fields = data.split("|")
                for offset in (0, 2):
                    row = fields[offset : offset + 2]
                    if len(row) != 2 or not re.fullmatch("[A-Z]{1,3}|[0-9]{1,2}", row[0].strip()):
                        continue
                    category = (
                        ("section_1" if offset == 0 else "section_2")
                        if section
                        else (
                            "insulation" if "保温" in header else "unit" if row[0].isdigit() else "variable"
                        )
                    )
                    add(category, row[0], row[1])
        elif header.startswith("序号|代码|名称|英文名称"):
            for row in cells[1:]:
                values = row.split("|")
                if len(values) >= 3 and values[0].isdigit():
                    add("document", values[1], values[2])
        if "A/B/C" in raw and "区分" in raw:
            add("suffix", "valve" if "阀门" in raw else "instrument" if "仪表" in raw else "equipment", raw)
        if raw.startswith(
            (
                "设备代号：",
                "仪表代号：",
                "阀门代号：",
                "管线代号：",
                "管道编号示例",
                "设备号示例",
                "仪表编号示例",
                "阀门编号示例",
            )
        ):
            add("format", raw[:2], raw)
        if (
            "跨页" in raw
            or "公用系统总管线" in raw
            or "管线编号按照编号原则" in raw
            or "在2个单元（或图）中的编号" in raw
        ):
            add("note", "pipeline", raw)
    return rules


def legend_rules(family, sheet, labels, bounds, layout):
    """Extract explicit, local text pairs for two verified legend layouts.

    Coordinates in thousandths of the frame allow translations and scaling.
    Unknown layouts are retained separately and never interpreted as this table.
    """
    x0, y0, x1, y1 = bounds
    require(x1 > x0 and y1 > y0 and layout in {"process", "water"}, "invalid legend layout")
    require(family and family != "W" and sheet, "missing legend source")
    points = []
    handles = set()
    for item in labels:
        t, x, y, _, handle = _location(item)
        require(handle not in handles, "duplicate legend location")
        handles.add(handle)
        points.append(
            (
                round(1000 * (x - x0) / (x1 - x0)),
                round(1000 * (y - y0) / (y1 - y0)),
                " ".join(t.split()),
                handle,
            )
        )
    result = []

    def add(category, code, value, *anchors):
        cat = _component(value) if category == "component" else category
        result.append(_record(family, sheet, cat, code, value, *anchors))

    def pair(category, code_x, value_x, low, high, pattern, dx=5, dy=4):
        for x, y, code, h in points:
            if abs(x - code_x) > dx or not low <= y <= high or not re.fullmatch(pattern, code):
                continue
            for a, b, v, g in points:
                if abs(a - value_x) <= dx and abs(b - y) <= dy and g != h:
                    add(category, code, v, h, g)

    for x, y, t, h in points:
        if t == "后缀代号" or (
            y < 155
            and t
            in {
                "阀门编号",
                "设备编号",
                "管道序号",
                "管线序号",
                "阀门代号",
                "设备代号",
                "管道公称",
                "管线公称",
                "直径mm",
                "单体代号",
                "单元代号",
                "压力等级代号",
                "材质代号",
                "介质代号",
            }
        ):
            add("field", str(x), t, h)
        if layout == "water":
            match = re.fullmatch(r"(\d+) (.+)", t)
            if match and 265 <= x <= 279 and 830 <= y <= 935:
                add("unit" if y > 880 else "section_local", *match.groups(), h)
            if 395 <= x <= 423 and 225 <= y <= 285 and (m := re.fullmatch(r"(.+) ([A-Z])", t)):
                add("material", m[2], m[1], h)
            if 640 <= x <= 655 and 48 <= y <= 65 and t == "(省略)":
                for a, b, v, other in points:
                    if v == "常开" and abs(b - y) <= 3 and abs(a - 673) < 5:
                        add("state", t, v, h, other)
        else:
            combined = re.fullmatch(r"([A-Z]{1,6}) (.+)", t)
            if combined:
                if 58 <= x <= 78 and 538 <= y <= 910:
                    add("component", *combined.groups(), h)
                elif 60 <= x <= 176 and 350 <= y <= 500:
                    add("medium", *combined.groups(), h)
                elif 363 <= x <= 380 and 24 <= y <= 101:
                    add("insulation", *combined.groups(), h)
            if 74 <= x <= 92 and 175 <= y <= 300 and (m := re.fullmatch(r"(.+) ([A-Z])", t)):
                add("material", m[2], m[1], h)
            if 225 <= x <= 342 and 150 <= y <= 291 and (m := re.fullmatch(r"([0-9]{1,2}) ([0-9.]+MPa)", t)):
                add("pressure", *m.groups(), h)
    if layout == "water":
        pair("component", 107, 155, 506, 930, "[A-Z]+")
        pair("variable", 88, 116, 222, 449, "[A-Z]")
        pair("function", 88, 179, 222, 449, "[A-Z]")
        pair("medium", 280, 325, 435, 590, "[A-Z]+")
        pair("pressure", 281, 329, 642, 746, "[0-9]+")
        pair("state", 652, 673, 68, 85, "[A-Z]+")
    else:
        pair("pressure", 236, 275, 270, 290, "0")
        pair("unit", 222, 151, 520, 919, "[0-9]{2}", 6)
        pair("section_1", 318, 256, 674, 905, "[0-9]+")
        pair("section_2", 317, 256, 550, 590, "[0-9]+")
        pair("instrument", 259, 289, 357, 482, "[A-Z]+")
        for x in (367, 426):
            pair("variable", x, x + 15, 425, 480, "[A-Z]")
        for x in (488, 540):
            pair("function", x, x + 15, 417, 480, "[A-Z]")
        for x in (610, 679):
            pair("state", x, x + 15, 430, 480, "[A-Z]{2}")
        for x in (622, 701):
            pair("variable", x, x + 15, 264, 317, "[A-Z]")
            pair("function", x, x + 15, 163, 227, "[A-Z]")
            pair("state", x, x + 15, 80, 132, "[A-Z]+")
    return result


def compare_valve(auto, refs):
    """Compare evidence field by field. Reference differences never certify or reject an output."""
    result = {
        "approved": False,
        "status": "unpaired" if not refs else "paired" if len(refs) == 1 else "ambiguous",
    }
    for field in ("type", "diameter", "attachment", "lines"):
        result[field] = "unknown"
    if len(refs) != 1:
        return result
    manual = refs[0]
    for field in ("type", "diameter"):
        if auto[field] and manual[field]:
            result[field] = "same" if auto[field] == manual[field] else "different"
    connected = {"two_ends", "inline_tap"}
    if auto["state"] in connected and manual["state"] in connected:
        result["attachment"] = "same" if auto["state"] == manual["state"] else "different"
        if all(len(z["lines"]) == 2 and all(z["lines"]) for z in (auto, manual)):
            result["lines"] = "same" if sorted(auto["lines"]) == sorted(manual["lines"]) else "different"
    return result


def layout(texts):
    """A supported table needs local captions. Never guess from the sheet name."""
    words = {re.sub(r"\s+", "", text) for text in texts}
    if {"设备代号", "连接线图例代号", "仪表代号", "阀门编号"} <= words:
        return "water"
    if {"主要设备及阀门代号", "后缀代号", "介质代号"} <= words:
        return "process"
    return None


def tag_key(text):
    m = parts(text)
    return m["prefix"] + m["digits"] + m["suffix"] if m else None


def annotations(labels):
    """Source-only occurrences, including nonstandard widths and undecided suffixes."""
    result = {"tags": [], "lines": [], "notes": [], "fragments": []}
    seen = set()
    for item in labels:
        text, x, y, kind, handle = _location(item)
        require(handle and handle not in seen and kind in {"ATTRIB", "TEXT", "MTEXT"}, "unexpected label")
        seen.add(handle)
        if (
            kind == "ATTRIB"
            and len(item) > 6
            and item[6] in {"工程编号", "项目编号", "工程号", "项目号", "工程代号", "项目代号"}
        ):
            continue
        value = text.strip()
        loc = {"handle": handle, "text": text, "xy": [x, y], "entity": kind}
        if match := parts(value):
            result["tags"].append({**loc, **match})
        elif run := line(value):
            result["lines"].append({**loc, **run})
        elif re.fullmatch(r"[0-9]{5,8}[A-Z]?|[A-Z]{1,6}-?[0-9]{4,8}[A-Z](?:/[A-Z])+", value):
            result["fragments"].append(loc)
        elif re.search(
            r"尾号|后缀|虚线|实线|点划线|表示|图例|编号原则|代号为|利旧|代表|跨页|管线编号|图中|厂家|预留|本图|详见",
            value,
        ):
            result["notes"].append(loc)
    return result


def catalogue(paragraphs, roster, cad):
    require(roster and set(roster) == set(cad), "source roster mismatch")
    rules = word_rules(paragraphs)
    sheets = {}
    family_sources = {}
    for code, row in sorted(roster.items()):
        family = code.split("-")[0]
        require(row["kind"] in {"legend", "process", "flow"} and row["parent"], "unexpected sheet class")
        require(family_sources.setdefault(family, row["parent"]) == row["parent"], "source family changed")
        labels = cad[code]["labels"]
        common = {"family": family, "kind": row["kind"]}
        if row["kind"] == "legend":
            style = layout(v[0] for v in labels)
            if style:
                rules.extend(legend_rules(family, code, labels, row["bounds"], style))
            sheets[code] = {**common, "layout": style, "labels": labels}
        else:
            sheets[code] = {**common, **annotations(labels)}
    return {"rules": rules, "sheets": sheets, "approved": False}


def reference_status(original, reference, confirmed):
    """Only an explicitly confirmed single-character transcription can act as an alias."""
    if not original or not reference:
        return "unmatched"
    if original == reference:
        return "same"
    if original.replace("-", "") == reference.replace("-", ""):
        return "separator"
    if (
        confirmed is True
        and len(original) == len(reference)
        and len(original) > 2
        and original[0] == reference[0]
        and original[2:] == reference[2:]
        and original[1].isalpha()
        and reference[1].isalpha()
    ):
        return "confirmed_typo"
    return "unmatched"


def valve_view(doc, prefixes):
    """Keep each model distinct, even when several objects display the same tag."""
    nodes = {}
    edges = []
    for z in doc:
        if z.tag == "Rel":
            e = z.find("IRel")
            require(e is not None, "missing relation")
            edges.append(tuple(e.get(k) for k in ("DefUID", "UID1", "UID2")))
        else:
            ob = z.find("IObject")
            require(ob is not None and ob.get("UID") and ob.get("UID") not in nodes, "bad object")
            nodes[ob.get("UID")] = z
    kinds = {key: v.tag for key, v in nodes.items()}
    names = {key: v.find("IObject").get("Name", "") for key, v in nodes.items()}
    values = []
    for uid, element in nodes.items():
        if element.tag != "PIDPipingComponent":
            continue
        name = names[uid]
        tag = parts(name)
        if not tag or tag["prefix"] not in prefixes:
            continue
        item = element.find("IPipingComponent")
        diameter = element.find("IPipeCrossSectionItem")
        graph = topology(kinds, edges, uid)
        lines = []
        for side in graph["sides"]:
            side["number"] = names[side["port"]]
            side["line_names"] = [names[k] for k in side["lines"]]
            lines.append(side["line_names"][0] if len(side["lines"]) == 1 else "")
        values.append(
            {
                **graph,
                "uid": uid,
                "name": name,
                "key": tag_key(name),
                "lines": lines,
                "diameter": diameter.get("NominalDiameter", "") if diameter is not None else "",
                "type": item.get("PipModelCode", "") if item is not None else "",
                "attributes": {v.tag: dict(v.attrib) for v in element if v.attrib and v.tag != "IObject"},
            }
        )
    return values


def check_generated_identity(properties, uid):
    """Generated PIDs may serialize their document ID as ASCII or as text."""
    values = [p["value"] for p in properties if p["property_name"] == "_SPID"]
    require(
        isinstance(uid, str) and uid and len(values) == 1 and values[0] in (uid, uid.encode("ascii")),
        "wrong PID identity",
    )


def witnessed(valve, labels):
    """Named, two-sided line evidence does not alone establish geometrical adjacency."""
    if valve["state"] not in ("two_ends", "inline_tap") or len(valve["lines"]) != 2:
        return False
    expected = [line(v) for v in valve["lines"]]
    actual = [line(v) for v in labels]
    return all(q and q in actual for q in expected)


def join(automatic, manual, source):
    """Do not reduce a many-to-one drawing or ambiguous tag to the first model."""
    by_ref = defaultdict(list)
    by_tag = defaultdict(list)
    counts = Counter(x["key"] for x in automatic)
    for v in manual:
        by_ref[v["key"]].append(v)
    for s in source:
        key = tag_key(s["text"])
        if key:
            by_tag[key].append(s)
    result = []
    for v in automatic:
        key = v["key"]
        refs = by_ref[key]
        hits = by_tag[key]
        unique = len(hits) == 1 and counts[key] == 1
        comparison = compare_valve(v, refs if unique else [])
        if not hits:
            comparison["status"] = "no_source"
        elif not unique:
            comparison["status"] = "ambiguous"
        result.append(
            {
                "auto": v,
                "source": hits,
                "manual": refs[0] if unique and len(refs) == 1 else None,
                "comparison": comparison,
            }
        )
    return result


def valve_codes(catalog, token):
    """Select only this source family's explicitly coded valves and Word candidates."""
    family = catalog["sheets"][token]["family"]
    return {
        v["code"] for v in catalog["rules"] if v["family"] in {family, "W"} and v["category"] == "valve"
    }


def _data(val):
    path, digest, doc_uid = val
    data = qa.regular(path).read_bytes()
    require(hashlib.sha256(data).hexdigest() == digest, "changed Data file")
    require(b"<!DOCTYPE" not in data.upper(), "unsupported document type")
    root = ElementTree.fromstring(data)
    require(doc_uid and root.get("DocUID") == doc_uid, "wrong XML document")
    return root


def review_sheet(catalog, token, automatic, reference=None):
    """A hand-drawn reference is optional and can only be read after production output."""
    sheet = catalog["sheets"][token]
    require(sheet["kind"] in {"flow", "process"}, "legend is not an output drawing")
    allowed = valve_codes(catalog, token)
    auto = valve_view(_data(automatic), allowed)
    manual = []
    if reference is not None:
        qa.disjoint([automatic[0], reference[0]])
        require(automatic[1] != reference[1], "same content used as answer")
        manual = valve_view(_data(reference), allowed)
    rows = join(auto, manual, sheet["tags"])
    names = {v["text"] for v in sheet["lines"]}
    for row in rows:
        valve = row["auto"]
        row["pipe_evidence"] = witnessed(valve, names)
        row["type_rule"] = resolve(
            catalog["rules"], sheet["family"], "valve", parts(valve["name"])["prefix"]
        )
    return rows


def _location(entry):
    require(isinstance(entry, (list, tuple)) and len(entry) >= 5, "incomplete CAD location")
    text, x, y, kind, handle = entry[:5]
    require(
        isinstance(text, str)
        and text.strip()
        and isinstance(handle, str)
        and handle.strip()
        and kind in {"TEXT", "MTEXT", "ATTRIB"}
        and all(type(v) in (int, float) and math.isfinite(v) for v in (x, y)),
        "invalid CAD location",
    )
    return text, x, y, kind, handle


def extract(word, source, roster, out):
    """Read independently pinned input files and emit private rule evidence."""
    qa.disjoint([word[0], source[0], roster[0], out])
    require(not qa.corpus.checked(out).exists(), "new output required")
    qa.check_input(word[0], {word[1]}, set())
    sheets = qa.pinned(*roster)
    cad = qa.pinned(*source)
    for code, item in sheets.items():
        require(
            cad[code]["kind"] == item["kind"]
            and item["dxf"] == cad[code]["input"]
            and item["n"] == cad[code]["n"]
            and item["number"] in {v[0] for v in cad[code]["labels"]},
            "wrong sheet input",
        )
    data = catalogue(read_word(word[0]), sheets, cad)
    data["inputs"] = [word[1], source[1], roster[1]]
    require(all(qa.sha(qa.regular(p)) == pin for p, pin in (word, source, roster)), "input changed")
    qa.save(out, data)
    require(qa.load(out) == data, "output changed")
    return data


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("word", "cad", "roster"):
        parser.add_argument("--" + name, type=Path, required=True)
        parser.add_argument("--" + name + "-sha", required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        data = extract(
            (args.word, args.word_sha), (args.cad, args.cad_sha), (args.roster, args.roster_sha), args.out
        )
    except (OSError, KeyError, TypeError, IndexError, ValueError, AttributeError, struct.error):
        print("Invalid source evidence", file=sys.stderr)
        return 2
    print(len(data["sheets"]), "sheets", len(data["rules"]), "source rows. Diagnostic only.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
