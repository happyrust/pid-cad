"""Offline #282 independent pairing and replay checks. All evidence is private.

Read only the frozen source view at conversion time. Reference data is accepted
only by the inventory and post-generation verification stages.
"""

import argparse
import hashlib
import re
import sys
from collections import Counter
from pathlib import Path
from xml.etree import ElementTree
from xml.parsers import expat
from zipfile import BadZipFile

import artifact_audit
import freeze_sheet_corpus as corpus
import owner_baseline as ob
import xml_spec_check

pair = artifact_audit.pair
SUFFIXES = artifact_audit.SUFFIXES
sha = corpus.fingerprint


def require(condition, message):
    if not condition:
        raise ValueError(message)


def regular(path):
    p = corpus.checked(path)
    require(p.is_file() and p.stat().st_nlink == 1 and p.stat().st_size, "invalid file")
    return p


def disjoint(paths):
    seen = []
    for path in paths:
        p = corpus.checked(path)
        require(
            not any(p.is_relative_to(q) or q.is_relative_to(p) for q in seen), "overlapping input or output"
        )
        seen.append(p)


def load(path):
    return pair.readjson(regular(path).read_text(encoding="utf-8-sig"))


def pinned(path, expected):
    data = regular(path).read_bytes()
    require(hashlib.sha256(data).hexdigest() == expected, "manifest differs from external pin")
    return pair.readjson(data.decode("utf-8-sig"))


def save(path, value):
    with corpus.checked(path).open("x", encoding="utf-8", newline="\n") as f:
        f.write(pair.compact(value) + "\n")


def signature(value):
    return hashlib.sha256(pair.compact(value).encode("utf-8")).hexdigest()


def check_input(path, allowed, denied):
    digest = sha(regular(path))
    require(digest in allowed and digest not in denied, "unknown input or reference leakage")
    return digest


def sheet_index(plan, root, raw, refs):
    """Independently conserve the #249 all-sheets plan, including non-process pages."""
    require(len(raw) == 4, "expected four input DWGs")
    for key, src in raw.items():
        check_input(src, {key}, refs)
    sources = plan["sources"]
    require(
        len(sources) == 4 and {s["source_sha256"] for s in sources} == set(raw),
        "unknown, missing or repeated parent",
    )
    result = {}
    for i, (src, n) in enumerate(zip(sources, (1, 31, 11, 61)), 1):
        check_parent(src, raw)
        require(len(src["sheets"]) == n, "parent sheet count")
        for j, row in enumerate(src["sheets"], 1):
            token = "F01" if i == 1 else f"F{i:02}-S{j:03}"
            require(row["stem"] == token and row["included"] is True, "sheet identity")
            frame = row["sheet"]
            handles = frame["handles"]
            require(
                isinstance(handles, list) and handles and len(set(handles)) == len(handles),
                "missing or duplicate entity handles",
            )
            result[token] = {
                "parent": src["source_sha256"],
                "frame": signature(frame),
                "kind": frame["kind"],
                "count": len(handles),
                "dwg": check_input(root / "drawings" / (token + ".dwg"), {row["sha256"]}, refs),
                "dxf": check_input(root / "derived" / (token + ".dxf"), {row["dxf_sha256"]}, refs),
            }
    for ext, folder in (("dwg", "drawings"), ("dxf", "derived")):
        require(
            {p.name for p in (root / folder).iterdir()} == {s + "." + ext for s in result},
            "unlisted split input",
        )
        require(len({r[ext] for r in result.values()}) == 104, "duplicate split input")
    require(sum(r["kind"] == "process" for r in result.values()) == 93, "process sheet denominator")
    return result


def status(first, second, historical, issues):
    flags = set(issues)
    if not first or not second:
        flags.add("backup_version")
    if historical:
        flags.add("historical_review")
    return sorted(flags)


def partition(groups, held, dev):
    universe = set().union(*groups)
    require(held and held.isdisjoint(dev) and held | dev == universe, "incomplete holdout")
    require(all(g and (g <= held or g <= dev) for g in groups), "split neighbour or variant")


def diff(a, b):
    return sorted(
        k
        for k in a.keys() | b.keys()
        if k not in a or k not in b or pair.compact(a[k]) != pair.compact(b[k])
    )


def components(data, meta, pid):
    """Hash separate evidence dimensions, preserving exact IDs and edge directions."""
    return {"object_count": len(data["kinds"]), "relation_count": len(data["edges"])} | {
        key: signature(value)
        for key, value in {
            "objects": data["records"],
            "relations": sorted((k, v) for k, v in data["edges"].items()),
            "bindings": [data["links"], pid["uda"]],
            "geometry": pid["geometry"],
            "texts": [g for g in pid["geometry"] if g[2] == "TEXT"],
            "meta": meta,
        }.items()
    }


def bundle(out, token, expected):
    root = corpus.checked(out)
    require(
        {p.name for p in root.iterdir()} == {token + ext for ext in SUFFIXES},
        "unexpected five-artifact bundle",
    )
    values = {token + ext: sha(regular(root / (token + ext))) for ext in SUFFIXES}
    require(values == expected, "receipt mismatch")
    return values


def retire_pilot_copy(previous, current):
    """Record the operator-confirmed deletion of one identical pilot copy only."""
    require(
        isinstance(previous, dict)
        and isinstance(current, dict)
        and previous.keys() == current.keys() == {"1", "2", "3"},
        "invalid transition",
    )
    require(
        len(previous["1"]) == 8
        and len(current["1"]) == 7
        and all(previous[k] == current[k] and len(current[k]) == n for k, n in (("2", 475), ("3", 2))),
        "not a pilot-only change",
    )
    original = previous["1"]
    require(
        all(
            isinstance(x, dict)
            and isinstance(x.get("rel"), str)
            and x["rel"]
            and type(x.get("size")) is int
            and x["size"] >= 0
            and isinstance(x.get("sha256"), str)
            and re.fullmatch("[a-f0-9]{64}", x["sha256"])
            for x in original
        ),
        "invalid old pilot record",
    )
    require(
        len({x["rel"].casefold() for x in original}) == 8
        and original == sorted(original, key=lambda x: x["rel"].casefold()),
        "invalid pilot roster",
    )
    pids = [row for row in original if Path(row["rel"]).suffix.lower() == ".pid"]
    dwgs = [row for row in original if Path(row["rel"]).suffix.lower() == ".dwg"]
    require(len(dwgs) == 1 and len(pids) == 2, "unexpected original pilot files")
    name = Path(dwgs[0]["rel"]).stem
    retained = [p for p in pids if Path(p["rel"]).stem == name]
    require(len(retained) == 1, "ambiguous pilot name")
    keep = retained[0]
    removed = next(p for p in pids if p != keep)
    path = Path(removed["rel"])
    require(
        path.parent == Path(keep["rel"]).parent
        and path.stem == name + " - 副本"
        and type(keep["size"]) is int
        and keep["size"] > 0
        and keep["size"] == removed["size"]
        and re.fullmatch("[0-9a-f]{64}", keep["sha256"])
        and keep["sha256"] == removed["sha256"],
        "not the confirmed identical copy",
    )
    require(current["1"] == [x for x in original if x != removed], "other pilot content changed")
    return {**current, "retired_copy": {"previous": signature(previous), "removed": dict(removed)}}


