//! Verify just the files in the current conversion. Old files may share the
//! output directory, but cannot complete a receipt or replace a missing file.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::super::delivery::check_stem;
use super::{verify_dual_bundle, BatchConvertSummary, CheckOutcome, ConvertSheetReport};

fn parse_xml(bytes: &[u8]) -> Result<roxmltree::Document<'_>, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

pub fn verify_published_xml_pair(
    stem: &str,
    expected_plant: &str,
    data_xml: &[u8],
    meta_xml: &[u8],
) -> Result<(), String> {
    check_pair(stem, expected_plant, data_xml, meta_xml, None)
}

pub(in crate::io::pid_convert) fn check_pair(
    stem: &str,
    expected_plant: &str,
    data_xml: &[u8],
    meta_xml: &[u8],
    sheet: Option<&ConvertSheetReport>,
) -> Result<(), String> {
    use crate::io::pid_publish_check::{
        check_publish_xml_bytes, default_publish_spec, CheckOptions, PublishXmlKind,
    };
    let options = CheckOptions {
        expected_plant: (!expected_plant.trim().is_empty()).then(|| expected_plant.to_string()),
        ..Default::default()
    };
    for (suffix, kind, raw) in [
        ("_Data.xml", PublishXmlKind::Data, data_xml),
        ("_Meta.xml", PublishXmlKind::Meta, meta_xml),
    ] {
        let file = format!("{stem}{suffix}");
        let problems = check_publish_xml_bytes(&file, kind, raw, default_publish_spec(), &options);
        if let Some(first) = problems.first() {
            return Err(format!(
                "{file} StrictVendor violations ({}): {first:?}",
                problems.len()
            ));
        }
    }
    // Two individually valid exports may refer to different drawings.
    let data = parse_xml(data_xml)?;
    let meta = parse_xml(meta_xml)?;
    let root = data.root_element();
    let other = meta.root_element();
    for field in ["DocUID", "DocName", "Plant", "Project", "Version"] {
        if root.attribute(field) != other.attribute(field) {
            return Err(format!("{stem} 的数据与文档信息不匹配（{field}）"));
        }
    }
    let name = root
        .attribute("DocName")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{stem} 缺少图纸名称"))?;
    let pid_name = format!("{name}.pid");
    let mut drawings = root.children().filter(|n| n.has_tag_name("PIDDrawing"));
    let mut ids = drawings
        .next()
        .into_iter()
        .flat_map(|n| n.children().filter(|q| q.has_tag_name("IObject")));
    if drawings.next().is_some()
        || ids.next().and_then(|r| r.attribute("UID")) != root.attribute("DocUID")
        || ids.next().is_some()
    {
        return Err(format!("{stem} 图纸身份不唯一或不一致"));
    }
    let mut files = other
        .children()
        .filter(|n| n.has_tag_name("File"))
        .flat_map(|n| n.children().filter(|c| c.has_tag_name("IObject")));
    if files.next().and_then(|n| n.attribute("Name")) != Some(pid_name.as_str())
        || files.next().is_some()
    {
        return Err(format!("{stem} 的文档信息引用了错误的图纸文件"));
    }
    verify_version_links(other, root.attribute("DocUID").ok_or("missing DocUID")?)?;
    if let Some(report) = sheet {
        if name != report.drawing_name
            || root.attribute("DocUID") != Some(report.doc_uid.as_str())
            || root.attribute("Plant") != Some(report.plant.as_str())
        {
            return Err(format!("{stem} 的图纸身份与回执不符"));
        }
        // Count only model objects and model relations. The writer adds
        // drawing/representation records and their links during publication.
        let mut items = 0;
        let mut relations = 0;
        for node in root.children().filter(|n| n.is_element()) {
            match node.tag_name().name() {
                "PIDDrawing" | "PIDRepresentation" => {}
                "Rel" => {
                    let def = node
                        .children()
                        .find(|r| r.has_tag_name("IRel"))
                        .and_then(|r| r.attribute("DefUID"));
                    if !matches!(def, Some("DwgRepresentationComposition" | "DrawingItems")) {
                        relations += 1;
                    }
                }
                _ => items += 1,
            }
        }
        if report.total_items_written != items || report.total_relations_written != relations {
            return Err(format!("{stem} 的对象或关系数量与数据文件不符"));
        }
    }
    Ok(())
}

