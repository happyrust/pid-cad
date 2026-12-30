fn valve_285_doc(xs: &[f64], labels: &[(&str, f64, f64)]) -> SheetRecognition {
    let mut doc = Document::new();
    define_block(&mut doc, "GATE VALVE TYPE 2", box_lines(6.0, 4.0));
    for &x in xs {
        add_ins(&mut doc, "GATE VALVE TYPE 2", x, 100., "11");
    }
    for &(s, x, y) in labels {
        add_txt(&mut doc, s, x, y, "11");
    }
    recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default())
}

#[test]
fn valve_285_non_tag_never_names_a_gate() {
    for note in [
        "XF00",
        "DN100",
        "EL100",
        "GLV12345A",
        "BV12345A",
        "GV12345A/B",
        "PT01001",
    ] {
        let r = valve_285_doc(&[100.], &[(note, 99., 104.)]);
        assert_eq!(r.symbols.len(), 1);
        assert!(r.symbols[0].tag.is_none(), "{note}");
    }
}

#[test]
fn valve_285_disputed_labels_are_not_a_quota() {
    let a = valve_285_doc(&[96., 104.], &[("GV12345B", 100., 104.)]);
    assert!(a.symbols.iter().all(|s| s.tag.is_none()));
    let b = valve_285_doc(&[100.], &[("GV12345A", 99., 104.), ("GV12345B", 99., 96.)]);
    assert!(b.symbols[0].tag.is_none());
}

#[test]
fn valve_285_two_rows_retain_both_handles_and_suffix() {
    let r = valve_285_doc(&[100.], &[("GV", 100., 107.), ("12345B", 100., 104.)]);
    assert_eq!(r.symbols[0].tag.as_deref(), Some("GV12345B"));
    assert_eq!(r.symbols[0].tag_handles.len(), 2);
}

#[test]
fn valve_285_orphan_does_not_create_a_body() {
    let r = valve_285_doc(&[], &[("GV12345A", 100., 104.)]);
    assert!(r.symbols.is_empty());
    assert!(r.orphan_tags.iter().any(|s| s == "GV12345A"));
}

#[test]
fn valve_285_each_body_keeps_its_own_tag_even_when_values_repeat() {
    for other in ["GV12345A", "GV12345B"] {
        let r = valve_285_doc(
            &[100., 140.],
            &[("GV12345A", 100., 104.), (other, 140., 104.)],
        );
        assert_eq!(r.symbols.len(), 2);
        assert_eq!(r.symbols[0].tag.as_deref(), Some("GV12345A"));
        assert_eq!(r.symbols[1].tag.as_deref(), Some(other));
        assert_ne!(r.symbols[0].tag_handles, r.symbols[1].tag_handles);
    }
}

#[test]
fn valve_285_shape_is_required_even_with_a_plausible_tag() {
    let mut doc = Document::new();
    for (a, b) in [((98., 99.), (102., 99.)), ((98., 99.), (98., 101.))] {
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.),
            Vector3::new(b.0, b.1, 0.),
        )))
        .unwrap();
    }
    add_txt(&mut doc, "GV12345A", 100., 104., "0");
    let r = crate::io::pid_legend::recognise_with_units(
        &doc,
        &crate::io::pid_legend::Rules::builtin(),
        1.,
    );
    assert!(!r.symbols.iter().any(|s| s.tag.is_some()));
}

#[test]
fn valve_285_gate_tick_survives_mirror_scale_and_rotation() {
    for angle in [0.0_f64, 0.38, std::f64::consts::FRAC_PI_2] {
        for scale in [-1.0_f64, 0.75, 1.1] {
            let mut doc = Document::new();
            let (sn, cs) = angle.sin_cos();
            let pt = |x: f64, y: f64| {
                Vector3::new(
                    50. + x * scale * cs - y * scale.abs() * sn,
                    50. + x * scale * sn + y * scale.abs() * cs,
                    0.,
                )
            };
            for (x, y, u, v) in [
                (-2., 1., 2., -1.),
                (-2., -1., 2., 1.),
                (-2., -1., -2., 1.),
                (2., -1., 2., 1.),
                (0., -0.7, 0., 0.7),
            ] {
                doc.add_entity(EntityType::Line(Line::from_points(pt(x, y), pt(u, v))))
                    .unwrap();
            }
            let observe = |d: &Document| {
                crate::io::pid_legend::recognise_with_units(
                    d,
                    &crate::io::pid_legend::Rules::builtin(),
                    1.,
                )
            };
            let r = observe(&doc);
            assert!(
                r.symbols
                    .iter()
                    .any(|s| s.class == "gate" && s.tag.is_none() && s.handles.len() == 5),
                "missing gate {angle} {scale}"
            );
            add_txt(&mut doc, "GLV12345A", 50., 54., "0");
            assert!(observe(&doc).symbols.iter().all(|s| s.tag.is_none()));
            add_txt(&mut doc, "GV", 50., 56., "0");
            add_txt(&mut doc, "12345A", 50., 53., "0");
            assert!(observe(&doc).symbols.iter().any(|s| s.class == "gate"
                && s.tag.as_deref() == Some("GV12345A")
                && s.tag_handles.len() == 2));
        }
    }
}

#[test]
fn valve_285_three_polylines_and_pipe_do_not_share_handles() {
    use document::entities::{LwPolyline, LwVertex};
    let mut doc = Document::new();
    for points in [
        vec![(48., 49.), (48., 51.), (52., 49.)],
        vec![(52., 49.), (52., 51.), (48., 49.)],
        vec![(50., 49.3), (50., 50.7)],
    ] {
        let mut poly = LwPolyline::new();
        for (x, y) in points {
            poly.vertices.push(LwVertex::from_coords(x, y));
        }
        doc.add_entity(EntityType::LwPolyline(poly)).unwrap();
    }
    let pipe = doc
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(50., 20., 0.),
            Vector3::new(50., 80., 0.),
        )))
        .unwrap();
    add_txt(&mut doc, "GV12345A", 50., 54., "0");
    let r = crate::io::pid_legend::recognise_with_units(
        &doc,
        &crate::io::pid_legend::Rules::builtin(),
        1.,
    );
    let gate = r.symbols.iter().find(|z| z.class == "gate").unwrap();
    assert_eq!(gate.handles.len(), 3);
    assert!(!gate.handles.contains(&pipe));
    assert_eq!(gate.tag.as_deref(), Some("GV12345A"));
}

