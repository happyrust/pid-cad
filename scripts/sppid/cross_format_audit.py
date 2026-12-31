"""Read-only #252 trace from sealed DWG and DXF through five output files.

Supply --candidate FULL_COMMIT for a pid252-candidate-v1 freeze.
Omitting it selects only the historical archive. Never invoke a converter.
Standard output is a redacted index. The optional local detail contains private
entity keys and raw doubles and must remain outside all checkouts.
"""

import argparse
import json
import math
import re
import struct
import sys
from collections import Counter
from pathlib import Path

import artifact_audit as prior
from artifact_audit import need, pair
from artifact_pid_diff import first_byte, probe, records
from cross_format_angles import (
    degree_collision,
    lettered,
    ordered_matches,
    stage_controls,
)
from cross_format_batch import (
    CONTROL,
    FORMATS,
    GROUPS,
    REVISION,
    ROUNDS,
    SUFFIXES,
    Evidence,
    checked,
    verify_file,
)
from cross_format_candidate import Candidate, compare_files
from cross_format_sources import clean_environment, inspect_sources

ROOT = Path(__file__).resolve().parents[2]
LENGTH = re.compile(rb'"b_level_pdf_bytes"\s*:\s*(\d+)')


def check_coverage(a, b, sizes):
    """Verify the raw digit span as well as the parsed path and measured lengths."""
    other = []
    for raw, size in zip((a, b), sizes, strict=True):
        doc = pair.readjson(raw.decode("utf-8-sig"))
        value = doc["pid_verification"]["b_level_pdf_bytes"]
        hits = list(LENGTH.finditer(raw))
        need(
            type(value) is int
            and value == size
            and size > 0
            and len(hits) == 1
            and hits[0][1] == str(size).encode(),
            "Coverage size mismatch",
        )
        other.append((raw[: hits[0].start(1)], raw[hits[0].end(1) :]))
    need(other[0] == other[1], "other raw Coverage bytes changed")
    return first_byte(a, b)


def validate_pid(delta):
    if delta["first"] is None:
        need(not delta["streams"] and not delta["unmapped"], "inconsistent identical PID")
        return
    need(delta["unmapped"] == 0 and len(delta["streams"]) == 1, "unexplained PID bytes")
    stream = delta["streams"][0]
    need(
        stream["path"] == ["Sheet6"]
        and stream.get("unknown_bytes") == 0
        and stream.get("bytes", 0) > 0
        and stream.get("records"),
        "unexpected PID stream or record",
    )
    for row in stream["records"]:
        need(
            row["bound"] is False and row["unknown_bytes"] == 0 and row["fields"],
            "bound or unidentified PID change",
        )
        for f in row["fields"]:
            need(
                re.fullmatch(r"vertex\[\d+\]\.y|direction\.(sin|cos)", f["name"])
                and 0 < f["abs"] <= 2**-52,
                "unexpected PID field or size of delta",
            )


def read_back(trial, stem, files, plant=None):
    data = pair.data_xml(files["_Data.xml"])
    pair.check_meta(files["_Meta.xml"], data, stem)
    cv = prior.read(files["_Coverage.json"])
    need(
        pair.compact(cv) == pair.compact(trial.sheets[stem])
        and cv["doc_uid"] == data["header"]["DocUID"]
        and data["header"]["DocName"] == stem
        and data["header"]["Plant"] == ("P01" if plant is None else plant),
        "document identity or receipt mismatch",
    )
    v = cv["pid_verification"]
    links = trial.bindings[stem]
    need(
        all(
            type(v[k]) is int and v[k] == links
            for k in (
                "xml_rep_count",
                "matched_graphic_oids",
                "matched_model_uids",
                "matched_representation_uids",
            )
        )
        and all(
            v[k] == []
            for k in (
                "missing_graphic_oids_in_pid",
                "missing_model_uids_in_pid",
                "mismatched_links",
            )
        )
        and v["spid_matches_doc_uid"] is True
        and v["a_level_index_consistent"] is True,
        "graph verification failed",
    )
    if plant is not None:
        # Check per-sheet XML totals and end attribution independently of batch totals.
        counts = {
            "sheets": [cv],
            "errors": [],
            "files_converted": 1,
            "files_failed": 0,
            "pid_files_written": 1,
            "pdf_files_plotted": 1,
            "total_items_written": cv["total_items_written"],
            "total_relations_written": cv["total_relations_written"],
        }
        pair.verify_counts(data, cv, counts, files[".pidplot.pdf"])
    result = pair.binary_probe(files[".pid"], data, trial.probe, clean_environment())
    need(result["links"] == links and not result["extra_model_links"], "unresolved PID binding")
    if plant is not None:
        # Keep identifiers local. Comparisons include direction, relation type,
        # endpoints and exact representation/model ownership, not just totals.
        result["representation_links"] = data["links"]
        result["business_edges"] = {
            tuple(edge) for edge in data["edges"] if edge[0] not in (pair.DRC, pair.DI)
        }
    result["bound"] = {link[0] for link in data["links"].values()}
    return result


