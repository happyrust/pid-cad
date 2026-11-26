//! 模板自带的图框对象，和把它从图纸上拿掉。
//!
//! 空白模板的图纸上有一个图框对象（`0x003D igSmartFrame2d`），画在 `DrawingBorder` 层上；它的内容是嵌在图纸里的
//! 另一份文档（`/JSite<N>`），图框、标题栏、会签栏都画在那里。原图自己画了图框和标题栏、照样带进来时，这个对象
//! 要拿掉，不然两套图框叠在一起。
//!
//! 拿掉以后的样子照 SPPID 自己存的、没有图框的图（备份里的凝析油一级闪蒸分离器 B，图框是建图以后删掉的），模板里
//! 提到图框、它的站点、描述它的属性行的地方一共这几处，逐处对过：
//!
//! - 图纸流里的图框记录；
//! - 根对象表（`/PSMcluster0`）里：图纸对象表列着它的那一条、它的站点记录（`0x004C`）、它所在的层的对象数；
//! - 属性表里描述它的行；
//! - 站点清单（`/JSitesList`）里它的站点；
//! - 那个站点的存储（`/JSite<N>` 下的各个流）；
//! - 编号索引（`/PSMspacemap`）里图框和站点的条目。
//!
//! 去掉的对象的编号放进编号索引的空闲表。记录链里已经作废的旧副本（读图的一方跳过的）不动。

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use pid_parse::parsers::jsites_list::{parse_jsites_list, JSITES_LIST_MAGIC};
use pid_parse::parsers::psm_tables::SPACE_MAP_MAGIC;
use pid_parse::parsers::sheet_display_order::{
    decode_sheet_child_table, SHEET_CHILD_ENTRY_LEN, SHEET_CHILD_TABLE_AT,
};
use pid_parse::parsers::sheet_layers::PSM_TYPE_CODE_JSHEET_LAYER;
use pid_parse::parsers::sheet_records::{
    parse_psm_header, PsmHeader, SheetChain, PSM_TYPE_CODE_IGSMARTFRAME, PSM_TYPE_CODE_JSHEET,
    PSM_TYPE_FLAG_NATIVE_SKIP,
};
use pid_parse::{PidPackage, PidWriter, WritePlan};

/// 根对象表里嵌入对象的站点记录。
const TYPE_OLE_CLIENT_SITE: u16 = 0x004C;
/// 属性行。
const TYPE_ATTRIBUTE_ROW: u16 = 0x0089;
/// 图框记录的载荷里：父对象、所在的层、站点。
const FRAME_PARENT_AT: usize = 4;
const FRAME_LAYER_AT: usize = 8;
const FRAME_SITE_AT: usize = 156;
/// 属性行的载荷里它描述的对象。
const ROW_DESCRIBES_AT: usize = 12;
/// 图层记录的载荷里层上的对象数。
const LAYER_COUNT_AT: usize = 12;
/// 图纸记录的载荷里子对象的个数。
const SHEET_CHILD_COUNT_AT: usize = 24;
/// 编号索引的表头（12 字节）和一条条目开头的长度、一个成员的长度。
const MAP_HEAD_LEN: usize = 12;
const MAP_ENTRY_HEAD_LEN: usize = 8;
const MAP_MEMBER_LEN: usize = 6;
/// 条目开头那个字里“这是一条条目”的标记位。
const MAP_ENTRY_LIVE: u32 = 0x0002_0000;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// 这条记录是不是已经作废的旧副本：读图的一方跳过它。
fn retired(header: &PsmHeader) -> bool {
    header.type_flags & PSM_TYPE_FLAG_NATIVE_SKIP != 0
}

/// 一条记录要怎么写回去。
enum Rewrite {
    /// 原样。
    Keep,
    /// 不要了。
    Drop,
    /// 载荷换成这个，类型字不变。
    Payload(Vec<u8>),
}

/// 一条记录链里的各条记录：记录在流里的范围和记录头。流不是一条走得到末尾的记录链时返回空。
fn chain_records(data: &[u8]) -> Option<Vec<(Range<usize>, PsmHeader)>> {
    let walk = SheetChain::walk(data);
    if data.len() < 8 || walk.stop.is_some() || walk.wrong_magic().is_some() {
        return None;
    }
    walk.starts
        .iter()
        .map(|&at| {
            let header = parse_psm_header(data, at)?;
            let end = header
                .body_start
                .checked_add(header.bytes_to_follow as usize)?;
            (end <= data.len()).then_some((at..end, header))
        })
        .collect()
}

