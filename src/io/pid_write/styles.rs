//! 图纸样式表（`/StyleCluster`）里的文字样式。
//!
//! 写进图里的字要照原图的字高、字体和字宽；模板只带 Normal 一种文字样式，别的样子得往
//! 样式表里添。格式照 SPPID 自己存的图纸：字符样式（`JStyleTextChar`）记字体、字高、字宽；
//! 段落样式（`JStyleTextPara`）记对齐并指向一个字符样式，文字记录引用的是段落样式；每个
//! 样式在样式名字表（`JStyleLibrarian`）里有一条，图纸自己建的样式名字是空的，记着它从
//! 哪个样式改来、被引用了几次。
//!
//! 线也一样：模板只带 Normal 一种线样式（0.35 毫米的黑实线）。原图的线有粗有细、有虚有实，照 SPPID
//! 自己存的图纸的做法，给每种样子添一个盖在 Normal 上的覆盖样式（`JStyleOverride`）：记着它改了线宽、
//! 颜色、虚线里的哪几项、改成什么。虚线的图案另记在虚线样式（`JStyleSimpleDashType`）里，覆盖样式指向它。

use std::collections::BTreeMap;
use std::ops::Range;

use pid_parse::parsers::sheet_records::{
    parse_live_psm_header, SheetChain, PSM_TYPE_CODE_JSTYLE_OVERRIDE,
};
use pid_parse::style_link::{
    DocumentStyleTable, BASE_OBJECT_REFERENCE_OFFSET, DASH_FIT_RATIO_OFFSET,
    DASH_SEGMENT_COUNT_OFFSET, MAX_DASH_SEGMENTS, OVERRIDE_COLOUR_OFFSET,
    OVERRIDE_DASH_REFERENCE_OFFSET, OVERRIDE_MASK_OFFSET, OVERRIDE_STATES_COLOUR,
    OVERRIDE_STATES_DASH, OVERRIDE_STATES_WIDTH, OVERRIDE_WIDTH_OFFSET,
    PSM_TYPE_CODE_JSTYLE_LIBRARIAN, PSM_TYPE_CODE_JSTYLE_SIMPLE_DASH_TYPE,
    PSM_TYPE_CODE_JSTYLE_SIMPLE_LINE, PSM_TYPE_CODE_JSTYLE_TEXT_CHAR,
    PSM_TYPE_CODE_JSTYLE_TEXT_PARA, SIMPLE_LINE_COLOUR_OFFSET, SIMPLE_LINE_WIDTH_OFFSET,
    STYLE_ID_OFFSET, TEXT_CHAR_FONT_NAME_COUNT_OFFSET, TEXT_CHAR_FONT_NAME_OFFSET,
    TEXT_CHAR_HEIGHT_OFFSET, TEXT_CHAR_WIDTH_OFFSET, TEXT_PARA_CHAR_REFERENCE_OFFSET,
    TEXT_PARA_HORIZONTAL_ALIGNMENT_OFFSET,
};

use super::records::TextAnchor;

const CHAIN_MAGIC: u32 = 0x6C90_F544;
/// 记录的信封：类型字 2 字节、载荷长度 4 字节。
const ENVELOPE: usize = 6;
/// 字符样式里“和 Normal 比改了什么”的标志字，和其中认得的两位：字体、字高。
const CHAR_CHANGED_AT: usize = 26;
const CHAR_CHANGED_FONT: u32 = 0x10;
const CHAR_CHANGED_HEIGHT: u32 = 0x02;
/// 字符样式的语言：英文 0x0409，中文字体用 0x0804。
const CHAR_LANGUAGE_AT: usize = 30;
const LANGUAGE_ENGLISH: u16 = 0x0409;
const LANGUAGE_CHINESE: u16 = 0x0804;
/// 段落样式里“和 Normal 比改了什么”的标志字，和其中认得的两位：字符样式、对齐。
const PARA_CHANGED_AT: usize = 30;
const PARA_CHANGED_CHAR_STYLE: u16 = 0x0200;
const PARA_CHANGED_ALIGNMENT: u16 = 0x0001;
/// 段落样式的载荷至少这么长，改得到对齐和字符样式编号。
const PARA_LEAST_LEN: usize = TEXT_PARA_CHAR_REFERENCE_OFFSET + 4;
/// 样式名字表：载荷从这里起是调色板个数，每个调色板 40 字节，开头 16 字节是它管的样式族。
const LIBRARIAN_BODY_AT: usize = 12;
const LIBRARIAN_PALETTE_LEN: usize = 40;
/// 字符样式、段落样式两个族在调色板里的标识。
const CHAR_PALETTE: [u8; 16] = [
    0x22, 0xE4, 0x6F, 0x60, 0x25, 0x00, 0xD0, 0x11, 0xA1, 0xE1, 0x08, 0x00, 0x36, 0xA1, 0xCF, 0x02,
];
const PARA_PALETTE: [u8; 16] = [
    0x23, 0xE4, 0x6F, 0x60, 0x25, 0x00, 0xD0, 0x11, 0xA1, 0xE1, 0x08, 0x00, 0x36, 0xA1, 0xCF, 0x02,
];
/// 名字表里一条名字或路径最多这么多个字符，超过就不是名字表了。
const LIBRARIAN_STRING_MAX: u32 = 1024;
/// 字体名最长这么多个字符（Windows 的字体名上限）。
const FONT_NAME_MAX: usize = 31;
/// 字高的范围，毫米。读图的一方不认这个范围以外的字高。
pub const TEXT_HEIGHT_MIN_MM: f64 = 0.5;
pub const TEXT_HEIGHT_MAX_MM: f64 = 20.0;
/// 线样式、虚线样式两个族在调色板里的标识。覆盖样式登记在它盖的那个样式的族下。
const LINE_PALETTE: [u8; 16] = [
    0x20, 0xE4, 0x6F, 0x60, 0x25, 0x00, 0xD0, 0x11, 0xA1, 0xE1, 0x08, 0x00, 0x36, 0xA1, 0xCF, 0x02,
];
const DASH_PALETTE: [u8; 16] = [
    0x30, 0xC0, 0xAD, 0x93, 0xB6, 0x0C, 0xD0, 0x11, 0xB2, 0x9B, 0x08, 0x00, 0x36, 0x22, 0xD7, 0x02,
];
/// 覆盖样式的载荷长度，和里面一个记“盖的是线”的字：SPPID 自己存的图里，盖线样式的都是 4。
const OVERRIDE_LEN: usize = 90;
const OVERRIDE_KIND_AT: usize = 26;
const OVERRIDE_KIND_LINE: u32 = 4;
/// 样式记录里编号前面那个字，模板和 SPPID 自己存的图里都是 1。
const STYLE_WORD_AT: usize = 12;
/// 虚线样式里一个总是 1 的字节。
const DASH_ONE_AT: usize = 29;
/// 线宽的范围，毫米。
pub const LINE_WIDTH_MIN_MM: f64 = 0.05;
pub const LINE_WIDTH_MAX_MM: f64 = 5.0;
/// 虚线一个周期至少这么长、一段最长这么长，毫米。再密的画出来和实线分不出，再长的不是虚线。
pub const DASH_PERIOD_MIN_MM: f64 = 0.5;
pub const DASH_SEGMENT_MAX_MM: f64 = 1000.0;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn f64_at(data: &[u8], at: usize) -> Option<f64> {
    let bytes: [u8; 8] = data.get(at..at + 8)?.try_into().ok()?;
    Some(f64::from_le_bytes(bytes))
}

