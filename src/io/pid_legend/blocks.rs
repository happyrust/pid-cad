//! Helpers of the block and circle passes: the lettering of a sheet, the
//! units it is drawn in, where a block's stem ends, how a bubble's inner
//! text composes into a tag.

use std::collections::BTreeMap;

use document::entities::mtext_format::parse_mtext;
use document::entities::Insert;
use document::{Document, EntityType};

use super::*;

pub(super) fn sane(value: f64) -> bool {
    value.is_finite() && value.abs() < 1.0e12
}

pub(super) fn grow(bbox: &mut Option<(f64, f64, f64, f64)>, x: f64, y: f64) {
    if !(sane(x) && sane(y)) {
        return;
    }
    *bbox = Some(match *bbox {
        None => (x, y, x, y),
        Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
    });
}

/// Entities whose bounding box says nothing about what a block draws.
pub(super) fn skip_for_box(entity: &EntityType) -> bool {
    matches!(
        entity,
        // acadrust boxes an insert at its insertion point (see dxf_pid_probe).
        EntityType::Insert(_)
            | EntityType::Block(_)
            | EntityType::BlockEnd(_)
            | EntityType::Seqend(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::Text(_)
            | EntityType::MText(_)
    )
}

/// Where a block-local point lands for a placement.
pub(super) fn place(
    local: (f64, f64),
    base: (f64, f64),
    scale: (f64, f64),
    rotation: f64,
    at: (f64, f64),
) -> (f64, f64) {
    let x = (local.0 - base.0) * scale.0;
    let y = (local.1 - base.1) * scale.1;
    let (sin, cos) = rotation.sin_cos();
    (x * cos - y * sin + at.0, x * sin + y * cos + at.1)
}

/// A block's line, block coordinates.
pub(super) type Segment = ((f64, f64), (f64, f64));

fn stem_line(lines: &[Segment], corners: &[(f64, f64)], base: (f64, f64)) -> Option<Segment> {
    let dist = |p: (f64, f64)| (p.0 - base.0).hypot(p.1 - base.1);
    let reach = corners.iter().map(|&c| dist(c)).fold(0.0, f64::max);
    let (near, far) = lines
        .iter()
        .map(|&(a, b)| if dist(a) <= dist(b) { (a, b) } else { (b, a) })
        .min_by(|x, y| dist(x.0).total_cmp(&dist(y.0)))?;
    if reach <= 0.0 || dist(near) > reach / 20.0 {
        return None;
    }
    Some((near, far))
}

/// The endpoint of the line that forms a block's stem. Unlike [`stem_end`],
/// this stops where that line itself stops instead of extending to the far
/// edge of the rest of the block.
fn stem_line_end(
    lines: &[Segment],
    corners: &[(f64, f64)],
    base: (f64, f64),
) -> Option<(f64, f64)> {
    stem_line(lines, corners, base).map(|(_, far)| far)
}

/// The far end of a block along its stem, block coordinates
/// ([`PortRule::StemEnd`]). The stem is the block's line that starts at the
/// base point (the one nearest it, if none quite does -- within a twentieth
/// of the block's reach); the far end is the point on the stem's axis where
/// the block's geometry (`corners`, its members' boxes) stops. None when the
/// block has no line at its base.
pub(super) fn stem_end(
    lines: &[Segment],
    corners: &[(f64, f64)],
    base: (f64, f64),
) -> Option<(f64, f64)> {
    let (near, far) = stem_line(lines, corners, base)?;
    let length = (far.0 - near.0).hypot(far.1 - near.1);
    if length <= 0.0 {
        return None;
    }
    let direction = ((far.0 - near.0) / length, (far.1 - near.1) / length);
    let along = corners
        .iter()
        .map(|c| (c.0 - base.0) * direction.0 + (c.1 - base.1) * direction.1)
        .fold(f64::NEG_INFINITY, f64::max);
    if !along.is_finite() {
        return None;
    }
    Some((base.0 + direction.0 * along, base.1 + direction.1 * along))
}

/// The placed body and pipe connection points of one block reference.
///
/// Both the ordinary block pass and a hand-made P&ID group use this exact
/// expansion, so grouping an INSERT changes who owns the symbol without
/// moving its box or its pipe ports.
pub(super) struct PlacedBlock {
    pub bbox: (f64, f64, f64, f64),
    pub at: (f64, f64),
    pub ports: Vec<Port>,
}

pub(super) fn placed_block(
    doc: &Document,
    insert: &Insert,
    upm: f64,
    port_rule: Option<PortRule>,
) -> Option<PlacedBlock> {
    let record = doc.block_records.get(&insert.block_name)?;
    let base = (record.base_point.x, record.base_point.y);
    let insertion = (insert.insert_point.x, insert.insert_point.y);
    let scale = (insert.x_scale(), insert.y_scale());
    let mut bbox = None;
    let mut ports = Vec::new();
    let mut connections = 0;
    let mut local_lines: Vec<Segment> = Vec::new();
    let mut local_corners: Vec<(f64, f64)> = Vec::new();
    let mut local_circles: Vec<((f64, f64), f64)> = Vec::new();
    for member in doc.entities_in_block(&insert.block_name) {
        if let EntityType::Point(point) = member {
            let p = place(
                (point.location.x, point.location.y),
                base,
                scale,
                insert.rotation,
                insertion,
            );
            ports.push(Port::At(p));
            connections += 1;
        }
        if port_rule == Some(PortRule::Rim) {
            if let EntityType::Circle(circle) = member {
                local_circles.push(((circle.center.x, circle.center.y), circle.radius));
            }
        }
        if skip_for_box(member) {
            continue;
        }
        if matches!(port_rule, Some(PortRule::StemEnd | PortRule::StemLineEnd)) {
            if let EntityType::Line(line) = member {
                local_lines.push(((line.start.x, line.start.y), (line.end.x, line.end.y)));
            }
        }
        let bb = member.as_entity().bounding_box();
        for corner in [
            (bb.min.x, bb.min.y),
            (bb.min.x, bb.max.y),
            (bb.max.x, bb.min.y),
            (bb.max.x, bb.max.y),
        ] {
            if matches!(port_rule, Some(PortRule::StemEnd | PortRule::StemLineEnd)) {
                local_corners.push(corner);
            }
            let (x, y) = place(corner, base, scale, insert.rotation, insertion);
            grow(&mut bbox, x, y);
        }
    }
    let half = EMPTY_BODY_HALF_MM * upm;
    let bbox = bbox.unwrap_or((
        insertion.0 - half,
        insertion.1 - half,
        insertion.0 + half,
        insertion.1 + half,
    ));
    if connections == 0 {
        match port_rule {
            Some(PortRule::Rim) if !local_circles.is_empty() => {
                let radius_scale = (scale.0.abs() + scale.1.abs()) * 0.5;
                ports.extend(local_circles.into_iter().map(|(centre, radius)| Port::Rim {
                    centre: place(centre, base, scale, insert.rotation, insertion),
                    r: radius * radius_scale,
                }));
            }
            Some(PortRule::StemEnd) => {
                let port = stem_end(&local_lines, &local_corners, base)
                    .map(|p| place(p, base, scale, insert.rotation, insertion))
                    .unwrap_or(insertion);
                ports.push(Port::At(port));
            }
            Some(PortRule::StemLineEnd) => {
                let port = stem_line_end(&local_lines, &local_corners, base)
                    .map(|p| place(p, base, scale, insert.rotation, insertion))
                    .unwrap_or(insertion);
                ports.push(Port::At(port));
            }
            Some(PortRule::Insertion | PortRule::Rim) | None => {
                ports.push(Port::At(insertion));
            }
        }
    }
    let at = ((bbox.0 + bbox.2) / 2.0, (bbox.1 + bbox.3) / 2.0);
    Some(PlacedBlock { bbox, at, ports })
}

/// How far one character of a tag advances, as a share of the text height at
/// width factor 1 -- for estimating where the middle of a line of lettering
/// is without reading its font.
const TEXT_ADVANCE: f64 = 0.8;

/// What an MTEXT says: its paragraphs one after another with a space
/// between, without the codes that set a font, a height or a colour inside
/// it -- `{\fSimSun|b0|i0|c0|p34;DWG-0002TP02-12}` says `DWG-0002TP02-12`.
fn mtext_words(value: &str) -> String {
    parse_mtext(value, true)
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.to_plain_text().trim().to_string())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lettering an entity is, when it is one: a TEXT's value at its
/// alignment point (else its insertion point), what an MTEXT says
/// ([`mtext_words`]) at its insertion point. Blank lettering, and anything
/// that is not text, is none. The one reading of text shared by the sheet
/// pass and a group's own lettering.
pub(super) fn lettering_value(entity: &EntityType) -> Option<Lettering> {
    match entity {
        EntityType::Text(text) => {
            let value = text.value.trim();
            if value.is_empty() {
                return None;
            }
            let anchor = text.alignment_point.unwrap_or(text.insertion_point);
            // The insertion point is the left end of the baseline however the
            // text is justified; half the run along it and half the height up
            // is the middle. The run is an estimate (the font is not read): a
            // capital or a digit advances about 0.8 of the height.
            let run = value.chars().count() as f64
                * text.height
                * text.width_factor.max(0.1)
                * TEXT_ADVANCE;
            let (sin, cos) = text.rotation.sin_cos();
            let (along, up) = (run / 2.0, text.height / 2.0);
            Some(Lettering {
                handle: text.common.handle,
                at: (anchor.x, anchor.y),
                mid: (
                    text.insertion_point.x + along * cos - up * sin,
                    text.insertion_point.y + along * sin + up * cos,
                ),
                reads: Some(((cos, sin), text.height)),
                value: value.to_string(),
            })
        }
        EntityType::MText(mtext) => {
            let value = mtext_words(&mtext.value);
            if value.is_empty() {
                return None;
            }
            Some(Lettering {
                handle: mtext.common.handle,
                at: (mtext.insertion_point.x, mtext.insertion_point.y),
                mid: (mtext.insertion_point.x, mtext.insertion_point.y),
                reads: None,
                value,
            })
        }
        _ => None,
    }
}

pub(super) fn lettering_of(doc: &Document) -> Vec<Lettering> {
    doc.model_space_entities()
        .filter_map(lettering_value)
        .collect()
}

/// The model-space extent over drawn entities, inserts left out (their box
/// is just the insertion point, which for a title block is nowhere near what
/// it draws).
fn drawn_extent(doc: &Document) -> Option<(f64, f64, f64, f64)> {
    let mut bbox = None;
    for entity in doc.model_space_entities() {
        if skip_for_box(entity) {
            continue;
        }
        let bb = entity.as_entity().bounding_box();
        if bb.min.x == 0.0 && bb.min.y == 0.0 && bb.max.x == 0.0 && bb.max.y == 0.0 {
            continue;
        }
        grow(&mut bbox, bb.min.x, bb.min.y);
        grow(&mut bbox, bb.max.x, bb.max.y);
    }
    bbox
}

/// Drawing units per paper millimetre, from the sheet's drawn extent.
pub fn guess_units_per_mm(doc: &Document) -> f64 {
    let width = drawn_extent(doc).map_or(0.0, |(x0, _, x1, _)| x1 - x0);
    if width > MODEL_SPACE_SHEET_UNITS {
        100.0
    } else {
        1.0
    }
}

/// The height most lettering has on a sheet drawn to the usual drafting
/// sizes, paper mm. The symbol rules were measured on such sheets.
const USUAL_LETTERING_MM: f64 = 2.0;

/// Lettering whose most common height falls outside this range -- paper mm,
/// at the units the sheet's extent suggests -- says the sheet is not drawn at
/// those units: no sheet letters its tags 9 mm high.
const LETTERING_RANGE_MM: (f64, f64) = (0.7, 6.0);

/// Fewer pieces of lettering than this say nothing about a sheet's scale.
const LETTERING_SAMPLE: usize = 10;

/// The height most of the sheet's single-line lettering has, drawing units.
/// Heights are compared to three significant figures, so that 2.0 and
/// 2.0000001 are one height whatever units the sheet is drawn in; of two
/// heights equally common, the smaller.
fn common_lettering_height(doc: &Document) -> Option<f64> {
    let mut counts: BTreeMap<(i32, i64), usize> = BTreeMap::new();
    let mut total = 0;
    for entity in doc.model_space_entities() {
        let EntityType::Text(text) = entity else {
            continue;
        };
        let height = text.height;
        if !(sane(height) && height > 0.0) || text.value.trim().is_empty() {
            continue;
        }
        let exponent = height.log10().floor() as i32;
        let mantissa = (height / 10f64.powi(exponent - 2)).round() as i64;
        *counts.entry((exponent, mantissa)).or_default() += 1;
        total += 1;
    }
    if total < LETTERING_SAMPLE {
        return None;
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|((exponent, mantissa), _)| mantissa as f64 * 10f64.powi(exponent - 2))
}

/// Drawing units per millimetre of the sheet's *symbols*: what
/// [`guess_units_per_mm`] says, unless the sheet's lettering shows it is
/// drawn at another scale altogether. The rules measure symbols in paper
/// millimetres on the understanding that a sheet letters its tags about 2 mm
/// high and draws a bubble under a centimetre across. A sheet laid out in
/// model space to no scale -- lettering 900 units high on an extent of
/// 80 000, bubbles 39 "mm" across -- keeps those proportions but not those
/// sizes. There the lettering gives the scale: its most common height is
/// taken for the usual 2 mm.
pub fn symbol_units_per_mm(doc: &Document) -> f64 {
    let page = guess_units_per_mm(doc);
    match common_lettering_height(doc) {
        Some(height)
            if !(LETTERING_RANGE_MM.0..=LETTERING_RANGE_MM.1).contains(&(height / page)) =>
        {
            height / USUAL_LETTERING_MM
        }
        _ => page,
    }
}

/// A circle's inner lettering as a tag, when it has the two parts of one: a
/// line of capitals and a line of digits (optionally suffixed, `0320A`)
/// become `HS-0320A`. The number runs from three digits to eight: a loop
/// number that carries its unit and line (`0103401A`) is seven.
pub(super) fn compose_tag(inner: &[String]) -> Option<String> {
    let letters = inner
        .iter()
        .find(|v| (1..=5).contains(&v.len()) && v.chars().all(|c| c.is_ascii_uppercase()));
    let digits = inner.iter().find(|v| {
        let body = v.trim_end_matches(|c: char| c.is_ascii_uppercase());
        (3..=8).contains(&body.len())
            && body.chars().all(|c| c.is_ascii_digit())
            && v.len() - body.len() <= 1
    });
    match (letters, digits) {
        (Some(l), Some(d)) => Some(format!("{l}-{d}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn a_stem_ends_where_the_block_stops_along_it() {
        // The vent stub as TWT draws it: a stem from the base point along -x
        // and a cup at its end, closed 245 units past the stem's own end.
        let lines: [Segment; 4] = [
            ((-2430.8, 0.0), (0.0, 0.0)),
            ((-2675.7, 252.7), (-2675.7, -252.7)),
            ((-2675.7, -252.7), (-2430.8, -252.7)),
            ((-2675.7, 252.7), (-2430.8, 252.7)),
        ];
        let corners: Vec<(f64, f64)> = lines
            .iter()
            .flat_map(|&(a, b)| {
                let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
                let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
                [(x0, y0), (x0, y1), (x1, y0), (x1, y1)]
            })
            .collect();
        let end = stem_end(&lines, &corners, (0.0, 0.0)).unwrap();
        assert!(
            (end.0 + 2675.7).abs() < 1e-9 && end.1.abs() < 1e-9,
            "{end:?}"
        );
        // A block whose lines are all far from its base has no stem.
        assert_eq!(stem_end(&lines[1..], &corners, (0.0, 0.0)), None);
        // A stem pointing the other way, base off the origin.
        let up: [Segment; 2] = [((10.0, 5.0), (10.0, 20.0)), ((8.0, 20.0), (12.0, 22.0))];
        let corners = [(10.0, 5.0), (10.0, 20.0), (8.0, 20.0), (12.0, 22.0)];
        let end = stem_end(&up, &corners, (10.0, 5.0)).unwrap();
        assert!(
            (end.0 - 10.0).abs() < 1e-9 && (end.1 - 22.0).abs() < 1e-9,
            "{end:?}"
        );
    }

    #[test]
    fn a_stem_line_end_stops_at_a_funnels_throat() {
        let lines: [Segment; 4] = [
            ((-218.08, 659.66), (218.08, 659.66)),
            ((0.0, 414.64), (-218.08, 659.66)),
            ((0.0, 414.64), (218.08, 659.66)),
            ((0.0, 414.64), (0.0, 0.0)),
        ];
        let corners: Vec<(f64, f64)> = lines.iter().flat_map(|&(a, b)| [a, b]).collect();
        assert_eq!(
            stem_line_end(&lines, &corners, (0.0, 0.0)),
            Some((0.0, 414.64))
        );
        assert_eq!(
            stem_end(&lines, &corners, (0.0, 0.0)),
            Some((0.0, 659.66)),
            "the existing vent-style rule deliberately reaches across the body"
        );
    }

    /// A bubble's two lines compose; one line, or two that are not a line of
    /// capitals and a line of digits, do not. (How the composition is used
    /// is `tags::tag_from_lettering`'s, tested there.)
    #[test]
    fn inner_lettering_composes_a_bubble_tag() {
        assert_eq!(
            compose_tag(&words(&["XV", "3201"])),
            Some("XV-3201".to_string())
        );
        assert_eq!(
            compose_tag(&words(&["HS", "0320A"])),
            Some("HS-0320A".to_string())
        );
        assert_eq!(
            compose_tag(&words(&["FQRC", "0301"])),
            Some("FQRC-0301".to_string())
        );
        assert_eq!(compose_tag(&words(&["S"])), None);
        assert_eq!(compose_tag(&[]), None);
        assert_eq!(compose_tag(&words(&["E", "H"])), None);
        // A loop number that carries unit and line is seven digits, with or
        // without the member letter; nine digits is not a loop number.
        assert_eq!(
            compose_tag(&words(&["PT", "0103401A"])),
            Some("PT-0103401A".to_string())
        );
        assert_eq!(
            compose_tag(&words(&["PIA", "0201101"])),
            Some("PIA-0201101".to_string())
        );
        assert_eq!(compose_tag(&words(&["PT", "010340112"])), None);
    }

    /// Text reads at its alignment point when it has one, MTEXT with its
    /// paragraph breaks as spaces and without the format codes inside it;
    /// blank text and other entities are not lettering.
    #[test]
    fn an_entity_reads_as_lettering_or_not() {
        use document::entities::{Line, MText, Text};
        use document::types::Vector3;
        let plain = EntityType::Text(Text::with_value(" BUV-3101 ", Vector3::new(1.0, 2.0, 0.0)));
        let read = lettering_value(&plain).expect("text is lettering");
        assert_eq!((read.value.as_str(), read.at), ("BUV-3101", (1.0, 2.0)));
        let mut aligned = Text::with_value("XV", Vector3::new(1.0, 2.0, 0.0));
        aligned.alignment_point = Some(Vector3::new(5.0, 6.0, 0.0));
        assert_eq!(
            lettering_value(&EntityType::Text(aligned)).unwrap().at,
            (5.0, 6.0)
        );
        let mut mtext = MText::new();
        mtext.value = "XV-0301\\P防爆电动平板闸阀".to_string();
        mtext.insertion_point = Vector3::new(3.0, 4.0, 0.0);
        let read = lettering_value(&EntityType::MText(Box::new(mtext))).unwrap();
        assert_eq!(
            (read.value.as_str(), read.at),
            ("XV-0301 防爆电动平板闸阀", (3.0, 4.0))
        );
        // A font set inside the text is not part of what it says.
        let mut styled = MText::new();
        styled.value = "{\\fSimSun|b0|i0|c0|p34;DWG-0002TP02-12}".to_string();
        assert_eq!(
            lettering_value(&EntityType::MText(Box::new(styled)))
                .unwrap()
                .value,
            "DWG-0002TP02-12"
        );
        let mut codes_only = MText::new();
        codes_only.value = "{\\fSimSun|b0|i0|c0|p34;}".to_string();
        assert!(lettering_value(&EntityType::MText(Box::new(codes_only))).is_none());
        assert!(
            lettering_value(&EntityType::Text(Text::with_value("  ", Vector3::ZERO))).is_none()
        );
        assert!(lettering_value(&EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::ZERO
        )))
        .is_none());
    }

    /// The middle of a line of text is half its run along the baseline from
    /// the insertion point and half its height up, whichever way the text is
    /// turned. The run is an estimate: 0.8 of the height for each character
    /// at width factor 1. An alignment point moves the anchor, not the middle.
    #[test]
    fn the_middle_of_lettering_is_reckoned_from_where_it_starts() {
        use document::entities::Text;
        use document::types::Vector3;
        let near =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
        let read = |text: &Text| lettering_value(&EntityType::Text(text.clone())).unwrap();

        // Eight characters 2 mm high: 12.8 mm of run.
        let mut text = Text::with_value("0103401A", Vector3::new(10.0, 20.0, 0.0)).with_height(2.0);
        assert_eq!(read(&text).at, (10.0, 20.0));
        assert!(near(read(&text).mid, (16.4, 21.0)), "{:?}", read(&text).mid);
        // Narrow lettering runs half as far.
        text.width_factor = 0.5;
        assert!(near(read(&text).mid, (13.2, 21.0)), "{:?}", read(&text).mid);
        // Turned a quarter, the run goes up and the height to the left.
        text.rotation = std::f64::consts::FRAC_PI_2;
        assert!(near(read(&text).mid, (9.0, 23.2)), "{:?}", read(&text).mid);
        text.alignment_point = Some(Vector3::new(30.0, 40.0, 0.0));
        assert_eq!(read(&text).at, (30.0, 40.0));
        assert!(near(read(&text).mid, (9.0, 23.2)), "{:?}", read(&text).mid);
    }

    /// A sheet `extent` units across with `pieces` pieces of lettering, all
    /// `height` high but three that are twice that (a title, a note).
    fn lettered_sheet(extent: f64, height: f64, pieces: usize) -> Document {
        use document::entities::{Line, Text};
        use document::types::Vector3;
        let mut doc = Document::new();
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(extent, 0.0, 0.0),
        )))
        .unwrap();
        for k in 0..pieces {
            let at = Vector3::new(k as f64 * 4.0 * height, 5.0 * height, 0.0);
            let tall = if k < 3 { 2.0 * height } else { height };
            doc.add_entity(EntityType::Text(
                Text::with_value("PG", at).with_height(tall),
            ))
            .unwrap();
        }
        doc
    }

    /// The symbols of a sheet are measured in the units its extent suggests
    /// as long as its lettering is a believable height in them. Where it is
    /// not -- a sheet laid out in model space to no scale, lettered 900 units
    /// high on 80 000 across, which at a hundred units a millimetre would be
    /// 9 mm lettering and bubbles 39 mm across -- the lettering gives the
    /// scale: the height most of it has is taken for 2 mm. The page keeps
    /// the units of its extent either way.
    #[test]
    fn the_lettering_gives_the_scale_of_a_sheet_drawn_to_none() {
        // An A3 in paper millimetres, lettered 2.5 mm.
        let paper = lettered_sheet(420.0, 2.5, 40);
        assert_eq!(guess_units_per_mm(&paper), 1.0);
        assert_eq!(symbol_units_per_mm(&paper), 1.0);
        // The same sheet at 1:100, lettered 264 units: 2.64 mm.
        let hundredths = lettered_sheet(42_000.0, 264.35, 40);
        assert_eq!(symbol_units_per_mm(&hundredths), 100.0);
        // The small lettering of an A2 reduced, and the large of a skid
        // maker's sheet: both believable, both left alone.
        assert_eq!(symbol_units_per_mm(&lettered_sheet(594.0, 1.41, 40)), 1.0);
        assert_eq!(symbol_units_per_mm(&lettered_sheet(1426.0, 3.6, 40)), 1.0);
        // Laid out to no scale.
        let unscaled = lettered_sheet(80_000.0, 900.0, 40);
        assert_eq!(guess_units_per_mm(&unscaled), 100.0);
        assert_eq!(symbol_units_per_mm(&unscaled), 450.0);
        // The few taller pieces do not change what most of it is.
        assert_eq!(common_lettering_height(&unscaled), Some(900.0));
        // A handful of pieces says nothing about the sheet.
        let sparse = lettered_sheet(80_000.0, 900.0, 9);
        assert_eq!(common_lettering_height(&sparse), None);
        assert_eq!(symbol_units_per_mm(&sparse), 100.0);
    }
}
