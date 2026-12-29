//! Counts in a PSM segment describe live, unowned objects without an
//! explicit map entry. Child strokes in a symbol definition belong to its
//! sheet even though they live in the same stream as the parent.
//! The style writer accounts for the new styles as it adds them.

use pid_parse::parsers::psm_tables::parse_psm_space_map;
use pid_parse::parsers::sheet_records::{parse_live_psm_header, SheetChain};
use pid_parse::PidPackage;
use std::collections::{BTreeMap, BTreeSet};

type Changes = Vec<(String, u16, u16)>;

fn read_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn differences(pkg: &PidPackage, prefix: &str) -> Result<Changes, String> {
    let mut roots = BTreeMap::<u32, BTreeSet<u16>>::new();
    let mut counts = Vec::new();
    for (path, stream) in &pkg.streams {
        let Some(name) = path.strip_prefix(prefix).and_then(|p| p.strip_prefix('/')) else {
            continue;
        };
        if !matches!(
            name,
            "PSMcluster0" | "Dynamic Attributes Metadata" | "Unclustered Dynamic Attributes"
        ) && !name
            .strip_prefix("Sheet")
            .is_some_and(|n| n.parse::<u32>().is_ok())
        {
            continue;
        }
        let data = &stream.data;
        let walk = SheetChain::walk(data);
        if !walk.is_sound() {
            // Never derive a replacement from a partial chain.
            return Ok(Vec::new());
        }
        for offset in walk.starts {
            let Some(h) = parse_live_psm_header(data, offset) else {
                continue;
            };
            if h.bytes_to_follow < 8 {
                continue;
            }
            let Some(pair) = data.get(h.body_start..h.body_start + 8) else {
                return Err(format!("truncated object header in {path}"));
            };
            let id = read_u32(pair);
            let ids = roots.entry(id & !0x1fff).or_default();
            if read_u32(&pair[4..]) == 0 {
                ids.insert((id & 0x1fff) as u16);
            }
        }
    }
    for (base, mut simple) in roots {
        let path = format!("{prefix}/PSMspacemap/0x{base:08x}");
        let Some(raw) = pkg.get_stream(&path) else {
            continue;
        };
        let map =
            parse_psm_space_map(&raw.data).ok_or_else(|| format!("invalid segment {path}"))?;
        for entry in map.entries {
            simple.remove(&entry.index);
        }
        // The mask above bounds the number of distinct indices by 8192.
        let count = simple.len() as u16;
        if count != map.simple_slot_capacity {
            counts.push((path, map.simple_slot_capacity, count));
        }
    }
    Ok(counts)
}

pub(super) fn synchronize(pkg: &mut PidPackage, server: Option<u32>) -> Result<(), String> {
    let mut changed = differences(pkg, "")?;
    if let Some(id) = server {
        changed.extend(differences(pkg, &format!("/JSite{id}"))?);
    }
    for (path, _, expected) in changed {
        let mut data = pkg.get_stream(&path).unwrap().data.clone();
        data[6..8].copy_from_slice(&expected.to_le_bytes());
        pkg.replace_stream(path, data);
    }
    Ok(())
}

pub(super) fn verify(pkg: &PidPackage, errors: &mut Vec<String>) -> Result<(), String> {
    let mut counts = differences(pkg, "")?;
    if let Some(id) = super::server_doc::find_server_document_oid(pkg) {
        counts.extend(differences(pkg, &format!("/JSite{id}"))?);
    }
    for (path, stored, expected) in counts {
        errors.push(format!(
            "{path}: simple count {stored}, expected {expected}"
        ));
    }
    Ok(())
}
