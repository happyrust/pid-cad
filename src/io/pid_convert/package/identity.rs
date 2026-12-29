//! Identity gates for digital handover only. Ordinary conversion, working
//! copies and their receipts do not have a path to construct an Admission.

use super::{PackageSheetInput, SourceGuard};
use crate::io::pid_convert::delivery_identity::{
    self as identity, Evidence, Refusal, Scope, Source,
};
use std::collections::BTreeSet;
use std::fs::File;

pub(super) struct Observation<'a> {
    pub(super) evidence: Option<Evidence<'a>>,
    pub(super) live: Scope<'a>,
    pub(super) current: Source<'a>,
}

/// A project-owned, locked session. The implementation must independently
/// authenticate the full scope and graph, resolve the actual immutable document
/// (including memory edits), recheck decisions/revocation on each observation
/// and hold the lock through publication. A receipt file cannot implement this.
pub(super) trait Authority {
    fn observe(
        &self,
        sheet: &PackageSheetInput<'_>,
        source: Option<&SourceGuard<'_>>,
    ) -> Result<Observation<'_>, Refusal>;
}

/// No authenticated project issuer is connected. Never infer approval from
/// a drawing name, a library pin, a successful conversion or a local sidecar.
pub(super) fn project() -> Option<&'static dyn Authority> {
    None
}

fn refusal(reason: Refusal) -> String {
    format!("{reason} · 无法确认跨版图纸归属，禁止正式交付。")
}

/// No roster or source key has been authenticated. These absent values are
/// never passed alongside evidence, including for a new or unsaved drawing.
fn unavailable(plant: &str) -> Observation<'_> {
    Observation {
        evidence: None,
        live: Scope {
            plant,
            project: "",
            candidate: "",
            batch_sha256: "",
            roster: &[],
            history_size: 0,
            holds: None,
        },
        current: Source {
            slot: "",
            revision: "",
            source_sha256: "",
            frame_sha256: "",
        },
    }
}

pub(super) fn check_authority(plant: &str) -> Result<(), String> {
    require_authority(plant, project()).map(|_| ())
}

pub(super) fn require_authority<'a>(
    plant: &str,
    authority: Option<&'a dyn Authority>,
) -> Result<&'a dyn Authority, String> {
    if let Some(session) = authority {
        return Ok(session);
    }
    let absent = unavailable(plant);
    identity::preflight(None, absent.live, absent.current).map_err(refusal)?;
    Err(refusal(Refusal::MissingEvidence))
}

pub(in crate::io::pid_convert) struct Admission<'a> {
    authority: &'a dyn Authority,
    sheet: &'a PackageSheetInput<'a>,
    source: Option<&'a SourceGuard<'a>>,
    scope: Scope<'a>,
    current: Source<'a>,
}

impl Admission<'_> {
    fn refresh(&self) -> Result<Observation<'_>, String> {
        let now = self
            .authority
            .observe(self.sheet, self.source)
            .map_err(refusal)?;
        if self.scope != now.live {
            return Err(refusal(Refusal::ScopeMismatch));
        }
        if self.current != now.current {
            return Err(refusal(Refusal::SourceChanged));
        }
        if let Some(source) = self.source {
            source
                .check()
                .map_err(|_| refusal(Refusal::SourceChanged))?;
        }
        Ok(now)
    }

    pub(in crate::io::pid_convert) fn preflight(
        &self,
        document: &document::Document,
        plant: &str,
    ) -> Result<(), String> {
        if !std::ptr::eq(document, self.sheet.document) || self.scope.plant != plant {
            return Err(refusal(Refusal::ScopeMismatch));
        }
        let now = self.refresh()?;
        identity::preflight(now.evidence.as_ref(), now.live, now.current).map_err(refusal)
    }

    pub(in crate::io::pid_convert) fn before_publish(
        &self,
        observed_uid: &str,
    ) -> Result<(), String> {
        let now = self.refresh()?;
        identity::before_publish(now.evidence.as_ref(), now.live, now.current, observed_uid)
            .map_err(refusal)
    }
}

pub(super) fn admit<'a>(
    sheets: &'a [PackageSheetInput<'a>],
    plant: &str,
    sources: &'a [SourceGuard<'a>],
    authority: Option<&'a dyn Authority>,
) -> Result<Vec<Admission<'a>>, String> {
    if sheets.is_empty() || (!sources.is_empty() && sources.len() != sheets.len()) {
        return Err(refusal(Refusal::MissingEvidence));
    }
    let authority = require_authority(plant, authority)?;
    let mut selected = Vec::with_capacity(sheets.len());
    let mut slots = BTreeSet::new();
    let mut scope = None;
    for (i, sheet) in sheets.iter().enumerate() {
        let source = sources.get(i);
        let now = authority.observe(sheet, source).map_err(refusal)?;
        if now.live.plant != plant || scope.is_some_and(|p| p != now.live) {
            return Err(refusal(Refusal::ScopeMismatch));
        }
        if let Some(input) = source {
            if now.current.source_sha256 != input.sha256 {
                return Err(refusal(Refusal::SourceChanged));
            }
            input.check().map_err(|_| refusal(Refusal::SourceChanged))?;
        }
        identity::preflight(now.evidence.as_ref(), now.live, now.current).map_err(refusal)?;
        if !slots.insert(now.current.slot) {
            return Err(refusal(Refusal::Ambiguous));
        }
        scope = Some(now.live);
        selected.push(Admission {
            authority,
            sheet,
            source,
            scope: now.live,
            current: now.current,
        });
    }
    Ok(selected)
}

/// Hold Windows file handles denying writes and replacement until all files
/// have moved. The caller still re-hashes every pinned source after opening.
pub(super) fn pin_sources(sources: &[SourceGuard<'_>]) -> Result<Vec<File>, String> {
    sources
        .iter()
        .map(|source| {
            let mut options = File::options();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
            }
            options
                .open(source.path)
                .map_err(|_| refusal(Refusal::SourceChanged))
        })
        .collect()
}
