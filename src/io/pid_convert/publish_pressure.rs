//! Read explicit set pressures beside identified safety valves in legacy drawings.
//! The valve must already own the tag text. A nearby pressure alone is not evidence.
use super::super::recognize::ConvertedSymbol;
use document::{entities::Text, Document, EntityType};
use std::collections::BTreeMap;

fn single<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

fn psv_number(text: &str) -> Option<&str> {
    let suffix = text.trim().strip_prefix("PSV")?;
    let number = suffix.strip_prefix('-').unwrap_or(suffix);
    let digits = number.bytes().take_while(u8::is_ascii_digit).count();
    let tail = &number[digits..];
    (digits > 0
        && (tail.is_empty() || (tail.len() == 1 && tail.as_bytes()[0].is_ascii_uppercase())))
    .then_some(number)
}

fn pressure(value: &str) -> Option<String> {
    // Do not convert a differently stated basis (e.g. MPag), round, or parse a range.
    let raw = value
        .trim()
        .strip_prefix("SP:")?
        .trim()
        .strip_suffix("MPa")?
        .trim();
    if !raw
        .split('.')
        .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        || raw.matches('.').count() > 1
        || !raw.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.)
    {
        return None;
    }
    Some(format!("{raw} MPa"))
}

fn next_row(tag: &Text, value: &Text) -> bool {
    let h = tag.height;
    let dx = (tag.insertion_point.x - value.insertion_point.x).abs();
    let dy = tag.insertion_point.y - value.insertion_point.y;
    h.is_finite() && h > 0. && dx <= h && (0.9 * h..=2. * h).contains(&dy)
}