#[test]
fn valve_285_notes_are_locatable_without_erasing_text() {
    let mut doc = Document::new();
    define_block(&mut doc, "GATE VALVE TYPE 2", box_lines(6., 4.));
    add_ins(&mut doc, "GATE VALVE TYPE 2", 100., 100., "11");
    for layer in ["LEGEND", "TITLEBLOCK", "DIM", "TABLE", "NOTES"] {
        add_txt(&mut doc, "GV12345A", 100., 104., layer);
    }
    add_txt(&mut doc, "XF00", 100., 104., "11");
    let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    assert!(r.symbols.iter().all(|s| s.tag.is_none()));
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    let records = valve_review(&doc, &r);
    assert_eq!(
        records
            .iter()
            .filter(|v| v.state == ValveState::Excluded)
            .count(),
        6
    );
    assert!(records.iter().any(|v| v.state == ValveState::Missing));
    assert!(records
        .iter()
        .any(|v| v.raw == ["XF00"] && v.text.len() == 1));
    assert_eq!(doc.model_space_entities().count(), 7);
}

#[test]
fn valve_285_neighbouring_cross_and_round_body_keep_their_own_anchors() {
    use document::entities::Circle;
    let mut d = Document::new();
    let point = |x, y| Vector3::new(x, y, 0.);
    for y in [50., 56.] {
        for sign in [-1., 1.] {
            d.add_entity(EntityType::Line(Line::from_points(
                point(49., y + sign * 2.),
                point(51., y + sign * 2.),
            )))
            .unwrap();
            if y == 50. {
                for dx in [-1., 1.] {
                    d.add_entity(EntityType::Line(Line::from_points(
                        point(50. + dx, y + sign * 2.),
                        point(50. + dx * 0.36, y + sign * 0.72),
                    )))
                    .unwrap();
                }
            } else {
                d.add_entity(EntityType::Line(Line::from_points(
                    point(49., y + sign * 2.),
                    point(51., y - sign * 2.),
                )))
                .unwrap();
            }
        }
    }
    let mut circle = Circle::new();
    circle.center = point(50., 50.);
    circle.radius = 0.805;
    d.add_entity(EntityType::Circle(circle)).unwrap();
    add_txt(&mut d, "BV12345A", 42., 51., "0");
    add_txt(&mut d, "GLV12345A", 42., 55., "0");
    let r = crate::io::pid_legend::recognise_with_units(
        &d,
        &crate::io::pid_legend::Rules::builtin(),
        1.,
    );
    for (name, y) in [("BV12345A", 50.), ("GLV12345A", 56.)] {
        let v = r
            .symbols
            .iter()
            .find(|s| s.tag.as_deref() == Some(name))
            .unwrap();
        assert!((v.at.1 - y).abs() < 0.01);
    }
}

#[test]
fn valve_285_split_diagonal_and_marked_body_override_nearby_plain_cross() {
    let mut d = Document::new();
    for x in [50., 57.] {
        let pt = |a, b| Vector3::new(x + a, 50. + b, 0.);
        let mut strokes = vec![(-2., 1., -2., -1.), (2., 1., 2., -1.), (-2., 1., 2., -1.)];
        if x == 50. {
            strokes.extend([(-2., -1., 0., 0.), (0., 0., 2., 1.), (0., -0.8, 0., 0.8)]);
        } else {
            strokes.push((-2., -1., 2., 1.));
        }
        for (a, b, c, e) in strokes {
            d.add_entity(EntityType::Line(Line::from_points(pt(a, b), pt(c, e))))
                .unwrap();
        }
    }
    add_txt(&mut d, "GV12345B", 54., 54., "0");
    add_txt(&mut d, "GLV12345A", 53., 46., "0");
    let r = crate::io::pid_legend::recognise_with_units(
        &d,
        &crate::io::pid_legend::Rules::builtin(),
        1.,
    );
    for (name, x, n) in [("GV12345B", 50., 6), ("GLV12345A", 57., 4)] {
        let s = r
            .symbols
            .iter()
            .find(|s| s.tag.as_deref() == Some(name))
            .unwrap();
        assert_eq!(s.at.0, x);
        assert_eq!(s.handles.len(), n);
    }
}
#[test]
fn valve_285_known_gate_cannot_be_bound_from_a_missing_tag() {
    use crate::io::pid_convert::mapping::*;
    let mut d = Document::new();
    define_block(&mut d, "GATE VALVE TYPE 2", box_lines(6., 4.));
    add_ins(&mut d, "GATE VALVE TYPE 2", 100., 100., "11");
    let rows = scan(&d, std::path::Path::new("sample.dwg"), "edition");
    let gate = rows.iter().find(|x| x.name == "GATE VALVE TYPE 2").unwrap();
    let lib = crate::pid::symbols::SymbolLibrary::builtin();
    let ts = targets(&lib);
    let target = ts.iter().find(|v| v.kind == "VALVE_GATE").unwrap();
    let decision = Decision {
        group: gate.group(),
        choice: Choice::Bound(target.clone()),
        exception: false,
        reason: String::new(),
    };
    assert!(validate(gate, &decision, &lib, &ts)
        .unwrap_err()
        .contains("位号"));
    let mut other = gate.clone();
    other.hash = "other edition".into();
    assert_ne!(other.id(), gate.id());
}

#[test]
fn valve_285_long_label_uses_its_text_extent_only_for_a_complete_gate() {
    let watch = |angle: f64, repeats: usize, mark: bool| {
        let mut doc = Document::new();
        for (x, y, u, v) in [
            (-1.25, 0.8, -1.25, -0.8),
            (1.25, 0.8, 1.25, -0.8),
            (-1.25, -0.8, 1.25, 0.8),
            (-1.25, 0.8, 1.25, -0.8),
            (0., -0.72, 0., 0.72),
        ] {
            if x == 0. && !mark {
                continue;
            }
            doc.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(62. + x, 54. + y, 0.),
                Vector3::new(62. + u, 54. + v, 0.),
            )))
            .unwrap();
        }
        for _ in 0..repeats {
            let mut text = Text::with_value("GV12345", Vector3::new(50., 50., 0.)).with_height(2.);
            text.rotation = angle;
            text.width_factor = 0.75;
            doc.add_entity(EntityType::Text(text)).unwrap();
        }
        crate::io::pid_legend::recognise_with_units(
            &doc,
            &crate::io::pid_legend::Rules::builtin(),
            1.,
        )
    };
    assert!(watch(0., 1, true)
        .symbols
        .iter()
        .any(|v| v.class == "gate" && v.tag.as_deref() == Some("GV12345")));
    for v in [
        watch(std::f64::consts::PI, 1, true),
        watch(0., 2, true),
        watch(0., 1, false),
    ] {
        assert!(v.symbols.iter().all(|v| v.tag.is_none()));
    }
}

#[test]
fn valve_285_split_orphan_retains_each_original_row() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    let mut doc = Document::new();
    add_txt(&mut doc, "12345B", 100., 104., "11");
    add_txt(&mut doc, "GV", 100., 107., "11");
    let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    let audit = valve_review(&doc, &r);
    assert!(audit
        .iter()
        .any(|e| e.state == ValveState::Orphan && e.raw == ["GV", "12345B"] && e.text.len() == 2));
    assert!(r.symbols.is_empty());
}

