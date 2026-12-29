//! #269. Exercise the locked reader on complete in-memory compound files.
//! No library instance, vendor program or installed project is needed.

#![cfg(not(target_arch = "wasm32"))]

use pid_parse::package::PidPackage;
use pid_parse::symbol_library::{read_symbol_geometry_from_bytes, SymbolGeometry, SymbolPrimitive};
use pid_parse::writer::{PidWriter, WritePlan};

fn record(kind: u16, payload: &[u8]) -> Vec<u8> {
    let mut data = kind.to_le_bytes().to_vec();
    data.extend((payload.len() as u32).to_le_bytes());
    data.extend(payload);
    data
}

fn chain(records: &[Vec<u8>]) -> Vec<u8> {
    let mut data = 0x6c90_f544_u32.to_le_bytes().to_vec();
    data.extend((records.len() as u32).to_le_bytes());
    data.extend(records.concat());
    data
}

fn shape(kind: u16, id: u32, page: u32, values: &[f64]) -> Vec<u8> {
    let mut data = vec![0; 18];
    data[..4].copy_from_slice(&id.to_le_bytes());
    data[4..8].copy_from_slice(&page.to_le_bytes());
    for v in values {
        data.extend(v.to_le_bytes());
    }
    if kind == 0x59 {
        data.push(0);
    }
    record(kind, &data)
}