/// Return an attribute only for an isolated, horizontal two-line annotation.
/// Require a unique match in both directions before interpreting the value.
pub(super) fn values(doc: &Document, symbols: &[ConvertedSymbol]) -> BTreeMap<usize, String> {
    let mut result = BTreeMap::new();
    if !symbols.iter().any(|s| s.layer == "relief-valve") {
        return result;
    }
    let mut text = Vec::new();
    let mut notes = Vec::new();
    for entity in doc.model_space_entities() {
        if !matches!(entity, EntityType::Text(_) | EntityType::MText(_)) {
            continue;
        }
        let common = entity.common();
        if common.invisible
            || common.layer.eq_ignore_ascii_case("Defpoints")
            || doc
                .layers
                .get(&common.layer)
                .is_some_and(|layer| !layer.is_visible() || !layer.is_plottable)
        {
            continue;
        }
        match entity {
            EntityType::Text(t) if !t.value.trim().is_empty() => text.push(t),
            EntityType::MText(t) if !t.value.trim().is_empty() => notes.push(t),
            _ => {}
        }
    }
    for (idx, sym) in symbols.iter().enumerate() {
        if !sym.known || sym.layer != "relief-valve" || sym.sppid_class != "PIDInlineInstrument" {
            continue;
        }
        let Some(number) = sym.tag.as_deref().and_then(psv_number) else {
            continue;
        };
        let &[handle] = sym.tag_handles.as_slice() else {
            continue;
        };
        if symbols
            .iter()
            .filter(|s| {
                s.tag_handles.contains(&handle)
                    || s.tag.as_deref().and_then(psv_number) == Some(number)
            })
            .count()
            != 1
        {
            continue;
        }
        let Some(label) = single(
            text.iter()
                .copied()
                .filter(|t| psv_number(&t.value) == Some(number)),
        ) else {
            continue;
        };
        if label.common.handle.value() != handle || !(-1e-6..=1e-6).contains(&label.rotation) {
            continue;
        }
        let Some(value) = single(text.iter().copied().filter(|v| next_row(label, v))) else {
            continue;
        };
        if (value.height - label.height).abs() > label.height * 0.05
            || !value.height.is_finite()
            || !(-1e-6..=1e-6).contains(&value.rotation)
            || single(text.iter().filter(|t| next_row(t, value))).is_none()
        {
            continue;
        }
        // A multiline note can contradict either row. Do not interpret its
        // formatting or choose one of two annotations at the same position.
        if notes.iter().any(|note| {
            let p = note.insertion_point;
            [label, value].iter().any(|row| {
                (p.x - row.insertion_point.x).abs() <= label.height
                    && (p.y - row.insertion_point.y).abs() <= label.height
            }) || psv_number(&note.value) == Some(number)
        }) {
            continue;
        }
        if let Some(attr) = pressure(&value.value) {
            result.insert(idx, attr);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::pid_convert::ConfidenceTier;
    use document::{entities::Text, types::Vector3};

    fn put(doc: &mut Document, value: &str, x: f64, y: f64, visible: bool) -> u64 {
        let mut t = Text::with_value(value, Vector3::new(x, y, 0.)).with_height(2.);
        t.common.invisible = !visible;
        doc.add_entity(EntityType::Text(t)).unwrap().value()
    }

    fn psv(text: u64) -> ConvertedSymbol {
        ConvertedSymbol {
            sppid_class: "PIDInlineInstrument".into(),
            variant_id: None,
            symbol_path: None,
            source_block: "shape valve".into(),
            layer: "relief-valve".into(),
            at: (0., 0.),
            bbox: (-2., -2., 2., 2.),
            ports: Vec::new(),
            tag: Some("PSV-0042A".into()),
            description: None,
            to_from_text: None,
            lines: Vec::new(),
            nominal_diameter: None,
            entity_handle: None,
            member_handles: Vec::new(),
            tag_handles: vec![text],
            confidence: 1.,
            tier: ConfidenceTier::High,
            known: true,
        }
    }

    #[test]
    fn explicit_set_pressure_keeps_precision_and_source_tag() {
        let mut doc = Document::new();
        let h = put(&mut doc, "PSV0042A", 10., 10., true);
        put(&mut doc, "SP:1.250MPa", 10.5, 7., true);
        put(&mut doc, "SP:0.7MPa", 10., 7., false);
        let mut s = psv(h);
        assert_eq!(
            values(&doc, &[s.clone()]).get(&0).map(String::as_str),
            Some("1.250 MPa")
        );
        s.tag = Some("PSV-0042B".into());
        assert!(values(&doc, &[s]).is_empty());
    }

    #[test]
    fn pressure_claims_are_one_to_one() {
        let mut doc = Document::new();
        let h = put(&mut doc, "PSV0042A", 10., 10., true);
        put(&mut doc, "SP:2MPa", 10., 7., true);
        let s = psv(h);
        assert_eq!(values(&doc, std::slice::from_ref(&s)).len(), 1);
        assert!(values(&doc, &[s.clone(), s.clone()]).is_empty());
        put(&mut doc, "SP:1MPa", 11., 7.1, true);
        assert!(values(&doc, &[s]).is_empty());
    }

    #[test]
    fn reject_foreign_units_alarm_limits_and_missing_evidence() {
        for text in [
            "SP:1MPag",
            "SP:1MPa(g)",
            "SP:2kPa",
            "SP:3",
            "HH:4MPa",
            "SP:-1MPa",
            "SP:0MPa",
            "SP:0.0MPa",
            "SP:1e3MPa",
            "SP:3..5MPa",
            "SP:1MPa/2MPa",
            "设计压力 1MPa",
        ] {
            let mut doc = Document::new();
            let h = put(&mut doc, "PSV0042A", 10., 10., true);
            put(&mut doc, text, 10., 7., true);
            assert!(values(&doc, &[psv(h)]).is_empty(), "{text}");
        }
    }

    #[test]
    fn visible_multiline_annotation_blocks_either_row() {
        for (y, hidden, blocked) in [
            (7., false, true),
            (10., false, true),
            (7., true, false),
            (18., false, false),
        ] {
            let mut doc = Document::new();
            let h = put(&mut doc, "PSV0042A", 10., 10., true);
            put(&mut doc, "SP:1MPa", 10., 7., true);
            let mut note = Box::new(document::entities::MText::new());
            note.insertion_point = Vector3::new(10., y, 0.);
            note.value = "SP:2MPa".into();
            note.common.invisible = hidden;
            doc.add_entity(EntityType::MText(note)).unwrap();
            assert_eq!(values(&doc, &[psv(h)]).is_empty(), blocked);
        }
    }

    #[test]
    fn reject_other_owners_hidden_tags_and_detached_rows() {
        for mode in 0..8 {
            let mut doc = Document::new();
            let h = put(&mut doc, "PSV0042A", 10., 10., mode != 1);
            put(
                &mut doc,
                "SP:1MPa",
                if mode == 2 { 18. } else { 10. },
                if mode == 3 { 13. } else { 7. },
                true,
            );
            let mut s = psv(h);
            match mode {
                0 => s.layer = "control-valve".into(),
                4 => s.tag_handles.clear(),
                5 => {
                    put(&mut doc, "PSV0042A", 100., 20., true);
                }
                6 => {
                    put(&mut doc, "PSV0043A", 11., 10., true);
                }
                7 => s.sppid_class = "PIDInstrument".into(),
                _ => {}
            }
            assert!(values(&doc, &[s]).is_empty(), "{mode}");
        }
    }
}
