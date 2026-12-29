//! Binary PSM record-chain encoders for `igLine2d` (`0x0018`),
//! `igLineString2d` (`0x0084`), `igTextBox` (`0x004D`), `igSymbol2d` (`0x00CE`),
//! and `FreeFormAttrSet` (`0x0089`) (`L5-4` / `#129`).

const TYPE_IGLINE2D: u16 = 0x0018;
const TYPE_IGTEXTBOX: u16 = 0x004D;
#[cfg(test)]
const TYPE_JSHEET_LAYER: u16 = 0x0081;
const TYPE_IGLINESTRING2D: u16 = 0x0084;
const TYPE_FREEFORM_ATTR: u16 = 0x0089;
const TYPE_IGSYMBOL2D: u16 = 0x00CE;
#[cfg(test)]
const TYPE_JSHEET: u16 = 0x0114;

/// 原生 `0x00CE igSymbol2d` payload `+14..25` 头部固定标识（真实 SPPID 导出图 60/60 一致）。
const IGSYMBOL2D_HEADER_PREFIX: [u8; 11] = [
    0x10, 0x00, 0x00, 0x00, 0x1C, 0x4C, 0x00, 0x00, 0x01, 0x00, 0x0B,
];
const IGSYMBOL2D_MATRIX_TAG: [u8; 4] = [0x02, 0x00, 0xA7, 0x50];
const IGSYMBOL2D_DEFAULT_FLAGS: u32 = 0x0100_5601;

/// Convert paper millimetres to `.pid` sheet metres (`1 m = 1000 mm`).
pub fn mm_to_sheet_m(mm: f64) -> f64 {
    mm * 0.001
}

/// Parameters for encoding one `0x00CE igSymbol2d` placement record.
#[derive(Debug, Clone)]
pub struct SymbolRecordParams {
    pub oid: u32,
    pub sheet_layer_oid: u32,
    pub style_ref: u32,
    pub jsite_ref: u32,
    pub transform: [f64; 4],
    pub insertion_m: (f64, f64),
    pub uniform_scale: f64,
    pub definition_sheet_ref: u32,
    pub definition_site_ref: u32,
}

fn wrap_psm_record(type_code: u16, payload: &[u8]) -> Vec<u8> {
    let mut rec = Vec::with_capacity(6 + payload.len());
    rec.extend_from_slice(&type_code.to_le_bytes());
    rec.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    rec.extend_from_slice(payload);
    rec
}

fn check_coord_pair(pt: (f64, f64)) -> Result<(), String> {
    if !pt.0.is_finite() || !pt.1.is_finite() || pt.0.abs() > 1e9 || pt.1.abs() > 1e9 {
        return Err(format!("coordinate out of domain: ({}, {})", pt.0, pt.1));
    }
    Ok(())
}

/// Encode a full 56-byte `0x0018 igLine2d` record (6B PSM envelope + 50B payload).
pub fn encode_igline2d_record(
    oid: u32,
    sheet_layer_oid: u32,
    style_index: u32,
    start_m: (f64, f64),
    end_m: (f64, f64),
) -> Result<Vec<u8>, String> {
    check_coord_pair(start_m)?;
    check_coord_pair(end_m)?;
    if (end_m.0 - start_m.0).abs() < 1e-12 && (end_m.1 - start_m.1).abs() < 1e-12 {
        return Err(
            "degenerate zero-length igLine2d is rejected by native/pid-parse reader".into(),
        );
    }
    let mut payload = Vec::with_capacity(50);
    payload.extend_from_slice(&oid.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes()); // parent_ref
    payload.extend_from_slice(&sheet_layer_oid.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes()); // direct-on-sheet graphic flags (0x0000; 0x0010 only in 0x00FA groups, never 0x0001)
    payload.extend_from_slice(&style_index.to_le_bytes());
    payload.extend_from_slice(&start_m.0.to_le_bytes());
    payload.extend_from_slice(&start_m.1.to_le_bytes());
    payload.extend_from_slice(&end_m.0.to_le_bytes());
    payload.extend_from_slice(&end_m.1.to_le_bytes());
    Ok(wrap_psm_record(TYPE_IGLINE2D, &payload))
}

