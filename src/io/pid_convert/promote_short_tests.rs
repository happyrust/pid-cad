//! #241. The length exception is for real reciprocal valve ports only.
use super::*;
use document::entities::{Insert, Line, Text};
use document::types::Vector3;

const BLOCK: &str = "BALL VALVE TYPE 2";

fn point(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.)
}
fn line(doc: &mut Document, a: (f64, f64), b: (f64, f64)) -> Handle {
    let mut l = Line::from_points(point(a.0, a.1), point(b.0, b.1));
    l.common.layer = "11".into();
    doc.add_entity(EntityType::Line(l)).unwrap()
}
fn block(doc: &mut Document, at: (f64, f64)) -> Handle {
    let mut v = Insert::new(BLOCK, point(at.0, at.1));
    v.common.layer = "11".into();
    doc.add_entity(EntityType::Insert(v)).unwrap()
}
fn make_pair(gap: f64, reverse: bool) -> (Document, Handle, [Handle; 2]) {
    tagged_pair(gap, reverse, ["BV12340A", "BV12341A"])
}

fn tagged_pair(gap: f64, reverse: bool, tags: [&str; 2]) -> (Document, Handle, [Handle; 2]) {
    let mut d = Document::new();
    super::tests::define_block(&mut d, BLOCK, 6., 4.);
    let left = block(&mut d, (100., 100.));
    let right = block(&mut d, (106. + gap, 100.));
    for (label, x, y) in [(tags[0], 95., 104.), (tags[1], 105. + gap, 93.5)] {
        let mut t = Text::with_value(label, point(x, y)).with_height(2.5);
        t.common.layer = "11".into();
        d.add_entity(EntityType::Text(t)).unwrap();
    }
    let mut pts = [(103., 100.), (103. + gap, 100.)];
    if reverse {
        pts.reverse();
    }
    let h = line(&mut d, pts[0], pts[1]);
    (d, h, [left, right])
}

fn verify(d: &Document, h: Handle, owners: [Handle; 2]) {
    let t = TopologyTable::load(d);
    let seg = t
        .pipe_segments
        .iter()
        .find(|s| s.handle == handle_text(h))
        .expect("valve link missing");
    for (i, owner) in owners.into_iter().enumerate() {
        let name = VALVE_PORT_NAMES[1 - i];
        let fitting = t
            .fittings
            .iter()
            .find(|f| f.handle == handle_text(owner))
            .unwrap();
        assert_eq!(fitting.ports[name], Some(handle_text(h)));
        let peer = format!("{}:{}", fitting.handle, name);
        assert_eq!(
            [&seg.start, &seg.end]
                .iter()
                .filter(|s| s.peer.as_deref() == Some(peer.as_str()))
                .count(),
            1
        );
    }
}
#[test]
fn issue241_two_real_valves_keep_reciprocal_ports_at_the_noise_boundary() {
    for gap in [1.5, 1.999, 2., 2.001] {
        for rev in [false, true] {
            let (mut doc, h, owners) = make_pair(gap, rev);
            for _ in 0..2 {
                promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
                verify(&doc, h, owners);
            }
            let dual =
                save_author_document_to_dual(&doc, "LINK", &ConvertOptions::default()).unwrap();
            assert_eq!(dual.report.piping_synthesis.piping_ports, 2);
        }
    }
}
#[test]
fn issue241_noise_must_not_create_a_segment_or_steal_a_port() {
    for mode in 0..9 {
        let (mut doc, h, _) = make_pair(1.5, false);
        match mode {
            0 => {
                block(&mut doc, (100., 100.));
            }
            1 => {
                line(&mut doc, (104.5, 100.), (103., 100.));
            }
            2 => {
                line(&mut doc, (103., 100.), (103., 120.));
            }
            3 => {
                line(&mut doc, (103.75, 95.), (103.75, 105.));
            }
            4 => {
                line(&mut doc, (103., 100.), (103.4, 100.));
            }
            _ => {
                let Some(EntityType::Line(l)) = doc.get_entity_mut(h) else {
                    unreachable!()
                };
                match mode {
                    5 => l.end.y += 0.2,
                    6 => l.end.x -= 0.1,
                    7 => l.common.invisible = true,
                    _ => l.common.layer = "NOTE".into(),
                }
            }
        }
        promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
        let table = TopologyTable::load(&doc);
        assert!(
            !table
                .pipe_segments
                .iter()
                .any(|p| p.handle == handle_text(h)),
            "case {mode}"
        );
    }
}