#[test]
fn valve_285_layered_notes_do_not_let_an_instrument_name_a_manual_valve() {
    for name in ["BALL VALVE TYPE 2", "GLOBE VALVE TYPE 1"] {
        let mut doc = Document::new();
        define_block(&mut doc, name, box_lines(6., 4.));
        add_ins(&mut doc, name, 100., 100., "11");
        add_txt(&mut doc, "PT01234A", 100., 104., "12");
        add_txt(&mut doc, "XF00", 100., 105., "11");
        let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        assert!(r.symbols.iter().all(|v| v.tag.is_none()));
    }
}

#[test]
fn valve_285_duplicate_text_does_not_jump_from_gate_to_a_fitting() {
    let mut doc = Document::new();
    for name in ["GATE VALVE TYPE 2", "CONCENTRIC REDUCER"] {
        define_block(&mut doc, name, box_lines(6., 4.));
    }
    for x in [96., 104.] {
        add_ins(&mut doc, "GATE VALVE TYPE 2", x, 100., "11");
    }
    add_ins(&mut doc, "CONCENTRIC REDUCER", 100., 112., "11");
    add_txt(&mut doc, "GV12345A", 100., 104., "11");
    let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    assert!(r.symbols.iter().all(|v| v.tag.is_none()));
}

#[test]
#[ignore = "Requires a frozen directory of development drawings and a fresh private evidence file"]
fn valve_285_read_only_save_guard() {
    use crate::io::pid_convert::{promote, ConvertOptions};
    use std::path::PathBuf;
    let root = PathBuf::from(std::env::var_os("OCS_TAG_INPUTS").expect("drawing folder"));
    let dest = PathBuf::from(std::env::var_os("OCS_TAG_OUTPUT").expect("new report"));
    let mut files: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("dwg") || e.eq_ignore_ascii_case("dxf"))
        })
        .collect();
    files.sort();
    assert!(!files.is_empty());
    let mut results = Vec::new();
    for path in files {
        let before = crate::io::recovery::sha256_file(&path).unwrap();
        let mut doc = crate::io::load_file(&path).unwrap();
        assert!(!promote::is_reviewed(&doc));
        let opts = ConvertOptions::default();
        promote::promote_sheet_to_author(&mut doc, &opts).unwrap();
        let first = promote::sync_author_after_edit(&mut doc).duplicated_tags;
        let rejected = crate::pid::propagate::gate_save(&doc).is_err();
        assert_eq!(rejected, first != 0);
        let again = promote::promote_sheet_to_author(&mut doc, &opts).unwrap();
        let second = promote::sync_author_after_edit(&mut doc).duplicated_tags;
        assert_eq!((second, again.newly_promoted), (first, 0));
        assert_eq!(before, crate::io::recovery::sha256_file(&path).unwrap());
        results.push(serde_json::json!({"file":path.file_name().unwrap().to_str().unwrap(),"rejected":rejected,"duplicates":first}));
    }
    serde_json::to_writer(std::fs::File::create_new(dest).unwrap(), &results).unwrap();
}

#[test]
fn valve_285_coincident_annotations_do_not_certify_a_two_line_branch() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    use document::entities::Circle;
    let mut d = Document::new();
    let pt = |x, y| Vector3::new(x, y, 0.);
    let line = |x, y, u, v| EntityType::Line(Line::from_points(pt(x, y), pt(u, v)));
    for y in [48., 52.] {
        for sign in [-1., 1.] {
            d.add_entity(line(53., y + sign, 54., y + sign)).unwrap();
            if y == 48. {
                d.add_entity(line(53., y + sign, 54., y - sign)).unwrap();
            } else {
                for dx in [-1., 1.] {
                    d.add_entity(line(
                        53.5 + dx * 0.5,
                        y + sign,
                        53.5 + dx * 0.18,
                        y + sign * 0.36,
                    ))
                    .unwrap();
                }
            }
        }
    }
    let mut c = Circle::new();
    c.center = pt(53.5, 52.);
    c.radius = 0.4025;
    d.add_entity(EntityType::Circle(c)).unwrap();
    d.add_entity(line(48., 54., 49., 52.)).unwrap();
    d.add_entity(line(48.5, 51.75, 49.5, 52.25)).unwrap();
    add_txt(&mut d, "BV12345C", 50., 50., "0");
    add_txt(&mut d, "BV12345C", 50., 50., "0");
    add_txt(&mut d, "GLV12345C", 50., 48., "0");
    let r = recognise_sppid_sheet(&d, default_legend_class_map(), Default::default());
    let rows = valve_review(&d, &r);
    let labels: Vec<_> = rows.iter().filter(|e| e.raw == ["BV12345C"]).collect();
    assert_eq!(labels.len(), 2, "{rows:?}");
    assert_ne!(labels[0].text, labels[1].text);
    assert!(labels
        .iter()
        .all(|e| e.state == ValveState::Disputed && e.overlapping_text.len() == 1));
    assert_eq!(labels[0].overlapping_text, labels[1].text);
    assert_eq!(labels[1].overlapping_text, labels[0].text);
    assert!(
        labels
            .iter()
            .any(|e| e.state == ValveState::Disputed && !e.alternatives.is_empty()),
        "{rows:?}"
    );
    assert!(!labels
        .iter()
        .any(|e| e.state == ValveState::Paired && e.body.len() < 3));
    assert!(
        rows.iter()
            .any(|e| e.body.len() == 7 && e.raw == ["BV12345C"]),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|e| e.body.len() == 4 && e.raw == ["GLV12345C"]),
        "{rows:?}"
    );
}

#[test]
fn valve_285_invalid_compound_stays_locatable_and_never_binds() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    for note in ["BV12345A/B", "BV12345EL", "GV12345A~C"] {
        let mut d = Document::new();
        define_block(&mut d, "BALL VALVE TYPE 2", box_lines(6., 4.));
        add_ins(&mut d, "BALL VALVE TYPE 2", 100., 100., "11");
        add_txt(&mut d, note, 100., 104., "11");
        let r = recognise_sppid_sheet(&d, default_legend_class_map(), Default::default());
        assert!(r.symbols[0].tag.is_none());
        let review = valve_review(&d, &r);
        assert!(
            review
                .iter()
                .any(|v| v.raw == [note] && v.state == ValveState::Disputed && v.text.len() == 1),
            "{note}: {review:?}"
        );
    }
}