fn utf16_at(data: &[u8], at: usize, units: usize) -> Option<String> {
    let units: Vec<u16> = data
        .get(at..at + 2 * units)?
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    data[at..at + bytes.len()].copy_from_slice(bytes);
}

fn record(type_word: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ENVELOPE + body.len());
    out.extend_from_slice(&type_word.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// 是不是中文字体：名字里有汉字，或者是常见中文字体的英文名。
fn chinese_face(font: &str) -> bool {
    const NAMES: [&str; 8] = [
        "simsun",
        "nsimsun",
        "simhei",
        "simkai",
        "kaiti",
        "fangsong",
        "simfang",
        "microsoft yahei",
    ];
    let lower = font.to_lowercase();
    !font.is_ascii() || NAMES.iter().any(|name| lower.starts_with(name))
}

/// 一处字的样子。
#[derive(Debug, Clone, PartialEq)]
pub struct TextLook {
    /// 字体名，如 Arial、SimSun。
    pub font: String,
    /// 字高，毫米，大写字母的高度。
    pub height_mm: f64,
    /// 字宽，是字体本来宽度的千分之几；0 和 1000 都是本来的宽度。
    pub width_permille: u16,
}

/// 一条线的样子。三项都不给就是模板里 Normal 的线：0.35 毫米的黑实线。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineLook {
    /// 线宽，毫米。
    pub width_mm: Option<f64>,
    /// 虚线：一划一空交替的长度，毫米，从划起，段数是双数；零长的划是一个点。空的是实线。
    pub dash_mm: Vec<f64>,
    /// 颜色，红绿蓝。
    pub colour: Option<[u8; 3]>,
}

/// 取到百分之一毫米，换成微米。
fn microns(mm: f64) -> i64 {
    (mm * 100.0).round() as i64 * 10
}

impl LineLook {
    /// 写进样式表的线宽，毫米：夹在 [`LINE_WIDTH_MIN_MM`] 和 [`LINE_WIDTH_MAX_MM`] 之间，取到百分之一毫米。
    /// 没给线宽返回空。
    pub fn pen_width_mm(&self) -> Option<f64> {
        self.width_mm
            .filter(|width| width.is_finite() && *width > 0.0)
            .map(|width| microns(width.clamp(LINE_WIDTH_MIN_MM, LINE_WIDTH_MAX_MM)) as f64 / 1000.0)
    }

    /// 写进 `.pid` 以后是不是虚线：图案画得成虚线才是。
    pub fn is_dashed(&self) -> bool {
        !self.dash_um().is_empty()
    }

    /// 写进样式表是不是同一种笔：线宽（取到百分之一毫米）、虚线图案、颜色都一样。
    pub fn same_pen(&self, other: &LineLook) -> bool {
        self.pen_width_mm().map(microns) == other.pen_width_mm().map(microns)
            && self.dash_um() == other.dash_um()
            && self.colour == other.colour
    }

    /// 写进样式表的虚线图案，各段的长度，微米。画不成虚线的都当实线，返回空：段数是单数或者太多的、
    /// 有一段是负的或者太长的、空的那段是零长的、一个周期不到 [`DASH_PERIOD_MIN_MM`] 的。
    fn dash_um(&self) -> Vec<i64> {
        let dash = &self.dash_mm;
        let drawable = dash.len() >= 2
            && dash.len() % 2 == 0
            && dash.len() <= MAX_DASH_SEGMENTS
            && dash
                .iter()
                .all(|part| part.is_finite() && (0.0..=DASH_SEGMENT_MAX_MM).contains(part));
        if !drawable {
            return Vec::new();
        }
        let parts: Vec<i64> = dash.iter().map(|part| microns(*part)).collect();
        let gapless = parts.iter().skip(1).step_by(2).any(|gap| *gap == 0);
        if gapless || parts.iter().sum::<i64>() < microns(DASH_PERIOD_MIN_MM) {
            return Vec::new();
        }
        parts
    }
}

/// 认线的样子用：线宽（微米）、颜色、虚线图案（微米）。和 Normal 一样的那一项是空。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Pen {
    width_um: Option<i64>,
    colour: Option<u32>,
    dash_um: Vec<i64>,
}

/// 认字符样式用：字体名（不分大小写）、字高（取到千分之一毫米）、字宽。
type Face = (String, i64, u16);

fn face(font: &str, height_mm: f64, width_permille: u16) -> Face {
    (
        font.trim().to_lowercase(),
        (height_mm * 1000.0).round() as i64,
        if width_permille == 1000 {
            0
        } else {
            width_permille
        },
    )
}

/// 一张图的文字样式：认得已有的，没有的照 Normal 改一个添进去。
pub(super) struct TextStyles {
    stream: Vec<u8>,
    /// 名字表那条记录在流里的范围，连信封。
    librarian: Range<usize>,
    /// 名字表载荷里：条数在哪、条目到哪为止。
    entry_count_at: usize,
    entries_end: usize,
    /// 名字表里已有各条的引用次数在载荷里的位置，按样式对象的编号找。
    refs_at: BTreeMap<u32, usize>,
    char_palette: u16,
    para_palette: u16,
    /// 线样式、虚线样式两个族在调色板里的序号。名字表里没有这个族就是空，添不了这种样式。
    line_palette: Option<u16>,
    dash_palette: Option<u16>,
    /// Normal 的线样式：样式编号、线宽（微米）、颜色。线的样子都是盖在它上面的。
    normal_line: Option<(u32, i64, u32)>,
    /// 线的样子 → 盖在 Normal 上的覆盖样式的编号。
    pens: BTreeMap<Pen, u32>,
    /// 虚线图案（各段长度，微米）→ 虚线样式的编号。
    dashes: BTreeMap<Vec<i64>, u32>,
    /// Normal 的字符样式和段落样式：样式编号、记录载荷。新样式照它们改。
    normal_char: (u32, Vec<u8>),
    normal_para: (u32, Vec<u8>),
    normal_font: String,
    normal_height_mm: f64,
    normal_alignment: u8,
    /// 样子 → 字符样式编号。
    faces: BTreeMap<Face, u32>,
    /// （字符样式编号，对齐）→ 段落样式编号。
    paragraphs: BTreeMap<(u32, u8), u32>,
    /// 样式编号 → 样式对象的编号。
    oids: BTreeMap<u32, u32>,
    next_id: u32,
    /// 新添的记录，接在流的末尾。
    new_records: Vec<u8>,
    /// 新添的名字表条目，和其中各条引用次数的位置（按样式对象的编号找）。
    new_entries: Vec<u8>,
    new_refs_at: BTreeMap<u32, usize>,
    added: usize,
    /// 这次写入给各样式对象添了几处引用。
    uses: BTreeMap<u32, u32>,
}

