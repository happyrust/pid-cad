//! Versioned project catalogues. Reference entries never participate in CAD block
//! creation. Only the checked, explicit placement profiles are handed to the editor.
use super::master_data::{self, PROJECT_FILE};
use super::symbols::{Geometry, PortDef, PortDir, PortKind, SymbolDefinition, SymbolLibrary};
use super::type_lib::{DataElement, PropertyGroup, TypeLib, TypeNode, ValueType};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod search;

const KEY: &str = "symbol_library";
const SCHEMA: &str = "autopid.library.v1";
const LIMIT: u64 = 64 * 1024 * 1024;
const ARCHIVE: &str = "87459747a657c3cae2522c7579e02123e0076b3c1fedcd6daa13b36ed10906c5";

fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}

fn valid_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Deserialize)]
struct File {
    schema: String,
    standard_id: String,
    archive: String,
    types: BTreeSet<String>,
    reviewed: Value,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    path: String,
    title: String,
    code: String,
    sha256: String,
    view_sha256: String,
    role: String,
    // Optional on legacy catalogues. Only typed valve references bind these
    // vendor fields to the reviewed identity.
    #[serde(default)]
    kind: Value,
    #[serde(default)]
    index: Value,
    type_code: Option<String>,
    valve: Option<super::valve::NativeValve>,
    usage: u64,
    geometry: Vec<Geometry>,
    ports: Vec<NativePoint>,
    error: Option<String>,
    source_ports: Option<usize>,
    port_sheet: Option<u32>,
    anchors: Vec<Value>,
}

