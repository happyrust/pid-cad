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
    // Sheet A: ball valve 739 has a tag; adjacent reducer 1046 has none.
    // Place the display text even closer to the reducer than to its owner.
    let valve = fitting(&mut doc, 50.0, "739", "VALVE", "BV0112107A");
    let reducer = fitting(&mut doc, 53.0, "1046", "REDUCER", "");
    text(&mut doc, 54.0, "BV0112107A", "739", "symbol");
    // An otherwise blank placement may still use its OWN attached text. A line's
    // display string is never a fallback item tag, even when right on the reducer.
    let local = fitting(&mut doc, 75.0, "905", "LOCAL", "");
    text(&mut doc, 76.0, "BV999A", "905", "symbol");
    text(&mut doc, 54.0, "LINE123A", "1046", "line");
    for _ in 0..2 {
        promote_semantics_to_author(&mut doc, None);
        assert_eq!(PidAuthor::load(&doc, valve).unwrap().tag, "BV0112107A");
        assert_eq!(PidAuthor::load(&doc, reducer).unwrap().tag, "");
        assert_eq!(PidAuthor::load(&doc, local).unwrap().tag, "BV999A");
        assert!(gate_save(&doc).is_ok());
    }
}

#[test]
fn wave41_duplicate_distinct_source_items_with_same_tag_still_block_save() {
    let mut doc = Document::new();
    let a = fitting(&mut doc, 20.0, "1542", "ITEM-A", "BV0112107A");
    let b = fitting(&mut doc, 80.0, "1645", "ITEM-B", "BV0112107A");
    promote_semantics_to_author(&mut doc, None);
    for h in [a, b] {
        let author = PidAuthor::load(&doc, h).unwrap();
        assert_eq!(author.tag, "BV0112107A");
        assert_eq!(author.tag_status, "duplicated");
    }
    assert_eq!(
        gate_save(&doc).unwrap_err().code(),
        "TAG_DUPLICATED_BLOCKS_SAVE"
    );
}
