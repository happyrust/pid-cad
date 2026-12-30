//! Decisions about drawing symbols. An exported class is not a catalogue identity.
mod apply;
mod review;
mod source;
pub use review::*;
mod valve_review;
pub mod workshop;
pub use apply::*;
pub use valve_review::*;

mod storage;
use crate::pid::symbols::SymbolLibrary;
use serde::{Deserialize, Serialize};
pub use source::*;
use std::collections::BTreeMap;
pub use storage::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Target {
    pub standard: String,
    pub block: String,
    pub kind: String,
    pub revision: String,
    pub title: String,
    pub spec: String,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub target: Target,
    pub score: i32,
    pub reasons: Vec<String>,
    pub conflict: Option<String>,
}
fn norm(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn targets(lib: &SymbolLibrary) -> Vec<Target> {
    let mut out = Vec::new();
    for block in lib.block_names() {
        let Some(def) = lib.symbol(&block) else {
            continue;
        };
        let profile = lib.inline_mm(&block);
        let types = lib.types_of(&block);
        let rev = digest(
            serde_json::to_vec(&(lib.current_standard(), &block, def, &types, profile))
                .expect("catalogue"),
        );
        for kind in types {
            out.push(Target {
                block: block.clone(),
                standard: lib.current_standard().to_owned(),
                kind,
                revision: rev.clone(),
                title: def.label.clone(),
                spec: profile
                    .map(|p| format!("{} · {}°", p.nominal, p.angle_deg))
                    .unwrap_or_default(),
            });
        }
    }
    if let Some(catalogue) = lib.catalogue() {
        for (key, item) in &catalogue.entries {
            if !item.mapping {
                continue;
            }
            out.push(Target {
                standard: catalogue.standard.clone(),
                block: key.clone(),
                kind: item.kind.clone(),
                revision: item.revision.clone(),
                title: item.preview.label.clone(),
                spec: "图例核对 · 不自动接管".into(),
            });
        }
    }
    out
}
pub fn label(kind: &str) -> &str {
    match kind {
        "VALVE_BALL" => "球阀",
        "VALVE_GATE" => "闸阀",
        "VALVE_ISOLATION" => "隔离阀",
        "VALVE_GLOBE" => "截止阀",
        "VALVE" => "阀门",
        "VESSEL" => "容器",
        "PUMP" => "泵",
        "INSTRUMENT" => "仪表",
        "EQUIPMENT" => "设备",
        "INLINE_INSTRUMENT" => "在线仪表",
        "NOZZLE" => "管嘴",
        "PIPE_LINE" => "管线",
        "FITTING" => "管件",
        "TANK" => "储罐",
        "HEAT_EXCHANGER" => "换热器",
        "CONTROL_FUNCTION" => "控制功能",
        _ => "其他类型",
    }
}
pub fn delivery_class(kind: &str) -> Option<&'static str> {
    match kind {
        "VESSEL" => Some("PIDProcessVessel"),
        "PUMP" => Some("PIDMechanicalEquipment"),
        "TANK" | "EQUIPMENT" => Some("PIDProcessEquipment"),
        "HEAT_EXCHANGER" => Some("PIDHeatTransferEquipment"),
        "INSTRUMENT" => Some("PIDInstrument"),
        "INLINE_INSTRUMENT" => Some("PIDInlineInstrument"),
        "NOZZLE" => Some("PIDNozzle"),
        "CONTROL_FUNCTION" => Some("PIDControlSystemFunction"),
        s if s.starts_with("VALVE") || s == "FITTING" => Some("PIDPipingComponent"),
        _ => None,
    }
}
fn valve_style(value: &str) -> Option<&'static str> {
    for (style, alias) in [
        ("gate", "闸阀"),
        ("globe", "截止阀"),
        ("ball", "球阀"),
        ("check", "止回阀"),
        ("butterfly", "蝶阀"),
        ("controlvalve", "调节阀"),
    ] {
        if value.contains(style) || value.contains(alias) {
            return Some(style);
        }
    }
    None
}
/// A bubble may carry a generic pressure-gauge graphic even when its tag
/// explicitly names a transmitter. Resolve only the reviewed tag families.
fn reference_path(s: &Source) -> String {
    if s.family == "bubble" && s.class == "PIDInstrument" {
        let prefix: String = s
            .tag
            .trim()
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect::<String>()
            .to_ascii_uppercase();
        let leaf = match prefix.as_str() {
            "PT" => Some("Pressure/PT-Pressure Transmitter.sym"),
            "TT" => Some("Temperature/TT-Temperature Transmitter.sym"),
            _ => None,
        };
        if let Some(leaf) = leaf {
            return format!("Instrumentation/Off-Line/Without Implied Components/{leaf}");
        }
    }
    s.symbol.replace('\\', "/")
}

