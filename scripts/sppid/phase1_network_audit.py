"""Independent process-line checks for #264. All case files stay private.

The original sheet is authoritative. A backup binding admits a comparison only.
It cannot certify engineering intent or a revision. No converter input is written.
"""
import argparse
from collections import Counter, defaultdict
from fractions import Fraction
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import stat
import sys

SOURCE = Path(__file__).resolve().parents[2] / "docs/handoff/issue-193/pair193.py"
_spec = importlib.util.spec_from_file_location("audit_pair193", SOURCE)
pair = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(pair)
TAG = re.compile(r"(?:BV|GLV)[0-9]{4,}[A-Z]?")
NPS = {Fraction(sum(Fraction(p) for p in n.split())): dn for n, dn in pair.NOMINAL_DN.items()}


def nominal(raw):
    """Resolve designations exactly, including the decimal inches used in native XML."""
    text = (raw or "").strip().lower()
    found = pair.nominal_dn(text)
    if found:
        return found
    match = re.fullmatch(r'([0-9]+(?:\.[0-9]+|(?: [0-9]+)?/[0-9]+)?)\s*(?:in|"|″)', text)
    if not match:
        return None
    try:
        return NPS.get(sum(Fraction(x) for x in match[1].split()))
    except (ValueError, ZeroDivisionError):
        return None


def side(valve, port, pipe):
    sizes = list(map(nominal, (valve, port, pipe)))
    if None in sizes:
        return "unverified"
    if sizes[1] != sizes[2]:
        return "port_conflict"
    return "equivalent" if sizes[0] == sizes[1] else "valve_conflict"


def owner(candidates, leaders):
    """Resolve explicit source references only. Never rank by nearest text."""
    pool, targets = set(candidates), set(leaders)
    if targets:
        return next(iter(targets)) if len(targets) == 1 and targets <= pool else None
    return next(iter(pool)) if len(pool) == 1 else None


def meeting(first, second, tolerance=0.02):
    """Describe geometric contact in drawing units. A tee does not prove a fitting."""
    (a, b), (c, d) = first, second
    if tolerance < 0 or not all(math.isfinite(v) for p in (a, b, c, d) for v in p):
        raise ValueError("invalid geometry")

    def sub(p, q):
        return p[0] - q[0], p[1] - q[1]

    def cross(x, y):
        return x[0] * y[1] - x[1] * y[0]

    u, v, delta = sub(b, a), sub(d, c), sub(c, a)
    lu, lv = math.hypot(*u), math.hypot(*v)
    if min(lu, lv) <= tolerance:
        return "degenerate"
    det = cross(u, v)
    if abs(det) <= 1e-12 * lu * lv:
        if abs(cross(delta, u)) > tolerance * lu:
            return "apart"
        proj = sorted(sum(i * j for i, j in zip(sub(p, a), u)) / lu for p in (c, d))
        overlap = min(lu, proj[1]) - max(0, proj[0])
        if overlap < -tolerance:
            return "apart"
        return "overlap" if overlap > tolerance else "end"
    x, y = cross(delta, v) / det, cross(delta, u) / det
    margins = [min(x, 1 - x) * lu, min(y, 1 - y) * lv]
    if min(margins) < -tolerance:
        return "apart"
    return ("crossing", "tee", "end")[sum(z <= tolerance for z in margins)]


def bound(probe, link):
    oid, uid, rep = link
    rows = [r for r in probe["attrs"] if r[0] == oid or r[2] == rep]
    return bool(uid and rep and probe["symbols"].count(oid) == 1 and rows == [list(link)])


def same_object(a, b):
    return all(a.get(k) and a[k] == b.get(k) for k in ("source", "frame", "handle", "revision"))


def verdict(finding, identity, evidence):
    if finding not in ("pending", "wrong_revision", "legal_reducer", "wrong_connection",
                       "missing_connection", "excluded", "wrong_type", "wrong_size", "confirmed"):
        raise ValueError("unsupported decision")
    return finding if identity and evidence else "pending"


def checked(p):
    p = Path(p).absolute()
    for part in (p, *p.parents):
        if part.is_symlink() or (part.exists() and getattr(part.lstat(), "st_file_attributes", 0)
                                & stat.FILE_ATTRIBUTE_REPARSE_POINT):
            raise ValueError("linked evidence")
    return p


def inventory(folder):
    result = {}

    def visit(parent):
        for path in sorted(parent.iterdir()):
            checked(path)
            if path.is_dir():
                visit(path)
            elif path == folder / "manifest.json":
                continue
            elif path.is_file() and path.stat().st_nlink == 1:
                result[path.relative_to(folder).as_posix()] = pair.fingerprint(path)
            else:
                raise ValueError("invalid file or hard link")
    visit(checked(folder))
    if not result:
        raise ValueError("empty evidence")
    return result


def seal(folder):
    folder = checked(folder)
    if os.name == "nt" and folder.drive.upper() == "C:":
        raise ValueError("unsafe evidence drive")
    manifest = folder / "manifest.json"
    pair.dump(manifest, {"format": "pid264-v1", "files": inventory(folder)})
    return pair.fingerprint(manifest)


def verify(folder, trusted):
    folder = checked(folder)
    manifest = checked(folder / "manifest.json")
    if not manifest.is_file() or manifest.stat().st_nlink != 1 or pair.fingerprint(manifest) != trusted:
        raise ValueError("untrusted manifest")
    if pair.readjson(manifest.read_bytes()) != {"format": "pid264-v1", "files": inventory(folder)}:
        raise ValueError("changed, extra or missing evidence")