def inventory_sizes(index):
    """Legacy catalogs still require eight files. Seven requires a bound transition."""
    keys = {"1", "2", "3"}
    require(
        isinstance(index, dict) and index.keys() in (keys, keys | {"retired_copy"}),
        "unexpected catalog groups",
    )
    if "retired_copy" in index:
        receipt = index["retired_copy"]
        require(
            isinstance(receipt, dict) and isinstance(receipt.get("removed"), dict), "bad retirement receipt"
        )
        require(
            isinstance(index["1"], list)
            and len(index["1"]) == 7
            and all(
                isinstance(x, dict) and isinstance(x.get("rel"), str)
                for x in [*index["1"], receipt["removed"]]
            ),
            "invalid retired entry or pilot group",
        )
        live = {k: index[k] for k in keys}
        original = {
            **live,
            "1": sorted([*live["1"], receipt["removed"]], key=lambda x: x["rel"].casefold()),
        }
        require(retire_pilot_copy(original, live) == index, "retirement or prior catalog mismatch")
    sizes = {"1": 7 if "retired_copy" in index else 8, "2": 475, "3": 2}
    require(
        all(isinstance(index[k], list) and len(index[k]) == n for k, n in sizes.items()),
        "invalid group size",
    )
    return sizes


def verify_sources(index, groups):
    """Check the complete SQ1-3 catalog against its independently held pin."""
    disjoint(groups.values())
    deny = set()
    raw = {}
    pilot = {}
    for k, count in inventory_sizes(index).items():
        root = groups[k]
        rows = index[k]
        expected = {r["rel"]: (r["size"], r["sha256"]) for r in rows}
        actual = {p.relative_to(root).as_posix(): (p.stat().st_size, sha(p)) for p in corpus.files(root)}
        require(len(rows) == len(expected) == count and actual == expected, "source drift SQ" + k)
        if k == "3":
            require(all(s.lower().endswith(".zip") for s in actual), "not two archive inputs")
            continue
        originals = [root / s for s in actual if s.lower().endswith(".dwg")]
        require(len(originals) == (1 if k == "1" else 4), "original CAD count")
        if k == "1":
            dwg = originals[0]
            dxf = [
                root / s
                for s in actual
                if s.lower().endswith(".dxf")
                and (root / s).parent == dwg.parent
                and (root / s).stem == dwg.stem
            ]
            require(len(dxf) == 1, "ambiguous first source DXF")
            pilot = {"dwg": dwg, "dxf": dxf[0]}
        else:
            raw = {sha(regular(p)): p for p in originals}
        for name, (size, digest) in actual.items():
            p = root / name
            if p not in originals and p not in pilot.values() and size:
                deny.add(digest)
    require(len(raw) == 4, "duplicate original")
    for p in [*raw.values(), *pilot.values()]:
        check_input(p, {sha(p)}, deny)
    return raw, pilot, deny


def references(index, groups, historical):
    """Read-only reference view. A successful check does not approve engineering content."""
    packs = [groups["3"] / r["rel"] for r in index["3"]]
    require(len(packs) == 2 and sha(packs[0]) != sha(packs[1]), "duplicate backup")
    archives = []
    for path in packs:
        catalog = corpus.inspect_backup(regular(path))
        drawings, _ = ob.archive(path)
        require(
            sorted(drawings.values()) == catalog["drawings"]
            and len(drawings) == 94
            and len(catalog["templates"]) == 12,
            "engineering / template count",
        )
        archives.append(drawings)
    require(archives[0] == archives[1], "backup drawing sets disagree")
    paths = sorted(groups["2"] / r["rel"] for r in index["2"])
    pids = [p for p in paths if p.suffix.lower() == ".pid"]
    require(len(pids) == 94, "reference PID denominator")
    expected = {p.with_name(p.stem + "_" + role + ".xml") for p in pids for role in ("Data", "Meta")}
    require(
        len(expected) == 188 and expected == {p for p in paths if p.suffix.lower() == ".xml"},
        "missing, ambiguous or extra XML",
    )
    spec = xml_spec_check.load_spec()
    rows = {}
    for i, pid in enumerate(pids, 1):
        token = f"R{i:03}"
        fp = sha(pid)
        matched = [a.get(pid.name.casefold()) == fp for a in archives]
        issues = []
        item = {"pid": fp, "path": pid.relative_to(groups["2"]).as_posix(), "backups": matched}
        rows[token] = item
        try:
            regular(pid)
            parts = {}
            for kind in ("Data", "Meta"):
                q = regular(pid.with_name(pid.stem + "_" + kind + ".xml"))
                parts[kind] = ob.xml_bytes(q.read_bytes())
                item[kind] = sha(q)
                if xml_spec_check.check_xml_bytes(
                    q.name,
                    kind.lower(),
                    q.read_bytes(),
                    spec,
                    strict=True,
                    expected_plant=parts[kind].get("Plant"),
                ):
                    issues.append(kind + "_spec")
            data, meta = parts["Data"], parts["Meta"]
            name, uid = ob.identity(data, meta)
            item["uid"] = uid
            version = meta.find("DocumentVersion/IDocumentVersion")
            item["version"] = ob.attr(version, "DocVersion")
            item["revision"] = ob.attr(version, "DocRevision")
            item["publication"] = {
                k: data.get(k) for k in ("Plant", "Project", "SoftwareVersion", "SchemaVersion", "ToolID")
            }
            if name.casefold() != pid.stem.casefold():
                issues.append("stem")
            if not item["version"] or not item["revision"]:
                issues.append("revision_unverified")
            verify_project_pid(pid, uid)
            issues.extend(ob.graph(data)[3])
            item["objects"] = len(data) - len(data.findall("Rel"))
            item["relations"] = len(data.findall("Rel"))
        except (ElementTree.ParseError, expat.ExpatError, ValueError, OSError, IndexError) as e:
            issues.append(type(e).__name__)
        item["issues"] = status(*matched, token in historical, issues)
    for key in ("uid", "pid"):
        counts = Counter(row.get(key) for row in rows.values())
        for row in rows.values():
            if counts[row.get(key)] != 1:
                row["issues"].append("duplicate_" + key)
    first = [groups["1"] / r["rel"] for r in index["1"]]
    pair_pid = [sha(regular(p)) for p in first if p.suffix.lower() == ".pid"]
    require(
        len(pair_pid) == (1 if inventory_sizes(index)["1"] == 7 else 2) and len(set(pair_pid)) == 1,
        "first PID mismatch",
    )
    first_xml = {sha(regular(p)) for p in first if p.suffix.lower() == ".xml"}
    match = [
        k
        for k, r in rows.items()
        if r["pid"] == pair_pid[0] and first_xml == {r.get("Data"), r.get("Meta")}
    ]
    require(len(first_xml) == 2 and len(match) == 1, "pilot reference is ambiguous")
    return {
        "references": rows,
        "first_reference": match[0],
        "empty_dxf": [
            p.relative_to(groups["2"]).as_posix()
            for p in paths
            if p.suffix.lower() == ".dxf" and not p.stat().st_size
        ],
    }


