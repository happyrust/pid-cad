//! Valve annotations belong to the drawn line, not to the equipment identifier.
//! Only consume a whole, unambiguous token with an explicitly supported suffix.
use super::recognize::ConvertedSymbol;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq)]
pub(super) struct Label<'a> {
    pub token: &'a str,
    pub reuse: bool,
    pub size: Option<String>,
}

pub(super) fn parse(raw: &str) -> Option<Label<'_>> {
    let text = raw.trim();
    let (head, reuse) = match text
        .strip_suffix("（利旧）")
        .or_else(|| text.strip_suffix("(利旧)"))
    {
        Some(v) => (v.trim_end(), true),
        None => (text, false),
    };
    if text.contains(['\n', '\r']) {
        return None;
    }
    let (token, size) = if let Some((word, trailing)) = head.split_once([' ', '\t']) {
        let value = trailing.trim().replace('″', "\"");
        let digits = value.strip_suffix('"')?;
        if digits.is_empty()
            || digits.matches('/').count() > 1
            || !digits.split('/').all(|s| {
                s.bytes().all(|c| c.is_ascii_digit()) && s.parse::<u16>().is_ok_and(|n| n > 0)
            })
        {
            return None;
        }
        (
            word,
            Some(crate::io::pid_publish::format_nominal_diameter_attr(
                &value,
            )?),
        )
    } else {
        (head, None)
    };
    let prefix = token.bytes().take_while(u8::is_ascii_alphabetic).count();
    if !matches!(
        token[..prefix].to_ascii_uppercase().as_str(),
        "BV" | "GLV" | "FBV" | "ATV"
    ) {
        return None;
    }
    let tail = &token[prefix..];
    let count = tail.bytes().take_while(u8::is_ascii_digit).count();
    let suffix = &tail[count..];
    if !(3..=8).contains(&count)
        || !(suffix.is_empty() || (suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_uppercase()))
    {
        return None;
    }
    Some(Label { token, reuse, size })
}

pub(super) fn apply(symbol: &mut ConvertedSymbol, text: &str) {
    if symbol.sppid_class != "PIDPipingComponent" || symbol.tag_handles.len() != 1 {
        return;
    }
    let Some(label) = parse(text) else { return };
    if !symbol
        .tag
        .as_deref()
        .is_some_and(|name| name == text || name.eq_ignore_ascii_case(label.token))
    {
        return;
    }
    symbol.tag = Some(label.token.to_ascii_uppercase());
    if label.reuse {
        symbol.description = Some("利旧".into());
    }
    if let Some(size) = label.size {
        symbol.nominal_diameter = Some(size);
    }
}

// The code and the companion identifier are an inseparable pair. Take them
// from the supported component catalog instead of copying identifiers from
// a project drawing. Never infer this from an unqualified number alone.
pub(super) fn apply_reuse(attrs: &mut BTreeMap<(String, String), String>) {
    let mut existing = crate::io::pid_publish::default_class_map()
        .variants
        .iter()
        .filter(|v| v.class == "PIDPipingComponent")
        .filter(|v| {
            v.codelist_values
                .get("IPBSItem.ConstructionStatus")
                .map(String::as_str)
                == Some("@ExistingConstruction")
        })
        .filter_map(|v| v.codelist_values.get("IPBSItem.ConstructionStatus2"));
    let Some(id) = existing.next() else { return };
    if !id.is_empty() && existing.all(|next| next == id) {
        attrs.insert(
            ("IPBSItem".into(), "ConstructionStatus".into()),
            "@ExistingConstruction".into(),
        );
        attrs.insert(
            ("IPBSItem".into(), "ConstructionStatus2".into()),
            id.clone(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguish_annotations_from_suffixes_compounds_and_unrecognized_notes() {
        for raw in [
            "PG00012",
            "F-BV00012",
            "BV00012A/B",
            "BV00012EL",
            "BV00012 (备用)",
            "BV123 1/0\"",
            "BV00123A\n1\"",
            "BV00123（利旧)",
            "BV00123 2\" NO",
            "BV 1\"",
        ] {
            assert!(parse(raw).is_none(), "{raw}");
        }
        assert_eq!(parse(" GlV00012A(利旧) ").unwrap().token, "GlV00012A");
        assert_eq!(parse("BV00012B  1″").unwrap().size.as_deref(), Some("1 in"));
        let mut attrs = BTreeMap::new();
        apply_reuse(&mut attrs);
        assert_eq!(
            attrs[&("IPBSItem".into(), "ConstructionStatus".into())],
            "@ExistingConstruction"
        );
        assert!(attrs.contains_key(&("IPBSItem".into(), "ConstructionStatus2".into())));
    }
}
