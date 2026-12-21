//! Read-only replay for local, approved PID / Data / Meta triples.
//! Each line is a JSON object with code, pid, data, meta. No filenames are
//! emitted in the aggregate. Errors remain in the private report.

use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use OpenCADStudio::io::pid_convert::verify_dual_bundle;
use OpenCADStudio::io::pid_publish_check::{
    check_publish_xml_bytes, default_publish_spec, CheckMode, CheckOptions, PublishXmlKind,
};

#[derive(Deserialize)]
struct Pair {
    code: String,
    pid: PathBuf,
    data: PathBuf,
    meta: PathBuf,
}

fn xml(raw: &[u8]) -> Result<roxmltree::Document<'_>, String> {
    let text = std::str::from_utf8(raw).map_err(|e| e.to_string())?;
    roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

/// The two containers share header fields. Their roles and file identity
/// must also be checked, independent of the local filename and whitespace.
fn check_identity(data: &[u8], meta: &[u8]) -> Result<String, String> {
    let data_doc = xml(data)?;
    let root = data_doc.root_element();
    let uid = root
        .attribute("DocUID")
        .filter(|v| !v.trim().is_empty())
        .ok_or("missing DocUID")?;
    let name = root
        .attribute("DocName")
        .filter(|v| !v.trim().is_empty())
        .ok_or("missing DocName")?;
    let mut drawings = root.children().filter(|n| n.has_tag_name("PIDDrawing"));
    let drawing = drawings.next().ok_or("missing PIDDrawing")?;
    let mut objects = drawing.children().filter(|n| n.has_tag_name("IObject"));
    if !root.has_tag_name("Container")
        || drawings.next().is_some()
        || objects.next().and_then(|o| o.attribute("UID")) != Some(uid)
        || objects.next().is_some()
    {
        return Err("ambiguous or mismatched Data drawing identity".into());
    }

    let options = CheckOptions {
        mode: CheckMode::SchemaOnly,
        expected_plant: root.attribute("Plant").map(str::to_owned),
    };
    if let Some(v) = check_publish_xml_bytes(
        "Meta",
        PublishXmlKind::Meta,
        meta,
        default_publish_spec(),
        &options,
    )
    .first()
    {
        return Err(format!("invalid Meta: {}", v.code));
    }
    let meta_doc = xml(meta)?;
    let other = meta_doc.root_element();
    for key in ["DocUID", "DocName", "Plant", "Project", "Version"] {
        if root.attribute(key) != other.attribute(key) {
            return Err(format!("Data / Meta {key} mismatch"));
        }
    }
    let mut files = other
        .children()
        .filter(|n| n.has_tag_name("File"))
        .flat_map(|f| f.children().filter(|n| n.has_tag_name("IObject")));
    let expected = format!("{name}.pid");
    if files.next().and_then(|n| n.attribute("Name")) != Some(expected.as_str())
        || files.next().is_some()
    {
        return Err("Meta file identity mismatch".into());
    }
    Ok(uid.to_owned())
}

fn read_pair(pair: &Pair) -> Result<serde_json::Value, String> {
    let read = |path: &PathBuf| fs::read(path).map_err(|e| e.to_string());
    let data = read(&pair.data)?;
    let meta = read(&pair.meta)?;
    let pid = read(&pair.pid)?;
    let uid = check_identity(&data, &meta)?;
    let r = verify_dual_bundle(&uid, &data, &pid, None, &pair.code)?;
    Ok(json!({"valid":r.is_cross_file_and_a_valid(),"verification":r}))
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let input = args.next().ok_or("expected pairs.jsonl and report.jsonl")?;
    let output = args.next().ok_or("missing report.jsonl")?;
    let pairs = fs::read_to_string(input).map_err(|e| e.to_string())?;
    let mut seen = BTreeSet::new();
    let mut invalid = 0;
    let mut report = fs::File::create_new(output).map_err(|e| e.to_string())?;
    for line in pairs.lines() {
        let pair: Pair = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if pair.code.is_empty() || !seen.insert(pair.code.clone()) {
            return Err("duplicate or empty input code".into());
        }
        let result = read_pair(&pair).unwrap_or_else(|e| json!({"valid":false,"error":e}));
        invalid += usize::from(result["valid"] != true);
        writeln!(report, "{}", json!({"code":pair.code, "result":result}))
            .map_err(|e| e.to_string())?;
    }
    println!("pairs={} invalid={invalid}", seen.len());
    if seen.is_empty() || invalid != 0 {
        return Err("empty or incomplete reconciliation".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use OpenCADStudio::io::pid_publish::{export_drawing_bundle, ExportDrawing};

    #[test]
    fn header_alone_cannot_identify_a_meta_file() {
        let uid = "11111111222222223333333344444444";
        let drawing = ExportDrawing::new("P01", uid, "TEST");
        let pair = export_drawing_bundle(&drawing).unwrap();
        let data = &pair.data_xml;
        let meta = &pair.meta_xml;
        assert_eq!(check_identity(data, meta).unwrap(), uid);
        assert!(check_identity(data, data).is_err());
        let text = std::str::from_utf8(meta).unwrap();
        let header = format!(
            "{}</Container>",
            text.split("<DocumentVersion>").next().unwrap()
        );
        assert!(check_identity(data, header.as_bytes()).is_err());
        let renamed = text.replace("TEST.pid", "OTHER.pid");
        assert_ne!(renamed, text);
        assert!(check_identity(data, renamed.as_bytes()).is_err());
    }
}
