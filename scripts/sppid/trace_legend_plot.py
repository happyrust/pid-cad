"""Read-only audit of one failed legend from a sheet-split manifest (#246).

Pass --plan (sheets.json), --source (the original DWG), --stem, --retry-dwg
and --retry-dxf. Each retry folder contains the input copy, summary.json and
an empty out/ after a failed --verify-plot run. Redirect stdout to a private
file. Exit 0 means the failure was traced, never that the drawing passed.
A missing literal in a compressed DWG is inconclusive. No text is repaired.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import unicodedata


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def checked_bytes(path, expected):
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == expected, "input digest mismatch")
    return data


def dwg_literal(data, text):
    """Look for complete UTF-16LE payloads at any MSB-first DWG bit offset."""
    raw = text.encode("utf-16-le")
    if len(raw) < 8:
        return {"state": "too_short"}
    value = int.from_bytes(raw, "big")
    hits = []
    for shift in range(8):
        # Only the first and last byte can be shared with unrelated fields.
        needle = (value >> shift).to_bytes(len(raw), "big")[1:]
        start = 0
        while (pos := data.find(needle, start)) != -1:
            start = pos + 1
            end = pos - 1 + len(raw) + bool(shift)
            if pos < 1 or end > len(data):
                continue
            window = int.from_bytes(data[pos - 1:end], "big")
            if ((window >> (-shift % 8)) & ((1 << (8 * len(raw))) - 1)) == value:
                hits.append((pos - 1) * 8 + shift)
                if len(hits) == 2:
                    return {"state": "ambiguous"}
    if hits:
        return {"state": "unique_literal", "bit_offset": hits[0]}
    return {"state": "not_found_inconclusive"}


def read_label(data, handle):
    """Read a single group-1 TEXT from the UTF-8 derived ASCII DXF."""
    require(b"AutoCAD Binary DXF" not in data[:32], "binary DXF unsupported")
    lines = iter(data.splitlines())
    hits, section, record = [], None, []
    entity = None
    for raw in lines:
        code, value = int(raw), next(lines, None)
        require(value is not None, "incomplete DXF pair")
        if code == 0:
            if section == b"ENTITIES" and entity == b"TEXT":
                ids = [v for k, v in record if k == 5]
                if ids and int(ids[0], 16) == handle:
                    labels = [v for k, v in record if k == 1]
                    require(len(ids) == len(labels) == 1, "ambiguous DXF fields")
                    hits.append(labels[0].decode("utf-8"))
            entity, record = value.strip(), []
            if entity == b"ENDSEC":
                section = None
        elif entity == b"SECTION" and code == 2:
            section = value.strip()
        elif section == b"ENTITIES" and entity == b"TEXT" and code in (1, 5):
            record.append((code, value))
    require(len(hits) == 1 and hits[0], "expected one matching TEXT entity")
    return hits[0]


def plot_failure(message, label):
    """Match the actual pid-plot diagnostic, including Rust debug escapes."""
    def decode(token):
        def unescape(match):
            code = match[1]
            return chr(int(code, 16)) if code else match[2]
        return re.sub(r'\\(?:u\{([a-fA-F0-9]{1,6})\}|([\\\'"]))', unescape, token)

    match = re.search(r'no face draws (.*?) of the label "((?:[^"\\]|\\.)*)", which names ', message)
    require(match and decode(match[2]) == label, "plot label mismatch")
    tokens = re.findall(r"'((?:[^'\\]|\\.)+)'", match[1])
    require(tokens and ", ".join(f"'{v}'" for v in tokens) == match[1], "invalid missing glyphs")
    missing = [decode(t) for t in tokens]
    require(all(len(c) == 1 and c in label for c in missing), "irrelevant missing glyph")
    return sorted({f"U+{ord(c):04X}" for c in missing})


def retry(folder, stem, ext, digest, label):
    checked_bytes(folder / f"{stem}.{ext}", digest)
    report = json.loads((folder / "summary.json").read_text(encoding="utf-8-sig"))
    require(report["files_failed"] == 1 and report["files_converted"] == 0
            and report["files_sha256"] == {} and len(report["errors"]) == 1,
            "not a single failed conversion")
    require(not any((folder / "out").iterdir()), "failed output directory not empty")
    message = report["errors"][0]
    require(message.startswith(stem + ":"), "wrong sheet in receipt")
    return plot_failure(message, label)


def trace(plan, source, stem, retry_dwg, retry_dxf):
    require(re.fullmatch(r"F[0-9]+-S[0-9]+", stem), "invalid sheet code")
    manifest = json.loads(plan.read_text(encoding="utf-8-sig"))
    rows = [(src, row) for src in manifest["sources"] for row in src["sheets"]
            if row["stem"] == stem]
    require(len(rows) == 1, "sheet missing or duplicated")
    src, row = rows[0]
    sheet = row["sheet"]
    require(sheet["kind"] == "legend" and len(sheet["suspect_text"]) == 1,
            "expected a legend with one suspect text handle")
    handle = sheet["suspect_text"][0]
    require(handle in sheet["handles"], "text outside selected sheet")
    original = checked_bytes(source, src["source_sha256"])
    dwg = checked_bytes(plan.parent / "drawings" / (stem + ".dwg"), row["sha256"])
    dxf = checked_bytes(plan.parent / "derived" / (stem + ".dxf"), row["dxf_sha256"])
    label = read_label(dxf, handle)
    a = retry(retry_dwg, stem, "dwg", row["sha256"], label)
    b = retry(retry_dxf, stem, "dxf", row["dxf_sha256"], label)
    require(a == b, "different glyph failures across formats")
    return {"sheet": stem, "handle": f"{handle:X}", "status": "plot_failed",
            "original_dwg": dwg_literal(original, label),
            "split_dwg": dwg_literal(dwg, label),
            "derived_dxf_utf8_sha256": hashlib.sha256(label.encode()).hexdigest(),
            "characters": len(label), "private_use": sum(unicodedata.category(c) == "Co" for c in label),
            "plot_missing_both": a, "checked_empty_outputs": 2}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("plan", "source", "retry-dwg", "retry-dxf"):
        parser.add_argument("--" + arg, type=Path, required=True)
    parser.add_argument("--stem", required=True)
    try:
        print(json.dumps(trace(**vars(parser.parse_args())), indent=2))
    except (OSError, KeyError, TypeError, ValueError, IndexError) as error:
        parser.error(str(error))
