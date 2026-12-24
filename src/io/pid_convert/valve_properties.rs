//! Observe the source attributes before XML materialization. The candidate
//! description is never a geometry flag, a port or a replacement for a user value.
use crate::io::pid_publish::{default_class_map, ClassMapSpec, ExportItem};
use crate::pid::valve::{self, ValveType};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldState {
    Missing,
    Empty,
    Value,
}

impl FieldState {
    fn of(value: Option<&str>) -> Self {
        match value {
            None => Self::Missing,
            Some(v) if v.trim().is_empty() => Self::Empty,
            Some(_) => Self::Value,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ValveReview {
    pub uid: String,
    pub tag: Option<String>,
    pub graphic_oids: Vec<u32>,
    pub reference: Option<String>,
    pub profile_version: String,
    pub kind: Option<String>,
    pub native_type: Option<u32>,
    pub connection_type: Option<u32>,
    pub leaf: Option<String>,
    pub variant: Option<String>,
    pub candidate: Option<String>,
    pub model: FieldState,
    pub diameter: FieldState,
    pub model_source: Origin,
    pub diameter_source: Origin,
    pub model_value: Option<String>,
    pub diameter_value: Option<String>,
    /// Required source properties still lacking evidence on this instance.
    pub unverified_required: Vec<String>,
    pub issues: Vec<String>,
}

impl ValveReview {
    pub fn blocks_handover(&self) -> bool {
        !self.issues.is_empty() || !self.unverified_required.is_empty()
    }
}

fn attribute<'a>(item: &'a ExportItem, iface: &str, name: &str) -> Option<&'a str> {
    item.attributes
        .get(&(iface.to_string(), name.to_string()))
        .map(String::as_str)
}

fn exact_variant(item: &ExportItem, family: &ValveType, map: &ClassMapSpec) -> bool {
    let Some(id) = item.variant_id.as_deref() else {
        return false;
    };
    let Some(path) = item.symbol_path.as_deref() else {
        return false;
    };
    let mut found = map
        .variants
        .iter()
        .filter(|v| v.class == item.class && v.variant_id == id);
    let Some(active) = found.next() else {
        return false;
    };
    if found.next().is_some() || item.class != "PIDPipingComponent" {
        return false;
    }
    let baseline = default_class_map();
    if map.schema_version != baseline.schema_version || map.total_variants != map.variants.len() {
        return false;
    }
    let Some(locked) = baseline
        .variants
        .iter()
        .find(|v| v.variant_id == id && v.class == item.class)
    else {
        return false;
    };
    let Some(reference) = baseline
        .variants
        .iter()
        .find(|v| v.variant_id == family.default_variant)
    else {
        return false;
    };
    let path = path.replace('/', "\\");
    active.symbol_paths.contains(&path)
        && locked.symbol_paths.contains(&path)
        && active.interfaces == locked.interfaces
        && active.symbol_paths == locked.symbol_paths
        && active.codelist_values == locked.codelist_values
        && (1..=3).all(|level| {
            let name = format!("PipingComponentType{level}");
            let key = format!("IPipingComponent.{name}");
            let Some(value) = reference.codelist_values.get(&key) else {
                return false;
            };
            active.codelist_values.get(&key) == Some(value)
                && attribute(item, "IPipingComponent", &name).is_none_or(|v| v == value)
        })
}

/// A CAD layer, a reused symbol or the tag alone cannot establish the family.
pub(super) fn recognized_kind(layer: &str, source: &str) -> Option<&'static str> {
    if !source.starts_with("shape ") {
        return None;
    }
    valve::profile()
        .valves
        .iter()
        .find(|v| v.family == layer)
        .map(|v| v.kind.as_str())
}

