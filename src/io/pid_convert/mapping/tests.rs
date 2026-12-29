use super::*;
use crate::pid::symbols::SymbolLibrary;
use document::entities::Insert;
use std::path::Path;

fn instance(path: &str, h: u64) -> Source {
    Source {
        path: Path::new(path).into(),
        hash: "version".into(),
        handle: h,
        members: vec![h],
        name: "GATE VALVE".into(),
        family: "VALVE".into(),
        shape: "gate".into(),
        tag: format!("V-{h}"),
        ..Default::default()
    }
}

#[test]
fn same_handles_are_scoped_and_exceptions_survive() {
    let mut all: Vec<_> = (1..=12)
        .map(|h| {
            instance(
                if h > 7 { "b.dxf" } else { "a.dwg" },
                if h > 7 { h - 7 } else { h },
            )
        })
        .collect();
    all[11].tag = "HV-15".into();
    assert_ne!(all[0].id(), all[7].id());
    assert_eq!(
        all.iter().filter(|s| s.group() == all[0].group()).count(),
        11
    );
    all[3].mirrored = true;
    assert_ne!(all[0].group(), all[3].group());
    all[2].shape = "different".into();
    assert_ne!(all[0].group(), all[2].group());
}

#[test]
fn unknown_and_ignored_inserts_are_locatable() {
    let mut doc = document::Document::new();
    for name in ["CUSTOM_X", "REMARKS1"] {
        doc.add_entity(document::EntityType::Insert(Insert::new(
            name,
            document::types::Vector3::new(1., 2., 0.),
        )))
        .unwrap();
    }
    let result = scan(&doc, Path::new("sample.dwg"), "1");
    assert!(result.iter().any(|v| v.name == "CUSTOM_X" && !v.known));
    assert!(result.iter().any(|v| v.name == "REMARKS1" && v.ignored));
    assert!(result
        .iter()
        .all(|v| doc.get_entity(document::Handle::new(v.handle)).is_some()));
}

#[test]
fn preview_respects_exceptions_and_generation() {
    let all: Vec<_> = (1..=12)
        .map(|h| instance(if h > 7 { "b.dxf" } else { "a.dwg" }, h))
        .collect();
    let mut book = Book::default();
    let one = book
        .preview(
            &all,
            11,
            Scope::One,
            Some(Choice::Ignore("说明".into())),
            String::new(),
        )
        .unwrap();
    book.apply(&all, &one).unwrap();
    assert!(book.apply(&all, &one).is_err());
    let all_sheets = book
        .preview(
            &all,
            0,
            Scope::Batch,
            Some(Choice::Missing {
                intent: "专用阀门".into(),
                reason: "未入库".into(),
            }),
            String::new(),
        )
        .unwrap();
    assert_eq!(all_sheets.affected.len(), 11);
    assert_eq!(all_sheets.protected, 1);
    let sheet = book
        .preview(&all, 0, Scope::Sheet, None, String::new())
        .unwrap();
    assert_eq!(sheet.affected.len(), 7);
    book.apply(&all, &all_sheets).unwrap();
    assert_eq!(book.items.len(), 12);
    assert!(matches!(
        book.get(&all[11]).unwrap().choice,
        Choice::Ignore(_)
    ));
    assert!(book.apply(&all, &sheet).is_err());
}
#[test]
fn type_symbol_multiplicity_and_empty_library() {
    let lib = SymbolLibrary::builtin();
    let ts = targets(&lib);
    let mut s = instance("one.dwg", 1);
    assert_eq!(status(&s, None, &lib, &[]), "待补库");
    assert_eq!(ts.iter().filter(|t| t.kind == "VALVE_GATE").count(), 2);
    assert_eq!(
        ts.iter()
            .filter(|t| t.block == "PID_SYM_valve_gate_valve")
            .count(),
        2
    );
    s.class = "PIDPipingComponent".into();
    s.known = true;
    assert!(recommend(&s, &lib, &ts, "闸阀")
        .iter()
        .all(|c| c.target.title.contains("闸阀")));
    s.ports = vec![(1., 1.)];
    assert!(recommend(&s, &lib, &ts, "闸阀")
        .iter()
        .all(|c| c.conflict.is_some()));
}

