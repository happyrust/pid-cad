//! Regressions at the native PIDPROMOTE -> save-gate boundary.
use super::{promote_semantics_to_author, PID_SEMANTICS_XDATA_APP};
use crate::pid::persist::PidAuthor;
use crate::pid::propagate::gate_save;
use crate::scene::view::dispatch::set_entity_xdata;
use document::entities::{Line, Text};
use document::types::Vector3;
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};

fn stamp(doc: &mut Document, h: Handle, fields: &[(&str, &str)]) {
    let pairs = fields
        .iter()
        .map(|(k, v)| XDataValue::String(format!("{k}={v}")))
        .collect();
    set_entity_xdata(doc, h, PID_SEMANTICS_XDATA_APP, Some(pairs));
}

fn fitting(doc: &mut Document, x: f64, graphic: &str, item: &str, label: &str) -> Handle {
    let line = Line::from_points(Vector3::new(x, 20.0, 0.0), Vector3::new(x + 2.0, 20.0, 0.0));
    let h = doc.add_entity(EntityType::Line(line)).unwrap();
    stamp(
        doc,
        h,
        &[
            ("role", "symbol"),
            ("class", "PIDPipingComponent"),
            ("resolved", "direct"),
            ("oid", graphic),
            ("graphic", graphic),
            ("item", item),
            ("label", label),
        ],
    );
    h
}

fn text(doc: &mut Document, x: f64, value: &str, owner: &str, on: &str) {
    let label = Text::with_value(value, Vector3::new(x, 20.0, 0.0)).with_height(1.0);
    let h = doc.add_entity(EntityType::Text(label)).unwrap();
    stamp(
        doc,
        h,
        &[
            ("role", "text"),
            ("sheet_layer", "Labels"),
            ("label_of", owner),
            ("label_on", on),
        ],
    );
}

#[test]
fn wave41_duplicate_a_display_label_is_not_a_second_engineering_tag() {
    let mut doc = Document::new();
    // Synthetic placements: a tagged valve sits beside an untagged reducer.
    // Place the display text even closer to the reducer than to its owner.
    let valve = fitting(&mut doc, 50.0, "31001", "VALVE", "BV900001X");
    let reducer = fitting(&mut doc, 53.0, "31002", "REDUCER", "");
    text(&mut doc, 54.0, "BV900001X", "31001", "symbol");
    // An otherwise blank placement may still use its OWN attached text. A line's
    // display string is never a fallback item tag, even when right on the reducer.
    let local = fitting(&mut doc, 75.0, "31003", "LOCAL", "");
    text(&mut doc, 76.0, "BV900002X", "31003", "symbol");
    text(&mut doc, 54.0, "PIPE900003X", "31002", "line");
    for _ in 0..2 {
        promote_semantics_to_author(&mut doc, None);
        assert_eq!(PidAuthor::load(&doc, valve).unwrap().tag, "BV900001X");
        assert_eq!(PidAuthor::load(&doc, reducer).unwrap().tag, "");
        assert_eq!(PidAuthor::load(&doc, local).unwrap().tag, "BV900002X");
        assert!(gate_save(&doc).is_ok());
    }
}

#[test]
fn wave41_duplicate_distinct_source_items_with_same_tag_still_block_save() {
    let mut doc = Document::new();
    let a = fitting(&mut doc, 20.0, "32001", "ITEM-A", "BV900001X");
    let b = fitting(&mut doc, 80.0, "32002", "ITEM-B", "BV900001X");
    promote_semantics_to_author(&mut doc, None);
    for h in [a, b] {
        let author = PidAuthor::load(&doc, h).unwrap();
        assert_eq!(author.tag, "BV900001X");
        assert_eq!(author.tag_status, "duplicated");
    }
    assert_eq!(
        gate_save(&doc).unwrap_err().code(),
        "TAG_DUPLICATED_BLOCKS_SAVE"
    );
}