def check_sheets(complete, selected):
    """Bind the derived DWG/DXF set to the independent #250 process selection."""
    def index(manifest):
        out = {}
        for source in manifest["sources"]:
            for entry in source["sheets"]:
                name = entry["stem"]
                if name in out or not re.fullmatch(r"F[0-9]{2}(?:-S[0-9]{3})?", name):
                    raise ValueError("duplicate or unsafe frame")
                out[name] = (source["source_sha256"], entry)
        return out
    full, subset = index(complete), index(selected)
    if not full or set(full) != set(subset):
        raise ValueError("frame coverage differs")
    accepted = {}
    for name, (source, entry) in full.items():
        digest, other = subset[name]
        if not source or source != digest or entry["sheet"] != other["sheet"]:
            raise ValueError("source, frame or revision mismatch")
        if other["included"] != (entry["sheet"]["kind"] == "process"):
            raise ValueError("wrong process scope")
        if other["included"]:
            if not entry["sha256"] or other["sha256"] != entry["sha256"] or not entry["dxf_sha256"]:
                raise ValueError("wrong split input")
            accepted[name] = dict(entry, source_sha256=source)
    return accepted


def valve_rows(data):
    links = defaultdict(list)
    for link in data["links"].values():
        links[link[1]].append(link)
    for uid, kind in data["kinds"].items():
        if kind != "PIDPipingComponent":
            continue
        fields = data["records"][uid]["fields"]
        name = fields["IObject"].get("Name", "").strip().upper()
        if TAG.fullmatch(name):
            yield {"name": name, "uid": uid, "links": links[uid],
                   "model": fields.get("IPipingComponent", {}).get("PipModelCode", ""),
                   "dn": fields.get("IPipeCrossSectionItem", {}).get("NominalDiameter", "")}


def source_valves(drawing):
    for e in drawing.modelspace():
        if e.dxftype() not in ("TEXT", "MTEXT", "ATTRIB"):
            continue
        label = e.plain_text().strip().upper()
        if TAG.fullmatch(label):
            yield {"name": label, "handle": e.dxf.handle, "point": list(e.dxf.insert)[:2]}


def mismatches(a, b):
    flags = []
    if a["model"] and b["model"] and a["model"] != b["model"]:
        flags.append("type")
    left, right = nominal(a["dn"]), nominal(b["dn"])
    if left and right and left != right:
        flags.append("size")
    return flags


def endpoints(data, binary, label):
    topology = pair.topology(data)
    owners = [v for v in valve_rows(data) if v["name"] == label]
    if len(owners) != 1:
        return {"state": "ambiguous" if owners else "absent", "count": len(owners)}
    obj = owners[0]
    rows = [v for v in pair.valve_end_review(data, topology, binary) if v["owner_uid"] == obj["uid"]]
    if len(rows) != 1:
        return {"state": "excluded_model", "valve": obj}
    v = rows[0]
    by_segment = {x["uid"]: x for x in topology["segments"]["Piping"]}
    for binding in v["bindings"]:
        binding["size_check"] = side(v["diameter"], binding["diameter"], binding["segment_diameter"])
        binding["line"] = (pair.ident(pair.name_row(data, binding["pipeline"])) if binding["pipeline"] else None)
        binding["other_end"] = by_segment[binding["connector"]]["ends"].get(
            "2" if binding["pipe_end"] == "1" else "1")
    return {"state": "recorded", "valve": obj, "review": v,
            "branches": pair.branch_review(topology["segments"]["Piping"])}



def load_json(path):
    return pair.readjson(checked(path).read_text(encoding="utf-8-sig"))


def match_inventory(raw, platform, references):
    """Keep every ambiguous name out of the unique comparison denominator."""
    source, created, native = defaultdict(list), defaultdict(list), defaultdict(list)
    for item in raw:
        source[item["stem"], item["name"]].append(item)
    for item in platform:
        created[item["stem"], item["name"]].append(item)
    for item in references:
        native[item["name"]].append(item)
    counts = Counter(source_names=len(source), shared_names=len(source.keys() & created.keys()))
    cases = []
    for key in sorted(source):
        stem, name = key
        if len(source[key]) != 1 or len(created[key]) != 1:
            continue
        obj = created[key][0]
        if obj["model"] != ("Ball valve" if name.startswith("BV") else "Globe valve"):
            continue
        counts["unique_platform"] += 1
        if len(native[name]) != 1:
            continue
        counts["unique_reference"] += 1
        other = native[name][0]
        if not other["bound"]:
            counts["unbound_reference"] += 1
            continue
        counts["bound"] += 1
        if nominal(obj["dn"]) and nominal(other["dn"]):
            counts["sized"] += 1
        flags = mismatches(obj, other)
        counts.update(flags)
        if not flags:
            continue
        cases.append({"stem": stem, "raw": source[key][0], "platform": obj,
                      "reference": other, "differences": flags, "historical_id": None,
                      "priority": nominal(obj["dn"]) == 80 and nominal(other["dn"]) == 25})
    return dict(counts), cases


def shortlist(raw, platform, references, titles):
    """Two independent rankings, with and without title filtering, must agree.

    A name seen twice in one reference casts only one vote. Neither the number
    of disagreements nor their expected sequence enters the matching algorithm.
    """
    def normalize(s):
        return re.sub(r"[\W_]+", "", s).upper()

    src, made, by_name = defaultdict(list), defaultdict(list), defaultdict(list)
    for row in raw:
        src[row["stem"], row["name"]].append(row)
    for row in platform:
        made[row["stem"], row["name"]].append(row)
    for row in references:
        by_name[row["name"]].append(row)
    votes = defaultdict(Counter)
    compatible = defaultdict(set)
    for stem, label in src:
        title = normalize(titles[stem])
        votes[stem].update({r["reference_token"] for r in by_name[label]})
        compatible[stem].update(r["reference_token"] for r in by_name[label]
                                if title and title in normalize(r["document_name"]))

    def unique_best(scores):
        if not scores:
            return None
        best = max(scores.values())
        winners = [key for key in scores if scores[key] == best]
        return winners[0] if len(winners) == 1 else None

    scores = {}
    for stem, values in votes.items():
        with_title = unique_best({key: v for key, v in values.items() if key in compatible[stem]})
        overall = unique_best(values)
        scores[stem] = {"all": dict(values), "leading": overall, "title_leading": with_title,
                        "candidate": overall if overall == with_title else None}
    cases = []
    counts = Counter()
    for key in sorted(src):
        stem, name = key
        if len(src[key]) != 1 or len(made[key]) != 1:
            continue
        v = made[key][0]
        if v["model"] != ("Ball valve" if name.startswith("BV") else "Globe valve"):
            continue
        refs = [r for r in by_name[name] if r["reference_token"] == scores[stem]["candidate"]]
        if len(refs) != 1 or not refs[0]["bound"]:
            continue
        b = refs[0]
        counts["direct"] += 1
        if nominal(v["dn"]) and nominal(b["dn"]):
            counts["sized"] += 1
        flags = mismatches(v, b)
        counts.update(flags)
        if flags:
            cases.append({"stem": stem, "raw": src[key][0], "platform": v, "reference": b,
                          "differences": flags, "historical_id": None, "decision": "pending",
                          "priority": nominal(v["dn"]) == 80 and nominal(b["dn"]) == 25})
    return dict(counts), cases, scores


