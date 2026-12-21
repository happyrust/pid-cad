"""#266: isolate original DWG/DXF evidence before consulting the hand-drawn reference."""
import argparse
import zipfile
from collections import Counter, defaultdict
from html import escape
import json
import hashlib
import os
import math
from pathlib import Path
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "issue-193"))
import pair193 as pair
import decisions266 as decisions

require = pair.require
sha = pair.fingerprint
ROUTES = ("dwg", "dxf")
# This sheet is in mm. Radial gaps are screening evidence only.
GAP = 0.05


def read(path):
    return pair.readjson(path.read_bytes())


def encoded(obj):
    return (pair.compact(obj) + "\n").encode("utf-8")


def write(path, obj):
    with path.open("xb") as fp:
        fp.write(encoded(obj))


def inventory(folder):
    require(folder.is_dir() and not folder.is_symlink() and not getattr(folder, "is_junction", lambda: False)(), "invalid folder")
    files = {}
    for path in folder.iterdir():
        require(not path.is_symlink() and path.is_file(), "unexpected directory or link")
        if path.name != "manifest.json":
            files[path.name] = sha(path)
    require(files, "empty inventory")
    return files


def seal(folder):
    path = folder / "manifest.json"
    write(path, {"format": "signal266-1", "files": inventory(folder)})
    return sha(path)


def verify(folder, digest):
    path = folder / "manifest.json"
    require(path.is_file() and not path.is_symlink() and sha(path) == digest, "wrong manifest digest")
    require(read(path) == {"format": "signal266-1", "files": inventory(folder)}, "changed evidence")


def check_input(path, kind, expected):
    require(path.is_file() and not path.is_symlink() and sha(path) == expected, "wrong input " + kind)
    with path.open("rb") as fp:
        head = fp.read(64)
    ext = path.suffix.lower()
    if kind == "dwg":
        require(ext == ".dwg" and head.startswith(b"AC1032"), "wrong DWG")
    elif kind == "dxf":
        require(ext == ".dxf" and head.startswith(b"AutoCAD Binary DXF\r\n\x1a\x00"), "wrong DXF")
    else:
        require(kind == "reference_data" and ext == ".xml", "wrong reference")


def check_graph(data, expected=None):
    result = pair.signal_evidence(data)
    if not result["rows"]:
        result["review"].append(["zero_signal_output"])
    for row in result["rows"]:
        uid = row["uid"]
        if not row["flow_direction"]:
            result["review"].append(["direction_missing", uid])
        elif expected and uid in expected and row["flow_direction"] != expected[uid]:
            result["review"].append(["direction_conflict", uid])
    return result


def keypoint(point):
    return tuple(round(x, 6) for x in point)


def strokes(entities):
    """Group coincident straight spans without discarding source provenance."""
    lines = defaultdict(list)
    for e in entities:
        if e["kind"] not in ("LINE", "LWPOLYLINE") or e.get("closed") or decisions.has_width(e):
            continue
        points = e["points"]
        for index, (a, b) in enumerate(zip(points, points[1:])):
            if e.get("bulges") and e["bulges"][index]:
                continue
            ends = sorted([keypoint(a), keypoint(b)])
            if ends[0] != ends[1]:
                lines[tuple(ends)].append(e["id"])
    return lines


def geometry(entities):
    entities = sorted(entities, key=lambda e: e["id"])
    require(entities and len({e["id"] for e in entities}) == len(entities), "missing or duplicate handles")
    texts = [e for e in entities if e["kind"] in ("TEXT", "MTEXT")]
    circles = []
    for c in entities:
        if c["kind"] != "CIRCLE":
            continue
        labels = [t for t in texts if math.dist(c["at"], t["at"]) <= c["r"]]
        if not any(re.fullmatch("[A-Z]{2,6}", t["text"].strip()) for t in labels):
            continue
        circles.append(dict(c, labels=[{"id": t["id"], "text": t["text"]} for t in labels]))
    lines = strokes(entities)
    links, contacts, duplicates = [], [], []
    for ends, ids in sorted(lines.items()):
        if len(ids) > 1:
            duplicates.append({"strokes": ids, "points": ends})
        matches = []
        for point in ends:
            hits = []
            for c in circles:
                gap = math.dist(c["at"], point) - c["r"]
                if abs(gap) <= GAP:
                    hits.append({"id": c["id"], "gap_mm": round(gap, 6)})
            matches.append(hits)
        if not any(matches):
            continue
        row = {"strokes": ids, "points": ends, "contacts": matches}
        contacts.append(row)
        if all(len(m) == 1 for m in matches) and matches[0][0]["id"] != matches[1][0]["id"]:
            links.append(dict(row, circles=[m[0]["id"] for m in matches], direction=None,
                              loop=None, ports=[None, None]))
    return {"circles": circles, "contacts": contacts, "links": links, "duplicates": duplicates}


