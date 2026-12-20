"""Issue 265. Offline audit of same-source DWG / derived DXF exports.

No project names, paths, drawing numbers or customer files belong in the public report.
"""

import argparse
import hashlib
import os
import platform
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import verify_sheet_trials as trials_lib
from artifact_pid_diff import first_byte, probe

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "docs/handoff/issue-193"))
import pair193 as pair  # noqa: E402  (shared offline checker outside the scripts package)

SUFFIXES = trials_lib.SUFFIXES
sha = trials_lib.digest
# Historical alias -> (recovered stem, model-space entities, /Sheet6 bytes, binding count).
# Do not infer identity by subtracting one from a whole source's sheet numbers.
HISTORY = {
    "F01-S001": ("F01", 1096, 118066, 117),
    "F02-S021": ("F02-S021", 1375, 542731, 213),
    "F02-S026": ("F02-S026", 1128, 527876, 144),
    "F02-S029A": ("F02-S029", 1108, 146475, 213),
    "F04-S017": ("F04-S017", 1220, 87834, 79),
    "F04-S018": ("F04-S018", 3738, 315300, 506),
    "F04-S022": ("F04-S022", 2655, 249867, 301),
    "F04-S023": ("F04-S023", 973, 80926, 283),
    "F04-S029": ("F04-S028", 2115, 179377, 259),
    "F04-S048": ("F04-S048", 2055, 154535, 341),
}
CONTROL = "F03-S003"
SKIPS = ("F02-S011", "F02-S012", "F02-S013")
FAILED = "F04-S001"
CASES = tuple(x[0] for x in HISTORY.values()) + (CONTROL, *SKIPS, FAILED)
MODES = ("project", "default")
ROUNDS = ("r1", "r2")
FORMATS = ("dwg", "dxf")
HISTORIC_PDF = {"F02-S026", "F04-S022"}


# The trusted baseline comes from the independent, private freeze record.
# Raw engineering and resource digests must not be committed to this repository.
def trusted_pins():
    source = Path(os.environ["PID265_PINS"])
    need(
        source.is_absolute() and not source.resolve().is_relative_to(ROOT),
        "private pin file must be outside the checkout",
    )
    return read(regular(source))


XML_CHECK = ROOT / "scripts/sppid/xml_spec_check.py"


def need(ok, reason):
    if not ok:
        raise ValueError(reason)


def read(path):
    return pair.readjson(path.read_bytes().decode("utf-8-sig"))


def save(path, value):
    with path.open("x", encoding="utf8", newline="\n") as stream:
        stream.write(pair.compact(value) + "\n")


def regular(path):
    need(
        path.is_file()
        and not path.is_symlink()
        and path.stat().st_size > 0
        and path.stat().st_nlink == 1,
        "missing, linked or empty file",
    )
    return path


def check_files(folder, stem, receipt):
    expected = {stem + suffix for suffix in SUFFIXES}
    need(
        not folder.is_symlink() and {f.name for f in folder.iterdir()} == expected,
        "incorrect five-file bundle",
    )
    hashes = {n: sha(regular(folder / n)) for n in sorted(expected)}
    need(hashes == receipt, "receipt digest mismatch")
    return hashes


def trials():
    for mode in MODES:
        for round_id in ROUNDS:
            for stem in CASES:
                for ext in FORMATS:
                    yield mode, round_id, stem, ext


def safe_dir(path):
    p = path.absolute()
    need(
        os.name != "nt" or (p.drive.upper() not in ("C:", "") and not p.drive.startswith("\\")),
        "requires a non-system local drive",
    )
    for child in (p, *p.parents):
        need(
            not child.is_symlink() and not getattr(child, "is_junction", lambda: False)(),
            "linked evidence directory",
        )
    return p.resolve()


