//! Read-only, model-space source inventory for #266. No conversion or reference input.
use document::{Document, EntityType};
use serde_json::{json, Value};
use std::path::PathBuf;
use OpenCADStudio::io;

fn describe(doc: &Document, entity: &EntityType) -> Value {
    let common = entity.common();
    let raw = common.linetype.as_str();
    let style = if raw.is_empty() || raw.eq_ignore_ascii_case("bylayer") {
        doc.layers
            .get(&common.layer)
            .map(|layer| layer.line_type.as_str())
    } else if raw.eq_ignore_ascii_case("byblock") {
        Some("Continuous")
    } else {
        Some(raw)
    };
    let mut row = match entity {
        EntityType::Line(l) => json!({
            "kind":"LINE", "points":[[l.start.x,l.start.y],[l.end.x,l.end.y]]
        }),
        EntityType::LwPolyline(p) => json!({
            "kind":"LWPOLYLINE", "closed":p.is_closed, "width":p.constant_width,
            "points":p.vertices.iter().map(|v| [v.location.x,v.location.y]).collect::<Vec<_>>(),
            "bulges":p.vertices.iter().map(|v| v.bulge).collect::<Vec<_>>(),
            "vertex_widths":p.vertices.iter().map(|v| [v.start_width,v.end_width]).collect::<Vec<_>>()
        }),
        EntityType::Circle(c) => json!({
            "kind":"CIRCLE","at":[c.center.x,c.center.y],"r":c.radius
        }),
        EntityType::Arc(a) => json!({
            "kind":"ARC","at":[a.center.x,a.center.y],"r":a.radius,
            "angles":[a.start_angle,a.end_angle]
        }),
        EntityType::Text(t) => {
            let at = t.alignment_point.unwrap_or(t.insertion_point);
            json!({
                "kind":"TEXT","at":[at.x,at.y],"insert":[t.insertion_point.x,t.insertion_point.y],
                "text":t.value,"height":t.height,"rotation":t.rotation
            })
        }
        EntityType::MText(t) => json!({
            "kind":"MTEXT","at":[t.insertion_point.x,t.insertion_point.y],"text":t.value
        }),
        EntityType::Insert(i) => json!({
            "kind":"INSERT","at":[i.insert_point.x,i.insert_point.y],"block":i.block_name,
            "scale":[i.x_scale(),i.y_scale()],"rotation":i.rotation,
            "attributes":i.attributes.iter().map(|a| (&a.tag,&a.value)).collect::<Vec<_>>()
        }),
        EntityType::Hatch(_) => json!({"kind":"HATCH"}),
        _ => json!({"kind":"UNSUPPORTED"}),
    };
    row["id"] = json!(format!("{:X}", common.handle.value()));
    row["layer"] = json!(common.layer);
    row["style"] = json!(style);
    row["raw_style"] = json!(raw);
    row
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or("one source DWG or DXF required")?);
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or_default();
    if args.next().is_some() || !matches!(ext.to_ascii_lowercase().as_str(), "dwg" | "dxf") {
        return Err("expected exactly one DWG or DXF".into());
    }
    let doc = io::load_bytes(&format!("source.{ext}"), std::fs::read(path)?)?;
    let mut rows: Vec<_> = doc
        .model_space_entities()
        .map(|e| describe(&doc, e))
        .collect();
    rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    if rows.is_empty()
        || rows
            .iter()
            .any(|row| row["id"] == "0" || row["style"].is_null())
        || rows.windows(2).any(|pair| pair[0]["id"] == pair[1]["id"])
    {
        return Err("empty model, ambiguous handle or unresolved linetype".into());
    }
    serde_json::to_writer(std::io::stdout().lock(), &rows)?;
    Ok(())
}