def freeze(index, groups, plan, plan_digest, history):
    raw, pilot, denied = verify_sources(index, groups)
    manifest = pinned(plan, plan_digest)
    sheets = sheet_index(manifest, plan.parent, raw, denied)
    partition([set(sheets)], set(sheets), set())
    return {
        "contract": "issue282-1",
        "catalog": signature(index),
        "plan": plan_digest,
        "pilot": {k: sha(v) for k, v in pilot.items()},
        "sheets": sheets,
        "reserved": sorted(sheets),
        "historical": sorted(history),
        "denied": sorted(denied),
        "blind_verified": False,
        "approved": False,
    }


def pdf_evidence(pdf):
    import fitz

    with fitz.open(pdf) as doc:
        require(doc.is_pdf and not doc.is_repaired and doc.page_count == 1, "invalid plotted PDF")
        page = doc[0]
        scale = 3000 / max(page.rect.width, page.rect.height)
        pix = page.get_pixmap(matrix=fitz.Matrix(scale, scale), colorspace=fitz.csRGB, alpha=False)
        require(not pix.is_unicolor, "empty PDF")
        return [pix.width, pix.height, hashlib.sha256(pix.samples).hexdigest()]


def review_files(dest, stem, probe, plant):
    """Read live bytes. Never treat a converter's 'passed' flag as proof."""
    out = dest / "out"
    sm = load(dest / "summary.json")
    files = bundle(out, stem, sm["files_sha256"])
    cv = load(out / (stem + "_Coverage.json"))
    data = pair.data_xml(out / (stem + "_Data.xml"))
    meta = pair.check_meta(out / (stem + "_Meta.xml"), data, stem)
    hdr = data["header"]
    require(
        (hdr["DocName"], hdr["Plant"]) == (stem, plant)
        and (cv["drawing_name"], cv["plant"], cv["doc_uid"]) == (stem, plant, hdr["DocUID"]),
        "cross-artifact identity",
    )
    spec = xml_spec_check.load_spec()
    for role in ("Data", "Meta"):
        p = out / (stem + "_" + role + ".xml")
        require(
            not xml_spec_check.check_xml_bytes(
                p.name, role.lower(), p.read_bytes(), spec, strict=True, expected_plant=plant
            ),
            "strict XML violation",
        )
    pdf = out / (stem + ".pidplot.pdf")
    pair.verify_counts(data, cv, sm, pdf)
    require(
        sm["plots_checked"] == sm["strict_pairs_checked"] == 1
        and set(sm["checks_by_sheet"]) == {stem}
        and all(sm["checks_by_sheet"][stem].get(k) == "passed" for k in ("strict_vendor", "plot")),
        "missing independent check",
    )
    binary = pair.binary_probe(out / (stem + ".pid"), data, probe, None)
    require(
        not binary["extra_model_links"] and binary["links"] == cv["pid_verification"]["xml_rep_count"] > 0,
        "binding mismatch",
    )
    image = pdf_evidence(pdf)
    require(
        files == bundle(out, stem, sm["files_sha256"]) and sm == load(dest / "summary.json"),
        "evidence changed during inspection",
    )
    return {
        "files": files,
        "links": binary["links"],
        "text_count": sum(g[2] == "TEXT" for g in binary["geometry"]),
        "skipped": len(cv["skipped_items"]),
        "unmapped": sm["variant_resolution"]["unmapped_class_variant"],
        "pdf": image,
        **components(data, meta, binary),
    }


def expected_inputs(lock):
    sheets = lock["sheets"]
    require(
        set(lock["reserved"]) == set(sheets)
        and len(lock["reserved"]) == len(sheets)
        and sheets
        and "Pilot" not in sheets,
        "wrong reserved set",
    )
    denied = set(lock["denied"])
    require(lock["candidate"]["seed"] not in denied, "non-blank seed")
    result = {}
    for token, item in {"Pilot": lock["pilot"], **sheets}.items():
        require(re.fullmatch(r"Pilot|F\d\d(?:-S\d{3})?", token), "bad route name")
        for ext in ("dwg", "dxf"):
            require(item[ext] not in denied, "reference input")
            result[token + "/" + ext] = item[ext]
    return result


def compare_runs(lock, a, b):
    expected = expected_inputs(lock)
    require(a["round"] == "r1" and b["round"] == "r2", "expected two distinct trials")
    unstable, cross, issues = {}, {}, {}
    raw_log_deltas = []
    for doc in (a, b):
        rows = doc["rows"]
        require(
            doc["lock"] == signature(lock) and rows.keys() == expected.keys(),
            "inconsistent lock or incomplete matrix",
        )
        for k, row in rows.items():
            require(
                row["round"] == doc["round"] and row["key"] == k and row["input"] == expected[k],
                "wrong key, source or round",
            )
            if row["rc"] or row["out"].get("skipped") or row["out"].get("unmapped"):
                issues[doc["round"] + "/" + k] = row["rc"] or "incomplete"
            if k.endswith("/dwg"):
                left, right = row["out"], rows[k[:-3] + "dxf"]["out"]
                change = diff(left, right)
                if "raw_error_digest" in change and "error_digest" not in change:
                    change.remove("raw_error_digest")
                    raw_log_deltas.append(doc["round"] + "/" + k[:-4])
                if change:
                    cross[doc["round"] + "/" + k[:-4]] = change
    for k in expected:
        left, right = a["rows"][k], b["rows"][k]
        change = diff(left["out"], right["out"])
        if "raw_error_digest" in change and "error_digest" not in change:
            change.remove("raw_error_digest")
            raw_log_deltas.append(k)
        if left["rc"] != right["rc"]:
            change.append("rc")
        if change:
            unstable[k] = change
    return {
        "attempts": len(expected) * 2,
        "stage_path_differences": raw_log_deltas,
        "unstable": unstable,
        "cross_format": cross,
        "issues": issues,
        "blind_verified": False,
        "approved": False,
    }


def candidate(tools):
    tool_roots(tools)
    import fitz
    import olefile

    inputs = {
        "exe": "pid_convert.exe",
        "probe": "pid193_probe.exe",
        "seed": "seed.pid",
        "map": "pid-class-map.json",
    }
    result = {key: sha(regular(tools / file)) for key, file in inputs.items()}
    for folder in ("pid-fonts", "sym"):
        tree = {
            p.relative_to(tools / folder).as_posix(): sha(regular(p)) for p in corpus.files(tools / folder)
        }
        require(tree, "missing project resources")
        result[folder] = signature(tree)
    result["python"] = sys.version
    result["pymupdf"] = fitz.VersionBind
    result["olefile"] = olefile.__version__
    result["environment"] = artifact_audit.local_environment()
    result["spec"] = signature(xml_spec_check.load_spec())
    result["flags"] = artifact_audit.options("project", tools)
    return result


