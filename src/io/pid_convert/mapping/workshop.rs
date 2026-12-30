//! Project-local requests for the missing items recorded by legend mapping.
//! Review never installs a library. The project owner selects it through engineering::install.
use super::*;
use crate::pid::engineering::{self, Pin};
use crate::pid::symbols::Geometry;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    MissingPart,
    MissingTag,
    Ambiguous,
    WrongType,
    ReadOnly,
    Available,
    Protected,
}

fn unresolved(s: &Source) -> Option<Finding> {
    if s.tag.trim().is_empty() || (s.class == "PIDPipingComponent" && s.labels.is_empty()) {
        return Some(Finding::MissingTag);
    }
    if s.valve_hold.is_some() || !s.known || s.class.is_empty() || s.shape.is_empty() {
        return Some(Finding::Ambiguous);
    }
    None
}

/// Compare claims within one drawing revision. Count both sides, including
/// a protected or otherwise ineligible peer. Handles are local to a drawing.
pub(super) fn conflicts(rows: &[Source]) -> BTreeSet<String> {
    let mut tags = BTreeMap::new();
    let mut labels = BTreeMap::new();
    let mut handles = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for (i, s) in rows.iter().enumerate() {
        let drawing = (&s.path, &s.hash);
        let mut mark = |other: Option<usize>| {
            if let Some(j) = other {
                conflicts.insert(rows[j].id());
                conflicts.insert(s.id());
            }
        };
        mark(handles.insert((drawing, s.handle), i));
        let tag = s.tag.trim();
        if !tag.is_empty() {
            mark(tags.insert((drawing, tag.to_ascii_uppercase()), i));
        }
        for h in &s.labels {
            mark(labels.insert((drawing, *h), i));
        }
    }
    conflicts
}

pub fn classify(
    rows: &[Source],
    pos: usize,
    book: &Book,
    lib: &SymbolLibrary,
    kind: &str,
    writable: bool,
) -> Finding {
    let Some(s) = rows.get(pos) else {
        return Finding::Protected;
    };
    let finding = classify_source(s, book, lib, kind, writable);
    if finding == Finding::MissingPart && conflicts(rows).contains(&s.id()) {
        return Finding::Ambiguous;
    }
    finding
}