/// Encode a `0x0084 igLineString2d` polyline record (`6 + 24 + vc*16` bytes).
pub fn encode_iglinestring2d_record(
    oid: u32,
    sheet_layer_oid: u32,
    style_index: u32,
    vertices_m: &[(f64, f64)],
) -> Result<Vec<u8>, String> {
    if vertices_m.len() < 2 {
        return Err("igLineString2d requires at least 2 vertices".into());
    }
    if sheet_layer_oid > 0xFFFF {
        return Err(format!(
            "igLineString2d sheet_layer_oid must be <= 0xFFFF, got {sheet_layer_oid}"
        ));
    }
    for &v in vertices_m {
        check_coord_pair(v)?;
    }
    let vc = vertices_m.len();
    let mut payload = Vec::with_capacity(24 + vc * 16);
    payload.extend_from_slice(&oid.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes()); // parent_ref
    payload.extend_from_slice(&sheet_layer_oid.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes()); // direct-on-sheet graphic flags
    payload.extend_from_slice(&style_index.to_le_bytes());
    payload.extend_from_slice(&(vc as u32).to_le_bytes());
    payload.push(1u8); // form = 1
    payload.push(1u8); // scope = 1
    for &(x, y) in vertices_m {
        payload.extend_from_slice(&x.to_le_bytes());
        payload.extend_from_slice(&y.to_le_bytes());
    }
    Ok(wrap_psm_record(TYPE_IGLINESTRING2D, &payload))
}

/// 文字的插入点在这一行字的哪一头：左端、正中、右端。竖向都在字的半高处。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAnchor {
    Left,
    #[default]
    Centre,
    Right,
}

impl TextAnchor {
    /// 记录末尾的锚点字节：高半字节是左、中、右，低半字节 5 是竖向落在字的半高处。
    /// 这三个值都是 SPPID 自己存的图纸里用的，居中的 0x15 最常见。
    fn code(self) -> u8 {
        match self {
            Self::Left => 0x05,
            Self::Centre => 0x15,
            Self::Right => 0x25,
        }
    }
}

/// 一处文字摆在哪：插入点（米）、方向、插入点在这行字的哪一头。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextPlacement {
    pub insertion_m: (f64, f64),
    pub rotation_rad: f64,
    pub anchor: TextAnchor,
}

/// Single-child native label. The first two references identify the owner
/// graphic and its attribute row. The child text points back to this record.
pub(super) fn encode_label_record(
    oid: u32,
    sheet: u32,
    symbol: u32,
    row: u32,
    text: u32,
    service_index: u32,
) -> Vec<u8> {
    let mut payload = Vec::new();
    for value in [oid, sheet, 0] {
        payload.extend_from_slice(&value.to_le_bytes());
    }
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&2u16.to_le_bytes());
    for member in [symbol, row] {
        payload.extend_from_slice(&member.to_le_bytes());
        payload.extend_from_slice(&1u16.to_le_bytes());
    }
    for word in [1u16, 0xfffb, 1] {
        payload.extend_from_slice(&word.to_le_bytes());
    }
    payload.extend_from_slice(&text.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&service_index.to_le_bytes());
    for word in [7u16, 1, 48, 128, 0, 2, 1] {
        payload.extend_from_slice(&word.to_le_bytes());
    }
    // Single text dependency, with no placement overrides.
    payload.resize(98, 0);
    wrap_psm_record(0x00fa, &payload)
}