def resources(f):
    pins_path = Path(os.environ["PID265_PINS"]).resolve()
    need(not pins_path.is_relative_to(f), "pins must be independent of frozen files")
    cand = read(f / "candidate.json")
    values = {
        key: sha(regular(f / name))
        for key, name in (
            ("exe", "pid_convert.exe"),
            ("probe", "pid193_probe.exe"),
            ("template", "seed.pid"),
            ("plan", "sheets.json"),
            ("originals", "source.json"),
            ("map", "pid-class-map.json"),
        )
    }
    for k, name in (("fonts", "pid-fonts"), ("symbols", "sym")):
        folder = safe_dir(f / name)
        need(
            not any(
                p.is_symlink() or getattr(p, "is_junction", lambda: False)()
                for p in folder.rglob("*")
            ),
            "linked resource",
        )
        values[k] = pair.snapshot_dir(folder)
    for k in ("exe", "probe", "template", "fonts", "symbols", "plan"):
        need(cand[k] == values[k], "candidate mismatch " + k)
    need(values == trusted_pins(), "wrong audit baseline")
    return values


def input_index(f):
    sheet_doc = read(f / "sheets.json")
    source_doc = read(f / "source.json")
    original = {s["sha256"] for s in source_doc["originals"] if s["path"].lower().endswith(".dwg")}
    sources = sheet_doc["sources"]
    need(
        len(original) == len(sources) == 4 and original == {s["source_sha256"] for s in sources},
        "wrong source inventory",
    )
    rows = {}
    for i, (src, count) in enumerate(zip(sources, (1, 31, 11, 61)), 1):
        need(len(src["sheets"]) == count, "incomplete source group")
        for j, row in enumerate(src["sheets"], 1):
            stem = "F01" if i == 1 else f"F{i:02}-S{j:03}"
            need(row["stem"] == stem and row["included"] is True, "incorrect source or sheet order")
            s = row["sheet"]
            rows[stem] = {
                "dwg": row["sha256"],
                "dxf": row["dxf_sha256"],
                "parent": src["source_sha256"],
                "entities": len(s["handles"]),
                "kind": s["kind"],
                "frame": hashlib.sha256(pair.compact(s).encode()).hexdigest(),
            }
    need(
        len(rows) == 104 and all(len({r[k] for r in rows.values()}) == 104 for k in FORMATS),
        "duplicate or missing sheet",
    )
    for stem, count, _, _ in HISTORY.values():
        need(rows[stem]["entities"] == count and rows[stem]["kind"] == "process", "identity drift")
    need(
        rows[CONTROL]["entities"] == 1027
        and rows[CONTROL]["kind"] == "process"
        and all(rows[s]["kind"] == "balance" for s in SKIPS)
        and rows[FAILED]["kind"] == "legend",
        "wrong control or exception",
    )
    return rows


def environment(tmp, f):
    tmp = safe_dir(tmp)
    tmp.mkdir(exist_ok=False, parents=True)
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.upper().startswith(("OCS_PID_", "PID_PLOT_", "SPPID_", "PID_SYMBOL_"))
    }
    for key in (
        "TEMP",
        "TMP",
        "TMPDIR",
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CACHE_HOME",
        "CRASHDUMP_DIR",
        "MPLCONFIGDIR",
    ):
        env[key] = str(tmp)
    env.update(
        RUST_MIN_STACK="67108864",
        RAYON_NUM_THREADS="1",
        OMP_NUM_THREADS="1",
        PID_PLOT_FONTS=str(f / "pid-fonts"),
        PYTHONDONTWRITEBYTECODE="1",
    )
    return env


def execute(cmd, cwd, env, log):
    with log.open("xb") as output:
        result = subprocess.run(
            cmd, cwd=cwd, env=env, stdout=output, stderr=subprocess.STDOUT, timeout=300, check=False
        )
    return result.returncode


def flags(mode, f):
    common = ["--plant", "P01", "--seed-pid", f / "seed.pid", "--verify-plot"]
    if mode == "project":
        common.extend(["--sym-dir", f / "sym", "--class-map", f / "pid-class-map.json"])
    return common


def options(mode, f):
    return [p.name if isinstance(p, Path) else p for p in flags(mode, f)]


def tool_hash(path):
    # Portable across checkouts with different git line-ending filters.
    return hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()


