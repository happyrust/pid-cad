"""Build an offline per-source review queue. No evidence here grants placement rights."""
import argparse
from collections import Counter, defaultdict
import csv
import hashlib
import html
import json
from pathlib import Path
import re

from observations import require
from run_paths import check_run

ROLE = {"element": "元件", "connector": "页间连接符", "label_template": "标签模板",
        "line_style": "线型", "annotation": "注释", "placeholder": "空占位"}
CHECKS = {
    "element": "核原点、规格、位号和属性。按用途逐端核对连接、材料清单及保存重开。",
    "connector": "核图签、版次、两端身份与流向。断开、恢复并在两图重开后追踪。",
    "label_template": "核宿主和字段替换、字高与角度。改值后核显示、撤销和打印。",
    "line_style": "核工艺或信号用途、线宽、箭头、交叉与纸面比例，回读图纸和 PDF。",
    "annotation": "核区域、打断与宿主关系，验证出图并确认不进入材料清单。",
    "placeholder": "确认不能插入图纸或加入材料清单。",
}
REASONS = {
    "unconfirmed origin": "原始插入点缺证",
    "undeclared points": "原件点记录与声明不一致",
    "unresolved view": "未能确认显示视图",
    "non-unique or missing connection view": "连接点视图不唯一或缺失",
}


def csv_cell(value):
    text = str(value)
    if text.lstrip().startswith(("=", "+", "-", "@")):
        return "'" + text
    return text


def evidence_state(role, problem, scope, usage):
    if role == "placeholder":
        return "排除"
    if problem:
        return "待补证"
    if scope:
        return "限定规格"
    return "实图待核" if usage else "补样待核"


def queue(catalog, ledger, folder):
    samples = {}
    for row in ledger:
        require(row["id"] not in samples, "duplicate evidence")
        samples[row["id"]] = row
    specs = defaultdict(list)
    for profile in catalog["reviewed"]["inline_mm"]:
        specs[profile["source"]["symbol_sha256"]].append(
            f'{profile["family"]} {profile["angle_deg"]}° {profile["nominal"]}')
    results = []
    seen = set()
    for item in sorted(catalog["entries"], key=lambda e: (-e["usage"], e["path"])):
        key, role, usage = item["id"], item["role"], item["usage"]
        require(re.fullmatch("[a-f0-9]{64}", key) and key not in seen, "invalid identity")
        require(role in ROLE and type(usage) is int and usage >= 0, "invalid role or references")
        seen.add(key)
        file = ""
        if role != "placeholder":
            row = samples.pop(key, None)
            require(row and row["source"] == item["sha256"] and row["geometry"] == item["view_sha256"]
                    and row["role"] == role and row["usage"] == usage
                    and row["sample_required"] is (not usage), "inconsistent evidence")
            if not usage:
                file = key + ".dxf"
                require(row.get("file") == file, "incorrect fixture")
                path = folder / file
                require(path.is_file() and path.resolve().parent == folder.resolve(), "missing fixture")
                with path.open("rb") as stream:
                    require(hashlib.file_digest(stream, "sha256").hexdigest() == row.get("sha256"),
                            "changed fixture")
        else:
            require(key not in samples and usage == 0, "placeholder has evidence")
        scope = "、".join(specs.get(item["sha256"], [])) if role == "element" else ""
        error = item.get("error")
        results.append(dict(id=key, name=item["title"], role=ROLE[role], path=item["path"],
                            usage=usage, points=len(item["ports"]), scope=scope,
                            state=evidence_state(role, error, scope, usage),
                            problem=REASONS.get(error, error or "") if role != "placeholder" else "",
                            sample=file, action=CHECKS[role]))
    require(not samples, "unmatched ledger entries")
    return results


