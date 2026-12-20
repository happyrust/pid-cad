"""Local-only, editable HTML worksheet for independent instrumentation review."""
from html import escape
import json


def page(report, form, sources, diagram):
    def dropdown(name, pairs):
        return f'<select name="{name}">' + "".join(
            f'<option value="{v}">{label}</option>' for v, label in pairs) + "</select>"

    def field(label, name, placeholder="", kind="text"):
        return (f'<label>{label}<input name="{name}" type="{kind}" maxlength="1024" '
                f'placeholder="{escape(placeholder)}" autocomplete="off"></label>')

    data = json.dumps(form, ensure_ascii=True).replace("<", "\\u003c")
    html = ["""<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>自控信号逐项裁决</title>
<style>
*{box-sizing:border-box}body{margin:0 auto;padding:24px;max-width:1200px;background:#eef3f6;color:#19354a;
font:15px/1.65 'Microsoft YaHei',sans-serif}h1,h2,h3,p{margin:0 0 12px}
header,article{border:1px solid #d6e1e7;background:white;border-radius:10px;padding:22px;margin-bottom:18px}
header{border-top:5px solid #076b61}small{color:#526575}article,div,section,label{min-width:0;overflow-wrap:anywhere}
nav{display:flex;gap:8px;align-items:center;flex-wrap:wrap;position:sticky;top:0;padding:12px;background:#17384a;
color:white;border-radius:8px;margin-bottom:18px;z-index:1}nav span{flex:auto}
button,.upload{border:0;background:#dbfff3;color:#124841;font:inherit;padding:7px 14px;border-radius:5px;cursor:pointer}
.upload{background:#edf2f5;color:#1a4255}.upload input{width:1px;height:1px;opacity:0}
article{scroll-margin-top:100px}h2{font-size:20px}.grid{display:grid;gap:14px;grid-template-columns:repeat(2,minmax(0,1fr))}
section{background:#f6fafb;border:1px solid #dfebef;padding:12px;border-radius:7px}
svg{display:block;width:100%;height:252px;background:white}input,select,textarea{border:1px solid #adbdc8;
border-radius:5px;font:inherit;background:white;color:#12374c;padding:6px 9px;width:100%;display:block}
label{display:block;margin-bottom:7px}details{margin:12px 0}summary{cursor:pointer;color:#006c60}
b{color:#96500b}pre{font-size:13px;white-space:pre-wrap}#msg{color:#fff5b3;width:100%}
article[data-state=confirmed]{border-left:5px solid #00876e}article[data-state=excluded]{border-left:5px solid #915738}
@media(max-width:730px){body{padding:8px}.grid{grid-template-columns:1fr}article,header{padding:13px}nav{position:static}}
@media print{nav{display:none}article{break-before:page}body{padding:0}}
</style>
<header><small>仅限授权本机使用　/　原始图纸自控复核</small>
<h1>自控信号逐项裁决</h1>
<p>先核图面和设计资料，再填写裁决。绿色标示核查范围，橙色为排除候选。图形仅供定位。端序与方向分开，回路号和收发端需有独立依据。</p>
<p>① 填写结论和证据　② 确认项分别填两路图元和逻辑点　③ 导出 JSON 并交独立复核。未填完可保存草稿。关闭页面前请导出，本页不联网、不自动保存。</p>
<small>点格式为原图宿主句柄.逻辑点号。同一分接宿主逐对填写逻辑点。分接点与线段分别用空格分隔，线段按 A 至 B 路径列出。功能块可用闭合轮廓或投票标识定位，框线不得作信号段。目的地同页填 same_sheet，跨图填已核去向。排除项仅填依据，清空连接字段。</small></header>
<nav><span id="count" role="status"></span><label class="upload">载入草稿<input type="file" id="import" accept=".json"></label>
<button id="save" type="button">导出裁决 JSON</button><div id="msg" aria-live="polite"></div></nav>"""]
    for row in report["rows"]:
        loc = escape(row["location"])
        html.append(f'<article id="{loc}"><h2>{loc}　{escape(row["category"])}</h2>'
                    '<p><b>需核实　</b>' + escape("。".join(row["required"])) + '</p><div class="grid">')
        for k in ("dwg", "dxf"):
            entry = row["source"][k]
            html.append("<section><strong>" + k.upper() + "</strong>" +
                        diagram(sources[k], entry["paths"], entry["excluded"]))
            html.append("<details><summary>展开图元清单</summary><pre>" +
                        escape("\n".join("  ".join((e["id"], e["kind"], e["style"], e.get("text", "")))
                                         for path in entry["paths"] for e in path)) +
                        "</pre>排除作为线段　" + escape(" / ".join(x["id"] for x in entry["excluded"])) +
                        "</details><div class='grid'>" + field("A 端逻辑点", k+".a") +
                        field("B 端逻辑点", k+".b") + field("分接点", k+".taps") +
                        field("线段句柄", k+".strokes") + "</div></section>")
        html.append('</div><h3>独立裁决</h3><div class="grid"><label>结论' +
                    dropdown("status", [("pending", "待核"), ("confirmed", "确认"), ("excluded", "排除")]) +
                    "</label>" + field("裁决人员", "reviewer") + field("资料名称或代号", "document") +
                    field("资料版次", "revision") + field("页码 / 行号 / 定位", "locator") +
                    field("裁决日期", "date", kind="date") + "<label>信号类型" +
                    dropdown("signal_type", [("", "未核准"), ("electric", "电信号"),
                                             ("software_data", "软件 / 数据")]) + "</label><label>方向" +
                    dropdown("direction", [("", "未核准"), ("A_to_B", "A → B"), ("B_to_A", "B → A"),
                                           ("bidirectional", "双向")]) + "</label>" +
                    field("回路标识", "loop") + field("去向", "destination", "同页填 same_sheet") +
                    '</div><label>判定依据及差异处理<input name="reason" maxlength="1024"></label></article>')
    html.append('<script>const seed=' + data + ';\n' + SCRIPT + '</script></html>')
    return "".join(html)