#[test]
fn valve_285_exploded_two_competitors_stay_in_review() {
    let mut d = Document::new();
    for x in [46., 54.] {
        for (a, b, c, e) in [
            (-2., 1., -2., -1.),
            (2., 1., 2., -1.),
            (-2., 1., 2., -1.),
            (-2., -1., 2., 1.),
            (0., -0.7, 0., 0.7),
        ] {
            d.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(x + a, 50. + b, 0.),
                Vector3::new(x + c, 50. + e, 0.),
            )))
            .unwrap();
        }
    }
    add_txt(&mut d, "GV12345B", 49., 54., "0");
    let r = recognise_sppid_sheet(&d, default_legend_class_map(), Default::default());
    assert_eq!(r.symbols.iter().filter(|v| v.layer == "gate").count(), 2);
    assert!(
        r.symbols.iter().all(|v| v.tag.is_none()),
        "an offset by itself cannot adjudicate two free gates"
    );
}

#[test]
fn valve_285_gate_does_not_own_a_leader_contacting_its_corner() {
    let mut doc = Document::new();
    let line = |x, y, u, v| {
        EntityType::Line(Line::from_points(
            Vector3::new(x, y, 0.),
            Vector3::new(u, v, 0.),
        ))
    };
    for (x, y, u, v) in [
        (48., 49., 48., 51.),
        (52., 49., 52., 51.),
        (48., 49., 52., 51.),
        (48., 51., 52., 49.),
        (50., 49.3, 50., 50.7),
    ] {
        doc.add_entity(line(x, y, u, v)).unwrap();
    }
    let leader = doc.add_entity(line(52., 51., 53.6, 52.)).unwrap();
    add_txt(&mut doc, "GV12345A", 50., 54., "0");
    let rec = crate::io::pid_legend::recognise_with_units(
        &doc,
        &crate::io::pid_legend::Rules::builtin(),
        1.,
    );
    let gate = rec.symbols.iter().find(|s| s.class == "gate").unwrap();
    assert_eq!(gate.tag.as_deref(), Some("GV12345A"));
    assert!(!gate.handles.contains(&leader));
    assert_eq!(gate.handles.len(), 5);
    assert_eq!(gate.at, (50., 50.));
}

#[test]
fn valve_285_project_view_candidates_check_the_selected_variant() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    let mut d = Document::new();
    define_block(&mut d, "GATE VALVE TYPE 2", box_lines(6., 4.));
    add_ins(&mut d, "GATE VALVE TYPE 2", 100., 100., "11");
    add_txt(&mut d, "GV12345A", 100., 104., "11");
    let mut rec = recognise_sppid_sheet(&d, default_legend_class_map(), Default::default());
    let rows = valve_review(&d, &rec);
    assert_eq!(rows[0].views.len(), 2);
    assert_eq!(
        rows[0].views.iter().filter(|v| v.variant_supported).count(),
        1
    );
    rec.symbols[0].variant_id = Some("PIDPipingComponent#01".into());
    let rows = valve_review(&d, &rec);
    assert_eq!(rows[0].state, ValveState::Conflict);
    assert!(rows[0].views.iter().all(|v| !v.variant_supported));
}

#[test]
fn valve_285_approved_similar_prefix_is_local_to_the_explicit_rule() {
    use crate::io::pid_legend::{recognise_with_units, Rules};
    let mut doc = Document::new();
    for (x, y, u, v) in [
        (48., 49., 48., 51.),
        (52., 49., 52., 51.),
        (48., 49., 52., 51.),
        (48., 51., 52., 49.),
        (50., 49.3, 50., 50.7),
    ] {
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(x, y, 0.),
            Vector3::new(u, v, 0.),
        )))
        .unwrap();
    }
    add_txt(&mut doc, "XF1234A", 50., 54., "0");
    let mut local = Rules::builtin();
    let get = |rules: &Rules| {
        recognise_with_units(&doc, rules, 1.)
            .symbols
            .into_iter()
            .find(|s| s.class == "gate")
            .unwrap()
            .tag
    };
    assert_eq!(get(&local), None);
    // Synthetic alternate project only. No extra prefix is added to the shipped rules.
    local
        .tag_classes
        .iter_mut()
        .find(|t| t.class == "gate")
        .unwrap()
        .shape = "XF9999?".into();
    assert_eq!(get(&local).as_deref(), Some("XF1234A"));
    assert_eq!(get(&Rules::builtin()), None);
}

#[test]
fn valve_285_provisional_and_disputed_sources_cannot_be_confirmed_by_group() {
    use crate::io::pid_convert::mapping::*;
    use document::entities::Circle;
    let mut doc = Document::new();
    let p = |x, y| Vector3::new(x, y, 0.);
    let mut c = Circle::new();
    c.center = p(100., 100.);
    c.radius = 0.805;
    doc.add_entity(EntityType::Circle(c)).unwrap();
    for y in [-1., 1.] {
        doc.add_entity(EntityType::Line(Line::from_points(
            p(99., 100. + 2. * y),
            p(101., 100. + 2. * y),
        )))
        .unwrap();
        for x in [-1., 1.] {
            doc.add_entity(EntityType::Line(Line::from_points(
                p(100. + x, 100. + 2. * y),
                p(100. + x * 0.36, 100. + y * 0.72),
            )))
            .unwrap();
        }
    }
    add_txt(&mut doc, "BV12345A", 95., 101., "0");
    add_txt(&mut doc, "BV12345A", 95., 101., "0");
    let rows = scan(&doc, std::path::Path::new("local.dxf"), "one");
    let s = rows
        .iter()
        .find(|s| s.family == "ball-valve" && s.members.len() == 7)
        .expect("complete geometry");
    let lib = crate::pid::symbols::SymbolLibrary::builtin();
    let list = targets(&lib);
    assert_eq!(status(s, None, &lib, &list), "待复核");
    let target = list
        .iter()
        .find(|v| v.kind == "VALVE_BALL")
        .or_else(|| list.iter().find(|v| v.kind == "VALVE_GATE"))
        .unwrap();
    let d = Decision {
        group: s.group(),
        choice: Choice::Bound(target.clone()),
        exception: false,
        reason: "check".to_owned(),
    };
    assert!(validate(s, &d, &lib, &list).unwrap_err().contains("同位"));
    assert_ne!(status(s, Some(&d), &lib, &list), "已确认");
}