impl Entry {
    fn check_valve_index(&self, valve: &super::valve::NativeValve) -> Result<(), &'static str> {
        if self.kind != "PipingComp" {
            return Err("kind");
        }
        let native = valve.component_type.to_string();
        for (field, expected) in [
            ("ItemType", "PipingComp"),
            ("Class", "6"),
            ("Subclass", "1"),
            ("Type", native.as_str()),
        ] {
            if self.index[field].as_str() != Some(expected) {
                return Err(field);
            }
        }
        // Match catalog.norm on the index only. The canonical path is
        // separately verified against the six reviewed references.
        if !self.index["CatalogItem"].as_str().is_some_and(|path| {
            path.trim_start_matches(['/', '\\']).replace('\\', "/") == self.path
        }) {
            return Err("CatalogItem");
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
struct NativePoint {
    number: u32,
    at: [f64; 2],
    native_type: String,
    angles: Vec<f64>,
    capacity: u32,
    direction: String,
}

#[derive(Debug)]
pub struct Reference {
    pub preview: SymbolDefinition,
    pub path: String,
    pub role: String,
    pub kind: String,
    /// Present only for checked references in a typed project catalogue.
    pub valve: Option<super::valve::NativeValve>,
    /// Five original fields, also used by the mapping filter.
    pub search: String,
    directory: search::DirectoryTerms,
    pub revision: String,
    source_sha256: String,
    valve_points_verified: bool,
    pub usage: u64,
    pub note: String,
    pub anchors: usize,
    pub point_info: Vec<String>,
    pub mapping: bool,
}

#[derive(Debug)]
pub struct Catalogue {
    pub standard: String,
    pub revision: String,
    pub entries: BTreeMap<String, Reference>,
    pub aliases: BTreeMap<String, String>,
    pub types: TypeLib,
}

impl SymbolLibrary {
    pub fn reference(&self, block: &str) -> Option<&Reference> {
        self.engineering.as_ref()?.entries.get(block)
    }

    pub fn catalogue(&self) -> Option<&Catalogue> {
        self.engineering.as_deref()
    }

    pub fn blocked(reason: String) -> Self {
        let mut lib = Self::load_palette(r#"{"standard":"unavailable"}"#).expect("empty library");
        lib.unavailable = Some(reason);
        lib
    }
}

pub fn verify(dir: &Path, active: &SymbolLibrary) -> Result<(), String> {
    if let Some(e) = &active.unavailable {
        return Err(e.clone());
    }
    let Some(lock) = pin(dir)? else {
        if active.catalogue().is_some() && std::env::var_os(super::symbols::SYMBOLS_ENV).is_none() {
            return Err("此图纸未选用当前项目库，请按项目分别处理".into());
        }
        return Ok(());
    };
    verify_project_lock(dir, &lock)?;
    if !active
        .catalogue()
        .is_some_and(|c| c.revision == lock.revision && c.standard == lock.standard)
        || hash(read(&installed(dir, &lock.revision)?)?) != lock.revision
    {
        return Err("项目元件库版本或内容已变化，请重新加载".into());
    }
    Ok(())
}

fn read(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("无法读取项目元件库 · {e}"))?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("元件库文件过大或无效".into());
    }
    fs::read_to_string(path).map_err(|e| e.to_string())
}

pub fn project_types() -> Result<TypeLib, String> {
    let mut nodes: Vec<_> = TypeLib::embedded().types().cloned().collect();
    for (code, name, parent) in [
        ("FITTING", "管件", "EQUIPMENT"),
        ("VALVE", "阀门", "FITTING"),
        ("VALVE_GATE", "闸阀", "VALVE"),
        ("VALVE_GLOBE", "截止阀", "VALVE"),
        ("VALVE_BALL", "球阀", "VALVE"),
        ("NOZZLE", "管口", "EQUIPMENT"),
        ("HEAT_EXCHANGER", "换热器", "EQUIPMENT"),
        ("INSTRUMENT", "仪表", "EQUIPMENT"),
        ("INSTRUMENT_LOOP", "仪表回路", "EQUIPMENT"),
        ("SIGNAL_LINE", "信号线", "EQUIPMENT"),
        ("PIPE_LINE", "管线", "EQUIPMENT"),
        ("CONNECTOR", "页间连接符", "EQUIPMENT"),
        ("AREA_BREAK", "区域分界", "EQUIPMENT"),
        ("NOTE", "注释", "EQUIPMENT"),
        ("GAP", "打断符", "EQUIPMENT"),
        ("LABEL", "属性标签", "EQUIPMENT"),
        ("PACKAGE", "成套设备", "EQUIPMENT"),
        ("SYSTEM", "系统", "EQUIPMENT"),
    ] {
        let mut node = TypeNode::new(code, Some(parent)).with_label(name);
        if matches!(code, "FITTING" | "NOZZLE" | "PIPE_LINE") {
            node.groups
                .push(PropertyGroup::new("管道参数", ["公称直径", "管道等级"]));
            node.elements.push(DataElement::new(
                format!("{code}_DN"),
                "公称直径",
                ValueType::Text,
            ));
            node.elements.push(DataElement::new(
                format!("{code}_CLASS"),
                "管道等级",
                ValueType::Text,
            ));
        }
        if code == "VALVE" {
            let profile = super::valve::profile();
            node.groups.push(PropertyGroup::new(
                "项目阀门属性",
                profile.required.iter().chain(&profile.optional).cloned(),
            ));
            for field in profile.required.iter().chain(&profile.optional) {
                let element = match field.as_str() {
                    "ConnectionType" => DataElement::enumeration(
                        field,
                        "连接型式",
                        ["10000", "10001", "10002", "10003"],
                    ),
                    "NominalDiameter" => DataElement::new(field, "公称直径", ValueType::Text),
                    _ => DataElement::new(field, field, ValueType::Text),
                };
                node.elements.push(element);
            }
        }
        nodes.push(node);
    }
    TypeLib::new(nodes).map_err(|e| e.to_string())
}

pub fn load(text: &str) -> Result<SymbolLibrary, String> {
    let file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if file.schema != SCHEMA
        || file.standard_id != super::valve::profile().standard
        || file.archive != ARCHIVE
        || file.entries.len() != 728
        || file.reviewed["standard"] != "ANSI_SI_REVIEWED"
    {
        return Err("资源版本不匹配或清册不完整".into());
    }
    let mut lib =
        SymbolLibrary::load_palette(&file.reviewed.to_string()).map_err(|e| e.to_string())?;
    let types = project_types()?;
    if file.types.iter().any(|code| !types.contains(code)) {
        return Err("类型库缺少依赖".into());
    }
    let mut entries = BTreeMap::new();
    let mut aliases = BTreeMap::new();
    let mut errors = Vec::new();
    let mut sources: BTreeMap<String, Vec<(String, Option<u32>)>> = BTreeMap::new();
    let mut reviewed_count = 0;
    // Old v1 catalogues have no per-reference valve evidence. Once any
    // evidence is present, all six reviewed identities must agree.
    let typed_valves =
        file.entries.iter().any(|e| e.valve.is_some()) || file.types.contains("VALVE_GATE");
    if typed_valves && !file.types.contains("VALVE") {
        return Err("项目库缺少阀门父类型 VALVE".into());
    }
    let mut checked_valves = BTreeSet::new();
    for (row, e) in file.entries.into_iter().enumerate() {
        let key = hash(format!("{}\0{}", file.standard_id, e.path));
        let block = format!("PID_REF_{key}");
        let empty = e.role == "placeholder";
        if let Some(valve) = &e.valve {
            e.check_valve_index(valve).map_err(|field| {
                let prefix = if field == "kind" { "" } else { "index." };
                format!(
                    "第 {} 项 · 阀门 {prefix}{field} 缺失或与定义不一致",
                    row + 1
                )
            })?;
            if e.role != "element"
                || !valve.validate(
                    &e.path,
                    e.type_code.as_deref().unwrap_or_default(),
                    e.source_ports,
                )
                || (e.error.is_none()
                    && (e.port_sheet != Some(6)
                        || !e
                            .ports
                            .iter()
                            .enumerate()
                            .all(|(i, p)| p.number as usize == i + 1)))
            {
                return Err(format!(
                    "{} · 阀门类型、连接型式或点页与标准定义不一致",
                    e.title
                ));
            }
            checked_valves.insert(e.path.clone());
        } else if e.type_code.as_deref() == Some("VALVE_GATE")
            || (typed_valves && super::valve::by_path(&e.path).is_some())
        {
            return Err(format!("第 {} 项 · 缺少阀门类型依据", row + 1));
        }
        let kind = e.type_code.unwrap_or_default();
        if key != e.id
            || e.path.contains(['\\', ':', '\0'])
            || !e.path.to_ascii_lowercase().ends_with(".sym")
            || e.path.split('/').any(|p| matches!(p, "" | "." | ".."))
            || !valid_digest(&e.sha256)
            || !valid_digest(&e.view_sha256)
            || !matches!(
                e.role.as_str(),
                "element"
                    | "connector"
                    | "annotation"
                    | "label_template"
                    | "line_style"
                    | "placeholder"
            )
            || e.geometry.is_empty() != empty
            || e.title.trim().is_empty()
            || (!empty
                && (!file.types.contains(&kind)
                    || !matches!(
                        kind.as_str(),
                        "EQUIPMENT"
                            | "FITTING"
                            | "GAP"
                            | "HEAT_EXCHANGER"
                            | "INSTRUMENT"
                            | "INSTRUMENT_LOOP"
                            | "LABEL"
                            | "NOTE"
                            | "NOZZLE"
                            | "PACKAGE"
                            | "PIPE_LINE"
                            | "SIGNAL_LINE"
                            | "SYSTEM"
                            | "VALVE"
                            | "VALVE_GATE"
                            | "VALVE_BALL"
                            | "VALVE_GLOBE"
                            | "VESSEL"
                            | "CONNECTOR"
                            | "AREA_BREAK"
                    )))
            || entries.contains_key(&block)
        {
            errors.push(format!("{} · 目录身份、类型或图形无效", e.title));
            continue;
        }
        let mut numbers = BTreeSet::new();
        let mut ports = Vec::new();
        let mut point_info = Vec::new();
        for p in &e.ports {
            if !numbers.insert(p.number)
                || p.number == 0
                || p.direction != "unknown"
                || p.at.iter().any(|x| !x.is_finite())
                || p.angles.iter().any(|a| !(0.0..360.0).contains(a))
            {
                return Err(format!("{} · 连接点记录无效", e.title));
            }
            point_info.push(format!(
                "{} · {} · {:?}° · {}",
                p.number, p.native_type, p.angles, p.capacity
            ));
            ports.push(PortDef {
                name: format!("P{}", p.number),
                at: p.at,
                port_type: PortKind::Unknown,
                direction: PortDir::Unknown,
            });
        }
        if e.error.is_none() && e.source_ports.unwrap_or(0) != ports.len() {
            return Err(format!("{} · 连接点数量不一致", e.title));
        }
        let mapping = e.role == "element"
            && e.error.is_none()
            && e.usage > 0
            && matches!(
                kind.as_str(),
                "VALVE_BALL"
                    | "VALVE_GLOBE"
                    | "INSTRUMENT"
                    | "NOZZLE"
                    | "HEAT_EXCHANGER"
                    | "VESSEL"
                    | "FITTING"
                    | "EQUIPMENT"
            );
        let note = if empty {
            "空占位，禁止放置"
        } else if e.error.is_some() {
            "原点或连接点待核"
        } else if e.usage == 0 {
            "待核标准样图"
        } else if mapping {
            "可核对图例，工程放置待核"
        } else {
            "按用途待核"
        };
        let revision = hash(format!(
            "{key}\0{}\0{}\0{kind}\0{}",
            e.sha256, e.view_sha256, e.role
        ));
        let revision = hash(
            serde_json::to_vec(&(revision, &e.ports, &e.anchors, &e.geometry, &e.error))
                .map_err(|e| e.to_string())?,
        );
        let revision = match &e.valve {
            Some(valve) => hash(
                serde_json::to_vec(&(revision, valve, e.port_sheet, e.source_ports))
                    .map_err(|e| e.to_string())?,
            ),
            None => revision,
        };
        let search =
            format!("{} {} {} {} {}", e.path, e.title, e.code, e.role, kind).to_lowercase();
        let directory = search::DirectoryTerms::new(&e.path, &e.role);
        let preview = SymbolDefinition {
            id: key,
            label: e.title,
            default_scale: 1.,
            geometry: e.geometry,
            ports,
        };
        sources
            .entry(e.sha256.clone())
            .or_default()
            .push((block.clone(), e.port_sheet));
        if mapping {
            aliases.insert(e.path.replace('/', "\\"), block.clone());
        }
        entries.insert(
            block,
            Reference {
                preview,
                path: e.path,
                role: e.role,
                kind,
                valve: e.valve,
                search,
                directory,
                revision,
                source_sha256: e.sha256,
                valve_points_verified: e.error.is_none() && e.port_sheet == Some(6),
                usage: e.usage,
                note: note.into(),
                anchors: e.anchors.len(),
                point_info,
                mapping,
            },
        );
    }
    if !errors.is_empty() {
        return Err(format!("拒绝 {} 项 · {}", errors.len(), errors.join(" / ")));
    }
    if typed_valves && checked_valves.len() != 6 {
        return Err("项目库缺少已核阀门条目".into());
    }
    for id in lib.block_names() {
        reviewed_count += 1;
        let p = lib.inline_mm(&id).ok_or("缺少已验证的接管规格")?;
        let src = p.source.as_ref().ok_or("缺少来源")?;
        let Some([(reference_id, point_view)]) = sources.get(&src.symbol_sha256).map(Vec::as_slice)
        else {
            return Err("已验规格必须对应唯一来源".into());
        };
        let reference = entries.get(reference_id).ok_or("已验规格缺少目录条目")?;
        let definition = lib.symbol(&id).ok_or("已验规格缺少图形")?;
        let family = p.family.as_deref().ok_or("未核实的阀门类型")?;
        let expected_path = match family {
            "G1" => "Piping/Valves/2 Way Common/Globe Valve Type 1.sym",
            "G2" => "Piping/Valves/2 Way Common/Globe Valve Type 2.sym",
            _ => return Err("未核实的阀门类型".into()),
        };
        let raw = &reference.preview;
        let same_point =
            |a: &[f64; 2], b: &[f64; 2]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-7);
        let matching_geometry = raw.geometry.len() == definition.geometry.len()
            && raw
                .geometry
                .iter()
                .zip(&definition.geometry)
                .all(|(a, b)| match (a, b) {
                    (Geometry::Line { from: l1, to: l2 }, Geometry::Line { from: r1, to: r2 }) => {
                        same_point(l1, r1) && same_point(l2, r2)
                    }
                    _ => false,
                });
        let matching_points = raw.ports.len() == 2
            && raw
                .ports
                .iter()
                .zip(&definition.ports)
                .enumerate()
                .all(|(index, (a, b))| {
                    a.name == format!("P{}", index + 1) && same_point(&a.at, &b.at)
                });
        if src.archive_sha256 != file.archive
            || reference.path != expected_path
            || reference.kind != "VALVE_GLOBE"
            || !reference.mapping
            || *point_view != Some(src.view)
            || src.view != 6
            || id
                != format!(
                    "PID_SYM_valve_globe_{}_{}",
                    family.to_ascii_lowercase(),
                    p.angle_deg
                )
            || lib.types_of(&id) != ["VALVE"]
            || !matching_geometry
            || !matching_points
        {
            return Err("已验证规格与目录内的来源、用途、视图或连接点不一致".into());
        }
    }
    if reviewed_count != 5 || entries.values().filter(|e| e.role == "placeholder").count() != 1 {
        return Err("验收规格或空占位清单不完整".into());
    }
    lib.standard = file.standard_id.clone();
    lib.engineering = Some(Arc::new(Catalogue {
        standard: file.standard_id,
        revision: hash(text),
        entries,
        aliases,
        types,
    }));
    Ok(lib)
}

