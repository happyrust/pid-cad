"""Generate a read-only local source catalogue. No CAD permissions are granted."""

import argparse
from collections import Counter
import csv
import html
import io
import json
import math
from pathlib import Path
from zipfile import ZipFile

from catalog import digest, inventory, library_bytes
from native import decode_view, encode
from observations import ARCHIVE, rows, require
from properties import source_properties
from run_paths import check_run

ROLE = dict(
    element="元件",
    connector="页间连接符",
    line_style="线型",
    label_template="标签模板",
    annotation="注释",
    placeholder="空占位",
)
ROLE_BY_TYPE = {
    "OPC": "connector",
    "Label": "label_template",
    "PipeRun": "line_style",
    "SignalRun": "line_style",
    "ItemNote": "annotation",
    "AreaBreak": "annotation",
    "_Gap": "annotation",
    "Package": "annotation",
}
ELEMENTS = {
    "Vessel",
    "Exchanger",
    "PipingComp",
    "Instrument",
    "EquipmentOther",
    "Nozzle",
    "Mechanical",
    "System",
    "InstrLoop",
}
CATEGORIES = {
    "Equipment": "设备",
    "Equipment Components": "设备部件",
    "Instrumentation": "仪表",
    "Piping": "管道",
    "Design": "设计",
}
NAMES = {
    "Globe Valve Type 1": "截止阀一型",
    "Globe Valve Type 2": "截止阀二型",
    "Angle Check Valve": "角式止回阀",
    "Off-Drawing": "跨图页间连接符",
    "Off-Unit": "跨单元连接符",
    "Filter": "过滤器",
    "Electric Heater": "电加热器",
    "Heat Exchanger": "换热器",
    "Heat Exchanger 02": "换热器 02",
    "Number": "编号",
    "Remarks": "备注",
    "Nominal Diameter in": "公称直径（英寸）",
    "Nominal Diameter mm": "公称直径（毫米）",
    "Opening Action": "开启动作",
    "Flow Direction": "流向",
    "Vent Stack": "放空立管",
    "Configuration Type2": "配置类型 2",
    "Piping Materials Class": "管道材料等级",
    "Relief Reducing Valve Type 1": "泄压减压阀一型",
    "Relief Reducing Valve Type 2": "泄压减压阀二型",
    "gap-lines": "直线间隙",
    "gap-curves": "曲线间隙",
    "Cleaning Tee": "清扫三通",
    "Injection Mixer": "注入混合器",
    "New Item": "空占位",
    "AG-UG": "地上与埋地分界",
    "Piping Materials Class 02": "管道材料等级 02",
    "Piping Materials Class 03": "管道材料等级 03",
}


SEARCH_TERMS = [line.split("\t") for line in
                Path(__file__).with_name("search_terms.tsv").read_text(encoding="utf8").splitlines()]


def aliases(path):
    name = " ".join(Path(path).stem.lower().split())
    return " ".join(value for phrase, value in SEARCH_TERMS if phrase.lower() in name)


def classify(row, kind):
    if row["index"]:
        require(len(row["index"]) == 1 and row["index"][0]["ItemType"] == kind, "conflicting role")
    if kind is None and not row["displayed"]:
        return "placeholder"
    require(kind in ROLE_BY_TYPE or kind in ELEMENTS, "unresolved native role")
    return ROLE_BY_TYPE.get(kind, "element")


def coordinates(primitive):
    """Sample curves for thumbnails only. Numeric geometry remains in the source."""
    ((kind, shape),) = primitive.items()
    if kind == "Line":
        return [shape["start"], shape["end"]]
    if kind == "Polyline":
        pts = shape["vertices"]
        return pts + pts[:1] if shape["is_closed"] else pts
    if kind in ("Arc", "Circle"):
        x, y = shape["center"]
        r = shape["radius"]
        start = shape.get("start_angle", 0)
        if kind == "Circle":
            sweep = math.tau
        else:
            sign = -1 if shape["clockwise"] else 1
            sweep = sign * (((shape["end_angle"] - start) * sign) % math.tau or math.tau)
        return [
            (x + r * math.cos(start + sweep * i / 96), y + r * math.sin(start + sweep * i / 96))
            for i in range(97)
        ]
    if kind == "BSpline":
        from scipy.interpolate import BSpline

        poles = shape["poles"]
        weights = shape.get("weights") or [1] * len(poles)
        knots = shape["knots"]
        degree = len(knots) - len(poles) - 1
        curve = BSpline(
            knots, [(x * w, y * w, w) for (x, y), w in zip(poles, weights, strict=True)], degree
        )
        start, end = knots[degree], knots[-degree - 1]
        return [
            (x / w, y / w) for x, y, w in curve([start + (end - start) * i / 160 for i in range(161)])
        ]
    if kind == "Text":
        return [shape["at"]]
    raise ValueError("unhandled primitive")