impl TextStyles {
    /// 读样式表。不是干净的记录链，或者里面找不到名字表和 Normal 的文字样式，返回空，
    /// 写字时就都用调用方给的样式编号。
    pub(super) fn read(stream: &[u8]) -> Option<Self> {
        if u32_at(stream, 0)? != CHAIN_MAGIC {
            return None;
        }
        let walk = SheetChain::walk(stream);
        if walk.stop.is_some() {
            return None;
        }
        let mut librarian: Option<Range<usize>> = None;
        // 字符样式、段落样式：对象编号、样式编号、载荷的范围
        let mut chars: Vec<(u32, u32, Range<usize>)> = Vec::new();
        let mut paras: Vec<(u32, u32, Range<usize>)> = Vec::new();
        let mut lines: Vec<(u32, u32, Range<usize>)> = Vec::new();
        let mut dashed: Vec<(u32, u32, Range<usize>)> = Vec::new();
        let mut overrides: Vec<(u32, u32, Range<usize>)> = Vec::new();
        for at in walk.starts {
            let Some(header) = parse_live_psm_header(stream, at) else {
                continue;
            };
            let body = header.body_start..header.body_start + header.bytes_to_follow as usize;
            let payload = stream.get(body.clone())?;
            match header.type_code {
                PSM_TYPE_CODE_JSTYLE_LIBRARIAN => {
                    librarian.get_or_insert(at..body.end);
                }
                PSM_TYPE_CODE_JSTYLE_TEXT_CHAR | PSM_TYPE_CODE_JSTYLE_TEXT_PARA => {
                    let (Some(oid), Some(id)) =
                        (u32_at(payload, 0), u32_at(payload, STYLE_ID_OFFSET))
                    else {
                        continue;
                    };
                    if header.type_code == PSM_TYPE_CODE_JSTYLE_TEXT_CHAR {
                        chars.push((oid, id, body));
                    } else {
                        paras.push((oid, id, body));
                    }
                }
                PSM_TYPE_CODE_JSTYLE_SIMPLE_LINE
                | PSM_TYPE_CODE_JSTYLE_SIMPLE_DASH_TYPE
                | PSM_TYPE_CODE_JSTYLE_OVERRIDE => {
                    let (Some(oid), Some(id)) =
                        (u32_at(payload, 0), u32_at(payload, STYLE_ID_OFFSET))
                    else {
                        continue;
                    };
                    match header.type_code {
                        PSM_TYPE_CODE_JSTYLE_SIMPLE_LINE => lines.push((oid, id, body)),
                        PSM_TYPE_CODE_JSTYLE_SIMPLE_DASH_TYPE => dashed.push((oid, id, body)),
                        _ => overrides.push((oid, id, body)),
                    }
                }
                _ => {}
            }
        }
        let librarian = librarian?;
        let names = &stream[librarian.start + ENVELOPE..librarian.end];

        // 名字表：调色板、条数、一条条名字
        let palettes = usize::from(u16_at(names, LIBRARIAN_BODY_AT)?);
        let palette_at = |index: usize| LIBRARIAN_BODY_AT + 2 + index * LIBRARIAN_PALETTE_LEN;
        let palette_of = |family: &[u8; 16]| {
            (0..palettes)
                .find(|index| {
                    names.get(palette_at(*index)..palette_at(*index) + 16) == Some(&family[..])
                })
                .and_then(|index| u16::try_from(index).ok())
        };
        let char_palette = palette_of(&CHAR_PALETTE)?;
        let para_palette = palette_of(&PARA_PALETTE)?;
        let line_palette = palette_of(&LINE_PALETTE);
        let dash_palette = palette_of(&DASH_PALETTE);
        let entry_count_at = palette_at(palettes);
        let entries = u32_at(names, entry_count_at)?;
        let mut at = entry_count_at + 4;
        let mut refs_at = BTreeMap::new();
        let mut normal: BTreeMap<u16, u32> = BTreeMap::new();
        for _ in 0..entries {
            let palette = u16_at(names, at)?;
            at += 6;
            let name_units = u32_at(names, at).filter(|n| *n <= LIBRARIAN_STRING_MAX)? as usize;
            let name = utf16_at(names, at + 4, name_units)?;
            at += 4 + 2 * name_units;
            let path_units = u32_at(names, at).filter(|n| *n <= LIBRARIAN_STRING_MAX)? as usize;
            at += 4 + 2 * path_units;
            // 四个收尾的字：引用次数、对象编号、从哪个样式改来、0
            if names.len() < at + 16 {
                return None;
            }
            let oid = u32_at(names, at + 4)?;
            refs_at.entry(oid).or_insert(at);
            if name == "Normal" {
                normal.entry(palette).or_insert(oid);
            }
            at += 16;
        }
        let entries_end = at;

        // Normal 的两个样式：名字表里叫 Normal 的；名字表没记就取第一个
        let pick = |records: &[(u32, u32, Range<usize>)], palette: u16, least: usize| {
            normal
                .get(&palette)
                .and_then(|oid| records.iter().find(|record| record.0 == *oid))
                .or_else(|| records.first())
                .map(|(_, id, body)| (*id, stream[body.clone()].to_vec()))
                .filter(|(_, body)| body.len() >= least)
        };
        let normal_char = pick(&chars, char_palette, TEXT_CHAR_FONT_NAME_OFFSET)?;
        let normal_para = pick(&paras, para_palette, PARA_LEAST_LEN)?;
        let lettered = |payload: &[u8]| -> Option<(String, f64, u16)> {
            let height_m = f64_at(payload, TEXT_CHAR_HEIGHT_OFFSET)?;
            let width = u16_at(payload, TEXT_CHAR_WIDTH_OFFSET)?;
            let units = usize::from(u16_at(payload, TEXT_CHAR_FONT_NAME_COUNT_OFFSET)?);
            let font = utf16_at(payload, TEXT_CHAR_FONT_NAME_OFFSET, units)?;
            Some((font, height_m * 1000.0, width))
        };
        let (normal_font, normal_height_mm, _) = lettered(&normal_char.1)?;
        let normal_alignment = *normal_para.1.get(TEXT_PARA_HORIZONTAL_ALIGNMENT_OFFSET)?;

        // Normal 的线样式，和已经盖在它上面的覆盖样式、已有的虚线样式：同样的样子不再添一遍
        let normal_line = line_palette.and_then(|palette| {
            let (id, body) = pick(&lines, palette, SIMPLE_LINE_COLOUR_OFFSET + 4)?;
            let width_m = f64_at(&body, SIMPLE_LINE_WIDTH_OFFSET)?;
            let colour = u32_at(&body, SIMPLE_LINE_COLOUR_OFFSET)? & 0x00FF_FFFF;
            (width_m.is_finite() && width_m > 0.0 && width_m < 1.0)
                .then(|| (id, microns(width_m * 1000.0), colour))
        });
        let mut dashes: BTreeMap<Vec<i64>, u32> = BTreeMap::new();
        let mut patterns: BTreeMap<u32, Vec<i64>> = BTreeMap::new();
        for (_, id, body) in &dashed {
            let payload = &stream[body.clone()];
            let Some(count) = u16_at(payload, DASH_SEGMENT_COUNT_OFFSET).map(usize::from) else {
                continue;
            };
            let parts: Option<Vec<i64>> = (0..count)
                .map(|k| {
                    f64_at(payload, DASH_SEGMENT_COUNT_OFFSET + 2 + 8 * k)
                        .filter(|part| {
                            part.is_finite() && part.abs() <= DASH_SEGMENT_MAX_MM / 1000.0
                        })
                        .map(|part| microns(part.abs() * 1000.0))
                })
                .collect();
            if let Some(parts) = parts.filter(|parts| !parts.is_empty()) {
                dashes.entry(parts.clone()).or_insert(*id);
                patterns.insert(*id, parts);
            }
        }
        let mut pens: BTreeMap<Pen, u32> = BTreeMap::new();
        for (_, id, body) in &overrides {
            let payload = &stream[body.clone()];
            let (Some((normal_id, _, _)), true) = (normal_line, payload.len() >= OVERRIDE_LEN)
            else {
                continue;
            };
            let mask = u32_at(payload, OVERRIDE_MASK_OFFSET).unwrap_or(u32::MAX);
            let known = OVERRIDE_STATES_COLOUR | OVERRIDE_STATES_WIDTH | OVERRIDE_STATES_DASH;
            if u32_at(payload, BASE_OBJECT_REFERENCE_OFFSET) != Some(normal_id)
                || mask & !known != 0
            {
                continue;
            }
            let mut pen = Pen::default();
            if mask & OVERRIDE_STATES_WIDTH != 0 {
                let Some(width_m) = f64_at(payload, OVERRIDE_WIDTH_OFFSET)
                    .filter(|width| width.is_finite() && *width > 0.0 && *width < 1.0)
                else {
                    continue;
                };
                pen.width_um = Some(microns(width_m * 1000.0));
            }
            if mask & OVERRIDE_STATES_COLOUR != 0 {
                let Some(colour) =
                    u32_at(payload, OVERRIDE_COLOUR_OFFSET).filter(|colour| *colour <= 0x00FF_FFFF)
                else {
                    continue;
                };
                pen.colour = Some(colour);
            }
            if mask & OVERRIDE_STATES_DASH != 0 {
                match u32_at(payload, OVERRIDE_DASH_REFERENCE_OFFSET) {
                    // Normal 本来就是实线，“关掉虚线”等于没改
                    Some(0) => {}
                    Some(dash) => match patterns.get(&dash) {
                        Some(parts) => pen.dash_um = parts.clone(),
                        None => continue,
                    },
                    None => continue,
                }
            }
            pens.entry(pen).or_insert(*id);
        }

        let mut oids = BTreeMap::new();
        let mut faces = BTreeMap::new();
        for (oid, id, _) in lines.iter().chain(&dashed).chain(&overrides) {
            oids.entry(*id).or_insert(*oid);
        }
        for (oid, id, body) in &chars {
            oids.entry(*id).or_insert(*oid);
            if let Some((font, height_mm, width)) = lettered(&stream[body.clone()]) {
                faces.entry(face(&font, height_mm, width)).or_insert(*id);
            }
        }
        let mut paragraphs = BTreeMap::new();
        for (oid, id, body) in &paras {
            oids.entry(*id).or_insert(*oid);
            let payload = &stream[body.clone()];
            if let (Some(char_id), Some(alignment)) = (
                u32_at(payload, TEXT_PARA_CHAR_REFERENCE_OFFSET),
                payload.get(TEXT_PARA_HORIZONTAL_ALIGNMENT_OFFSET),
            ) {
                paragraphs.entry((char_id, *alignment)).or_insert(*id);
            }
        }
        // 样式编号是整张样式表共用的，新编号接在最大的后面
        let next_id = DocumentStyleTable::from_stylecluster_bytes(stream)
            .records()
            .iter()
            .map(|record| record.style_id)
            .max()?
            .checked_add(1)?;

        Some(Self {
            stream: stream.to_vec(),
            librarian,
            entry_count_at,
            entries_end,
            refs_at,
            char_palette,
            para_palette,
            line_palette,
            dash_palette,
            normal_line,
            pens,
            dashes,
            normal_char,
            normal_para,
            normal_font,
            normal_height_mm,
            normal_alignment,
            faces,
            paragraphs,
            oids,
            next_id,
            new_records: Vec::new(),
            new_entries: Vec::new(),
            new_refs_at: BTreeMap::new(),
            added: 0,
            uses: BTreeMap::new(),
        })
    }