def independent_dxf(path):
    import ezdxf

    doc = ezdxf.readfile(path)
    require(doc.units == 4 and doc.dxfversion == "AC1032", "expected source in mm")
    rows = []
    for entity in doc.modelspace():
        d = entity.dxf
        style = d.linetype
        if style.upper() == "BYLAYER":
            style = doc.layers.get(d.layer).dxf.linetype
        elif style.upper() == "BYBLOCK":
            style = "Continuous"
        item = dict(id=d.handle, layer=d.layer, kind=entity.dxftype(), style=style, raw_style=d.linetype)
        if item["kind"] == "LINE":
            item["points"] = [list(d.start)[:2], list(d.end)[:2]]
        elif item["kind"] == "LWPOLYLINE":
            item.update(points=[list(p) for p in entity.get_points("xy")],
                        bulges=[p[0] for p in entity.get_points("b")],
                        width=d.const_width, closed=entity.closed,
                        vertex_widths=[list(p) for p in entity.get_points("se")])
        elif item["kind"] in ("CIRCLE", "ARC"):
            item.update(at=list(d.center)[:2], r=d.radius)
            if item["kind"] == "ARC":
                item["angles"] = [math.radians(d.start_angle), math.radians(d.end_angle)]
        elif item["kind"] == "TEXT":
            item.update(at=list(d.align_point or d.insert)[:2], text=d.text,
                        insert=list(d.insert)[:2], height=d.height, rotation=math.radians(d.rotation))
        elif item["kind"] == "INSERT":
            item.update(at=list(d.insert)[:2], block=d.name, scale=[d.xscale, d.yscale],
                        rotation=math.radians(d.rotation),
                        attributes=[[a.dxf.tag, a.dxf.text] for a in entity.attribs])
        rows.append(item)
    return sorted(rows, key=lambda e: e["id"])


def delta(left, right):
    def normalized(x):
        if isinstance(x, (list, tuple)):
            return [normalized(v) for v in x]
        if isinstance(x, float):
            return round(x, 6)
        return x

    one, two = ({e["id"]: e for e in group} for group in (left, right))
    require(len(one) == len(left) and len(two) == len(right), "duplicate handle")
    changes = {}
    for handle in sorted(one.keys() | two.keys()):
        if handle not in one or handle not in two:
            changes[handle] = ["missing"]
            continue
        a, b = one[handle], two[handle]
        fields = []
        for key in sorted(a.keys() | b.keys()):
            x, y = a.get(key), b.get(key)
            if key == "raw_style" and key in a and key in b:
                x, y = x or "BYLAYER", y or "BYLAYER"
            if key in ("style", "raw_style") and x and y:
                x, y = x.upper(), y.upper()
            if normalized(x) != normalized(y):
                fields.append(key)
        if fields:
            changes[handle] = fields
    return changes

def check_assignments(items, rows):
    by_uid = {row["uid"]: row for row in rows}
    require(len(rows) == len(by_uid) and len(items) == len(rows) > 0, "missing or duplicate row")
    require(len({i["location"] for i in items}) == len(items) and
            {i["reference"] for i in items} == by_uid.keys(), "duplicate or missing assignment")
    for item in items:
        row = by_uid[item["reference"]]
        require(item["ends"] == {k: v["uid"] for k, v in row["ends"].items()} and
                sorted(item["taps"]) == sorted(t["uid"] for t in row["taps"]),
                "endpoint order, port or tap mismatch")


