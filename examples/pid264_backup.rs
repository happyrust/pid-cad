//! Read-only evidence probe for native PID backups. Document identity may be absent.
//! This does not relax pid193_probe's checks on newly exported files.
use pid_parse::parsers::attribute_rows::decode_attribute_row;
use pid_parse::parsers::sheet_records::{decode_igsymbols, parse_live_psm_header, SheetChain};
use pid_parse::{PidPackage, SummaryPropertyValue};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = PidPackage::from_path(std::env::args_os().nth(1).ok_or("missing backup PID")?)?;
    let doc = file
        .parsed
        .summary
        .as_ref()
        .and_then(|s| s.user_properties.get("_SPID"))
        .and_then(|x| match x {
            SummaryPropertyValue::Lpstr(t) | SummaryPropertyValue::Lpwstr(t) => Some(t.as_str()),
            _ => None,
        });
    let mut symbols = Vec::new();
    for (path, stream) in &file.streams {
        let sheet = path.trim_start_matches('/');
        if sheet.starts_with("Sheet") && !sheet.contains('/') {
            for obj in decode_igsymbols(&stream.data) {
                symbols.push(obj.oid);
            }
        }
    }
    let stream = file
        .get_stream("/Unclustered Dynamic Attributes")
        .ok_or("missing UDA")?;
    let mut rows = Vec::new();
    for offset in SheetChain::walk(&stream.data).starts {
        let Some(h) = parse_live_psm_header(&stream.data, offset) else {
            continue;
        };
        if h.type_code != 0x0089 {
            continue;
        }
        let end = h
            .body_start
            .checked_add(h.bytes_to_follow as usize)
            .ok_or("attribute length")?;
        let body = stream
            .data
            .get(h.body_start..end)
            .ok_or("truncated attributes")?;
        if let Some(row) = decode_attribute_row(body) {
            let model = row.text("ModelID").unwrap_or_default();
            let drawing = row.text("DrawingID").unwrap_or_default();
            if !model.is_empty() || !drawing.is_empty() {
                rows.push(json!([row.described, model, drawing]));
            }
        }
    }
    if rows.is_empty() {
        return Err("empty native attributes".into());
    }
    println!(
        "{}",
        json!({"doc_uid":doc, "symbols":symbols, "attrs":rows})
    );
    Ok(())
}
