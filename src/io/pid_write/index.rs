//! Seed-plus-increment `.pid` stream assembler, `JSheetLayer` / `PSMspacemap` /
//! `JSitesList` index synchronizer, and post-write index consistency checker
//! (`L5-4` / `L5-5` / `#129`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pid_parse::parsers::attribute_rows::decode_attribute_row;
use pid_parse::parsers::cluster_header::decode_psm_cluster0_body_records;
use pid_parse::parsers::jsites_list::{parse_jsites_list, JSITES_LIST_MAGIC};
use pid_parse::parsers::psm_tables::{parse_psm_space_map, SPACE_MAP_MAGIC};
use pid_parse::parsers::sheet_display_order::{sheet_display_order_or_why, NoDisplayOrder};
use pid_parse::parsers::sheet_layers::PSM_TYPE_CODE_JSHEET_LAYER;
use pid_parse::parsers::sheet_records::{
    decode_iglines, decode_iglinestrings, decode_igsymbols, decode_igtextboxes,
    parse_live_psm_header, sheet_record_starts, SheetChain,
};
use pid_parse::style_link::DocumentStyleTable;
use pid_parse::{PidPackage, PidWriter, WritePlan};
use serde::{Deserialize, Serialize};

use super::oid::{attribute_oid_segments, sheet_oid_segments, SeedOidPool};
use super::records::{
    encode_freeform_attr_row_record, encode_igline2d_record, encode_iglinestring2d_record,
    encode_igsymbol2d_record, encode_igtextbox_record, encode_jproperties_for_sym_path,
    mm_to_sheet_m, SymbolRecordParams, TextAnchor, TextPlacement,
};
use super::seed::stamp_seed_drawing_identity;
use super::server_doc::{
    encode_flavor_manager_record, encode_ldc_site_record, encode_site_ldc_relation_record,
    ensure_psm_roots_named, scan_flavor_managers, update_site_ldc_relation_count,
    ServerDocumentState, SymbolSource, SERVER_DOCUMENT_ROOT_NAME,
};
use super::sheet_table::{EntryPen, Extent, SheetTable, SYMBOL_ENTRY_WORD};
use super::styles::{LineLook, TextLook, TextStyles};

const CHAIN_MAGIC: u32 = 0x6C90_F544;
const SPACE_MAP_ENTRY_LIVE: u32 = 0x0002_0000;
/// 线样式读不出笔宽时当它是这么宽，米：模板里 Normal 线样式的笔宽。
const DEFAULT_PEN_M: f64 = 0.000_35;
/// 符号定义里量不出图形范围时，范围盒取插入点四周这么远，米。
const SYMBOL_REACH_M: f64 = 0.005;
/// 模板里 Normal 的字高，毫米：样式表读不出来时估文字的范围用。
const NORMAL_TEXT_HEIGHT_MM: f64 = 3.175;
const GRAPHIC_LAYER_WRITING_TYPES: &[u16] = &[
    0x0013, 0x0018, 0x0020, 0x003D, 0x004D, 0x0059, 0x005D, 0x005E, 0x0061, 0x0084, 0x00CE, 0x0115,
];

/// Line primitive to add onto the sheet (`mm` coordinates converted to sheet metres).
#[derive(Debug, Clone)]
pub struct AddedLineSpec {
    pub preferred_oid: Option<u32>,
    pub start_mm: (f64, f64),
    pub end_mm: (f64, f64),
    /// 图纸的样式表读不出来、或者没给样子时，线记录引用的样式编号。
    pub style_index: u32,
    /// 这条线的样子：线宽、虚线、颜色。样式表里没有这种样子的线样式就添一个；不给就用 `style_index`。
    pub look: Option<LineLook>,
}

/// Polyline primitive (`>= 2` vertices in `mm`) to add onto the sheet.
#[derive(Debug, Clone)]
pub struct AddedPolylineSpec {
    pub preferred_oid: Option<u32>,
    pub vertices_mm: Vec<(f64, f64)>,
    /// 图纸的样式表读不出来、或者没给样子时，折线记录引用的样式编号。
    pub style_index: u32,
    /// 这条折线的样子，和 [`AddedLineSpec::look`] 一样。
    pub look: Option<LineLook>,
}

/// Text annotation (`mm` insertion + radians rotation) to add onto the sheet.
#[derive(Debug, Clone)]
pub struct AddedTextSpec {
    pub preferred_oid: Option<u32>,
    pub text: String,
    pub insertion_mm: (f64, f64),
    pub rotation_rad: f64,
    /// 插入点在这行字的哪一头。
    pub anchor: TextAnchor,
    /// 图纸的样式表读不出来时，文字记录引用的样式编号。
    pub style_index: u32,
    /// 这行字的样子：字体、字高、字宽。样式表里没有这种样子的文字样式就添一个；
    /// 不给是模板里 Normal 的字。
    pub look: Option<TextLook>,
}

/// Symbol placement (`0x00CE igSymbol2d` + embedded `/JSite<id>` body cache).
#[derive(Debug, Clone)]
pub struct AddedSymbolSpec {
    pub preferred_oid: Option<u32>,
    pub symbol_rel_path: String,
    pub insertion_mm: (f64, f64),
    pub rotation_rad: f64,
    /// 本体先左右翻转，再旋转。
    pub mirrored: bool,
    pub scale: f64,
    pub style_ref: u32,
}

/// `0x0089 FreeFormAttrSet` (`P&IDAttributes`) linking a `GraphicOID` to its XML `UID`.
#[derive(Debug, Clone)]
pub struct AddedAttributeSpec {
    pub described_graphic_oid: u32,
    pub model_uid: String,
    pub representation_uid: String,
    pub sppid_class: String,
    pub drawing_no: String,
    pub item_tag: Option<String>,
}

/// Declarative batch of increments to apply onto a seed `PidPackage`.
#[derive(Debug, Clone, Default)]
pub struct PidWriteIncrements {
    pub doc_uid: Option<String>,
    pub plant_name: Option<String>,
    pub template_name: Option<String>,
    pub lines: Vec<AddedLineSpec>,
    pub polylines: Vec<AddedPolylineSpec>,
    pub texts: Vec<AddedTextSpec>,
    pub symbols: Vec<AddedSymbolSpec>,
    pub attributes: Vec<AddedAttributeSpec>,
    /// 图纸的纸张改成这么大（宽、高，毫米）；不给就留着种子里的纸张。页面跟着原图的图纸走、不用模板的
    /// 图幅时给（模板自带的图框要先拿掉，见 [`super::drop_template_frame`]）。读图的一方读出来的页面见
    /// [`super::stated_paper_mm`]。
    pub paper_mm: Option<(f64, f64)>,
}

/// Summary of OIDs allocated and records appended during `apply_increments_to_seed`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PidWriteStats {
    pub line_oids: Vec<u32>,
    pub polyline_oids: Vec<u32>,
    pub text_oids: Vec<u32>,
    pub symbol_oids: Vec<u32>,
    pub attribute_row_oids: Vec<u32>,
    pub cloned_jsite_ids: Vec<u32>,
    #[serde(default)]
    pub server_document_oid: Option<u32>,
}

/// Post-write index & record-chain consistency check report (`L5-5`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexCheckReport {
    pub chain_fault_count: usize,
    pub duplicate_oids: Vec<u32>,
    pub dangling_spacemap_refs: Vec<String>,
    pub layer_count_mismatches: Vec<String>,
    pub missing_jsites: Vec<u32>,
    /// 图纸流里的活记录，在图纸对象表里没有位置的。根对象表里没有这张图纸的表时不查。
    #[serde(default)]
    pub unlisted_sheet_records: usize,
    /// 编号不在自己那张表的编号段里的记录：图纸流里的记录不在根对象表的段里，属性行不在属性表的段里。
    /// 包里没有簇表（读不出哪张表用哪几段）时不查。
    #[serde(default)]
    pub misplaced_oids: usize,
    pub decoded_lines: usize,
    pub decoded_polylines: usize,
    pub decoded_texts: usize,
    pub decoded_symbols: usize,
    pub decoded_attr_rows: usize,
}

impl IndexCheckReport {
    pub fn is_consistent(&self) -> bool {
        self.chain_fault_count == 0
            && self.duplicate_oids.is_empty()
            && self.dangling_spacemap_refs.is_empty()
            && self.layer_count_mismatches.is_empty()
            && self.missing_jsites.is_empty()
            && self.unlisted_sheet_records == 0
            && self.misplaced_oids == 0
    }
}

fn append_to_top_cluster(
    existing: Option<&[u8]>,
    appended: &[u8],
    added_count: u32,
) -> Result<Vec<u8>, String> {
    match existing {
        Some(raw) if !raw.is_empty() => {
            let walk = SheetChain::walk(raw);
            if walk.wrong_magic().is_none() && walk.stop.is_none() {
                append_to_chain_stream(Some(raw), appended)
            } else {
                // 兼容前部含非连续段/string-table 的文档 `/PSMcluster0`（含合成夹具与部分真值图）
                let mut out = raw.to_vec();
                out.extend_from_slice(appended);
                if out.len() >= 8 {
                    let old = u32::from_le_bytes([out[4], out[5], out[6], out[7]]);
                    out[4..8].copy_from_slice(&old.saturating_add(added_count).to_le_bytes());
                }
                Ok(out)
            }
        }
        _ => append_to_chain_stream(None, appended),
    }
}

fn append_to_chain_stream(existing: Option<&[u8]>, appended: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = match existing {
        Some(raw) if !raw.is_empty() => {
            let walk = SheetChain::walk(raw);
            if walk.wrong_magic().is_some() || walk.stop.is_some() {
                return Err(format!(
                    "target chain stream is not a clean 0x6C90F544 record chain (len={}, end={})",
                    raw.len(),
                    walk.end
                ));
            }
            raw.to_vec()
        }
        _ => {
            let mut init = CHAIN_MAGIC.to_le_bytes().to_vec();
            init.extend_from_slice(&0u32.to_le_bytes());
            init
        }
    };
    out.extend_from_slice(appended);
    let final_walk = SheetChain::walk(&out);
    if final_walk.stop.is_some() {
        return Err("appended records broke 0x6C90F544 chain framing".into());
    }
    let live = u32::try_from(final_walk.live_records).unwrap_or(u32::MAX);
    out[4..8].copy_from_slice(&live.to_le_bytes());
    Ok(out)
}

fn update_psmcluster0_layer_counts(
    cluster_bytes: &[u8],
    layer_deltas: &BTreeMap<u32, u32>,
) -> Vec<u8> {
    let mut updated = cluster_bytes.to_vec();
    if layer_deltas.is_empty() {
        return updated;
    }
    for rec in decode_psm_cluster0_body_records(cluster_bytes) {
        if rec.type_code != PSM_TYPE_CODE_JSHEET_LAYER || rec.raw_payload.len() < 16 {
            continue;
        }
        let oid = u32::from_le_bytes([
            rec.raw_payload[0],
            rec.raw_payload[1],
            rec.raw_payload[2],
            rec.raw_payload[3],
        ]);
        if let Some(&delta) = layer_deltas.get(&oid) {
            if delta > 0 {
                let count_off = rec.byte_range.start + 6 + 12;
                if count_off + 4 <= updated.len() {
                    let old_cnt = u32::from_le_bytes([
                        updated[count_off],
                        updated[count_off + 1],
                        updated[count_off + 2],
                        updated[count_off + 3],
                    ]);
                    let new_cnt = old_cnt.saturating_add(delta);
                    updated[count_off..count_off + 4].copy_from_slice(&new_cnt.to_le_bytes());
                }
            }
        }
    }
    updated
}

fn ensure_jsites_list_contains(existing: Option<&[u8]>, new_sites: &[u32]) -> Vec<u8> {
    let mut entries: Vec<u32> = existing
        .and_then(parse_jsites_list)
        .map(|d| d.entries)
        .unwrap_or_default();
    for &sid in new_sites {
        if !entries.contains(&sid) {
            entries.push(sid);
        }
    }
    let mut buf = Vec::with_capacity(8 + entries.len() * 4);
    buf.extend_from_slice(&JSITES_LIST_MAGIC);
    buf.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for sid in entries {
        buf.extend_from_slice(&sid.to_le_bytes());
    }
    buf
}

pub(super) fn symbol_key(path: &str) -> String {
    path.trim()
        .trim_start_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_uppercase()
}

fn matching_symbol_site(seed: &PidPackage, server_oid: u32, key: &str) -> Option<u32> {
    seed.parsed.jsites.iter().find_map(|js| {
        let id = js.name.strip_prefix("JSite")?.parse::<u32>().ok()?;
        let path = symbol_key(js.symbol_path.as_ref()?);
        let relative = path
            .rsplit_once("\\REF\\SYMBOLS\\")
            .map_or(path.as_str(), |(_, rel)| rel);
        (id != server_oid && relative == key).then_some(id)
    })
}

// Only a class-bound two-way valve is subject to the tag requirement.
// Instrument graphics and plain strokes can use similar outlines.
fn check_mapped_valve_tags(increments: &PidWriteIncrements) -> Result<(), String> {
    let attrs: BTreeMap<_, _> = increments
        .attributes
        .iter()
        .map(|a| (a.described_graphic_oid, a))
        .collect();
    for sym in &increments.symbols {
        let Some(attr) = sym.preferred_oid.and_then(|id| attrs.get(&id)) else {
            continue;
        };
        if attr.sppid_class != "PIDPipingComponent"
            || attr
                .item_tag
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        let path = symbol_key(&sym.symbol_rel_path);
        let Some(name) = path.strip_prefix(r"PIPING\VALVES\2 WAY COMMON\") else {
            continue;
        };
        if ["GATE VALVE TYPE ", "GLOBE VALVE TYPE ", "BALL VALVE TYPE "]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            return Err(format!(
                "符号图元 {} 缺少阀门位号。",
                attr.described_graphic_oid
            ));
        }
    }
    Ok(())
}

fn load_symbol_sources(
    seed: &PidPackage,
    server: &ServerDocumentState,
    symbols: &[AddedSymbolSpec],
    dir: Option<&Path>,
    existing: &BTreeMap<u32, (u32, u32)>,
) -> Result<BTreeMap<String, SymbolSource>, String> {
    let mut sources = BTreeMap::new();
    let locate = |index: usize, reason: &str| match symbols[index].preferred_oid {
        Some(oid) => format!("符号图元 {oid}：{reason}"),
        None => format!("第 {} 个符号：{reason}", index + 1),
    };
    #[cfg(test)]
    let fixture = super::fixtures::selected();
    #[cfg(test)]
    let dir = dir.or_else(|| fixture.as_ref().map(|item| item.0.as_path()));
    let dir = dir
        .filter(|dir| !dir.as_os_str().is_empty())
        .ok_or_else(|| locate(0, "未指定项目符号库。"))?
        .canonicalize()
        .map_err(|_| locate(0, "项目符号库不可用。"))?;
    let lock = super::symbol_lock::SymbolLock::selected(&dir).map_err(|e| locate(0, &e))?;
    for (index, sym) in symbols.iter().enumerate() {
        let fail = |why: &str| locate(index, why);
        if !sym.scale.is_finite()
            || sym.scale <= 0.0
            || !sym.rotation_rad.is_finite()
            || !sym.insertion_mm.0.is_finite()
            || !sym.insertion_mm.1.is_finite()
        {
            return Err(fail("放置参数无效。"));
        }
        let key = symbol_key(&sym.symbol_rel_path);
        if sources.contains_key(&key) {
            continue;
        }
        let rel = sym.symbol_rel_path.trim().trim_start_matches(['\\', '/']);
        if !super::symbol_lock::valid_path(rel) {
            return Err(fail("项目符号路径无效。"));
        }
        let mut path = dir.clone();
        for part in rel.split(['\\', '/']) {
            path.push(part);
        }
        let path = path
            .canonicalize()
            .map_err(|_| fail("项目符号缺失或不可读。"))?;
        if !key.ends_with(".SYM") || !path.starts_with(&dir) {
            return Err(fail("项目符号路径无效。"));
        }
        let bytes = std::fs::read(path).map_err(|_| fail("项目符号不可读。"))?;
        lock.verify(&key, &bytes).map_err(|e| fail(&e))?;
        let pkg = PidPackage::from_bytes(&bytes).map_err(|_| fail("项目符号损坏。"))?;
        let source = SymbolSource::read(&pkg).map_err(|e| fail(&e))?;
        if let Some(site) = matching_symbol_site(seed, server.server_doc_oid, &key) {
            let sheet = existing
                .get(&site)
                .and_then(|&(holder, _)| server.find_def_sheet_by_holder(holder))
                .ok_or_else(|| fail("已有站点缺少定义。"))?;
            if !server.matches_source(sheet, &source) {
                return Err(fail("已有站点的定义与锁定符号不符。"));
            }
        }
        sources.insert(key, source);
    }
    Ok(sources)
}