/// Encode a `0x004D igTextBox` shape-1 text annotation record.
pub fn encode_igtextbox_record(
    oid: u32,
    parent_ref: u32,
    sheet_layer_oid: u32,
    style_index: u32,
    text: &str,
    placement: &TextPlacement,
) -> Result<Vec<u8>, String> {
    let TextPlacement {
        insertion_m,
        rotation_rad,
        anchor,
    } = *placement;
    check_coord_pair(insertion_m)?;
    if !rotation_rad.is_finite() {
        return Err("igTextBox rotation_rad must be finite".into());
    }
    let utf16: Vec<u16> = text.encode_utf16().collect();
    if utf16.len() > 1024 {
        return Err(format!(
            "igTextBox text exceeds 1024 UTF-16 units ({})",
            utf16.len()
        ));
    }
    // Shape 1: 22B header + 2B count + 2*N UTF-16LE + 36B placement tail
    let mut payload = Vec::with_capacity(24 + utf16.len() * 2 + 36);
    payload.extend_from_slice(&oid.to_le_bytes());
    payload.extend_from_slice(&parent_ref.to_le_bytes());
    payload.extend_from_slice(&sheet_layer_oid.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes()); // direct-on-sheet graphic flags
    payload.extend_from_slice(&style_index.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes()); // text_sub_type = 1
    payload.extend_from_slice(&1u16.to_le_bytes()); // tail_kind = 1 (36-byte standard placement tail)
    payload.extend_from_slice(&(utf16.len() as u16).to_le_bytes()); // count at +22..24
    for u in utf16 {
        payload.extend_from_slice(&u.to_le_bytes());
    }
    // 36-byte placement tail: x, y, cos, sin, 4-byte trailer (anchor_code at +35)
    let (sin_v, cos_v) = rotation_rad.sin_cos();
    payload.extend_from_slice(&insertion_m.0.to_le_bytes());
    payload.extend_from_slice(&insertion_m.1.to_le_bytes());
    payload.extend_from_slice(&cos_v.to_le_bytes());
    payload.extend_from_slice(&sin_v.to_le_bytes());
    payload.extend_from_slice(&[0u8, 0, 0, anchor.code()]);
    Ok(wrap_psm_record(TYPE_IGTEXTBOX, &payload))
}

/// Encode a 119-byte `0x00CE igSymbol2d` symbol placement record (6B envelope + 113B payload).
pub fn encode_igsymbol2d_record(params: &SymbolRecordParams) -> Result<Vec<u8>, String> {
    check_coord_pair(params.insertion_m)?;
    if !params
        .transform
        .iter()
        .all(|v| v.is_finite() && v.abs() <= 1e9)
    {
        return Err("igSymbol2d transform matrix contains non-finite values".into());
    }
    let scale = if params.uniform_scale.is_finite() && params.uniform_scale > 0.0 {
        params.uniform_scale
    } else {
        1.0
    };

    let mut payload = Vec::with_capacity(113);
    payload.extend_from_slice(&params.oid.to_le_bytes()); // 0..4
    payload.extend_from_slice(&0u32.to_le_bytes()); // 4..8 parent_ref
    payload.extend_from_slice(&params.sheet_layer_oid.to_le_bytes()); // 8..12
    payload.extend_from_slice(&0u16.to_le_bytes()); // 12..14 direct-on-sheet graphic flags
    payload.extend_from_slice(&IGSYMBOL2D_HEADER_PREFIX); // 14..25
    payload.extend_from_slice(&params.style_ref.to_le_bytes()); // 25..29 style_ref
    payload.extend_from_slice(&params.jsite_ref.to_le_bytes()); // 29..33 jsite_ref
    payload.extend_from_slice(&IGSYMBOL2D_MATRIX_TAG); // 33..37
    for &m in &params.transform {
        payload.extend_from_slice(&m.to_le_bytes()); // 37..69
    }
    payload.extend_from_slice(&params.insertion_m.0.to_le_bytes()); // 69..77
    payload.extend_from_slice(&params.insertion_m.1.to_le_bytes()); // 77..85
    payload.extend_from_slice(&scale.to_le_bytes()); // 85..93
    payload.extend_from_slice(&IGSYMBOL2D_DEFAULT_FLAGS.to_le_bytes()); // 93..97 flags
    payload.extend_from_slice(&0u32.to_le_bytes()); // 97..101 has_membassy = 0
    payload.extend_from_slice(&0u32.to_le_bytes()); // 101..105
    payload.extend_from_slice(&params.definition_sheet_ref.to_le_bytes()); // 105..109
    payload.extend_from_slice(&params.definition_site_ref.to_le_bytes()); // 109..113
    debug_assert_eq!(payload.len(), 113);

    Ok(wrap_psm_record(TYPE_IGSYMBOL2D, &payload))
}