fn verify_version_links(root: roxmltree::Node<'_, '_>, doc: &str) -> Result<(), String> {
    let uid = |kind: &str| {
        let mut objects = root
            .children()
            .filter(|n| n.has_tag_name(kind))
            .flat_map(|n| n.children().filter(|c| c.has_tag_name("IObject")));
        let id = objects
            .next()
            .and_then(|n| n.attribute("UID"))
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("Meta 缺少 {kind} UID"))?;
        if objects.next().is_some() {
            return Err(format!("Meta 重复 {kind}"));
        }
        Ok(id)
    };
    let version = uid("DocumentVersion")?;
    let revision = uid("DocumentRevision")?;
    let file = uid("File")?;
    if BTreeSet::from([doc, version, revision, file]).len() != 4 {
        return Err("Meta 文档身份重复".into());
    }
    let mut expected = BTreeSet::from([
        ("VersionedDoc", doc, version),
        ("RevisedDocument", revision, doc),
        ("FileComposition", file, version),
    ]);
    for rel in root
        .children()
        .filter(|n| n.has_tag_name("Rel"))
        .flat_map(|n| n.children().filter(|c| c.has_tag_name("IRel")))
    {
        let edge = (
            rel.attribute("DefUID").unwrap_or_default(),
            rel.attribute("UID1").unwrap_or_default(),
            rel.attribute("UID2").unwrap_or_default(),
        );
        if !expected.remove(&edge) {
            return Err("Meta 文档、版本或文件关系错误".into());
        }
    }
    if !expected.is_empty() {
        return Err("Meta 文档关系缺失".into());
    }
    Ok(())
}

pub(in crate::io::pid_convert) fn verify_pdf(
    stem: &str,
    bytes: &[u8],
    expected_len: Option<usize>,
) -> Result<(), String> {
    if expected_len != Some(bytes.len())
        || !bytes.starts_with(b"%PDF-")
        || !bytes.trim_ascii_end().ends_with(b"%%EOF")
    {
        return Err(format!("{stem} 的 PDF 长度或文件头尾异常"));
    }
    let doc = lopdf::Document::load_mem(bytes).map_err(|e| format!("{stem} PDF 读取失败：{e}"))?;
    let pages = doc.get_pages();
    if pages.is_empty()
        || pages.values().any(|id| {
            doc.get_page_content(*id)
                .map_or(true, |content| content.trim_ascii().is_empty())
        })
    {
        return Err(format!("{stem} 的 PDF 未读取到有效图面"));
    }
    Ok(())
}

fn read_artifact(
    dir: &Path,
    batch: &BatchConvertSummary,
    stem: &str,
    suffix: &str,
) -> Result<Vec<u8>, String> {
    let name = format!("{stem}{suffix}");
    let hash = batch
        .files_sha256
        .get(&name)
        .ok_or_else(|| format!("missing receipt for {name}"))?;
    let path = dir.join(&name);
    let info = fs::symlink_metadata(&path).map_err(|e| format!("{name}: {e}"))?;
    if !info.is_file() || info.len() == 0 {
        return Err(format!("无效的导出文件：{name}"));
    }
    let bytes = fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
    if format!("{:x}", Sha256::digest(&bytes)) != *hash {
        return Err(format!("output changed since export: {name}"));
    }
    Ok(bytes)
}

fn check_sheet(
    dir: &Path,
    batch: &BatchConvertSummary,
    sheet: &ConvertSheetReport,
    plant: &str,
) -> Result<(), String> {
    let name = &sheet.drawing_name;
    let read = |suffix: &str| read_artifact(dir, batch, name, suffix);
    let data = read("_Data.xml")?;
    check_pair(name, plant, &data, &read("_Meta.xml")?, Some(sheet))?;
    let coverage = read("_Coverage.json")?;
    let expected = serde_json::to_vec_pretty(sheet).map_err(|e| e.to_string())?;
    // The converter writes this exact report plus a final newline. Keep the
    // original number representation and reject duplicate fields.
    if coverage.strip_suffix(b"\n").unwrap_or(&coverage) != expected {
        return Err(format!("{name} 覆盖报告与本次转换回执不符"));
    }
    if let Some(report) = &sheet.pid_verification {
        let pid = read(".pid")?;
        let actual = verify_dual_bundle(&sheet.doc_uid, &data, &pid, None, name)
            .map_err(|e| format!("{name} 智能图纸回读失败：{e}"))?;
        if !report.is_cross_file_and_a_valid()
            || !actual.is_cross_file_and_a_valid()
            || report.xml_rep_count != actual.xml_rep_count
            || report.a_level_normalized_entities != actual.a_level_normalized_entities
        {
            return Err(format!("{name} 回读的图模绑定与回执不符"));
        }
        if report.b_level_pdf_bytes.is_some() {
            verify_pdf(name, &read(".pidplot.pdf")?, report.b_level_pdf_bytes)?;
        }
    }
    Ok(())
}

