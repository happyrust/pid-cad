use super::*;
use document::entities::{Line, Text};
use document::types::Vector3;

fn line(doc: &mut Document, a: (f64, f64), b: (f64, f64)) {
    doc.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(a.0, a.1, 0.),
        Vector3::new(b.0, b.1, 0.),
    )))
    .unwrap();
}
fn frame(doc: &mut Document, x: f64, label: &str) {
    let p = [
        (x, 0.),
        (x + 594., 0.),
        (x + 594., 420.),
        (x, 420.),
        (x, 0.),
    ];
    for v in p.windows(2) {
        line(doc, v[0], v[1])
    }
    for (s, dx, dy) in [
        (label, 486., 5.),
        ("工艺及自控流程图", 468., 34.),
        ("DWG-NOT-THIS", 40., 210.),
    ] {
        doc.add_entity(EntityType::Text(Text::with_value(
            s,
            Vector3::new(x + dx, dy, 0.),
        )))
        .unwrap();
    }
}

// The direct PID path must report multiple frames before it tries to read a seed.
// An invalid in-memory seed makes the order observable without a real template.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn issue247_large_multiframe_precedes_seed_loading() {
    use super::super::export::{convert_document_to_dual, ConvertOptions};

    let opts = ConvertOptions {
        seed_pid_bytes: Some(b"not a PID seed".to_vec()),
        ..Default::default()
    };
    let refusal = |doc: &Document| {
        convert_document_to_dual(doc, "DEMO", &opts).expect_err("invalid seed or frames")
    };
    let seed_error = refusal(&Document::new());
    assert!(seed_error.starts_with("parse seed bytes:"), "{seed_error}");
    let mut doc = Document::new();
    for i in 0..61 {
        let label = format!("DEMO-DWG-A-{i:03}-0");
        frame(&mut doc, f64::from(i) * 700., &label);
    }
    let count = doc.model_space_entities().count();
    for i in count..8192 {
        let x = 10. + (i % 400) as f64;
        let y = 50. + (i / 400) as f64;
        line(&mut doc, (x, y), (x + 0.25, y + 0.25));
    }
    assert_eq!(doc.model_space_entities().count(), 8192);
    assert_eq!(refusal(&doc), seed_error);
    line(&mut doc, (30., 30.), (30.5, 30.5));
    assert_eq!(doc.model_space_entities().count(), 8193);
    let error = refusal(&doc);
    assert!(error.contains("检测到 61 个图框"), "{error}");
    assert!(error.contains("请先自动分幅"), "{error}");

    // Removing the other frames must allow the same seed check, even above
    // the entity-count threshold. Keep the original document intact.
    let plan = analyze(&doc);
    assert_eq!(plan.sheets.len(), 61);
    let mut single = extract(&doc, &plan.sheets[0]).unwrap();
    let count = single.model_space_entities().count();
    for i in count..8193 {
        let y = 100. + (i % 200) as f64;
        line(&mut single, (40., y), (40.5, y + 0.5));
    }
    assert_eq!(single.model_space_entities().count(), 8193);
    assert_eq!(refusal(&single), seed_error);
    assert_eq!(doc.model_space_entities().count(), 8193);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn issue247_loose_budget_stops_before_reserved_tail() {
    use super::super::loose::oid_room;

    // Two named objects and the 64-slot reserve leave just one loose
    // position at this watermark. The next segment cannot contribute.
    for end in [8191, 16383, u32::MAX] {
        assert_eq!(oid_room(end - 67, 2), 1);
        assert_eq!(oid_room(end - 66, 2), 0);
        assert_eq!(oid_room(end - 67, 3), 0);
        assert_eq!(oid_room(end, 0), 0);
    }
}

#[test]
fn two_borders_and_unassigned_geometry() {
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-A-001-0");
    frame(&mut doc, 700., "DEMO-DWG-A-002-0");
    line(&mut doc, (-70., -30.), (-40., -20.));
    let result = analyze(&doc);
    assert_eq!(result.sheets.len(), 2);
    assert_eq!(result.outside.len(), 1);
    assert_eq!(result.sheets[0].number.as_deref(), Some("DWG-A-001"));
    assert_eq!(result.sheets[1].kind, SheetKind::Process);
    assert_eq!(result.sheets[1].revision.as_deref(), Some("0"));
    for s in &result.sheets {
        let subset = extract(&doc, s).unwrap();
        assert_eq!(subset.model_space_entities().count(), 7);
    }
    assert_eq!(doc.model_space_entities().count(), 15);
}
#[test]
fn duplicate_number_does_not_collapse_physical_sheets() {
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-X-001-0");
    frame(&mut doc, 700., "DEMO-DWG-X-001-A");
    let result = analyze(&doc);
    assert_eq!(result.sheets.len(), 2);
    assert!(result.sheets.iter().all(|s| s.duplicate));
}
#[test]
fn no_frame_keeps_one_unclassified_document() {
    let mut doc = Document::new();
    line(&mut doc, (0., 0.), (100., 20.));
    let report = analyze(&doc);
    assert_eq!(report.sheets.len(), 1);
    assert_eq!(report.sheets[0].kind, SheetKind::Unknown);
    assert!(report.outside.is_empty());
}
#[test]
fn crossing_entities_are_disclosed() {
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-A-101-0");
    frame(&mut doc, 700., "DEMO-DWG-A-102-0");
    line(&mut doc, (500., 100.), (730., 100.));
    let r = analyze(&doc);
    assert!(r.sheets.iter().any(|s| !s.crossing.is_empty()));
}