def native_rows(path, probe, backup, token):
    data = pair.data_xml(path, native=True)
    values = list(valve_rows(data))
    for row in values:
        links = row["links"]
        row.update(reference_token=token, backup_token=backup, document_name=data["header"]["DocName"],
                   bound=bool(probe and len(links) == 1 and bound(probe, links[0])),
                   document_check=("not_recorded" if not probe or not probe.get("doc_uid")
                                   else "same" if probe["doc_uid"] == data["header"]["DocUID"]
                                   else "different"))
        if row["document_check"] == "different":
            row["bound"] = False
    return values


def pinned_edit(sample, edit):
    """Require the target and both isolated source copies on an object receipt."""
    for fmt in ("dwg", "dxf"):
        if not re.fullmatch("[0-9a-f]{64}", sample[fmt]) or edit.get(fmt) != sample[fmt]:
            raise ValueError("wrong source on edit receipt")
    return check_target_edit(sample, edit)


def safe_token(s):
    if not isinstance(s, str) or not re.fullmatch(r"[A-Za-z][A-Za-z0-9_-]{0,63}", s):
        raise ValueError("unsafe evidence identifier")
    return s


def fresh(path):
    path = checked(path)
    if os.name == "nt" and path.drive.upper() not in ("D:", "E:"):
        raise ValueError("unsafe output path")
    path.mkdir(exist_ok=False)
    return path


def lock_samples(previous, samples, resources):
    """A resolved mismatch remains in the original regression cohort."""
    by_id = {row["token"]: row for row in samples}
    old = {row["token"]: row for row in previous["samples"]}
    if (resources != previous["resources"] or old != by_id or len(by_id) != 9 or "A00" not in old
            or len(samples) != 9 or len(previous["samples"]) != 9
            or sum(bool(v.get("priority")) for v in samples) != 1):
        raise ValueError("fixed sample identities, resources or first drawing changed")


def fixed_scope(previous, current, sources, generated, native):
    """Rebind the sealed object identities even when differences disappear.

    Current screening remains independent and can add findings. A tag match
    alone cannot replace the original source entity, frame or native binding.
    """
    for key in ("selection", "full", "rankings", "references", "excluded_invalid_xml"):
        if previous[key] != current[key]:
            raise ValueError("changed baseline " + key)
    def fingerprints(report):
        return {stem: (s["source"], s["dwg"], s["dxf"]) for stem, s in report["sources"].items()}
    if fingerprints(previous) != fingerprints(current):
        raise ValueError("changed source drawings")
    fixed, seen = [], set()
    for old in previous["cases"]:
        stem, raw, ref = old["stem"], old["raw"], old["reference"]
        key = (stem, raw["handle"])
        originals = [v for v in sources if v["stem"] == stem and v["name"] == raw["name"]]
        owners = [v for v in generated if v["stem"] == stem and v["name"] == raw["name"]]
        rows = [r for r in native if r["reference_token"] == ref["reference_token"]
                and r["name"] == raw["name"]]
        if (key in seen or originals != [raw] or not ref["bound"] or rows != [ref]
                or len(owners) != 1 or len(owners[0]["links"]) != 1
                or owners[0]["links"][0][1] != owners[0]["uid"]):
            raise ValueError("changed or ambiguous original, graphic or native identity")
        seen.add(key)
        fixed.append(dict(old, platform=owners[0], differences=mismatches(owners[0], ref)))
    if not fixed:
        raise ValueError("empty baseline")
    current["new_conflicts"] = [row for row in current["cases"]
                                if (row["stem"], row["raw"]["handle"]) not in seen]
    current["cases"] = fixed