HEAD = """<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<title>AutoPID · 元件逐项核验</title>
<style>
*{box-sizing:border-box}body{margin:0;font:14px/1.6 'Microsoft YaHei',sans-serif;background:#f3f6f9;color:#172e42}
header{padding:22px 3vw;background:#102e43;color:white}h1{font-size:23px;font-weight:600;margin:0 0 7px}
p{margin:4px 0}header a{color:#a4e1f5;margin-right:18px}nav{position:sticky;top:0;display:flex;align-items:center;flex-wrap:wrap;gap:8px;padding:12px 3vw;background:white;border-bottom:1px solid #c8d3db}
section{padding:14px 3vw;overflow:auto}input,select,button{font:inherit;border:1px solid #b5c4d2;border-radius:5px;padding:6px 10px;color:inherit;background:white}
input{min-width:265px}output{margin-left:auto}button{cursor:pointer}table{width:100%;border-collapse:collapse;background:white;text-align:left}
td,th{border-bottom:1px solid #dfe6eb;vertical-align:top;padding:10px}th{background:#e4edf3;font-weight:600}
td:first-child{width:32%;min-width:220px}td:last-child{min-width:230px;width:35%}td:nth-child(2){white-space:nowrap}
small{display:block;color:#4e687c;overflow-wrap:anywhere}a{color:#006599}tr[data-state="待补证"]{background:#fff3da}
strong{color:#8d4003}button:hover{background:#e4edf3}a:focus,button:focus{outline:2px solid #008a99}
</style><header><h1>AutoPID　元件逐项核验</h1>
<p>按在图引用次数排序。补样用于核对几何和连接点，未签收前不开放新的工程操作。</p>
<p><a href="../index.html">打开原生图册</a><a href="review.csv">下载核验表</a></p></header>"""
FOOT = """</tbody></table></section><script>
const q=document.querySelector('input'),[role,state]=document.querySelectorAll('select'),
all=Array.from(document.querySelectorAll('tbody tr')),count=document.querySelector('output');
function update(){let n=0,s=q.value.trim().toLowerCase();for(const r of all){
r.hidden=!(r.textContent.toLowerCase().includes(s)&&(!role.value||r.dataset.role===role.value)&&(!state.value||r.dataset.state===state.value));if(!r.hidden)n++}
count.textContent=n+' / '+all.length+' 项'}
for(const el of [q,role,state])el.addEventListener('input',update);
document.querySelector('button').onclick=()=>{q.value=role.value=state.value='';update()};update();
</script></html>"""


def write_report(items, out, revision):
    out.mkdir(parents=True, exist_ok=False)
    counts = Counter(r["state"] for r in items)
    manifest = dict(revision=revision, states=counts, rows=len(items), release_authorized=False,
                    sample_count=sum(bool(r["sample"]) for r in items))
    (out / "counts.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf8")
    fields = ["稳定编号", "中文候选名", "用途", "原始相对路径", "在图引用", "连接点数", "已核规格", "证据状态",
              "缺口", "样图文件", "核验动作", "独立复核结论", "复核人", "证据编号"]
    with (out / "review.csv").open("w", encoding="utf-8-sig", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(fields)
        for row in items:
            writer.writerow([csv_cell(v) for v in row.values()] + ["", "", ""])
    parts = [HEAD, '<nav><input type="search" aria-label="搜索" placeholder="搜索中英文名称、目录或规格">']
    for label, values in (("用途", ROLE.values()), ("证据状态", sorted(counts))):
        parts.append(f'<select aria-label="{label}"><option value="">全部{label}</option>')
        for v in values:
            parts.append(f'<option>{html.escape(v)}</option>')
        parts.append("</select>")
    parts.append('<button>清空</button><output aria-live="polite"></output></nav><section><table>'
                 '<thead><tr><th>元件及目录</th><th>用途及状态</th><th>引用</th><th>点数</th>'
                 '<th>独立复核</th></tr></thead><tbody>')
    for row in items:
        e = {k: html.escape(str(v), quote=True) for k, v in row.items()}
        link = f'<a href="../samples/{e["sample"]}">查看 DXF 补样</a>' if e["sample"] else ""
        parts.append(f'<tr data-role="{e["role"]}" data-state="{e["state"]}">'
                     f'<td>{e["name"]}<small>{e["path"]}</small><small>{e["id"][:12]}</small></td>'
                     f'<td>{e["role"]} · {e["state"]}<small>{e["scope"]}</small></td>'
                     f'<td>{e["usage"]}</td><td>{e["points"]}</td><td><strong>{e["problem"]}</strong>'
                     f'<div>{e["action"]}</div>{link}</td></tr>')
    (out / "index.html").write_text("".join(parts) + FOOT, encoding="utf8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("delivery", type=Path)
    args = parser.parse_args()
    base = args.delivery.resolve()
    out = base / "review"
    repo = Path(__file__).resolve().parents[2]
    check_run(parser, out, repo)
    require(not base.is_relative_to(repo) and not out.exists(), "choose a new private review directory")
    raw = (base / "catalog.json").read_bytes()
    c = json.loads(raw)
    samples = base / "samples"
    require(samples.resolve().parent == base, "untrusted samples directory")
    rows = queue(c, json.loads((samples / "ledger.json").read_bytes()), samples)
    write_report(rows, out, hashlib.sha256(raw).hexdigest())
    print(len(rows), dict(Counter(x["state"] for x in rows)))


if __name__ == "__main__":
    main()