def reference_graphics(data, raw):
    require(raw["contract"] == "signal266-reference-only", "reference probe contract")
    require(not raw["doc_uid"] or raw["doc_uid"] == data["header"]["DocUID"], "wrong PID document")
    graphic, attrs, by_model = defaultdict(list), defaultdict(list), defaultdict(list)
    for row in raw["graphics"]:
        graphic[row[1]].append(row)
    for row in raw["attrs"]:
        if any(row[1:]):
            attrs[row[0]].append(row)
    children = defaultdict(set)
    parent_of = {}
    for parent, child in raw.get("resolved", []):
        require(len(graphic[child]) == 1 and child not in parent_of,
                "orphaned or multiply resolved graphic")
        children[parent].add(child)
        parent_of[child] = parent
    for rep, link in sorted(data["links"].items()):
        oid, model, _ = link
        if data.get("kinds") and data["kinds"][model] not in (
                "PIDSignalConnector", "PIDInstrument", "PIDControlSystemFunction"):
            continue
        require(len(graphic[oid]) <= 1, "ambiguous reference graphic")
        resolved = [graphic[x][0] for x in children[oid] if x != oid]
        require(len(graphic[oid]) + len(resolved) <= 1, "ambiguous dependency")
        shape = graphic[oid] or resolved
        require(not attrs[oid] or attrs[oid] == [link], "inconsistent reference binding")
        require(not (shape and oid in parent_of and parent_of[oid] != oid),
                "graphic assigned to a different representation")
        require(shape or attrs[oid], "reference has neither binding nor geometry")
        by_model[model].append({"oid": oid, "representation": rep,
                                "geometry": shape[0] if shape else None,
                                "via_dependency": bool(resolved),
                                "uda": "matched" if attrs[oid] else "missing"})
    return {"doc_identity": "matched" if raw["doc_uid"] else "missing", "by_model": by_model}


def localize(item, sources):
    require(item["basis"].strip() and item["category"].strip() and item["required"]
            and all(s.strip() for s in item["required"]), "missing decision basis")
    result = {}
    for route in ROUTES:
        entities = {e["id"]: e for e in sources[route]}
        paths, excluded = item["evidence"][route], item["exclude"][route]
        require(paths and all(paths) and excluded, "empty route evidence")
        for path in paths + [excluded]:
            require(len(path) == len(set(path)) and set(path) <= entities.keys(), "bad source handles")
        require(set(excluded).isdisjoint(set().union(*paths)), "excluded evidence in path")
        result[route] = {"paths": [[entities[h] for h in path] for path in paths],
                         "excluded": [entities[h] for h in excluded],
                         "logical_ports": None, "direction": None, "loop": None,
                         "cross_sheet": None, "status": "pending"}
    return result


def require_reference(graph):
    rows = graph["rows"]
    for row in rows:
        taps = Counter(t["owner_uid"] for t in row["taps"])
        require(all(n == 2 for n in taps.values()) and
                set(taps).isdisjoint(t["owner_uid"] for t in row["ends"].values()),
                "tap hosts changed")
    require(len(rows) == 7 and all(set(row["ends"]) == {"1", "2"} for row in rows)
            and sorted(len(row["taps"]) for row in rows) == [0, 0, 0, 0, 0, 2, 4]
            and all(row["flow_direction"] is None for row in rows), "unexpected reference revision")
    pts = [pt for row in rows for pt in [*row["ends"].values(), *row["taps"]]]
    require(len({pt["uid"] for pt in pts}) == 20 and all(pt["owner_uid"] for pt in pts),
            "unresolved reference ports")
    require(all(n[0] in ("direction_missing", "confirm_signal_direction_and_loop") or
                n[0] == "signal_port_usage" and n[-1] == 0 or n[0] == "check_signal_port_on_piping"
                for n in graph["review"]), "reference anomaly requires investigation")


def reference_rows(data, graph, graphics, assignments, sources):
    check_assignments(assignments, graph["rows"])
    rows = {row["uid"]: row for row in graph["rows"]}
    owners, bindings = set(), set()

    def expand(point):
        owner = point["owner_uid"]
        owners.add(owner)
        matches = graphics["by_model"].get(owner, [])
        require(len(matches) == 1 and matches[0]["uda"] == "matched"
                and matches[0]["geometry"] and matches[0]["geometry"][2] == "SYMBOL",
                "missing reference owner symbol")
        ports = data["records"][point["uid"]]["fields"]["IObject"]
        return dict(point, port_name=ports.get("Name"), owner=pair.name_row(data, owner),
                    reference_graphics=graphics["by_model"].get(owner, []))

    result = []
    for item in sorted(assignments, key=lambda e: e["location"]):
        row = rows[item["reference"]]
        segments = graphics["by_model"].get(row["uid"], [])
        require(len(segments) == 1 + len(row["taps"]) // 2 and
                all(rep["uda"] == "matched" and rep["geometry"] and
                                 rep["geometry"][2] in ("LINE", "POLY") for rep in segments),
                "unbound signal representation")
        bindings.update(rep["oid"] for rep in segments)
        result.append({"location": item["location"], "category": item["category"],
                       "source": localize(item, sources), "basis": item["basis"],
                       "required": item["required"], "status": "pending",
                       "reference": {"uid": row["uid"], "flow_direction": row["flow_direction"],
                                     "representations": segments,
                                     "ends": {k: expand(v) for k, v in row["ends"].items()},
                                     "taps": [expand(v) for v in row["taps"]]}})
    require(len(bindings) == 10 and len(owners) == 16, "unexpected reference graphic coverage")
    return result, {"distinct_owners": len(owners), "signal_representations": len(bindings)}