def _sheet(path):
    import olefile

    with olefile.OleFileIO(path) as doc:
        return doc.openstream("Sheet6").read()


def _series(data):
    """Index the emitted polylines AND the two-vertex arcs encoded as lines."""
    result = {}
    for i, (offset, kind, end) in enumerate(records(data)):
        if kind & 0x8000:
            continue
        kind &= 0x3FFF
        if kind == 0x18 and end - offset == 56:
            result[i] = data[offset + 24 : end]
        elif kind == 0x84:
            (count,) = struct.unpack_from("<I", data, offset + 24)
            if end - offset == 30 + 16 * count:
                result[i] = data[offset + 30 : end]
    return result


def _arc_ranks(source, series):
    # Same-layer duplicate strokes have the same frame predicates. The writer
    # appends frame strokes last and separates two-vertex lines from polylines.
    # Do not rely on one global monotone ordering across these partitions.
    left, right = series
    pairs = [(i, (points, right.get(i))) for i, points in left.items()]
    inferred = {}
    for part in source.arc_groups.values():
        wanted = [key for _, key in part]
        keys = set(wanted)
        sub = [(i, key) for i, key in pairs if key in keys]
        for (rank, _), index in zip(part, ordered_matches(wanted, sub), strict=True):
            need(index not in inferred, "ambiguous arc family")
            inferred[index] = rank
    return inferred


def _text_record(data, row):
    start = row["offset"] + 6
    need(struct.unpack_from("<H", data, start + 18)[0] == 1, "unsupported text record")
    (n,) = struct.unpack_from("<H", data, start + 22)
    pos = start + 24 + 2 * n
    text = data[start + 24 : pos].decode("utf-16-le").strip()
    return text, data[pos : pos + 32]


def _match_sources(stem, source, paths, delta, *, historical=True):
    series = [_sheet(p) for p in paths]
    xy = [_series(data) for data in series]
    ordered = stem == "F04-S017" if historical else any(len(v) > 1 for v in source.arcs.values())
    ranks = _arc_ranks(source, xy) if ordered else {}
    unlinked = [
        rank
        for rank, key in source.controls
        if not any(key == v == xy[1].get(j) for j, v in xy[0].items())
    ]
    if historical:
        need(unlinked == ([1, 5] if stem == "F04-S018" else []), "different arc control set")
    if historical and stem == CONTROL:
        need(delta["first"] is None and not source.angle_rows, "control changed")
        for part in source.arc_groups.values():
            need(
                all(any(k == x == xy[1].get(i) for i, x in xy[0].items()) for _, (k, _) in part),
                "control arc not reproduced",
            )
        return [], [], unlinked, len(ranks)
    matched, turned, used = [], [], set()
    for row in delta["streams"][0]["records"]:
        idx = row["index"]
        if row["type"] & 0x3FFF == 0x84:
            key = tuple(index[idx] for index in xy)
            choices = source.arcs.get(key, [])
            if len(choices) > 1:
                choices = [c for c in choices if c["rank"] == ranks.get(idx)]
            method = "cohort_order" if idx in ranks else "vertices"
        else:
            (t1, pose1), (t2, pose2) = [_text_record(data, row) for data in series]
            need(t1 == t2, "text value changed")
            choices = source.text.get((t1, pose1, pose2), [])
            method = "text_pose"
            p, q = [struct.unpack("<dddd", b) for b in (pose1, pose2)]
            a, b = [lettered(math.atan2(t[3], t[2])) for t in (p, q)]
            need(a[0] == b[0], "plot orientation class changed")
            if a != b:
                turned.append((idx, p[:2], a[1:], b[1:]))
        need(len(choices) == 1 and choices[0]["handle"] not in used, "missing or reused source")
        used.add(choices[0]["handle"])
        matched.append({"record": idx, "method": method, "angle": choices[0]})
    need(
        len(matched) == source.counts["directions"] + source.counts["changed_arcs"],
        "unaccounted source records",
    )
    return matched, turned, unlinked, len(ranks)


def _gray(paths):
    import pymupdf as fitz
    from PIL import Image, ImageChops

    images = []
    for path in paths:
        with fitz.open(path) as doc:
            page = doc[0]
            scale = 1600 / max(page.rect.width, page.rect.height)
            pix = page.get_pixmap(
                matrix=fitz.Matrix(scale, scale), colorspace=fitz.csGRAY, alpha=False, annots=False
            )
            img = Image.frombytes("L", (pix.width, pix.height), pix.samples)
            need(img.getextrema()[0] < 245, "blank grayscale image")
            images.append(img)
    need(images[0].size == images[1].size, "different raster size")
    return {
        "px": list(images[0].size),
        "changed": sum(ImageChops.difference(*images).histogram()[1:]),
    }