def recover(args):
    import ezdxf

    sheets = check_sheets(load_json(args.full), load_json(args.selection))
    cfg = load_json(args.index)
    out = fresh(args.out)
    sources, generated, native = [], [], []
    files = {}
    for stem, sheet in sorted(sheets.items()):
        dxf = args.inputs / "derived" / (stem + ".dxf")
        dwg = args.inputs / "drawings" / (stem + ".dwg")
        for file, role in ((dxf, "dxf_sha256"), (dwg, "sha256")):
            if pair.fingerprint(checked(file)) != sheet[role]:
                raise ValueError("wrong sheet copy")
        xml = checked(args.exports / (stem + "_Data.xml"))
        files[stem] = {"data": pair.fingerprint(xml), "source": sheet["source_sha256"],
                       "dwg": sheet["sha256"], "dxf": sheet["dxf_sha256"]}
        d = pair.data_xml(xml)
        if d["header"]["DocName"] != stem:
            raise ValueError("wrong platform document")
        generated.extend(dict(v, stem=stem) for v in valve_rows(d))
        doc = ezdxf.readfile(dxf)
        for v in source_valves(doc):
            s = sheet["sheet"]
            h = int(v["handle"], 16)
            if h not in s["handles"]:
                raise ValueError("source tag outside frame handle set")
            sources.append(dict(v, stem=stem, frame=s["frame_handles"], source=sheet["source_sha256"],
                                revision=s["revision"], duplicate=s["duplicate"],
                                shared=h in s["shared"], crossing=h in s["crossing"],
                                overlapping=s["overlapping"]))
    references = {}
    skipped = []
    seen = set()
    for entry in cfg["refs"]:
        token = safe_token(entry["token"])
        if token in seen:
            raise ValueError("repeated reference token")
        seen.add(token)
        if not entry["valid"]:
            skipped.append(token)
            continue
        xml = checked(args.inputs / "hand" / (token + "_Data.xml"))
        backup = entry["backup"]
        probe = None
        references[token] = {"xml": pair.fingerprint(xml)}
        if entry.get("sha256") and entry["sha256"] != references[token]["xml"]:
            raise ValueError("changed reference XML")
        if backup:
            safe_token(backup)
            pid = checked(args.inputs / "backup" / (backup + ".pid"))
            digest = pair.fingerprint(pid)
            if cfg["byhash"].get(digest, [None])[0] != backup:
                raise ValueError("wrong backup")
            probe = pair.readjson(pair.run_tool([args.probe, pid], os.environ.copy()))
            references[token]["backup"] = digest
            references[token]["probe"] = hashlib.sha256(pair.compact(probe).encode()).hexdigest()
            pair.dump(out / (token + ".json"), probe)
        native.extend(native_rows(xml, probe, backup, token))
    counts, cases = match_inventory(sources, generated, native)
    if not sources or not generated or not native or not counts.get("bound"):
        raise ValueError("empty or unbound comparison")
    totals, conflicts, rankings = shortlist(sources, generated, native,
                                              {k: v["sheet"]["title"] for k, v in sheets.items()})
    report = {"counts": counts, "global_only": cases, "scope_counts": totals,
              "rankings": rankings, "cases": conflicts, "sources": files, "references": references,
              "excluded_invalid_xml": skipped, "probe_sha256": pair.fingerprint(args.probe),
              "full": pair.fingerprint(args.full), "selection": pair.fingerprint(args.selection),
              "engineering_approved": False}
    if getattr(args, "baseline_scope", None):
        fixed_scope(args.baseline_scope, report, sources, generated, native)
    pair.dump(out / "cases.json", report)
    print(json.dumps([counts, totals], sort_keys=True), "seal", seal(out))


def measure(bundle, probe, label, stem, summary=None):
    """Independently read back one direct or cold-open export; no invented CLI receipt."""
    import fitz

    safe_token(stem)
    hashes = {}
    for ext in (".pid", ".pidplot.pdf", "_Data.xml", "_Meta.xml", "_Coverage.json"):
        p = checked(bundle / (stem + ext))
        if not p.is_file() or p.stat().st_nlink != 1:
            raise ValueError("missing or linked output")
        hashes[ext] = pair.fingerprint(p)
    data = pair.data_xml(bundle / (stem + "_Data.xml"))
    hdr = data["header"]
    pair.check_meta(bundle / (stem + "_Meta.xml"), data, stem)
    cover = load_json(bundle / (stem + "_Coverage.json"))
    if (hdr["DocName"] != stem or cover["doc_uid"] != hdr["DocUID"]
            or cover["drawing_name"] != stem or cover["plant"] != hdr["Plant"]):
        raise ValueError("mismatched bundle")
    plot = bundle / (stem + ".pidplot.pdf")
    with fitz.open(plot) as pdf:
        if not len(pdf) or not pdf[0].get_contents():
            raise ValueError("empty PDF")
        pixel = hashlib.sha256(pdf[0].get_pixmap().samples).hexdigest()
    if summary is not None:
        pair.verify_counts(data, cover, load_json(summary), plot)
    binary = pair.binary_probe(bundle / (stem + ".pid"), data, probe, os.environ.copy())
    if binary["extra_model_links"]:
        raise ValueError("unaccounted model links")
    evidence = endpoints(data, binary, label)
    if evidence["state"] == "recorded":
        v = evidence["review"]
        uids = {v["owner_uid"]} | {x["connector"] for x in v["bindings"]}
        oids = {oid for oid, uid, _ in data["links"].values() if uid in uids}
        evidence["geometry"] = [g for g in binary["geometry"] if g[1] in oids]
    for ext, digest in hashes.items():
        if pair.fingerprint(bundle / (stem + ext)) != digest:
            raise ValueError("changed while checking")
    return {"target": evidence, "hashes": hashes, "render": pixel, "binding_count": binary["links"]}


def relation_signature(item):
    target = item["target"]
    if target["state"] != "recorded":
        return {"state": target["state"]}
    v = target["review"]
    ports = [{"pipe": b["segment_diameter"], "port": b["diameter"],
              "line": b["line"], "size": b["size_check"],
              "opposite": (b.get("other_end") or {}).get("owner_class") or
                          (b.get("other_end") or {}).get("class")} for b in v["bindings"]]
    return {"state": target["state"], "model": v["model"], "dn": v["diameter"],
            "issues": sorted(v["issues"]), "ports": sorted(ports, key=pair.compact)}


def compare_trials(trials):
    required = {(n, f, mode) for n in (1, 2) for f in ("dwg", "dxf")
                for mode in ("direct", "edited")}
    keys = [(t["round"], t["format"], t["mode"]) for t in trials]
    if set(keys) != required or len(keys) != len(required):
        raise ValueError("incomplete or repeated trial")
    rows = dict(zip(keys, trials))
    for fmt in ("dwg", "dxf"):
        for mode in ("direct", "edited"):
            first, second = (rows[n, fmt, mode] for n in (1, 2))
            if (first["source"] != second["source"] or first["candidate"] != second["candidate"]
                    or first["resources"] != second["resources"]
                    or first["signature"] != second["signature"]):
                raise ValueError("unstable trial")
    if len({t["candidate"] for t in trials}) != 1 or len({t["resources"] for t in trials}) != 1:
        raise ValueError("mixed candidate or resources")
    for fmt in ("dwg", "dxf"):
        if len({t["source"] for t in trials if t["format"] == fmt}) != 1:
            raise ValueError("different route input")
    if rows[1, "dwg", "direct"]["source"] == rows[1, "dxf", "direct"]["source"]:
        raise ValueError("source reused across formats")
    return {mode: rows[1, "dwg", mode]["signature"] == rows[1, "dxf", mode]["signature"]
            for mode in ("direct", "edited")}


