//! A source is scoped to one drawing revision. Only a group signature is portable.
use super::super::{default_legend_class_map, recognise_sppid_sheet, ConfidenceThresholds};
use document::{Document, EntityType, Handle};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub type Point = (f64, f64);
pub type Stroke = (Point, Point);
pub type Bounds = (f64, f64, f64, f64);
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub path: PathBuf,
    pub hash: String,
    pub handle: u64,
    pub members: Vec<u64>,
    pub labels: Vec<u64>,
    /// A type choice alone cannot resolve this instance's text or geometry.
    /// Old saved inventories deserialize with no invented decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valve_hold: Option<String>,
    /// Transient drawing evidence. Never round-trip recognition from a saved decision.
    #[serde(skip)]
    pub review: Option<Box<super::ReviewDetail>>,
    pub name: String,
    pub layer: String,
    pub family: String,
    pub tag: String,
    pub lines: Vec<String>,
    pub class: String,
    pub variant: String,
    pub symbol: String,
    pub nominal: String,
    pub shape: String,
    pub angle: i32,
    pub mirrored: bool,
    pub scale: Point,
    pub at: Point,
    pub bounds: Bounds,
    pub known: bool,
    pub ignored: bool,
    pub confidence: f64,
    pub ports: Vec<Point>,
    pub ink: Vec<Stroke>,
    pub context: Vec<Stroke>,
}

pub fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}
impl Source {
    pub fn id(&self) -> String {
        if self.is_text() {
            return digest(format!(
                "text|{:?}|{}|{:?}",
                self.path, self.hash, self.labels
            ));
        }
        digest(format!(
            "{:?}|{}|{:X}|{:?}",
            self.path, self.hash, self.handle, self.members
        ))
    }
    pub fn group(&self) -> String {
        if self.is_text() {
            return self.id();
        }
        let prefix = self
            .tag
            .trim()
            .chars()
            .take_while(|c| c.is_alphabetic())
            .collect::<String>()
            .to_uppercase();
        digest(format!(
            "{:?}",
            (
                &self.shape,
                &self.family,
                &self.class,
                &self.variant,
                &self.symbol,
                self.mirrored,
                self.angle,
                &self.nominal,
                prefix,
                self.ports.len(),
                self.ignored
            )
        ))
    }
}

fn segments(entity: &EntityType) -> Vec<Stroke> {
    match entity {
        EntityType::Line(l) => vec![((l.start.x, l.start.y), (l.end.x, l.end.y))],
        EntityType::Circle(c) => arc(
            (c.center.x, c.center.y),
            c.radius,
            0.,
            std::f64::consts::TAU,
        ),
        EntityType::Arc(a) => arc(
            (a.center.x, a.center.y),
            a.radius,
            a.start_angle,
            a.end_angle,
        ),
        EntityType::LwPolyline(p) => {
            let pts: Vec<_> = p
                .vertices
                .iter()
                .map(|v| (v.location.x, v.location.y))
                .collect();
            let mut lines: Vec<_> = pts.windows(2).map(|v| (v[0], v[1])).collect();
            if p.is_closed && pts.len() > 2 {
                lines.push((pts[pts.len() - 1], pts[0]))
            }
            lines
        }
        _ => Vec::new(),
    }
}
fn arc(center: Point, r: f64, start: f64, mut end: f64) -> Vec<Stroke> {
    if end <= start {
        end += std::f64::consts::TAU;
    }
    let point = |i| {
        let a = start + (end - start) * f64::from(i) / 32.;
        (center.0 + r * a.cos(), center.1 + r * a.sin())
    };
    (0..32).map(|i| (point(i), point(i + 1))).collect()
}
pub fn bounds(lines: &[Stroke]) -> Option<Bounds> {
    lines
        .iter()
        .flat_map(|(a, b)| [*a, *b])
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .map(|p| (p.0, p.1, p.0, p.1))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}
pub fn fingerprint(ink: &[Stroke], fallback: &str) -> String {
    let Some((l, b, r, t)) = bounds(ink) else {
        return digest(fallback.to_uppercase());
    };
    let f = 1000. / (r - l).max(t - b).max(1e-10);
    let xy = |(x, y): Point| (((x - l) * f).round() as i32, ((y - b) * f).round() as i32);
    let mut parts: Vec<_> = ink
        .iter()
        .map(|&(a, b)| {
            let (a, b) = (xy(a), xy(b));
            (a.min(b), a.max(b))
        })
        .collect();
    parts.sort_unstable();
    digest(format!("{parts:?}"))
}
pub fn symbol_strokes(def: &crate::pid::symbols::SymbolDefinition) -> Vec<Stroke> {
    def.block_entities().iter().flat_map(segments).collect()
}

