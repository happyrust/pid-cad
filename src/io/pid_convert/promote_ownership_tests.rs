//! Cross-check the promoted graph using only synthetic CAD entities.
use super::*;
use document::entities::{Insert, Line, Text};
use document::types::Vector3;

const LINE_A: &str = "15-IA-02012-B9-";
const LINE_B: &str = "50-PG-02011-B9-";

fn stroke(doc: &mut Document, x0: f64, x1: f64, y: f64) -> Handle {
    let mut line = Line::from_points(Vector3::new(x0, y, 0.), Vector3::new(x1, y, 0.));
    line.common.layer = "11".into();
    doc.add_entity(EntityType::Line(line)).unwrap()
}

fn text(doc: &mut Document, value: &str, x: f64, y: f64) {
    let mut label = Text::with_value(value, Vector3::new(x, y, 0.)).with_height(2.5);
    label.common.layer = "11".into();
    doc.add_entity(EntityType::Text(label)).unwrap();
}

fn insert(doc: &mut Document, block: &str, x: f64, y: f64) -> Handle {
    let mut ins = Insert::new(block, Vector3::new(x, y, 0.));
    ins.common.layer = "11".into();
    doc.add_entity(EntityType::Insert(ins)).unwrap()
}

fn two_lines(reverse: bool) -> (Document, Handle, Handle) {
    let mut doc = Document::new();
    super::tests::define_block(&mut doc, "BALL VALVE TYPE 2", 6., 4.);
    super::tests::define_block(&mut doc, "_OFF-UNIT SQ", 10., 4.);
    let a = |doc: &mut Document| {
        stroke(doc, 20., 180., 20.);
        text(doc, LINE_A, 55., 23.);
    };
    if !reverse {
        a(&mut doc);
    }
    let valve = insert(&mut doc, "BALL VALVE TYPE 2", 100., 100.);
    let opc = insert(&mut doc, "_OFF-UNIT SQ", 170., 100.);
    text(&mut doc, "BV0201501A", 96., 106.);
    text(&mut doc, "DWG-0201-09", 165., 106.);
    text(&mut doc, "FROM UNIT", 166., 92.);
    text(&mut doc, LINE_B, 60., 103.);
    text(&mut doc, LINE_B, 120., 103.);
    if reverse {
        stroke(&mut doc, 165., 103., 100.);
        stroke(&mut doc, 97., 20., 100.);
        a(&mut doc);
    } else {
        stroke(&mut doc, 20., 97., 100.);
        stroke(&mut doc, 103., 165., 100.);
    }
    (doc, valve, opc)
}

fn check_graph(doc: &Document, valve: Handle, opc: Handle) {
    let table = TopologyTable::load(doc);
    let fitting = table
        .fittings
        .iter()
        .find(|f| f.handle == handle_text(valve))
        .unwrap();
    let run = table
        .pipe_runs
        .iter()
        .find(|r| r.tag == fitting.run_tag)
        .unwrap();
    assert_eq!(run.line_tag, LINE_B, "valve must follow its own pipe");
    let line = table.line_by_tag(LINE_B).unwrap();
    let connector = table.connector_by_handle(opc).unwrap();
    assert_eq!(connector.kind_of(), Some(ConnectorKind::PipeIn));
    assert_eq!(connector.line_tag, LINE_B);
    assert_eq!(connector.peer_drawing.as_deref(), Some("DWG-0201-09"));
    assert!(connector.peer.is_none());
    assert_eq!(PidAuthor::load(doc, valve).unwrap().owner, run.handle);
    assert_eq!(PidAuthor::load(doc, opc).unwrap().owner, line.handle);
    assert_eq!(run.segments.len(), 2);
    for (i, name) in VALVE_PORT_NAMES.iter().enumerate() {
        let handle = fitting.ports[*name].as_deref().unwrap();
        let seg = table
            .pipe_segments
            .iter()
            .find(|s| s.handle == handle)
            .unwrap();
        assert_eq!(seg.run_tag, run.tag);
        let key = format!("{}:{name}", fitting.handle);
        let end = [&seg.start, &seg.end]
            .into_iter()
            .find(|e| e.peer.as_deref() == Some(key.as_str()))
            .unwrap();
        assert!((end.point[0] - [97., 103.][i]).abs() < 1e-6);
        assert_eq!(
            PidAuthor::load(doc, parse_handle(handle).unwrap())
                .unwrap()
                .owner,
            run.handle
        );
    }
}

