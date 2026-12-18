"""Offline test of the public CAD codec; not an interactive test or production catalog."""
import hashlib, json, os, subprocess, sys, tempfile
from pathlib import Path
EXPECTED = {("G1",0,"1/2"),("G1",180,"1/2"),("G1",270,"3/4"),("G2",0,"2"),("G2",270,"3/4")}
def check(value, context):
    if not value: raise RuntimeError(context)
def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
def run(probe, *args):
    p = subprocess.run([str(probe), *map(str,args)], check=True, stdout=subprocess.PIPE,
                       timeout=60, encoding="utf-8", errors="replace")
    rows = [json.loads(s[6:]) for s in p.stdout.splitlines() if s.startswith("QA194=")]
    check(len(rows)==1 and rows[0].get("real_asset") is False,"invalid receipt")
    result = rows[0]
    check(result["qa_controls"]==(14 if args[0]=="read" else 0),"unexpected control count")
    s=result["snapshot"]
    check(len({s[k] for k in ("line","run","left","right","helper")})==5,"nonunique identities")
    check(s["unit"]==4 and s["peers"]=={"连接点1":s["left"],"连接点2":s["right"]},"incorrect peer map")
    check(s["case_angle"]==args[2] and s["synthetic_size"]==args[3],"case mismatch")
    check(s["fixture_id"]=={"G1":"helper_a","G2":"helper_b"}[args[4]],"wrong fixture")
    return s
def main():
    check(len(sys.argv)==2,"usage: python replay194.py <path to compiled probe>")
    probe=Path(sys.argv[1]).resolve(strict=True)
    rows=json.loads(Path(__file__).with_name("candidates.json").read_text(encoding="utf-8"))
    check(len(rows)==5 and {(r["key"],r["angle_deg"],r["nps_in"]) for r in rows}==EXPECTED,"scope changed")
    report=[]
    with tempfile.TemporaryDirectory(prefix="cad194-synthetic-") as td:
        for i,r in enumerate(rows):
            check(r["host"]=="mm" and type(r["angle_deg"]) is int and r["flow_direction"] is None
                  and r["stage"]=="reference_only" and
                  all(r[k] is False for k in ("asset_bound","insert_allowed","connect_allowed")),"reference-only input expected")
            c=(r["angle_deg"],r["nps_in"],r["key"])
            for ext in ["dwg","dxf"]:
                a=Path(td)/f"first-{i}.{ext}"
                b=Path(td)/f"resaved-{i}.{ext}"
                snap=run(probe,"write",a,*c)
                h=digest(a)
                check(snap==run(probe,"resave",a,*c,b),"new process read changed identities")
                check(h==digest(a),"first file changed")
                h2=digest(b)
                check(snap==run(probe,"read",b,*c),"roundtrip changed identities")
                check(h2==digest(b) and h==digest(a),"negative control touched serialized files")
                check(a.stat().st_size>1000 and b.stat().st_size>1000,"empty drawing")
                report.append(dict(group=r["key"],deg=c[0],nps=c[1],format=ext,checks=14,ids_and_model_reopened=True))
    check(len(report)==10,"incomplete suite")
    print(json.dumps(dict(only_synthetic=True,snapshot_matches=len(report),isolated_processes=3*len(report),
          independent_negative_types=14,negative_combinations=sum(r["checks"] for r in report),
          actual_valves_approved=0, auto_attach_ui_tested=False, cases=report),indent=2))
if __name__ == "__main__":main()