fn trace(doc: &Document, ent: &EntityType, depth: u8) -> Vec<Stroke> {
    let EntityType::Insert(ins) = ent else {
        return segments(ent);
    };
    if depth == 0 {
        return vec![];
    }
    let Some(block) = doc.block_records.get(&ins.block_name) else {
        return vec![];
    };
    let (sin, cos) = ins.rotation.sin_cos();
    let world = |(x, y): Point| {
        let dx = (x - block.base_point.x) * ins.x_scale();
        let dy = (y - block.base_point.y) * ins.y_scale();
        (
            ins.insert_point.x + dx * cos - dy * sin,
            ins.insert_point.y + dy * cos + dx * sin,
        )
    };
    doc.entities_in_block(&ins.block_name)
        .flat_map(|m| trace(doc, m, depth - 1))
        .take(4096)
        .map(|(a, b)| (world(a), world(b)))
        .collect()
}

pub fn scan(doc: &Document, path: &Path, hash: &str) -> Vec<Source> {
    let map = default_legend_class_map();
    let rec = recognise_sppid_sheet(doc, map, ConfidenceThresholds::default());
    inventory(doc, path, hash, &rec)
}
pub fn inventory(
    doc: &Document,
    path: &Path,
    hash: &str,
    rec: &super::super::recognize::SheetRecognition,
) -> Vec<Source> {
    inventory_rows(doc, path, hash, rec, false)
}

/// The review page also needs unattached inscriptions. Keep them outside
/// the recognition/author inventory and give them no geometry ownership.
pub fn review_inventory(
    doc: &Document,
    path: &Path,
    hash: &str,
    rec: &super::super::recognize::SheetRecognition,
) -> Vec<Source> {
    inventory_rows(doc, path, hash, rec, true)
}
pub fn review_scan(doc: &Document, path: &Path, hash: &str) -> Vec<Source> {
    let rec = recognise_sppid_sheet(
        doc,
        default_legend_class_map(),
        ConfidenceThresholds::default(),
    );
    review_inventory(doc, path, hash, &rec)
}

