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
    text(&mut doc, "BV9809501A", 96., 106.);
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
    let opts = ConvertOptions::default();
    let dual = save_author_document_to_dual(&doc, "SPLIT", &opts).unwrap();
    assert_eq!(dual.report.piping_synthesis.piping_ports, 0);
    let mut edited = PidAuthor::load(&doc, valve).unwrap();
    edited.tag = "BV9809599A".into();
    edited.tag_source = "manual".into();
    edited.store(&mut doc, valve);
    assert_eq!(sync_paired_canvas_tag_texts(&mut doc).len(), 1);
    sync_author_after_edit(&mut doc);
    assert!(replay::replay(&doc, &opts, &BTreeMap::new()).is_none());
    let renamed = save_author_document_to_dual(&doc, "SPLIT", &opts).unwrap();
    assert_eq!(renamed.report.doc_uid, dual.report.doc_uid);
    assert_eq!(renamed.report.piping_synthesis.piping_ports, 0);
}

#[test]
fn retag_does_not_reconnect_a_different_valve_across_two_line_numbers() {
    let opts = ConvertOptions::default();
    for blocked_first in [false, true] {
        let mut doc = Document::new();
        super::tests::define_block(&mut doc, "BALL VALVE TYPE 2", 6., 4.);
        let mut valves = Vec::new();
        for (y, tag, blocked) in [
            (20., "BV9809501A", blocked_first),
            (100., "BV9809502A", !blocked_first),
        ] {
            let h = insert(&mut doc, "BALL VALVE TYPE 2", 100., y);
            text(&mut doc, tag, 96., y + 6.);
            stroke(&mut doc, 20., 97., y);
            stroke(&mut doc, 103., 180., y);
            text(&mut doc, LINE_B, 60., y + 3.);
            text(
                &mut doc,
                if blocked { LINE_A } else { LINE_B },
                120.,
                y + 3.,
            );
            valves.push((h, tag));
        }
        promote_sheet_to_author(&mut doc, &opts).unwrap();
        let graph = TopologyTable::load(&doc);
        assert_eq!(graph.fittings.len(), 2);
        let initial = save_author_document_to_dual(&doc, "MIX", &opts).unwrap();
        assert_eq!(initial.report.piping_synthesis.piping_ports, 2);
        for (h, old) in valves {
            let mut copy = doc.clone();
            let mut edited = PidAuthor::load(&copy, h).unwrap();
            assert_eq!(edited.tag, old);
            edited.tag = "BV9809599A".into();
            edited.tag_source = "manual".into();
            edited.store(&mut copy, h);
            assert_eq!(sync_paired_canvas_tag_texts(&mut copy).len(), 1);
            sync_author_after_edit(&mut copy);
            assert!(replay::replay(&copy, &opts, &BTreeMap::new()).is_none());
            let out = save_author_document_to_dual(&copy, "MIX", &opts).unwrap();
            assert_eq!(out.report.piping_synthesis.piping_ports, 2);
            assert_eq!(out.publish.meta_xml, initial.publish.meta_xml);
            assert_eq!(
                String::from_utf8_lossy(&out.publish.data_xml).replace("BV9809599A", old),
                String::from_utf8_lossy(&initial.publish.data_xml)
            );
        }
    }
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

#[test]
fn matching_pipe_gap_and_size_recover_a_valve_but_plain_breaks_and_crossings_do_not() {
    use super::super::export::convert_document_to_publish;
    for mode in 0..4 {
        let mut d = Document::new();
        stroke(&mut d, 10., 47., 50.);
        stroke(&mut d, 53., 98., 50.);
        text(&mut d, "BV00123G", 48., 45.);
        if mode != 1 {
            text(&mut d, "6\" NO", 49., 53.);
        }
        if mode == 2 {
            d.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(50., 44., 0.),
                Vector3::new(50., 58., 0.),
            )))
            .unwrap();
        }
        if mode == 3 {
            text(&mut d, "BV00124G", 48., 45.);
        }
        let (dual, _) = convert_document_to_publish(&d, "GAP", &ConvertOptions::default()).unwrap();
        let xml = String::from_utf8_lossy(&dual.data_xml);
        assert_eq!(xml.contains("Name=\"BV00123G\""), mode == 0, "mode {mode}");
        if mode == 0 {
            assert!(xml.contains("NominalDiameter=\"6 in\""));
            assert!(xml.contains("PipModelCode=\"Ball valve\""));
        }
    }
}