def read_source(folder, digest, approved):
    verify(folder, digest)
    expected = {key + suffix for key in ("dwg", "dxf", "ezdxf")
                for suffix in (".json", "-geometry.json")} | {"source.json"}
    require(set(inventory(folder)) == expected, "unexpected capture files")
    meta = read(folder / "source.json")
    require(meta["inputs"] == {k: approved[k] for k in ROUTES}, "unapproved source revision")
    require(meta["tools"]["audit"] == sha(Path(__file__)) and
            meta["tools"]["pair"] == sha(Path(pair.__file__)) and
            meta["tools"]["lock"] == sha(HERE.parents[2] / "Cargo.lock") and
            meta["tools"]["probe_source"] == sha(HERE.parents[2] / "examples/pid266_probe.rs"),
            "capture tools changed")
    rows = {k: read(folder / (k + ".json")) for k in ("dwg", "dxf", "ezdxf")}
    for kind, group in rows.items():
        require(encoded(summarize_sources(group)) == (folder / (kind + "-geometry.json")).read_bytes(),
                "inconsistent source geometry")
    require(not delta(rows["dwg"], rows["dxf"]) and not delta(rows["dxf"], rows["ezdxf"])
            and not any(meta["differences"].values()), "source differences need adjudication")
    verify(folder, digest)
    return rows, meta


def backup_inputs(args, paths):
    for key in ("xml_backup", "exp_backup", "site", "summary"):
        value = getattr(args, key)
        if value is not None:
            paths[key] = value
    require(bool(args.xml_backup) == bool(args.exp_backup), "both backup formats required")
    require(not (args.site or args.summary) or args.xml_backup, "site requires baseline")
    require(not (args.site and args.summary), "choose a single site source")


def reconcile(args, data, approved, hashes, rows):
    if not args.xml_backup:
        return {"status": "unavailable"}
    import backup266

    for k in ("xml_backup", "exp_backup", "site", "summary"):
        if k in hashes:
            require(hashes[k] == approved[k], "wrong revision " + k)
    result = backup266.backup_review(args.xml_backup, args.exp_backup, approved["reference_pid"], data)
    metrics = result["metrics"]
    result["status"] = "matched"
    result["site"] = (decisions.parse_summary(args.summary.read_text(encoding="ascii"), metrics)
                      if args.summary else decisions.site_summary(read(args.site) if args.site else None, metrics))
    for row in rows:
        ref = row["reference"]
        ref["signal_type"] = {"6": "electric", "17": "software_data"}[result["types"][ref["uid"]]]
        ref["database_points"] = sum(run == ref["uid"] for run, *_ in result["relations"])
    return result


def compare(args):
    paths = {"reference_data": args.reference, "reference_pid": args.reference_pid,
             "reference_probe": args.ref_probe, "review": args.review,
             "reference_probe_source": HERE.parents[2] / "examples/pid266_reference.rs",
             "approved": args.approved}
    backup_inputs(args, paths)
    paths["identity_tool"] = HERE / "decisions266.py"
    paths["database_tool"] = HERE / "backup266.py"
    hashes = {k: sha(v) for k, v in paths.items()}
    approved = read(args.approved)
    review = read(args.review)
    require(hashes["review"] == args.review_digest and review["capture"] == args.digest,
            "review for different capture")
    sources, meta = read_source(args.capture, args.digest, approved)
    require(hashes["reference_pid"] == approved["reference_pid"] and
            args.reference_pid.suffix.lower() == ".pid", "wrong reference PID")
    check_input(args.reference, "reference_data", approved["reference_data"])
    data = pair.data_xml(args.reference, native=True)
    graph = check_graph(data)
    require_reference(graph)
    raw = pair.readjson(pair.run_tool([args.ref_probe.resolve(), args.reference_pid.resolve(), args.reference.resolve()],
                                      os.environ.copy(), cwd=args.reference_pid.resolve().parent))
    identity, symbols = decisions.native_identity(args.reference_pid, raw, data)
    graphics = reference_graphics(data, raw)
    for representations in graphics["by_model"].values():
        for binding in representations:
            if binding["oid"] in symbols:
                binding["functional_symbol"] = symbols[binding["oid"]]
    rows, totals = reference_rows(data, graph, graphics, review["items"], sources)
    totals.update(items=len(rows), pending=len(rows), confirmed=0,
                  end_pairs=sum(len(row["ends"]) == 2 for row in graph["rows"]),
                  taps=sum(len(row["taps"]) for row in graph["rows"]),
                  empty_direction=sum(not row["flow_direction"] for row in graph["rows"]),
                  loop_relations=sum("loop" in edge[0].lower() for edge in data["edges"]),
                  source_counts={k: dict(Counter(e["kind"] for e in group)) for k, group in sources.items()},
                  direct_span_candidates={k: len(geometry(group)["links"]) for k, group in sources.items()})
    require(len(rows) == 7 and {i["location"] for i in rows} == {f"C{n:02}" for n in range(1, 8)},
            "expected C01 through C07")
    database = reconcile(args, data, approved, hashes, rows)
    result = {"identity_method": identity, "database": database, "format": "signal266-review-2", "capture": args.digest, "inputs": hashes,
              "source_tools": meta["tools"], "summary": totals, "rows": rows,
              "reference_identity": graphics["doc_identity"], "reference_notes": graph["review"],
              "reference_only": True, "formal_output": "not_tested_here", "accepted": False}
    require(hashes == {k: sha(v) for k, v in paths.items()}, "comparison inputs changed")
    verify(args.capture, args.digest)
    args.out.mkdir(exist_ok=False)
    write(args.out / "review.json", result)
    write(args.out / "reference.json", graphics)
    write(args.out / "assignments.json", review)
    (args.out / "index.html").write_text(render(result, sources), encoding="utf-8", newline="\n")
    print(seal(args.out))
    return 3  # Geometry and reference agreement never authorize engineering acceptance.


