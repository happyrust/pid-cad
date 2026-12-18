//! #194 persistence test on synthetic helper strokes, never a native catalog.
//! No configuration lookup, no UI actions, no publishing, only disposable drawings.
use document::{
    entities::{Line, Point},
    types::Vector3,
    Document, DxfVersion, EntityType,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use OpenCADStudio::{
    io,
    pid::{
        persist::PidAuthor,
        symbols::{insert_symbol, placed_ports, SymbolLibrary},
        topology::*,
    },
    scene::Scene,
};
fn helper(key: &str) -> (&'static str, &'static str, f64) {
    match key {
        "G1" => ("helper_a", "PID_SYM_qa194_helper_a", 2.),
        "G2" => ("helper_b", "PID_SYM_qa194_helper_b", 4.),
        _ => panic!("Unknown fixture"),
    }
}
const LINE: &str = "QA-L";
const RUN: &str = "QA-L-01";
const VT: &str = "QA-SYNTHETIC";
const P: [&str; 2] = VALVE_PORT_NAMES;
// QA-only numerical tolerance for fixture points below 100 mm (no engineering use).
const EPS: f64 = 1e-8;
type XY = [f64; 2];
fn coords(x: XY) -> Vector3 {
    Vector3::new(x[0], x[1], 0.)
}
fn close(a: XY, b: XY) -> bool {
    (a[0] - b[0]).abs() <= EPS && (a[1] - b[1]).abs() <= EPS
}
fn unit_position(angle: i32, off: f64) -> XY {
    match angle {
        0 => [40. + off, 30.],
        180 => [40. - off, 30.],
        270 => [40., 30. - off],
        _ => unreachable!(),
    }
}
fn props(n: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("QA_NPS_in".into(), n.to_string()),
        ("fixture".into(), "synthetic-only".into()),
    ])
}
fn make(angle: i32, nps: &str, key: &str) -> Document {
    let (id, block, offset) = helper(key);
    let lib = SymbolLibrary::load(
        &json!({"standard":"SYNTHETIC_ONLY","categories":[{"id":"qa194",
        "label":"QA only","symbols":[{"id":id,"label":"NOT A VALVE",
        "geometry":[{"kind":"line","from":[-1,0],"to":[offset,0]}],
        "ports":[{"name":P[0],"at":[-1,0],"type":"equal","direction":"bidir"},
                 {"name":P[1],"at":[offset,0],"type":"equal","direction":"bidir"}]}]}],
        "symbol_type_map":[{"symbol":block,"types":["VALVE"]}]})
        .to_string(),
    )
    .unwrap();
    let mut s = Scene::new();
    s.document.header.insertion_units = 4;
    let v = insert_symbol(
        &mut s,
        &lib,
        block,
        coords([40., 30.]),
        1.,
        (angle as f64).to_radians(),
        TYPE_VALVE,
    )
    .unwrap();
    let [l, a, b, r] = [-16., -1., offset, 18.].map(|k| unit_position(angle, k));
    let lin = s.add_entity(EntityType::Line(Line::from_points(
        coords([0., 10.]),
        coords([4., 10.]),
    )));
    let run = s.add_entity(EntityType::Point(Point::at(coords(l))));
    let sa = s.add_entity(EntityType::Line(Line::from_points(coords(l), coords(a))));
    let sb = s.add_entity(EntityType::Line(Line::from_points(coords(b), coords(r))));
    let mut t = TopologyTable::default();
    t.append_line(LINE, lin, props(nps)).next_run_ordinal = 2;
    t.append_run(LINE, RUN, run, props(nps), vec![]);
    t.append_segment(RUN, sa, SegmentEnd::open(l), SegmentEnd::joined(a, v, P[0]));
    t.append_segment(RUN, sb, SegmentEnd::joined(b, v, P[1]), SegmentEnd::open(r));
    t.fittings.push(FittingRecord {
        handle: handle_text(v),
        run_tag: RUN.into(),
        fitting_type: id.into(),
        tag: Some(VT.into()),
        ports: BTreeMap::from([
            (P[0].into(), Some(handle_text(sa))),
            (P[1].into(), Some(handle_text(sb))),
        ]),
    });
    // These links are purposely authored by the test. The API under test is the CAD codec
    // and topology persistence, not the app's interactive wire tool.
    t.store(&mut s.document);
    for (h, tag, kind, role, owner) in [
        (lin, LINE, TYPE_PIPE_LINE, ROLE_PIPE_LINE, String::new()),
        (run, RUN, TYPE_PIPE_RUN, ROLE_PIPE_RUN, handle_text(lin)),
        (
            sa,
            "",
            TYPE_PIPE_SEGMENT,
            ROLE_PIPE_SEGMENT,
            handle_text(run),
        ),
        (
            sb,
            "",
            TYPE_PIPE_SEGMENT,
            ROLE_PIPE_SEGMENT,
            handle_text(run),
        ),
        (v, VT, TYPE_VALVE, ROLE_FITTING, handle_text(run)),
    ] {
        let mut rec = PidAuthor::load(&s.document, h).unwrap_or_default();
        rec.type_code = kind.into();
        rec.tag = tag.into();
        rec.topology = role.into();
        rec.owner = owner;
        rec.props = if h == v {
            json!({"fixture":"synthetic-only","QA_NPS_in":nps,"P1_NPS_in":nps,"P2_NPS_in":nps})
                .to_string()
        } else {
            serde_json::to_string(&props(nps)).unwrap()
        };
        rec.store(&mut s.document, h);
    }
    s.document
}
macro_rules! ok {
    ($condition:expr, $err:expr) => {
        if !($condition) {
            return Err($err);
        }
    };
}
fn validate(doc: &Document, angle: i32, nps: &str, key: &str) -> Result<Value, &'static str> {
    let (id, block, offset) = helper(key);
    ok!(doc.header.insertion_units == 4, "host");
    let t = TopologyTable::load(doc);
    ok!(
        t.pipe_lines.len() == 1
            && t.pipe_runs.len() == 1
            && t.pipe_segments.len() == 2
            && t.fittings.len() == 1
            && t.connectors.is_empty(),
        "cardinality"
    );
    let f = &t.fittings[0];
    let run = &t.pipe_runs[0];
    let line = &t.pipe_lines[0];
    let handle = |h: &str| parse_handle(h).ok_or("bad_handle");
    let v = handle(&f.handle)?;
    let rh = handle(&run.handle)?;
    let lh = handle(&line.handle)?;
    ok!(
        f.tag.as_deref() == Some(VT) && f.fitting_type == id && f.ports.len() == 2,
        "fitting"
    );
    ok!(
        run.tag == RUN
            && run.line_tag == LINE
            && line.tag == LINE
            && f.run_tag == RUN
            && run.segments.len() == 2
            && t.run_handles_of(LINE) == vec![rh]
            && t.runs_of(LINE) == vec![RUN],
        "run"
    );
    ok!(
        run.props == props(nps) && line.props == props(nps),
        "run_nps"
    );
    let a = handle(&run.segments[0])?;
    let b = handle(&run.segments[1])?;
    ok!(
        a != b && t.segment_handles_of(RUN) == vec![a, b],
        "segment_identity"
    );
    let Some(EntityType::Insert(ins)) = doc.get_entity(v) else {
        return Err("no_insert");
    };
    ok!(ins.block_name == block, "shape");
    let ports = placed_ports(doc, ins);
    ok!(ports.len() == 2, "port_count");
    for (h, tag, kind, role, owner) in [
        (lh, LINE, TYPE_PIPE_LINE, ROLE_PIPE_LINE, String::new()),
        (rh, RUN, TYPE_PIPE_RUN, ROLE_PIPE_RUN, handle_text(lh)),
        (a, "", TYPE_PIPE_SEGMENT, ROLE_PIPE_SEGMENT, handle_text(rh)),
        (b, "", TYPE_PIPE_SEGMENT, ROLE_PIPE_SEGMENT, handle_text(rh)),
        (v, VT, TYPE_VALVE, ROLE_FITTING, handle_text(rh)),
    ] {
        let rec = PidAuthor::load(doc, h).ok_or("xdata")?;
        ok!(
            rec.tag == tag && rec.type_code == kind && rec.topology == role && rec.owner == owner,
            "author"
        );
        let d: Value = serde_json::from_str(&rec.props).map_err(|_| "property_parse")?;
        ok!(
            d["QA_NPS_in"] == nps
                && d["fixture"] == "synthetic-only"
                && d.get("FlowDirection").is_none(),
            "props"
        );
        if h == v {
            ok!(
                rec.ports == P.join(",") && d["P1_NPS_in"] == nps && d["P2_NPS_in"] == nps,
                "port_metadata"
            );
        }
    }
    for (i, seg) in [a, b].into_iter().enumerate() {
        let e = t.segment_by_handle(seg).ok_or("missing_segment")?;
        let (inner, outer) = if i == 0 {
            (&e.end, &e.start)
        } else {
            (&e.start, &e.end)
        };
        ok!(
            e.run_tag == RUN && outer.peer.is_none(),
            "segment_run_or_outer"
        );
        ok!(
            f.ports.get(P[i]) == Some(&Some(handle_text(seg))),
            "forward_peer"
        );
        ok!(
            inner.peer == Some(format!("{}:{}", f.handle, P[i])),
            "reverse_peer"
        );
        let actual = [ports[i].0, ports[i].1];
        ok!(
            close(actual, unit_position(angle, [-1., offset][i])),
            "insert_endpoint"
        );
        ok!(
            close(inner.point, actual) && close(outer.point, unit_position(angle, [-16., 18.][i])),
            "topology_point"
        );
        let Some(EntityType::Line(g)) = doc.get_entity(seg) else {
            return Err("segment_geometry");
        };
        ok!(
            close([g.start.x, g.start.y], e.start.point)
                && close([g.end.x, g.end.y], e.end.point)
                && g.start.z.abs() <= EPS
                && g.end.z.abs() <= EPS,
            "segment_geometry"
        );
    }
    Ok(
        json!({"line":line.handle,"run":run.handle,"left":run.segments[0],"right":run.segments[1],
        "helper":f.handle,"fixture_id":id,"case_angle":angle,"synthetic_size":nps,"peers":f.ports,"unit":4}),
    )
}
fn mutate(doc: &mut Document, id: &str) {
    let mut t = TopologyTable::load(doc);
    let v = parse_handle(&t.fittings[0].handle).unwrap();
    let left = parse_handle(&t.pipe_segments[0].handle).unwrap();
    match id {
        "no_recip" => t.pipe_segments[0].end.peer = None,
        "crossed" => {
            let x = t.fittings[0].ports[P[0]].clone();
            let y = t.fittings[0].ports[P[1]].clone();
            t.fittings[0].ports.insert(P[0].into(), y);
            t.fittings[0].ports.insert(P[1].into(), x);
        }
        "wrong_port" => {
            t.pipe_segments[1].start.peer = Some(format!("{}:{}", handle_text(v), P[0]))
        }
        "same_segment" => t.pipe_runs[0].segments[1] = t.pipe_runs[0].segments[0].clone(),
        "wrong_run" => t.fittings[0].run_tag = "unrelated".into(),
        "wrong_dn" => t.pipe_runs[0].props = props("wrong"),
        "topo_drift" => t.pipe_segments[0].end.point[0] += 0.001,
        "wrong_host" => doc.header.insertion_units = 6,
        "misaligned" => {
            if let Some(EntityType::Line(g)) = doc.get_entity_mut(left) {
                g.end.x += 0.001;
            }
        }
        "wrong_port_size" | "assumed_flow" | "wrong_owner" | "reverse_names" => {
            let mut x = PidAuthor::load(doc, v).unwrap();
            let mut d: Value = serde_json::from_str(&x.props).unwrap();
            match id {
                "wrong_port_size" => d["P2_NPS_in"] = json!("wrong"),
                "assumed_flow" => d["FlowDirection"] = json!("inferred"),
                "wrong_owner" => x.owner = handle_text(left),
                "reverse_names" => x.ports = [P[1], P[0]].join(","),
                _ => unreachable!(),
            }
            x.props = d.to_string();
            x.store(doc, v);
        }
        _ => panic!("Unknown control"),
    }
    t.store(doc);
}
fn run() {
    let args: Vec<_> = std::env::args().collect();
    let op = args[1].as_str();
    let path = Path::new(&args[2]);
    let angle = args[3].parse::<i32>().unwrap();
    let nps = args[4].as_str();
    let key = args[5].as_str();
    assert!(
        matches!(
            (key, angle, nps),
            ("G1", 0 | 180, "1/2") | ("G1" | "G2", 270, "3/4") | ("G2", 0, "2")
        ),
        "Outside QA scope"
    );
    let doc = match op {
        "write" => make(angle, nps, key),
        "read" | "resave" => io::load_file(path).expect("open CAD"),
        _ => panic!("operation"),
    };
    let summary = validate(&doc, angle, nps, key).expect("failed fixture");
    if op == "write" || op == "resave" {
        let target = if op == "write" {
            path
        } else {
            Path::new(&args[6])
        };
        assert!(!target.exists(), "only new, isolated filenames");
        io::save_as_version(&doc, target, DxfVersion::AC1032).expect("save");
    }
    let mut checks = 0;
    if op == "read" {
        assert_eq!(
            validate(&doc, angle, nps, if key == "G1" { "G2" } else { "G1" }),
            Err("fitting")
        );
        checks += 1;
        for (test, expected) in [
            ("no_recip", "reverse_peer"),
            ("crossed", "forward_peer"),
            ("wrong_port", "reverse_peer"),
            ("same_segment", "segment_identity"),
            ("wrong_run", "run"),
            ("wrong_dn", "run_nps"),
            ("topo_drift", "topology_point"),
            ("wrong_host", "host"),
            ("misaligned", "segment_geometry"),
            ("wrong_port_size", "port_metadata"),
            ("assumed_flow", "props"),
            ("wrong_owner", "author"),
            ("reverse_names", "port_metadata"),
        ] {
            let mut copy = doc.clone();
            mutate(&mut copy, test);
            assert_eq!(validate(&copy, angle, nps, key), Err(expected), "{test}");
            assert_eq!(validate(&doc, angle, nps, key).unwrap(), summary);
            checks += 1;
        }
    }
    println!(
        "QA194={}",
        json!({"snapshot":summary,"qa_controls":checks,"real_asset":false})
    );
}
fn main() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