impl Catalogue {
    fn has_valve_evidence(&self) -> bool {
        self.entries.values().any(|entry| entry.valve.is_some())
    }

    /// Check a relative reference against this catalogue, never another project's fallback.
    pub fn verified_valve(&self, path: &str, kind: &str, root: &Path) -> Result<(), String> {
        let path = path.replace('\\', "/");
        let (family, _) = super::valve::by_path(&path).ok_or("未核实的阀门引用")?;
        let key = format!("PID_REF_{}", hash(format!("{}\0{path}", self.standard)));
        let entry = self.entries.get(&key).ok_or("项目库缺少阀门条目")?;
        if self.standard != super::valve::profile().standard
            || entry.path != path
            || entry.kind != kind
            || kind != family.kind
            || entry
                .valve
                .as_ref()
                .is_none_or(|v| !v.validate(&path, kind, Some(entry.preview.ports.len())))
            || !entry.valve_points_verified
            || entry.role != "element"
            || entry.usage == 0
        {
            return Err("项目阀门定义、用途或连接点缺证".into());
        }
        let root = root.canonicalize().map_err(|_| "无法核对项目符号目录")?;
        let file = root
            .join(path)
            .canonicalize()
            .map_err(|_| "项目库缺少阀门原件")?;
        if !file.starts_with(&root)
            || !file.is_file()
            || fs::metadata(&file).map_err(|_| "无法核对原件")?.len() > LIMIT
            || hash(fs::read(&file).map_err(|_| "无法读取阀门原件")?) != entry.source_sha256
        {
            return Err("阀门原件与项目锁定版本不符".into());
        }
        Ok(())
    }
}

