#!/usr/bin/env python3
"""Self-test against a public piped pair and framed pair only. Never touch input bundles."""
import argparse
import copy
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
import xml.etree.ElementTree as ET
import pair193 as p


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("pipe", type=Path)
    cli.add_argument("frame", type=Path)
    cli.add_argument("probe", type=Path)
    args = cli.parse_args()
    baseline = p.readjson((args.pipe / "report.json").read_bytes())
    other = p.readjson((args.frame / "report.json").read_bytes())
    p.require(baseline.get("public_smoke") and baseline["drawing"] == "piped", "piped fixture only")
    p.require(other.get("public_smoke") and other["drawing"] == "framed", "framed fixture only")
    p.require(not baseline["differences"]["different_or_unverified"], "unexpected piped contrast")
    # Exercise a geometry-only defect even after the converter fixes its layout.
    original = other["routes"]["dwg"]
    shifted = copy.deepcopy(original)
    line = next(x for x in shifted["binary"]["geometry"] if x[2] == "LINE")
    line[3][0] += 0.01
    contrast = p.build_diff(original, shifted, {"state": "same_render_only"})
    p.require(not contrast["records"] and not contrast["graphics"]["text_by_value"]
              and contrast["graphics"]["drawing_geometry_ignoring_oid"]
              and contrast["different_or_unverified"] == ["graphics"], "missed equal XML/different drawing")
    p.require(p.different({"x": 0}, {"x": False}) and p.different({"x": 1}, {"x": True}), "booleans are not counts")
    probe = args.probe.resolve()
    check_names = []
    with TemporaryDirectory() as temp:
        work = Path(temp)
        root = work / "copy"
        shutil.copytree(args.pipe / "dwg", root)
        tree = root / "out"
        data, meta = [tree / ("piped_" + k + ".xml") for k in ("Data", "Meta")]
        cv, pdf, pid = tree/"piped_Coverage.json", tree/"piped.pidplot.pdf", tree/"piped.pid"
        def verify():
            return p.read_route(root, "piped", "QA01", probe, p.os.environ)
        def reject(name, call):
            try:
                call()
            except (p.AuditError, ET.ParseError):
                check_names.append(name)
            else:
                raise AssertionError("missed negative: " + name)
        def bad_file(label, path, transform):
            before = path.read_bytes()
            try:
                path.write_bytes(transform(before))
                reject(label, verify)
            finally:
                path.write_bytes(before)
        def xml_change(label, path, fn):
            def transform(raw):
                x = ET.fromstring(raw)
                fn(x)
                return ET.tostring(x, encoding="utf-8")
            bad_file(label, path, transform)
        def rel(root, key, idx=0):
            return [r for r in root.findall("Rel/IRel") if r.get("DefUID") == key][idx]
        def swap_owners(root):
            a, b = rel(root, p.DI), rel(root, p.DI, 1)
            a.attrib["UID2"], b.attrib["UID2"] = b.get("UID2"), a.get("UID2")
        def collapse_ends(root):
            a = {r.get("UID2"): r for r in root.findall("Rel/IRel") if r.get("DefUID") == "PipingEnd1Conn"}
            other = next(r for r in root.findall("Rel/IRel") if r.get("DefUID") == "PipingEnd2Conn" and r.get("UID2") in a)
            other.set("UID1", a[other.get("UID2")].get("UID1"))
        verify()
        xml_change("duplicate_uid", data, lambda x: x.append(copy.deepcopy(x[1])))
        xml_change("dangling_relation", data, lambda x: rel(x,p.DI).set("UID2","absent"))
        xml_change("mixed_representation_dialect", data, lambda x: rel(x,p.DI).set("DefUID",p.DRC))
        xml_change("duplicate_oid", data, lambda x: x.findall("PIDRepresentation/IDrawingRepresentation")[1].set(
            "GraphicOID", x.find("PIDRepresentation/IDrawingRepresentation").get("GraphicOID")))
        xml_change("wrong_oid", data, lambda x: x.find("PIDRepresentation/IDrawingRepresentation").set("GraphicOID","99999999"))
        xml_change("swapped_model_binding", data, swap_owners)
        xml_change("same_endpoint", data, collapse_ends)
        xml_change("pipeline_owns_port", data, lambda x: rel(x,"PipingPortComposition").set("UID2",rel(x,"PipingConnectors").get("UID2")))
        xml_change("dual_owned_process_point", data, lambda x: rel(x,"ProcessPointCollection").set("UID1",
                   rel(x,"ProcessPointCollection",1).get("UID1")))
        xml_change("wrong_drawing", data, lambda x: x.set("DocUID", "bad"))
        xml_change("wrong_plant", meta, lambda x: x.set("Plant", "wrong"))
        xml_change("wrong_file", meta, lambda x: x.find("File/IObject").set("Name", "unrelated.pid"))
        xml_change("wrong_revision_edge", meta, lambda x: rel(x,"RevisedDocument").set("UID2",rel(x,"VersionedDoc").get("UID2")))
        xml_change("reject_credentials", data, lambda x: x.set("LoginPWD", "synthetic-test"))
        bad_file("doctype_forbidden", data, lambda _: b'<!DOCTYPE Container><Container/>')
        bad_file("duplicate_json_key", cv, lambda _: b'{"doc_uid":"1","doc_uid":"2"}')
        bad_file("coverage_type_confusion", cv, lambda raw: p.compact(dict(p.readjson(raw),total_items_written=False)).encode())
        bad_file("truncated_pdf", pdf, lambda raw: raw[:-12])
        bad_file("foreign_pid", pid, lambda _: (args.frame/"dwg/out/framed.pid").read_bytes())
        bad_file("broken_pid", pid, lambda raw: raw[:300])
        before = pid.read_bytes()
        corrupted = before[:-1] + bytes([before[-1]^1])
        p.require(p.container_delta(before, corrupted)["state"] == "unexplained_bytes", "unknown raw change hidden")
        verify()
        expected = p.fingerprint(args.pipe/"manifest.json")
        check = work/"seal"
        shutil.copytree(args.pipe, check)
        p.check_seal(check, expected)
        (check/"report.json").write_text("{}",encoding="utf-8")
        reject("sealed_report_changed", lambda: p.check_seal(check, expected))
        reject("wrong_seal", lambda: p.check_seal(check, "0"*64))
    print(p.compact({"negative_cases_rejected": len(check_names), "cases": check_names}))


if __name__ == "__main__":
    main()