def failure_evidence(errors, route):
    """Keep the raw digest. Explain only this attempt's own random staging directory."""
    require(
        isinstance(errors, list) and errors and all(isinstance(s, str) and s for s in errors),
        "invalid failure messages",
    )
    stage = re.compile(re.escape(str(route / "out")) + r"[\\/]\.pid-stage-[a-fA-F0-9]{32}(?=[\\/])")
    details = [stage.sub("<run-stage>", text) for text in errors]
    return {"failed": True, "raw_error_digest": signature(errors), "error_digest": signature(details)}


def read_trial(lock, folder, trial, key, fingerprint, tools, receipt=None):
    token, ext = key.split("/")
    base = folder / trial / token / ext
    source = base / (token + "." + ext)
    check_input(source, {fingerprint}, set(lock["denied"]))
    manifest = load(base / "receipt.json")
    require(
        manifest["round"] == trial
        and manifest["key"] == key
        and manifest["input"] == fingerprint
        and manifest["lock"] == signature(lock),
        "wrong trial receipt",
    )
    if receipt is not None:
        require(receipt == sha(regular(base / "receipt.json")), "receipt changed")
    for field, name in (("summary", "summary.json"), ("log", "convert.log")):
        p = corpus.checked(base / name)
        require(p.is_file() and p.stat().st_nlink == 1 and sha(p) == manifest[field], "detached receipt")
    rc = manifest["rc"]
    require(type(rc) is int, "invalid exit code")
    if rc:
        summary = load(base / "summary.json")
        out = corpus.checked(base / "out")
        require(
            summary["files_converted"] == 0
            and summary["files_failed"] == 1
            and summary["errors"]
            and not summary.get("files_sha256")
            and not summary["sheets"]
            and not (out.exists() and list(out.iterdir())),
            "invalid failed trial",
        )
        result = failure_evidence(summary["errors"], base)
    else:
        result = review_files(base, token, tools / "pid193_probe.exe", "P01")
    return {"round": trial, "key": key, "input": fingerprint, "rc": rc, "out": result}


def generate(lock, plan, pilot, tools, root, jobs):
    """Use only isolated original/split inputs. Never pass any reference path to the converter."""
    import shutil
    from concurrent.futures import ThreadPoolExecutor

    disjoint([plan, pilot, tools, root])
    require(not root.exists() and 1 <= jobs <= 4, "new output and 1-4 jobs required")
    require(sha(regular(plan / "sheets.json")) == lock["plan"], "split plan changed")
    expected = expected_inputs(lock)
    require(candidate(tools) == lock["candidate"], "candidate changed")
    check_resource_set(
        {p.relative_to(tools).as_posix(): sha(regular(p)) for p in corpus.files(tools)}, set(lock["denied"])
    )
    exact_names(pilot, {"dwg", "dxf"})
    for ext in ("dwg", "dxf"):
        exact_names(pilot / ext, {"Pilot." + ext})
    allowed = {}
    for key, fp in expected.items():
        token, ext = key.split("/")
        src = pilot / ext if token == "Pilot" else plan / ("drawings" if ext == "dwg" else "derived")
        path = src / (token + "." + ext)
        check_input(path, {fp}, set(lock["denied"]))
        allowed[key] = path
    root.mkdir(parents=True, exist_ok=False)
    lock_digest = signature(lock)

    def one(key):
        token, ext = key.split("/")
        base = root / trial / token / ext
        base.mkdir(parents=True, exist_ok=False)
        source = base / allowed[key].name
        shutil.copyfile(allowed[key], source)
        fp = check_input(source, {expected[key]}, set(lock["denied"]))
        env = artifact_audit.environment(base / "tmp", tools)
        summary = base / "summary.json"
        log = base / "convert.log"
        cmd = [
            tools / "pid_convert.exe",
            source,
            "--out",
            base / "out",
            "--summary-json",
            summary,
            *artifact_audit.flags("project", tools),
        ]
        rc = artifact_audit.execute(cmd, base, env, log)
        require(sha(regular(source)) == fp, "source changed during conversion")
        receipt = base / "receipt.json"
        save(
            receipt,
            {
                "lock": lock_digest,
                "round": trial,
                "key": key,
                "input": fp,
                "rc": rc,
                "summary": sha(regular(summary)),
                "log": sha(log),
            },
        )
        return key, sha(receipt), rc

    seals = {}
    for trial in ("r1", "r2"):
        receipts = {}
        failures = 0
        with ThreadPoolExecutor(max_workers=jobs) as pool:
            for key, digest, rc in pool.map(one, expected):
                receipts[key] = digest
                failures += int(rc != 0)
                if len(receipts) % 20 == 0 or len(receipts) == len(expected):
                    print(trial, len(receipts), "failed", failures, flush=True)
        require(candidate(tools) == lock["candidate"], "candidate drift")
        for k, path in allowed.items():
            require(sha(regular(path)) == expected[k], "original changed")
        save(root / trial / "sealed.json", receipts)
        seals[trial] = sha(root / trial / "sealed.json")
    save(root / "manifest.json", {"lock": lock_digest, "rounds": seals})


def audit(lock, root, trusted, tools):
    require(candidate(tools) == lock["candidate"], "different audit candidate")
    manifest = pinned(root / "manifest.json", trusted)
    require(
        manifest["lock"] == signature(lock) and set(manifest["rounds"]) == {"r1", "r2"},
        "invalid sealed runs",
    )
    expected = expected_inputs(lock)
    runs = []
    exact_names(root, {"manifest.json", "r1", "r2"})
    for trial in ("r1", "r2"):
        exact_names(root / trial, {"sealed.json", "Pilot", *lock["sheets"]})
        for stem in ("Pilot", *lock["sheets"]):
            exact_names(root / trial / stem, {"dwg", "dxf"})
        receipts = pinned(root / trial / "sealed.json", manifest["rounds"][trial])
        require(receipts.keys() == expected.keys(), "bad receipt matrix")
        rows = {}
        for k, fp in expected.items():
            rows[k] = read_trial(lock, root, trial, k, fp, tools, receipts[k])
            if len(rows) % 25 == 0:
                print(trial, len(rows), "read", flush=True)
        runs.append({"lock": signature(lock), "round": trial, "rows": rows})
    require(candidate(tools) == lock["candidate"], "changed audit candidate")
    return {"trials": runs, "comparison": compare_runs(lock, *runs)}


def attach_native(refs, native):
    """Join by the parsed document ID, retaining multiple independent reasons to isolate."""
    by_uid = {}
    for uid, digest in native:
        require(uid and uid.casefold() not in by_uid, "duplicate native identity")
        by_uid[uid.casefold()] = digest
    require(
        len(refs) == len(by_uid) and {r["uid"].casefold() for r in refs.values()} == set(by_uid),
        "unresolved native identity",
    )
    result = {}
    for token, row in refs.items():
        item = dict(row, issues=list(row["issues"]), approved=False)
        item["native"] = by_uid[row["uid"].casefold()]
        if item["native"] != item["pid"]:
            item["issues"].append("native_version")
        result[token] = item
    return result