def preview(view):
    paths, labels, vertices = [], [], []
    for item in view["displayed"]:
        primitive = item["primitive"]
        if "Text" in primitive:
            x, y = primitive["Text"]["at"]
            info = item["lettering"]
            height = info["height_m"] or info.get("letter_height_m") or 0.003
            text = primitive["Text"]["text"]
            theta = info["rotation_rad"]
            anchor = {"Left": "start", "Right": "end", "Center": "middle"}[info["alignment"]]
            shift = {"start": 0, "middle": 0.5, "end": 1}[anchor]
            width = height * max(1, len(text)) * 0.8
            for u in (-shift * width, (1 - shift) * width):
                for v in (-height * 0.4, height * 1.2):
                    vertices.append(
                        (
                            x + u * math.cos(theta) - v * math.sin(theta),
                            y + u * math.sin(theta) + v * math.cos(theta),
                        )
                    )
            labels.append((x, y, theta, height, anchor, text))
            continue
        boundary = primitive.get("Boundary")
        chunks = boundary["members"] if boundary else [primitive]
        style = item.get("style") or {}
        for shape in chunks:
            pts = coordinates(shape)
            vertices.extend(pts)
            paths.append((pts, style, bool(boundary)))
    if not vertices:
        return '<span class="blank">无显示图形</span>'
    require(all(math.isfinite(v) for pair in vertices for v in pair), "nonfinite coordinate")
    x, y = zip(*vertices)
    size = max(max(x) - min(x), max(y) - min(y), 1e-8)
    scale = 124 / size
    cx, cy = (max(x) + min(x)) / 2, (max(y) + min(y)) / 2

    def project(a, b):
        return round(90 + (a - cx) * scale, 3), round(72 - (b - cy) * scale, 3)

    svg = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 180 144" aria-hidden="true">']
    for pts, style, boundary in paths:
        coords = " ".join(f"{a},{b}" for a, b in (project(*p) for p in pts))
        rgb = style.get("rgb") or [41, 71, 97]
        color = "rgb(" + ",".join(str(int(k)) for k in rgb) + ")"
        dash = ' stroke-dasharray="4 2"' if style.get("dash_mm") else ""
        if boundary:
            dash = ' stroke-dasharray="2 1"'
        svg.append(
            f'<polyline points="{coords}" fill="none" stroke="{color}" stroke-width="1.1"{dash}/>'
        )
    for x, y, theta, h, anchor, label in labels:
        u, v = project(x, y)
        svg.append(
            f'<text x="{u}" y="{v}" font-size="{h * scale:.3f}" text-anchor="{anchor}" '
            f'transform="rotate({-math.degrees(theta):.3f} {u} {v})">{html.escape(label)}</text>'
        )
    return "".join(svg) + "</svg>"


def describe(row, kind, usage, verified):
    role = classify(row, kind)
    name = row["name"].strip()
    label = NAMES.get(name, name)
    category = CATEGORIES[row["path"].split("/")[0]]
    if "repeated_name" in row["issues"]:
        label = f"{label} · {row['directory']}"
    detail = []
    if not row["index"]:
        detail.append("无目录索引，已读原件属性" if kind else "无目录索引和业务类型")
    if "repeated_name" in row["issues"]:
        detail.append("同名，按目录区分")
    if "repeated_bytes" in row["issues"]:
        detail.append("同内容，保留各自路径")
    if name != row["name"]:
        detail.append("保留路径中的空格")
    if role == "placeholder":
        status = "不适用"
        detail.append("空视图，无可放置图形")
    elif verified:
        status = "限定规格"
        detail.append("仅限本次已核规格，未切换默认")
    elif role in ("element", "connector"):
        status = "只读预览"
        detail.append("未签收工程放置及连接条件")
    else:
        status = "只读预览"
        detail.append(
            {
                "annotation": "注释图形参考，不接管",
                "label_template": "标签排版参考，未验证属性替换",
                "line_style": "线型示意，未验证制图输出",
            }[role]
        )
    return dict(
        path=row["path"],
        label=label,
        category=category,
        role=ROLE[role],
        kind=kind or "",
        status=status,
        reason="。".join(detail),
        occurrences=usage,
        sha256=row["sha256"],
        view_sha256=row["view_sha256"],
        indexed=bool(row["index"]),
        displayed=row["displayed"],
    )