impl Reference {
    pub(crate) fn matches_directory(&self, lower_query: &str) -> bool {
        self.directory.matches(&self.search, lower_query)
    }

    pub(crate) fn directory_aliases(&self) -> &str {
        &self.directory.aliases
    }

    fn valve_dependency(&self) -> (&str, bool) {
        // Crossing zero changes verification eligibility. A different positive
        // count alone leaves the reference and its revision intact.
        (&self.revision, self.usage > 0)
    }
}

/// Compare the checked valve dependencies before changing the project pin.
/// Stable reference IDs survive an upgrade. Revisions include geometry, port
/// declarations and type metadata, so a changed body cannot inherit approval.
pub fn valve_changes(current: &Catalogue, next: &Catalogue) -> Result<Vec<String>, String> {
    if current.standard != next.standard {
        return Err("无法跨标准复用原有阀门映射".into());
    }
    let mut changed = Vec::new();
    for view in super::valve::profile().valves.iter().flat_map(|v| &v.views) {
        let key = format!(
            "PID_REF_{}",
            hash(format!("{}\0{}", current.standard, view.path))
        );
        if current.entries.get(&key).map(Reference::valve_dependency)
            != next.entries.get(&key).map(Reference::valve_dependency)
        {
            changed.push(view.path.clone());
        }
    }
    Ok(changed)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pin {
    pub standard: String,
    pub revision: String,
}

fn installed(dir: &Path, revision: &str) -> Result<PathBuf, String> {
    if !valid_digest(revision) {
        return Err("元件库摘要无效".into());
    }
    Ok(dir
        .join(".autopid-libraries")
        .join(format!("{revision}.json")))
}

pub fn pin(dir: &Path) -> Result<Option<Pin>, String> {
    let file =
        master_data::project_file_on_disk(&dir.join(PROJECT_FILE)).map_err(|e| e.to_string())?;
    let data: Option<Pin> = file
        .and_then(|o| o.get(KEY).cloned())
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| format!("元件库版本配置错误 · {e}"))?;
    if data
        .as_ref()
        .is_some_and(|v| !valid_digest(&v.revision) || v.standard.trim().is_empty())
    {
        return Err("项目元件库版本标识无效".into());
    }
    Ok(data)
}

