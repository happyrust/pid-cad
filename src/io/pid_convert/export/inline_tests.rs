//! Direct-export and authoring regressions for a loose valve on a pipe layer.
use super::*;
use document::entities::{Circle, Line, LwPolyline, LwVertex, Text};
use document::types::Vector3;
use document::EntityType;

fn example(gap: f64, flipped: bool, with_pipes: bool) -> (Document, BTreeSet<u64>) {
    valve_drawing(gap, flipped, with_pipes, "11")
}

fn valve_drawing(
    gap: f64,
    flipped: bool,
    with_pipes: bool,
    pipe_layer: &str,
) -> (Document, BTreeSet<u64>) {
    let mut doc = Document::new();
    let mut strokes = BTreeSet::new();
    let point = |x: f64, y: f64| Vector3::new(100.0 + x, 100.0 + y, 0.0);
    let face = 2.28;
    let mut c = Circle::new();
    c.common.layer = "11".into();
    c.center = point(0., 0.);
    c.radius = 0.88;
    doc.add_entity(EntityType::Circle(c)).unwrap();
    for s in [-1., 1.] {
        for (a, b) in [
            (point(-1.14, s * face), point(1.14, s * face)),
            (point(1.14, s * face), point(0.395, s * 0.79)),
            (point(-0.395, s * 0.79), point(-1.14, s * face)),
        ] {
            let mut line = Line::from_points(a, b);
            line.common.layer = "11".into();
            let handle = doc.add_entity(EntityType::Line(line)).unwrap();
            strokes.insert(handle.value());
        }
        if with_pipes {
            let mut pipe = LwPolyline::new();
            pipe.common.layer = pipe_layer.into();
            let mut ys = [s * (face + if s > 0. { gap } else { 0. }), s * 70.];
            if (s < 0.) != flipped {
                ys.reverse();
            }
            for y in ys {
                pipe.vertices.push(LwVertex::from_coords(100., 100. + y));
            }
            doc.add_entity(EntityType::LwPolyline(pipe)).unwrap();
            let mut label = Text::with_value("100-PG-0123456-B5-P40", point(-6., s * 38. - 13.))
                .with_height(2.1);
            label.rotation = std::f64::consts::FRAC_PI_2;
            label.common.layer = "11".into();
            doc.add_entity(EntityType::Text(label)).unwrap();
        }
    }
    for (v, x) in [("BV1234567A", 4.8), ("4″", -6.6)] {
        let mut t = Text::with_value(v, point(x, -0.8)).with_height(2.);
        t.common.layer = "11".into();
        doc.add_entity(EntityType::Text(t)).unwrap();
    }
    let mut note = Line::from_points(point(3., 10.), point(7., 10.));
    note.common.layer = "NOTES".into();
    doc.add_entity(EntityType::Line(note)).unwrap();
    (doc, strokes)
}

#[test]
fn custom_pipe_layer_survives_valve_members_on_the_regular_layer() {
    use crate::io::pid_convert::promote_sheet_to_author;
    let (mut doc, _) = valve_drawing(0., false, true, "PROCESS-LINE");
    let promoted = promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    assert_eq!(promoted.pipe_segments_promoted, 2);
}

#[test]
fn same_layer_body_does_not_compete_with_real_pipe_ends() {
    for (gap, flipped, connected) in [(0., false, 2), (0., true, 2), (12., false, 1)] {
        let (doc, body) = example(gap, flipped, true);
        let state = build_core_conversion(&doc, "V01", &ConvertOptions::default(), None, None)
            .expect("convert test valve");
        let valve = state
            .rec
            .symbols
            .iter()
            .find(|s| s.tag.as_deref() == Some("BV1234567A") && s.known)
            .expect("recognized ball valve");
        assert!(body.iter().all(|h| valve.member_handles.contains(h)));
        assert_eq!(state.placed_runs.len(), 2);
        assert_eq!(state.report.piping_synthesis.piping_ports, connected);
        for run in &state.placed_runs {
            assert!(run.entities.iter().flatten().all(|h| !body.contains(h)));
            assert!(run.points.iter().all(|p| (p.0 - 100.).abs() < 1e-6));
        }
    }
}

