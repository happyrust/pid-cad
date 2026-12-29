//! Synthetic control from #255. A pair of flange faces between two
//! labelled valves is removed during refinement, ahead of a borrower.
use super::*;
use document::entities::{Circle, Line, Text};
use document::types::Vector3;

fn line(doc: &mut Document, x: f64, y: f64, u: f64, v: f64) -> u64 {
    doc.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(x, y, 0.),
        Vector3::new(u, v, 0.),
    )))
    .unwrap()
    .value()
}

fn text(doc: &mut Document, value: &str, x: f64, y: f64) -> u64 {
    doc.add_entity(EntityType::Text(
        Text::with_value(value, Vector3::new(x, y, 0.)).with_height(1.8),
    ))
    .unwrap()
    .value()
}

fn rectangle(doc: &mut Document, x: f64, y: f64, w: f64, h: f64) -> Vec<u64> {
    let mut members = Vec::new();
    for side in [-1., 1.] {
        members.push(line(doc, x + side * w, y - h, x + side * w, y + h));
        members.push(line(doc, x - w, y + side * h, x + w, y + side * h));
    }
    members
}

fn ball(doc: &mut Document, x: f64, y: f64, tag: &str) {
    rectangle(doc, x, y, 1., 2.);
    text(doc, tag, x + 3., y - 0.7);
}

fn check_source(faces: bool, successor: bool) {
    let mut doc = Document::new();
    ball(&mut doc, 20., 17.125, "BV0001");
    if faces {
        line(&mut doc, 19., 19.625, 21., 19.625);
        line(&mut doc, 19., 20.375, 21., 20.375);
        line(&mut doc, 20., 19.625, 20., 20.375);
    }
    ball(&mut doc, 20., 22.875, "BV0002");
    let mut body = rectangle(&mut doc, 51.5, 21., 1.5, 1.);
    body.push(line(&mut doc, 50., 21., 53., 21.));
    let mut circle = Circle::new();
    circle.center = Vector3::new(45., 20., 0.);
    circle.radius = 4.;
    let origin = doc.add_entity(EntityType::Circle(circle)).unwrap().value();
    let labels = [
        text(&mut doc, "ESDV", 43., 20.4),
        text(&mut doc, "123456", 41.5, 18.1),
    ];
    if successor {
        ball(&mut doc, 81., 21., "BV0003");
    }

    let legacy = crate::io::pid_legend::recognise(&doc, &crate::io::pid_legend::Rules::load());
    let original = legacy
        .symbols
        .iter()
        .position(|s| s.class == "shutdown-valve")
        .unwrap();
    assert_eq!(
        legacy.symbols[..original]
            .iter()
            .filter(|s| s.class == "check-valve")
            .count(),
        usize::from(faces)
    );
    let rec = recognise_sppid_sheet(
        &doc,
        crate::io::pid_convert::default_legend_class_map(),
        Default::default(),
    );
    assert_eq!(rec.symbols.len(), 3 + usize::from(successor));
    let valve = &rec.symbols[2];
    assert_eq!(valve.layer, "shutdown-valve");
    assert_eq!(valve.tag.as_deref(), Some("ESDV-123456"));
    assert!(valve.tag_handles.is_empty());
    let mut members = valve.member_handles.clone();
    members.sort_unstable();
    assert_eq!(members, body);
    assert_eq!(valve.at, (51.5, 21.));
    assert_eq!(valve.bbox, (50., 20., 53., 22.));
    assert_eq!(
        valve.ports,
        [
            (50., 21.),
            (53., 21.),
            (51.5, 20.),
            (51.5, 22.),
            (51.5, 21.)
        ]
    );
    if successor {
        assert_eq!(rec.symbols[3].tag.as_deref(), Some("BV0003"));
        assert_eq!(
            rec.borrowed_tag_sources(3).count(),
            0,
            "source leaked to successor"
        );
    }
    assert_eq!(
        rec.borrowed_tag_sources(2).collect::<Vec<_>>(),
        vec![(origin, labels.as_slice())]
    );
    assert_eq!(rec.borrowed_bubbles.len(), 1);
    assert_eq!(rec.borrowed_tag_sources(rec.symbols.len()).count(), 0);
}

#[test]
fn issue_255_borrow_control_without_filter() {
    check_source(false, true);
}

