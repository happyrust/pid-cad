//! Only synthetic project decisions. The missing production authority is
//! exercised separately through both public entry points and the UI command.
use super::identity::{Authority, Observation};
use super::*;
use crate::io::pid_convert::{
    delivery::Stage,
    delivery_identity::{
        Confirmation, Decision, Document as Previous, Evidence, Lineage, Refusal, Scope, Source,
    },
};
use std::cell::Cell;
use std::fs;

const SAMPLE: &str = "tests/fixtures/plot/page-setups-metric.dxf";
const LOCK: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const FRAME_A: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const FRAME_B: &str = "3333333333333333333333333333333333333333333333333333333333333333";
const OLD: &str = "4444444444444444444444444444444444444444444444444444444444444444";
// Frozen synthetic prior owners, never populated by reading staged files.
const UID_A: &str = "0551DA314F6CD5CB5E313CEA7C616304";
const UID_B: &str = "5EB0669220A0872D0FD226779A02193C";

fn options() -> PackageOptions {
    PackageOptions {
        convert: ConvertOptions {
            plant: "QA01".into(),
            ..Default::default()
        },
        strict_gate: true,
        ..Default::default()
    }
}

fn inputs<'a>(a: &'a Document, b: &'a Document) -> [PackageSheetInput<'a>; 2] {
    [
        PackageSheetInput {
            tab_index: 0,
            drawing_name: "alpha.dxf",
            document: a,
        },
        PackageSheetInput {
            tab_index: 1,
            drawing_name: "beta.dxf",
            document: b,
        },
    ]
}

struct Fixture<'a> {
    lock: Scope<'a>,
    history: &'a [Previous<'a>],
    valid: &'a [Confirmation<'a>],
    revoked: &'a [Confirmation<'a>],
    calls: Cell<usize>,
    change: &'a dyn Fn(usize) -> Fault,
}

#[derive(Clone, Copy)]
enum Fault {
    None,
    Missing,
    Empty,
    Forged,
    Version,
    Lock,
    Revoked,
    Alias,
}

impl Authority for Fixture<'_> {
    fn observe(
        &self,
        sheet: &PackageSheetInput<'_>,
        _: Option<&SourceGuard<'_>>,
    ) -> Result<Observation<'_>, Refusal> {
        let call = self.calls.get() + 1;
        self.calls.set(call);
        let mut live = self.lock;
        let mut current = live.roster[sheet.tab_index].current;
        let mut evidence = Some(Evidence {
            scope: live,
            history: self.history,
            confirmations: self.valid,
        });
        match (self.change)(call) {
            Fault::None => {}
            Fault::Missing => evidence = None,
            Fault::Empty => evidence.as_mut().unwrap().confirmations = &[],
            Fault::Forged => return Err(Refusal::Unconfirmed),
            Fault::Version => current.revision = "2",
            Fault::Lock => live.batch_sha256 = OLD,
            Fault::Revoked => evidence.as_mut().unwrap().confirmations = self.revoked,
            Fault::Alias => current = live.roster[0].current,
        }
        Ok(Observation {
            evidence,
            live,
            current,
        })
    }
}

