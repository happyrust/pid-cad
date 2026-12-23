//! Sheet identity must come from the drawing, not a destination written beside a connector.
use super::{ConfidenceThresholds, recognise_sppid_sheet};
use crate::io::pid_convert::default_legend_class_map;
use crate::scene::view::dispatch::set_entity_xdata;
use document::entities::{Line, Text};
use document::objects::XRecordEntry;
use document::types::Vector3;
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};

fn sheet() -> Document {
    let mut doc = Document::new();
    doc.add_entity(EntityType::Line(Line::from_points(
        Vector3::ZERO,
        Vector3::new(900.0, 600.0, 0.0),
    )))
    .unwrap();
    doc
}
fn label(doc: &mut Document, value: &str, xy: (f64, f64), owner: Option<(&str, u32)>) -> Handle {
    let mut t = Text::with_value(value, Vector3::new(xy.0, xy.1, 0.0)).with_height(2.5);
    t.common.layer = "Labels".into();
    let h = doc.add_entity(EntityType::Text(t)).unwrap();
    if let Some((kind, id)) = owner {
        let fields = [
            "role=text".to_owned(),
            format!("label_on={kind}"),
            format!("label_of={id}"),
        ];
        set_entity_xdata(
            doc,
            h,
            "PID_SEMANTICS",
            Some(fields.into_iter().map(XDataValue::String).collect()),
        );
    }
    h
}
fn number(doc: &Document) -> Option<String> {
    recognise_sppid_sheet(
        doc,
        default_legend_class_map(),
        ConfidenceThresholds::default(),
    )
    .title_block
    .drawing_number
}
#[test]
fn native_sheet_uses_the_title_labels_owner_not_the_first_or_most_frequent_dwg_text() {
    for reverse in [false, true] {
        let mut d = sheet();
        let mut entries = vec![
            ("DWG-X-009", "symbol", 16),
            ("DWG-X-009", "symbol", 16),
            ("DWG-X-009", "line", 22),
            ("DWG-X-009", "other", 97),
            ("Pump flow diagram", "other", 803),
            ("DWG-Q-401", "other", 803),
            ("DWG-Q-401", "other", 803),
        ];
        if reverse {
            entries.reverse();
        }
        for (i, (value, kind, owner)) in entries.into_iter().enumerate() {
            label(
                &mut d,
                value,
                (700.0, 30.0 + i as f64 * 4.0),
                Some((kind, owner)),
            );
        }
        assert_eq!(number(&d).as_deref(), Some("DWG-Q-401"));
    }
}
#[test]
fn two_numbers_owned_by_the_same_native_frame_are_unresolved() {
    let mut d = sheet();
    for (i, value) in ["Flow diagram", "DWG-Q-401", "DWG-Q-402", "DWG-Q-401"]
        .into_iter()
        .enumerate()
    {
        label(
            &mut d,
            value,
            (720.0, 40.0 + i as f64 * 3.0),
            Some(("other", 91)),
        );
    }
    assert_eq!(number(&d), None);
}
#[test]
fn other_is_not_by_itself_a_title_block_and_the_endpoint_is_not_the_sheet() {
    let mut d = sheet();
    label(&mut d, "DWG-Q-401", (740.0, 23.0), Some(("other", 71)));
    label(&mut d, "Flow diagram", (740.0, 32.0), Some(("other", 72)));
    label(&mut d, "DWG-Q-999", (740.0, 43.0), Some(("symbol", 10)));
    assert_eq!(number(&d), None);
}
#[test]
fn a_drawing_number_entered_in_the_documents_own_title_block_is_authoritative() {
    let mut d = sheet();
    label(&mut d, "Flow diagram", (740.0, 32.0), Some(("other", 71)));
    label(&mut d, "DWG-Q-999", (740.0, 43.0), Some(("other", 71)));
    let h = d.header.model_space_block_handle;
    d.ensure_xrecord(h, "PID_TITLEBLOCK");
    d.xrecord_mut(h, "PID_TITLEBLOCK")
        .unwrap()
        .entries
        .push(XRecordEntry::string(1, "drawing_number=DWG-Q-401"));
    assert_eq!(number(&d).as_deref(), Some("DWG-Q-401"));
}
#[test]
fn legacy_title_number_works_but_unattributed_conflicting_numbers_are_not_a_vote() {
    let mut d = sheet();
    label(&mut d, "DWG-Q-401", (770.0, 28.0), None);
    label(&mut d, "Flow diagram", (770.0, 41.0), None);
    assert_eq!(number(&d).as_deref(), Some("DWG-Q-401"));
    label(&mut d, "DWG-Q-402", (763.0, 46.0), None);
    assert_eq!(number(&d), None);
}

