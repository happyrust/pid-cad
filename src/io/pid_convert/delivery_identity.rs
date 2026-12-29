//! Read-only document identity check for a single locked project and export route.
//!
//! The caller authenticates the independent roster, history, C holds and project
//! decisions. Never build those records from the output being checked. Recheck
//! the live source and staged document immediately before committing files.
//! A successful result only establishes document continuity. It grants no
//! permission to change IDs, suppress other checks or issue a delivery.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Scope<'a> {
    pub plant: &'a str,
    pub project: &'a str,
    /// Full Git object name of the candidate.
    pub candidate: &'a str,
    /// Independently pinned batch including route, templates, resources, source
    /// versions, predecessor roster and hold list. Never use a file stem here.
    pub batch_sha256: &'a str,
    /// Independently pinned, ordered population including the complete
    /// predecessor graph. Never substitute the current export selection.
    pub roster: &'a [Lineage<'a>],
    /// Number of previous owners, including former occupants of reused slots.
    pub history_size: usize,
    /// Canonical, ordered C quarantine in the lock. None means unavailable.
    pub holds: Option<&'a [&'a str]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Source<'a> {
    /// Canonical key from the roster. Resolve entry aliases by source first.
    pub slot: &'a str,
    /// Independent frame anchor shared by the two observations of the same frame.
    pub frame_sha256: &'a str,
    pub revision: &'a str,
    /// Exact input snapshot, including any in-memory edits.
    pub source_sha256: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Lineage<'a> {
    pub current: Source<'a>,
    pub predecessor: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Document<'a> {
    pub source: Source<'a>,
    pub doc_uid: &'a str,
}

/// Evaluate freshness and revocation at each call from the trusted source.
/// Unknown or unsupported states must be mapped to Unverified.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Decision {
    #[default]
    Unverified,
    Confirmed,
    Denied,
    Revoked,
    Expired,
}

/// Projection of a previously authenticated external decision for this exact
/// transition. Its digest identifies the evidence, it cannot authenticate it.
#[derive(Clone, Copy)]
pub struct Confirmation<'a> {
    pub scope: Scope<'a>,
    pub current: Source<'a>,
    pub prior: Document<'a>,
    pub receipt_sha256: &'a str,
    pub decision: Decision,
}

/// Keep the whole frozen population even when exporting just one selection.
/// Include retired owners in history. Absence of the C list differs from an
/// authenticated empty list. A confirmation cannot override a hold.
pub struct Evidence<'a> {
    pub scope: Scope<'a>,
    pub history: &'a [Document<'a>],
    pub confirmations: &'a [Confirmation<'a>],
}

/// Safe for logs. No names, paths, private identifiers or hashes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    MissingEvidence,
    ScopeMismatch,
    InvalidEvidence,
    Ambiguous,
    UnknownSource,
    SourceChanged,
    Quarantined,
    MissingHistory,
    WrongFrame,
    Unconfirmed,
    WrongOwner,
    Unassigned,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PID_IDENTITY_{self:?}")
    }
}
impl std::error::Error for Refusal {}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value.bytes().all(|b| b.is_ascii_hexdigit())
        && value.bytes().any(|b| b != b'0')
}

// Match pid_publish::uid::is_valid_hex32 and reject a nil identity.
fn valid_uid(uid: &str) -> bool {
    hex(uid, 32) && !uid.bytes().any(|b| b.is_ascii_lowercase())
}

fn known(value: &str) -> bool {
    if value.trim() != value
        || !value.chars().any(char::is_alphanumeric)
        || value.chars().any(|c| {
            matches!(c, '\u{ff01}'..='\u{ff5e}') || !(c.is_alphanumeric() || " ._-:/".contains(c))
        })
    {
        return false;
    }
    let status: String = value
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    !matches!(
        status.as_str(),
        "unknown"
            | "null"
            | "unverified"
            | "pending"
            | "n/a"
            | "none"
            | "tbd"
            | "unconfirmed"
            | "unresolved"
            | "notverified"
            | "notchecked"
            | "未判定"
            | "未批准"
            | "未验"
            | "待核实"
            | "待确认"
            | "notrun"
            | "noreceipt"
            | "待核"
            | "未核"
            | "未核实"
            | "未确认"
            | "未签收"
            | "未恢复"
    )
}

// Use opaque ASCII roster keys. A name from a drawing is not a slot key.
fn slot_key(value: &str) -> bool {
    known(value)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn valid(source: Source<'_>) -> bool {
    slot_key(source.slot)
        && known(source.revision)
        && hex(source.frame_sha256, 64)
        && hex(source.source_sha256, 64)
}

fn unique<'a>(mut values: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = BTreeSet::new();
    values.all(|s| seen.insert(s.to_ascii_lowercase()))
}

