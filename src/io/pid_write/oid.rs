//! Persistent-ID (`GraphicOID`) allocator and sheet-layer target resolver
//! initialized from a seed `PidPackage` (`L5-5` / `#129`).
//!
//! 编号 8192 个一段，每一段归一张表用，簇表（`/PSMclustertable`）里记着哪张表用哪几段。SPPID 自己存的图里，
//! 图纸上的对象和根对象表（`PSMcluster0`）共用根对象表名下的段（第 0 段，满了再开新的），属性行用属性表
//! （`Unclustered Dynamic Attributes`）自己的段，样式用样式表的段，互不混用。新对象照这个规矩编号。

use std::collections::BTreeSet;

use pid_parse::parsers::cluster_header::decode_psm_cluster0_body_records;
use pid_parse::parsers::sheet_records::{parse_live_psm_header, SheetChain};
use pid_parse::PidPackage;

/// Primary top-level sheet stream path and resolved `JSheetLayer` OIDs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetLayerTargets {
    pub sheet_stream_path: String,
    pub default_layer_oid: u32,
    pub labels_layer_oid: u32,
}

/// Storage-scoped persistent-ID pool avoiding collisions with all OIDs already
/// present in a seed `.pid` package.
#[derive(Debug, Clone)]
pub struct SeedOidPool {
    next_oid: u32,
    used_oids: BTreeSet<u32>,
    targets: SheetLayerTargets,
    /// 图纸上的对象用的编号段：簇表里根对象表名下登记的那几段。种子里没有簇表（读不出来）时为空，
    /// 新对象就排在所有用过的编号后面。
    graphic_segments: Option<Vec<u32>>,
    /// 属性行用的编号段：簇表里属性表名下登记的第一段。没有时属性行和图纸上的对象一起排。
    attribute_segment: Option<u32>,
}

/// 根对象表和属性表在簇表里的名字。
const ROOT_CLUSTER_NAME: &str = "PSMcluster0";
const ATTRIBUTE_CLUSTER_NAME: &str = "Unclustered Dynamic Attributes";