def check_text_probe(graphics, sheets, record):
    """Compare the independent pid193-probe-1 TEXT layout with the raw record."""
    for graphic, sheet in zip(graphics, sheets, strict=True):
        need(
            len(graphic) == 13 and graphic[:3] == ["Sheet6", record["oid"], "TEXT"],
            "unexpected text probe layout",
        )
        text, pose = _text_record(sheet, record)
        x, y, cos, sin = struct.unpack("<dddd", pose)
        need(
            tuple(graphic[7:10]) == (x, y, cos)
            and graphic[5] == math.atan2(sin, cos)
            and isinstance(graphic[3], str)
            and graphic[3].strip() == text,
            "text probe disagrees with stored direction or insertion",
        )
    first, second = graphics
    need(
        first[:5] == second[:5] and first[6:9] == second[6:9] and first[10:] == second[10:],
        "other text probe attributes changed",
    )


def check_text_matrix(lines, directions):
    """All four linear coefficients must follow one unchanged horizontal scale.

    The locked writer emits (w*cos, w*sin, -sin, cos) on this route. Dividing
    the dominant component by its unit vector can itself round. Test nearby
    representable widths by exact forward multiplication on both sides.
    """
    tokens = [line.split() for line in lines]
    need(all(len(t) == 7 and t[-1] == b"Tm" for t in tokens), "invalid text matrix")
    a, b = tokens
    need(a[4:] == b[4:], "unexpected PDF translation")
    need(
        all(re.fullmatch(rb"-?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)", x) for t in tokens for x in t[:6])
        and all(math.isfinite(float(x)) for t in tokens for x in t[:6]),
        "invalid PDF number",
    )
    need(
        re.split(rb"\S+", lines[0]) == re.split(rb"\S+", lines[1])
        and all((x == y) == (float(x) == float(y)) for x, y in zip(a[:4], b[:4])),
        "unexplained PDF spelling",
    )
    for row, (cos, sin) in zip(tokens, directions, strict=True):
        need((float(row[2]), float(row[3])) == (-sin, cos), "PDF direction disagreement")
    component = int(abs(directions[0][1]) > abs(directions[0][0]))
    need(directions[0][component] != 0, "invalid text direction")
    scale = float(a[component]) / directions[0][component]
    need(
        any(
            math.isfinite(width)
            and width > 0
            and all(
                (float(row[0]), float(row[1])) == (width * cos, width * sin)
                for row, (cos, sin) in zip(tokens, directions, strict=True)
            )
            for width in (
                scale,
                math.nextafter(scale, 0.0),
                math.nextafter(scale, math.inf),
            )
        ),
        "inconsistent text matrix scale",
    )


def _matrix_check(paths, pdf, turned):
    content = [o for o in pdf["objects"] if "tm" in o]
    need(len(content) == 1 and len(content[0]["tm"]) == len(turned) > 0, "unexplained PDF changes")
    import pymupdf as fitz

    obj = content[0]
    rows = []
    for p in paths:
        with fitz.open(p) as doc:
            rows.append(doc.xref_stream(obj["xref"]).splitlines(keepends=True))
    need(len(rows[0]) == len(rows[1]), "content stream layout changed")
    changed = [i for i, (a, b) in enumerate(zip(*rows)) if a != b]
    need([s["line"] - 1 for s in obj["tm"]] == changed, "unclassified content bytes")
    anchors = []
    for (index, pt, left, right), line, values in zip(turned, changed, obj["tm"], strict=True):
        check_text_matrix([r[line] for r in rows], (left, right))
        a = rows[0][line].split()
        values["record"] = index
        anchors.append((float(a[4]) - pt[0] * 72000 / 25.4, float(a[5]) + pt[1] * 72000 / 25.4))
    # Association check only. Neither this tolerance nor the rendering test
    # changes the independent raw file verdict.
    need(max(math.dist(q, anchors[0]) for q in anchors) < 1e-10, "relative text positions disagree")


def check_xref_shift(left, right, end, displacement):
    """For /W [1 3 2], only direct offsets beyond the content may move."""
    need(len(left) == len(right) and len(left) % 6 == 0, "xref size changed")
    expected = bytearray(left)
    for start in range(0, len(left), 6):
        if left[start] == 1:
            offset = int.from_bytes(left[start + 1 : start + 4], "big")
            if offset >= end:
                new = offset + displacement
                need(0 <= new < 1 << 24, "xref offset overflow")
                expected[start + 1 : start + 4] = new.to_bytes(3, "big")
    need(expected == right, "unexpected xref change")


