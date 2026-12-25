//! 导出的 `.pid` 图面和原图对不对得上。
//!
//! 导出时记下写进 `.pid` 的每个图形在原图里的出处（[`SourceGraphic`]）。核对时把
//! `.pid` 读回来逐个和原图比：符号的位置、大小、方向，管线折点，位号和线号文字，
//! 再数原图画的线有多少出现在导出图里。只用来验收图面，不参与导出。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::path::Path;

use document::entities::mtext_format::parse_mtext;
use document::entities::{AttachmentPoint, TextHorizontalAlignment, TextVerticalAlignment};
use document::{Document, EntityType, Handle};
use pid_parse::parsers::sheet_display_order::{find_sheet_child_table, sheet_display_order_or_why};
use pid_parse::parsers::sheet_records::{
    decode_igarcs, decode_igcircles, decode_iglines, decode_iglinestrings, decode_igsymbols,
    decode_igtextboxes, parse_live_psm_header, SheetChain,
};
use pid_parse::style_link::{text_styles_for_document, DocumentStyleTable};
use pid_parse::symbol_library::{read_symbol_geometry, SymbolPrimitive};
use pid_parse::{build_normalized_geometry, PidPackage, PidSymbolDefinitionRef};
use serde::Serialize;

use super::loose::{
    arc_stroke, entity_drawn, is_shown, lies_on_runs, Frame, LooseCensus, Outer, SourceLook, Stroke,
};
use super::sheet_layout::{
    as_written, block_texts, symbol_graphic, PlacedLabel, Rect, SourcePaper, LEGIBLE_MM,
};
use crate::io::pid_write::{
    load_seed_from_bytes, sheet_oid_segments, verify_package_index_consistency,
};

/// 原图的线每隔这么远取一个点，页面毫米。
const SOURCE_STEP_MM: f64 = 2.0;
/// 导出图的线取点更密，免得只因取点错开就算成没对上。
const EXPORT_STEP_MM: f64 = 1.0;
/// 原图上的一个点，导出图里这么近以内有线就算出现了，毫米。
const FOUND_WITHIN_MM: f64 = 2.0;
/// 文字写起的那一头差在这以内算放对了，毫米。
const TEXT_IN_PLACE_MM: f64 = 5.0;
/// 没照原图放的文字，每张图最多列这么多处。
const TEXT_STRAYS_LISTED: usize = 40;
/// 两个方向差在这以内算同一个方向，弧度，约 2 度。
const TURN_SLACK: f64 = 0.035;
/// 两条线的线宽差在这以内算一样粗，毫米。
const WIDTH_SAME_MM: f64 = 0.02;
/// 比粗细、虚实时，导出图上离原图的点这么近以内的线算画在那里，毫米。比 [`FOUND_WITHIN_MM`] 紧：
/// 挑的是这条线自己，不是旁边的线。
const LOOK_WITHIN_MM: f64 = 0.75;
/// 粗细、虚实没照原图画的线，每张图最多列这么多处。
const LOOK_STRAYS_LISTED: usize = 40;

/// 写进 `.pid` 的一个图形在原图里的出处。坐标是原图的图纸单位。
#[derive(Debug, Clone, PartialEq)]
pub enum SourceGraphic {
    /// 一个符号。
    Symbol {
        /// `.pid` 里符号记录的 OID。
        oid: u32,
        /// 原图里这个符号的图形外框。
        bbox: (f64, f64, f64, f64),
        /// 识别时取的定位点。
        at: (f64, f64),
        /// 原图实体的句柄。是块引用时，旋转和镜像以它为准。
        entity: Option<u64>,
        /// 组成这个符号的原图实体。
        members: Vec<u64>,
    },
    /// 一条管线。
    Run {
        /// `.pid` 里线或折线记录的 OID。
        oid: u32,
        /// 原图里的折点。
        points: Vec<(f64, f64)>,
    },
    /// 一处位号或线号文字。
    Text {
        /// 写进 `.pid` 的文字内容。
        text: String,
        /// 原图文字实体的句柄，没有就按内容找。
        handles: Vec<u64>,
        /// 按内容找时，取离这个点最近的那处。
        near: (f64, f64),
    },
}

impl From<&PlacedLabel> for SourceGraphic {
    fn from(label: &PlacedLabel) -> Self {
        Self::Text {
            text: label.spec.text.clone(),
            handles: label.handle.into_iter().collect(),
            near: label.near,
        }
    }
}

/// 一组偏差的分布，毫米。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Spread {
    pub count: usize,
    pub median: f64,
    pub p90: f64,
    pub max: f64,
}

impl Spread {
    fn of(mut values: Vec<f64>) -> Self {
        values.retain(|v| v.is_finite());
        if values.is_empty() {
            return Self::default();
        }
        values.sort_by(f64::total_cmp);
        let at = |share: f64| values[((values.len() - 1) as f64 * share).round() as usize];
        Self {
            count: values.len(),
            median: r3(at(0.5)),
            p90: r3(at(0.9)),
            max: r3(values[values.len() - 1]),
        }
    }
}

/// 一组比值的分布。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct RatioSpread {
    pub count: usize,
    pub min: f64,
    pub median: f64,
    pub max: f64,
}

impl RatioSpread {
    fn of(mut values: Vec<f64>) -> Self {
        values.retain(|v| v.is_finite());
        if values.is_empty() {
            return Self::default();
        }
        values.sort_by(f64::total_cmp);
        Self {
            count: values.len(),
            min: r3(values[0]),
            median: r3(values[(values.len() - 1) / 2]),
            max: r3(values[values.len() - 1]),
        }
    }
}

/// 原图上取的点里，有多少在导出图里找得到。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Share {
    pub samples: usize,
    pub found: usize,
    pub ratio: f64,
}

impl Share {
    fn count(&mut self, found: bool) {
        self.samples += 1;
        if found {
            self.found += 1;
        }
    }

    fn close(&mut self) {
        self.ratio = if self.samples > 0 {
            r3(self.found as f64 / self.samples as f64)
        } else {
            0.0
        };
    }
}

/// 偏得多的一个符号。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SymbolFinding {
    pub oid: u32,
    /// 用的是符号库里的哪个符号。
    pub symbol: Option<String>,
    /// 原图里的定位点，图纸单位。
    pub at: (f64, f64),
    /// 符号中心离原图图形中心多远；不知道本体的，是插入点离原图图形外框多远。
    pub centre_offset_mm: f64,
    pub size_ratio: Option<f64>,
    /// 按原图算它该占的范围，和它实际在页面上占的范围，毫米。
    pub expected_box: (f64, f64, f64, f64),
    pub page_box: Option<(f64, f64, f64, f64)>,
    /// 写进 `.pid` 的摆法：插入点、比例、转角（度）、是否镜像。
    pub insertion_mm: (f64, f64),
    pub scale: f64,
    pub turn_deg: f64,
    pub mirrored: bool,
    /// 原图块引用的转角（度）。转角对不上时 `turn_off` 为真。
    pub source_turn_deg: Option<f64>,
    pub turn_off: bool,
}

/// 符号和原图比的结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SymbolAudit {
    /// 导出时写的符号数。
    pub written: usize,
    /// 读回来找得到的。
    pub read_back: usize,
    /// 知道符号本体有多大的：`.pid` 里带着本体，或符号库里有。
    pub with_body: usize,
    /// 其中本体是图纸自己带着的（符号定义里有图形），不靠符号库也画得出来。
    pub own_body: usize,
    /// 符号中心离原图图形中心多远；不知道本体的，是插入点离原图图形外框多远。
    pub centre_offset_mm: Spread,
    /// 导出的大小比原图的大小，按长边。
    pub size_ratio: RatioSpread,
    /// 位置和大小都对得上的。
    pub in_place: usize,
    /// 不管整体摆在哪，只按导出图自己的整体比例看：符号的大小比，和位置大小都对得上的个数。
    pub size_ratio_fitted: RatioSpread,
    pub in_proportion: usize,
    /// 横竖能比的个数，和其中横竖与原图一致的。
    pub lying: usize,
    pub lying_kept: usize,
    /// 原图是块引用的个数。
    pub block_refs: usize,
    /// 其中原图带旋转的，和导出后转角与原图一样的。
    pub turned: usize,
    pub turned_kept: usize,
    /// 全部块引用里：转角和原图一样的、差四分之一圈但横竖对得上的、对不上的。
    /// 差半圈算对不上：那是朝向反了。
    pub turn_same: usize,
    pub turn_by_shape: usize,
    pub turn_off: usize,
    /// 原图镜像的、导出后也镜像的、原图没镜像却被镜像的。
    pub mirrored: usize,
    pub mirrored_kept: usize,
    pub mirrored_wrongly: usize,
    /// 偏得最多的几个。
    pub worst: Vec<SymbolFinding>,
}

/// 管线和原图比的结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RunAudit {
    pub written: usize,
    pub read_back: usize,
    /// 折点数和原图不一样的。
    pub reshaped: usize,
    /// 整条画在原图图框自己的地方（标题栏里、内框外面）的。那里没有管线，是标题栏、图框的线被认成了管线。
    #[serde(default)]
    pub in_frame: usize,
    /// 折点离原图位置多远。
    pub offset_mm: Spread,
}

/// 没照原图放的一处文字。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextStray {
    pub text: String,
    /// 哪里不对：`unlocated` 原图里没有这处字；`missing` 没读回来；
    /// `moved` 不在原图的位置上；`turned` 位置对，方向和原图不一样。
    pub why: &'static str,
    /// 原图里的位置，图纸单位：有出处的是那处字的中心，没有的是识别给的定位点。
    pub source_at: (f64, f64),
    /// 离原图位置多远，毫米。读回来了才有。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<f64>,
}

/// A source row and its actual native text style, in paper millimetres.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HeightDifference {
    pub source_handles: Vec<u64>,
    pub page_index: usize,
    pub expected_mm: f64,
    pub actual_mm: Option<f64>,
}

/// 位号和线号文字和原图比的结果。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TextAudit {
    /// 导出时写的文字数。
    pub listed: usize,
    /// 在原图里找得到出处的。原图的一处字只算作一处导出文字的出处，
    /// 所以 `listed - located` 是原图里没有、导出时另写出来的字。
    pub located: usize,
    /// 读回来找得到的。
    pub read_back: usize,
    /// 文字离原图位置多远：读回来的字从哪一头写起（左端、正中、右端），就和原图那行字的同一头比。
    pub centre_offset_mm: Spread,
    pub in_place: usize,
    /// 原图里不是横着写的，和导出后方向与原图一样的。
    pub turned: usize,
    pub turned_kept: usize,
    /// 原图记了字高的，和读回来字高跟原图一样的（差在百分之五以内）。
    pub sized: usize,
    pub sized_kept: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub height_differences: Vec<HeightDifference>,
    /// 没照原图放的文字，最多列 [`TEXT_STRAYS_LISTED`] 处。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub strays: Vec<TextStray>,
}

fn stray(
    strays: &mut Vec<TextStray>,
    text: &str,
    why: &'static str,
    source_at: (f64, f64),
    offset_mm: Option<f64>,
) {
    if strays.len() < TEXT_STRAYS_LISTED {
        strays.push(TextStray {
            text: text.to_string(),
            why,
            source_at,
            offset_mm,
        });
    }
}

/// 粗细或者虚实没照原图画的一处线。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LookStray {
    /// 原图实体的句柄。
    pub handle: u64,
    /// 原图里的位置，图纸单位。
    pub source_at: (f64, f64),
    /// 原图上这条线写进 `.pid` 该有的线宽（毫米），和它是不是虚线。
    pub width_mm: f64,
    pub dashed: bool,
    /// 导出图上那里的线是哪几种笔画的：各有多粗（毫米）、是不是虚线。
    pub drawn: Vec<(f64, bool)>,
}

/// 原图画的东西有多少出现在导出图里。线条按识别成符号的、管线、图框和标题栏、其余分开数，
/// 文字另数。原图里看不见的（图层关着、冻结、不打印）不算。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CoverageAudit {
    pub symbols: Share,
    pub pipes: Share,
    /// 图框和标题栏的线。导出的图纸用模板自带的图框时不带，按说不该出现；用原图的图框时照样带，该都出现。
    pub frame: Share,
    /// 没识别的图形：罐体轮廓、引线、表格线这些。
    pub others: Share,
    /// 原图的字，图框标题栏里的不算。导出图里同样内容的字离原图位置不到 5 毫米算出现。
    /// 块引用画出来的字（块里的文字、块引用带的属性）也算，写成了符号的块引用的除外。
    pub texts: Share,
    /// 图框标题栏里的字。只在导出的图纸不带模板的图框、用原图的图框时数：模板的图框还在的图上，
    /// 标题栏是模板自己的，原图的不带。
    #[serde(default)]
    pub frame_texts: Share,
    /// 原图的线取的点里，导出图上那里画的线和它一样粗的（差在 0.02 毫米以内）。只数导出图上那里有线或折线的点；
    /// 写成了符号的不数，符号库的符号有自己的线；填充的边界不数，原图上那里没有线。
    #[serde(default)]
    pub widths: Share,
    /// 原图的虚线取的点里，导出图上那里画的也是虚线的。
    #[serde(default)]
    pub dashes: Share,
    /// 原图的实线取的点里，导出图上那里画成了虚线的个数。
    #[serde(default)]
    pub solid_drawn_dashed: usize,
    /// 粗细、虚实没照原图画的线，一个实体列一处，最多列 [`LOOK_STRAYS_LISTED`] 处。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub look_strays: Vec<LookStray>,
    /// 不会取点的实体个数，比如填充和标注。
    pub unsampled_entities: usize,
}

/// 图纸流里的记录有没有登记在图纸的对象表里。SPPID 重画时按那张表找对象。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ListedAudit {
    /// 图纸流里的活记录。
    pub records: usize,
    /// 其中在图纸的对象表里有位置的：自己列在表里，或者挂在表里列着的对象下面。
    pub listed: usize,
    /// 其中编号在图纸的编号段里的：簇表里根对象表名下的那几段，SPPID 自己存的图都是这样。
    /// 图里没有簇表（读不出哪张表用哪几段）时都算在。
    #[serde(default)]
    pub in_segment: usize,
    /// 整个 `.pid` 的各项索引对不对得上：记录链、编号索引里的引用、图层的对象数、符号的站点、图纸对象表、
    /// 编号段（[`verify_package_index_consistency`]）。
    #[serde(default)]
    pub index_consistent: bool,
}