#[test]
fn issue_255_borrow_last_symbol_survives_flange_filter() {
    check_source(true, false);
}

#[test]
fn issue_255_borrow_does_not_move_to_successor() {
    check_source(true, true);
}

#[test]
fn issue_255_borrow_retains_only_survivors_before_appending_fittings() {
    // Isolate the compaction step. Both borrowers deliberately share the
    // same tag and body, so matching by name or geometry would be ambiguous.
    let mut doc = Document::new();
    ball(&mut doc, 20., 17.125, "BV0001");
    ball(&mut doc, 20., 22.875, "BV0002");
    let mut rec = recognise_sppid_sheet(
        &doc,
        crate::io::pid_convert::default_legend_class_map(),
        Default::default(),
    );
    assert_eq!(rec.symbols.len(), 2);
    let mut flange = rec.symbols[0].clone();
    flange.layer = "check-valve".into();
    flange.tag = None;
    flange.tag_handles.clear();
    flange.at = (20., 20.);
    flange.bbox = (19., 19.625, 21., 20.375);
    let faces = |doc: &mut Document| {
        vec![
            line(doc, 19., 19.625, 21., 19.625),
            line(doc, 19., 20.375, 21., 20.375),
            line(doc, 20., 19.625, 20., 20.375),
        ]
    };
    flange.member_handles = faces(&mut doc);
    let mut borrower = rec.symbols[0].clone();
    borrower.layer = "shutdown-valve".into();
    borrower.tag = Some("ESDV-123456".into());
    borrower.tag_handles.clear();
    let mut second = flange.clone();
    second.member_handles = faces(&mut doc);
    // Two gauges with complete root valves. Recovery will reuse both slots
    // vacated at the end of the vector.
    for x in [10., 30.] {
        let mut gauge = rec.symbols[0].clone();
        gauge.at = (x, 20.);
        gauge.bbox = (x - 3., 17., x + 3., 23.);
        gauge.sppid_class = "PIDInstrument".into();
        gauge.tag = Some(format!("PG-{x}"));
        gauge.member_handles.clear();
        gauge.tag_handles.clear();
        gauge.entity_handle = None;
        rec.symbols.push(gauge);
        line(&mut doc, x, 17., x, 16.);
        line(&mut doc, x - 1., 16., x + 1., 16.);
        line(&mut doc, x - 1., 12., x + 1., 12.);
        line(&mut doc, x - 1., 16., x + 1., 12.);
        line(&mut doc, x - 1., 12., x + 1., 16.);
        line(&mut doc, x, 12., x, 8.);
    }
    rec.symbols
        .extend([borrower.clone(), flange, second, borrower]);
    let first = rec.symbols.len() - 4;
    let source = |circle| BubbleSource {
        circle,
        labels: vec![circle + 1, circle + 2],
    };
    rec.borrowed_bubbles.insert(first, vec![source(100)]);
    rec.borrowed_bubbles.insert(first + 1, vec![source(200)]);
    rec.borrowed_bubbles
        .insert(first + 3, vec![source(300), source(400)]);
    legacy_headers::refine_valves(&doc, &mut rec.symbols, &mut rec.borrowed_bubbles);
    assert_eq!(rec.symbols.len(), first + 2);
    assert_eq!(rec.borrowed_bubbles.len(), 2);
    assert_eq!(
        rec.borrowed_tag_sources(first).collect::<Vec<_>>(),
        [(100, &[101, 102][..])]
    );
    assert_eq!(
        rec.borrowed_tag_sources(first + 1).collect::<Vec<_>>(),
        [(300, &[301, 302][..]), (400, &[401, 402][..])]
    );
    // New rows can reuse old positions, but must never inherit old sources.
    let count = rec.symbols.len();
    legacy_headers::recover_fittings(&doc, &mut rec.symbols, &mut Vec::new(), 1.);
    assert_eq!(rec.symbols.len(), count + 2);
    for (fitting, x) in rec.symbols[count..].iter().zip([10., 30.]) {
        assert_eq!(fitting.layer, "root-valve");
        assert_eq!(fitting.ports, [(x, 12.), (x, 16.)]);
        assert!(fitting.tag.is_none() && fitting.tag_handles.is_empty());
    }
    assert_eq!(rec.borrowed_tag_sources(count).count(), 0);
    assert_eq!(rec.borrowed_tag_sources(count + 1).count(), 0);
}