pub fn resolve(dir: &Path) -> Result<Option<SymbolLibrary>, String> {
    let Some(lock) = pin(dir)? else {
        return Ok(None);
    };
    verify_project_lock(dir, &lock)?;
    let text = read(&installed(dir, &lock.revision)?)?;
    if hash(&text) != lock.revision {
        return Err("元件库内容已变化，请恢复原版本".into());
    }
    let lib = load(&text)?;
    if lib.current_standard() != lock.standard {
        return Err("图例标准与项目不一致".into());
    }
    Ok(Some(lib))
}

fn verify_project_lock(dir: &Path, expected: &Pin) -> Result<(), String> {
    if let Some(data) =
        master_data::read_project_file(&dir.join(PROJECT_FILE)).map_err(|e| e.to_string())?
    {
        if data
            .legend_standard
            .as_ref()
            .is_some_and(|s| s != &expected.standard)
        {
            return Err("图例标准与项目主数据不一致，请先核对项目版本".into());
        }
    }
    Ok(())
}

pub fn preview(dir: &Path, path: &Path, in_use: bool) -> Result<(Option<Pin>, Pin), String> {
    let old = pin(dir)?;
    if let Some(previous) = &old {
        verify_project_lock(dir, previous)?;
    }
    let lib = load(&read(path)?)?;
    let c = lib.catalogue().ok_or("缺少清册")?;
    if in_use && old.as_ref().map(|p| &p.standard) != Some(&c.standard) {
        return Err("项目已有符号实例，图例标准已锁定".into());
    }
    let next = Pin {
        standard: c.standard.clone(),
        revision: c.revision.clone(),
    };
    // Old v1 remains readable and may still be installed initially. A typed
    // project can return to it only via its own saved, intact previous pin.
    if let Some(current) = &old {
        let rollback = previous_pin(dir)
            .ok()
            .filter(|pin| installed(dir, &pin.revision).is_ok_and(|saved| saved == path));
        if rollback.as_ref().is_some_and(|pin| pin != &next) {
            return Err("回退资源已变化".into());
        }
        if current != &next && rollback.is_none() {
            // install() repeats preview: if the active resource was replaced
            // after review, do not advance the pin and lose its rollback copy.
            let text = read(&installed(dir, &current.revision)?)?;
            if hash(&text) != current.revision {
                return Err("当前项目元件库内容已变化，请恢复原版本".into());
            }
            if !c.has_valve_evidence()
                && load(&text)?
                    .catalogue()
                    .is_some_and(Catalogue::has_valve_evidence)
            {
                return Err("项目已锁定阀门类型依据，仅可回退到已保存的上一版".into());
            }
        }
    }
    Ok((old, next))
}

#[derive(Debug)]
pub struct ValvePreview {
    pub pins: (Option<Pin>, Pin),
    pub changed_paths: Vec<String>,
}

/// Read-only upgrade impact for the project-library review step. The same
/// expected pins must still be supplied to install after the review.
pub fn preview_valve_changes(
    dir: &Path,
    path: &Path,
    in_use: bool,
) -> Result<ValvePreview, String> {
    let pins = preview(dir, path, in_use)?;
    let old = resolve(dir)?;
    let new = load(&read(path)?)?;
    let next = new.catalogue().ok_or("缺少项目清册")?;
    if next.revision != pins.1.revision
        || old
            .as_ref()
            .and_then(SymbolLibrary::catalogue)
            .map(|c| &c.revision)
            != pins.0.as_ref().map(|p| &p.revision)
    {
        return Err("项目或元件库已变化，请重新预览".into());
    }
    let changes = match old.as_ref().and_then(SymbolLibrary::catalogue) {
        Some(current) => valve_changes(current, next)?,
        None => next
            .entries
            .values()
            .filter(|e| e.valve.is_some())
            .map(|e| e.path.clone())
            .collect(),
    };
    Ok(ValvePreview {
        pins,
        changed_paths: changes,
    })
}