/// 一张图导出后的图面和原图比的结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SheetLayoutAudit {
    /// 原图上有没有画图框。
    pub paper_framed: bool,
    /// 原图图纸的宽高，毫米。
    pub paper_mm: (f64, f64),
    /// `.pid` 页面的宽高，毫米。
    pub page_mm: (f64, f64),
    /// 页面和原图图纸是不是同一个图幅，宽高都差在 3% 以内。
    pub page_fits_paper: bool,
    /// 导出的 `.pid` 里还有没有模板自带的图框对象。原图的图框照样带进来的图里没有。
    #[serde(default)]
    pub border_frame: bool,
    /// 按什么算“原图位置”：`paper` 是把原图图框贴到页面上；原图没有图框时是 `fit`，
    /// 按导出图自己的整体位置，只比各图形之间的相对位置。
    pub reference: &'static str,
    /// 导出图相对原图的比例，由各图形的位置算出。
    pub fitted_scale: Option<f64>,
    /// 按这个比例摆正后各图形还差多少，反映相对排布。
    pub layout_residual_mm: Spread,
    /// 整体偏了多少、整体大小比。只在原图有图框时算。
    pub content_offset_mm: Option<f64>,
    pub content_size_ratio: Option<f64>,
    pub symbols: SymbolAudit,
    pub runs: RunAudit,
    pub texts: TextAudit,
    pub coverage: CoverageAudit,
    /// 导出时带进去的其余图形有多少、哪些没带。导出的一方数的，核对时原样记下。
    pub loose: LooseCensus,
    /// 图纸流里的记录在图纸对象表里有没有位置。
    pub sheet_table: ListedAudit,
}

/// 中位数，空的算 0。会把 `values` 排好序。
fn median_of(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[(values.len() - 1) / 2]
}

fn round_rect(rect: Rect) -> Rect {
    (r3(rect.0), r3(rect.1), r3(rect.2), r3(rect.3))
}

fn r3(v: f64) -> f64 {
    if v.is_finite() {
        (v * 1000.0).round() / 1000.0
    } else {
        0.0
    }
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn centre(rect: Rect) -> (f64, f64) {
    ((rect.0 + rect.2) * 0.5, (rect.1 + rect.3) * 0.5)
}

fn long_side(rect: Rect) -> f64 {
    (rect.2 - rect.0).max(rect.3 - rect.1)
}

/// 点到矩形的距离，在矩形里面是 0。
fn distance_to_rect(p: (f64, f64), rect: Rect) -> f64 {
    let dx = (rect.0 - p.0).max(p.0 - rect.2).max(0.0);
    let dy = (rect.1 - p.1).max(p.1 - rect.3).max(0.0);
    dx.hypot(dy)
}

/// 外框是横的（1）、竖的（-1），还是差不多方的（0）。
fn lies(rect: Rect) -> i8 {
    let (w, h) = (rect.2 - rect.0, rect.3 - rect.1);
    if w > 1.3 * h {
        1
    } else if h > 1.3 * w {
        -1
    } else {
        0
    }
}

/// 两个方向差多少，弧度，0 到 π。
fn angle_gap(a: f64, b: f64) -> f64 {
    let gap = (a - b).rem_euclid(TAU);
    gap.min(TAU - gap)
}

fn widen(rect: &mut Option<Rect>, p: (f64, f64)) {
    if !(p.0.is_finite() && p.1.is_finite()) {
        return;
    }
    *rect = Some(match *rect {
        None => (p.0, p.1, p.0, p.1),
        Some((x0, y0, x1, y1)) => (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1)),
    });
}

/// `.pid` 里的坐标是米，换成毫米。
fn to_mm(p: (f64, f64)) -> (f64, f64) {
    (p.0 * 1000.0, p.1 * 1000.0)
}

/// 原图上的点落在页面上的位置，毫米：等比缩放加平移。
#[derive(Debug, Clone, Copy)]
struct Mapping {
    /// 一个图纸单位在页面上是多少毫米。
    scale: f64,
    dx: f64,
    dy: f64,
}

impl Mapping {
    fn apply(&self, p: (f64, f64)) -> (f64, f64) {
        (p.0 * self.scale + self.dx, p.1 * self.scale + self.dy)
    }

    /// 页面上的点在原图里的位置。
    fn back(&self, p: (f64, f64)) -> (f64, f64) {
        ((p.0 - self.dx) / self.scale, (p.1 - self.dy) / self.scale)
    }

    /// 原图的图纸贴到页面上。和页面差不多一样大（差 2% 以内）的按原大：左下角离页面原点
    /// 不到 3 毫米的不挪，否则居中；不一样大的等比放大或缩小到刚好放进页面，居中。
    fn paper_onto_page(paper: &SourcePaper, page_mm: (f64, f64)) -> Self {
        let (w, h) = paper.size_mm();
        let upm = paper.upm.max(1e-9);
        let fit = (page_mm.0 / w.max(1e-9)).min(page_mm.1 / h.max(1e-9));
        let same_size = (fit - 1.0).abs() <= 0.02;
        if same_size && (paper.rect.0 / upm).abs() <= 3.0 && (paper.rect.1 / upm).abs() <= 3.0 {
            return Self {
                scale: 1.0 / upm,
                dx: 0.0,
                dy: 0.0,
            };
        }
        let scale = if same_size { 1.0 } else { fit } / upm;
        let (cx, cy) = centre(paper.rect);
        Self {
            scale,
            dx: page_mm.0 * 0.5 - cx * scale,
            dy: page_mm.1 * 0.5 - cy * scale,
        }
    }

    /// 让一批点对得最好的等比缩放加平移。个别离得远的点不让它带偏：
    /// 先全部一起算，再把偏差超过中位数三倍的去掉重算。
    fn fitted(pairs: &[((f64, f64), (f64, f64))]) -> Option<Self> {
        let mut kept = pairs.to_vec();
        let mut fit = Self::least_squares(&kept)?;
        for _ in 0..4 {
            let gap = move |pair: &((f64, f64), (f64, f64))| distance(fit.apply(pair.0), pair.1);
            let mut gaps: Vec<f64> = kept.iter().map(gap).collect();
            let reach = (3.0 * median_of(&mut gaps)).max(0.5);
            let close: Vec<_> = kept
                .iter()
                .copied()
                .filter(|pair| gap(pair) <= reach)
                .collect();
            if close.len() == kept.len() {
                break;
            }
            let Some(next) = Self::least_squares(&close) else {
                break;
            };
            kept = close;
            fit = next;
        }
        Some(fit)
    }

    /// 最小二乘的等比缩放加平移。
    fn least_squares(pairs: &[((f64, f64), (f64, f64))]) -> Option<Self> {
        if pairs.len() < 2 {
            return None;
        }
        let n = pairs.len() as f64;
        let (mut sx, mut sy, mut tx, mut ty) = (0.0, 0.0, 0.0, 0.0);
        for (source, got) in pairs {
            sx += source.0;
            sy += source.1;
            tx += got.0;
            ty += got.1;
        }
        let (sx, sy, tx, ty) = (sx / n, sy / n, tx / n, ty / n);
        let (mut num, mut den) = (0.0, 0.0);
        for (source, got) in pairs {
            let (ax, ay) = (source.0 - sx, source.1 - sy);
            num += ax * (got.0 - tx) + ay * (got.1 - ty);
            den += ax * ax + ay * ay;
        }
        if den <= 1e-12 {
            return None;
        }
        let scale = num / den;
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        Some(Self {
            scale,
            dx: tx - sx * scale,
            dy: ty - sy * scale,
        })
    }
}

/// 符号本体的一个图元画出来的线。文字不算。
fn primitive_strokes(primitive: &SymbolPrimitive, out: &mut Vec<Stroke>) {
    match primitive {
        SymbolPrimitive::Line { start, end } => out.push(vec![*start, *end]),
        SymbolPrimitive::Circle { center, radius } => {
            out.push(arc_stroke(*center, *radius, 0.0, TAU));
        }
        SymbolPrimitive::Arc {
            center,
            radius,
            start_angle,
            end_angle,
            clockwise,
        } => {
            let mut sweep = if *clockwise {
                -(start_angle - end_angle).rem_euclid(TAU)
            } else {
                (end_angle - start_angle).rem_euclid(TAU)
            };
            if sweep == 0.0 {
                sweep = if *clockwise { -TAU } else { TAU };
            }
            out.push(arc_stroke(*center, *radius, *start_angle, sweep));
        }
        SymbolPrimitive::Polyline {
            vertices,
            is_closed,
        } => {
            let mut stroke = vertices.clone();
            if let (true, Some(first)) = (*is_closed, vertices.first()) {
                stroke.push(*first);
            }
            out.push(stroke);
        }
        SymbolPrimitive::BSpline { .. } => out.push(primitive.bspline_points(8)),
        SymbolPrimitive::Boundary { members, .. } => {
            for member in members {
                primitive_strokes(member, out);
            }
        }
        SymbolPrimitive::Text { .. } => {}
    }
}

fn strokes_extent(strokes: &[Stroke]) -> Option<Rect> {
    let mut rect = None;
    for point in strokes.iter().flatten() {
        widen(&mut rect, *point);
    }
    rect
}

/// 符号库里一个符号画出来的线，单位米。
fn library_strokes(library: &Path, rel_path: &str) -> Option<Vec<Stroke>> {
    let mut file = library.to_path_buf();
    for part in rel_path
        .trim()
        .trim_start_matches(['\\', '/'])
        .split(['\\', '/'])
    {
        if !part.is_empty() {
            file.push(part);
        }
    }
    if !file.is_file() {
        return None;
    }
    let body = read_symbol_geometry(&file).ok()?;
    let mut strokes = Vec::new();
    for styled in body.displayed_primitives() {
        primitive_strokes(&styled.primitive, &mut strokes);
    }
    strokes_extent(&strokes).map(|_| strokes)
}

/// 读回来的一个符号。
struct PageSymbol {
    /// 2×2 摆放矩阵：第一行是本体 x 轴落到页面上的方向，第二行是 y 轴的。
    /// 和 pid-parse 拆转角、比例的读法一致，程序打开 `.pid` 画符号也按这个来。
    transform: [f64; 4],
    insertion_mm: (f64, f64),
    scale: f64,
    /// 本体的线，毫米，符号自己的坐标。不知道本体时为空。
    body: Option<Vec<Stroke>>,
    /// 本体是图纸自己带着的（符号定义里有图形），不靠符号库也画得出来。
    own_body: bool,
    /// 本体画到页面上的外框。
    page_box: Option<Rect>,
    /// `.pid` 里记着的符号库相对路径。
    path: Option<String>,
}

impl PageSymbol {
    /// 页面上的位置 = 插入点 + 比例 · (x · 第一行 + y · 第二行)。
    fn on_page(&self, p: (f64, f64)) -> (f64, f64) {
        let [a, b, c, d] = self.transform;
        (
            self.insertion_mm.0 + self.scale * (a * p.0 + c * p.1),
            self.insertion_mm.1 + self.scale * (b * p.0 + d * p.1),
        )
    }

    fn page_strokes(&self) -> Vec<Stroke> {
        self.body
            .iter()
            .flatten()
            .map(|stroke| stroke.iter().map(|p| self.on_page(*p)).collect())
            .collect()
    }

    /// 转角。矩阵是“先左右翻转再转”，y 轴那一行不受翻转影响。
    fn rotation(&self) -> f64 {
        (-self.transform[2]).atan2(self.transform[3])
    }

    fn mirrored(&self) -> bool {
        let [a, b, c, d] = self.transform;
        a * d - b * c < 0.0
    }
}

/// 读回来的一处文字。
struct PageText {
    text: String,
    /// 插入点，页面毫米。
    at: (f64, f64),
    rotation: f64,
    /// 插入点在这行字的哪一头：-1 左端、0 正中、1 右端。
    end: i8,
    /// 字高，毫米：它引用的文字样式里写的。样式解析不出来的没有。
    height_mm: Option<f64>,
}

/// 读回来的一页。坐标都是页面毫米。
struct Page {
    page_mm: (f64, f64),
    /// 图纸上还有没有模板自带的图框对象。
    border_frame: bool,
    symbols: BTreeMap<u32, PageSymbol>,
    /// 线和折线，按 OID。
    runs: BTreeMap<u32, Stroke>,
    /// 页面上所有画出来的线，连模板自带的和符号本体。
    strokes: Vec<Stroke>,
    /// 顶层图纸上的线和折线，连同读回来的线宽（毫米）、是不是虚线。
    inked: Vec<(Stroke, f64, bool)>,
    texts: Vec<PageText>,
    /// 顶层图纸流里的活记录，和其中在图纸对象表里有位置的。
    listed: ListedAudit,
}

/// 图纸记录里写的纸张（宽、高，毫米）：顶层第一张图纸的。读不出来返回空。
fn sheet_paper_mm(pkg: &PidPackage) -> Option<(f64, f64)> {
    let cluster = pkg.get_stream("/PSMcluster0")?;
    let sheet_oid = pkg
        .streams
        .keys()
        .find_map(|path| path.strip_prefix("/Sheet")?.parse::<u32>().ok())?;
    let paper = find_sheet_child_table(&cluster.data, sheet_oid, |_| true)?.paper?;
    Some((paper.width_m * 1000.0, paper.height_m * 1000.0))
}