    /// 样式对象的编号落在哪一段（每段 8192 个编号）：新样式对象也要在这一段里取编号。
    pub(super) fn segment(&self) -> u32 {
        u32_at(&self.normal_char.1, 0).unwrap_or(0) >> 13
    }

    /// 这次添了几个样式对象。
    pub(super) fn added(&self) -> usize {
        self.added
    }

    /// Normal 的字高，毫米：没给样子的字就是这么高。
    pub(super) fn normal_height_mm(&self) -> f64 {
        self.normal_height_mm
    }

    /// Normal 的线样式的线宽，米。样式表里没有 Normal 的线样式返回空。
    pub(super) fn normal_line_width_m(&self) -> Option<f64> {
        self.normal_line
            .map(|(_, width_um, _)| width_um as f64 / 1_000_000.0)
    }

    /// 这种样子、从这一头写起的字用哪个段落样式，样式表里没有就添。`look` 为空是模板里 Normal 的字。
    /// `alloc` 给新样式对象取编号；取不到（样式那一段满了）返回空。
    pub(super) fn paragraph_for(
        &mut self,
        look: Option<&TextLook>,
        anchor: TextAnchor,
        alloc: &mut dyn FnMut() -> Option<u32>,
    ) -> Option<u32> {
        let alignment = match anchor {
            TextAnchor::Left => 0u8,
            TextAnchor::Centre => 1,
            TextAnchor::Right => 2,
        };
        let char_id = match look {
            Some(look) => self.char_style(look, alloc)?,
            None => self.normal_char.0,
        };
        let para_id = match self.paragraphs.get(&(char_id, alignment)) {
            Some(id) => *id,
            None => self.add_paragraph(char_id, alignment, alloc)?,
        };
        if let Some(oid) = self.oids.get(&para_id) {
            *self.uses.entry(*oid).or_default() += 1;
        }
        Some(para_id)
    }