def round_stamp(row):
    """Ignore exporter-local object IDs, retaining positions, orientation and the physical side."""
    details = row["target"]
    geometry = []
    for g in details.get("geometry", []):
        if g[2] == "LINE":
            geometry.append(["line", sorted([g[3], g[4]])])
        elif g[2] == "SYMBOL":
            geometry.append(["symbol", g[3], g[4]])
        elif g[2] == "POLY":
            geometry.append(["poly", min(g[3], list(reversed(g[3])))])
    return {"relations": relation_signature(row), "geometry": sorted(geometry, key=pair.compact)}


def reference_paths(data, uid):
    """Read native tap/port owner relations without treating them as export endpoints."""
    adjacent = defaultdict(list)
    for k, a, b in data["edges"]:
        adjacent[a].append((k, b))
        adjacent[b].append((k, a))

    def size(key):
        return data["records"][key]["fields"].get("IPipeCrossSectionItem", {}).get("NominalDiameter")

    rows = []
    for edge, port in adjacent[uid]:
        if edge != "PipingPortComposition" or data["kinds"][port] != "PIDPipingPort":
            continue
        spans = []
        for role, conn in adjacent[port]:
            if data["kinds"][conn] != "PIDPipingConnector":
                continue
            pipes = [pair.ident(pair.name_row(data, line)) for k, line in adjacent[conn]
                     if data["kinds"][line] == "PIDPipeline" and k == "PipingConnectors"]
            spans.append({"relation": role, "connector": conn, "dn": size(conn), "lines": pipes})
        rows.append({"port": port, "dn": size(port), "spans": spans})
    return rows


def case_key(row):
    return (row["stem"], row["raw"]["handle"], row["reference"]["reference_token"],
            row["reference"]["uid"], tuple(row["differences"]))


def stable_scope(a, b):
    if not a["cases"] or a["scope_counts"] != b["scope_counts"] or a["rankings"] != b["rankings"]:
        raise ValueError("candidate scope changed")
    if a["references"] != b["references"] or a["probe_sha256"] != b["probe_sha256"]:
        raise ValueError("changed native reference")
    if a["selection"] != b["selection"] or a["full"] != b["full"]:
        raise ValueError("changed sheet inventory")
    if "new_conflicts" in a or "new_conflicts" in b:
        def new_keys(report):
            return [(case_key(x), x["raw"], x["reference"], x["platform"]["model"],
                     x["platform"]["dn"]) for x in report["new_conflicts"]]
        if new_keys(a) != new_keys(b):
            raise ValueError("new conflicts differ across formats")
    ax, bx = {case_key(x): x for x in a["cases"]}, {case_key(x): x for x in b["cases"]}
    if ax.keys() != bx.keys() or len(ax) != len(a["cases"]) or len(bx) != len(b["cases"]):
        raise ValueError("candidate identities differ")
    for key, row in ax.items():
        other = bx[key]
        if (row["raw"] != other["raw"] or row["reference"] != other["reference"]
                or any(row["platform"][k] != other["platform"][k] for k in ("dn", "model", "name"))):
            raise ValueError("case data changed")
    return ax


def private_inputs(path):
    manifest = load_json(path)
    for key in ("candidate", "resources"):
        records = manifest["programs" if key == "candidate" else "resource_hashes"]
        if not records or hashlib.sha256(pair.compact(records).encode()).hexdigest() != manifest[key]:
            raise ValueError("bad summary fingerprint")
    return manifest


def audit_corpus(folder, sheets, xml_check, probe, plant):
    """Cross-check the actual 5-file delivery against both its receipt and strict parser."""
    out = checked(folder / "out")
    receipt = load_json(folder / "summary.json")
    expected = {stem + suffix for stem in sheets
                for suffix in (".pid", ".pidplot.pdf", "_Meta.xml", "_Data.xml", "_Coverage.json")}
    if (set(receipt["files_sha256"]) != expected or {p.name for p in out.iterdir()} != expected
            or receipt["files_converted"] != len(sheets) or receipt["files_failed"] or receipt["errors"]):
        raise ValueError("incomplete or unexpected delivery")
    for name, digest in receipt["files_sha256"].items():
        if pair.fingerprint(checked(out / name)) != digest:
            raise ValueError("delivery content differs from receipt")
    verify_xml(out, xml_check, plant, len(sheets))
    links = {}
    for name in sorted(sheets):
        data = pair.data_xml(out / (name + "_Data.xml"))
        pair.check_meta(out / (name + "_Meta.xml"), data, name)
        coverage = load_json(out / (name + "_Coverage.json"))
        if (coverage["doc_uid"] != data["header"]["DocUID"] or coverage["drawing_name"] != name
                or coverage["plant"] != plant or data["header"]["Plant"] != plant
                or data["header"]["DocName"] != name):
            raise ValueError("batch identity mismatch")
        binary = pair.binary_probe(out / (name + ".pid"), data, probe, os.environ.copy())
        if binary["extra_model_links"]:
            raise ValueError("untracked model links")
        links[name] = binary["links"]
    return {"bindings": links, "receipt": pair.fingerprint(folder / "summary.json"),
            "files": receipt["files_sha256"]}


def verify_xml(out, checker, plant, drawings=1):
    status = pair.run_tool([sys.executable, "-B", checker, "--plant", plant, out], os.environ.copy())
    if f"checked {drawings * 2} file(s), 0 violation(s)".encode() not in status:
        raise ValueError("strict XML did not check all files")


def check_refusal(attempt, message):
    """Only a failed save with an empty output directory is a protected refusal."""
    folder = checked(attempt / "bundle")
    code = checked(attempt / "result.txt").read_text("ascii").strip()
    if (code != "1" or "TAG_DUPLICATED_BLOCKS_SAVE" not in message
            or "unexpected label changes" in message or "TAG_TEXT_UNRESOLVED" in message
            or not folder.is_dir() or any(folder.iterdir())):
        raise ValueError("invalid duplicate refusal or residual output")


