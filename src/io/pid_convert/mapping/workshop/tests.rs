use super::*;
use crate::pid::engineering::Catalogue;
use std::sync::Arc;

fn sample(rev: &str) -> (SymbolLibrary, Target, Pin) {
    let mut lib = SymbolLibrary::builtin();
    lib.engineering = Some(Arc::new(Catalogue {
        standard: lib.current_standard().into(),
        revision: digest(rev),
        entries: BTreeMap::new(),
        aliases: BTreeMap::new(),
        types: engineering::project_types().unwrap(),
    }));
    let t = targets(&lib)
        .into_iter()
        .find(|t| t.kind == "PUMP")
        .unwrap();
    let pin = catalogue_pin(&lib).unwrap();
    (lib, t, pin)
}

fn fixture() -> (Vec<Source>, Book, Workshop, String) {
    let rows: Vec<_> = (1..=5)
        .map(|h| Source {
            path: "project/a.dxf".into(),
            hash: digest("a"),
            handle: h,
            members: vec![h],
            name: "pump".into(),
            family: "PUMP".into(),
            tag: format!("P-{h}"),
            class: "PIDMechanicalEquipment".into(),
            known: true,
            shape: "pump".into(),
            ports: vec![(-14., 0.), (14., 0.)],
            ..Default::default()
        })
        .collect();
    let mut book = Book::default();
    let preview = book
        .preview(
            &rows,
            0,
            Scope::Sheet,
            Some(Choice::Missing {
                intent: "泵".into(),
                reason: "项目库缺件".into(),
            }),
            String::new(),
        )
        .unwrap();
    book.apply(&rows, &preview).unwrap();
    book.items.get_mut(&rows[3].id()).unwrap().exception = true;
    book.items.get_mut(&rows[4].id()).unwrap().choice = Choice::ReviewAgain;
    let mut queue = Workshop::default();
    let empty = SymbolLibrary::load(r#"{"standard":"empty","categories":[],"symbol_type_map":[]}"#)
        .unwrap();
    let id = queue
        .collect(&rows, &book, 0, "PUMP", &empty, None)
        .unwrap();
    let mut reversed = rows.clone();
    reversed.reverse();
    assert_eq!(
        id,
        queue
            .collect(&reversed, &book, 4, "PUMP", &empty, None)
            .unwrap()
    );
    assert_eq!(queue.requests().len(), 1);
    assert_eq!(queue.requests()[&id].instances().len(), 3);
    (rows, book, queue, id)
}

#[test]
fn classification_keeps_tag_conflict_and_protection_separate() {
    let (mut rows, book, _, _) = fixture();
    let lib = SymbolLibrary::builtin();
    assert_eq!(
        classify(&rows, 0, &book, &lib, "PUMP", false),
        Finding::ReadOnly
    );
    assert_eq!(
        classify(&rows, 0, &book, &lib, "PUMP", true),
        Finding::Available
    );
    assert_eq!(
        classify(&rows, 0, &book, &lib, "INSTRUMENT", true),
        Finding::WrongType
    );
    assert_eq!(
        classify(&rows, 3, &book, &lib, "PUMP", true),
        Finding::Protected
    );
    rows[0].valve_hold = Some("争用".into());
    assert_eq!(
        classify(&rows, 0, &book, &lib, "PUMP", true),
        Finding::Ambiguous
    );
    rows[1].tag.clear();
    let mut updated = book.clone();
    updated.items.get_mut(&rows[1].id()).unwrap().group = rows[1].group();
    assert_eq!(
        classify(&rows, 1, &updated, &lib, "PUMP", true),
        Finding::MissingTag
    );
}

#[test]
fn returned_revision_requires_new_review_and_exact_selection() {
    let (rows, mut book, mut q, id) = fixture();
    let (old, t, old_pin) = sample("old");
    let (new, new_t, pin) = sample("new");
    let ids = q.requests()[&id].instances().keys().cloned().collect();
    q.submit(&id, &old, &t, "maker", "初稿").unwrap();
    assert!(q.plan(&id, &rows, &book, &ids, &old, &old_pin).is_err());
    q.review(&id, 1, Action::Return, "reviewer", "修订")
        .unwrap();
    assert!(q.submit(&id, &old, &t, "maker", "原版").is_err());
    q.submit(&id, &new, &new_t, "maker", "修订版").unwrap();
    assert!(q
        .review(&id, 1, Action::Approve, "reviewer", "过期")
        .is_err());
    q.review(
        &id,
        3,
        Action::Approve,
        "reviewer",
        "核对几何、类型、连接点及范围",
    )
    .unwrap();
    assert!(q.plan(&id, &rows, &book, &ids, &new, &old_pin).is_err());
    assert!(q.plan(&id, &rows, &book, &ids, &old, &pin).is_err());
    let saved = serde_json::to_vec(&q).unwrap();
    let q: Workshop = serde_json::from_slice(&saved).unwrap();
    q.validate(Path::new("project")).unwrap();
    assert!(q.validate(Path::new("another")).is_err());
    let before = book.clone();
    let plan = q.plan(&id, &rows, &book, &ids, &new, &pin).unwrap();
    assert_eq!(plan.affected(), [0, 1, 2]);
    assert_eq!(book, before);
    assert!(q.confirm(&rows, &mut book, &plan, &new, false).is_err());
    assert!(q.confirm(&rows, &mut book, &plan, &new, true).is_err());
    assert_eq!(book, before);
    let partial = BTreeSet::from([rows[1].id(), rows[2].id()]);
    let plan = q.plan(&id, &rows, &book, &partial, &new, &pin).unwrap();
    plan.apply(&rows, &mut book).unwrap();
    for i in [0, 3, 4] {
        assert_eq!(book.get(&rows[i]), before.get(&rows[i]));
    }
    assert!(plan.apply(&rows, &mut book).is_err());
    assert!(q.plan(&id, &rows, &book, &ids, &new, &pin).is_err());
    let mut stale = rows.clone();
    stale[0].hash = digest("old drawing");
    assert!(q.plan(&id, &stale, &before, &ids, &new, &pin).is_err());
    stale = rows.clone();
    stale[0].tag = "P-99".into();
    assert!(q.plan(&id, &stale, &before, &ids, &new, &pin).is_err());
}

#[test]
fn rejected_withdrawn_and_damaged_requests_never_rebind() {
    let (rows, book, mut q, id) = fixture();
    let (lib, t, pin) = sample("new");
    let mut wrong = t.clone();
    wrong.revision.push('0');
    assert!(q.submit(&id, &lib, &wrong, "maker", "错误版本").is_err());
    q.submit(&id, &lib, &t, "maker", "初稿").unwrap();
    let ids = q.requests()[&id].instances().keys().cloned().collect();
    let mut rejected = q.clone();
    rejected
        .review(&id, 1, Action::Reject, "reviewer", "不适用")
        .unwrap();
    assert!(rejected
        .review(&id, 2, Action::Approve, "reviewer", "覆盖")
        .is_err());
    assert!(rejected.plan(&id, &rows, &book, &ids, &lib, &pin).is_err());
    q.review(&id, 1, Action::Approve, "reviewer", "核实")
        .unwrap();
    q.review(&id, 2, Action::Withdraw, "maker", "撤回").unwrap();
    assert!(q.plan(&id, &rows, &book, &ids, &lib, &pin).is_err());
    q.0.get_mut(&id).unwrap().history.remove(0);
    assert!(q.validate(Path::new("project")).is_err());
}

#[test]
fn project_file_roundtrip_rejects_damage_and_stale_writer() {
    let (rows, book, queue, id) = fixture();
    let dir = std::env::temp_dir().join(format!("workshop-290-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("sheet.mapping.json");
    let mut data = File {
        book,
        ..File::default()
    };
    let mut request = queue.0[&id].clone();
    request.project = dir.clone();
    let mut instances = BTreeMap::new();
    for mut row in rows.into_iter().take(3) {
        row.path = dir.join("sheet.dxf");
        instances.insert(row.id(), Occurrence::capture(&row, "项目库缺件"));
    }
    request.instances = instances;
    let key = request.id().unwrap();
    data.workshop.0.insert(key.clone(), request);
    let mut file = Store::open(path.clone()).unwrap();
    let mut stale = file.clone();
    file.save(data.clone()).unwrap();
    assert!(stale.save(File::default()).is_err());
    let reopened = Store::open(path.clone()).unwrap();
    assert_eq!(reopened.data.workshop, data.workshop);
    let mut broken = data.clone();
    broken.workshop.0.get_mut(&key).unwrap().kind.clear();
    assert!(file.save(broken.clone()).is_err());
    assert_eq!(
        Store::open(path.clone()).unwrap().data.workshop,
        data.workshop
    );
    let bytes = serde_json::to_vec(&broken).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    assert!(Store::open(path.clone()).is_err());
    assert!(file.save(data).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn duplicate_and_divergent_imports_are_atomic() {
    let (_, _, mut queue, id) = fixture();
    let mut other = Workshop::default();
    let root = Path::new("project");
    assert!(other.import(root, &queue, false).is_err());
    assert_eq!(other.import(root, &queue, true), Ok(1));
    assert_eq!(other.import(root, &queue, true), Ok(0));
    let (lib, t, _) = sample("v2");
    queue.submit(&id, &lib, &t, "maker", "修订").unwrap();
    assert_eq!(other.import(root, &queue, true), Ok(1));
    other
        .review(&id, 1, Action::Withdraw, "maker", "撤回")
        .unwrap();
    let before = other.clone();
    queue
        .review(&id, 1, Action::Approve, "reviewer", "已核")
        .unwrap();
    assert!(other.import(root, &queue, true).is_err());
    assert_eq!(other, before);
}

#[test]
fn conflicts_and_invalid_geometry_block_handoff() {
    let (mut rows, book, mut queue, id) = fixture();
    let empty = SymbolLibrary::load(r#"{"standard":"empty"}"#).unwrap();
    rows[1].tag = rows[0].tag.clone();
    assert!(queue
        .collect(&rows, &book, 0, "PUMP", &empty, None)
        .is_err());
    let (mut lib, t, _) = sample("a");
    let mut def = lib.preview(&t.block).unwrap().clone();
    lib.engineering = None;
    def.ports.pop();
    lib.upsert_custom_symbol("equipment", def.clone(), &["PUMP"])
        .unwrap();
    lib.engineering = sample("b").0.engineering;
    let t = targets(&lib)
        .into_iter()
        .find(|t| t.kind == "PUMP")
        .unwrap();
    assert!(queue.submit(&id, &lib, &t, "maker", "少连接点").is_err());
    lib.engineering = None;
    def.geometry = vec![Geometry::Line {
        from: [0., 0.],
        to: [0., 0.],
    }];
    lib.upsert_custom_symbol("equipment", def, &["PUMP"])
        .unwrap();
    lib.engineering = sample("c").0.engineering;
    let t = targets(&lib)
        .into_iter()
        .find(|t| t.kind == "PUMP")
        .unwrap();
    assert!(inspect(&lib, &t).is_err());
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn project_selected_revision_rebinds_only_checked_rows_and_reopens() {
    use crate::pid::master_data;
    use std::fs;
    let (mut rows, _, _, _) = fixture();
    let dir = std::env::temp_dir().join(format!("workshop-project-290-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("sheet.dxf");
    fs::write(&path, "a").unwrap();
    let (lib, target, pin) = sample("project synthetic test");
    let mut project = serde_json::json!({"version":1,"master_data":master_data::defaults(&pin.standard).to_json()});
    let marker = dir.join(master_data::PROJECT_FILE);
    fs::write(&marker, project.to_string()).unwrap();
    let mut book = Book::default();
    for (i, s) in rows.iter_mut().enumerate() {
        s.path = path.clone();
        book.items.insert(
            s.id(),
            Decision {
                group: s.group(),
                choice: Choice::Missing {
                    intent: "泵".into(),
                    reason: "项目库缺件".into(),
                },
                exception: i >= 3,
                reason: String::new(),
            },
        );
    }
    let mut queue = Workshop::default();
    let empty = SymbolLibrary::load(r#"{"standard":"empty"}"#).unwrap();
    assert!(queue
        .request(&rows, &book, 0, "PUMP", &empty, false)
        .is_err());
    let id = queue
        .request(&rows, &book, 0, "PUMP", &empty, true)
        .unwrap();
    queue
        .submit(&id, &lib, &target, "synthetic-maker", "合成修订")
        .unwrap();
    queue
        .review(&id, 1, Action::Approve, "synthetic-review", "仅合成测试")
        .unwrap();
    let selected = BTreeSet::from([rows[1].id(), rows[2].id()]);
    assert!(queue.preview(&id, &rows, &book, &selected, &lib).is_err());
    // A synthetic pin and byte-for-byte catalogue fixture isolate #273's lock checks.
    // Real install and engineering approval remain separate acceptance steps.
    let folder = dir.join(".autopid-libraries");
    fs::create_dir(&folder).unwrap();
    let installed = folder.join(format!("{}.json", pin.revision));
    fs::write(&installed, "project synthetic test").unwrap();
    project["symbol_library"] = serde_json::json!(pin);
    fs::write(&marker, project.to_string()).unwrap();
    let original = book.clone();
    assert_eq!(
        queue.affected(&id, &rows, &book, &lib).unwrap(),
        vec![0, 1, 2]
    );
    let all: BTreeSet<_> = rows[..3].iter().map(Source::id).collect();
    let full = queue.preview(&id, &rows, &book, &all, &lib).unwrap();
    assert_eq!(full.affected(), [0, 1, 2]);
    assert_eq!(book, original);
    let mut applied = book.clone();
    queue
        .confirm(&rows, &mut applied, &full, &lib, true)
        .unwrap();
    assert_eq!(applied.revision, original.revision + 1);
    for s in &rows[..3] {
        assert!(
            matches!(applied.get(s),Some(Decision{choice:Choice::Bound(t),exception:false,..}) if t==&target)
        );
    }
    for s in &rows[3..] {
        assert_eq!(applied.get(s), original.get(s));
    }
    assert!(queue
        .affected(&id, &rows, &applied, &lib)
        .unwrap()
        .is_empty());
    assert!(queue
        .confirm(&rows, &mut applied, &full, &lib, true)
        .is_err());
    let mut held = book.clone();
    held.items.get_mut(&rows[1].id()).unwrap().exception = true;
    let before = held.clone();
    assert!(queue.confirm(&rows, &mut held, &full, &lib, true).is_err());
    assert_eq!(held, before);
    let mut changed = rows.clone();
    changed[4].tag = changed[0].tag.clone();
    assert!(queue
        .confirm(&changed, &mut book, &full, &lib, true)
        .is_err());
    assert_eq!(book, original);
    let plan = queue.preview(&id, &rows, &book, &selected, &lib).unwrap();
    assert_eq!(plan.affected(), [1, 2]);
    fs::write(&installed, "wrong").unwrap();
    assert!(queue.confirm(&rows, &mut book, &plan, &lib, true).is_err());
    fs::write(&installed, "project synthetic test").unwrap();
    fs::write(&path, "old").unwrap();
    assert!(queue.confirm(&rows, &mut book, &plan, &lib, true).is_err());
    fs::write(&path, "a").unwrap();
    // A distinct approved catalogue can have the same target and history length.
    // A preview for the original one must not be transferable to that approval.
    let (other_lib, other_target, other_pin) = sample("other project revision");
    assert_eq!(other_target, target);
    let mut fork = queue.clone();
    fork.0.get_mut(&id).unwrap().history.clear();
    fork.submit(&id, &other_lib, &other_target, "synthetic-maker", "异版")
        .unwrap();
    fork.review(&id, 1, Action::Approve, "synthetic-review", "仅合成测试")
        .unwrap();
    let other_path = folder.join(format!("{}.json", other_pin.revision));
    fs::write(&other_path, "other project revision").unwrap();
    project["symbol_library"] = serde_json::json!(other_pin);
    fs::write(&marker, project.to_string()).unwrap();
    assert!(fork
        .preview(&id, &rows, &book, &selected, &other_lib)
        .is_ok());
    assert!(fork
        .confirm(&rows, &mut book, &plan, &other_lib, true)
        .is_err());
    assert_eq!(book, original);
    project["symbol_library"] = serde_json::json!(pin);
    fs::write(&marker, project.to_string()).unwrap();
    fs::remove_file(other_path).unwrap();
    let mut revoked = queue.clone();
    revoked
        .review(&id, 2, Action::Withdraw, "synthetic-maker", "撤回")
        .unwrap();
    assert!(revoked
        .confirm(&rows, &mut book, &plan, &lib, true)
        .is_err());
    assert_eq!(book, original);
    queue.confirm(&rows, &mut book, &plan, &lib, true).unwrap();
    assert_eq!(queue.affected(&id, &rows, &book, &lib).unwrap(), vec![0]);
    for i in [0, 3, 4] {
        assert_eq!(book.get(&rows[i]), original.get(&rows[i]));
    }
    let file = path.with_extension("mapping.json");
    let mut store = Store::open(file.clone()).unwrap();
    store
        .save(File {
            book: book.clone(),
            history: vec![original.clone()],
            workshop: queue,
            ..File::default()
        })
        .unwrap();
    let mut reopened = Store::open(file.clone()).unwrap();
    assert_eq!(reopened.data.book, book);
    assert_eq!(
        reopened
            .data
            .workshop
            .affected(&id, &rows, &book, &lib)
            .unwrap(),
        vec![0]
    );
    let mut rollback = reopened.data.clone();
    rollback.book = rollback.history.pop().unwrap();
    reopened.save(rollback).unwrap();
    assert_eq!(Store::open(file.clone()).unwrap().data.book, original);
    for p in [file, path, marker, installed] {
        fs::remove_file(p).unwrap();
    }
    fs::remove_dir(folder).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn contested_sources_are_not_missing_even_without_a_valve_hold() {
    let (mut rows, book, mut queue, _) = fixture();
    let empty = SymbolLibrary::load(r#"{"standard":"empty"}"#).unwrap();
    rows.truncate(3);
    assert_eq!(
        classify(&rows, 0, &book, &empty, "PUMP", true),
        Finding::MissingPart
    );
    let second_tag = rows[1].tag.clone();
    rows[1].tag = rows[0].tag.clone();
    assert!(queue
        .collect(&rows, &book, 0, "PUMP", &empty, None)
        .is_err());
    assert_eq!(
        classify(&rows, 0, &book, &empty, "PUMP", true),
        Finding::Ambiguous
    );
    let csv = missing_csv(&rows, &book, &empty, &[]);
    assert_eq!(
        csv.lines().count(),
        2,
        "only the third item may be reported"
    );
    assert!(csv.contains("P-3"));
    rows[1].tag = second_tag;
    rows[0].labels = vec![17];
    rows[1].labels = vec![17];
    assert!(queue
        .collect(&rows, &book, 1, "PUMP", &empty, None)
        .is_err());
    assert_eq!(missing_csv(&rows, &book, &empty, &[]).lines().count(), 2);
    rows[1].path = "project/another.dxf".into();
    assert!(!conflicts(&rows).contains(&rows[0].id()));
}

#[test]
fn workshop_excludes_unresolved_valves_from_handoff() {
    let (mut rows, book, _, _) = fixture();
    let lib = SymbolLibrary::load(r#"{"standard":"empty"}"#).unwrap();
    rows.truncate(1);
    let s = &mut rows[0];
    s.valve_hold = Some("图形有歧义".into());
    assert_eq!(status(s, book.get(s), &lib, &[]), "待复核");
    assert_eq!(missing_csv(&rows, &book, &lib, &[]).lines().count(), 1);
    rows[0].valve_hold = None;
    rows[0].tag.clear();
    assert_eq!(missing_csv(&rows, &book, &lib, &[]).lines().count(), 1);
}

#[test]
fn existing_exact_block_under_another_title_does_not_create_a_part() {
    let (mut rows, mut book, mut queue, _) = fixture();
    let lib = SymbolLibrary::builtin();
    rows[0].name = "PID_SYM_equipment_pump".into();
    if let Choice::Missing { intent, .. } = &mut book.items.get_mut(&rows[0].id()).unwrap().choice {
        *intent = "泵的另一个名称".into();
    }
    assert_eq!(
        classify(&rows, 0, &book, &lib, "PUMP", true),
        Finding::Available
    );
    assert!(queue.collect(&rows, &book, 0, "PUMP", &lib, None).is_err());
    assert_eq!(queue.requests().len(), 1);
}