#[test]
fn numbers_reused_in_two_source_streams_do_not_join_unrelated_rows() {
    let mut doc = sheet();
    let mut stamp = |value, y, stream| {
        let h = label(&mut doc, value, (730.0, y), Some(("other", 93)));
        let fields = [
            "role=text".to_owned(),
            "label_on=other".into(),
            "label_of=93".into(),
            format!("label_stream={stream}"),
        ];
        set_entity_xdata(
            &mut doc,
            h,
            "PID_SEMANTICS",
            Some(fields.into_iter().map(XDataValue::String).collect()),
        );
    };
    stamp("Flow diagram", 22.0, 1);
    stamp("DWG-Q-999", 25.0, 2);
    assert_eq!(number(&doc), None);
}

#[test]
fn legacy_undelimited_drawing_numbers_in_a_titled_frame_are_preserved() {
    let mut d = sheet();
    label(&mut d, "Flow diagram", (720.0, 18.0), None);
    label(&mut d, "ABC23017", (720.0, 12.0), None);
    assert_eq!(number(&d).as_deref(), Some("ABC23017"));
    label(&mut d, "ABC23018", (720.0, 15.0), None);
    assert_eq!(number(&d), None);
}

#[test]
fn frame_attributes_supply_the_current_title_without_leaking_related_drawings() {
    use document::entities::{AttributeEntity, Insert};

    let mut doc = sheet();
    let mut frame = Insert::new("图框_A3", Vector3::new(900., 0., 0.));
    for (key, value) in [
        ("相关图纸图纸名称1", "其他设备的工艺及自控流程图"),
        ("图纸名称", "进料工艺流程图"),
        ("图号", "DWG-X-101"),
        ("版次", "B"),
    ] {
        let mut attr = AttributeEntity::simple(key, value);
        attr.insertion_point = Vector3::new(824., 31., 0.);
        frame.attributes.push(attr);
    }
    doc.add_entity(EntityType::Insert(frame)).unwrap();
    let result = recognise_sppid_sheet(
        &doc,
        default_legend_class_map(),
        ConfidenceThresholds::default(),
    );
    assert_eq!(
        result.title_block.drawing_title.as_deref(),
        Some("进料工艺流程图")
    );
    assert_eq!(
        result.title_block.drawing_number.as_deref(),
        Some("DWG-X-101")
    );
    assert_eq!(result.title_block.revision.as_deref(), Some("B"));
}

#[test]
fn frame_attributes_do_not_mix_two_frames_or_read_an_invisible_title() {
    use document::entities::{AttributeEntity, Insert};
    for hidden in [false, true] {
        let mut d = sheet();
        for i in 0..if hidden { 1 } else { 2 } {
            let mut frame = Insert::new("图框", Vector3::new(900., 0., 0.));
            let mut title = AttributeEntity::simple("图纸名称", "工艺流程图");
            title.flags.invisible = hidden;
            frame.attributes.push(title);
            frame
                .attributes
                .push(AttributeEntity::simple("文件号", format!("DWG-X-10{i}")));
            d.add_entity(EntityType::Insert(frame)).unwrap();
        }
        let result = recognise_sppid_sheet(
            &d,
            default_legend_class_map(),
            ConfidenceThresholds::default(),
        );
        assert!(result.title_block.drawing_title.is_none());
        assert!(result.title_block.drawing_number.is_none());
    }
}

#[test]
fn legacy_attached_valve_note_is_not_part_of_the_item_name() {
    let mut d = sheet();
    for (a, b) in [
        ((110., 99.), (110., 101.)),
        ((114., 99.), (114., 101.)),
        ((110., 99.), (114., 101.)),
        ((110., 101.), (114., 99.)),
    ] {
        d.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.),
            Vector3::new(b.0, b.1, 0.),
        )))
        .unwrap();
    }
    label(&mut d, "GLV00123B（利旧）", (112., 103.), None);
    let rec = recognise_sppid_sheet(
        &d,
        default_legend_class_map(),
        ConfidenceThresholds::default(),
    );
    assert!(
        rec.symbols
            .iter()
            .any(|s| s.sppid_class == "PIDPipingComponent"
                && s.tag.as_deref() == Some("GLV00123B")
                && s.description.as_deref() == Some("利旧")),
        "{:?}",
        rec.symbols
    );
}