def native_inventory(root, refs):
    """Read this project's 94-PID view, requiring unambiguous document property identities."""
    import olefile

    catalog_rows = []
    for p in corpus.files(root):
        if p.suffix.lower() != ".pid":
            continue
        digest = sha(regular(p))
        with olefile.OleFileIO(p) as doc:
            stream = doc.openstream("\x05DocumentSummaryInformation").read()
        uid = document_property(stream)
        require(digest == sha(p), "native PID changed")
        catalog_rows.append((uid, digest))
    require(len(catalog_rows) == 94, "unexpected native PID count")
    return attach_native(refs, catalog_rows)


def document_property(stream):
    """Read the named _SPID, allowing both observed property numbering schemes."""
    import struct

    def word(pos):
        require(0 <= pos <= len(stream) - 4, "truncated property")
        return struct.unpack_from("<I", stream, pos)[0]

    require(stream[:2] == b"\xfe\xff" and word(24) == 2, "unsupported property set")
    require(
        stream[48:64] == bytes.fromhex("05d5cdd59c2e1b10939708002b2cf9ae"),
        "wrong user-defined property set",
    )
    offset = word(64)
    end = offset + word(offset)
    count = word(offset + 4)
    table_end = offset + 8 + 8 * count
    require(68 <= offset and table_end <= end <= len(stream), "property bounds")
    fields = {word(e): offset + word(e + 4) for e in range(offset + 8, table_end, 8)}
    require(
        len(fields) == count
        and 0 in fields
        and 1 in fields
        and len(set(fields.values())) == count
        and all(table_end <= p <= end - 4 for p in fields.values()),
        "invalid property table",
    )

    def boundary(pos):
        return min((v for v in fields.values() if v > pos), default=end)

    cp = fields[1]
    require(cp + 8 <= boundary(cp) and word(cp) == 2, "missing property code page")
    require(word(cp + 4) & 65535 == 1200, "expected Unicode property dictionary")
    limit = boundary(fields[0])
    entries = word(fields[0])
    require(0 < entries <= count, "invalid dictionary count")

    def dictionary():
        cursor = fields[0] + 4
        names = {}
        for _ in range(entries):
            require(cursor + 8 <= limit, "truncated dictionary")
            key = word(cursor)
            size = word(cursor + 4) * 2
            cursor += 8
            require(key > 1 and key not in names and 0 < size <= limit - cursor, "invalid dictionary field")
            name = stream[cursor : cursor + size].decode("utf-16le")
            require(name.endswith("\x00") and "\x00" not in name[:-1], "invalid property name")
            names[key] = name[:-1]
            cursor += size
            cursor = (cursor + 3) & ~3
        ids = [key for key, name in names.items() if name == "_SPID"]
        require(len(ids) == 1 and ids[0] in fields, "missing or ambiguous identity property")
        return ids[0]

    uid_field = dictionary()
    pos = fields[uid_field]
    require(pos + 8 <= boundary(pos) and word(pos) == 31, "unexpected identity format")
    n = word(pos + 4)
    require(n == 33 and pos + 8 + 2 * n <= boundary(pos), "unsupported document ID length")
    text = stream[pos + 8 : pos + 8 + n * 2].decode("utf-16le")
    require(re.fullmatch(r"[a-fA-F0-9]{32}\x00", text), "invalid document property")
    return text[:-1]


def verify_project_pid(path, uid):
    import olefile

    with olefile.OleFileIO(path) as doc:
        require(doc.exists("Sheet6"), "missing root sheet")
        value = document_property(doc.openstream("\x05DocumentSummaryInformation").read())
    require(value.casefold() == uid.casefold(), "PID identity mismatch")


def pilot_evidence(groups, report):
    """Confirm separately supplied PID copies and distinguish the two DXF roles."""
    import ezdxf

    root = groups["1"]
    candidates = list(corpus.files(root))
    (dwg,) = [p for p in candidates if p.suffix.lower() == ".dwg"]
    first = report["references"][report["first_reference"]]
    pids = [p for p in candidates if p.suffix.lower() == ".pid"]
    (source,) = [p for p in candidates if p.suffix.lower() == ".dxf" and p.parent == dwg.parent]
    (derived,) = [p for p in candidates if p.suffix.lower() == ".dxf" and p != source]
    profile = {}
    for role, p in (("source_candidate", source), ("independent_export", derived)):
        drawing = ezdxf.readfile(regular(p))
        profile[role] = {
            "version": drawing.dxfversion,
            "entities": len(drawing.modelspace()),
            "input": sha(p),
            "relative": p.relative_to(root).as_posix(),
        }
    references_dxf = {sha(p) for p in corpus.files(groups["2"]) if p.suffix.lower() == ".dxf"}
    require(
        sha(derived) in references_dxf and sha(source) not in references_dxf, "unverified first DXF roles"
    )
    for p in pids:
        verify_project_pid(p, first["uid"])
    with regular(dwg).open("rb") as f:
        version = f.read(6).decode("ascii")
    require(version == profile["source_candidate"]["version"], "CAD container mismatch")
    return {
        "dwg_container": version,
        "dwg": sha(dwg),
        "dxf": profile,
        "pid": [
            {
                "relative": p.relative_to(root).as_posix(),
                "sha256": sha(p),
                "same_name": p.stem == Path(first["path"]).stem,
            }
            for p in pids
        ],
        "reference": report["first_reference"],
        "version": first["version"],
        "revision": first["revision"],
        "revision_confirmed": False,
        "approved": False,
    }


def catalog(roots, *, previous=None):
    """Create an initial local snapshot without copying any private files."""
    disjoint(roots.values())
    index = {}
    for group, root in roots.items():
        rows = []
        for p in corpus.files(root):
            require(p.stat().st_nlink == 1, "hard-linked catalog entry")
            rows.append({"rel": p.relative_to(root).as_posix(), "size": p.stat().st_size, "sha256": sha(p)})
        index[group] = sorted(rows, key=lambda x: x["rel"].casefold())
    if previous is not None:
        index = retire_pilot_copy(previous, index)
    verify_sources(index, roots)
    return index


def source_text(path):
    """Extract labels from CAD only. Do not consult reference data here."""
    import ezdxf

    doc = ezdxf.readfile(regular(path))
    labels = set()
    for entity in doc.modelspace():
        if entity.dxftype() in ("TEXT", "MTEXT"):
            labels.add(entity.plain_text().strip())
        elif entity.dxftype() == "INSERT":
            labels.update(a.dxf.text.strip() for a in entity.attribs)
    return sorted(labels - {""})