def check_pdf_envelope(paths, report):
    """Compare every byte outside the reported streams and their length/offset digits.

    The pinned plotter uses a direct /Length. Differences in comments, an
    unrelated dictionary or trailing bytes must stay unexplained even when
    both files have the same length and raster. Never rewrite either file.
    """
    import pymupdf as fitz

    def parts(path):
        raw = path.read_bytes()
        spans = []
        content = None
        index = None
        with fitz.open(path) as doc:
            for item in report["objects"]:
                number = item["xref"]
                data = doc.xref_stream_raw(number)
                marker = rb"(?m)^" + str(number).encode() + rb" 0 obj\r?\n"
                hits = list(re.finditer(marker, raw))
                need(len(hits) == 1 and data, "ambiguous PDF stream")
                start = hits[0].end()
                stream = re.search(rb"(?m)^stream\r?\n", raw[start:])
                need(stream, "missing PDF stream")
                pos = start + stream.end()
                need(raw.startswith(data, pos), "PDF stream offset mismatch")
                lengths = list(re.finditer(rb"/Length\s+([0-9]+)\b", raw[start:pos]))
                need(
                    len(lengths) == 1 and lengths[0][1] == str(len(data)).encode(),
                    "unsupported PDF stream length",
                )
                spans.extend(
                    [
                        (start + lengths[0].start(1), start + lengths[0].end(1)),
                        (pos, pos + len(data)),
                    ]
                )
                if "tm" in item:
                    content = pos + len(data)
                elif item.get("xref_table"):
                    need(index is None, "multiple xref streams")
                    index = (hits[0].start(), doc.xref_stream(number))
                else:
                    raise ValueError("unsupported PDF object")
        trailer = re.search(rb"startxref\s+([0-9]+)\s+%%EOF\s*\Z", raw)
        need(trailer, "missing PDF trailer")
        offset = int(trailer[1])
        need(content is not None and offset > content, "bad PDF cross-reference offset")
        if index is not None:
            need(offset == index[0], "invalid xref stream position")
        else:
            need(
                raw.startswith(b"xref", offset) or re.match(rb"\d+ 0 obj\b", raw[offset:]),
                "bad PDF cross-reference offset",
            )
        need(str(offset).encode() == trailer[1], "unexpected xref spelling")
        spans.append(trailer.span(1))
        last = 0
        parts = []
        for begin, end in sorted(spans):
            need(last <= begin < end, "overlapping PDF regions")
            parts.append(raw[last:begin])
            last = end
        return [*parts, raw[last:]], content, offset, index

    left, right = map(parts, paths)
    need(left[0] == right[0], "unexplained PDF envelope bytes")
    shift = right[1] - left[1]
    need(right[2] - left[2] == shift, "xref start displacement")
    if left[3] is not None:
        check_xref_shift(left[3][1], right[3][1], left[1], shift)


def _pdf(paths, turned, report=None, gray=None):
    report = prior.pdf_delta(paths) if report is None else report
    report["gray"] = _gray(paths) if gray is None else gray
    need(report["changed"] == report["gray"]["changed"] == 0, "visible PDF difference")
    _matrix_check(paths, report, turned)
    check_pdf_envelope(paths, report)
    changes = [x["compressed"][1] - x["compressed"][0] for x in report["objects"]]
    need(
        sum(changes) == paths[1].stat().st_size - paths[0].stat().st_size, "unexplained PDF length"
    )
    return report


def _graphic_count(a, b):
    if a == b:
        return 0
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        return sum(_graphic_count(x, y) for x, y in zip(a, b))
    need(
        type(a) in (float, int) and type(b) in (float, int) and 0 < abs(a - b) <= 2**-52,
        "unexpected decoded geometry",
    )
    return 1