fn resolve_or_add_symbol_flavor(
    seed: &mut PidPackage,
    pool: &mut SeedOidPool,
    server_doc: &mut ServerDocumentState,
    existing_fm: &BTreeMap<u32, (u32, u32)>,
    sym_rel_path: &str,
    sources: &mut BTreeMap<String, SymbolSource>,
    cache: &mut BTreeMap<String, (u32, u32, Option<Extent>)>,
    new_flavor_records: &mut Vec<u8>,
    cloned_ids: &mut Vec<u32>,
) -> Result<(u32, u32, Option<Extent>), String> {
    let norm_key = symbol_key(sym_rel_path);
    if let Some(&hit) = cache.get(&norm_key) {
        return Ok(hit);
    }

    if let Some(site_id) = matching_symbol_site(seed, server_doc.server_doc_oid, &norm_key) {
        let def_sheet = existing_fm
            .get(&site_id)
            .and_then(|&(holder_oid, _)| server_doc.find_def_sheet_by_holder(holder_oid))
            .ok_or("已有符号站点缺少定义。")?;
        let extent = server_doc.symbol_extent_by_sheet(def_sheet);
        let hit = (site_id, def_sheet, extent);
        cache.insert(norm_key, hit);
        return Ok(hit);
    }

    // 分配顶层符号 JSite（与 `0x00EC` OID 相同），并在 `Server Document` 中写入定义子图
    let jsite_ref = pool.alloc_oid(None)?;
    let source = sources
        .remove(&norm_key)
        .ok_or("项目符号尚未通过读取检查。")?;
    let added = server_doc.add_symbol_definition(source)?;
    seed.replace_stream(
        format!("/JSite{jsite_ref}/JProperties"),
        encode_jproperties_for_sym_path(sym_rel_path),
    );
    new_flavor_records.extend_from_slice(&encode_flavor_manager_record(
        jsite_ref,
        added.holder_oid,
        added.sym_info_oid,
    ));
    cloned_ids.push(jsite_ref);

    let res = (jsite_ref, added.sheet_oid, added.body_extent);
    cache.insert(norm_key, res);
    Ok(res)
}