def propose_pairs(frames, refs):
    """Use independent title/number and equipment evidence. Never auto-approve."""
    from collections import defaultdict

    def norm(value):
        return re.sub(r"[\W_]+", "", (value or "")).upper()

    source = {k: tag_keys(v["labels"]) for k, v in frames.items()}
    reference = {k: tag_keys(v["labels"]) for k, v in refs.items()}
    usage = Counter(t for tags in reference.values() for t in tags)
    index = defaultdict(list)
    inverse = {k: [] for k in refs}
    for key, row in refs.items():
        number = norm(row.get("number"))
        if number:
            index[number].append(key)
    result = {}
    for k, row in frames.items():
        title = norm(row.get("title"))
        number = norm(row.get("number"))
        by_number = sorted(index.get(number, []))
        by_title = sorted(
            r for r, item in refs.items() if len(title) >= 4 and title in norm(item.get("title"))
        )
        evidence = {
            r: sorted(t for t in tags & source[k] if usage[t] == 1) for r, tags in reference.items()
        }
        best = max(map(len, evidence.values()), default=0)
        by_tags = sorted(r for r, ts in evidence.items() if best and len(ts) == best)
        found = set(by_number + by_title + by_tags)
        candidate = None
        if len(by_tags) == 1 and by_tags[0] in (by_number or by_title) and best >= 2:
            candidate = by_tags[0]
        issues = []
        if row["kind"] != "process":
            issues.append("exclusion_approval_pending")
            candidate = None
        if not candidate:
            issues.append("ambiguous" if found else "no_match")
        else:
            target = refs[candidate]
            issues.extend(target["issues"])
            comparison = compare_revision(row.get("revision"), target.get("revision"))
            if comparison != "same_label":
                issues.append(comparison)
            if not by_number or len(by_number) != 1:
                issues.append("number_unconfirmed")
            if by_title and candidate not in by_title:
                issues.append("title_conflict")
            inverse[candidate].append(k)
        result[k] = {
            "ref": candidate,
            "numbers": by_number,
            "titles": by_title,
            "tags": by_tags,
            "best_count": best,
            "evidence": {r: evidence[r] for r in sorted(found)},
            "issues": issues,
            "approved": False,
        }
    for keys in inverse.values():
        if len(keys) > 1:
            for k in keys:
                result[k]["issues"].append("multiple_frames")
    return {"sheets": result, "by_reference": inverse, "approved": False}


def frame_records(lock, plan):
    doc = pinned(plan / "sheets.json", lock["plan"])
    rows = {}
    for source in doc["sources"]:
        for row in source["sheets"]:
            key = row["stem"]
            pin = lock["sheets"][key]
            require(
                signature(row["sheet"]) == pin["frame"] and pin["parent"] == source["source_sha256"],
                "frame provenance",
            )
            dxf = plan / "derived" / (key + ".dxf")
            check_input(dxf, {pin["dxf"]}, set(lock["denied"]))
            rows[key] = {**row["sheet"], "parent": pin["parent"], "labels": source_text(dxf)}
            require(sha(dxf) == pin["dxf"], "changed source text")
    require(rows.keys() == lock["sheets"].keys(), "missing sheet")
    return rows


def reference_records(report, root):
    rows = {}
    for key, row in report["references"].items():
        pid = corpus.checked(root / row["path"])
        require(pid.is_relative_to(root) and sha(regular(pid)) == row["pid"], "reference changed")
        if "Data" not in row or "uid" not in row:
            rows[key] = {**row, "labels": [], "title": pid.stem}
            continue
        data = pid.with_name(pid.stem + "_Data.xml")
        check_input(data, {row["Data"]}, set())
        doc = ob.xml_bytes(data.read_bytes())
        require(doc.get("DocUID") == row.get("uid"), "reference document changed")
        labels = {node.get("Name", "").strip() for node in doc.findall("*/IObject")}
        drawing = doc.find("PIDDrawing")
        ids = {
            v
            for n in drawing
            for a, v in n.attrib.items()
            if a in ("DrawingNumber", "DocumentNumber", "DwgNo", "DrawingNo") and v.strip()
        }
        rows[key] = {
            **row,
            "title": doc.get("DocName"),
            "labels": sorted(labels - {""}),
            "number": next(iter(ids)) if len(ids) == 1 else None,
        }
    return rows


def exact_names(folder, expected):
    require(
        {p.name for p in corpus.checked(folder).iterdir()} == set(expected),
        "missing or extra route entries",
    )


def check_resource_set(values, denied):
    require(values and all(v not in denied for v in values.values()), "unexpected reference resource")
    return values


def compare_revision(left, right):
    if not left or not right:
        return "unverified_revision"
    return "same_label" if left.casefold() == right.casefold() else "different_revision"


def companion_names(refs, native, exports):
    """Keep conflicting aliases explicit. Identical names still need content checks."""
    names = {q.casefold(): q for q in exports}
    require(len(names) == len(exports), "ambiguous companion names")
    out = {}
    uses = Counter()
    for k, r in refs.items():
        src = Path(r["path"]).stem.casefold()
        alias = native[r["native"]].casefold()
        options = sorted({names[n] for n in (src, alias) if n in names})
        uses.update(options)
        out[k] = {
            "candidates": options,
            "approved": False,
            "status": "exact" if src in names else "alias" if options else "missing",
        }
    for row in out.values():
        if len(row["candidates"]) > 1 or any(uses[n] > 1 for n in row["candidates"]):
            row["status"] = "ambiguous"
    return out


def check_parent(source, raw):
    """The recorded original must still match its frozen alias and pinned file bytes."""
    key = source["source_sha256"]
    require(key in raw, "unknown parent")
    if "source" in source:
        p = Path(source["source"])
        require(
            p.is_absolute() and p.suffix.lower() == ".dwg" and sha(regular(p)) == key,
            "detached parent source",
        )


def tool_roots(tools):
    exact_names(
        tools, {"pid_convert.exe", "pid193_probe.exe", "seed.pid", "pid-class-map.json", "sym", "pid-fonts"}
    )
    for folder in ("sym", "pid-fonts"):
        allowed = {".sym"} if folder == "sym" else {".otf", ".ttf", ".ttc", ".otc", ".txt", ".md"}
        for file in corpus.files(tools / folder):
            require(file.suffix.lower() in allowed, "unapproved resource type")


def tag_keys(values):
    return {
        re.sub(r"[\W_]+", "", s).upper()
        for s in values
        if isinstance(s, str)
        and len(re.sub(r"[\W_]+", "", s)) >= 4
        and re.search("[0-9]", s)
        and re.search("[A-Za-z]", s)
    }


def companion_review(refs, native, exports):
    rows = companion_names(refs, native, set(exports))
    pool = {k: tag_keys(row["labels"]) for k, row in exports.items()}
    for token, row in rows.items():
        labels = tag_keys(refs[token]["labels"])
        scores = {k: len(labels & tags) for k, tags in pool.items()}
        best = max(scores.values(), default=0)
        leaders = sorted(k for k, v in scores.items() if v and v == best)
        row.update(issues=[], tag_evidence="unverified", best_count=best, tag_leaders=leaders)
        if row["status"] in ("ambiguous", "missing"):
            row["issues"].append(row["status"])
            continue
        (name,) = row["candidates"]
        row["issues"].extend(exports[name]["issues"])
        if len(leaders) == 1 and leaders[0] == name:
            row["tag_evidence"] = "unique"
        elif not leaders:
            row["issues"].append("no_tag_evidence")
        elif name in leaders:
            row["tag_evidence"] = "ambiguous"
            row["issues"].append("tag_tie")
        else:
            row["tag_evidence"] = "conflict"
            row["issues"].append("tag_conflict")
    return rows


