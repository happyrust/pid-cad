"""C-281: replay the sealed R27 conflict set against the public #285 inventories.

Read only. A valid historical replay still exits 1 (hold). Malformed or absent
evidence exits 2. Neither the source inventory nor this report grants release.
"""

import argparse
import csv
import hashlib
import io
import json
import math
import os
import re
import stat
import unicodedata
import zipfile
import zlib
from collections import Counter
from pathlib import Path

REFERENCE = "f0a141d70b34ceb079ffcc6072ce6ec2656d3a0f"
C_TOOL = "8fce8696c9"
HISTORY = "097216f3ec"
BATCH = "C281-R27+M285-B12"
PUBLIC = Path(__file__).resolve().parent.parent / "issue-285"
# Only digests of repository files at REFERENCE, over LF bytes.
PUBLIC_HASH = {
    "sheet-counts.csv": "f9221facba26e99bd624a4399671daadea48d0a1787f8dafdd53fb0fb5e5ef43",
    "batch-b.csv": "0cf053d5fb59980345a002939ca94ce02638c88f0c9ec22aa20f3b1f70b64733",
}
PINS = {"C281-R9/map-1.json", "C281-R9/map-2.json", "C281-R27/verified-release.json"}
MAX_BYTES = 8 * 1024 * 1024


def need(condition, reason):
    if not condition:
        raise ValueError(reason)


def text(value):
    if (
        not isinstance(value, str)
        or not value.isprintable()
        or not value
        or value.strip() != value
    ):
        return False
    status = re.sub(r"[\s_-]+", "", unicodedata.normalize("NFKC", value).casefold())
    return status not in {
        "",
        "?",
        "{null}",
        "null",
        "unknown",
        "unverified",
        "未核实",
        "未核",
        "待核",
        "未确认",
        "未签收",
        "未恢复",
        "noreceipt",
        "notrun",
        "pending",
    }


def compare_ids(previous, history, current):
    """Independent equivalent of C's compare_documents, for one partition only."""
    need(previous and previous.keys() == current.keys(), "current population")
    need(all(text(v) for v in previous.values()), "predecessor key")
    need(
        len(set(previous.values())) == len(previous)
        and set(previous.values()) <= history.keys(),
        "predecessor inventory",
    )
    for batch in (history, current):
        need(all(text(k) and text(v) for k, v in batch.items()), "invalid identity")
        need(len(set(batch.values())) == len(batch), "duplicate identity")
    wrong = sorted(k for k in current if current[k] != history[previous[k]])
    known = set(history.values())
    return {
        "unchanged": len(current) - len(wrong),
        "reused": [k for k in wrong if current[k] in known],
        "unverified": wrong,
    }


def chains(previous):
    """Use actual predecessor edges. A terminal is historical, never a new sheet."""
    need(
        previous and all(text(k) and text(v) for k, v in previous.items()),
        "missing predecessor",
    )
    need(len(set(previous.values())) == len(previous), "multiple successors")
    changed = {k: v for k, v in previous.items() if k != v}
    seen = set()
    groups = []
    for k in sorted(changed.keys() - set(changed.values())):
        group = [k]
        while k in changed:
            need(k not in seen, "repeated predecessor")
            seen.add(k)
            k = changed[k]
            group.append(k)
        groups.append(group)
    need(seen == changed.keys(), "cycle")
    return groups


def same_instance(before, after):
    """Only a necessary condition to revisit an existing choice on the same source."""

    def handles(xs):
        return (
            isinstance(xs, list)
            and bool(xs)
            and all(type(h) is int and h > 0 for h in xs)
            and len(set(xs)) == len(xs)
        )

    for row in (before, after):
        if not isinstance(row, dict) or row.get("state") != "paired":
            return False
        if not all(
            text(row.get(k))
            for k in ("scope", "frame", "revision", "hash", "source_id")
        ):
            return False
        if not handles(row.get("members")) or not handles(row.get("labels")):
            return False
        if type(row.get("handle")) is not int or row["handle"] not in row["members"]:
            return False
        if set(row["members"]) & set(row["labels"]) or row.get("valve_hold"):
            return False
        if (
            not isinstance(row.get("raw"), list)
            or not row["raw"]
            or not all(map(text, row["raw"]))
        ):
            return False
    return before == after


