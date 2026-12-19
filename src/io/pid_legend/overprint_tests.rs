use super::*;
use document::entities::{Circle, Text};
use document::types::Vector3;

fn draw_ring(doc: &mut Document, x: f64, radius: f64, layer: &str) -> Handle {
    let mut ring = Circle::new();
    ring.radius = radius;
    ring.center = Vector3::new(x, 10., 0.);
    ring.common.layer = layer.into();
    doc.add_entity(EntityType::Circle(ring)).unwrap()
}

fn letter(doc: &mut Document, x: f64, y: f64, value: &str) -> Handle {
    let t = Text::with_value(value, Vector3::new(x, y, 0.)).with_height(1.5);
    doc.add_entity(EntityType::Text(t)).unwrap()
}

fn tag(doc: &mut Document, x: f64) -> [Handle; 2] {
    [letter(doc, x, 11., "PT"), letter(doc, x, 9., "1010")]
}

fn read(doc: &Document) -> Vec<Recognized> {
    recognise_with_units(doc, &Rules::builtin(), 1.)
        .symbols
        .into_iter()
        .filter(|s| s.tag.as_deref() == Some("PT-1010"))
        .collect()
}

#[test]
fn one_pair_of_text_entities_in_two_identical_plain_rings_has_one_owner() {
    for text_first in [false, true] {
        let mut doc = Document::new();
        let a = draw_ring(&mut doc, 10., 3., "0");
        let (b, labels) = if text_first {
            let labels = tag(&mut doc, 10.);
            (draw_ring(&mut doc, 10., 3., "0"), labels)
        } else {
            (draw_ring(&mut doc, 10., 3., "0"), tag(&mut doc, 10.))
        };
        let symbols = read(&doc);
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].handles.len(), 4);
        for h in [a, b, labels[0], labels[1]] {
            assert!(symbols[0].handles.contains(&h));
            assert!(doc.get_entity(h).is_some());
        }
        assert_eq!(symbols[0].handles[0], a);
        assert_eq!(read(&doc)[0].handles, symbols[0].handles);
    }
}

#[test]
fn different_rings_and_independent_lettering_remain_distinct() {
    for (x, r, layer) in [
        (10.02, 3., "0"),
        (10., 3.1, "0"),
        (10., 3., "OTHER"),
        (30., 3., "0"),
    ] {
        let mut doc = Document::new();
        draw_ring(&mut doc, 10., 3., "0");
        tag(&mut doc, 10.);
        draw_ring(&mut doc, x, r, layer);
        if x == 30. {
            tag(&mut doc, x);
        }
        assert_eq!(read(&doc).len(), 2);
    }
    let mut doc = Document::new();
    for _ in 0..2 {
        draw_ring(&mut doc, 10., 3., "0");
        tag(&mut doc, 10.);
    }
    assert_eq!(read(&doc).len(), 2);
}

#[test]
fn independent_metadata_blocks_compaction_even_on_both_rings() {
    use document::xdata::{ExtendedDataRecord, XDataValue};
    let mut doc = Document::new();
    for _ in 0..2 {
        let mut ring = Circle::from_coords(10., 10., 0., 3.);
        let mut data = ExtendedDataRecord::new("PID_AUTHOR");
        data.add_value(XDataValue::String("role=instrument".into()));
        ring.common.extended_data.add_record(data);
        doc.add_entity(EntityType::Circle(ring)).unwrap();
    }
    tag(&mut doc, 10.);
    assert_eq!(read(&doc).len(), 2);
}

#[test]
fn group_membership_and_third_ring_keep_the_conflict() {
    use document::objects::{Group, ObjectType};
    let mut doc = Document::new();
    let a = draw_ring(&mut doc, 10., 3., "0");
    draw_ring(&mut doc, 10., 3., "0");
    tag(&mut doc, 10.);
    let mut group = Group::new("marked");
    let h = Handle::new(0x777);
    group.handle = h;
    group.entities.push(a);
    doc.objects.insert(h, ObjectType::Group(group));
    assert_eq!(read(&doc).len(), 2);
    let mut triple = Document::new();
    for _ in 0..3 {
        draw_ring(&mut triple, 10., 3., "0");
    }
    tag(&mut triple, 10.);
    assert_eq!(read(&triple).len(), 3);
}

#[test]
fn equal_plan_geometry_with_different_elevation_or_ink_is_not_one_record() {
    for height in [0., 1.] {
        let mut doc = Document::new();
        draw_ring(&mut doc, 10., 3., "0");
        let mut other = Circle::from_coords(10., 10., height, 3.);
        if height == 0. {
            other.common.linetype_scale = 2.;
        }
        doc.add_entity(EntityType::Circle(other)).unwrap();
        tag(&mut doc, 10.);
        assert_eq!(read(&doc).len(), 2);
    }
}

#[test]
fn promoted_overprint_keeps_its_exact_members_after_repeated_promotion() {
    use crate::io::pid_convert::{promote_sheet_to_author, ConvertOptions};
    use crate::pid::persist::PidAuthor;
    let mut doc = Document::new();
    let a = draw_ring(&mut doc, 10., 3., "0");
    let b = draw_ring(&mut doc, 10., 3., "0");
    let labels = tag(&mut doc, 10.);
    let opts = ConvertOptions::default();
    for n in 0..3 {
        let report = promote_sheet_to_author(&mut doc, &opts).unwrap();
        assert_eq!(report.newly_promoted, usize::from(n == 0));
        let author = PidAuthor::load(&doc, a).unwrap();
        assert!(PidAuthor::load(&doc, b).is_none());
        let p = serde_json::from_str::<serde_json::Value>(&author.props).unwrap();
        let handles = p["_member_handles"]
            .as_str()
            .unwrap()
            .split(',')
            .map(|s| u64::from_str_radix(s, 16).unwrap())
            .collect::<HashSet<_>>();
        assert_eq!(
            handles,
            HashSet::from([a.value(), b.value(), labels[0].value(), labels[1].value()])
        );
        assert_eq!(author.tag_status, "ok");
        assert_eq!(read(&doc).len(), 1);
    }
    let EntityType::Circle(second) = doc.get_entity_mut(b).unwrap() else {
        unreachable!()
    };
    second.common.layer = "OTHER".into();
    assert_eq!(read(&doc).len(), 2);
}
