//! Evidence for the number of this sheet. A number printed at an off-page
//! symbol describes a destination, even when it falls inside the title area.
use super::SheetText;
use crate::io::pid_identity::stated;
use document::objects::XRecordValue;
use document::{Document, EntityType};
use std::collections::BTreeSet;

pub(crate) const TITLEBLOCK_XRECORD_KEY: &str = "PID_TITLEBLOCK";

/// Read the same persisted drawing-header fields used by the review editor.
pub(crate) fn title_block_fields(doc: &Document) -> impl Iterator<Item = (&str, &str)> {
    doc.xrecord(doc.header.model_space_block_handle, TITLEBLOCK_XRECORD_KEY)
        .into_iter()
        .flat_map(|rec| &rec.entries)
        .filter_map(|entry| match &entry.value {
            XRecordValue::String(text) => text.split_once('='),
            _ => None,
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextOrigin {
    Legacy,
    Native,
    AttributeGroup(u32, u32),
}

impl TextOrigin {
    pub(super) fn read(entity: &EntityType) -> Self {
        if stated(entity, "role") != Some("text") && stated(entity, "label_on").is_none() {
            return Self::Legacy;
        }
        match (stated(entity, "label_on"), stated(entity, "label_of")) {
            (Some("other"), Some(owner)) => {
                let group = owner.parse::<u32>().ok().filter(|id| *id != 0);
                // An older/single-stream DWG carries only the graphic number.
                let stream =
                    stated(entity, "label_stream").map_or(Some(0), |v| v.parse::<u32>().ok());
                match (stream, group) {
                    (Some(stream), Some(group)) => Self::AttributeGroup(stream, group),
                    _ => Self::Native,
                }
            }
            _ => Self::Native,
        }
    }
}

pub(super) enum SheetNumber {
    /// An older document may identify itself only by its filename.
    Unstated,
    Confirmed(String),
    /// Contradictory evidence or native labels without an identifiable frame.
    Unresolved,
}

fn unique(values: BTreeSet<String>) -> SheetNumber {
    match values.len() {
        0 => SheetNumber::Unstated,
        1 => SheetNumber::Confirmed(values.into_iter().next().unwrap()),
        _ => SheetNumber::Unresolved,
    }
}

pub(super) fn declared(doc: &Document) -> SheetNumber {
    unique(
        title_block_fields(doc)
            .filter(|(k, _)| *k == "drawing_number")
            .map(|(_, value)| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .collect(),
    )
}

fn drawing_title(value: &str) -> bool {
    let up = value.trim().to_ascii_uppercase();
    up.ends_with("流程图")
        || up.ends_with("系统图")
        || up.contains("P&ID")
        || up.contains("FLOW DIAGRAM")
}

fn number_caption(value: &str) -> bool {
    let up = value
        .trim()
        .trim_end_matches([':', '：', '.'])
        .trim()
        .to_ascii_uppercase();
    matches!(
        up.as_str(),
        "图号" | "图纸编号" | "DRAWING NO" | "DRAWING NUMBER" | "DWG NO"
    )
}

fn code(value: &str) -> Option<String> {
    let clean: String = value
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let n = clean.chars().count();
    let valid_char = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(c, '-' | '_' | '.' | '/')
            || ('\u{4e00}'..='\u{9fff}').contains(&c)
    };
    if clean.ends_with('-') || !clean.chars().all(valid_char) {
        return None;
    }
    // Explicit DWG identifiers may include alphabetic suffixes. For other
    // conventions keep dates, prose, and process-line labels out of this field.
    let explicit = clean
        .get(..4)
        .is_some_and(|p| p.eq_ignore_ascii_case("DWG-"))
        && n > 4;
    let legacy_shape =
        clean.contains('-') || (n >= 7 && clean.chars().all(|c| c.is_ascii_alphanumeric()));
    let other = legacy_shape
        && (6..=28).contains(&n)
        && clean.chars().any(|c| c.is_ascii_alphabetic())
        && clean.chars().any(|c| c.is_ascii_digit())
        && !super::is_sppid_line_label(value);
    (explicit || other).then_some(clean.to_ascii_uppercase())
}

pub(super) fn from_drawing(texts: &[SheetText], corner: &[&SheetText]) -> SheetNumber {
    if texts.iter().any(|text| text.origin != TextOrigin::Legacy) {
        // "other" alone does not identify a title block. Require a sheet-title
        // or number caption on the same native attribute row in the frame area.
        let owners: BTreeSet<(u32, u32)> = corner
            .iter()
            .filter_map(|t| match t.origin {
                TextOrigin::AttributeGroup(stream, id)
                    if drawing_title(&t.value) || number_caption(&t.value) =>
                {
                    Some((stream, id))
                }
                _ => None,
            })
            .collect();
        let found = unique(corner.iter().filter(|t|
            matches!(t.origin, TextOrigin::AttributeGroup(stream, id) if owners.contains(&(stream, id))))
            .filter(|t| !drawing_title(&t.value) && !number_caption(&t.value))
            .filter_map(|t| code(&t.value)).collect());
        return match found {
            SheetNumber::Unstated => SheetNumber::Unresolved,
            known => known,
        };
    }

    // Pre-native DWGs have no label-owner records. Prefer lettering on a title
    // or border layer, then the legacy Labels layer, then a captioned frame.
    // Never pick the first or the most frequent of two different numbers.
    let explicit_layer = |t: &SheetText| {
        let layer = t.layer.to_ascii_uppercase();
        layer.contains("TITLE") || layer.contains("BORDER")
    };
    let captioned = corner
        .iter()
        .any(|t| drawing_title(&t.value) || number_caption(&t.value));
    let mut candidates: [BTreeSet<String>; 3] = Default::default();
    for &t in corner {
        if drawing_title(&t.value) || number_caption(&t.value) {
            continue;
        }
        if let Some(number) = code(&t.value) {
            let i = if explicit_layer(t) {
                0
            } else if t.layer.eq_ignore_ascii_case("Labels") {
                1
            } else if captioned {
                2
            } else {
                continue;
            };
            candidates[i].insert(number);
        }
    }
    candidates
        .into_iter()
        .find(|set| !set.is_empty())
        .map_or(SheetNumber::Unstated, unique)
}