def unique(pairs):
    result = {}
    for key, value in pairs:
        need(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def decode(raw):
    def invalid(_):
        raise ValueError("invalid number")

    def finite(x):
        n = float(x)
        need(math.isfinite(n), "nonfinite float")
        return n

    return json.loads(
        raw.decode("utf-8-sig"),
        object_pairs_hook=unique,
        parse_constant=invalid,
        parse_float=finite,
    )


def read(path, expected=None):
    """Read one bounded ordinary file. All relative input names are constants."""
    need(path.is_absolute() and ".." not in path.parts, "unsafe path")
    for component in (*path.parents, path):
        info = component.lstat()
        need(
            not stat.S_ISLNK(info.st_mode)
            and not getattr(info, "st_file_attributes", 0)
            & stat.FILE_ATTRIBUTE_REPARSE_POINT,
            "redirected input",
        )
    need(
        stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= MAX_BYTES,
        "invalid input file",
    )
    with path.open("rb") as f:
        need(os.path.samestat(info, os.fstat(f.fileno())), "input replaced")
        raw = f.read(MAX_BYTES + 1)
    need(
        len(raw) == info.st_size and os.path.samestat(info, path.lstat()),
        "input changed",
    )
    if expected is not None:
        need(hashlib.sha256(raw).hexdigest() == expected, "seal mismatch")
    return raw


def sealed(path, digest):
    need(
        isinstance(digest, str) and re.fullmatch("[0-9a-f]{64}", digest), "missing pin"
    )
    return read(path, digest)


def archive_table(raw, name, width, size):
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        need(len(z.namelist()) == len(set(z.namelist())), "duplicate archive entry")
        item = z.getinfo(name)
        need(
            item.file_size <= MAX_BYTES and item.compress_type in (0, 8),
            "invalid table",
        )
        with z.open(item) as stream:
            table = stream.read(MAX_BYTES + 1)
        need(len(table) == item.file_size, "truncated table")
    rows = list(csv.reader(io.StringIO(table.decode("utf-8-sig")), strict=True))
    need(len(rows) == size + 1 and all(len(r) == width for r in rows), "table shape")
    return rows[1:]


def index(rows, position=0):
    result = {}
    for row in rows:
        key = row[position]
        need(text(key) and key not in result, "duplicate or missing sheet")
        result[key] = row
    return result


def number(s):
    need(isinstance(s, str) and re.fullmatch("0|[1-9][0-9]{0,6}", s), "invalid count")
    return int(s)


def inventory():
    tables = []
    for name, expected in PUBLIC_HASH.items():
        raw = read(PUBLIC / name).replace(b"\r\n", b"\n")
        need(hashlib.sha256(raw).hexdigest() == expected, "unlocked public inventory")
        tables.append(
            index(
                csv.DictReader(io.StringIO(raw.decode("utf-8-sig")), strict=True),
                "sheet",
            )
        )
    first, second = tables
    need(len(second) == 92 and first.keys() == second.keys(), "mapping population")
    fields = (
        "duplicate_groups",
        "duplicate_hits",
        "bodies",
        "suggested",
        "held",
        "new_holds",
        "extended_bodies",
        "extra_strokes",
    )
    counts = {}
    for sheet, row in second.items():
        old = first[sheet]
        d = {k: number(row[k]) for k in fields}
        need(
            row["auto_confirmed"] == row["manual_corrections"] == "0"
            and row["engineering_truth"] == "unverified",
            "unsupported approval",
        )
        need(
            all(row[k] == old[k] for k in ("duplicate_groups", "duplicate_hits")),
            "duplicate drift",
        )
        need(
            d["held"] + d["suggested"] == d["bodies"]
            and d["held"] == number(old["held_bodies"]) + d["new_holds"]
            and d["suggested"] + d["new_holds"] == number(old["suggested"]),
            "review drift",
        )
        counts[sheet] = d
    return counts


def transition():
    """Frozen R9 population including legends. No mapping is inferred for other revisions."""
    slots = {"F01"} | {
        f"F0{p}-S{n:03}"
        for p, end in ((2, 23), (3, 11), (4, 61))
        for n in range(1, end + 1)
    }
    retired = {f"F02-S{n:03}" for n in (9, 10, 11, 12, 13, 17, 29, 30)}
    # Independent published #184 frame comparisons for this one frozen transition.
    # A name, numerical offset or deletion order alone is never a predecessor.
    past = (14, 15, 16, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 31)
    expected = {k: k for k in slots}
    for current, old in enumerate(past, start=9):
        expected[f"F02-S{current:03}"] = f"F02-S{old:03}"
    return expected, retired


LEGENDS = {"F02-S001", "F02-S004", "F03-S001", "F04-S001"}


def roster(first, second):
    need(
        json.dumps(first, sort_keys=True) == json.dumps(second, sort_keys=True)
        and first["signed_off"] is False
        and second["signed_off"] is False,
        "inconsistent source rounds",
    )
    rows = index(first["map"])
    expected, retired = transition()
    need(rows.keys() == expected.keys(), "source population")
    need(first["retired"] == sorted(retired), "retirement drift")
    previous = {}
    for k, prior in expected.items():
        r = rows[k]
        kind = "legend" if k in LEGENDS else "flow" if k == "F03-S002" else "process"
        # Cross-check an already sealed frame match. Never infer a new predecessor here.
        need(len(r) == 11 and r[1] == prior and r[2] == kind, "frame mismatch")
        stable = not k.startswith("F02-")
        need(r[3] is stable and r[4] is stable, "source version")
        if kind != "legend":
            previous[k] = r[1]
    return previous


def offline(report):
    need(
        report["approved"] is False and report["native"] == "NOT_RUN",
        "unexpected signoff",
    )


def document_conflicts(previous, rows):
    """R20 recorded two separate comparisons in each format and each round.

    Field 2 compares to the actual predecessor. Field 3 compares to the old
    occupant of the same slot. Both are observations from XML, not filenames.
    """
    census = index(rows)
    need(census.keys() == previous.keys(), "document population")
    conflicts = []
    for sheet, old in previous.items():
        row = census[sheet]
        need(
            len(row) == 14
            and row[1] == old
            and all(type(n) is int and n >= 0 for n in row[2:]),
            "document observation",
        )
        need(row[2] in (0, 1) and row[3] == 1, "unexpected same-slot result")
        if not row[2]:
            conflicts.append(sheet)
    need(
        sorted(conflicts) == sorted(k for k, v in previous.items() if k != v),
        "unexpected document conflict",
    )
    return sorted(conflicts)


def load_evidence(manifest, seal):
    lock = decode(sealed(manifest, seal))
    need(
        isinstance(lock, dict)
        and isinstance(lock.get("pins"), dict)
        and set(lock) == {"batch", "reference", "pins"}
        and lock["batch"] == BATCH
        and lock["reference"] == REFERENCE
        and lock["pins"].keys() == PINS,
        "scope mismatch",
    )
    root = manifest.parent.parent
    sources = {k: decode(sealed(root / k, lock["pins"][k])) for k in PINS}
    previous = roster(sources["C281-R9/map-1.json"], sources["C281-R9/map-2.json"])
    releases = {27: sources["C281-R27/verified-release.json"]}

    def part(n, name):
        return sealed(root / f"C281-R{n}" / name, releases[n]["pins"][name])

    prior = decode(part(27, "source-seals.json"))
    for n in (20, 24, 26):
        directory = f"C281-R{n}"
        releases[n] = decode(
            sealed(root / directory / "verified-release.json", prior[directory])
        )
    for n, report in releases.items():
        offline(report)
        need(
            report["candidate"] == ("173d0df052" if n == 20 else C_TOOL), "C candidate"
        )
        if n in (20, 27):
            need(report["integrated"] == HISTORY, "historical candidate")
    need(releases[26]["state"] == "OPEN", "unexpected release")
    moved = {k: v for k, v in previous.items() if k != v}
    expected = {
        "unchanged": len(previous) - len(moved),
        "renumbered": len(moved),
        "unverified": sorted(moved),
        "reused": sorted(moved),
    }
    for n in (1, 2):
        need(decode(part(24, f"continuity-{n}.log")) == expected, "continuity drift")
    r26 = part(26, "C281-status-review.zip")
    current = index(archive_table(r26, "07-current.csv", 17, 92))
    snapshots = []
    for i in range(4):
        baseline = decode(part(20, f"integration-{i}.json"))
        offline(baseline)
        need(
            baseline["continuity"] == expected
            and baseline["rows"].keys() == previous.keys(),
            "integration scope",
        )
        census = decode(part(20, f"document-census-{i}.json"))
        offline(census)
        need(
            census["continuity"] == expected
            and document_conflicts(previous, census["rows"]) == expected["reused"],
            "document census drift",
        )
        for sheet, record in baseline["rows"].items():
            need(record["previous"] == previous[sheet], "wrong R20 predecessor")
            for field, column in (
                ("models", 1),
                ("relations", 2),
                ("bindings", 3),
                ("symbols", 4),
                ("equipment", 10),
                ("empty_equipment", 11),
            ):
                need(
                    type(record["counts"][field]) is int
                    and record["counts"][field] == number(current[sheet][column]),
                    "R20/R26 counts",
                )
        snapshots.append(
            (
                decode(part(27, f"cohort-{i}.json")),
                decode(part(27, f"physical-{i}.json")),
            )
        )
    need(
        all(
            json.dumps(pair, sort_keys=True) == json.dumps(snapshots[0], sort_keys=True)
            for pair in snapshots
        ),
        "round or format drift",
    )
    r27 = part(27, "C281-R27-review.zip")
    continuity = index(archive_table(r26, "01-continuity.csv", 4, 15))
    need(continuity == {k: [k, v, "1", "1"] for k, v in moved.items()}, "R26 mismatch")
    identity = index(archive_table(r27, "01-identity.csv", 16, 15))
    links = archive_table(r27, "02-chains.csv", 4, 15)
    groups = chains(previous)
    need(
        len(groups) == 6
        and links
        == [
            [str(i), str(j), k, group[j + 1]]
            for i, group in enumerate(groups, 1)
            for j, k in enumerate(group[:-1])
        ],
        "R27 group mismatch",
    )
    details = check_history(previous, current, identity, *snapshots[0])
    return previous, current, details


def check_history(previous, current, identity, cohort, physical):
    """Compare two independent R27 projections with the sealed review tables.

    After the first four scope columns each cohort row has three published
    counts followed by two sets of nine deltas (predecessor, old same number).
    The physical rows follow the order of the R27 identity table.
    """
    offline(cohort)
    offline(physical)
    moved = {k: v for k, v in previous.items() if k != v}
    successor = {v: k for k, v in previous.items()}
    records = index(physical["records"])
    rows = index(cohort["rows"])
    need(
        current.keys() == previous.keys()
        and rows.keys() == moved.keys() == identity.keys() == records.keys(),
        "history population",
    )
    need(physical["chains"] == chains(previous), "physical groups")
    need(
        cohort["rejected"] == {x: len(moved) for x in ("wrong", "fresh", "missing")},
        "document controls",
    )
    details = {}
    for k, v in moved.items():
        p, q, ident = records[k], rows[k], identity[k]
        status = "retained" if k in successor else "retired"
        need(
            p[:4] == q[:4] == [k, v, status, successor.get(k, "")], "wrong prior owner"
        )
        need(
            len(p) == 16
            and len(q) == 25
            and all(type(n) is int and n >= 0 for n in p[4:] + q[4:]),
            "bad observations",
        )
        need(
            ident
            == [
                k,
                v,
                "已改号" if k in successor else "已移除",
                successor.get(k, "无"),
                *map(str, p[4:]),
            ],
            "archive mismatch",
        )
        need(
            q[4:7] == [number(current[k][j]) for j in (1, 3, 2)] and p[4] == q[5],
            "model counts",
        )
        need(
            p[7] == q[13] == q[14]
            and p[8] == p[9] == q[22] == q[23]
            and p[11] <= p[10] <= p[8] <= min(p[4], p[6])
            and p[7] <= min(p[4], p[5]),
            "graphic owner drift",
        )
        need(
            q[7] == q[15]
            and q[8:13] == [0] * 5
            and q[16] == q[24]
            and q[17:22] == [0] * 5,
            "model, representation or directed edge drift",
        )
        details[k] = {
            "models": q[4],
            "bindings": q[5],
            "business_relations": q[6],
            "wrong_oid": p[8],
            "prior_oid": p[7],
            "both_blank": p[11],
            "same_class": p[10],
            "prior_pipeline_occurrences": q[7],
            "common_rep": q[9],
            "common_edge": q[11],
        }
    total = Counter()
    for d in details.values():
        total.update(d)
    census = physical["census"]
    for name, start in (("prior", 7), ("wrong", 16)):
        need(
            cohort[name]
            == [sum(q[i] for q in rows.values()) for i in range(start, start + 9)],
            "model or relation totals",
        )
    need(
        cohort["scope"]
        == dict(Counter(p[2] for p in records.values()))
        == {"retained": 9, "retired": 6},
        "historical ownership",
    )
    need(
        cohort["masks"]
        == {
            "same_number": total["wrong_oid"],
            "other_owner": total["wrong_oid"],
            "same_type": total["same_class"],
            "blank_name_type": total["both_blank"],
            "same_name_type": 0,
        }
        and all(p[12] == 0 for p in records.values()),
        "mask counts",
    )
    need(
        total["wrong_oid"]
        == census["overlap"]
        == census["diff_owner"]
        == census["other_rep"]
        == physical["cross_rejected"]["wrong_document_owner"]
        == 1968
        and total["prior_oid"] == census["overlap_predecessor"] == 2354
        and total["both_blank"] == census["blank_name_type"] == 384
        and total["same_class"] == census["same_type"] == 916
        and total["prior_pipeline_occurrences"] == 177,
        "R27 census drift",
    )
    return details


def isolate(previous, current, details, counts):
    need(previous.keys() == current.keys() == counts.keys(), "incomplete inventory")
    expected, _ = transition()
    need(
        previous == {k: v for k, v in expected.items() if k not in LEGENDS},
        "unexpected predecessor",
    )
    groups = chains(previous)
    affected = {k: i for i, group in enumerate(groups, 1) for k in group[:-1]}
    need(
        affected.keys() == details.keys() and len(affected) == 15 and len(groups) == 6,
        "invalid scope",
    )
    rows = []
    matrix = Counter()
    category = {
        (False, False): "neither",
        (True, False): "identity_only",
        (False, True): "duplicate_only",
        (True, True): "both",
    }
    for k, d in sorted(counts.items()):
        risk = k in affected
        duplicate = d["duplicate_groups"] > 0
        regular = k != "F03-S002"
        need(
            current[k][-2:] == [str(int(risk)), str(int(regular and not duplicate))],
            "precheck drift",
        )
        if regular:
            matrix[category[risk, duplicate]] += 1
        if risk:
            reasons = ["document_conflict"]
            if duplicate:
                reasons.append("duplicate_tag")
            if d["extended_bodies"]:
                reasons.append("members_changed")
            if d["held"]:
                reasons.append("mapping_pending")
            rows.append(
                {
                    "sheet": k,
                    "group": affected[k],
                    "status": "HOLD",
                    "reasons": reasons,
                    "precheck_pass": not duplicate,
                    "historical": details[k],
                    "mapping": d,
                }
            )
    need(
        matrix == {"both": 5, "identity_only": 10, "duplicate_only": 27, "neither": 49},
        "population drift",
    )
    return {
        "batch": BATCH,
        "reference": REFERENCE,
        "historical_product": HISTORY,
        "c_tool": C_TOOL,
        "approved": False,
        "eligible_for_delivery": False,
        "scope": "R27_REPLAY_WITH_285_COUNTS",
        "precheck_pass_held": [r["sheet"] for r in rows if r["precheck_pass"]],
        "both_held": [r["sheet"] for r in rows if not r["precheck_pass"]],
        "status": "HOLD",
        "native": "NOT_RUN",
        "new_product": "NOT_RUN",
        "member_projection": "NOT_RUN",
        "synthetic_document_controls": controls(previous),
        "population": len(previous),
        "regular": sum(matrix.values()),
        "flow": 1,
        "legends_excluded": 4,
        "matrix": dict(matrix),
        "groups": len(groups),
        "historical_unchanged": len(previous) - len(rows),
        "held": rows,
    }


def controls(previous):
    """Recreate the three document controls for each moved sheet with synthetic IDs."""
    historic = {k: "H-" + k for k in previous.keys() | set(previous.values())}
    correct = {k: historic[old] for k, old in previous.items()}
    need(
        compare_ids(previous, historic, correct)["unchanged"] == len(previous),
        "positive failed",
    )
    changed = sorted(k for k, v in previous.items() if k != v)
    by_slot = {k: historic[k] for k in previous}
    found = compare_ids(previous, historic, by_slot)
    need(found["reused"] == found["unverified"] == changed, "slot alias not found")
    tests = Counter()
    for k in changed:
        for case, uid in (
            ("wrong", historic[k]),
            ("fresh", "UNASSIGNED-TEST-ONLY"),
            ("missing", None),
        ):
            trial = correct.copy()
            if uid is None:
                del trial[k]
            else:
                trial[k] = uid
            try:
                result = compare_ids(previous, historic, trial)
            except ValueError:
                # Some wrong IDs are already occupied by the legitimate successor.
                need(
                    uid is None or (case == "wrong" and uid in correct.values()),
                    "unexpected rejection",
                )
            else:
                need(
                    uid is not None
                    and result["unverified"] == [k]
                    and result["reused"] == ([k] if case == "wrong" else []),
                    "unsafe reassignment",
                )
            tests[case] += 1
    return dict(tests)


def review_projection(previous, data):
    """Optional, independently pinned document and requested-choice observations.

    One project, resource set, export route, format and round per file. Never
    promote even a matching choice within the unresolved historical cohort.
    """
    fields = {
        "reference",
        "format",
        "round",
        "scope",
        "resource",
        "entry",
        "history",
        "current",
        "choices",
    }
    need(isinstance(data, dict) and data.keys() == fields, "invalid projection")
    need(
        data["reference"] == REFERENCE
        and data["format"] in ("dwg", "dxf")
        and type(data["round"]) is int
        and data["round"] in (1, 2)
        and all(text(data[k]) for k in ("scope", "resource", "entry")),
        "projection partition",
    )
    need(
        isinstance(data["history"], dict)
        and isinstance(data["current"], dict)
        and data["history"].keys() == previous.keys() | set(previous.values()),
        "history scope",
    )
    findings = compare_ids(previous, data["history"], data["current"])
    frozen = {k for k, v in previous.items() if k != v}
    additional = set(findings["unverified"]) - frozen
    prior_frames = {previous[k] for k in frozen}
    choices = data["choices"]
    need(isinstance(choices, list) and choices, "no requested choices")
    changed = 0
    occupied = set()
    for choice in choices:
        need(
            isinstance(choice, dict) and choice.keys() == {"before", "after"},
            "choice observation",
        )
        before, after = choice["before"], choice["after"]
        need(
            isinstance(before, dict)
            and before.get("frame") in (frozen | prior_frames)
            and isinstance(after, dict)
            and after.get("frame") in previous
            and (before["frame"] in frozen or after["frame"] in frozen),
            "choice scope",
        )
        # An earlier choice cannot be accepted by copying its tag, group or slot.
        if before.get("scope") != data["scope"] or not same_instance(before, after):
            changed += 1
        if after["frame"] not in frozen:
            additional.add(after["frame"])
        for side, record in (("before", before), ("after", after)):
            for field in ("members", "labels"):
                handles = record.get(field, [])
                need(isinstance(handles, list), "member list required")
                for h in handles:
                    key = (side, record["frame"], h)
                    need(
                        type(h) is int and h > 0 and key not in occupied,
                        "reused source member or label",
                    )
                    occupied.add(key)
    findings.update(
        additional_holds=sorted(additional),
        format=data["format"],
        round=data["round"],
        blocked_choices=len(choices),
        changed_or_unverified=changed,
    )
    return findings


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--seal", required=True)
    parser.add_argument("--projection", type=Path)
    parser.add_argument("--projection-seal")
    args = parser.parse_args(argv)
    try:
        need(
            (args.projection is None) == (args.projection_seal is None),
            "missing projection seal",
        )
        evidence = load_evidence(args.manifest, args.seal)
        result = isolate(*evidence, inventory())
        if args.projection is not None:
            projection = decode(sealed(args.projection, args.projection_seal))
            result["projection"] = review_projection(evidence[0], projection)
            result["member_projection"] = "REQUESTED_CHOICES_ONLY"
    except (
        OSError,
        ValueError,
        AttributeError,
        TypeError,
        KeyError,
        IndexError,
        csv.Error,
        RuntimeError,
        zipfile.BadZipFile,
        EOFError,
        OverflowError,
        zlib.error,
    ):
        # A local path, UID or untrusted input must never be interpolated into the response.
        print('{"approved":false,"status":"INVALID_EVIDENCE"}')
        return 2
    print(json.dumps(result, sort_keys=True, separators=(",", ":")))
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
