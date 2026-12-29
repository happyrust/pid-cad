//! Instance-only review evidence and provenance. Unattached text can be
//! excluded and restored, but is never a symbol or an author object.
use super::*;
use document::{Document, EntityType, Handle};

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewDetail {
    pub row: ValveEvidence,
    pub anchors: Vec<Point>,
    pub leaders: Vec<u64>,
    pub leader_ink: Vec<Stroke>,
    pub faces: Vec<Stroke>,
    pub alternatives: Vec<(u64, String)>,
    // Transient evidence from the frozen document, even when its tab has
    // never been opened. Not part of recognition or of the proof itself.
    embedded: Option<Box<EmbeddedBinding>>,
}

#[derive(Clone, Debug, PartialEq)]
struct EmbeddedBinding {
    decision: Option<Decision>,
    proof: Option<ReviewStamp>,
}

impl EmbeddedBinding {
    fn read(doc: &Document, handle: u64) -> Option<Self> {
        let author = crate::pid::persist::PidAuthor::load(doc, Handle::new(handle))?;
        let props: serde_json::Value = serde_json::from_str(&author.props).ok()?;
        if props.get("_legend_mapping").is_none() && props.get("_legend_source").is_none() {
            return None;
        }
        let decision = props
            .get("_legend_mapping")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let proof = props
            .get("_legend_source")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        Some(Self { decision, proof })
    }
}
pub fn has_mapping_evidence(doc: &Document, handle: u64) -> bool {
    EmbeddedBinding::read(doc, handle).is_some()
}

impl ReviewDetail {
    pub(super) fn from_row(
        doc: &Document,
        row: ValveEvidence,
        links: &BTreeMap<u64, Vec<u64>>,
    ) -> Self {
        let mut leaders = Vec::new();
        let mut leader_ink = Vec::new();
        let mut anchors = Vec::new();
        for &h in &row.text {
            let p = match doc.get_entity(Handle::new(h)) {
                Some(EntityType::Text(t)) => t
                    .alignment_point
                    .filter(|p| p.x != 0. || p.y != 0.)
                    .unwrap_or(t.insertion_point),
                Some(EntityType::MText(t)) => t.insertion_point,
                _ => continue,
            };
            anchors.push((p.x, p.y));
            for &a in links.get(&h).into_iter().flatten() {
                if let Some(EntityType::Leader(l)) = doc.get_entity(Handle::new(a)) {
                    leaders.push(a);
                    leader_ink.extend(
                        l.vertices
                            .windows(2)
                            .map(|w| ((w[0].x, w[0].y), (w[1].x, w[1].y))),
                    );
                }
            }
        }
        let faces = row
            .adjacent_faces
            .iter()
            .filter_map(|h| doc.get_entity(Handle::new(*h)))
            .filter_map(crate::io::pid_legend::straight_stroke)
            .collect();
        let alternatives = row
            .alternatives
            .iter()
            .filter_map(|&h| {
                let raw = match doc.get_entity(Handle::new(h))? {
                    EntityType::Text(t) => t.value.clone(),
                    EntityType::MText(t) => t.value.clone(),
                    _ => return None,
                };
                Some((h, raw))
            })
            .collect();
        Self {
            embedded: row
                .body
                .first()
                .and_then(|&h| EmbeddedBinding::read(doc, h))
                .map(Box::new),
            row,
            anchors,
            leaders,
            leader_ink,
            faces,
            alternatives,
        }
    }
}

impl Source {
    pub fn has_embedded_binding(&self) -> bool {
        self.review.as_ref().is_some_and(|r| r.embedded.is_some())
    }