def control_drift(text, protected):
    matches = re.findall(r"^CONTROL unexpected_labels=(0|[1-9][0-9]*) delta=1( repeat=0)?\r?$",
                         text, re.MULTILINE)
    if len(matches) != 1 or protected != (matches[0][0] == "0") or (protected and not matches[0][1]):
        raise ValueError("missing or inconsistent unedited control")
    return int(matches[0][0])


def route_key(case, per_object):
    """Separate evidence locations for distinct objects on the same sheet."""
    return safe_token(case["token"] if per_object else case["stem"])


def check_target_edit(item, receipt):
    """Validate an externally authorized, single-object test edit. Never generate a replacement tag."""
    old, new = receipt["old"], receipt["new"]
    if (receipt["token"] != item["token"] or receipt["handle"] != item["handle"]
            or old != item["name"] or old == new or not TAG.fullmatch(old) or not TAG.fullmatch(new)
            or old.startswith("BV") != new.startswith("BV")):
        raise ValueError("wrong single-object edit or source text")
    return old, new


def check_case_routes(case, trials, programs, checker, plant, controls):
    """Capture failed single-edit attempts separately from controls. Never waive their failure."""
    stem = safe_token(case["stem"])
    safe_token(case["token"])
    name = case["name"]
    if not TAG.fullmatch(name):
        raise ValueError("invalid case name")
    probe = programs / "pid193_probe.exe"
    routes = []
    for flow in case["flows"]:
        if flow not in ("ordinary", "reviewed") or (stem != "A00" and flow == "reviewed"):
            raise ValueError("invalid workflow")
        for n in (1, 2):
            for fmt in ("dwg", "dxf"):
                folder = checked(trials / ("rep%d" % n) / stem / flow / fmt)
                raw = checked(folder / (stem + "." + fmt))
                if pair.fingerprint(raw) != case[fmt]:
                    raise ValueError("case sheet changed")
                root = folder / "direct"
                verify_xml(root / "out", checker, plant)
                result = {"round": n, "format": fmt, "flow": flow, "source": case[fmt],
                          "direct": measure(root / "out", probe, name, stem, root / "summary.json")}
                if (folder / "edit.json").exists():
                    edit = load_json(folder / "edit.json")
                    edited = folder / ("edit-%02d" % edit["index"]) / "bundle"
                    result["status"] = "single_edit"
                else:
                    failures = sorted(folder.glob("edit-*/trace.log"))
                    if not failures:
                        raise ValueError("missing edit evidence")
                    changed = []
                    protected = False
                    for log in failures:
                        msg = checked(log).read_text("utf-8", errors="replace")
                        if "TAG_DUPLICATED_BLOCKS_SAVE" in msg:
                            check_refusal(log.parent, msg)
                            if len(failures) != 1 or log.parent.name != "edit-00":
                                raise ValueError("mixed replay failures")
                            protected = True
                        elif ("unexpected label changes" not in msg
                                or (log.parent / "result.txt").read_text().strip() == "0"):
                            raise ValueError("unexpected replay failure")
                        changed.append({"handles": re.findall(r"Handle\(([0-9]+)\)", msg),
                                        "trace": pair.fingerprint(log)})
                    result["status"] = "blocked_duplicate" if protected else "blocked_label_drift"
                    result["failures"] = changed
                    ctrl = controls / ("rep%d" % n) / stem / fmt
                    if not (ctrl / "edit.json").is_file():
                        if protected:
                            raise ValueError("missing duplicate save control")
                        routes.append(result)
                        continue
                    edit = load_json(ctrl / "edit.json")

                    if (edit["hash"] != pair.fingerprint(checked(programs / "pid264_control.exe"))
                            or edit["input"] != case[fmt]):
                        raise ValueError("wrong control executable or input")
                    log = checked(ctrl / "control.log")
                    text = log.read_text("utf-8", errors="replace")
                    result["baseline_changes"] = control_drift(text, protected)
                    if protected:
                        if edit["status"] != 1 or edit["old"] == edit["new"]:
                            raise ValueError("unverified duplicate save control")
                        check_refusal(ctrl, text)
                        names = Counter(r["name"] for r in valve_rows(pair.data_xml(
                            root / "out" / (stem + "_Data.xml"))))
                        if names[edit["old"]] != 1 or names[edit["new"]]:
                            raise ValueError("invalid control target")
                    result["control_log"] = pair.fingerprint(log)
                    result["control_input"] = edit
                    if edit["status"]:
                        if ("TAG_DUPLICATED_BLOCKS_SAVE" not in text
                                or any((ctrl / "bundle" / "out").glob("*"))
                                or not changed or (not protected and any(
                                    len(item["handles"]) != result["baseline_changes"] + 1 for item in changed))):
                            raise ValueError("unexplained control failure or partial delivery")
                        result["control_error"] = "duplicate_tag"
                        if any((ctrl / "bundle").iterdir()):
                            raise ValueError("blocked save left unexpected files")
                        routes.append(result)
                        continue
                    edited = ctrl / "bundle"
                if edit["old"] == edit["new"] or name == edit["new"]:
                    raise ValueError("ambiguous edit")
                for first, location in ((True, root), (False, edited)):
                    obj = pair.data_xml(checked(location / "out" / (stem + "_Data.xml")))
                    names = Counter(r["name"] for r in valve_rows(obj))
                    if (names[edit["old"]], names[edit["new"]]) != ((1, 0) if first else (0, 1)):
                        raise ValueError("label change was lost or duplicated")
                verify_xml(edited / "out", checker, plant)
                target = edit["new"] if name == edit["old"] else name
                result["edit"] = edit
                result["saved"] = pair.fingerprint(checked(edited / ("saved." + fmt)))
                result["edited"] = measure(edited / "out", probe, target, stem)
                routes.append(result)
    return routes