def diagram(rows, highlighted, excluded):
    """Small, local-only CAD view. Text and block extents are schematic."""
    picked = {row["id"] for path in highlighted for row in path}
    omitted = {row["id"] for row in excluded}
    pts = [p for row in rows if row["id"] in picked | omitted
           for p in (row.get("points") or [row.get("at")]) if p]
    if not pts:
        return ""
    x, y = zip(*pts)
    x0, y0 = min(x) - 7, -max(y) - 7
    width, height = max(x) - min(x) + 14, max(y) - min(y) + 14
    shapes = [f'<svg viewBox="{x0} {y0} {width} {height}" role="img" aria-label="原图平面示意">']
    for e in sorted(rows, key=lambda e: (e["id"] in picked, e["kind"] == "TEXT")):
        h = e["id"]
        points = e.get("points") or [e.get("at")]
        if not points[0]:
            continue
        if not any(x0-4 <= a <= x0+width+4 and y0-4 <= -b <= y0+height+4 for a, b in points):
            continue
        color = "#00695c" if h in picked else "#ad5211" if h in omitted else "#96a6b2"
        weight = 0.24 if h in picked else 0.13
        shape = ""
        if e["kind"] == "TEXT":
            a, b = e["at"]
            anchor = "middle" if e["insert"] != e["at"] else "start"
            shape = (f'<text x="{a}" y="{-b}" text-anchor="{anchor}" font-size="1.45" '
                     f'stroke="none" fill="{color}">{escape(e["text"])}</text>')
        elif e["kind"] == "CIRCLE":
            shape = f'<circle cx="{e["at"][0]}" cy="{-e["at"][1]}" r="{e["r"]}"/>'
        elif e["kind"] in ("LINE", "LWPOLYLINE") and not any(e.get("bulges", [])):
            tag = "polygon" if e.get("closed") else "polyline"
            coords = " ".join(f"{a},{-b}" for a, b in points)
            shape = f'<{tag} points="{coords}"/>'
        if shape:
            shapes.append(f'<g fill="none" stroke="{color}" stroke-width="{weight}">'
                          f'<title>{escape(h)} {escape(e["style"])}</title>{shape}</g>')
    return "".join(shapes) + "</svg>"