pub fn recommend(s: &Source, lib: &SymbolLibrary, ts: &[Target], query: &str) -> Vec<Candidate> {
    if s.is_text() {
        return Vec::new();
    }
    let mut choices = Vec::new();
    let evidence = norm(&format!("{} {} {}", s.name, s.family, s.symbol));
    let search = query.trim().to_lowercase();
    let reference = reference_path(s);
    for t in ts {
        let Some(def) = lib.preview(&t.block) else {
            continue;
        };
        let text = format!(
            "{} {} {} {} {}",
            t.title,
            t.block,
            label(&t.kind),
            t.kind,
            t.spec
        )
        .to_lowercase();
        if !search.is_empty() && !text.contains(&search) && !lib.matches_alias(&t.block, &search) {
            continue;
        }
        let mut why = Vec::new();
        let mut score = 0;
        let mut bad: Option<String> = None;
        if let Some(item) = lib.reference(&t.block) {
            let exact = !reference.is_empty() && reference == item.path;
            if exact {
                score += 125;
                why.push(if reference == s.symbol.replace('\\', "/") {
                    "原始符号完整路径一致".into()
                } else {
                    "仪表位号与变送器用途一致，需确认替换通用图形".into()
                });
            }
            if !exact && !search.is_empty() {
                why.push("请独立核对用途与规格".into());
            }
            if !exact && compatible_view(s, item) {
                why.push("同族备选视图，须仅此实例并填写选型依据".into());
            } else if !exact && search.is_empty() {
                // Multiple same-class references are not evidence for the specific item.
                continue;
            }
        }
        if s.name.eq_ignore_ascii_case(&t.block)
            || (lib.reference(&t.block).is_none()
                && !s.name.is_empty()
                && lib.matches_alias(&t.block, &s.name.to_lowercase()))
        {
            score += 100;
            why.push("块名或已核别名一致".into());
        }
        let target = norm(&text);
        let token = norm(def.id.as_str());
        if (!token.is_empty() && evidence.contains(&token))
            || (!t.title.is_empty() && evidence.contains(&norm(&t.title)))
        {
            score += 45;
            why.push("名称与符号定义相符".into());
        }
        if s.known && !s.class.is_empty() && delivery_class(&t.kind) == Some(s.class.as_str()) {
            score += 20;
            why.push("识别类别相符".into());
        }
        if !s.ink.is_empty() && s.shape == fingerprint(&symbol_strokes(def), "") {
            score += 60;
            why.push("归一化轮廓相符".into());
        }
        // A generic export icon (e.g. "Indicator") is weaker evidence than
        // an unambiguous functional suffix on the instrument's own tag.
        let prefix = s
            .tag
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_uppercase();
        if t.kind == "INSTRUMENT" {
            let function = match prefix.as_str() {
                "PT" | "LT" | "TT" | "FT" | "PDT" | "PIT" | "LIT" | "FIT" | "TIT" => {
                    Some("transmitter")
                }
                "PI" | "TI" | "LI" | "FI" | "PG" | "TG" | "LG" | "FG" => Some("indicator"),
                "PIC" | "TIC" | "LIC" | "FIC" | "PC" | "TC" | "LC" | "FC" => Some("controller"),
                _ => None,
            };
            if let Some(kind) = function {
                if target.contains(kind) {
                    score += 110;
                    why.push(format!("位号前缀 {prefix} 与仪表用途一致"));
                } else if ["transmitter", "indicator", "controller"]
                    .iter()
                    .any(|k| target.contains(k))
                {
                    bad = Some(format!("与位号前缀 {prefix} 的用途冲突"));
                }
            } else if !prefix.is_empty()
                && !s.name.eq_ignore_ascii_case(&t.block)
                && s.family == "bubble"
            {
                bad = Some("仅有仪表轮廓，缺少具体用途依据".into());
            }
        }
        if let (Some(a), Some(b)) = (valve_style(&evidence), valve_style(&target)) {
            if a != b {
                bad = Some("阀门用途不一致".into())
            }
        }
        if !s.ports.is_empty() {
            if s.ports.len() != def.ports.len() {
                bad = Some("连接点数量不一致".into())
            } else {
                score += 5;
                why.push(format!("{} 个连接点", s.ports.len()));
            }
        } else {
            why.push("原图连接点未核实".into());
        }
        if let Some(p) = lib.inline_mm(&t.block) {
            if !p.supported() || s.mirrored || s.angle != i32::from(p.angle_deg) {
                bad = Some("方向或镜像超出已验证范围".into())
            }
            if !s.nominal.is_empty() && norm(&p.nominal) != norm(&s.nominal) {
                bad = Some("规格待核实".into())
            }
        }
        if bad.is_none() && s.known && delivery_class(&t.kind) != Some(s.class.as_str()) {
            bad = Some("与识别类别不同，需核对改类依据".into())
        }
        if s.mirrored {
            why.push("镜像实例，单独核对流向".into());
        }
        if s.review.is_some() && lib.catalogue().is_some() && lib.reference(&t.block).is_none() {
            bad = Some("项目阀门需核准目录条目".into());
        }
        if let Some(reason) = &s.valve_hold {
            bad = Some(reason.clone());
        }
        choices.push(Candidate {
            target: t.clone(),
            score,
            reasons: why,
            conflict: bad,
        });
    }
    choices.sort_by_key(|c| (c.conflict.is_some(), std::cmp::Reverse(c.score)));
    choices
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    ReviewAgain,
    Bound(Target),
    Missing { intent: String, reason: String },
    Ignore(String),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub group: String,
    pub choice: Choice,
    pub exception: bool,
    pub reason: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Book {
    pub revision: u64,
    pub items: BTreeMap<String, Decision>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub proofs: BTreeMap<String, ReviewStamp>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    One,
    Sheet,
    Batch,
}
impl Scope {
    pub fn title(self) -> &'static str {
        match self {
            Self::One => "仅此实例",
            Self::Sheet => "本图同组",
            Self::Batch => "本批同组",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Preview {
    pub before: u64,
    pub scope: Scope,
    pub affected: Vec<usize>,
    /// Positions alone are not stable across reloads or a change of sheet.
    source_ids: Vec<String>,
    protected_ids: Vec<String>,
    selected: usize,
    pub skipped: Vec<(usize, &'static str)>,
    pub protected: usize,
    pub decision: Option<Box<Decision>>,
}
impl Book {
    pub fn get(&self, s: &Source) -> Option<&Decision> {
        if self.stale_reason(s).is_some() {
            return None;
        }
        self.items.get(&s.id())
    }
    pub fn preview(
        &self,
        all: &[Source],
        pos: usize,
        scope: Scope,
        choice: Option<Choice>,
        reason: String,
    ) -> Result<Preview, String> {
        let selected = all.get(pos).ok_or("请先选择来源符号")?;
        if matches!(&choice,Some(Choice::Ignore(x)) if x.trim().is_empty())
            || matches!(&choice,Some(Choice::Missing{intent,reason}) if intent.trim().is_empty()||reason.trim().is_empty())
        {
            return Err("请填写意向名称或处理原因".into());
        }
        if (selected.valve_hold.is_some() || selected.needs_view_review())
            && matches!(choice, Some(Choice::Ignore(_)))
        {
            return Err("待核阀门不可整件忽略".into());
        }
        if scope != Scope::One && self.stale_reason(selected).is_some() {
            return Err("失效记录须逐例复核，不能作为同组操作依据".into());
        }
        if scope != Scope::One && selected.needs_view_review() {
            return Err("型式待核项仅可逐例处理".into());
        }
        if selected.is_text()
            && (scope != Scope::One || !matches!(choice, None | Some(Choice::Ignore(_))))
        {
            return Err("原文仅可逐条排除或恢复核对".into());
        }
        let binding = matches!(choice, Some(Choice::Bound(_)));
        if binding {
            if selected.needs_view_review() && reason.trim().is_empty() {
                return Err("请仅选此实例并填写型式核对依据".into());
            }
            if let Some(reason) = &selected.valve_hold {
                return Err(reason.clone());
            }
        }
        let group = selected.group();
        let mut affected = Vec::new();
        let mut skipped = Vec::new();
        for (i, s) in all.iter().enumerate() {
            if (scope == Scope::One && pos != i)
                || (scope == Scope::Sheet && s.path != selected.path)
                || s.group() != group
            {
                continue;
            }
            if scope != Scope::One {
                let reason = if let Some(reason) = self.stale_reason(s) {
                    Some(reason)
                } else if s.valve_hold.is_some() {
                    Some("待核阀门")
                } else if s.needs_view_review() {
                    Some("须逐例核对型式")
                } else if s.is_text() {
                    Some("原文须逐条核对")
                } else if self.get(s).is_some_and(|d| {
                    d.exception || matches!(d.choice, Choice::Ignore(_) | Choice::ReviewAgain)
                }) {
                    Some("人工例外")
                } else if s.view_evidence() != selected.view_evidence() {
                    Some("选型证据不同")
                } else if s
                    .review
                    .as_ref()
                    .is_some_and(|v| !v.row.alternatives.is_empty())
                {
                    Some("邻近文字待核")
                } else {
                    None
                };
                if let Some(reason) = reason {
                    skipped.push((i, reason));
                    continue;
                }
            }
            affected.push(i);
        }
        if affected.is_empty() {
            return Err("本组均有人工例外或待核项，请逐件复核".into());
        }
        Ok(Preview {
            before: self.revision,
            scope,
            selected: pos,
            source_ids: affected.iter().map(|&i| all[i].review_key()).collect(),
            affected,
            protected: skipped.len(),
            protected_ids: skipped.iter().map(|&(i, _)| all[i].review_key()).collect(),
            skipped,
            decision: choice.map(|choice| {
                Box::new(Decision {
                    group,
                    choice,
                    exception: scope == Scope::One,
                    reason,
                })
            }),
        })
    }
    pub fn apply(&mut self, all: &[Source], preview: &Preview) -> Result<(), String> {
        if self.revision != preview.before {
            return Err("映射已变更，请重新预览".into());
        }
        if preview.source_ids.len() != preview.affected.len() {
            return Err("预览范围已变化，请重新核对".into());
        }
        let expected = self.preview(
            all,
            preview.selected,
            preview.scope,
            preview.decision.as_ref().map(|d| d.choice.clone()),
            preview
                .decision
                .as_ref()
                .map(|d| d.reason.clone())
                .unwrap_or_default(),
        )?;
        if expected.skipped != preview.skipped
            || expected.protected_ids != preview.protected_ids
            || expected.affected != preview.affected
            || expected.decision != preview.decision
            || expected.source_ids != preview.source_ids
        {
            return Err("范围、来源或选型证据已变化，请重新预览".into());
        }
        let mut changed = self.items.clone();
        let mut proofs = self.proofs.clone();
        for (&i, id) in preview.affected.iter().zip(&preview.source_ids) {
            let s = all.get(i).ok_or("实例已变化")?;
            if s.review_key() != *id {
                return Err("图纸版本或实例已变化，请重新预览".into());
            }
            if s.is_review_valve() || s.is_text() {
                // A legacy reference may belong to an older file revision.
                // Retain it for inspection. Never delete another entry using
                // a key supplied by untrusted metadata.
                proofs.remove(&s.review_origin());
                if preview.decision.is_some() || s.ignored {
                    proofs.insert(s.review_origin(), ReviewStamp::new(s));
                }
            }
            if let Some(decision) = preview.decision.as_deref() {
                if matches!(decision.choice, Choice::Bound(_)) {
                    if let Some(reason) = &s.valve_hold {
                        return Err(reason.clone());
                    }
                }
                if decision.group != s.group() {
                    return Err("分组已变化，请重新预览".into());
                }
                changed.insert(s.id(), decision.clone());
            } else {
                if s.ignored {
                    changed.insert(
                        s.id(),
                        Decision {
                            group: s.group(),
                            choice: Choice::ReviewAgain,
                            exception: true,
                            reason: "恢复核对".into(),
                        },
                    );
                } else {
                    changed.remove(&s.id());
                }
            }
        }
        self.items = changed;
        self.proofs = proofs;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
}
pub fn status(
    s: &Source,
    d: Option<&Decision>,
    lib: &SymbolLibrary,
    ts: &[Target],
) -> &'static str {
    match d.map(|d| &d.choice) {
        Some(Choice::Bound(_) | Choice::Missing { .. }) | None if s.valve_hold.is_some() => {
            "待复核"
        }
        Some(Choice::Missing { .. })
            if s.tag.trim().is_empty()
                || (s.class == "PIDPipingComponent" && s.labels.is_empty()) =>
        {
            "待复核"
        }
        Some(Choice::Bound(t)) => {
            if ts.contains(t) && d.is_some_and(|d| d.group == s.group()) {
                "已确认"
            } else {
                "冲突"
            }
        }
        Some(Choice::Ignore(_)) => "已忽略",
        Some(Choice::ReviewAgain) => "待复核",
        Some(Choice::Missing { intent, .. }) => {
            if ts.iter().any(|t| t.title == *intent) {
                "待复核"
            } else {
                "待补库"
            }
        }
        None if s.ignored => "已忽略",
        None => {
            let cs = recommend(s, lib, ts, "");
            let mut it = cs.iter().filter(|c| c.score >= 20 && c.conflict.is_none());
            match it.next() {
                Some(a) if it.next().is_some_and(|b| a.score == b.score) => "冲突",
                Some(_) => "待确认",
                None if cs.iter().any(|c| c.score >= 45 && c.conflict.is_some()) => "冲突",
                None => "待补库",
            }
        }
    }
}
#[cfg(test)]
mod tests;