def verify_rounds(routes):
    if not routes:
        raise ValueError("zero runs")
    flows = {r["flow"] for r in routes}
    expected = {(n, fmt, flow) for n in (1, 2) for fmt in ("dwg", "dxf") for flow in flows}
    rows = {(r["round"], r["format"], r["flow"]): r for r in routes}
    if set(rows) != expected or len(rows) != len(routes):
        raise ValueError("missing or duplicate trial")
    for flow in flows:
        for fmt in ("dwg", "dxf"):
            a, b = rows[1, fmt, flow], rows[2, fmt, flow]
            if (a["source"] != b["source"] or a["status"] != b["status"]
                    or a.get("edit") != b.get("edit") or a.get("control_error") != b.get("control_error")
                    or a.get("baseline_changes") != b.get("baseline_changes")):
                raise ValueError("trial identity or edit changed")
            for role in ("direct", "edited"):
                if (role not in a and role not in b and role == "edited"
                        and a["status"] in ("blocked_label_drift", "blocked_duplicate")):
                    continue
                if (role not in a or role not in b or round_stamp(a[role]) != round_stamp(b[role])
                        or a[role]["binding_count"] != b[role]["binding_count"]
                        or a[role]["render"] != b[role]["render"]):
                    raise ValueError("unreproducible output")
    return all(x["status"] == "single_edit" for x in routes)


def compare_flow(rows):
    """Report disappearance, line and diameter changes even if XML is structurally valid."""
    out = {}
    for flow in sorted({row["flow"] for row in rows}):
        group = [r for r in rows if r["flow"] == flow]
        baseline = next(r for r in group if r["round"] == 1 and r["format"] == "dwg")
        same_format = {}
        for mode in ("direct", "edited"):
            present = [r[mode] for r in group if mode in r]
            same_format[mode] = None if len(present) != len(group) else {
                "endpoint_agreement": len({pair.compact(relation_signature(v)) for v in present}) == 1,
                "exact_geometry": len({pair.compact(round_stamp(v)["geometry"]) for v in present}) == 1,
                "render_agreement": len({v["render"] for v in present}) == 1,
                "byte_differences": [key for key in present[0]["hashes"]
                                     if len({v["hashes"][key] for v in present}) > 1],
            }
        out[flow] = {"agreement": same_format,
                     "changed_endpoints": (relation_signature(baseline["direct"]) !=
                                           relation_signature(baseline["edited"]))
                     if "edited" in baseline else None}
    return out


def summarize(args):
    out = fresh(args.out)
    cfg = private_inputs(args.cases)
    tools = checked(args.programs)
    if not {"pid_convert", "pid193_probe", "pid_author_replay", "pid264_backup"} <= cfg["programs"].keys():
        raise ValueError("incomplete program identities")
    for key, digest in cfg["programs"].items():
        if pair.fingerprint(checked(tools / (safe_token(key) + ".exe"))) != digest:
            raise ValueError("changed program")
    full = checked(args.trials)
    reports = []
    for label, stamp in (("sourceA", args.dwg_seal), ("sourceB", args.dxf_seal)):
        verify(full / label, stamp)
        reports.append(load_json(full / label / "cases.json"))
    selected = stable_scope(*reports)
    pending = {(r["stem"], r["raw"]["handle"], r["reference"]["reference_token"]): r
               for r in selected.values()}
    if len(pending) != len(selected):
        raise ValueError("ambiguous mapping")
    if sum(row["stem"] == "A00" for row in cfg["samples"]) != 1:
        raise ValueError("independent first drawing required")
    summary = []
    for case in cfg["samples"]:
        token = safe_token(case["token"])
        if case["dwg"] == case["dxf"]:
            raise ValueError("reused source format")
        if case["stem"] == "A00":
            if any(case["dwg"] in (row["dwg"], row["source"]) for row in reports[0]["sources"].values()):
                raise ValueError("first drawing unexpectedly reused in corpus")
            if sorted(case["flows"]) != ["ordinary", "reviewed"]:
                raise ValueError("both first drawing modes required")
        else:
            if case["flows"] != ["ordinary"]:
                raise ValueError("wrong process mode")
            compare = pending.pop((case["stem"], case["handle"], case["reference"]))
            if (compare["raw"]["name"] != case["name"] or any(
                    reports[0]["sources"][case["stem"]][f] != case[f] for f in ("dwg", "dxf"))):
                raise ValueError("wrong candidate identity")
        rows = check_case_routes(case, full, tools, args.checker, args.plant, args.controls)
        for sample in rows:
            if sample["direct"]["target"]["state"] != "recorded":
                raise ValueError("unresolved direct target")
            if case["stem"] != "A00":
                actual = sample["direct"]["target"]["valve"]
                expected = compare["platform"]
                if any(actual[key] != expected[key] for key in ("name", "model", "dn")):
                    raise ValueError("selected target changed between batch and replay")
        clean = verify_rounds(rows)
        state = {"token": token, "single_edit_complete": clean, "routes": len(rows),
                 "diagnostic_routes": sum("baseline_changes" in r for r in rows),
                 "duplicate_tag_blocks": sum(r.get("control_error") == "duplicate_tag" for r in rows),
                 "comparison": compare_flow(rows), "approval": "pending"}
        pair.dump(out / (token + ".json"), dict(state, samples=rows, identity=case))
        summary.append(state)
    if pending:
        raise ValueError("missing selected candidate")
    pair.dump(out / "index.json", {"evidence": summary, "input_manifest": pair.fingerprint(args.cases),
                                   "dwg": args.dwg_seal, "dxf": args.dxf_seal,
                                   "tools": cfg["programs"], "checker": pair.fingerprint(args.checker),
                                   "baseline_seal": cfg.get("baseline_seal"),
                                   "new_conflicts": reports[0].get("new_conflicts", []),
                                   "engineering_approved": False})
    print("cases", len(summary), "seal", seal(out))