#[test]
fn a_tag_only_export_keeps_the_direct_pipe_bends_and_endpoint_counts() {
    for reverse in [false, true] {
        let (mut doc, _valve, _) = two_lines(reverse);
        stroke(&mut doc, 5., 20., 100.);
        let opts = ConvertOptions::default();
        let original = super::super::export::convert_document_to_publish(&doc, "ROUTE", &opts)
            .unwrap()
            .1;
        promote_sheet_to_author(&mut doc, &opts).unwrap();
        let after = save_author_document_to_dual(&doc, "ROUTE", &opts).unwrap();
        assert_eq!(
            after.report.piping_synthesis.piping_connectors,
            original.piping_synthesis.piping_connectors
        );
        assert_eq!(
            after.report.piping_synthesis.endpoint_connections,
            original.piping_synthesis.endpoint_connections
        );
    }
}

#[test]
fn an_equipment_schedule_needs_a_separate_flow_label_and_local_geometry() {
    for mode in 0..4 {
        let mut doc = Document::new();
        text(&mut doc, "%%UP-501A/B", 30., 160.);
        text(&mut doc, "计量注入泵", 30., 155.);
        if mode != 1 {
            text(&mut doc, "%%UP-501A", 50., 64.);
        }
        if mode != 2 {
            let mut circle = document::entities::Circle::new();
            circle.center = Vector3::new(51., 56., 0.);
            circle.radius = 4.;
            doc.add_entity(EntityType::Circle(circle)).unwrap();
            stroke(&mut doc, 24., 47., 56.);
            stroke(&mut doc, 55., 72., 56.);
        }
        if mode == 3 {
            text(&mut doc, "%%UP-501A", 50., 62.);
        }
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let hits: Vec<_> = rec
            .symbols
            .iter()
            .filter(|s| {
                s.sppid_class == "PIDMechanicalEquipment" && s.tag.as_deref() == Some("P-501A")
            })
            .collect();
        assert_eq!(hits.len(), usize::from(mode == 0), "mode {mode}");
        if let Some(hit) = hits.first() {
            assert!(hit.ports.is_empty());
            assert_eq!(hit.variant_id.as_deref(), Some("PIDMechanicalEquipment#02"));
            assert!(hit
                .symbol_path
                .as_deref()
                .unwrap()
                .ends_with("Metering Pump.sym"));
            assert_ne!(hit.tag_handles[0], hit.entity_handle.unwrap());
        }
    }
}

#[test]
fn a_bent_source_keeps_its_vertices_and_a_stale_port_stays_open() {
    let (mut doc, valve, _) = two_lines(false);
    let line = Line::from_points(Vector3::new(20., 100., 0.), Vector3::new(20., 62., 0.));
    let mut line = line;
    line.common.layer = "11".into();
    doc.add_entity(EntityType::Line(line)).unwrap();
    let opts = ConvertOptions::default();
    let direct = super::super::export::convert_document_to_publish(&doc, "ELBOW", &opts)
        .unwrap()
        .1;
    promote_sheet_to_author(&mut doc, &opts).unwrap();
    let dual = save_author_document_to_dual(&doc, "ELBOW", &opts).unwrap();
    assert_eq!(
        dual.report.piping_synthesis.piping_connectors,
        direct.piping_synthesis.piping_connectors
    );
    let mut table = TopologyTable::load(&doc);
    let fit = table
        .fittings
        .iter_mut()
        .find(|f| f.handle == handle_text(valve))
        .unwrap();
    fit.ports.insert(VALVE_PORT_NAMES[0].into(), None);
    table.store(&mut doc);
    let changed = save_author_document_to_dual(&doc, "ELBOW", &opts).unwrap();
    assert_eq!(changed.report.piping_synthesis.piping_ports, 1);
}

