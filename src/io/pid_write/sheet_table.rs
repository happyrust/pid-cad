//! 图纸的对象表。
//!
//! 根对象表（`/PSMcluster0`）里图纸那条记录（`JSheet`）列着图纸直接拥有的每一个对象：对象的编号、
//! 它在页面上的范围盒、笔宽的一半。SPPID 自己存的图里，这张表和图纸流里“父对象是图纸”的记录
//! 一一对应，重画时按这张表找要画的对象；写进图纸流的对象要记上父对象、登记进这张表。

use std::ops::Range;

use pid_parse::parsers::sheet_display_order::{
    decode_sheet_child_table, SHEET_CHILD_ENTRY_LEN, SHEET_CHILD_TABLE_AT,
};
use pid_parse::parsers::sheet_records::{parse_live_psm_header, SheetChain, PSM_TYPE_CODE_JSHEET};

/// 图纸记录的载荷里：范围盒的量程、子对象个数。
const RANGE_SCALE_AT: usize = 12;
const CHILD_COUNT_AT: usize = 24;
/// 没有范围的对象的范围盒。
const NO_RANGE: [i16; 4] = [i16::MAX, i16::MAX, i16::MIN, i16::MIN];
/// 符号条目的最后一个字。SPPID 存的图里符号多半是这个值，量程是 1 还是 2 都一样。
pub(super) const SYMBOL_ENTRY_WORD: u16 = 0x0021;

/// 页面上的范围 `(min_x, min_y, max_x, max_y)`，米。
pub(super) type Extent = (f64, f64, f64, f64);

/// 条目最后一个字怎么来。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum EntryPen {
    /// 线、折线：笔宽，米。条目里记的是半个笔宽合多少个范围盒单位，往上取整。
    Width(f64),
    /// 原样的一个字：文字是 0，符号是 [`SYMBOL_ENTRY_WORD`]，表里已有的条目照旧。
    Word(u16),
}

/// 一个条目的范围盒。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Reach {
    /// 表里已有的，按原来的量程存着的四个数。
    Stored([i16; 4]),
    /// 新登记的，米。
    Metres(Extent),
    /// 没有范围。
    Nowhere,
}

/// 一张图纸的对象表：读出来，登记新对象，写回去。
pub(super) struct SheetTable {
    cluster: Vec<u8>,
    /// 图纸记录在根对象表里的范围，连信封。
    record: Range<usize>,
    sheet_oid: u32,
    /// 记录载荷里表前面的部分和表后面的部分，原样留着：后面那段里写着图纸的纸张。
    head: Vec<u8>,
    tail: Vec<u8>,
    /// 表里原来的量程。
    scale: f64,
    children: Vec<(u32, Reach, EntryPen)>,
    added: usize,
}

impl SheetTable {
    /// 在根对象表里找这张图纸的记录。根对象表不是完整的记录链、或者里面没有这张图纸的记录时返回空，
    /// 写入时就不登记。
    pub(super) fn read(cluster: &[u8], sheet_oid: u32) -> Option<Self> {
        let walk = SheetChain::walk(cluster);
        if walk.stop.is_some() {
            return None;
        }
        for at in walk.starts {
            let Some(header) = parse_live_psm_header(cluster, at) else {
                continue;
            };
            if header.type_code != PSM_TYPE_CODE_JSHEET {
                continue;
            }
            let end = header.body_start + header.bytes_to_follow as usize;
            let payload = cluster.get(header.body_start..end)?;
            let Some(table) = decode_sheet_child_table(payload) else {
                continue;
            };
            if table.sheet_oid != sheet_oid {
                continue;
            }
            let entries_end = SHEET_CHILD_TABLE_AT + table.children.len() * SHEET_CHILD_ENTRY_LEN;
            let children = table
                .children
                .iter()
                .map(|child| {
                    let reach =
                        if child.range[0] > child.range[2] || child.range[1] > child.range[3] {
                            Reach::Nowhere
                        } else {
                            Reach::Stored(child.range)
                        };
                    (child.oid, reach, EntryPen::Word(child.flags))
                })
                .collect();
            return Some(Self {
                cluster: cluster.to_vec(),
                record: at..end,
                sheet_oid,
                head: payload[..SHEET_CHILD_TABLE_AT].to_vec(),
                tail: payload[entries_end..].to_vec(),
                scale: table.range_scale,
                children,
                added: 0,
            });
        }
        None
    }

    /// 图纸的编号：写进图纸流的记录拿它当父对象。
    pub(super) fn sheet_oid(&self) -> u32 {
        self.sheet_oid
    }