SCRIPT = r"""
const el=id=>document.getElementById(id);
const msg=t=>el("msg").textContent=t;
const listFields=new Set(["taps","strokes"]);
function controls(data,mode){
  for(const row of data.items){
    for(const input of el(row.location).querySelectorAll("[name]")){
      const names=input.name.split("."), key=names.at(-1);
      const obj=names.length===2?row.routes[names[0]]:row;
      if(mode==="read"){
        const text=input.value.trim();
        obj[key]=listFields.has(key)?(text?text.split(/[\s,，]+/):[]):text;
      }else{
        const v=obj[key];
        if(listFields.has(key)?(!Array.isArray(v)||!v.every(w=>typeof w==="string")):typeof v!=="string")throw Error();
        if(input.tagName==="SELECT"&&![...input.options].some(o=>o.value===v))throw Error();
        if(mode==="write")input.value=Array.isArray(v)?v.join(" "):v;
      }
    }
  }
}
function snapshot(){
  const data=JSON.parse(JSON.stringify(seed));
  controls(data,"read");return data;
}
function refresh(){
  const rows=snapshot().items;
  for(const r of rows)el(r.location).dataset.state=r.status;
  const n=v=>rows.filter(t=>t.status===v).length;
  el("count").textContent="已填选择　确认 "+n("confirmed")+"　排除 "+n("excluded")+"　待核 "+n("pending");
}
document.addEventListener("input",()=>{refresh();msg("尚未导出，选择状态需通过独立检查。")});
el("save").onclick=()=>{
  const data=snapshot();
  const link=document.createElement("a");
  link.href=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:"application/json"}));
  link.download="signal-decisions.json";link.click();setTimeout(()=>URL.revokeObjectURL(link.href),1500);
  msg("已请求保存。此文件须经独立复核，不能直接交转换器。");
};
el("import").onchange=async e=>{
  try{
    const f=e.target.files[0];if(!f||f.size>500000)throw Error();
    const v=JSON.parse(await f.text());
    if(v.format!==seed.format||v.capture!==seed.capture||v.report!==seed.report||
      v.items.length!==seed.items.length||v.items.some((t,i)=>t.location!==seed.items[i].location))throw Error();
    controls(v,"validate");controls(v,"write");refresh();msg("已载入同版草稿。");
  }catch{msg("草稿不完整或版本不匹配，未载入。")}
  e.target.value="";
};
refresh();
"""
