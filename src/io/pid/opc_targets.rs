//! Optional typed target text from the *same* published model used for the graphic→owner join.
//! The parser exposes the authoritative owner UID, but not this interface attribute.

use std::collections::HashMap;
use std::path::Path;

use super::{stamp_pid_pairs, EntityType, PidSemanticHit, PidSemanticIndex};

#[derive(Default)]
pub(super) struct PublishedTargets(HashMap<String, Option<String>>);

impl PublishedTargets {
    pub(super) fn for_index(index: Option<&PidSemanticIndex>) -> Self {
        let Some(index) = index.filter(|i| i.objects().any(|o| o.class == "PIDBranchPoint")) else {
            return Self::default();
        };
        let Some(path) = index.source() else { return Self::default() };
        Self::read(path).unwrap_or_else(|err| {
            log::warn!("Off-page targets were not read from {}: {err}", path.display());
            Self::default()
        })
    }

    fn read(path: &Path) -> Result<Self, String> {
        let xml = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::from_xml(&xml).map_err(|e| e.to_string())
    }

    fn from_xml(xml: &str) -> Result<Self, roxmltree::Error> {
        let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}'))?;
        let mut by_owner = HashMap::new();
        for object in doc.root_element().children().filter(|n| n.has_tag_name("PIDBranchPoint")) {
            let mut uids = object.children().filter(|n| n.has_tag_name("IObject"))
                .filter_map(|n| n.attribute("UID")).filter(|v| !v.is_empty());
            let Some(uid) = uids.next() else { continue };
            if uids.next().is_some() { continue }
            let mut fields = object.children().filter(|n| n.has_tag_name("IOffpageConnector"))
                .filter_map(|n| n.attribute("ToFromText")).map(str::trim).filter(|s| !s.is_empty());
            let value = fields.next().filter(|_| fields.next().is_none()).map(str::to_owned);
            // Repeated owner IDs are ambiguous even if their display names or target strings match.
            by_owner.entry(uid.to_owned()).and_modify(|held| *held = None).or_insert(value);
        }
        Ok(Self(by_owner))
    }

    pub(super) fn stamp(&self, entity: &mut EntityType, hit: Option<&PidSemanticHit<'_>>) {
        let Some(object) = hit.map(PidSemanticHit::object).filter(|o| o.class == "PIDBranchPoint")
            else { return };
        let Some(target) = object.owner_uid.as_ref().and_then(|uid| self.0.get(uid))
            .and_then(Option::as_deref) else { return };
        stamp_pid_pairs(entity, &[("opc_target", target)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave41_opc_reads_only_a_unique_typed_owner_not_its_display_label() {
        let xml = r#"<Container>
          <PIDBranchPoint><IObject UID="first" Name="NOT-A-TARGET"/><IOffpageConnector ToFromText="  DWG-B  "/></PIDBranchPoint>
          <PIDBranchPoint><IObject UID="blank" Name="DWG-B"/><IOffpageConnector ToFromText=" "/></PIDBranchPoint>
          <PIDBranchPoint><IObject UID="dup"/><IOffpageConnector ToFromText="DWG-B"/></PIDBranchPoint>
          <PIDBranchPoint><IObject UID="dup"/><IOffpageConnector ToFromText="DWG-C"/></PIDBranchPoint>
          <PIDBranchPoint><IObject UID="unclear"/><IOffpageConnector ToFromText="DWG-B"/><IOffpageConnector ToFromText="DWG-C"/></PIDBranchPoint>
          <PIDInstrument><IObject UID="other"/><IOffpageConnector ToFromText="DWG-B"/></PIDInstrument>
        </Container>"#;
        let targets = PublishedTargets::from_xml(xml).unwrap();
        assert_eq!(targets.0["first"].as_deref(), Some("DWG-B"));
        assert_eq!(targets.0["blank"], None);
        assert_eq!(targets.0["dup"], None);
        assert_eq!(targets.0["unclear"], None);
        assert!(!targets.0.contains_key("other"));
    }
    fn native_sheet(targets: &[Option<&str>]) -> document::Document {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;
        let mut doc = document::Document::new();
        for (i, target) in targets.iter().enumerate() {
            let oid = 100 + i as u32;
            let field = target.map(|t| format!(r#"<IOffpageConnector ToFromText="{t}"/>"#)).unwrap_or_default();
            let xml = format!(r#"<Container>
              <PIDBranchPoint><IObject UID="owner-{i}" Name="DWG-WRONG"/>{field}</PIDBranchPoint>
              <PIDRepresentation><IObject UID="repr-{i}"/><IDrawingRepresentation GraphicOID="{oid}"/></PIDRepresentation>
              <Rel><IRel UID1="repr-{i}" UID2="owner-{i}" DefUID="DrawingItems"/></Rel>
              </Container>"#);
            let index = PidSemanticIndex::from_xml(&xml, &pid_parse::PidDocument::default());
            let hit = index.resolve(oid).unwrap();
            let x = i as f64 * 100.0;
            let mut entity = EntityType::Line(Line::from_points(
                Vector3::new(x, 0., 0.), Vector3::new(x + 3., 2., 0.)));
            super::super::attach_pid_metadata(&mut entity, Some(&hit), None, Some("symbol"), None, None);
            PublishedTargets::from_xml(&xml).unwrap().stamp(&mut entity, Some(&hit));
            doc.add_entity(entity).unwrap();
        }
        crate::io::pid_convert::promote_semantics_to_author(&mut doc, None);
        doc
    }

    #[test]
    fn wave41_opc_native_target_survives_dwg_without_turning_into_a_peer() {
        use crate::io::pid_convert::{analyze_open_sheets_opc, OpcSheetInput};
        use crate::pid::topology::TopologyTable;
        let doc = native_sheet(&[Some("DWG-OUTSIDE"), None]);
        let reports = |doc: &document::Document| {
            let report = analyze_open_sheets_opc(&[OpcSheetInput {
                tab_index: 0, fallback_name: "DWG-A.dwg", document: doc
            }]);
            assert_eq!((report.external_unopened, report.missing_target, report.reciprocal_pairs), (1,1,0));
            let targets: Vec<_> = report.connectors.iter().filter_map(|c| c.target_dwg_raw.as_deref()).collect();
            assert_eq!(targets, ["DWG-OUTSIDE"]);
            let topology = TopologyTable::load(doc);
            assert!(topology.connectors.iter().any(|c| c.peer.is_none() && c.peer_drawing.as_deref() == Some("DWG-OUTSIDE")));
        };
        reports(&doc);
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("wave41-opc-{}-{nonce}.dwg", std::process::id()));
        assert!(!path.exists());
        crate::io::save(&doc, &path).unwrap();
        let cold = crate::io::load_file(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        reports(&cold);
    }

    #[test]
    fn workspace_separates_navigation_from_controlled_line_candidates() {
        use crate::io::pid_convert::{analyze_open_sheets_opc, OpcSheetInput};
        use crate::pid::topology::TopologyTable;
        use document::objects::XRecordEntry;
        let sheet = |number: &str, target: &str, line: &str| {
            let mut doc = native_sheet(&[Some(target)]);
            let h = doc.header.model_space_block_handle;
            doc.ensure_xrecord(h, "PID_TITLEBLOCK");
            doc.xrecord_mut(h, "PID_TITLEBLOCK")
                .unwrap()
                .entries
                .push(XRecordEntry::string(1, format!("drawing_number={number}")));
            let mut graph = TopologyTable::load(&doc);
            graph.connectors[0].line_tag = line.into();
            graph.store(&mut doc);
            doc
        };
        let a = sheet("DWG-A", "DWG-B", "P-1");
        for (line, expected) in [("P-1", 1), ("P-2", 0), ("", 0)] {
            let b = sheet("DWG-B", "DWG-A", line);
            let mut inputs = [
                OpcSheetInput {
                    tab_index: 2,
                    fallback_name: "other.dwg",
                    document: &a,
                },
                OpcSheetInput {
                    tab_index: 7,
                    fallback_name: "renamed.dwg",
                    document: &b,
                },
            ];
            for _ in 0..2 {
                let rep = analyze_open_sheets_opc(&inputs);
                assert_eq!(rep.reciprocal_pairs, 1);
                assert_eq!(rep.mutual_reference_endpoints, 2);
                assert_eq!(rep.same_line_candidates, expected);
                assert_eq!(rep.confirmed_connections, 0);
                inputs.reverse();
            }
        }
    }

    #[test]
    fn wave41_opc_pairs_only_unique_reciprocal_ends_not_duplicate_owners_or_codes() {
        use crate::io::pid_convert::{analyze_open_sheets_opc, OpcSheetInput};
        let a = native_sheet(&[Some("DWG-B")]);
        let b = native_sheet(&[Some("DWG-A")]);
        let b_twice = native_sheet(&[Some("DWG-A"), Some("DWG-A")]);
        let audit = |b: &document::Document| {
            analyze_open_sheets_opc(&[
                OpcSheetInput {
                    tab_index: 0,
                    fallback_name: "DWG-A.dwg",
                    document: &a,
                },
                OpcSheetInput {
                    tab_index: 1,
                    fallback_name: "DWG-B.dwg",
                    document: b,
                },
            ])
        };
        let navigation = audit(&b);
        assert_eq!(navigation.reciprocal_pairs, 1);
        assert_eq!(navigation.same_line_candidates, 0);
        assert_eq!(navigation.confirmed_connections, 0);
        let ambiguous = audit(&b_twice);
        assert_eq!(ambiguous.reciprocal_pairs, 0);
        assert!(ambiguous.connectors.iter().all(|c| c.peer.is_none()));
        let same_name = analyze_open_sheets_opc(&[
            OpcSheetInput {
                tab_index: 0,
                fallback_name: "DWG-A.dwg",
                document: &a,
            },
            OpcSheetInput {
                tab_index: 1,
                fallback_name: "DWG-B.dwg",
                document: &b,
            },
            OpcSheetInput {
                tab_index: 2,
                fallback_name: "DWG-B.dwg",
                document: &b,
            },
        ]);
        assert!(same_name.connectors.iter().all(|c| c.peer.is_none()));
        assert!(same_name
            .connectors
            .iter()
            .find(|c| c.tab_index == 0)
            .unwrap()
            .target_open_tab
            .is_none());
    }
}