    /// 这种样子的字符样式，没有就照 Normal 改一个：字体、字高、字宽。
    fn char_style(
        &mut self,
        look: &TextLook,
        alloc: &mut dyn FnMut() -> Option<u32>,
    ) -> Option<u32> {
        let height_mm = if look.height_mm.is_finite() {
            look.height_mm.clamp(TEXT_HEIGHT_MIN_MM, TEXT_HEIGHT_MAX_MM)
        } else {
            self.normal_height_mm
        };
        // 字体名空的、太长的不能用，退回 Normal 的字体
        let stated = look.font.trim();
        let font = if stated.is_empty() || stated.encode_utf16().count() > FONT_NAME_MAX {
            self.normal_font.clone()
        } else {
            stated.to_string()
        };
        let key = face(&font, height_mm, look.width_permille);
        if let Some(id) = self.faces.get(&key) {
            return Some(*id);
        }
        let oid = alloc()?;
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;

        let mut body = self.normal_char.1[..TEXT_CHAR_FONT_NAME_COUNT_OFFSET].to_vec();
        put(&mut body, 0, &oid.to_le_bytes());
        put(&mut body, STYLE_ID_OFFSET, &id.to_le_bytes());
        let mut changed = u32_at(&body, CHAR_CHANGED_AT).unwrap_or(0);
        if !font.eq_ignore_ascii_case(&self.normal_font) {
            changed |= CHAR_CHANGED_FONT;
        }
        if (height_mm - self.normal_height_mm).abs() > 1e-6 {
            changed |= CHAR_CHANGED_HEIGHT;
        }
        put(&mut body, CHAR_CHANGED_AT, &changed.to_le_bytes());
        let language = if chinese_face(&font) {
            LANGUAGE_CHINESE
        } else {
            LANGUAGE_ENGLISH
        };
        put(&mut body, CHAR_LANGUAGE_AT, &language.to_le_bytes());
        let height_m = (height_mm / 1000.0).clamp(0.0005, 0.02);
        put(&mut body, TEXT_CHAR_HEIGHT_OFFSET, &height_m.to_le_bytes());
        put(&mut body, TEXT_CHAR_WIDTH_OFFSET, &key.2.to_le_bytes());
        let name: Vec<u16> = font.encode_utf16().collect();
        body.extend_from_slice(&(name.len() as u16).to_le_bytes());
        for unit in name {
            body.extend_from_slice(&unit.to_le_bytes());
        }

        self.new_records
            .extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_TEXT_CHAR, &body));
        self.name_entry(self.char_palette, oid, self.normal_char.0);
        self.faces.insert(key, id);
        self.oids.insert(id, oid);
        Some(id)
    }

    /// 添一个段落样式：照 Normal 的改对齐和它指向的字符样式。
    fn add_paragraph(
        &mut self,
        char_id: u32,
        alignment: u8,
        alloc: &mut dyn FnMut() -> Option<u32>,
    ) -> Option<u32> {
        let oid = alloc()?;
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;

        let mut body = self.normal_para.1.clone();
        put(&mut body, 0, &oid.to_le_bytes());
        put(&mut body, STYLE_ID_OFFSET, &id.to_le_bytes());
        let mut changed = u16_at(&body, PARA_CHANGED_AT).unwrap_or(0);
        if char_id != self.normal_char.0 {
            changed |= PARA_CHANGED_CHAR_STYLE;
        }
        if alignment != self.normal_alignment {
            changed |= PARA_CHANGED_ALIGNMENT;
        }
        put(&mut body, PARA_CHANGED_AT, &changed.to_le_bytes());
        body[TEXT_PARA_HORIZONTAL_ALIGNMENT_OFFSET] = alignment;
        put(
            &mut body,
            TEXT_PARA_CHAR_REFERENCE_OFFSET,
            &char_id.to_le_bytes(),
        );

        self.new_records
            .extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_TEXT_PARA, &body));
        self.name_entry(self.para_palette, oid, self.normal_para.0);
        self.paragraphs.insert((char_id, alignment), id);
        self.oids.insert(id, oid);
        // 字符样式多了一个引用它的段落样式
        if let Some(char_oid) = self.oids.get(&char_id) {
            *self.uses.entry(*char_oid).or_default() += 1;
        }
        Some(id)
    }

    /// 这种样子的线用哪个样式，样式表里没有就添：一个盖在 Normal 上的覆盖样式，记着改了线宽、颜色、虚线里的
    /// 哪几项。和 Normal 一样的线就用 Normal。`alloc` 给新样式对象取编号。样式表里没有 Normal 的线样式、
    /// 或者样式那一段满了，返回空。
    pub(super) fn line_for(
        &mut self,
        look: &LineLook,
        alloc: &mut dyn FnMut() -> Option<u32>,
    ) -> Option<u32> {
        let (normal_id, normal_um, normal_colour) = self.normal_line?;
        let pen = Pen {
            width_um: look
                .pen_width_mm()
                .map(microns)
                .filter(|width| *width != normal_um),
            colour: look
                .colour
                .map(|[r, g, b]| u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16)
                .filter(|colour| *colour != normal_colour),
            dash_um: look.dash_um(),
        };
        let id = if pen == Pen::default() {
            normal_id
        } else if let Some(id) = self.pens.get(&pen) {
            *id
        } else {
            self.add_override(normal_id, pen, alloc)?
        };
        if let Some(oid) = self.oids.get(&id) {
            *self.uses.entry(*oid).or_default() += 1;
        }
        Some(id)
    }

    /// 添一个盖在 Normal 线样式上的覆盖样式。
    fn add_override(
        &mut self,
        normal_id: u32,
        pen: Pen,
        alloc: &mut dyn FnMut() -> Option<u32>,
    ) -> Option<u32> {
        let palette = self.line_palette?;
        let dash_id = if pen.dash_um.is_empty() {
            None
        } else {
            Some(self.dash_type(&pen.dash_um, alloc)?)
        };
        let oid = alloc()?;
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;

        let mut body = vec![0u8; OVERRIDE_LEN];
        put(&mut body, 0, &oid.to_le_bytes());
        put(&mut body, STYLE_WORD_AT, &1u16.to_le_bytes());
        put(&mut body, STYLE_ID_OFFSET, &id.to_le_bytes());
        put(
            &mut body,
            BASE_OBJECT_REFERENCE_OFFSET,
            &normal_id.to_le_bytes(),
        );
        put(
            &mut body,
            OVERRIDE_KIND_AT,
            &OVERRIDE_KIND_LINE.to_le_bytes(),
        );
        let mut mask = 0u32;
        if let Some(width_um) = pen.width_um {
            mask |= OVERRIDE_STATES_WIDTH;
            let width_m = width_um as f64 / 1_000_000.0;
            put(&mut body, OVERRIDE_WIDTH_OFFSET, &width_m.to_le_bytes());
        }
        if let Some(colour) = pen.colour {
            mask |= OVERRIDE_STATES_COLOUR;
            put(&mut body, OVERRIDE_COLOUR_OFFSET, &colour.to_le_bytes());
        }
        if let Some(dash_id) = dash_id {
            mask |= OVERRIDE_STATES_DASH;
            put(
                &mut body,
                OVERRIDE_DASH_REFERENCE_OFFSET,
                &dash_id.to_le_bytes(),
            );
        }
        put(&mut body, OVERRIDE_MASK_OFFSET, &mask.to_le_bytes());

        self.new_records
            .extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_OVERRIDE, &body));
        self.name_entry(palette, oid, normal_id);
        self.pens.insert(pen, id);
        self.oids.insert(id, oid);
        // Normal 和虚线样式各多了一个引用它的覆盖样式
        for used in [Some(normal_id), dash_id].into_iter().flatten() {
            if let Some(used_oid) = self.oids.get(&used) {
                *self.uses.entry(*used_oid).or_default() += 1;
            }
        }
        Some(id)
    }

    /// 这种图案的虚线样式，没有就添一个。第一段记成负的；只有一划一空两段的图案，空的那段也记成负的：
    /// SPPID 自己存的虚线（3.5 / 1.75）和点划线（7 / 1.75 / 0.35 / 1.75）是这样记的。
    fn dash_type(&mut self, parts: &[i64], alloc: &mut dyn FnMut() -> Option<u32>) -> Option<u32> {
        if let Some(id) = self.dashes.get(parts) {
            return Some(*id);
        }
        let palette = self.dash_palette?;
        let oid = alloc()?;
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;

        let mut body = vec![0u8; DASH_SEGMENT_COUNT_OFFSET + 2 + 8 * parts.len()];
        put(&mut body, 0, &oid.to_le_bytes());
        put(&mut body, STYLE_WORD_AT, &1u16.to_le_bytes());
        put(&mut body, STYLE_ID_OFFSET, &id.to_le_bytes());
        body[DASH_ONE_AT] = 1;
        put(&mut body, DASH_FIT_RATIO_OFFSET, &0.5f64.to_le_bytes());
        put(
            &mut body,
            DASH_SEGMENT_COUNT_OFFSET,
            &(parts.len() as u16).to_le_bytes(),
        );
        let mut name = String::from("Dash");
        for (k, part) in parts.iter().enumerate() {
            let length_m = *part as f64 / 1_000_000.0;
            let stored = if *part != 0 && (k == 0 || parts.len() == 2) {
                -length_m
            } else {
                length_m
            };
            put(
                &mut body,
                DASH_SEGMENT_COUNT_OFFSET + 2 + 8 * k,
                &stored.to_le_bytes(),
            );
            name.push_str(&format!(" {}", *part as f64 / 1000.0));
        }

        self.new_records
            .extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_SIMPLE_DASH_TYPE, &body));
        // 虚线样式在名字表里都有名字：用图案各段的毫米数起名
        self.named_entry(palette, &name, oid, 0);
        self.dashes.insert(parts.to_vec(), id);
        self.oids.insert(id, oid);
        Some(id)
    }

    /// 名字表里添一条：图纸自己建的样式没有名字，记它的对象编号和它从哪个样式改来。
    fn name_entry(&mut self, palette: u16, oid: u32, made_from: u32) {
        self.named_entry(palette, "", oid, made_from);
    }

    /// 名字表里添一条，带名字。
    fn named_entry(&mut self, palette: u16, name: &str, oid: u32, made_from: u32) {
        self.new_entries.extend_from_slice(&palette.to_le_bytes());
        // 一个总是 0 的字，然后是名字和路径（路径是空的）
        self.new_entries.extend_from_slice(&0u32.to_le_bytes());
        let units: Vec<u16> = name.encode_utf16().collect();
        self.new_entries
            .extend_from_slice(&(units.len() as u32).to_le_bytes());
        for unit in units {
            self.new_entries.extend_from_slice(&unit.to_le_bytes());
        }
        self.new_entries.extend_from_slice(&0u32.to_le_bytes());
        // 引用次数写回时再填
        self.new_refs_at.insert(oid, self.new_entries.len());
        self.new_entries.extend_from_slice(&0u32.to_le_bytes());
        self.new_entries.extend_from_slice(&oid.to_le_bytes());
        self.new_entries.extend_from_slice(&made_from.to_le_bytes());
        self.new_entries.extend_from_slice(&0u32.to_le_bytes());
        self.added += 1;
    }

    /// 添了样式就返回新的样式表；没添返回空，样式表不用动。
    pub(super) fn write(mut self) -> Result<Option<Vec<u8>>, String> {
        if self.added == 0 {
            return Ok(None);
        }
        let mut names = self.stream[self.librarian.start + ENVELOPE..self.librarian.end].to_vec();
        let more = u32::try_from(self.added).map_err(|_| "too many text styles".to_string())?;
        let entries = u32_at(&names, self.entry_count_at)
            .and_then(|count| count.checked_add(more))
            .ok_or_else(|| "style librarian entry count overflow".to_string())?;
        put(&mut names, self.entry_count_at, &entries.to_le_bytes());
        for (oid, more) in &self.uses {
            if let Some(at) = self.refs_at.get(oid) {
                let now = u32_at(&names, *at).unwrap_or(0).saturating_add(*more);
                put(&mut names, *at, &now.to_le_bytes());
            } else if let Some(at) = self.new_refs_at.get(oid) {
                put(&mut self.new_entries, *at, &more.to_le_bytes());
            }
        }
        names.splice(
            self.entries_end..self.entries_end,
            self.new_entries.iter().copied(),
        );

        let type_word =
            u16_at(&self.stream, self.librarian.start).unwrap_or(PSM_TYPE_CODE_JSTYLE_LIBRARIAN);
        let mut out = self.stream[..self.librarian.start].to_vec();
        out.extend_from_slice(&record(type_word, &names));
        out.extend_from_slice(&self.stream[self.librarian.end..]);
        out.extend_from_slice(&self.new_records);
        let walk = SheetChain::walk(&out);
        if walk.stop.is_some() {
            return Err("StyleCluster is not a clean record chain after adding text styles".into());
        }
        let live = u32::try_from(walk.live_records)
            .map_err(|_| "StyleCluster record count overflow".to_string())?;
        put(&mut out, 4, &live.to_le_bytes());
        Ok(Some(out))
    }
}

