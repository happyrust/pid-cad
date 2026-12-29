//! All fixture keys are artificial. There is no project roster in these tests.
use super::*;

const BATCH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FIRST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SECOND: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const THIRD: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const FOURTH: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const PRIOR: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const FRESH: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const REVIEW: &str = "3333333333333333333333333333333333333333333333333333333333333333";
const UID1: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA01";
const UID2: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA02";
const UID3: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA03";
const NEW_UID: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA04";
const SCOPE: Scope<'static> = Scope {
    plant: "unit",
    project: "area",
    batch_sha256: BATCH,
    roster: &LINES,
    history_size: 4,
    holds: Some(&[]),
    candidate: "0123456789abcdef0123456789abcdef01234567",
};
const fn frame(slot: &'static str, key: &'static str) -> Source<'static> {
    Source {
        slot,
        frame_sha256: key,
        revision: "0",
        source_sha256: FRESH,
    }
}
const A: Source<'static> = frame("one", FIRST);
const B: Source<'static> = frame("two", SECOND);
const C: Source<'static> = frame("other", THIRD);
const fn old(
    slot: &'static str,
    frame_sha256: &'static str,
    doc_uid: &'static str,
) -> Document<'static> {
    Document {
        source: Source {
            slot,
            frame_sha256,
            revision: "0",
            source_sha256: PRIOR,
        },
        doc_uid,
    }
}
const DA: Document<'static> = old("two", FIRST, UID1);
const DB: Document<'static> = old("three", SECOND, UID2);
const DC: Document<'static> = old("other", THIRD, UID3);
const fn reviewed(current: Source<'static>, prior: Document<'static>) -> Confirmation<'static> {
    Confirmation {
        scope: SCOPE,
        current,
        prior,
        receipt_sha256: REVIEW,
        decision: Decision::Confirmed,
    }
}
const LINES: [Lineage<'static>; 3] = [
    Lineage {
        current: A,
        predecessor: "two",
    },
    Lineage {
        current: B,
        predecessor: "three",
    },
    Lineage {
        current: C,
        predecessor: "other",
    },
];
const APPROVALS: [Confirmation<'static>; 3] = [reviewed(A, DA), reviewed(B, DB), reviewed(C, DC)];
const HISTORY: [Document<'static>; 4] = [DA, DB, DC, old("one", FOURTH, NEW_UID)];
fn evidence() -> Evidence<'static> {
    Evidence {
        scope: SCOPE,
        history: &HISTORY,
        confirmations: &APPROVALS,
    }
}

#[test]
fn confirmed_exact_owner_and_revision_zero() {
    let e = evidence();
    for (s, uid) in [(A, UID1), (B, UID2), (C, UID3)] {
        assert_eq!(preflight(Some(&e), SCOPE, s), Ok(()));
        assert_eq!(before_publish(Some(&e), SCOPE, s, uid), Ok(()));
    }
}
#[test]
fn unknown_is_never_permission() {
    let mut e = evidence();
    assert_eq!(preflight(None, SCOPE, A), Err(Refusal::MissingEvidence));
    assert_eq!(
        before_publish(None, SCOPE, A, UID1),
        Err(Refusal::MissingEvidence)
    );
    e.scope.holds = None;
    assert_eq!(
        before_publish(Some(&e), e.scope, A, UID1),
        Err(Refusal::MissingEvidence)
    );
    e.scope = SCOPE;
    e.confirmations = &[];
    assert_eq!(
        before_publish(Some(&e), SCOPE, A, UID1),
        Err(Refusal::Unconfirmed)
    );
    e.scope.roster = &[];
    assert_eq!(
        preflight(Some(&e), e.scope, A),
        Err(Refusal::MissingEvidence)
    );
}
#[test]
fn hold_propagates_in_both_directions_not_to_unrelated_frame() {
    for slot in ["one", "two"] {
        let hold = [slot];
        let scope = Scope {
            holds: Some(&hold),
            ..SCOPE
        };
        let approvals = APPROVALS.map(|c| Confirmation { scope, ..c });
        let e = Evidence {
            scope,
            confirmations: &approvals,
            ..evidence()
        };
        for (s, uid) in [(A, UID1), (B, UID2)] {
            assert_eq!(preflight(Some(&e), scope, s), Err(Refusal::Quarantined));
            assert_eq!(
                before_publish(Some(&e), scope, s, uid),
                Err(Refusal::Quarantined)
            );
        }
        assert_eq!(before_publish(Some(&e), scope, C, UID3), Ok(()));
    }
}
#[test]
fn held_without_technical_evidence_or_approvals_stays_held() {
    let e = Evidence {
        history: &[],
        scope: Scope {
            holds: Some(&["two"]),
            ..SCOPE
        },
        confirmations: &[],
    };
    assert_eq!(
        before_publish(Some(&e), e.scope, B, ""),
        Err(Refusal::Quarantined)
    );
    assert_eq!(
        preflight(Some(&e), e.scope, C),
        Err(Refusal::MissingHistory)
    );
}
#[test]
fn unique_uid_swap_and_old_occupant_do_not_pass() {
    let e = evidence();
    for (s, uid) in [(A, UID2), (B, UID1), (A, NEW_UID)] {
        assert_eq!(
            before_publish(Some(&e), SCOPE, s, uid),
            Err(Refusal::WrongOwner)
        );
    }
    assert_eq!(
        before_publish(Some(&e), SCOPE, B, "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"),
        Err(Refusal::Unassigned)
    );
}
#[test]
fn changed_after_preflight() {
    let e = evidence();
    assert_eq!(preflight(Some(&e), SCOPE, B), Ok(()));
    for source in [
        Source { slot: "alias", ..B },
        Source { revision: "1", ..B },
        Source {
            source_sha256: PRIOR,
            ..B
        },
        Source {
            frame_sha256: FIRST,
            ..B
        },
    ] {
        assert!(before_publish(Some(&e), SCOPE, source, UID2).is_err());
    }
    for actual in [
        Scope {
            project: "elsewhere",
            ..SCOPE
        },
        Scope {
            plant: "another",
            ..SCOPE
        },
        Scope {
            batch_sha256: FRESH,
            ..SCOPE
        },
        Scope {
            candidate: "ab34567890123456789012345678901234567890",
            ..SCOPE
        },
    ] {
        assert_eq!(
            before_publish(Some(&e), actual, B, UID2),
            Err(Refusal::ScopeMismatch)
        );
    }
}
#[test]
fn incomplete_group_even_with_positive_target_receipt() {
    let e = Evidence {
        confirmations: &APPROVALS[1..],
        ..evidence()
    };
    assert_eq!(preflight(Some(&e), SCOPE, B), Err(Refusal::Unconfirmed));
    assert_eq!(preflight(Some(&e), SCOPE, C), Ok(()));
}
#[test]
fn unknown_and_duplicate_holds_fail_closed() {
    for hold in [&["two", "two"], &["one", "missing"], &["", "two"]] {
        let e = Evidence {
            scope: Scope {
                holds: Some(hold),
                ..SCOPE
            },
            ..evidence()
        };
        assert_eq!(
            before_publish(Some(&e), e.scope, C, UID3),
            Err(Refusal::InvalidEvidence)
        );
    }
}
#[test]
fn transplanted_receipt_cannot_approve_another_scope_or_owner() {
    let ok = APPROVALS[1];
    for wrong in [
        Confirmation {
            scope: Scope {
                project: "x",
                ..SCOPE
            },
            ..ok
        },
        Confirmation {
            scope: Scope {
                batch_sha256: FRESH,
                ..SCOPE
            },
            ..ok
        },
        Confirmation {
            current: Source { revision: "1", ..B },
            ..ok
        },
        Confirmation {
            current: Source {
                source_sha256: PRIOR,
                ..B
            },
            ..ok
        },
        Confirmation { prior: DA, ..ok },
        Confirmation {
            prior: Document {
                doc_uid: UID1,
                ..DB
            },
            ..ok
        },
        Confirmation {
            prior: Document {
                source: Source {
                    revision: "X",
                    ..DB.source
                },
                ..DB
            },
            ..ok
        },
        Confirmation {
            prior: Document {
                source: Source {
                    source_sha256: FRESH,
                    ..DB.source
                },
                ..DB
            },
            ..ok
        },
        Confirmation {
            receipt_sha256: "unverified",
            ..ok
        },
        Confirmation {
            receipt_sha256: "0000000000000000000000000000000000000000000000000000000000000000",
            ..ok
        },
    ] {
        let reviews = [APPROVALS[0], wrong, APPROVALS[2]];
        let e = Evidence {
            confirmations: &reviews,
            ..evidence()
        };
        assert!(before_publish(Some(&e), SCOPE, B, UID2).is_err());
    }
}
#[test]
fn missing_and_duplicate_owners() {
    for bad in [
        Document {
            doc_uid: UID1,
            ..DB
        },
        Document {
            source: DA.source,
            ..DB
        },
        Document {
            source: Source {
                frame_sha256: FIRST,
                ..DB.source
            },
            ..DB
        },
    ] {
        let history = [DA, bad, DC, HISTORY[3]];
        let e = Evidence {
            history: &history,
            ..evidence()
        };
        assert!(preflight(Some(&e), SCOPE, B).is_err());
    }
    let e = Evidence {
        history: &HISTORY[..1],
        ..evidence()
    };
    assert!(preflight(Some(&e), SCOPE, A).is_err());
}
#[test]
fn tampered_frame_match_even_when_confirmation_agrees() {
    let doc = Document {
        source: Source {
            frame_sha256: FOURTH,
            ..DB.source
        },
        ..DB
    };
    let history = [DA, doc, DC, old("one", SECOND, NEW_UID)];
    let approvals = [APPROVALS[0], reviewed(B, doc), APPROVALS[2]];
    let e = Evidence {
        history: &history,
        confirmations: &approvals,
        ..evidence()
    };
    assert_eq!(
        before_publish(Some(&e), SCOPE, B, UID2),
        Err(Refusal::WrongFrame)
    );
}
#[test]
fn cycles_repeated_predecessors_and_ambiguous_keys() {
    for bad in [
        Lineage {
            predecessor: "one",
            ..LINES[1]
        },
        Lineage {
            predecessor: "two",
            ..LINES[1]
        },
        Lineage {
            current: A,
            ..LINES[1]
        },
        Lineage {
            current: Source { slot: "ONE", ..B },
            ..LINES[1]
        },
        Lineage {
            current: Source {
                frame_sha256: FIRST,
                ..B
            },
            ..LINES[1]
        },
        Lineage {
            predecessor: "",
            ..LINES[1]
        },
    ] {
        let rows = [LINES[0], bad, LINES[2]];
        let e = Evidence {
            scope: Scope {
                roster: &rows,
                ..SCOPE
            },
            ..evidence()
        };
        assert!(matches!(
            preflight(Some(&e), e.scope, A),
            Err(Refusal::Ambiguous | Refusal::InvalidEvidence)
        ));
    }
}
#[test]
fn duplicate_or_unbound_receipt() {
    for extra in [APPROVALS[0], reviewed(frame("outside", FOURTH), DC)] {
        let receipts = [APPROVALS[0], APPROVALS[1], APPROVALS[2], extra];
        let e = Evidence {
            confirmations: &receipts,
            ..evidence()
        };
        assert!(preflight(Some(&e), SCOPE, A).is_err());
    }
}
#[test]
fn invalid_status_or_observation_must_not_become_a_document() {
    for bad in [
        "",
        " ",
        "?",
        "null",
        "Unknown",
        "未核实",
        "未恢复",
        "待核",
        "NO_RECEIPT",
        "UNVERIFIED",
        "not run",
        "A\n",
        "0",
    ] {
        let e = evidence();
        assert!(before_publish(Some(&e), e.scope, A, bad).is_err());
        if bad != "0" {
            let mut lines = LINES;
            lines[1].current.revision = bad;
            let mut proofs = APPROVALS;
            proofs[1].current = lines[1].current;
            let e = Evidence {
                scope: Scope {
                    roster: &lines,
                    ..SCOPE
                },
                confirmations: &proofs,
                ..evidence()
            };
            assert!(preflight(Some(&e), e.scope, lines[1].current).is_err());
        }
    }
}
#[test]
fn no_secret_values_in_failure() {
    let e = evidence();
    let code = before_publish(
        Some(&e),
        SCOPE,
        Source {
            slot: "private-name",
            ..A
        },
        UID2,
    )
    .unwrap_err();
    assert!(!format!("{code:?} {code}").contains("private-name"));
    assert!(!format!("{code:?} {code}").contains(UID2));
}

#[test]
fn lowercase_document_is_invalid_even_if_history_and_review_match() {
    let mut history = HISTORY;
    history[1].doc_uid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa02";
    let mut approvals = APPROVALS;
    approvals[1].prior = history[1];
    let e = Evidence {
        history: &history,
        confirmations: &approvals,
        ..evidence()
    };
    assert!(before_publish(Some(&e), SCOPE, B, history[1].doc_uid).is_err());
}

#[test]
fn predecessor_case_alias_cannot_split_off_a_hold() {
    let mut lines = LINES;
    lines[0].predecessor = "TWO";
    let mut history = HISTORY;
    history[0].source.slot = "TWO";
    let mut approvals = APPROVALS;
    approvals[0].prior = history[0];
    let e = Evidence {
        history: &history,
        confirmations: &approvals,
        scope: Scope {
            roster: &lines,
            holds: Some(&["two"]),
            ..SCOPE
        },
    };
    assert_eq!(
        before_publish(Some(&e), e.scope, A, UID1),
        Err(Refusal::Ambiguous)
    );
}

#[test]
fn missing_previous_occupant_is_not_a_free_slot() {
    let e = Evidence {
        history: &HISTORY[..3],
        ..evidence()
    };
    assert!(before_publish(Some(&e), SCOPE, A, UID1).is_err());
}

#[test]
fn filtered_roster_cannot_turn_the_tail_into_a_singleton() {
    let e = Evidence {
        scope: Scope {
            roster: &LINES[1..],
            ..SCOPE
        },
        confirmations: &APPROVALS[1..],
        ..evidence()
    };
    assert_eq!(
        before_publish(Some(&e), e.scope, B, UID2),
        Err(Refusal::Unconfirmed)
    );
}

#[test]
fn disguised_missing_values_do_not_identify_a_revision() {
    for revision in [
        "ＵＮＫＮＯＷＮ",
        "ｎｏ＿ｒｅｃｅｉｐｔ",
        "？",
        "N/A",
        "TBD",
        "待确认",
        "未判定",
        "待核实",
        "未验",
        "未批准",
        "未\u{200b}核",
    ] {
        let mut lines = LINES;
        lines[1].current.revision = revision;
        let mut confirmations = APPROVALS;
        confirmations[1].current = lines[1].current;
        let e = Evidence {
            scope: Scope {
                roster: &lines,
                ..SCOPE
            },
            confirmations: &confirmations,
            ..evidence()
        };
        assert_eq!(
            preflight(Some(&e), e.scope, lines[1].current),
            Err(Refusal::InvalidEvidence)
        );
    }
}

#[test]
fn new_quarantine_or_replaced_hold_list_invalidates_earlier_success() {
    let e = evidence();
    assert_eq!(preflight(Some(&e), SCOPE, B), Ok(()));
    let lock = Scope {
        holds: Some(&["two"]),
        ..SCOPE
    };
    assert_eq!(
        before_publish(Some(&e), lock, B, UID2),
        Err(Refusal::ScopeMismatch)
    );
    let held = Evidence {
        scope: lock,
        ..evidence()
    };
    assert_eq!(
        before_publish(Some(&held), lock, B, UID2),
        Err(Refusal::Quarantined)
    );
    let other = Scope {
        holds: Some(&["other"]),
        ..SCOPE
    };
    assert_eq!(
        before_publish(Some(&held), other, B, UID2),
        Err(Refusal::ScopeMismatch)
    );
    let replaced = Evidence {
        scope: other,
        ..evidence()
    };
    assert_eq!(
        before_publish(Some(&replaced), other, B, UID2),
        Err(Refusal::Unconfirmed)
    );
}

#[test]
fn revoked_or_unverified_decisions_stop_publication() {
    for decision in [
        Decision::default(),
        Decision::Expired,
        Decision::Revoked,
        Decision::Denied,
    ] {
        let mut approvals = APPROVALS;
        approvals[0].decision = decision;
        let e = Evidence {
            confirmations: &approvals,
            ..evidence()
        };
        assert_eq!(
            before_publish(Some(&e), SCOPE, B, UID2),
            Err(Refusal::Unconfirmed)
        );
        assert_eq!(before_publish(Some(&e), SCOPE, C, UID3), Ok(()));
    }
}

#[test]
fn padding_missing_history_with_an_unrelated_owner_fails() {
    let mut history = HISTORY;
    history[3].source.slot = "retired";
    let e = Evidence {
        history: &history,
        ..evidence()
    };
    assert_eq!(preflight(Some(&e), SCOPE, A), Err(Refusal::MissingHistory));
}

#[test]
fn same_slot_is_not_enough_when_frame_changes() {
    let mut lines = LINES;
    lines[2].current.frame_sha256 = FOURTH;
    let mut proofs = APPROVALS;
    proofs[2].current = lines[2].current;
    let e = Evidence {
        scope: Scope {
            roster: &lines,
            ..SCOPE
        },
        confirmations: &proofs,
        ..evidence()
    };
    assert_eq!(
        before_publish(Some(&e), e.scope, lines[2].current, UID3),
        Err(Refusal::WrongFrame)
    );
}

#[test]
fn a_rewired_neighbour_cannot_hide_a_hold_behind_the_same_row_count() {
    let mut lines = LINES;
    lines[0].predecessor = "one";
    let scope = Scope {
        roster: &lines,
        holds: Some(&["one"]),
        ..SCOPE
    };
    let proofs = [Confirmation {
        scope,
        ..APPROVALS[1]
    }];
    let e = Evidence {
        scope,
        confirmations: &proofs,
        ..evidence()
    };
    assert_eq!(
        before_publish(Some(&e), scope, B, UID2),
        Err(Refusal::WrongFrame)
    );
}

#[test]
fn every_subset_of_a_three_step_chain_is_checked_in_both_directions() {
    let third = Lineage {
        current: frame("three", THIRD),
        predecessor: "four",
    };
    let history = [DA, DB, old("four", THIRD, UID3), HISTORY[3]];
    let routes = [LINES[0], LINES[1], third];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let lines = order.map(|i| routes[i]);
        for mask in 0..8 {
            let holds: Vec<_> = (0..3)
                .filter(|i| mask & (1 << i) != 0)
                .map(|i| routes[i].current.slot)
                .collect();
            let scope = Scope {
                roster: &lines,
                holds: Some(&holds),
                ..SCOPE
            };
            for confirmed in 0..8 {
                let decisions: Vec<_> = (0..3)
                    .filter(|i| confirmed & (1 << i) != 0)
                    .map(|i| Confirmation {
                        scope,
                        ..reviewed(routes[i].current, history[i])
                    })
                    .collect();
                let e = Evidence {
                    scope,
                    history: &history,
                    confirmations: &decisions,
                };
                for i in 0..3 {
                    let expected = if mask != 0 {
                        Err(Refusal::Quarantined)
                    } else if confirmed != 7 {
                        Err(Refusal::Unconfirmed)
                    } else {
                        Ok(())
                    };
                    let now = routes[i].current;
                    assert_eq!(preflight(Some(&e), scope, now), expected);
                    assert_eq!(
                        before_publish(Some(&e), scope, now, history[i].doc_uid),
                        expected
                    );
                    assert_eq!(
                        before_publish(Some(&e), scope, now, history[(i + 1) % 3].doc_uid),
                        expected.and(Err(Refusal::WrongOwner))
                    );
                }
            }
        }
    }
}

