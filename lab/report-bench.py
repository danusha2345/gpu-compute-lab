#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Автономный отчёт по CSV из check-bench.py. Пример запуска
python3 lab/report-bench.py report.html 'Две очереди=a.csv' 'Одна очередь=b.csv'
"""
import argparse
import csv
import json
import math
from pathlib import Path
import re

BDF = re.compile(r"[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]")
FIELDS = "initiator provider op bytes samples median_GBps min_GBps max_GBps".split()


def load_group(path):
    seen = set()
    rows = []
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream, strict=True)
        if sorted(reader.fieldnames or []) != sorted(FIELDS):
            raise ValueError(f"{path} — ожидается заголовок CSV из check-bench.py")
        for row in reader:
            try:
                if None in row or None in row.values():
                    raise ValueError
                a, b, op = row["initiator"], row["provider"], row["op"]
                size, n = int(row["bytes"]), int(row["samples"])
                low, mid, high = (float(row[f"{f}_GBps"]) for f in ("min", "median", "max"))
                key = (a, b, op, size)
                if (not BDF.fullmatch(a) or not BDF.fullmatch(b) or
                        op not in ("PUSH", "PULL", "LOCAL", "DUPLEX") or
                        (a == b) != (op == "LOCAL") or key in seen or
                        not 0 < size < 2**53 or not 0 < n < 2**53 or
                        not 0 <= low <= mid <= high or not math.isfinite(high)):
                    raise ValueError
            except ValueError as exc:
                raise ValueError(f"{path}, строка {reader.line_num} — неверные данные или повтор") from exc
            seen.add(key)
            rows.append(dict(a=a, b=b, op=op, size=size, n=n, lo=low, mid=mid, hi=high))
    if not any(r["op"] in ("PUSH", "PULL") for r in rows):
        raise ValueError(f"{path} — отсутствуют измерения P2P")
    return rows


HTML = r"""<!doctype html>
<html lang="ru"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'">
<title>Скорость обмена между GPU · GCL</title>
<style>
*{box-sizing:border-box}
:root{color-scheme:light;--ink:#172944;--quiet:#50637a;--line:#dce4ec;--blue:#174eae}
body{margin:0;background:#f4f7fa;color:var(--ink);font:15px/1.45 system-ui,sans-serif;font-variant-numeric:tabular-nums}
main{max-width:1120px;padding:32px 28px 40px;margin:auto}
header,.top,.legend,.sizes,nav{display:flex;align-items:center;gap:12px;flex-wrap:wrap}
header,.top{justify-content:space-between}
header{border-bottom:1px solid var(--line);padding-bottom:18px}
h1,h2,p{margin:0}
h1{font-size:clamp(23px,3vw,32px);font-weight:680;letter-spacing:-.7px}
h2{font-size:18px;font-weight:650}
.brand{color:var(--blue);font-size:12px;font-weight:750;letter-spacing:1.6px}
.quiet,label,footer{color:var(--quiet);font-size:13px}
nav{margin:20px 0 16px;align-items:flex-end;gap:14px}
label{display:grid;gap:5px;max-width:100%;font-weight:550}
select,button{padding:9px 11px;font:inherit;font-size:14px;font-weight:550;min-height:40px;border-radius:7px;border:1px solid #c9d4df;background:white;color:var(--ink);cursor:pointer}
select{max-width:100%;min-width:0}
button:hover,select:hover{border-color:var(--blue)}
button[aria-pressed=true]{background:var(--ink);color:white;border-color:var(--ink)}
.sizes{gap:5px}
.legend{font-size:13px;color:var(--quiet);margin-bottom:13px}
.legend i{position:relative;background:var(--blue);width:38px;height:3px}
.legend i:after,.dot{content:"";position:absolute;top:50%;left:50%;transform:translate(-50%,-50%);background:var(--c,var(--blue));height:11px;width:11px;border-radius:50%;box-shadow:0 0 0 2px white}
section{padding:18px 22px 12px;border:1px solid var(--line);border-radius:11px;background:white;margin-bottom:14px;break-inside:avoid}
.top{padding-bottom:11px;border-bottom:1px solid var(--line)}
.row{display:grid;align-items:center;grid-template-columns: minmax(160px,24%) 1fr 90px 164px 55px;gap:16px;padding:10px 0}
.row+.row{border-top:1px solid #ecf0f3}
.title{font-size:12px;color:var(--quiet);padding-bottom:5px}
.label{overflow-wrap:anywhere}
.label b{color:var(--c);font-size:13px}
.label span{font-size:13px;margin-left:8px}
.label small{display:block;color:var(--quiet);font-size:12px}
.num{text-align:right}
.mid{font-weight:690;font-size:17px}
.track{position:relative;height:12px;background:repeating-linear-gradient(90deg,#dce5ed 0 1px,transparent 1px 25%),#f4f7fb;border-right:1px solid var(--line)}
.fill,.range{position:absolute;background:var(--c);left:0;top:0;height:100%;opacity:.16}
.range{height:4px;top:4px;border-radius:4px;opacity:1}
.axis{display:flex;justify-content:space-between}
footer{margin-top:16px;line-height:1.7}
@media(max-width:820px){
main{padding:18px 12px}section{padding:14px}
.row{grid-template-columns:1fr 84px;gap:5px 12px}
.top{gap:4px}.title{display:none}.track{grid-row:3;grid-column:1/-1;margin:6px 5px}
.interval{text-align:left}.interval:before{content:"Мин–макс  "}.count:after{content:" зам."}
.mid{grid-row:1;grid-column:2}.num{font-size:13px}.mid{font-size:17px}
.top h2{font-size:15px}label{width:100%}button{font-size:13px;padding:7px}
}
@media print{body{background:white}main{padding:0}button[aria-pressed=false]{display:none}*{print-color-adjust:exact}}
</style></head>
<body><main>
<header><div><div class="brand">GCL &nbsp; / &nbsp; PCIe</div>
<h1>Скорость обмена между GPU</h1></div><p id="stats" class="quiet" aria-live="polite"></p></header>
<nav aria-label="Фильтры">
<label>Пара устройств PCI<select id="pair"></select></label>
<label>Серия<select id="group"></select></label>
<div><div class="quiet" style="margin-bottom:5px">Размер блока</div>
<div class="sizes" id="sizes" role="group" aria-label="Размер блока"></div></div>
</nav>
<div class="legend"><i></i> Точка показывает медиану, линия — диапазон от минимума до максимума. Скорость в ГБ/с.</div>
<div id="charts"></div>
<footer>Стрелка показывает направление данных. При PUSH инициатор пишет на соседнюю карту, при PULL читает с неё.
LOCAL измеряет копирование внутри одной карты. В DUPLEX указана сумма двух встречных потоков.
Каждая строка использует медиану и границы из одной серии. 1 ГБ/с = 10⁹ байт/с.</footer>
<noscript>Для просмотра включите JavaScript. Подключение к сети не требуется.</noscript>
</main>
<script type="application/json" id="data">__DATA__</script>
<script>
"use strict";
const $ = id => document.getElementById(id);
const groups = JSON.parse($("data").textContent);
const rows = groups.flatMap((g,i)=>g.rows.map(r=>({...r,group:i})));
const pairKey = r => [r.a,r.b].sort().join(" ↔ ");
const unique = a => [...new Set(a)];
const options = unique(rows.filter(r=>["PUSH","PULL"].includes(r.op)).map(pairKey)).sort();
const fmt = n => n.toLocaleString("ru-RU",{minimumFractionDigits:2,maximumFractionDigits:n<1?5:3});
const bytes = n => n%1048576===0?n/1048576+" МиБ":n%1024===0?n/1024+" КиБ":n+" Б";
const colors = {PUSH:"#134ea8",PULL:"#00745f",LOCAL:"#53617b",DUPLEX:"#994815"};
const el = (parent,tag,cls="",text="") => {
  const child = document.createElement(tag);
  child.className = cls;
  child.textContent = text;
  parent.append(child);
  return child;
};
options.forEach(p=>$("pair").add(new Option(p,p)));
$("group").add(new Option("Все серии","all"));
groups.forEach((g,i)=>$("group").add(new Option(g.name,String(i))));
// Start on the first input series, leaving cross-build comparisons opt-in.
$("pair").value=pairKey(groups[0].rows.find(r=>["PUSH","PULL"].includes(r.op)));
$("group").value="0";
let size;
function section(name,desc,items,scale) {
  if (!items.length) return;
  const box=el($("charts"),"section");
  const head=el(box,"div","top");
  el(head,"h2","",name);
  el(head,"span","quiet",desc);
  const title=el(box,"div","row title");
  el(title,"span","","Операция и серия");
  const axis=el(title,"div","axis");
  for(let i=0;i<=4;i++) el(axis,"span","",fmt(scale*i/4));
  for(const name of ["Медиана","Мин. – макс.","Замеры"]) el(title,"span","num",name);
  items.sort((x,y)=>x.op.localeCompare(y.op)||x.a.localeCompare(y.a)||x.group-y.group);
  for(const r of items) {
    const row=el(box,"div","row");
    row.style.setProperty("--c",colors[r.op]);
    const label=el(row,"div","label");
    el(label,"b","",r.op);
    el(label,"span","",groups[r.group].name);
    el(label,"small","","Инициатор "+r.a);
    const bar=el(row,"div","track");
    const pct=n=>(n/scale*100)+"%";
    el(bar,"i","fill").style.width=pct(r.mid);
    const range=el(bar,"i","range");
    range.style.left=pct(r.lo);
    range.style.width=pct(r.hi-r.lo);
    el(bar,"i","dot").style.left=pct(r.mid);
    el(row,"div","num mid",fmt(r.mid));
    el(row,"div","num interval",fmt(r.lo)+" – "+fmt(r.hi));
    el(row,"div","num count",String(r.n));
  }
}
function render() {
  const pair=$("pair").value, group=$("group").value, cards=pair.split(" ↔ ");
  const selected=rows.filter(r=>(group==="all"||r.group===Number(group)) &&
          (r.op==="LOCAL"?cards.includes(r.a):pairKey(r)===pair));
  const series=selected.filter(r=>r.op==="PUSH"||r.op==="PULL");
  const sizes=unique(series.map(r=>r.size)).sort((a,b)=>a-b);
  if(!sizes.includes(size)) size=sizes.at(-1);
  $("sizes").replaceChildren();
  for(const n of sizes) {
    const button=el($("sizes"),"button","",bytes(n));
    button.setAttribute("aria-pressed",String(n===size));
    button.onclick=()=>{size=n;render();$("sizes").querySelector('[aria-pressed="true"]').focus()};
  }
  const root=$("charts");
  root.replaceChildren();
  if(!sizes.length) {
    $("stats").textContent="Нет данных";
    el(root,"section","","В выбранной серии нет замеров для этой пары.");
    return;
  }
  const p2p=series.filter(r=>r.size===size);
  const local=selected.filter(r=>r.op==="LOCAL"&&r.size===size);
  const duplex=selected.filter(r=>r.op==="DUPLEX");
  const visible=[...p2p,...local,...duplex];
  $("stats").textContent="Строк в отчёте "+visible.length+" · Замеров "+visible.reduce((sum,r)=>sum+r.n,0);
  const scale=list=>Math.max(...list.map(r=>r.hi))*1.035||1;
  for(const src of cards) {
    const dst=cards.find(b=>b!==src);
    const list=p2p.filter(r=>(r.op==="PUSH"?r.a:r.b)===src);
    section(src+" → "+dst,"P2P · "+bytes(size),list,scale(p2p));
  }
  for(const n of unique(duplex.map(r=>r.size))) {
    const list=duplex.filter(r=>r.size===n);
    section(pair,"Два потока суммарно · "+bytes(n)+" на поток",list,scale(list));
  }
  section("Копирование внутри GPU","LOCAL · "+bytes(size),local,scale(local));
}
$("pair").onchange=$("group").onchange=render;
render();
</script></body></html>"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("groups", nargs="+", metavar="НАЗВАНИЕ=CSV")
    args = parser.parse_args()
    groups = []
    try:
        for spec in args.groups:
            name, sep, src = spec.partition("=")
            name = name.strip()
            if not name or not sep or not src or any(g["name"] == name for g in groups):
                raise ValueError(f"Укажите уникальное название серии и путь к CSV для {spec}")
            path = Path(src)
            if args.output.exists() and args.output.samefile(path):
                raise ValueError("Выходной файл совпадает с исходным CSV")
            groups.append(dict(name=name, rows=load_group(path)))
        data = json.dumps(groups, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        args.output.write_text(HTML.replace("__DATA__", data.replace("<", r"\u003c")), encoding="utf-8")
    except (OSError, ValueError, csv.Error) as exc:
        parser.error(str(exc))
    print(f"{args.output} · серий {len(groups)} · строк {sum(len(g['rows']) for g in groups)}")


if __name__ == "__main__":
    main()