#[test]
fn working_export_retains_source_duplicates_and_rejects_new_collisions() {
    let (mut original, valve, _) = two_lines(false);
    let opts = ConvertOptions::default();
    let other = insert(&mut original, "BALL VALVE TYPE 2", 100., 180.);
    text(&mut original, "BV9809501A", 96., 186.);
    insert(&mut original, "BALL VALVE TYPE 2", 100., 236.);
    text(&mut original, "BV9809502A", 96., 242.);
    let mut promoted = original.clone();
    promote_sheet_to_author(&mut promoted, &opts).unwrap();
    for h in [valve, other] {
        assert_eq!(
            PidAuthor::load(&promoted, h).unwrap().tag_status,
            "duplicated"
        );
    }
    assert!(save_author_document_to_dual(&promoted, "DUP", &opts).is_err());
    let copy =
        super::super::working::prepare(&original, &opts, "BV9809502A", "BV9809503A").unwrap();
    assert_eq!(copy.conflicts.len(), 1);
    assert_eq!(copy.conflicts[0].source_handles.len(), 2);
    let work = copy.export(&copy.drawing, "DUP", &opts).unwrap();
    let xml = String::from_utf8_lossy(&work.publish.data_xml);
    assert_eq!(xml.matches("Name=\"BV9809501A\"").count(), 2);
    assert!(xml.contains("Name=\"BV9809503A\""));
    assert!(crate::pid::propagate::gate_save(&promoted).is_err());
    assert!(super::super::working::prepare(&original, &opts, "BV9809502A", "BV9809501A").is_err());
    assert!(super::super::working::prepare(&original, &opts, "BV9809501A", "BV9809503A").is_err());
    assert!(super::super::working::prepare(&promoted, &opts, "BV9809502A", "BV9809503A").is_err());
    assert!(copy.export(&original, "DUP", &opts).is_err());
}

#[test]
fn working_copy_reopens_the_edited_text_and_preserves_the_graph() {
    let (original, _, _) = two_lines(false);
    let opts = ConvertOptions::default();
    let (source, before) =
        super::super::export::convert_document_to_publish(&original, "WORK", &opts).unwrap();
    let copy =
        super::super::working::prepare(&original, &opts, "BV9809501A", "BV9809701A").unwrap();
    let current = copy.export(&copy.drawing, "WORK", &opts).unwrap();
    assert_eq!(
        before.piping_synthesis.endpoint_connections,
        current.report.piping_synthesis.endpoint_connections
    );
    assert_eq!(
        before.piping_synthesis.piping_connectors,
        current.report.piping_synthesis.piping_connectors
    );
    assert_eq!(
        String::from_utf8_lossy(&current.publish.data_xml).replace("BV9809701A", "BV9809501A"),
        String::from_utf8_lossy(&source.data_xml)
    );
    let mut other = copy.drawing.clone();
    stroke(&mut other, 10., 12., 38.);
    assert!(copy.export(&other, "WORK", &opts).is_err());
}

#[test]
fn a_paired_tag_rename_preserves_source_routing_but_not_a_stale_peer() {
    let (mut doc, valve, _) = two_lines(false);
    let opts = ConvertOptions::default();
    let direct = super::super::export::convert_document_to_publish(&doc, "TAGS", &opts)
        .unwrap()
        .1;
    promote_sheet_to_author(&mut doc, &opts).unwrap();
    let mut a = PidAuthor::load(&doc, valve).unwrap();
    a.tag = "BV9809599A".into();
    a.tag_source = "manual".into();
    a.store(&mut doc, valve);
    assert_eq!(sync_paired_canvas_tag_texts(&mut doc).len(), 1);
    sync_author_after_edit(&mut doc);
    let saved = save_author_document_to_dual(&doc, "TAGS", &opts).unwrap();
    assert_eq!(saved.report.doc_uid, direct.doc_uid);
    assert_eq!(
        saved.report.piping_synthesis.endpoint_connections,
        direct.piping_synthesis.endpoint_connections
    );
    assert!(String::from_utf8_lossy(&saved.publish.data_xml).contains("BV9809599A"));
    let mut table = TopologyTable::load(&doc);
    let item = table
        .fittings
        .iter_mut()
        .find(|f| f.handle == handle_text(valve))
        .unwrap();
    item.ports.insert(VALVE_PORT_NAMES[0].into(), None);
    table.store(&mut doc);
    assert!(replay::replay(&doc, &opts, &BTreeMap::new()).is_none());
    let other = save_author_document_to_dual(&doc, "TAGS", &opts).unwrap();
    assert_eq!(other.report.piping_synthesis.piping_ports, 1);
}

#[test]
fn shallow_drafting_skew_is_tolerated_only_at_an_aligned_break() {
    for (amount, expected) in [(0.035, true), (1.2, false)] {
        let mut doc = Document::new();
        stroke(&mut doc, 5., 47., 50.);
        let mut line = Line::from_points(
            Vector3::new(53., 50., 0.),
            Vector3::new(78., 50. + amount, 0.),
        );
        line.common.layer = "11".into();
        doc.add_entity(EntityType::Line(line)).unwrap();
        text(&mut doc, "BV01432", 49., 45.);
        text(&mut doc, "4\" NO", 49., 53.);
        let result = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let recovered = result
            .symbols
            .iter()
            .find(|s| s.tag.as_deref() == Some("BV01432"));
        assert_eq!(recovered.is_some(), expected);
        if let Some(v) = recovered {
            assert!(v.ports.is_empty());
        }
    }
}