fn group<'a>(
    roster: &'a [Lineage<'a>],
    selected: Source<'_>,
) -> Result<Vec<&'a Lineage<'a>>, Refusal> {
    let mut by_slot = BTreeMap::new();
    let mut by_prior = BTreeMap::new();
    for row in roster {
        if !valid(row.current) || !slot_key(row.predecessor) {
            return Err(Refusal::InvalidEvidence);
        }
        by_slot.insert(row.current.slot, row);
        by_prior.insert(row.predecessor, row);
    }
    // Test both namespaces together. A case alias on a predecessor must not
    // cut the dependency chain at a seemingly historical terminal.
    let keys: BTreeSet<_> = by_slot.keys().chain(by_prior.keys()).copied().collect();
    if by_slot.len() != roster.len()
        || by_prior.len() != roster.len()
        || !unique(keys.into_iter())
        || !unique(roster.iter().map(|r| r.current.frame_sha256))
    {
        return Err(Refusal::Ambiguous);
    }
    let target = by_slot.get(selected.slot).ok_or(Refusal::UnknownSource)?;
    if target.current != selected {
        return Err(Refusal::SourceChanged);
    }
    // Start at each chain head. Missing a closed cycle would silently discard
    // dependencies, including a hold outside the selected subset.
    let mut covered = 0;
    let mut selected_group = Vec::new();
    for start in roster {
        if start.predecessor != start.current.slot && by_prior.contains_key(start.current.slot) {
            continue;
        }
        let mut rows = Vec::new();
        let mut cursor = start;
        loop {
            rows.push(cursor);
            covered += 1;
            if cursor.predecessor == cursor.current.slot {
                break;
            }
            let Some(next) = by_slot.get(cursor.predecessor) else {
                break;
            };
            cursor = next;
        }
        if rows.iter().any(|r| r.current == selected) {
            selected_group = rows;
        }
    }
    if covered != roster.len() || selected_group.is_empty() {
        return Err(Refusal::Ambiguous);
    }
    Ok(selected_group)
}

fn expected<'a>(
    evidence: Option<&'a Evidence<'a>>,
    live: Scope<'_>,
    current: Source<'_>,
) -> Result<&'a str, Refusal> {
    let e = evidence.ok_or(Refusal::MissingEvidence)?;
    if live != e.scope {
        return Err(Refusal::ScopeMismatch);
    }
    if !known(live.plant)
        || !known(live.project)
        || !hex(live.candidate, 40)
        || !hex(live.batch_sha256, 64)
    {
        return Err(Refusal::InvalidEvidence);
    }
    if live.roster.is_empty() {
        return Err(Refusal::MissingEvidence);
    }
    let rows = group(live.roster, current)?;
    let holds = live.holds.ok_or(Refusal::MissingEvidence)?;
    let slots: BTreeSet<_> = live.roster.iter().map(|r| r.current.slot).collect();
    if !unique(holds.iter().copied()) || holds.iter().any(|k| !slots.contains(k)) {
        return Err(Refusal::InvalidEvidence);
    }
    if rows.iter().any(|r| holds.contains(&r.current.slot)) {
        return Err(Refusal::Quarantined);
    }
    if e.history
        .iter()
        .any(|d| !valid(d.source) || !valid_uid(d.doc_uid))
    {
        return Err(Refusal::InvalidEvidence);
    }
    if !unique(e.history.iter().map(|d| d.source.slot))
        || !unique(e.history.iter().map(|d| d.source.frame_sha256))
        || !unique(e.history.iter().map(|d| d.doc_uid))
        || !unique(e.confirmations.iter().map(|c| c.current.slot))
    {
        return Err(Refusal::Ambiguous);
    }
    if e.confirmations
        .iter()
        .any(|c| !slots.contains(c.current.slot))
    {
        return Err(Refusal::InvalidEvidence);
    }
    // The former occupant of a reused number can be retired. It must still
    // be present in the historical inventory even if nobody succeeds it.
    let history: BTreeMap<_, _> = e.history.iter().map(|d| (d.source.slot, d)).collect();
    if history.len() != live.history_size
        || live.roster.iter().any(|row| {
            !history.contains_key(row.current.slot) || !history.contains_key(row.predecessor)
        })
    {
        return Err(Refusal::MissingHistory);
    }
    // Check every edge before relying on group boundaries. Rewiring a held
    // neighbour to its former slot must not make a selected tail independent.
    if live
        .roster
        .iter()
        .any(|r| r.current.frame_sha256 != history[r.predecessor].source.frame_sha256)
    {
        return Err(Refusal::WrongFrame);
    }
    let mut owner = None;
    for row in rows {
        let prior = history[row.predecessor];
        let receipt = e
            .confirmations
            .iter()
            .find(|c| c.current.slot == row.current.slot)
            .ok_or(Refusal::Unconfirmed)?;
        if receipt.decision != Decision::Confirmed
            || receipt.scope != live
            || receipt.current != row.current
            || receipt.prior != *prior
            || !hex(receipt.receipt_sha256, 64)
        {
            return Err(Refusal::Unconfirmed);
        }
        if row.current == current {
            owner = Some(prior.doc_uid);
        }
    }
    owner.ok_or(Refusal::UnknownSource)
}

/// Early identity-only check. Never cache this result as publication authority.
pub fn preflight(
    evidence: Option<&Evidence<'_>>,
    live: Scope<'_>,
    current: Source<'_>,
) -> Result<(), Refusal> {
    expected(evidence, live, current).map(|_| ())
}

/// Call after bundle verification with the observed DocUID. This checks the
/// actual owner again even when the earlier preflight succeeded.
pub fn before_publish(
    evidence: Option<&Evidence<'_>>,
    live: Scope<'_>,
    current: Source<'_>,
    doc_uid: &str,
) -> Result<(), Refusal> {
    let required = expected(evidence, live, current)?;
    if !valid_uid(doc_uid) {
        return Err(Refusal::InvalidEvidence);
    }
    if required == doc_uid {
        return Ok(());
    }
    if evidence.is_some_and(|e| e.history.iter().any(|d| d.doc_uid == doc_uid)) {
        return Err(Refusal::WrongOwner);
    }
    Err(Refusal::Unassigned)
}

#[cfg(test)]
#[path = "delivery_identity_tests.rs"]
mod tests;