#[test]
fn second_line_survives_input_order_repromotion_and_cold_open() {
    for reverse in [false, true] {
        let (mut doc, valve, opc) = two_lines(reverse);
        for _ in 0..2 {
            promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
            check_graph(&doc, valve, opc);
        }
        for ext in ["dwg", "dxf"] {
            let file = std::env::temp_dir().join(format!(
                "pid-owner-{}-{reverse}-{}.{ext}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            crate::io::save_as_version(&doc, &file, document::DxfVersion::AC1032).unwrap();
            let reopened = crate::io::load_file(&file).unwrap();
            std::fs::remove_file(file).unwrap();
            check_graph(&reopened, valve, opc);
            let dual = save_author_document_to_dual(&reopened, "PAIR", &ConvertOptions::default())
                .unwrap();
            assert_eq!(dual.report.piping_synthesis.endpoint_connections, 3);
            assert_eq!(
                dual.report
                    .pipe_network_census
                    .dead_end_attribution
                    .open_free_end,
                3
            );
            assert_eq!(dual.report.offpage_connectors.len(), 1);
            assert_eq!(
                dual.report.offpage_connectors[0].line_label.as_deref(),
                Some(LINE_B)
            );
        }
    }
}

#[test]
fn distant_unlabelled_pipe_does_not_borrow_the_first_line() {
    let (mut doc, _, _) = two_lines(false);
    let h = stroke(&mut doc, 20., 90., 280.);
    let valve = insert(&mut doc, "BALL VALVE TYPE 2", 93., 280.);
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let table = TopologyTable::load(&doc);
    let segment = PidAuthor::load(&doc, h).unwrap();
    assert!(!parse_props_map(&segment.props).contains_key("_line_label"));
    assert!(table
        .fittings
        .iter()
        .filter(|f| f.handle == handle_text(valve))
        .all(|f| f.run_tag.is_empty()));
    assert!(PidAuthor::load(&doc, valve).unwrap().owner.is_empty());
}

#[test]
fn equal_distance_fittings_do_not_consume_the_same_endpoint() {
    let (mut doc, _, _) = two_lines(false);
    insert(&mut doc, "BALL VALVE TYPE 2", 100., 100.);
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let t = TopologyTable::load(&doc);
    assert!(t
        .fittings
        .iter()
        .all(|f| f.ports.values().all(Option::is_none)));
    let dual = save_author_document_to_dual(&doc, "TIE", &ConvertOptions::default()).unwrap();
    assert_eq!(dual.report.piping_synthesis.piping_ports, 0);
}

#[test]
fn moving_an_inline_valve_moves_only_its_two_bound_ends() {
    let (mut doc, valve, opc) = two_lines(false);
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let before = TopologyTable::load(&doc);
    let Some(EntityType::Insert(ins)) = doc.get_entity_mut(valve) else {
        panic!()
    };
    ins.insert_point.x += 10.;
    assert_eq!(sync_author_after_edit(&mut doc).updated_moved_endpoints, 2);
    assert_eq!(sync_author_after_edit(&mut doc).updated_moved_endpoints, 0);
    let after = TopologyTable::load(&doc);
    assert_eq!(before.fittings, after.fittings);
    assert_eq!(
        before.connector_by_handle(opc),
        after.connector_by_handle(opc)
    );
    for (a, b) in before.pipe_segments.iter().zip(&after.pipe_segments) {
        let Some(EntityType::Line(line)) = doc.get_entity(parse_handle(&b.handle).unwrap()) else {
            panic!()
        };
        for (old, now, pt) in [(&a.start, &b.start, line.start), (&a.end, &b.end, line.end)] {
            let changed = old
                .peer
                .as_ref()
                .is_some_and(|s| s.starts_with(&format!("{}:", handle_text(valve))));
            assert_eq!(now.point[0], old.point[0] + if changed { 10. } else { 0. });
            assert_eq!(now.point, [pt.x, pt.y]);
        }
    }
    let saved = save_author_document_to_dual(&doc, "MOVED", &ConvertOptions::default()).unwrap();
    assert_eq!(saved.report.piping_synthesis.endpoint_connections, 3);
}

#[test]
fn a_one_sided_or_stale_link_must_not_be_replaced_by_proximity() {
    let (mut doc, _, _) = two_lines(false);
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let mut table = TopologyTable::load(&doc);
    table.fittings[0]
        .ports
        .insert(VALVE_PORT_NAMES[0].into(), None);
    table.store(&mut doc);
    let saved = save_author_document_to_dual(&doc, "OPEN", &ConvertOptions::default()).unwrap();
    assert_eq!(saved.report.piping_synthesis.piping_ports, 1);
    assert_eq!(saved.report.piping_synthesis.endpoint_connections, 2);
}

#[test]
fn deleting_a_segment_clears_only_its_reverse_binding() {
    let (mut doc, valve, _) = two_lines(false);
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let before = TopologyTable::load(&doc);
    let left = before.fittings[0].ports[VALVE_PORT_NAMES[0]]
        .clone()
        .unwrap();
    doc.remove_entity(parse_handle(&left).unwrap()).unwrap();
    sync_author_after_edit(&mut doc);
    let after = TopologyTable::load(&doc);
    let fitting = after
        .fittings
        .iter()
        .find(|f| f.handle == handle_text(valve))
        .unwrap();
    assert!(fitting.ports[VALVE_PORT_NAMES[0]].is_none());
    assert!(fitting.ports[VALVE_PORT_NAMES[1]].is_some());
}

#[test]
fn owner_markers_survive_renumber_without_reappearing_as_symbols() {
    use crate::io::pid_convert::renumber::{plan_or_apply_sheet_renumber, RenumberOptions};
    let (mut doc, valve, opc) = two_lines(false);
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let count = doc.model_space_entities().count();
    let before = TopologyTable::load(&doc);
    assert_eq!(before.pipe_lines.len(), 2);
    assert_eq!(before.pipe_runs.len(), 2);
    assert_eq!(summarize_author_review(&doc).total_authored_symbols, 2);
    assert_eq!(filter_author_handles(&doc, "ALL").len(), 2);
    let report = plan_or_apply_sheet_renumber(
        "TEST",
        &mut doc,
        None,
        &RenumberOptions {
            from_pattern: "02011".into(),
            to_pattern: "09011".into(),
            dry_run: false,
            force: false,
        },
    );
    assert_eq!(report.pipelines_renamed, 1);
    let changed = TopologyTable::load(&doc);
    let connector = changed.connector_by_handle(opc).unwrap();
    assert_eq!(connector.line_tag, "50-PG-09011-B9-");
    let fit = changed
        .fittings
        .iter()
        .find(|f| f.handle == handle_text(valve))
        .unwrap();
    let run = changed
        .pipe_runs
        .iter()
        .find(|r| r.tag == fit.run_tag)
        .unwrap();
    assert_eq!(run.line_tag, connector.line_tag);
    assert_eq!(
        changed.line_by_tag(&run.line_tag).unwrap().runs,
        std::slice::from_ref(&run.tag)
    );
    assert_eq!(run.segments.len(), 2);
    assert_eq!(run.handle, PidAuthor::load(&doc, valve).unwrap().owner);
    let dual = save_author_document_to_dual(&doc, "TEST", &ConvertOptions::default()).unwrap();
    assert_eq!(dual.report.piping_synthesis.endpoint_connections, 3);
    assert_eq!(
        dual.report.offpage_connectors[0].line_label.as_deref(),
        Some("50-PG-09011-B9-")
    );
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    assert_eq!(doc.model_space_entities().count(), count);
}

#[test]
fn collinear_source_rejoins_only_reciprocal_outer_ports() {
    use crate::io::pid_publish::relations::EndBinding::{Connected, Open};
    let run = |start, end| PipeRunInput {
        start,
        end,
        line_label: Some(LINE_B.into()),
        graphic_oid: None,
    };
    let port = |symbol| Connected { symbol, port: 0 };
    for flip in [false, true] {
        let mut first = run((-5., 0.), (0., 0.));
        if flip {
            std::mem::swap(&mut first.start, &mut first.end);
        }
        for mode in 0..6 {
            let mut rows = vec![first.clone(), run((0., 0.), (13., 0.))];
            let mut ids = vec![vec![Some(42)]; 2];
            let mut links = vec![
                if flip {
                    [Open, port(0)]
                } else {
                    [port(0), Open]
                },
                [Open, port(1)],
            ];
            match mode {
                1 => ids[1] = vec![Some(99)],
                2 => rows[1].line_label = Some(LINE_A.into()),
                3 => rows[1].end.1 = 0.02,
                4 => links[1][0] = port(3),
                5 => {
                    rows.push(run((0., 0.), (0., 7.)));
                    ids.push(vec![Some(43)]);
                    links.push([Open, Open]);
                }
                _ => (),
            }
            ownership::rejoin_straight_runs(&mut rows, &mut ids, &mut links);
            assert_eq!(
                rows.len(),
                if mode == 0 {
                    1
                } else if mode == 5 {
                    3
                } else {
                    2
                }
            );
            assert_eq!(links.len(), rows.len());
            assert_eq!(ids.len(), rows.len());
            if mode == 0 {
                assert_eq!((rows[0].end.0 - rows[0].start.0).abs(), 18.);
                assert!(links[0].iter().all(|t| matches!(t, Connected { .. })));
            }
        }
    }
}

#[test]
fn control_valve_uses_its_real_offset_caps_without_inventing_side_ports() {
    let mut doc = Document::new();
    let pieces = [
        ((0., -1.17), (0., 1.33)),
        ((10., -1.25), (10., 1.25)),
        ((0., 1.33), (2.5, 0.)),
        ((0., -1.17), (2.5, 0.)),
        ((10., 1.25), (7.5, 0.)),
        ((10., -1.25), (7.5, 0.)),
    ]
    .map(|(a, b)| {
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.),
            Vector3::new(b.0, b.1, 0.),
        )))
        .unwrap()
    });
    let bounds = (0., -1.25, 10., 1.33);
    let caps = ownership::Faces::control_valve(&doc, pieces.into_iter(), bounds).unwrap();
    assert!(caps.meets(0, (0., 0.), (-12., 0.), 1.8));
    assert!(caps.meets(1, (10., 0.), (15., 0.), 1.8));
    assert!(!caps.meets(0, (0., 0.), (0., 2.), 1.8));
    assert!(ownership::Faces::from_members(&doc, pieces.into_iter(), bounds).is_none());
    assert!(ownership::Faces::control_valve(&doc, pieces.into_iter().take(4), bounds).is_none());
    assert!(
        ownership::Faces::control_valve(&doc, pieces.into_iter().chain([pieces[1]]), bounds)
            .is_none()
    );
}