#[test]
fn issue241_non_pipe_and_off_axis_strokes_are_not_links() {
    for case in 0..10 {
        let (mut doc, h, [left, right]) = make_pair(1.5, false);
        let mut opts = ConvertOptions::default();
        match case {
            0 => {
                doc.remove_entity(right).unwrap();
            }
            1 => {
                let Some(EntityType::Line(l)) = doc.get_entity_mut(h) else {
                    unreachable!()
                };
                l.start.z = 1.;
            }
            2 => {
                let Some(EntityType::Line(l)) = doc.get_entity_mut(h) else {
                    unreachable!()
                };
                l.common.layer = "NOTES".into();
                opts.pipe_layers.push("NOTES".into());
            }
            3 => {
                let Some(EntityType::Insert(r)) = doc.get_entity_mut(right) else {
                    unreachable!()
                };
                r.insert_point = point(101.5, 100.);
            }
            4 => {
                let Some(EntityType::Insert(l)) = doc.get_entity_mut(left) else {
                    unreachable!()
                };
                l.common.invisible = true;
            }
            5 => {
                PidAuthor::new("INSTRUMENT", "INST").store(&mut doc, h);
            }
            6 => {
                let Some(EntityType::Line(l)) = doc.get_entity_mut(h) else {
                    unreachable!()
                };
                l.end = l.start;
            }
            7 => {
                let Some(EntityType::Insert(r)) = doc.get_entity_mut(right) else {
                    unreachable!()
                };
                r.insert_point = point(104.5, 103.);
                r.rotation = std::f64::consts::FRAC_PI_2;
            }
            _ => {
                let mut layer = document::tables::Layer::new("PIPE_SKIP");
                if case == 8 {
                    layer.turn_off();
                } else {
                    layer.is_plottable = false;
                }
                doc.layers.add(layer).unwrap();
                let Some(EntityType::Line(l)) = doc.get_entity_mut(h) else {
                    unreachable!()
                };
                l.common.layer = "PIPE_SKIP".into();
            }
        }
        promote_sheet_to_author(&mut doc, &opts).unwrap();
        assert!(
            TopologyTable::load(&doc).segment_by_handle(h).is_none(),
            "case {case}"
        );
        if case == 5 {
            assert_eq!(PidAuthor::load(&doc, h).unwrap().type_code, "INSTRUMENT");
        }
    }
}

#[test]
fn issue241_competing_claim_or_conflicting_number_preserves_existing_pipe() {
    for conflict in [false, true] {
        let (mut doc, h, [left, _]) = make_pair(1.5, false);
        let original = if conflict {
            for (value, x) in [("15-IA-02012-B9-", 38.), ("50-PG-02011-B9-", 91.)] {
                let mut t = Text::with_value(value, point(x, 103.)).with_height(2.5);
                t.common.layer = "11".into();
                doc.add_entity(EntityType::Text(t)).unwrap();
            }
            line(&mut doc, (20., 100.), (97., 100.))
        } else {
            // Near the port, but the drawings do not touch.
            line(&mut doc, (103., 100.3), (103., 112.))
        };
        promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
        let table = TopologyTable::load(&doc);
        assert!(table.segment_by_handle(h).is_none());
        let segment = table.segment_by_handle(original).unwrap();
        let slot = usize::from(!conflict);
        let name = VALVE_PORT_NAMES[slot];
        let expected = format!("{}:{name}", handle_text(left));
        let side = if conflict {
            &segment.end
        } else {
            &segment.start
        };
        assert_eq!(side.peer.as_deref(), Some(expected.as_str()));
        assert_eq!(
            table
                .fittings
                .iter()
                .find(|f| f.handle == handle_text(left))
                .unwrap()
                .ports[name],
            Some(handle_text(original))
        );
    }
}