pub(super) fn inspect(
    item: &ExportItem,
    kind: Option<&str>,
    map: &ClassMapSpec,
) -> Option<ValveReview> {
    let view = item.symbol_path.as_deref().and_then(valve::by_path);
    let family = kind.and_then(valve::by_kind);
    if kind.is_none() && view.is_none() {
        return None;
    }
    let model = attribute(item, "IPipingComponent", "PipModelCode");
    let diameter = attribute(item, "IPipeCrossSectionItem", "NominalDiameter");
    let mut issues = Vec::new();
    let candidate = match (family, view) {
        (Some(f), Some((v, _))) if f.kind == v.kind && exact_variant(item, f, map) => {
            Some(f.description.clone())
        }
        (None, _) => {
            issues.push("type_unconfirmed".into());
            None
        }
        _ => {
            issues.push("definition_or_variant_conflict".into());
            None
        }
    };
    if item.name.as_deref().is_none_or(|s| s.trim().is_empty()) {
        issues.push("tag_missing".into());
    }
    if model.is_none_or(|s| s.trim().is_empty()) {
        issues.push("model_unconfirmed".into());
    } else if candidate.as_deref().is_some_and(|v| Some(v) != model) {
        issues.push("model_conflict".into());
    }
    if let Some(v) = attribute(item, "IObject", "Name") {
        if item.name.as_deref() != Some(v) {
            issues.push("tag_override_conflict".into());
        }
    }
    if diameter.is_none_or(|s| s.trim().is_empty()) {
        issues.push("diameter_missing".into());
    }
    if diameter.is_some_and(|s| !s.trim().is_empty() && !valid_diameter(s)) {
        issues.push("diameter_unit_or_value_invalid".into());
    }
    Some(ValveReview {
        unverified_required: unverified_fields(item, None),
        uid: item.uid.clone(),
        tag: item.name.clone(),
        kind: kind.map(str::to_string),
        native_type: family
            .filter(|_| candidate.is_some())
            .map(|f| f.component_type),
        connection_type: view
            .filter(|_| candidate.is_some())
            .map(|(_, v)| v.connection_type),
        leaf: family
            .filter(|_| candidate.is_some())
            .map(|f| f.leaf.clone()),
        graphic_oids: item.graphic_oids.clone(),
        reference: item.symbol_path.clone(),
        profile_version: format!(
            "{}/{}/{}",
            valve::profile().map_software,
            valve::profile().tool_schema,
            valve::profile().schema
        ),
        variant: item.variant_id.clone(),
        candidate,
        model: FieldState::of(model),
        diameter: FieldState::of(diameter),
        issues,
        model_value: model.map(str::to_owned),
        diameter_value: diameter.map(str::to_owned),
        model_source: if model.is_some() {
            Origin::Recognition
        } else {
            Origin::Missing
        },
        diameter_source: if diameter.is_some() {
            Origin::Recognition
        } else {
            Origin::Missing
        },
    })
}

/// Do not let the generic author's #01 fallback supply evidence for a specific valve.
pub(super) fn require_selectors(props: &Map<String, Value>) -> Result<(), &'static str> {
    if ["_variant_id", "_symbol_path", "_sppid_class"]
        .iter()
        .any(|k| {
            props
                .get(*k)
                .and_then(Value::as_str)
                .is_none_or(|v| v.trim().is_empty())
        })
    {
        return Err("阀门缺少已保存的类别、发布变体或符号引用");
    }
    Ok(())
}

pub(super) fn author_kind(
    kind: Option<&str>,
    class: &str,
    variant: Option<&str>,
    path: Option<&str>,
) -> Option<&'static str> {
    let family = valve::by_kind(kind?)?;
    let item = ExportItem {
        class: class.into(),
        variant_id: variant.map(str::to_owned),
        symbol_path: path.map(str::to_owned),
        ..Default::default()
    };
    (valve::by_path(path?)?.0.kind == family.kind
        && exact_variant(&item, family, default_class_map()))
    .then_some(family.kind.as_str())
}

pub(super) fn legacy_faces(props: &Map<String, Value>) -> bool {
    // Manual property edits can serialize scalar XDATA values as strings.
    // Older author records had only the model marker.
    match props.get("_legacy_valve_faces") {
        Some(v) => v.as_bool().unwrap_or_else(|| v.as_str() == Some("true")),
        None if props.get("_valve_kind").and_then(Value::as_str) == Some("VALVE_GATE") => false,
        None => props.get("_valve_model").and_then(Value::as_str).is_some(),
    }
}