#[test]
fn valve_285_bulk_review_skips_held_peers_and_rechecks_on_apply() {
    use crate::io::pid_convert::mapping::*;
    let lib = crate::pid::symbols::SymbolLibrary::builtin();
    let targets = targets(&lib);
    let gate = targets.iter().find(|t| t.kind == "VALVE_GATE").unwrap();
    let a = Source {
        family: "gate".into(),
        tag: "GV12345A".into(),
        handle: 1,
        labels: vec![3],
        ..Default::default()
    };
    let b = Source {
        handle: 2,
        labels: vec![4],
        valve_hold: Some("同位重号".into()),
        ..a.clone()
    };
    let mut rows = vec![a, b];
    let mut book = Book::default();
    let action = Some(Choice::Bound(gate.clone()));
    assert!(book
        .preview(&rows, 1, Scope::One, action.clone(), String::new())
        .is_err());
    let plan = book
        .preview(&rows, 0, Scope::Sheet, action.clone(), String::new())
        .unwrap();
    assert_eq!(plan.affected, vec![0]);
    assert_eq!(plan.protected, 1);
    rows[0].valve_hold = Some("同位重号".into());
    assert!(book.apply(&rows, &plan).is_err());
    assert!(book.items.is_empty());
    assert!(book
        .preview(
            &rows,
            0,
            Scope::One,
            Some(Choice::ReviewAgain),
            String::new()
        )
        .is_ok());
}

#[test]
fn valve_285_style_evidence_requires_opposed_faces_not_two_strokes() {
    use crate::io::pid_convert::mapping::valve_review;
    for (sides, paired) in [
        (&[-1., 1.][..], true),
        (&[-1., -1.][..], false),
        (&[1.][..], false),
        (&[][..], false),
    ] {
        let mut doc = Document::new();
        for (a, b, u, v) in [
            (-2., -1., -2., 1.),
            (2., -1., 2., 1.),
            (-2., 1., 2., -1.),
            (-2., -1., 2., 1.),
        ] {
            doc.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(50. + a, 50. + b, 0.),
                Vector3::new(50. + u, 50. + v, 0.),
            )))
            .unwrap();
        }
        for &side in sides {
            let x = 50. + side * 2.5;
            doc.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(x, 49., 0.),
                Vector3::new(x, 51., 0.),
            )))
            .unwrap();
        }
        add_txt(&mut doc, "GLV12345B", 50., 54., "0");
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let z = rec
            .symbols
            .iter()
            .find(|r| r.tag.as_deref() == Some("GLV12345B"))
            .unwrap();
        let rows = valve_review(&doc, &rec);
        let row = rows.iter().find(|v| v.text == z.tag_handles).unwrap();
        assert_eq!(row.adjacent_faces.len(), sides.len());
        assert_eq!(row.opposed_faces, paired);
        assert_eq!(row.reason.contains("两侧"), paired);
        assert!(row
            .symbol
            .as_deref()
            .is_some_and(|v| v.ends_with("Globe Valve Type 1.sym")));
    }
}
#[test]
fn valve_285_cannot_apply_a_preview_to_a_new_revision_with_same_local_ids() {
    use crate::io::pid_convert::mapping::*;
    let mut book = Book::default();
    let mut rows = vec![Source {
        hash: "old".into(),
        handle: 17,
        tag: "GV12345".into(),
        family: "gate".into(),
        ..Default::default()
    }];
    let plan = book
        .preview(
            &rows,
            0,
            Scope::One,
            Some(Choice::Ignore("reviewed".into())),
            "checked".into(),
        )
        .unwrap();
    rows[0].hash = "new".into();
    assert!(book.apply(&rows, &plan).is_err());
    assert!(book.items.is_empty());
}

#[test]
fn valve_285_two_aligned_labels_keep_their_independent_suffixes() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    let mut d = Document::new();
    define_block(&mut d, "GATE VALVE TYPE 2", box_lines(6., 4.));
    for (x, tag) in [(100., "GV12345A"), (112., "GV12345B")] {
        add_ins(&mut d, "GATE VALVE TYPE 2", x, 100., "11");
        add_txt(&mut d, tag, x, 104., "11");
    }
    let r = recognise_sppid_sheet(&d, default_legend_class_map(), Default::default());
    let rows = valve_review(&d, &r);
    assert_eq!(
        rows.iter()
            .filter(|e| e.state == ValveState::Paired)
            .count(),
        2
    );
    assert_eq!(r.symbols[0].tag.as_deref(), Some("GV12345A"));
    assert_eq!(r.symbols[1].tag.as_deref(), Some("GV12345B"));
}

fn valve_285_cross_with_faces(mode: &str, turn: bool) -> Document {
    let mut d = Document::new();
    let pt = |x: f64, y: f64| {
        let (x, y) = if turn { (y, -x) } else { (x, y) };
        Vector3::new(50. + x, 50. + y, 0.)
    };
    let mut draw = |p, q, layer: &str, hidden| {
        let mut l = Line::from_points(p, q);
        l.common.layer = layer.to_owned();
        l.common.invisible = hidden;
        d.add_entity(EntityType::Line(l)).unwrap();
    };
    for side in [-1., 1.] {
        draw(pt(-2.8, side * 1.4), pt(2.8, -side * 1.4), "0", false);
    }
    for side in [-1., 1.] {
        let x = side * 2.8;
        let a = pt(x, -1.4);
        let b = pt(x, 1.4);
        if side < 0. || mode != "open" {
            let layer = if side > 0. && mode == "other" {
                "11"
            } else {
                "0"
            };
            draw(b, a, layer, side > 0. && mode == "hidden");
        }
        if side > 0. && mode == "double" {
            draw(a, b, "0", false);
        }
        draw(pt(side * 3.45, 1.4), pt(side * 3.45, -1.4), "0", false);
        draw(pt(side * 3.45, 0.), pt(side * 21., 0.), "0", false);
    }
    add_txt(&mut d, "GLV12345A", 45., 54., "0");
    d
}

#[test]
fn valve_285_globe_owns_only_the_two_faces_closing_its_diagonals() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    for turn in [false, true] {
        let doc = valve_285_cross_with_faces("closed", turn);
        let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let rows = valve_review(&doc, &r);
        let v = rows.iter().find(|v| v.raw == ["GLV12345A"]).unwrap();
        assert_eq!(v.body.len(), 4, "{v:?}");
        assert_eq!(v.state, ValveState::Paired);
        assert!(v.opposed_faces && v.adjacent_faces.len() == 2);
        assert!(v.adjacent_faces.iter().all(|h| !v.body.contains(h)));
        let core: std::collections::BTreeSet<_> = doc
            .model_space_entities()
            .filter_map(|e| {
                let EntityType::Line(l) = e else { return None };
                let along = |p: Vector3| if turn { p.y } else { p.x };
                ((along(l.start) - 50.).abs() <= 2.81 && (along(l.end) - 50.).abs() <= 2.81)
                    .then_some(l.common.handle.value())
            })
            .collect();
        assert_eq!(
            core,
            v.body
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        );
    }
}