fn classify_source(
    s: &Source,
    book: &Book,
    lib: &SymbolLibrary,
    kind: &str,
    writable: bool,
) -> Finding {
    if !writable || lib.unavailable.is_some() {
        return Finding::ReadOnly;
    }
    let Some(Decision {
        group,
        choice: Choice::Missing { intent, reason },
        exception: false,
        ..
    }) = book.get(s)
    else {
        return Finding::Protected;
    };
    if s.ignored || *group != s.group() {
        return Finding::Protected;
    }
    if let Some(f) = unresolved(s) {
        return f;
    }
    if s.hash.is_empty()
        || !s.members.contains(&s.handle)
        || s.name.trim().is_empty()
        || intent.trim().is_empty()
        || reason.trim().is_empty()
        || s.mirrored
    {
        return Finding::Ambiguous;
    }
    if delivery_class(kind) != Some(s.class.as_str())
        || !engineering::project_types().is_ok_and(|types| types.contains(kind))
    {
        return Finding::WrongType;
    }
    let evidence = norm(&format!("{} {} {}", s.name, s.family, s.symbol));
    if let Some(style) = valve_style(&evidence) {
        if valve_style(&norm(kind)).is_some_and(|v| v != style)
            || valve_style(&norm(intent)).is_some_and(|v| v != style)
        {
            return Finding::WrongType;
        }
    }
    // A row requiring an individual view decision cannot be signed off
    // by the workshop. Let Book enforce the same group review conditions.
    if book
        .preview(
            std::slice::from_ref(s),
            0,
            Scope::Sheet,
            None,
            String::new(),
        )
        .is_err()
    {
        return Finding::Ambiguous;
    }
    let candidates = targets(lib);
    let reference = reference_path(s);
    let mut matches = candidates.iter().filter(|t| {
        t.title.trim().eq_ignore_ascii_case(intent.trim())
            || t.block.eq_ignore_ascii_case(s.name.trim())
            || t.block.eq_ignore_ascii_case(intent.trim())
            || lib.reference(&t.block).is_some_and(|r| r.path == reference)
    });
    match (matches.next(), matches.next()) {
        (_, Some(_)) => Finding::Ambiguous,
        (Some(t), None) if t.kind != kind => Finding::WrongType,
        (Some(_), None) => Finding::Available,
        _ => Finding::MissingPart,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Occurrence {
    pub drawing: PathBuf,
    pub hash: String,
    pub handle: u64,
    pub members: Vec<u64>,
    pub tag: String,
    pub labels: Vec<u64>,
    pub source: String,
    pub reason: String,
    pub class: String,
    pub symbol: String,
    pub variant: String,
    pub position: String,
    pub ports: usize,
}
impl Occurrence {
    fn capture(s: &Source, reason: &str) -> Self {
        Self {
            drawing: s.path.clone(),
            hash: s.hash.clone(),
            handle: s.handle,
            members: s.members.clone(),
            tag: s.tag.clone(),
            labels: s.labels.clone(),
            source: s.name.clone(),
            reason: reason.into(),
            class: s.class.clone(),
            symbol: s.symbol.clone(),
            variant: s.variant.clone(),
            position: format!("{:?}", s.at),
            ports: s.ports.len(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub pin: Pin,
    pub target: Target,
    pub ports: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Submit(Box<Submission>),
    Return,
    Reject,
    Approve,
    Withdraw,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub action: Action,
    pub actor: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    project: PathBuf,
    base: Option<Pin>,
    group: String,
    intent: String,
    kind: String,
    instances: BTreeMap<String, Occurrence>,
    history: Vec<Event>,
}

impl Request {
    pub fn intent(&self) -> &str {
        &self.intent
    }
    pub fn kind(&self) -> &str {
        &self.kind
    }
    pub fn base(&self) -> Option<&Pin> {
        self.base.as_ref()
    }
    pub fn instances(&self) -> &BTreeMap<String, Occurrence> {
        &self.instances
    }
    pub fn history(&self) -> &[Event] {
        &self.history
    }
    fn id(&self) -> Result<String, String> {
        Ok(digest(
            serde_json::to_vec(&(
                &self.project,
                &self.base,
                &self.group,
                &self.intent,
                &self.kind,
                &self.instances,
            ))
            .map_err(|_| "申请来源无法保存")?,
        ))
    }
    fn last(&self) -> Option<&Action> {
        self.history.last().map(|e| &e.action)
    }
    fn transition(&mut self, event: Event) -> Result<(), String> {
        if event.actor.trim().is_empty() || event.reason.trim().is_empty() {
            return Err("请记录经办人和依据".into());
        }
        match (self.last(), &event.action) {
            (None | Some(Action::Return), Action::Submit(item)) => {
                if item.target.kind != self.kind
                    || item.target.title.trim() != self.intent
                    || item.target.standard != item.pin.standard
                    || item.target.revision.is_empty()
                    || item.target.block.is_empty()
                    || item.pin.revision.is_empty()
                    || self
                        .base
                        .as_ref()
                        .is_some_and(|p| p == &item.pin || p.standard != item.pin.standard)
                    || self
                        .instances
                        .values()
                        .any(|s| s.ports > 0 && s.ports != item.ports)
                    || self
                        .history
                        .iter()
                        .any(|e| matches!(&e.action, Action::Submit(old) if old == item))
                {
                    return Err("请提交符合用途、连接点和标准的新修订".into());
                }
            }
            (Some(Action::Submit(_)), Action::Return | Action::Reject | Action::Approve) => {}
            (
                None | Some(Action::Submit(_) | Action::Return | Action::Approve),
                Action::Withdraw,
            ) => {}
            _ => return Err("申请状态已变化，请重新核对".into()),
        }
        self.history.push(event);
        Ok(())
    }
    fn eligible(&self, s: &Source, book: &Book, conflicts: &BTreeSet<String>) -> bool {
        let Some(Decision {
            group,
            choice: Choice::Missing { intent, reason },
            exception: false,
            ..
        }) = book.get(s)
        else {
            return false;
        };
        !conflicts.contains(&s.id())
            && s.path.parent() == Some(self.project.as_path())
            && intent.trim() == self.intent
            && group == &self.group
            && s.group() == self.group
            && unresolved(s).is_none()
            && !s.ignored
            && !s.mirrored
            && self.instances.get(&s.id()) == Some(&Occurrence::capture(s, reason))
            && book
                .preview(
                    std::slice::from_ref(s),
                    0,
                    Scope::Sheet,
                    None,
                    String::new(),
                )
                .is_ok()
            && delivery_class(&self.kind) == Some(s.class.as_str())
    }
    pub(crate) fn check_sources(&self, rows: &[Source], book: &Book) -> Result<(), String> {
        let conflicts = conflicts(rows);
        let mut found = BTreeSet::new();
        for s in rows {
            let key = s.id();
            if self.instances.contains_key(&key)
                && (!found.insert(key) || !self.eligible(s, book, &conflicts))
            {
                return Err("申请来源或缺件记录已变化，请重新核对".into());
            }
        }
        if found.len() != self.instances.len() {
            return Err("申请来源不完整，请重新核对".into());
        }
        Ok(())
    }

    fn binding(&self, id: &str, exception: bool) -> Result<Decision, String> {
        Ok(Decision {
            group: self.group.clone(),
            choice: Choice::Bound(self.approved()?.target.clone()),
            exception,
            reason: format!("补库复核 {id} · 修订记录 {}", self.history.len()),
        })
    }
    fn approved(&self) -> Result<&Submission, String> {
        match self.history.as_slice() {
            [.., Event {
                action: Action::Submit(s),
                ..
            }, Event {
                action: Action::Approve,
                ..
            }] => Ok(s),
            _ => Err("本次修订尚未获准或已撤回".into()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Workshop(BTreeMap<String, Request>);

/// A preview remains private until confirmation rechecks both the project and the request.
#[derive(Debug)]
pub struct Rebind {
    id: String,
    approval: String,
    selected: BTreeSet<String>,
    positions: Vec<usize>,
    preview: Preview,
}
impl Rebind {
    pub fn affected(&self) -> &[usize] {
        &self.positions
    }
    // Book indexes the exact reviewed subset. The public positions are
    // relative to the caller's inventory. Never widen a subset to a group.
    fn apply(&self, rows: &[Source], book: &mut Book) -> Result<(), String> {
        let subset = self
            .positions
            .iter()
            .map(|&i| rows.get(i).cloned().ok_or("来源已变化"))
            .collect::<Result<Vec<_>, _>>()?;
        book.apply(&subset, &self.preview)
    }

    pub(crate) fn decision(&self) -> &Decision {
        self.preview.decision.as_deref().expect("binding")
    }

    pub fn target(&self) -> &Target {
        match &self.decision().choice {
            Choice::Bound(t) => t,
            _ => unreachable!(),
        }
    }
}

fn catalogue_pin(lib: &SymbolLibrary) -> Result<Pin, String> {
    let c = lib.catalogue().ok_or("请先提供项目版元件库")?;
    Ok(Pin {
        standard: c.standard.clone(),
        revision: c.revision.clone(),
    })
}

fn inspect(lib: &SymbolLibrary, target: &Target) -> Result<Submission, String> {
    if !targets(lib).contains(target) {
        return Err("未找到所选版本的元件".into());
    }
    let def = lib.preview(&target.block).ok_or("缺少符号定义")?;
    let mut names = BTreeSet::new();
    if def.geometry.is_empty()
        || !def.default_scale.is_finite()
        || def.default_scale <= 0.
        || def.geometry.iter().any(|g| match g {
            Geometry::Line { from, to } => {
                from == to || from.iter().chain(to).any(|v| !v.is_finite())
            }
            Geometry::Polyline { points, .. } => {
                points.len() < 2
                    || points.iter().all(|p| *p == points[0])
                    || points.iter().flatten().any(|v| !v.is_finite())
            }
            Geometry::Circle { center, radius } => {
                !radius.is_finite() || *radius <= 0. || center.iter().any(|v| !v.is_finite())
            }
            Geometry::Arc {
                center,
                radius,
                start_deg,
                end_deg,
            } => {
                !radius.is_finite()
                    || *radius <= 0.
                    || center.iter().any(|v| !v.is_finite())
                    || !start_deg.is_finite()
                    || !end_deg.is_finite()
                    || start_deg == end_deg
            }
            Geometry::Text { value, at, height } => {
                value.trim().is_empty()
                    || at.iter().any(|v| !v.is_finite())
                    || !height.is_finite()
                    || *height <= 0.
            }
        })
        || def
            .geometry
            .iter()
            .all(|g| matches!(g, Geometry::Text { .. }))
        || def.ports.iter().any(|p| {
            p.name.trim().is_empty()
                || !names.insert(p.name.trim().to_lowercase())
                || p.at.iter().any(|v| !v.is_finite())
        })
        || (target.kind.starts_with("VALVE") && def.ports.len() < 2)
    {
        return Err("请核对符号几何和连接点".into());
    }
    Ok(Submission {
        pin: catalogue_pin(lib)?,
        target: target.clone(),
        ports: def.ports.len(),
    })
}

impl Workshop {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Reimporting an identical record is a no-op. Never overwrite a forked
    /// audit trail or replace a withdrawn decision with a previous approval.
    pub fn import(
        &mut self,
        dir: &Path,
        incoming: &Workshop,
        writable: bool,
    ) -> Result<usize, String> {
        if !writable {
            return Err("当前只读".into());
        }
        incoming.validate(dir)?;
        let mut staged = self.clone();
        let mut count = 0;
        for (key, next) in &incoming.0 {
            if let Some(previous) = staged.0.get(key) {
                if previous == next {
                    continue;
                }
                if !next.history.starts_with(&previous.history) {
                    return Err("审核历史冲突，请保留原记录".into());
                }
            }
            staged.0.insert(key.clone(), next.clone());
            count += 1;
        }
        *self = staged;
        Ok(count)
    }

    pub fn requests(&self) -> &BTreeMap<String, Request> {
        &self.0
    }

    /// Hand off one request without copying unrelated drawings or reviews.
    pub(crate) fn for_request(&self, id: &str) -> Result<Self, String> {
        let request = self.0.get(id).ok_or("找不到缺件申请")?;
        Ok(Self(BTreeMap::from([(id.to_owned(), request.clone())])))
    }

    pub fn request(
        &mut self,
        rows: &[Source],
        book: &Book,
        pos: usize,
        kind: &str,
        lib: &SymbolLibrary,
        writable: bool,
    ) -> Result<String, String> {
        if !writable {
            return Err("当前只读".into());
        }
        let root = project_root(rows).ok_or("请在同一项目中登记缺件")?;
        engineering::verify(&root, lib)?;
        let base = engineering::pin(&root)?;
        self.collect(rows, book, pos, kind, lib, base)
    }

    fn collect(
        &mut self,
        rows: &[Source],
        book: &Book,
        pos: usize,
        kind: &str,
        lib: &SymbolLibrary,
        base: Option<Pin>,
    ) -> Result<String, String> {
        let first = rows.get(pos).ok_or("请选择缺件")?;
        let conflicts = conflicts(rows);
        if conflicts.contains(&first.id()) {
            return Err("位号或位号来源有争用".into());
        }
        let finding = classify_source(first, book, lib, kind, true);
        match finding {
            Finding::MissingPart => {}
            Finding::MissingTag => return Err("请先核对原文位号".into()),
            Finding::Ambiguous => return Err("来源或候选有歧义".into()),
            Finding::WrongType => return Err("元件用途与识别类型不符".into()),
            Finding::Available => return Err("已有对应元件，请直接复核".into()),
            Finding::ReadOnly => return Err("当前只读或元件库不可用".into()),
            Finding::Protected => return Err("请先核对缺件登记及人工例外".into()),
        }
        let Some(Choice::Missing { intent, .. }) = book.get(first).map(|d| &d.choice) else {
            return Err("请登记缺件".into());
        };
        let mut req = Request {
            project: first.path.parent().ok_or("缺少项目目录")?.into(),
            base,
            group: first.group(),
            intent: intent.trim().into(),
            kind: kind.into(),
            instances: BTreeMap::new(),
            history: vec![],
        };
        for s in rows {
            if s.path.parent() != Some(req.project.as_path()) || s.group() != req.group {
                continue;
            }
            let Some(Decision {
                choice: Choice::Missing { intent, reason },
                ..
            }) = book.get(s)
            else {
                continue;
            };
            if intent.trim() != req.intent
                || conflicts.contains(&s.id())
                || classify_source(s, book, lib, kind, true) != Finding::MissingPart
            {
                continue;
            }
            if req
                .instances
                .insert(s.id(), Occurrence::capture(s, reason))
                .is_some()
            {
                return Err("来源实例重复".into());
            }
        }
        let id = req.id()?;
        self.0.entry(id.clone()).or_insert(req);
        Ok(id)
    }

    /// A02 supplies a candidate library without changing the installed version.
    pub fn submit(
        &mut self,
        id: &str,
        lib: &SymbolLibrary,
        target: &Target,
        actor: &str,
        reason: &str,
    ) -> Result<(), String> {
        let item = inspect(lib, target)?;
        self.record(id, Action::Submit(Box::new(item)), actor, reason)
    }

    fn record(
        &mut self,
        id: &str,
        action: Action,
        actor: &str,
        reason: &str,
    ) -> Result<(), String> {
        self.0
            .get_mut(id)
            .ok_or("找不到缺件申请")?
            .transition(Event {
                action,
                actor: actor.into(),
                reason: reason.into(),
            })
    }

    /// Decisions address the exact revision shown to the reviewer.
    pub fn review(
        &mut self,
        id: &str,
        generation: usize,
        action: Action,
        actor: &str,
        reason: &str,
    ) -> Result<(), String> {
        let req = self.0.get(id).ok_or("找不到缺件申请")?;
        if req.history.len() != generation || matches!(action, Action::Submit(_)) {
            return Err("请重新核对修订".into());
        }
        self.record(id, action, actor, reason)
    }

    /// Re-evaluate against the installed project revision. An ineligible peer
    /// is omitted from suggestions, never silently dropped from a confirmation.
    pub fn affected(
        &self,
        id: &str,
        rows: &[Source],
        book: &Book,
        lib: &SymbolLibrary,
    ) -> Result<Vec<usize>, String> {
        let project = project_root(rows).ok_or("请在同一项目中复核")?;
        engineering::verify(&project, lib)?;
        let pin = engineering::pin(&project)?.ok_or("请先明确选用获准项目版")?;
        let req = self.0.get(id).ok_or("找不到缺件申请")?;
        let item = req.approved()?;
        if req.project != project || item.pin != pin || inspect(lib, &item.target)? != *item {
            return Err("当前项目未选用获准版本".into());
        }
        let ts = targets(lib);
        let decision = req.binding(id, false)?;
        let conflicts = conflicts(rows);
        Ok(rows
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                req.eligible(s, book, &conflicts) && issue(s, &decision, lib, &ts).is_none()
            })
            .map(|(i, _)| i)
            .collect())
    }

    pub fn preview(
        &self,
        id: &str,
        rows: &[Source],
        book: &Book,
        selected: &BTreeSet<String>,
        lib: &SymbolLibrary,
    ) -> Result<Rebind, String> {
        let project = project_root(rows).ok_or("请在同一项目中复核")?;
        engineering::verify(&project, lib)?;
        let pin = engineering::pin(&project)?.ok_or("请先明确选用获准项目版")?;
        self.plan(id, rows, book, selected, lib, &pin)
    }

    fn plan(
        &self,
        id: &str,
        rows: &[Source],
        book: &Book,
        selected: &BTreeSet<String>,
        lib: &SymbolLibrary,
        pin: &Pin,
    ) -> Result<Rebind, String> {
        let req = self.0.get(id).ok_or("找不到缺件申请")?;
        let approved = req.approved()?;
        if pin != &approved.pin || inspect(lib, &approved.target)? != *approved {
            return Err("当前项目未选用获准版本".into());
        }
        let decision = req.binding(id, selected.len() == 1)?;
        let conflicts = conflicts(rows);
        let mut ids = BTreeSet::new();
        let mut affected = vec![];
        let ts = targets(lib);
        for (i, s) in rows.iter().enumerate() {
            let key = s.id();
            if !selected.contains(&key) {
                continue;
            }
            if !req.eligible(s, book, &conflicts) || !ids.insert(key) {
                return Err("来源或适用范围变化，请重新复核".into());
            }
            if let Some(msg) = issue(s, &decision, lib, &ts) {
                return Err(msg);
            }
            affected.push(i);
        }
        if ids.is_empty() || &ids != selected {
            return Err("请重新选择当前图纸中的受影响实例".into());
        }
        // Reuse the mapping review gate. It owns the source proofs, scope
        // checks and protected rows. Do not synthesize a Preview by hand.
        let subset: Vec<_> = affected.iter().map(|&i| rows[i].clone()).collect();
        let scope = if subset.len() == 1 {
            Scope::One
        } else {
            Scope::Batch
        };
        let preview = book.preview(&subset, 0, scope, Some(decision.choice), decision.reason)?;
        if preview.affected.len() != subset.len() || preview.protected != 0 {
            return Err("选中项含待核实例，请逐件复核".into());
        }
        Ok(Rebind {
            id: id.into(),
            approval: digest(serde_json::to_vec(&req.history).map_err(|e| e.to_string())?),
            selected: ids,
            positions: affected,
            preview,
        })
    }

    pub fn confirm(
        &self,
        rows: &[Source],
        book: &mut Book,
        plan: &Rebind,
        lib: &SymbolLibrary,
        writable: bool,
    ) -> Result<(), String> {
        if !writable {
            return Err("当前只读".into());
        }
        let now = self.preview(&plan.id, rows, book, &plan.selected, lib)?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut checked = BTreeSet::new();
            for &i in now.affected() {
                let source = &rows[i];
                if checked.insert((&source.path, &source.hash))
                    && crate::io::recovery::sha256_file(&source.path)? != source.hash
                {
                    return Err("图纸已换版，请重新核对".into());
                }
            }
        }
        if now.approval != plan.approval
            || now.positions != plan.positions
            || now.target() != plan.target()
        {
            return Err("审核记录已变更".into());
        }
        plan.apply(rows, book)
    }

    pub(super) fn validate(&self, dir: &Path) -> Result<(), String> {
        for (id, req) in &self.0 {
            if &req.id()? != id
                || req.project != dir
                || req.instances.is_empty()
                || req.intent.trim().is_empty()
                || req.kind.trim().is_empty()
            {
                return Err("缺件记录损坏或项目不一致".into());
            }
            for (key, source) in &req.instances {
                let row = Source {
                    path: source.drawing.clone(),
                    hash: source.hash.clone(),
                    handle: source.handle,
                    members: source.members.clone(),
                    ..Default::default()
                };
                if source.drawing.parent() != Some(dir)
                    || row.id() != *key
                    || source.hash.is_empty()
                    || source.tag.trim().is_empty()
                    || !source.members.contains(&source.handle)
                    || delivery_class(&req.kind) != Some(source.class.as_str())
                {
                    return Err("申请来源或元件类型损坏".into());
                }
            }
            let mut copy = req.clone();
            for event in std::mem::take(&mut copy.history) {
                copy.transition(event)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