def render(report, sources):
    def label(point):
        obj = point["owner"]
        function = next((g["functional_symbol"] for g in point.get("reference_graphics", [])
                         if g.get("functional_symbol")), "")
        tag = obj["item_tag"] or obj["name"] or ("未命名 · " + function if function else "未命名")
        return escape(f'{tag} · {point["owner_class"]} · 端口 {point["port_name"]} · {point["uid"]}')

    html = ['<!doctype html><html lang="zh"><meta charset="utf-8">'
            '<meta name="viewport" content="width=device-width,initial-scale=1"><title>自控信号逐项复核</title>',
            '<style>body{font:16px/1.6 "Microsoft YaHei",sans-serif;color:#132e41;background:#f1f5f8;'
            'max-width:1150px;margin:30px auto;padding:0 18px}article{padding:20px;margin:18px 0;'
            'background:white;break-inside:avoid}h2{margin:0 0 10px}section{display:grid;'
            'grid-template-columns:repeat(auto-fit,minmax(300px,1fr));gap:14px}svg{width:100%;'
            'height:275px;background:#fafcfd}p,li,pre{overflow-wrap:anywhere;white-space:pre-wrap}'
            'strong{color:#9a4511}small{color:#456}</style>',
            '<h1>自控信号逐项复核 · 仅限授权本机</h1>',
            '<p>7 项待核，7 对参照端、6 个分接，方向原值全部为空。'
            '端序仅用于追溯。缺少正式方向、逻辑端口、回路及跨图去向的独立证明。</p>',
            '<p>绿色为核查范围，橙色为排除图元，灰色为上下文。示意图只画直线、无弧多段线、圆和简化文字。'
            '悬停查看句柄，精确坐标和原始线型见下方明细。手绘 PID 文档标识状态为 '
            + ("缺少 _SPID" if report["reference_identity"] == "missing" else "一致")
            + '。手绘表示绑定仅供对照。</p>']
    database = report.get("database", {})
    if database.get("status") == "matched":
        site = database["site"]
        summary = {"transcribed": "现场截图转录", "original": "现场汇总文件",
                   "unavailable": "未提供现场记录"}[site["status"]]
        html.append(f'<p>双备份核对一致，回路表 {database["metrics"]["project_loops"]} 行。'
                    f'{summary}，已比对 {site.get("matches", 0)} 项。'
                    '端口与分接属于手绘工程，仅供核对。</p>')
    for item in report["rows"]:
        ref = item["reference"]
        html.append(f'<article><h2>{escape(item["location"])}　{escape(item["category"])} · 待核</h2>'
                    f'<p>{escape(item["basis"])}</p><section>')
        for route in ROUTES:
            evidence = item["source"][route]
            names = [" / ".join(e["id"] for e in path) for path in evidence["paths"]]
            html.append(f'<div><b>{route.upper()}</b>' +
                        diagram(sources[route], evidence["paths"], evidence["excluded"]) +
                        '<small>候选及上下文　' + escape(" ｜ ".join(names)) +
                        '<br>排除　' + escape(" / ".join(e["id"] for e in evidence["excluded"])) +
                        '</small></div>')
        signal_kind = {"electric": "电信号", "software_data": "软件 / 数据信号"}.get(ref.get("signal_type"), "未核对")
        html.append('</section><h3>手绘参照</h3><p>类型　' + signal_kind + '　图形表示 ' + str(len(ref["representations"])) +
                    ' 段，端口序号与流向分列。原图逻辑端口、方向、回路和跨图去向均待核。</p><ol>' +
                    "".join("<li>" + label(ref["ends"][k]) + "</li>" for k in ("1", "2")) +
                    '</ol><p>分接　' + ("<br>".join(label(t) for t in ref["taps"]) or "无") +
                    '</p><strong>补证</strong><p>' + escape("。".join(item["required"])) +
                    '</p><details><summary>本机原始记录</summary><pre>' +
                    escape(json.dumps(item, indent=2, ensure_ascii=False)) +
                    '</pre></details></article>')
    return "".join(html) + "</html>"


def summarize_sources(entities):
    geo = geometry(entities)
    lines = strokes(entities)
    nodes = defaultdict(list)
    crossings, overlaps = [], []
    horizontal, vertical = [], []
    for (a, b), ids in sorted(lines.items()):
        for end in (a, b):
            nodes[end].extend(ids)
        if a[1] == b[1]:
            horizontal.append((a, b, ids))
        elif a[0] == b[0]:
            vertical.append((a, b, ids))
    # Orthogonal spans on this sheet. Neither crossing nor overlap implies a tap.
    for (x0, y), (x1, _), h in horizontal:
        for (x, y0), (_, y1), v in vertical:
            if x0 < x < x1 and y0 < y < y1:
                crossings.append({"strokes": sorted([h, v]), "at": [x, y]})
    for spans, axis in ((horizontal, 0), (vertical, 1)):
        for i, (a, b, ids) in enumerate(spans):
            for u, v, others in spans[i + 1:]:
                if a[1-axis] != u[1-axis]:
                    continue
                common = min(b[axis], v[axis]) - max(a[axis], u[axis])
                if common > 0:
                    overlaps.append({"strokes": [ids, others], "length_mm": round(common, 6)})
    geo.update(nodes=[{"at": k, "strokes": sorted(v)} for k, v in sorted(nodes.items())
                      if len(v) > 1 and len(set(v)) > 1 and not any(
                          sorted(v) == sorted(d["strokes"]) for d in geo["duplicates"])],
               crossings=crossings, overlaps=overlaps,
               counts=dict(Counter(e["kind"] for e in entities)))
    return geo


