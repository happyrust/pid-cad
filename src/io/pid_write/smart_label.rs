//! Resolve the service index carried by a single-text SmartLabel dependency.
//! The index belongs to the document, not the nested symbol server.

use pid_parse::parsers::sheet_records::{parse_live_psm_header, SheetChain};
use pid_parse::PidPackage;
use std::collections::BTreeMap;

pub(super) const PATH: &str = "/AppObject";
// SmartLabel COM class, serialized in the same order as a Windows GUID.
const SMART_LABEL: [u8; 16] = [
    0xdf, 0x42, 0x9f, 0xd6, 0x17, 0x77, 0xd1, 0x11, 0x97, 0x90, 0x08, 0x00, 0x36, 0x55, 0xf3, 0x02,
];
pub(super) const REVERSE_TAG: u16 = 0xf9;

fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

// Count, then CLSID + UTF-16 length (including NUL) + string + one flag.
// We never interpret or fetch the optional code locations from the template.
fn classes(data: &[u8]) -> Result<Vec<[u8; 16]>, String> {
    let invalid = || "invalid /AppObject service table".to_owned();
    let mut rest = data.get(4..).ok_or_else(invalid)?;
    let mut ids = Vec::new();
    for _ in 0..word(data, 0) {
        let header = rest.get(..20).ok_or_else(invalid)?;
        let bytes = (word(header, 16) as usize)
            .checked_mul(2)
            .ok_or_else(invalid)?;
        let tail = &rest[20..];
        if !tail.get(..bytes).is_some_and(|s| s.ends_with(&[0, 0])) || tail.len() <= bytes {
            return Err(invalid());
        }
        ids.push(header[..16].try_into().unwrap());
        rest = &tail[bytes + 1..];
    }
    if !rest.is_empty() {
        return Err(invalid());
    }
    Ok(ids)
}

pub(super) fn registration(pkg: &PidPackage) -> Result<(u32, Option<Vec<u8>>), String> {
    let current = pkg
        .get_stream(PATH)
        .map_or(&[0u8; 4][..], |s| s.data.as_slice());
    let ids = classes(current)?;
    if let Some(index) = ids.iter().position(|id| *id == SMART_LABEL) {
        return Ok((index as u32, None));
    }
    let index = ids.len() as u32;
    let count = index.checked_add(1).ok_or("too many /AppObject entries")?;
    let mut table = current.to_vec();
    table[..4].copy_from_slice(&count.to_le_bytes());
    table.extend_from_slice(&SMART_LABEL);
    // Resolve an installed class. Do not embed an installation path or a URL.
    table.extend_from_slice(&1u32.to_le_bytes());
    table.extend_from_slice(&[0, 0, 1]);
    Ok((index, Some(table)))
}

pub(super) fn verify(pkg: &PidPackage, errors: &mut Vec<String>) {
    let mut labels = Vec::new();
    for (path, raw) in &pkg.streams {
        if !path
            .strip_prefix("/Sheet")
            .is_some_and(|n| n.parse::<u32>().is_ok())
        {
            continue;
        }
        for offset in SheetChain::walk(&raw.data).starts {
            let Some(h) = parse_live_psm_header(&raw.data, offset) else {
                continue;
            };
            if h.type_code != 0xfa || h.bytes_to_follow != 98 {
                continue;
            }
            let Some(p) = raw.data.get(h.body_start..h.body_start + 98) else {
                continue;
            };
            // Other dependency services, arities and payloads follow their own rules.
            if p[14..16] == [2, 0] && p[32..34] == [1, 0] && p[44..50] == [7, 0, 1, 0, 48, 0] {
                labels.push((word(p, 0), word(p, 40), [word(p, 16), word(p, 22)]));
            }
        }
    }
    if labels.is_empty() {
        return;
    }
    let services = pkg
        .get_stream(PATH)
        .and_then(|s| classes(&s.data).ok())
        .unwrap_or_default();
    let mut incoming = BTreeMap::<(u32, u32), usize>::new();
    for (path, map) in &pkg.parsed.psm_space_maps {
        let Some(base) = path
            .strip_prefix("/PSMspacemap/0x")
            .and_then(|s| u32::from_str_radix(s, 16).ok())
        else {
            continue;
        };
        for entry in &map.entries {
            for m in entry
                .members
                .iter()
                .take(usize::from(entry.live_member_count))
            {
                if m.tag == REVERSE_TAG {
                    *incoming
                        .entry((base | u32::from(entry.index), m.value))
                        .or_default() += 1;
                }
            }
        }
    }
    for (oid, index, targets) in labels {
        if services.get(index as usize) != Some(&SMART_LABEL) {
            errors.push(format!(
                "SmartLabel {oid} has invalid /AppObject index {index}"
            ));
        }
        for target in targets {
            if incoming.get(&(target, oid)) != Some(&1) {
                errors.push(format!(
                    "SmartLabel {oid} requires one 0xF9 reference from {target}"
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_table_has_bounded_records_and_no_tail() {
        let mut b = 1u32.to_le_bytes().to_vec();
        b.extend_from_slice(&SMART_LABEL);
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&[65, 0, 0, 0, 0]);
        assert_eq!(classes(&b).unwrap(), vec![SMART_LABEL]);
        for n in 0..b.len() {
            assert!(classes(&b[..n]).is_err());
        }
        b.push(0);
        assert!(classes(&b).is_err());
        b.pop();
        b[22..24].fill(0xff);
        assert!(classes(&b).is_err());
        assert!(classes(&[255; 4]).is_err());
    }
}