def local_environment():
    """Include Windows font fallbacks when available. Never copy or change them."""
    paths = {}
    if os.name == "nt":
        paths["windows"] = Path(os.environ["WINDIR"]) / "Fonts"
        if "PID265_REFERENCE_FONTS" in os.environ:
            paths["reference"] = Path(os.environ["PID265_REFERENCE_FONTS"])
        cargo = Path(os.environ.get("CARGO_HOME", str(Path.home() / ".cargo"))) / "git/checkouts"
        for i, folder in enumerate(sorted(cargo.glob("pid-parse-*/fdb16db/test-file/fonts"))):
            paths[f"plot{i}"] = folder
    result = {}
    for k, folder in paths.items():
        if not folder.exists():
            result[k] = None
            continue
        files = [
            (p.name, sha(p))
            for p in sorted(folder.iterdir())
            if p.is_file() and p.suffix.lower() in (".ttf", ".ttc", ".otf", ".otc")
        ]
        result[k] = {
            "count": len(files),
            "sha256": hashlib.sha256(pair.compact(files).encode()).hexdigest(),
        }
    return result


def check_tools():
    import fitz
    import olefile
    from PIL import __version__ as pillow_version

    base = Path(__file__).parent
    files = [
        XML_CHECK,
        base / "corpus_index.py",
        ROOT / "assets/pid-publish-spec.json",
        Path(pair.__file__),
        Path(trials_lib.__file__),
        base / "artifact_pid_diff.py",
    ]
    return {p.name: tool_hash(p) for p in files} | {
        "fallback_fonts": local_environment(),
        "python": platform.python_version(),
        "olefile": olefile.__version__,
        "pymupdf": fitz.VersionBind,
        "pillow": pillow_version,
    }


def run_one(key, root, f, index, pins):
    mode, round_id, stem, ext = key
    dest = root.joinpath(*key)
    dest.mkdir(parents=True, exist_ok=False)
    env = environment(dest / "tmp", f)
    source = root / "inputs" / (stem + "." + ext)
    local = dest / source.name
    shutil.copyfile(source, local)
    need(
        sha(local) == index[stem][ext] and sha(f / "pid_convert.exe") == pins["exe"], "input drift"
    )
    out = dest / "out"
    cmd = [
        f / "pid_convert.exe",
        local,
        "--out",
        out,
        "--summary-json",
        dest / "summary.json",
        *flags(mode, f),
    ]
    code = execute(cmd, dest, env, dest / "convert.log")
    need(sha(local) == index[stem][ext], "source changed")
    summary = read(dest / "summary.json")
    receipt = {
        "key": key,
        "rc": code,
        "input": sha(local),
        "candidate": pins,
        "summary": sha(dest / "summary.json"),
        "log": sha(dest / "convert.log"),
        "options": options(mode, f),
    }
    if code:
        need(
            code == 1
            and not summary.get("files_sha256")
            and summary["files_failed"] == 1
            and summary["files_converted"] == 0
            and summary["errors"]
            and (not out.exists() or not list(out.iterdir())),
            "unverified failure",
        )
    else:
        receipt["files"] = check_files(out, stem, summary["files_sha256"])
        rc = execute(
            [sys.executable, "-B", XML_CHECK, "--plant", "P01", out], dest, env, dest / "strict.log"
        )
        need(
            rc == 0
            and (dest / "strict.log").read_text(encoding="utf-8-sig").strip()
            == "checked 2 file(s), 0 violation(s)",
            "XML failed",
        )
        receipt["xml"] = sha(dest / "strict.log")
    save(dest / "receipt.json", receipt)
    print("/".join(key), code, flush=True)
    return "/".join(key), sha(dest / "receipt.json")


def collect(args):
    f, root, plan = map(safe_dir, (args.frozen, args.root, args.plan))
    need(not root.exists(), "new output directory required")
    pins = resources(f)
    need(sha(plan / "sheets.json") == pins["plan"], "plan mismatch")
    index = input_index(f)
    tools = check_tools()
    for sub in ("drawings", "derived"):
        safe_dir(plan / sub)
    for p in (f, plan):
        need(not root.is_relative_to(p) and not p.is_relative_to(root), "overlap")
    need(args.jobs >= 1, "positive job count required")
    root.mkdir(exist_ok=False)
    (root / "inputs").mkdir()
    for stem, row in index.items():
        for ext, folder in zip(FORMATS, ("drawings", "derived")):
            path = plan / folder / (stem + "." + ext)
            need(sha(regular(path)) == row[ext], "corrupt frame")
            if stem in CASES:
                shutil.copyfile(path, root / "inputs" / path.name)
    for source in read(f / "sheets.json")["sources"]:
        need(sha(Path(source["source"])) == source["source_sha256"], "source DWG changed")
    with ThreadPoolExecutor(max_workers=args.jobs) as workers:
        receipts = dict(workers.map(lambda key: run_one(key, root, f, index, pins), trials()))
    for source in read(f / "sheets.json")["sources"]:
        need(
            sha(Path(source["source"])) == source["source_sha256"],
            "source changed during collection",
        )
    need(pins == resources(f) and tools == check_tools(), "resources or tools changed")
    save(
        root / "manifest.json",
        {
            "pins": pins,
            "inputs": index,
            "receipts": receipts,
            "tools": tools,
            "collector": tool_hash(Path(__file__)),
        },
    )
    print("manifest", sha(root / "manifest.json"))