def tools(probe):
    import ezdxf

    return {"probe": sha(probe), "probe_source": sha(HERE.parents[2] / "examples/pid266_probe.rs"),
            "audit": sha(Path(__file__)), "pair": sha(Path(pair.__file__)),
            "python": sha(Path(sys.executable)), "python_version": sys.version,
            "ezdxf": ezdxf.__version__, "ezdxf_init": sha(Path(ezdxf.__file__)),
            "lock": sha(HERE.parents[2] / "Cargo.lock")}


def capture(args):
    inputs = {k: getattr(args, k) for k in ROUTES}
    approval_digest = sha(args.approved)
    approved = read(args.approved)
    require(inputs["dwg"].resolve().parent != inputs["dxf"].resolve().parent, "isolate sources")
    require(inputs["dwg"].stem == inputs["dxf"].stem, "different source names")
    for key, path in inputs.items():
        check_input(path, key, approved[key])
    stamp = tools(args.probe)
    args.out.mkdir(exist_ok=False)
    routes = {}
    for kind, path in inputs.items():
        check_input(path, kind, approved[kind])
        result = subprocess.run([args.probe.resolve(), path.resolve()], capture_output=True,
                                check=True, timeout=120, cwd=args.out)
        rows = pair.readjson(result.stdout)
        write(args.out / (kind + ".json"), rows)
        write(args.out / (kind + "-geometry.json"), summarize_sources(rows))
        routes[kind] = rows
        check_input(path, kind, approved[kind])
    independent = independent_dxf(inputs["dxf"])
    write(args.out / "ezdxf.json", independent)
    write(args.out / "ezdxf-geometry.json", summarize_sources(independent))
    differences = {"dwg_dxf": delta(routes["dwg"], routes["dxf"]),
                   "dxf_ezdxf": delta(routes["dxf"], independent)}
    raw_defaults = sum(a["raw_style"] != b["raw_style"] and
                       (a["raw_style"] or "BYLAYER").upper() == (b["raw_style"] or "BYLAYER").upper()
                       for a, b in zip(routes["dxf"], independent) if a["id"] == b["id"])
    for key, path in inputs.items():
        check_input(path, key, approved[key])
    require(stamp == tools(args.probe) and sha(args.approved) == approval_digest, "changed tools or inputs")
    write(args.out / "source.json", {"inputs": {k: approved[k] for k in ROUTES}, "tools": stamp,
                                    "default_style_spelling": raw_defaults, "gap_mm": GAP, "differences": differences})
    print(seal(args.out))
    return 3 if any(differences.values()) else 0


def worksheet(args):
    """Start a new private review without importing previous answers."""
    approved = read(args.approved)
    read_source(args.capture, args.digest, approved)
    check_input(args.reference, "reference_data", approved["reference_data"])
    graph = check_graph(pair.data_xml(args.reference, native=True))
    require_reference(graph)
    items = []
    for row in graph["rows"]:
        items.append({"reference": row["uid"], "location": "", "category": "", "basis": "",
                      "required": [], "ends": {k: v["uid"] for k, v in row["ends"].items()},
                      "taps": [v["uid"] for v in row["taps"]],
                      "evidence": {k: [] for k in ROUTES}, "exclude": {k: [] for k in ROUTES}})
    check_input(args.reference, "reference_data", approved["reference_data"])
    verify(args.capture, args.digest)
    write(args.out, {"capture": args.digest, "items": items})
    print(sha(args.out))
    return 0


def handoff(route, source_digest, approval_digest, approved):
    require(route in ROUTES and approved, "no transferable decisions")
    rows = [{**{k: item[k] for k in ("location", "signal_type", "direction", "loop", "destination")},
             **item["routes"][route]} for item in approved]
    return {"format": "reviewed-signals-1", "source_sha256": source_digest,
            "route": route, "approval_sha256": approval_digest, "signals": rows}


def check_handoff(source, candidate, digest, approval, expected):
    """Recreate the payload from independently pinned decisions, not from the offered file."""
    route = source.suffix.lower().removeprefix(".")
    require(route in ROUTES and route == expected["route"] and expected["signals"]
            and approval == expected["approval_sha256"], "wrong grant or route")
    check_input(source, route, expected["source_sha256"])
    raw = candidate.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == digest and raw == encoded(expected),
            "mismatched signal handoff")