fn read_page(pid_bytes: &[u8], sym_library_dir: Option<&Path>) -> Result<Page, String> {
    let pkg = load_seed_from_bytes(pid_bytes)?;
    let geometry = build_normalized_geometry(&pkg.parsed);
    // 图纸上有图框对象的，页面是图框的大小；没有的（原图的图框照样带进来的图），页面是图纸记录里写的纸张，
    // 和程序打开 `.pid`、出图时一样；都没有才用模板名字代表的大小
    let border_frame = pid_parse::framed_page_dimensions_mm(&pkg.parsed).is_some();
    let stated = if border_frame {
        None
    } else {
        sheet_paper_mm(&pkg)
    };
    let site_paths: BTreeMap<u32, String> = pkg
        .parsed
        .jsites
        .iter()
        .filter_map(|site| {
            let id = site.name.strip_prefix("JSite")?.parse::<u32>().ok()?;
            Some((id, site.symbol_path.clone()?))
        })
        .collect();
    // 顶层图纸里各处文字的字高：文字记录引用段落样式，段落样式指向的字符样式里写着字高
    let heights: BTreeMap<u32, f64> = text_styles_for_document(&pkg.parsed)
        .iter()
        .filter(|((stream, _), _)| !stream.trim_start_matches('/').contains('/'))
        .filter_map(|((_, oid), style)| Some((*oid, style.effective()?.height_mm())))
        .collect();
    // 顶层图纸里各条线、折线读回来的线宽和虚实：按图纸自己的样式表解析，同一个样式只解析一次
    let style_table = pkg
        .get_stream("/StyleCluster")
        .map(|styles| DocumentStyleTable::from_stylecluster_bytes(&styles.data));
    let mut pens: BTreeMap<u32, Option<(f64, bool)>> = BTreeMap::new();
    let mut pen_of = |style: u32| {
        *pens.entry(style).or_insert_with(|| {
            let line = style_table.as_ref()?.resolve_line_style(style)?;
            Some((line.symbology.width_mm(), line.dash.is_some()))
        })
    };
    let mut library: BTreeMap<String, Option<Vec<Stroke>>> = BTreeMap::new();
    let mut page = Page {
        page_mm: stated
            .or(geometry.page_dimensions_mm)
            .unwrap_or((841.0, 594.0)),
        border_frame,
        symbols: BTreeMap::new(),
        runs: BTreeMap::new(),
        strokes: Vec::new(),
        inked: Vec::new(),
        texts: Vec::new(),
        listed: ListedAudit::default(),
    };
    page.listed.index_consistent =
        verify_package_index_consistency(&pkg).is_ok_and(|check| check.is_consistent());
    let cluster = pkg.get_stream("/PSMcluster0");
    let sheet_segments = sheet_oid_segments(&pkg);
    for (path, raw) in &pkg.streams {
        let name = path.trim_start_matches('/');
        if name.contains('/') || !name.starts_with("Sheet") {
            continue;
        }
        // 这张图纸的记录在它的对象表里有没有位置，编号是不是在图纸的编号段里
        let walk = SheetChain::walk(&raw.data);
        page.listed.records += walk.live_records;
        page.listed.in_segment += walk
            .starts
            .iter()
            .filter_map(|at| parse_live_psm_header(&raw.data, *at))
            .filter_map(|header| raw.data.get(header.body_start..header.body_start + 4))
            .map(|oid| u32::from_le_bytes([oid[0], oid[1], oid[2], oid[3]]))
            .filter(|oid| {
                sheet_segments
                    .as_ref()
                    .is_none_or(|segments| segments.contains(&(oid >> 13)))
            })
            .count();
        let sheet_oid = name
            .strip_prefix("Sheet")
            .and_then(|number| number.parse::<u32>().ok());
        if let (Some(cluster), Some(sheet_oid)) = (cluster, sheet_oid) {
            if let Ok(order) = sheet_display_order_or_why(&cluster.data, &raw.data, sheet_oid) {
                page.listed.listed += order.ranks.len();
            }
        }
        for line in decode_iglines(&raw.data) {
            let stroke = vec![to_mm(line.start), to_mm(line.end)];
            if let Some((width, dashed)) = pen_of(line.index) {
                page.inked.push((stroke.clone(), width, dashed));
            }
            page.runs.insert(line.oid, stroke.clone());
            page.strokes.push(stroke);
        }
        for string in decode_iglinestrings(&raw.data) {
            let stroke: Stroke = string.vertices.iter().map(|v| to_mm(*v)).collect();
            if let Some((width, dashed)) = pen_of(string.index) {
                page.inked.push((stroke.clone(), width, dashed));
            }
            page.runs.insert(string.oid, stroke.clone());
            page.strokes.push(stroke);
        }
        for circle in decode_igcircles(&raw.data) {
            page.strokes.push(arc_stroke(
                to_mm(circle.center),
                circle.radius * 1000.0,
                0.0,
                TAU,
            ));
        }
        for arc in decode_igarcs(&raw.data) {
            // 末尾那个字节是走向：0 顺时针，1 逆时针
            let mut sweep = if arc.flag == 0 {
                -(arc.start_angle - arc.end_angle).rem_euclid(TAU)
            } else {
                (arc.end_angle - arc.start_angle).rem_euclid(TAU)
            };
            if sweep == 0.0 {
                sweep = TAU;
            }
            page.strokes.push(arc_stroke(
                to_mm(arc.center),
                arc.radius * 1000.0,
                arc.start_angle,
                sweep,
            ));
        }
        for text in decode_igtextboxes(&raw.data) {
            page.texts.push(PageText {
                text: text.text.trim().to_string(),
                at: to_mm((text.trailing_double_1, text.trailing_double_2)),
                rotation: text.rotation_rad,
                // 锚点字节的高半字节除以 3 的余数：0 左、1 中、2 右
                end: match (text.anchor_code >> 4) % 3 {
                    0 => -1,
                    2 => 1,
                    _ => 0,
                },
                height_mm: heights.get(&text.oid).copied(),
            });
        }
        for symbol in decode_igsymbols(&raw.data) {
            // 本体按读图的一方找的顺序来：先用图纸自己的符号定义，没有图形再去符号库找
            let reference = PidSymbolDefinitionRef {
                site: symbol.definition_site_ref,
                sheet: symbol.definition_sheet_ref,
            };
            let rel = site_paths.get(&symbol.jsite_ref);
            let cached: Option<Vec<Stroke>> = geometry
                .symbol_definition(reference)
                .map(|definition| {
                    let mut strokes = Vec::new();
                    for primitive in definition.visible_primitives() {
                        primitive_strokes(primitive, &mut strokes);
                    }
                    strokes
                })
                .filter(|strokes| strokes_extent(strokes).is_some());
            let own_body = cached.is_some();
            let from_library = match (sym_library_dir, rel) {
                (Some(dir), Some(rel)) if cached.is_none() => library
                    .entry(rel.clone())
                    .or_insert_with(|| library_strokes(dir, rel))
                    .clone(),
                _ => None,
            };
            let body = cached.or(from_library);
            let body: Option<Vec<Stroke>> = body.map(|strokes| {
                strokes
                    .into_iter()
                    .map(|stroke| stroke.into_iter().map(to_mm).collect())
                    .collect()
            });
            let mut read = PageSymbol {
                transform: symbol.transform,
                insertion_mm: to_mm(symbol.insertion),
                scale: symbol.uniform_scale,
                body,
                own_body,
                page_box: None,
                path: rel.cloned(),
            };
            let drawn = read.page_strokes();
            read.page_box = strokes_extent(&drawn);
            page.strokes.extend(drawn);
            page.symbols.insert(symbol.oid, read);
        }
    }
    Ok(page)
}

/// 原图里的一行字：内容、中心、半宽、方向。多行文字一行一条，句柄相同。
struct SourceText {
    /// 文字实体的句柄；块引用画出来的字是它的编号，和导出时记的出处是同一个数。
    handle: u64,
    /// 块引用画出来的字是模型空间里的哪个块引用画的；模型空间里自己的文字为空。
    within: Option<u64>,
    /// 写出来的样子：`%%c` 这类代码已经换成字符，多行文字的格式代码已经去掉。
    value: String,
    centre: (f64, f64),
    /// 这行字一半的宽度，图纸单位。
    half_width: f64,
    rotation: f64,
    /// 字高，图纸单位。
    height: f64,
    /// 原图上看不看得见（按图层）。
    shown: bool,
}

/// 原图里一处位号或线号占的地方。
#[derive(Clone, Copy)]
struct Lettered {
    centre: (f64, f64),
    half_width: f64,
    rotation: f64,
    /// 字高，图纸单位。
    height: f64,
}

impl Lettered {
    /// 这行字的一头：-1 左端、0 正中、1 右端。
    fn end(&self, end: i8) -> (f64, f64) {
        let along = rotated((f64::from(end) * self.half_width, 0.0), self.rotation);
        (self.centre.0 + along.0, self.centre.1 + along.1)
    }
}

fn rotated(v: (f64, f64), angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (v.0 * cos - v.1 * sin, v.0 * sin + v.1 * cos)
}

/// 一行字大概多宽：西文字符按字高的 0.6，其余按一个字高。
fn text_width(value: &str, height: f64) -> f64 {
    value
        .chars()
        .map(|c| if c.is_ascii() { 0.6 } else { 1.0 })
        .sum::<f64>()
        * height
}