#[test]
fn vertical_pipe_gap_requires_one_size_between_the_pipes_or_beside_the_tag() {
    for mode in 0..4 {
        let mut doc = Document::new();
        for (y1, y2) in [(12., 46.6), (53.4, 82.)] {
            let mut line = Line::from_points(Vector3::new(50., y1, 0.), Vector3::new(50., y2, 0.));
            line.common.layer = "11".into();
            doc.add_entity(EntityType::Line(line)).unwrap();
        }
        text(&mut doc, "BV03121", 57., 49.);
        if mode != 1 {
            text(&mut doc, "6\" NO", 53.6, 45.4);
        }
        if mode == 2 {
            text(&mut doc, "8\" LO", 53.7, 45.1);
        }
        if mode == 3 {
            stroke(&mut doc, 20., 80., 50.);
        }
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let s = rec
            .symbols
            .iter()
            .find(|s| s.tag.as_deref() == Some("BV03121"));
        assert_eq!(s.is_some(), mode == 0, "mode {mode}");
        if let Some(item) = s {
            assert!(item.ports.is_empty());
            assert_eq!(item.nominal_diameter.as_deref(), Some("6 in"));
        }
    }
}
#[test]
fn a_named_valve_block_can_have_an_offset_insertion_point() {
    for mode in 0..3 {
        let mut doc = Document::new();
        stroke(&mut doc, 12., 47.35, 50.);
        stroke(&mut doc, 52.65, 85., 50.);
        text(&mut doc, "BV03018", 45.4, 43.);
        if mode != 1 {
            insert(&mut doc, "手动阀门-球阀-常开", 49.3, 51.1);
        }
        if mode == 2 {
            insert(&mut doc, "手动阀门-球阀-常开", 49.4, 51.2);
        }
        let rec = recognise_sppid_sheet(&doc, default_legend_class_map(), Default::default());
        let hits = rec
            .symbols
            .iter()
            .filter(|s| s.known && s.tag.as_deref() == Some("BV03018"))
            .count();
        assert_eq!(hits, usize::from(mode == 0), "mode {mode}");
        assert_eq!(rec.confidence_summary.total_symbols(), rec.symbols.len());
        if mode == 0 {
            assert!(rec.symbols.iter().all(|s| s.known));
            assert_eq!(rec.confidence_summary.unmapped_blocks, 0);
        }
    }
}

#[test]
fn a_working_edit_cannot_collide_with_the_second_member_of_a_slash_label() {
    let (mut doc, _, _) = two_lines(false);
    text(&mut doc, "BV9809701A/B", 65., 205.);
    let opts = ConvertOptions::default();
    assert!(super::super::working::prepare(&doc, &opts, "BV9809501A", "BV9809701B").is_err());
}

#[test]
fn issue283_paired_valve_rename_never_falls_through_on_a_second_suffix() {
    for (tag, valid) in [
        ("BV9809501AA", false),
        ("BV9809501AZ", false),
        ("BV9809599AB", false),
        ("BV9809599a", false),
        ("GLV9809599A", false),
        ("BV9809599A/B", false),
        ("BV9809599 1\"", false),
        ("BV9809501A-2", false),
        ("BV12", false),
        ("BV123456789", false),
        ("BV123", true),
        ("BV12345678Z", true),
        ("BV9809599", true),
        ("BV9809501B", true),
        ("BV9809599A", true),
    ] {
        let (original, valve, _) = two_lines(false);
        let opts = ConvertOptions::default();
        let direct = super::super::export::convert_document_to_publish(&original, "PAIR", &opts)
            .unwrap()
            .1;
        let mut doc = original.clone();
        promote_sheet_to_author(&mut doc, &opts).unwrap();
        let mut author = PidAuthor::load(&doc, valve).unwrap();
        let old = author.tag.clone();
        author.tag = tag.into();
        author.tag_source = "manual".into();
        author.store(&mut doc, valve);
        assert_eq!(sync_paired_canvas_tag_texts(&mut doc).len(), 1);
        sync_author_after_edit(&mut doc);
        crate::pid::propagate::gate_save(&doc).unwrap();
        let before = TopologyTable::load(&doc);
        let before_author = PidAuthor::load(&doc, valve).unwrap();
        let strict = save_author_document_to_dual(&doc, "PAIR", &opts);
        let work = super::super::working::prepare(&original, &opts, &old, tag)
            .and_then(|copy| copy.export(&copy.drawing, "PAIR", &opts));
        assert_eq!(work.is_ok(), valid, "working: {tag}");
        assert_eq!(strict.is_ok(), valid, "author: {tag}");
        assert_eq!(TopologyTable::load(&doc), before);
        assert_eq!(PidAuthor::load(&doc, valve).unwrap(), before_author);
        if valid {
            for out in [strict.unwrap(), work.unwrap()] {
                assert_eq!(out.report.doc_uid, direct.doc_uid);
                assert_eq!(
                    out.report.piping_synthesis.endpoint_connections,
                    direct.piping_synthesis.endpoint_connections
                );
                assert_eq!(
                    out.report.piping_synthesis.piping_connectors,
                    direct.piping_synthesis.piping_connectors
                );
                assert!(String::from_utf8_lossy(&out.publish.data_xml).contains(tag));
            }
        }
    }
}