    /// 登记一个写进图纸流的对象，排在表尾：表的次序就是画的次序，新对象画在最上面。
    pub(super) fn add(&mut self, oid: u32, extent: Option<Extent>, pen: EntryPen) {
        let reach = match extent {
            Some(extent)
                if [extent.0, extent.1, extent.2, extent.3]
                    .iter()
                    .all(|v| v.is_finite()) =>
            {
                Reach::Metres(extent)
            }
            _ => Reach::Nowhere,
        };
        self.children.push((oid, reach, pen));
        self.added += 1;
    }

    /// 登记过新对象就返回新的根对象表；没登记返回空，根对象表不用动。
    pub(super) fn write(self) -> Option<Vec<u8>> {
        if self.added == 0 {
            return None;
        }
        let old_unit = self.scale / 32768.0;
        let metres = |reach: &Reach| -> Option<Extent> {
            match reach {
                Reach::Stored(range) => Some((
                    f64::from(range[0]) * old_unit,
                    f64::from(range[1]) * old_unit,
                    f64::from(range[2]) * old_unit,
                    f64::from(range[3]) * old_unit,
                )),
                Reach::Metres(extent) => Some(*extent),
                Reach::Nowhere => None,
            }
        };
        // 量程：范围盒最远的角离原点不到一米是 1，再远是 2（SPPID 存的图都是这样）
        let farthest = self
            .children
            .iter()
            .filter_map(|(_, reach, _)| metres(reach))
            .map(|e| e.0.abs().max(e.2.abs()).hypot(e.1.abs().max(e.3.abs())))
            .fold(0.0, f64::max);
        let scale = if farthest < 1.0 { 1.0 } else { 2.0 };
        let unit = scale / 32768.0;
        let cell = |metres: f64, up: bool| -> i16 {
            let units = metres / unit;
            // 往外取整，让出一点浮点误差，免得正好在格子上的数被推出一格
            let units = if up {
                (units - 1e-6).ceil()
            } else {
                (units + 1e-6).floor()
            };
            units.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
        };

        let mut payload = self.head.clone();
        payload[RANGE_SCALE_AT..RANGE_SCALE_AT + 8].copy_from_slice(&scale.to_le_bytes());
        let count = self.children.len() as u32;
        payload[CHILD_COUNT_AT..CHILD_COUNT_AT + 4].copy_from_slice(&count.to_le_bytes());
        for (oid, reach, pen) in &self.children {
            payload.extend_from_slice(&oid.to_le_bytes());
            let range = match reach {
                // 量程没变就原样写回去
                Reach::Stored(range) if scale == self.scale => *range,
                Reach::Nowhere => NO_RANGE,
                other => match metres(other) {
                    Some(e) => [
                        cell(e.0, false),
                        cell(e.1, false),
                        cell(e.2, true),
                        cell(e.3, true),
                    ],
                    None => NO_RANGE,
                },
            };
            for word in range {
                payload.extend_from_slice(&word.to_le_bytes());
            }
            let word = match pen {
                EntryPen::Width(width) => (width * 0.5 / unit).ceil().clamp(1.0, 255.0) as u16,
                EntryPen::Word(word) => *word,
            };
            payload.extend_from_slice(&word.to_le_bytes());
        }
        payload.extend_from_slice(&self.tail);

        let mut out = self.cluster[..self.record.start].to_vec();
        // 类型字原样，长度换新的
        out.extend_from_slice(&self.cluster[self.record.start..self.record.start + 2]);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out.extend_from_slice(&self.cluster[self.record.end..]);
        debug_assert_eq!(
            out.len(),
            self.cluster.len() + self.added * SHEET_CHILD_ENTRY_LEN
        );
        Some(out)
    }
}

/// 只有一张图纸记录的根对象表，测试用：图纸编号 6，量程 1，表里列着 `children`（编号、范围盒、最后一个字），
/// 纸张 420 × 297 毫米。
#[cfg(test)]
pub(super) fn sample_cluster(children: &[(u32, [i16; 4], u16)]) -> Vec<u8> {
    let mut payload = vec![0u8; SHEET_CHILD_TABLE_AT];
    payload[0..4].copy_from_slice(&6u32.to_le_bytes());
    payload[4..8].copy_from_slice(&4u32.to_le_bytes());
    payload[RANGE_SCALE_AT..RANGE_SCALE_AT + 8].copy_from_slice(&1.0f64.to_le_bytes());
    payload[CHILD_COUNT_AT..CHILD_COUNT_AT + 4]
        .copy_from_slice(&(children.len() as u32).to_le_bytes());
    for (oid, range, word) in children {
        payload.extend_from_slice(&oid.to_le_bytes());
        for cell in range {
            payload.extend_from_slice(&cell.to_le_bytes());
        }
        payload.extend_from_slice(&word.to_le_bytes());
    }
    // 表后面：9 个字节，图纸和分区的名字，再是 123 字节的固定部分，其中第 61 字节起是纸高、一个字、纸宽
    payload.extend_from_slice(&[0u8; 9]);
    for name in ["Sheet1", "Section1"] {
        payload.extend_from_slice(&(name.encode_utf16().count() as u16).to_le_bytes());
        for unit in name.encode_utf16() {
            payload.extend_from_slice(&unit.to_le_bytes());
        }
    }
    let mut fixed = vec![0u8; 123];
    fixed[61..69].copy_from_slice(&0.297f64.to_le_bytes());
    fixed[69..73].copy_from_slice(&31u32.to_le_bytes());
    fixed[73..81].copy_from_slice(&0.42f64.to_le_bytes());
    payload.extend_from_slice(&fixed);

    let mut cluster = 0x6C90_F544u32.to_le_bytes().to_vec();
    cluster.extend_from_slice(&1u32.to_le_bytes());
    cluster.extend_from_slice(&PSM_TYPE_CODE_JSHEET.to_le_bytes());
    cluster.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    cluster.extend_from_slice(&payload);
    cluster
}