def check_receipt(dest, key, pinned, index, f):
    mode, _, stem, ext = key
    safe_dir(dest)
    receipt = read(regular(dest / "receipt.json"))
    need(
        tuple(receipt["key"]) == key
        and receipt["candidate"] == pinned
        and receipt["options"] == options(mode, f),
        "wrong route, resources or trial identity",
    )
    need(
        sha(regular(dest / (stem + "." + ext))) == receipt["input"] == index[stem][ext],
        "wrong input or format",
    )
    for k, filename in (("summary", "summary.json"), ("log", "convert.log")):
        need(sha(regular(dest / filename)) == receipt[k], "report changed")
    summary = read(dest / "summary.json")
    out = safe_dir(dest / "out")
    need(type(receipt["rc"]) is int, "bad status")
    if receipt["rc"]:
        need(
            receipt["rc"] == 1
            and not summary["files_sha256"]
            and summary["files_failed"] == 1
            and summary["files_converted"] == 0
            and len(summary["errors"]) == 1
            and "no face draws" in summary["errors"][0]
            and not summary["sheets"]
            and "files" not in receipt
            and not list(out.iterdir()),
            "unexpected or partial failure",
        )
        return None
    hashes = check_files(out, stem, receipt["files"])
    need(
        hashes == summary["files_sha256"]
        and set(summary["checks_by_sheet"]) == {stem}
        and all(
            summary["checks_by_sheet"][stem].get(k) == "passed" for k in ("strict_vendor", "plot")
        ),
        "bundle not verified",
    )
    log = regular(dest / "strict.log")
    need(
        sha(log) == receipt["xml"]
        and log.read_text(encoding="utf-8-sig").strip() == "checked 2 file(s), 0 violation(s)",
        "missing XML result",
    )
    return hashes


def read_back(dest, stem, f, env):
    out = dest / "out"
    xml = pair.data_xml(out / (stem + "_Data.xml"))
    pair.check_meta(out / (stem + "_Meta.xml"), xml, stem)
    cv = read(out / (stem + "_Coverage.json"))
    sm = read(dest / "summary.json")
    need(
        (cv["drawing_name"], cv["plant"], cv["doc_uid"]) == (stem, "P01", xml["header"]["DocUID"])
        and xml["header"]["Plant"] == "P01"
        and xml["header"]["DocName"] == stem,
        "wrong document",
    )
    pair.verify_counts(xml, cv, sm, out / (stem + ".pidplot.pdf"))
    checked = pair.run_tool(
        [sys.executable, "-B", XML_CHECK, "--plant", "P01", out], env, env["TEMP"]
    )
    need(checked.strip() == b"checked 2 file(s), 0 violation(s)", "XML recheck failed")
    pid = pair.binary_probe(out / (stem + ".pid"), xml, f / "pid193_probe.exe", env)
    need(
        not pid["extra_model_links"]
        and pid["links"] == cv["pid_verification"]["xml_rep_count"] > 0,
        "incomplete graphic binding",
    )
    need(
        isinstance(cv["skipped_items"], list)
        and sm["strict_pairs_checked"] == sm["plots_checked"] == 1,
        "invalid skip list or missing checks",
    )
    return {
        "count": pid["links"],
        "bindings": pid["uda"],
        "geometry": pid["geometry"],
        "bound": {link[0] for link in xml["links"].values()},
        "skip": len(cv["skipped_items"]),
        "title": cv.get("title_block"),
        "unmapped": sm["variant_resolution"]["unmapped_class_variant"],
    }