#[test]
fn valve_285_unproven_faces_hold_the_original_source_and_label() {
    use crate::io::pid_convert::mapping::{
        inventory, valve_review, Book, Choice, Scope, Target, ValveState,
    };
    for mode in ["open", "double", "other", "hidden"] {
        let doc = valve_285_cross_with_faces(mode, false);
        let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let rows = valve_review(&doc, &r);
        let v = rows.iter().find(|v| v.raw == ["GLV12345A"]).unwrap();
        assert_eq!(v.state, ValveState::Disputed, "{mode} {v:?}");
        assert_eq!(v.text.len(), 1);
        assert_eq!(v.body.len(), 2);
        let ss = inventory(&doc, std::path::Path::new("a.dwg"), "v1", &r);
        let i = ss.iter().position(|s| s.handle == v.body[0]).unwrap();
        assert_eq!(ss[i].labels, v.text);
        assert!(ss[i].valve_hold.is_some());
        assert!(Book::default()
            .preview(
                &ss,
                i,
                Scope::One,
                Some(Choice::Bound(Target::default())),
                String::new()
            )
            .is_err());
    }
}

fn valve_285_separated_wings(mode: &str) -> Document {
    use document::entities::Circle;
    let mut doc = Document::new();
    let p = |x, y| Vector3::new(80. + x, 80. + y, 0.);
    let mut c = Circle::new();
    c.center = p(0., 0.);
    c.radius = 1.12;
    doc.add_entity(EntityType::Circle(c)).unwrap();
    for side in [-1., 1.] {
        for y in [-1., 1.] {
            if mode == "bare" || (mode == "partial" && side > 0.) {
                continue;
            }
            let mut l = Line::from_points(p(2.9 * side, y * 1.45), p(0.90 * side, 0.45 * y));
            l.common.invisible = mode == "hidden" && side > 0.;
            doc.add_entity(EntityType::Line(l)).unwrap();
        }
        if mode != "bare" {
            let face =
                || EntityType::Line(Line::from_points(p(2.9 * side, 1.45), p(2.9 * side, -1.45)));
            doc.add_entity(face()).unwrap();
            if mode == "double" && side > 0. {
                doc.add_entity(face()).unwrap();
            }
        }
    }
    add_txt(&mut doc, "BV12345B", 77., 84., "0");
    doc
}

#[test]
fn valve_285_both_wings_and_four_spokes_belong_to_the_round_body() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    let doc = valve_285_separated_wings("complete");
    let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    let rows = valve_review(&doc, &r);
    let v = rows.iter().find(|v| v.raw == ["BV12345B"]).unwrap();
    assert_eq!(v.body.len(), 7, "{v:?}");
    assert_eq!(v.state, ValveState::Paired);
    assert_eq!(v.axis_deg, Some(0));
    let s = r
        .symbols
        .iter()
        .find(|s| s.tag.as_deref() == Some("BV12345B"))
        .unwrap();
    assert_eq!(s.bbox, (77.1, 78.55, 82.9, 81.45));
    assert_eq!(v.text, s.tag_handles);
}

#[test]
fn valve_285_bare_circle_or_one_wing_is_not_a_confirmable_ball() {
    use crate::io::pid_convert::mapping::{inventory, valve_review, ValveState};
    for mode in ["bare", "partial", "hidden", "double"] {
        let doc = valve_285_separated_wings(mode);
        let r = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let rows = valve_review(&doc, &r);
        let v = rows.iter().find(|v| v.raw == ["BV12345B"]).unwrap();
        assert_eq!(v.state, ValveState::Disputed, "{mode} {v:?}");
        assert_eq!(v.body.len(), 1);
        let inventory = inventory(&doc, std::path::Path::new("one.dwg"), "rev", &r);
        let source = inventory.iter().find(|s| s.handle == v.body[0]).unwrap();
        assert!(source.valve_hold.is_some());
        assert_eq!(source.labels, v.text);
    }
}

#[test]
fn valve_285_face_layer_follows_all_four_arms_even_if_the_centre_has_a_different_layer() {
    use document::entities::Circle;
    let mut doc = Document::new();
    let pt = |x, y| Vector3::new(90. + x, 90. + y, 0.);
    let mut c = Circle::new();
    c.center = pt(0., 0.);
    c.common.layer = "CUSTOM".into();
    c.radius = 1.1;
    doc.add_entity(EntityType::Circle(c)).unwrap();
    for x in [-1., 1.] {
        doc.add_entity(EntityType::Line(Line::from_points(
            pt(x * 2.8, -1.4),
            pt(x * 2.8, 1.4),
        )))
        .unwrap();
        for y in [-1., 1.] {
            doc.add_entity(EntityType::Line(Line::from_points(
                pt(x * 2.8, y * 1.4),
                pt(x * 0.98, y * 0.49),
            )))
            .unwrap();
        }
    }
    add_txt(&mut doc, "BV12345A", 87., 94., "0");
    let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    let v = rec
        .symbols
        .iter()
        .find(|s| s.tag.as_deref() == Some("BV12345A"))
        .unwrap();
    assert_eq!(v.member_handles.len(), 7);
}

#[test]
fn valve_285_unclaimed_second_inscription_blocks_a_globe_choice() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    let mut doc = valve_285_cross_with_faces("closed", false);
    add_txt(&mut doc, "GLV12345B", 57., 55., "0");
    let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    let rows = valve_review(&doc, &rec);
    let labels: Vec<_> = rows.iter().filter(|v| !v.raw.is_empty()).collect();
    assert_eq!(labels.len(), 2);
    assert!(
        labels.iter().all(|v| v.state != ValveState::Paired),
        "{rows:?}"
    );
    assert_ne!(labels[0].text, labels[1].text);
}

#[test]
fn valve_285_mixed_sheet_recovery_requires_four_visible_diagonals() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    use document::entities::Circle;
    for blocked in [false, true] {
        let mut doc = Document::new();
        // A recognised block and a loose symbol on the same sheet use
        // the recovery path for the latter.
        define_block(&mut doc, "GATE VALVE TYPE 2", box_lines(6., 4.));
        add_ins(&mut doc, "GATE VALVE TYPE 2", 300., 200., "11");
        add_txt(&mut doc, "GV12345A", 300., 205., "11");
        let p = |x, y| Vector3::new(80. + x, 80. + y, 0.);
        let mut c = Circle::new();
        c.center = p(0., 0.);
        c.radius = 1.12;
        doc.add_entity(EntityType::Circle(c)).unwrap();
        for sign in [-1., 1.] {
            doc.add_entity(EntityType::Line(Line::from_points(
                p(20. * sign, 0.),
                p(2.9 * sign, 0.),
            )))
            .unwrap();
            doc.add_entity(EntityType::Line(Line::from_points(
                p(2.9 * sign, -1.45),
                p(2.9 * sign, 1.45),
            )))
            .unwrap();
            for y in [-1., 1.] {
                let mut l = Line::from_points(p(2.9 * sign, 1.45 * y), p(sign, 0.5 * y));
                l.common.invisible = blocked && y > 0. && sign > 0.;
                doc.add_entity(EntityType::Line(l)).unwrap();
            }
        }
        add_txt(&mut doc, "BV12345A", 80., 85., "0");
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let rows = valve_review(&doc, &rec);
        let v = rows.iter().find(|v| v.raw == ["BV12345A"]).unwrap();
        if blocked {
            assert_eq!(v.state, ValveState::Disputed, "{v:?}");
        } else {
            assert_eq!(v.body.len(), 7, "{v:?}");
            assert_eq!(v.state, ValveState::Paired);
        }
    }
}