/// 原图上的文字：模型空间里自己的，和块引用画出来的（块里的文字、块引用带的属性）。
/// 中心是估的：没有字体，字宽按字数算。
fn source_texts(doc: &Document) -> Vec<SourceText> {
    let mut out = Vec::new();
    let from_blocks = block_texts(doc);
    let own = doc.model_space_entities().map(|entity| {
        let handle = entity.common().handle.value();
        (entity, handle, is_shown(doc, entity), None::<u64>)
    });
    let drawn = from_blocks
        .iter()
        .map(|text| (&text.entity, text.key, text.shown, Some(text.within)));
    for (entity, handle, shown, within) in own.chain(drawn) {
        match entity {
            EntityType::Text(text) => {
                if text.value.trim().is_empty() {
                    continue;
                }
                let value = as_written(text.value.trim());
                let value = value.as_str();
                let height = text.height.abs();
                let factor = if text.width_factor > 0.0 {
                    text.width_factor
                } else {
                    1.0
                };
                let width = text_width(value, height) * factor;
                let insertion = (text.insertion_point.x, text.insertion_point.y);
                // 左对齐的文字只有插入点，其余对齐方式另带一个对齐点
                let aligned = text
                    .alignment_point
                    .map(|p| (p.x, p.y))
                    .filter(|p| distance(*p, insertion) > 1e-9);
                let centred = matches!(
                    text.horizontal_alignment,
                    TextHorizontalAlignment::Center | TextHorizontalAlignment::Middle
                );
                let right = matches!(text.horizontal_alignment, TextHorizontalAlignment::Right);
                let (origin, across) = match aligned {
                    Some(p) if centred => (p, 0.0),
                    Some(p) if right => (p, -width * 0.5),
                    _ => (insertion, width * 0.5),
                };
                let on_point = aligned.is_some() && (centred || right);
                let up = if on_point
                    && (matches!(text.horizontal_alignment, TextHorizontalAlignment::Middle)
                        || matches!(text.vertical_alignment, TextVerticalAlignment::Middle))
                {
                    0.0
                } else if on_point && matches!(text.vertical_alignment, TextVerticalAlignment::Top)
                {
                    -height * 0.5
                } else {
                    height * 0.5
                };
                let offset = rotated((across, up), text.rotation);
                out.push(SourceText {
                    handle,
                    within,
                    value: value.to_string(),
                    centre: (origin.0 + offset.0, origin.1 + offset.1),
                    half_width: width * 0.5,
                    rotation: text.rotation,
                    height,
                    shown,
                });
            }
            EntityType::MText(text) => {
                // 一段一行；行距是字高的 5/3 乘行距系数
                let lines: Vec<String> = parse_mtext(&text.value, true)
                    .paragraphs
                    .iter()
                    .map(|paragraph| paragraph.to_plain_text().trim().to_string())
                    .collect();
                let height = text.height.abs();
                let factor = if text.line_spacing_factor > 0.0 {
                    text.line_spacing_factor
                } else {
                    1.0
                };
                let pitch = height * factor * 5.0 / 3.0;
                let tall = height + pitch * lines.len().saturating_sub(1) as f64;
                // 整块字的顶边在对齐点上方多远
                let top = match text.attachment_point {
                    AttachmentPoint::TopLeft
                    | AttachmentPoint::TopCenter
                    | AttachmentPoint::TopRight => 0.0,
                    AttachmentPoint::BottomLeft
                    | AttachmentPoint::BottomCenter
                    | AttachmentPoint::BottomRight => tall,
                    _ => tall * 0.5,
                };
                for (row, line) in lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let width = text_width(line, height);
                    let across = match text.attachment_point {
                        AttachmentPoint::TopLeft
                        | AttachmentPoint::MiddleLeft
                        | AttachmentPoint::BottomLeft => width * 0.5,
                        AttachmentPoint::TopRight
                        | AttachmentPoint::MiddleRight
                        | AttachmentPoint::BottomRight => -width * 0.5,
                        _ => 0.0,
                    };
                    let up = top - height * 0.5 - pitch * row as f64;
                    let offset = rotated((across, up), text.rotation);
                    out.push(SourceText {
                        handle,
                        within,
                        value: line.clone(),
                        centre: (
                            text.insertion_point.x + offset.0,
                            text.insertion_point.y + offset.1,
                        ),
                        half_width: width * 0.5,
                        rotation: text.rotation,
                        height,
                        shown,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// 沿折线每隔 `step` 取一个点，两端都取。
fn sample(stroke: &[(f64, f64)], step: f64, out: &mut Vec<(f64, f64)>) {
    let finite = |p: &(f64, f64)| p.0.is_finite() && p.1.is_finite();
    if let [only] = stroke {
        if finite(only) {
            out.push(*only);
        }
        return;
    }
    for pair in stroke.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if !(finite(&a) && finite(&b)) {
            continue;
        }
        let steps = ((distance(a, b) / step).ceil() as usize).max(1);
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
}

/// 按格子放点，查一个点附近有没有点。格子边长就是“附近”的距离。
struct Grid {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<(f64, f64)>>,
}

impl Grid {
    fn new(cell: f64) -> Self {
        Self {
            cell,
            cells: HashMap::new(),
        }
    }

    fn key(&self, p: (f64, f64)) -> (i64, i64) {
        (
            (p.0 / self.cell).floor() as i64,
            (p.1 / self.cell).floor() as i64,
        )
    }

    fn insert(&mut self, p: (f64, f64)) {
        if p.0.is_finite() && p.1.is_finite() {
            self.cells.entry(self.key(p)).or_default().push(p);
        }
    }

    fn near(&self, p: (f64, f64)) -> bool {
        let (kx, ky) = self.key(p);
        (kx - 1..=kx + 1).any(|ix| {
            (ky - 1..=ky + 1).any(|iy| {
                self.cells
                    .get(&(ix, iy))
                    .is_some_and(|points| points.iter().any(|q| distance(*q, p) <= self.cell))
            })
        })
    }
}

/// 一条线的笔：线宽（毫米）和是不是虚线。
type Pen = (f64, bool);

/// 导出图上的线取的点，按格子放，每个点记着它那条线的笔。
struct PenGrid {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<((f64, f64), Pen)>>,
}

impl PenGrid {
    fn new(cell: f64) -> Self {
        Self {
            cell,
            cells: HashMap::new(),
        }
    }

    fn key(&self, p: (f64, f64)) -> (i64, i64) {
        (
            (p.0 / self.cell).floor() as i64,
            (p.1 / self.cell).floor() as i64,
        )
    }

    fn insert(&mut self, p: (f64, f64), pen: Pen) {
        self.cells.entry(self.key(p)).or_default().push((p, pen));
    }

    /// 离这个点不超过一格远的线，一条一条把它的笔给 `seen` 看；`seen` 返回真就不再往下看。
    /// 签名、徽标那样线很密的地方，几格里的点成千上万，问的事有了答案就该停。
    fn visit(&self, p: (f64, f64), mut seen: impl FnMut(Pen) -> bool) {
        let (cx, cy) = self.key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for (q, pen) in self.cells.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    if distance(p, *q) <= self.cell && seen(*pen) {
                        return;
                    }
                }
            }
        }
    }

    /// 离这个点不超过一格远的线各是什么笔画的，一样的笔只算一种。交叉的地方会有好几种。
    fn near(&self, p: (f64, f64)) -> Vec<Pen> {
        let mut pens: Vec<Pen> = Vec::new();
        self.visit(p, |pen| {
            if !pens.contains(&pen) {
                pens.push(pen);
            }
            false
        });
        pens
    }
}

/// 把导出的 `.pid` 读回来，和原图 `doc` 比图面。`sources` 是导出时记下的各图形出处，
/// `sym_library_dir` 是符号库目录，`.pid` 没带符号本体时去那里找。
pub fn audit_sheet_layout(
    doc: &Document,
    sources: &[SourceGraphic],
    pid_bytes: &[u8],
    sym_library_dir: Option<&Path>,
) -> Result<SheetLayoutAudit, String> {
    let page = read_page(pid_bytes, sym_library_dir)?;
    Ok(audit_page(doc, sources, &SourcePaper::of(doc), &page))
}

fn audit_page(
    doc: &Document,
    sources: &[SourceGraphic],
    paper: &SourcePaper,
    page: &Page,
) -> SheetLayoutAudit {
    // 同一个图形在原图和页面上的位置，一对一
    let mut pairs: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for source in sources {
        match source {
            SourceGraphic::Symbol {
                oid, bbox, entity, ..
            } => {
                if let Some(symbol) = page.symbols.get(oid) {
                    // 是块引用的，以块引用自己画出来的范围为准
                    let graphic = symbol_graphic(doc, (*entity).map(Handle::new), *bbox);
                    // 不知道本体有多大时，拿插入点当中心
                    let got = symbol.page_box.map_or(symbol.insertion_mm, centre);
                    pairs.push((centre(graphic), got));
                }
            }
            SourceGraphic::Run { oid, points } => {
                if let Some(stroke) = page.runs.get(oid) {
                    pairs.extend(points.iter().copied().zip(stroke.iter().copied()));
                }
            }
            SourceGraphic::Text { .. } => {}
        }
    }
    let fitted = Mapping::fitted(&pairs);
    let (reference, mapping) = if paper.framed {
        ("paper", Some(Mapping::paper_onto_page(paper, page.page_mm)))
    } else {
        ("fit", fitted)
    };
    let residuals: Vec<f64> = fitted
        .map(|fit| {
            pairs
                .iter()
                .map(|(source, got)| distance(fit.apply(*source), *got))
                .collect()
        })
        .unwrap_or_default();

    // 整体：各图形普遍偏了多少（取中位数，个别偏得远的不算数），整体放大缩小了多少
    let mut content_offset_mm = None;
    let mut content_size_ratio = None;
    if let (true, Some(mapping), Some(fit)) = (paper.framed, mapping, fitted) {
        let shift = |axis: fn((f64, f64)) -> f64| {
            let mut gaps: Vec<f64> = pairs
                .iter()
                .map(|(source, got)| axis(*got) - axis(mapping.apply(*source)))
                .collect();
            median_of(&mut gaps)
        };
        content_offset_mm = Some(r3(shift(|p| p.0).hypot(shift(|p| p.1))));
        content_size_ratio = Some(r3(fit.scale / mapping.scale));
    }

    let paper_mm = paper.size_mm();
    let fits = |page: f64, paper: f64| paper > 0.0 && (page / paper - 1.0).abs() <= 0.03;
    let frame = Frame::of(doc, paper);
    SheetLayoutAudit {
        paper_framed: paper.framed,
        paper_mm: (r3(paper_mm.0), r3(paper_mm.1)),
        page_mm: (r3(page.page_mm.0), r3(page.page_mm.1)),
        page_fits_paper: fits(page.page_mm.0, paper_mm.0) && fits(page.page_mm.1, paper_mm.1),
        border_frame: page.border_frame,
        reference,
        fitted_scale: fitted.map(|fit| r3(fit.scale * paper.upm)),
        layout_residual_mm: Spread::of(residuals),
        content_offset_mm,
        content_size_ratio,
        symbols: audit_symbols(doc, sources, page, mapping, fitted),
        runs: audit_runs(sources, page, mapping, &frame),
        texts: audit_texts(doc, sources, page, mapping),
        coverage: audit_coverage(doc, sources, paper, page, mapping, &frame),
        loose: LooseCensus::default(),
        sheet_table: page.listed,
    }
}

fn audit_symbols(
    doc: &Document,
    sources: &[SourceGraphic],
    page: &Page,
    mapping: Option<Mapping>,
    fitted: Option<Mapping>,
) -> SymbolAudit {
    let mut audit = SymbolAudit::default();
    let (mut offsets, mut ratios, mut findings) = (Vec::new(), Vec::new(), Vec::new());
    let mut fitted_ratios = Vec::new();
    for source in sources {
        let SourceGraphic::Symbol {
            oid,
            bbox,
            at,
            entity,
            ..
        } = source
        else {
            continue;
        };
        audit.written += 1;
        let Some(symbol) = page.symbols.get(oid) else {
            continue;
        };
        audit.read_back += 1;
        if symbol.page_box.is_some() {
            audit.with_body += 1;
        }
        if symbol.own_body {
            audit.own_body += 1;
        }
        // 是块引用的，以块引用自己画出来的范围为准
        let bbox = &symbol_graphic(doc, (*entity).map(Handle::new), *bbox);
        // 这个符号在 findings 里的位置，后面补转角用
        let mut slot: Option<usize> = None;

        // 横竖：原图的外框和页面上的外框都明显是横的或竖的才比
        let mut lies_alike = None;
        if let Some(on_page) = symbol.page_box {
            let (source_lies, page_lies) = (lies(*bbox), lies(on_page));
            if source_lies != 0 && page_lies != 0 {
                audit.lying += 1;
                lies_alike = Some(source_lies == page_lies);
                if source_lies == page_lies {
                    audit.lying_kept += 1;
                }
            }
        }

        if let Some(mapping) = mapping {
            let (low, high) = (
                mapping.apply((bbox.0, bbox.1)),
                mapping.apply((bbox.2, bbox.3)),
            );
            let expected: Rect = (low.0, low.1, high.0, high.1);
            let expected_long = long_side(expected).max(1e-9);
            // 不知道本体有多大时，只看插入点离原图图形的外框多远：
            // 符号的原点不一定在图形正中，落在外框里就算到位
            let (offset, ratio) = match symbol.page_box {
                Some(on_page) => (
                    distance(centre(on_page), centre(expected)),
                    Some(long_side(on_page) / expected_long),
                ),
                None => (distance_to_rect(symbol.insertion_mm, expected), None),
            };
            offsets.push(offset);
            if let Some(ratio) = ratio {
                ratios.push(ratio);
            }
            if offset <= (0.25 * expected_long).max(2.0)
                && ratio.is_none_or(|r| (0.8..=1.25).contains(&r))
            {
                audit.in_place += 1;
            }
            findings.push(SymbolFinding {
                oid: *oid,
                symbol: symbol.path.clone(),
                at: *at,
                centre_offset_mm: r3(offset),
                size_ratio: ratio.map(r3),
                expected_box: round_rect(expected),
                page_box: symbol.page_box.map(round_rect),
                insertion_mm: (r3(symbol.insertion_mm.0), r3(symbol.insertion_mm.1)),
                scale: r3(symbol.scale),
                turn_deg: r3(symbol.rotation().to_degrees()),
                mirrored: symbol.mirrored(),
                source_turn_deg: None,
                turn_off: false,
            });
            slot = Some(findings.len() - 1);
        }

        // 不管整体摆在哪，按导出图自己的整体比例再比一遍
        if let (Some(fit), Some(on_page)) = (fitted, symbol.page_box) {
            let (low, high) = (fit.apply((bbox.0, bbox.1)), fit.apply((bbox.2, bbox.3)));
            let expected: Rect = (low.0, low.1, high.0, high.1);
            let expected_long = long_side(expected).max(1e-9);
            let ratio = long_side(on_page) / expected_long;
            fitted_ratios.push(ratio);
            if distance(centre(on_page), centre(expected)) <= (0.25 * expected_long).max(2.0)
                && (0.8..=1.25).contains(&ratio)
            {
                audit.in_proportion += 1;
            }
        }

        // 原图是块引用的，转角和镜像以块引用为准
        let reference = (*entity)
            .and_then(|handle| doc.get_entity(Handle::new(handle)))
            .and_then(|entity| match entity {
                EntityType::Insert(insert) => Some(insert),
                _ => None,
            });
        let Some(insert) = reference else {
            continue;
        };
        audit.block_refs += 1;
        let (sx, sy) = (insert.x_scale(), insert.y_scale());
        // 上下翻转等于左右翻转再转半圈
        let source_turn = insert.rotation + if sy < 0.0 { PI } else { 0.0 };
        let source_flip = (sx < 0.0) != (sy < 0.0);
        let same = angle_gap(symbol.rotation(), source_turn) <= TURN_SLACK;
        if let Some(index) = slot {
            findings[index].source_turn_deg = Some(r3(source_turn.to_degrees()));
        }
        if angle_gap(source_turn, 0.0) > TURN_SLACK {
            audit.turned += 1;
            if same {
                audit.turned_kept += 1;
            }
        }
        let by_quarters = [FRAC_PI_2, 3.0 * FRAC_PI_2]
            .iter()
            .any(|quarter| angle_gap(symbol.rotation() - source_turn, *quarter) <= TURN_SLACK);
        if same {
            audit.turn_same += 1;
        } else if by_quarters && lies_alike == Some(true) {
            audit.turn_by_shape += 1;
        } else {
            audit.turn_off += 1;
            if let Some(index) = slot {
                findings[index].turn_off = true;
            }
        }
        match (source_flip, symbol.mirrored()) {
            (true, true) => {
                audit.mirrored += 1;
                audit.mirrored_kept += 1;
            }
            (true, false) => audit.mirrored += 1,
            (false, true) => audit.mirrored_wrongly += 1,
            (false, false) => {}
        }
    }
    // 转角对不上的排前面，其余按偏差从大到小
    findings.sort_by(|a, b| {
        b.turn_off
            .cmp(&a.turn_off)
            .then(b.centre_offset_mm.total_cmp(&a.centre_offset_mm))
    });
    findings.truncate(8);
    audit.worst = findings;
    audit.centre_offset_mm = Spread::of(offsets);
    audit.size_ratio = RatioSpread::of(ratios);
    audit.size_ratio_fitted = RatioSpread::of(fitted_ratios);
    audit
}

/// `frame` 是原图的图框（[`Frame::of`]，不管导出时带没带）。
fn audit_runs(
    sources: &[SourceGraphic],
    page: &Page,
    mapping: Option<Mapping>,
    frame: &Frame,
) -> RunAudit {
    let mut audit = RunAudit::default();
    let mut offsets = Vec::new();
    for source in sources {
        let SourceGraphic::Run { oid, points } = source else {
            continue;
        };
        audit.written += 1;
        if !points.is_empty() && points.iter().all(|p| frame.holds(*p)) {
            audit.in_frame += 1;
        }
        let Some(stroke) = page.runs.get(oid) else {
            continue;
        };
        audit.read_back += 1;
        if stroke.len() != points.len() {
            audit.reshaped += 1;
        }
        if let Some(mapping) = mapping {
            offsets.extend(
                points
                    .iter()
                    .zip(stroke)
                    .map(|(source, got)| distance(mapping.apply(*source), *got)),
            );
        }
    }
    audit.offset_mm = Spread::of(offsets);
    audit
}

fn audit_texts(
    doc: &Document,
    sources: &[SourceGraphic],
    page: &Page,
    mapping: Option<Mapping>,
) -> TextAudit {
    let mut audit = TextAudit::default();
    let drawn = source_texts(doc);
    // 多行文字一个句柄下有好几行
    let mut by_handle: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (index, text) in drawn.iter().enumerate() {
        by_handle.entry(text.handle).or_default().push(index);
    }
    // 已经有文字照着写了的原图字，不能再算作别的文字的出处
    let mut spoken_for: BTreeSet<u64> = sources
        .iter()
        .filter_map(|source| match source {
            SourceGraphic::Text { handles, .. } => Some(handles),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    let mut taken = vec![false; page.texts.len()];
    let mut offsets = Vec::new();
    for source in sources {
        let SourceGraphic::Text {
            text,
            handles,
            near,
        } = source
        else {
            continue;
        };
        audit.listed += 1;
        let wanted = text.trim();

        // 这处文字在原图里占的地方。两行拼成一处写的位号取两行的正中，只按中心比。
        let named: Vec<&SourceText> = handles
            .iter()
            .filter_map(|handle| by_handle.get(handle))
            .filter_map(|lines| {
                // 是多行文字的话，按内容认是哪一行
                lines
                    .iter()
                    .map(|index| &drawn[*index])
                    .find(|line| line.value == wanted)
                    .or_else(|| lines.first().map(|index| &drawn[*index]))
            })
            .collect();
        let lettered = match named.as_slice() {
            [] => {
                let nearest = drawn
                    .iter()
                    .filter(|t| t.value == wanted && !spoken_for.contains(&t.handle))
                    .min_by(|a, b| distance(a.centre, *near).total_cmp(&distance(b.centre, *near)));
                let Some(found) = nearest else {
                    stray(&mut audit.strays, wanted, "unlocated", *near, None);
                    continue;
                };
                spoken_for.insert(found.handle);
                Lettered {
                    centre: found.centre,
                    half_width: found.half_width,
                    rotation: found.rotation,
                    height: found.height,
                }
            }
            [one] => Lettered {
                centre: one.centre,
                half_width: one.half_width,
                rotation: one.rotation,
                height: one.height,
            },
            several => {
                let count = several.len() as f64;
                Lettered {
                    centre: (
                        several.iter().map(|t| t.centre.0).sum::<f64>() / count,
                        several.iter().map(|t| t.centre.1).sum::<f64>() / count,
                    ),
                    half_width: 0.0,
                    rotation: several[0].rotation,
                    height: several[0].height,
                }
            }
        };
        audit.located += 1;
        let Some(mapping) = mapping else {
            continue;
        };

        // 读回来的字从哪一头写起，就和原图这行字的同一头比
        let nearest = page
            .texts
            .iter()
            .enumerate()
            .filter(|(index, got)| !taken[*index] && got.text == wanted)
            .map(|(index, got)| {
                let expected = mapping.apply(lettered.end(got.end));
                (index, got, distance(got.at, expected))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((index, got, offset)) = nearest else {
            stray(&mut audit.strays, wanted, "missing", lettered.centre, None);
            continue;
        };
        taken[index] = true;
        audit.read_back += 1;
        offsets.push(offset);
        let in_place = offset <= TEXT_IN_PLACE_MM;
        let same_way = angle_gap(got.rotation, lettered.rotation) <= TURN_SLACK;
        if in_place {
            audit.in_place += 1;
        }
        if angle_gap(lettered.rotation, 0.0) > TURN_SLACK {
            audit.turned += 1;
            if same_way {
                audit.turned_kept += 1;
            }
        }
        // 字高：原图的字高按页面的比例算，和读回来的文字样式里的字高比
        let wanted_height = lettered.height * mapping.scale;
        if wanted_height > 0.0 {
            audit.sized += 1;
            if got
                .height_mm
                .is_some_and(|height| (height / wanted_height - 1.0).abs() <= 0.05)
            {
                audit.sized_kept += 1;
            } else {
                audit.height_differences.push(HeightDifference {
                    source_handles: handles.clone(),
                    page_index: index,
                    expected_mm: wanted_height,
                    actual_mm: got.height_mm,
                });
            }
        }
        if !in_place {
            let at = lettered.centre;
            stray(&mut audit.strays, wanted, "moved", at, Some(offset));
        } else if !same_way {
            let at = lettered.centre;
            stray(&mut audit.strays, wanted, "turned", at, Some(offset));
        }
    }
    audit.centre_offset_mm = Spread::of(offsets);
    audit
}

/// `frame` 是原图的图框（[`Frame::of`]，不管导出时带没带）。
fn audit_coverage(
    doc: &Document,
    sources: &[SourceGraphic],
    paper: &SourcePaper,
    page: &Page,
    mapping: Option<Mapping>,
    frame: &Frame,
) -> CoverageAudit {
    let mut audit = CoverageAudit::default();
    let Some(mapping) = mapping else {
        return audit;
    };

    // 导出图上所有的线取点，按格子放好
    let mut drawn = Grid::new(FOUND_WITHIN_MM);
    let mut points = Vec::new();
    for stroke in &page.strokes {
        points.clear();
        sample(stroke, EXPORT_STEP_MM, &mut points);
        for point in &points {
            drawn.insert(*point);
        }
    }

    let mut symbol_members: BTreeSet<u64> = BTreeSet::new();
    let mut run_segments: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for source in sources {
        match source {
            SourceGraphic::Symbol {
                entity, members, ..
            } => {
                symbol_members.extend(members.iter().copied());
                symbol_members.extend(entity.iter().copied());
            }
            SourceGraphic::Run { points, .. } => {
                run_segments.extend(points.windows(2).map(|pair| (pair[0], pair[1])));
            }
            SourceGraphic::Text { .. } => {}
        }
    }

    // 只数图纸范围里的，丢在图纸外的不算
    let (low, high) = (
        mapping.apply((paper.rect.0, paper.rect.1)),
        mapping.apply((paper.rect.2, paper.rect.3)),
    );
    let margin = 0.005 * (high.0 - low.0).abs();
    let inside = |p: (f64, f64)| {
        p.0 >= low.0 - margin
            && p.0 <= high.0 + margin
            && p.1 >= low.1 - margin
            && p.1 <= high.1 + margin
    };
    let on_run = 0.5 * paper.upm;

    /// 原图一个实体算哪一类。
    #[derive(Clone, Copy)]
    enum Kind {
        Symbol,
        Pipe,
        Frame,
        Loose,
    }

    // 导出图顶层的线和折线取点，每个点记着那条线的笔：比原图的线在导出图上是不是照样的粗细、虚实
    let mut pens = PenGrid::new(LOOK_WITHIN_MM);
    for (stroke, width_mm, dashed) in &page.inked {
        points.clear();
        sample(stroke, EXPORT_STEP_MM, &mut points);
        for point in &points {
            pens.insert(*point, (*width_mm, *dashed));
        }
    }

    let mut strokes: Vec<(Stroke, SourceLook)> = Vec::new();
    for entity in doc.model_space_entities() {
        // 原图里看不见的不算
        if !is_shown(doc, entity) {
            continue;
        }
        strokes.clear();
        let unsampled = &mut audit.unsampled_entities;
        entity_drawn(doc, entity, 0, &Outer::TOP, &mut strokes, unsampled);
        if strokes.is_empty() {
            continue;
        }
        let handle = entity.common().handle.value();
        let kind = if symbol_members.contains(&handle) {
            Kind::Symbol
        } else if !matches!(entity, EntityType::Insert(_))
            && strokes
                .iter()
                .all(|(stroke, _)| lies_on_runs(stroke, &run_segments, on_run))
        {
            Kind::Pipe
        } else if frame.draws(handle) {
            Kind::Frame
        } else {
            Kind::Loose
        };
        let mut strayed = false;
        for (stroke, look) in &strokes {
            // 导出时这条线该写成什么样子
            let written = look.written(mapping.scale);
            let width_mm = written.pen_width_mm().unwrap_or(0.0);
            let dashed = written.is_dashed();
            let on_page: Stroke = stroke.iter().map(|p| mapping.apply(*p)).collect();
            points.clear();
            sample(&on_page, SOURCE_STEP_MM, &mut points);
            for point in points.iter().filter(|p| inside(**p)) {
                let share = match kind {
                    Kind::Symbol => &mut audit.symbols,
                    Kind::Pipe => &mut audit.pipes,
                    Kind::Frame => &mut audit.frame,
                    // 画进标题栏、画到内框外面的部分，也算图框的
                    Kind::Loose if !frame.keeps(mapping.back(*point)) => &mut audit.frame,
                    Kind::Loose => &mut audit.others,
                };
                share.count(drawn.near(*point));
                // 写成了符号的不比粗细：符号库的符号有自己的线。填充的边界也不比：原图上那里没有线
                if matches!(kind, Kind::Symbol) || look.fill {
                    continue;
                }
                // 那个点跟前的线里有一条样子对的就算：交叉处还有别的线经过
                let (mut width_kept, mut dashed_there, mut solid_there) = (false, false, false);
                pens.visit(*point, |pen| {
                    width_kept |= (pen.0 - width_mm).abs() <= WIDTH_SAME_MM;
                    dashed_there |= pen.1;
                    solid_there |= !pen.1;
                    // 粗细对的、虚实对的都见到了，不用再看
                    width_kept && if dashed { dashed_there } else { solid_there }
                });
                if !(dashed_there || solid_there) {
                    continue;
                }
                audit.widths.count(width_kept);
                // 原图的虚线，那里有虚线就算；原图的实线，那里的线全是虚线才算画成了虚线
                let dash_kept = if dashed { dashed_there } else { solid_there };
                if dashed {
                    audit.dashes.count(dash_kept);
                } else {
                    audit.solid_drawn_dashed += usize::from(!dash_kept);
                }
                // 没照原图画的列出来，一个实体列一处
                let listed = strayed || audit.look_strays.len() >= LOOK_STRAYS_LISTED;
                if !(width_kept && dash_kept) && !listed {
                    strayed = true;
                    audit.look_strays.push(LookStray {
                        handle,
                        source_at: mapping.back(*point),
                        width_mm,
                        dashed,
                        drawn: pens.near(*point),
                    });
                }
            }
        }
    }
    audit.widths.close();
    audit.dashes.close();
    audit.symbols.close();
    audit.pipes.close();
    audit.frame.close();
    audit.others.close();

    // 原图的字：导出图里同样内容的字，写起的那一头离原图位置不到 5 毫米的算出现
    let mut taken = vec![false; page.texts.len()];
    for text in source_texts(doc) {
        // 关掉的图层上的、小到只剩一个点的不算；写成了符号的块引用里的字不算，符号库的符号自己有
        let too_small = text.height > 0.0 && text.height * mapping.scale < LEGIBLE_MM;
        let of_a_symbol = text
            .within
            .is_some_and(|insert| symbol_members.contains(&insert));
        if !text.shown || too_small || of_a_symbol || !frame.on_sheet(text.centre) {
            continue;
        }
        // 图框标题栏里的字：模板的图框还在的图上不算（模板自己有标题栏），用原图图框的图上另数
        let framed = frame.holds(text.centre) || frame.draws(text.within.unwrap_or(text.handle));
        if framed && page.border_frame {
            continue;
        }
        let lettered = Lettered {
            centre: text.centre,
            half_width: text.half_width,
            rotation: text.rotation,
            height: text.height,
        };
        let nearest = page
            .texts
            .iter()
            .enumerate()
            .filter(|(index, got)| !taken[*index] && got.text.trim() == text.value)
            .map(|(index, got)| {
                let expected = mapping.apply(lettered.end(got.end));
                (index, distance(got.at, expected))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, offset)| *offset <= TEXT_IN_PLACE_MM);
        if let Some((index, _)) = nearest {
            taken[index] = true;
        }
        let share = if framed {
            &mut audit.frame_texts
        } else {
            &mut audit.texts
        };
        share.count(nearest.is_some());
    }
    audit.texts.close();
    audit.frame_texts.close();
    audit
}

#[cfg(test)]
mod tests {
    use super::super::loose::bulge_points;
    use super::super::sheet_layout::tests::{border, define_block, line};
    use super::*;
    use crate::io::pid_convert::{
        convert_document_to_dual, promote_semantics_to_author, promote_sheet_to_author,
        save_author_document_to_dual, sync_author_after_edit, ConvertOptions,
    };
    use document::entities::{Insert, Line, Text};
    use document::tables::layer::Layer;
    use document::types::Vector3;
    use std::path::PathBuf;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// 一张空页，带着模板自己的图框对象。
    fn empty_page(page_mm: (f64, f64)) -> Page {
        Page {
            page_mm,
            border_frame: true,
            symbols: BTreeMap::new(),
            runs: BTreeMap::new(),
            strokes: Vec::new(),
            inked: Vec::new(),
            texts: Vec::new(),
            listed: ListedAudit::default(),
        }
    }

    /// 页面上的一个符号：本体是从 `(x0, y0)` 到 `(x1, y1)` 的一笔。
    fn page_symbol(transform: [f64; 4], insertion_mm: (f64, f64), stroke: Rect) -> PageSymbol {
        let mut symbol = PageSymbol {
            transform,
            insertion_mm,
            scale: 1.0,
            body: Some(vec![vec![(stroke.0, stroke.1), (stroke.2, stroke.3)]]),
            own_body: true,
            page_box: None,
            path: None,
        };
        symbol.page_box = strokes_extent(&symbol.page_strokes());
        symbol
    }

    /// 一张 A1 图：图框、一个转了 90 度的阀门块、一条管线。返回图和各图形的出处。
    fn sheet_with_a_turned_valve() -> (Document, Vec<SourceGraphic>) {
        let mut doc = Document::new();
        border(&mut doc, (0.0, 0.0, 841.0, 594.0));
        // 阀门块横着画，长 6，基点离左端 1：不对称，转反了看得出来
        define_block(&mut doc, "VALVE", (-1.0, 0.0, 5.0, 0.0));
        let valve = Insert::new("VALVE", Vector3::new(400.0, 300.0, 0.0)).with_rotation(FRAC_PI_2);
        let handle = doc.add_entity(EntityType::Insert(valve)).unwrap().value();
        line(&mut doc, (100.0, 200.0), (300.0, 200.0));
        let sources = vec![
            SourceGraphic::Symbol {
                oid: 200,
                // 逆时针转了 90 度以后是竖的一笔，从基点下面 1 到上面 5
                bbox: (400.0, 299.0, 400.0, 305.0),
                at: (400.0, 300.0),
                entity: Some(handle),
                members: vec![handle],
            },
            SourceGraphic::Run {
                oid: 201,
                points: vec![(100.0, 200.0), (300.0, 200.0)],
            },
        ];
        (doc, sources)
    }

    #[test]
    fn a_fit_recovers_the_scale_and_the_shift_between_two_sets_of_points() {
        let pairs: Vec<((f64, f64), (f64, f64))> = [(0.0, 0.0), (100.0, 0.0), (40.0, 70.0)]
            .iter()
            .map(|p| (*p, (p.0 * 0.5 + 12.0, p.1 * 0.5 - 7.0)))
            .collect();
        let fit = Mapping::fitted(&pairs).unwrap();
        assert!(close(fit.scale, 0.5) && close(fit.dx, 12.0) && close(fit.dy, -7.0));
        assert!(Mapping::fitted(&pairs[..1]).is_none());
    }

    /// 个别离得远的点不带偏整体：十个点原样不动、一个点偏出 200，算出来仍是原样。
    #[test]
    fn a_fit_is_not_pulled_off_by_a_stray_point() {
        let mut pairs: Vec<((f64, f64), (f64, f64))> = (0..10)
            .map(|k| {
                let p = (f64::from(k) * 37.0, f64::from(k % 3) * 55.0);
                (p, p)
            })
            .collect();
        pairs.push(((400.0, 400.0), (600.0, 400.0)));
        let fit = Mapping::fitted(&pairs).unwrap();
        assert!(
            close(fit.scale, 1.0) && close(fit.dx, 0.0) && close(fit.dy, 0.0),
            "{fit:?}"
        );
    }

    /// 凸度为 1 的一段是逆时针的半圆。
    #[test]
    fn a_bulge_of_one_draws_half_a_circle() {
        let mut stroke = vec![(0.0, 0.0)];
        bulge_points((0.0, 0.0), (10.0, 0.0), 1.0, &mut stroke);
        let last = stroke[stroke.len() - 1];
        assert!(close(last.0, 10.0) && close(last.1, 0.0), "{last:?}");
        let lowest = stroke.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        assert!(close(lowest, -5.0), "{lowest}");
        for p in &stroke {
            assert!(close(distance(*p, (5.0, 0.0)), 5.0), "{p:?}");
        }
    }

    /// 原图的阀门逆时针转了 90 度。导出时转角写成 0，或者朝反方向转，核对结果里都对不上；
    /// 按原图的转角写，就对得上。
    #[test]
    fn a_symbol_written_unturned_is_told_from_one_turned_as_the_drawing_turns_it() {
        let (doc, sources) = sheet_with_a_turned_valve();
        let paper = SourcePaper::of(&doc);
        assert!(paper.framed, "{paper:?}");

        let mut page = empty_page((841.0, 594.0));
        page.runs.insert(201, vec![(100.0, 200.0), (300.0, 200.0)]);
        page.symbols.insert(
            200,
            page_symbol([1.0, 0.0, 0.0, 1.0], (400.0, 300.0), (-1.0, 0.0, 5.0, 0.0)),
        );
        let unturned = audit_page(&doc, &sources, &paper, &page);
        assert_eq!(unturned.reference, "paper");
        assert!(unturned.page_fits_paper);
        assert_eq!(
            (unturned.symbols.written, unturned.symbols.read_back),
            (1, 1)
        );
        assert_eq!(
            (unturned.symbols.lying, unturned.symbols.lying_kept),
            (1, 0)
        );
        assert_eq!(
            (unturned.symbols.turned, unturned.symbols.turned_kept),
            (1, 0)
        );
        assert_eq!(unturned.symbols.turn_off, 1);
        assert!(unturned.runs.offset_mm.max < 1e-6, "{unturned:?}");

        // 顺时针转：本体的 +x 落在页面的 -y 上，竖是竖了，朝向反了，也偏了 4 毫米
        page.symbols.insert(
            200,
            page_symbol([0.0, -1.0, 1.0, 0.0], (400.0, 300.0), (-1.0, 0.0, 5.0, 0.0)),
        );
        let backwards = audit_page(&doc, &sources, &paper, &page);
        assert_eq!(
            (backwards.symbols.lying, backwards.symbols.lying_kept),
            (1, 1)
        );
        assert_eq!(
            (backwards.symbols.turned, backwards.symbols.turned_kept),
            (1, 0)
        );
        assert_eq!(
            (backwards.symbols.turn_same, backwards.symbols.turn_off),
            (0, 1)
        );
        assert_eq!(backwards.symbols.in_place, 0);
        assert!(
            close(backwards.symbols.centre_offset_mm.max, 4.0),
            "{backwards:?}"
        );

        // 逆时针转：本体的 +x 落在页面的 +y 上
        page.symbols.insert(
            200,
            page_symbol([0.0, 1.0, -1.0, 0.0], (400.0, 300.0), (-1.0, 0.0, 5.0, 0.0)),
        );
        let turned = audit_page(&doc, &sources, &paper, &page);
        assert_eq!((turned.symbols.lying, turned.symbols.lying_kept), (1, 1));
        assert_eq!((turned.symbols.turned, turned.symbols.turned_kept), (1, 1));
        assert_eq!(turned.symbols.turn_same, 1);
        assert_eq!(turned.symbols.in_place, 1);
        assert!(turned.symbols.centre_offset_mm.max < 1e-6, "{turned:?}");
    }

    /// 符号画成原图的五分之一大、又偏出 30 毫米，不算放对。
    #[test]
    fn a_symbol_too_small_and_off_its_place_is_not_in_place() {
        let (doc, sources) = sheet_with_a_turned_valve();
        let paper = SourcePaper::of(&doc);
        let mut page = empty_page((841.0, 594.0));
        page.runs.insert(201, vec![(100.0, 200.0), (300.0, 200.0)]);
        page.symbols.insert(
            200,
            page_symbol([0.0, 1.0, -1.0, 0.0], (430.0, 301.6), (-0.2, 0.0, 1.0, 0.0)),
        );
        let audit = audit_page(&doc, &sources, &paper, &page);
        assert_eq!(audit.symbols.in_place, 0);
        assert!(close(audit.symbols.centre_offset_mm.max, 30.0), "{audit:?}");
        assert!(close(audit.symbols.size_ratio.median, 0.2), "{audit:?}");
    }

    /// 原图上一条没识别的线：导出图里没有它，出现率是 0；带上了，就是 1。
    /// 图框由模板自带，不在导出的线里，所以这里单拿那条线来数。
    #[test]
    fn a_line_the_drawing_draws_counts_once_the_written_sheet_carries_it() {
        let mut doc = Document::new();
        line(&mut doc, (100.0, 400.0), (200.0, 400.0));
        let sources = vec![SourceGraphic::Run {
            oid: 201,
            points: vec![(100.0, 200.0), (300.0, 200.0)],
        }];
        // 没有图框，图纸范围直接给
        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: true,
            upm: 1.0,
        };
        let mut page = empty_page((841.0, 594.0));
        page.runs.insert(201, vec![(100.0, 200.0), (300.0, 200.0)]);
        page.strokes.push(vec![(100.0, 200.0), (300.0, 200.0)]);
        let without = audit_page(&doc, &sources, &paper, &page);
        assert!(without.coverage.others.samples > 40, "{without:?}");
        assert_eq!(without.coverage.others.found, 0);

        page.strokes.push(vec![(100.0, 400.0), (200.0, 400.0)]);
        let with = audit_page(&doc, &sources, &paper, &page);
        assert_eq!(with.coverage.others.found, with.coverage.others.samples);
        assert!(close(with.coverage.others.ratio, 1.0));
    }

    /// 出现率：关掉的图层上的线和字不算；图框单独数，不算进其余图形；原图的字按内容和位置找。
    #[test]
    fn coverage_counts_the_frame_apart_and_leaves_out_what_the_drawing_hides() {
        let mut doc = Document::new();
        border(&mut doc, (0.0, 0.0, 841.0, 594.0));
        // 一根没识别的线，导出图里有
        line(&mut doc, (100.0, 300.0), (200.0, 300.0));
        // 关掉的图层上的一根线、一处字
        let mut off = Layer::new("HiddenObjects");
        off.turn_off();
        doc.layers.add(off).unwrap();
        let mut hidden = Line::from_points(
            Vector3::new(100.0, 450.0, 0.0),
            Vector3::new(700.0, 450.0, 0.0),
        );
        hidden.common.layer = "HiddenObjects".to_string();
        doc.add_entity(EntityType::Line(hidden)).unwrap();
        let mut secret =
            Text::with_value("SECRET", Vector3::new(300.0, 450.0, 0.0)).with_height(3.0);
        secret.common.layer = "HiddenObjects".to_string();
        doc.add_entity(EntityType::Text(secret)).unwrap();
        // 两处说明：一处导出图里照原样写了，一处没写
        for (value, x) in [("说明", 500.0), ("没写的", 600.0)] {
            let note = Text::with_value(value, Vector3::new(x, 400.0, 0.0)).with_height(3.0);
            doc.add_entity(EntityType::Text(note)).unwrap();
        }

        let paper = SourcePaper::of(&doc);
        assert!(paper.framed);
        let mut page = empty_page((841.0, 594.0));
        page.strokes.push(vec![(100.0, 300.0), (200.0, 300.0)]);
        // 左对齐的字：写起的那一头在插入点上方半个字高
        page.texts.push(PageText {
            text: "说明".to_string(),
            at: (500.0, 401.5),
            rotation: 0.0,
            end: -1,
            height_mm: None,
        });
        let audit = audit_page(&doc, &[], &paper, &page);

        // 100 毫米长的线每 2 毫米取一个点；关掉的那根不在里面
        assert_eq!(audit.coverage.others.samples, 51, "{audit:?}");
        assert_eq!(audit.coverage.others.found, 51);
        // 图框模板自己有，导出的线里没有它
        assert!(audit.coverage.frame.samples > 1000, "{audit:?}");
        assert_eq!(audit.coverage.frame.found, 0);
        assert_eq!(
            (audit.coverage.texts.samples, audit.coverage.texts.found),
            (2, 1)
        );
        assert!(audit.border_frame);
        assert_eq!(audit.coverage.frame_texts.samples, 0);
    }

    /// 原图的图框照样带进来的图（图纸上没有模板的图框对象）：图框的线该出现，标题栏里的字另数一项，
    /// 标题栏块里的字也在里面；模板的图框还在的图上，这些字都不数。
    #[test]
    fn the_title_block_lettering_counts_once_the_sheet_wears_the_drawing_s_own_frame() {
        use document::entities::{Block, BlockEnd};
        use document::tables::BlockRecord;

        let mut doc = Document::new();
        border(&mut doc, (0.0, 0.0, 841.0, 594.0));
        border(&mut doc, (25.0, 10.0, 831.0, 584.0));
        // 标题栏：右下角 180×60 的一格，里面一处模型空间的字
        for (a, b) in [
            ((651.0, 10.0), (651.0, 70.0)),
            ((651.0, 70.0), (831.0, 70.0)),
        ] {
            line(&mut doc, a, b);
        }
        let stamp = Text::with_value("设计", Vector3::new(660.0, 50.0, 0.0)).with_height(3.0);
        doc.add_entity(EntityType::Text(stamp)).unwrap();
        // 图上的一处说明
        let note = Text::with_value("说明", Vector3::new(500.0, 400.0, 0.0)).with_height(3.0);
        doc.add_entity(EntityType::Text(note)).unwrap();
        // 标题栏里另有一个块，块里一处字，放大两倍插在 (700, 20)
        let next = doc.next_handle();
        let (record_h, block_h, end_h) = (
            Handle::new(next),
            Handle::new(next + 1),
            Handle::new(next + 2),
        );
        let mut record = BlockRecord::new("STAMP");
        record.handle = record_h;
        record.block_entity_handle = block_h;
        record.block_end_handle = end_h;
        doc.block_records.add(record).unwrap();
        let mut block = Block::new("STAMP", Vector3::ZERO);
        block.common.handle = block_h;
        block.common.owner_handle = record_h;
        doc.add_entity(EntityType::Block(block)).unwrap();
        let mut end = BlockEnd::new();
        end.common.handle = end_h;
        end.common.owner_handle = record_h;
        doc.add_entity(EntityType::BlockEnd(end)).unwrap();
        let mut inside = Text::with_value("图号", Vector3::new(5.0, 2.0, 0.0)).with_height(1.5);
        inside.common.owner_handle = record_h;
        doc.add_entity(EntityType::Text(inside)).unwrap();
        let placed = Insert::new("STAMP", Vector3::new(700.0, 20.0, 0.0)).with_scale(2.0, 2.0, 1.0);
        doc.add_entity(EntityType::Insert(placed)).unwrap();

        let paper = SourcePaper::of(&doc);
        assert!(paper.framed, "{paper:?}");
        let mut page = empty_page((841.0, 594.0));
        // 导出图里：纸边、说明、标题栏里的两处字（块里的字放大两倍，左端在 (710, 24)，字高 3）
        page.strokes.push(vec![
            (0.0, 0.0),
            (841.0, 0.0),
            (841.0, 594.0),
            (0.0, 594.0),
            (0.0, 0.0),
        ]);
        for (text, at) in [
            ("说明", (500.0, 401.5)),
            ("设计", (660.0, 51.5)),
            ("图号", (710.0, 25.5)),
        ] {
            page.texts.push(PageText {
                text: text.to_string(),
                at,
                rotation: 0.0,
                end: -1,
                height_mm: None,
            });
        }

        // 模板的图框还在：标题栏里的字不数
        let kept = audit_page(&doc, &[], &paper, &page);
        assert_eq!(
            (kept.coverage.texts.samples, kept.coverage.texts.found),
            (1, 1)
        );
        assert_eq!(kept.coverage.frame_texts.samples, 0);

        // 模板的图框拿掉了：标题栏里的两处字另数，都在；纸边的线也在
        page.border_frame = false;
        let carried = audit_page(&doc, &[], &paper, &page);
        assert!(!carried.border_frame);
        assert_eq!(
            (carried.coverage.texts.samples, carried.coverage.texts.found),
            (1, 1)
        );
        assert_eq!(
            (
                carried.coverage.frame_texts.samples,
                carried.coverage.frame_texts.found
            ),
            (2, 2),
            "{carried:?}"
        );
        assert!(carried.coverage.frame.found > 1000, "{carried:?}");
    }

    /// 原图的线在导出图上是不是照样的粗细、虚实：粗线还是那么粗、虚线还是虚线才算。填充的边界原图上不是线，不比。
    #[test]
    fn a_line_is_checked_for_the_width_and_the_dash_the_drawing_gives_it() {
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, LineEdge};
        use document::tables::linetype::{LineType, LineTypeElement};
        use document::types::{LineWeight, Vector2};

        let mut doc = Document::new();
        border(&mut doc, (0.0, 0.0, 841.0, 594.0));
        let mut dashed = LineType::new("DASHED");
        dashed.add_element(LineTypeElement::dash(4.0));
        dashed.add_element(LineTypeElement::space(2.0));
        doc.line_types.add(dashed).unwrap();
        // 一根 0.5 粗的实线，一根默认线宽的虚线，都是 100 长
        let mut thick = Line::from_points(
            Vector3::new(100.0, 300.0, 0.0),
            Vector3::new(200.0, 300.0, 0.0),
        );
        thick.common.line_weight = LineWeight::Value(50);
        let thick = doc.add_entity(EntityType::Line(thick)).unwrap().value();
        let mut broken = Line::from_points(
            Vector3::new(100.0, 400.0, 0.0),
            Vector3::new(200.0, 400.0, 0.0),
        );
        broken.common.linetype = "DASHED".to_string();
        doc.add_entity(EntityType::Line(broken)).unwrap();
        // 一块三角形的填充，带进去的是它的轮廓
        let outline = vec![
            (300.0, 300.0),
            (340.0, 300.0),
            (320.0, 330.0),
            (300.0, 300.0),
        ];
        let mut ring = BoundaryPath::new();
        for pair in outline.windows(2) {
            ring.add_edge(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(pair[0].0, pair[0].1),
                end: Vector2::new(pair[1].0, pair[1].1),
            }));
        }
        let mut fill = Hatch::new();
        fill.paths = vec![ring];
        doc.add_entity(EntityType::Hatch(Box::new(fill))).unwrap();

        let paper = SourcePaper::of(&doc);
        assert!(paper.framed, "{paper:?}");
        let mut page = empty_page((841.0, 594.0));
        let (upper, lower) = (
            vec![(100.0, 400.0), (200.0, 400.0)],
            vec![(100.0, 300.0), (200.0, 300.0)],
        );
        page.strokes
            .extend([lower.clone(), upper.clone(), outline.clone()]);
        // 导出图上两根都是 0.35 的实线：粗细都不对，虚线也没了。填充的轮廓画成什么粗细都不数
        page.inked = vec![
            (lower.clone(), 0.35, false),
            (upper.clone(), 0.35, false),
            (outline.clone(), 0.7, false),
        ];
        let plain = audit_page(&doc, &[], &paper, &page);
        assert_eq!(
            (plain.coverage.widths.samples, plain.coverage.widths.found),
            (102, 0)
        );
        assert_eq!(
            (plain.coverage.dashes.samples, plain.coverage.dashes.found),
            (51, 0)
        );
        // 没照原图画的两根线各列一处：原图该是什么样子，导出图上画成了什么样子
        let strays = &plain.coverage.look_strays;
        assert_eq!(strays.len(), 2, "{strays:?}");
        assert_eq!(
            (strays[0].handle, strays[0].width_mm, strays[0].dashed),
            (thick, 0.5, false)
        );
        assert_eq!(strays[0].drawn, vec![(0.35, false)]);
        assert!((strays[0].source_at.1 - 300.0).abs() < 1e-6, "{strays:?}");
        assert_eq!((strays[1].width_mm, strays[1].dashed), (0.25, true));
        // 照原图画：0.5 的实线、0.25 的虚线
        page.inked = vec![
            (lower.clone(), 0.5, false),
            (upper.clone(), 0.25, true),
            (outline, 0.7, false),
        ];
        let kept = audit_page(&doc, &[], &paper, &page);
        assert_eq!(
            (kept.coverage.widths.samples, kept.coverage.widths.found),
            (102, 102)
        );
        assert_eq!(kept.coverage.dashes.found, 51);
        assert_eq!(kept.coverage.solid_drawn_dashed, 0);
        assert!(kept.coverage.look_strays.is_empty());
        // 实线画成了虚线也数得出来
        page.inked = vec![(lower, 0.5, true), (upper, 0.25, true)];
        let wrong = audit_page(&doc, &[], &paper, &page);
        assert_eq!(wrong.coverage.solid_drawn_dashed, 51);
    }

    /// 标题栏的格线、内框外面的线被认成了管线：整条画在那里的管线单独数出来。图上的管线、从图上画进标题栏的不算。
    #[test]
    fn a_run_drawn_wholly_in_the_frame_s_own_area_is_counted_apart() {
        let mut doc = Document::new();
        border(&mut doc, (0.0, 0.0, 841.0, 594.0));
        border(&mut doc, (25.0, 10.0, 831.0, 584.0));
        for (a, b) in [
            ((651.0, 10.0), (651.0, 70.0)),
            ((651.0, 70.0), (831.0, 70.0)),
        ] {
            line(&mut doc, a, b);
        }
        let run = |oid: u32, a: (f64, f64), b: (f64, f64)| SourceGraphic::Run {
            oid,
            points: vec![a, b],
        };
        let sources = vec![
            run(201, (100.0, 200.0), (300.0, 200.0)),
            // 标题栏里的一条竖格线
            run(202, (741.0, 10.0), (741.0, 70.0)),
            // 内框外面、会签栏里的一条线
            run(203, (5.0, 300.0), (20.0, 300.0)),
            // 从图上画进标题栏的
            run(204, (600.0, 40.0), (700.0, 40.0)),
        ];
        let paper = SourcePaper::of(&doc);
        assert!(paper.framed, "{paper:?}");
        let audit = audit_page(&doc, &sources, &paper, &empty_page((841.0, 594.0)));
        assert_eq!((audit.runs.written, audit.runs.in_frame), (4, 2));
    }

    /// 原图里竖着写的线号：导出后横着写在别处，位置和方向都算不对；
    /// 照原样写，都算对。
    #[test]
    fn a_label_is_checked_against_where_and_which_way_the_drawing_letters_it() {
        let mut doc = Document::new();
        let mut label =
            Text::with_value("250-FW-31003-A2", Vector3::new(500.0, 200.0, 0.0)).with_height(3.0);
        label.rotation = FRAC_PI_2;
        let handle = doc.add_entity(EntityType::Text(label)).unwrap().value();
        let sources = vec![SourceGraphic::Text {
            text: "250-FW-31003-A2".to_string(),
            handles: vec![handle],
            near: (500.0, 200.0),
        }];
        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: true,
            upm: 1.0,
        };
        // 15 个西文字符、字高 3：宽 27。竖着写，中心在插入点上方 13.5、左边 1.5。
        let centre = (498.5, 213.5);

        let mut page = empty_page((841.0, 594.0));
        page.texts.push(PageText {
            text: "250-FW-31003-A2".to_string(),
            at: (centre.0 + 40.0, centre.1),
            rotation: 0.0,
            end: 0,
            height_mm: None,
        });
        let moved = audit_page(&doc, &sources, &paper, &page);
        assert_eq!((moved.texts.listed, moved.texts.located), (1, 1));
        assert_eq!((moved.texts.read_back, moved.texts.in_place), (1, 0));
        assert_eq!((moved.texts.turned, moved.texts.turned_kept), (1, 0));
        assert!(close(moved.texts.centre_offset_mm.max, 40.0), "{moved:?}");
        // 读回来的字没有文字样式可查字高：不算和原图一样
        assert_eq!((moved.texts.sized, moved.texts.sized_kept), (1, 0));
        let measurement = serde_json::to_value(&moved.texts).unwrap();
        assert_eq!(measurement["height_differences"][0]["expected_mm"], 3.0);
        assert!(measurement["height_differences"][0]["actual_mm"].is_null());

        page.texts[0] = PageText {
            text: "250-FW-31003-A2".to_string(),
            at: centre,
            rotation: FRAC_PI_2,
            end: 0,
            height_mm: Some(3.0),
        };
        let kept = audit_page(&doc, &sources, &paper, &page);
        assert_eq!((kept.texts.read_back, kept.texts.in_place), (1, 1));
        assert_eq!((kept.texts.turned, kept.texts.turned_kept), (1, 1));
        assert_eq!((kept.texts.sized, kept.texts.sized_kept), (1, 1));

        // 从左端写起的：插入点对的是原图那行字的左端，竖着写时在中心下方 13.5
        page.texts[0] = PageText {
            text: "250-FW-31003-A2".to_string(),
            at: (centre.0, centre.1 - 13.5),
            rotation: FRAC_PI_2,
            end: -1,
            height_mm: Some(3.175),
        };
        let from_the_left = audit_page(&doc, &sources, &paper, &page);
        // 字高 3.175，比原图的 3 大了百分之六：不算一样
        assert_eq!(
            (from_the_left.texts.sized, from_the_left.texts.sized_kept),
            (1, 0)
        );
        assert_eq!(
            (from_the_left.texts.read_back, from_the_left.texts.in_place),
            (1, 1)
        );
        assert!(
            from_the_left.texts.centre_offset_mm.max < 1e-6,
            "{from_the_left:?}"
        );
        // 同一个插入点说成正中，就差了半行字
        page.texts[0].end = 0;
        let misread = audit_page(&doc, &sources, &paper, &page);
        assert!(
            close(misread.texts.centre_offset_mm.max, 13.5),
            "{misread:?}"
        );
    }

    /// 原图上一处线号，导出时写了两处：只有一处算有出处，另一处是原图里没有的字。
    #[test]
    fn a_drawn_label_vouches_for_one_written_label_only() {
        let mut doc = Document::new();
        let label =
            Text::with_value("150-FW-2001", Vector3::new(100.0, 100.0, 0.0)).with_height(3.0);
        doc.add_entity(EntityType::Text(label)).unwrap();
        let written = |near: (f64, f64)| SourceGraphic::Text {
            text: "150-FW-2001".to_string(),
            handles: Vec::new(),
            near,
        };
        let sources = vec![written((100.0, 100.0)), written((300.0, 100.0))];
        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: true,
            upm: 1.0,
        };
        let page = empty_page((841.0, 594.0));

        let audit = audit_page(&doc, &sources, &paper, &page);
        assert_eq!((audit.texts.listed, audit.texts.located), (2, 1));
        let why: Vec<&str> = audit.texts.strays.iter().map(|s| s.why).collect();
        // 有出处的那处没写进页面；另一处在原图里没有
        assert_eq!(why, ["missing", "unlocated"]);
    }

    #[derive(Debug, Default, Serialize)]
    struct Totals {
        sheets: usize,
        framed: usize,
        page_fits_paper: usize,
        /// 导出的 `.pid` 里还带着模板图框对象的张数，和原图的图框标题栏照样带进来的张数。
        border_frames: usize,
        frames_carried: usize,
        symbols_written: usize,
        symbols_read_back: usize,
        symbols_with_body: usize,
        symbols_own_body: usize,
        symbols_in_place: usize,
        symbols_in_proportion: usize,
        lying: usize,
        lying_kept: usize,
        block_refs: usize,
        turned: usize,
        turned_kept: usize,
        turn_same: usize,
        turn_by_shape: usize,
        turn_off: usize,
        mirrored: usize,
        mirrored_kept: usize,
        mirrored_wrongly: usize,
        runs_written: usize,
        runs_read_back: usize,
        /// 整条画在原图标题栏里、内框外面的管线：标题栏、图框的线被认成了管线。
        runs_in_frame: usize,
        texts_listed: usize,
        texts_located: usize,
        texts_read_back: usize,
        texts_in_place: usize,
        texts_turned: usize,
        texts_turned_kept: usize,
        texts_sized: usize,
        texts_sized_kept: usize,
        /// 图纸流里的活记录，其中在图纸对象表里有位置的，和编号在图纸的编号段里的。
        sheet_records: usize,
        sheet_records_listed: usize,
        sheet_records_in_segment: usize,
        /// 导出的 `.pid` 各项索引都对得上的张数。
        index_consistent: usize,
        drawn_symbols: Share,
        drawn_pipes: Share,
        drawn_frame: Share,
        drawn_others: Share,
        drawn_texts: Share,
        /// 图框标题栏里的字，只数原图的图框照样带进来的图。
        drawn_frame_texts: Share,
        /// 原图的线在导出图上是不是一样粗、原图的虚线是不是还是虚线，和实线画成虚线的点数。
        drawn_widths: Share,
        drawn_dashes: Share,
        solid_drawn_dashed: usize,
        /// 原图上认出标题栏的图纸张数。
        title_blocks_found: usize,
        /// 带进去的其余图形和没带的，各张图加起来。
        loose_strokes: usize,
        loose_texts: usize,
        /// 带进去的文字里块引用画出来的。
        loose_block_texts: usize,
        loose_title_texts: usize,
        loose_frame_entities: usize,
        loose_hidden_entities: usize,
        loose_off_sheet_entities: usize,
        loose_unsampled_entities: usize,
        loose_no_room: usize,
        /// 以下是各张图中位数的中位数。
        symbol_offset_mm: f64,
        symbol_size_ratio: f64,
        symbol_size_ratio_fitted: f64,
        layout_residual_mm: f64,
        run_offset_mm: f64,
        text_offset_mm: f64,
        content_offset_mm: f64,
        content_size_ratio: f64,
    }

    fn median(mut values: Vec<f64>) -> f64 {
        if values.is_empty() {
            return 0.0;
        }
        values.sort_by(f64::total_cmp);
        r3(values[(values.len() - 1) / 2])
    }

    fn add(total: &mut Share, part: &Share) {
        total.samples += part.samples;
        total.found += part.found;
        total.close();
    }

    impl Totals {
        fn of(rows: &[(String, SheetLayoutAudit)]) -> Self {
            let mut t = Self {
                sheets: rows.len(),
                ..Self::default()
            };
            for (_, a) in rows {
                t.framed += usize::from(a.paper_framed);
                t.page_fits_paper += usize::from(a.page_fits_paper);
                t.border_frames += usize::from(a.border_frame);
                t.frames_carried += usize::from(a.loose.frame_carried);
                t.symbols_written += a.symbols.written;
                t.symbols_read_back += a.symbols.read_back;
                t.symbols_with_body += a.symbols.with_body;
                t.symbols_own_body += a.symbols.own_body;
                t.symbols_in_place += a.symbols.in_place;
                t.symbols_in_proportion += a.symbols.in_proportion;
                t.lying += a.symbols.lying;
                t.lying_kept += a.symbols.lying_kept;
                t.block_refs += a.symbols.block_refs;
                t.turned += a.symbols.turned;
                t.turned_kept += a.symbols.turned_kept;
                t.turn_same += a.symbols.turn_same;
                t.turn_by_shape += a.symbols.turn_by_shape;
                t.turn_off += a.symbols.turn_off;
                t.mirrored += a.symbols.mirrored;
                t.mirrored_kept += a.symbols.mirrored_kept;
                t.mirrored_wrongly += a.symbols.mirrored_wrongly;
                t.runs_written += a.runs.written;
                t.runs_read_back += a.runs.read_back;
                t.runs_in_frame += a.runs.in_frame;
                t.texts_listed += a.texts.listed;
                t.texts_located += a.texts.located;
                t.texts_read_back += a.texts.read_back;
                t.texts_in_place += a.texts.in_place;
                t.texts_turned += a.texts.turned;
                t.texts_turned_kept += a.texts.turned_kept;
                t.texts_sized += a.texts.sized;
                t.texts_sized_kept += a.texts.sized_kept;
                t.sheet_records += a.sheet_table.records;
                t.sheet_records_listed += a.sheet_table.listed;
                t.sheet_records_in_segment += a.sheet_table.in_segment;
                t.index_consistent += usize::from(a.sheet_table.index_consistent);
                add(&mut t.drawn_symbols, &a.coverage.symbols);
                add(&mut t.drawn_pipes, &a.coverage.pipes);
                add(&mut t.drawn_frame, &a.coverage.frame);
                add(&mut t.drawn_others, &a.coverage.others);
                add(&mut t.drawn_texts, &a.coverage.texts);
                add(&mut t.drawn_frame_texts, &a.coverage.frame_texts);
                add(&mut t.drawn_widths, &a.coverage.widths);
                add(&mut t.drawn_dashes, &a.coverage.dashes);
                t.solid_drawn_dashed += a.coverage.solid_drawn_dashed;
                t.title_blocks_found += usize::from(a.loose.title_block_found);
                t.loose_strokes += a.loose.strokes;
                t.loose_texts += a.loose.texts;
                t.loose_block_texts += a.loose.block_texts;
                t.loose_title_texts += a.loose.title_texts;
                t.loose_frame_entities += a.loose.frame_entities;
                t.loose_hidden_entities += a.loose.hidden_entities;
                t.loose_off_sheet_entities += a.loose.off_sheet_entities;
                t.loose_unsampled_entities += a.loose.unsampled_entities;
                t.loose_no_room += a.loose.no_room;
            }
            let having = |count: fn(&SheetLayoutAudit) -> usize,
                          value: fn(&SheetLayoutAudit) -> f64| {
                median(
                    rows.iter()
                        .filter(|(_, a)| count(a) > 0)
                        .map(|(_, a)| value(a))
                        .collect(),
                )
            };
            t.symbol_offset_mm = having(
                |a| a.symbols.centre_offset_mm.count,
                |a| a.symbols.centre_offset_mm.median,
            );
            t.symbol_size_ratio = having(
                |a| a.symbols.size_ratio.count,
                |a| a.symbols.size_ratio.median,
            );
            t.symbol_size_ratio_fitted = having(
                |a| a.symbols.size_ratio_fitted.count,
                |a| a.symbols.size_ratio_fitted.median,
            );
            t.layout_residual_mm = having(
                |a| a.layout_residual_mm.count,
                |a| a.layout_residual_mm.median,
            );
            t.run_offset_mm = having(|a| a.runs.offset_mm.count, |a| a.runs.offset_mm.median);
            t.text_offset_mm = having(
                |a| a.texts.centre_offset_mm.count,
                |a| a.texts.centre_offset_mm.median,
            );
            t.content_offset_mm = median(
                rows.iter()
                    .filter_map(|(_, a)| a.content_offset_mm)
                    .collect(),
            );
            t.content_size_ratio = median(
                rows.iter()
                    .filter_map(|(_, a)| a.content_size_ratio)
                    .collect(),
            );
            t
        }
    }

    fn collect_drawings(input: &Path, out: &mut Vec<PathBuf>) {
        if input.is_file() {
            out.push(input.to_path_buf());
            return;
        }
        let Ok(dir) = std::fs::read_dir(input) else {
            return;
        };
        let mut entries: Vec<PathBuf> = dir.flatten().map(|entry| entry.path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                collect_drawings(&path, out);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("dxf") || ext.eq_ignore_ascii_case("dwg")
                })
                && path.metadata().map(|m| m.len() > 0).unwrap_or(false)
            {
                out.push(path);
            }
        }
    }

    /// 导出一张图，把产物和核对结果写到 `dir`。`promoted` 为真时先升格再导出。
    fn export_and_audit(
        doc: &Document,
        stem: &str,
        promoted: bool,
        opts: &ConvertOptions,
        dir: &Path,
    ) -> Result<SheetLayoutAudit, String> {
        let mut doc = doc.clone();
        let dual = if promoted {
            // 和 PIDPROMOTE 命令一样的步骤
            let report = promote_sheet_to_author(&mut doc, &ConvertOptions::default())?;
            if report.newly_promoted == 0 && report.updated_in_place == 0 {
                promote_semantics_to_author(&mut doc, None);
            }
            let _ = sync_author_after_edit(&mut doc);
            save_author_document_to_dual(&doc, stem, opts)?
        } else {
            convert_document_to_dual(&doc, stem, opts)?
        };
        let pid = dual
            .pid_bytes
            .as_ref()
            .ok_or_else(|| "没有写出 .pid".to_string())?;
        let write = |name: String, bytes: &[u8]| {
            std::fs::write(dir.join(&name), bytes).map_err(|e| format!("写 {name} 失败：{e}"))
        };
        write(format!("{stem}.pid"), pid)?;
        write(format!("{stem}_Data.xml"), &dual.publish.data_xml)?;
        write(format!("{stem}_Meta.xml"), &dual.publish.meta_xml)?;
        if std::env::var_os("OCS_PID_LAYOUT_AUDIT_PLOT").is_some() {
            // 顺带出一张 PDF，再把 .pid 按程序打开的样子存一份 DWG，看图用；出不来不算这张图失败
            let drawing = dir.join(format!("{stem}.pid"));
            let target = dir.join(format!("{stem}.pidplot.pdf"));
            if let Err(e) = crate::io::pid_pdf::plot_pdf(&drawing, &target) {
                println!("{stem}: PDF 出图失败：{e}");
            }
            let opened = dir.join(format!("{stem}.opened.dwg"));
            if let Err(e) = crate::io::pid_convert::save_cad_file_as_binary_dwg(&drawing, &opened) {
                println!("{stem}: 打开 .pid 另存 DWG 失败：{e}");
            }
        }
        let sym_dir = opts.sym_library_dir.as_deref().map(Path::new);
        let mut audit = audit_sheet_layout(&doc, &dual.sources, pid, sym_dir)?;
        audit.loose = dual.loose.clone();
        let json = serde_json::to_string_pretty(&audit).map_err(|e| e.to_string())?;
        write(format!("{stem}.layout.json"), json.as_bytes())?;
        Ok(audit)
    }

    fn table(rows: &[(String, SheetLayoutAudit)]) -> String {
        let mut out = String::from(
            "图纸\t原图图纸mm\t页面mm\t图幅一致\t参照\t符号数\t符号到位\t符号偏差中位mm\t符号大小比中位\t图内比例协调\t图内大小比中位\t相对排布偏差中位mm\t横竖一致/可比\t转角一致/有旋转\t镜像一致/有镜像\t管线折点偏差中位mm\t文字到位/文字数\t文字偏差中位mm\t字高一致/有字高\t符号图形出现率\t管线出现率\t其余图形出现率\t原图文字出现率\t图框标题栏出现率\t带入线条\t带入文字\t放不下没带\t整体偏移mm\t整体大小比\t对象表里有/图纸记录\t编号在图纸段里\t图框用原图的\t图框标题栏文字出现/应有\t带入的块内文字\t索引一致\t标题栏图框里的管线\t线宽一致率\t虚线还是虚线/原图虚线\t实线画成虚线\n",
        );
        for (sheet, a) in rows {
            out.push_str(&format!(
                "{sheet}\t{}x{}\t{}x{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}/{}\t{}/{}\t{}/{}\t{}\t{}/{}\t{}\t{}/{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}/{}\t{}\t{}\t{}/{}\t{}\t{}\t{}\t{}\t{}/{}\t{}\n",
                a.paper_mm.0,
                a.paper_mm.1,
                a.page_mm.0,
                a.page_mm.1,
                a.page_fits_paper,
                a.reference,
                a.symbols.written,
                a.symbols.in_place,
                a.symbols.centre_offset_mm.median,
                a.symbols.size_ratio.median,
                a.symbols.in_proportion,
                a.symbols.size_ratio_fitted.median,
                a.layout_residual_mm.median,
                a.symbols.lying_kept,
                a.symbols.lying,
                a.symbols.turned_kept,
                a.symbols.turned,
                a.symbols.mirrored_kept,
                a.symbols.mirrored,
                a.runs.offset_mm.median,
                a.texts.in_place,
                a.texts.listed,
                a.texts.centre_offset_mm.median,
                a.texts.sized_kept,
                a.texts.sized,
                a.coverage.symbols.ratio,
                a.coverage.pipes.ratio,
                a.coverage.others.ratio,
                a.coverage.texts.ratio,
                a.coverage.frame.ratio,
                a.loose.strokes,
                a.loose.texts,
                a.loose.no_room,
                a.content_offset_mm.map_or(String::new(), |v| v.to_string()),
                a.content_size_ratio.map_or(String::new(), |v| v.to_string()),
                a.sheet_table.listed,
                a.sheet_table.records,
                a.sheet_table.in_segment,
                a.loose.frame_carried,
                a.coverage.frame_texts.found,
                a.coverage.frame_texts.samples,
                a.loose.block_texts,
                a.sheet_table.index_consistent,
                a.runs.in_frame,
                a.coverage.widths.ratio,
                a.coverage.dashes.found,
                a.coverage.dashes.samples,
                a.coverage.solid_drawn_dashed,
            ));
        }
        out
    }

    /// Emit only local, per-source diagnostics. No private source names or text in public receipts.
    #[test]
    #[ignore = "requires approved source drawing, locked native library and fresh private output"]
    fn source_and_native_placement_review() {
        use crate::io::pid_convert::sheet_layout::Lettering;
        use crate::io::pid_convert::{default_legend_class_map, recognise_sppid_sheet};
        use crate::io::pid_legend::{recognise, Rules};
        use serde_json::json;

        let input = std::env::var("OCS_PID_LAYOUT_AUDIT_SHEETS").unwrap();
        let output = PathBuf::from(std::env::var("OCS_PID_LAYOUT_AUDIT_OUT").unwrap());
        std::fs::create_dir(&output).unwrap();
        let doc = crate::io::load_file(Path::new(&input)).unwrap();
        let opts = ConvertOptions {
            sym_library_dir: Some(std::env::var("OCS_PID_SYM_DIR").unwrap()),
            seed_pid_path: Some(std::env::var("OCS_PID_SEED_ZIP").unwrap()),
            ..Default::default()
        };
        let legacy = recognise(&doc, &Rules::load());
        let sources = recognise_sppid_sheet(&doc, default_legend_class_map(), opts.thresholds);
        let mut unknown = Vec::new();
        for (kind, locations) in [
            ("block", &legacy.exceptions.unknown_blocks),
            ("shape", &legacy.exceptions.unknown_shapes),
        ] {
            for items in locations.values() {
                for item in items {
                    let members: Vec<_> = item.handles.iter().map(|h| h.value()).collect();
                    unknown.push(json!({"kind":kind,"members":members,"bbox":item.bbox,"at":item.at,"value":item.value}));
                }
            }
        }
        let mut routes = Vec::new();
        for promote in [false, true] {
            let mut current = doc.clone();
            let bundle = if promote {
                promote_sheet_to_author(&mut current, &ConvertOptions::default()).unwrap();
                sync_author_after_edit(&mut current);
                save_author_document_to_dual(&current, "E01", &opts).unwrap()
            } else {
                convert_document_to_dual(&current, "E01", &opts).unwrap()
            };
            let bytes = bundle.pid_bytes.as_ref().unwrap();
            let audit = audit_sheet_layout(&current, &bundle.sources, bytes, None).unwrap();
            assert_eq!(audit.symbols.written, audit.symbols.own_body);
            assert_eq!(
                audit.texts.sized,
                audit.texts.sized_kept + audit.texts.height_differences.len()
            );
            let letters = Lettering::of(&current);
            let mut placements = Vec::new();
            let mut text = Vec::new();
            let mut runs = Vec::new();
            for src in &bundle.sources {
                match src {
                    SourceGraphic::Symbol {
                        oid,
                        entity,
                        members,
                        bbox,
                        at,
                    } => {
                        placements.push(json!({"oid":oid,"entity":entity,"members":members,"bbox":bbox,"at":at}));
                    }
                    SourceGraphic::Text {
                        text: value,
                        handles,
                        near,
                    } => {
                        let written = handles.first().and_then(|h| letters.by_handle(*h));
                        text.push(json!({"value":value,"handles":handles,"near":near,
                            "height":written.map(|l|l.height),"font":written.map(|l|l.font.as_str()),
                            "shown":written.map(|l|l.shown),"width":written.map(|l|l.width)}));
                    }
                    SourceGraphic::Run { oid, points } => {
                        runs.push(json!({"oid":oid,"points":points}))
                    }
                }
            }
            let dir = output.join(if promote { "promoted" } else { "direct" });
            std::fs::create_dir(&dir).unwrap();
            for (file, raw) in [
                ("E01.pid", bytes.as_slice()),
                ("E01_Data.xml", bundle.publish.data_xml.as_slice()),
                ("E01_Meta.xml", bundle.publish.meta_xml.as_slice()),
                ("E01_Coverage.json", bundle.publish.coverage_json.as_bytes()),
            ] {
                std::fs::write(dir.join(file), raw).unwrap();
            }
            routes.push(json!({"promoted":promote,"audit":audit,"placements":placements,"text":text,"runs":runs}));
        }
        let report = json!({"unknown":unknown,"recognized":sources.symbols,"routes":routes});
        std::fs::write(
            output.join("trace.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }

    /// 在真实图纸上量导出的图面，直接导出和升格后导出各量一遍。环境变量：
    /// - `OCS_PID_LAYOUT_AUDIT_SHEETS`：图纸文件或目录，多个用 `;` 隔开
    /// - `OCS_PID_SEED_ZIP`：种子模板
    /// - `OCS_PID_SYM_DIR`：符号库目录，可以不给
    /// - `OCS_PID_LAYOUT_AUDIT_OUT`：结果目录
    /// - `OCS_PID_LAYOUT_AUDIT_ONLY`：只跑文件名里带这段字的图，多段用 `;` 隔开，可以不给
    /// - `OCS_PID_LAYOUT_AUDIT_PLOT`：设了就给每张导出的 `.pid` 再出一张 PDF，并按程序打开的样子
    ///   存一份 `.opened.dwg`，可以不给
    #[test]
    #[ignore = "在真实图纸上导出 .pid 并和原图比图面，结果写到 OCS_PID_LAYOUT_AUDIT_OUT"]
    fn real_sheets_layout_audit() {
        let Ok(sheets) = std::env::var("OCS_PID_LAYOUT_AUDIT_SHEETS") else {
            println!("未设置图纸目录（OCS_PID_LAYOUT_AUDIT_SHEETS），跳过图面核对。");
            return;
        };
        let Ok(seed) = std::env::var("OCS_PID_SEED_ZIP") else {
            println!("未设置种子模板（OCS_PID_SEED_ZIP），跳过图面核对。");
            return;
        };
        let Ok(out) = std::env::var("OCS_PID_LAYOUT_AUDIT_OUT") else {
            println!("未设置结果目录（OCS_PID_LAYOUT_AUDIT_OUT），跳过图面核对。");
            return;
        };
        let only = std::env::var("OCS_PID_LAYOUT_AUDIT_ONLY")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let opts = ConvertOptions {
            seed_pid_path: Some(seed),
            sym_library_dir: std::env::var("OCS_PID_SYM_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            ..Default::default()
        };

        let mut files = Vec::new();
        for part in sheets.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            collect_drawings(Path::new(part), &mut files);
        }
        if let Some(only) = &only {
            files.retain(|f| {
                let name = f.to_string_lossy();
                only.split(';')
                    .map(str::trim)
                    .any(|part| !part.is_empty() && name.contains(part))
            });
        }
        assert!(!files.is_empty(), "没有找到图纸：{sheets}");

        let out = PathBuf::from(out);
        let routes = [("direct", false), ("promoted", true)];
        let mut rows: [Vec<(String, SheetLayoutAudit)>; 2] = [Vec::new(), Vec::new()];
        let mut errors: [Vec<String>; 2] = [Vec::new(), Vec::new()];
        for (route, _) in routes {
            std::fs::create_dir_all(out.join(route)).unwrap();
        }
        for (index, file) in files.iter().enumerate() {
            let stem = file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("SHEET")
                .to_string();
            let started = std::time::Instant::now();
            let doc = match crate::io::load_file(file) {
                Ok(doc) => doc,
                Err(e) => {
                    for list in &mut errors {
                        list.push(format!("{stem}: 读图失败：{e}"));
                    }
                    continue;
                }
            };
            for (slot, (route, promoted)) in routes.iter().enumerate() {
                let dir = out.join(route);
                // 一张图出错不带倒整批
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    export_and_audit(&doc, &stem, *promoted, &opts, &dir)
                }));
                match result {
                    Ok(Ok(audit)) => rows[slot].push((stem.clone(), audit)),
                    Ok(Err(e)) => errors[slot].push(format!("{stem}: {e}")),
                    Err(_) => errors[slot].push(format!("{stem}: 程序崩溃")),
                }
            }
            println!(
                "[{}/{}] {stem} {:.1}s",
                index + 1,
                files.len(),
                started.elapsed().as_secs_f64()
            );
        }

        for (slot, (route, _)) in routes.iter().enumerate() {
            let dir = out.join(route);
            let totals = Totals::of(&rows[slot]);
            let sheets: Vec<serde_json::Value> = rows[slot]
                .iter()
                .map(|(sheet, audit)| serde_json::json!({ "sheet": sheet, "audit": audit }))
                .collect();
            let summary = serde_json::json!({
                "totals": totals,
                "errors": errors[slot],
                "sheets": sheets,
            });
            std::fs::write(
                dir.join("summary.json"),
                format!("{}\n", serde_json::to_string_pretty(&summary).unwrap()),
            )
            .unwrap();
            std::fs::write(dir.join("summary.tsv"), table(&rows[slot])).unwrap();
            println!(
                "{route}: failed={} {}",
                errors[slot].len(),
                serde_json::to_string(&totals).unwrap()
            );
            for error in &errors[slot] {
                println!("{route} 失败：{error}");
            }
        }
    }
}
