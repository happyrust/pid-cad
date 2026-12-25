//! 原生 SPPID 全局符号定义缓存 `/JSite<server_doc_oid>`（`Server Document`）
//! 及顶层关联记录（`0x004A`、`0x004F`、`0x00EC`、`PSMroots`、`"OLES"` `JProperties`）构建与维护。
//!
//! 所有记录布局与静态骨架均从真实 SPPID 导出图纸实测得出：
//! - 顶层 `/PSMroots` 登记 `(server_doc_oid, "Server Document")`；
//! - `/JSite<server_doc_oid>` 携带非零 storage CLSID `0a1cf23d-6dca-11d2-bda6-0800369bd002`
//!   及完整的 14 个子流；
//! - 每个不同符号种类对应顶层 1 条 `0x00EC`（`oid = jsite_ref`）与仅含 `"OLES"` 格式
//!   `JProperties` 流的 `/JSite<jsite_ref>`，同时在 `Server Document` 内分配一套独立子图
//!   （`0x00ED` / `0x00BD` / `0x0086` / `0x0114` / `0x0042` / `0x0081` / `0x0057` / `0x0089`
//!   及重编号、重映射样式的符号本体几何记录）。

use std::collections::{BTreeMap, BTreeSet};

use pid_parse::parsers::psm_tables::{parse_psm_roots, parse_psm_space_map, SPACE_MAP_MAGIC};
use pid_parse::parsers::sheet_records::{
    decode_igarc_at, decode_igcircle_at, decode_igellipticalarc_at, decode_igline_at,
    decode_iglinestring_at, decode_igtextbox_at, parse_live_psm_header, SheetChain,
    PSM_TYPE_CODE_IGARC2D, PSM_TYPE_CODE_IGBOUNDARY2D, PSM_TYPE_CODE_IGBSPCURVE2D,
    PSM_TYPE_CODE_IGCIRCLE2D, PSM_TYPE_CODE_IGDIMENSION, PSM_TYPE_CODE_IGELLIPSE2D,
    PSM_TYPE_CODE_IGELLIPTICALARC2D, PSM_TYPE_CODE_IGLINE2D, PSM_TYPE_CODE_IGLINESTRING2D,
    PSM_TYPE_CODE_IGRECTANGLE2D, PSM_TYPE_CODE_IGTEXTBOX, PSM_TYPE_CODE_JSHEET,
};
use pid_parse::style_link::DocumentStyleTable;
use pid_parse::{PidPackage, Uuid};

use super::oid::SeedOidPool;
use super::records::encode_freeform_attr_row_record;
use super::sheet_table::Extent;
use super::styles::{LineLook, TextLook, TextStyles};

pub(super) const CHAIN_MAGIC: u32 = 0x6C90_F544;
pub(super) const SPACE_MAP_ENTRY_LIVE: u32 = 0x0002_0000;
const PSM_ROOTS_MAGIC: u32 = 0x746F_6F72;

pub(super) const TYPE_LDC_SITE: u16 = 0x004A;
pub(super) const TYPE_SITE_LDC_RELATION: u16 = 0x004F;
pub(super) const TYPE_JSHEET_LAYER_MANAGER: u16 = 0x0042;
pub(super) const TYPE_VIEW_FILTER: u16 = 0x0057;
pub(super) const TYPE_TOP_VF_SET: u16 = 0x0060;
pub(super) const TYPE_JSHEET_LAYER: u16 = 0x0081;
pub(super) const TYPE_SECTION: u16 = 0x0086;
pub(super) const TYPE_SYMBOL_INFORMATION: u16 = 0x00BD;
pub(super) const TYPE_FLAVOR_MANAGER: u16 = 0x00EC;
pub(super) const TYPE_FLAVOR_HOLDER: u16 = 0x00ED;

pub(super) const SERVER_DOCUMENT_ROOT_NAME: &str = "Server Document";
const SITE_LDC_KIND_SERVER_DOC: u16 = 0x0105;

/// 原生 SPPID `Server Document` 存储的 CFB CLSID (`0a1cf23d-6dca-11d2-bda6-0800369bd002`)。
pub(super) const SERVER_DOCUMENT_CLSID: Uuid = Uuid::from_bytes_le([
    0x3d, 0xf2, 0x1c, 0x0a, 0xca, 0x6d, 0xd2, 0x11, 0xbd, 0xa6, 0x08, 0x00, 0x36, 0x9b, 0xd0, 0x02,
]);

/// 读图器从符号体抽取并展示的图形记录类型。
pub(super) const SYMBOL_BODY_TYPES: [u16; 11] = [
    PSM_TYPE_CODE_IGLINE2D,
    PSM_TYPE_CODE_IGLINESTRING2D,
    PSM_TYPE_CODE_IGCIRCLE2D,
    PSM_TYPE_CODE_IGARC2D,
    PSM_TYPE_CODE_IGELLIPSE2D,
    PSM_TYPE_CODE_IGELLIPTICALARC2D,
    PSM_TYPE_CODE_IGBSPCURVE2D,
    PSM_TYPE_CODE_IGRECTANGLE2D,
    PSM_TYPE_CODE_IGBOUNDARY2D,
    PSM_TYPE_CODE_IGTEXTBOX,
    PSM_TYPE_CODE_IGDIMENSION,
];

// ---- `Server Document` 固定静态流与 oid 1..12 骨架（经真值 .pid 比对一致） ----