fn attr_frame(tag: u16, body: &[u8]) -> Result<Vec<u8>, String> {
    let total_len = body
        .len()
        .checked_add(4)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| "FreeFormAttrSet field exceeds u16 frame limit".to_string())?;
    let mut out = Vec::with_capacity(usize::from(total_len));
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&total_len.to_le_bytes());
    out.extend_from_slice(body);
    Ok(out)
}

/// Encode a `0x0089 FreeFormAttrSet` attribute row record (`P&IDAttributes` or custom class).
pub fn encode_freeform_attr_row_record(
    row_oid: u32,
    described_oid: u32,
    attr_class: &str,
    text_fields: &[(&str, &str)],
) -> Result<Vec<u8>, String> {
    if attr_class.is_empty()
        || attr_class.len() > 64
        || !attr_class.bytes().all(|b| (0x20..0x7F).contains(&b))
    {
        return Err(format!("invalid FreeFormAttrSet class name {attr_class:?}"));
    }

    // Build `+20..` attribute body first so `+18..20` records exact `body.len()` (`payload.len() - 20`).
    let mut body = Vec::new();

    // Set header at +20 (`tag = 0x0000`)
    let mut hdr_body = Vec::with_capacity(attr_class.len() + 2);
    hdr_body.push(0u8);
    hdr_body.extend_from_slice(attr_class.as_bytes());
    hdr_body.push(0u8);
    body.extend_from_slice(&attr_frame(0x0000, &hdr_body)?);

    // Text fields (`tag = 0x8010`)
    for &(fname, fval) in text_fields {
        if fname.is_empty() || fname.len() > 64 || !fname.bytes().all(|b| (0x20..0x7F).contains(&b))
        {
            return Err(format!("invalid FreeFormAttrSet field name {fname:?}"));
        }
        if fval.as_bytes().contains(&0) {
            return Err(format!(
                "FreeFormAttrSet text value for {fname} contains NUL"
            ));
        }
        let mut fbody = Vec::with_capacity(1 + fname.len() + 1 + fval.len() + 1);
        fbody.push(1u8);
        fbody.extend_from_slice(fname.as_bytes());
        fbody.push(0u8);
        fbody.extend_from_slice(fval.as_bytes());
        fbody.push(0u8);
        body.extend_from_slice(&attr_frame(0x8010, &fbody)?);
    }

    let body_len = u16::try_from(body.len())
        .map_err(|_| "FreeFormAttrSet body exceeds u16 length limit".to_string())?;
    let mut payload = Vec::with_capacity(20 + body.len());
    payload.extend_from_slice(&row_oid.to_le_bytes()); // +0..4
    payload.extend_from_slice(&[0u8; 8]); // +4..12
    payload.extend_from_slice(&described_oid.to_le_bytes()); // +12..16
    payload.extend_from_slice(&[0xFF, 0xFF]); // +16..18
    payload.extend_from_slice(&body_len.to_le_bytes()); // +18..20 == payload.len() - 20
    payload.extend_from_slice(&body);

    Ok(wrap_psm_record(TYPE_FREEFORM_ATTR, &payload))
}

/// Build native `"OLES"` format `JProperties` bytes carrying the normalized `.sym` paths.
pub(crate) fn encode_jproperties_for_sym_path(sym_rel_path: &str) -> Vec<u8> {
    super::server_doc::encode_oles_jproperties(sym_rel_path)
}