#[test]
fn malformed_lock_and_source_are_refused_even_if_copied_into_the_decision() {
    for invalid in [
        Scope {
            plant: "?",
            ..SCOPE
        },
        Scope {
            project: "待确认",
            ..SCOPE
        },
        Scope {
            candidate: "HEAD",
            ..SCOPE
        },
        Scope {
            batch_sha256: "",
            ..SCOPE
        },
        Scope {
            batch_sha256: "0000000000000000000000000000000000000000000000000000000000000000",
            ..SCOPE
        },
    ] {
        let decisions = APPROVALS.map(|c| Confirmation {
            scope: invalid,
            ..c
        });
        let e = Evidence {
            scope: invalid,
            confirmations: &decisions,
            ..evidence()
        };
        assert_eq!(
            preflight(Some(&e), invalid, A),
            Err(Refusal::InvalidEvidence)
        );
    }
    for bad in [
        Source { slot: "a/b", ..C },
        Source {
            revision: "unknown",
            ..C
        },
        Source {
            frame_sha256: "invalid",
            ..C
        },
        Source {
            source_sha256: "",
            ..C
        },
    ] {
        let mut lines = LINES;
        lines[2].current = bad;
        let mut decisions = APPROVALS;
        decisions[2].current = bad;
        let e = Evidence {
            scope: Scope {
                roster: &lines,
                ..SCOPE
            },
            confirmations: &decisions,
            ..evidence()
        };
        assert_eq!(
            preflight(Some(&e), e.scope, bad),
            Err(Refusal::InvalidEvidence)
        );
    }
}

#[test]
fn replacing_a_whole_neighbour_with_the_old_occupant_invalidates_the_lock() {
    let original = Scope {
        holds: Some(&["one"]),
        ..SCOPE
    };
    let mut lines = LINES;
    lines[0] = Lineage {
        current: frame("one", FOURTH),
        predecessor: "one",
    };
    let decisions = [Confirmation {
        scope: original,
        ..APPROVALS[1]
    }];
    let e = Evidence {
        scope: Scope {
            roster: &lines,
            holds: Some(&["one"]),
            ..SCOPE
        },
        confirmations: &decisions,
        ..evidence()
    };
    assert_eq!(
        before_publish(Some(&e), e.scope, B, UID2),
        Err(Refusal::Unconfirmed)
    );
}
