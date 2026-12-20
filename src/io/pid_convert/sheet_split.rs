//! Split model space by physical frames. Never mutate the source document.
//! A frame is a candidate, not permission to connect two sheets.
use super::sheet_layout::{block_texts, insert_box, Rect};
use document::{Document, DwgWriter, DxfWriter, EntityType};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetKind {
    Process,
    Legend,
    Balance,
    Principle,
    Flow,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sheet {
    pub bounds: Option<Rect>,
    pub layout: String,
    pub title: String,
    pub number: Option<String>,
    pub revision: Option<String>,
    pub kind: SheetKind,
    pub handles: Vec<u64>,
    pub crossing: Vec<u64>,
    pub shared: Vec<u64>,
    pub duplicate: bool,
    pub overlapping: bool,
    pub suspect_text: Vec<u64>,
    pub frame_handles: Vec<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SheetPlan {
    pub sheets: Vec<Sheet>,
    pub outside: Vec<u64>,
    pub unlocated: Vec<u64>,
    pub paper_space: Vec<(String, usize)>,
    pub external_blocks: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreparedSet {
    pub paths: Vec<PathBuf>,
    pub manifest: PathBuf,
    pub warnings: usize,
    pub excluded: usize,
    pub labels: BTreeMap<PathBuf, String>,
    pub sources: Vec<(PathBuf, String)>,
    pub snapshots: BTreeMap<PathBuf, String>,
    // A preview may finish before its cancellation reaches the UI. Keep its
    // rollback guard alive across queued messages, clones and dropped tasks.
    #[serde(skip)]
    pending: Option<std::sync::Arc<PendingSplit>>,
}

#[derive(Clone, Debug)]
struct Frame {
    rect: Rect,
    ids: Vec<u64>,
    block: bool,
    merged: bool,
}
impl Frame {
    fn new(rect: Rect, id: u64, block: bool) -> Self {
        Self {
            rect,
            ids: vec![id],
            block,
            merged: false,
        }
    }
}
fn dimensions(b: Rect) -> (f64, f64) {
    (b.2 - b.0, b.3 - b.1)
}
fn area(b: Rect) -> f64 {
    let (w, h) = dimensions(b);
    w.max(0.) * h.max(0.)
}
fn overlap(a: Rect, b: Rect) -> f64 {
    area((a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3)))
}
fn point(b: Rect) -> (f64, f64) {
    ((b.0 + b.2) / 2., (b.1 + b.3) / 2.)
}
fn inside(b: Rect, p: (f64, f64)) -> bool {
    let e = (b.3 - b.1) * 0.00025;
    p.0 >= b.0 - e && p.0 <= b.2 + e && p.1 >= b.1 - e && p.1 <= b.3 + e
}
fn plausible(b: Rect) -> bool {
    let (w, h) = dimensions(b);
    w.is_finite() && h.is_finite() && w.min(h) >= 250. && w.max(h) / w.min(h) <= 3.6
}
fn bounds(entity: &EntityType) -> Option<Rect> {
    let pos = match entity {
        EntityType::Insert(e) => Some(e.insert_point),
        EntityType::Text(e) => Some(
            e.alignment_point
                .filter(|p| {
                    (p.x != 0. || p.y != 0.)
                        && (e.horizontal_alignment
                            != document::entities::TextHorizontalAlignment::Left
                            || e.vertical_alignment
                                != document::entities::TextVerticalAlignment::Baseline)
                })
                .unwrap_or(e.insertion_point),
        ),
        EntityType::MText(e) => Some(e.insertion_point),
        _ => None,
    };
    let b = if let Some(p) = pos {
        (p.x, p.y, p.x, p.y)
    } else {
        let b = entity.as_entity().bounding_box();
        (b.min.x, b.min.y, b.max.x, b.max.y)
    };
    [b.0, b.1, b.2, b.3]
        .iter()
        .all(|v| v.is_finite() && v.abs() < 1e12)
        .then_some(b)
}
fn label(e: &EntityType) -> Option<(&str, (f64, f64))> {
    let t = match e {
        EntityType::Text(t) => &t.value,
        EntityType::MText(t) => &t.value,
        _ => return None,
    };
    if t.trim().is_empty() {
        None
    } else {
        Some((t.trim(), point(bounds(e)?)))
    }
}
fn line_frames(lines: &[(u64, Rect)]) -> Vec<Frame> {
    let (h, v): (Vec<_>, Vec<_>) = lines
        .iter()
        .filter(|(_, b)| {
            let (w, h) = dimensions(*b);
            w.max(h) >= 250. && w.min(h) < 0.05
        })
        .partition(|(_, b)| b.2 - b.0 > 1.);
    let mut out = Vec::new();
    for (i, &&(aid, a)) in h.iter().enumerate() {
        for &&(bid, b) in &h[i + 1..] {
            if (a.0 - b.0).abs() > 0.1 || (a.2 - b.2).abs() > 0.1 {
                continue;
            }
            let rect = (a.0, a.1.min(b.1), a.2, a.1.max(b.1));
            if !plausible(rect) {
                continue;
            }
            let side = |x: f64| {
                v.iter()
                    .find(|(_, r)| {
                        (r.0 - x).abs() < 0.1
                            && (r.1 - rect.1).abs() < 0.1
                            && (r.3 - rect.3).abs() < 0.1
                    })
                    .map(|t| t.0)
            };
            if let (Some(left), Some(right)) = (side(rect.0), side(rect.2)) {
                out.push(Frame {
                    rect,
                    ids: vec![aid, bid, left, right],
                    block: false,
                    merged: false,
                });
            }
        }
    }
    out
}

/// A composite project label can carry a revision suffix. A bare DWG
/// identifier is kept intact, including its last component.
pub(super) fn project_number(s: &str) -> Option<(String, Option<String>)> {
    let raw = s.trim().to_uppercase();
    let (project, number) = raw.split_once("-DWG-")?;
    if project.is_empty()
        || !project
            .chars()
            .all(|c| c.is_alphanumeric() || "._-/".contains(c))
        || !number
            .chars()
            .all(|c| c.is_alphanumeric() || "._-".contains(c))
        || !number.contains('-')
        || !number.chars().any(|c| c.is_ascii_digit())
    {
        return None;
    }
    let (code, rev) = match number.rsplit_once('-') {
        Some((prefix, last))
            if prefix.contains('-')
                && last.len() == 1
                && last.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            (prefix, Some(last.to_owned()))
        }
        _ => (number, None),
    };
    Some((format!("DWG-{code}"), rev))
}
type Note = (u64, String, (f64, f64));
fn header(rect: Rect, notes: &[Note]) -> (Option<String>, Option<String>, String, SheetKind) {
    let (w, h) = dimensions(rect);
    let mut ids = BTreeSet::new();
    let mut titles = Vec::new();
    let mut bare = BTreeSet::new();
    let mut caption = false;
    let mut legend = false;
    for (_, s, p) in notes {
        if inside(rect, *p) && (s.contains("图例代号") || s.contains("常见仪表图例")) {
            legend = true;
        }
        let dx = (rect.2 - p.0) / w;
        let dy = (p.1 - rect.1) / h;
        if !(-0.01..=0.4).contains(&dx) || !(-0.01..=0.21).contains(&dy) {
            continue;
        }
        if let Some(id) = project_number(s) {
            ids.insert(id);
        }
        if let Some(n) = s.trim().strip_prefix("DWG-") {
            if n.contains('-')
                && !n.contains('/')
                && n.chars().all(|c| c.is_alphanumeric() || "._-".contains(c))
            {
                bare.insert(s.trim().to_uppercase());
            }
        }
        if matches!(
            s.trim(),
            "图号" | "文件号" | "图纸编号" | "DRAWING NO" | "CADD号"
        ) {
            caption = true
        }
        if s.contains("流程图")
            || s.contains("物料平衡")
            || s.contains("图例")
            || s.contains("P&ID")
            || s.contains("系统图")
        {
            titles.push(s.as_str())
        }
    }
    let title = titles
        .iter()
        .max_by_key(|t| t.len())
        .copied()
        .unwrap_or_default()
        .to_owned();
    let kind = if title.contains("物料平衡") {
        SheetKind::Balance
    } else if title.contains("图例") || (legend && title.is_empty()) {
        SheetKind::Legend
    } else if title.contains("原理") {
        SheetKind::Principle
    } else if title.contains("自控") || title.contains("P&ID") {
        SheetKind::Process
    } else if title.contains("流程图") {
        SheetKind::Flow
    } else {
        SheetKind::Unknown
    };
    let (number, revision) = if ids.len() == 1 {
        let (n, r) = ids.pop_first().unwrap();
        (Some(n), r)
    } else if ids.is_empty() && bare.len() == 1 && caption {
        (bare.pop_first(), None)
    } else {
        (None, None)
    };
    (number, revision, title, kind)
}
fn frame_rect(poly: &document::entities::LwPolyline) -> Option<Rect> {
    if !(4..=6).contains(&poly.vertices.len()) || poly.vertices.iter().any(|v| v.bulge.abs() > 1e-8)
    {
        return None;
    }
    let points: Vec<_> = poly
        .vertices
        .iter()
        .map(|v| (v.location.x, v.location.y))
        .collect();
    border_corners(&points)
}

// Legacy drawings can repeat the first vertex instead of repeating it
// at the end. A candidate must still traverse all four corners in order.
fn border_corners(points: &[(f64, f64)]) -> Option<Rect> {
    let mut r = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for &(x, y) in points {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        r.0 = r.0.min(x);
        r.1 = r.1.min(y);
        r.2 = r.2.max(x);
        r.3 = r.3.max(y);
    }
    if area(r) <= 0.0 {
        return None;
    }
    let slack = 0.002 * (r.3 - r.1).min(r.2 - r.0);
    let corners = [(r.0, r.1), (r.2, r.1), (r.2, r.3), (r.0, r.3)];
    let mut ids = points
        .iter()
        .map(|&(u, v)| {
            corners
                .iter()
                .position(|&(x, y)| (u - x).hypot(v - y) <= slack)
        })
        .collect::<Option<Vec<_>>>()?;
    ids.dedup();
    if ids.len() == 5 && ids.first() == ids.last() {
        ids.pop();
    }
    if ids.len() != 4
        || ids.iter().copied().collect::<BTreeSet<_>>().len() != 4
        || ids
            .windows(2)
            .any(|v| !matches!(v[0].abs_diff(v[1]), 1 | 3))
    {
        return None;
    }
    Some(r)
}
fn near_standard(r: Rect) -> bool {
    let (w, h) = dimensions(r);
    [297., 420., 594., 841., 1189.]
        .iter()
        .any(|s: &f64| (w.min(h) - *s).abs() <= *s * 0.025)
}
pub fn analyze(doc: &Document) -> SheetPlan {
    let mut frames = Vec::new();
    let mut lines = Vec::new();
    let mut entities = Vec::new();
    let mut notes = Vec::new();
    for e in doc.model_space_entities() {
        let id = e.common().handle.value();
        let mut b = bounds(e);
        if let Some((s, p)) = label(e) {
            notes.push((id, s.to_owned(), p))
        }
        match e {
            EntityType::LwPolyline(pl) => {
                if let Some(rect) = frame_rect(pl).filter(|r| plausible(*r)) {
                    frames.push(Frame::new(rect, id, false))
                }
            }
            EntityType::Line(_) => {
                if let Some(r) = b {
                    lines.push((id, r))
                }
            }
            EntityType::Insert(i) => {
                let name = i.block_name.to_uppercase();
                if ["图框", "FRAME", "BORDER", "TITLEBLOCK"]
                    .iter()
                    .any(|keyword| name.contains(keyword))
                {
                    if let Some(rect) = insert_box(doc, i, 0).filter(|r| plausible(*r)) {
                        frames.push(Frame::new(rect, id, true));
                        b = Some(rect)
                    }
                }
            }
            _ => {}
        }
        entities.push((id, b));
    }
    let blocks = block_texts(doc);
    for bt in &blocks {
        if bt.shown {
            if let Some((s, p)) = label(&bt.entity) {
                notes.push((bt.within, s.to_owned(), p))
            }
        }
    }
    frames.extend(line_frames(&lines));
    let mut raw = Vec::new();
    for f in frames {
        let (code, _, title, kind) = header(f.rect, &notes);
        let signature = code.is_some() || !title.is_empty() || kind == SheetKind::Legend;
        if f.block || signature || near_standard(f.rect) {
            raw.push((f, signature));
        }
    }
    // Leave the physical border in place of its inner margin. Reject larger
    // work areas enclosing independent, numbered sheets.
    let mut frames: Vec<_> = raw
        .iter()
        .filter_map(|(f, _)| {
            if f.block {
                return Some(f.clone());
            }
            if raw.iter().any(|(g, sig)| {
                *sig && near_standard(g.rect)
                    && area(g.rect) < area(f.rect) * 0.82
                    && overlap(f.rect, g.rect) > 0.985 * area(g.rect)
            }) {
                return None;
            }
            Some(f.clone())
        })
        .collect();
    frames.sort_by(|a, b| area(b.rect).total_cmp(&area(a.rect)));
    let mut found: Vec<Frame> = Vec::new();
    for f in frames {
        if found
            .iter()
            .any(|g| overlap(g.rect, f.rect) >= area(f.rect) * 0.93)
        {
            continue;
        }
        found.push(f);
    }
    let mut merged: Vec<Frame> = Vec::new();
    for f in found {
        let r = f.rect;
        if let Some(prev) = merged.iter_mut().find(|g| {
            let b = g.rect;
            let fraction = overlap(r, b) / area(r);
            (0.30..0.80).contains(&fraction)
                && (r.1 - b.1).abs() < 0.5
                && (r.3 - b.3).abs() < 0.5
                && (dimensions(r).0 - dimensions(b).0).abs() < 0.5
                && (header(r, &notes).0.is_none() || header(b, &notes).0.is_none())
        }) {
            prev.rect.0 = prev.rect.0.min(r.0);
            prev.rect.2 = prev.rect.2.max(r.2);
            prev.ids.extend(f.ids);
            prev.merged = true;
        } else {
            merged.push(f)
        }
    }
    let mut found = merged;
    found.retain(|f| {
        let (code, _, title, kind) = header(f.rect, &notes);
        f.block || code.is_some() || !title.is_empty() || kind == SheetKind::Legend
    });
    let external_blocks: Vec<_> = doc
        .block_records
        .iter()
        .filter(|r| r.flags.is_xref || !r.xref_path.is_empty())
        .map(|r| r.name.clone())
        .collect();
    let paper_space = doc
        .block_records
        .iter()
        .filter(|r| r.name.to_ascii_lowercase().starts_with("*paper_space"))
        .map(|r| (r.name.clone(), r.entity_handles.len()))
        .collect();
    let mut sheets = Vec::new();
    if found.is_empty() {
        sheets.push(Sheet {
            bounds: None,
            layout: "Model".into(),
            title: String::new(),
            number: None,
            revision: None,
            kind: SheetKind::Unknown,
            handles: entities.iter().map(|e| e.0).collect(),
            crossing: vec![],
            shared: vec![],
            duplicate: false,
            overlapping: false,
            suspect_text: vec![],
            frame_handles: vec![],
        });
        return SheetPlan {
            sheets,
            outside: vec![],
            unlocated: vec![],
            paper_space,
            external_blocks,
        };
    }
    found.sort_by(|a, b| {
        let row = |r: Rect| (r.1 / (if r.3 - r.1 > 10000. { 25000. } else { 100. })).round();
        row(b.rect)
            .total_cmp(&row(a.rect))
            .then_with(|| a.rect.0.total_cmp(&b.rect.0))
    });
    for f in &found {
        let (number, revision, title, kind) = header(f.rect, &notes);
        let suspect_text = notes
            .iter()
            .filter(|(_, s, p)| {
                inside(f.rect, *p)
                    && s.chars()
                        .any(|c| matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{fffd}'))
            })
            .map(|n| n.0)
            .collect();
        sheets.push(Sheet {
            bounds: Some(f.rect),
            layout: "Model".into(),
            title,
            number,
            revision,
            kind,
            handles: Vec::new(),
            crossing: vec![],
            shared: vec![],
            duplicate: false,
            overlapping: f.merged
                || found
                    .iter()
                    .any(|g| g.ids != f.ids && overlap(g.rect, f.rect) > 0.001 * area(f.rect)),
            suspect_text,
            frame_handles: f.ids.clone(),
        });
    }
    let mut numbers = BTreeMap::new();
    for sheet in &sheets {
        if let Some(n) = &sheet.number {
            *numbers.entry(n.clone()).or_insert(0usize) += 1
        }
    }
    for s in &mut sheets {
        s.duplicate = s.number.as_ref().is_some_and(|n| numbers[n] > 1)
    }
    let mut outside = Vec::new();
    let mut unlocated = Vec::new();
    for (id, b) in entities {
        let Some(b) = b else {
            unlocated.push(id);
            outside.push(id);
            continue;
        };
        let mut matched = Vec::new();
        for (i, (s, f)) in sheets.iter_mut().zip(&found).enumerate() {
            let rect = f.rect;
            if f.ids.contains(&id) || inside(rect, point(b)) {
                s.handles.push(id);
                matched.push(i);
            }
            if !(inside(rect, (b.0, b.1)) && inside(rect, (b.2, b.3)))
                && (inside(rect, point(b)) || inside(rect, (b.0, b.1)) || inside(rect, (b.2, b.3)))
            {
                s.crossing.push(id);
            }
        }
        if matched.is_empty() {
            outside.push(id)
        }
        if matched.len() > 1 {
            for i in matched {
                sheets[i].shared.push(id)
            }
        }
    }
    SheetPlan {
        sheets,
        outside,
        unlocated,
        paper_space,
        external_blocks,
    }
}

pub fn extract(doc: &Document, sheet: &Sheet) -> Result<Document, String> {
    let mut out = doc.clone();
    let ids: BTreeSet<_> = sheet.handles.iter().copied().collect();
    let mut count = 0;
    for e in doc.model_space_entities() {
        let handle = e.common().handle;
        if ids.contains(&handle.value()) {
            count += 1;
        } else {
            out.remove_entity_arc(handle);
        }
    }
    if count != ids.len() || count == 0 {
        return Err("图幅实体清单与来源不符".into());
    }
    let record = out
        .block_records
        .get_mut("*Model_Space")
        .ok_or("模型空间不存在")?;
    record.entity_handles.retain(|h| ids.contains(&h.value()));
    Ok(out)
}

/// Track only files created by this attempt. A cancelled or failed split
/// must leave other files intact, including a concurrent writer's files.
#[derive(Debug)]
struct PendingSplit {
    folder: PathBuf,
    files: Vec<PathBuf>,
    complete: std::sync::atomic::AtomicBool,
}

impl Drop for PendingSplit {
    fn drop(&mut self) {
        if self.complete.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        for path in &self.files {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(self.folder.join("drawings"));
        let _ = fs::remove_dir(self.folder.join("derived"));
        let _ = fs::remove_dir(&self.folder);
    }
}

fn write_new(stage: &mut PendingSplit, p: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|e| e.to_string())?;
    stage.files.push(p.to_owned());
    f.write_all(bytes).map_err(|e| e.to_string())
}

/// Prepare immutable inputs in a newly created private workspace. The caller
/// owns its lifetime. Existing files and original CAD documents are never edited.
pub fn prepare(
    inputs: &[PathBuf],
    folder: &Path,
    process_only: bool,
    with_dxf: bool,
    check: impl Fn() -> Result<(), String>,
) -> Result<PreparedSet, String> {
    let mut set = prepare_pending(inputs, folder, process_only, with_dxf, check)?;
    set.accept();
    Ok(set)
}

pub(crate) fn prepare_pending(
    inputs: &[PathBuf],
    folder: &Path,
    process_only: bool,
    with_dxf: bool,
    check: impl Fn() -> Result<(), String>,
) -> Result<PreparedSet, String> {
    super::delivery::check_sheet_names(inputs)?;
    if inputs.is_empty() {
        return Err("请先选择图纸".into());
    }
    fs::create_dir(folder).map_err(|e| format!("分幅目录需为新目录：{e}"))?;
    let mut pending = PendingSplit {
        folder: folder.to_owned(),
        files: Vec::new(),
        complete: std::sync::atomic::AtomicBool::new(false),
    };
    let dir = folder.join("drawings");
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let twins = folder.join("derived");
    if with_dxf {
        fs::create_dir(&twins).map_err(|e| e.to_string())?;
    }
    let mut set = PreparedSet {
        paths: Vec::new(),
        manifest: folder.join("sheets.json"),
        warnings: 0,
        excluded: 0,
        labels: BTreeMap::new(),
        sources: Vec::new(),
        snapshots: BTreeMap::new(),
        pending: None,
    };
    let mut manifest = Vec::new();
    for src in inputs {
        check()?;
        let hash = crate::io::recovery::sha256_file(src)?;
        let doc = crate::io::load_file(src)?;
        let plan = analyze(&doc);
        let stem = super::delivery::sheet_stem(src)?;
        let mut entries = Vec::new();
        for (i, sheet) in plan.sheets.iter().enumerate() {
            check()?;
            let single = plan.sheets.len() == 1;
            let name = if single {
                stem.to_owned()
            } else {
                format!("{stem}-S{:03}", i + 1)
            };
            let warn = sheet.duplicate
                || sheet.overlapping
                || !sheet.crossing.is_empty()
                || !sheet.shared.is_empty()
                || sheet.number.is_none()
                || !sheet.suspect_text.is_empty();
            set.warnings += usize::from(warn);
            if process_only && sheet.kind != SheetKind::Process {
                set.excluded += 1;
                entries.push(serde_json::json!({"stem":name,"included":false,"sheet":sheet}));
                continue;
            }
            let extension = if sheet.bounds.is_none() && !with_dxf {
                src.extension().and_then(|x| x.to_str()).unwrap_or("dwg")
            } else {
                "dwg"
            };
            let path = dir.join(format!("{name}.{extension}"));
            let subset = if sheet.bounds.is_none() {
                None
            } else {
                Some(extract(&doc, sheet)?)
            };
            let current = subset.as_ref().unwrap_or(&doc);
            if subset.is_none() && !with_dxf {
                write_new(
                    &mut pending,
                    &path,
                    &fs::read(src).map_err(|e| e.to_string())?,
                )?;
            } else {
                write_new(
                    &mut pending,
                    &path,
                    &DwgWriter::write_to_vec(current).map_err(|e| e.to_string())?,
                )?;
            }
            check()?;
            let expected: BTreeSet<_> = current
                .model_space_entities()
                .map(|e| e.common().handle.value())
                .collect();
            let reloaded = crate::io::load_file(&path)?;
            let actual: BTreeSet<_> = reloaded
                .model_space_entities()
                .map(|e| e.common().handle.value())
                .collect();
            if expected != actual {
                return Err(format!("{name} 分幅后实体校验失败"));
            }
            let companion = if with_dxf {
                let path = twins.join(format!("{name}.dxf"));
                if path.exists() {
                    return Err("分幅副本已存在".into());
                }
                pending.files.push(path.clone());
                DxfWriter::new(current)
                    .write_to_file(&path)
                    .map_err(|e| e.to_string())?;
                Some(crate::io::recovery::sha256_file(&path)?)
            } else {
                None
            };
            let details = format!(
                "{} · {} 个实体{}",
                sheet.number.as_deref().unwrap_or("图号待核"),
                expected.len(),
                if warn {
                    " · 边界或图签待核"
                } else {
                    ""
                }
            );
            set.labels.insert(path.clone(), details);
            set.snapshots
                .insert(path.clone(), crate::io::recovery::sha256_file(&path)?);
            set.paths.push(path.clone());
            entries.push(serde_json::json!({"stem":name,"included":true,"sha256":crate::io::recovery::sha256_file(&path)?,"dxf_sha256":companion,"sheet":sheet}));
        }
        if hash != crate::io::recovery::sha256_file(src)? {
            return Err("分幅期间原图发生变化，请重新选择".into());
        }
        set.sources.push((src.clone(), hash.clone()));
        manifest.push(serde_json::json!({"source":src,"source_sha256":hash,"outside":plan.outside,"unlocated":plan.unlocated,"paper_space":plan.paper_space,"external_blocks":plan.external_blocks,"sheets":entries}));
    }
    check()?;
    super::delivery::check_sheet_names(&set.paths)?;
    set.verify_sources()?;
    check()?;
    let json=serde_json::to_vec_pretty(&serde_json::json!({"version":1,"sources":manifest,"excluded":set.excluded,"warnings":set.warnings})).map_err(|e|e.to_string())?;
    write_new(&mut pending, &set.manifest, &json)?;
    if set.paths.is_empty() {
        return Err("没有符合选择条件的工艺图，请取消工艺图筛选后重新预览".into());
    }
    check()?;
    set.pending = Some(std::sync::Arc::new(pending));
    Ok(set)
}

#[cfg(test)]
#[path = "sheet_split_tests.rs"]
mod tests;

pub fn inputs(input: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    super::export::collect_input_drawings(input, &mut files)?;
    Ok(files)
}

impl PreparedSet {
    pub(crate) fn accept(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending
                .complete
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }

    pub fn verify_sources(&self) -> Result<(), String> {
        for (source, snapshot) in self
            .sources
            .iter()
            .map(|(p, h)| (p, h))
            .chain(self.snapshots.iter())
        {
            if crate::io::recovery::sha256_file(source)? != *snapshot {
                return Err("分幅来源已经换版，请返回原图重新分幅。".into());
            }
        }
        Ok(())
    }
}

/// Restrict composite project numbers to the title region. A plain target
/// attached to an OPC must never become the current sheet's number.
pub(super) fn project_header(doc: &Document) -> Option<(String, Option<String>)> {
    let mut numbers = BTreeSet::new();
    let mut boxes = Vec::new();
    let mut notes = Vec::new();
    for e in doc.model_space_entities() {
        match e {
            EntityType::LwPolyline(pl) => {
                if let Some(r) = frame_rect(pl).filter(|v| plausible(*v)) {
                    boxes.push(r)
                }
            }
            EntityType::Insert(i) if i.block_name.contains("图框") => {
                if let Some(r) = insert_box(doc, i, 0) {
                    boxes.push(r)
                }
            }
            _ => {}
        }
        if let Some((v, p)) = label(e) {
            notes.push((e.common().handle.value(), v.to_owned(), p));
        }
    }
    let mut lines = Vec::new();
    for e in doc.model_space_entities() {
        if matches!(e, EntityType::Line(_)) {
            if let Some(b) = bounds(e) {
                lines.push((e.common().handle.value(), b))
            }
        }
    }
    boxes.extend(line_frames(&lines).into_iter().map(|f| f.rect));
    if notes.iter().all(|(_, v, _)| project_number(v).is_none()) {
        for t in block_texts(doc).into_iter().filter(|t| t.shown) {
            if let Some((v, p)) = label(&t.entity) {
                notes.push((t.within, v.to_owned(), p));
            }
        }
    }
    for (_, value, pos) in &notes {
        if let Some(number) = project_number(value) {
            if boxes.iter().any(|b| {
                let (w, h) = dimensions(*b);
                inside(*b, *pos) && pos.0 >= b.0 + w * 0.6 && pos.1 <= b.1 + h * 0.21
            }) {
                numbers.insert(number);
            }
        }
    }
    (numbers.len() == 1).then(|| numbers.pop_first().unwrap())
}