def changed_lines(left, right):
    a, b = left.splitlines(), right.splitlines()
    need(len(a) == len(b), "PDF line count drift")
    changes = []
    for i, (x, y) in enumerate(zip(a, b)):
        if x == y:
            continue
        p, q = x.split(), y.split()
        need(
            len(p) == len(q) == 7 and p[-1] == q[-1] == b"Tm" and p[4:6] == q[4:6],
            "non-direction PDF operator changed",
        )
        vals = [(j, float(p[j]), float(q[j])) for j in range(4) if p[j] != q[j]]
        need(vals and all(abs(u - v) <= 1e-14 for _, u, v in vals), "unexpected Tm change")
        changes.append({"line": i + 1, "args": vals})
    return changes


def check_xref(doc, idx, path):
    """Resolve direct and compressed entries in this candidate's PDF cross-reference stream."""
    widths = doc.xref_get_key(idx, "W")[1]
    data = doc.xref_stream(idx)
    size = doc.xref_length()
    need(
        widths == "[1 3 2]"
        and len(data) == size * 6
        and doc.xref_get_key(idx, "Index")[1] == f"[0 {size}]",
        "unknown xref layout",
    )
    raw = path.read_bytes()
    tables = {}
    for number in range(1, size):
        entry = data[6 * number : 6 * number + 6]
        where = int.from_bytes(entry[1:4], "big")
        sub = int.from_bytes(entry[4:], "big")
        if entry[0] == 1:
            need(raw.startswith(f"{number} {sub} obj".encode(), where), "invalid direct PDF offset")
        elif entry[0] == 2:
            if where not in tables:
                need(doc.xref_get_key(where, "Type")[1] == "/ObjStm", "invalid object stream")
                count = int(doc.xref_get_key(where, "N")[1])
                first = int(doc.xref_get_key(where, "First")[1])
                objects = doc.xref_stream(where)
                fields = list(map(int, objects[:first].split()))
                need(
                    len(fields) == 2 * count
                    and all(0 <= offset < len(objects) - first for offset in fields[1::2]),
                    "bad compressed object table",
                )
                tables[where] = fields[::2]
            need(
                sub < len(tables[where]) and tables[where][sub] == number,
                "wrong compressed PDF object index",
            )
        else:
            need(entry[0] == 0, "unknown PDF xref type")
    marker = int(raw.rsplit(b"startxref", 1)[1].split()[0])
    need(raw.startswith(f"{idx} 0 obj".encode(), marker), "wrong XRef start")


def pdf_delta(paths):
    import fitz
    from PIL import Image, ImageChops

    with fitz.open(paths[0]) as a, fitz.open(paths[1]) as b:
        for doc in (a, b):
            need(
                doc.is_pdf and not doc.needs_pass and not doc.is_repaired and len(doc) == 1,
                "single intact PDF required",
            )
        pages = [a[0], b[0]]
        need(
            pages[0].rect == pages[1].rect
            and pages[0].mediabox == pages[1].mediabox
            and pages[0].rotation == pages[1].rotation,
            "PDF page mismatch",
        )
        size = pages[0].rect
        scale = 3000 / max(size.width, size.height)
        images = []
        for page in pages:
            pix = page.get_pixmap(
                matrix=fitz.Matrix(scale, scale), colorspace=fitz.csRGB, alpha=False, annots=False
            )
            img = Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
            need(img.convert("L").getextrema()[0] < 245, "blank PDF")
            images.append(img)
        channels = ImageChops.difference(*images).split()
        peak = ImageChops.lighter(ImageChops.lighter(channels[0], channels[1]), channels[2])
        result = {
            "pt": list(size),
            "px": list(peak.size),
            "changed": sum(peak.histogram()[1:]),
            "bbox": peak.getbbox(),
            "objects": [],
        }
        need(a.xref_length() == b.xref_length(), "xref count changed")
        for idx in range(1, a.xref_length()):
            objs = [doc.xref_object(idx) for doc in (a, b)]
            raw = [doc.xref_stream_raw(idx) for doc in (a, b)]
            if objs[0] == objs[1] and raw[0] == raw[1]:
                continue
            need(all(raw), "unexpected non-stream difference")
            for doc, stream in zip((a, b), raw):
                need(int(doc.xref_get_key(idx, "Length")[1]) == len(stream), "invalid PDF length")
            for k in set(a.xref_get_keys(idx)) | set(b.xref_get_keys(idx)):
                if k != "Length":
                    need(a.xref_get_key(idx, k) == b.xref_get_key(idx, k), "PDF dictionary drift")
            decoded = [doc.xref_stream(idx) for doc in (a, b)]
            change = {
                "xref": idx,
                "raw_first": first_byte(*raw),
                "compressed": list(map(len, raw)),
                "decoded_first": first_byte(*decoded),
            }
            if all(idx in p.get_contents() for p in pages):
                change["tm"] = changed_lines(*decoded)
            else:
                need(
                    all(doc.xref_get_key(idx, "Type")[1] == "/XRef" for doc in (a, b)),
                    "other PDF object changed",
                )
                for doc, file in zip((a, b), paths):
                    check_xref(doc, idx, file)
                change["xref_table"] = True
            result["objects"].append(change)
        return result


