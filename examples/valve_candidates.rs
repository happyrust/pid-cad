//! Read-only source and candidate audit. Output contains project data. Keep it local.
use document::EntityType;
use serde_json::json;
use std::path::Path;
use OpenCADStudio::io::{self, pid_convert as convert};

fn raw(doc: &document::Document) -> serde_json::Value {
    let mut entities = Vec::new();
    for e in doc.model_space_entities() {
        let mut v = match e {
            EntityType::Text(t) => {
                json!({"0":"TEXT","1":t.value,"10":t.insertion_point.x,"20":t.insertion_point.y,"11":t.alignment_point.map(|p|p.x),"21":t.alignment_point.map(|p|p.y),"40":t.height,"50":t.rotation.to_degrees()})
            }
            EntityType::MText(t) => {
                json!({"0":"MTEXT","1":t.value,"10":t.insertion_point.x,"20":t.insertion_point.y})
            }
            EntityType::Line(l) => {
                json!({"0":"LINE","10":l.start.x,"20":l.start.y,"11":l.end.x,"21":l.end.y})
            }
            EntityType::Arc(a) => {
                json!({"0":"ARC","10":a.center.x,"20":a.center.y,"40":a.radius,"50":a.start_angle.to_degrees(),"51":a.end_angle.to_degrees()})
            }
            EntityType::Ellipse(e) => {
                json!({"0":"ELLIPSE","10":e.center.x,"20":e.center.y,"11":e.major_axis.x,"21":e.major_axis.y,"40":e.minor_axis_ratio})
            }
            EntityType::Circle(c) => {
                json!({"0":"CIRCLE","10":c.center.x,"20":c.center.y,"40":c.radius})
            }
            EntityType::LwPolyline(p) => {
                json!({"0":"LWPOLYLINE","10":p.vertices.iter().map(|v|v.location.x).collect::<Vec<_>>(),"20":p.vertices.iter().map(|v|v.location.y).collect::<Vec<_>>(),"70":u8::from(p.is_closed)})
            }
            EntityType::Insert(i) => {
                json!({"0":"INSERT","2":i.block_name,"10":i.insert_point.x,"20":i.insert_point.y,"50":i.rotation.to_degrees()})
            }
            _ => continue,
        };
        v["5"] = json!(format!("{:X}", e.common().handle.value()));
        v["8"] = json!(e.common().layer);
        entities.push(v);
    }
    json!(entities)
}
fn main() {
    let mut args = std::env::args_os().skip(1);
    let action = args.next().expect("raw | candidates");
    for file in args {
        let path = Path::new(&file);
        let doc = io::load_file(path).expect("source drawing");
        if action == "raw" {
            println!("{}", raw(&doc));
        } else {
            assert_eq!(action, "candidates");
            let hash = convert::mapping::digest(std::fs::read(path).unwrap());
            let rec = convert::recognise_sppid_sheet(
                &doc,
                convert::default_legend_class_map(),
                Default::default(),
            );
            let items = convert::mapping::inventory(&doc, path, &hash, &rec);
            println!(
                "{}",
                json!({"valve_review":convert::mapping::valve_review(&doc,&rec),"sources":items,"symbols":rec.symbols,"frame":rec.title_block,"orphans":rec.orphan_tags})
            );
        }
    }
}