pub fn install(
    dir: &Path,
    path: &Path,
    in_use: bool,
    expected: &(Option<Pin>, Pin),
) -> Result<SymbolLibrary, String> {
    let project = dir.join(PROJECT_FILE);
    let mut file = master_data::project_file_on_disk(&project)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let (old, next) = preview(dir, path, in_use)?;
    if &(old.clone(), next.clone()) != expected {
        return Err("项目或元件库已变化，请重新预览".into());
    }
    let text = read(path)?;
    if hash(&text) != next.revision {
        return Err("资源已变化".into());
    }
    let lib = load(&text)?;
    let target = installed(dir, &next.revision)?;
    let folder = target.parent().ok_or("项目资源目录无效")?;
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    if folder.canonicalize().map_err(|e| e.to_string())?.parent()
        != Some(dir.canonicalize().map_err(|e| e.to_string())?.as_path())
    {
        return Err("元件库资源目录不在项目内".into());
    }
    if target.exists() {
        if read(&target)? != text {
            return Err("已有同版资源内容异常，保留原文件".into());
        }
    } else {
        master_data::replace_file(&target, &text).map_err(|e| e.to_string())?;
    }
    if file
        != master_data::project_file_on_disk(&project)
            .map_err(|e| e.to_string())?
            .unwrap_or_default()
    {
        return Err("项目已变化，请重新预览".into());
    }
    if let Some(md) = file.get_mut("master_data").filter(|v| !v.is_null()) {
        let current = master_data::validate(md).map_err(|e| e.to_string())?;
        md["legend_standard"] = json!(next.standard);
        md["revision"] = json!(current.revision.saturating_add(1));
    }
    file.insert("version".into(), json!(1));
    if old.as_ref() != Some(&next) {
        if let Some(old) = old {
            file.insert("previous_symbol_library".into(), json!(old));
        }
    }
    file.insert(KEY.into(), json!(next));
    master_data::replace_file(
        &project,
        &serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(lib)
}

/// Copy the exact verified bytes, without replacing an existing export.
pub fn export_to(dir: &Path, destination: &Path) -> Result<(), String> {
    use std::io::Write;
    let locked = pin(dir)?.ok_or("当前项目没有选用元件库")?;
    verify_project_lock(dir, &locked)?;
    let text = read(&installed(dir, &locked.revision)?)?;
    if hash(&text) != locked.revision || load(&text)?.current_standard() != locked.standard {
        return Err("项目元件库版本不一致".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|e| e.to_string())?;
    if let Err(error) = file
        .write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(destination);
        return Err(error.to_string());
    }
    Ok(())
}

fn previous_pin(dir: &Path) -> Result<Pin, String> {
    let file = master_data::project_file_on_disk(&dir.join(PROJECT_FILE))
        .map_err(|e| e.to_string())?
        .ok_or("找不到项目")?;
    serde_json::from_value(
        file.get("previous_symbol_library")
            .cloned()
            .ok_or("没有可回退版本")?,
    )
    .map_err(|e| e.to_string())
}

pub fn previous(dir: &Path) -> Result<PathBuf, String> {
    let p = previous_pin(dir)?;
    let path = installed(dir, &p.revision)?;
    if hash(read(&path)?) != p.revision {
        return Err("回退资源已变化".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_aliases_do_not_grant_mapping_or_placement() {
        super::valve_tests::with_valve_project(|catalogue, root| {
            let lib = resolve(root).unwrap().unwrap();
            let gate = crate::pid::valve::by_kind("VALVE_GATE").unwrap();
            let path = &gate.views[0].path;
            let id = hash(format!("{}\0{path}", catalogue.standard));
            let block = format!("PID_REF_{id}");
            let reference = lib.reference(&block).unwrap();
            assert!(reference.matches_directory("闸板阀"));
            assert!(reference.directory_aliases().contains("闸板阀"));
            assert_eq!(reference.preview.label, "same title");
            assert_eq!(reference.preview.id, id);
            assert_eq!(reference.path, *path);
            assert!(!reference.mapping);
            assert!(!lib.matches_alias(&block, "闸板阀"));
            assert!(lib.matches_alias(&block, "same title"));
            assert!(!catalogue.aliases.contains_key("闸板阀"));
            assert!(lib.symbol(&block).is_none());
            assert!(lib.inline_mm(&block).is_none());

            let globe = crate::pid::valve::by_kind("VALVE_GLOBE").unwrap();
            let source = &globe.views[0].path;
            let target = &catalogue.aliases[&source.replace('/', "\\")];
            let mapped = lib.reference(target).unwrap();
            assert!(mapped.mapping && mapped.matches_directory("截止阀"));
            assert_eq!(mapped.path, *source);
            assert!(!lib.matches_alias(target, "截止阀"));
            assert!(!catalogue.aliases.contains_key("截止阀"));
            assert_eq!(lib.block_names().len(), 5);
            let blank = catalogue
                .entries
                .values()
                .find(|r| r.role == "placeholder")
                .unwrap();
            assert!(blank.matches_directory("空占位"));
            assert!(!blank.mapping);
            assert!(blank.preview.geometry.is_empty());
            verify(root, &lib).unwrap();
        });
    }

    #[test]
    fn directory_rebuild_preserves_exact_paths_and_versions() {
        super::valve_tests::with_valve_project(|catalogue, root| {
            let bytes = read(&installed(root, &catalogue.revision).unwrap()).unwrap();
            let mut data: Value = serde_json::from_str(&bytes).unwrap();
            let paths = ["Piping/Test/ Gate Valve.sym", "Piping/Test/Gate Valve.sym"];
            let ids = paths.map(|path| hash(format!("{}\0{path}", catalogue.standard)));
            for (i, path) in paths.iter().enumerate() {
                let row = &mut data["entries"][6 + i];
                row["path"] = json!(path);
                row["id"] = json!(ids[i]);
                row["code"] = json!("Test-42");
                row["sha256"] = json!(hash("same source bytes"));
                row["view_sha256"] = json!(hash("same preview bytes"));
            }
            let initial = load(&data.to_string()).unwrap();
            data["entries"].as_array_mut().unwrap().reverse();
            let rebuilt = load(&data.to_string()).unwrap();
            for (i, id) in ids.iter().enumerate() {
                let block = format!("PID_REF_{id}");
                let r = rebuilt.reference(&block).unwrap();
                assert_eq!(r.path, paths[i]);
                assert_eq!(r.preview.id, *id);
                assert_eq!(r.revision, initial.reference(&block).unwrap().revision);
                assert!(r.matches_directory("闸板阀"));
                assert!(r.matches_directory("test-42"));
                assert!(r.matches_directory(""));
                assert!(!r.matches_directory(&paths[1 - i].to_lowercase()));
                assert!(!r.mapping);
                assert!(rebuilt.symbol(&block).is_none());
            }
            assert_ne!(ids[0], ids[1]);
            assert_eq!(initial.catalogue().unwrap().aliases, catalogue.aliases);
            assert_eq!(rebuilt.catalogue().unwrap().aliases, catalogue.aliases);
            assert_eq!(initial.block_names(), rebuilt.block_names());
        });
    }

    #[test]
    fn library_dependencies_are_resolved_without_changing_the_legacy_tree() {
        let project = project_types().unwrap();
        assert!(project.contains("VALVE_BALL"));
        assert_eq!(
            project.ancestors("VALVE_GATE"),
            ["VALVE_GATE", "VALVE", "FITTING", "EQUIPMENT"]
        );
        assert!(!TypeLib::embedded().contains("VALVE_GATE"));
        let (field, owner) = project
            .effective_element("VALVE_GATE", "ConnectionType")
            .unwrap();
        assert_eq!(owner, "VALVE");
        assert_eq!(field.options.len(), 4);
        assert_eq!(
            project
                .effective_element("VALVE_GLOBE", "FITTING_DN")
                .unwrap()
                .1,
            "FITTING"
        );
        assert!(project.data_elements("VALVE_BALL").is_empty());
        assert!(project.contains("SIGNAL_LINE"));
        assert_eq!(project.ancestors("VALVE_BALL")[1], "VALVE");
        assert!(!TypeLib::embedded().contains("VALVE_BALL"));
    }

    #[test]
    fn valve_upgrade_keeps_identity_but_requires_new_review() {
        let make = |version: &str| {
            let path = "Piping/Valves/2 Way Common/Gate Valve Type 2.sym";
            let id = hash(format!("default_ansi_si\0{path}"));
            let key = format!("PID_REF_{id}");
            let reference = Reference {
                preview: SymbolDefinition {
                    id,
                    label: "synthetic".into(),
                    default_scale: 1.,
                    geometry: vec![],
                    ports: vec![],
                },
                path: path.into(),
                role: "element".into(),
                kind: "VALVE_GATE".into(),
                valve: None,
                search: String::new(),
                directory: Default::default(),
                revision: version.into(),
                source_sha256: hash(version),
                valve_points_verified: false,
                usage: 1,
                note: String::new(),
                anchors: 0,
                point_info: vec![],
                mapping: false,
            };
            Catalogue {
                standard: "default_ansi_si".into(),
                revision: version.into(),
                entries: BTreeMap::from([(key, reference)]),
                aliases: BTreeMap::new(),
                types: project_types().unwrap(),
            }
        };
        let old = make("old");
        let mut next = make("new");
        assert!(valve_changes(&old, &old).unwrap().is_empty());
        assert_eq!(valve_changes(&old, &next).unwrap().len(), 1);
        assert_eq!(old.entries.keys().next(), next.entries.keys().next());
        next.standard = "other".into();
        assert!(valve_changes(&old, &next).is_err());
        assert_eq!(old.revision, "old");
    }

    #[test]
    fn valve_project_pin_rejects_wrong_library_and_changed_bytes() {
        let dir = std::env::temp_dir().join(format!("pid-271-library-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let view = &crate::pid::valve::profile().valves[0].views[1];
        let path = view.path.clone();
        let id = hash(format!("default_ansi_si\0{path}"));
        let file = dir.join(&path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"trusted").unwrap();
        let reference = Reference {
            preview: SymbolDefinition {
                id: id.clone(),
                label: "synthetic".into(),
                default_scale: 1.,
                geometry: vec![],
                ports: (1..=6)
                    .map(|n| PortDef {
                        name: format!("P{n}"),
                        at: [0., 0.],
                        port_type: PortKind::Unknown,
                        direction: PortDir::Unknown,
                    })
                    .collect(),
            },
            path: path.clone(),
            role: "element".into(),
            kind: "VALVE_GATE".into(),
            valve: Some(crate::pid::valve::NativeValve {
                component_class: 6,
                component_subclass: 1,
                component_type: 18,
                connection_type: 10000,
            }),
            search: String::new(),
            directory: Default::default(),
            revision: "v1".into(),
            source_sha256: hash(b"trusted"),
            valve_points_verified: true,
            usage: 1,
            note: String::new(),
            anchors: 0,
            point_info: vec![],
            mapping: false,
        };
        let mut catalog = Catalogue {
            standard: "default_ansi_si".into(),
            revision: "v1".into(),
            entries: BTreeMap::from([(format!("PID_REF_{id}"), reference)]),
            aliases: BTreeMap::new(),
            types: project_types().unwrap(),
        };
        assert!(catalog.verified_valve(&path, "VALVE_GATE", &dir).is_ok());
        assert!(catalog.verified_valve(&path, "VALVE_GLOBE", &dir).is_err());
        catalog.standard = "other".into();
        assert!(catalog.verified_valve(&path, "VALVE_GATE", &dir).is_err());
        catalog.standard = "default_ansi_si".into();
        fs::write(&file, b"changed").unwrap();
        assert!(catalog.verified_valve(&path, "VALVE_GATE", &dir).is_err());
        fs::remove_file(&file).unwrap();
        assert!(catalog.verified_valve(&path, "VALVE_GATE", &dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn library_invalid_pins_fail_closed() {
        assert!(installed(Path::new("."), "../bad").is_err());
        assert!(load("{}").is_err());
        let lib = SymbolLibrary::blocked("missing".into());
        assert!(lib.block_names().is_empty());
        assert!(lib.unavailable.is_some());
    }
    #[test]
    #[ignore = "requires private native media generated by engineering.py"]
    fn library_private_project_roundtrip() {
        let path = PathBuf::from(std::env::var_os("PID_TEST_CATALOGUE").unwrap());
        let root = PathBuf::from(std::env::var_os("TEMP").unwrap())
            .join(format!("pin-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let p = preview(&root, &path, false).unwrap();
        assert!(preview(&root, &path, true).is_err());
        let lib = install(&root, &path, false, &p).unwrap();
        assert_eq!(lib.catalogue().unwrap().entries.len(), 728);
        assert_eq!(lib.block_names().len(), 5);
        assert_eq!(
            resolve(&root)
                .unwrap()
                .unwrap()
                .catalogue()
                .unwrap()
                .revision,
            p.1.revision
        );
        assert!(install(&root, &path, false, &p).is_err());
        let copy = root.join("copy.json");
        export_to(&root, &copy).unwrap();
        assert_eq!(read(&copy).unwrap(), read(&path).unwrap());
        assert!(export_to(&root, &copy).is_err());
        let project_file = root.join(PROJECT_FILE);
        let original = fs::read(&project_file).unwrap();
        let mut inconsistent: Value = serde_json::from_slice(&original).unwrap();
        inconsistent["master_data"] = master_data::defaults("other").to_json();
        fs::write(&project_file, serde_json::to_vec(&inconsistent).unwrap()).unwrap();
        assert!(resolve(&root).is_err());
        assert!(verify(&root, &lib).is_err());
        fs::write(&project_file, &original).unwrap();
        let other = root.join("next.json");
        let mut data = read(&path).unwrap();
        data.push('\n');
        fs::write(&other, data).unwrap();
        let upgrade = preview(&root, &other, true).unwrap();
        assert_ne!(upgrade.1.revision, p.1.revision);
        let new = install(&root, &other, true, &upgrade).unwrap();
        assert!(verify(&root, &new).is_ok());
        assert!(verify(&root, &lib).is_err());
        let back = previous(&root).unwrap();
        let prev = preview(&root, &back, true).unwrap();
        assert_eq!(p.1, prev.1);
        install(&root, &back, true, &prev).unwrap();
        assert!(verify(&root, &lib).is_ok());
        // A second valid-looking reference must not borrow the reviewed source identity.
        let original_data: Value = serde_json::from_str(&read(&path).unwrap()).unwrap();
        let source = original_data["reviewed"]["inline_mm"][0]["source"]["symbol_sha256"].clone();
        let source_index = original_data["entries"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["sha256"] == source)
            .unwrap();
        let other_index = if source_index == 0 { 1 } else { 0 };
        let mut duplicate = original_data.clone();
        duplicate["entries"][other_index]["sha256"] = source;
        assert!(
            load(&duplicate.to_string()).is_err(),
            "duplicate accepted source"
        );
        let mut shifted = original_data.clone();
        shifted["entries"][source_index]["ports"][0]["at"][0] = json!(999.);
        assert!(
            load(&shifted.to_string()).is_err(),
            "shifted point accepted"
        );
        let mut swapped = original_data.clone();
        swapped["entries"][source_index]["geometry"][0]["from"][0] = json!(777.);
        assert!(
            load(&swapped.to_string()).is_err(),
            "replaced outline accepted"
        );
        let mut wrong_view = original_data.clone();
        wrong_view["entries"][source_index]["port_sheet"] = json!(404);
        assert!(
            load(&wrong_view.to_string()).is_err(),
            "wrong connection view accepted"
        );
        let mut wrong_type = original_data.clone();
        wrong_type["reviewed"]["symbol_type_map"][0]["types"] = json!(["EQUIPMENT"]);
        assert!(
            load(&wrong_type.to_string()).is_err(),
            "wrong placement type accepted"
        );
        let mut wrong_scope = original_data.clone();
        wrong_scope["entries"][source_index]["error"] = json!("ambiguous");
        assert!(
            load(&wrong_scope.to_string()).is_err(),
            "pending reference accepted"
        );
        let mut tampered: Value = serde_json::from_str(&read(&path).unwrap()).unwrap();
        tampered["entries"][0]["path"] = json!("changed.sym");
        assert!(load(&tampered.to_string()).is_err());
        fs::write(installed(&root, &p.1.revision).unwrap(), b"bad").unwrap();
        assert!(resolve(&root).is_err());
    }
}

#[cfg(test)]
#[path = "engineering/valve_tests.rs"]
pub(crate) mod valve_tests;
