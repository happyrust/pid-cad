"""Build fresh private #264 evidence from the #249 corpus and the two #250 manifests.

Run this script only against approved local copies. Its output includes customer data.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

import phase1_network_audit as audit

pair = audit.pair
digest = pair.fingerprint
checked = audit.checked
load = audit.load_json
dump = pair.dump
REPO = Path(__file__).resolve().parents[2]
CHECKER = REPO / "scripts/sppid/xml_spec_check.py"
PROGRAMS = ("pid_convert", "pid193_probe", "pid_author_replay", "pid264_backup", "pid264_control")


def fingerprint(values):
    return hashlib.sha256(pair.compact(values).encode()).hexdigest()


def copy_file(source, dest, expected):
    if digest(checked(source)) != expected:
        raise ValueError("source fingerprint changed")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with source.open("rb") as fin, dest.open("xb") as fout:
        shutil.copyfileobj(fin, fout)
    if digest(dest) != expected:
        raise ValueError("copy mismatch")


def extract_native(archives, catalog, inputs):
    """Read only engineering PID members. Never expand archive paths onto disk."""
    from io import BytesIO

    path_by_hash = {digest(checked(p)): p for p in archives.rglob("*") if p.suffix.lower() == ".zip"}
    packages = catalog["backups"]
    if not packages or any(p["drawings"] != packages[0]["drawings"] for p in packages):
        raise ValueError("backup inventories differ")
    if set(path_by_hash) != {p["package_sha256"] for p in packages}:
        raise ValueError("wrong archive set")
    records = {}
    with zipfile.ZipFile(path_by_hash[packages[0]["package_sha256"]]) as outer:
        for entry in outer.infolist():
            if not (entry.filename.lower().startswith("plantdata") and entry.filename.lower().endswith(".zip")):
                continue
            if entry.file_size > 512 * 1024**2:
                raise ValueError("oversized archive")
            with zipfile.ZipFile(BytesIO(outer.read(entry))) as inner:
                for member in sorted(inner.infolist(), key=lambda x: x.filename):
                    if member.is_dir() or not member.filename.lower().endswith(".pid"):
                        continue
                    if member.file_size > 256 * 1024**2:
                        raise ValueError("oversized native PID")
                    token = "B%03d" % (len(records) + 1)
                    target = inputs / "backup" / (token + ".pid")
                    with inner.open(member) as src, target.open("xb") as dst:
                        shutil.copyfileobj(src, dst)
                    h = digest(target)
                    if h in records:
                        raise ValueError("duplicate engineering drawing")
                    records[h] = [token]
    if sorted(records) != packages[0]["drawings"]:
        raise ValueError("incomplete backup comparison")
    return records


def prepare(args, work, sheets):
    original = load(args.corpus)
    known = {v["sha256"] for v in original["originals"]}
    if not {v["source_sha256"] for v in load(args.full)["sources"]} <= known:
        raise ValueError("unknown parent DWG")
    inputs = audit.fresh(work / "inputs")
    for folder in ("hand", "backup", "drawings", "derived"):
        audit.fresh(inputs / folder)
    for stem, rec in sheets.items():
        for sub, ext, key in (("drawings", ".dwg", "sha256"), ("derived", ".dxf", "dxf_sha256")):
            name = stem + ext
            copy_file(args.full.parent / sub / name, inputs / sub / name, rec[key])
    for ext in ("dwg", "dxf"):
        copy_file(getattr(args, ext), inputs / "first" / ext / ("A00." + ext), args.expected[ext])
    refs = {item["path"]: item for item in original["references"]}
    backups = extract_native(args.backups, original, inputs)
    indexed = []
    for row in original["reference_status"]:
        token = audit.safe_token(row["token"])
        p = Path(row["path"])
        if p.is_absolute() or ".." in p.parts:
            raise ValueError("unsafe reference")
        h = refs[row["path"]]["sha256"]
        if digest(checked(args.references / p)) != h:
            raise ValueError("reference PID changed")
        backup = backups.get(h, [None])[0]
        ok = row["Data"] == "readable"
        xml_digest = None
        if ok:
            data = p.with_name(p.stem + "_Data.xml")
            xml_digest = refs[data.as_posix()]["sha256"]
            copy_file(args.references / data, inputs / "hand" / (token + "_Data.xml"), xml_digest)
        indexed.append({"token": token, "valid": ok, "backup": backup, "sha256": xml_digest})
    dump(inputs / "index.json", {"refs": indexed, "byhash": backups})
    return inputs


def run(cmd, folder, env, allowed_failure=False):
    folder.mkdir(parents=True, exist_ok=False)
    with (folder / "trace.log").open("xb") as report:
        result = subprocess.run(cmd, cwd=folder, env=env, stdin=subprocess.DEVNULL, stdout=report,
                                stderr=subprocess.STDOUT, timeout=1800, check=False)
    (folder / "result.txt").write_text(str(result.returncode), encoding="ascii")
    if result.returncode and not allowed_failure:
        raise ValueError("command failed, inspect private trace")
    return result.returncode


def convert(args, source, folder, reviewed=False):
    cmd = [args.programs / "pid_convert.exe", source, "--plant", args.plant, "--seed-pid", args.seed,
           "--sym-dir", args.symbols, "--class-map", args.mapping, "--verify-plot",
           "--out", folder / "out", "--summary-json", folder / "summary.json"]
    if reviewed:
        cmd.extend(["--reviewed-new-receiver", args.receiver])
    run(cmd, folder, args.env)


def fresh_scope(args, work, inputs, sheets):
    reports, stamps = [], []
    for ext, folder, label in (("dwg", "drawings", "sourceA"), ("dxf", "derived", "sourceB")):
        batch = work / ("full-" + ext)
        convert(args, inputs / folder, batch)
        receipt = audit.audit_corpus(batch, sheets, CHECKER, args.programs / "pid193_probe.exe", args.plant)
        dump(work / ("receipt-" + ext + ".json"), receipt)
        out = work / label
        scan = argparse.Namespace(full=args.full, selection=args.selection, inputs=inputs,
                                  exports=batch / "out", probe=args.programs / "pid264_backup.exe",
                                  index=inputs / "index.json", out=out,
                                  baseline_scope=getattr(args, "baseline_scope", None))
        audit.recover(scan)
        stamps.append(digest(out / "manifest.json"))
        reports.append(load(out / "cases.json"))
    audit.stable_scope(*reports)
    return reports[0], stamps


def sample_list(scope, expected, target, aliases):
    samples = [dict(token="A00", stem="A00", name=target, flows=["ordinary", "reviewed"],
                    dwg=expected["dwg"], dxf=expected["dxf"])]
    for i, case in enumerate(scope["cases"], 1):
        raw, stem = case["raw"], case["stem"]
        key = (stem, raw["handle"], case["reference"]["reference_token"])
        sample = {"token": aliases.get(key, "R%03d" % i), "stem": stem,
                  "name": raw["name"], "flows": ["ordinary"], "handle": raw["handle"],
                  "reference": key[-1], "priority": case["priority"]}
        sample.update({fmt: scope["sources"][stem][fmt] for fmt in ("dwg", "dxf")})
        samples.append(sample)
    return samples


def choose_edits(data, names):
    hits = Counter(v["name"] for v in audit.valve_rows(data))
    for old in sorted((k for k, count in hits.items() if count == 1), key=lambda k: (k in names, k)):
        prefix = "GLV" if old.startswith("GLV") else "BV"
        new = prefix + "99998" + ("Z" if old[-1].isalpha() else "")
        if new not in hits:
            yield old, new


def trial(args, work, inputs, stem, names, mode, extension, number):
    fmt = extension
    route = "rep%d" % number
    folder = work / route / stem / mode / fmt
    if stem == "A00":
        origin = inputs / "first" / fmt
    else:
        origin = inputs / ("drawings" if fmt == "dwg" else "derived")
    name = stem + "." + fmt
    file = folder / name
    copy_file(origin / name, file, digest(origin / name))
    convert(args, file, folder / "direct", mode == "reviewed")
    data = pair.data_xml(folder / "direct/out" / (stem + "_Data.xml"))
    chosen = None
    for i, (old, new) in enumerate(choose_edits(data, names)):
        if i >= 12:
            break
        attempt = folder / ("edit-%02d" % i)
        cmd = [args.programs / "pid_author_replay.exe", file, args.seed, args.symbols,
               attempt / "bundle", old, new]
        if mode == "reviewed":
            cmd.append(args.receiver)
        if not run(cmd, attempt, args.env, allowed_failure=True):
            dump(folder / "edit.json", {"index": i, "old": old, "new": new})
            return
        text = (attempt / "trace.log").read_text("utf-8", errors="replace")
        if "TAG_DUPLICATED_BLOCKS_SAVE" in text:
            audit.check_refusal(attempt, text)
            chosen = old, new
            break
        if "unexpected label changes" not in text:
            raise ValueError("unclassified single-edit failure")
        if chosen is None:
            chosen = old, new
    if chosen is None:
        raise ValueError("no eligible label")
    dest = work / "controls" / route / stem / fmt
    old, new = chosen
    exe = args.programs / "pid264_control.exe"
    cmd = [exe, file, args.seed, args.symbols, dest / "bundle", old, new]
    if mode == "reviewed":
        cmd.append(args.receiver)
    code = run(cmd, dest, args.env, allowed_failure=True)
    (dest / "trace.log").rename(dest / "control.log")
    dump(dest / "edit.json", {"status": code, "old": old, "new": new,
                              "hash": digest(exe), "input": digest(file)})


def frozen(args):
    programs = {name: digest(checked(args.programs / (name + ".exe"))) for name in PROGRAMS}
    resources = {"seed": digest(checked(args.seed)), "class_map": digest(checked(args.mapping)),
                 "fonts": pair.snapshot_dir(checked(args.fonts)), "sym_dir": pair.snapshot_dir(checked(args.symbols))}
    if any(args.expected[k] != v for k, v in resources.items()):
        raise ValueError("wrong reference resource")
    return dict(programs=programs, candidate=fingerprint(programs),
                resource_hashes=resources, resources=fingerprint(resources))


def read_first_source(path, trusted):
    raw = checked(path).read_bytes()
    if not trusted or hashlib.sha256(raw).hexdigest() != trusted:
        raise ValueError("untrusted first source")
    return pair.readjson(raw)


def check_first_source(path, source):
    """The independently recorded text entity must still be unique on this DXF."""
    import ezdxf

    if digest(checked(path)) != source["dxf"]:
        raise ValueError("first drawing DXF changed")
    labels = [v["handle"] for v in audit.source_valves(ezdxf.readfile(path))
              if v["name"] == source["name"]]
    if labels != [source["handle"]]:
        raise ValueError("missing or ambiguous original valve label")


def first_target(report, source=None):
    """Pin the valve to the source, independent of the connectivity under test."""
    if report.get("public_smoke") or report.get("reviewed_new_receiver") is not True:
        raise ValueError("need an approved, unambiguous reviewed first drawing")
    if source is not None:
        if (not source.get("handle", "").strip() or not audit.TAG.fullmatch(source.get("name", ""))
                or any(not source.get(k) or source[k] != report["inputs_sha256"][k] for k in ("dwg", "dxf"))):
            raise ValueError("first source identity or revision changed")
    names = []
    for fmt in ("dwg", "dxf"):
        route = report["routes"].get(fmt)
        if not route:
            raise ValueError("missing reviewed first drawing route")
        matches = []
        for valve in route["topology"]["valve_end_review"]:
            if valve["model"] != "Ball valve" or audit.nominal(valve["diameter"]) != 100:
                continue
            if source is None:
                # The legacy report pre-dates the branch fix. Never relax this
                # selector to 'any DN100 valve' when a source pin is absent.
                if sorted(audit.nominal(b["diameter"]) or 0 for b in valve["bindings"]) != [100, 150]:
                    continue
            name = route["records"][valve["owner_uid"]]["fields"]["IObject"]["Name"]
            if source is None or name == source["name"]:
                matches.append(name)
        if len(matches) != 1 or not audit.TAG.fullmatch(matches[0]):
            raise ValueError("missing or ambiguous first drawing target")
        names.append(matches[0])
    if names[0] != names[1]:
        raise ValueError("first drawing targets differ across formats")
    return names[0]


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("corpus", "full", "selection", "references", "backups", "programs", "dwg", "dxf",
                 "fonts", "mapping", "symbols", "seed", "first-report", "out"):
        p.add_argument("--" + name, required=True, type=Path)
    prior = p.add_mutually_exclusive_group()
    prior.add_argument("--aliases", type=Path)
    prior.add_argument("--baseline", type=Path, help="sealed prior run retaining all original cases")
    p.add_argument("--baseline-seal")
    p.add_argument("--first-source", type=Path, help="independent DWG/DXF fingerprints, label and handle")
    p.add_argument("--first-source-seal", help="trusted SHA-256 of the independent source record")
    args = p.parse_args(argv)
    for key, path in vars(args).items():
        if isinstance(path, Path):
            setattr(args, key, checked(path))
    if os.name == "nt" and any(Path(os.environ.get(k, "")).drive.upper() not in ("D:", "E:")
                               for k in ("TEMP", "TMP", "TMPDIR")):
        raise ValueError("non-system scratch required")
    if os.name == "nt" and checked(tempfile.gettempdir()).drive.upper() not in ("D:", "E:"):
        raise ValueError("system temporary directory")
    for pth in (args.references, args.backups, args.full.parent, args.programs, args.fonts, args.symbols):
        if args.out == pth or pth in args.out.parents:
            raise ValueError("output overlaps inputs")
    if bool(args.baseline) != bool(args.baseline_seal):
        raise ValueError("both baseline and trusted digest required")
    if args.baseline:
        audit.verify(args.baseline, args.baseline_seal)
        previous = audit.private_inputs(args.baseline / "cases.json")
        args.baseline_scope = load(args.baseline / "sourceA/cases.json")
        audit.stable_scope(args.baseline_scope, load(args.baseline / "sourceB/cases.json"))
        args.aliases = args.baseline / "cases.json"
    first = load(args.first_report)
    args.expected = first["inputs_sha256"]
    args.receiver = first["receiver"]
    args.plant = first["plant"]
    if bool(args.first_source) != bool(args.first_source_seal):
        p.error("both first source and trusted digest required")
    source = None
    if args.first_source:
        source = read_first_source(args.first_source, args.first_source_seal)
        check_first_source(args.dxf, source)
    tag = first_target(first, source)
    source_pin = None if source is None else {"handle": source["handle"], "seal": args.first_source_seal}
    if args.baseline and previous.get("first_source") != source_pin:
        raise ValueError("first source changed since baseline")
    sheets = audit.check_sheets(load(args.full), load(args.selection))
    baseline = frozen(args)
    work = audit.fresh(args.out)
    args.env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("OCS_PID_", "PID_PLOT_", "SPPID_"))}
    args.env.update(PID_PLOT_FONTS=str(args.fonts), RUST_MIN_STACK="67108864")
    inputs = prepare(args, work, sheets)
    report, seals = fresh_scope(args, work, inputs, sheets)
    aliases = {}
    if args.aliases:
        aliases = {(c["stem"], c["handle"], c["reference"]): audit.safe_token(c["token"])
                   for c in load(args.aliases)["samples"] if c["stem"] != "A00"}
    samples = sample_list(report, args.expected, tag, aliases)
    manifest = dict(baseline, samples=samples)
    if source_pin is not None:
        manifest["first_source"] = source_pin
    if args.baseline:
        audit.lock_samples(previous, samples, baseline["resources"])
        manifest["baseline_seal"] = args.baseline_seal
        audit.verify(args.baseline, args.baseline_seal)
    dump(work / "cases.json", manifest)
    grouped = defaultdict(set)
    for c in samples:
        for flow in c["flows"]:
            grouped[c["stem"], flow].add(c["name"])
    for n in (1, 2):
        for (stem, mode), names in grouped.items():
            for ext in ("dwg", "dxf"):
                print("testing", n, ext, mode, flush=True)
                trial(args, work, inputs, stem, names, mode, ext, n)
    if baseline != frozen(args):
        raise ValueError("resource drift")
    if source_pin is not None and digest(args.first_source) != args.first_source_seal:
        raise ValueError("first source changed during run")
    audit.summarize(argparse.Namespace(cases=work / "cases.json", trials=work, programs=args.programs,
                                       controls=work / "controls", checker=CHECKER, plant=args.plant,
                                       dwg_seal=seals[0], dxf_seal=seals[1], out=work / "result"))
    print("private evidence", audit.seal(work), flush=True)


if __name__ == "__main__":
    main()