/// `taken` 是这次在这一段里发出去的编号：发出去的编号不能还留在空闲表里。
fn update_spacemap_segment(
    existing: Option<&[u8]>,
    max_index_used: u16,
    incoming_by_index: &BTreeMap<u16, Vec<(u32, u16)>>,
    forms_by_index: &BTreeMap<u16, u16>,
    taken: &BTreeSet<u16>,
) -> Result<Vec<u8>, String> {
    let required_next = max_index_used
        .checked_add(1)
        .filter(|&n| n <= 0x2000)
        .ok_or_else(|| format!("PSMspacemap segment index overflow ({max_index_used})"))?;

    let (simple_cap, mut next_free, mut free_list, mut entry_map) =
        if let Some(sm) = existing.and_then(parse_psm_space_map) {
            let mut emap: BTreeMap<u16, (u16, Vec<(u32, u16)>)> = BTreeMap::new();
            for e in sm.entries {
                let live: Vec<(u32, u16)> = e
                    .members
                    .into_iter()
                    .take(usize::from(e.live_member_count))
                    .filter(|m| m.value != 0 && m.tag != 0)
                    .map(|m| (m.value, m.tag))
                    .collect();
                emap.insert(e.index, (e.form, live));
            }
            (
                sm.simple_slot_capacity,
                sm.next_free_index,
                sm.free_list,
                emap,
            )
        } else {
            (0u16, 1u16, Vec::new(), BTreeMap::new())
        };

    if required_next > next_free {
        next_free = required_next;
    }
    // Ensure newly used indices are not left in free_list
    free_list.retain(|&idx| {
        !incoming_by_index.contains_key(&idx) && !taken.contains(&idx) && idx < next_free
    });

    for (&target_idx, new_edges) in incoming_by_index {
        let desired_form = forms_by_index.get(&target_idx).copied().unwrap_or(2);
        let slot = entry_map
            .entry(target_idx)
            .or_insert_with(|| (desired_form, Vec::new()));
        if desired_form > slot.0 {
            slot.0 = desired_form;
        }
        for &(val, tag) in new_edges {
            if !slot.1.contains(&(val, tag)) {
                slot.1.push((val, tag));
            }
        }
    }

    let entry_count = u16::try_from(entry_map.len())
        .map_err(|_| "PSMspacemap entry count overflow".to_string())?;
    let free_len =
        u16::try_from(free_list.len()).map_err(|_| "PSMspacemap free_list overflow".to_string())?;

    let mut out = Vec::new();
    out.extend_from_slice(&SPACE_MAP_MAGIC.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&simple_cap.to_le_bytes());
    out.extend_from_slice(&next_free.to_le_bytes());
    out.extend_from_slice(&free_len.to_le_bytes());
    for f in free_list {
        out.extend_from_slice(&f.to_le_bytes());
    }

    for (idx, (form, live_members)) in entry_map {
        let form_bits = u32::from(form) | (SPACE_MAP_ENTRY_LIVE >> 16);
        let head = (form_bits << 16) | u32::from(idx);
        let live_cnt = u16::try_from(live_members.len())
            .map_err(|_| "PSMspacemap member count overflow".to_string())?;
        let cap = live_cnt.max(2);
        out.extend_from_slice(&head.to_le_bytes());
        out.extend_from_slice(&live_cnt.to_le_bytes());
        out.extend_from_slice(&cap.to_le_bytes());
        for &(val, tag) in &live_members {
            out.extend_from_slice(&val.to_le_bytes());
            out.extend_from_slice(&tag.to_le_bytes());
        }
        for _ in live_members.len()..usize::from(cap) {
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }

    Ok(out)
}

/// 把一条图形记录的父对象写成 `parent`：图形记录载荷的第 4 到 8 字节，载荷前面是 6 字节的信封。
fn owned_by(mut record: Vec<u8>, parent: u32) -> Vec<u8> {
    if let Some(slot) = record.get_mut(10..14) {
        slot.copy_from_slice(&parent.to_le_bytes());
    }
    record
}

/// 这些点在页面上占的范围。点是毫米，范围是米。
fn extent_of_mm(points: &[(f64, f64)]) -> Option<Extent> {
    let first = points.first()?;
    let mut extent = (first.0, first.1, first.0, first.1);
    for &(x, y) in points {
        extent = (
            extent.0.min(x),
            extent.1.min(y),
            extent.2.max(x),
            extent.3.max(y),
        );
    }
    Some((
        mm_to_sheet_m(extent.0),
        mm_to_sheet_m(extent.1),
        mm_to_sheet_m(extent.2),
        mm_to_sheet_m(extent.3),
    ))
}

/// 一行字在页面上大概占的地方。没有字体可量：西文一个字按 0.6 个字高、其余按一个字高，乘字宽；
/// 四周再让出半个字高，宁大勿小。
fn text_extent(tx: &AddedTextSpec, normal_height_mm: f64) -> Option<Extent> {
    let (height, width) = tx.look.as_ref().map_or((normal_height_mm, 1.0), |look| {
        let width = if look.width_permille == 0 {
            1.0
        } else {
            f64::from(look.width_permille) / 1000.0
        };
        (look.height_mm, width)
    });
    let run = tx
        .text
        .chars()
        .map(|c| if c.is_ascii() { 0.6 } else { 1.0 })
        .sum::<f64>()
        * height
        * width;
    let (left, right) = match tx.anchor {
        TextAnchor::Left => (0.0, run),
        TextAnchor::Centre => (-run * 0.5, run * 0.5),
        TextAnchor::Right => (-run, 0.0),
    };
    let pad = height * 0.5;
    let (sin, cos) = tx.rotation_rad.sin_cos();
    let corners: Vec<(f64, f64)> = [
        (left - pad, -height),
        (right + pad, -height),
        (right + pad, height),
        (left - pad, height),
    ]
    .iter()
    .map(|(x, y)| {
        (
            tx.insertion_mm.0 + x * cos - y * sin,
            tx.insertion_mm.1 + x * sin + y * cos,
        )
    })
    .collect();
    extent_of_mm(&corners)
}

/// 符号放到页面上以后占的范围：本体的四个角按摆放的矩阵、比例、插入点换到页面上。
/// 矩阵的前两个数是本体 x 轴在页面上的方向，后两个是 y 轴的。
fn placed_extent(body: Extent, matrix: [f64; 4], insertion_m: (f64, f64), scale: f64) -> Extent {
    let on_page = |x: f64, y: f64| {
        (
            insertion_m.0 + scale * (x * matrix[0] + y * matrix[2]),
            insertion_m.1 + scale * (x * matrix[1] + y * matrix[3]),
        )
    };
    let corners = [
        on_page(body.0, body.1),
        on_page(body.2, body.1),
        on_page(body.2, body.3),
        on_page(body.0, body.3),
    ];
    let mut extent = (corners[0].0, corners[0].1, corners[0].0, corners[0].1);
    for (x, y) in corners {
        extent = (
            extent.0.min(x),
            extent.1.min(y),
            extent.2.max(x),
            extent.3.max(y),
        );
    }
    extent
}

/// 一条线引用哪个样式、笔有多宽：给了样子、样式表又读得出来，就在样式表里找或添这种样子的线样式；
/// 没给样子、样式表读不出来、或者样式那一段满了，用调用方给的编号，笔宽返回空（按那个样式的笔宽算）。
fn styled(
    styles: &mut Option<TextStyles>,
    pool: &mut SeedOidPool,
    look: Option<&LineLook>,
    stated: u32,
) -> (u32, Option<EntryPen>) {
    let (Some(styles), Some(look)) = (styles.as_mut(), look) else {
        return (stated, None);
    };
    let segment = styles.segment();
    match styles.line_for(look, &mut || pool.alloc_in_segment(segment)) {
        Some(style) => {
            let width_m = look
                .pen_width_mm()
                .map(|width_mm| width_mm / 1000.0)
                .or_else(|| styles.normal_line_width_m());
            (style, width_m.map(EntryPen::Width))
        }
        None => (stated, None),
    }
}

/// Apply `increments` onto `seed`, synchronizing `/Sheet*`, `/Unclustered Dynamic Attributes`,
/// `/PSMcluster0` (`JSheetLayer` object counts), `/PSMspacemap/*`, `/JSite*/*`, `/JSitesList`,
/// and `/\x05DocumentSummaryInformation` Section 2.
pub fn apply_increments_to_seed(
    seed: &mut PidPackage,
    increments: &PidWriteIncrements,
    sym_library_dir: Option<&Path>,
) -> Result<PidWriteStats, String> {
    apply_records(seed, increments, sym_library_dir, &[])
}

/// Direct and promoted exports must contain all symbol bindings in this batch.
/// The lower-level incremental API also supports adding attributes in a later call.
pub(crate) fn apply_with_labels(
    seed: &mut PidPackage,
    increments: &PidWriteIncrements,
    sym_library_dir: Option<&Path>,
    owners: &[Option<u32>],
) -> Result<PidWriteStats, String> {
    let mut bound = BTreeSet::new();
    let mut representations = BTreeSet::new();
    let models: BTreeSet<_> = increments
        .attributes
        .iter()
        .map(|a| a.model_uid.as_str())
        .collect();
    for attr in &increments.attributes {
        let oid = attr.described_graphic_oid;
        if !bound.insert(oid)
            || !representations.insert(&attr.representation_uid)
            || attr.model_uid.trim().is_empty()
            || attr.representation_uid.trim().is_empty()
            || attr.sppid_class.trim().is_empty()
            || models.contains(attr.representation_uid.as_str())
        {
            return Err(format!("图元 {oid} 的模型或表示绑定无效或重复。"));
        }
    }
    for (index, symbol) in increments.symbols.iter().enumerate() {
        let oid = symbol
            .preferred_oid
            .ok_or_else(|| format!("第 {} 个符号缺少图元编号。", index + 1))?;
        if !bound.contains(&oid) {
            return Err(format!("符号图元 {oid} 缺少模型和属性绑定。"));
        }
    }
    apply_records(seed, increments, sym_library_dir, owners)
}

fn apply_records(
    seed: &mut PidPackage,
    increments: &PidWriteIncrements,
    sym_library_dir: Option<&Path>,
    owners: &[Option<u32>],
) -> Result<PidWriteStats, String> {
    if !owners.is_empty() && owners.len() != increments.texts.len() {
        return Err("label count does not match text count".into());
    }
    let (label_service, updated_services) = if owners.iter().any(Option::is_some) {
        super::smart_label::registration(seed)?
    } else {
        (0, None)
    };
    let symbols: BTreeSet<_> = increments
        .symbols
        .iter()
        .filter_map(|sym| sym.preferred_oid)
        .collect();
    if owners.iter().flatten().any(|oid| !symbols.contains(oid)) {
        return Err("label owner is not a symbol on this sheet".into());
    }
    check_mapped_valve_tags(increments)?;
    let mut pool = SeedOidPool::from_seed(seed);
    let seed_oids: BTreeSet<u32> = pool.used_oids().clone();
    let preferred = increments
        .lines
        .iter()
        .map(|l| l.preferred_oid)
        .chain(increments.polylines.iter().map(|p| p.preferred_oid))
        .chain(increments.texts.iter().map(|t| t.preferred_oid))
        .chain(increments.symbols.iter().map(|s| s.preferred_oid));
    if let Some(highest) = preferred.clone().flatten().max() {
        pool.advance_watermark_past(highest);
    }
    // Opening the server document reserves its own IDs but only reads the seed.
    let mut server_doc = if increments.symbols.is_empty() {
        None
    } else {
        Some(
            ServerDocumentState::open_or_create(seed, &mut pool)
                .map_err(|why| format!("图形 OID 容量预检失败（符号文档）。请先分幅。{why}"))?,
        )
    };
    let new_sites = server_doc.as_ref().map_or(0, |sd| {
        increments
            .symbols
            .iter()
            .map(|s| symbol_key(&s.symbol_rel_path))
            .collect::<BTreeSet<_>>()
            .iter()
            .filter(|key| matching_symbol_site(seed, sd.server_doc_oid, key).is_none())
            .count()
    });
    pool.check_preferred_capacity(
        preferred.chain(std::iter::repeat_n(
            None,
            new_sites + owners.iter().flatten().count(),
        )),
        increments.attributes.len(),
    )?;
    let existing_fm = seed
        .get_stream("/PSMcluster0")
        .map(|s| scan_flavor_managers(&s.data))
        .unwrap_or_default();
    let mut sources = match &server_doc {
        Some(sd) => {
            load_symbol_sources(seed, sd, &increments.symbols, sym_library_dir, &existing_fm)?
        }
        None => BTreeMap::new(),
    };
    if let Some(ref duid) = increments.doc_uid {
        let plant = increments.plant_name.as_deref().unwrap_or("P01");
        stamp_seed_drawing_identity(seed, duid, plant, increments.template_name.as_deref())?;
    }
    let sheet_path = pool.targets().sheet_stream_path.clone();
    let default_layer = pool.targets().default_layer_oid;
    let labels_layer = pool.targets().labels_layer_oid;
    // 图纸的样式表：照原图的字高、字体写的字，要在里面找或添对应的文字样式
    let mut text_styles = seed
        .get_stream("/StyleCluster")
        .and_then(|styles| TextStyles::read(&styles.data));
    let style_segment = text_styles.as_ref().map(TextStyles::segment);
    // 图纸的对象表：写进图纸流的对象要记上父对象、登记进去，SPPID 重画时按这张表找对象
    let mut sheet_table = sheet_path
        .trim_start_matches('/')
        .strip_prefix("Sheet")
        .and_then(|number| number.parse::<u32>().ok())
        .zip(seed.get_stream("/PSMcluster0"))
        .and_then(|(sheet_oid, cluster)| SheetTable::read(&cluster.data, sheet_oid));
    let owner = sheet_table.as_ref().map_or(0, SheetTable::sheet_oid);
    // 纸张要改就记在图纸记录里；记不上（没有图纸记录、或者记录里读不出纸张）就不写：调用方是按新纸张摆的图
    if let Some((width_mm, height_mm)) = increments.paper_mm {
        let stated = sheet_table
            .as_mut()
            .is_some_and(|table| table.set_paper(width_mm, height_mm));
        if !stated {
            return Err(format!(
                "the sheet's record cannot state a paper of {width_mm} x {height_mm} mm"
            ));
        }
    }
    // 各线样式的笔宽，算条目里的半笔宽用
    let line_styles = seed
        .get_stream("/StyleCluster")
        .map(|styles| DocumentStyleTable::from_stylecluster_bytes(&styles.data));
    let pen_of = |style: u32| {
        let width = line_styles
            .as_ref()
            .and_then(|table| table.resolve_line_style(style))
            .map_or(DEFAULT_PEN_M, |line| line.symbology.width_m);
        EntryPen::Width(width)
    };
    let normal_height_mm = text_styles
        .as_ref()
        .map_or(NORMAL_TEXT_HEIGHT_MM, TextStyles::normal_height_mm);

    let mut stats = PidWriteStats::default();
    let mut sheet_appended = Vec::new();
    let mut da_appended = Vec::new();
    let mut layer_deltas: BTreeMap<u32, u32> = BTreeMap::new();
    let mut incoming_edges: BTreeMap<u32, Vec<(u32, u16)>> = BTreeMap::new();
    let mut incoming_forms: BTreeMap<u32, u16> = BTreeMap::new();
    let mut sym_site_cache: BTreeMap<String, (u32, u32, Option<Extent>)> = BTreeMap::new();
    let mut new_flavor_records = Vec::new();

    for ln in &increments.lines {
        let oid = pool.alloc_oid(ln.preferred_oid)?;
        let (style_index, pen) = styled(
            &mut text_styles,
            &mut pool,
            ln.look.as_ref(),
            ln.style_index,
        );
        let rec = encode_igline2d_record(
            oid,
            default_layer,
            style_index,
            (mm_to_sheet_m(ln.start_mm.0), mm_to_sheet_m(ln.start_mm.1)),
            (mm_to_sheet_m(ln.end_mm.0), mm_to_sheet_m(ln.end_mm.1)),
        )?;
        let rec = owned_by(rec, owner);
        if let Some(table) = sheet_table.as_mut() {
            table.add(
                oid,
                extent_of_mm(&[ln.start_mm, ln.end_mm]),
                pen.unwrap_or_else(|| pen_of(ln.style_index)),
            );
        }
        sheet_appended.extend_from_slice(&rec);
        *layer_deltas.entry(default_layer).or_default() += 1;
        stats.line_oids.push(oid);
    }

    for pl in &increments.polylines {
        let oid = pool.alloc_oid(pl.preferred_oid)?;
        let verts_m: Vec<(f64, f64)> = pl
            .vertices_mm
            .iter()
            .map(|&(x, y)| (mm_to_sheet_m(x), mm_to_sheet_m(y)))
            .collect();
        let (style_index, pen) = styled(
            &mut text_styles,
            &mut pool,
            pl.look.as_ref(),
            pl.style_index,
        );
        let rec = encode_iglinestring2d_record(oid, default_layer, style_index, &verts_m)?;
        let rec = owned_by(rec, owner);
        if let Some(table) = sheet_table.as_mut() {
            table.add(
                oid,
                extent_of_mm(&pl.vertices_mm),
                pen.unwrap_or_else(|| pen_of(pl.style_index)),
            );
        }
        sheet_appended.extend_from_slice(&rec);
        *layer_deltas.entry(default_layer).or_default() += 1;
        stats.polyline_oids.push(oid);
    }

    let mut label_links = Vec::new();
    for (i, tx) in increments.texts.iter().enumerate() {
        let oid = pool.alloc_oid(tx.preferred_oid)?;
        // 样式表读得出来，文字就引用段落样式；读不出来或者样式那一段满了，用调用方给的编号
        let style_index = match (text_styles.as_mut(), style_segment) {
            (Some(styles), Some(segment)) => styles
                .paragraph_for(tx.look.as_ref(), tx.anchor, &mut || {
                    pool.alloc_in_segment(segment)
                })
                .unwrap_or(tx.style_index),
            _ => tx.style_index,
        };
        let mut parent = owner;
        let listed = if let Some(symbol) = owners.get(i).copied().flatten() {
            parent = pool.alloc_oid(None)?;
            label_links.push((parent, symbol, oid));
            parent
        } else {
            oid
        };
        // The sheet lists a label group as the top-level object. Its text
        // participates in the display order through the parent reference.
        if let Some(table) = sheet_table.as_mut() {
            table.add(listed, text_extent(tx, normal_height_mm), EntryPen::Word(0));
        }
        let mut rec = encode_igtextbox_record(
            oid,
            parent,
            labels_layer,
            style_index,
            &tx.text,
            &TextPlacement {
                insertion_m: (
                    mm_to_sheet_m(tx.insertion_mm.0),
                    mm_to_sheet_m(tx.insertion_mm.1),
                ),
                rotation_rad: tx.rotation_rad,
                anchor: tx.anchor,
            },
        )?;
        if parent != owner {
            rec[18..20].copy_from_slice(&0x10u16.to_le_bytes());
        }
        sheet_appended.extend_from_slice(&rec);
        *layer_deltas.entry(labels_layer).or_default() += 1;
        stats.text_oids.push(oid);
    }

    if let Some(ref mut sd) = server_doc {
        let sd_oid = sd.server_doc_oid;
        let rel_oid = sd.rel_0x4f_oid;
        let has_oid2 = pool.is_used(2);
        if sd.is_new {
            if has_oid2 {
                incoming_edges.entry(sd_oid).or_default().push((2, 182));
            }
            incoming_edges.entry(sd_oid).or_default().push((rel_oid, 261));
            incoming_forms.entry(sd_oid).or_insert(2);
        }

        for sym in &increments.symbols {
            let oid = pool.alloc_oid(sym.preferred_oid)?;
            let prev_cloned = stats.cloned_jsite_ids.len();
            let (site_id, def_sheet_oid, body_extent) = resolve_or_add_symbol_flavor(
                seed,
                &mut pool,
                sd,
                &existing_fm,
                &sym.symbol_rel_path,
                &mut sources,
                &mut sym_site_cache,
                &mut new_flavor_records,
                &mut stats.cloned_jsite_ids,
            )?;
            if stats.cloned_jsite_ids.len() > prev_cloned {
                if has_oid2 {
                    incoming_edges.entry(site_id).or_default().push((2, 182));
                }
                incoming_edges
                    .entry(site_id)
                    .or_default()
                    .push((rel_oid, 261));
                incoming_forms.entry(site_id).or_insert(2);
            }

            let sym_style_ref = match (
                sym.style_ref,
                line_styles.as_ref().filter(|t| !t.is_empty()),
            ) {
                (0, _) => 1,
                (id, Some(table)) if table.resolve_line_style(id).is_none() => 1,
                (id, _) => id,
            };

            let (sin_v, cos_v) = sym.rotation_rad.sin_cos();
            let flip = if sym.mirrored { -1.0 } else { 1.0 };
            // 第一行是本体 x 轴落到页面上的方向，第二行是 y 轴的，读图的一方按这个读。
            let transform = [cos_v * flip, sin_v * flip, -sin_v, cos_v];
            let insertion_m = (
                mm_to_sheet_m(sym.insertion_mm.0),
                mm_to_sheet_m(sym.insertion_mm.1),
            );
            let rec = encode_igsymbol2d_record(&SymbolRecordParams {
                oid,
                sheet_layer_oid: default_layer,
                style_ref: sym_style_ref,
                jsite_ref: site_id,
                transform,
                insertion_m,
                uniform_scale: sym.scale,
                definition_sheet_ref: def_sheet_oid,
                definition_site_ref: sd_oid,
            })?;
            let rec = owned_by(rec, owner);
            if let Some(table) = sheet_table.as_mut() {
                let scale = sym.scale;
                let extent = body_extent.map_or(
                    (
                        insertion_m.0 - SYMBOL_REACH_M,
                        insertion_m.1 - SYMBOL_REACH_M,
                        insertion_m.0 + SYMBOL_REACH_M,
                        insertion_m.1 + SYMBOL_REACH_M,
                    ),
                    |body| placed_extent(body, transform, insertion_m, scale),
                );
                table.add(oid, Some(extent), EntryPen::Word(SYMBOL_ENTRY_WORD));
            }
            sheet_appended.extend_from_slice(&rec);
            *layer_deltas.entry(default_layer).or_default() += 1;
            incoming_edges.entry(site_id).or_default().push((oid, 181));
            incoming_edges.entry(oid).or_default().push((site_id, 182));
            incoming_forms.insert(oid, 3);
            stats.symbol_oids.push(oid);
        }
    }

    let mut attr_rows = BTreeMap::new();
    for attr in &increments.attributes {
        if !pool.is_used(attr.described_graphic_oid) {
            return Err(format!(
                "AddedAttributeSpec describes unknown GraphicOID {}",
                attr.described_graphic_oid
            ));
        }
        // 属性行编在属性表自己的编号段里，不占图纸上对象的编号
        let row_oid = pool.alloc_attribute_oid()?;
        let mut fields = vec![
            ("ModelID", attr.model_uid.as_str()),
            ("DrawingID", attr.representation_uid.as_str()),
            (
                "DrawingItemType",
                if matches!(
                    attr.sppid_class.as_str(),
                    "PIDPipingConnector" | "PIDSignalConnector"
                ) {
                    "Connector"
                } else {
                    "Symbol"
                },
            ),
            (
                "ModelItemType",
                match attr.sppid_class.as_str() {
                    "PIDPipingComponent" => "PipingComp",
                    "PIDHeatTransferEquipment" => "Exchanger",
                    "PIDMechanicalEquipment" => "Mechanical",
                    "PIDProcessEquipment" => "EquipmentOther",
                    "PIDNote" => "Note",
                    "PIDBranchPoint" => "OPC",
                    "PIDProcessVessel" => "Vessel",
                    "PIDNozzle" => "Nozzle",
                    "PIDPipingConnector" => "PipeRun",
                    "PIDSignalConnector" => "SignalRun",
                    "PIDInstrument" | "PIDInlineInstrument" | "PIDControlSystemFunction" => {
                        "Instrument"
                    }
                    _ => attr.sppid_class.as_str(),
                },
            ),
            (
                "DrawingNo",
                increments.doc_uid.as_deref().unwrap_or(&attr.drawing_no),
            ),
        ];
        if let Some(ref tag) = attr.item_tag {
            if !tag.is_empty() {
                fields.push(("ItemTag", tag.as_str()));
            }
        }
        let rec = encode_freeform_attr_row_record(
            row_oid,
            attr.described_graphic_oid,
            "P&IDAttributes",
            &fields,
        )?;
        da_appended.extend_from_slice(&rec);
        incoming_edges
            .entry(attr.described_graphic_oid)
            .or_default()
            .push((row_oid, 190));
        incoming_forms.insert(attr.described_graphic_oid, 3);
        stats.attribute_row_oids.push(row_oid);
        attr_rows.insert(attr.described_graphic_oid, row_oid);
    }

    for (label, symbol, text) in label_links {
        let row = *attr_rows
            .get(&symbol)
            .ok_or("symbol label is missing its attribute row")?;
        // Each dependency member has an incoming 0xF9 reference.
        // The graphic already has form 3. A previously simple attribute row
        // becomes a form 2 entry and leaves its segment's simple count.
        for target in [symbol, row] {
            incoming_edges
                .entry(target)
                .or_default()
                .push((label, super::smart_label::REVERSE_TAG));
            incoming_forms.entry(target).or_insert(2);
        }
        let record =
            super::records::encode_label_record(label, owner, symbol, row, text, label_service);
        sheet_appended.extend_from_slice(&record);
    }
    if let Some(table) = updated_services {
        seed.replace_stream(super::smart_label::PATH, table);
    }
    if !sheet_appended.is_empty() {
        let new_sheet = append_to_chain_stream(
            seed.get_stream(&sheet_path).map(|s| s.data.as_slice()),
            &sheet_appended,
        )?;
        seed.replace_stream(sheet_path, new_sheet);
    }

    if !da_appended.is_empty() {
        let da_path = "/Unclustered Dynamic Attributes";
        let new_da = append_to_chain_stream(
            seed.get_stream(da_path).map(|s| s.data.as_slice()),
            &da_appended,
        )?;
        seed.replace_stream(da_path, new_da);
    }

    // 新对象登记进图纸的对象表。要在改图层对象数之前：这一步会改变根对象表里各记录的位置
    if let Some(cluster) = sheet_table.and_then(SheetTable::write) {
        seed.replace_stream("/PSMcluster0", cluster);
    }

    // 添了文字样式就换上新的样式表
    let mut added_styles = 0u16;
    if let Some(styles) = text_styles {
        added_styles = u16::try_from(styles.added()).unwrap_or(u16::MAX);
        if let Some(new_styles) = styles.write()? {
            seed.replace_stream("/StyleCluster", new_styles);
        }
    }

    if !layer_deltas.is_empty() {
        if let Some(raw_cluster) = seed.get_stream("/PSMcluster0").map(|s| s.data.clone()) {
            let new_cluster = update_psmcluster0_layer_counts(&raw_cluster, &layer_deltas);
            seed.replace_stream("/PSMcluster0", new_cluster);
        }
    }

    if let Some(sd) = server_doc {
        let sd_oid = sd.server_doc_oid;
        let rel_oid = sd.rel_0x4f_oid;
        let flavor_count = sd.flavor_count;
        let is_new = sd.is_new;
        stats.server_document_oid = Some(sd_oid);

        // 更新顶层 `/PSMcluster0` 中的 `0x004A`、`0x004F` 与新建 `0x00EC`
        let mut cluster_appended = Vec::new();
        let mut added_count = 0u32;
        if is_new {
            cluster_appended.extend_from_slice(&encode_ldc_site_record(sd_oid));
            cluster_appended.extend_from_slice(&encode_site_ldc_relation_record(
                rel_oid,
                sd_oid,
                flavor_count,
            ));
            added_count += 2;
        } else if let Some(cur) = seed.get_stream("/PSMcluster0").map(|s| s.data.clone()) {
            if let Some(updated_rel) = update_site_ldc_relation_count(&cur, sd_oid, flavor_count) {
                seed.replace_stream("/PSMcluster0", updated_rel);
            } else {
                cluster_appended.extend_from_slice(&encode_site_ldc_relation_record(
                    rel_oid,
                    sd_oid,
                    flavor_count,
                ));
                added_count += 1;
            }
        }
        added_count += u32::try_from(stats.cloned_jsite_ids.len()).unwrap_or(0);
        cluster_appended.extend_from_slice(&new_flavor_records);
        if !cluster_appended.is_empty() {
            let new_cluster = append_to_top_cluster(
                seed.get_stream("/PSMcluster0").map(|s| s.data.as_slice()),
                &cluster_appended,
                added_count,
            )?;
            seed.replace_stream("/PSMcluster0", new_cluster);
        }

        let new_roots = ensure_psm_roots_named(
            seed.get_stream("/PSMroots").map(|s| s.data.as_slice()),
            &[(sd_oid, SERVER_DOCUMENT_ROOT_NAME)],
        );
        seed.replace_stream("/PSMroots", new_roots);

        let mut list_sites = vec![sd_oid];
        list_sites.extend_from_slice(&stats.cloned_jsite_ids);
        let new_list = ensure_jsites_list_contains(
            seed.get_stream("/JSitesList").map(|s| s.data.as_slice()),
            &list_sites,
        );
        seed.replace_stream("/JSitesList", new_list);

        sd.write_into(seed)?;
    } else if !stats.cloned_jsite_ids.is_empty() {
        let new_list = ensure_jsites_list_contains(
            seed.get_stream("/JSitesList").map(|s| s.data.as_slice()),
            &stats.cloned_jsite_ids,
        );
        seed.replace_stream("/JSitesList", new_list);
    }

    // Synchronize `/PSMspacemap/0x...` per 8,192-OID segment
    let mut segments_touched: BTreeSet<u32> = pool.used_oids().iter().map(|&id| id >> 13).collect();
    for &target_oid in incoming_edges.keys() {
        segments_touched.insert(target_oid >> 13);
    }
    for seg in segments_touched {
        let sm_path = format!("/PSMspacemap/0x{:08x}", seg << 13);
        let max_idx = pool.max_allocated_in_segment(seg).unwrap_or(1);
        let seg_edges: BTreeMap<u16, Vec<(u32, u16)>> = incoming_edges
            .iter()
            .filter(|(&target_oid, _)| (target_oid >> 13) == seg)
            .map(|(&target_oid, edges)| ((target_oid & 0x1FFF) as u16, edges.clone()))
            .collect();
        let seg_forms: BTreeMap<u16, u16> = incoming_forms
            .iter()
            .filter(|(&target_oid, _)| (target_oid >> 13) == seg)
            .map(|(&target_oid, &form)| ((target_oid & 0x1FFF) as u16, form))
            .collect();
        if !seg_edges.is_empty() || seed.get_stream(&sm_path).is_some() || seg == 0 {
            let taken: BTreeSet<u16> = pool
                .used_oids()
                .difference(&seed_oids)
                .filter(|oid| (**oid >> 13) == seg)
                .map(|oid| (oid & 0x1FFF) as u16)
                .collect();
            let mut new_sm = update_spacemap_segment(
                seed.get_stream(&sm_path).map(|s| s.data.as_slice()),
                max_idx,
                &seg_edges,
                &seg_forms,
                &taken,
            )?;
            // 样式那一段的简单槽容量跟着新样式对象的个数加：模板里它就是样式表的记录数
            if Some(seg) == style_segment && added_styles > 0 {
                let capacity =
                    u16::from_le_bytes([new_sm[6], new_sm[7]]).saturating_add(added_styles);
                new_sm[6..8].copy_from_slice(&capacity.to_le_bytes());
            }
            seed.replace_stream(sm_path, new_sm);
        }
    }

    super::space_counts::synchronize(seed, stats.server_document_oid)?;
    // Refresh `seed.parsed` via in-memory CFB round-trip so sequential calls see live state.
    super::seed::refresh_seed(seed)?;

    Ok(stats)
}

/// Serialize `pkg` via `PidWriter::write_to_bytes`, re-parse via `PidPackage::from_bytes`,
/// and verify all 5 Q9 index & chain invariants (`L5-5`).
pub fn verify_package_index_consistency(pkg: &PidPackage) -> Result<IndexCheckReport, String> {
    let bytes = PidWriter::write_to_bytes(pkg, &WritePlan::default())
        .map_err(|e| format!("write_to_bytes: {e}"))?;
    let reparsed = PidPackage::from_bytes(&bytes).map_err(|e| format!("reparse: {e}"))?;

    let mut report = IndexCheckReport {
        chain_fault_count: reparsed.parsed.chain_faults.len(),
        ..Default::default()
    };

    let mut seen_oids: BTreeSet<u32> = BTreeSet::new();
    let mut dup_oids: BTreeSet<u32> = BTreeSet::new();
    let mut actual_layer_counts: BTreeMap<u32, u32> = BTreeMap::new();
    let mut referenced_jsites: BTreeSet<u32> = BTreeSet::new();
    // 各张表用哪几段编号：图纸流里的记录要在根对象表的段里，属性行要在属性表的段里
    let sheet_segments = sheet_oid_segments(&reparsed);
    let attribute_segments = attribute_oid_segments(&reparsed);
    let misplaced = |oid: u32, segments: &Option<Vec<u32>>| {
        oid > 0
            && segments
                .as_ref()
                .is_some_and(|segments| !segments.contains(&(oid >> 13)))
    };

    for (path, raw) in &reparsed.streams {
        let trimmed = path.trim_start_matches('/');
        if trimmed.contains('/') {
            continue;
        }
        if trimmed.starts_with("Sheet") {
            let walk = SheetChain::walk(&raw.data);
            if !walk.is_sound() {
                report.chain_fault_count += 1;
            }
            for &at in &walk.starts {
                if let Some(hdr) = parse_live_psm_header(&raw.data, at) {
                    if let Some(b) = raw.data.get(hdr.body_start..hdr.body_start + 12) {
                        let oid = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                        let layer_ref = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
                        if oid > 0 && !seen_oids.insert(oid) {
                            dup_oids.insert(oid);
                        }
                        report.misplaced_oids += usize::from(misplaced(oid, &sheet_segments));
                        if GRAPHIC_LAYER_WRITING_TYPES.contains(&hdr.type_code) && layer_ref > 0 {
                            *actual_layer_counts.entry(layer_ref).or_default() += 1;
                        }
                    }
                }
            }
            report.decoded_lines += decode_iglines(&raw.data).len();
            report.decoded_polylines += decode_iglinestrings(&raw.data).len();
            report.decoded_texts += decode_igtextboxes(&raw.data).len();
            let syms = decode_igsymbols(&raw.data);
            for s in &syms {
                if s.jsite_ref > 0 {
                    referenced_jsites.insert(s.jsite_ref);
                }
                if s.definition_site_ref > 0 {
                    referenced_jsites.insert(s.definition_site_ref);
                }
            }
            report.decoded_symbols += syms.len();
        } else if trimmed == "Unclustered Dynamic Attributes" {
            let walk = SheetChain::walk(&raw.data);
            if !walk.is_sound() {
                report.chain_fault_count += 1;
            }
            for at in sheet_record_starts(&raw.data) {
                if let Some(hdr) = parse_live_psm_header(&raw.data, at) {
                    if let Some(payload) = raw
                        .data
                        .get(hdr.body_start..hdr.body_start + hdr.bytes_to_follow as usize)
                    {
                        if payload.len() >= 4 {
                            let oid = u32::from_le_bytes([
                                payload[0], payload[1], payload[2], payload[3],
                            ]);
                            if oid > 0 && !seen_oids.insert(oid) {
                                dup_oids.insert(oid);
                            }
                            report.misplaced_oids +=
                                usize::from(misplaced(oid, &attribute_segments));
                        }
                        if hdr.type_code == 0x0089 && decode_attribute_row(payload).is_some() {
                            report.decoded_attr_rows += 1;
                        }
                    }
                }
            }
        } else if trimmed == "PSMcluster0" {
            for rec in decode_psm_cluster0_body_records(&raw.data) {
                if rec.raw_payload.len() >= 4 {
                    let oid = u32::from_le_bytes([
                        rec.raw_payload[0],
                        rec.raw_payload[1],
                        rec.raw_payload[2],
                        rec.raw_payload[3],
                    ]);
                    if oid > 0 && !seen_oids.insert(oid) {
                        dup_oids.insert(oid);
                    }
                }
            }
        }
    }

    report.duplicate_oids = dup_oids.into_iter().collect();

    // 图纸流里的记录都要在图纸的对象表里有位置：自己列在表里，或者挂在表里列着的对象下面
    if let Some(cluster) = reparsed.get_stream("/PSMcluster0") {
        for (path, raw) in &reparsed.streams {
            let trimmed = path.trim_start_matches('/');
            let Some(sheet_oid) = trimmed
                .strip_prefix("Sheet")
                .and_then(|number| number.parse::<u32>().ok())
            else {
                continue;
            };
            let live = SheetChain::walk(&raw.data).live_records;
            match sheet_display_order_or_why(&cluster.data, &raw.data, sheet_oid) {
                Ok(order) => {
                    report.unlisted_sheet_records += live.saturating_sub(order.ranks.len());
                }
                // 根对象表里没有这张图纸的表，无从对照
                Err(NoDisplayOrder::NoTable | NoDisplayOrder::NoCluster) => {}
                Err(_) => report.unlisted_sheet_records += live,
            }
        }
    }

    super::smart_label::verify(&reparsed, &mut report.dangling_spacemap_refs);
    super::space_counts::verify(&reparsed, &mut report.dangling_spacemap_refs)?;
    // Check top-level `/PSMspacemap/0x...` segment invariants
    let mut seg_bounds: BTreeMap<u32, (u16, BTreeSet<u16>)> = BTreeMap::new();
    for (sm_path, sm) in &reparsed.parsed.psm_space_maps {
        if let Some(rest) = sm_path.strip_prefix("/PSMspacemap/0x") {
            if let Ok(raw_seg) = u32::from_str_radix(rest, 16) {
                let seg = raw_seg >> 13;
                let free_set: BTreeSet<u16> = sm.free_list.iter().copied().collect();
                seg_bounds.insert(seg, (sm.next_free_index, free_set));
            }
        }
    }
    for (sm_path, sm) in &reparsed.parsed.psm_space_maps {
        let Some(rest) = sm_path.strip_prefix("/PSMspacemap/0x") else {
            continue;
        };
        let Ok(raw_seg) = u32::from_str_radix(rest, 16) else {
            continue;
        };
        let seg = raw_seg >> 13;
        if sm.trailing_bytes != 0 {
            report.dangling_spacemap_refs.push(format!(
                "{sm_path}: trailing_bytes={} (expected 0)",
                sm.trailing_bytes
            ));
        }
        let free_set: BTreeSet<u16> = sm.free_list.iter().copied().collect();
        for entry in &sm.entries {
            if entry.index >= sm.next_free_index || free_set.contains(&entry.index) {
                report.dangling_spacemap_refs.push(format!(
                    "{sm_path}: entry index {} invalid (next_free={})",
                    entry.index, sm.next_free_index
                ));
            }
            for m in entry
                .members
                .iter()
                .take(usize::from(entry.live_member_count))
            {
                if m.value == 0 && m.tag == 0 {
                    continue;
                }
                let ref_seg = m.value >> 13;
                let ref_idx = (m.value & 0x1FFF) as u16;
                match seg_bounds.get(&ref_seg) {
                    Some((nf, fset)) if ref_idx < *nf && !fset.contains(&ref_idx) => {}
                    _ => {
                        report.dangling_spacemap_refs.push(format!(
                            "{sm_path}: entry {} (seg {seg}) has dangling referrer oid={} (tag={})",
                            entry.index, m.value, m.tag
                        ));
                    }
                }
            }
        }
    }

    // Check root JSheetLayer object counts (`+12`)
    if let Some(root_layers) = reparsed.parsed.sheet_layers.get("/") {
        for layer in root_layers {
            let actual = actual_layer_counts.get(&layer.oid).copied().unwrap_or(0);
            if layer.object_count != actual {
                report.layer_count_mismatches.push(format!(
                    "layer '{}' (oid={}): stated={} vs actual={}",
                    layer.name, layer.oid, layer.object_count, actual
                ));
            }
        }
    }

    // Check JSite existence for all placed symbols
    let present_jsites: BTreeSet<u32> = reparsed
        .parsed
        .jsites
        .iter()
        .filter_map(|js| js.name.strip_prefix("JSite")?.parse::<u32>().ok())
        .collect();
    for jid in referenced_jsites {
        if !present_jsites.contains(&jid) {
            report.missing_jsites.push(jid);
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::pid_write::{load_seed_from_bytes, load_seed_from_refdata_zip};
    use pid_parse::{build_normalized_geometry, PidDocument, RawStream};

    fn minimal_seed() -> PidPackage {
        let mut streams = BTreeMap::new();
        let put = |s: &mut BTreeMap<String, RawStream>, path: &str, data: Vec<u8>| {
            s.insert(
                path.to_string(),
                RawStream {
                    path: path.to_string(),
                    data,
                    modified: false,
                },
            );
        };
        let mut empty_chain = 0x6C90_F544u32.to_le_bytes().to_vec();
        empty_chain.extend_from_slice(&0u32.to_le_bytes());
        put(&mut streams, "/Sheet6", empty_chain.clone());
        put(
            &mut streams,
            "/Unclustered Dynamic Attributes",
            empty_chain.clone(),
        );
        put(&mut streams, "/StyleCluster", empty_chain);

        let mut tseg = 0x6765_7374u32.to_le_bytes().to_vec();
        tseg.extend_from_slice(&0u16.to_le_bytes());
        tseg.extend_from_slice(&4u16.to_le_bytes());
        tseg.extend_from_slice(&20u16.to_le_bytes());
        tseg.extend_from_slice(&0u16.to_le_bytes());
        put(&mut streams, "/PSMspacemap/0x00000000", tseg);

        let raw = PidPackage::new(None, streams, PidDocument::default());
        let bytes = PidWriter::write_to_bytes(&raw, &WritePlan::default()).unwrap();
        PidPackage::from_bytes(&bytes).unwrap()
    }

    fn test_symbols() -> super::super::fixtures::SymbolFixtures {
        super::super::fixtures::SymbolFixtures::new(&[
            r"Piping\Valve.sym",
            r"Piping\Valves\Ball Valve.sym",
            r"Piping\Valves\2 Way Common\Ball Valve Type 2.sym",
            r"Equipment\Vessels\Vertical Drum.sym",
        ])
    }

    #[test]
    fn label_records_have_both_reverse_edges_and_count_unowned_unmapped_rows() {
        let _library = test_symbols();
        let mut pkg = minimal_seed();
        pkg.replace_stream(
            "/PSMclustertable",
            super::super::oid::template_cluster_table(),
        );
        let segment = |slots: u16, next: u16| {
            let mut bytes = SPACE_MAP_MAGIC.to_le_bytes().to_vec();
            for word in [0u16, slots, next, 0] {
                bytes.extend_from_slice(&word.to_le_bytes());
            }
            bytes
        };
        let mut attrs = pkg
            .get_stream("/Unclustered Dynamic Attributes")
            .unwrap()
            .data
            .clone();
        attrs[4..8].copy_from_slice(&1u32.to_le_bytes());
        attrs.extend_from_slice(&encode_freeform_attr_row_record(0x600c, 4, "Test", &[]).unwrap());
        pkg.replace_stream("/Unclustered Dynamic Attributes", attrs);
        pkg.replace_stream("/PSMspacemap/0x00006000", segment(1, 13));
        let mut metadata = 0x6c90_f544u32.to_le_bytes().to_vec();
        metadata.extend_from_slice(&1u32.to_le_bytes());
        metadata.extend_from_slice(&0x6du16.to_le_bytes());
        metadata.extend_from_slice(&8u32.to_le_bytes());
        metadata.extend_from_slice(&0x4000u32.to_le_bytes());
        metadata.extend_from_slice(&0u32.to_le_bytes());
        pkg.replace_stream("/Dynamic Attributes Metadata", metadata);
        pkg.replace_stream("/PSMspacemap/0x00004000", segment(1, 1));
        super::super::seed::refresh_seed(&mut pkg).unwrap();
        let inc = PidWriteIncrements {
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(187),
                symbol_rel_path: r"Piping\Valves\Ball Valve.sym".into(),
                insertion_mm: (201.0, 144.0),
                rotation_rad: 0.0,
                mirrored: false,
                scale: 1.0,
                style_ref: 1,
            }],
            texts: vec![AddedTextSpec {
                preferred_oid: None,
                text: "BV123".into(),
                insertion_mm: (202.0, 145.0),
                rotation_rad: 0.0,
                anchor: TextAnchor::Left,
                style_index: 1,
                look: None,
            }],
            attributes: vec![AddedAttributeSpec {
                described_graphic_oid: 187,
                model_uid: "AABBCCDDEEFF00112233445566778899".into(),
                representation_uid: "99887766554433221100FFEEDDCCBBAA".into(),
                sppid_class: "PIDPipingComponent".into(),
                drawing_no: "ONE".into(),
                item_tag: Some("BV123".into()),
            }],
            ..Default::default()
        };
        let mut plain = pkg.clone();
        let mut preloaded = pkg.clone();
        let mut malformed = pkg.clone();
        let stats = apply_with_labels(&mut pkg, &inc, None, &[Some(187)]).unwrap();
        let sheet = &pkg.get_stream("/Sheet6").unwrap().data;
        let label = sheet_record_starts(sheet)
            .into_iter()
            .filter_map(|p| parse_live_psm_header(sheet, p))
            .find(|h| h.type_code == 0xfa)
            .unwrap()
            .body_start;
        let group = u32::from_le_bytes(sheet[label..label + 4].try_into().unwrap());
        let slot_count = |doc: &PidPackage, path: &str| {
            parse_psm_space_map(&doc.get_stream(path).unwrap().data)
                .unwrap()
                .simple_slot_capacity
        };
        let row = stats.attribute_row_oids[0];
        assert_eq!(row >> 13, 3);
        for (target, form) in [(187u32, 3), (row, 2)] {
            let path = format!("/PSMspacemap/0x{:08x}", target & !0x1fff);
            let map = parse_psm_space_map(&pkg.get_stream(&path).unwrap().data).unwrap();
            let entry = map
                .entries
                .iter()
                .find(|e| u32::from(e.index) == target & 0x1fff)
                .unwrap();
            assert_eq!(entry.form, form);
            assert_eq!(
                entry
                    .members
                    .iter()
                    .take(usize::from(entry.live_member_count))
                    .filter(|m| m.tag == 249 && m.value == group)
                    .count(),
                1,
                "{path} {target}"
            );
        }
        let server = stats.server_document_oid.unwrap();
        assert_eq!(
            slot_count(&pkg, &format!("/JSite{server}/PSMspacemap/0x00000000")),
            8
        );
        assert_eq!(slot_count(&pkg, "/PSMspacemap/0x00004000"), 1);
        assert_eq!(slot_count(&pkg, "/PSMspacemap/0x00006000"), 1);
        let app = "/AppObject";
        let table = pkg
            .get_stream(app)
            .expect("SmartLabel registration")
            .data
            .clone();
        assert_eq!(&table[..4], &1u32.to_le_bytes());
        assert_eq!(
            &table[4..20],
            &[
                0xdf, 0x42, 0x9f, 0xd6, 0x17, 0x77, 0xd1, 0x11, 0x97, 0x90, 8, 0, 0x36, 0x55, 0xf3,
                2
            ]
        );
        assert_eq!(&sheet[label + 40..label + 44], &[0; 4]);
        let problems = |doc: &PidPackage| {
            verify_package_index_consistency(doc)
                .unwrap()
                .dangling_spacemap_refs
        };
        assert!(problems(&pkg).is_empty(), "{:?}", problems(&pkg));
        let mut broken = pkg.clone();
        broken.replace_stream(app, vec![0; 4]);
        assert!(problems(&broken).iter().any(|s| s.contains("AppObject")));
        assert_eq!(
            super::super::smart_label::registration(&pkg).unwrap(),
            (0, None)
        );
        let mut wrong_class = table.clone();
        wrong_class[4] ^= 1;
        broken.replace_stream(app, wrong_class.clone());
        assert!(problems(&broken).iter().any(|s| s.contains("AppObject")));
        let mut bad_sheet = sheet.clone();
        bad_sheet[label + 40..label + 44].copy_from_slice(&1u32.to_le_bytes());
        broken = pkg.clone();
        broken.replace_stream("/Sheet6", bad_sheet);
        assert!(problems(&broken).iter().any(|s| s.contains("AppObject")));
        for key in ["/PSMspacemap/0x00006000", "/PSMspacemap/0x00000000"] {
            let mut raw = pkg.get_stream(key).unwrap().data.clone();
            let mut edge = group.to_le_bytes().to_vec();
            edge.extend_from_slice(&249u16.to_le_bytes());
            let at = raw.windows(edge.len()).position(|w| w == edge).unwrap();
            raw[at + 4..at + 6].copy_from_slice(&190u16.to_le_bytes());
            broken = pkg.clone();
            broken.replace_stream(key, raw);
            assert!(
                problems(&broken).iter().any(|s| s.contains("0xF9")),
                "{key}"
            );
        }
        preloaded.replace_stream(app, wrong_class.clone());
        apply_with_labels(&mut preloaded, &inc, None, &[Some(187)]).unwrap();
        let extended = &preloaded.get_stream(app).unwrap().data;
        assert_eq!(&extended[..4], &2u32.to_le_bytes());
        assert_eq!(&extended[4..wrong_class.len()], &wrong_class[4..]);
        assert_eq!(&extended[wrong_class.len()..], &table[4..]);
        assert_eq!(
            &preloaded.get_stream("/Sheet6").unwrap().data[label + 40..label + 44],
            &1u32.to_le_bytes()
        );
        assert_eq!(
            super::super::smart_label::registration(&preloaded).unwrap(),
            (1, None)
        );
        assert!(problems(&preloaded).is_empty());
        malformed.replace_stream(app, vec![1, 0, 0, 0]);
        let before = malformed.streams.clone();
        assert!(apply_with_labels(&mut malformed, &inc, None, &[Some(187)]).is_err());
        assert!(
            before.len() == malformed.streams.len()
                && before
                    .iter()
                    .all(|(path, v)| malformed.get_stream(path).is_some_and(|s| s.data == v.data))
        );
        let mut no_label = inc.clone();
        no_label.texts.clear();
        let original_app = plain.get_stream(app).map(|s| s.data.clone());
        apply_increments_to_seed(&mut plain, &no_label, None).unwrap();
        assert_eq!(plain.get_stream(app).map(|s| s.data.clone()), original_app);
        assert_eq!(slot_count(&plain, "/PSMspacemap/0x00006000"), 2);
        let mut corrupt = pkg.clone();
        let key = "/PSMspacemap/0x00006000";
        let mut bytes = corrupt.get_stream(key).unwrap().data.clone();
        bytes[6..8].copy_from_slice(&9u16.to_le_bytes());
        corrupt.replace_stream(key, bytes);
        assert!(!verify_package_index_consistency(&corrupt)
            .unwrap()
            .is_consistent());
    }

    #[test]
    fn capacity_failure_preserves_identity_and_symbol_sites_for_retry() {
        let _library = test_symbols();
        let mut pkg = minimal_seed();
        pkg.replace_stream(
            "/PSMclustertable",
            super::super::oid::template_cluster_table(),
        );
        let symbol = AddedSymbolSpec {
            preferred_oid: Some(8187),
            symbol_rel_path: r"Piping\Valve.sym".into(),
            insertion_mm: (10.0, 20.0),
            rotation_rad: 0.0,
            mirrored: false,
            scale: 1.0,
            style_ref: 1,
        };
        let mut second = symbol.clone();
        second.preferred_oid = Some(8188);
        second.symbol_rel_path = r"Piping\Other.sym".into();
        let mut inc = PidWriteIncrements {
            doc_uid: Some("11223344556677889900AABBCCDDEEFF".into()),
            symbols: vec![symbol, second],
            ..Default::default()
        };
        // Three IDs remain: two for Server Document and one for a new site.
        let before = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let err = apply_increments_to_seed(&mut pkg, &inc, None).unwrap_err();
        assert!(err.contains("图形编号容量不足"), "{err}");
        assert_eq!(
            PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap(),
            before
        );
        inc.symbols[1].symbol_rel_path = "/PIPING/valve.sym".into();
        let stats = apply_increments_to_seed(&mut pkg, &inc, None).unwrap();
        assert_eq!(stats.cloned_jsite_ids, [8191]);
        assert_eq!(stats.symbol_oids, [8187, 8188]);
        let after = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reparsed = load_seed_from_bytes(&after).unwrap();
        assert!(verify_package_index_consistency(&reparsed)
            .unwrap()
            .is_consistent());
    }

    #[test]
    fn repeated_writes_preserve_seed_times_and_leave_new_storage_times_unset() {
        let mut seed = minimal_seed();
        let known = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_234_567_890);
        seed.storage_timestamps.insert(
            "/PSMspacemap".into(),
            pid_parse::StorageTimestamps {
                created: Some(known),
                modified: None,
            },
        );
        let write = || {
            let mut pkg = seed.clone();
            pkg.replace_stream("/New/Nested/Contents", vec![1, 2, 3]);
            apply_increments_to_seed(&mut pkg, &PidWriteIncrements::default(), None).unwrap();
            PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap()
        };
        let first = write();
        let read = load_seed_from_bytes(&first).unwrap();
        assert_eq!(read.storage_timestamps["/PSMspacemap"].created, Some(known));
        assert_eq!(read.storage_timestamps["/PSMspacemap"].modified, None);
        assert!(!read.storage_timestamps.contains_key("/New"));
        assert!(!read.storage_timestamps.contains_key("/New/Nested"));
        assert_eq!(first, write());
    }

    #[test]
    fn encodes_all_five_record_families_roundtrips_and_passes_index_self_check() {
        let _library = test_symbols();
        let mut pkg = minimal_seed();
        let inc = PidWriteIncrements {
            doc_uid: Some("11223344556677889900AABBCCDDEEFF".to_string()),
            plant_name: Some("P01".to_string()),
            template_name: Some("A1-W-New.igr".to_string()),
            lines: vec![AddedLineSpec {
                preferred_oid: Some(150),
                start_mm: (100.0, 200.0),
                end_mm: (300.0, 200.0),
                style_index: 1,
                look: None,
            }],
            polylines: vec![AddedPolylineSpec {
                preferred_oid: Some(151),
                vertices_mm: vec![(300.0, 200.0), (450.0, 200.0), (450.0, 320.0)],
                style_index: 1,
                look: None,
            }],
            texts: vec![AddedTextSpec {
                preferred_oid: Some(152),
                text: "BV0201501B".to_string(),
                insertion_mm: (295.0, 205.0),
                rotation_rad: 0.0,
                anchor: TextAnchor::Centre,
                style_index: 1,
                look: None,
            }],
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(153),
                symbol_rel_path: r"Piping\Valves\2 Way Common\Ball Valve Type 2.sym".to_string(),
                insertion_mm: (300.0, 200.0),
                rotation_rad: 0.0,
                mirrored: false,
                scale: 1.0,
                style_ref: 1,
            }],
            attributes: vec![AddedAttributeSpec {
                described_graphic_oid: 153,
                model_uid: "AABBCCDDEEFF00112233445566778899".to_string(),
                representation_uid: "99887766554433221100FFEEDDCCBBAA".to_string(),
                sppid_class: "PIDPipingComponent".to_string(),
                drawing_no: "SYNTH-01".to_string(),
                item_tag: Some("BV0201501B".to_string()),
            }],
            paper_mm: None,
        };

        let stats = apply_increments_to_seed(&mut pkg, &inc, None).expect("apply increments");
        assert_eq!(stats.line_oids, vec![150]);
        assert_eq!(stats.polyline_oids, vec![151]);
        assert_eq!(stats.text_oids, vec![152]);
        assert_eq!(stats.symbol_oids, vec![153]);
        assert_eq!(stats.attribute_row_oids.len(), 1);
        assert_eq!(stats.cloned_jsite_ids.len(), 1);

        let chk = verify_package_index_consistency(&pkg).expect("index check");
        assert!(chk.is_consistent(), "index check failed: {chk:?}");
        assert_eq!(chk.decoded_lines, 1);
        assert_eq!(chk.decoded_polylines, 1);
        assert_eq!(chk.decoded_texts, 1);
        assert_eq!(chk.decoded_symbols, 1);
        assert_eq!(chk.decoded_attr_rows, 1);

        let out_bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reparsed = load_seed_from_bytes(&out_bytes).unwrap();
        let da_bytes = &reparsed
            .get_stream("/Unclustered Dynamic Attributes")
            .unwrap()
            .data;
        let starts = sheet_record_starts(da_bytes);
        assert_eq!(starts.len(), 1);
        let hdr = parse_live_psm_header(da_bytes, starts[0]).unwrap();
        let payload = &da_bytes[hdr.body_start..hdr.body_start + hdr.bytes_to_follow as usize];
        let row = decode_attribute_row(payload).expect("decode 0x0089 row");
        assert_eq!(row.described, 153);
        assert_eq!(
            row.text("ModelID"),
            Some("AABBCCDDEEFF00112233445566778899")
        );
        assert_eq!(row.text("ItemTag"), Some("BV0201501B"));
        assert_eq!(row.text("DrawingItemType"), Some("Symbol"));
        assert_eq!(row.text("ModelItemType"), Some("PipingComp"));
        assert_eq!(row.text("DrawingNo"), inc.doc_uid.as_deref());
        let raw = std::io::Cursor::new(&out_bytes);
        let published =
            pid_parse::publish::pid_load::load_publish_from_reader(raw, "SYNTH-01").unwrap();
        assert!(published
            .items
            .iter()
            .any(|i| i.class == Some("PIDPipingComponent")
                && i.uid == "AABBCCDDEEFF00112233445566778899"));
        assert!(published
            .representations
            .iter()
            .any(|r| r.graphic_oid == 153 && r.uid == "99887766554433221100FFEEDDCCBBAA"));
    }

    #[test]
    fn detects_dangling_spacemap_reference_when_corrupted() {
        let mut pkg = minimal_seed();
        let inc = PidWriteIncrements {
            lines: vec![AddedLineSpec {
                preferred_oid: Some(120),
                start_mm: (10.0, 10.0),
                end_mm: (80.0, 10.0),
                style_index: 1,
                look: None,
            }],
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &inc, None).unwrap();

        let mut sm = pkg
            .get_stream("/PSMspacemap/0x00000000")
            .unwrap()
            .data
            .clone();
        let old_cnt = u16::from_le_bytes([sm[4], sm[5]]);
        sm[4..6].copy_from_slice(&(old_cnt + 1).to_le_bytes());
        let head: u32 = 0x0002_0000 | 120;
        sm.extend_from_slice(&head.to_le_bytes());
        sm.extend_from_slice(&1u16.to_le_bytes());
        sm.extend_from_slice(&1u16.to_le_bytes());
        sm.extend_from_slice(&7999u32.to_le_bytes());
        sm.extend_from_slice(&190u16.to_le_bytes());
        pkg.replace_stream("/PSMspacemap/0x00000000", sm);

        let chk = verify_package_index_consistency(&pkg).expect("run check");
        assert!(!chk.is_consistent());
        assert!(!chk.dangling_spacemap_refs.is_empty());
    }

    /// 转了四分之一圈的符号，读图的一方读回来也朝同一边转；镜像的读成 y 比例为负。
    /// 矩阵第一行是本体 x 轴落到页面上的方向，第二行是 y 轴的。
    #[test]
    fn a_symbol_is_written_turned_and_flipped_the_way_a_reader_takes_it() {
        let _library = test_symbols();
        use pid_parse::PidGraphicKind;
        use std::f64::consts::FRAC_PI_2;

        let mut pkg = minimal_seed();
        let turned = |oid: u32, mirrored: bool| AddedSymbolSpec {
            preferred_oid: Some(oid),
            symbol_rel_path: r"Piping\Valves\2 Way Common\Ball Valve Type 2.sym".to_string(),
            insertion_mm: (300.0, 200.0),
            rotation_rad: FRAC_PI_2,
            mirrored,
            scale: 1.5,
            style_ref: 1,
        };
        let inc = PidWriteIncrements {
            symbols: vec![turned(130, false), turned(131, true)],
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &inc, None).unwrap();

        let sheet = &pkg.get_stream("/Sheet6").unwrap().data;
        let placed = decode_igsymbols(sheet);
        let written = |oid: u32| placed.iter().find(|p| p.oid == oid).unwrap();
        let near = |got: [f64; 4], want: [f64; 4]| {
            got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-12)
        };
        // 逆时针转四分之一圈：本体的 +x 落在页面的 +y 上，+y 落在页面的 -x 上。
        assert!(
            near(written(130).transform, [0.0, 1.0, -1.0, 0.0]),
            "{:?}",
            written(130).transform
        );
        // 先左右翻转再转：+x 落在页面的 -y 上，+y 还是落在 -x 上。
        assert!(
            near(written(131).transform, [0.0, -1.0, -1.0, 0.0]),
            "{:?}",
            written(131).transform
        );
        assert!((written(131).uniform_scale - 1.5).abs() < 1e-12);

        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reread = load_seed_from_bytes(&bytes).unwrap();
        let geometry = build_normalized_geometry(&reread.parsed);
        let read = |oid: u32| -> (f64, [f64; 2]) {
            geometry
                .entities
                .iter()
                .find_map(|entity| match &entity.kind {
                    PidGraphicKind::SymbolInstance {
                        rotation, scale, ..
                    } if entity.graphic_oid == Some(oid) => Some((*rotation, *scale)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("symbol {oid} is not read back"))
        };
        let (turn, scale) = read(130);
        assert!((turn - FRAC_PI_2).abs() < 1e-9, "{turn}");
        assert!(
            (scale[0] - 1.5).abs() < 1e-9 && (scale[1] - 1.5).abs() < 1e-9,
            "{scale:?}"
        );
        let (turn, scale) = read(131);
        assert!((turn + FRAC_PI_2).abs() < 1e-9, "{turn}");
        assert!(
            (scale[0] - 1.5).abs() < 1e-9 && (scale[1] + 1.5).abs() < 1e-9,
            "{scale:?}"
        );
    }

    /// 文字的插入点可以在这行字的左端、正中或右端：读图的一方读回来是同一头、同一个方向。
    #[test]
    fn a_label_is_written_from_the_end_it_is_anchored_at() {
        use pid_parse::PidGraphicKind;
        use std::f64::consts::FRAC_PI_2;

        let mut pkg = minimal_seed();
        let label = |oid: u32, anchor: TextAnchor, turn: f64| AddedTextSpec {
            preferred_oid: Some(oid),
            text: format!("L-{oid}"),
            insertion_mm: (100.0, 50.0),
            rotation_rad: turn,
            anchor,
            style_index: 1,
            look: None,
        };
        let inc = PidWriteIncrements {
            texts: vec![
                label(140, TextAnchor::Left, FRAC_PI_2),
                label(141, TextAnchor::Centre, 0.0),
                label(142, TextAnchor::Right, 0.0),
            ],
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &inc, None).unwrap();

        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reread = load_seed_from_bytes(&bytes).unwrap();
        let geometry = build_normalized_geometry(&reread.parsed);
        let read = |oid: u32| -> (u8, f64, (f64, f64)) {
            geometry
                .entities
                .iter()
                .find_map(|entity| match &entity.kind {
                    PidGraphicKind::Text {
                        anchor_code,
                        rotation,
                        insertion,
                        ..
                    } if entity.graphic_oid == Some(oid) => {
                        Some((*anchor_code, *rotation, (insertion.x, insertion.y)))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("label {oid} is not read back"))
        };
        // 锚点字节的高半字节除以 3 的余数：0 左、1 中、2 右
        let (code, turn, at) = read(140);
        assert_eq!((code >> 4) % 3, 0, "{code:#04x}");
        assert!((turn - FRAC_PI_2).abs() < 1e-9, "{turn}");
        assert!(
            (at.0 - 0.1).abs() < 1e-9 && (at.1 - 0.05).abs() < 1e-9,
            "{at:?}"
        );
        assert_eq!((read(141).0 >> 4) % 3, 1);
        assert_eq!((read(142).0 >> 4) % 3, 2);
    }

    /// 模板那样带样式表的种子：样式对象在第 1 段（0x2000 起），用到 0x2005。
    fn seed_with_styles() -> PidPackage {
        let mut pkg = minimal_seed();
        pkg.replace_stream("/StyleCluster", super::super::styles::sample_stylecluster());
        let mut tseg = 0x6765_7374u32.to_le_bytes().to_vec();
        // 没有带引用的条目，简单槽容量 10，下一个空闲序号 6，空闲表是空的
        for word in [0u16, 10, 6, 0] {
            tseg.extend_from_slice(&word.to_le_bytes());
        }
        pkg.replace_stream("/PSMspacemap/0x00002000", tseg);
        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        PidPackage::from_bytes(&bytes).unwrap()
    }

    /// 照原图的字高、字体写的字引用新添的段落样式，读图的一方按它读出字高、字体、字宽；
    /// 新样式对象在样式表那一段里接着编号。
    #[test]
    fn lettering_with_a_look_names_a_paragraph_style_added_to_the_style_table() {
        use pid_parse::style_link::{text_styles_for_document, TextAlignment};

        let mut pkg = seed_with_styles();
        let label = |oid: u32, anchor: TextAnchor, look: Option<TextLook>| AddedTextSpec {
            preferred_oid: Some(oid),
            text: format!("L-{oid}"),
            insertion_mm: (100.0, 50.0),
            rotation_rad: 0.0,
            anchor,
            style_index: 4,
            look,
        };
        let small = TextLook {
            font: "SimSun".to_string(),
            height_mm: 2.0,
            width_permille: 700,
        };
        let inc = PidWriteIncrements {
            texts: vec![
                label(140, TextAnchor::Left, Some(small.clone())),
                label(141, TextAnchor::Left, Some(small)),
                label(142, TextAnchor::Centre, None),
            ],
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &inc, None).unwrap();
        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "{chk:?}");
        assert_eq!(chk.decoded_texts, 3);

        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reread = load_seed_from_bytes(&bytes).unwrap();
        let lettering = text_styles_for_document(&reread.parsed);
        let read = |oid: u32| {
            lettering
                .iter()
                .find(|((_, graphic), _)| *graphic == oid)
                .and_then(|(_, style)| style.effective())
                .unwrap_or_else(|| panic!("label {oid} has no lettering"))
        };
        let first = read(140);
        assert!((first.height_mm() - 2.0).abs() < 1e-9, "{first:?}");
        assert_eq!(first.font_name.as_deref(), Some("SimSun"));
        assert_eq!(first.width_permille, Some(700));
        assert_eq!(first.alignment, Some(TextAlignment::Left));
        assert_eq!(read(141).style_id, first.style_id);
        // 没给样子的字用 Normal 的字符样式，居中的另有一个段落样式
        let plain = read(142);
        assert!((plain.height_mm() - 3.175).abs() < 1e-9, "{plain:?}");
        assert_eq!(plain.alignment, Some(TextAlignment::Center));

        // 添了三个样式对象（一个字符样式、两个段落样式），编号接在 0x2005 后面
        let map = parse_psm_space_map(&reread.get_stream("/PSMspacemap/0x00002000").unwrap().data)
            .unwrap();
        assert_eq!(map.next_free_index, 9);
        assert_eq!(map.simple_slot_capacity, 13);
    }

    /// 带样子的线引用新添的覆盖样式，读图的一方按它读出线宽和虚线；没给样子的线还是 Normal。
    /// 新样式对象在样式表那一段里接着编号。
    #[test]
    fn a_line_with_a_look_names_an_override_added_to_the_style_table() {
        use pid_parse::style_link::line_styles_for_document;

        let mut pkg = seed_with_styles();
        let thick = LineLook {
            width_mm: Some(0.7),
            ..LineLook::default()
        };
        let dashed = LineLook {
            width_mm: Some(0.25),
            dash_mm: vec![4.5, 2.25],
            colour: None,
        };
        let line = |oid: u32, look: Option<LineLook>| AddedLineSpec {
            preferred_oid: Some(oid),
            start_mm: (10.0, 10.0),
            end_mm: (60.0, 10.0),
            style_index: 1,
            look,
        };
        let inc = PidWriteIncrements {
            lines: vec![
                line(150, Some(thick.clone())),
                line(151, Some(thick)),
                line(152, None),
            ],
            polylines: vec![AddedPolylineSpec {
                preferred_oid: Some(153),
                vertices_mm: vec![(10.0, 20.0), (60.0, 20.0), (60.0, 40.0)],
                style_index: 1,
                look: Some(dashed),
            }],
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &inc, None).unwrap();
        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "{chk:?}");

        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reread = load_seed_from_bytes(&bytes).unwrap();
        let styles = line_styles_for_document(&reread.parsed);
        let read = |oid: u32| {
            styles
                .iter()
                .find(|((_, graphic), _)| *graphic == oid)
                .map(|(_, style)| *style)
                .unwrap_or_else(|| panic!("line {oid} has no style"))
        };
        assert!((read(150).symbology.width_mm() - 0.7).abs() < 1e-9);
        assert_eq!(read(150).hop, read(151).hop);
        assert!(read(150).dash.is_none());
        assert!((read(152).symbology.width_mm() - 0.35).abs() < 1e-9);
        let pattern = read(153).dash.expect("画虚线").segments_mm();
        assert!((pattern[0].abs() - 4.5).abs() < 1e-9 && (pattern[1].abs() - 2.25).abs() < 1e-9);
        assert!((read(153).symbology.width_mm() - 0.25).abs() < 1e-9);

        // 添了三个样式对象（两个覆盖样式、一个虚线样式），编号接在 0x2005 后面
        let map = parse_psm_space_map(&reread.get_stream("/PSMspacemap/0x00002000").unwrap().data)
            .unwrap();
        assert_eq!(map.next_free_index, 9);
        assert_eq!(map.simple_slot_capacity, 13);
    }

    /// 写进图纸流的线、折线、字、符号都记着图纸是父对象，按写的先后列在图纸的对象表里，带着各自的
    /// 范围盒；读图的一方拿这张表给每条记录都排得出显示次序。
    #[test]
    fn what_is_written_on_the_sheet_is_owned_by_it_and_listed_in_its_table() {
        let _library = test_symbols();
        use pid_parse::parsers::sheet_display_order::find_sheet_child_table;

        let mut pkg = seed_with_styles();
        // 根对象表里只有第 6 张图纸的记录，表是空的
        pkg.replace_stream(
            "/PSMcluster0",
            super::super::sheet_table::sample_cluster(&[]),
        );
        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let mut pkg = PidPackage::from_bytes(&bytes).unwrap();
        let inc = PidWriteIncrements {
            lines: vec![AddedLineSpec {
                preferred_oid: Some(150),
                start_mm: (100.0, 200.0),
                end_mm: (300.0, 200.0),
                style_index: 1,
                look: None,
            }],
            polylines: vec![AddedPolylineSpec {
                preferred_oid: Some(151),
                vertices_mm: vec![(300.0, 200.0), (350.0, 200.0), (350.0, 250.0)],
                style_index: 1,
                look: None,
            }],
            texts: vec![AddedTextSpec {
                preferred_oid: Some(152),
                text: "BV0201".to_string(),
                insertion_mm: (200.0, 205.0),
                rotation_rad: 0.0,
                anchor: TextAnchor::Centre,
                style_index: 4,
                look: None,
            }],
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(153),
                symbol_rel_path: r"Piping\Valves\Ball Valve.sym".to_string(),
                insertion_mm: (300.0, 200.0),
                rotation_rad: 0.0,
                mirrored: false,
                scale: 1.0,
                style_ref: 1,
            }],
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &inc, None).unwrap();
        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "{chk:?}");
        assert_eq!(chk.unlisted_sheet_records, 0);

        let cluster = &pkg.get_stream("/PSMcluster0").unwrap().data;
        let sheet = &pkg.get_stream("/Sheet6").unwrap().data;
        // 每条记录的父对象都是图纸
        for start in sheet_record_starts(sheet) {
            let header = parse_live_psm_header(sheet, start).unwrap();
            let parent = &sheet[header.body_start + 4..header.body_start + 8];
            assert_eq!(parent, 6u32.to_le_bytes());
        }
        let order = sheet_display_order_or_why(cluster, sheet, 6).expect("表和图纸的记录对得上");
        assert_eq!(order.children, 4);
        assert_eq!(order.ranks.len(), 4);
        // 表的次序就是写的先后：线、折线、字、符号
        let table = find_sheet_child_table(cluster, 6, |_| true).unwrap();
        let listed: Vec<u32> = table.children.iter().map(|child| child.oid).collect();
        assert_eq!(listed, [150, 151, 152, 153]);
        // 线的范围盒包住它的两头，单位是 1/32768 米；笔宽读不出来按 0.35 毫米，半笔宽记 6
        assert_eq!(table.children[0].range, [3276, 6553, 9831, 6554]);
        assert_eq!(table.children[0].flags, 6);
        // 字没有笔宽；符号是固定的那个字，有范围
        assert_eq!(table.children[2].flags, 0);
        assert_eq!(table.children[3].flags, SYMBOL_ENTRY_WORD);
        let reach = table.children[3].range;
        assert!(reach[0] <= reach[2] && reach[1] <= reach[3], "{reach:?}");
    }

    /// 种子有簇表时，写进图纸的图形和符号的站点编在根对象表的那一段里，属性行编在属性表自己的那一段里，
    /// 和 SPPID 自己存的图一样；两段的编号索引都对得上。
    #[test]
    fn what_is_written_is_numbered_in_the_segment_of_the_table_it_belongs_to() {
        let _library = test_symbols();
        let mut pkg = seed_with_styles();
        pkg.replace_stream(
            "/PSMclustertable",
            super::super::oid::template_cluster_table(),
        );
        // 属性表那一段：没有带引用的条目，用到 12
        let mut rows = 0x6765_7374u32.to_le_bytes().to_vec();
        for word in [0u16, 5, 13, 0] {
            rows.extend_from_slice(&word.to_le_bytes());
        }
        pkg.replace_stream("/PSMspacemap/0x00006000", rows);
        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let mut pkg = PidPackage::from_bytes(&bytes).unwrap();

        let inc = PidWriteIncrements {
            lines: vec![AddedLineSpec {
                preferred_oid: None,
                start_mm: (10.0, 10.0),
                end_mm: (80.0, 10.0),
                style_index: 1,
                look: None,
            }],
            texts: vec![AddedTextSpec {
                preferred_oid: None,
                text: "PG-0101".to_string(),
                insertion_mm: (40.0, 14.0),
                rotation_rad: 0.0,
                anchor: TextAnchor::Centre,
                style_index: 4,
                look: None,
            }],
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(150),
                symbol_rel_path: r"Piping\Valves\Ball Valve.sym".to_string(),
                insertion_mm: (80.0, 10.0),
                rotation_rad: 0.0,
                mirrored: false,
                scale: 1.0,
                style_ref: 1,
            }],
            attributes: vec![AddedAttributeSpec {
                described_graphic_oid: 150,
                model_uid: "AABBCCDDEEFF00112233445566778899".to_string(),
                representation_uid: "99887766554433221100FFEEDDCCBBAA".to_string(),
                sppid_class: "PIDPipingComponent".to_string(),
                drawing_no: "SYNTH-02".to_string(),
                item_tag: None,
            }],
            ..Default::default()
        };
        let stats = apply_increments_to_seed(&mut pkg, &inc, None).unwrap();
        // 图纸上的对象和符号的站点都在第 0 段；属性行在第 3 段，接在 12 后面
        assert_eq!(stats.symbol_oids, vec![150]);
        assert_eq!(stats.cloned_jsite_ids.len(), 1);
        for oid in stats
            .line_oids
            .iter()
            .chain(&stats.text_oids)
            .chain(&stats.symbol_oids)
            .chain(&stats.cloned_jsite_ids)
        {
            assert_eq!(oid >> 13, 0, "图纸上的对象 {oid} 编到了别的段里");
        }
        assert_eq!(stats.attribute_row_oids, vec![0x600D]);
        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "{chk:?}");
        assert_eq!(chk.misplaced_oids, 0);

        // 反过来：一条图纸记录编在属性表的段里，检查要指出来
        let mut wrong = pkg.clone();
        let stray = owned_by(
            encode_igline2d_record(0x6100, 8, 1, (0.0, 0.0), (0.01, 0.0)).unwrap(),
            0,
        );
        let sheet = append_to_chain_stream(
            wrong.get_stream("/Sheet6").map(|s| s.data.as_slice()),
            &stray,
        )
        .unwrap();
        wrong.replace_stream("/Sheet6", sheet);
        let chk = verify_package_index_consistency(&wrong).unwrap();
        assert_eq!(chk.misplaced_oids, 1);
        assert!(!chk.is_consistent());

        // 属性表那一段只多用了一个编号，里面没有图纸上的对象
        let row_map =
            parse_psm_space_map(&pkg.get_stream("/PSMspacemap/0x00006000").unwrap().data).unwrap();
        assert_eq!(row_map.next_free_index, 14);
        assert!(row_map.entries.is_empty());
        // 第 0 段：符号上记着描述它的属性行，站点上记着用它的符号
        let sheet_map =
            parse_psm_space_map(&pkg.get_stream("/PSMspacemap/0x00000000").unwrap().data).unwrap();
        let members_of = |oid: u32| {
            sheet_map
                .entries
                .iter()
                .find(|entry| u32::from(entry.index) == oid)
                .map(|entry| entry.members.clone())
                .unwrap_or_default()
        };
        assert!(members_of(150)
            .iter()
            .any(|member| member.value == 0x600D && member.tag == 190));
        assert!(members_of(stats.cloned_jsite_ids[0])
            .iter()
            .any(|member| member.value == 150 && member.tag == 181));
    }

    /// 给了纸张就改图纸记录里的纸张，连一个对象都不写也改；图纸记录记不上纸张的种子不写，返回错误。
    #[test]
    fn the_paper_asked_for_is_stated_on_the_sheet_or_nothing_is_written() {
        use pid_parse::parsers::sheet_display_order::find_sheet_child_table;

        let mut pkg = seed_with_styles();
        pkg.replace_stream(
            "/PSMcluster0",
            super::super::sheet_table::sample_cluster(&[]),
        );
        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let mut pkg = PidPackage::from_bytes(&bytes).unwrap();
        let stated = |pkg: &PidPackage| {
            let cluster = &pkg.get_stream("/PSMcluster0").unwrap().data;
            let paper = find_sheet_child_table(cluster, 6, |_| true)
                .and_then(|table| table.paper)
                .expect("图纸记录里读得出纸张");
            (paper.width_m, paper.height_m, paper.size_code)
        };
        // 加长的 A2：原样写，代号是“自定义”。一个对象都没写，纸张也改了
        let only_paper = PidWriteIncrements {
            paper_mm: Some((742.5, 420.0)),
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &only_paper, None).unwrap();
        assert_eq!(stated(&pkg), (0.7425, 0.42, 0xFFFF_FFFE));

        // 连着写一根线，纸张改成比 A1 大出不到一毫米的：写整数的 A1。读图的一方读出来的纸张就是它
        let with_a_line = PidWriteIncrements {
            lines: vec![AddedLineSpec {
                preferred_oid: Some(150),
                start_mm: (100.0, 200.0),
                end_mm: (300.0, 200.0),
                style_index: 1,
                look: None,
            }],
            paper_mm: Some((841.4, 594.3)),
            ..Default::default()
        };
        apply_increments_to_seed(&mut pkg, &with_a_line, None).unwrap();
        assert_eq!(stated(&pkg), (0.841, 0.594, 35));
        let read: Vec<(f64, f64, u32)> = pkg
            .parsed
            .sheet_display_order
            .values()
            .filter_map(|order| order.paper)
            .map(|paper| (paper.width_m, paper.height_m, paper.size_code))
            .collect();
        assert_eq!(read, [(0.841, 0.594, 35)]);
        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "{chk:?}");

        // 根对象表里没有图纸记录的种子：纸张记不上，不写
        let mut bare = minimal_seed();
        let streams_of = |pkg: &PidPackage| -> Vec<(String, Vec<u8>)> {
            pkg.streams
                .iter()
                .map(|(path, stream)| (path.clone(), stream.data.clone()))
                .collect()
        };
        let before = streams_of(&bare);
        let refused = apply_increments_to_seed(&mut bare, &with_a_line, None);
        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(before, streams_of(&bare));
    }

    /// 编号索引的空闲表里留着前面空出来的编号。调用方指定用其中一个时，它就不再是空着的，要从空闲表里去掉；
    /// 没指定的对象排在发过的编号后面，空闲表里其余的编号原样留着。
    #[test]
    fn a_number_handed_out_again_leaves_the_free_list() {
        let mut pkg = minimal_seed();
        // 第 0 段发到 186，其中 150–186 又空出来了
        let mut tseg = 0x6765_7374u32.to_le_bytes().to_vec();
        for word in [0u16, 4, 187, 37] {
            tseg.extend_from_slice(&word.to_le_bytes());
        }
        for index in 150u16..=186 {
            tseg.extend_from_slice(&index.to_le_bytes());
        }
        pkg.replace_stream("/PSMspacemap/0x00000000", tseg);
        pkg.replace_stream(
            "/PSMclustertable",
            super::super::oid::template_cluster_table(),
        );
        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let mut pkg = PidPackage::from_bytes(&bytes).unwrap();

        let line = |preferred_oid: Option<u32>| AddedLineSpec {
            preferred_oid,
            start_mm: (10.0, 10.0),
            end_mm: (80.0, 10.0),
            style_index: 1,
            look: None,
        };
        let inc = PidWriteIncrements {
            lines: vec![line(Some(160)), line(None)],
            ..Default::default()
        };
        let stats = apply_increments_to_seed(&mut pkg, &inc, None).unwrap();
        assert_eq!(stats.line_oids, vec![160, 187]);
        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "{chk:?}");
        let map =
            parse_psm_space_map(&pkg.get_stream("/PSMspacemap/0x00000000").unwrap().data).unwrap();
        assert_eq!(map.next_free_index, 188);
        assert_eq!(map.free_list.len(), 36);
        assert!(!map.free_list.contains(&160));
        assert!(map.free_list.contains(&150) && map.free_list.contains(&186));
    }

    /// 符号文件有两页，第一页笔画少：本体取笔画多的那一页，和读图的一方画的是同一页；
    /// 那一页的图形接在 `PSMcluster0` 的记录后面，另一页的不带。
    #[test]
    fn a_symbol_body_is_the_sheet_a_reader_draws_and_not_the_first_one() {
        use super::super::records::build_fallback_jsite_streams;
        use super::super::server_doc::symbol_definition_with_merged_cluster;
        use pid_parse::parsers::sheet_records::jsheet_oids;
        let chain = |records: &[Vec<u8>]| {
            let mut stream = CHAIN_MAGIC.to_le_bytes().to_vec();
            stream.extend_from_slice(&(records.len() as u32).to_le_bytes());
            for record in records {
                stream.extend_from_slice(record);
            }
            stream
        };
        let stroke = |oid: u32, layer: u32| {
            encode_igline2d_record(oid, layer, 1, (0.0, 0.0), (0.001 * f64::from(oid), 0.0))
                .unwrap()
        };
        let mut streams = BTreeMap::new();
        let mut put = |path: &str, data: Vec<u8>| {
            streams.insert(
                path.to_string(),
                RawStream {
                    path: path.to_string(),
                    data,
                    modified: false,
                },
            );
        };
        // 层表和第 6 页的声明拿占位符号的：第 6 页、第 8 层，层上有两笔
        let (_, declared) = build_fallback_jsite_streams(1, "Symbols\\Pump.sym");
        let cluster = declared
            .into_iter()
            .find(|(path, _)| path.ends_with("PSMcluster0"))
            .unwrap()
            .1;
        assert_eq!(jsheet_oids(&cluster).first(), Some(&6));
        put("/PSMcluster0", cluster);
        put("/Sheet6", chain(&[stroke(20, 8)]));
        put(
            "/Sheet251",
            chain(&[stroke(30, 9), stroke(31, 9), stroke(32, 9), stroke(33, 9)]),
        );
        let raw = PidPackage::new(None, streams, PidDocument::default());
        let bytes = PidWriter::write_to_bytes(&raw, &WritePlan::default()).unwrap();
        let sym = PidPackage::from_bytes(&bytes).unwrap();

        let (sheet, merged) = symbol_definition_with_merged_cluster(&sym).unwrap();
        assert_eq!(sheet, 251);
        let walk = SheetChain::walk(&merged);
        assert!(walk.stop.is_none() && walk.wrong_magic().is_none());
        // 原来的 4 条记录（页、层、层上两笔）加上第 251 页的 4 笔，计数也跟着改
        assert_eq!(walk.live_records, 8);
        assert_eq!(walk.stated_records, Some(8));
        let mut strokes: Vec<u32> = decode_iglines(&merged).iter().map(|l| l.oid).collect();
        strokes.sort_unstable();
        assert_eq!(strokes, vec![10, 11, 30, 31, 32, 33]);
    }

    #[test]
    #[ignore = "adds geometry, text, real .sym symbol, and attributes to real A1-W-New.pid seed"]
    fn real_a1_seed_incremental_write_and_normalized_geometry_roundtrip() {
        let Ok(zip_path) = std::env::var("OCS_PID_SEED_ZIP") else {
            println!("未设置种子压缩包（OCS_PID_SEED_ZIP），跳过真实种子增补测试。");
            return;
        };
        let sym_dir = std::env::var("OCS_PID_SYM_DIR")
            .ok()
            .map(std::path::PathBuf::from);
        let mut pkg =
            load_seed_from_refdata_zip(Path::new(&zip_path), "A1-W-New.pid").expect("load A1 seed");

        let before_geom = build_normalized_geometry(&pkg.parsed);
        let inc = PidWriteIncrements {
            doc_uid: Some("ABCDEF0123456789ABCDEF0123456789".to_string()),
            plant_name: Some("P01".to_string()),
            template_name: Some("A1-W - New.igr".to_string()),
            lines: vec![AddedLineSpec {
                preferred_oid: None,
                start_mm: (120.0, 300.0),
                end_mm: (280.0, 300.0),
                style_index: 1,
                look: None,
            }],
            polylines: vec![AddedPolylineSpec {
                preferred_oid: None,
                vertices_mm: vec![(280.0, 300.0), (420.0, 300.0), (420.0, 380.0)],
                style_index: 1,
                look: None,
            }],
            texts: vec![AddedTextSpec {
                preferred_oid: None,
                text: "BV0201501B".to_string(),
                insertion_mm: (275.0, 308.0),
                rotation_rad: 0.0,
                anchor: TextAnchor::Centre,
                style_index: 1,
                look: Some(TextLook {
                    font: "Arial Narrow".to_string(),
                    height_mm: 2.5,
                    width_permille: 0,
                }),
            }],
            symbols: vec![AddedSymbolSpec {
                preferred_oid: None,
                symbol_rel_path: r"Piping\Valves\2 Way Common\Ball Valve Type 2.sym".to_string(),
                insertion_mm: (280.0, 300.0),
                rotation_rad: 0.0,
                mirrored: false,
                scale: 1.0,
                style_ref: 1,
            }],
            attributes: Vec::new(),
            paper_mm: None,
        };

        let stats = apply_increments_to_seed(&mut pkg, &inc, sym_dir.as_deref()).unwrap();
        let sym_oid = stats.symbol_oids[0];
        let attr_inc = PidWriteIncrements {
            attributes: vec![AddedAttributeSpec {
                described_graphic_oid: sym_oid,
                model_uid: "1234567890ABCDEF1234567890ABCDEF".to_string(),
                representation_uid: "FEDCBA0987654321FEDCBA0987654321".to_string(),
                sppid_class: "PIDPipingComponent".to_string(),
                drawing_no: "A1-SYNTH".to_string(),
                item_tag: Some("BV0201501B".to_string()),
            }],
            ..Default::default()
        };
        let attr_stats = apply_increments_to_seed(&mut pkg, &attr_inc, sym_dir.as_deref()).unwrap();
        // 新对象各在各的编号段里：图纸上的在根对象表的第 0 段，属性行在属性表的第 3 段
        for oid in stats
            .line_oids
            .iter()
            .chain(&stats.polyline_oids)
            .chain(&stats.text_oids)
            .chain(&stats.symbol_oids)
            .chain(&stats.cloned_jsite_ids)
        {
            assert_eq!(
                oid >> 13,
                0,
                "sheet object {oid} is numbered outside segment 0"
            );
        }
        assert_eq!(attr_stats.attribute_row_oids.len(), 1);
        assert_eq!(attr_stats.attribute_row_oids[0] >> 13, 3);

        let chk = verify_package_index_consistency(&pkg).expect("verify real A1 seed");
        assert!(
            chk.is_consistent(),
            "real A1 seed index check failed: {chk:?}"
        );

        let out_bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reparsed = load_seed_from_bytes(&out_bytes).unwrap();
        let after_geom = build_normalized_geometry(&reparsed.parsed);
        assert!(
            after_geom.entities.len() >= before_geom.entities.len() + 4,
            "expected >= 4 added normalized geometry entities, before={} after={}",
            before_geom.entities.len(),
            after_geom.entities.len()
        );
        // 给了符号库时，球阀的图形就在图纸里：读图的一方不靠符号库也画得出来
        if sym_dir.is_some() {
            let definition = after_geom
                .entities
                .iter()
                .find_map(|entity| match &entity.kind {
                    pid_parse::PidGraphicKind::SymbolInstance { definition, .. }
                        if entity.graphic_oid == Some(sym_oid) =>
                    {
                        *definition
                    }
                    _ => None,
                })
                .expect("the placed valve names a definition the drawing holds");
            let body = after_geom
                .symbol_definition(definition)
                .expect("the definition is in the drawing");
            assert!(
                body.visible_primitives().into_iter().next().is_some(),
                "the valve's body is drawn from the drawing itself"
            );
        }
        // 那行字照给的样子写：读图的一方读出 2.5 毫米的 Arial Narrow
        let lettering = pid_parse::style_link::text_styles_for_document(&reparsed.parsed);
        let label = lettering
            .iter()
            .find(|((_, graphic), _)| stats.text_oids.contains(graphic))
            .and_then(|(_, style)| style.effective())
            .expect("the added label resolves a text style");
        assert!((label.height_mm() - 2.5).abs() < 1e-9, "{label:?}");
        assert_eq!(label.font_name.as_deref(), Some("Arial Narrow"));
        // 写进去的线、字、符号在图纸的对象表里都有位置
        assert_eq!(chk.unlisted_sheet_records, 0);
        let cluster = &reparsed.get_stream("/PSMcluster0").unwrap().data;
        let sheet = &reparsed.get_stream("/Sheet6").unwrap().data;
        let order = sheet_display_order_or_why(cluster, sheet, 6)
            .expect("the sheet's table lists its records");
        assert_eq!(order.ranks.len(), SheetChain::walk(sheet).live_records);
        println!(
            "real_a1_seed entities_before={} entities_after={} chk={chk:?}",
            before_geom.entities.len(),
            after_geom.entities.len()
        );
    }

    #[test]
    fn mapped_valve_without_tag_cannot_become_a_successful_native_export() {
        let _library = test_symbols();
        let mut seed = seed_with_styles();
        let before = PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap();
        let mut inc = PidWriteIncrements {
            doc_uid: Some("11223344556677889900AABBCCDDEEFF".into()),
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(150),
                symbol_rel_path: r"Piping\Valves\2 Way Common\Ball Valve Type 2.sym".into(),
                insertion_mm: (30., 40.),
                rotation_rad: 0.,
                mirrored: false,
                scale: 1.,
                style_ref: 1,
            }],
            attributes: vec![AddedAttributeSpec {
                described_graphic_oid: 150,
                model_uid: "AABBCCDDEEFF00112233445566778899".into(),
                representation_uid: "99887766554433221100FFEEDDCCBBAA".into(),
                sppid_class: "PIDPipingComponent".into(),
                drawing_no: "SYNTH".into(),
                item_tag: None,
            }],
            ..Default::default()
        };
        for tag in [None, Some("  ".into())] {
            inc.attributes[0].item_tag = tag;
            let why = apply_increments_to_seed(&mut seed, &inc, None).unwrap_err();
            assert!(why.contains("150") && why.contains("位号"), "{why}");
            assert_eq!(
                PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap(),
                before
            );
        }
        inc.attributes[0].item_tag = Some("V-100A".into());
        apply_increments_to_seed(&mut seed, &inc, None).unwrap();
    }

    #[test]
    fn a_full_export_requires_unambiguous_bindings_before_touching_the_seed() {
        let _library = test_symbols();
        let mut seed = seed_with_styles();
        let before = PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap();
        let mut inc = PidWriteIncrements {
            doc_uid: Some("11223344556677889900AABBCCDDEEFF".into()),
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(150),
                symbol_rel_path: r"Piping\Valves\2 Way Common\Ball Valve Type 2.sym".into(),
                insertion_mm: (30., 40.),
                rotation_rad: 0.,
                mirrored: false,
                scale: 1.,
                style_ref: 1,
            }],
            ..Default::default()
        };
        let valid = AddedAttributeSpec {
            described_graphic_oid: 150,
            model_uid: "AABBCCDDEEFF00112233445566778899".into(),
            representation_uid: "99887766554433221100FFEEDDCCBBAA".into(),
            sppid_class: "PIDPipingComponent".into(),
            drawing_no: "SYNTH".into(),
            item_tag: Some("V-100A".into()),
        };
        for attrs in [
            vec![],
            vec![valid.clone(), valid.clone()],
            vec![AddedAttributeSpec {
                model_uid: " ".into(),
                ..valid.clone()
            }],
            vec![AddedAttributeSpec {
                representation_uid: String::new(),
                ..valid.clone()
            }],
            vec![AddedAttributeSpec {
                sppid_class: String::new(),
                ..valid.clone()
            }],
            vec![AddedAttributeSpec {
                representation_uid: valid.model_uid.clone(),
                ..valid.clone()
            }],
        ] {
            inc.attributes = attrs;
            let error = apply_with_labels(&mut seed, &inc, None, &[]).unwrap_err();
            assert!(error.contains("150"), "{error}");
            assert_eq!(
                PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap(),
                before
            );
        }
        // The editor may legitimately use the same visual for a different business class.
        inc.attributes = vec![AddedAttributeSpec {
            sppid_class: "PIDInlineInstrument".into(),
            item_tag: None,
            ..valid
        }];
        apply_with_labels(&mut seed, &inc, None, &[]).unwrap();
    }

    #[test]
    fn ordinary_geometry_needs_no_library_or_symbol_site() {
        let mut seed = seed_with_styles();
        let inc = PidWriteIncrements {
            lines: vec![AddedLineSpec {
                preferred_oid: Some(150),
                start_mm: (10., 20.),
                end_mm: (30., 20.),
                style_index: 1,
                look: None,
            }],
            polylines: vec![AddedPolylineSpec {
                preferred_oid: Some(151),
                vertices_mm: vec![(30., 20.), (30., 35.), (40., 35.)],
                style_index: 1,
                look: None,
            }],
            texts: vec![AddedTextSpec {
                preferred_oid: Some(152),
                text: "XF00".to_owned(),
                insertion_mm: (15., 22.),
                rotation_rad: 0.,
                anchor: TextAnchor::Left,
                style_index: 4,
                look: None,
            }],
            ..Default::default()
        };
        let stats = apply_increments_to_seed(&mut seed, &inc, None).unwrap();
        assert_eq!(stats.server_document_oid, None);
        assert!(stats.cloned_jsite_ids.is_empty() && stats.attribute_row_oids.is_empty());
        let check = verify_package_index_consistency(&seed).unwrap();
        assert!(check.is_consistent(), "{check:?}");
        assert_eq!(
            (
                check.decoded_lines,
                check.decoded_polylines,
                check.decoded_texts
            ),
            (1, 1, 1)
        );
        assert_eq!(check.decoded_symbols, 0);
        let page = &seed.get_stream("/Sheet6").unwrap().data;
        assert!(page.windows(8).any(|bytes| bytes == b"X\0F\0\x30\0\x30\0"));
    }

    #[test]
    fn cached_site_cannot_hide_a_missing_or_replaced_source() {
        let name = "Piping/Valve.sym";
        let library = super::super::fixtures::SymbolFixtures::new(&[name]);
        let mut seed = seed_with_styles();
        let mut inc = PidWriteIncrements {
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(150),
                symbol_rel_path: name.into(),
                insertion_mm: (30., 40.),
                scale: 1.,
                rotation_rad: 0.,
                mirrored: false,
                style_ref: 1,
            }],
            ..Default::default()
        };
        let stats = apply_increments_to_seed(&mut seed, &inc, Some(&library.0)).unwrap();
        assert_eq!(stats.cloned_jsite_ids.len(), 1);
        inc.symbols[0].preferred_oid = Some(175);
        let before = PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap();
        let original = std::fs::read(library.0.join(name)).unwrap();
        std::fs::remove_file(library.0.join(name)).unwrap();
        for step in 0..2 {
            if step == 1 {
                std::fs::write(library.0.join(name), b"changed").unwrap();
            }
            let why = apply_increments_to_seed(&mut seed, &inc, Some(&library.0)).unwrap_err();
            assert!(why.contains("175"), "{why}");
            assert_eq!(
                PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap(),
                before
            );
        }
        std::fs::write(library.0.join(name), original).unwrap();
        let stats = apply_increments_to_seed(&mut seed, &inc, Some(&library.0)).unwrap();
        assert!(stats.cloned_jsite_ids.is_empty());
    }

    #[test]
    fn requested_library_must_not_silently_replace_an_unreadable_symbol() {
        let mut seed = seed_with_styles();
        let before = PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap();
        let inc = PidWriteIncrements {
            doc_uid: Some("11223344556677889900AABBCCDDEEFF".into()),
            symbols: vec![AddedSymbolSpec {
                preferred_oid: Some(150),
                symbol_rel_path: r"Piping\missing.sym".into(),
                insertion_mm: (120.0, 80.0),
                rotation_rad: 0.0,
                mirrored: false,
                scale: 1.0,
                style_ref: 1,
            }],
            ..Default::default()
        };
        let error = apply_increments_to_seed(&mut seed, &inc, None).unwrap_err();
        assert!(error.contains("150") && error.contains("符号"), "{error}");
        assert_eq!(
            PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap(),
            before
        );
        let library = super::super::fixtures::SymbolFixtures::new(&["Piping/missing.sym"]);
        let file = library.0.join("Piping/missing.sym");
        std::fs::remove_file(&file).unwrap();
        for step in 0..3 {
            if step == 1 {
                std::fs::write(&file, b"invalid").unwrap();
            } else if step == 2 {
                std::fs::write(&file, &before).unwrap();
            }
            let error = apply_increments_to_seed(&mut seed, &inc, Some(&library.0)).unwrap_err();
            assert!(error.contains("150") && error.contains("符号"), "{error}");
            assert_eq!(
                PidWriter::write_to_bytes(&seed, &WritePlan::default()).unwrap(),
                before
            );
        }
    }

    #[test]
    fn symbol_placement_writes_native_server_document_and_relations() {
        let _library = test_symbols();
        use super::super::server_doc::{
            find_server_document_oid, SERVER_DOCUMENT_CLSID, TYPE_FLAVOR_MANAGER, TYPE_LDC_SITE,
            TYPE_SITE_LDC_RELATION,
        };
        use pid_parse::parsers::jproperties::parse_jproperties;
        use pid_parse::PidGraphicKind;

        let mut pkg = seed_with_styles();
        let inc1 = PidWriteIncrements {
            symbols: vec![
                AddedSymbolSpec {
                    preferred_oid: Some(150),
                    symbol_rel_path: r"Piping\Valves\Ball Valve.sym".to_string(),
                    insertion_mm: (120.0, 80.0),
                    rotation_rad: 0.0,
                    mirrored: false,
                    scale: 1.0,
                    style_ref: 1,
                },
                AddedSymbolSpec {
                    preferred_oid: Some(151),
                    symbol_rel_path: r"Piping\Valves\Ball Valve.sym".to_string(),
                    insertion_mm: (160.0, 80.0),
                    rotation_rad: 0.0,
                    mirrored: false,
                    scale: 1.0,
                    style_ref: 1,
                },
            ],
            ..Default::default()
        };
        let stats1 = apply_increments_to_seed(&mut pkg, &inc1, None).unwrap();
        assert_eq!(stats1.cloned_jsite_ids.len(), 1);
        let sd_oid = stats1
            .server_document_oid
            .expect("server_document_oid assigned");

        // 二次增量追加新种类与已有种类符号
        let inc2 = PidWriteIncrements {
            symbols: vec![
                AddedSymbolSpec {
                    preferred_oid: Some(180),
                    symbol_rel_path: r"Piping\Valves\Ball Valve.sym".to_string(),
                    insertion_mm: (200.0, 80.0),
                    rotation_rad: 0.0,
                    mirrored: false,
                    scale: 1.0,
                    style_ref: 1,
                },
                AddedSymbolSpec {
                    preferred_oid: Some(181),
                    symbol_rel_path: r"Equipment\Vessels\Vertical Drum.sym".to_string(),
                    insertion_mm: (260.0, 140.0),
                    rotation_rad: 0.0,
                    mirrored: false,
                    scale: 1.0,
                    style_ref: 1,
                },
            ],
            ..Default::default()
        };
        let stats2 = apply_increments_to_seed(&mut pkg, &inc2, None).unwrap();
        assert_eq!(stats2.server_document_oid, Some(sd_oid));
        assert_eq!(stats2.cloned_jsite_ids.len(), 1);

        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "index check failed: {chk:?}");
        assert_eq!(chk.decoded_symbols, 4);

        let out = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let reparsed = load_seed_from_bytes(&out).unwrap();
        assert_eq!(find_server_document_oid(&reparsed), Some(sd_oid));

        let sd_prefix = format!("/JSite{sd_oid}");
        assert_eq!(
            reparsed.storage_clsids.get(&sd_prefix).copied(),
            Some(SERVER_DOCUMENT_CLSID)
        );
        let sd_streams: Vec<&str> = reparsed
            .streams
            .keys()
            .filter(|p| p.starts_with(&format!("{sd_prefix}/")))
            .map(String::as_str)
            .collect();
        assert_eq!(sd_streams.len(), 14, "{sd_streams:?}");

        // 顶层 /PSMcluster0 应包含 1 条 0x004A、1 条 0x004F(count=2)、2 条 0x00EC
        let cluster = &reparsed.get_stream("/PSMcluster0").unwrap().data;
        let recs: Vec<_> = SheetChain::walk(cluster)
            .starts
            .into_iter()
            .filter_map(|at| {
                let hdr = parse_live_psm_header(cluster, at)?;
                let payload = cluster.get(hdr.body_start..hdr.body_start + hdr.bytes_to_follow as usize)?;
                Some((hdr.type_code, payload))
            })
            .collect();
        let c4a = recs.iter().filter(|(tc, _)| *tc == TYPE_LDC_SITE).count();
        let c4f: Vec<_> = recs
            .iter()
            .filter(|(tc, _)| *tc == TYPE_SITE_LDC_RELATION)
            .collect();
        let cec = recs
            .iter()
            .filter(|(tc, _)| *tc == TYPE_FLAVOR_MANAGER)
            .count();
        assert_eq!(c4a, 1);
        assert_eq!(c4f.len(), 1);
        assert_eq!(
            u32::from_le_bytes(c4f[0].1[18..22].try_into().unwrap()),
            2
        );
        assert_eq!(cec, 2);

        // 单符号 JSite 仅包含 1 个 `"OLES"` 格式 `JProperties` 流
        for &jid in stats1.cloned_jsite_ids.iter().chain(&stats2.cloned_jsite_ids) {
            let sub: Vec<&str> = reparsed
                .streams
                .keys()
                .filter(|p| p.starts_with(&format!("/JSite{jid}/")))
                .map(String::as_str)
                .collect();
            assert_eq!(sub, vec![format!("/JSite{jid}/JProperties").as_str()]);
            let jp = &reparsed
                .get_stream(&format!("/JSite{jid}/JProperties"))
                .unwrap()
                .data;
            assert!(jp.starts_with(b"OLES"));
            assert!(!parse_jproperties(jp).strings.is_empty());
        }

        // 顶层 0x00CE 全部指向 Server Document，且 sym_oid <-> jsite_ref 双向入边完整
        let syms = decode_igsymbols(&reparsed.get_stream("/Sheet6").unwrap().data);
        assert_eq!(syms.len(), 4);
        let find_sm_entry = |oid: u32| {
            let seg_path = format!("/PSMspacemap/0x{:08x}", (oid >> 13) << 13);
            let sm = parse_psm_space_map(&reparsed.get_stream(&seg_path).unwrap().data).unwrap();
            let local_idx = (oid & 0x1FFF) as u16;
            sm.entries.into_iter().find(|e| e.index == local_idx).unwrap()
        };
        for s in &syms {
            assert_eq!(s.definition_site_ref, sd_oid);
            let sym_entry = find_sm_entry(s.oid);
            assert_eq!(sym_entry.form, 3);
            assert!(sym_entry
                .members
                .iter()
                .any(|m| m.value == s.jsite_ref && m.tag == 182));
            let jsite_entry = find_sm_entry(s.jsite_ref);
            assert_eq!(jsite_entry.form, 2);
        }
        let sd_entry = find_sm_entry(sd_oid);
        assert_eq!(sd_entry.form, 2);

        // 不依赖外部符号库即可重解析并画全所有 4 个符号的几何定义
        let geom = build_normalized_geometry(&reparsed.parsed);
        let sym_entities: Vec<_> = geom
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                PidGraphicKind::SymbolInstance { definition, .. } => *definition,
                _ => None,
            })
            .collect();
        assert_eq!(sym_entities.len(), 4);
        for def_ref in sym_entities {
            assert_eq!(def_ref.site, sd_oid);
            let body = geom.symbol_definition(def_ref).expect("definition present");
            assert!(body.visible_primitives().into_iter().next().is_some());
        }
    }
}