def compare(evidence, group, n, stem, source):
    trials = [evidence.trials[group, n, f] for f in FORMATS]
    bundles = [t.paths(stem) for t in trials]
    evidence.verify_tools()
    files = {}
    for suffix in SUFFIXES:
        raw = [b[suffix].read_bytes() for b in bundles]
        offset = first_byte(*raw)
        need(
            (offset is not None) == (stem in evidence.reports[group]["by_type"][suffix]),
            "physical file and receipt disagree",
        )
        files[suffix] = {"first": offset, "sizes": list(map(len, raw))}
    states = [read_back(t, stem, b) for t, b in zip(trials, bundles)]
    need(
        states[0]["uda"] == states[1]["uda"] and states[0]["bound"] == states[1]["bound"],
        "property or XML binding drift",
    )
    paths = [b[".pid"] for b in bundles]
    pid = probe(*paths)
    need(prior.graphic_changes(states, pid), "probe versus record mismatch")
    validate_pid(pid)
    matches, turned, unlinked, ordered = _match_sources(stem, source, paths, pid)
    geo = _graphic_count(*[s["geometry"] for s in states])
    coverage = check_coverage(
        *[b["_Coverage.json"].read_bytes() for b in bundles], files[".pidplot.pdf"]["sizes"]
    )
    need(coverage == files["_Coverage.json"]["first"], "Coverage changed during audit")
    pdf = None
    if files[".pidplot.pdf"]["first"] is not None:
        pdf = _pdf([b[".pidplot.pdf"] for b in bundles], turned)
    else:
        need(not turned, "expected changed text matrix")
    if group == "A" and stem != CONTROL:
        previous = {s: (count, peak) for s, count, peak in evidence.cross["pid"]}
        highest = max(f["abs"] for row in pid["streams"][0]["records"] for f in row["fields"])
        need(previous[stem] == (geo, highest), "independent PID metrics disagree")
        claims = {s: fields for s, fields in evidence.cross["report"]}
        if coverage is not None:
            expected = [[".pid_verification.b_level_pdf_bytes", *files[".pidplot.pdf"]["sizes"]]]
            need(claims[stem] == expected, "original Coverage cross check disagrees")
    need([t.paths(stem) for t in trials] == bundles, "sample changed during audit")
    return {
        "files": files,
        "pid": pid,
        "pdf": pdf,
        "bindings": states[0]["links"],
        "decoded": geo,
        "matches": matches,
        "unlinked_controls": unlinked,
        "ordered_arcs": ordered,
        "raw_equal": all(r["first"] is None for r in files.values()),
    }


def public_row(result):
    """Allow-list identifiers and numeric deltas. Never copy private strings or absolute poses."""
    row = {
        "first": {k: v["first"] for k, v in result["files"].items()},
        "bindings": result["bindings"],
        "raw_equal": result["raw_equal"],
        "decoded_changes": result["decoded"],
    }
    if result["pid"]["streams"]:
        stream = result["pid"]["streams"][0]
        records_ = stream["records"]
        fields = [f for r in records_ for f in r["fields"]]
        row["pid"] = {
            "first_sheet6": stream["first"],
            "first_record": records_[0]["offset"],
            "field": fields[0]["name"],
            "delta": fields[0]["right"] - fields[0]["left"],
            "peak": max(f["abs"] for f in fields),
            "changed_bytes": stream["bytes"],
            "fields": len(fields),
            "records": len(records_),
        }
    if result["pdf"]:
        pdf = result["pdf"]
        (content,) = [o for o in pdf["objects"] if "tm" in o]
        row["pdf"] = {
            "bytes": result["files"][".pidplot.pdf"]["sizes"],
            "decoded_first": content["decoded_first"],
            "tm_lines": [v["line"] for v in content["tm"]],
            "compressed_delta": [o["compressed"][1] - o["compressed"][0] for o in pdf["objects"]],
            "gray": pdf["gray"],
            "rgb": {"px": pdf["px"], "changed": pdf["changed"]},
        }
    return row


def audit(evidence):
    """Reproduce only the frozen historical index and its original assertions."""
    public = {
        "candidate": REVISION,
        "status": "OPEN",
        "approved": False,
        "receipts_per_round": evidence.reports,
        "sheets": {},
        "rounds": 2,
    }
    private = {}
    totals = Counter()
    for stem in evidence.selected:
        source = inspect_sources(evidence, stem)
        prior_stem = evidence.frames[stem][0]
        rows, detail = {}, {}
        baseline = None
        for g in GROUPS:
            trials = [compare(evidence, g, n, stem, source) for n in ROUNDS]
            need(trials[0] == trials[1], "analysis unstable between rounds")
            result = trials[0]
            signature = [
                [(f["name"], f["bits"]) for f in r["fields"]]
                for s in result["pid"]["streams"]
                for r in s["records"]
            ]
            if baseline is None:
                baseline = signature
            need(baseline == signature, "different field-level evidence across groups")
            detail[g] = result
            rows[g] = public_row(result)
        if stem != CONTROL:
            totals.update(source.counts)
            totals["bindings"] += rows["A"]["bindings"]
            totals["decoded"] += rows["A"]["decoded_changes"]
            for key in ("fields", "records", "changed_bytes"):
                totals[key] += rows["A"]["pid"][key]
        private[stem] = {"source_angles": source.angle_rows, "trials": detail}
        public["sheets"][stem] = {
            "previous": prior_stem,
            "source_counts": dict(source.counts),
            "unlinked_control_ranks": detail["A"]["unlinked_controls"],
            "ordered_arcs": detail["A"]["ordered_arcs"],
            "groups": rows,
        }
    need(
        (
            totals["records"],
            totals["fields"],
            totals["changed_bytes"],
            totals["decoded"],
            totals["bindings"],
        )
        == (32, 49, 50, 56, 2301),
        "changed frozen profile",
    )
    public["affected_totals_per_pair"] = dict(totals)
    public["sample_files"] = len(evidence.selected) * len(evidence.trials) * len(SUFFIXES)
    need(
        (
            totals["gap"],
            totals["recovered"],
            totals["exact"],
            totals["changed_arcs"],
            totals["vertices"],
            totals["changed_y"],
            totals["directions"],
        )
        == (66, 7, 627, 14, 235, 31, 18),
        "unexplained source counts",
    )
    public["controls"] = stage_controls()
    public["counts_basis"] = "Only the nine affected sheets, counted once per DWG/DXF pair"
    public["per_trial"] = {
        "sheets": len(evidence.stems),
        "files": len(evidence.stems) * len(SUFFIXES),
        "bindings": sum(evidence.trials["A", 1, "dwg"].bindings.values()),
    }
    evidence.verify_tools()
    return public, private