def co_ref_deltas(data):
    # XML validity and unambiguous object binding alone do not prohibit a self loop.
    ends = defaultdict(dict)
    for key, end, segment in data["edges"]:
        relation = re.fullmatch(r"(Piping|Signal)End([12])Conn", key)
        if not relation:
            continue
        sides = ends[segment]
        if relation[2] in sides:
            raise ValueError("duplicate connector end")
        sides[relation[2]] = end
    return [{"connector": uid, "endpoint": sides["1"], "kind": data["kinds"][uid]}
            for uid, sides in sorted(ends.items()) if "1" in sides and sides["1"] == sides.get("2")]


def locality(doc, name):
    """Preserve nearby source primitives including whole touching segments, in original units.

    Two text heights define the display scale only. Proximity never assigns a host.
    """
    labels = [e for e in doc.modelspace() if e.dxftype() in ("TEXT", "MTEXT", "ATTRIB")
              and e.plain_text().strip().upper() == name]
    if len(labels) != 1:
        raise ValueError("non-unique source target")
    label = labels[0]
    center = list(label.dxf.insert)[:2]
    height = float(label.dxf.char_height if label.dxftype() == "MTEXT" else label.dxf.height)
    if not math.isfinite(height) or height <= 0:
        raise ValueError("invalid source text scale")
    nearby = []
    for e in doc.modelspace():
        kind = e.dxftype()
        fields = {}
        if kind in ("TEXT", "MTEXT", "ATTRIB"):
            points = [e.dxf.insert]
            fields = {"text": e.plain_text(), "rotation": e.dxf.get("rotation", 0)}
        elif kind in ("LINE", "LEADER", "LWPOLYLINE", "POLYLINE"):
            if kind == "LINE":
                points = [e.dxf.start, e.dxf.end]
            elif kind == "LEADER":
                points = list(e.vertices)
            elif kind == "LWPOLYLINE":
                points = list(e.vertices())
                fields.update(bulges=[float(p[0]) for p in e.get_points("b")], closed=e.closed)
            else:
                points = list(e.points())
                fields["closed"] = e.is_closed
        elif kind in ("ARC", "CIRCLE"):
            points = [e.dxf.center]
            fields["radius"] = e.dxf.radius
            if kind == "ARC":
                fields.update(start=e.dxf.start_angle, end=e.dxf.end_angle)
        elif kind == "INSERT":
            points = [e.dxf.insert]
            fields["name"] = e.dxf.name
        else:
            continue
        xy = [[float(p[0]), float(p[1])] for p in points]
        if not xy or any(max(p[axis] for p in xy) + fields.get("radius", 0) < center[axis] - 40 * height
                         or min(p[axis] for p in xy) - fields.get("radius", 0) > center[axis] + 40 * height
                         for axis in (0, 1)):
            continue
        nearby.append({"handle": e.dxf.handle, "kind": kind, "points": xy, "layer": e.dxf.layer,
                       **fields})
    return {"handle": label.dxf.handle, "center": center, "text_height": height,
            "units": doc.header.get("$INSUNITS", 0), "primitives": nearby}


def source_index(args):
    """Add private source checks to a sealed run. Never infer drawing approval from a vote."""
    import ezdxf
    work = checked(args.folder)
    verify(work, args.sha256)
    out = fresh(args.out)
    cases = load_json(work / "cases.json")
    scope = load_json(work / "sourceA" / "cases.json")
    targets = {(z["stem"], z["raw"]["handle"]): z for z in scope["cases"]}
    failures = {}
    for suffix in ("dwg", "dxf"):
        for path in sorted((work / ("full-" + suffix) / "out").glob("*_Data.xml")):
            bad = co_ref_deltas(pair.data_xml(path))
            if bad:
                failures[path.relative_to(work).as_posix()] = bad
    for sample in cases["samples"]:
        name, token, stem = sample["name"], safe_token(sample["token"]), safe_token(sample["stem"])
        path = work / "rep1" / stem / "ordinary" / "dxf" / (stem + ".dxf")
        if pair.fingerprint(checked(path)) != sample["dxf"]:
            raise ValueError("wrong source document")
        evidence = locality(ezdxf.readfile(path), name)
        if stem != "A00":
            if sample["handle"] != evidence["handle"]:
                raise ValueError("label handle mismatch")
            r = targets.pop((stem, sample["handle"]))
            f = work / "inputs" / "hand" / (safe_token(sample["reference"]) + "_Data.xml")
            native = pair.data_xml(f, native=True)
            evidence["native_ports"] = reference_paths(native, r["reference"]["uid"])
            evidence["source"] = r["raw"]
            evidence["reference"] = r["reference"]
        else:
            evidence["standalone"] = True
        pair.dump(out / (token + ".json"), evidence)
    if targets:
        raise ValueError("candidate lacks source evidence")
    pair.dump(out / "checks.json", {"run": args.sha256, "self_references": failures,
                                    "engineering_approved": False})
    print("source checks", len(cases["samples"]), "files with repeated endpoints", len(failures),
          "seal", seal(out))

def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    val = sub.add_parser("verify")
    val.add_argument("folder", type=Path)
    val.add_argument("sha256")
    scan = sub.add_parser("recover")
    for key in ("full", "selection", "index", "inputs", "exports", "probe", "out"):
        scan.add_argument("--" + key, type=Path, required=True)
    summary = sub.add_parser("summarize")
    for key in ("cases", "trials", "programs", "controls", "checker", "out"):
        summary.add_argument("--" + key, type=Path, required=True)
    for key in ("plant", "dwg-seal", "dxf-seal"):
        summary.add_argument("--" + key, required=True)
    field = sub.add_parser("sources")
    field.add_argument("folder", type=Path)
    field.add_argument("sha256")
    field.add_argument("--out", type=Path, required=True)
    args = p.parse_args(argv)
    try:
        if args.cmd == "sources":
            source_index(args)
            return 0
        if args.cmd == "summarize":
            summarize(args)
            return 0
        if args.cmd == "recover":
            recover(args)
            return 0
        verify(args.folder, args.sha256)
        print("Evidence integrity verified. Engineering sign-off is separate.")
        return 0
    except (ValueError, OSError, KeyError) as e:
        print("Invalid evidence:", type(e).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
