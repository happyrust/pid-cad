//! Eligibility is local to manual process valves. Never edit the drawing or
//! use a neighbouring item's identifier to resolve a conflict.

use std::collections::BTreeMap;

/// Closed, unlabelled body shared by more than one valve family.
pub(crate) const UNRESOLVED: &str = "unresolved-valve";

pub(crate) fn family(prefix: &str) -> Option<&'static str> {
    match prefix {
        "GV" => Some("gate"),
        "GLV" | "ATV" => Some("globe-valve"),
        "BV" | "FBV" => Some("ball-valve"),
        _ => None,
    }
}

pub(crate) fn block_family(block: &str) -> Option<&'static str> {
    let upper = block.to_ascii_uppercase();
    [
        ("GATE VALVE", "闸阀", "gate"),
        ("GLOBE VALVE", "截止阀", "globe-valve"),
        ("BALL VALVE", "球阀", "ball-valve"),
    ]
    .into_iter()
    .find(|(name, local, _)| upper.contains(name) || upper.contains(local))
    .map(|(_, _, kind)| kind)
}

/// Match the entire serial. Compound/range annotations must stay available
/// to the range pass. Attached size/reuse annotations use the existing parser.
pub(crate) fn serial(value: &str) -> bool {
    let digits = value.bytes().take_while(u8::is_ascii_digit).count();
    (4..=8).contains(&digits)
        && (digits == value.len()
            || (digits + 1 == value.len() && value.as_bytes()[digits].is_ascii_uppercase()))
}

pub(crate) fn token(text: &str) -> Option<(&'static str, String)> {
    let text = text.trim();
    if let Some(note) = parse(text) {
        let tag = note.token.to_ascii_uppercase();
        let prefix = tag.bytes().take_while(u8::is_ascii_alphabetic).count();
        return Some((family(&tag[..prefix])?, tag));
    }
    let prefix = text.bytes().take_while(u8::is_ascii_uppercase).count();
    let kind = family(&text[..prefix])?;
    let seq = text[prefix..].trim_start();
    serial(seq).then(|| (kind, format!("{}{seq}", &text[..prefix])))
}

pub(crate) fn annotation_layer(layer: &str) -> bool {
    matches!(
        layer.to_ascii_uppercase().as_str(),
        "PUB_TITLE"
            | "TITLE"
            | "TITLEBLOCK"
            | "LEGEND"
            | "TABLE"
            | "LAYERDIM"
            | "DIM"
            | "DEFPOINTS"
            | "NOTES"
    )
}

/// Two alternatives on one side of a pair invalidate both. Keep distinct
/// handles even when their text values are identical.
pub(crate) fn forced(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut left = BTreeMap::<usize, usize>::new();
    let mut right = BTreeMap::<usize, usize>::new();
    for &(a, b) in pairs {
        *left.entry(a).or_default() += 1;
        *right.entry(b).or_default() += 1;
    }
    pairs
        .iter()
        .copied()
        .filter(|(a, b)| left[a] == 1 && right[b] == 1)
        .collect()
}

/// An isolated one-to-many fork stays unresolved. In a fully labelled
/// row, each inscription and body must independently prefer one another
/// with a clear gap. Never claim the remaining end just to fill a row.
pub(crate) fn aligned_pairs(
    edges: &[(usize, usize, f64)],
) -> std::collections::BTreeSet<(usize, usize)> {
    let mut labels = BTreeMap::<usize, Vec<(usize, f64)>>::new();
    let mut bodies = BTreeMap::<usize, Vec<(usize, f64)>>::new();
    for &(t, b, d) in edges {
        labels.entry(t).or_default().push((b, d));
        bodies.entry(b).or_default().push((t, d));
    }
    for row in labels.values_mut().chain(bodies.values_mut()) {
        row.sort_by(|a, b| a.1.total_cmp(&b.1));
    }
    let clear = |row: &[(usize, f64)]| row.len() == 1 || row[1].1 - row[0].1 > 1.;
    edges
        .iter()
        .filter_map(|&(t, b, _)| {
            let left = &labels[&t];
            let right = &bodies[&b];
            if left.len() == 1 && right.len() == 1 {
                return Some((t, b));
            }
            (left.len() > 1
                && right.len() > 1
                && clear(left)
                && clear(right)
                && left[0].0 == b
                && right[0].0 == t
                && left.iter().skip(1).all(|(id, _)| bodies[id][0].0 != t)
                && right.iter().skip(1).all(|(id, _)| labels[id][0].0 != b))
            .then_some((t, b))
        })
        .collect()
}

pub(crate) fn split_rows<'a>(
    rows: impl Iterator<Item = (usize, &'a str, &'a str, (f64, f64))>,
    upm: f64,
) -> Vec<(usize, usize)> {
    let (top, bot): (Vec<_>, Vec<_>) = rows
        .filter(|(_, value, layer, _)| {
            !annotation_layer(layer) && *layer != "12" && (family(value).is_some() || serial(value))
        })
        .partition(|(_, value, _, _)| family(value).is_some());
    let mut pairs = Vec::new();
    for (i, _, l, (x, y)) in top {
        for &(j, _, m, (u, v)) in &bot {
            if l == m && (1.2..=5.5).contains(&((y - v) / upm)) && (x - u).abs() <= upm {
                pairs.push((i, j))
            }
        }
    }
    forced(&pairs)
}

#[derive(Debug, PartialEq)]
pub(crate) struct Label<'a> {
    pub token: &'a str,
    pub reuse: bool,
    pub size: Option<String>,
}

pub(crate) fn parse(raw: &str) -> Option<Label<'_>> {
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