def pid_observations(delta):
    """Safe structural facts even when the precise cause is still open."""
    sheets = [s for s in delta["streams"] if s["path"] == ["Sheet6"]]
    out = {"unmapped": delta["unmapped"], "other_streams": len(delta["streams"]) - len(sheets)}
    if sheets:
        stream = sheets[0]
        rows = stream.get("records", [])
        out.update(
            first_sheet6=stream.get("first"),
            changed_bytes=stream.get("bytes"),
            unknown_bytes=stream.get("unknown_bytes"),
            records=len(rows),
        )
        if rows:
            out["first_record"] = rows[0]["offset"]
            fields = rows[0].get("fields", [])
            if fields and not rows[0].get("unknown_bytes"):
                out["field"] = fields[0]["name"]
                out["peak"] = max(f["abs"] for r in rows for f in r.get("fields", []))
    return out


def classify(left, right, files):
    """Do not let an identical length or an unchanged report mask a PDF change."""
    a, b = files[".pidplot.pdf"]["sizes"]
    return {
        "first": {key: row["first"] for key, row in files.items()},
        "raw_equal": all(row["first"] is None for row in files.values()),
        "pdf_bytes": [a, b],
        "equal_size_pdf_change": a == b and files[".pidplot.pdf"]["first"] is not None,
        "bindings": [left, right],
    }


def rotation_trace(angles, matches, turned):
    """Expose counts and record indices only. A collision is evidence of loss."""
    collisions = 0
    for row in angles:
        rad, deg, decoded = (float.fromhex(row[k]) for k in ("rad", "degrees", "read"))
        need(decoded != rad and decoded == math.radians(deg), "invalid angle trace")
        collisions += degree_collision(rad, deg)

    def records_for(kind):
        return [
            m["record"]
            for m in matches
            if m["method"] == "text_pose" and m["angle"]["kind"] == kind
        ]

    return {
        "source_gaps": len(angles),
        "degree_collisions": collisions,
        "text_records": records_for("TEXT"),
        "insert_records": records_for("INSERT"),
        "predicted_tm_records": [r[0] for r in turned],
    }


def _explain_pair(evidence, stem, states, bundles, files, row, detail):
    """Keep the byte verdict even if a source or rendering explanation fails."""
    row["unresolved"] = []
    if not row["same_bindings"]:
        row["unresolved"].append("binding")
    if not row["same_business_edges"]:
        row["unresolved"].append("business_edges")
    if any(files[k]["first"] is not None for k in ("_Data.xml", "_Meta.xml")):
        row["unresolved"].append("xml")
    try:
        check_coverage(
            *(paths["_Coverage.json"].read_bytes() for paths in bundles), row["pdf_bytes"]
        )
    except (ValueError, pair.AuditError):
        row["unresolved"].append("coverage")
    pid_paths = [paths[".pid"] for paths in bundles]
    turned = None
    stage = "pid"
    try:
        delta = probe(*pid_paths)
        detail["pid"] = delta
        if delta["first"] is not None:
            row["pid_observed"] = pid_observations(delta)
        need(prior.graphic_changes(states, delta), "PID records disagree")
        validate_pid(delta)
        if delta["streams"]:
            text = [r for r in delta["streams"][0]["records"] if r["type"] & 0x3FFF == 0x4D]
            if text:
                sheets = [_sheet(path) for path in pid_paths]
                for record in text:
                    key = ["Sheet6", record["oid"], "TEXT"]
                    graphics = [g for state in states for g in state["geometry"] if g[:3] == key]
                    check_text_probe(graphics, sheets, record)
        decoded = _graphic_count(*(s["geometry"] for s in states))
        raw = {
            "files": files,
            "bindings": states[0]["links"],
            "decoded": decoded,
            "raw_equal": False,
            "pid": delta,
            "pdf": None,
        }
        summary = public_row(raw)
        row["decoded_changes"] = decoded
        if "pid" in summary:
            row["pid"] = summary["pid"]
            row.pop("pid_observed")
            stage = "source"
            source = inspect_sources(evidence, stem)
            detail["source_angles"] = source.angle_rows
            matches, turned, unlinked, ordered = _match_sources(
                stem, source, pid_paths, delta, historical=False
            )
            row["unlinked_control_ranks"] = unlinked
            row["ordered_arcs"] = ordered
            row["source_counts"] = dict(source.counts)
            row["rotation"] = rotation_trace(source.angle_rows, matches, turned)
            if unlinked or ordered:
                row["unresolved"].append("source_ownership")
            raw.update(matches=matches, source_angles=source.angle_rows)
        else:
            turned = []
        detail.update(raw)
    except (ValueError, KeyError, IndexError, struct.error):
        # A new CAD layout can lack a supported angle or block field.
        # The raw difference remains a failure with an explicit unresolved stage.
        row["unresolved"].append(stage)
    if files[".pidplot.pdf"]["first"] is not None:
        pdf_paths = [paths[".pidplot.pdf"] for paths in bundles]
        try:
            row["gray"] = _gray(pdf_paths)
            report = prior.pdf_delta(pdf_paths)
            row["rgb"] = {"px": report["px"], "changed": report["changed"]}
            need(turned is not None, "missing source explanation")
            detail["pdf"] = _pdf(pdf_paths, turned, report, row["gray"])
            row["pdf"] = public_row(detail)["pdf"]
        except ValueError:
            row["unresolved"].append("pdf")
    elif turned:
        row["unresolved"].append("missing_matrix")