#[cfg(test)]
mod tests {
    use super::*;
    use pid_parse::parsers::sheet_display_order::SheetChildTable;

    /// 模板那样的表：只列着图框（编号 0x51），范围比 A3 纸四周大 2 毫米。
    const FRAME: (u32, [i16; 4], u16) = (0x51, [-66, -66, 13827, 9797], 0);

    fn read_back(cluster: &[u8]) -> SheetChildTable {
        let walk = SheetChain::walk(cluster);
        assert!(walk.stop.is_none());
        let header = parse_live_psm_header(cluster, walk.starts[0]).unwrap();
        let end = header.body_start + header.bytes_to_follow as usize;
        assert_eq!(end, cluster.len());
        decode_sheet_child_table(&cluster[header.body_start..end]).unwrap()
    }

    #[test]
    fn a_new_object_is_listed_last_with_its_box_and_half_its_pen() {
        let mut table = SheetTable::read(&sample_cluster(&[FRAME]), 6).expect("图纸的表读得出来");
        assert_eq!(table.sheet_oid(), 6);
        // 一条 100 毫米长的横线，笔宽 0.35 毫米；一处字；一个没有范围的对象
        table.add(
            0x6100,
            Some((0.1, 0.05, 0.2, 0.05)),
            EntryPen::Width(0.00035),
        );
        table.add(0x6101, Some((0.1, 0.06, 0.12, 0.064)), EntryPen::Word(0));
        table.add(0x6102, None, EntryPen::Word(SYMBOL_ENTRY_WORD));
        let written = table.write().expect("登记了对象");

        let read = read_back(&written);
        assert_eq!(read.sheet_oid, 6);
        assert_eq!(read.range_scale, 1.0);
        let oids: Vec<u32> = read.children.iter().map(|child| child.oid).collect();
        assert_eq!(oids, [0x51, 0x6100, 0x6101, 0x6102]);
        // 原有的条目一个字节不动
        assert_eq!(
            (read.children[0].range, read.children[0].flags),
            (FRAME.1, 0)
        );
        // 范围盒的单位是 1/32768 米，往外取整；半个笔宽 0.175 毫米合 5.7 个单位，记 6
        assert_eq!(read.children[1].range, [3276, 1638, 6554, 1639]);
        assert_eq!(read.children[1].flags, 6);
        assert_eq!(read.children[2].flags, 0);
        assert_eq!(read.children[3].range, NO_RANGE);
        assert_eq!(read.children[3].flags, SYMBOL_ENTRY_WORD);
        // 表后面的纸张还在
        let paper = read.paper.expect("纸张还在");
        assert_eq!(
            (paper.width_m, paper.height_m, paper.size_code),
            (0.42, 0.297, 31)
        );
    }

    #[test]
    fn the_scale_doubles_once_an_object_reaches_a_metre_out() {
        let mut table = SheetTable::read(&sample_cluster(&[FRAME]), 6).unwrap();
        table.add(0x6100, Some((0.9, 0.5, 1.1, 0.5)), EntryPen::Width(0.00035));
        let read = read_back(&table.write().unwrap());
        assert_eq!(read.range_scale, 2.0);
        // 单位大了一倍：原有的范围盒数字减半（往外取整），半个笔宽合 2.9 个单位，记 3
        assert_eq!(read.children[0].range, [-33, -33, 6914, 4899]);
        assert_eq!(read.children[1].range, [14745, 8192, 18023, 8192]);
        assert_eq!(read.children[1].flags, 3);
    }

    #[test]
    fn nothing_listed_leaves_the_cluster_alone_and_a_cluster_without_the_sheet_is_not_read() {
        let cluster = sample_cluster(&[FRAME]);
        assert!(SheetTable::read(&cluster, 6).unwrap().write().is_none());
        assert!(SheetTable::read(&cluster, 7).is_none());
        assert!(SheetTable::read(b"not a chain", 6).is_none());
    }
}