const SD_APP_OBJECT: [u8; 4] = [0x00, 0x00, 0x00, 0x00];
const SD_DOC_VERSION2: [u8; 21] = [
    0x34, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x81, 0x00, 0x00, 0x09,
    0x00, 0x90, 0x00, 0x00, 0x00,
];
const SD_DEFAULT_DOC_VERSION3: [u8; 48] = *b"SmartPlantPID.a\0090000.0144\0SV\0\001/01/26 00:00\0\0";
const SD_DYNAMIC_ATTR_META: [u8; 28] = [
    0x44, 0xf5, 0x90, 0x6c, 0x01, 0x00, 0x00, 0x00, 0x6d, 0x00, 0x0e, 0x00, 0x00, 0x00, 0x00, 0x40,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const SD_JPROPERTIES: [u8; 8] = [0x4f, 0x4c, 0x45, 0x53, 0x00, 0x00, 0x01, 0x00];
const SD_JSITES_LIST: [u8; 8] = [0x4f, 0x4c, 0x45, 0x4d, 0x00, 0x00, 0x00, 0x00];
const SD_SEGMENT_TABLE: [u8; 12] = [
    0x73, 0x74, 0x61, 0x62, 0x04, 0x00, 0x00, 0x00, 0x01, 0x01, 0x01, 0x00,
];
const SD_SPACEMAP_4000: [u8; 12] = [
    0x74, 0x73, 0x65, 0x67, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00,
];
const SD_MIN_STYLE_SPACEMAP: [u8; 12] = [
    0x74, 0x73, 0x65, 0x67, 0x00, 0x00, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00,
];

const SD_CLUSTER_TABLE: [u8; 163] = [
    0x63, 0x6c, 0x73, 0x74, 0x03, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x18, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x50, 0x00, 0x53, 0x00, 0x4d,
    0x00, 0x63, 0x00, 0x6c, 0x00, 0x75, 0x00, 0x73, 0x00, 0x74, 0x00, 0x65, 0x00, 0x72, 0x00, 0x30,
    0x00, 0x00, 0x00, 0x1a, 0x00, 0x00, 0x00, 0x01, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00,
    0x00, 0x00, 0x53, 0x00, 0x74, 0x00, 0x79, 0x00, 0x6c, 0x00, 0x65, 0x00, 0x43, 0x00, 0x6c, 0x00,
    0x75, 0x00, 0x73, 0x00, 0x74, 0x00, 0x65, 0x00, 0x72, 0x00, 0x00, 0x00, 0x38, 0x00, 0x00, 0x00,
    0x01, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x44, 0x00, 0x79, 0x00, 0x6e,
    0x00, 0x61, 0x00, 0x6d, 0x00, 0x69, 0x00, 0x63, 0x00, 0x20, 0x00, 0x41, 0x00, 0x74, 0x00, 0x74,
    0x00, 0x72, 0x00, 0x69, 0x00, 0x62, 0x00, 0x75, 0x00, 0x74, 0x00, 0x65, 0x00, 0x73, 0x00, 0x20,
    0x00, 0x4d, 0x00, 0x65, 0x00, 0x74, 0x00, 0x61, 0x00, 0x64, 0x00, 0x61, 0x00, 0x74, 0x00, 0x61,
    0x00, 0x00, 0x00,
];

const SD_BASE_REC_01_DOCSTORE: (u16, &[u8]) = (
    0x0075,
    &[
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0xf0, 0x3f, 0x01, 0x03, 0x00, 0x00, 0x00, 0x16, 0x00, 0x00, 0x00, 0x53,
        0x00, 0x69, 0x00, 0x74, 0x00, 0x65, 0x00, 0x4f, 0x00, 0x62, 0x00, 0x6a, 0x00, 0x65, 0x00,
        0x63, 0x00, 0x74, 0x00, 0x73, 0x00, 0x02, 0x00, 0x00, 0x00, 0x1a, 0x00, 0x00, 0x00, 0x50,
        0x00, 0x72, 0x00, 0x65, 0x00, 0x66, 0x00, 0x65, 0x00, 0x72, 0x00, 0x65, 0x00, 0x6e, 0x00,
        0x63, 0x00, 0x65, 0x00, 0x53, 0x00, 0x65, 0x00, 0x74, 0x00, 0x03, 0x00, 0x00, 0x00, 0x0c,
        0x00, 0x00, 0x00, 0x53, 0x00, 0x68, 0x00, 0x65, 0x00, 0x65, 0x00, 0x74, 0x00, 0x73, 0x00,
        0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ],
);

const SD_BASE_REC_02: (u16, &[u8]) = (
    0x0004,
    &[0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
);

const SD_BASE_REC_03: (u16, &[u8]) = (
    0x0002,
    &[
        0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x16, 0x00, 0x01,
        0x00, 0x15, 0x02, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x16, 0x02, 0x01, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x17, 0x02, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x02, 0x3d, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x02, 0x02, 0x59, 0x01, 0x00, 0x00, 0x01, 0x00, 0x03, 0x02, 0x59, 0x01,
        0x00, 0x00, 0x01, 0x00, 0x04, 0x02, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x05, 0x02, 0x10,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x06, 0x02, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x07, 0x02,
        0x4e, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x02, 0x59, 0x01, 0x00, 0x00, 0x01, 0x00, 0x09,
        0x02, 0x59, 0x01, 0x00, 0x00, 0x01, 0x00, 0x0a, 0x02, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00,
        0x0b, 0x02, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x00, 0x01,
        0x00, 0x0d, 0x02, 0x7d, 0x00, 0x00, 0x00, 0x01, 0x00, 0x0e, 0x02, 0x02, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x0f, 0x02, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x10, 0x02, 0x00, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x12, 0x02, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x13, 0x02, 0x10, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00,
    ],
);

const SD_BASE_REC_04_SECTION: (u16, &[u8]) = (
    0x0086,
    &[
        0x04, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x08, 0x00, 0x53, 0x00, 0x65, 0x00, 0x63, 0x00, 0x74, 0x00,
        0x69, 0x00, 0x6f, 0x00, 0x6e, 0x00, 0x31, 0x00, 0x02, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x06, 0x00, 0x53, 0x00, 0x68, 0x00, 0x65, 0x00, 0x65, 0x00, 0x74, 0x00, 0x31,
        0x00, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
    ],
);

const SD_BASE_REC_05_VIEW: (u16, &[u8]) = (
    0x0076,
    &[
        0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x5a, 0x00, 0x00, 0x00, 0x5a, 0x00, 0x00, 0x00, 0x32,
        0x02, 0x00, 0x00, 0x32, 0x02, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x53, 0x00, 0x6b, 0x00,
        0x65, 0x00, 0x74, 0x00, 0x63, 0x00, 0x68, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x01, 0x00,
        0x00, 0x00, 0xff, 0xff, 0xff, 0x00, 0x02, 0x00, 0x00, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x06,
        0x00, 0x00, 0x00, 0x0b, 0x00, 0x00, 0x00, 0x01, 0x00, 0x20, 0x00, 0x8d, 0x46, 0xa3, 0xd1,
        0x68, 0x74, 0xb2, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8d, 0x46, 0xa3, 0xd1, 0x68, 0x74, 0xb2, 0xc0, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x8d, 0x46, 0xa3, 0xd1, 0x68, 0x74, 0xb2, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0xf2, 0xff, 0xff, 0xff, 0xff, 0x7f, 0x52, 0xc0, 0x01, 0x00, 0x00, 0x00, 0x00,
        0xa8, 0x8c, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0xf0, 0x3f, 0xff, 0xff, 0xff, 0xff, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0xec, 0xec, 0xa6, 0x81, 0x0c, 0x0a, 0x90, 0xbf, 0x94, 0xf8,
        0xef, 0xd4, 0x36, 0xd8, 0xc8, 0xbf, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc0, 0x01, 0x00, 0x00, 0x40, 0x3f, 0x00,
        0x00, 0x40, 0x3f, 0x01, 0x00, 0x00, 0x00,
    ],
);

const SD_BASE_REC_06_SHEET1: (u16, &[u8]) = (
    0x0114,
    &[
        0x06, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
        0x02, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x06, 0x00, 0x53, 0x00, 0x68, 0x00, 0x65, 0x00,
        0x65, 0x00, 0x74, 0x00, 0x31, 0x00, 0x08, 0x00, 0x53, 0x00, 0x65, 0x00, 0x63, 0x00, 0x74,
        0x00, 0x69, 0x00, 0x6f, 0x00, 0x6e, 0x00, 0x31, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0x52, 0x27, 0xa0, 0x89, 0xb0,
        0xe1, 0xd1, 0x3f, 0x0c, 0x00, 0x00, 0x00, 0x50, 0x6b, 0x9a, 0x77, 0x9c, 0xa2, 0xcb, 0x3f,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0,
        0x3f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f,
    ],
);

const SD_BASE_REC_07_LM: (u16, &[u8]) = (
    0x0042,
    &[
        0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00,
        0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x11, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x11, 0x00, 0x01,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ],
);

const SD_BASE_REC_08_LAYER: (u16, &[u8]) = (
    0x0081,
    &[
        0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x44, 0x00, 0x65, 0x00, 0x66, 0x00,
        0x61, 0x00, 0x75, 0x00, 0x6c, 0x00, 0x74, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ],
);

const SD_BASE_REC_09: (u16, &[u8]) = (
    0x0088,
    &[
        0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
        0x00, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x44, 0x00,
        0x65, 0x00, 0x66, 0x00, 0x61, 0x00, 0x75, 0x00, 0x6c, 0x00, 0x74, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ],
);

const SD_BASE_REC_10: (u16, &[u8]) = (
    0x0037,
    &[
        0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x80, 0x80, 0x80, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xa6,
        0x0a, 0x46, 0x25, 0x75, 0x02, 0x7a, 0x3f, 0x00, 0x01, 0xff, 0xff, 0xff, 0x00, 0x00, 0x04,
        0x00, 0x00, 0x00, 0x01, 0x01,
    ],
);

const SD_BASE_REC_11: (u16, &[u8]) = (
    0x0036,
    &[
        0x0b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00,
    ],
);

const SD_BASE_REC_12: (u16, &[u8]) = (
    0x0079,
    &[
        0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00,
        0x00,
    ],
);

/// `0x0114 JSheet` 尾部固定纸张前缀块（从名称后到纸高 double 之间的 61 字节）。
const SYMBOL_SHEET_PAPER_TAIL: [u8; 61] = [
    0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff,
];

/// `0x0057 ViewFilter` 在 `sheet_oid` 之后的 62 字节固定字段块（激活第 0 层 `Default`，前两位图全开）。
const VIEW_FILTER_FIXED_BODY: [u8; 62] = [
    0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xff, 0x02, 0x00, 0xff, 0xff, 0xff, 0x02, 0x00, 0xff, 0xff, 0xff, 0x02, 0x00, 0xff,
    0xff, 0xff, 0x02, 0x00, 0xff, 0xff, 0xff, 0x01, 0x00, 0xff, 0xff, 0x01, 0x00, 0xff, 0x00, 0x00,
    0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

fn wrap_psm_record(type_code: u16, payload: &[u8]) -> Vec<u8> {
    let mut rec = Vec::with_capacity(6 + payload.len());
    rec.extend_from_slice(&type_code.to_le_bytes());
    rec.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    rec.extend_from_slice(payload);
    rec
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes: [u8; 2] = data.get(at..at + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn push_utf16_byte_len_u32(out: &mut Vec<u8>, text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    out.extend_from_slice(&((units.len() * 2) as u32).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

fn push_utf16_u32(out: &mut Vec<u8>, text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

fn push_utf16_u16(out: &mut Vec<u8>, text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u16).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

/// 编码顶层 `0x004A`（`LdcSite`，对应 `/JSite<server_doc_oid>`）。
pub(super) fn encode_ldc_site_record(oid: u32) -> Vec<u8> {
    let mut payload = [0u8; 12];
    payload[0..4].copy_from_slice(&oid.to_le_bytes());
    wrap_psm_record(TYPE_LDC_SITE, &payload)
}

/// 编码顶层 `0x004F`（`SiteLdcSiteRelation`，绑定文档与 `Server Document` 及其符号数量）。
pub(super) fn encode_site_ldc_relation_record(
    oid: u32,
    server_doc_oid: u32,
    flavor_count: u32,
) -> Vec<u8> {
    let mut payload = [0u8; 22];
    payload[0..4].copy_from_slice(&oid.to_le_bytes());
    payload[12..14].copy_from_slice(&SITE_LDC_KIND_SERVER_DOC.to_le_bytes());
    payload[14..18].copy_from_slice(&server_doc_oid.to_le_bytes());
    payload[18..22].copy_from_slice(&flavor_count.to_le_bytes());
    wrap_psm_record(TYPE_SITE_LDC_RELATION, &payload)
}

/// 编码顶层 `0x00EC`（`JFlavorManager`，其 `oid` 就是 `igSymbol2d.jsite_ref`）。
pub(super) fn encode_flavor_manager_record(
    jsite_ref: u32,
    holder_oid: u32,
    sym_info_oid: u32,
) -> Vec<u8> {
    let mut payload = [0u8; 44];
    payload[0..4].copy_from_slice(&jsite_ref.to_le_bytes());
    payload[14..16].copy_from_slice(&0x0441u16.to_le_bytes());
    payload[36..40].copy_from_slice(&holder_oid.to_le_bytes());
    payload[40..44].copy_from_slice(&sym_info_oid.to_le_bytes());
    wrap_psm_record(TYPE_FLAVOR_MANAGER, &payload)
}

/// 编码原生 `"OLES"` 格式的单符号站点 `JProperties` 流。
pub(super) fn encode_oles_jproperties(sym_rel_path: &str) -> Vec<u8> {
    let rel = sym_rel_path
        .trim()
        .trim_start_matches(['\\', '/'])
        .replace('/', "\\");
    let s2 = format!("\\{rel}");
    let s1 = format!("\\\\LOCAL\\PID\\Ref\\Symbols\\{rel}");
    let s1_units: Vec<u16> = s1.encode_utf16().collect();
    let s2_units: Vec<u16> = s2.encode_utf16().collect();
    let len1_bytes = (s1_units.len() + 1) * 2;
    let f8 = u16::try_from(len1_bytes.saturating_sub(36)).unwrap_or(0);
    let hash = fnv1a_32(rel.as_bytes()).max(1);

    let mut buf = Vec::with_capacity(16 + len1_bytes + 6 + (s2_units.len() + 1) * 2 + 2);
    buf.extend_from_slice(b"OLES");
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0x0401u16.to_le_bytes());
    buf.extend_from_slice(&f8.to_le_bytes());
    buf.extend_from_slice(&35u16.to_le_bytes());
    buf.extend_from_slice(&hash.to_le_bytes());
    for u in s1_units {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&hash.to_le_bytes());
    buf.extend_from_slice(&124u16.to_le_bytes());
    for u in s2_units {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf
}

fn parse_root_entries(data: Option<&[u8]>) -> Vec<(u32, String)> {
    data.and_then(parse_psm_roots)
        .map(|roots| {
            roots
                .entries
                .into_iter()
                .map(|e| (e.id, e.name))
                .collect()
        })
        .unwrap_or_default()
}

fn serialize_root_entries(entries: &[(u32, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&PSM_ROOTS_MAGIC.to_le_bytes());
    for (oid, name) in entries {
        out.extend_from_slice(&oid.to_le_bytes());
        push_utf16_u32(&mut out, name);
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

/// 在 `/PSMroots` 字节流中确保出现指定根入口（按名称去重，保留已有条目的先后顺序）。
pub(super) fn ensure_psm_roots_named(existing: Option<&[u8]>, new_entries: &[(u32, &str)]) -> Vec<u8> {
    let mut entries = parse_root_entries(existing);
    for &(oid, name) in new_entries {
        if !entries.iter().any(|(_, existing_name)| existing_name == name) {
            entries.insert(0, (oid, name.to_string()));
        }
    }
    serialize_root_entries(&entries)
}

/// 从种子中读取 `Server Document` 根入口的站点 OID。
pub(super) fn find_server_document_oid(pkg: &PidPackage) -> Option<u32> {
    if let Some(roots) = pkg.parsed.psm_roots.as_ref() {
        if let Some(entry) = roots
            .entries
            .iter()
            .find(|e| e.name == SERVER_DOCUMENT_ROOT_NAME)
        {
            return Some(entry.id);
        }
    }
    let raw = pkg.get_stream("/PSMroots")?;
    let parsed = parse_psm_roots(&raw.data)?;
    parsed
        .entries
        .into_iter()
        .find(|e| e.name == SERVER_DOCUMENT_ROOT_NAME)
        .map(|e| e.id)
}

struct LiveRecord<'a> {
    body_start: usize,
    type_code: u16,
    payload: &'a [u8],
}

fn live_chain_records(data: &[u8]) -> Vec<LiveRecord<'_>> {
    SheetChain::walk(data)
        .starts
        .into_iter()
        .filter_map(|start| {
            let hdr = parse_live_psm_header(data, start)?;
            let end = hdr.body_start.checked_add(hdr.bytes_to_follow as usize)?;
            let payload = data.get(hdr.body_start..end)?;
            Some(LiveRecord {
                body_start: hdr.body_start,
                type_code: hdr.type_code,
                payload,
            })
        })
        .collect()
}

/// 在已写入的顶层 `PSMcluster0` 中扫描现有 `0x00EC`，返回 `jsite_ref -> (holder_oid, sym_info_oid)`。
pub(super) fn scan_flavor_managers(cluster_bytes: &[u8]) -> BTreeMap<u32, (u32, u32)> {
    let mut out = BTreeMap::new();
    for rec in live_chain_records(cluster_bytes) {
        if rec.type_code != TYPE_FLAVOR_MANAGER || rec.payload.len() < 44 {
            continue;
        }
        let Some(jsite_ref) = u32_at(rec.payload, 0) else {
            continue;
        };
        if let (Some(h), Some(si)) = (u32_at(rec.payload, 36), u32_at(rec.payload, 40)) {
            out.insert(jsite_ref, (h, si));
        }
    }
    out
}

/// 更新 `/PSMcluster0` 中指向 `server_doc_oid` 的 `0x004F` 计数。
pub(super) fn update_site_ldc_relation_count(
    cluster_bytes: &[u8],
    server_doc_oid: u32,
    new_flavor_count: u32,
) -> Option<Vec<u8>> {
    let mut out = cluster_bytes.to_vec();
    let mut found = false;
    for rec in live_chain_records(cluster_bytes) {
        if rec.type_code != TYPE_SITE_LDC_RELATION || rec.payload.len() < 22 {
            continue;
        }
        let kind = u16_at(rec.payload, 12);
        let site = u32_at(rec.payload, 14);
        if kind == Some(SITE_LDC_KIND_SERVER_DOC) && site == Some(server_doc_oid) {
            let off = rec.body_start + 18;
            if off + 4 <= out.len() {
                out[off..off + 4].copy_from_slice(&new_flavor_count.to_le_bytes());
                found = true;
            }
        }
    }
    found.then_some(out)
}

/// 在 `PSMcluster0` 已有记录中查找指向 `server_doc_oid` 的 `0x004F` 记录 OID。
pub(super) fn find_site_ldc_relation_oid(cluster_bytes: &[u8], server_doc_oid: u32) -> Option<u32> {
    for rec in live_chain_records(cluster_bytes) {
        if rec.type_code != TYPE_SITE_LDC_RELATION || rec.payload.len() < 22 {
            continue;
        }
        if u16_at(rec.payload, 12) == Some(SITE_LDC_KIND_SERVER_DOC)
            && u32_at(rec.payload, 14) == Some(server_doc_oid)
        {
            return u32_at(rec.payload, 0);
        }
    }
    None
}

/// 单个符号源文档（`.sym` 文件）中最适合绘制的一页号及其显示的图形记录集合。
pub(super) fn select_symbol_sheet_and_body(sym: &PidPackage) -> Option<(u32, Vec<u8>)> {
    let cluster = &sym.get_stream("/PSMcluster0")?.data;
    let body = pid_parse::symbol_library::symbol_geometry_of_package(sym);
    let shown = body.displayed().ok()?;
    let mut strokes: BTreeMap<u32, usize> = BTreeMap::new();
    for styled in &shown {
        if styled.sheet_ref != 0 {
            *strokes.entry(styled.sheet_ref).or_default() += 1;
        }
    }
    let sheet = strokes
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(sheet, _)| sheet)?;
    let layers: BTreeSet<u32> = shown
        .iter()
        .filter(|styled| styled.sheet_ref == sheet)
        .map(|styled| styled.sheet_layer_ref)
        .collect();
    let mut records = sym
        .get_stream(&format!("/Sheet{sheet}"))
        .map(|stream| extract_symbol_body_records(&stream.data, &layers, None))
        .unwrap_or_default();
    // A symbol may keep some or all of its visible strokes in the root
    // cluster. Only take graphics owned by the selected page. A layer
    // can be shared by an alternate page or by non-drawing records.
    records.extend(extract_symbol_body_records(cluster, &layers, Some(sheet)));
    (!records.is_empty()).then_some((sheet, records))
}

/// 与旧实现兼容的选页合包辅助（保留供符号本体单测校验）。
#[cfg(test)]
pub(super) fn symbol_definition_with_merged_cluster(sym: &PidPackage) -> Option<(u32, Vec<u8>)> {
    let cluster = &sym.get_stream("/PSMcluster0")?.data;
    let (sheet, records) = select_symbol_sheet_and_body(sym)?;
    let walk = SheetChain::walk(cluster);
    if walk.wrong_magic().is_some() || walk.stop.is_some() {
        return Some((sheet, cluster.clone()));
    }
    let mut merged = cluster.clone();
    merged.extend_from_slice(&records);
    let final_walk = SheetChain::walk(&merged);
    if final_walk.stop.is_some() {
        return Some((sheet, cluster.clone()));
    }
    let live = u32::try_from(final_walk.live_records).unwrap_or(u32::MAX);
    merged[4..8].copy_from_slice(&live.to_le_bytes());
    Some((sheet, merged))
}

fn extract_symbol_body_records(
    sheet: &[u8],
    layers: &BTreeSet<u32>,
    required_parent: Option<u32>,
) -> Vec<u8> {
    let mut records = Vec::new();
    for start in SheetChain::walk(sheet).starts {
        let Some(header) = parse_live_psm_header(sheet, start) else {
            continue;
        };
        if !SYMBOL_BODY_TYPES.contains(&header.type_code) {
            continue;
        }
        let Some(end) = header
            .body_start
            .checked_add(header.bytes_to_follow as usize)
        else {
            continue;
        };
        let Some(payload) = sheet.get(header.body_start..end) else {
            continue;
        };
        if required_parent.is_some_and(|parent| u32_at(payload, 4) != Some(parent)) {
            continue;
        }
        if payload.len() >= 18 && u32_at(payload, 8).is_some_and(|layer| layers.contains(&layer)) {
            records.extend_from_slice(&sheet[start..end]);
        }
    }
    records
}

// Both first placement and reuse must compare rectangle edges using
// the target child IDs. Some rectangle records have no reference table.
fn remap_rectangle(raw: &mut [u8], remap: &BTreeMap<u32, u32>) -> bool {
    let Some(count) = u32_at(raw, 58) else {
        return true;
    };
    if raw.len() as u64 != 62 + 4 * u64::from(count) {
        return true;
    }
    for edge in raw[62..].as_chunks_mut::<4>().0 {
        let Some(new) = u32_at(edge, 0).and_then(|id| remap.get(&id)) else {
            return false;
        };
        edge.copy_from_slice(&new.to_le_bytes());
    }
    true
}

fn split_live_records(raw_records: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw_records.len() {
        let Some(hdr) = parse_live_psm_header(raw_records, pos) else {
            break;
        };
        let Some(end) = hdr.body_start.checked_add(hdr.bytes_to_follow as usize) else {
            break;
        };
        let Some(payload) = raw_records.get(hdr.body_start..end) else {
            break;
        };
        out.push((hdr.type_code, payload.to_vec()));
        pos = end;
    }
    out
}

fn line_look_from_style(table: &DocumentStyleTable, style_id: u32) -> Option<LineLook> {
    let resolved = table.resolve_line_style(style_id)?;
    let width_mm = if resolved.symbology.width_m.is_finite() && resolved.symbology.width_m > 0.0 {
        Some(resolved.symbology.width_m * 1000.0)
    } else {
        None
    };
    let dash_mm = resolved
        .dash
        .as_ref()
        .map(|d| d.segments_m().iter().map(|&m| m.abs() * 1000.0).collect())
        .unwrap_or_default();
    Some(LineLook {
        width_mm,
        dash_mm,
        colour: Some(resolved.symbology.rgb()),
    })
}

fn record_extent_and_pen(type_code: u16, rec_bytes: &[u8]) -> (Option<Extent>, u16) {
    match type_code {
        PSM_TYPE_CODE_IGLINE2D => {
            if let Some(ln) = decode_igline_at(rec_bytes, 0) {
                let min_x = ln.start.0.min(ln.end.0);
                let max_x = ln.start.0.max(ln.end.0);
                let min_y = ln.start.1.min(ln.end.1);
                let max_y = ln.start.1.max(ln.end.1);
                (Some((min_x, min_y, max_x, max_y)), 1)
            } else {
                (None, 1)
            }
        }
        PSM_TYPE_CODE_IGLINESTRING2D => {
            if let Some(pl) = decode_iglinestring_at(rec_bytes, 0) {
                let mut ext: Option<Extent> = None;
                for &(x, y) in &pl.vertices {
                    ext = Some(match ext {
                        None => (x, y, x, y),
                        Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
                    });
                }
                (ext, 1)
            } else {
                (None, 1)
            }
        }
        PSM_TYPE_CODE_IGCIRCLE2D => {
            if let Some(c) = decode_igcircle_at(rec_bytes, 0) {
                let ext = (
                    c.center.0 - c.radius,
                    c.center.1 - c.radius,
                    c.center.0 + c.radius,
                    c.center.1 + c.radius,
                );
                (Some(ext), 1)
            } else {
                (None, 1)
            }
        }
        PSM_TYPE_CODE_IGARC2D => {
            if let Some(a) = decode_igarc_at(rec_bytes, 0) {
                let ext = (
                    a.center.0 - a.radius,
                    a.center.1 - a.radius,
                    a.center.0 + a.radius,
                    a.center.1 + a.radius,
                );
                (Some(ext), 1)
            } else {
                (None, 1)
            }
        }
        PSM_TYPE_CODE_IGELLIPTICALARC2D => {
            // A conservative box for the entire rotated ellipse also covers
            // the swept arc, including the bulge outside its two endpoints.
            let extent = decode_igellipticalarc_at(rec_bytes, 0).map(|arc| {
                let (cx, cy) = arc.center;
                let (x, y) = arc.major_axis;
                let dx = x.hypot(y * arc.ratio);
                let dy = y.hypot(x * arc.ratio);
                (cx - dx, cy - dy, cx + dx, cy + dy)
            });
            (extent, 1)
        }
        PSM_TYPE_CODE_IGTEXTBOX => {
            if let Some(tx) = decode_igtextbox_at(rec_bytes, 0) {
                let h = tx.letter_height_m.abs().max(0.002);
                let ext = (
                    tx.trailing_double_1 - h,
                    tx.trailing_double_2 - h,
                    tx.trailing_double_1 + h,
                    tx.trailing_double_2 + h,
                );
                (Some(ext), 0)
            } else {
                (None, 0)
            }
        }
        _ => (None, 1),
    }
}

fn encode_flavor_holder(oid: u32, sym_info_oid: u32, section_oid: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(62);
    p.extend_from_slice(&oid.to_le_bytes()); // +0
    p.extend_from_slice(&0u32.to_le_bytes()); // +4 parent
    p.extend_from_slice(&0u32.to_le_bytes()); // +8 aux
    p.extend_from_slice(&[0u8; 8]); // +12..20
    p.extend_from_slice(&[0x01, 0x01, 0x02, 0x00, 0x00, 0x00]); // +20..26
    push_utf16_byte_len_u32(&mut p, "SI");
    p.extend_from_slice(&sym_info_oid.to_le_bytes());
    push_utf16_byte_len_u32(&mut p, "Sheets");
    p.extend_from_slice(&section_oid.to_le_bytes());
    p.extend_from_slice(&0x40u32.to_le_bytes());
    debug_assert_eq!(p.len(), 62);
    wrap_psm_record(TYPE_FLAVOR_HOLDER, &p)
}

fn encode_symbol_information(oid: u32, holder_oid: u32) -> Vec<u8> {
    let mut p = [0u8; 44];
    p[0..4].copy_from_slice(&oid.to_le_bytes());
    p[4..8].copy_from_slice(&holder_oid.to_le_bytes());
    p[12..16].copy_from_slice(&3u32.to_le_bytes());
    wrap_psm_record(TYPE_SYMBOL_INFORMATION, &p)
}

fn encode_section(oid: u32, holder_oid: u32, sheet_oid: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(99);
    p.extend_from_slice(&oid.to_le_bytes()); // +0
    p.extend_from_slice(&holder_oid.to_le_bytes()); // +4
    p.extend_from_slice(&0u32.to_le_bytes()); // +8
    p.extend_from_slice(&[0x01, 0x00, 0x03, 0x00, 0x00, 0x00, 0x02, 0x00]); // +12..20
    push_utf16_u16(&mut p, "Section1");
    p.extend_from_slice(&[0x02, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00]);
    push_utf16_u16(&mut p, "Graphics");
    p.push(0x01);
    push_utf16_u16(&mut p, "Icon");
    p.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]);
    p.extend_from_slice(&[0u8; 7]);
    p.extend_from_slice(&sheet_oid.to_le_bytes());
    p.extend_from_slice(&[0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00]);
    debug_assert_eq!(p.len(), 99);
    wrap_psm_record(TYPE_SECTION, &p)
}

fn encode_symbol_jsheet(
    sheet_oid: u32,
    section_oid: u32,
    vf_oid: u32,
    children: &[(u32, Option<Extent>, u16)],
) -> Vec<u8> {
    let farthest = children
        .iter()
        .filter_map(|(_, ext, _)| *ext)
        .map(|e| e.0.abs().max(e.2.abs()).hypot(e.1.abs().max(e.3.abs())))
        .fold(0.0, f64::max);
    let scale = if farthest < 1.0 { 1.0 } else { 2.0 };
    let unit = scale / 32768.0;
    let cell = |metres: f64, up: bool| -> i16 {
        let units = metres / unit;
        let adjusted = if up {
            (units - 1e-6).ceil()
        } else {
            (units + 1e-6).floor()
        };
        adjusted.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
    };

    let mut p = Vec::with_capacity(28 + children.len() * 14 + 204);
    p.extend_from_slice(&sheet_oid.to_le_bytes()); // +0
    p.extend_from_slice(&section_oid.to_le_bytes()); // +4
    p.extend_from_slice(&0u32.to_le_bytes()); // +8
    p.extend_from_slice(&scale.to_le_bytes()); // +12..20
    let cnt = children.len() as u32;
    p.extend_from_slice(&0u32.to_le_bytes()); // +20..24
    p.extend_from_slice(&cnt.to_le_bytes()); // +24..28

    for &(child_oid, ext, pen_word) in children {
        p.extend_from_slice(&child_oid.to_le_bytes());
        let range = match ext {
            Some(e) => [
                cell(e.0, false),
                cell(e.1, false),
                cell(e.2, true),
                cell(e.3, true),
            ],
            None => [i16::MAX, i16::MAX, i16::MIN, i16::MIN],
        };
        for w in range {
            p.extend_from_slice(&w.to_le_bytes());
        }
        p.extend_from_slice(&pen_word.to_le_bytes());
    }

    // 尾部名称与纸张块（与基准 JSHEET 及 sheet_table.rs TAIL_NAMES_AT = 9 一致）
    p.extend_from_slice(&[0x00, 0x01, 0x02, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]);
    push_utf16_u16(&mut p, "Graphics");
    push_utf16_u16(&mut p, "Section1");
    p.extend_from_slice(&SYMBOL_SHEET_PAPER_TAIL);
    p.extend_from_slice(&[0x52, 0x27, 0xa0, 0x89, 0xb0, 0xe1, 0xd1, 0x3f]);
    p.extend_from_slice(&12u32.to_le_bytes());
    p.extend_from_slice(&[0x50, 0x6b, 0x9a, 0x77, 0x9c, 0xa2, 0xcb, 0x3f]);
    p.extend_from_slice(&0.0f64.to_le_bytes());
    p.extend_from_slice(&1.0f64.to_le_bytes());
    p.extend_from_slice(&1.0f64.to_le_bytes());
    p.extend_from_slice(&[0x02, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]);
    p.extend_from_slice(&sheet_oid.to_le_bytes());
    p.extend_from_slice(&vf_oid.to_le_bytes());

    wrap_psm_record(PSM_TYPE_CODE_JSHEET, &p)
}

fn encode_layer_manager(oid: u32, sheet_oid: u32, default_layer_oid: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(55);
    p.extend_from_slice(&oid.to_le_bytes()); // +0
    p.extend_from_slice(&0u32.to_le_bytes()); // +4
    p.extend_from_slice(&0u32.to_le_bytes()); // +8
    p.extend_from_slice(&sheet_oid.to_le_bytes()); // +12
    p.extend_from_slice(&default_layer_oid.to_le_bytes()); // +16 active_layer
    p.extend_from_slice(&1u32.to_le_bytes()); // +20 layer_count = 1
    p.extend_from_slice(&default_layer_oid.to_le_bytes()); // +24..28 layers[0]
    p.extend_from_slice(&0u32.to_le_bytes()); // +28..32 extra_count = 0
    p.extend_from_slice(&[0x00, 0x11, 0x00, 0x01]); // +32..36 display mask (layer 0 visible)
    p.extend_from_slice(&[0u8; 19]); // +36..55
    wrap_psm_record(TYPE_JSHEET_LAYER_MANAGER, &p)
}

fn encode_default_layer(oid: u32, object_count: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(46);
    p.extend_from_slice(&oid.to_le_bytes()); // +0
    p.extend_from_slice(&0u32.to_le_bytes()); // +4
    p.extend_from_slice(&0u32.to_le_bytes()); // +8
    p.extend_from_slice(&object_count.to_le_bytes()); // +12
    p.extend_from_slice(&0u32.to_le_bytes()); // +16 layer_number = 0
    push_utf16_u32(&mut p, "Default");
    p.extend_from_slice(&0u32.to_le_bytes()); // empty secondary name
    p.extend_from_slice(&0u32.to_le_bytes()); // trailing flags
    wrap_psm_record(TYPE_JSHEET_LAYER, &p)
}

fn encode_view_filter(oid: u32, sheet_oid: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(106);
    p.extend_from_slice(&oid.to_le_bytes());
    p.extend_from_slice(&0u32.to_le_bytes());
    p.extend_from_slice(&0u32.to_le_bytes());
    p.extend_from_slice(&2u32.to_le_bytes());
    p.extend_from_slice(&sheet_oid.to_le_bytes());
    p.extend_from_slice(&VIEW_FILTER_FIXED_BODY);
    p.extend_from_slice(&1u32.to_le_bytes()); // layer_count = 1
    push_utf16_u32(&mut p, "Default");
    p.extend_from_slice(&0u16.to_le_bytes()); // layer_number = 0
    wrap_psm_record(TYPE_VIEW_FILTER, &p)
}

fn encode_top_vf_set(oid: u32, flavor_count: u32) -> Vec<u8> {
    let mut p = [0u8; 28];
    p[0..4].copy_from_slice(&oid.to_le_bytes());
    p[12..16].copy_from_slice(&flavor_count.to_le_bytes());
    p[16..20].copy_from_slice(&1u32.to_le_bytes());
    p[20..24].copy_from_slice(&1u32.to_le_bytes());
    wrap_psm_record(TYPE_TOP_VF_SET, &p)
}

/// 在 `Server Document` 中新增一个符号定义后的返回值。
#[derive(Debug, Clone)]
pub(super) struct AddedServerSymbol {
    pub holder_oid: u32,
    pub sym_info_oid: u32,
    pub sheet_oid: u32,
    pub body_extent: Option<Extent>,
}

/// 已校验的本体和样式。先读取所有新引用，再更改种子图纸的身份和站点。
pub(super) struct SymbolSource {
    records: Vec<u8>,
    styles: Option<DocumentStyleTable>,
}

impl SymbolSource {
    pub(super) fn read(pkg: &PidPackage) -> Result<Self, String> {
        let (sheet, records) = select_symbol_sheet_and_body(pkg)
            .ok_or_else(|| "项目符号没有可写出的可见图形。".to_string())?;
        for name in ["/PSMcluster0".to_owned(), format!("/Sheet{sheet}")] {
            if let Some(stream) = pkg.get_stream(&name).filter(|s| !s.data.is_empty()) {
                let walk = SheetChain::walk(&stream.data);
                if walk.wrong_magic().is_some()
                    || walk.stop.is_some()
                    || walk.stated_records != Some(walk.live_records as u32)
                {
                    return Err("项目符号的记录链不完整。".into());
                }
            }
        }
        let parts = split_live_records(&records);
        let mut ids = BTreeSet::new();
        for (kind, part) in &parts {
            let id = u32_at(part, 0).unwrap_or(0);
            if id == 0 || !ids.insert(id) || u32_at(part, 4) != Some(sheet) {
                return Err("项目符号子图元编号或所属图页不符。".into());
            }
            if *kind == PSM_TYPE_CODE_IGLINE2D
                && (part.len() != 50
                    || part[18..]
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .any(|b| !f64::from_le_bytes(*b).is_finite()))
            {
                return Err("项目符号直线无效。".into());
            }
        }
        for (kind, raw) in &parts {
            if *kind == PSM_TYPE_CODE_IGRECTANGLE2D {
                let remap = ids.iter().map(|id| (*id, *id)).collect();
                if !remap_rectangle(&mut raw.clone(), &remap) {
                    return Err("项目符号矩形引用了定义外的边。".into());
                }
            }
        }
        if parts.is_empty()
            || parts.iter().all(|(kind, part)| {
                *kind == PSM_TYPE_CODE_IGLINE2D
                    && (part.len() != 50 || part[18..34] == part[34..50])
            })
        {
            return Err("符号没有有效图形。".into());
        }
        if parts.len() == 2 {
            let mut diagonals = [false; 2];
            for (kind, part) in &parts {
                if *kind != PSM_TYPE_CODE_IGLINE2D || part.len() != 50 {
                    continue;
                }
                let value = |at: usize| f64::from_le_bytes(part[at..at + 8].try_into().unwrap());
                let (x, y) = (value(18), value(26));
                if x.abs() == 0.002 && y.abs() == 0.002 && value(34) == -x && value(42) == -y {
                    diagonals[usize::from(x == y)] = true;
                }
            }
            if diagonals == [true, true] {
                return Err("符号仅含旧版交叉占位。".into());
            }
        }
        let styles = pkg
            .get_stream("/StyleCluster")
            .map(|sc| DocumentStyleTable::from_stylecluster_bytes(&sc.data));
        Ok(Self { records, styles })
    }
}

/// 维护全局 `/JSite<server_doc_oid>`（`Server Document`）的增量修改状态。
pub(super) struct ServerDocumentState {
    pub server_doc_oid: u32,
    pub rel_0x4f_oid: u32,
    pub is_new: bool,
    pub top_vf_set_oid: u32,
    pub flavor_count: u32,
    next_oid: u32,
    used_oids: BTreeSet<u32>,
    cluster_bytes: Vec<u8>,
    roots_entries: Vec<(u32, String)>,
    sm0_entries: BTreeMap<u16, (u16, Vec<(u32, u16)>)>,
    sm0_free_list: Vec<u16>,
    sm0_simple_cap: u16,
    style_cluster: Vec<u8>,
    style_sm: Vec<u8>,
    text_styles: Option<TextStyles>,
    next_style_oid: u32,
    style_segment: u32,
    doc_version3: Vec<u8>,
}

impl ServerDocumentState {
    /// 打开种子中已有的 `Server Document`，若不存在则在种子中新建一个。
    pub(super) fn open_or_create(
        seed: &PidPackage,
        pool: &mut SeedOidPool,
    ) -> Result<Self, String> {
        let doc_version3 = seed
            .get_stream("/DocVersion3")
            .map(|s| s.data.clone())
            .unwrap_or_else(|| SD_DEFAULT_DOC_VERSION3.to_vec());

        if let Some(sd_oid) = find_server_document_oid(seed) {
            let prefix = format!("/JSite{sd_oid}");
            if let Some(cluster_stream) = seed.get_stream(&format!("{prefix}/PSMcluster0")) {
                let cluster_bytes = cluster_stream.data.clone();
                let mut used_oids = BTreeSet::new();
                let mut max_oid = 13u32;
                let mut top_vf_set_oid = None;
                let mut flavor_count = 0u32;

                for rec in live_chain_records(&cluster_bytes) {
                    if let Some(oid) = u32_at(rec.payload, 0) {
                        if oid > 0 {
                            used_oids.insert(oid);
                            max_oid = max_oid.max(oid);
                        }
                        if rec.type_code == TYPE_TOP_VF_SET && rec.payload.len() >= 16 {
                            top_vf_set_oid = Some(oid);
                            flavor_count = u32_at(rec.payload, 12).unwrap_or(0);
                        }
                    }
                }

                let mut sm0_entries: BTreeMap<u16, (u16, Vec<(u32, u16)>)> = BTreeMap::new();
                let mut sm0_free_list = Vec::new();
                let mut sm0_simple_cap = 161u16;
                if let Some(sm_raw) = seed.get_stream(&format!("{prefix}/PSMspacemap/0x00000000")) {
                    if let Some(sm) = parse_psm_space_map(&sm_raw.data) {
                        sm0_simple_cap = sm.simple_slot_capacity.max(4);
                        sm0_free_list = sm.free_list;
                        max_oid = max_oid.max(u32::from(sm.next_free_index.saturating_sub(1)));
                        for e in sm.entries {
                            let edges = e
                                .members
                                .into_iter()
                                .take(usize::from(e.live_member_count))
                                .filter(|m| m.value != 0 && m.tag != 0)
                                .map(|m| (m.value, m.tag))
                                .collect();
                            sm0_entries.insert(e.index, (e.form, edges));
                        }
                    }
                }

                let rel_0x4f_oid = seed
                    .get_stream("/PSMcluster0")
                    .and_then(|c| find_site_ldc_relation_oid(&c.data, sd_oid))
                    .map(Ok)
                    .unwrap_or_else(|| pool.alloc_oid(None))?;

                let style_cluster = seed
                    .get_stream(&format!("{prefix}/StyleCluster"))
                    .map(|s| s.data.clone())
                    .unwrap_or_else(|| seed.get_stream("/StyleCluster").map_or_else(empty_chain, |s| s.data.clone()));
                let style_sm = seed
                    .get_stream(&format!("{prefix}/PSMspacemap/0x00002000"))
                    .map(|s| s.data.clone())
                    .unwrap_or_else(|| SD_MIN_STYLE_SPACEMAP.to_vec());
                let (text_styles, style_segment, next_style_oid) =
                    init_style_state(&style_cluster, &style_sm);

                let roots_entries =
                    parse_root_entries(seed.get_stream(&format!("{prefix}/PSMroots")).map(|s| s.data.as_slice()));

                return Ok(Self {
                    server_doc_oid: sd_oid,
                    rel_0x4f_oid,
                    is_new: false,
                    top_vf_set_oid: top_vf_set_oid.unwrap_or(13),
                    flavor_count,
                    next_oid: max_oid + 1,
                    used_oids,
                    cluster_bytes,
                    roots_entries,
                    sm0_entries,
                    sm0_free_list,
                    sm0_simple_cap,
                    style_cluster,
                    style_sm,
                    text_styles,
                    next_style_oid,
                    style_segment,
                    doc_version3,
                });
            }
        }

        // 新建 `Server Document`
        let server_doc_oid = pool.alloc_oid(None)?;
        let rel_0x4f_oid = pool.alloc_oid(None)?;
        let top_vf_set_oid = 13u32;

        let mut cluster_bytes = empty_chain();
        for (tc, body) in [
            SD_BASE_REC_01_DOCSTORE,
            SD_BASE_REC_02,
            SD_BASE_REC_03,
            SD_BASE_REC_04_SECTION,
            SD_BASE_REC_05_VIEW,
            SD_BASE_REC_06_SHEET1,
            SD_BASE_REC_07_LM,
            SD_BASE_REC_08_LAYER,
            SD_BASE_REC_09,
            SD_BASE_REC_10,
            SD_BASE_REC_11,
            SD_BASE_REC_12,
        ] {
            cluster_bytes.extend_from_slice(&wrap_psm_record(tc, body));
        }
        cluster_bytes.extend_from_slice(&encode_top_vf_set(top_vf_set_oid, 0));
        update_chain_count(&mut cluster_bytes);

        let mut used_oids = BTreeSet::new();
        for oid in 1..=13 {
            used_oids.insert(oid);
        }

        let mut sm0_entries = BTreeMap::new();
        sm0_entries.insert(4, (3, vec![(12, 205)]));
        sm0_entries.insert(5, (2, vec![(5, 182), (11, 182), (top_vf_set_oid, 184)]));
        sm0_entries.insert(6, (3, vec![(7, 183), (11, 182), (5, 182)]));
        sm0_entries.insert(8, (2, vec![(7, 183), (9, 182)]));
        sm0_entries.insert(9, (2, vec![(7, 183)]));
        sm0_entries.insert(10, (2, vec![(5, 182)]));

        let roots_entries = vec![
            (0x4000, "Dynamic Attributes Set Table".to_string()),
            (top_vf_set_oid, "TopVFSet".to_string()),
            (0x2000, "StyleLibrarian".to_string()),
            (1, "DocStore".to_string()),
        ];

        let style_cluster = seed
            .get_stream("/StyleCluster")
            .map_or_else(empty_chain, |s| s.data.clone());
        let style_sm = seed
            .get_stream("/PSMspacemap/0x00002000")
            .map_or_else(|| SD_MIN_STYLE_SPACEMAP.to_vec(), |s| s.data.clone());
        let (text_styles, style_segment, next_style_oid) =
            init_style_state(&style_cluster, &style_sm);

        Ok(Self {
            server_doc_oid,
            rel_0x4f_oid,
            is_new: true,
            top_vf_set_oid,
            flavor_count: 0,
            next_oid: 14,
            used_oids,
            cluster_bytes,
            roots_entries,
            sm0_entries,
            sm0_free_list: Vec::new(),
            sm0_simple_cap: 161,
            style_cluster,
            style_sm,
            text_styles,
            next_style_oid,
            style_segment,
            doc_version3,
        })
    }

    /// 从 `0x00ED` (`holder_oid`) 解析出对应的符号 `0x0114 JSheet` OID。
    pub(super) fn find_def_sheet_by_holder(&self, holder_oid: u32) -> Option<u32> {
        let mut section_oid = None;
        for rec in live_chain_records(&self.cluster_bytes) {
            if rec.type_code == TYPE_FLAVOR_HOLDER
                && u32_at(rec.payload, 0) == Some(holder_oid)
                && rec.payload.len() >= 58
            {
                // 扫描 `"Sheets"`（UTF-16LE，12 字节）后紧邻的 u32
                let sheets_utf16 = [
                    0x53u8, 0x00, 0x68, 0x00, 0x65, 0x00, 0x65, 0x00, 0x74, 0x00, 0x73, 0x00,
                ];
                if let Some(pos) = rec
                    .payload
                    .windows(sheets_utf16.len())
                    .position(|w| w == sheets_utf16)
                {
                    section_oid = u32_at(rec.payload, pos + sheets_utf16.len());
                    break;
                }
            }
        }
        let sec = section_oid?;
        for rec in live_chain_records(&self.cluster_bytes) {
            if rec.type_code == PSM_TYPE_CODE_JSHEET
                && rec.payload.len() >= 8
                && u32_at(rec.payload, 4) == Some(sec)
            {
                return u32_at(rec.payload, 0);
            }
        }
        None
    }

    /// 查找 `Server Document` 内部某个符号 `JSheet` 的当前几何范围（供 `SheetTable` 使用）。
    pub(super) fn symbol_extent_by_sheet(&self, def_sheet_oid: u32) -> Option<Extent> {
        let mut pts = Vec::new();
        for at in SheetChain::walk(&self.cluster_bytes).starts {
            let Some(hdr) = parse_live_psm_header(&self.cluster_bytes, at) else {
                continue;
            };
            let Some(end) = hdr.body_start.checked_add(hdr.bytes_to_follow as usize) else {
                continue;
            };
            let Some(payload) = self.cluster_bytes.get(hdr.body_start..end) else {
                continue;
            };
            if u32_at(payload, 4) != Some(def_sheet_oid) {
                continue;
            }
            if let (Some(ext), _) = record_extent_and_pen(hdr.type_code, &self.cluster_bytes[at..end])
            {
                pts.push(ext);
            }
        }
        combine_extents(&pts)
    }

    fn alloc_oid(&mut self) -> u32 {
        while self.used_oids.contains(&self.next_oid) || (self.next_oid & 0x1FFF) == 0 {
            self.next_oid += 1;
        }
        let oid = self.next_oid;
        self.used_oids.insert(oid);
        self.sm0_free_list.retain(|&idx| u32::from(idx) != oid);
        self.next_oid += 1;
        oid
    }

    fn add_sm0_edge(&mut self, target_oid: u32, form: u16, member_oid: u32, tag: u16) {
        let Ok(idx) = u16::try_from(target_oid) else {
            return;
        };
        let slot = self.sm0_entries.entry(idx).or_insert((form, Vec::new()));
        if slot.0 < form {
            slot.0 = form;
        }
        if !slot.1.contains(&(member_oid, tag)) {
            slot.1.push((member_oid, tag));
        }
    }

    fn map_style_for_record(
        &mut self,
        type_code: u16,
        src_style_id: u32,
        src_styles: Option<&DocumentStyleTable>,
    ) -> u32 {
        if type_code == PSM_TYPE_CODE_IGBOUNDARY2D {
            return 3;
        }
        if type_code == PSM_TYPE_CODE_IGDIMENSION {
            return 6;
        }
        if type_code == PSM_TYPE_CODE_IGTEXTBOX {
            let mut target = 5u32;
            if let (Some(src), Some(ts)) = (src_styles, self.text_styles.as_mut()) {
                if let Some(eff) = src.resolve_text_height(src_style_id) {
                    let look = eff.font_name.as_ref().map(|font| TextLook {
                        font: font.clone(),
                        height_mm: eff.height_mm().clamp(0.5, 20.0),
                        width_permille: eff.width_permille.unwrap_or(0),
                    });
                    let anchor = match eff.alignment {
                        Some(pid_parse::style_link::TextAlignment::Center) => {
                            super::records::TextAnchor::Centre
                        }
                        Some(pid_parse::style_link::TextAlignment::Right) => {
                            super::records::TextAnchor::Right
                        }
                        _ => super::records::TextAnchor::Left,
                    };
                    let next_ref = &mut self.next_style_oid;
                    let seg = self.style_segment;
                    if let Some(id) = ts.paragraph_for(look.as_ref(), anchor, &mut || {
                        let idx = *next_ref;
                        (idx < 0x2000).then(|| {
                            *next_ref += 1;
                            (seg << 13) | idx
                        })
                    }) {
                        target = id;
                    }
                }
            }
            return target;
        }

        let mut target = 1u32;
        if let (Some(src), Some(ts)) = (src_styles, self.text_styles.as_mut()) {
            if let Some(look) = line_look_from_style(src, src_style_id) {
                let next_ref = &mut self.next_style_oid;
                let seg = self.style_segment;
                if let Some(id) = ts.line_for(&look, &mut || {
                    let idx = *next_ref;
                    (idx < 0x2000).then(|| {
                        *next_ref += 1;
                        (seg << 13) | idx
                    })
                }) {
                    target = id;
                }
            }
        }
        target
    }

    /// Match the declared children in drawing order. The writer remaps local
    /// identities and styles, so those fields cannot identify source geometry.
    pub(super) fn matches_source(&self, sheet: u32, source: &SymbolSource) -> bool {
        let records = live_chain_records(&self.cluster_bytes);
        let mut by_id = BTreeMap::new();
        for rec in &records {
            let Some(id) = u32_at(rec.payload, 0) else {
                return false;
            };
            if by_id.insert(id, rec).is_some() {
                return false;
            }
        }
        let Some(page) = by_id.get(&sheet) else {
            return false;
        };
        let expected = split_live_records(&source.records);
        if page.type_code != PSM_TYPE_CODE_JSHEET
            || u32_at(page.payload, 24) != Some(expected.len() as u32)
        {
            return false;
        }
        let mut ids = BTreeSet::new();
        let mut remap = BTreeMap::new();
        for (i, (_, raw)) in expected.iter().enumerate() {
            let Some(id) = u32_at(page.payload, 28 + i * 14) else {
                return false;
            };
            if !ids.insert(id) {
                return false;
            }
            remap.insert(u32_at(raw, 0).unwrap_or(0), id);
        }
        for (kind, mut raw) in expected {
            let Some(child) = remap
                .get(&u32_at(&raw, 0).unwrap_or(0))
                .and_then(|id| by_id.get(id))
            else {
                return false;
            };
            if kind == PSM_TYPE_CODE_IGRECTANGLE2D && !remap_rectangle(&mut raw, &remap) {
                return false;
            }
            if child.type_code != kind
                || u32_at(child.payload, 4) != Some(sheet)
                || child.payload.get(12..14) != raw.get(12..14)
                || child.payload.get(18..) != raw.get(18..)
            {
                return false;
            }
        }
        true
    }

    /// The caller must supply a checked native body, including for incremental writes.
    pub(super) fn add_symbol_definition(
        &mut self,
        source: SymbolSource,
    ) -> Result<AddedServerSymbol, String> {
        let (raw_body, src_style_table) = (source.records, source.styles);
        let holder_oid = self.alloc_oid();
        let sym_info_oid = self.alloc_oid();
        let section_oid = self.alloc_oid();
        let sheet_oid = self.alloc_oid();
        let layer_mgr_oid = self.alloc_oid();
        let default_layer_oid = self.alloc_oid();
        let vf_oid = self.alloc_oid();
        let attr_icon_oid = self.alloc_oid();
        let attr_sym_oid = self.alloc_oid();

        let source_records = split_live_records(&raw_body);
        let mut oid_remap: BTreeMap<u32, u32> = BTreeMap::new();
        let mut prepared = Vec::with_capacity(source_records.len());
        for (tc, payload) in source_records {
            let old_oid = u32_at(&payload, 0).unwrap_or(0);
            let new_oid = self.alloc_oid();
            if old_oid > 0 {
                oid_remap.insert(old_oid, new_oid);
            }
            prepared.push((tc, new_oid, payload));
        }

        let mut sheet_children = Vec::with_capacity(prepared.len());
        let mut child_extents = Vec::new();
        let mut rewritten_graphics = Vec::new();

        for (tc, new_oid, mut payload) in prepared {
            if payload.len() >= 18 {
                payload[0..4].copy_from_slice(&new_oid.to_le_bytes());
                payload[4..8].copy_from_slice(&sheet_oid.to_le_bytes());
                payload[8..12].copy_from_slice(&default_layer_oid.to_le_bytes());
                let src_style = u32_at(&payload, 14).unwrap_or(1);
                let dst_style = self.map_style_for_record(tc, src_style, src_style_table.as_ref());
                payload[14..18].copy_from_slice(&dst_style.to_le_bytes());
            }
            if tc == PSM_TYPE_CODE_IGRECTANGLE2D && !remap_rectangle(&mut payload, &oid_remap) {
                return Err("项目符号矩形引用了定义外的边。".into());
            }

            let wrapped = wrap_psm_record(tc, &payload);
            let (ext, pen_word) = record_extent_and_pen(tc, &wrapped);
            if let Some(e) = ext {
                child_extents.push(e);
            }
            sheet_children.push((new_oid, ext, pen_word));
            rewritten_graphics.extend_from_slice(&wrapped);
        }

        let graphic_cnt = sheet_children.len() as u32;
        let attr_icon = encode_freeform_attr_row_record(attr_icon_oid, sym_info_oid, "SymbolIcon", &[])?;
        let attr_sym = encode_freeform_attr_row_record(
            attr_sym_oid,
            section_oid,
            "P&ID Symbol",
            &[("Version", "05.00")],
        )?;

        self.cluster_bytes
            .extend_from_slice(&encode_flavor_holder(holder_oid, sym_info_oid, section_oid));
        self.cluster_bytes
            .extend_from_slice(&encode_symbol_information(sym_info_oid, holder_oid));
        self.cluster_bytes
            .extend_from_slice(&encode_section(section_oid, holder_oid, sheet_oid));
        self.cluster_bytes.extend_from_slice(&encode_symbol_jsheet(
            sheet_oid,
            section_oid,
            vf_oid,
            &sheet_children,
        ));
        self.cluster_bytes.extend_from_slice(&encode_layer_manager(
            layer_mgr_oid,
            sheet_oid,
            default_layer_oid,
        ));
        self.cluster_bytes
            .extend_from_slice(&encode_default_layer(default_layer_oid, graphic_cnt));
        self.cluster_bytes
            .extend_from_slice(&encode_view_filter(vf_oid, sheet_oid));
        self.cluster_bytes.extend_from_slice(&attr_icon);
        self.cluster_bytes.extend_from_slice(&attr_sym);
        self.cluster_bytes.extend_from_slice(&rewritten_graphics);

        // 内部入边登记
        self.add_sm0_edge(section_oid, 3, attr_sym_oid, 190);
        self.add_sm0_edge(sym_info_oid, 3, attr_icon_oid, 190);
        self.add_sm0_edge(sheet_oid, 3, layer_mgr_oid, 183);
        self.add_sm0_edge(sheet_oid, 3, vf_oid, 184);
        self.add_sm0_edge(layer_mgr_oid, 2, vf_oid, 184);
        self.add_sm0_edge(vf_oid, 2, self.top_vf_set_oid, 184);
        self.add_sm0_edge(default_layer_oid, 2, layer_mgr_oid, 183);

        self.roots_entries
            .insert(0, (sym_info_oid, "SymbolInformation".to_string()));
        self.flavor_count += 1;

        Ok(AddedServerSymbol {
            holder_oid,
            sym_info_oid,
            sheet_oid,
            body_extent: combine_extents(&child_extents),
        })
    }

    /// 把 `Server Document` 全部 14 个子流与 storage CLSID 写入目标包。
    pub(super) fn write_into(mut self, pkg: &mut PidPackage) -> Result<(), String> {
        // 1. 更新内部 `0x0060 TopVFSet` 的 `+12..16 flavor_count` 与链头总记录数
        for at in SheetChain::walk(&self.cluster_bytes).starts {
            if let Some(hdr) = parse_live_psm_header(&self.cluster_bytes, at) {
                if hdr.type_code == TYPE_TOP_VF_SET
                    && hdr.bytes_to_follow >= 16
                    && u32_at(&self.cluster_bytes, hdr.body_start) == Some(self.top_vf_set_oid)
                {
                    let off = hdr.body_start + 12;
                    self.cluster_bytes[off..off + 4]
                        .copy_from_slice(&self.flavor_count.to_le_bytes());
                }
            }
        }
        update_chain_count(&mut self.cluster_bytes);

        // 2. 若新增过样式，写回内部 `StyleCluster` 与 `PSMspacemap/0x00002000`
        if let Some(ts) = self.text_styles.take() {
            let added = u16::try_from(ts.added()).unwrap_or(u16::MAX);
            if let Some(new_sc) = ts.write()? {
                self.style_cluster = new_sc;
                if let Some(mut sm) = parse_psm_space_map(&self.style_sm) {
                    let nf = u16::try_from(self.next_style_oid).unwrap_or(sm.next_free_index);
                    let cap = sm.simple_slot_capacity.saturating_add(added);
                    let next_free = sm.next_free_index.max(nf);
                    self.style_sm = serialize_tseg(
                        &[],
                        cap,
                        next_free,
                        &sm.entries
                            .drain(..)
                            .map(|e| {
                                let members: Vec<(u32, u16)> = e
                                    .members
                                    .into_iter()
                                    .take(usize::from(e.live_member_count))
                                    .filter(|m| m.value != 0 && m.tag != 0)
                                    .map(|m| (m.value, m.tag))
                                    .collect();
                                (e.index, (e.form, members))
                            })
                            .collect(),
                    )?;
                }
            }
        }

        // 3. 序列化内部 `PSMspacemap/0x00000000`
        let next_free_0 = u16::try_from(self.next_oid)
            .map_err(|_| format!("Server Document OID overflow: {}", self.next_oid))?;
        let sm0_bytes = serialize_tseg(
            &self.sm0_free_list,
            self.sm0_simple_cap,
            next_free_0,
            &self.sm0_entries,
        )?;

        let prefix = format!("/JSite{}", self.server_doc_oid);
        pkg.replace_stream(format!("{prefix}/AppObject"), SD_APP_OBJECT.to_vec());
        pkg.replace_stream(format!("{prefix}/DocVersion2"), SD_DOC_VERSION2.to_vec());
        pkg.replace_stream(format!("{prefix}/DocVersion3"), self.doc_version3);
        pkg.replace_stream(
            format!("{prefix}/Dynamic Attributes Metadata"),
            SD_DYNAMIC_ATTR_META.to_vec(),
        );
        pkg.replace_stream(format!("{prefix}/JProperties"), SD_JPROPERTIES.to_vec());
        pkg.replace_stream(format!("{prefix}/JSitesList"), SD_JSITES_LIST.to_vec());
        pkg.replace_stream(format!("{prefix}/PSMcluster0"), self.cluster_bytes);
        pkg.replace_stream(format!("{prefix}/PSMclustertable"), SD_CLUSTER_TABLE.to_vec());
        pkg.replace_stream(
            format!("{prefix}/PSMroots"),
            serialize_root_entries(&self.roots_entries),
        );
        pkg.replace_stream(format!("{prefix}/PSMsegmenttable"), SD_SEGMENT_TABLE.to_vec());
        pkg.replace_stream(format!("{prefix}/PSMspacemap/0x00000000"), sm0_bytes);
        pkg.replace_stream(format!("{prefix}/PSMspacemap/0x00002000"), self.style_sm);
        pkg.replace_stream(
            format!("{prefix}/PSMspacemap/0x00004000"),
            SD_SPACEMAP_4000.to_vec(),
        );
        pkg.replace_stream(format!("{prefix}/StyleCluster"), self.style_cluster);

        pkg.storage_clsids.insert(prefix, SERVER_DOCUMENT_CLSID);
        Ok(())
    }
}

fn empty_chain() -> Vec<u8> {
    let mut out = CHAIN_MAGIC.to_le_bytes().to_vec();
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

fn update_chain_count(chain: &mut Vec<u8>) {
    let live = u32::try_from(SheetChain::walk(chain).live_records).unwrap_or(u32::MAX);
    if chain.len() >= 8 {
        chain[4..8].copy_from_slice(&live.to_le_bytes());
    }
}

fn combine_extents(extents: &[Extent]) -> Option<Extent> {
    let first = extents.first()?;
    let mut acc = *first;
    for e in extents {
        acc = (
            acc.0.min(e.0),
            acc.1.min(e.1),
            acc.2.max(e.2),
            acc.3.max(e.3),
        );
    }
    Some(acc)
}

fn init_style_state(style_cluster: &[u8], style_sm: &[u8]) -> (Option<TextStyles>, u32, u32) {
    let text_styles = TextStyles::read(style_cluster);
    let style_segment = text_styles.as_ref().map(TextStyles::segment).unwrap_or(1);
    let max_idx_in_cluster =
        pid_parse::parsers::cluster_header::resync_cluster_body_records(style_cluster)
            .into_iter()
            .filter_map(|r| u32_at(&r.raw_payload, 0))
            .filter(|oid| (*oid >> 13) == style_segment)
            .map(|oid| oid & 0x1FFF)
            .max()
            .unwrap_or(0);
    let max_idx_in_sm = parse_psm_space_map(style_sm)
        .map(|sm| u32::from(sm.next_free_index.saturating_sub(1)))
        .unwrap_or(0);
    let next_style_oid = max_idx_in_cluster.max(max_idx_in_sm) + 1;
    (text_styles, style_segment, next_style_oid.max(1))
}

fn serialize_tseg(
    free_list: &[u16],
    simple_cap: u16,
    next_free: u16,
    entries: &BTreeMap<u16, (u16, Vec<(u32, u16)>)>,
) -> Result<Vec<u8>, String> {
    let entry_count =
        u16::try_from(entries.len()).map_err(|_| "PSMspacemap entry count overflow".to_string())?;
    let free_len =
        u16::try_from(free_list.len()).map_err(|_| "PSMspacemap free_list overflow".to_string())?;

    let mut out = Vec::new();
    out.extend_from_slice(&SPACE_MAP_MAGIC.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&simple_cap.to_le_bytes());
    out.extend_from_slice(&next_free.to_le_bytes());
    out.extend_from_slice(&free_len.to_le_bytes());
    for &f in free_list {
        out.extend_from_slice(&f.to_le_bytes());
    }
    for (&idx, (form, members)) in entries {
        let form_bits = u32::from(*form) | (SPACE_MAP_ENTRY_LIVE >> 16);
        let head = (form_bits << 16) | u32::from(idx);
        let live_cnt = u16::try_from(members.len())
            .map_err(|_| "PSMspacemap member count overflow".to_string())?;
        let cap = live_cnt.max(2);
        out.extend_from_slice(&head.to_le_bytes());
        out.extend_from_slice(&live_cnt.to_le_bytes());
        out.extend_from_slice(&cap.to_le_bytes());
        for &(val, tag) in members {
            out.extend_from_slice(&val.to_le_bytes());
            out.extend_from_slice(&tag.to_le_bytes());
        }
        for _ in members.len()..usize::from(cap) {
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod symbol_body_tests {
    use super::super::records::encode_igline2d_record;
    use super::*;
    use pid_parse::PidDocument;

    fn chain(rows: &[Vec<u8>]) -> Vec<u8> {
        let mut data = CHAIN_MAGIC.to_le_bytes().to_vec();
        let count = rows.iter().filter(|row| row[1] & 0x80 == 0).count();
        data.extend_from_slice(&(count as u32).to_le_bytes());
        data.extend(rows.concat());
        data
    }

    fn line(id: u32, parent: u32, layer: u32) -> Vec<u8> {
        let mut row =
            encode_igline2d_record(id, layer, 1, (0., 0.), (0.001 * f64::from(id), 0.001)).unwrap();
        row[10..14].copy_from_slice(&parent.to_le_bytes());
        row
    }

    fn package(root: &[Vec<u8>], sheet: &[Vec<u8>]) -> PidPackage {
        let mut pkg = PidPackage::new(None, BTreeMap::new(), PidDocument::default());
        pkg.replace_stream("/PSMcluster0", chain(root));
        pkg.replace_stream("/Sheet11", chain(sheet));
        pkg
    }

    fn ids(pkg: &PidPackage) -> Vec<u32> {
        let (sheet, bytes) = select_symbol_sheet_and_body(pkg).unwrap();
        assert_eq!(sheet, 11);
        split_live_records(&bytes)
            .iter()
            .map(|(_, b)| u32_at(b, 0).unwrap())
            .collect()
    }

    #[test]
    fn reject_an_empty_body_and_the_legacy_cross_in_either_direction() {
        assert!(SymbolSource::read(&package(&[], &[])).is_err());
        let diagonal = |id, y: f64| {
            let mut row = encode_igline2d_record(id, 8, 1, (0.002, y), (-0.002, -y)).unwrap();
            row[10..14].copy_from_slice(&11u32.to_le_bytes());
            row
        };
        let a = diagonal(15, 0.002);
        let b = diagonal(16, -0.002);
        assert!(SymbolSource::read(&package(&[], &[a.clone(), b.clone()])).is_err());
        assert!(SymbolSource::read(&package(&[b], &[a])).is_err());
        assert!(SymbolSource::read(&package(&[line(15, 11, 8)], &[])).is_ok());
    }

    #[test]
    fn selected_page_does_not_admit_foreign_strokes_or_duplicate_identities() {
        let mixed = package(&[], &[line(20, 11, 8), line(21, 19, 8), line(22, 11, 8)]);
        assert!(SymbolSource::read(&mixed).is_err(), "foreign owner escaped");
        let duplicate = package(&[line(20, 11, 8)], &[line(20, 11, 8)]);
        assert!(
            SymbolSource::read(&duplicate).is_err(),
            "duplicate graphic escaped"
        );
    }

    #[test]
    fn a_valid_prefix_must_not_mask_a_broken_definition_chain() {
        let mut sym = package(&[], &[line(20, 11, 8), line(21, 11, 8)]);
        let mut body = sym.get_stream("/Sheet11").unwrap().data.clone();
        body.pop();
        sym.replace_stream("/Sheet11", body);
        assert!(SymbolSource::read(&sym).is_err());
    }

    #[test]
    fn rectangle_edge_references_follow_the_new_identity_or_fail() {
        let mut raw = vec![0; 58];
        for value in [2u32, 100, 101] {
            raw.extend(value.to_le_bytes());
        }
        assert!(!remap_rectangle(
            &mut raw.clone(),
            &BTreeMap::from([(100, 44)])
        ));
        assert!(remap_rectangle(
            &mut raw,
            &BTreeMap::from([(100, 44), (101, 45)])
        ));
        assert_eq!((u32_at(&raw, 62), u32_at(&raw, 66)), (Some(44), Some(45)));
    }

    #[test]
    fn empty_sheet_keeps_its_cluster_strokes_only() {
        let mut retired = line(44, 11, 8);
        retired[1] |= 0x80;
        let mut sym = package(
            &[line(42, 11, 8), line(43, 19, 8), retired, line(45, 11, 8)],
            &[],
        );
        sym.replace_stream("/Sheet19", chain(&[]));
        assert_eq!(ids(&sym), [42, 45]);
    }

    #[test]
    fn split_sheet_keeps_both_streams_and_skips_hidden_layers() {
        let mut hidden = encode_default_layer(9, 1);
        // The existing layer record has a seven-unit name slot.
        hidden[30..44].copy_from_slice(b"J\0a\0c\0k\0e\0t\0 \0");
        let sym = package(
            &[line(40, 11, 8), line(41, 11, 9), hidden],
            &[line(12, 11, 8)],
        );
        assert_eq!(ids(&sym), [12, 40]);
    }

    #[test]
    fn no_duplicate_when_only_the_other_sheet_has_a_cluster_stroke() {
        let mut sym = package(&[line(15, 19, 8)], &[line(20, 11, 8), line(21, 11, 8)]);
        sym.replace_stream("/Sheet19", chain(&[]));
        assert_eq!(ids(&sym), [20, 21]);
    }

    #[test]
    fn elliptical_end_has_a_finite_display_range() {
        let mut body = vec![0u8; 18];
        for d in [std::f64::consts::PI, 0., 0.1, 0.2, 0., -0.02, 0.5] {
            body.extend_from_slice(&d.to_le_bytes());
        }
        body.push(0);
        let row = wrap_psm_record(PSM_TYPE_CODE_IGELLIPTICALARC2D, &body);
        let (extent, _) = record_extent_and_pen(PSM_TYPE_CODE_IGELLIPTICALARC2D, &row);
        let (left, bottom, right, top) = extent.unwrap();
        assert!(left <= 0.1 && bottom <= 0.181 && right >= 0.109 && top >= 0.219);
    }
}