#[test]
fn stale_file_writers_cannot_overwrite_newer_decisions() {
    let root = std::env::temp_dir().join(format!("pid-map-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("draft.json");
    let mut a = Store::open(path.clone()).unwrap();
    let mut b = a.clone();
    let mut data = a.data.clone();
    data.book.revision = 2;
    a.save(data).unwrap();
    assert!(b.save(File::default()).is_err());
    assert_eq!(Store::open(path.clone()).unwrap().data.book.revision, 2);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn binding_changes_author_but_keeps_tag_and_drawing() {
    use crate::pid::persist::PidAuthor;
    use document::{types::Vector3, Document, EntityType};
    let mut doc = Document::new();
    let h = doc
        .add_entity(EntityType::Insert(Insert::new(
            "GATE VALVE TYPE 1",
            Vector3::new(3., 7., 0.),
        )))
        .unwrap();
    let mut auth = PidAuthor::new("VALVE", "manual");
    auth.props = r#"{"pressure":"42"}"#.into();
    auth.tag_source = "manual".into();
    auth.store(&mut doc, h);
    let lib = SymbolLibrary::builtin();
    let ts = targets(&lib);
    let t = ts.iter().find(|t| t.kind == "VALVE_GATE").unwrap();
    let s = Source {
        handle: h.value(),
        members: vec![h.value()],
        at: (3., 7.),
        ..instance("x.dwg", h.value())
    };
    let rows = vec![s.clone()];
    let mut book = Book::default();
    let preview = book
        .preview(
            &rows,
            0,
            Scope::One,
            Some(Choice::Bound(t.clone())),
            String::new(),
        )
        .unwrap();
    book.apply(&rows, &preview).unwrap();
    materialize(&mut doc, &s.path, &rows, &book, &lib).unwrap();
    assert_eq!(bound(&doc, h.value()).as_ref(), book.get(&s));
    let updated = PidAuthor::load(&doc, h).unwrap();
    assert_eq!(updated.tag, "manual");
    assert!(updated.props.contains("pressure"));
    assert_eq!(updated.type_code, t.kind);
    assert_eq!(doc.model_space_entities().count(), 1);
    let EntityType::Insert(ins) = doc.get_entity(h).unwrap() else {
        panic!()
    };
    assert_eq!(ins.insert_point.x, 3.);
    assert!(issue(&s, book.get(&s).unwrap(), &lib, &[]).is_some());
}

#[test]
fn orientation_and_shape_are_not_merged_by_name() {
    let s = instance("x", 1);
    let mut t = s.clone();
    t.angle = 90;
    assert_ne!(s.group(), t.group());
    let a = vec![((0., 0.), (1., 1.)), ((0., 0.), (1., 0.))];
    let b = vec![((12., 10.), (10., 10.)), ((10., 10.), (12., 12.))];
    assert_eq!(fingerprint(&a, ""), fingerprint(&b, ""));
    assert_ne!(fingerprint(&a, ""), fingerprint(&b[..1], ""));
}

#[test]
fn replenish_only_affected_missing_sources() {
    let lib = SymbolLibrary::builtin();
    let ts = targets(&lib);
    let rows: Vec<_> = (0..3).map(|i| instance("x", i)).collect();
    let mut book = Book::default();
    let p = book
        .preview(
            &rows,
            0,
            Scope::Sheet,
            Some(Choice::Missing {
                intent: "闸阀".into(),
                reason: "库为空".into(),
            }),
            "".into(),
        )
        .unwrap();
    book.apply(&rows, &p).unwrap();
    assert!(rows
        .iter()
        .all(|s| status(s, book.get(s), &lib, &[]) == "待补库"));
    assert!(rows
        .iter()
        .all(|s| status(s, book.get(s), &lib, &ts) == "待复核"));
    assert_eq!(missing_csv(&rows, &book, &lib, &ts).lines().count(), 4);
    assert!(rows
        .iter()
        .all(|s| issue(s, book.get(s).unwrap(), &lib, &ts).is_some()));
}

#[test]
#[ignore = "Private paired CAD inputs and previously frozen blank seed required"]
fn mapping_private_pair() {
    use crate::io::pid_convert as cv;
    let root = std::path::PathBuf::from(std::env::var_os("AUTOPID_MAPPING_CASE").expect("case"));
    assert!(!root.starts_with("C:\\"));
    let lib = SymbolLibrary::builtin();
    let ts = targets(&lib);
    for route in ["dwg", "dxf"] {
        let input = root.join(route).join(format!("sheet.{route}"));
        let hash = crate::io::recovery::sha256_file(&input).unwrap();
        let doc = crate::io::load_file(&input).unwrap();
        let rows = scan(&doc, &input, &hash);
        let mut evidence = vec![];
        for s in &rows {
            let cs = recommend(s, &lib, &ts, "");
            let suggested = if status(s, None, &lib, &ts) == "待确认" {
                cs.first().map(|x| x.target.block.clone())
            } else {
                None
            };
            evidence.push(serde_json::json!({"handle":s.handle,"tag":s.tag,"source":s.name,"family":s.family,"class":s.class,"known":s.known,"state":status(s,None,&lib,&ts),"suggested":suggested,"members":s.members,"symbol":s.symbol,"variant":s.variant,"at":s.at}));
        }
        std::fs::write(
            root.join(format!("{route}-inventory.json")),
            serde_json::to_vec_pretty(&evidence).unwrap(),
        )
        .unwrap();
        println!(
            "route={route} total={} known={} ignored={}",
            rows.len(),
            rows.iter().filter(|s| s.known).count(),
            rows.iter().filter(|s| s.ignored).count()
        );
        assert!(!rows.is_empty());
        assert_eq!(
            rows.iter()
                .map(Source::id)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            rows.len()
        );
        let choices = root.join(format!("{route}-choices.json"));
        assert!(
            choices.is_file(),
            "Provide independent, reviewed binding choices"
        );
        let chosen: std::collections::BTreeMap<u64, String> =
            serde_json::from_slice(&std::fs::read(choices).unwrap()).unwrap();
        let mut book = Book::default();
        for (h, block) in &chosen {
            let idx = rows.iter().position(|s| s.handle == *h).unwrap();
            let t = ts.iter().find(|t| t.block == *block).unwrap();
            let p = book
                .preview(
                    &rows,
                    idx,
                    Scope::One,
                    Some(Choice::Bound(t.clone())),
                    "工程核对".into(),
                )
                .unwrap();
            book.apply(&rows, &p).unwrap();
            let s = &rows[idx];
            assert_eq!(issue(s, book.get(s).unwrap(), &lib, &ts), None);
        }
        assert!(!chosen.is_empty());
        let mut mapped = doc.clone();
        let changed = materialize(&mut mapped, &input, &rows, &book, &lib).unwrap();
        assert_eq!(changed.len(), chosen.len());
        for h in changed {
            let d = bound(&mapped, h.value()).unwrap();
            let Choice::Bound(target) = d.choice else {
                panic!("expected binding")
            };
            assert_eq!(&target.block, &chosen[&h.value()]);
            let src = rows.iter().find(|s| s.handle == h.value()).unwrap();
            let owner = crate::pid::persist::PidAuthor::load(&mapped, h).unwrap();
            assert_eq!(owner.tag, src.tag);
            assert_eq!(owner.type_code, target.kind);
            if target.block.ends_with("_transmitter") {
                let props: serde_json::Value = serde_json::from_str(&owner.props).unwrap();
                assert!(props["_symbol_path"]
                    .as_str()
                    .unwrap()
                    .ends_with("Transmitter.sym"));
            }
        }
        let out = root
            .join(route)
            .join(format!("mapped-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let opts = cv::ConvertOptions {
            seed_pid_path: Some(root.join("template.pid").to_string_lossy().into_owned()),
            verify_plot_pdf: true,
            ..Default::default()
        };
        let mut checks = cv::SheetChecks::default();
        let receipt = cv::export_checked_document(
            &mapped,
            "sheet",
            &out,
            &opts,
            true,
            true,
            true,
            &mut checks,
            None,
        )
        .unwrap();
        assert!(receipt.strict_checked && receipt.pid_written && receipt.plot_checked);
        assert_eq!(receipt.files.len(), 5);
        let converted =
            crate::io::pid::load_pid(&out.join("sheet.pid")).expect("read native output");
        drop(converted);
        let data = std::fs::read_to_string(out.join("sheet_Data.xml")).unwrap();
        for s in rows.iter().filter(|s| chosen.contains_key(&s.handle)) {
            assert!(
                !s.tag.is_empty() && data.contains(&s.tag),
                "missing mapped tag in export"
            );
        }
        assert_eq!(hash, crate::io::recovery::sha256_file(&input).unwrap());
        println!(
            "{route} bound={} files={} items={} relations={}",
            chosen.len(),
            receipt.files.len(),
            receipt.report.total_items_written,
            receipt.report.total_relations_written
        );
    }
}

#[test]
fn tag_function_beats_default_export_graphic() {
    let lib = SymbolLibrary::builtin();
    let ts = targets(&lib);
    for (tag, suffix) in [
        ("PT-201A", "transmitter"),
        ("TT-1", "transmitter"),
        ("PI-2", "indicator"),
        ("LIC-11", "controller"),
    ] {
        let mut s = instance("a.dwg", 3);
        s.name = "circle r=4".into();
        s.family = "bubble".into();
        s.symbol = "Generic Indicator.sym".into();
        s.class = "PIDInstrument".into();
        s.tag = tag.into();
        s.known = true;
        let list = recommend(&s, &lib, &ts, "");
        assert_eq!(status(&s, None, &lib, &ts), "待确认");
        assert!(list[0].target.block.ends_with(suffix), "{tag}: {list:?}");
        assert!(list
            .iter()
            .filter(|c| c.target.kind == "INSTRUMENT" && !c.target.block.ends_with(suffix))
            .all(|c| c.conflict.is_some()));
    }
}

#[test]
fn mapping_project_rules_are_isolated_and_checked_before_reuse() {
    let lib = SymbolLibrary::builtin();
    let catalogue = targets(&lib);
    let target = catalogue
        .iter()
        .find(|t| t.kind == "VALVE_GATE")
        .unwrap()
        .clone();
    let mut item = instance("current.dwg", 42);
    let mut file = File::default();
    file.rules.insert(item.group(), target.clone());
    let rows = std::slice::from_ref(&item);
    assert_eq!(
        reusable_rules(rows, &file, &lib, &catalogue),
        vec![(item.group(), target)]
    );
    assert!(reusable_rules(rows, &File::default(), &lib, &catalogue).is_empty());
    assert!(reusable_rules(rows, &file, &lib, &[]).is_empty());
    file.rules
        .get_mut(&item.group())
        .unwrap()
        .revision
        .push('a');
    assert!(reusable_rules(rows, &file, &lib, &catalogue).is_empty());
    item.ignored = true;
    let mut book = Book::default();
    let p = book
        .preview(
            std::slice::from_ref(&item),
            0,
            Scope::One,
            None,
            String::new(),
        )
        .unwrap();
    book.apply(std::slice::from_ref(&item), &p).unwrap();
    assert_eq!(status(&item, book.get(&item), &lib, &catalogue), "待复核");
    assert!(issue(&item, book.get(&item).unwrap(), &lib, &catalogue).is_some());
}

#[test]
#[ignore = "requires an authorised reference pair and the generated project catalogue"]
fn library_real_mapping() {
    let root = std::path::PathBuf::from(std::env::var_os("AUTOPID_MAPPING_CASE").unwrap());
    let path = std::path::PathBuf::from(std::env::var_os("PID_TEST_CATALOGUE").unwrap());
    let lib = crate::pid::engineering::load(&std::fs::read_to_string(path).unwrap()).unwrap();
    let ts = targets(&lib);
    let mut counts = vec![];
    for route in ["dwg", "dxf"] {
        let input = root.join(route).join(format!("sheet.{route}"));
        let hash = crate::io::recovery::sha256_file(&input).unwrap();
        let mut doc = crate::io::load_file(&input).unwrap();
        let rows = scan(&doc, &input, &hash);
        let mut book = Book::default();
        let mut found = 0;
        let mut instruments = 0;
        let reviewed: std::collections::BTreeMap<u64, String> = serde_json::from_slice(
            &std::fs::read(root.join(format!("{route}-choices.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(reviewed.len(), 4);
        let mut inventory = Vec::new();
        for (idx, s) in rows.iter().enumerate() {
            let candidates = recommend(s, &lib, &ts, "");
            let matches: Vec<_> = candidates
                .iter()
                .filter(|c| c.target.block.starts_with("PID_REF_"))
                .collect();
            inventory.push(serde_json::json!({"handle":s.handle,"family":s.family,"name":s.name,
                "tag":s.tag,"path":s.symbol,"variant":s.variant,"class":s.class,"ports":s.ports.len(),
                "nominal":s.nominal,"candidates":matches.iter().map(|c|(&c.target.title,&c.conflict)).collect::<Vec<_>>()}));
            if matches.len() != 1
                || matches[0].conflict.is_some()
                || !(matches[0].target.kind == "VALVE_BALL" || reviewed.contains_key(&s.handle))
            {
                continue;
            }
            let c = matches[0];
            if let Some(previous) = reviewed.get(&s.handle) {
                assert!(previous.ends_with("_transmitter"));
                assert_eq!(c.target.kind, "INSTRUMENT");
                let entry = lib.reference(&c.target.block).unwrap();
                let suffix = if s.tag.starts_with("PT") {
                    "PT-Pressure Transmitter.sym"
                } else {
                    assert!(s.tag.starts_with("TT"));
                    "TT-Temperature Transmitter.sym"
                };
                assert!(entry.path.ends_with(suffix));
                instruments += 1;
            } else {
                assert_eq!(s.family, "ball-valve");
                assert!(s.tag.starts_with("BV"));
            }
            let preview = book
                .preview(
                    &rows,
                    idx,
                    Scope::One,
                    Some(Choice::Bound(c.target.clone())),
                    "核对来源".into(),
                )
                .unwrap();
            book.apply(&rows, &preview).unwrap();
            assert_eq!(issue(s, book.get(s).unwrap(), &lib, &ts), None);
            found += 1;
        }
        std::fs::write(
            root.join(format!("{route}-catalogue.json")),
            serde_json::to_vec_pretty(&inventory).unwrap(),
        )
        .unwrap();
        let changed = materialize(&mut doc, &input, &rows, &book, &lib).unwrap();
        assert_eq!(changed.len(), found);
        for h in changed {
            let d = bound(&doc, h.value()).unwrap();
            let Choice::Bound(t) = d.choice else {
                panic!("missing target")
            };
            assert!(matches!(t.kind.as_str(), "VALVE_BALL" | "INSTRUMENT"));
            let auth = crate::pid::persist::PidAuthor::load(&doc, h).unwrap();
            let props: serde_json::Value = serde_json::from_str(&auth.props).unwrap();
            assert_eq!(
                props["_symbol_path"].as_str().unwrap().replace('\\', "/"),
                lib.reference(&t.block).unwrap().path
            );
            assert!(lib.symbol(&t.block).is_none());
        }
        assert_eq!(instruments, 4);
        println!(
            "{route} sources={} ball_bindings={} transmitters={instruments}",
            rows.len(),
            found - instruments
        );
        let output = root
            .join(route)
            .join(format!("checked-{}", std::process::id()));
        std::fs::create_dir_all(&output).unwrap();
        let opts = crate::io::pid_convert::ConvertOptions {
            seed_pid_path: Some(root.join("template.pid").to_string_lossy().into_owned()),
            verify_plot_pdf: true,
            ..Default::default()
        };
        let receipt = crate::io::pid_convert::export_checked_document(
            &doc,
            "sheet",
            &output,
            &opts,
            true,
            true,
            true,
            &mut crate::io::pid_convert::SheetChecks::default(),
            None,
        )
        .unwrap();
        assert!(receipt.strict_checked && receipt.pid_written && receipt.plot_checked);
        assert_eq!(receipt.files.len(), 5);
        let _doc = crate::io::pid::load_pid(&output.join("sheet.pid")).unwrap();
        let data = std::fs::read_to_string(output.join("sheet_Data.xml")).unwrap();
        for s in rows.iter().filter(|s| book.get(s).is_some()) {
            assert!(
                !s.tag.is_empty() && data.contains(&s.tag),
                "mapped object absent from export"
            );
        }
        assert_eq!(hash, crate::io::recovery::sha256_file(&input).unwrap());
        counts.push(found);
    }
    assert_eq!(counts, vec![12, 12]);
}

#[test]
fn project_library_transmitter_selection_is_scoped_to_instrument_bubbles() {
    let mut s = instance("a.dwg", 1);
    s.symbol = "PG-Pressure Gauge.sym".into();
    s.class = "PIDInstrument".into();
    s.family = "bubble".into();
    s.tag = "PT-200".into();
    assert!(reference_path(&s).ends_with("PT-Pressure Transmitter.sym"));
    s.tag = "TT-3".into();
    assert!(reference_path(&s).ends_with("TT-Temperature Transmitter.sym"));
    s.tag = "PI-4".into();
    assert_eq!(reference_path(&s), s.symbol);
    s.tag = "PT-200".into();
    s.family = "valve".into();
    assert_eq!(reference_path(&s), s.symbol);
}

#[cfg(test)]
mod issue_278_regression {
    #[test]
    fn xf00_exclude_restore_is_text_only() {
        use document::{
            entities::{Insert, Leader, Text},
            types::Vector3,
            Document, EntityType,
        };
        let mut doc = Document::new();
        let mut valve = Insert::new("GATE VALVE TYPE 2", Vector3::new(100., 100., 0.));
        valve.common.layer = "11".into();
        doc.add_entity(EntityType::Insert(valve)).unwrap();
        let mut text = Text::with_value("XF00", Vector3::new(100., 104., 0.)).with_height(2.);
        text.common.layer = "11".into();
        let h = doc.add_entity(EntityType::Text(text)).unwrap();
        let l = Leader {
            annotation_handle: h,
            ..Leader::default()
        };
        let a = doc.add_entity(EntityType::Leader(l)).unwrap();
        let path = Path::new("fixture.dxf");
        let rows = review_scan(&doc, path, "V1");
        let idx = rows
            .iter()
            .position(|s| s.is_text() && s.name == "XF00")
            .expect("text-only");
        let note = &rows[idx];
        assert!(note.focus_handles().contains(&a.value()));
        let body = rows
            .iter()
            .find(|s| s.is_review_valve())
            .expect("missing gate");
        assert!(body.tag.is_empty() && body.valve_hold.is_some());
        let mut b = Book::default();
        let action = Some(Choice::Ignore("非位号".into()));
        assert!(b
            .preview(&rows, idx, Scope::Batch, action.clone(), String::new())
            .is_err());
        assert!(b
            .preview(
                &rows,
                idx,
                Scope::One,
                Some(Choice::Bound(Target::default())),
                String::new()
            )
            .is_err());
        let p = b
            .preview(&rows, idx, Scope::One, action, String::new())
            .unwrap();
        b.apply(&rows, &p).unwrap();
        let mut restored: Book = serde_json::from_slice(&serde_json::to_vec(&b).unwrap()).unwrap();
        let lib = SymbolLibrary::builtin();
        assert_eq!(restored.review_status(note, &lib, &[]), "已排除");
        assert!(materialize(&mut doc, path, &rows, &restored, &lib)
            .unwrap()
            .is_empty());
        assert!(restored.get(body).is_none());
        let p = restored
            .preview(&rows, idx, Scope::One, None, String::new())
            .unwrap();
        restored.apply(&rows, &p).unwrap();
        assert_eq!(restored.review_status(note, &lib, &[]), "待复核");
        assert!(matches!(doc.get_entity(h),Some(EntityType::Text(t)) if t.value=="XF00"));
        assert!(crate::pid::persist::PidAuthor::load(&doc, h).is_none());
        assert!(note.text_matches(&doc));
        if let Some(EntityType::Text(t)) = doc.get_entity_mut(h) {
            t.value = "XF01".into();
        }
        assert!(!note.text_matches(&doc));
    }

    #[test]
    fn embedded_decision_requires_current_members_and_provenance() {
        use crate::pid::persist::PidAuthor;
        use document::{entities::Insert, types::Vector3, Document, EntityType};
        let mut doc = Document::new();
        let h = doc
            .add_entity(EntityType::Insert(Insert::new(
                "BALL VALVE TYPE 2",
                Vector3::ZERO,
            )))
            .unwrap();
        let mut s = valve(h.value());
        let mut owner = PidAuthor::new("VALVE_BALL", &s.tag);
        let d = Decision {
            choice: Choice::Bound(Target::default()),
            group: s.group(),
            reason: "人工".into(),
            exception: true,
        };
        owner.props = serde_json::json!({"_legend_mapping":d}).to_string();
        owner.store(&mut doc, h);
        let mut b = Book::default();
        b.import_binding(&doc, &s);
        assert!(b.get(&s).is_none() && b.stale_reason(&s).is_some());
        owner.props =
            serde_json::json!({"_legend_mapping":d,"_legend_source":ReviewStamp::new(&s)})
                .to_string();
        owner.store(&mut doc, h);
        let mut b = Book::default();
        b.import_binding(&doc, &s);
        assert_eq!(b.get(&s), Some(&d));
        s.members.push(987);
        let mut b = Book::default();
        b.import_binding(&doc, &s);
        assert!(b.get(&s).is_none() && b.stale_reason(&s).is_some());
        assert!(!binding_matches(&doc, &s, &d));
    }

    #[test]
    #[ignore = "Requires authorized, frozen SQ1 DWG and DXF. Read only."]
    fn read_only_pilot_pair() {
        let mut totals = Vec::new();
        for (format, key) in [("dwg", "PID_278_SQ1_DWG"), ("dxf", "PID_278_SQ1_DXF")] {
            let path = std::path::PathBuf::from(std::env::var_os(key).unwrap());
            let hash = crate::io::recovery::sha256_file(&path).unwrap();
            let doc = crate::io::load_file(&path).unwrap();
            let rows = review_scan(&doc, &path, &hash);
            assert_eq!(rows.len(), 51);
            let mut paired = 0;
            let mut globe = 0;
            let mut ball = 0;
            let mut other = 0;
            let mut view_holds = 0;
            let mut balls = 0;
            let mut ids = std::collections::BTreeSet::new();
            for (i, s) in rows.iter().enumerate() {
                let Some(v) = &s.review else { continue };
                assert!(ids.insert(s.id()));
                assert!(s.valve_hold.is_none() && v.row.state == ValveState::Paired);
                assert!(
                    !s.tag.is_empty()
                        && !s.labels.is_empty()
                        && v.row.text == s.labels
                        && v.row.raw.len() == s.labels.len()
                );
                assert_eq!(s.members.len(), v.row.body.len());
                assert!(v.row.views.len() == 2 && v.row.views.iter().all(|v| v.variant_supported));
                paired += 1;
                balls += usize::from(s.family == "ball-valve");
                if s.needs_view_review() {
                    view_holds += 1;
                    let bind = Some(Choice::Bound(Target::default()));
                    assert!(Book::default()
                        .preview(&rows, i, Scope::Batch, bind.clone(), "整组".into())
                        .is_err());
                    assert!(Book::default()
                        .preview(&rows, i, Scope::One, bind, String::new())
                        .is_err());
                }
                match (s.family.as_str(), v.row.axis_deg, v.row.opposed_faces) {
                    ("globe-valve", Some(90), true) => globe += 1,
                    ("ball-valve", Some(0), false) => ball += 1,
                    _ => other += 1,
                }
                let mut b = Book::default();
                let p = b
                    .preview(
                        &rows,
                        i,
                        Scope::One,
                        Some(Choice::Missing {
                            intent: "选型待核".into(),
                            reason: "仅审阅验证".into(),
                        }),
                        String::new(),
                    )
                    .unwrap();
                b.apply(&rows, &p).unwrap();
                assert_eq!(b.items.len(), 1);
                let mut changed = s.clone();
                changed.members.push(u64::MAX);
                assert!(b.get(&changed).is_none());
                assert!(b.stale_reason(&changed).is_some());
            }
            let instruments = rows
                .iter()
                .filter(|s| {
                    s.family == "bubble" && (s.tag.starts_with("PT") || s.tag.starts_with("TT"))
                })
                .count();
            println!("SQ1 {format} sources={} paired={paired} vertical_globe={globe} horizontal_ball={ball} controls={other} instruments={instruments}",rows.len());
            assert_eq!((paired, globe, ball, other, instruments), (12, 3, 1, 8, 4));
            assert_eq!((balls, view_holds), (8, 4));
            for (prefix, n) in [("PT", 3), ("TT", 1)] {
                assert_eq!(
                    rows.iter()
                        .filter(|s| s.family == "bubble" && s.tag.starts_with(prefix))
                        .count(),
                    n
                );
            }
            assert_eq!(hash, crate::io::recovery::sha256_file(&path).unwrap());
            totals.push((paired, globe, ball, other, instruments));
        }
        assert_eq!(totals[0], totals[1]);
    }

    use super::*;

    /// Replay only the changed drawings and one text-only counterexample from the
    /// frozen recognition handoff. No drawings, project data or files are modified.
    #[test]
    #[ignore = "Requires the approved #285 batch B control and P1/P2 records"]
    fn replay_changed_members_and_holds() {
        use std::collections::{BTreeMap, BTreeSet};
        let root = std::path::PathBuf::from(std::env::var_os("PID_278_BATCH").unwrap());
        let csv = include_str!("../../../../docs/handoff/issue-285/batch-b.csv");
        let mut by_format = Vec::new();
        for fmt in ["dwg", "dxf"] {
            let mut counts = [0usize; 7];
            for line in csv.lines().skip(1) {
                let cells: Vec<_> = line.split(',').collect();
                let n = |i: usize| cells[i].parse::<usize>().unwrap();
                if n(4) == 0 && n(3) == 0 && cells[0] != "F02-S003" {
                    continue;
                }
                let input = |part: &str| {
                    let file = root.join(part).join(fmt).join(format!("{}.json", cells[0]));
                    std::fs::read(file).expect("missing handoff record")
                };
                let from = |bytes: &[u8]| {
                    let value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
                    let mut rows = BTreeMap::new();
                    for mut data in value["sources"].as_array().unwrap().iter().cloned() {
                        // The published probe deliberately omits large runtime geometry.
                        for key in ["context", "ink"] {
                            data[key] = serde_json::json!([])
                        }
                        data["path"] = serde_json::json!(format!("{}.{fmt}", cells[0]));
                        if data.get("shape").is_none() {
                            data["shape"] = serde_json::json!("")
                        }
                        let row: Source = serde_json::from_value(data).expect("source schema");
                        assert!(!row.hash.is_empty());
                        assert!(rows.insert(row.handle, row).is_none());
                    }
                    let mut seen = BTreeSet::new();
                    let mut result = Vec::new();
                    for record in value["valve_review"].as_array().unwrap() {
                        let Some(h) = record["body"].get(0).and_then(|v| v.as_u64()) else {
                            continue;
                        };
                        let row = rows.remove(&h).unwrap();
                        assert!(seen.insert(h));
                        assert_eq!(row.valve_hold.is_some(), record["state"] != "paired");
                        assert_eq!(
                            row.members.iter().copied().collect::<BTreeSet<_>>(),
                            serde_json::from_value::<BTreeSet<u64>>(record["body"].clone())
                                .unwrap()
                        );
                        result.push(row)
                    }
                    result.sort_by_key(|s| s.handle);
                    result
                };
                let old = from(&input("ctl"));
                let bytes = input("P1");
                assert!(bytes == input("P2"));
                let current = from(&bytes);
                assert_eq!(old.len(), n(1));
                assert_eq!(current.len(), old.len());
                let mut changed = 0;
                let mut extra = 0;
                let mut held = 0;
                let mut keep = 0;
                for (a, b) in old.iter().zip(&current) {
                    assert_eq!(a.handle, b.handle);
                    assert!(a.hash == b.hash && a.labels == b.labels && a.tag == b.tag);
                    let mut book = Book::default();
                    let decision = Some(Choice::Missing {
                        intent: "阀门".into(),
                        reason: "原审阅决定模拟".into(),
                    });
                    let prior = std::slice::from_ref(a);
                    let now = std::slice::from_ref(b);
                    let first = book
                        .preview(prior, 0, Scope::One, decision, String::new())
                        .unwrap();
                    book.apply(prior, &first).unwrap();
                    let saved = serde_json::to_vec(&book).unwrap();
                    let reopened: Book = serde_json::from_slice(&saved).unwrap();
                    if a.members != b.members {
                        changed += 1;
                        assert!(a.members.iter().all(|h| b.members.contains(h)));
                        extra += b.members.len() - a.members.len();
                        assert_ne!(a.id(), b.id());
                        assert!(reopened.get(b).is_none());
                        assert_eq!(reopened.stale_reason(b), Some("图形成员已变化"));
                        let outdated = book
                            .preview(prior, 0, Scope::One, None, String::new())
                            .unwrap();
                        assert!(book.apply(now, &outdated).is_err());
                        assert_eq!(book, reopened);
                        assert!(book
                            .preview(now, 0, Scope::Sheet, None, String::new())
                            .is_err());
                    } else if a.valve_hold.is_none() && b.valve_hold.is_some() {
                        held += 1;
                        assert!(book
                            .preview(
                                now,
                                0,
                                Scope::One,
                                Some(Choice::Bound(Target::default())),
                                String::new()
                            )
                            .is_err());
                    } else {
                        assert!(reopened.get(b).is_some());
                        keep += 1;
                    }
                }
                assert_eq!(changed, n(4));
                assert_eq!(extra, n(5));
                assert_eq!(
                    current.iter().filter(|s| s.valve_hold.is_some()).count(),
                    n(7)
                );
                let all_new = old
                    .iter()
                    .zip(&current)
                    .filter(|(a, b)| a.valve_hold.is_none() && b.valve_hold.is_some())
                    .count();
                assert_eq!(all_new, n(3));
                counts[0] += 1;
                counts[1] += changed;
                counts[2] += extra;
                counts[3] += all_new;
                counts[4] += keep;
                counts[5] += held;
                counts[6] += current.len();
            }
            println!("B278 {fmt} checked={} member_changes={} extra={} new_holds={} stable_controls={} hold_only={} bodies={}",counts[0],counts[1],counts[2],counts[3],counts[4],counts[5],counts[6]);
            assert_eq!(&counts[..4], &[49, 177, 384, 100]);
            assert_eq!(counts[1] + counts[4] + counts[5], counts[6]);
            by_format.push(counts);
        }
        assert_eq!(by_format[0], by_format[1]);
    }

    #[test]
    fn stale_selection_cannot_drive_a_group_and_protected_identity_is_rechecked() {
        let mut rows = vec![valve(1), valve(2), valve(3)];
        let mut book = Book::default();
        let act = Some(Choice::Missing {
            intent: "待审".into(),
            reason: "未装库".into(),
        });
        let one = book
            .preview(&rows, 1, Scope::One, act.clone(), String::new())
            .unwrap();
        book.apply(&rows, &one).unwrap();
        rows[1].members.push(71);
        assert!(book
            .preview(&rows, 1, Scope::Batch, act.clone(), String::new())
            .is_err());
        let group = book
            .preview(&rows, 0, Scope::Batch, act, String::new())
            .unwrap();
        assert_eq!(group.affected, vec![0, 2]);
        assert_eq!(group.protected, 1);
        rows[1].members.push(72);
        let before = book.clone();
        assert!(book.apply(&rows, &group).is_err());
        assert_eq!(before, book);
    }

    #[test]
    fn legacy_valve_choice_without_provenance_requires_explicit_recheck() {
        let s = valve(1);
        let mut saved = serde_json::json!({"revision":2,"items":{}});
        let d = Decision {
            group: s.group(),
            choice: Choice::Ignore("旧示意图".into()),
            exception: true,
            reason: String::new(),
        };
        saved["items"][s.id()] = serde_json::json!(d);
        let mut old: Book = serde_json::from_value(saved).unwrap();
        assert!(old.stale_reason(&s).is_some());
        assert!(old.get(&s).is_none());
        let r = std::slice::from_ref(&s);
        let p = old.preview(r, 0, Scope::One, None, String::new()).unwrap();
        old.apply(r, &p).unwrap();
        assert!(old.get(&s).is_none() && old.stale_reason(&s).is_none());
    }

    fn valve(h: u64) -> Source {
        Source {
            path: "r3.dwg".into(),
            hash: "base".into(),
            handle: h,
            members: vec![h],
            labels: vec![h + 50],
            tag: format!("BV1234{h}A"),
            family: "ball-valve".into(),
            class: "PIDPipingComponent".into(),
            known: true,
            ..Default::default()
        }
    }

    #[test]
    fn view_support_change_invalidates_preview_and_saved_choice() {
        use document::{entities::Insert, types::Vector3, Document, EntityType};
        let mut doc = Document::new();
        let mut gate = Insert::new("GATE VALVE TYPE 2", Vector3::new(100., 100., 0.));
        gate.common.layer = "11".into();
        doc.add_entity(EntityType::Insert(gate)).unwrap();
        let mut rows = review_scan(&doc, Path::new("gate.dxf"), "V1");
        let i = rows.iter().position(Source::is_review_valve).unwrap();
        let mut book = Book::default();
        let action = Some(Choice::Missing {
            intent: "闸阀".into(),
            reason: "核实项目视图".into(),
        });
        let p = book
            .preview(&rows, i, Scope::One, action, String::new())
            .unwrap();
        book.apply(&rows, &p).unwrap();
        let pending = book
            .preview(&rows, i, Scope::One, None, String::new())
            .unwrap();
        let prior = book.clone();
        let view = &mut rows[i].review.as_mut().unwrap().row.views[1];
        view.variant_supported = !view.variant_supported;
        assert!(book.apply(&rows, &pending).is_err());
        assert_eq!(book, prior);
        assert!(book.get(&rows[i]).is_none());
        assert_eq!(
            book.stale_reason(&rows[i]),
            Some("文字归属或选型证据已变化")
        );
    }

    #[test]
    fn preview_rechecks_text_ownership_even_when_body_is_unchanged() {
        let mut all = vec![valve(1)];
        let mut book = Book::default();
        let p = book
            .preview(
                &all,
                0,
                Scope::One,
                Some(Choice::Bound(Target::default())),
                String::new(),
            )
            .unwrap();
        all[0].labels = vec![72];
        assert!(book.apply(&all, &p).is_err());
        assert!(book.items.is_empty());
    }

    #[test]
    fn restore_does_not_clear_a_held_peer() {
        let mut all = vec![valve(1), valve(2)];
        let mut book = Book::default();
        let p = book
            .preview(
                &all,
                0,
                Scope::Sheet,
                Some(Choice::Missing {
                    intent: "球阀".into(),
                    reason: "待补".into(),
                }),
                String::new(),
            )
            .unwrap();
        book.apply(&all, &p).unwrap();
        all[1].valve_hold = Some("文字争用".into());
        let p = book
            .preview(&all, 0, Scope::Sheet, None, String::new())
            .unwrap();
        assert_eq!(p.affected, vec![0]);
        assert_eq!(p.protected, 1);
        book.apply(&all, &p).unwrap();
        assert!(book.get(&all[1]).is_some());
    }

    #[test]
    fn new_members_cannot_inherit_same_handle_or_same_position() {
        let mut all = vec![valve(1), valve(2)];
        let mut book = Book::default();
        let p = book
            .preview(
                &all,
                0,
                Scope::Sheet,
                Some(Choice::Bound(Target::default())),
                String::new(),
            )
            .unwrap();
        book.apply(&all, &p).unwrap();
        let before = book.clone();
        let p = book
            .preview(&all, 0, Scope::Sheet, None, String::new())
            .unwrap();
        all[1].members.extend([60, 61]);
        assert!(book.apply(&all, &p).is_err());
        assert_eq!(book, before);
        assert!(book.get(&all[1]).is_none());
        let next = book
            .preview(
                &all,
                0,
                Scope::Sheet,
                Some(Choice::Bound(Target::default())),
                String::new(),
            )
            .unwrap();
        assert_eq!(next.affected, vec![0]);
        assert_eq!(next.protected, 1);
    }
}