#[test]
fn overlapping_panel_with_one_title() {
    let mut doc = Document::new();
    frame(&mut doc, 0., "");
    frame(&mut doc, 297., "DEMO-DWG-X-100-A");
    let plan = analyze(&doc);
    assert_eq!(plan.sheets.len(), 1);
    assert!(plan.sheets[0].overlapping);
    assert_eq!(plan.sheets[0].handles.len(), 14);
    assert_eq!(plan.sheets[0].number.as_deref(), Some("DWG-X-100"));
}

#[test]
fn project_id_keeps_revision_separate() {
    assert_eq!(
        project_number("DEMO-DWG-A-001-0"),
        Some(("DWG-A-001".to_owned(), Some("0".to_owned())))
    );
    assert_eq!(project_number("DWG-A-001"), None);
    assert_eq!(project_number("other caption-DWG-A-001"), None);
}

#[test]
fn repeated_corner_preserves_frame_and_rejects_diagonals() {
    let corners = [(5., 0.), (5., 0.), (599., 0.), (599., 420.), (5., 420.)];
    assert_eq!(border_corners(&corners), Some((5., 0., 599., 420.)));
    assert!(border_corners(&[(5., 0.), (599., 420.), (599., 0.), (5., 420.)]).is_none());
    assert!(border_corners(&corners[..4]).is_none());
}

#[test]
fn project_header_needs_a_unique_identity_on_the_frame() {
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-A-001-B");
    let note = |value: &str, x| EntityType::Text(Text::with_value(value, Vector3::new(x, 6., 0.)));
    doc.add_entity(note("DEMO-DWG-X-002-A", 20.)).unwrap();
    assert_eq!(
        project_header(&doc),
        Some(("DWG-A-001".into(), Some("B".into())))
    );
    doc.add_entity(note("DEMO-DWG-A-001-C", 488.)).unwrap();
    assert!(project_header(&doc).is_none());
    assert!(analyze(&doc).sheets[0].number.is_none());
}

#[test]
fn a_declared_number_does_not_inherit_another_frames_revision() {
    use crate::io::pid_convert::default_legend_class_map;
    use crate::io::pid_convert::recognize::{recognise_sppid_sheet, ConfidenceThresholds};
    use document::objects::XRecordEntry;
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-A-001-B");
    let header = doc.header.model_space_block_handle;
    doc.ensure_xrecord(header, "PID_TITLEBLOCK");
    doc.xrecord_mut(header, "PID_TITLEBLOCK")
        .unwrap()
        .entries
        .push(XRecordEntry::string(1, "drawing_number=DWG-OTHER-01"));
    let rec = recognise_sppid_sheet(
        &doc,
        default_legend_class_map(),
        ConfidenceThresholds::default(),
    );
    assert_eq!(
        rec.title_block.drawing_number.as_deref(),
        Some("DWG-OTHER-01")
    );
    assert_ne!(rec.title_block.revision.as_deref(), Some("B"));
}

#[test]
fn a_cancelled_split_leaves_no_partial_input_directory() {
    use std::cell::Cell;
    let tmp = super::super::delivery::Stage::new(&std::env::temp_dir()).unwrap();
    let input = tmp.0.join("drawing.dwg");
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-A-001-0");
    frame(&mut doc, 700., "DEMO-DWG-A-002-0");
    let bytes = DwgWriter::write_to_vec(&doc).unwrap();
    fs::write(&input, &bytes).unwrap();
    let folder = tmp.0.join("split");
    let calls = Cell::new(0);
    let result = prepare(std::slice::from_ref(&input), &folder, false, true, || {
        calls.set(calls.get() + 1);
        if calls.get() == 3 {
            return Err("cancelled".into());
        }
        Ok(())
    });
    assert_eq!(result.unwrap_err(), "cancelled");
    assert!(!folder.exists());
    assert_eq!(fs::read(&input).unwrap(), bytes);
    let prepared = prepare(
        std::slice::from_ref(&input),
        &folder,
        false,
        true,
        || Ok(()),
    )
    .unwrap();
    assert_eq!(prepared.paths.len(), 2);
    let before = fs::read(&prepared.manifest).unwrap();
    assert!(prepare(&[input], &folder, false, true, || Ok(())).is_err());
    assert_eq!(fs::read(&prepared.manifest).unwrap(), before);
}

#[test]
fn stale_source_is_refused_before_publishing_the_split() {
    let tmp = super::super::delivery::Stage::new(&std::env::temp_dir()).unwrap();
    let input = tmp.0.join("a.dwg");
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-A-001-0");
    fs::write(&input, DwgWriter::write_to_vec(&doc).unwrap()).unwrap();
    let split = tmp.0.join("split");
    let result = prepare(std::slice::from_ref(&input), &split, false, false, || {
        if split.join("drawings/a.dwg").exists() {
            fs::write(&input, b"updated").unwrap();
        }
        Ok(())
    });
    assert!(result.is_err());
    assert!(!split.exists());
    assert_eq!(fs::read(input).unwrap(), b"updated");
}

#[test]
fn late_cancellation_preserves_unrelated_files() {
    let tmp = super::super::delivery::Stage::new(&std::env::temp_dir()).unwrap();
    let source = tmp.0.join("drawing.dwg");
    let mut doc = Document::new();
    frame(&mut doc, 0., "DEMO-DWG-A-001-0");
    fs::write(&source, DwgWriter::write_to_vec(&doc).unwrap()).unwrap();
    let folder = tmp.0.join("split");
    let unrelated = folder.join("other.txt");
    let result = prepare(std::slice::from_ref(&source), &folder, false, true, || {
        if folder.join("sheets.json").exists() {
            fs::write(&unrelated, b"keep").unwrap();
            return Err("cancelled".into());
        }
        Ok(())
    });
    assert_eq!(result.unwrap_err(), "cancelled");
    assert_eq!(fs::read(unrelated).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}