/// 模板那样的样式表，测试用：名字表、Normal 的字符样式（Arial 3.175 毫米，编号 4）和段落样式（编号 5）。
/// 还有 Normal 的线样式（0.35 毫米的黑实线，编号 1）。
#[cfg(test)]
pub(super) fn sample_stylecluster() -> Vec<u8> {
    use pid_parse::style_link::{
        TEXT_CHAR_HEIGHT_MODE_OFFSET, TEXT_HEIGHT_MODE_CAP, TEXT_PARA_LINE_LEADING_OFFSET,
        TEXT_PARA_LINE_SPACING_OFFSET,
    };

    let mut names = vec![0u8; LIBRARIAN_BODY_AT];
    put(&mut names, 0, &0x2000u32.to_le_bytes());
    names.extend_from_slice(&5u16.to_le_bytes());
    for family in [
        DASH_PALETTE,
        LINE_PALETTE,
        [0x13; 16],
        CHAR_PALETTE,
        PARA_PALETTE,
    ] {
        names.extend_from_slice(&family);
        names.extend_from_slice(&[0u8; LIBRARIAN_PALETTE_LEN - 16]);
    }
    names.extend_from_slice(&3u32.to_le_bytes());
    for (palette, oid) in [(1u16, 0x2001u32), (3, 0x2004), (4, 0x2005)] {
        names.extend_from_slice(&palette.to_le_bytes());
        names.extend_from_slice(&0u32.to_le_bytes());
        names.extend_from_slice(&6u32.to_le_bytes());
        for unit in "Normal".encode_utf16() {
            names.extend_from_slice(&unit.to_le_bytes());
        }
        names.extend_from_slice(&0u32.to_le_bytes());
        for word in [1u32, oid, 0, 0] {
            names.extend_from_slice(&word.to_le_bytes());
        }
    }
    // 条目后面还有一段记样式库来源的尾巴，原样留着
    names.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

    let mut letters = vec![0u8; TEXT_CHAR_FONT_NAME_COUNT_OFFSET];
    put(&mut letters, 0, &0x2004u32.to_le_bytes());
    put(&mut letters, 12, &1u16.to_le_bytes());
    put(&mut letters, STYLE_ID_OFFSET, &4u32.to_le_bytes());
    put(
        &mut letters,
        CHAR_LANGUAGE_AT,
        &LANGUAGE_ENGLISH.to_le_bytes(),
    );
    letters[TEXT_CHAR_HEIGHT_MODE_OFFSET] = TEXT_HEIGHT_MODE_CAP;
    put(
        &mut letters,
        TEXT_CHAR_HEIGHT_OFFSET,
        &0.003175f64.to_le_bytes(),
    );
    letters.extend_from_slice(&5u16.to_le_bytes());
    for unit in "Arial".encode_utf16() {
        letters.extend_from_slice(&unit.to_le_bytes());
    }

    let mut paragraph = vec![0u8; 90];
    put(&mut paragraph, 0, &0x2005u32.to_le_bytes());
    put(&mut paragraph, 12, &1u16.to_le_bytes());
    put(&mut paragraph, STYLE_ID_OFFSET, &5u32.to_le_bytes());
    put(
        &mut paragraph,
        TEXT_PARA_LINE_LEADING_OFFSET,
        &0x12u16.to_le_bytes(),
    );
    put(
        &mut paragraph,
        TEXT_PARA_CHAR_REFERENCE_OFFSET,
        &4u32.to_le_bytes(),
    );
    put(
        &mut paragraph,
        TEXT_PARA_LINE_SPACING_OFFSET,
        &1.0f64.to_le_bytes(),
    );

    let mut line = vec![0u8; SIMPLE_LINE_COLOUR_OFFSET + 4];
    put(&mut line, 0, &0x2001u32.to_le_bytes());
    put(&mut line, STYLE_WORD_AT, &1u16.to_le_bytes());
    put(&mut line, STYLE_ID_OFFSET, &1u32.to_le_bytes());
    put(
        &mut line,
        SIMPLE_LINE_WIDTH_OFFSET,
        &0.00035f64.to_le_bytes(),
    );

    let mut stream = CHAIN_MAGIC.to_le_bytes().to_vec();
    stream.extend_from_slice(&4u32.to_le_bytes());
    stream.extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_LIBRARIAN, &names));
    stream.extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_SIMPLE_LINE, &line));
    stream.extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_TEXT_CHAR, &letters));
    stream.extend_from_slice(&record(PSM_TYPE_CODE_JSTYLE_TEXT_PARA, &paragraph));
    stream
}

