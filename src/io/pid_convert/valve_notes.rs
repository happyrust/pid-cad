//! Valve annotations belong to the drawn line, not to the equipment identifier.
//! Only consume a whole, unambiguous token with an explicitly supported suffix.
use super::recognize::ConvertedSymbol;
use std::collections::BTreeMap;

pub(super) use crate::io::pid_legend::valve_tags::parse;

/// A replacement identifier contains only the valve token. Size and reuse
/// annotations remain on the original text during the edit.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn check_rename(old: &str, new: &str) -> Result<(), String> {
    let Some(label) = parse(old) else {
        return Ok(());
    };
    if parse(new).is_none_or(|v| v.token != new) {
        return Err(
            "阀门位号无效。请保留原前缀，使用 3 至 8 位数字，末尾最多加一个大写字母。".into(),
        );
    }
    let prefix = |s: &str| s.bytes().take_while(u8::is_ascii_alphabetic).count();
    if label.token[..prefix(label.token)] != new[..prefix(new)] {
        return Err("更改阀门类型请使用编辑器。".into());
    }
    Ok(())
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
