// Read-only, for an isolated pid-cad checkout using its pinned pid-parse and serde_json.
use pid_parse::parsers::attribute_rows::decode_attribute_row;
use pid_parse::parsers::sheet_records::*;
use pid_parse::{PidPackage, SummaryPropertyValue};
use serde_json::json;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let p = std::env::args_os().nth(1).ok_or("requires a PID path")?;
    if std::env::args_os().nth(2).as_deref() == Some(std::ffi::OsStr::new("--import")) {
        use OpenCADStudio::io::{
            pid::load_pid,
            pid_identity::{labels_of, lettering, symbol_identity},
        };
        let loaded = load_pid(std::path::Path::new(&p))?;
        let doc = &loaded.document;
        let mut items = Vec::new();
        for e in doc.model_space_entities() {
            if let Some(id) = symbol_identity(e) {
                let labels = id
                    .graphic
                    .map(|g| {
                        labels_of(doc, g)
                            .into_iter()
                            .filter_map(lettering)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                items.push(json!({"oid":id.graphic,"uid":id.item,"class":id.class,"tag":id.tag,"symbol":id.symbol,"labels":labels,"source":format!("{:?}",id.tag_source)}));
            }
        }
        println!("{}", json!({"items":items}));
        return Ok(());
    }
    let f = PidPackage::from_path(p)?;
    let id = f
        .parsed
        .summary
        .as_ref()
        .and_then(|s| s.user_properties.get("_SPID"))
        .and_then(|x| match x {
            SummaryPropertyValue::Lpstr(t) | SummaryPropertyValue::Lpwstr(t) => Some(t.as_str()),
            _ => None,
        })
        .ok_or("no SPID")?;
    let mut geometry = Vec::new();
    let mut attrs = Vec::new();
    for (path, s) in &f.streams {
        let nm = path.trim_start_matches('/');
        if !nm.starts_with("Sheet") || nm.contains('/') {
            continue;
        }
        for z in decode_iglines(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "LINE",
                z.start,
                z.end,
                z.sheet_layer_ref
            ]));
        }
        for z in decode_iglinestrings(&s.data) {
            geometry.push(json!([nm, z.oid, "POLY", z.vertices, z.sheet_layer_ref]));
        }
        for z in decode_igsymbols(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "SYMBOL",
                z.insertion,
                z.transform,
                z.style_ref,
                z.sheet_layer_ref,
                z.jsite_ref,
                z.uniform_scale,
                z.definition_sheet_ref,
                z.definition_site_ref
            ]));
        }
        for z in decode_igtextboxes(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "TEXT",
                z.text,
                z.letter_height_m,
                z.rotation_rad,
                z.sheet_layer_ref,
                z.trailing_double_1,
                z.trailing_double_2,
                z.trailing_double_3,
                z.text_box_width_m,
                z.text_box_height_m,
                z.anchor_code
            ]));
        }

        for z in decode_igarcs(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "ARC",
                z.center,
                z.radius,
                z.start_angle,
                z.end_angle,
                z.flag,
                z.sheet_layer_ref
            ]));
        }
        for z in decode_igcircles(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "CIRCLE",
                z.center,
                z.radius,
                z.flag,
                z.sheet_layer_ref
            ]));
        }
        for z in decode_igellipses(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "ELLIPSE",
                z.center,
                z.major_axis,
                z.ratio,
                z.flag,
                z.sheet_layer_ref
            ]));
        }
        for z in decode_igellipticalarcs(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "EARC",
                z.center,
                z.major_axis,
                z.ratio,
                z.sweep_start,
                z.sweep_end,
                z.flag,
                z.sheet_layer_ref
            ]));
        }
        for z in decode_igrectangles(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "RECT",
                z.origin,
                z.width,
                z.rotation,
                z.aspect,
                z.sheet_layer_ref
            ]));
        }
        for z in decode_igpoints(&s.data) {
            geometry.push(json!([nm, z.oid, "POINT", z.point, z.sheet_layer_ref]));
        }
        for z in decode_iggroups(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "GROUP",
                format!("{:?}", z.members),
                z.sheet_layer_ref
            ]));
        }
        for z in decode_igbspcurves(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "BSP",
                z.poles,
                z.weights,
                z.knots,
                z.sheet_layer_ref
            ]));
        }
        for z in decode_igboundaries(&s.data) {
            geometry.push(json!([
                nm,
                z.oid,
                "BOUNDARY",
                z.anchor,
                z.segment_count,
                format!("{:?}", z.member_refs),
                z.sheet_layer_ref
            ]));
        }
    }
    let stream = f
        .get_stream("/Unclustered Dynamic Attributes")
        .ok_or("missing UDA")?;
    for at in SheetChain::walk(&stream.data).starts {
        let Some(h) = parse_live_psm_header(&stream.data, at) else {
            continue;
        };
        if h.type_code != 0x0089 {
            continue;
        }
        let bytes = stream
            .data
            .get(
                h.body_start
                    ..h.body_start
                        .checked_add(h.bytes_to_follow as usize)
                        .ok_or("invalid length")?,
            )
            .ok_or("short UDA")?;
        let Some(row) = decode_attribute_row(bytes) else {
            continue;
        };
        let m = row.text("ModelID").unwrap_or_default();
        let d = row.text("DrawingID").unwrap_or_default();
        if !m.is_empty() || !d.is_empty() {
            attrs.push(json!([row.described, m, d]));
        }
    }
    if id.is_empty() || attrs.is_empty() || geometry.is_empty() {
        return Err("empty evidence".into());
    }
    println!(
        "{}",
        json!({"contract":"pid193-probe-1","doc_uid":id,"attrs":attrs,"graphics":geometry})
    );
    Ok(())
}