#[test]
fn issue283_invalid_suffix_fails_before_delivery_even_with_reviewed_rows() {
    use super::super::delivery::{export_selected_document, Stage};
    use super::super::export::{CheckOutcome, SheetChecks};
    let (mut doc, valve, other) = two_lines(false);
    let opts = ConvertOptions::default();
    promote_sheet_to_author(&mut doc, &opts).unwrap();
    let mut author = PidAuthor::load(&doc, valve).unwrap();
    author.tag.push('B');
    author.tag_source = "manual".into();
    author.store(&mut doc, valve);
    assert_eq!(sync_paired_canvas_tag_texts(&mut doc).len(), 1);
    sync_author_after_edit(&mut doc);
    accept_author_handles(&mut doc, &[other]);
    mark_reviewed(&mut doc);
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let sentinel = root.0.join("previous.pid");
    std::fs::write(&sentinel, b"old").unwrap();
    let mut checks = SheetChecks::default();
    let result = export_selected_document(
        &doc,
        "SHEET",
        &root.0,
        &opts,
        true,
        true,
        false,
        &mut checks,
    );
    let error = result.expect_err("invalid valve edit reached publication");
    assert!(error.contains("阀门位号"), "{error}");
    assert_eq!(checks.strict_vendor, CheckOutcome::NotRun);
    assert_eq!(std::fs::read(sentinel).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn issue283_author_export_stages_cad_with_the_verified_five_files() {
    use super::super::delivery::Stage;
    use super::super::export::tests::build_synthetic_seed_pid_bytes;
    use super::super::{export_author_copy, export_working_copy};
    use sha2::{Digest, Sha256};
    use std::fs;
    let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let opts = ConvertOptions {
        seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
        verify_plot_pdf: true,
        ..Default::default()
    };
    for ext in ["dwg", "dxf"] {
        let (original, valve, _) = two_lines(false);
        let source = root.0.join(format!("PAIR.{ext}"));
        crate::io::save_as_version(&original, &source, document::DxfVersion::AC1032).unwrap();
        let bytes = fs::read(&source).unwrap();
        let inventory = || {
            fs::read_dir(&root.0)
                .unwrap()
                .map(|p| p.unwrap().file_name())
                .collect::<BTreeSet<_>>()
        };
        for working in [false, true] {
            let dest = root.0.join(format!("copy-{ext}-{working}"));
            let run = |new_tag: &str, options: &ConvertOptions| {
                let export = if working {
                    export_working_copy
                } else {
                    export_author_copy
                };
                export(&source, &dest, options, "BV9809501A", new_tag)
            };
            let before = inventory();
            let error = run("BV9809501AB", &opts).unwrap_err();
            assert!(error.contains("阀门位号"), "{error}");
            assert_eq!(inventory(), before);
            let bad = ConvertOptions {
                seed_pid_bytes: Some(vec![0; 20]),
                ..opts.clone()
            };
            assert!(run("BV9809501B", &bad).is_err());
            assert_eq!(inventory(), before);
            let receipt = run("BV9809501B", &opts).unwrap();
            assert!(receipt.strict_checked && receipt.plot_checked);
            assert_eq!(receipt.files.len(), 5);
            assert_eq!(receipt.sha256.len(), 5);
            assert_eq!(receipt.report.working_copy.is_some(), working);
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 2);
            assert_eq!(fs::read_dir(dest.join("out")).unwrap().count(), 5);
            let saved = dest.join(format!("saved.{ext}"));
            let cold = crate::io::load_file(&saved).unwrap();
            let record = PidAuthor::load(&cold, valve);
            if working {
                assert!(record.is_none());
            } else {
                assert_eq!(record.unwrap().tag, "BV9809501B");
            }
            let old_copy = fs::read(&saved).unwrap();
            assert!(run("BV9809501C", &opts).is_err());
            assert_eq!(fs::read(&saved).unwrap(), old_copy);
            for (path, hash) in receipt.files.iter().zip(receipt.sha256) {
                assert_eq!(path.parent(), Some(dest.join("out").as_path()));
                assert_eq!(
                    format!("{:x}", Sha256::digest(fs::read(path).unwrap())),
                    hash
                );
            }
            assert_eq!(fs::read(&source).unwrap(), bytes);
        }
    }
}

#[test]
fn issue283_unsynced_invalid_rename_does_not_mutate_the_open_drawing() {
    let (mut doc, valve, _) = two_lines(false);
    let opts = ConvertOptions::default();
    promote_sheet_to_author(&mut doc, &opts).unwrap();
    let mut author = PidAuthor::load(&doc, valve).unwrap();
    let props = parse_props_map(&author.props);
    let h = parse_handle(props["_tag_handles"].as_str().unwrap()).unwrap();
    let original = author.tag.clone();
    author.tag.push('Z');
    author.tag_source = "manual".into();
    author.store(&mut doc, valve);
    let error = save_author_document_to_dual(&doc, "PAIR", &opts)
        .err()
        .unwrap();
    assert!(error.contains("阀门位号"), "{error}");
    assert_eq!(PidAuthor::load(&doc, valve).unwrap(), author);
    assert!(matches!(doc.get_entity(h), Some(EntityType::Text(t)) if t.value == original));
}

#[test]
fn issue283_duplicate_refusal_keeps_only_the_empty_audit_directory() {
    use super::super::delivery::Stage;
    use super::super::export::tests::build_synthetic_seed_pid_bytes;
    let (mut doc, _, _) = two_lines(false);
    for y in [180., 236.] {
        insert(&mut doc, "BALL VALVE TYPE 2", 100., y);
        text(&mut doc, "BV9809502A", 96., y + 6.);
    }
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let source = root.0.join("PAIR.dxf");
    let dest = root.0.join("new");
    crate::io::save_as_version(&doc, &source, document::DxfVersion::AC1032).unwrap();
    let opts = ConvertOptions {
        seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
        verify_plot_pdf: true,
        ..Default::default()
    };
    let err = super::super::export_author_copy(&source, &dest, &opts, "BV9809501A", "BV9809501B")
        .unwrap_err();
    assert!(err.contains("TAG_DUPLICATED_BLOCKS_SAVE"), "{err}");
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&root.0).unwrap().count(), 2);
}