#[test]
fn valve_285_completing_a_ring_does_not_import_a_separate_size_callout() {
    use crate::io::pid_convert::mapping::valve_review;
    let mut doc = valve_285_separated_wings("complete");
    add_txt(&mut doc, "1\"", 78.4, 76.3, "0");
    let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    let v = rec
        .symbols
        .iter()
        .find(|s| s.tag.as_deref() == Some("BV12345B"))
        .unwrap();
    assert_eq!(v.member_handles.len(), 7);
    assert!(v.nominal_diameter.is_none(), "{:?}", v.nominal_diameter);
    assert_eq!(valve_review(&doc, &rec)[0].raw, ["BV12345B"]);
}

#[test]
fn valve_285_four_free_spokes_without_end_faces_are_not_a_complete_ball() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    use document::entities::Circle;
    let mut d = Document::new();
    let p = |x, y| Vector3::new(50. + x, 50. + y, 0.);
    let mut c = Circle::new();
    c.center = p(0., 0.);
    c.radius = 1.12;
    d.add_entity(EntityType::Circle(c)).unwrap();
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            d.add_entity(EntityType::Line(Line::from_points(
                p(2.8 * x, 1.4 * y),
                p(x, 0.5 * y),
            )))
            .unwrap();
        }
    }
    add_txt(&mut d, "BV12345A", 47., 54., "0");
    let rec = recognise_sppid_sheet(&d, default_legend_class_map(), Default::default());
    let rows = valve_review(&d, &rec);
    let v = rows.iter().find(|v| v.raw == ["BV12345A"]).unwrap();
    assert_eq!(v.state, ValveState::Disputed, "{v:?}");
}

fn valve_285_poly_ball(curved: bool) -> Document {
    use document::entities::{Circle, LwPolyline, LwVertex};
    let mut doc = Document::new();
    let mut c = Circle::new();
    c.center = Vector3::new(80., 80., 0.);
    c.radius = 1.12;
    doc.add_entity(EntityType::Circle(c)).unwrap();
    let mut stroke = |x, y, u, v, arc| {
        let mut l = LwPolyline::new();
        let mut p = LwVertex::from_coords(80. + x, 80. + y);
        if arc {
            p.bulge = 0.45;
        }
        l.vertices.push(p);
        l.vertices.push(LwVertex::from_coords(80. + u, 80. + v));
        doc.add_entity(EntityType::LwPolyline(l)).unwrap();
    };
    for side in [-1., 1.] {
        for y in [-1., 1.] {
            stroke(side * 2.8, y * 1.4, side, y * 0.5, false);
        }
        stroke(side * 2.8, 1.4, side * 2.8, -1.4, curved && side > 0.);
        stroke(side * 3.45, 1.4, side * 3.45, -1.4, false);
    }
    add_txt(&mut doc, "BV12345C", 77., 84., "0");
    doc
}

#[test]
fn valve_285_two_vertex_polylines_close_the_body_only_when_straight() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    for curved in [false, true] {
        let doc = valve_285_poly_ball(curved);
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let rows = valve_review(&doc, &rec);
        let v = rows.iter().find(|v| v.raw == ["BV12345C"]).unwrap();
        if curved {
            assert_eq!(v.state, ValveState::Disputed, "{v:?}");
            assert_eq!(v.body.len(), 5);
        } else {
            assert_eq!(v.body.len(), 7, "{v:?}");
            assert_eq!(v.state, ValveState::Paired);
        }
    }
}

#[test]
fn valve_285_outer_polylines_are_view_evidence_only() {
    use crate::io::pid_convert::mapping::valve_review;
    let doc = valve_285_poly_ball(false);
    let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    let rows = valve_review(&doc, &rec);
    let v = rows.iter().find(|v| v.raw == ["BV12345C"]).unwrap();
    assert!(v.opposed_faces, "{v:?}");
    assert_eq!(v.adjacent_faces.len(), 2);
    assert!(v.adjacent_faces.iter().all(|h| !v.body.contains(h)));
}

fn valve_285_cross_document(length: f64, width: f64, marked: bool) -> Document {
    let mut doc = Document::new();
    let point = |u: f64, v: f64| Vector3::new(50. + u * width / 2., 50. + v * length / 2., 0.);
    for side in [-1., 1.] {
        for end in [side, -side] {
            doc.add_entity(EntityType::Line(Line::from_points(
                point(-1., side),
                point(1., end),
            )))
            .unwrap();
        }
    }
    if marked {
        doc.add_entity(EntityType::Line(Line::from_points(
            point(-0.7, 0.),
            point(0.7, 0.),
        )))
        .unwrap();
    }
    doc
}

#[test]
fn valve_285_unclaimed_shared_cross_keeps_body_without_suggesting_a_gate() {
    use crate::io::pid_convert::mapping::{
        inventory, valve_review, Book, Choice, Scope, Target, ValveState,
    };
    for (length, width, recovered) in [(3.5, 1.75, false), (3.1, 1.875, false), (5.6, 2.8, true)] {
        let doc = valve_285_cross_document(length, width, false);
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        assert_eq!(rec.symbols.len(), 1, "{length}");
        let body = &rec.symbols[0];
        assert_eq!(body.member_handles.len(), 4);
        assert_eq!(body.source_block.contains("second pass"), recovered);
        assert!(body.tag.is_none() && body.tag_handles.is_empty());
        assert_eq!(body.layer, "unresolved-valve", "{length}");
        let review = valve_review(&doc, &rec);
        assert_eq!(review.len(), 1);
        let row = &review[0];
        assert_eq!(row.body, body.member_handles);
        assert_eq!(row.state, ValveState::Missing);
        assert!(row.reason.contains("阀型") && row.reason.contains("位号"));
        assert!(row.symbol.is_none() && row.variant.is_none() && row.views.is_empty());
        let sources = inventory(&doc, std::path::Path::new("cross.dxf"), "one", &rec);
        assert_eq!(sources.len(), 1);
        let s = &sources[0];
        assert_eq!(s.family, body.layer);
        assert!(!s.known && s.variant.is_empty() && s.symbol.is_empty());
        assert_eq!(s.valve_hold.as_deref(), Some(row.reason));
        assert!(s.labels.is_empty() && s.ink.len() == 4);
        for scope in [Scope::One, Scope::Batch] {
            assert!(Book::default()
                .preview(
                    &sources,
                    0,
                    scope,
                    Some(Choice::Bound(Target::default())),
                    String::new()
                )
                .is_err());
        }
    }
}