/// 把一条记录链重新写出来：`each` 说每条活记录原样留着、不要、还是换载荷；已经作废的记录原样留着。
/// 开头的活记录数照写出来的算。
fn rewrite_chain(
    data: &[u8],
    records: &[(Range<usize>, PsmHeader)],
    mut each: impl FnMut(&PsmHeader, &[u8]) -> Rewrite,
) -> Vec<u8> {
    let mut out = data[..8].to_vec();
    for (range, header) in records {
        let payload = &data[header.body_start..range.end];
        let action = if retired(header) {
            Rewrite::Keep
        } else {
            each(header, payload)
        };
        match action {
            Rewrite::Keep => out.extend_from_slice(&data[range.clone()]),
            Rewrite::Drop => {}
            Rewrite::Payload(payload) => {
                out.extend_from_slice(&data[range.start..range.start + 2]);
                out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                out.extend_from_slice(&payload);
            }
        }
    }
    let live = u32::try_from(SheetChain::walk(&out).live_records).unwrap_or(u32::MAX);
    out[4..8].copy_from_slice(&live.to_le_bytes());
    out
}

/// 编号索引的一段里去掉 `gone` 这些对象：它们自己的条目不要了，别的条目里引用者是它们的成员去掉，它们的编号
/// 放进空闲表。`segment` 是这一段的段号。这一段里没有要动的返回空；流不是一段走得到末尾的编号索引时返回错误。
fn map_without(data: &[u8], segment: u32, gone: &BTreeSet<u32>) -> Result<Option<Vec<u8>>, String> {
    let broken = || format!("oid segment {segment}'s space map does not read to its end");
    if u32_at(data, 0) != Some(SPACE_MAP_MAGIC) {
        return Err(broken());
    }
    let (count, next, free_len) = (
        u16_at(data, 4).ok_or_else(broken)?,
        u16_at(data, 8).ok_or_else(broken)?,
        usize::from(u16_at(data, 10).ok_or_else(broken)?),
    );
    let entries_at = MAP_HEAD_LEN + 2 * free_len;
    let mut free: Vec<u16> = (0..free_len)
        .map(|slot| u16_at(data, MAP_HEAD_LEN + 2 * slot))
        .collect::<Option<_>>()
        .ok_or_else(broken)?;

    let mut changed = false;
    let mut kept: u16 = 0;
    let mut read: u16 = 0;
    let mut entries = Vec::new();
    let mut at = entries_at;
    while let Some(head) = u32_at(data, at) {
        if head & MAP_ENTRY_LIVE == 0 {
            break;
        }
        let live = usize::from(u16_at(data, at + 4).ok_or_else(broken)?);
        let slots = usize::from(u16_at(data, at + 6).ok_or_else(broken)?);
        let end = at + MAP_ENTRY_HEAD_LEN + MAP_MEMBER_LEN * slots;
        if end > data.len() {
            return Err(broken());
        }
        read += 1;
        let oid = (segment << 13) | (head & 0xFFFF);
        let member = |slot: usize| {
            let base = at + MAP_ENTRY_HEAD_LEN + MAP_MEMBER_LEN * slot;
            (
                u32_at(data, base).unwrap_or_default(),
                u16_at(data, base + 4).unwrap_or_default(),
            )
        };
        let members: Vec<(u32, u16)> = (0..live.min(slots)).map(member).collect();
        if gone.contains(&oid) {
            changed = true;
        } else if members.iter().any(|(referrer, _)| gone.contains(referrer)) {
            // 引用者没了的成员去掉，其余的照原来的次序留着，槽数不变
            changed = true;
            kept += 1;
            let stay: Vec<(u32, u16)> = members
                .into_iter()
                .filter(|(referrer, _)| !gone.contains(referrer))
                .collect();
            entries.extend_from_slice(&head.to_le_bytes());
            entries.extend_from_slice(&(stay.len() as u16).to_le_bytes());
            entries.extend_from_slice(&(slots as u16).to_le_bytes());
            for slot in 0..slots {
                let (referrer, class) = stay.get(slot).copied().unwrap_or((0, 0));
                entries.extend_from_slice(&referrer.to_le_bytes());
                entries.extend_from_slice(&class.to_le_bytes());
            }
        } else {
            kept += 1;
            entries.extend_from_slice(&data[at..end]);
        }
        at = end;
    }
    if at != data.len() || read != count {
        return Err(broken());
    }
    // 空出来的编号进空闲表
    for oid in gone.iter().filter(|oid| **oid >> 13 == segment) {
        let index = (oid & 0x1FFF) as u16;
        if index != 0 && index < next && !free.contains(&index) {
            free.push(index);
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    let mut out = data[..4].to_vec();
    out.extend_from_slice(&kept.to_le_bytes());
    out.extend_from_slice(&data[6..10]);
    out.extend_from_slice(&(free.len() as u16).to_le_bytes());
    for index in free {
        out.extend_from_slice(&index.to_le_bytes());
    }
    out.extend_from_slice(&entries);
    Ok(Some(out))
}

/// `path` 是不是存储 `/JSite<site>` 本身或者它下面的东西。
fn under_site(path: &str, site: u32) -> bool {
    let storage = format!("/JSite{site}");
    path == storage
        || path
            .strip_prefix(&storage)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// 把图纸上模板自带的图框对象拿掉：原图自己画了图框和标题栏、照样带进来时用，免得两套图框叠在一起。
/// 图纸是包里根下的第一个 `Sheet<N>` 流，和写入时用的是同一张。返回拿掉了几个图框，详见
/// [`drop_sheet_frame`]。
pub fn drop_template_frame(seed: &mut PidPackage) -> Result<usize, String> {
    let sheet_path = seed
        .streams
        .keys()
        .find(|path| {
            let name = path.trim_start_matches('/');
            !name.contains('/') && name.starts_with("Sheet")
        })
        .cloned()
        .ok_or_else(|| "the drawing has no sheet stream".to_string())?;
    drop_sheet_frame(seed, &sheet_path)
}

/// 把 `sheet_path` 这张图纸上模板自带的图框对象拿掉，连同它的站点、站点里嵌着的图框文档、描述它的属性行。
/// 返回拿掉了几个图框；图纸上本来就没有图框对象时返回 0，什么都不动。
///
/// 要改的几处有一处读不通（流不是干净的记录链、图纸的对象表里没列着图框、编号索引走不到末尾）就返回错误，
/// 一处都不改：图框只拿掉一半的图比带着模板图框的图更糟。拿掉以后 `seed.parsed` 重新解析过。
pub(super) fn drop_sheet_frame(seed: &mut PidPackage, sheet_path: &str) -> Result<usize, String> {
    let sheet_oid = sheet_path
        .trim_start_matches('/')
        .strip_prefix("Sheet")
        .and_then(|number| number.parse::<u32>().ok())
        .ok_or_else(|| format!("{sheet_path} is not a sheet stream"))?;
    let read = |path: &str| -> Result<Vec<u8>, String> {
        seed.get_stream(path)
            .map(|stream| stream.data.clone())
            .ok_or_else(|| format!("the drawing has no {path} stream"))
    };
    let chain = |path: &str, data: &[u8]| {
        chain_records(data).ok_or_else(|| format!("{path} is not a clean record chain"))
    };

    // 1. 图纸流：图纸直接拥有的图框记录，连同各自的站点和所在的层
    let sheet = read(sheet_path)?;
    let sheet_records = chain(sheet_path, &sheet)?;
    let frame_of = |header: &PsmHeader, payload: &[u8]| -> Option<(u32, u32, u32)> {
        if header.type_code != PSM_TYPE_CODE_IGSMARTFRAME
            || u32_at(payload, FRAME_PARENT_AT)? != sheet_oid
        {
            return None;
        }
        Some((
            u32_at(payload, 0)?,
            u32_at(payload, FRAME_LAYER_AT)?,
            u32_at(payload, FRAME_SITE_AT)?,
        ))
    };
    let mut frames: BTreeSet<u32> = BTreeSet::new();
    let mut sites: BTreeSet<u32> = BTreeSet::new();
    let mut on_layer: BTreeMap<u32, u32> = BTreeMap::new();
    for (range, header) in &sheet_records {
        if retired(header) {
            continue;
        }
        let payload = &sheet[header.body_start..range.end];
        if let Some((oid, layer, site)) = frame_of(header, payload) {
            frames.insert(oid);
            if site != 0 {
                sites.insert(site);
            }
            *on_layer.entry(layer).or_default() += 1;
        }
    }
    if frames.is_empty() {
        return Ok(0);
    }
    let new_sheet = rewrite_chain(&sheet, &sheet_records, |header, payload| {
        if frame_of(header, payload).is_some() {
            Rewrite::Drop
        } else {
            Rewrite::Keep
        }
    });

    // 2. 根对象表：图纸的对象表不再列着图框，图框的站点记录不要了，图框所在的层少这几个对象
    let cluster = read("/PSMcluster0")?;
    let cluster_records = chain("/PSMcluster0", &cluster)?;
    let mut unlisted = 0usize;
    let mut layers_short: Vec<u32> = Vec::new();
    let mut layers_seen: BTreeSet<u32> = BTreeSet::new();
    let new_cluster = rewrite_chain(&cluster, &cluster_records, |header, payload| {
        let Some(oid) = u32_at(payload, 0) else {
            return Rewrite::Keep;
        };
        match header.type_code {
            TYPE_OLE_CLIENT_SITE if sites.contains(&oid) => Rewrite::Drop,
            PSM_TYPE_CODE_JSHEET if oid == sheet_oid => {
                let Some(table) = decode_sheet_child_table(payload) else {
                    return Rewrite::Keep;
                };
                let entries_end =
                    SHEET_CHILD_TABLE_AT + table.children.len() * SHEET_CHILD_ENTRY_LEN;
                let mut rewritten = payload[..SHEET_CHILD_TABLE_AT].to_vec();
                let mut listed = 0u32;
                for (index, child) in table.children.iter().enumerate() {
                    if frames.contains(&child.oid) {
                        unlisted += 1;
                        continue;
                    }
                    let at = SHEET_CHILD_TABLE_AT + index * SHEET_CHILD_ENTRY_LEN;
                    rewritten.extend_from_slice(&payload[at..at + SHEET_CHILD_ENTRY_LEN]);
                    listed += 1;
                }
                rewritten[SHEET_CHILD_COUNT_AT..SHEET_CHILD_COUNT_AT + 4]
                    .copy_from_slice(&listed.to_le_bytes());
                rewritten.extend_from_slice(&payload[entries_end..]);
                Rewrite::Payload(rewritten)
            }
            PSM_TYPE_CODE_JSHEET_LAYER => {
                let (Some(drawn), Some(count)) =
                    (on_layer.get(&oid), u32_at(payload, LAYER_COUNT_AT))
                else {
                    return Rewrite::Keep;
                };
                layers_seen.insert(oid);
                let Some(left) = count.checked_sub(*drawn) else {
                    layers_short.push(oid);
                    return Rewrite::Keep;
                };
                let mut rewritten = payload.to_vec();
                rewritten[LAYER_COUNT_AT..LAYER_COUNT_AT + 4].copy_from_slice(&left.to_le_bytes());
                Rewrite::Payload(rewritten)
            }
            _ => Rewrite::Keep,
        }
    });
    if unlisted != frames.len() {
        return Err(format!(
            "sheet {sheet_oid}'s object table lists {unlisted} of its {} border frame(s)",
            frames.len()
        ));
    }
    if !layers_short.is_empty() || layers_seen.len() != on_layer.len() {
        return Err(format!(
            "the layer(s) the border frame is drawn on ({:?}) do not count it",
            on_layer.keys().collect::<Vec<_>>()
        ));
    }

    // 3. 属性表：描述图框的行不要了
    let attributes_path = "/Unclustered Dynamic Attributes";
    let mut rows: BTreeSet<u32> = BTreeSet::new();
    let new_attributes = match seed.get_stream(attributes_path) {
        Some(stream) => {
            let data = stream.data.clone();
            let records = chain(attributes_path, &data)?;
            let rewritten = rewrite_chain(&data, &records, |header, payload| {
                let describes_a_frame = header.type_code == TYPE_ATTRIBUTE_ROW
                    && u32_at(payload, ROW_DESCRIBES_AT).is_some_and(|oid| frames.contains(&oid));
                match (describes_a_frame, u32_at(payload, 0)) {
                    (true, Some(row)) => {
                        rows.insert(row);
                        Rewrite::Drop
                    }
                    _ => Rewrite::Keep,
                }
            });
            (!rows.is_empty()).then_some(rewritten)
        }
        None => None,
    };

    // 4. 站点清单：图框的站点不在了；清单后面若有多出来的字节原样留着
    let new_sites_list = match seed.get_stream("/JSitesList") {
        Some(stream) => {
            let list = parse_jsites_list(&stream.data)
                .ok_or_else(|| "/JSitesList does not read as a site list".to_string())?;
            let stay: Vec<u32> = list
                .entries
                .iter()
                .copied()
                .filter(|site| !sites.contains(site))
                .collect();
            (stay.len() != list.entries.len()).then(|| {
                let mut rewritten = JSITES_LIST_MAGIC.to_vec();
                rewritten.extend_from_slice(&(stay.len() as u32).to_le_bytes());
                for site in &stay {
                    rewritten.extend_from_slice(&site.to_le_bytes());
                }
                rewritten.extend_from_slice(&stream.data[8 + 4 * list.entries.len()..]);
                rewritten
            })
        }
        None => None,
    };

    // 5. 编号索引：图框、站点、属性行的条目和对它们的引用都去掉，编号空出来
    let gone: BTreeSet<u32> = frames.iter().chain(&sites).chain(&rows).copied().collect();
    let mut new_maps: Vec<(String, Vec<u8>)> = Vec::new();
    for (path, stream) in &seed.streams {
        let Some(segment) = path
            .strip_prefix("/PSMspacemap/0x")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(|start| start >> 13)
        else {
            continue;
        };
        if let Some(rewritten) = map_without(&stream.data, segment, &gone)? {
            new_maps.push((path.clone(), rewritten));
        }
    }

    // 都读通了，一起改：各个流换上新的，图框站点的存储整个去掉
    seed.replace_stream(sheet_path, new_sheet);
    seed.replace_stream("/PSMcluster0", new_cluster);
    if let Some(data) = new_attributes {
        seed.replace_stream(attributes_path, data);
    }
    if let Some(data) = new_sites_list {
        seed.replace_stream("/JSitesList", data);
    }
    for (path, data) in new_maps {
        seed.replace_stream(path, data);
    }
    let in_a_site = |path: &str| sites.iter().any(|site| under_site(path, *site));
    seed.streams.retain(|path, _| !in_a_site(path));
    seed.storage_clsids.retain(|path, _| !in_a_site(path));
    seed.storage_timestamps.retain(|path, _| !in_a_site(path));
    seed.state_bits.retain(|path, _| !in_a_site(path));

    let bytes = PidWriter::write_to_bytes(seed, &WritePlan::default())
        .map_err(|e| format!("serialize the drawing without its border frame: {e}"))?;
    *seed = PidPackage::from_bytes(&bytes)
        .map_err(|e| format!("reparse the drawing without its border frame: {e}"))?;
    Ok(frames.len())
}

#[cfg(test)]
mod tests {
    use super::super::oid::template_cluster_table;
    use super::super::records::{
        build_fallback_jsite_streams, encode_freeform_attr_row_record, encode_igline2d_record,
    };
    use super::super::sheet_table::sample_cluster;
    use super::super::{load_seed_from_refdata_zip, verify_package_index_consistency, SeedOidPool};
    use super::*;
    use pid_parse::parsers::psm_tables::parse_psm_space_map;
    use pid_parse::parsers::sheet_display_order::find_sheet_child_table;
    use pid_parse::{PidDocument, RawStream};

    const SHEET: u32 = 6;
    const FRAME: u32 = 0x51;
    const SITE: u32 = 142;
    const ROW: u32 = 0x600A;
    const LINE: u32 = 0x60;
    const DEFAULT_LAYER: u32 = 8;
    const BORDER_LAYER: u32 = 13;
    /// 作废记录的类型字上带着的那一位。
    const RETIRED: u16 = 0x8000;

    fn record(type_word: u16, payload: &[u8]) -> Vec<u8> {
        let mut out = type_word.to_le_bytes().to_vec();
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    /// 一条记录链：开头是链的标记和活记录数。
    fn chain(records: &[Vec<u8>]) -> Vec<u8> {
        let live = records
            .iter()
            .filter(|record| u16::from_le_bytes([record[0], record[1]]) & RETIRED == 0)
            .count();
        let mut out = 0x6C90_F544u32.to_le_bytes().to_vec();
        out.extend_from_slice(&(live as u32).to_le_bytes());
        for record in records {
            out.extend_from_slice(record);
        }
        out
    }

    /// 模板那样的图框记录：A3 大小，画在 DrawingBorder 层上，内容在站点 `site` 里。
    fn frame(oid: u32, site: u32, type_word: u16) -> Vec<u8> {
        let mut payload = vec![0u8; 238];
        payload[0..4].copy_from_slice(&oid.to_le_bytes());
        payload[4..8].copy_from_slice(&SHEET.to_le_bytes());
        payload[8..12].copy_from_slice(&BORDER_LAYER.to_le_bytes());
        payload[14..18].copy_from_slice(&0x5C80_8011u32.to_le_bytes());
        payload[26..30].copy_from_slice(&0x20E9_0004u32.to_le_bytes());
        payload[76..84].copy_from_slice(&0.42f64.to_le_bytes());
        payload[84..92].copy_from_slice(&0.297f64.to_le_bytes());
        payload[148..156].copy_from_slice(&(0.297f64 / 0.42).to_le_bytes());
        payload[156..160].copy_from_slice(&site.to_le_bytes());
        record(type_word, &payload)
    }

    fn layer(oid: u32, objects: u32, number: u32, name: &str) -> Vec<u8> {
        let mut payload = Vec::new();
        for word in [oid, 0, 0, objects, number] {
            payload.extend_from_slice(&word.to_le_bytes());
        }
        let units: Vec<u16> = name.encode_utf16().collect();
        payload.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for unit in units {
            payload.extend_from_slice(&unit.to_le_bytes());
        }
        payload.extend_from_slice(&[0u8; 8]);
        record(0x0081, &payload)
    }

    /// 编号索引的一段：`entries` 是（编号、槽数、成员）。
    fn space_map(next: u16, free: &[u16], entries: &[(u16, u16, &[(u32, u16)])]) -> Vec<u8> {
        let mut out = SPACE_MAP_MAGIC.to_le_bytes().to_vec();
        for word in [entries.len() as u16, 4, next, free.len() as u16] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        for index in free {
            out.extend_from_slice(&index.to_le_bytes());
        }
        for (index, slots, members) in entries {
            out.extend_from_slice(&(MAP_ENTRY_LIVE | u32::from(*index)).to_le_bytes());
            out.extend_from_slice(&(members.len() as u16).to_le_bytes());
            out.extend_from_slice(&slots.to_le_bytes());
            for slot in 0..usize::from(*slots) {
                let (referrer, class) = members.get(slot).copied().unwrap_or((0, 0));
                out.extend_from_slice(&referrer.to_le_bytes());
                out.extend_from_slice(&class.to_le_bytes());
            }
        }
        out
    }

    /// 空白模板那样的图纸，另画了一根线：图纸流里有图框（还有一条它作废的旧副本）和这根线；根对象表里有图纸
    /// 记录、三个图层、图框的站点记录；属性表里一行描述图框、一行描述别的；站点清单里有图框的站点和一个符号的
    /// 站点。`listed` 为假时图纸的对象表里不列图框（坏的种子）。
    fn framed_seed(listed: bool) -> PidPackage {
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
        let mut line =
            encode_igline2d_record(LINE, DEFAULT_LAYER, 1, (0.1, 0.05), (0.2, 0.05)).unwrap();
        line[10..14].copy_from_slice(&SHEET.to_le_bytes());
        put(
            "/Sheet6",
            chain(&[
                frame(0x16, 23, 0x003D | RETIRED),
                frame(FRAME, SITE, 0x003D),
                line,
            ]),
        );

        // 图纸记录拿现成的：去掉 8 字节的链头就是那一条记录
        let frame_entry = (FRAME, [-66, -66, 13827, 9797], 0);
        let line_entry = (LINE, [3276, 1638, 6554, 1639], 6);
        let children = if listed {
            vec![frame_entry, line_entry]
        } else {
            vec![line_entry]
        };
        let sheet_record = sample_cluster(&children)[8..].to_vec();
        let mut site_record = SITE.to_le_bytes().to_vec();
        site_record.extend_from_slice(&[0u8; 8]);
        put(
            "/PSMcluster0",
            chain(&[
                sheet_record,
                layer(DEFAULT_LAYER, 1, 0, "Default"),
                layer(12, 0, 1, "Labels"),
                layer(BORDER_LAYER, 1, 2, "DrawingBorder"),
                record(TYPE_OLE_CLIENT_SITE, &site_record),
            ]),
        );

        let row = |oid: u32, described: u32| {
            encode_freeform_attr_row_record(oid, described, "P&IDAttributes", &[("Name", "x")])
                .unwrap()
        };
        let mut old_row = row(0x6008, 0x16);
        old_row[1] |= 0x80;
        put(
            "/Unclustered Dynamic Attributes",
            chain(&[row(0x6002, 4), old_row, row(ROW, FRAME)]),
        );

        let mut sites = JSITES_LIST_MAGIC.to_vec();
        for word in [2u32, SITE, 200] {
            sites.extend_from_slice(&word.to_le_bytes());
        }
        put("/JSitesList", sites);
        put("/JSite142/PSMcluster0", chain(&[]));
        put("/JSite142/Sheet6", chain(&[]));
        put("/JSite142/JProperties", vec![0u8; 16]);
        for (path, data) in build_fallback_jsite_streams(200, "Symbols\\Pump.sym").1 {
            put(&path, data);
        }

        put(
            "/PSMspacemap/0x00000000",
            space_map(
                210,
                &[150, 151],
                &[
                    (4, 2, &[(0x6002, 190)]),
                    (FRAME as u16, 3, &[(SITE, 182), (ROW, 190)]),
                    // 一条留下来的条目，引用者里有图框
                    (0x70, 3, &[(0x33, 181), (FRAME, 181), (0x34, 181)]),
                    (SITE as u16, 2, &[(2, 182), (FRAME, 181)]),
                    (200, 2, &[(2, 182)]),
                ],
            ),
        );
        put("/PSMspacemap/0x00006000", space_map(13, &[], &[]));
        put("/PSMclustertable", template_cluster_table());

        let raw = PidPackage::new(None, streams, PidDocument::default());
        let bytes = PidWriter::write_to_bytes(&raw, &WritePlan::default()).unwrap();
        PidPackage::from_bytes(&bytes).unwrap()
    }

    /// 一条链里的记录：（类型、是不是作废的、编号）。
    fn listing(pkg: &PidPackage, path: &str) -> Vec<(u16, bool, u32)> {
        let data = &pkg.get_stream(path).unwrap().data;
        chain_records(data)
            .expect("记录链是干净的")
            .iter()
            .map(|(_, header)| {
                (
                    header.type_code,
                    retired(header),
                    u32_at(data, header.body_start).unwrap(),
                )
            })
            .collect()
    }

    /// 根对象表里各个图层记录上写的对象数：（图层编号、对象数）。
    fn layer_counts(pkg: &PidPackage) -> Vec<(u32, u32)> {
        let data = &pkg.get_stream("/PSMcluster0").unwrap().data;
        chain_records(data)
            .expect("记录链是干净的")
            .iter()
            .filter(|(_, header)| header.type_code == PSM_TYPE_CODE_JSHEET_LAYER)
            .map(|(_, header)| {
                (
                    u32_at(data, header.body_start).unwrap(),
                    u32_at(data, header.body_start + LAYER_COUNT_AT).unwrap(),
                )
            })
            .collect()
    }

    /// 拿掉图框以后，提到它的几处都没有了，和 SPPID 自己存的无图框图一样；别的东西（那根线、别的属性行、符号的
    /// 站点、作废的旧记录）原样留着，各项索引仍然对得上。
    #[test]
    fn a_sheet_without_its_border_frame_holds_no_trace_of_it() {
        let mut pkg = framed_seed(true);
        assert!(pid_parse::framed_page_dimensions_mm(&pkg.parsed).is_some());
        assert_eq!(drop_template_frame(&mut pkg), Ok(1));

        // 图纸流：活的图框记录没了，作废的旧副本和那根线还在，活记录数是 1
        assert_eq!(
            listing(&pkg, "/Sheet6"),
            [(0x003D, true, 0x16), (0x0018, false, LINE)]
        );
        let sheet = &pkg.get_stream("/Sheet6").unwrap().data;
        assert!(SheetChain::walk(sheet).is_sound());
        assert!(pid_parse::framed_page_dimensions_mm(&pkg.parsed).is_none());

        // 根对象表：站点记录没了，图纸的对象表只列着那根线，DrawingBorder 层没有对象了
        let cluster = &pkg.get_stream("/PSMcluster0").unwrap().data;
        assert!(SheetChain::walk(cluster).is_sound());
        assert!(listing(&pkg, "/PSMcluster0")
            .iter()
            .all(|(code, _, _)| *code != TYPE_OLE_CLIENT_SITE));
        let table = find_sheet_child_table(cluster, SHEET, |_| true).unwrap();
        let listed: Vec<u32> = table.children.iter().map(|child| child.oid).collect();
        assert_eq!(listed, [LINE]);
        assert_eq!(table.children[0].range, [3276, 1638, 6554, 1639]);
        assert!(table.paper.is_some(), "表后面的纸张还在");
        assert_eq!(
            layer_counts(&pkg),
            [(DEFAULT_LAYER, 1), (12, 0), (BORDER_LAYER, 0)]
        );

        // 属性表：描述图框的那一行没了，别的行和作废的旧行还在
        assert_eq!(
            listing(&pkg, "/Unclustered Dynamic Attributes"),
            [(0x0089, false, 0x6002), (0x0089, true, 0x6008)]
        );

        // 站点清单和存储：图框的站点没了，符号的站点还在
        let sites = parse_jsites_list(&pkg.get_stream("/JSitesList").unwrap().data).unwrap();
        assert_eq!(sites.entries, [200]);
        assert!(pkg
            .streams
            .keys()
            .all(|path| !path.starts_with("/JSite142")));
        assert!(pkg.get_stream("/JSite200/PSMcluster0").is_some());

        // 编号索引：图框和站点的条目没了；留下的条目里引用者是图框的成员去掉，槽数不变；空出来的编号进了空闲表
        let map =
            parse_psm_space_map(&pkg.get_stream("/PSMspacemap/0x00000000").unwrap().data).unwrap();
        assert_eq!(map.trailing_bytes, 0);
        let indexes: Vec<u16> = map.entries.iter().map(|entry| entry.index).collect();
        assert_eq!(indexes, [4, 0x70, 200]);
        let kept = &map.entries[1];
        assert_eq!((kept.live_member_count, kept.members.len()), (2, 3));
        let referrers: Vec<u32> = kept.members.iter().map(|member| member.value).collect();
        assert_eq!(referrers, [0x33, 0x34, 0]);
        assert_eq!(map.next_free_index, 210);
        assert_eq!(map.free_list, [150, 151, FRAME as u16, SITE as u16]);
        let rows =
            parse_psm_space_map(&pkg.get_stream("/PSMspacemap/0x00006000").unwrap().data).unwrap();
        assert_eq!(rows.free_list, [(ROW & 0x1FFF) as u16]);
        assert_eq!(rows.next_free_index, 13);

        let chk = verify_package_index_consistency(&pkg).unwrap();
        assert!(chk.is_consistent(), "{chk:?}");

        // 图框已经没了，再拿一次什么都不动
        let before: Vec<(String, Vec<u8>)> = pkg
            .streams
            .iter()
            .map(|(path, stream)| (path.clone(), stream.data.clone()))
            .collect();
        assert_eq!(drop_template_frame(&mut pkg), Ok(0));
        let after: Vec<(String, Vec<u8>)> = pkg
            .streams
            .iter()
            .map(|(path, stream)| (path.clone(), stream.data.clone()))
            .collect();
        assert_eq!(before, after);
    }

    /// 图纸的对象表里没列着图框（种子和预想的不一样）：报错，一处都不改。
    #[test]
    fn a_frame_the_sheet_does_not_list_is_left_where_it_is() {
        let mut pkg = framed_seed(false);
        let before: Vec<(String, Vec<u8>)> = pkg
            .streams
            .iter()
            .map(|(path, stream)| (path.clone(), stream.data.clone()))
            .collect();
        let refused = drop_template_frame(&mut pkg);
        assert!(refused.is_err(), "{refused:?}");
        let after: Vec<(String, Vec<u8>)> = pkg
            .streams
            .iter()
            .map(|(path, stream)| (path.clone(), stream.data.clone()))
            .collect();
        assert_eq!(before, after);
    }

    /// 种子包里四个空白模板（A0 到 A3）：图框拿得掉，拿掉以后各项索引对得上，读图的一方读不出图框，
    /// 包里没有嵌着的图框文档，纸张还是模板的纸张；图纸上新对象的编号还从原来的地方起（空出来的编号
    /// 记在空闲表里，不挺上去），所以导出的对象编号不因为拿掉图框而变。
    #[test]
    #[ignore = "drops the border frame of the four blank W-New seeds in RefData~4~682.zip"]
    fn real_blank_seeds_lose_their_border_frame_cleanly() {
        let Ok(zip_path) = std::env::var("OCS_PID_SEED_ZIP") else {
            println!("未设置种子压缩包（OCS_PID_SEED_ZIP），跳过真实空白模板去图框的检查。");
            return;
        };
        let zip = std::path::Path::new(&zip_path);
        for (name, paper) in [
            ("A0-W-New.pid", (1.189, 0.841, 37)),
            ("A1-W-New.pid", (0.841, 0.594, 35)),
            ("A2-W-New.pid", (0.594, 0.42, 33)),
            ("A3-W-New.pid", (0.42, 0.297, 31)),
        ] {
            let mut pkg = load_seed_from_refdata_zip(zip, name).expect("load seed");
            let streams_before = pkg.streams.len();
            let first_new = SeedOidPool::from_seed(&pkg).next_graphic_oid();
            assert!(
                pid_parse::framed_page_dimensions_mm(&pkg.parsed).is_some(),
                "{name}"
            );
            assert_eq!(drop_template_frame(&mut pkg), Ok(1), "{name}");

            assert_eq!(
                SeedOidPool::from_seed(&pkg).next_graphic_oid(),
                first_new,
                "{name}"
            );
            assert!(
                pid_parse::framed_page_dimensions_mm(&pkg.parsed).is_none(),
                "{name}"
            );
            let chk = verify_package_index_consistency(&pkg).unwrap();
            assert!(chk.is_consistent(), "{name}: {chk:?}");
            assert!(
                pkg.streams
                    .keys()
                    .all(|path| path == "/JSitesList" || !path.starts_with("/JSite")),
                "{name}"
            );
            assert_eq!(listing(&pkg, "/Sheet6").iter().filter(|r| !r.1).count(), 0);
            let sites = parse_jsites_list(&pkg.get_stream("/JSitesList").unwrap().data).unwrap();
            assert!(sites.entries.is_empty(), "{name}");
            let cluster = &pkg.get_stream("/PSMcluster0").unwrap().data;
            let table = find_sheet_child_table(cluster, SHEET, |_| true).unwrap();
            assert!(table.children.is_empty(), "{name}");
            let stated = table.paper.expect("the sheet still states its paper");
            assert_eq!(
                (stated.width_m, stated.height_m, stated.size_code),
                paper,
                "{name}"
            );
            assert!(
                layer_counts(&pkg).iter().all(|(_, count)| *count == 0),
                "{name}"
            );
            println!(
                "{name}: streams {streams_before} -> {}, page read back {:?}",
                pkg.streams.len(),
                pid_parse::build_normalized_geometry(&pkg.parsed).page_dimensions_mm
            );
        }
    }
}