#[test]
fn missing_number_does_not_erase_a_unique_physical_link() {
    let (mut doc, valve, _) = two_lines(false);
    let labels: Vec<_> = doc
        .model_space_entities()
        .filter_map(|e| match e {
            EntityType::Text(t) if t.value == LINE_B => Some(t.common.handle),
            _ => None,
        })
        .collect();
    for h in labels {
        if let Some(EntityType::Text(t)) = doc.get_entity_mut(h) {
            t.value = "unlabelled".into();
        }
    }
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let topo = TopologyTable::load(&doc);
    let fit = topo
        .fittings
        .iter()
        .find(|item| item.handle == handle_text(valve))
        .unwrap();
    assert!(fit.run_tag.is_empty());
    assert_eq!(fit.ports.values().flatten().count(), 2);
    let dual = save_author_document_to_dual(&doc, "OPEN", &ConvertOptions::default()).unwrap();
    assert_eq!(dual.report.piping_synthesis.piping_ports, 2);
}

#[test]
fn two_lines_cannot_claim_opposite_ports_of_an_ordinary_valve() {
    let (mut doc, valve, _) = two_lines(false);
    let label = doc
        .model_space_entities()
        .find_map(|e| match e {
            EntityType::Text(t) if t.value == LINE_B && t.insertion_point.x > 100. => {
                Some(t.common.handle)
            }
            _ => None,
        })
        .unwrap();
    if let Some(EntityType::Text(t)) = doc.get_entity_mut(label) {
        t.value = LINE_A.into();
    }
    promote_sheet_to_author(&mut doc, &ConvertOptions::default()).unwrap();
    let topo = TopologyTable::load(&doc);
    let fit = topo
        .fittings
        .iter()
        .find(|f| f.handle == handle_text(valve))
        .unwrap();
    assert!(fit.run_tag.is_empty());
    assert!(fit.ports.values().all(Option::is_none));
    assert!(PidAuthor::load(&doc, valve).unwrap().owner.is_empty());
    let dual = save_author_document_to_dual(&doc, "SPLIT", &ConvertOptions::default()).unwrap();
    assert_eq!(dual.report.piping_synthesis.piping_ports, 0);
}

