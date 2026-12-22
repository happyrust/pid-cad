//! Scoped reader for the UTF-16 user dictionary in native PID files.
//! The pinned pid-parse reader handles the ANSI dictionary written by our exporter.
//! Never search for an ID in arbitrary stream bytes or infer it from the XML.

use std::collections::{BTreeMap, BTreeSet};

const USER_PROPERTIES: [u8; 16] = [
    0x05, 0xd5, 0xcd, 0xd5, 0x9c, 0x2e, 0x1b, 0x10, 0x93, 0x97, 0x08, 0x00, 0x2b, 0x2c, 0xf9, 0xae,
];

fn word(raw: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(raw.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn wide(data: &[u8], units: usize) -> Option<String> {
    let raw = data.get(..units.checked_mul(2)?)?.strip_suffix(&[0, 0])?;
    let words: Vec<_> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| u16::from_le_bytes(*v))
        .collect();
    let text = String::from_utf16(&words).ok()?;
    (!text.is_empty() && !text.contains('\0')).then_some(text)
}

/// MS-OLEPS section 2. Unicode dictionary lengths count UTF-16 units,
/// including the terminator, and every entry starts on a four-byte boundary.
pub(super) fn unicode_spid(raw: &[u8]) -> Option<String> {
    if !raw.starts_with(&[0xfe, 0xff]) {
        return None;
    }
    let sections = word(raw, 24)?;
    if !(1..=2).contains(&sections) {
        return None;
    }
    let mut user = raw
        .get(28..28 + 20 * sections)?
        .as_chunks::<20>()
        .0
        .iter()
        .filter(|s| s.starts_with(&USER_PROPERTIES));
    let start = word(user.next()?, 16)?;
    if user.next().is_some() || start < 28 + 20 * sections {
        return None;
    }
    let data = raw.get(start..start.checked_add(word(raw, start)?)?)?;
    let count = word(data, 4)?;
    let table_end = 8usize.checked_add(count.checked_mul(8)?)?;
    let mut ids = BTreeMap::new();
    let mut offsets = BTreeSet::new();
    for entry in data.get(8..table_end)?.as_chunks::<8>().0 {
        let id = word(entry, 0)?;
        let at = word(entry, 4)?;
        if at < table_end
            || !at.is_multiple_of(4)
            || at > data.len().checked_sub(4)?
            || ids.insert(id, at).is_some()
            || !offsets.insert(at)
        {
            return None;
        }
    }
    let property = |id| {
        let at = *ids.get(&id)?;
        let end = offsets
            .range((at + 1)..)
            .next()
            .copied()
            .unwrap_or(data.len());
        data.get(at..end)
    };
    let page = property(1)?;
    if word(page, 0)? != 2 || word(page, 4)? & 0xffff != 1200 {
        return None;
    }
    let dict = property(0)?;
    let mut at = 4usize;
    let mut found = None;
    let mut keys = BTreeSet::new();
    let mut names = BTreeSet::new();
    for _ in 0..word(dict, 0)? {
        let key = word(dict, at)?;
        let units = word(dict, at.checked_add(4)?)?;
        at = at.checked_add(8)?;
        let name = wide(dict.get(at..)?, units)?;
        // A native dictionary may retain a name whose unrelated value was removed.
        // Only the unique, typed _SPID property can establish document identity.
        if name == "_SPID" {
            found = Some(key);
        }
        if key < 2 || !keys.insert(key) || !names.insert(name) {
            return None;
        }
        at = at.checked_add(units.checked_mul(2)?)?.checked_add(3)? & !3;
        if at > dict.len() {
            return None;
        }
    }
    let value = property(found?)?;
    if word(value, 0)? != 31 {
        return None;
    }
    let id = wide(value.get(8..)?, word(value, 4)?)?;
    (id.trim() == id).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(raw: &mut Vec<u8>, values: &[u32]) {
        for v in values {
            raw.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn example() -> Vec<u8> {
        let mut raw = vec![0xfe, 0xff];
        raw.resize(24, 0);
        words(&mut raw, &[1]);
        raw.extend(USER_PROPERTIES);
        words(&mut raw, &[48]);
        let mut dict = Vec::new();
        words(&mut dict, &[2]);
        for (id, name) in [(8, "ab"), (8194, "_SPID")] {
            words(&mut dict, &[id, name.len() as u32 + 1]);
            for v in name.encode_utf16().chain([0]) {
                dict.extend(v.to_le_bytes());
            }
            while !dict.len().is_multiple_of(4) {
                dict.push(0);
            }
        }
        let p = 40 + dict.len() as u32;
        words(&mut raw, &[p + 32, 4, 0, 40, 1, p, 8, p + 8, 8194, p + 16]);
        raw.extend(dict);
        words(&mut raw, &[2, 1200, 3, 0, 31, 4]);
        for v in "ABC".encode_utf16().chain([0]) {
            raw.extend(v.to_le_bytes());
        }
        raw
    }

    #[test]
    fn issue283_native_document_identity_is_a_unique_typed_property() {
        let raw = example();
        assert_eq!(unicode_spid(&raw).as_deref(), Some("ABC"));
        for n in 0..raw.len() {
            assert!(unicode_spid(&raw[..n]).is_none());
        }
        for (at, bad) in [
            (24, 3u32),
            (44, u32::MAX),
            (52, u32::MAX),
            (60, 0),
            (80, 8),
            (92, 8194),
            (96, u32::MAX),
            (raw.len() - 28, 1252),
            (raw.len() - 16, 30),
            (raw.len() - 12, u32::MAX),
        ] {
            let mut broken = raw.clone();
            broken[at..at + 4].copy_from_slice(&bad.to_le_bytes());
            assert!(unicode_spid(&broken).is_none(), "accepted at {at}");
        }
    }
}
