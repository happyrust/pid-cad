//! Read-only review records. Drawing handles are scoped to the supplied
//! revision. The caller must never carry decisions across source hashes.
use super::super::recognize::SheetRecognition;
use crate::io::pid_legend::valve_tags;
use document::{Document, EntityType};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ValveState {
    Paired,
    Missing,
    Conflict,
    Disputed,
    Orphan,
    Excluded,
    Provisional,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ValveEvidence {
    /// The proposed catalogue entry, never evidence of installed availability.
    pub variant: Option<String>,
    /// Additional views from the pinned profile. These are options for
    /// review and must never be copied into the writer automatically.
    pub views: Vec<ValveView>,
    /// Coincident lettering remains separately locatable, including an
    /// unresolved second inscription at the same point.
    pub overlapping_text: Vec<u64>,
    pub symbol: Option<String>,
    pub axis_deg: Option<i32>,
    pub adjacent_faces: Vec<u64>,
    /// True only for one matching bar on each side, never for two on
    /// the same side. This is not a plant connection or a flow direction.
    pub opposed_faces: bool,
    pub state: ValveState,
    pub body: Vec<u64>,
    pub text: Vec<u64>,
    pub raw: Vec<String>,
    pub alternatives: Vec<u64>,
    pub at: (f64, f64),
    pub reason: &'static str,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ValveView {
    pub path: String,
    pub connection_type: u32,
    pub variant_supported: bool,
}

/// Only propose views for the recognized family. A matching profile is
/// evidence of a definition, not proof that the project has installed it.
fn profile_views(kind: &str, variant: Option<&str>) -> Vec<ValveView> {
    let code = match kind {
        "gate" => "VALVE_GATE",
        "ball-valve" => "VALVE_BALL",
        "globe-valve" => "VALVE_GLOBE",
        _ => return vec![],
    };
    let Some(def) = crate::pid::valve::by_kind(code) else {
        return vec![];
    };
    let map = crate::io::pid_publish::default_class_map();
    def.views
        .iter()
        .map(|view| ValveView {
            path: view.path.clone(),
            connection_type: view.connection_type,
            variant_supported: map.variants.iter().any(|v| {
                v.class == "PIDPipingComponent"
                    && Some(v.variant_id.as_str()) == variant
                    && v.symbol_paths
                        .iter()
                        .any(|path| path.replace('\\', "/") == view.path)
            }),
        })
        .collect()
}

pub(super) const UNRESOLVED_REASON: &str = "交叉阀体缺少完整位号，阀型待核";

pub fn valve_review(doc: &Document, rec: &SheetRecognition) -> Vec<ValveEvidence> {
    let mut out = Vec::new();
    let mut used = BTreeSet::new();
    let mut labels = Vec::new();
    for e in doc.model_space_entities() {
        let (text, p) = match e {
            EntityType::Text(t) => (
                t.value.as_str(),
                t.alignment_point
                    .filter(|p| p.x != 0. || p.y != 0.)
                    .unwrap_or(t.insertion_point),
            ),
            EntityType::MText(t) => (t.value.as_str(), t.insertion_point),
            _ => continue,
        };
        labels.push((
            e.common().handle.value(),
            text,
            (p.x, p.y),
            e.common().layer.as_str(),
        ));
    }
    let mut at_text = BTreeMap::new();
    for &(h, text, p, layer) in &labels {
        if valve_tags::token(text).is_some() {
            at_text
                .entry((text, layer, p.0.to_bits(), p.1.to_bits()))
                .or_insert_with(Vec::new)
                .push(h);
        }
    }
    let mut overlaps = BTreeMap::new();
    for same in at_text.values().filter(|group| group.len() > 1) {
        for &h in same {
            overlaps.insert(
                h,
                same.iter().copied().filter(|v| *v != h).collect::<Vec<_>>(),
            );
        }
    }
    let mut bodies = Vec::new();
    for s in &rec.symbols {
        used.extend(s.tag_handles.iter().copied());
        let family = match s.layer.as_str() {
            "gate" | "ball-valve" | "globe-valve" | valve_tags::UNRESOLVED => s.layer.as_str(),
            _ => match valve_tags::block_family(&s.source_block) {
                Some(f) => f,
                None => continue,
            },
        };
        if s.sppid_class != "PIDPipingComponent" {
            continue;
        }
        let Some(h) = s.entity_handle else { continue };
        bodies.push((h, s, family));
    }
    let upm = crate::io::pid_legend::symbol_units_per_mm(doc);
    let near = |p: (f64, f64), a: (f64, f64)| (p.0 - a.0).hypot(p.1 - a.1) <= 10. * upm;
    // Pair unattached rows by their own anchors. Preserve raw writing
    // order even when the drawing stores the number before the prefix.
    let split = valve_tags::split_rows(
        labels
            .iter()
            .enumerate()
            .filter(|(_, v)| !used.contains(&v.0))
            .map(|(i, v)| (i, v.1, v.3, v.2)),
        upm,
    );
    let mut extra = Vec::new();
    for (top, bottom) in split {
        let (h, prefix, at, _) = labels[top];
        let (k, suffix, _, _) = labels[bottom];
        let nearby: Vec<_> = bodies
            .iter()
            .filter(|(_, s, _)| near(at, s.at))
            .map(|(h, _, _)| *h)
            .collect();
        let (state, reason) = if nearby.is_empty() {
            (ValveState::Orphan, "两行位号缺少阀体")
        } else {
            (ValveState::Disputed, "两行位号归属待核")
        };
        extra.push(ValveEvidence {
            variant: None,
            views: vec![],
            overlapping_text: vec![],
            symbol: None,
            axis_deg: None,
            adjacent_faces: vec![],
            opposed_faces: false,
            state,
            body: vec![],
            text: vec![h, k],
            raw: vec![prefix.into(), suffix.into()],
            alternatives: nearby,
            at,
            reason,
        });
    }
    for &(_, s, kind) in &bodies {
        let mut conflict = false;
        let mut competing = false;
        let mut alternatives = Vec::new();
        let raw = s
            .tag_handles
            .iter()
            .filter_map(|h| labels.iter().find(|l| l.0 == *h).map(|l| l.1.to_owned()))
            .collect();
        for &(h, text, p, layer) in &labels {
            if used.contains(&h) || !near(p, s.at) || valve_tags::annotation_layer(layer) {
                continue;
            }
            if let Some((other, _)) = valve_tags::token(text) {
                conflict |= other != kind;
                competing |= other == kind;
                alternatives.push(h);
            }
        }
        let overlapping_text: Vec<_> = s
            .tag_handles
            .iter()
            .filter_map(|h| overlaps.get(h))
            .flatten()
            .copied()
            .collect();
        alternatives.extend(overlapping_text.iter().copied());
        alternatives.sort_unstable();
        alternatives.dedup();
        let weak =
            crate::io::pid_legend::loose_valve_hold(doc, kind, &s.source_block, &s.member_handles);
        let views = profile_views(kind, s.variant_id.as_deref());
        let selected = s.symbol_path.as_deref().map(|v| v.replace('\\', "/"));
        let supported = views
            .iter()
            .any(|v| v.variant_supported && Some(v.path.as_str()) == selected.as_deref());
        let unresolved = kind == valve_tags::UNRESOLVED;
        let (state, reason) = if unresolved {
            if conflict {
                (
                    ValveState::Conflict,
                    "交叉阀体的阀型与位号待核，邻近位号有冲突",
                )
            } else {
                (ValveState::Missing, UNRESOLVED_REASON)
            }
        } else if s.source_block == "shape labelled pipe gap" {
            (ValveState::Provisional, "断口和尺寸推断，缺少独立阀体")
        } else if let Some(reason) = weak {
            (ValveState::Disputed, reason)
        } else if !overlapping_text.is_empty() {
            (
                ValveState::Disputed,
                "同位文字存在多个句柄，保留阀体并核对文字归属",
            )
        } else if competing && s.tag.is_some() {
            (
                ValveState::Disputed,
                "另有未归属的同类位号，请逐件核对文字归属",
            )
        } else if !supported {
            (ValveState::Conflict, "当前变体或视图与项目类型不符")
        } else if s.tag.is_some() {
            (ValveState::Paired, "已配对，标准视图须另核")
        } else if conflict {
            (ValveState::Conflict, "邻近位号与阀型不符")
        } else if !alternatives.is_empty() {
            (ValveState::Disputed, "缺少唯一归属依据")
        } else {
            (ValveState::Missing, "缺少完整位号")
        };
        let (x, y, u, v) = s.bbox;
        let vertical = v - y > u - x;
        let length = (u - x).max(v - y);
        let width = (u - x).min(v - y);
        let project = |(x, y): (f64, f64)| if vertical { (y, x) } else { (x, y) };
        let (cx, cy) = project(s.at);
        let mut faces = Vec::new();
        let mut sides = [0usize; 2];
        if length > 0. && width > 0. {
            for entity in doc.model_space_entities() {
                let Some((p, q)) = crate::io::pid_legend::straight_stroke(entity) else {
                    continue;
                };
                let common = entity.common();
                let h = common.handle.value();
                if s.member_handles.contains(&h)
                    || common.invisible
                    || valve_tags::annotation_layer(&common.layer)
                    || doc
                        .layers
                        .get(&common.layer)
                        .is_some_and(|l| !l.is_visible() || !l.is_plottable)
                {
                    continue;
                }
                let (a, b) = project(p);
                let (c, d) = project(q);
                let gap = (a - cx).abs() - length * 0.5;
                if (a - c).abs() < length * 0.02
                    && (0.025..=0.22).contains(&(gap / length))
                    && ((b + d) * 0.5 - cy).abs() < width * 0.08
                    && (0.85..=1.15).contains(&((b - d).abs() / width))
                {
                    sides[usize::from(a > cx)] += 1;
                    faces.push(h);
                }
            }
        }
        let opposed_faces = sides == [1, 1];
        let reason = if state == ValveState::Paired && opposed_faces {
            "阀体两侧各有平行短线，复核法兰视图"
        } else {
            reason
        };
        out.push(ValveEvidence {
            variant: s.variant_id.clone().filter(|_| !unresolved),
            opposed_faces,
            views,
            overlapping_text,
            symbol: s.symbol_path.clone().filter(|_| !unresolved),
            axis_deg: if let Some(EntityType::Insert(i)) =
                doc.get_entity(document::Handle::new(s.entity_handle.unwrap_or_default()))
            {
                Some(i.rotation.to_degrees().round() as i32)
            } else if length > 1.2 * width {
                Some(if vertical { 90 } else { 0 })
            } else {
                None
            },
            adjacent_faces: faces,
            state,
            reason,
            body: s.member_handles.clone(),
            text: s.tag_handles.clone(),
            raw,
            alternatives,
            at: s.at,
        });
    }
    for &(h, text, p, layer) in &labels {
        if used.contains(&h) {
            continue;
        }
        let nearby: Vec<_> = bodies
            .iter()
            .filter(|(_, s, _)| near(p, s.at))
            .map(|(h, _, _)| *h)
            .collect();
        let overlapping_text = overlaps.get(&h).cloned().unwrap_or_default();
        let (state, reason) = if text.trim() == "XF00" && !nearby.is_empty() {
            (ValveState::Excluded, "当前阀门规则不接受该标注")
        } else if valve_tags::token(text).is_none() {
            let letters = text.bytes().take_while(u8::is_ascii_uppercase).count();
            let tail = &text[letters..];
            if valve_tags::family(&text[..letters]).is_none()
                || tail.bytes().take_while(u8::is_ascii_digit).count() < 4
            {
                continue;
            }
            (
                ValveState::Disputed,
                "复合、范围或未核后缀，保留原文逐条复核",
            )
        } else if valve_tags::annotation_layer(layer) {
            (ValveState::Excluded, "图例、表格、附注或尺寸层")
        } else if !overlapping_text.is_empty() {
            (ValveState::Disputed, "同位重复文字，缺少独立阀体归属")
        } else if nearby.is_empty() {
            (ValveState::Orphan, "未找到有据阀体")
        } else {
            (ValveState::Disputed, "邻近候选须逐件核实")
        };
        out.push(ValveEvidence {
            variant: None,
            views: vec![],
            overlapping_text,
            symbol: None,
            axis_deg: None,
            adjacent_faces: vec![],
            opposed_faces: false,
            state,
            body: vec![],
            text: vec![h],
            raw: vec![text.into()],
            alternatives: nearby,
            at: p,
            reason,
        });
    }
    out.extend(extra);
    out
}