/// Preserve user values independently of the original geometry predicate.
pub(super) fn remember_model(props: &mut Map<String, Value>, legacy: Option<&str>) {
    let value = props.get("_valve_model").and_then(Value::as_str);
    let auto = props.get("_valve_model_auto").and_then(Value::as_str);
    let explicit =
        overrides(props, "_valve_model") || value.is_some() && value != auto && value != legacy;
    if props.contains_key("_valve_kind") || explicit {
        props.insert("_legacy_valve_faces".into(), Value::Bool(legacy.is_some()));
    } else {
        props.remove("_legacy_valve_faces");
    }
    if explicit {
        return;
    }
    props.remove("_valve_model");
    props.remove("_valve_model_auto");
    if let Some(value) = legacy {
        props.insert("_valve_model".into(), value.into());
        props.insert("_valve_model_auto".into(), value.into());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Missing,
    Recognition,
    Author,
    Override,
    External,
}

fn raw_field(item: &ExportItem, model: bool) -> Option<&str> {
    if model {
        attribute(item, "IPipingComponent", "PipModelCode")
    } else {
        attribute(item, "IPipeCrossSectionItem", "NominalDiameter")
    }
}

/// Source fields marked required by the offline project. An unobserved
/// field is a request for evidence, not a claim about a running workstation.
fn unverified_fields(item: &ExportItem, props: Option<&Map<String, Value>>) -> Vec<String> {
    valve::profile()
        .required
        .iter()
        .filter(|field| {
            let name = field.as_str();
            let present = match name {
                "ItemTag" => item
                    .name
                    .as_deref()
                    .is_some_and(|tag| !tag.trim().is_empty()),
                "NominalDiameter" => raw_field(item, false).is_some_and(valid_diameter),
                _ => props.and_then(|p| p.get(name)).is_some_and(|v| match v {
                    Value::String(s) => !s.trim().is_empty(),
                    Value::Number(_) | Value::Bool(_) => true,
                    _ => false,
                }),
            };
            !present
        })
        .cloned()
        .collect()
}

pub(super) fn checked_source_fields(props: &Map<String, Value>, expected_type: u32) -> bool {
    [
        ("PipingCompClass", 6),
        ("PipingCompSubclass", 1),
        ("PipingCompType", expected_type),
    ]
    .iter()
    .all(|(field, expected)| {
        props.get(*field).is_none_or(|value| {
            let actual = value
                .as_str()
                .and_then(|s| s.parse::<u32>().ok())
                .map(u64::from)
                .or_else(|| value.as_u64());
            actual == Some(u64::from(*expected))
        })
    })
}

/// Preserve the source of a value even where an overlay supplies a different one.
struct Source {
    kind: Option<String>,
    model: Option<String>,
    diameter: Option<String>,
    model_source: Origin,
    diameter_source: Origin,
    missing_selector: bool,
    wrong_kind: bool,
    source_fields: Map<String, Value>,
}

#[derive(Default)]
pub(super) struct Inputs(std::collections::BTreeMap<String, Source>);

fn overrides(props: &Map<String, Value>, name: &str) -> bool {
    props
        .get("__overrides")
        .and_then(Value::as_array)
        .is_some_and(|marks| marks.iter().any(|k| k == name))
}

fn overlay_key(tag: &str) -> String {
    tag.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn counts(items: &[ExportItem]) -> std::collections::BTreeMap<String, usize> {
    let mut occurrences = std::collections::BTreeMap::new();
    for item in items {
        if let Some(tag) = item.name.as_deref() {
            *occurrences.entry(overlay_key(tag)).or_default() += 1;
        }
    }
    occurrences
}

impl Source {
    fn changed(&self, item: &ExportItem) -> (bool, bool) {
        (
            self.model.as_deref() != raw_field(item, true),
            self.diameter.as_deref() != raw_field(item, false),
        )
    }
    fn overlay_issue(
        &self,
        item: &ExportItem,
        occurrences: &std::collections::BTreeMap<String, usize>,
    ) -> Option<&'static str> {
        let (model, diameter) = self.changed(item);
        if (model && matches!(self.model_source, Origin::Override | Origin::Author))
            || (diameter && matches!(self.diameter_source, Origin::Override | Origin::Author))
        {
            return Some("explicit_override_conflict");
        }
        if (model || diameter)
            && item
                .name
                .as_deref()
                .is_some_and(|tag| occurrences.get(&overlay_key(tag)).copied().unwrap_or(0) > 1)
        {
            return Some("external_tag_ambiguous");
        }
        None
    }
}

impl Inputs {
    pub(super) fn recognized(&mut self, item: &ExportItem, kind: Option<&str>) {
        self.capture(item, kind, None);
    }

    pub(super) fn authored(
        &mut self,
        item: &ExportItem,
        author_type: &str,
        props: &Map<String, Value>,
    ) {
        let explicit = valve::by_kind(author_type).map(|v| v.kind.as_str());
        let stored = props.get("_valve_kind").and_then(Value::as_str);
        self.capture(item, explicit.or(stored), Some(props));
        if let Some(src) = self.0.get_mut(&item.uid) {
            src.wrong_kind = (explicit.is_some() && stored.is_some() && explicit != stored)
                || (stored.is_some()
                    && explicit.is_none()
                    && !matches!(author_type, "VALVE" | "FITTING"));
        }
    }

    fn capture(
        &mut self,
        item: &ExportItem,
        kind: Option<&str>,
        props: Option<&Map<String, Value>>,
    ) {
        if kind.is_none()
            && item
                .symbol_path
                .as_deref()
                .and_then(valve::by_path)
                .is_none()
        {
            return;
        }
        let source = |model: bool| {
            let Some(value) = raw_field(item, model) else {
                return Origin::Missing;
            };
            let Some(p) = props else {
                return Origin::Recognition;
            };
            let key = if model {
                "_valve_model"
            } else {
                "公称直径"
            };
            if overrides(p, key) {
                return Origin::Override;
            }
            let recognized = if model {
                p.get("_valve_model_auto")
            } else {
                p.get("_nominal_diameter")
            };
            if recognized.and_then(Value::as_str) == Some(value) {
                Origin::Recognition
            } else {
                Origin::Author
            }
        };
        self.0.insert(
            item.uid.clone(),
            Source {
                kind: kind.map(str::to_owned),
                model: raw_field(item, true).map(str::to_owned),
                diameter: raw_field(item, false).map(str::to_owned),
                model_source: source(true),
                diameter_source: source(false),
                missing_selector: props.is_some_and(|p| require_selectors(p).is_err()),
                wrong_kind: false,
                source_fields: props
                    .map(|p| {
                        p.iter()
                            .filter(|(k, _)| {
                                valve::profile().required.contains(k)
                                    || matches!(
                                        k.as_str(),
                                        "PipingCompClass" | "PipingCompSubclass" | "PipingCompType"
                                    )
                            })
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect()
                    })
                    .unwrap_or_default(),
            },
        );
    }

    /// An external table is keyed by text, not by CAD identity. Never let
    /// a conflicting overlay become the serialized value even in a preview.
    pub(super) fn validate_overlay(&self, items: &[ExportItem]) -> Result<(), String> {
        let occurrences = counts(items);
        for item in items {
            if let Some(reason) = self
                .0
                .get(&item.uid)
                .and_then(|src| src.overlay_issue(item, &occurrences))
            {
                return Err(format!(
                    "阀门 {} 的外部属性无法唯一确认或与实例值冲突 · {reason}",
                    item.uid
                ));
            }
        }
        Ok(())
    }

    pub(super) fn reviews(&self, items: &[ExportItem], map: &ClassMapSpec) -> Vec<ValveReview> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let occurrences = counts(items);
        items
            .iter()
            .filter_map(|item| {
                let src = self.0.get(&item.uid)?;
                let mut review = inspect(item, src.kind.as_deref(), map)?;
                if src.missing_selector || src.wrong_kind {
                    review.candidate = None;
                    review.issues.push(
                        if src.wrong_kind {
                            "author_type_conflict"
                        } else {
                            "stored_selector_missing"
                        }
                        .into(),
                    );
                }
                if review
                    .native_type
                    .is_some_and(|n| !checked_source_fields(&src.source_fields, n))
                {
                    review.issues.push("native_type_conflict".into());
                    review.candidate = None;
                }
                let connection = src.source_fields.get("ConnectionType");
                if let Some((_, view)) = item.symbol_path.as_deref().and_then(valve::by_path) {
                    if let Some(value) = connection {
                        let declared = value
                            .as_str()
                            .and_then(|s| s.parse::<u32>().ok())
                            .map(u64::from)
                            .or_else(|| value.as_u64());
                        if declared != Some(u64::from(view.connection_type)) {
                            review.issues.push("connection_type_conflict".into());
                            review.candidate = None;
                        }
                    }
                }
                if src
                    .source_fields
                    .get("ItemTag")
                    .is_some_and(|v| v.as_str() != item.name.as_deref())
                {
                    review.issues.push("instance_tag_conflict".into());
                }
                if review.candidate.is_none() {
                    review.native_type = None;
                    review.connection_type = None;
                    review.leaf = None;
                }
                review.unverified_required = unverified_fields(item, Some(&src.source_fields));
                let (model, diameter) = src.changed(item);
                review.model_source = if model {
                    Origin::External
                } else {
                    src.model_source
                };
                review.diameter_source = if diameter {
                    Origin::External
                } else {
                    src.diameter_source
                };
                if let Some(reason) = src.overlay_issue(item, &occurrences) {
                    review.issues.push(reason.into());
                }
                if let Some(value) = src.source_fields.get("NominalDiameter") {
                    if value.as_str() != raw_field(item, false) {
                        review.issues.push("instance_diameter_conflict".into());
                    }
                }
                Some(review)
            })
            .collect()
    }
}