def coverage_delta(left, right):
    a, b = read(left), read(right)
    sizes = [obj["pid_verification"].pop("b_level_pdf_bytes") for obj in (a, b)]
    need(pair.compact(a) == pair.compact(b), "other Coverage fields changed")
    return sizes


def graphic_changes(states, pid):
    """Require the independent decoder and CFB records to agree on every changed OID."""
    by_id = []
    for state in states:
        groups = {}
        for g in state["geometry"]:
            groups.setdefault(tuple(g[:3]), []).append(g[3:])
        by_id.append(groups)
    left, right = by_id
    changed = {
        key
        for key in left.keys() | right.keys()
        if pair.compact(left.get(key)) != pair.compact(right.get(key))
    }
    recorded = set()
    for stream in pid["streams"]:
        for rec in stream.get("records", []):
            kind = {0x84: "POLY", 0x4D: "TEXT"}.get(rec["type"] & 0x3FFF)
            key = ("Sheet6", rec["oid"], kind)
            if key not in changed or key in recorded:
                return False
            if len(left.get(key, [])) != 1 or len(right.get(key, [])) != 1:
                return False
            rec["bound"] = rec["oid"] in states[0]["bound"]
            recorded.add(key)
            for field in rec["fields"]:
                name = field["name"]
                for group, side in zip(by_id, ("left", "right")):
                    attrs = group[key][0]
                    if kind == "POLY":
                        vertex = int(name.split("[")[1].split("]")[0])
                        if attrs[0][vertex][int(name.endswith(".y"))] != field[side]:
                            return False
                    elif kind == "TEXT" and name == "direction.cos" and attrs[6] != field[side]:
                        return False
    return recorded == changed


def validate_layout(root, expected):
    """The trial directory is part of the evidence. No duplicate trials or other roots."""
    actual = set()
    for mode in root.iterdir():
        if mode.name in ("manifest.json", "inputs"):
            continue
        need(mode.name in MODES, "unknown resource directory")
        for rd in safe_dir(mode).iterdir():
            need(rd.name in ROUNDS, "unknown round")
            for case in safe_dir(rd).iterdir():
                need(case.name in CASES, "unknown sheet")
                for route in safe_dir(case).iterdir():
                    need(route.name in FORMATS and safe_dir(route).is_dir(), "invalid input route")
                    actual.add(route.relative_to(root).as_posix())
    need(actual == expected, "incomplete trial tree")
    files = {stem + "." + ext for stem in CASES for ext in FORMATS}
    need({p.name for p in safe_dir(root / "inputs").iterdir()} == files, "wrong input set")


def compare(pair_dirs, stem, reads):
    files = {}
    for suffix in SUFFIXES:
        raw = [(p / "out" / (stem + suffix)).read_bytes() for p in pair_dirs]
        files[suffix] = {"first": first_byte(*raw), "sizes": list(map(len, raw))}
    changed = [s for s in SUFFIXES if files[s]["first"] is not None]

    def paths(suffix):
        return [p / "out" / (stem + suffix) for p in pair_dirs]

    pid = probe(*paths(".pid"))
    pdf = pdf_delta(paths(".pidplot.pdf"))
    sizes = coverage_delta(*paths("_Coverage.json"))
    need(sizes == files[".pidplot.pdf"]["sizes"], "wrong Coverage sizes")
    left, right = reads
    same = {k: left[k] == right[k] for k in ("bindings", "count", "skip", "title", "unmapped")}
    need(all(same.values()), "property, binding or skip drift")
    geo = pair.compare_graphics(left["geometry"], right["geometry"])
    need(not geo["text_by_value"], "text values differ")
    return {
        "files": files,
        "changed": changed,
        "pid": pid,
        "pdf": pdf,
        "record_check": graphic_changes(reads, pid),
        "same": same,
        "identical_geometry": left["geometry"] == right["geometry"],
        "count": left["count"],
        "skipped": left["skip"],
        "unmapped": left["unmapped"],
    }