#[test]
fn isolated_same_layer_valve_keeps_ordinary_line_out_of_the_network() {
    let (doc, _) = example(0., false, false);
    let state = build_core_conversion(&doc, "V02", &ConvertOptions::default(), None, None).unwrap();
    assert_eq!(state.placed_symbols.len(), 1);
    assert!(state.placed_runs.is_empty());
    assert_eq!(state.report.piping_synthesis.piping_ports, 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn same_layer_valve_ownership_is_preserved_during_promotion() {
    use crate::io::pid_convert::{promote_sheet_to_author, save_author_document_to_dual};
    for with_pipes in [true, false] {
        let (mut doc, _) = example(0., false, with_pipes);
        let opts = ConvertOptions::default();
        let promoted = promote_sheet_to_author(&mut doc, &opts).unwrap();
        let count = if with_pipes { 2 } else { 0 };
        assert_eq!(promoted.pipe_segments_promoted, count);
        let dual = save_author_document_to_dual(&doc, "V03", &opts).unwrap();
        assert_eq!(dual.report.piping_synthesis.piping_ports, count);
    }
}

fn globe_with_bars(branch: bool) -> (Document, BTreeSet<u64>) {
    let mut doc = Document::new();
    let mut bars = BTreeSet::new();
    let point = |x: f64, y: f64| Vector3::new(165. + x, 135. + y, 0.);
    for (x, y, u, v) in [
        (-2.8, -1.4, 2.8, 1.4),
        (-2.8, 1.4, 2.8, -1.4),
        (-2.8, -1.4, -2.8, 1.4),
        (2.8, -1.4, 2.8, 1.4),
        (-3.45, -1.4, -3.45, 1.4),
        (3.45, -1.4, 3.45, 1.4),
        (-65., 0., -3.45, 0.),
        (3.45, 0., 65., 0.),
    ] {
        let mut line = Line::from_points(point(x, y), point(u, v));
        line.common.layer = "11".into();
        let h = doc.add_entity(EntityType::Line(line)).unwrap();
        if x == u && x.abs() > 3. {
            bars.insert(h.value());
        }
    }
    if branch {
        let mut leg = Line::from_points(point(3.45, 1.4), point(3.45, 35.));
        leg.common.layer = "11".into();
        doc.add_entity(EntityType::Line(leg)).unwrap();
    }
    for (value, x, y) in [
        ("GLV1234567A", -5., 5.4),
        ("4″", -2., -6.),
        ("100-PG-0123456-B5-P40", -48., 4.),
        ("100-PG-0123456-B5-P40", 24., 4.),
    ] {
        let text = Text::with_value(value, point(x, y)).with_height(2.1);
        doc.add_entity(EntityType::Text(text)).unwrap();
    }
    (doc, bars)
}

#[test]
fn same_layer_paired_bars_remain_ordinary_lines() {
    let (doc, bars) = globe_with_bars(false);
    let state = build_core_conversion(&doc, "V04", &ConvertOptions::default(), None, None).unwrap();
    assert_eq!(state.placed_symbols.len(), 1);
    assert_eq!(state.placed_runs.len(), 2);
    assert_eq!(state.report.piping_synthesis.piping_ports, 2);
    assert!(state.placed_runs.iter().all(|run| run
        .entities
        .iter()
        .flatten()
        .all(|h| !bars.contains(h))));
    assert!(state.rec.symbols[0]
        .member_handles
        .iter()
        .all(|h| !bars.contains(h)));
}

#[test]
fn a_connected_branch_disqualifies_the_pair_of_bars() {
    let (doc, bars) = globe_with_bars(true);
    let state = build_core_conversion(&doc, "V05", &ConvertOptions::default(), None, None).unwrap();
    let ids: BTreeSet<_> = state
        .placed_runs
        .iter()
        .flat_map(|r| r.entities.iter().flatten().copied())
        .collect();
    assert!(bars.is_subset(&ids));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn nearby_note_is_inside_the_unframed_sheet_without_including_far_outliers() {
    use crate::io::pid_convert::sheet_layout::SourcePaper;
    let mut doc = Document::new();
    for (a, b) in [
        ((162.2, 133.6), (167.8, 136.4)),
        ((162.2, 136.4), (167.8, 133.6)),
        ((162.2, 133.6), (162.2, 136.4)),
        ((167.8, 133.6), (167.8, 136.4)),
        ((170., 147.), (175., 147.)),
    ] {
        let line = Line::from_points(Vector3::new(a.0, a.1, 0.), Vector3::new(b.0, b.1, 0.));
        doc.add_entity(EntityType::Line(line)).unwrap();
    }
    let sheet = SourcePaper::of(&doc);
    assert!(!sheet.framed);
    assert!(sheet.rect.2 >= 175. && sheet.rect.3 >= 147.);
    let mut far = Line::from_points(
        Vector3::new(8000., 9000., 0.),
        Vector3::new(8500., 9000., 0.),
    );
    far.common.layer = "NOTES".into();
    doc.add_entity(EntityType::Line(far)).unwrap();
    let sheet = SourcePaper::of(&doc);
    assert!(sheet.rect.2 < 8000. && sheet.rect.3 < 9000.);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn paired_valve_round_trip_keeps_drawing_objects_and_pipe_ends() {
    use crate::io::pid_convert::{
        plan_or_apply_sheet_renumber, promote_sheet_to_author, save_author_document_to_dual,
        sync_author_after_edit, sync_paired_canvas_tag_texts, RenumberOptions,
    };
    use crate::pid::PidAuthor;
    let opts = ConvertOptions::default();
    for flipped in [false, true] {
        let (mut doc, _) = example(0., flipped, true);
        let direct = convert_document_to_publish(&doc, "PAIR", &opts).unwrap();
        promote_sheet_to_author(&mut doc, &opts).unwrap();
        let owner = doc
            .model_space_entities()
            .map(|e| e.common().handle)
            .find(|&h| PidAuthor::load(&doc, h).is_some_and(|a| a.tag == "BV1234567A"))
            .unwrap();
        let initial = save_author_document_to_dual(&doc, "PAIR", &opts).unwrap();
        for (from, to) in [("BV1234567A", "BV1234567B"), ("BV1234567B", "BV1234567A")] {
            let stats = plan_or_apply_sheet_renumber(
                "PAIR",
                &mut doc,
                Some(&[owner]),
                &RenumberOptions {
                    from_pattern: from.into(),
                    to_pattern: to.into(),
                    dry_run: false,
                    force: false,
                },
            );
            assert_eq!(stats.items.len(), 1);
            assert!(stats.conflicts.is_empty());
            sync_paired_canvas_tag_texts(&mut doc);
            sync_author_after_edit(&mut doc);
            let saved = save_author_document_to_dual(&doc, "PAIR", &opts).unwrap();
            assert_eq!(saved.report.doc_uid, initial.report.doc_uid);
            assert_eq!(saved.report.doc_uid, direct.1.doc_uid);
            assert_eq!(saved.report.piping_synthesis.piping_ports, 2);
            assert_eq!(
                saved.report.piping_synthesis.endpoint_connections,
                direct.1.piping_synthesis.endpoint_connections
            );
            assert_eq!(saved.publish.meta_xml, initial.publish.meta_xml);
            let data = String::from_utf8_lossy(&saved.publish.data_xml);
            assert!(data.contains(to));
            assert!(!data.contains(from));
            assert_eq!(
                data.replace(to, "BV1234567A"),
                String::from_utf8_lossy(&initial.publish.data_xml)
            );
        }
    }
}