#[cfg(test)]
mod tests {
    use super::*;
    use pid_parse::style_link::TextAlignment;

    const NORMAL_CHAR: u32 = 4;
    const NORMAL_PARA: u32 = 5;

    /// 从 0x200E 起一个个取编号。
    fn numbers() -> impl FnMut() -> Option<u32> {
        let mut next = 0x200Eu32;
        move || {
            next += 1;
            Some(next - 1)
        }
    }

    #[test]
    fn a_new_look_adds_a_character_style_and_a_paragraph_style_a_reader_resolves() {
        let mut styles = TextStyles::read(&sample_stylecluster()).expect("模板的样式表读得出来");
        assert_eq!(styles.segment(), 1);
        let mut alloc = numbers();
        let look = TextLook {
            font: "SimSun".to_string(),
            height_mm: 2.0,
            width_permille: 700,
        };
        let centred = styles
            .paragraph_for(Some(&look), TextAnchor::Centre, &mut alloc)
            .unwrap();
        // 同样的字再来一处，还是那个样式
        assert_eq!(
            styles.paragraph_for(Some(&look), TextAnchor::Centre, &mut alloc),
            Some(centred)
        );
        // 从左端写起的另算一个段落样式，字符样式是同一个
        let from_left = styles
            .paragraph_for(Some(&look), TextAnchor::Left, &mut alloc)
            .unwrap();
        assert_ne!(from_left, centred);
        assert_eq!(styles.added(), 3);
        let written = styles.write().unwrap().expect("添了样式");

        let table = DocumentStyleTable::from_stylecluster_bytes(&written);
        let read = table
            .resolve_text_height(centred)
            .expect("新段落样式解析得出字高");
        assert!((read.height_mm() - 2.0).abs() < 1e-9, "{read:?}");
        assert_eq!(read.font_name.as_deref(), Some("SimSun"));
        assert_eq!(read.width_permille, Some(700));
        assert_eq!(read.alignment, Some(TextAlignment::Center));
        let left = table.resolve_text_height(from_left).unwrap();
        assert_eq!(left.alignment, Some(TextAlignment::Left));
        assert_eq!(left.style_id, read.style_id);
        // Normal 还是原来的样子
        let normal = table.resolve_text_height(NORMAL_PARA).unwrap();
        assert!((normal.height_mm() - 3.175).abs() < 1e-9);
        assert_eq!(normal.style_id, NORMAL_CHAR);
        // 记录链完整，头里的记录数跟着加了
        let walk = SheetChain::walk(&written);
        assert!(walk.stop.is_none());
        assert_eq!(walk.live_records, 7);
        assert_eq!(walk.stated_records, Some(7));
    }

    #[test]
    fn each_new_style_is_listed_unnamed_with_what_it_was_made_from_and_how_often_it_is_used() {
        let mut styles = TextStyles::read(&sample_stylecluster()).unwrap();
        let mut alloc = numbers();
        let look = TextLook {
            font: "Arial".to_string(),
            height_mm: 2.5,
            width_permille: 0,
        };
        let mut id = None;
        for _ in 0..3 {
            id = styles.paragraph_for(Some(&look), TextAnchor::Left, &mut alloc);
        }
        let written = styles.write().unwrap().unwrap();

        // 写回的样式表还读得出来，名字表多了两条：引用次数、对象编号、从哪个样式改来、0
        let mut again = TextStyles::read(&written).expect("写回的样式表还读得出来");
        let names = &written[again.librarian.start + ENVELOPE..again.librarian.end];
        let closing = |oid: u32| -> Vec<u32> {
            let at = again.refs_at[&oid];
            (0..4).map(|i| u32_at(names, at + 4 * i).unwrap()).collect()
        };
        // 字符样式：一个段落样式引用它；段落样式：三处字引用它
        assert_eq!(closing(0x200E), vec![1, 0x200E, NORMAL_CHAR, 0]);
        assert_eq!(closing(0x200F), vec![3, 0x200F, NORMAL_PARA, 0]);
        assert_eq!(u32_at(names, again.entry_count_at), Some(5));
        // 字符样式只改了字高；段落样式只改了字符样式
        let table = DocumentStyleTable::from_stylecluster_bytes(&written);
        let made = |oid: u32| {
            let record = table
                .records()
                .iter()
                .find(|record| record.oid == oid)
                .unwrap();
            &written[record.byte_range.start + ENVELOPE..record.byte_range.end]
        };
        assert_eq!(
            u32_at(made(0x200E), CHAR_CHANGED_AT),
            Some(CHAR_CHANGED_HEIGHT)
        );
        assert_eq!(
            u16_at(made(0x200F), PARA_CHANGED_AT),
            Some(PARA_CHANGED_CHAR_STYLE)
        );
        // 再写同样的字，用的是已经添过的样式
        assert_eq!(
            again.paragraph_for(Some(&look), TextAnchor::Left, &mut alloc),
            id
        );
        assert_eq!(again.added(), 0);
    }