/// Build a self-contained fallback embedded `JSite<site_id>` symbol cache
/// (`JProperties` + `PSMcluster0` with `JSheet 6`, `JSheetLayer 8 Default`, and
/// 2 crosshair `igLine2d` strokes) for unit tests.
#[cfg(test)]
pub(crate) fn build_fallback_jsite_streams(
    site_id: u32,
    sym_rel_path: &str,
) -> (u32, Vec<(String, Vec<u8>)>) {
    let def_sheet_oid = 6u32;
    let def_layer_oid = 8u32;

    // 0x0114 JSheet minimal record (`oid = 6`)
    let mut jsheet_payload = vec![0u8; 28 + 164];
    jsheet_payload[0..4].copy_from_slice(&def_sheet_oid.to_le_bytes());
    jsheet_payload[12..20].copy_from_slice(&1.0f64.to_le_bytes());
    let jsheet_rec = wrap_psm_record(TYPE_JSHEET, &jsheet_payload);

    // 0x0081 JSheetLayer (`oid = 8`, `object_count = 2`, `layer_number = 0`, `name = "Default"`)
    let mut layer_payload = Vec::new();
    layer_payload.extend_from_slice(&def_layer_oid.to_le_bytes()); // +0 oid
    layer_payload.extend_from_slice(&0u32.to_le_bytes()); // +4 parent_ref
    layer_payload.extend_from_slice(&0u32.to_le_bytes()); // +8 aux_hi
    layer_payload.extend_from_slice(&2u32.to_le_bytes()); // +12 object_count = 2
    layer_payload.extend_from_slice(&0u32.to_le_bytes()); // +16 layer_number = 0
    let name_u16: Vec<u16> = "Default".encode_utf16().collect();
    layer_payload.extend_from_slice(&(name_u16.len() as u32).to_le_bytes());
    for u in name_u16 {
        layer_payload.extend_from_slice(&u.to_le_bytes());
    }
    layer_payload.extend_from_slice(&0u32.to_le_bytes()); // empty secondary_name
    layer_payload.extend_from_slice(&0u32.to_le_bytes()); // trailing_word
    let layer_rec = wrap_psm_record(TYPE_JSHEET_LAYER, &layer_payload);

    let l1 = encode_igline2d_record(10, def_layer_oid, 1, (-0.002, -0.002), (0.002, 0.002))
        .expect("fallback stroke 1");
    let l2 = encode_igline2d_record(11, def_layer_oid, 1, (-0.002, 0.002), (0.002, -0.002))
        .expect("fallback stroke 2");

    let mut cluster = Vec::new();
    cluster.extend_from_slice(&0x6C90_F544u32.to_le_bytes());
    cluster.extend_from_slice(&4u32.to_le_bytes()); // 4 live records
    cluster.extend_from_slice(&jsheet_rec);
    cluster.extend_from_slice(&layer_rec);
    cluster.extend_from_slice(&l1);
    cluster.extend_from_slice(&l2);

    let jprops = encode_jproperties_for_sym_path(sym_rel_path);
    let streams = vec![
        (format!("/JSite{site_id}/JProperties"), jprops),
        (format!("/JSite{site_id}/PSMcluster0"), cluster),
    ];
    (def_sheet_oid, streams)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pid_parse::parsers::sheet_records::{
        decode_iglines, decode_iglinestrings, decode_igsymbols, decode_igtextboxes,
    };

    fn wrap_chain(rec: &[u8]) -> Vec<u8> {
        let mut chain = Vec::with_capacity(8 + rec.len());
        chain.extend_from_slice(&0x6C90_F544u32.to_le_bytes());
        chain.extend_from_slice(&1u32.to_le_bytes());
        chain.extend_from_slice(rec);
        chain
    }

    #[test]
    fn encoded_line_has_zero_sub_type_and_decodes() {
        let rec = encode_igline2d_record(101, 12, 1, (0.01, 0.02), (0.05, 0.02)).unwrap();
        let payload = &rec[6..];
        assert_eq!(&payload[12..14], &0u16.to_le_bytes());
        let decoded = decode_iglines(&wrap_chain(&rec));
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].oid, 101);
        assert_eq!(decoded[0].sub_type_word, 0);
    }

    #[test]
    fn encoded_linestring_has_zero_sub_type_form1_scope1_and_decodes() {
        let rec = encode_iglinestring2d_record(
            102,
            12,
            1,
            &[(0.01, 0.01), (0.03, 0.01), (0.03, 0.04)],
        )
        .unwrap();
        let payload = &rec[6..];
        assert_eq!(&payload[12..14], &0u16.to_le_bytes());
        assert_eq!(payload[22], 1);
        assert_eq!(payload[23], 1);
        let decoded = decode_iglinestrings(&wrap_chain(&rec));
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].oid, 102);
        assert_eq!(decoded[0].sub_type_word, 0);
        assert_eq!(decoded[0].form, 1);
        assert_eq!(decoded[0].scope, 1);
    }

    #[test]
    fn encoded_textbox_has_zero_sub_type_tail_kind1_and_decodes() {
        let placement = TextPlacement {
            insertion_m: (0.12, 0.08),
            rotation_rad: std::f64::consts::FRAC_PI_4,
            anchor: TextAnchor::Centre,
        };
        let rec = encode_igtextbox_record(103, 6, 12, 5, "收发球筒 V-101", &placement).unwrap();
        let payload = &rec[6..];
        assert_eq!(&payload[12..14], &0u16.to_le_bytes());
        assert_eq!(&payload[18..20], &1u16.to_le_bytes());
        assert_eq!(&payload[20..22], &1u16.to_le_bytes());
        let decoded = decode_igtextboxes(&wrap_chain(&rec));
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].oid, 103);
        assert_eq!(decoded[0].sub_type_word, 0);
        assert_eq!(decoded[0].text_sub_type, 1);
        assert_eq!(decoded[0].text, "收发球筒 V-101");
    }

    #[test]
    fn encoded_symbol_has_zero_sub_type_and_decodes() {
        let rec = encode_igsymbol2d_record(&SymbolRecordParams {
            oid: 104,
            sheet_layer_oid: 8,
            style_ref: 1,
            jsite_ref: 200,
            transform: [1.0, 0.0, 0.0, 1.0],
            insertion_m: (0.2, 0.15),
            uniform_scale: 1.0,
            definition_sheet_ref: 38,
            definition_site_ref: 145,
        })
        .unwrap();
        let payload = &rec[6..];
        assert_eq!(&payload[12..14], &0u16.to_le_bytes());
        assert_eq!(&payload[14..25], &IGSYMBOL2D_HEADER_PREFIX);
        assert_eq!(&payload[93..97], &IGSYMBOL2D_DEFAULT_FLAGS.to_le_bytes());
        let decoded = decode_igsymbols(&wrap_chain(&rec));
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].oid, 104);
        assert_eq!(decoded[0].jsite_ref, 200);
        assert_eq!(decoded[0].definition_sheet_ref, 38);
        assert_eq!(decoded[0].definition_site_ref, 145);
    }

    #[test]
    fn encoded_freeform_attr_records_exact_body_length() {
        for (class, fields) in [
            ("SymbolIcon", &[][..]),
            ("P&ID Symbol", &[("Version", "05.00")][..]),
            (
                "P&IDAttributes",
                &[("ModelID", "ABC123"), ("DrawingNo", "DWG-01")][..],
            ),
        ] {
            let rec = encode_freeform_attr_row_record(105, 104, class, fields).unwrap();
            let payload = &rec[6..];
            assert_eq!(&payload[16..18], &[0xFF, 0xFF]);
            let declared_len = u16::from_le_bytes([payload[18], payload[19]]) as usize;
            assert_eq!(declared_len, payload.len() - 20);
        }
    }
}
