"""Read-only catalog preflight. No project, CAD, network or credentials required."""
import sys, json, itertools
from pathlib import Path

# Internal lookup keys only. Never guess a real .sym path, port, or flow direction.
FAMILIES = {
    "G1": ("截止阀一型","Globe Valve Type 1","7757053121",[(0,"1/2"),(180,"1/2"),(270,"3/4")]),
    "G2": ("截止阀二型","Globe Valve Type 2","7759055765",[(0,"2"),(270,"3/4")]),
}
def rows():
    for key, (cn,en,link,choices) in FAMILIES.items():
        for angle,size in choices:
            yield dict(key=key,cn=cn,en=en,role="element",category="阀门",host="mm",angle_deg=angle,nps_in=size,
                       flow_direction=None,source="https://github.com/happyrust/pid-cad/issues/194#issuecomment-"+link,
                       stage="reference_only",asset_bound=False,insert_allowed=False,connect_allowed=False)

def query(word=""):
    return [r for r in rows() if word.casefold() in " ".join([r["cn"],r["en"],r["key"],r["category"]]).casefold()]

def lookup(req):
    """Match whole tuples only. Even matches return no authorization to insert/connect."""
    d={"insert_allowed":False,"connect_allowed":False,"flow_direction":None,"asset_bound":False}
    if (not isinstance(req,dict) or set(req)!={"key","angle_deg","host","nps_in"}
        or type(req["angle_deg"]) is not int or not all(type(req[k]) is str for k in ("key","host","nps_in"))):
        return dict(d,result="invalid_input")
    if req["host"]!="mm":
        return dict(d,result="unverified_host")
    hits=[r for r in rows() if all(r[k]==v for k,v in req.items())]
    if len(hits)!=1: return dict(d,result="unverified_tuple")
    return dict(d,result="reference_only",source=hits[0]["source"])

def verify():
    expected={("G1",0,"1/2"),("G1",180,"1/2"),("G1",270,"3/4"),("G2",0,"2"),("G2",270,"3/4")}
    assert len(list(rows()))==5
    assert len(query("阀门"))==5 and len(query("globe valve type 2"))==2
    assert len(query("一型"))==3 and len(query("G1"))==3 and not query("未知")
    counts={"reference_only":0,"blocked":0}
    for key,ang,nps,host in itertools.product(("G1","G2","unknown"),(0,90,180,270),("1/2","3/4","2","1"),("mm","m","unknown")):
        q={"key":key,"angle_deg":ang,"host":host,"nps_in":nps}
        d=lookup(q)
        good=host=="mm" and (key,ang,nps) in expected
        assert (d["result"]=="reference_only")==good
        assert not (d["insert_allowed"] or d["connect_allowed"] or d["asset_bound"] or d["flow_direction"] is not None)
        counts["reference_only" if good else "blocked"]+=1
    base=dict(key="G1",host="mm",angle_deg=0,nps_in="1/2")
    invalid=[None,{},[],dict(base,angle_deg=False),dict(base,angle_deg=0.0),
             dict(base,angle_deg=360),dict(base,nps_in=0.5),dict(base,nps_in="0.5"),
             dict(base,host=""),dict(base,placement=True),dict(base,flow_direction="out"),
             dict(base,key="G2"),dict(base,source="unverified"),dict(base,angle_deg=-90)]
    invalid.extend({j:v for j,v in base.items() if j!=k} for k in base)
    for q in invalid:
        d=lookup(q)
        assert d["result"]!="reference_only" and not d["insert_allowed"] and not d["connect_allowed"]
    return dict(matrix=counts,additional_rejections=len(invalid),search_checks=5,
                native_library_tested=False,production_admitted=0)

def main(args):
    if not args or args[0]=="list": out=query(" ".join(args[1:]))
    elif args==["test"]:
        if not __debug__: raise SystemExit("Run without -O; assertions must be enabled.")
        out=verify()
    elif len(args)==5 and args[0]=="check":
        angle=int(args[2]) if args[2] in ("0","90","180","270") else None
        out=lookup(dict(key=args[1],angle_deg=angle,nps_in=args[3],host=args[4]))
    else: raise SystemExit("Usage: catalog194.py list [text] | test | check G1 180 1/2 mm")
    print(json.dumps(out,ensure_ascii=False,indent=2))
    if args and args[0]=="check" and out["result"]!="reference_only":return 2
    return 0
if __name__=="__main__":
    if hasattr(sys.stdout,"reconfigure"):sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main(sys.argv[1:]))