/// A failed conversion retains good sheets for diagnosis. Check the whole
/// receipt before using any of them to generate a batch-wide report.
pub(in crate::io::pid_convert) fn require_complete_batch(
    summary: &BatchConvertSummary,
) -> Result<(), String> {
    let n = summary.sheets.len();
    if n == 0
        || summary.files_converted != n
        || summary.files_failed != 0
        || !summary.errors.is_empty()
        || summary.checks_by_sheet.len() != n
        || summary.strict_pairs_checked != n
    {
        return Err("批次包含失败图纸或回执不完整".into());
    }
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut pid_count = 0;
    let mut plot_count = 0;
    let mut items = 0usize;
    let mut relations = 0usize;
    for sheet in &summary.sheets {
        let name = &sheet.drawing_name;
        check_stem(name)?;
        if !names.insert(name.to_lowercase()) || !ids.insert(&sheet.doc_uid) {
            return Err(format!("{name} 图纸名称或文档标识重复"));
        }
        if !summary
            .files_sha256
            .contains_key(&format!("{name}_Data.xml"))
        {
            return Err(format!("{name} 缺少本次写出的配套属性文件"));
        }
        let checks = summary
            .checks_by_sheet
            .get(name)
            .ok_or_else(|| format!("{name} 缺少校验记录"))?;
        let mut plot = CheckOutcome::NotRun;
        if let Some(r) = &sheet.pid_verification {
            pid_count += 1;
            if r.b_level_pdf_bytes.is_some()
                || r.b_level_cad_entities.is_some()
                || r.b_level_pdf_primitives.is_some()
                || r.b_level_pdf_on_page.is_some()
            {
                if !r.is_b_plot_valid() {
                    return Err(format!("{name} 的出图记录不完整"));
                }
                plot = CheckOutcome::Passed;
                plot_count += 1;
            }
        }
        if checks.strict_vendor != CheckOutcome::Passed || checks.plot != plot {
            return Err(format!("{name} 的校验状态与回执不符"));
        }
        items = items
            .checked_add(sheet.total_items_written)
            .ok_or("对象计数溢出")?;
        relations = relations
            .checked_add(sheet.total_relations_written)
            .ok_or("关系计数溢出")?;
    }
    if summary.pid_files_written != pid_count
        || summary.plots_checked != plot_count
        || summary.pdf_files_plotted != plot_count
        || summary.files_sha256.len() != 3 * n + pid_count + plot_count
        || summary.total_items_written != items
        || summary.total_relations_written != relations
    {
        return Err("批次回执的文件、对象或关系总数与逐图记录不符".into());
    }
    Ok(())
}

/// Validate the current batch's outputs. Files are selected from per-sheet
/// verification records, so an incomplete hash map cannot hide a missing file.
pub fn verify_batch_dir_strict(
    out_dir: &Path,
    expected_plant: &str,
    summary: &BatchConvertSummary,
) -> Result<(), String> {
    require_complete_batch(summary)?;
    for sheet in &summary.sheets {
        check_sheet(out_dir, summary, sheet, expected_plant)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::pid_convert::{
        convert_path_to_dir, delivery::Stage, extract_bom_from_receipt, extract_loops_from_receipt,
        ConvertOptions,
    };

    #[test]
    fn issue283_partial_batch_cannot_supply_a_schedule_or_loop_index() {
        let dir = Stage::new(&std::env::temp_dir()).unwrap();
        let input = dir.0.join("inputs");
        fs::create_dir(&input).unwrap();
        let drawing = input.join("sheet.dxf");
        fs::copy("tests/fixtures/plot/page-setups-metric.dxf", &drawing).unwrap();
        let opts = ConvertOptions::default();
        let complete = dir.0.join("complete");
        let good = convert_path_to_dir(&drawing, &complete, &opts).unwrap();
        extract_bom_from_receipt(&complete, &good).unwrap();
        extract_loops_from_receipt(&complete, &good).unwrap();

        fs::write(input.join("bad.dxf"), b"invalid drawing").unwrap();
        let mixed = dir.0.join("mixed");
        let receipt = convert_path_to_dir(&input, &mixed, &opts).unwrap();
        assert_eq!((receipt.files_converted, receipt.files_failed), (1, 1));
        assert_eq!(receipt.errors.len(), 1);
        assert_eq!(receipt.files_sha256, good.files_sha256);
        let rejected = |summary: &BatchConvertSummary| {
            assert!(extract_bom_from_receipt(&mixed, summary).is_err());
            assert!(extract_loops_from_receipt(&mixed, summary).is_err());
        };
        rejected(&receipt);
        let mut truncated = receipt.clone();
        truncated.files_failed = 0;
        rejected(&truncated);
        truncated.errors.clear();
        rejected(&truncated);
        let mut unchecked = good.clone();
        unchecked
            .checks_by_sheet
            .get_mut("sheet")
            .unwrap()
            .strict_vendor = CheckOutcome::NotRun;
        rejected(&unchecked);
        let mut swapped = good.clone();
        let hash = swapped.files_sha256.remove("sheet_Data.xml").unwrap();
        fs::copy(mixed.join("sheet_Data.xml"), mixed.join("other_Data.xml")).unwrap();
        swapped.files_sha256.insert("other_Data.xml".into(), hash);
        rejected(&swapped);
    }
}
