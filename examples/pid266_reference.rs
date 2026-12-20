//! Reference-only sheet geometry and identity. The audit independently checks CP1200 properties.
//! This output must never be used as proof of a platform export.
use pid_parse::parsers::attribute_rows::decode_attribute_row;
use pid_parse::parsers::sheet_records::*;
use pid_parse::{PidPackage, PidSemanticIndex, SummaryPropertyValue};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("missing reference PID")?;
    let xml = std::env::args_os()
        .nth(2)
        .ok_or("missing reference Data XML")?;
    let package = PidPackage::from_path(path)?;
    let raw = std::fs::read_to_string(xml)?;
    let index = PidSemanticIndex::from_xml(raw.trim_start_matches('\u{feff}'), &package.parsed);
    let doc_uid = package
        .parsed
        .summary
        .as_ref()
        .and_then(|s| s.user_properties.get("_SPID"))
        .and_then(|v| match v {
            SummaryPropertyValue::Lpstr(t) | SummaryPropertyValue::Lpwstr(t) => Some(t.as_str()),
            _ => None,
        });
    let mut graphics = Vec::new();
    let mut sites = Vec::new();
    for (path, stream) in &package.streams {
        let name = path.trim_start_matches('/');
        if !name.starts_with("Sheet") || name.contains('/') {
            continue;
        }
        for line in decode_iglines(&stream.data) {
            graphics.push(json!([name, line.oid, "LINE", line.start, line.end]));
        }
        for line in decode_iglinestrings(&stream.data) {
            graphics.push(json!([name, line.oid, "POLY", line.vertices]));
        }
        for symbol in decode_igsymbols(&stream.data) {
            sites.push((symbol.oid, symbol.jsite_ref));
            graphics.push(json!([name, symbol.oid, "SYMBOL", symbol.insertion]));
        }
    }
    let mut resolved = Vec::new();
    for g in &graphics {
        let oid = g[1].as_u64().ok_or("invalid graphic id")? as u32;
        if let Some(hit) = index.resolve(oid) {
            let obj = hit.object();
            resolved.push(json!([obj.record_oid, oid]));
        }
    }
    let mut attrs = Vec::new();
    if let Some(stream) = package.get_stream("/Unclustered Dynamic Attributes") {
        for at in SheetChain::walk(&stream.data).starts {
            let Some(h) = parse_live_psm_header(&stream.data, at) else {
                continue;
            };
            if h.type_code != 0x0089 {
                continue;
            }
            let end = h
                .body_start
                .checked_add(h.bytes_to_follow as usize)
                .ok_or("bad UDA length")?;
            let body = stream.data.get(h.body_start..end).ok_or("truncated UDA")?;
            if let Some(row) = decode_attribute_row(body) {
                attrs.push(json!([
                    row.described,
                    row.text("ModelID"),
                    row.text("DrawingID")
                ]));
            }
        }
    }
    if graphics.is_empty() {
        return Err("no sheet graphics".into());
    }
    serde_json::to_writer(
        std::io::stdout().lock(),
        &json!({
            "contract":"signal266-reference-only", "doc_uid":doc_uid, "sites":sites, "resolved":resolved,"graphics":graphics, "attrs":attrs
        }),
    )?;
    Ok(())
}