def compare_candidate(evidence):
    """Keep both rounds and all five raw verdicts, including unresolved changes."""
    from pid_candidate import check_plot

    result = {
        "candidate": evidence.revision,
        "scope": evidence.scope,
        "mode": evidence.mode,
        "approved": False,
        "status": "OPEN",
        "input_sheets": len(evidence.stems),
        "trials": {},
        "repeat": {},
        "rounds": {},
    }
    detail = {}
    for (n, fmt), trial in evidence.trials.items():
        result["trials"][f"{n}-{fmt}"] = {
            "files": len(trial.files),
            "complete": len(trial.sheets),
            "bindings": sum(trial.bindings.values()),
            "rejected": evidence.failed[n, fmt],
            "rejection_checks": evidence.rejection_checks[n, fmt],
            "frame_title_differences": sorted(
                stem
                for stem, sheet in trial.sheets.items()
                if sheet["title_block"].get("drawing_title") != evidence.frames[stem][1]["title"]
            ),
        }
    for fmt in FORMATS:
        first, second = (evidence.trials[n, fmt] for n in ROUNDS)
        common = sorted(first.files.keys() & second.files.keys())
        offsets = {}
        for stem in sorted(first.sheets.keys() & second.sheets.keys()):
            pairs = compare_files(first.paths(stem), second.paths(stem))
            for suffix, entry in pairs.items():
                name = stem + suffix
                need(
                    (entry["first"] is None) == (first.files[name] == second.files[name]),
                    "repeat receipt mismatch",
                )
                if entry["first"] is not None:
                    offsets[name] = entry["first"]
        checks_a, checks_b = (evidence.rejection_checks[n, fmt] for n in ROUNDS)
        result["repeat"][fmt] = {
            "rejection_checks_changed": sorted(
                stem
                for stem in checks_a.keys() & checks_b.keys()
                if checks_a[stem] != checks_b[stem]
            ),
            "compared": len(common),
            "first": offsets,
            "changed": sorted(offsets),
            "unpaired": sorted(first.sheets.keys() ^ second.sheets.keys()),
        }

    affected = set()
    for n in ROUNDS:
        trials = [evidence.trials[n, fmt] for fmt in FORMATS]
        left, right = trials
        both = sorted(left.sheets.keys() & right.sheets.keys())
        counted = {suffix: [] for suffix in SUFFIXES}
        rows = {}
        result["rounds"][str(n)] = {
            "paired": len(both),
            "unpaired": sorted(left.sheets.keys() ^ right.sheets.keys()),
            "both_rejected": sorted(set(evidence.stems) - left.sheets.keys() - right.sheets.keys()),
            "by_type": counted,
            "sheets": rows,
        }
        for stem in evidence.stems:
            bundles = [trial.paths(stem) if stem in trial.sheets else None for trial in trials]
            states = []
            for trial, paths in zip(trials, bundles, strict=True):
                if paths is None:
                    continue
                evidence.verify_tools()
                states.append(read_back(trial, stem, paths, evidence.plant))
                plot = paths[".pidplot.pdf"].read_bytes()
                check_plot(plot)
                coverage = paths["_Coverage.json"].read_bytes()
                check_coverage(coverage, coverage, [len(plot), len(plot)])
            if stem not in both:
                continue
            files = compare_files(*bundles)
            row = classify(states[0]["links"], states[1]["links"], files)
            rows[stem] = row
            for suffix, value in files.items():
                need(
                    (value["first"] is None)
                    == (left.files[stem + suffix] == right.files[stem + suffix]),
                    "raw receipt mismatch",
                )
                if value["first"] is not None:
                    counted[suffix].append(stem)
                    affected.add(stem)
            row["same_bindings"] = (
                states[0]["uda"] == states[1]["uda"]
                and states[0]["bound"] == states[1]["bound"]
                and states[0]["representation_links"] == states[1]["representation_links"]
            )
            edges = [s["business_edges"] for s in states]
            row["business_edges"] = [len(e) for e in edges]
            row["same_business_edges"] = edges[0] == edges[1]
            if row["raw_equal"]:
                need(
                    row["same_bindings"]
                    and row["same_business_edges"]
                    and states[0]["geometry"] == states[1]["geometry"],
                    "inconsistent independent probe",
                )
                continue
            local = detail.setdefault(str(n), {}).setdefault(stem, {})
            _explain_pair(evidence, stem, states, bundles, files, row, local)
        current = result["rounds"][str(n)]
        current["affected"] = sorted(set().union(*counted.values()))
        current["identical_files"] = len(both) * len(SUFFIXES) - sum(map(len, counted.values()))
        current["identical_sheets"] = len(both) - len(current["affected"])
        current["xml_equal"] = len(both) * 2 - sum(
            len(counted[k]) for k in ("_Data.xml", "_Meta.xml")
        )
    result["affected"] = sorted(affected)
    result["unresolved"] = sorted(
        {
            stem
            for group in result["rounds"].values()
            for stem, row in group["sheets"].items()
            if row.get("unresolved")
        }
    )
    rejected = any(evidence.failed.values())
    unstable = any(row["changed"] or row["unpaired"] for row in result["repeat"].values())
    result["verdict"] = (
        "INCOMPLETE"
        if rejected
        else "UNSTABLE"
        if unstable
        else "DIFFERENT"
        if affected
        else "IDENTICAL"
    )
    return result, detail