fn simulate<T>(
    owners: [&str; 2],
    holds: &[&str],
    change: impl Fn(usize) -> Fault,
    run: impl FnOnce(&Fixture<'_>) -> T,
) -> T {
    let version = crate::io::recovery::sha256_file(Path::new(SAMPLE)).unwrap();
    let a = Source {
        slot: "first",
        frame_sha256: FRAME_A,
        revision: "0",
        source_sha256: &version,
    };
    let b = Source {
        slot: "second",
        frame_sha256: FRAME_B,
        revision: "1",
        source_sha256: &version,
    };
    let roster = [
        Lineage {
            current: a,
            predecessor: "second",
        },
        Lineage {
            current: b,
            predecessor: "retired",
        },
    ];
    let history = [
        Previous {
            source: Source {
                slot: "first",
                frame_sha256: LOCK,
                source_sha256: OLD,
                ..a
            },
            doc_uid: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        },
        Previous {
            source: Source {
                slot: "second",
                source_sha256: OLD,
                ..a
            },
            doc_uid: owners[0],
        },
        Previous {
            source: Source {
                slot: "retired",
                source_sha256: OLD,
                ..b
            },
            doc_uid: owners[1],
        },
    ];
    let lock = Scope {
        plant: "QA01",
        project: "Synthetic",
        candidate: "0123456789abcdef0123456789abcdef01234567",
        batch_sha256: LOCK,
        roster: &roster,
        history_size: history.len(),
        holds: Some(holds),
    };
    let valid = [
        Confirmation {
            scope: lock,
            current: a,
            prior: history[1],
            receipt_sha256: FRAME_A,
            decision: Decision::Confirmed,
        },
        Confirmation {
            scope: lock,
            current: b,
            prior: history[2],
            receipt_sha256: FRAME_B,
            decision: Decision::Confirmed,
        },
    ];
    let mut revoked = valid;
    revoked[1].decision = Decision::Revoked;
    run(&Fixture {
        lock,
        history: &history,
        valid: &valid,
        revoked: &revoked,
        calls: Cell::new(0),
        change: &change,
    })
}

fn assert_clean(dir: &Path) {
    assert_eq!(fs::read(dir.join("previous.pid")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[test]
fn issue283_unsigned_inputs_refuse_both_public_routes_without_outputs() {
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let dir = &root.0;
    fs::write(dir.join("previous.pid"), b"keep").unwrap();
    let out = dir.join("package");
    let doc = crate::io::load_file(Path::new(SAMPLE)).unwrap();
    let sheets = inputs(&doc, &doc);
    for strict_gate in [false, true] {
        let opts = PackageOptions {
            strict_gate,
            ..options()
        };
        for request in [
            export_handover_package_from_path(Path::new(SAMPLE), &out, &opts),
            export_handover_package_from_sheets(&sheets[..1], &out, &opts),
            export_handover_package_from_sheets(&sheets, &out, &opts),
            export_handover_package_from_sheets(&[], &out, &opts),
        ] {
            assert!(request
                .unwrap_err()
                .starts_with("PID_IDENTITY_MissingEvidence"));
            assert_clean(dir);
        }
    }
}

#[test]
fn issue283_authenticated_fixture_checks_the_actual_staged_owners_and_full_group() {
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let dir = &root.0;
    fs::write(dir.join("previous.pid"), b"keep").unwrap();
    let out = dir.join("package");
    let first = crate::io::load_file(Path::new(SAMPLE)).unwrap();
    let second = first.clone();
    let sheets = inputs(&first, &second);
    let opts = options();
    let attempt = |fixture: &Fixture<'_>| issue(&sheets, &out, &opts, &[], Some(fixture));
    let wrong = simulate(
        [UID_B, UID_A],
        &[],
        |_| Fault::None,
        |f| {
            let err = attempt(f).unwrap_err();
            assert!(f.calls.get() >= 4);
            err
        },
    );
    assert!(wrong.contains("PID_IDENTITY_WrongOwner"), "{wrong}");
    assert!(!wrong.contains(UID_A) && !wrong.contains(UID_B));
    assert_clean(dir);
    let held = simulate(
        [UID_A, UID_B],
        &["first"],
        |_| Fault::None,
        |f| issue(&sheets[1..], &out, &opts, &[], Some(f)).unwrap_err(),
    );
    assert!(held.contains("PID_IDENTITY_Quarantined"));
    assert_clean(dir);
    let alias = simulate(
        [UID_A, UID_B],
        &[],
        |_| Fault::Alias,
        |f| attempt(f).unwrap_err(),
    );
    assert!(alias.contains("PID_IDENTITY_Ambiguous"));
    assert_clean(dir);
    let manifest = simulate(
        [UID_A, UID_B],
        &[],
        |_| Fault::None,
        |f| {
            let m = attempt(f).unwrap();
            assert!(f.calls.get() >= 8);
            m
        },
    );
    assert!(manifest.handover_ready && manifest.strict_vendor_passed);
    assert_eq!(manifest.sheets_exported, 2);
    for (stem, uid) in [("alpha", UID_A), ("beta", UID_B)] {
        let bytes = fs::read(out.join(format!("drawings/{stem}_Coverage.json"))).unwrap();
        let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(report["doc_uid"], uid);
    }
    let old = fs::read(out.join("handover_manifest.json")).unwrap();
    let rejected = simulate([UID_A, UID_B], &[], |_| Fault::None, |f| attempt(f));
    assert!(rejected.is_err());
    assert_eq!(fs::read(out.join("handover_manifest.json")).unwrap(), old);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn issue283_revocation_after_preflight_or_staging_removes_all_new_outputs() {
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let dir = &root.0;
    fs::write(dir.join("previous.pid"), b"keep").unwrap();
    let out = dir.join("package");
    let doc = crate::io::load_file(Path::new(SAMPLE)).unwrap();
    let sheets = inputs(&doc, &doc);
    let opts = options();
    for (at, fault, reason) in [
        (1, Fault::Missing, "MissingEvidence"),
        (1, Fault::Empty, "Unconfirmed"),
        (1, Fault::Forged, "Unconfirmed"),
        (2, Fault::Version, "SourceChanged"),
        (3, Fault::Revoked, "Unconfirmed"),
        (3, Fault::Lock, "ScopeMismatch"),
        (4, Fault::Missing, "MissingEvidence"),
        (5, Fault::Revoked, "Unconfirmed"),
        (5, Fault::Version, "SourceChanged"),
    ] {
        let err = simulate(
            [UID_A, UID_B],
            &[],
            |n| if n >= at { fault } else { Fault::None },
            |f| {
                let err = issue(&sheets[..1], &out, &opts, &[], Some(f)).unwrap_err();
                assert_eq!(f.calls.get(), at, "unexpected refusal: {err}");
                err
            },
        );
        assert!(
            err.contains(&format!("PID_IDENTITY_{reason}")),
            "at {at}: {err}"
        );
        assert_clean(dir);
    }
}

#[test]
fn issue283_path_rechecks_replaced_or_deleted_drawing_and_preserves_old_files() {
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let dir = &root.0;
    fs::write(dir.join("previous.pid"), b"keep").unwrap();
    let out = dir.join("package");
    let source = dir.join("alpha.dxf");
    let opts = options();
    for delete in [false, true] {
        fs::copy(SAMPLE, &source).unwrap();
        let changed = |n| {
            if n == 4 {
                if delete {
                    fs::remove_file(&source).unwrap();
                } else {
                    let mut bytes = fs::read(&source).unwrap();
                    bytes[0] ^= 1;
                    fs::write(&source, bytes).unwrap();
                }
            }
            Fault::None
        };
        let err = simulate([UID_A, UID_B], &[], changed, |f| {
            export_path(&source, &out, &opts, Some(f))
        })
        .unwrap_err();
        assert!(err.contains("PID_IDENTITY_SourceChanged"), "{err}");
        if !delete {
            fs::remove_file(&source).unwrap();
        }
        assert_clean(dir);
    }
    fs::copy(SAMPLE, &source).unwrap();
    let accepted = simulate(
        [UID_A, UID_B],
        &[],
        |_| Fault::None,
        |f| export_path(&source, &out, &opts, Some(f)),
    )
    .unwrap();
    assert!(accepted.handover_ready);
    assert_eq!(accepted.sheets_exported, 1);
    assert_eq!(fs::read(&source).unwrap(), fs::read(SAMPLE).unwrap());
}

#[test]
fn issue283_last_check_detects_tampered_staging_and_releases_no_receipt() {
    let root = Stage::new(&std::env::temp_dir()).unwrap();
    let dir = &root.0;
    fs::write(dir.join("previous.pid"), b"keep").unwrap();
    let out = dir.join("package");
    let doc = crate::io::load_file(Path::new(SAMPLE)).unwrap();
    let sheets = inputs(&doc, &doc);
    for target in [
        "drawings/alpha_Data.xml",
        "drawings/alpha_Coverage.json",
        "handover_manifest.json",
    ] {
        let change = |n| {
            if n == 5 {
                let stage = fs::read_dir(dir)
                    .unwrap()
                    .flatten()
                    .map(|d| d.path())
                    .find(|p| p.join(target).is_file())
                    .unwrap();
                fs::write(stage.join(target), b"changed").unwrap();
            }
            Fault::None
        };
        let result = simulate([UID_A, UID_B], &[], change, |f| {
            issue(&sheets[..1], &out, &options(), &[], Some(f))
        });
        let err = result.unwrap_err();
        assert!(err.contains("暂存"), "{err}");
        assert_clean(dir);
    }
}