fn filter(word: u16) -> Vec<u8> {
    let mut data: Vec<u8> = [90_u32, 0, 0, 2, 6, 1, 1, 0, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    data.extend(word.to_le_bytes());
    for _ in 0..6 {
        data.extend([0xff, 1, 0, 0xff]);
    }
    data.extend([0, 0, 2, 0]);
    data.extend([0; 16]); // Reserved bytes and an empty layer table.
    record(0x57, &data)
}

// Sheet24 sorts first in stream order. The pages share a stroke and may
// share a circle. Only Sheet6 has point records, neither of which draws.
fn read(radius: f64, extra_line: bool, filters: &[Vec<u8>]) -> SymbolGeometry {
    let mut six = vec![
        shape(0x18, 40, 6, &[-0.01, 0., 0.01, 0.]),
        shape(0x59, 41, 6, &[0., 0., radius]),
        shape(0x5e, 42, 6, &[0.01, 0.]),
        shape(0x5e, 43, 6, &[-0.01, 0.]),
    ];
    if extra_line {
        six.push(shape(0x18, 44, 6, &[0., 0., 0., 0.01]));
    }
    let other = [
        shape(0x18, 50, 24, &[-0.01, 0., 0.01, 0.]),
        shape(0x59, 51, 24, &[0., 0., 0.002]),
    ];
    read_sheets(&six, &other, filters)
}

fn read_sheets(six: &[Vec<u8>], other: &[Vec<u8>], filters: &[Vec<u8>]) -> SymbolGeometry {
    let mut package = PidPackage::new(None, Default::default(), Default::default());
    package.replace_stream("/PSMcluster0", chain(filters));
    package.replace_stream("/Sheet6", chain(six));
    package.replace_stream("/Sheet24", chain(other));
    let bytes = PidWriter::write_to_bytes(&package, &WritePlan::default()).unwrap();
    let body = read_symbol_geometry_from_bytes(&bytes).unwrap();
    assert!(body.short.is_empty() && body.chain_faults.is_empty());
    body
}

fn check(body: &SymbolGeometry, page: u32, count: usize, radius: f64) {
    let shown = body.displayed().unwrap();
    assert_eq!(shown.len(), count);
    assert!(shown.iter().all(|p| p.sheet_ref == page));
    let circles: Vec<_> = shown
        .iter()
        .filter_map(|p| match &p.primitive {
            SymbolPrimitive::Circle { radius, .. } => Some(*radius),
            _ => None,
        })
        .collect();
    assert_eq!(circles, [radius]);
}

#[test]
fn fallback_uses_visible_counts_even_when_the_other_page_has_points_and_a_larger_circle() {
    for radius in [0.001, 0.002, 0.003] {
        let body = read(radius, false, &[filter(1)]);
        assert!(body.sheet_views.is_empty());
        assert_eq!(body.primitives.len(), if radius == 0.002 { 2 } else { 3 });
        check(&body, 24, 2, 0.002);
    }
}

#[test]
fn removing_a_duplicate_breaks_a_tie_between_visible_counts() {
    let tied = read(0.001, true, &[]);
    assert_eq!(tied.primitives.len(), 4);
    check(&tied, 6, 2, 0.001);
    // One representable step keeps the second circle distinct.
    let near = f64::from_bits(0.002_f64.to_bits() + 1);
    check(&read(near, true, &[]), 6, 2, near);
    let duplicate = read(0.002, true, &[]);
    assert_eq!(duplicate.primitives.len(), 3);
    check(&duplicate, 24, 2, 0.002);
}

#[test]
fn only_a_decoded_normal_filter_moves_the_shared_line_to_sheet_six() {
    let mut short = filter(0);
    // Keep the fixed header and a valid envelope, omit the bitmaps.
    short.truncate(44);
    short[2..6].copy_from_slice(&38_u32.to_le_bytes());
    let rejected = read(0.001, false, &[short]);
    assert!(rejected.sheet_views.is_empty());
    check(&rejected, 24, 2, 0.002);
    let normal = read(0.001, false, &[filter(0)]);
    assert_eq!(normal.sheet_views.len(), 1);
    assert_eq!(normal.sheet_views[0].sheet_ref, 6);
    check(&normal, 6, 2, 0.001);
}

#[test]
fn symbol_info_requires_its_own_header_even_beside_another_record() {
    use pid_parse::parsers::sheet_records::decode_symbol_information_at;

    for (kind, len) in [(0_u16, 16), (1, 40), (3, 44), (11, 50)] {
        let mut payload = vec![0; len];
        payload[0] = 1;
        payload[12..14].copy_from_slice(&kind.to_le_bytes());
        if len >= 32 {
            payload[16..24].copy_from_slice(&0.125_f64.to_le_bytes());
            payload[24..32].copy_from_slice(&0.25_f64.to_le_bytes());
        }
        if len >= 44 {
            payload[40] = 4;
        }
        let data = chain(&[record(0xbd, &payload), record(0x89, &[0; 64])]);
        let info = decode_symbol_information_at(&data, 8);
        if len < 44 {
            assert!(info.is_none());
        } else {
            let info = info.unwrap();
            assert_eq!(info.extents, (0.125, 0.25));
            assert_eq!(info.byte_range, 8..14 + len);
        }
    }
}

#[test]
fn a_decoded_filter_with_a_visible_supplementary_layer_still_uses_fallback() {
    // The first bitmap has bit 1 set. A visible Label layer disqualifies
    // this view as a normal one, even when its fixed header is accepted.
    let mut with_label = filter(0);
    let offset = with_label.len() - 4;
    with_label[offset..].copy_from_slice(&1_u32.to_le_bytes());
    with_label.extend(5_u32.to_le_bytes());
    for c in "Label".encode_utf16() {
        with_label.extend(c.to_le_bytes());
    }
    with_label.extend(1_u16.to_le_bytes());
    let size = (with_label.len() - 6) as u32;
    with_label[2..6].copy_from_slice(&size.to_le_bytes());
    let supplementary = read(0.001, false, std::slice::from_ref(&with_label));
    assert_eq!(supplementary.sheet_views.len(), 1);
    check(&supplementary, 24, 2, 0.002);
    // Only the display bit changes.
    with_label[6 + 38 + 3] &= !2;
    check(&read(0.001, false, &[with_label]), 6, 2, 0.001);
}

#[test]
fn a_normal_sheet_needs_a_visible_stroke_but_does_not_need_the_most() {
    let point = shape(0x5e, 60, 6, &[0.01, 0.]);
    let other = [
        shape(0x18, 70, 24, &[-0.01, 0., 0.01, 0.]),
        shape(0x59, 71, 24, &[0., 0., 0.002]),
    ];
    let filters = [filter(0)];
    let empty = read_sheets(std::slice::from_ref(&point), &other, &filters);
    assert_eq!(empty.sheet_views.len(), 1);
    check(&empty, 24, 2, 0.002);

    let mut circle = shape(0x59, 61, 6, &[0., 0., 0.001]);
    // A complete circle with an extended payload is still a visible stroke.
    circle.extend([0, 0]);
    circle[2..6].copy_from_slice(&45_u32.to_le_bytes());
    let normal = read_sheets(&[point, circle], &other, &filters);
    assert_eq!(normal.primitives.len(), 3);
    check(&normal, 6, 1, 0.001);
}