#[test]
fn issue241_unanchored_noise_and_short_polyline_stay_out() {
    use document::entities::{LwPolyline, LwVertex};
    let (mut doc, h, _) = make_pair(1.5, false);
    doc.remove_entity(h).unwrap();
    let mut p = LwPolyline::new();
    p.common.layer = "11".into();
    p.vertices.push(LwVertex::from_coords(103., 100.));
    p.vertices.push(LwVertex::from_coords(104.5, 100.));
    doc.add_entity(EntityType::LwPolyline(p)).unwrap();
    line(&mut doc, (250., 100.), (251.999, 100.));
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    assert!(TopologyTable::load(&doc).pipe_segments.is_empty());
}

#[test]
fn issue241_no_line_number_does_not_override_conflicting_valve_sizes() {
    for reverse in [false, true] {
        for (right, expected) in [("BV12341A 4\"", "4 in"), ("BV12341A 2\"", "2 in")] {
            let (mut doc, h, owners) = tagged_pair(1.5, reverse, ["BV12340A 2\"", right]);
            let opts = ConvertOptions::default();
            let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), opts.thresholds);
            assert!(rec.pipe_labels.is_empty());
            for (owner, size) in owners.into_iter().zip(["2 in", expected]) {
                let sym = rec
                    .symbols
                    .iter()
                    .find(|s| s.entity_handle == Some(owner.value()))
                    .unwrap();
                assert_eq!(sym.nominal_diameter.as_deref(), Some(size));
            }
            promote_sheet_to_author(&mut doc, &opts).unwrap();
            if expected == "2 in" {
                verify(&doc, h, owners);
            } else {
                let table = TopologyTable::load(&doc);
                assert!(table.segment_by_handle(h).is_none());
                assert!(table
                    .fittings
                    .iter()
                    .all(|f| f.ports.values().all(Option::is_none)));
            }
        }
    }
}

#[test]
fn issue241_a_symbol_member_never_becomes_the_short_link() {
    let (mut doc, h, owners) = make_pair(1.5, false);
    let opts = ConvertOptions::default();
    let mut rec = recognise_sppid_sheet(&doc, default_legend_class_map(), opts.thresholds);
    let symbols = owners.map(|handle| {
        let Some(EntityType::Insert(insert)) = doc.get_entity(handle) else {
            unreachable!()
        };
        let ports = crate::pid::symbols::placed_ports(&doc, insert);
        let mut author = PidAuthor::new("VALVE", "");
        author.topology = ROLE_FITTING.into();
        author.ports = VALVE_PORT_NAMES.join(",");
        author.store(&mut doc, handle);
        ownership::PromotedSym {
            faces: None,
            handle,
            sppid_class: "PIDPipingComponent".into(),
            source_block: BLOCK.into(),
            nominal_diameter: None,
            tag: None,
            to_from_text: None,
            ports,
        }
    });
    let solve = |doc: &mut Document, rec: &crate::io::pid_convert::recognize::SheetRecognition| {
        ownership::resolve(
            doc,
            &symbols,
            Vec::new(),
            rec,
            &opts,
            &mut PromoteReport::default(),
            |l| l == "11",
        )
        .unwrap()
    };
    rec.symbols[0].member_handles.push(h.value());
    assert!(solve(&mut doc, &rec).segment_by_handle(h).is_none());
    assert!(PidAuthor::load(&doc, h).is_none());
    rec.symbols[0].member_handles.pop();
    assert!(solve(&mut doc, &rec).segment_by_handle(h).is_some());
}