def render(entries):
    page = [HEAD]
    for i, (row, svg) in enumerate(entries):
        e = {k: html.escape(str(v), quote=True) for k, v in row.items()}
        extra = " · ".join(filter(None, [row.get("code"), row.get("type_code"), aliases(row["path"])]))
        search = html.escape(
            " ".join(
                str(row[k]) for k in ("category", "role", "label", "path", "kind", "status", "reason")
            ) + " " + extra + " " + row["path"].replace("/", "\\"),
            quote=True,
        )
        page.append(
            f'<article data-key="{search}" data-kind="{e["role"]}" data-state="{e["status"]}">'
            f'<div class="top"><small>{i + 1:03d}　{e["role"]}</small><strong>{e["status"]}</strong></div>'
            f'<div class="preview">{svg}</div><h2>{e["label"]}</h2>'
            f"<p>{e['path']}</p><p>{html.escape(extra)}</p><details><summary>来源与核对结果</summary>"
            f"<p>{e['reason']}</p><p>默认视图 {e['displayed']} 笔 · 历史引用 {e['occurrences']} 次</p>"
            f"<p>SHA-256　{e['sha256']}</p></details></article>"
        )
    return "".join(page) + FOOT


HEAD = (
    """<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>AutoPID · 原生元件目录</title><style>
*{box-sizing:border-box}body{margin:0;background:#f2f5f8;color:#17324b;font:14px 'Microsoft YaHei',sans-serif}
header{background:#102e43;color:white;padding:26px 4vw 20px}h1{margin:0 0 8px;font-size:25px;font-weight:600}
header p{color:#cfdee9;line-height:1.7;margin:3px 0}nav{display:flex;gap:10px;padding:16px 4vw;align-items:center;
background:#fff;position:sticky;top:0;z-index:2;flex-wrap:wrap;border-bottom:1px solid #d5dfe8}
input,select,button{border:1px solid #bacbd8;border-radius:6px;padding:9px 12px;background:#fff;color:#17324b;font:inherit}
button{cursor:pointer}input{width:min(100%,370px)}output{margin-left:auto;font-weight:600}
main{display:grid;grid-template-columns:repeat(auto-fill,minmax(min(245px,100%),1fr));gap:14px;padding:18px 4vw}
article{border:1px solid #dce4ec;border-radius:10px;background:white;min-width:0;padding:15px}
article[hidden]{display:none}.top{display:flex;align-items:center;justify-content:space-between;gap:5px}
small{color:#556d82;font-size:12px}strong{font-size:12px;color:#496474;background:#edf2f5;padding:4px 7px;border-radius:4px}
[data-state="限定规格"] strong{color:#10674e;background:#d7f5e8}.preview{display:grid;place-items:center;height:154px}
svg{height:145px;max-width:100%}h2{font-weight:600;font-size:15px;overflow-wrap:anywhere;margin:6px 0 0}
article p{color:#546a7b;font-size:12px;line-height:1.6;overflow-wrap:anywhere;margin:6px 0}
summary{color:#1b678c;font-size:13px;cursor:pointer}details{margin-top:12px}#empty{padding:0 4vw}
</style><header><h1>AutoPID　原生元件目录</h1>
<p>授权环境 · 只读核对　｜　缩略图用于辨认，统一线宽、示意虚线及填充边界。尺寸和样式以原件为准。</p>
<p>工程验证仅覆盖两型截止阀的五组规格。其他条目不开放自动接管。</p></header>
<nav><input type="search" aria-label="检索" placeholder="检索名称、别名、编码、路径、类别或用途">
<select aria-label="用途"><option value="">全部用途</option>"""
    + "".join(f"<option>{v}</option>" for v in ROLE.values())
    + """</select>
<select aria-label="状态"><option value="">全部状态</option><option>限定规格</option><option>只读预览</option>
<option>不适用</option></select><button>清空</button><output aria-live="polite"></output></nav><main>"""
)
FOOT = """</main><p id="empty" hidden>没有匹配条目，请调整检索条件。</p><script>
const q=document.querySelector('input'), [role,state]=document.querySelectorAll('select'),
items=Array.from(document.querySelectorAll('article')), count=document.querySelector('output');
function update(){let n=0;const text=q.value.trim().toLowerCase();
for (const el of items){el.hidden=!(el.dataset.key.toLowerCase().includes(text)
&&(!role.value||el.dataset.kind===role.value)&&(!state.value||el.dataset.state===state.value));
if(!el.hidden)n++}
count.textContent=n+' / '+items.length+' 项';document.getElementById('empty').hidden=!!n}
for(const el of [q,role,state])el.addEventListener('input',update);
document.querySelector('button').onclick=()=>{q.value=role.value=state.value='';update()};update();
</script></html>"""


