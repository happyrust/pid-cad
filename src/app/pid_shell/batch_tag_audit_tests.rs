use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[test]
#[ignore = "requires a frozen drawing directory and a private output path"]
fn phase_one_tag_inventory() {
    let dir = PathBuf::from(std::env::var_os("OCS_TAG_INPUTS").expect("input folder"));
    let out = PathBuf::from(std::env::var_os("OCS_TAG_OUTPUT").expect("new report"));
    assert!(!out.exists());
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("dwg") || x.eq_ignore_ascii_case("dxf"))
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    let mut sheets = Vec::new();
    for path in paths {
        let before = crate::io::recovery::sha256_file(&path).unwrap();
        let doc = crate::io::load_file(&path).unwrap();
        assert!(!crate::io::pid_convert::promote::is_reviewed(&doc));
        let rec = recognise_sppid_sheet(
            &doc,
            default_legend_class_map(),
            ConfidenceThresholds::default(),
        );
        let mut by_tag = BTreeMap::new();
        for (index, sym) in rec.symbols.iter().enumerate() {
            let Some(tag) = sym.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let mut hit = serde_json::json!({"handle":sym.entity_handle,"members":sym.member_handles,
                "labels":sym.tag_handles,"at":sym.at});
            let borrowed: Vec<_> = rec
                .borrowed_tag_sources(index)
                .map(|(circle, labels)| serde_json::json!({"circle":circle, "labels":labels}))
                .collect();
            if !borrowed.is_empty() {
                hit["borrowed"] = serde_json::Value::Array(borrowed);
            }
            by_tag
                .entry((sym.sppid_class.as_str(), tag))
                .or_insert_with(Vec::new)
                .push(hit);
        }
        let groups: Vec<_> = by_tag
            .into_iter()
            .filter(|(_, hits)| hits.len() > 1)
            .map(|((class, tag), hits)| serde_json::json!({"class":class,"tag":tag,"hits":hits}))
            .collect();
        assert_eq!(before, crate::io::recovery::sha256_file(&path).unwrap());
        sheets.push(
            serde_json::json!({"name":path.file_name().unwrap().to_str().unwrap(),
            "sha256":before,"groups":groups}),
        );
    }
    serde_json::to_writer_pretty(std::fs::File::create_new(out).unwrap(), &sheets).unwrap();
}
