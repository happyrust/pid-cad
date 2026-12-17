//! Read-only: inspect the file in a new process, using the unchanged public reader.
//! Deliberately no store, pre-assembled topology or nearest-port inference.
use document::EntityType;
use serde_json::{json, Value};
use std::path::Path;
use OpenCADStudio::{
    io,
    pid::{
        persist::PidAuthor,
        symbols::placed_ports,
        topology::{handle_text, TopologyTable},
    },
};
fn inspect() {
    let name = std::env::args().nth(1).expect("path to drawing");
    let doc = io::load_file(Path::new(&name)).expect("cannot read CAD file");
    let table = TopologyTable::load(&doc);
    let mut records = std::collections::BTreeMap::new();
    for e in doc.entities() {
        let h = e.common().handle;
        let Some(a) = PidAuthor::load(&doc, h) else {
            continue;
        };
        let geom = match e {
            EntityType::Insert(i) => {
                json!({"block":i.block_name,"at":[i.insert_point.x,i.insert_point.y,i.insert_point.z],"angle":i.rotation,"scale":[i.x_scale(),i.y_scale()],"ports":placed_ports(&doc,i)})
            }
            EntityType::Line(l) => {
                json!({"from":[l.start.x,l.start.y,l.start.z],"to":[l.end.x,l.end.y,l.end.z]})
            }
            _ => Value::Null,
        };
        records.insert(handle_text(h),json!({"kind":a.type_code,"owner":a.owner,"tag":a.tag,"role":a.topology,"ports":a.ports,"props":serde_json::from_str::<Value>(&a.props).unwrap_or_else(|_|json!(a.props)),"geometry":geom}));
    }
    println!(
        "INSPECT194={}",
        json!({"units":doc.header.insertion_units,"table":table,"records":records})
    );
}
fn main() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(inspect)
        .unwrap()
        .join()
        .unwrap();
}