    /// 线的样子：和 Normal 一样的就用 Normal；粗细不同的添一个盖在 Normal 上的覆盖样式；虚线再添一个虚线样式。
    /// 读图的一方照样解析得出线宽、颜色和图案；同样的样子不添第二遍，写回的样式表再读也认得。
    #[test]
    fn a_line_look_adds_an_override_of_normal_a_reader_resolves() {
        const NORMAL_LINE: u32 = 1;
        let mut styles = TextStyles::read(&sample_stylecluster()).unwrap();
        let mut alloc = numbers();
        let plain = LineLook {
            width_mm: Some(0.35),
            ..LineLook::default()
        };
        assert_eq!(
            styles.line_for(&LineLook::default(), &mut alloc),
            Some(NORMAL_LINE)
        );
        assert_eq!(styles.line_for(&plain, &mut alloc), Some(NORMAL_LINE));
        assert_eq!(styles.added(), 0);

        let thick = LineLook {
            width_mm: Some(0.7),
            ..LineLook::default()
        };
        let thick_id = styles.line_for(&thick, &mut alloc).unwrap();
        assert_eq!(styles.line_for(&thick, &mut alloc), Some(thick_id));
        let dashed = LineLook {
            width_mm: Some(0.251),
            dash_mm: vec![4.5, 2.25],
            colour: Some([0x80, 0x80, 0x00]),
        };
        let dashed_id = styles.line_for(&dashed, &mut alloc).unwrap();
        // 太密的虚线当实线：和那条粗线是同一种样子
        let fine = LineLook {
            width_mm: Some(0.7),
            dash_mm: vec![0.05, 0.025],
            colour: None,
        };
        assert_eq!(styles.line_for(&fine, &mut alloc), Some(thick_id));
        // 一个覆盖样式，再加一个虚线样式和引用它的覆盖样式
        assert_eq!(styles.added(), 3);
        let written = styles.write().unwrap().expect("添了样式");

        let table = DocumentStyleTable::from_stylecluster_bytes(&written);
        let read = table.resolve_line_style(thick_id).expect("解析得出线宽");
        assert!((read.symbology.width_mm() - 0.7).abs() < 1e-9, "{read:?}");
        assert_eq!(read.symbology.rgb(), [0, 0, 0]);
        assert!(read.dash.is_none());
        let read = table.resolve_line_style(dashed_id).unwrap();
        assert!((read.symbology.width_mm() - 0.25).abs() < 1e-9, "{read:?}");
        assert_eq!(read.symbology.rgb(), [0x80, 0x80, 0x00]);
        let pattern = read.dash.expect("画虚线").segments_mm();
        assert_eq!(pattern.len(), 2);
        assert!((pattern[0].abs() - 4.5).abs() < 1e-9 && (pattern[1].abs() - 2.25).abs() < 1e-9);
        // Normal 还是原来的样子
        let normal = table.resolve_line_style(NORMAL_LINE).unwrap();
        assert!((normal.symbology.width_mm() - 0.35).abs() < 1e-9 && normal.dash.is_none());

        // 写回的样式表再读，认得这几种样子，不再添
        let mut again = TextStyles::read(&written).expect("写回的样式表还读得出来");
        assert_eq!(again.line_for(&thick, &mut alloc), Some(thick_id));
        assert_eq!(again.line_for(&dashed, &mut alloc), Some(dashed_id));
        assert_eq!(again.added(), 0);
        // 名字表里各条收尾的四个字：引用次数、对象编号、从哪个样式改来、0
        let names = &written[again.librarian.start + ENVELOPE..again.librarian.end];
        let closing = |oid: u32| -> Vec<u32> {
            let at = again.refs_at[&oid];
            (0..4).map(|i| u32_at(names, at + 4 * i).unwrap()).collect()
        };
        // 粗线的覆盖样式：三条线用它；虚线样式：一个覆盖样式用它；虚线的覆盖样式：一条线用它
        assert_eq!(closing(0x200E), vec![3, 0x200E, NORMAL_LINE, 0]);
        assert_eq!(closing(0x200F), vec![1, 0x200F, 0, 0]);
        assert_eq!(closing(0x2010), vec![1, 0x2010, NORMAL_LINE, 0]);
        // Normal：原来记着 1 次，又有两条线、两个覆盖样式用它
        assert_eq!(closing(0x2001), vec![5, 0x2001, 0, 0]);
        assert_eq!(u32_at(names, again.entry_count_at), Some(6));
        // 样式那一段满了：新样子添不进去，和 Normal 一样的照常
        let wide = LineLook {
            width_mm: Some(1.0),
            ..LineLook::default()
        };
        assert_eq!(again.line_for(&wide, &mut || None), None);
        assert_eq!(again.line_for(&plain, &mut || None), Some(NORMAL_LINE));
    }

    #[test]
    fn normal_lettering_from_the_left_adds_nothing() {
        let mut styles = TextStyles::read(&sample_stylecluster()).unwrap();
        let mut alloc = || -> Option<u32> { panic!("不该取编号") };
        assert_eq!(
            styles.paragraph_for(None, TextAnchor::Left, &mut alloc),
            Some(NORMAL_PARA)
        );
        // 和 Normal 一样的字也不添
        let same = TextLook {
            font: "arial".to_string(),
            height_mm: 3.175,
            width_permille: 1000,
        };
        assert_eq!(
            styles.paragraph_for(Some(&same), TextAnchor::Left, &mut alloc),
            Some(NORMAL_PARA)
        );
        assert_eq!(styles.write().unwrap(), None);
    }

    #[test]
    fn a_full_segment_leaves_the_lettering_without_a_new_style() {
        let mut styles = TextStyles::read(&sample_stylecluster()).unwrap();
        let look = TextLook {
            font: "SimSun".to_string(),
            height_mm: 2.0,
            width_permille: 0,
        };
        assert_eq!(
            styles.paragraph_for(Some(&look), TextAnchor::Left, &mut || None),
            None
        );
        assert_eq!(styles.write().unwrap(), None);
    }

    #[test]
    fn a_stream_that_is_not_a_style_table_is_left_alone() {
        let mut empty = CHAIN_MAGIC.to_le_bytes().to_vec();
        empty.extend_from_slice(&0u32.to_le_bytes());
        assert!(TextStyles::read(&empty).is_none());
        assert!(TextStyles::read(b"not a chain").is_none());
    }
}