def audit_candidate(inventory, digest, candidate):
    evidence = Candidate(inventory, digest, candidate)
    report, detail = compare_candidate(evidence)
    again = Candidate(inventory, digest, candidate)
    need(
        evidence.trials == again.trials
        and evidence.frames == again.frames
        and evidence.failed == again.failed
        and evidence.rejection_checks == again.rejection_checks,
        "evidence changed during audit",
    )
    return report, detail


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--candidate",
        help="Full commit for a pinned pid252-candidate-v1 inventory. "
        "See cross_format_candidate.py for the freeze and driver contract",
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--controls", action="store_true", help="only run synthetic controls")
    mode.add_argument(
        "--inventory", type=Path, help="protected, independently pinned local inventory"
    )
    parser.add_argument("--digest", help="trusted SHA-256 of the inventory")
    parser.add_argument("--detail", type=Path, help="new private JSON file outside the checkout")
    args = parser.parse_args(argv)
    if args.controls:
        if args.digest or args.detail or args.candidate is not None:
            parser.error("controls require no private files")
        print(pair.compact(stage_controls()))
        return 0
    if not args.digest:
        parser.error("provide the independent inventory digest")
    try:
        inventory = args.inventory.absolute()
        need(
            not inventory.resolve().is_relative_to(ROOT)
            and not any((parent / ".git").exists() for parent in inventory.parents),
            "private inventory inside checkout",
        )
        if args.detail:
            dest = args.detail.absolute()
            checked(dest.parent, True)
            need(
                dest.parent == inventory.parent
                and not dest.exists()
                and not dest.is_symlink()
                and dest.suffix.lower() == ".json"
                and ":" not in dest.name,
                "invalid private output",
            )
        manifest = prior.read(verify_file(inventory, args.digest))
        if args.candidate is not None:
            need(manifest["candidate"] == args.candidate, "candidate mismatch")
        if "schema" in manifest:
            need(args.candidate is not None, "explicit candidate required")
            report, private = audit_candidate(inventory, args.digest, args.candidate)
            status = 0 if report["verdict"] == "IDENTICAL" else 1
        else:
            evidence = Evidence(inventory, args.digest)
            report, private = audit(evidence)
            second = Evidence(inventory, args.digest)
            need(
                second.trials == evidence.trials and second.frames == evidence.frames,
                "input set changed while verifying",
            )
            status = 1
        if args.detail:
            prior.save(dest, {"index": report, "sheets": private})
        print(json.dumps(report, sort_keys=True, allow_nan=False, ensure_ascii=True, indent=2))
        return status
    except Exception as err:  # noqa: BLE001 - never expose source text through a decoder traceback
        # Decoder exceptions can contain client paths, XML IDs and rendered text.
        print("Invalid or incomplete evidence (" + type(err).__name__ + ")", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