def verified_families(receipts, source_hash):
    """Require a source-bound receipt and its unmodified drawings before labelling a family."""
    from readback import VARIANTS

    if receipts is None:
        return set()
    receipt = json.loads(receipts.read_bytes())
    cases = receipt["cases"]
    require(
        receipt["native_asset"] is True
        and receipt["source_checked"] is True
        and set(cases) == set(VARIANTS),
        "complete native receipts required",
    )
    require(source_hash == ARCHIVE, "unexpected library")
    families, processes = set(), set()
    for key, case in cases.items():
        first, second = case["windows"]
        identity = first["identity"]
        require(
            case["variant"] == key
            and case["cold_edit_undo"]
            and case["source_checked"] is True
            and case["native_asset"] is True
            and first["clean_exit"]
            and second["clean_exit"]
            and identity == second["identity"]
            and (identity["family"], identity["angle"], identity["nominal"]) == VARIANTS[key]
            and first["points"] == second["points"]
            and first["drawing"] == second["source"]
            and len(set(identity["ports"].values())) == 2,
            "native receipt mismatch",
        )
        for win, name in ((first, "inserted.dwg"), (second, "resaved.dwg")):
            require(win["pid"] not in processes, "reused desktop process")
            processes.add(win["pid"])
            path = receipts.parent / key / name
            require(
                path.is_file() and digest(path.read_bytes()) == win["drawing"],
                "drawing digest mismatch",
            )
        families.add(identity["family"])
    return families


def build_book(source, reader, out, receipts=None):
    raw = library_bytes(source)
    require(digest(raw) == ARCHIVE, "expected the reference library")
    inv = inventory(raw)
    with ZipFile(source) as package:
        uses = Counter(
            r["FileName"].lstrip("\\").replace("\\", "/").replace("~~", "'")
            for r in rows(package, "Representation", ("FileName",))
        )
    passed = verified_families(receipts, digest(raw))
    entries = []
    with ZipFile(io.BytesIO(raw)) as z:
        for row in inv["rows"]:
            data = z.read(row["path"])
            view = decode_view(reader, data)
            require(view["complete"], "incomplete view")
            row.update(displayed=len(view["displayed"]), view_sha256=view["view_sha256"])
            kind = source_properties(data).get("_Item Type")
            item = describe(row, kind, uses[row["path"]], row["family"] in passed)
            entries.append((item, preview(view)))
    allrows = [i for i, _ in entries]
    paths = {r["path"] for r in allrows}
    require(len(paths) == len(allrows) == 728, "invalid identity count")
    orphaned = {k: v for k, v in uses.items() if k.casefold().endswith(".sym") and k not in paths}
    result = dict(
        archive_sha256=ARCHIVE,
        inventoried=len(paths),
        displayed=sum(bool(r["displayed"]) for r in allrows),
        purposes=dict(Counter(r["role"] for r in allrows)),
        statuses=dict(Counter(r["status"] for r in allrows)),
        reference_only=orphaned,
        index_only=inv["index_only"],
        indexed=inv["summary"]["indexed"],
        used=sum(r["occurrences"] > 0 for r in allrows),
        source_flags=inv["summary"]["issues"],
        verified_graphic_sources=len(passed),
        verified_placement_sources=len(passed),
        verified_connection_sources=len(passed),
        verified_variants=5 if passed else 0,
        default_changed=False,
        automatic_admissions=0,
    )
    out.mkdir(parents=True, exist_ok=False)
    (out / "catalogue.html").write_text(render(entries), encoding="utf8")
    (out / "register.json").write_bytes(encode(dict(summary=result, rows=allrows)))
    with (out / "register.csv").open("w", encoding="utf-8-sig", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(allrows[0]))
        writer.writeheader()
        for row in allrows:
            writer.writerow(
                {
                    k: "'" + v
                    if isinstance(v, str) and v.lstrip().startswith(("=", "+", "-", "@"))
                    else v
                    for k, v in row.items()
                }
            )
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--receipts", type=Path)
    args = parser.parse_args()
    check_run(parser, args.out, Path(__file__).resolve().parents[2])
    out = args.out.resolve()
    if out.exists() or out.is_relative_to(Path(__file__).resolve().parents[2]):
        parser.error("choose a fresh private output folder")
    result = build_book(args.archive, args.reader, out, args.receipts)
    print(
        json.dumps(
            {k: v for k, v in result.items() if k not in ("reference_only", "index_only")},
            ensure_ascii=False,
        )
    )