fn inventory_rows(
    doc: &Document,
    path: &Path,
    hash: &str,
    rec: &super::super::recognize::SheetRecognition,
    include_text: bool,
) -> Vec<Source> {
    let map = default_legend_class_map();
    let mut by_handle = BTreeMap::<u64, Source>::new();
    let mut owned = BTreeSet::<u64>::new();
    for s in &rec.symbols {
        let Some(h) = s.entity_handle else { continue };
        if !s.known {
            continue;
        }
        let family =
            super::super::promote::sppid_class_to_author_type(&s.sppid_class, &s.source_block)
                .unwrap_or("")
                .to_owned();
        let mut members = s.member_handles.clone();
        members.push(h);
        members.sort_unstable();
        members.dedup();
        owned.extend(members.iter().copied());
        by_handle.insert(
            h,
            Source {
                handle: h,
                members,
                labels: s.tag_handles.clone(),
                name: s.source_block.clone(),
                layer: s.layer.clone(),
                family,
                tag: s.tag.clone().unwrap_or_default(),
                lines: s.lines.clone(),
                class: s.sppid_class.clone(),
                variant: s.variant_id.clone().unwrap_or_default(),
                symbol: s.symbol_path.clone().unwrap_or_default(),
                nominal: s.nominal_diameter.clone().unwrap_or_default(),
                at: s.at,
                bounds: s.bbox,
                known: true,
                confidence: s.confidence,
                ..Default::default()
            },
        );
    }
    let legacy = crate::io::pid_legend::recognise(doc, &crate::io::pid_legend::Rules::load());
    for s in &legacy.symbols {
        let Some(h) = s.handles.first().map(|h| h.value()) else {
            continue;
        };
        if let Some(rec) = by_handle.get_mut(&h) {
            if !s.class.is_empty() && s.known {
                rec.family = s.class.clone()
            }
            continue;
        }
        if s.handles.iter().any(|h| owned.contains(&h.value())) {
            continue;
        }
        let mut members: Vec<_> = s.handles.iter().map(|h| h.value()).collect();
        members.sort_unstable();
        members.dedup();
        owned.extend(members.iter().copied());
        by_handle.insert(
            h,
            Source {
                handle: h,
                members,
                labels: s.tag_handles.iter().map(|h| h.value()).collect(),
                family: s.class.clone(),
                name: s.source.clone(),
                tag: s.tag.clone().unwrap_or_default(),
                lines: s.lines.clone(),
                at: s.at,
                bounds: s.bbox,
                ignored: map.is_legacy_ignored(&s.class),
                ..Default::default()
            },
        );
    }
    for loc in legacy
        .exceptions
        .unknown_shapes
        .values()
        .flatten()
        .chain(legacy.exceptions.unknown_blocks.values().flatten())
    {
        if loc.handles.iter().any(|h| owned.contains(&h.value())) {
            continue;
        }
        let Some(h) = loc.handles.first().map(|h| h.value()) else {
            continue;
        };
        let members: Vec<_> = loc.handles.iter().map(|h| h.value()).collect();
        owned.extend(members.iter().copied());
        by_handle.insert(
            h,
            Source {
                handle: h,
                members,
                name: loc.value.clone(),
                at: loc.at,
                bounds: loc.bbox,
                ..Default::default()
            },
        );
    }
    for e in doc.model_space_entities() {
        if let EntityType::Insert(i) = e {
            let h = i.common.handle.value();
            if !owned.contains(&h) {
                by_handle.insert(
                    h,
                    Source {
                        handle: h,
                        members: vec![h],
                        name: i.block_name.clone(),
                        at: (i.insert_point.x, i.insert_point.y),
                        ..Default::default()
                    },
                );
            }
        }
    }
    // Review by exact source members. Group signatures deliberately do
    // not carry this decision across a drawing revision or another valve.
    let mut notes = Vec::new();
    let mut leaders = BTreeMap::<u64, Vec<u64>>::new();
    if include_text {
        for e in doc.model_space_entities() {
            if let EntityType::Leader(l) = e {
                if !l.annotation_handle.is_null() {
                    leaders
                        .entry(l.annotation_handle.value())
                        .or_default()
                        .push(l.common.handle.value());
                }
            }
        }
    }
    for row in super::valve_review(doc, rec) {
        let Some(&h) = row.body.first() else {
            if include_text && !row.text.is_empty() {
                let handle = row.text[0];
                let layer = doc
                    .get_entity(Handle::new(handle))
                    .map(|e| e.common().layer.clone())
                    .unwrap_or_default();
                notes.push(Source {
                    path: path.to_owned(),
                    hash: hash.into(),
                    handle,
                    layer,
                    labels: row.text.clone(),
                    name: row.raw.join(" / "),
                    at: row.at,
                    review: Some(Box::new(super::ReviewDetail::from_row(doc, row, &leaders))),
                    ..Default::default()
                });
            }
            continue;
        };
        let Some(source) = by_handle.get_mut(&h) else {
            continue;
        };
        if !matches!(row.state, super::ValveState::Paired) && !source.name.starts_with("group ") {
            source.valve_hold = Some(row.reason.to_owned());
        }
        if include_text {
            if !row.body.contains(&source.handle)
                || row.text != source.labels
                || row.body.iter().copied().collect::<BTreeSet<_>>()
                    != source.members.iter().copied().collect::<BTreeSet<_>>()
            {
                source.valve_hold = Some("候选与当前成员或文字来源不一致".into());
            }
            source.review = Some(Box::new(super::ReviewDetail::from_row(doc, row, &leaders)));
        }
    }
    let mut out: Vec<_> = by_handle.into_values().collect();
    for s in &mut out {
        s.path = path.to_owned();
        s.hash = hash.into();
        s.scale = (1., 1.);
        // Mixed sheets may list a loose body only in the legacy inventory.
        // Keep the hold even without a fused review, preserving any conflict.
        if s.family == crate::io::pid_legend::valve_tags::UNRESOLVED {
            s.known = false;
            s.variant.clear();
            s.symbol.clear();
            s.valve_hold
                .get_or_insert_with(|| super::valve_review::UNRESOLVED_REASON.to_owned());
        }
        let Some(entity) = doc.get_entity(Handle::new(s.handle)) else {
            continue;
        };
        s.layer = entity.common().layer.clone();
        if let EntityType::Insert(ins) = entity {
            s.name = ins.block_name.clone();
            s.angle = (ins.rotation.to_degrees().round() as i32).rem_euclid(360);
            s.scale = (ins.x_scale(), ins.y_scale());
            s.mirrored = s.scale.0 * s.scale.1 < 0.;
            s.ignored |= matches!(
                map.resolve_block(&s.name, &s.layer),
                super::super::class_map::BlockResolution::Ignored { .. }
            );
            if let Some(record) = doc.block_records.get(&s.name) {
                let (sin, cos) = ins.rotation.sin_cos();
                for ent in doc.entities_in_block(&s.name) {
                    if let EntityType::Point(p) = ent {
                        let x = (p.location.x - record.base_point.x) * s.scale.0;
                        let y = (p.location.y - record.base_point.y) * s.scale.1;
                        s.ports
                            .push((s.at.0 + x * cos - y * sin, s.at.1 + x * sin + y * cos));
                    }
                }
            }
        }
        s.ink = s
            .members
            .iter()
            .filter_map(|h| doc.get_entity(Handle::new(*h)))
            .flat_map(|e| trace(doc, e, 4))
            .take(4096)
            .collect();
        s.shape = fingerprint(&s.ink, &s.name);
        if let Some(bb) = bounds(&s.ink) {
            s.bounds = bb;
        }
        let (x, y) = s.at;
        let radius = (s.bounds.2 - s.bounds.0)
            .max(s.bounds.3 - s.bounds.1)
            .max(1.)
            * 2.5;
        s.context = rec
            .pipe_segments
            .iter()
            .filter(|p| !p.entity_handle.is_some_and(|h| s.members.contains(&h)))
            .filter(|p| {
                p.start.0.min(p.end.0) <= x + radius
                    && p.start.0.max(p.end.0) >= x - radius
                    && p.start.1.min(p.end.1) <= y + radius
                    && p.start.1.max(p.end.1) >= y - radius
            })
            .take(96)
            .map(|p| (p.start, p.end))
            .collect();
    }
    out.extend(notes);
    out
}