fn valid_diameter(raw: &str) -> bool {
    let raw = raw.trim();
    let decimal = |s: &str| {
        s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && s.parse::<f64>().is_ok_and(|n| n.is_finite() && n > 0.)
    };
    if let Some(s) = raw.strip_suffix(" mm") {
        return decimal(s);
    }
    let Some(s) = raw.strip_suffix(" in") else {
        return false;
    };
    if !s.contains('/') {
        return decimal(s);
    }
    let positive = |s: &str| {
        s.bytes()
            .all(|x| x.is_ascii_digit())
            .then(|| s.parse::<u32>().ok())
            .flatten()
            .filter(|n| *n > 0)
    };
    let fraction = match s.split_once(['-', ' ']) {
        Some((whole, tail)) if positive(whole).is_some() => tail,
        Some(_) => return false,
        None => s,
    };
    fraction
        .split_once('/')
        .is_some_and(|(a, b)| positive(a).zip(positive(b)).is_some_and(|(n, d)| n < d))
}

/// Count each instance once. A missing project pin is a separate condition
/// from missing source attributes. Callers keep the reasons for diagnostics.
pub(super) fn project_blockers(
    reviews: &[ValveReview],
    mut verify: impl FnMut(&str, &str) -> Result<(), String>,
) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    for row in reviews {
        let reason = if !row.issues.is_empty() {
            Some(row.issues[0].clone())
        } else if !row.unverified_required.is_empty() {
            Some("required_fields_unverified".to_owned())
        } else {
            match (row.reference.as_deref(), row.kind.as_deref()) {
                (Some(path), Some(kind)) => verify(path, kind).err(),
                _ => Some("type_unconfirmed".to_owned()),
            }
        };
        if let Some(reason) = reason {
            *counts.entry(reason).or_default() += 1;
        }
    }
    counts
}

#[cfg(test)]
#[path = "valve_properties/tests.rs"]
mod tests;
