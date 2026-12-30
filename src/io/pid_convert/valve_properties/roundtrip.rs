//! Integration smoke test for the real conversion entry points.
use super::*;
use document::entities::Line;
use document::types::Vector3;
use document::EntityType;

#[test]
fn gate_profile_is_identical_for_direct_and_reopened_author_xml() {
    use crate::io::pid_convert::recognize::ConvertedSymbol;
    use crate::io::pid_convert::valve_properties::FieldState;
    use crate::pid::persist::PidAuthor;
    let mut doc = Document::new();
    let h = doc
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(8., 9., 0.),
            Vector3::new(12., 11., 0.),
        )))
        .unwrap();
    let tag = "GV01234A";
    let path = r"Piping\Valves\2 Way Common\Gate Valve Type 2.sym";
    let sym = ConvertedSymbol {
        sppid_class: "PIDPipingComponent".into(),
        variant_id: Some("PIDPipingComponent#11".into()),
        symbol_path: Some(path.into()),
        source_block: "shape synthetic".into(),
        layer: "gate".into(),
        at: (10., 10.),
        bbox: (8., 9., 12., 11.),
        ports: vec![(8., 10.), (12., 10.), (10., 9.), (10., 11.), (10., 10.)],
        tag: Some(tag.into()),
        description: None,
        to_from_text: None,
        lines: vec![],
        nominal_diameter: None,
        entity_handle: Some(h.value()),
        member_handles: vec![h.value()],
        tag_handles: vec![],
        confidence: 0.95,
        tier: ConfidenceTier::High,
        known: true,
    };
    let opts = ConvertOptions::default();
    let rec = SheetRecognition {
        units_per_mm: 1.,
        symbols: vec![sym],
        ..Default::default()
    };
    let input = crate::io::pid_convert::export::RecognizedInput {
        sheet: rec,
        retag: None,
    };
    let direct = convert_recognized(&doc, "TEST", &opts, Some(input)).unwrap();
    let mut author = PidAuthor::new("FITTING", tag);
    author.topology = crate::pid::topology::ROLE_FITTING.into();
    author.props = serde_json::json!({
        "_sppid_class":"PIDPipingComponent", "_variant_id":"PIDPipingComponent#11",
        "_symbol_path":path, "_valve_kind":"VALVE_GATE","_at":"10,10","_bbox":"8,9,12,11"
    })
    .to_string();
    author.store(&mut doc, h);
    let bytes = crate::io::save_to_bytes(&doc, "dwg", document::DxfVersion::AC1032).unwrap();
    let cold = crate::io::load_bytes("cold.dwg", bytes).unwrap();
    let after = super::super::promote::save_author_document_to_dual(&cold, "TEST", &opts).unwrap();
    for result in [&direct, &after] {
        assert_eq!(result.report.valve_reviews.len(), 1);
        let row = &result.report.valve_reviews[0];
        assert_eq!(row.tag.as_deref(), Some(tag));
        assert_eq!(row.candidate.as_deref(), Some("Gate valve"));
        assert_eq!(row.model, FieldState::Missing);
        assert_eq!(row.diameter, FieldState::Missing);
        assert_eq!(result.report.piping_synthesis.piping_ports, 0);
        let data = std::str::from_utf8(&result.publish.data_xml).unwrap();
        assert!(data.contains("PipModelCode=\"\""));
        assert!(!data.contains("Gate valve"));
        let report: ConvertSheetReport =
            serde_json::from_str(&result.publish.coverage_json).unwrap();
        assert_eq!(report.valve_reviews, result.report.valve_reviews);
    }
}