#[test]
fn only_two_opposed_faces_and_axial_strokes_qualify_for_exploded_valves() {
    let mut doc = Document::new();
    let members = [
        ((0., -1.), (0., 1.)),
        ((4., -1.), (4., 1.)),
        ((0., 1.), (4., -1.)),
        ((0., -1.), (4., 1.)),
    ]
    .map(|(a, b)| {
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.),
            Vector3::new(b.0, b.1, 0.),
        )))
        .unwrap()
    });
    let bounds = (0., -1., 4., 1.);
    let f = ownership::Faces::from_members(&doc, members.into_iter(), bounds).unwrap();
    assert!(f.meets(0, (-0.5, 0.), (-4., 0.), 1.8));
    assert!(f.meets(1, (4., 0.), (10., 0.), 1.8));
    assert!(!f.meets(1, (4., 0.), (4., 10.), 1.8));
    assert!(!f.meets(1, (4., 0.), (0., 0.), 1.8));
    assert!(!f.meets(1, (4., 0.6), (14., 0.6), 1.8));
    assert!(ownership::Faces::from_members(&doc, members.into_iter().skip(1), bounds).is_none());
    assert!(ownership::Faces::from_members(&doc, members.into_iter().take(2), bounds).is_none());
}

#[test]
#[ignore = "requires a local, approved pair of original drawings; writes only to a new test directory"]
fn verify_original_pair_after_promotion() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("OCS_PID_OWNER_INPUTS").expect("input directory"),
    );
    let dest = std::env::temp_dir().join(format!("check-owner-{}", std::process::id()));
    std::fs::create_dir(&dest).unwrap();
    let opts = ConvertOptions::default();
    let mut first_route = None;
    for ext in ["dwg", "dxf"] {
        let mut doc = crate::io::load_file(&dir.join(format!("SOURCE.{ext}"))).unwrap();
        let first = promote_sheet_to_author(&mut doc, &opts).unwrap();
        let initial = TopologyTable::load(&doc);
        assert!(first.pipe_segments_promoted > 0);
        let again = promote_sheet_to_author(&mut doc, &opts).unwrap();
        assert_eq!(again.newly_promoted, 0);
        assert_eq!(initial, TopologyTable::load(&doc));
        let out = dest.join(format!("saved.{ext}"));
        crate::io::save_as_version(&doc, &out, document::DxfVersion::AC1032).unwrap();
        let reopened = crate::io::load_file(&out).unwrap();
        let graph = TopologyTable::load(&reopened);
        assert_eq!(graph, initial);
        let mut linked = 0;
        for f in &graph.fittings {
            for (name, h) in &f.ports {
                let Some(h) = h else { continue };
                let key = format!("{}:{name}", f.handle);
                assert!(graph.pipe_segments.iter().any(|s| {
                    s.handle == *h
                        && s.run_tag == f.run_tag
                        && [&s.start, &s.end]
                            .iter()
                            .any(|e| e.peer.as_deref() == Some(key.as_str()))
                }));
                linked += 1;
            }
        }
        let published = save_author_document_to_dual(&reopened, "OWNER-QA", &opts).unwrap();
        let stats = &published.report.piping_synthesis;
        let ends = &published.report.pipe_network_census.dead_end_attribution;
        assert_eq!(ends.total_endpoints(), 2 * stats.piping_connectors);
        assert_eq!(
            ends.snapped_to_port + ends.snapped_to_offpage + ends.snapped_to_tee,
            stats.endpoint_connections
        );
        let text = String::from_utf8_lossy(&published.publish.data_xml);
        assert_eq!(
            text.matches("DefUID=\"PipingEnd1Conn\"").count()
                + text.matches("DefUID=\"PipingEnd2Conn\"").count(),
            stats.endpoint_connections
        );
        let two = graph
            .fittings
            .iter()
            .filter(|f| f.ports.values().filter(|h| h.is_some()).count() == 2)
            .count();
        println!("owner-evidence {ext} lines={} runs={} segments={} fittings={} bound={} pairs={} opc={} endpoints={} free={} published_ports={} branch_points={}",graph.pipe_lines.len(),graph.pipe_runs.len(),graph.pipe_segments.len(),graph.fittings.len(),linked,two,graph.connectors.len(),stats.endpoint_connections,ends.open_free_end,stats.piping_ports, stats.piping_branch_points);
        assert!(
            two > 0 && linked >= 2,
            "the paired reference must keep a two-ended valve"
        );
        assert_eq!(
            stats.piping_ports, linked,
            "a reciprocal port was lost on re-export"
        );
        let totals = (
            graph.pipe_lines.len(),
            graph.pipe_runs.len(),
            graph.pipe_segments.len(),
            linked,
            two,
            graph.connectors.len(),
            stats.endpoint_connections,
            ends.clone(),
        );
        if let Some(first) = first_route.as_ref() {
            assert_eq!(&totals, first, "DWG/DXF ownership or end counts diverged");
        } else {
            first_route = Some(totals);
        }
    }
}