def assess(stem, row, mode=None):
    if stem == FAILED:
        return "failed" if row is None else "unexpected"
    if row is None or row["pdf"]["changed"] or row["pid"]["unmapped"]:
        return "unexpected"
    if not row["record_check"]:
        return "unexpected"
    if stem in SKIPS:
        return "skipped" if row["skipped"] == 5 and not row["changed"] else "unexpected"
    if row["skipped"] or row["unmapped"]:
        return "unexpected"
    if stem == CONTROL:
        return "matched" if not row["changed"] and row["identical_geometry"] else "unexpected"
    target = next(v for v in HISTORY.values() if v[0] == stem)
    streams = row["pid"]["streams"]
    if len(streams) != 1 or streams[0]["path"] != ["Sheet6"]:
        return "unexpected"
    stream = streams[0]
    if (
        stream.get("unknown_bytes", 1)
        or stream["lengths"] != [target[2]] * 2
        or row["count"] != target[3]
    ):
        return "unexpected"
    delta = [v for rec in stream["records"] for v in rec["fields"]]
    if any(r["bound"] for r in stream["records"]):
        return "unexpected"
    if not delta or any(
        not (0 < v["abs"] <= 2**-52)
        or not re.fullmatch(r"vertex\[\d+\]\.y|direction\.(cos|sin)", v["name"])
        for v in delta
    ):
        return "unexpected"
    expected = {".pid"}
    if stem in HISTORIC_PDF:
        expected.add(".pidplot.pdf")
        if sum(len(obj.get("tm", ())) for obj in row["pdf"]["objects"]) != (
            1 if stem == "F02-S026" else 6
        ):
            return "unexpected"
        a, b = row["files"][".pidplot.pdf"]["sizes"]
        if mode and (a != b) != (stem == ("F02-S026" if mode == "project" else "F04-S022")):
            return "unexpected"
        if a != b:
            expected.add("_Coverage.json")
    return "different" if expected == set(row["changed"]) else "unexpected"


def verify(args):
    root, f, out = map(safe_dir, (args.root, args.frozen, args.report))
    manifest = regular(root / "manifest.json")
    if "PID265_PINS" in os.environ:
        need(
            not Path(os.environ["PID265_PINS"]).resolve().is_relative_to(root),
            "pins must be independent of trial evidence",
        )
    need(sha(manifest) == args.digest.lower(), "untrusted manifest")
    args.digest = args.digest.lower()
    data = read(manifest)
    pins = resources(f)
    index = input_index(f)
    need(data["collector"] == tool_hash(Path(__file__)), "audit program changed")
    need(
        pins == data["pins"] and index == data["inputs"] and data["tools"] == check_tools(),
        "wrong version, resources or input index",
    )
    expected = {"/".join(k) for k in trials()}
    need(expected == set(data["receipts"]), "missing/extra trial")
    validate_layout(root, expected)
    for location in (f, root):
        need(not out.is_relative_to(location), "report must be separate")
    for stem in CASES:
        for ext in FORMATS:
            need(
                sha(regular(root / "inputs" / (stem + "." + ext))) == index[stem][ext],
                "input drift",
            )
    hashes = {}
    for key in trials():
        dest = root.joinpath(*key)
        need(
            sha(regular(dest / "receipt.json")) == data["receipts"]["/".join(key)],
            "invalid receipt",
        )
        hashes[key] = check_receipt(dest, key, pins, index, f)
    report = {"manifest": args.digest, "tools": data["tools"], "modes": {}}
    with tempfile.TemporaryDirectory(
        dir=safe_dir(Path(os.environ.get("TEMP", tempfile.gettempdir())))
    ) as tmp:
        env = environment(Path(tmp) / "recheck", f)
        for mode in MODES:
            results = {}
            for stem in CASES:
                cross = []
                repeat = {}
                for ext in FORMATS:
                    a, b = [hashes[mode, r, stem, ext] for r in ROUNDS]
                    repeat[ext] = (
                        "failed" if a is None and b is None else "same" if a == b else "unstable"
                    )
                for rd in ROUNDS:
                    keys = [(mode, rd, stem, e) for e in FORMATS]
                    dirs = [root.joinpath(*key) for key in keys]
                    if any(hashes[k] is None for k in keys):
                        need(all(hashes[k] is None for k in keys), "asymmetric failure")
                        cross.append(None)
                        continue
                    states = [read_back(d, stem, f, env) for d in dirs]
                    cross.append(compare(dirs, stem, states))
                    for d, key in zip(dirs, keys):
                        check_files(d / "out", stem, hashes[key])
                state = assess(stem, cross[0], mode)
                if cross[0] != cross[1] or "unstable" in repeat.values():
                    state = "unstable"
                results[stem] = {"state": state, "repeat": repeat, "rounds": cross}
                print(mode, stem, state, flush=True)
            report["modes"][mode] = results
    need(
        sha(manifest) == args.digest and pins == resources(f) and data["tools"] == check_tools(),
        "changed during verification",
    )
    for key in trials():
        dest = root.joinpath(*key)
        need(
            sha(regular(dest / "receipt.json")) == data["receipts"]["/".join(key)],
            "receipt changed",
        )
        check_receipt(dest, key, pins, index, f)
    save(out, report)
    return report