    pub fn is_text(&self) -> bool {
        self.review.as_ref().is_some_and(|d| d.row.body.is_empty())
    }
    pub fn is_review_valve(&self) -> bool {
        !self.is_text()
            && (self.review.is_some()
                || matches!(self.family.as_str(), "gate" | "ball-valve" | "globe-valve")
                || crate::pid::valve::by_path(&self.symbol).is_some())
    }
    pub fn review_origin(&self) -> String {
        digest(format!(
            "{:?}|{}|{}",
            self.path,
            self.handle,
            self.is_text()
        ))
    }
    pub fn review_key(&self) -> String {
        digest(format!(
            "{}|{}|{:?}|{:?}|{:?}",
            self.id(),
            self.group(),
            self.labels,
            self.tag,
            self.review.as_ref().map(|r| (
                &r.row.raw,
                &r.row.views,
                &r.row.overlapping_text,
                &r.row.alternatives,
                &r.row.adjacent_faces,
                &r.alternatives,
                r.row.state,
                r.row.axis_deg,
                r.row.opposed_faces,
                &r.leaders
            ))
        ))
    }
    /// A live tab can change independently of the source file on disk.
    /// Explicit text handles must still refer to the exact inscription.
    pub fn text_matches(&self, doc: &Document) -> bool {
        let Some(d) = &self.review else { return true };
        self.labels == d.row.text
            && self.labels.len() == d.row.raw.len()
            && self.labels.iter().zip(&d.row.raw).all(|(&h, value)| {
                match doc.get_entity(Handle::new(h)) {
                    Some(EntityType::Text(t)) => t.value == *value,
                    Some(EntityType::MText(t)) => t.value == *value,
                    _ => false,
                }
            })
    }
    pub(super) fn view_evidence(&self) -> Option<(Option<i32>, bool, usize, bool)> {
        self.review.as_ref().map(|detail| {
            let row = &detail.row;
            (
                row.axis_deg,
                row.opposed_faces,
                row.adjacent_faces.len(),
                row.alternatives.is_empty(),
            )
        })
    }
    pub fn focus_handles(&self) -> Vec<u64> {
        let mut v = self.members.clone();
        v.push(self.handle);
        v.extend_from_slice(&self.labels);
        if let Some(d) = &self.review {
            v.extend_from_slice(&d.leaders);
            v.extend_from_slice(&d.row.adjacent_faces);
        }
        v.sort_unstable();
        v.dedup();
        v
    }
    /// The outer strokes are a prompt to inspect both project views. They
    /// never determine a fitting, its connections or an engineering verdict.
    pub fn needs_view_review(&self) -> bool {
        let Some(d) = &self.review else { return false };
        let row = &d.row;
        if row.state != ValveState::Paired
            || self.members.len() <= 1
            || row.views.iter().filter(|v| v.variant_supported).count() < 2
        {
            return false;
        }
        let Some((_, view)) = crate::pid::valve::by_path(&self.symbol) else {
            return false;
        };
        match view.connection_type {
            10001 => row.opposed_faces,
            10000 => row.adjacent_faces.is_empty(),
            _ => false,
        }
    }
    pub fn drawing_style(&self) -> &'static str {
        if self.is_text() {
            return "纯文字";
        }
        if self.review.is_none() {
            return "其他图例";
        }
        if self.name.starts_with("group ") {
            return "人工组合";
        }
        if self.name.starts_with("shape ") {
            return "散图元";
        }
        if self.members.len() == 1 {
            "图块"
        } else {
            "组合图元"
        }
    }
    pub fn valve_label(&self) -> &'static str {
        if self.is_text() {
            return "";
        }
        if let Some((family, _)) = crate::pid::valve::by_path(&self.symbol) {
            return label(&family.kind);
        }
        match self.family.as_str() {
            "gate" => "闸阀",
            "ball-valve" => "球阀",
            "globe-valve" => "截止阀",
            _ => "",
        }
    }
    pub fn review_state(&self) -> &'static str {
        match self.review.as_ref().map(|d| d.row.state) {
            Some(ValveState::Paired) if self.needs_view_review() => "型式待核",
            Some(ValveState::Paired) => "配对建议",
            Some(ValveState::Orphan) => "孤号",
            Some(ValveState::Disputed) => "争用或缺证",
            Some(ValveState::Conflict) => "型式冲突",
            Some(ValveState::Missing) => "缺号",
            Some(ValveState::Excluded) => "非位号建议",
            Some(ValveState::Provisional) => "断口推断",
            None => "其他图例",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewStamp {
    pub source: String,
    pub proof: String,
    pub members: Vec<u64>,
}
impl ReviewStamp {
    pub fn new(s: &Source) -> Self {
        Self {
            source: s.id(),
            proof: s.review_key(),
            members: s.members.clone(),
        }
    }
}

impl Book {
    pub fn stale_reason(&self, s: &Source) -> Option<&'static str> {
        if !s.is_review_valve() && !s.is_text() {
            return None;
        }
        if let Some(old) = self.proofs.get(&s.review_origin()) {
            if old.proof.is_empty() {
                return Some("旧决定缺少凭据或与记录冲突");
            }
            if old.members != s.members {
                return Some("图形成员已变化");
            }
            if old.source != s.id() {
                return Some("来源版本已变化");
            }
            if old.proof != s.review_key() {
                return Some("文字归属或选型证据已变化");
            }
        } else if self.items.contains_key(&s.id()) {
            return Some("旧决定缺少来源凭据");
        }
        None
    }
    pub fn review_status(&self, s: &Source, lib: &SymbolLibrary, ts: &[Target]) -> &'static str {
        if self.stale_reason(s).is_some() {
            return "已失效";
        }
        if s.is_text() {
            return if matches!(self.get(s).map(|d| &d.choice), Some(Choice::Ignore(_))) {
                "已排除"
            } else {
                "待复核"
            };
        }
        let decision = self.get(s);
        if s.needs_view_review() && decision.is_none() {
            return "待复核";
        }
        if decision.is_some_and(|d| {
            matches!(d.choice, Choice::Bound(_))
                && s.is_review_valve()
                && validate(s, d, lib, ts).is_err()
        }) {
            return "冲突";
        }
        status(s, decision, lib, ts)
    }
    pub fn import_frozen_binding(&mut self, s: &Source) {
        if let Some(binding) = s.review.as_ref().and_then(|r| r.embedded.as_deref()) {
            self.import_decision(s, binding.clone());
        }
    }

    pub fn import_binding(&mut self, doc: &Document, s: &Source) {
        if !s.is_text() {
            if let Some(binding) = EmbeddedBinding::read(doc, s.handle) {
                self.import_decision(s, binding);
            }
        }
    }

    fn import_decision(&mut self, s: &Source, binding: EmbeddedBinding) {
        let EmbeddedBinding { decision, proof } = binding;
        if s.is_review_valve() {
            let (Some(proof), Some(d)) = (proof, decision.as_ref()) else {
                self.proofs.insert(
                    s.review_origin(),
                    ReviewStamp {
                        source: s.id(),
                        members: s.members.clone(),
                        proof: String::new(),
                    },
                );
                return;
            };
            if proof != ReviewStamp::new(s) {
                self.proofs.insert(s.review_origin(), proof);
                return;
            }
            if self.stale_reason(s).is_some() || self.get(s).is_some_and(|saved| saved != d) {
                self.proofs.insert(
                    s.review_origin(),
                    ReviewStamp {
                        proof: String::new(),
                        ..proof
                    },
                );
                return;
            }
            self.proofs.insert(s.review_origin(), proof);
        }
        if let Some(d) = decision {
            self.items.insert(s.id(), d);
        }
    }
}