#[test]
fn issue283_preexisting_duplicate_numbering_remains_an_author_edit() {
    let (mut doc, _, _) = two_lines(false);
    let other = insert(&mut doc, "BALL VALVE TYPE 2", 100., 180.);
    text(&mut doc, "BV9809501A", 96., 186.);
    let opts = ConvertOptions::default();
    promote_sheet_to_author(&mut doc, &opts).unwrap();
    assert!(save_author_document_to_dual(&doc, "PAIR", &opts).is_err());
    let changed = deduplicate_tag_owners(&mut doc);
    assert_eq!(changed, [other]);
    assert_eq!(sync_edited_canvas_tags(&mut doc, &changed).len(), 1);
    sync_author_after_edit(&mut doc);
    let saved = save_author_document_to_dual(&doc, "PAIR", &opts).unwrap();
    let xml = String::from_utf8_lossy(&saved.publish.data_xml);
    assert!(xml.contains("Name=\"BV9809501A-2\""));
    assert!(xml.contains("Name=\"BV9809501A\""));
    for tag in [
        "BV9809501AB",
        "BV9809501A-1",
        "BV9809501A-02",
        "BV9809501A-2A",
    ] {
        let mut edited = doc.clone();
        let mut author = PidAuthor::load(&edited, other).unwrap();
        author.tag = tag.into();
        author.store(&mut edited, other);
        assert_eq!(sync_paired_canvas_tag_texts(&mut edited).len(), 1);
        assert!(save_author_document_to_dual(&edited, "PAIR", &opts).is_err());
    }
}