def public(report):
    rows = []
    for mode, results in report["modes"].items():
        for stem, result in results.items():
            row = result["rounds"][0]
            item = {
                "mode": mode,
                "case": stem,
                "state": result["state"],
                "repeat": result["repeat"],
            }
            if row:
                item.update(
                    links=row["count"],
                    skipped=row["skipped"],
                    pixels=row["pdf"]["changed"],
                    offsets={s: row["files"][s]["first"] for s in row["changed"]},
                    pdf_bytes=row["files"][".pidplot.pdf"]["sizes"],
                )
                if result["state"] == "different":
                    stream = row["pid"]["streams"][0]
                    rec = stream["records"][0]
                    item.update(
                        stream_first=stream["first"],
                        record_first=rec["offset"],
                        first_field=rec["fields"][0]["name"],
                        byte_count=stream["bytes"],
                        records=len(stream["records"]),
                        fields=sum(len(r["fields"]) for r in stream["records"]),
                        bound=sum(r["bound"] for r in stream["records"]),
                        max_abs=max(x["abs"] for r in stream["records"] for x in r["fields"]),
                        tm=sum(len(z.get("tm", ())) for z in row["pdf"]["objects"]),
                    )
            rows.append(item)
    return rows


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    collect_cmd = sub.add_parser("collect")
    collect_cmd.add_argument("--plan", type=Path, required=True)
    collect_cmd.add_argument("--jobs", type=int, default=2)
    check = sub.add_parser("verify")
    for cmd in (collect_cmd, check):
        cmd.add_argument("--frozen", type=Path, required=True)
        cmd.add_argument("--root", type=Path, required=True)
    check.add_argument("--digest", required=True)
    check.add_argument("--report", type=Path, required=True)
    check.add_argument("--public", type=Path)
    args = parser.parse_args(argv)
    try:
        if os.name == "nt":
            for key in ("TEMP", "TMP", "TMPDIR"):
                need(
                    safe_dir(Path(os.environ[key])) == safe_dir(Path(os.environ["TEMP"])),
                    "temp mismatch",
                )
        if args.action == "collect":
            collect(args)
            return 0
        if args.public:
            need(
                not safe_dir(args.public).is_relative_to(safe_dir(args.root))
                and not safe_dir(args.public).is_relative_to(safe_dir(args.frozen)),
                "public report overlaps",
            )
        report = verify(args)
        rows = public(report)
        if args.public:
            save(args.public, rows)
        for mode in MODES:
            print(mode, dict(Counter(r["state"] for r in rows if r["mode"] == mode)))
        return int(any(row["state"] != "matched" for row in rows))
    except (
        OSError,
        KeyError,
        IndexError,
        TypeError,
        ValueError,
        AttributeError,
        RuntimeError,
        ImportError,
        struct.error,
        subprocess.SubprocessError,
    ) as exc:
        print("Invalid evidence:", type(exc).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