def export_index(root, native, refs):
    import fitz

    assets = list(corpus.files(root))
    source_dirs = {p.parent for p in assets if p.suffix.lower() == ".dwg"}
    dxfs = {p.stem: p for p in assets if p.suffix.lower() == ".dxf"}
    pdfs = {p.stem: p for p in assets if p.suffix.lower() == ".pdf" and p.parent not in source_dirs}
    require(len(dxfs) == 94 and dxfs.keys() == pdfs.keys(), "missing reference export")
    aliases = {sha(regular(p)): p.stem for p in corpus.files(native) if p.suffix.lower() == ".pid"}
    require(len(aliases) == 94, "duplicate native PID")
    exports = {}
    for label, p in dxfs.items():
        pdf = pdfs[label]
        row = {"dxf": sha(p), "pdf": sha(pdf), "labels": [], "issues": []}
        exports[label] = row
        if not p.stat().st_size:
            row["issues"].append("empty_dxf")
        else:
            try:
                row["labels"] = source_text(p)
            except (ValueError, OSError, UnicodeError):
                row["issues"].append("unreadable_dxf")
        try:
            with fitz.open(pdf) as doc:
                require(
                    doc.is_pdf and len(doc) == 1 and not doc.needs_pass and not doc.is_repaired,
                    "bad reference PDF",
                )
                pix = doc[0].get_pixmap(matrix=fitz.Matrix(0.65, 0.65), alpha=False)
                require(not pix.is_unicolor, "empty reference PDF")
                row["pixel_digest"] = hashlib.sha256(pix.samples).hexdigest()
                row["pdf_words"] = sorted(w[4] for w in doc[0].get_text("words"))
        except (ValueError, RuntimeError, OSError, fitz.FileDataError):
            row["issues"].append("unreadable_pdf")
    return {"artifacts": exports, "companion": companion_review(refs, aliases, exports)}


def live_records(data):
    """A retired PSM copy (bit 15) is never a live drawing or attribute."""
    import struct

    require(len(data) >= 8, "short record stream")
    at = 8
    while at < len(data):
        require(at + 6 <= len(data), "short record envelope")
        kind, size = struct.unpack_from("<HI", data, at)
        at += 6
        require(at + size <= len(data), "short record body")
        if not kind & 0x8000:
            yield kind & 0x3FFF, data[at : at + size]
        at += size


def attribute_identity(row):
    """Extract only the explicitly framed ModelID and DrawingID text fields."""
    import struct

    if len(row) < 26:
        return None
    tag, length = struct.unpack_from("<HH", row, 20)
    if tag or length < 6 or row[24] or length + 20 > len(row) or row[19 + length]:
        return None
    oid = int.from_bytes(row[12:16], "little")
    at, values = 20 + length, {}
    while at + 4 <= len(row):
        kind, n = struct.unpack_from("<HH", row, at)
        if n < 6 or at + n > len(row) or kind not in (0x8010, 3, 11):
            break
        if kind == 0x8010:
            field = row[at + 5 : at + n]
            name, sep, value = field.partition(b"\0")
            if name in (b"ModelID", b"DrawingID"):
                require(
                    name not in values and sep and value.endswith(b"\0") and b"\0" not in value[:-1],
                    "invalid or duplicate binding attribute",
                )
                values[name] = value[:-1].decode("ascii")
        at += n
    if not values:
        return None
    return oid, values.get(b"ModelID", ""), values.get(b"DrawingID", "")


def carries_identity(name, raw):
    """Only property-bearing root clusters participate in the GraphicOID join."""
    return name == "Unclustered Dynamic Attributes" or (
        bool(re.fullmatch(r"PSMcluster[0-9]+", name)) and (b"ModelID\0" in raw or b"DrawingID\0" in raw)
    )


def native_bindings(path, data):
    """Count exact native identities without inferring topology or treating a missing row as corruption."""
    from collections import defaultdict

    import olefile

    owners = defaultdict(list)
    live = Counter()
    with olefile.OleFileIO(regular(path)) as doc:
        for stream in doc.listdir():
            if len(stream) != 1 or not re.fullmatch(r"Sheet[0-9]+", stream[0]):
                continue
            for _, payload in live_records(doc.openstream(stream).read()):
                if len(payload) >= 4:
                    live[int.from_bytes(payload[:4], "little")] += 1
        # Root PSM clusters can carry additional FreeFormAttrSet rows. Nested
        # JSite streams have a separate identity space and are never pooled here.
        for stream in doc.listdir():
            if len(stream) != 1 or not (
                stream[0] == "Unclustered Dynamic Attributes"
                or re.fullmatch(r"PSMcluster[0-9]+", stream[0])
            ):
                continue
            raw = doc.openstream(stream).read()
            if not carries_identity(stream[0], raw):
                continue
            for kind, payload in live_records(raw):
                if kind == 0x89:
                    row = attribute_identity(payload)
                    if row:
                        owners[row[0]].append(row)
    counts = Counter()
    unresolved = {}
    for oid, model, rid in data["links"].values():
        rows = owners.get(oid, [])
        if live[oid] != 1:
            state = "graphic_unverified"
        elif not rows:
            state = "attribute_unverified"
        elif rows == [(oid, model, rid)]:
            state = "confirmed"
        elif len(rows) != 1:
            state = "ambiguous"
        elif rows[0][2] == rid:
            state = "model_diff"
        else:
            state = "representation_diff"
        counts[state] += 1
        if state != "confirmed":
            unresolved[rid] = [state, oid, model, rows]
    require(sum(counts.values()) == len(data["links"]) and counts, "empty binding check")
    return {"counts": dict(counts), "unresolved": unresolved}


def binding_explanations(data, unresolved):
    """Report adjacent model owners separately. Connectivity never licenses an ID remap."""
    from collections import defaultdict

    edges = defaultdict(list)
    for (role, a, b), rel_id in data["edges"].items():
        if role not in ("DrawingItems", "DwgRepresentationComposition"):
            edges[frozenset((a, b))].append([role, a, b, rel_id])
    counts = Counter()
    relations = {}
    for rid, (reason, _, expected, rows) in unresolved.items():
        if reason == "model_diff":
            observed = rows[0][1]
            related = edges.get(frozenset((expected, observed)), [])
            if observed not in data["kinds"]:
                reason = "owner_outside_document"
            elif related:
                reason = "related_owner"
                relations[rid] = sorted(related)
            else:
                reason = "unrelated_owner"
        counts[reason] += 1
    return {"counts": dict(counts), "relations": relations}