/// 簇表（`/PSMclustertable`）里名字是 `name` 的那张表名下登记的编号段。
///
/// 表头 12 字节：`clst`、表的个数、一个字。每张表一条：名字的字节数（UTF-16，连结尾的零）、三个字节、
/// 段的个数、各段的编号，然后是名字。模板里根对象表名下是第 0 段，SPPID 存的大图里是 0、4、5、6 段；
/// 属性表名下是第 3 段；图纸流（`Sheet6`）名下没有段，它的对象用根对象表的。
/// 表不是这个样子、或者里面没有这个名字时返回空。
pub(super) fn cluster_segments(table: &[u8], name: &str) -> Option<Vec<u32>> {
    let word = |at: usize| -> Option<u32> {
        let bytes = table.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    if table.get(..4)? != b"clst" {
        return None;
    }
    let count = word(4)?;
    let mut at = 12usize;
    for _ in 0..count {
        let name_len = usize::try_from(word(at)?).ok()?;
        let segments = usize::try_from(word(at.checked_add(7)?)?).ok()?;
        let segments_at = at.checked_add(11)?;
        let name_at = segments_at.checked_add(segments.checked_mul(4)?)?;
        let raw = table.get(name_at..name_at.checked_add(name_len)?)?;
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect();
        if String::from_utf16(&units).is_ok_and(|found| found == name) {
            return (0..segments)
                .map(|index| word(segments_at + 4 * index))
                .collect();
        }
        at = name_at + name_len;
    }
    None
}

/// 图纸上的对象用的编号段：簇表里根对象表名下登记的那几段。没有簇表、读不出来、或者名下没有段时返回空。
pub fn sheet_oid_segments(pkg: &PidPackage) -> Option<Vec<u32>> {
    let table = pkg.get_stream("/PSMclustertable")?;
    cluster_segments(&table.data, ROOT_CLUSTER_NAME).filter(|segments| !segments.is_empty())
}

/// 属性行用的编号段：簇表里属性表名下登记的那几段。没有簇表、读不出来、或者名下没有段时返回空。
pub fn attribute_oid_segments(pkg: &PidPackage) -> Option<Vec<u32>> {
    let table = pkg.get_stream("/PSMclustertable")?;
    cluster_segments(&table.data, ATTRIBUTE_CLUSTER_NAME).filter(|segments| !segments.is_empty())
}

fn collect_chain_oids(data: &[u8], out: &mut BTreeSet<u32>) {
    for at in SheetChain::walk(data).starts {
        if let Some(hdr) = parse_live_psm_header(data, at) {
            if let Some(b) = data.get(hdr.body_start..hdr.body_start + 4) {
                let oid = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                if oid > 0 {
                    out.insert(oid);
                }
            }
        }
    }
}

fn parse_segment_num_from_spacemap_path(path: &str) -> Option<u32> {
    let rest = path.strip_prefix("/PSMspacemap/0x")?;
    let raw = u32::from_str_radix(rest, 16).ok()?;
    Some(raw >> 13)
}

impl SeedOidPool {
    /// Inspect `seed` to collect all existing top-level OIDs, `PSMspacemap`
    /// watermarks, `JSite<id>` numbers, and `Default` / `Labels` layer OIDs.
    pub fn from_seed(seed: &PidPackage) -> Self {
        let mut used_oids: BTreeSet<u32> = BTreeSet::new();
        let mut watermark: u32 = 32;

        // 1. Existing PSMroots ids
        if let Some(ref roots) = seed.parsed.psm_roots {
            for r in &roots.entries {
                if r.id > 0 {
                    used_oids.insert(r.id);
                    watermark = watermark.max(r.id.saturating_add(1));
                }
            }
        }

        // 2. Top-level PSMspacemap segments (`/PSMspacemap/0x...`)
        let mut next_free_in: std::collections::BTreeMap<u32, u32> =
            std::collections::BTreeMap::new();
        for (sm_path, sm) in &seed.parsed.psm_space_maps {
            if let Some(seg) = parse_segment_num_from_spacemap_path(sm_path) {
                next_free_in.insert(seg, u32::from(sm.next_free_index));
                let free_set: BTreeSet<u16> = sm.free_list.iter().copied().collect();
                for idx in 1..sm.next_free_index {
                    if !free_set.contains(&idx) {
                        let oid = (seg << 13) | u32::from(idx);
                        used_oids.insert(oid);
                    }
                }
                let next_in_seg = (seg << 13) | u32::from(sm.next_free_index);
                watermark = watermark.max(next_in_seg);
                for entry in &sm.entries {
                    let oid = (seg << 13) | u32::from(entry.index);
                    used_oids.insert(oid);
                }
            }
        }

        // 3. Top-level JSite<id> storages
        for js in &seed.parsed.jsites {
            if let Some(num_str) = js.name.strip_prefix("JSite") {
                if let Ok(site_id) = num_str.parse::<u32>() {
                    if site_id > 0 {
                        used_oids.insert(site_id);
                        watermark = watermark.max(site_id.saturating_add(1));
                    }
                }
            }
        }

        // 4. Top-level record chains (`/Sheet*`, `/Unclustered Dynamic Attributes`, `/PSMcluster0`)
        let mut sheet_stream_path: Option<String> = None;
        for (path, raw) in &seed.streams {
            let trimmed = path.trim_start_matches('/');
            if trimmed.contains('/') {
                continue;
            }
            if trimmed.starts_with("Sheet") {
                if sheet_stream_path.is_none() {
                    sheet_stream_path = Some(path.clone());
                }
                collect_chain_oids(&raw.data, &mut used_oids);
            } else if trimmed == "Unclustered Dynamic Attributes" {
                collect_chain_oids(&raw.data, &mut used_oids);
            } else if trimmed == "PSMcluster0" {
                for rec in decode_psm_cluster0_body_records(&raw.data) {
                    if rec.raw_payload.len() >= 4 {
                        let oid = u32::from_le_bytes([
                            rec.raw_payload[0],
                            rec.raw_payload[1],
                            rec.raw_payload[2],
                            rec.raw_payload[3],
                        ]);
                        if oid > 0 {
                            used_oids.insert(oid);
                        }
                    }
                }
            }
        }

        if let Some(&max_used) = used_oids.iter().max() {
            watermark = watermark.max(max_used.saturating_add(1));
        }

        // 4b. 编号段：图纸上的新对象排在根对象表的段里已用编号的后面，属性行排在属性表自己的段里
        let graphic_segments = sheet_oid_segments(seed);
        let attribute_segment = attribute_oid_segments(seed)
            .and_then(|segments| segments.first().copied())
            .filter(|segment| {
                graphic_segments
                    .as_ref()
                    .is_some_and(|graphic| !graphic.contains(segment))
            });
        if let Some(segment) = graphic_segments.as_ref().and_then(|list| list.last()) {
            // 接在这一段发过的编号后面：编号索引记的“下一个空编号”，和用过的最大编号加一，取大的。
            // 前面空出来的编号（空闲表里的）不重用。这一段用到头了就落在下一段的开头，取编号时报满
            let after_used = used_oids
                .iter()
                .filter(|oid| **oid >> 13 == *segment)
                .map(|oid| oid & 0x1FFF)
                .max()
                .map_or(1, |max| max + 1);
            let next_index = after_used.max(next_free_in.get(segment).copied().unwrap_or(1));
            watermark = (segment << 13).saturating_add(next_index);
        }

        // 5. Resolve Default and Labels layer OIDs on root `/`
        let mut default_layer_oid = 8u32;
        let mut labels_layer_oid = 12u32;
        if let Some(root_layers) = seed.parsed.sheet_layers.get("/") {
            if let Some(dl) = root_layers.iter().find(|l| l.name == "Default") {
                default_layer_oid = dl.oid;
            } else if let Some(first) = root_layers.first() {
                default_layer_oid = first.oid;
            }
            if let Some(ll) = root_layers
                .iter()
                .find(|l| l.name == "Labels" || l.name == "Label")
            {
                labels_layer_oid = ll.oid;
            } else {
                labels_layer_oid = default_layer_oid;
            }
        }

        Self {
            next_oid: watermark.max(100),
            used_oids,
            targets: SheetLayerTargets {
                sheet_stream_path: sheet_stream_path.unwrap_or_else(|| "/Sheet6".to_string()),
                default_layer_oid,
                labels_layer_oid,
            },
            graphic_segments,
            attribute_segment,
        }
    }

    /// 图纸上下一个新对象的编号：图纸的编号段里，排在已经用过的编号后面。
    pub fn next_graphic_oid(&self) -> u32 {
        self.next_oid
    }

    /// 属性行是不是另有自己的编号段，不占图纸上对象的编号。
    pub fn attributes_have_own_segment(&self) -> bool {
        self.attribute_segment.is_some()
    }

    /// 这个编号在不在图纸的编号段里。种子里没有簇表时不分段，都算在。
    fn is_graphic_oid(&self, oid: u32) -> bool {
        self.graphic_segments
            .as_ref()
            .is_none_or(|segments| segments.contains(&(oid >> 13)))
    }

    pub fn targets(&self) -> &SheetLayerTargets {
        &self.targets
    }

    pub fn is_used(&self, oid: u32) -> bool {
        self.used_oids.contains(&oid)
    }

    pub fn used_oids(&self) -> &BTreeSet<u32> {
        &self.used_oids
    }

    /// Count the consecutive segments the allocator can actually reach.
    /// Gaps below the watermark stay reserved, even when the space map calls them free.
    fn graphic_room(&self) -> usize {
        let next = self.next_oid;
        let end = if let Some(segments) = &self.graphic_segments {
            let mut last = next >> 13;
            if !segments.contains(&last) {
                return 0;
            }
            while last < (u32::MAX >> 13) && segments.contains(&(last + 1)) {
                last += 1;
            }
            (last << 13) | 0x1fff
        } else {
            u32::MAX
        };
        let start = next.max((next & !0x1fff) + 1);
        let heads = (end >> 13) - (start >> 13);
        let occupied = self
            .used_oids
            .range(start..=end)
            .filter(|&&id| id & 0x1fff != 0)
            .count();
        ((end - start - heads) as usize + 1).saturating_sub(occupied)
    }

    pub(crate) fn check_capacity(&self, graphics: usize, attributes: usize) -> Result<(), String> {
        let room = self.graphic_room();
        let need = if self.attribute_segment.is_some() {
            graphics
        } else {
            graphics.saturating_add(attributes)
        };
        if need > room {
            return Err(format!(
                "图形编号容量不足，请先分幅。图形需要 {graphics}，属性需要 {attributes}，图纸段 {:?} 可用 {room}，起始编号 {}",
                self.graphic_segments.as_deref().unwrap_or_default(), self.next_oid
            ));
        }
        if let Some(segment) = self.attribute_segment {
            let room = 8191usize.saturating_sub(usize::from(
                self.max_allocated_in_segment(segment).unwrap_or_default(),
            ));
            if attributes > room {
                return Err(format!(
                    "属性编号容量不足，请先分幅。需要 {attributes}，属性段 {segment} 可用 {room}"
                ));
            }
        }
        Ok(())
    }

    /// Honor preferred IDs in addition to the ordinary sequential budget.
    /// A repeated or occupied preference falls back to a fresh ID in alloc_oid.
    pub(super) fn check_preferred_capacity(
        &self,
        graphics: impl IntoIterator<Item = Option<u32>>,
        attributes: usize,
    ) -> Result<(), String> {
        let graphics: Vec<_> = graphics.into_iter().collect();
        let mut trial = self.clone();
        if let Some(highest) = graphics.iter().flatten().max() {
            trial.advance_watermark_past(*highest);
        }
        let mut automatic = 0;
        for (i, preferred) in graphics.iter().enumerate() {
            if preferred.is_none() {
                automatic += 1;
                continue;
            }
            trial.alloc_oid(*preferred).map_err(|why| {
                format!(
                    "图形 OID 容量预检失败（第 {}/{} 个，属性行 {}）。请按已核图幅拆分并重新导出。{}",
                    i + 1, graphics.len(), attributes, why
                )
            })?;
        }
        trial.check_capacity(automatic, attributes)
    }

    /// Advance `next_oid` strictly past `max_preferred` so subsequent `alloc_oid(None)`
    /// calls (e.g. cloned `JSite` IDs or auxiliary labels) cannot collide with caller-supplied
    /// `Some(preferred_oid)` values processed later in the same batch (`#139`).
    pub fn advance_watermark_past(&mut self, max_preferred: u32) {
        let target = max_preferred.saturating_add(1);
        if target > self.next_oid {
            self.next_oid = target;
        }
    }

    /// 图纸上的对象取一个编号：给了想要的编号、它又没被用过就用它，否则接着往后排（跳过每段的第 0 个）。
    ///
    /// 种子有簇表时编号只落在图纸的编号段里：想要的编号不在这几段里、或者这一段排满了，返回错误，
    /// 不往别的表的段里排。
    pub fn alloc_oid(&mut self, preferred: Option<u32>) -> Result<u32, String> {
        if let Some(p) = preferred {
            if p > 0 && (p & 0x1FFF) != 0 && !self.used_oids.contains(&p) {
                if !self.is_graphic_oid(p) {
                    return Err(format!(
                        "preferred oid {p} (segment {}) is outside the sheet's oid segments {:?}",
                        p >> 13,
                        self.graphic_segments.as_deref().unwrap_or(&[])
                    ));
                }
                self.used_oids.insert(p);
                if p >= self.next_oid {
                    self.next_oid = p.saturating_add(1);
                }
                return Ok(p);
            }
        }
        loop {
            if !self.is_graphic_oid(self.next_oid) {
                return Err(format!(
                    "the sheet's oid segment is full: no oid left before {} for another object",
                    self.next_oid
                ));
            }
            if self.next_oid > 0
                && (self.next_oid & 0x1FFF) != 0
                && self.used_oids.insert(self.next_oid)
            {
                let out = self.next_oid;
                self.next_oid = self.next_oid.saturating_add(1);
                return Ok(out);
            }
            self.next_oid = self
                .next_oid
                .checked_add(1)
                .ok_or("图纸 OID 已到编号上限")?;
        }
    }

    /// 属性行取一个编号：属性表有自己的编号段时在那一段里接着排，段满了返回错误；没有就和图纸上的对象一起排。
    pub fn alloc_attribute_oid(&mut self) -> Result<u32, String> {
        match self.attribute_segment {
            Some(segment) => self.alloc_in_segment(segment).ok_or_else(|| {
                format!("the attribute rows' oid segment {segment} is full: no oid left for another row")
            }),
            None => self.alloc_oid(None),
        }
    }

    /// 在指定的段里取下一个没用过的编号，接在这一段已用的最大编号后面；段满了返回空。
    /// 样式对象要落在样式表自己的那一段里，不能跟着图形对象的编号往后排。
    pub fn alloc_in_segment(&mut self, segment: u32) -> Option<u32> {
        let next = self
            .max_allocated_in_segment(segment)
            .map_or(1, |max| u32::from(max) + 1);
        (next..0x2000)
            .map(|index| (segment << 13) | index)
            .find(|oid| self.used_oids.insert(*oid))
    }

    pub fn max_allocated_in_segment(&self, segment: u32) -> Option<u16> {
        let first = segment << 13;
        self.used_oids
            .range(first..=(first | 0x1fff))
            .next_back()
            .map(|id| (id & 0x1fff) as u16)
    }
}

/// 一张簇表，测试用：每张表的名字和它名下的编号段。
#[cfg(test)]
pub(super) fn sample_cluster_table(clusters: &[(&str, &[u32])]) -> Vec<u8> {
    let mut table = b"clst".to_vec();
    table.extend_from_slice(&(clusters.len() as u32).to_le_bytes());
    table.extend_from_slice(&0x10u32.to_le_bytes());
    for (index, (name, segments)) in clusters.iter().enumerate() {
        let units: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        table.extend_from_slice(&((units.len() * 2) as u32).to_le_bytes());
        table.extend_from_slice(&[1, index as u8, 0]);
        table.extend_from_slice(&(segments.len() as u32).to_le_bytes());
        for segment in *segments {
            table.extend_from_slice(&segment.to_le_bytes());
        }
        for unit in units {
            table.extend_from_slice(&unit.to_le_bytes());
        }
    }
    table
}

/// 模板那样的簇表：根对象表用第 0 段，样式表第 1 段，属性定义第 2 段，图纸流没有自己的段，属性表第 3 段。
#[cfg(test)]
pub(super) fn template_cluster_table() -> Vec<u8> {
    sample_cluster_table(&[
        ("PSMcluster0", &[0]),
        ("StyleCluster", &[1]),
        ("Dynamic Attributes Metadata", &[2]),
        ("Sheet6", &[]),
        ("Unclustered Dynamic Attributes", &[3]),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use pid_parse::{PidDocument, PidWriter, RawStream, WritePlan};
    use std::collections::BTreeMap;

    /// 一段编号索引：没有条目，下一个空编号是 `next`，`free` 是前面空着的编号。
    fn segment_map(next: u16, free: &[u16]) -> Vec<u8> {
        let mut map = 0x6765_7374u32.to_le_bytes().to_vec();
        map.extend_from_slice(&0u16.to_le_bytes());
        map.extend_from_slice(&4u16.to_le_bytes());
        map.extend_from_slice(&next.to_le_bytes());
        map.extend_from_slice(&(free.len() as u16).to_le_bytes());
        for index in free {
            map.extend_from_slice(&index.to_le_bytes());
        }
        map
    }

    /// 一个种子：第 0 段发到 186（其中 150–186 又空出来了），第 3 段用到 12。`table` 是它的簇表，没有就不带。
    fn seed(table: Option<Vec<u8>>) -> PidPackage {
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
        let mut empty_chain = 0x6C90_F544u32.to_le_bytes().to_vec();
        empty_chain.extend_from_slice(&0u32.to_le_bytes());
        put("/Sheet6", empty_chain.clone());
        put("/Unclustered Dynamic Attributes", empty_chain);
        let free: Vec<u16> = (150..=186).collect();
        put("/PSMspacemap/0x00000000", segment_map(187, &free));
        put("/PSMspacemap/0x00006000", segment_map(13, &[]));
        if let Some(table) = table {
            put("/PSMclustertable", table);
        }
        let raw = PidPackage::new(None, streams, PidDocument::default());
        let bytes = PidWriter::write_to_bytes(&raw, &WritePlan::default()).unwrap();
        PidPackage::from_bytes(&bytes).unwrap()
    }

    #[test]
    fn the_cluster_table_names_the_segments_each_table_numbers_its_objects_in() {
        let template = template_cluster_table();
        assert_eq!(cluster_segments(&template, "PSMcluster0"), Some(vec![0]));
        assert_eq!(cluster_segments(&template, "StyleCluster"), Some(vec![1]));
        assert_eq!(cluster_segments(&template, "Sheet6"), Some(vec![]));
        assert_eq!(
            cluster_segments(&template, "Unclustered Dynamic Attributes"),
            Some(vec![3])
        );
        assert_eq!(cluster_segments(&template, "Sheet7"), None);

        // SPPID 存的大图：根对象表的第 0 段满了以后又开了 4、5、6 三段
        let grown = sample_cluster_table(&[
            ("PSMcluster0", &[0, 4, 5, 6]),
            ("StyleCluster", &[1]),
            ("Unclustered Dynamic Attributes", &[3]),
        ]);
        assert_eq!(
            cluster_segments(&grown, "PSMcluster0"),
            Some(vec![0, 4, 5, 6])
        );
        assert_eq!(
            cluster_segments(&grown, "Unclustered Dynamic Attributes"),
            Some(vec![3])
        );

        // 不是簇表、或者截断了的，读不出来
        assert_eq!(cluster_segments(b"not a table", "PSMcluster0"), None);
        assert_eq!(
            cluster_segments(&template[..40], "Unclustered Dynamic Attributes"),
            None
        );
    }

    #[test]
    fn what_goes_on_the_sheet_is_numbered_in_the_sheets_segment_and_a_row_in_the_rows() {
        let mut pool = SeedOidPool::from_seed(&seed(Some(template_cluster_table())));
        // 图纸上的新对象接在第 0 段发过的编号后面：不跟在第 3 段的属性行后面，也不重用前面空出来的 150–186
        assert_eq!(pool.next_graphic_oid(), 187);
        assert!(pool.attributes_have_own_segment());
        assert_eq!(pool.alloc_oid(None), Ok(187));
        assert_eq!(pool.alloc_oid(Some(200)), Ok(200));
        assert_eq!(pool.alloc_oid(None), Ok(201));
        // 属性行接在第 3 段用过的编号后面
        assert_eq!(pool.alloc_attribute_oid(), Ok(0x600D));
        assert_eq!(pool.alloc_attribute_oid(), Ok(0x600E));
        assert_eq!(pool.alloc_oid(None), Ok(202));
        // 想要的编号不在图纸的编号段里，不给
        assert!(pool.alloc_oid(Some(0x6100)).is_err());
        assert!(pool.alloc_oid(Some(0x2005)).is_err());
        // 用过的编号不重用，改排到后面
        assert_eq!(pool.alloc_oid(Some(187)), Ok(203));
    }

    #[test]
    fn a_full_segment_is_an_error_and_not_a_number_from_another_tables_segment() {
        let mut pool = SeedOidPool::from_seed(&seed(Some(template_cluster_table())));
        assert_eq!(pool.alloc_oid(Some(0x1FFE)), Ok(0x1FFE));
        assert_eq!(pool.alloc_oid(None), Ok(0x1FFF));
        let full = pool.alloc_oid(None);
        assert!(full.is_err(), "{full:?}");
        // 属性行有自己的段，不受影响
        assert_eq!(pool.alloc_attribute_oid(), Ok(0x600D));
    }

    #[test]
    fn recovery_budget_respects_segment_end_and_seed_occupancy() {
        let mut pool = SeedOidPool {
            next_oid: 0x1ffe,
            used_oids: BTreeSet::from([0x1ffd, 0x6001]),
            targets: SheetLayerTargets {
                sheet_stream_path: "/Sheet6".into(),
                default_layer_oid: 8,
                labels_layer_oid: 12,
            },
            graphic_segments: Some(vec![0]),
            attribute_segment: Some(3),
        };
        let used = pool.used_oids.clone();
        assert!(pool
            .check_preferred_capacity([Some(0x1ffe), None], 1)
            .is_ok());
        assert!(pool
            .check_preferred_capacity([Some(0x1ffe), None, None], 1)
            .is_err());
        assert!(pool.check_preferred_capacity([Some(0x2001)], 0).is_err());
        assert!(pool
            .check_preferred_capacity([Some(0x1ffd), Some(0x1ffe), None], 0)
            .is_err());
        assert_eq!(pool.next_oid, 0x1ffe);
        assert_eq!(pool.used_oids, used);
        pool.used_oids.insert(0x7ffe);
        assert!(pool.check_preferred_capacity([], 1).is_ok());
        assert!(pool.check_preferred_capacity([], 2).is_err());
        pool.attribute_segment = None;
        assert!(pool.check_preferred_capacity([None], 1).is_ok());
        assert!(pool.check_preferred_capacity([None], 2).is_err());
        pool.next_oid = u32::MAX;
        pool.graphic_segments = None;
        pool.used_oids.insert(u32::MAX);
        assert!(pool.check_preferred_capacity([None], 0).is_err());
    }

    #[test]
    fn preflight_respects_segment_heads_and_separate_attribute_storage() {
        let mut pool = SeedOidPool::from_seed(&seed(Some(template_cluster_table())));
        assert_eq!(pool.graphic_room(), 8192 - 187);
        pool.next_oid = 8190;
        pool.used_oids.insert(0x7ffe);
        assert!(pool.check_capacity(2, 1).is_ok());
        assert!(pool.check_capacity(3, 1).is_err());
        assert!(pool.check_capacity(1, 2).is_err());
        pool.next_oid = 8192;
        assert!(pool.check_capacity(1, 0).is_err());
        pool.next_oid = 0;
        pool.used_oids = BTreeSet::from([42, 8193, 16382]);
        assert!(pool.check_capacity(8190, 0).is_ok());
        assert!(pool.check_capacity(8191, 0).is_err());
        pool.graphic_segments = Some(vec![0, 1]);
        pool.next_oid = 8191;
        assert!(pool.check_capacity(8190, 0).is_ok());
        assert!(pool.check_capacity(8191, 0).is_err());
    }

    #[test]
    fn full_last_u32_segment_has_no_wrapped_ids() {
        let last = u32::MAX >> 13;
        let mut pkg = seed(Some(sample_cluster_table(&[("PSMcluster0", &[last])])));
        pkg.replace_stream("/PSMspacemap/0xffffe000", segment_map(8192, &[]));
        let bytes = PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap();
        let mut pool = SeedOidPool::from_seed(&PidPackage::from_bytes(&bytes).unwrap());
        assert_eq!(pool.next_graphic_oid(), u32::MAX);
        assert_eq!(pool.graphic_room(), 0);
        assert!(pool.alloc_oid(None).is_err());
    }

    #[test]
    fn a_seed_without_a_cluster_table_numbers_everything_after_what_it_holds() {
        let mut pool = SeedOidPool::from_seed(&seed(None));
        // 没有簇表可依：新对象和属性行都排在所有用过的编号后面
        assert_eq!(pool.next_graphic_oid(), 0x600D);
        assert!(!pool.attributes_have_own_segment());
        assert_eq!(pool.alloc_oid(None), Ok(0x600D));
        assert_eq!(pool.alloc_attribute_oid(), Ok(0x600E));
        assert_eq!(pool.alloc_oid(Some(150)), Ok(150));
    }
}