def decision_step(args):
    """Recheck both seals. The review is never accepted as an approval document."""
    verify(args.report, args.report_digest)
    report = read(args.report / "review.json")
    require(report["format"] == "signal266-review-2" and report["reference_identity"] == "matched",
            "current verified identity required")
    require(report["inputs"]["identity_tool"] == sha(HERE / "decisions266.py")
            and report["inputs"]["database_tool"] == sha(HERE / "backup266.py"),
            "review tools changed")
    assignment = read(args.report / "assignments.json")
    require(report["capture"] == assignment["capture"], "different source receipt")
    inputs = read(args.capture / "source.json")["inputs"]
    sources, meta = read_source(args.capture, report["capture"], inputs)
    items = assignment["items"]
    form = {"format": "signal266-decisions-1", "report": args.report_digest,
            "capture": report["capture"], "items": decisions.blank(items)}
    if args.command == "form":
        from form266 import page

        html = page(report, form, sources, diagram)
        verify(args.report, args.report_digest)
        verify(args.capture, report["capture"])
        args.out.mkdir(exist_ok=False)
        write(args.out / "blank.json", form)
        (args.out / "index.html").write_text(html, encoding="utf-8", newline="\n")
        print(seal(args.out))
        return 0

    raw = args.decisions.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == args.decisions_digest, "wrong decision receipt")
    submitted = pair.readjson(raw)
    require(submitted.keys() == form.keys() and all(submitted[k] == form[k] for k in form if k != "items"),
            "wrong decision format, source or report")
    results, approved = decisions.adjudicate(sources, items, submitted["items"])
    require(sha(args.decisions) == args.decisions_digest, "decisions changed")
    verify(args.report, args.report_digest)
    verify(args.capture, report["capture"])
    if args.command == "check-handoff":
        route = args.source.suffix.lower().removeprefix(".")
        require(route in ROUTES, "expected original drawing")
        expected = handoff(route, meta["inputs"][route], args.decisions_digest, approved)
        check_handoff(args.source, args.reviewed_signals, args.signals_digest,
                      args.decisions_digest, expected)
        print("Verified approved subset only. Formal export and engineering acceptance not tested.")
        return 3 if results["pending"] else 0
    args.out.mkdir(exist_ok=False)
    write(args.out / "verdict.json", dict(results, receipt=args.decisions_digest,
                                          report=args.report_digest, capture=report["capture"]))
    write(args.out / "decisions.json", submitted)
    if approved:
        for route in ROUTES:
            write(args.out / (route + "-reviewed-signals.json"),
                  handoff(route, meta["inputs"][route], args.decisions_digest, approved))
    print(seal(args.out))
    return 3 if results["pending"] or not approved else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    cap = commands.add_parser("capture")
    for name in ("dwg", "dxf", "approved", "probe", "out"):
        cap.add_argument("--" + name, type=Path, required=True)
    comp = commands.add_parser("compare")
    for name in ("capture", "approved", "review", "reference", "reference-pid", "ref-probe", "out"):
        comp.add_argument("--" + name, type=Path, required=True)
    for name in ("xml-backup", "exp-backup", "site", "summary"):
        comp.add_argument("--" + name, type=Path)
    comp.add_argument("--digest", required=True)
    comp.add_argument("--review-digest", required=True)
    form = commands.add_parser("worksheet")
    for name in ("capture", "approved", "reference", "out"):
        form.add_argument("--" + name, type=Path, required=True)
    form.add_argument("--digest", required=True)
    for name in ("form", "decide", "check-handoff"):
        step = commands.add_parser(name)
        for field in ("capture", "report"):
            step.add_argument("--" + field, type=Path, required=True)
        if name == "check-handoff":
            step.add_argument("--source", type=Path, required=True)
            step.add_argument("--reviewed-signals", type=Path, required=True)
            step.add_argument("--signals-digest", required=True)
        else:
            step.add_argument("--out", type=Path, required=True)
        step.add_argument("--report-digest", required=True)
        if name != "form":
            step.add_argument("--decisions", type=Path, required=True)
            step.add_argument("--decisions-digest", required=True)
    check = commands.add_parser("verify")
    check.add_argument("folder", type=Path)
    check.add_argument("digest")
    args = parser.parse_args()
    try:
        if args.command == "capture":
            return capture(args)
        if args.command == "compare":
            return compare(args)
        if args.command == "worksheet":
            return worksheet(args)
        if args.command in ("form", "decide", "check-handoff"):
            return decision_step(args)
        verify(args.folder, args.digest)
        print("verified")
        return 0
    except (ValueError, OSError, KeyError, TypeError, IndexError, AttributeError,
            ImportError, ET.ParseError, zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        print("blocked:", exc, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