#[test]
fn valve_285_cross_fallback_does_not_replace_specific_evidence() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    for (length, width, marked, tag, expected) in [
        (3.5, 1.75, false, Some("GV12345A"), "gate"),
        (3.5, 1.75, false, Some("GLV12345B"), "globe-valve"),
        (3.5, 1.75, true, None, "gate"),
        (2.4, 1.2, false, None, "globe-valve"),
    ] {
        let mut doc = valve_285_cross_document(length, width, marked);
        if let Some(text) = tag {
            add_txt(&mut doc, text, 54., 50., "0");
        }
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        assert_eq!(rec.symbols.len(), 1);
        let body = &rec.symbols[0];
        assert_eq!(body.layer, expected, "{length} {tag:?}");
        assert_eq!(body.tag.as_deref(), tag);
        assert_eq!(body.tag_handles.len(), usize::from(tag.is_some()));
        let rows = valve_review(&doc, &rec);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].state,
            if tag.is_some() {
                ValveState::Paired
            } else {
                ValveState::Missing
            }
        );
        assert!(rows[0].variant.is_some() && rows[0].symbol.is_some());
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn valve_285_shared_cross_does_not_certify_a_model_or_bypass_the_missing_tag_check() {
    use crate::io::pid_convert::export::tests::build_synthetic_seed_pid_bytes;
    use crate::io::pid_convert::{convert_document_to_dual, promote, ConvertOptions};
    let mut doc = valve_285_cross_document(3.5, 1.75, false);
    let opts = ConvertOptions::default();
    let original = doc.clone();
    let direct = convert_document_to_dual(&doc, "CROSS", &opts).unwrap();
    promote::promote_sheet_to_author(&mut doc, &opts).unwrap();
    let promoted = promote::save_author_document_to_dual(&doc, "CROSS", &opts).unwrap();
    for result in [direct, promoted] {
        let [row] = result.report.valve_reviews.as_slice() else {
            panic!("a missing tag must still reach valve review");
        };
        assert!(row.tag.is_none() && row.kind.is_none() && row.candidate.is_none());
        assert!(row.native_type.is_none() && row.connection_type.is_none());
        assert!(row.blocks_handover());
        assert!(row.issues.iter().any(|s| s == "tag_missing"));
        assert!(row.issues.iter().any(|s| s == "type_unconfirmed"));
        assert!(row
            .reference
            .as_deref()
            .is_some_and(|p| p.ends_with("Gate Valve Type 2.sym")));
    }
    let opts = ConvertOptions {
        seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
        ..opts
    };
    for result in [
        convert_document_to_dual(&original, "CROSS", &opts),
        promote::save_author_document_to_dual(&doc, "CROSS", &opts),
    ] {
        let Err(error) = result else {
            panic!("unresolved valve must block delivery");
        };
        assert!(error.contains("缺少阀门位号"), "{error}");
    }
}

#[test]
fn valve_285_shared_cross_preserves_a_conflicting_unclaimed_inscription() {
    use crate::io::pid_convert::mapping::{valve_review, ValveState};
    let mut doc = valve_285_cross_document(3.5, 1.75, false);
    add_txt(&mut doc, "BV12345B", 54., 50., "0");
    let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    let review = valve_review(&doc, &rec);
    let body = review.iter().find(|v| !v.body.is_empty()).unwrap();
    let text = review.iter().find(|v| v.raw == ["BV12345B"]).unwrap();
    assert_eq!(body.state, ValveState::Conflict);
    assert_eq!(text.state, ValveState::Disputed);
    assert!(body.text.is_empty() && body.views.is_empty());
    assert_eq!(body.alternatives, text.text);
    assert_eq!(text.alternatives, [body.body[0]]);
}

#[test]
fn valve_285_unclaimed_cross_keeps_its_hold_on_a_mixed_sheet() {
    use crate::io::pid_convert::mapping::{scan, Book, Choice, Scope, Target};
    let mut doc = valve_285_cross_document(3.5, 1.75, false);
    define_block(&mut doc, "GATE VALVE TYPE 2", box_lines(6., 4.));
    add_ins(&mut doc, "GATE VALVE TYPE 2", 100., 100., "11");
    add_txt(&mut doc, "GV12345A", 100., 104., "11");
    // Explicit symbol layers enable loose recognition alongside INSERTs.
    let mut hint = Line::from_points(Vector3::new(80., 80., 0.), Vector3::new(120., 80., 0.));
    hint.common.layer = "DEVICE".into();
    doc.add_entity(EntityType::Line(hint)).unwrap();
    let rows = scan(&doc, std::path::Path::new("mixed.dxf"), "v1");
    assert!(rows
        .iter()
        .any(|s| s.tag == "GV12345A" && s.valve_hold.is_none()));
    let index = rows
        .iter()
        .position(|s| s.family == "unresolved-valve")
        .unwrap();
    let cross = &rows[index];
    assert_eq!(cross.members.len(), 4);
    assert!(cross.tag.is_empty() && cross.labels.is_empty());
    assert!(cross
        .valve_hold
        .as_deref()
        .is_some_and(|reason| reason.contains("阀型")));
    assert!(Book::default()
        .preview(
            &rows,
            index,
            Scope::One,
            Some(Choice::Bound(Target::default())),
            String::new()
        )
        .is_err());
}

#[test]
fn valve_285_cross_without_a_fused_symbol_stays_pending_in_inventory() {
    use crate::io::pid_convert::mapping::{inventory, Book, Choice, Scope, Target};
    let doc = valve_285_cross_document(3.5, 1.75, false);
    let mut rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
    // A partial recognition can leave only the legacy source in inventory.
    rec.symbols.clear();
    let rows = inventory(&doc, std::path::Path::new("loose.dxf"), "v1", &rec);
    let [cross] = rows.as_slice() else {
        panic!("expected the unclaimed legacy cross");
    };
    assert_eq!(cross.family, "unresolved-valve");
    assert_eq!(cross.members.len(), 4);
    assert!(!cross.known && cross.symbol.is_empty() && cross.variant.is_empty());
    assert!(cross
        .valve_hold
        .as_deref()
        .is_some_and(|s| s.contains("阀型")));
    assert!(Book::default()
        .preview(
            &rows,
            0,
            Scope::One,
            Some(Choice::Bound(Target::default())),
            String::new()
        )
        .is_err());
}