def binding_review(report, root):
    result = {}
    for k, r in report["references"].items():
        path = regular(root / r["path"])
        require(path.is_relative_to(root) and sha(path) == r["pid"], "reference PID drift")
        xml = regular(path.with_name(path.stem + "_Data.xml"))
        require(sha(xml) == r["Data"], "reference XML drift")
        data = pair.data_xml(xml, native=True)
        verify_project_pid(path, data["header"]["DocUID"])
        result[k] = native_bindings(path, data)
        result[k]["explanations"] = binding_explanations(data, result[k]["unresolved"])
        require(sha(path) == r["pid"] and sha(xml) == r["Data"], "reference changed during inspection")
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    cmds = parser.add_subparsers(dest="action", required=True)
    for action in ("catalog", "freeze", "generate", "verify", "references", "pair", "bindings"):
        p = cmds.add_parser(action)
        p.add_argument("--out", type=Path, required=True)
        if action == "catalog":
            p.add_argument(
                "--retire-copy-from",
                type=Path,
                help="Original eight-item pilot catalog, after confirmed copy removal",
            )
            p.add_argument("--previous-sha", help="External digest of that original catalog")
            for k in ("sq1", "sq2", "sq3"):
                p.add_argument("--" + k, type=Path, required=True)
        if action in ("freeze", "references", "pair", "bindings"):
            for k in ("index", "sq1", "sq2", "sq3"):
                p.add_argument("--" + k, type=Path, required=True)
            p.add_argument("--index-sha", required=True)
        if action not in ("references", "catalog", "pair", "bindings"):
            p.add_argument("--tools", type=Path, required=True)
        if action in ("freeze", "generate", "pair"):
            p.add_argument("--plan", type=Path, required=True)
        if action in ("references", "pair"):
            p.add_argument("--native", type=Path, required=True)
        if action == "freeze":
            p.add_argument("--plan-sha", required=True)
            p.add_argument("--resources", type=Path, required=True)
            p.add_argument("--resources-sha", required=True)
        if action in ("generate", "verify", "pair"):
            p.add_argument("--lock", type=Path, required=True)
            p.add_argument("--lock-sha", required=True)
        if action == "generate":
            p.add_argument("--pilot", type=Path, required=True)
            p.add_argument("--jobs", type=int, default=1)
        if action == "verify":
            p.add_argument("--runs", type=Path, required=True)
            p.add_argument("--runs-sha", required=True)
    args = parser.parse_args(argv)
    try:
        out = corpus.checked(args.out)
        require(not out.exists(), "existing destination")
        for name, path in vars(args).items():
            if name != "out" and isinstance(path, Path):
                disjoint([path, out])
                setattr(args, name, corpus.checked(path))
        if args.action in ("freeze", "catalog", "references", "pair"):
            for parent in (args.sq1, args.sq2, args.sq3):
                require(not out.is_relative_to(parent), "output inside corpus")
        if args.action == "catalog":
            require(
                bool(args.retire_copy_from) == bool(args.previous_sha),
                "both previous snapshot and digest required",
            )
            old = pinned(args.retire_copy_from, args.previous_sha) if args.retire_copy_from else None
            save(out, catalog({"1": args.sq1, "2": args.sq2, "3": args.sq3}, previous=old))
            return 0
        if args.action == "pair":
            lock = pinned(args.lock, args.lock_sha)
            index = pinned(args.index, args.index_sha)
            require(signature(index) == lock["catalog"], "unrelated source inventory")
            groups = {"1": args.sq1, "2": args.sq2, "3": args.sq3}
            verify_sources(index, groups)
            frames = frame_records(lock, args.plan)
            report = references(index, groups, set(lock["historical"]))
            report["references"] = native_inventory(args.native, report["references"])
            refs = reference_records(report, groups["2"])
            companions = export_index(groups["2"], args.native, refs)
            for k, v in refs.items():
                v["issues"] = sorted(set(v["issues"] + companions["companion"][k]["issues"]))
            mapping = propose_pairs(frames, refs)
            verify_sources(index, groups)
            save(out, {"frames": frames, "references": refs, "candidates": mapping, "exports": companions})
            print(
                "frames",
                len(frames),
                "references",
                len(refs),
                "proposed",
                sum(bool(r["ref"]) for r in mapping["sheets"].values()),
                "approval pending",
            )
            return 1
        if args.action in ("freeze", "references", "bindings"):
            index = pinned(args.index, args.index_sha)
            groups = {"1": args.sq1, "2": args.sq2, "3": args.sq3}
            if args.action == "bindings":
                verify_sources(index, groups)
                report = references(index, groups, {"R024"})
                values = binding_review(report, groups["2"])
                verify_sources(index, groups)
                counts = sum((Counter(v["counts"]) for v in values.values()), Counter())
                save(out, {"documents": values, "counts": dict(counts), "approved": False})
                print(
                    "reference documents",
                    len(values),
                    "links",
                    sum(counts.values()),
                    "confirmed",
                    counts["confirmed"],
                )
                return int(
                    sum(counts.values()) != counts["confirmed"]
                    or any(r["issues"] for r in report["references"].values())
                )
            if args.action == "references":
                verify_sources(index, groups)
                report = references(index, groups, {"R024"})
                report["references"] = native_inventory(args.native, report["references"])
                report["pilot"] = pilot_evidence(groups, report)
                verify_sources(index, groups)
                save(out, report)
                flagged = sum(bool(r["issues"]) for r in report["references"].values())
                print(
                    "references",
                    len(report["references"]),
                    "flagged",
                    flagged,
                    "empty DXF",
                    len(report["empty_dxf"]),
                )
                return int(bool(flagged or report["empty_dxf"]))
            lock = freeze(index, groups, args.plan / "sheets.json", args.plan_sha, {"R024"})
            lock["candidate"] = candidate(args.tools)
            require(
                pinned(args.resources, args.resources_sha) == lock["candidate"],
                "no independently pinned resources",
            )
            expected_inputs(lock)
            save(out, lock)
            print("reserved", len(lock["reserved"]), "blind certification pending")
            return 0
        lock = pinned(args.lock, args.lock_sha)
        require(lock["contract"] == "issue282-1", "unexpected freeze version")
        if args.action == "generate":
            generate(lock, args.plan, args.pilot, args.tools, out, args.jobs)
            return int(any(load(p)["rc"] for p in out.glob("r*/*/*/receipt.json")))
        report = audit(lock, args.runs, args.runs_sha, args.tools)
        save(out, report)
        c = report["comparison"]
        print(
            "attempts",
            c["attempts"],
            "unstable",
            len(c["unstable"]),
            "cross-format",
            len(c["cross_format"]),
            "issues",
            len(c["issues"]),
        )
        return int(bool(c["unstable"] or c["cross_format"] or c["issues"]))
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        BadZipFile,
        ElementTree.ParseError,
        expat.ExpatError,
        RuntimeError,
    ) as e:
        print("invalid evidence or environment:", type(e).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
