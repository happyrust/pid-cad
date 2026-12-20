//! Only a unique, reciprocal, revision-checked manual binding may bridge two authored sheets.
use super::*;
use crate::pid::{
    graph_data,
    topology::{handle_text, ConnectorRecord, ROLE_SIGNAL_LINE},
};
use document::{Document, EntityType, Handle};
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Target {
    id: String,
    number: String,
    revision: String,
    unit: String,
    handle: String,
}

fn id(doc: &Document) -> Option<String> {
    graph_data::load(doc, "PID_E01_SHEET")?
        .first()?
        .as_str()
        .map(str::to_owned)
}

pub(super) fn initialize(doc: &mut Document) {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_ok() {
        let value = format!("{:032x}", u128::from_le_bytes(bytes));
        graph_data::store(doc, "PID_E01_SHEET", &[serde_json::Value::String(value)]);
    }
}

pub(in crate::app) fn standard(app: &OpenCADStudio, i: usize) -> bool {
    app.tabs
        .get(i)
        .is_some_and(|t| !t.is_start && id(&t.scene.document).is_some())
}

fn key(app: &OpenCADStudio, i: usize, h: Handle) -> Option<Target> {
    let doc = &app.tabs.get(i)?.scene.document;
    let t = super::super::review::read_title_block_override(doc);
    if t.drawing_number.is_empty() {
        return None;
    }
    Some(Target {
        id: id(doc)?,
        number: t.drawing_number,
        revision: t.revision,
        unit: t.unit_code,
        handle: handle_text(h),
    })
}

fn unique(app: &OpenCADStudio, number: &str) -> Option<usize> {
    let mut hits = app.tabs.iter().enumerate().filter(|(_, tab)| {
        !tab.is_start
            && super::super::review::read_title_block_override(&tab.scene.document)
                .drawing_number
                .trim()
                .eq_ignore_ascii_case(number.trim())
    });
    let first = hits.next()?.0;
    hits.next().is_none().then_some(first)
}

fn valid_pair(a: &ConnectorRecord, b: &ConnectorRecord) -> bool {
    let (Some(ka), Some(kb)) = (a.kind_of(), b.kind_of()) else {
        return false;
    };
    ka.host_role() == kb.host_role()
        && ka.is_inflow() != kb.is_inflow()
        && !a.line_tag.trim().is_empty()
        && a.line_tag == b.line_tag
}

fn record(app: &OpenCADStudio, i: usize, h: Handle) -> Option<ConnectorRecord> {
    let d = &app.tabs.get(i)?.scene.document;
    let table = TopologyTable::load(d);
    let r = table.connector_by_handle(h)?.clone();
    let a = PidAuthor::load(d, h)?;
    if a.topology != r.kind_of()?.role() || a.type_code != r.kind_of()?.type_code() {
        return None;
    }
    let host = parse_handle(&a.owner)?;
    let line = d.get_entity(host)?;
    let EntityType::Line(line) = line else {
        return None;
    };
    let EntityType::Circle(marker) = d.get_entity(h)? else {
        return None;
    };
    let at_endpoint = [line.start, line.end]
        .iter()
        .any(|p| (p.x - marker.center.x).abs() < 1e-6 && (p.y - marker.center.y).abs() < 1e-6);
    if !at_endpoint {
        return None;
    }
    if r.kind_of()?.host_role() == ROLE_SIGNAL_LINE {
        let parent = PidAuthor::load(d, host)?;
        if parent.topology != ROLE_SIGNAL_LINE || parent.tag != r.line_tag {
            return None;
        }
    } else {
        let seg = table.segment_by_handle(host)?;
        let run = table.pipe_runs.iter().find(|run| run.tag == seg.run_tag)?;
        if run.line_tag != r.line_tag || !run.segments.contains(&seg.handle) {
            return None;
        }
    }
    Some(r)
}

fn decode(text: &str) -> Option<Target> {
    serde_json::from_str(text.strip_prefix("e01:")?).ok()
}

pub(in crate::app) fn peer(app: &OpenCADStudio, i: usize, h: Handle) -> Option<(usize, Handle)> {
    let me = key(app, i, h)?;
    let a = record(app, i, h)?;
    let dest = decode(a.peer.as_deref()?)?;
    if me.unit != dest.unit || me.id == dest.id || unique(app, &me.number) != Some(i) {
        return None;
    }
    let j = unique(app, &dest.number)?;
    let other = parse_handle(&dest.handle)?;
    let b = record(app, j, other)?;
    if !valid_pair(&a, &b) || key(app, j, other)? != dest || decode(b.peer.as_deref()?)? != me {
        return None;
    }
    Some((j, other))
}

fn put(app: &mut OpenCADStudio, i: usize, h: Handle, target: Option<&Target>) {
    let tab = &mut app.tabs[i];
    let d = &mut tab.scene.document;
    let mut table = TopologyTable::load(d);
    let r = table
        .connector_by_handle_mut(h)
        .expect("verified connector");
    r.peer = target.map(|t| format!("e01:{}", serde_json::to_string(t).expect("strings")));
    r.peer_drawing = target.map(|t| t.number.clone());
    r.downstream = target.map(|_| r.line_tag.clone());
    if let Some(mut a) = PidAuthor::load(d, h) {
        a.connector_peer = r.peer.clone().unwrap_or_default();
        a.store(d, h);
    }
    table.store(d);
    tab.dirty = true;
    tab.scene.bump_geometry();
}

pub(in crate::app) fn requested_target(
    app: &OpenCADStudio,
    i: usize,
    h: Handle,
    peer: &str,
) -> Result<String, &'static str> {
    let (id, other) = crate::pid::topology::parse_peer(peer).ok_or("请指定对端图纸和连接符。")?;
    let j = app
        .tabs
        .iter()
        .position(|t| !t.is_start && t.id == id)
        .ok_or("对端图纸未打开。")?;
    let mine = record(app, i, h).ok_or("本图连接符无效。")?;
    let theirs = record(app, j, other).ok_or("对端连接符无效。")?;
    if !valid_pair(&mine, &theirs) {
        return Err("对端方向、线号或类型不匹配。");
    }
    key(app, j, other)
        .map(|k| k.number)
        .ok_or("请先填写对端图号。")
}

pub(in crate::app) fn bind(
    app: &mut OpenCADStudio,
    h: Handle,
    number: &str,
) -> Result<(), &'static str> {
    let i = app.active_tab;
    let number = number.trim();
    if !writable(app) || app.tabs[i].scene.is_layer_locked(h) {
        return Err("图纸只读，无法改绑");
    }
    let a = record(app, i, h).ok_or("请先将连接符放在有效的端点上")?;
    if number.is_empty() {
        if a.peer.is_none() {
            return Ok(());
        }
        // Clearing one declaration invalidates both routes. The opposite declaration
        // remains a pending target so undo can recover it without editing another tab.
        app.push_undo_snapshot(i, "断开页间连接");
        put(app, i, h, None);
        return Ok(());
    }
    let mine = key(app, i, h).ok_or("请先填写本图图号")?;
    if unique(app, &mine.number) != Some(i) {
        return Err("本图存在同号多版，待核");
    }
    let j = unique(app, number)
        .filter(|j| *j != i)
        .ok_or("对端未打开、图号重复或指向本图，待核")?;
    let other = &app.tabs[j];
    let table = TopologyTable::load(&other.scene.document);
    let mut candidates = table
        .connectors
        .iter()
        .filter(|r| valid_pair(&a, r))
        .filter_map(|r| parse_handle(&r.handle))
        .filter(|b| record(app, j, *b).is_some());
    let b = candidates
        .next()
        .ok_or("找不到同线号且方向互补的对端，待核")?;
    if candidates.next().is_some() || other.scene.is_layer_locked(b) || {
        #[cfg(not(target_arch = "wasm32"))]
        {
            other.edit_lock_conflict
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    } {
        return Err("对端有多个候选或不可写，待核");
    }
    if peer(app, i, h) == Some((j, b)) {
        return Ok(());
    }
    if peer(app, j, b).is_some() {
        return Err("对端已被占用，待核");
    }
    let dest = key(app, j, b).ok_or("对端缺少图签身份，待核")?;
    if dest.unit != mine.unit || dest.id == mine.id {
        return Err("图纸身份或工段冲突，待核");
    }

    app.push_undo_snapshot(j, "接收页间连接");
    put(app, j, b, Some(&mine));
    app.push_undo_snapshot(i, "确认页间连接");
    put(app, i, h, Some(&dest));
    Ok(())
}

pub(in crate::app) fn focus(app: &mut OpenCADStudio, tab: u64, h: Handle) {
    let Some(i) = app
        .tabs
        .iter()
        .position(|t| t.id == tab && !t.is_start && t.scene.document.get_entity(h).is_some())
    else {
        return;
    };
    if app.active_tab != i {
        let _ = app.update(AppMessage::TabSwitch(i));
    }
    if app.active_tab != i {
        return;
    }
    let target = &mut app.tabs[i];
    let scene = &mut target.scene;
    scene.deselect_all();
    scene.select_entities(&[h]);
    // Trace navigation is temporary. A subsequent manual view change still
    // advances the camera generation and is persisted by the normal tick.
    if scene.zoom_to_entities(&[h]) && scene.active_viewport.is_none() {
        target.last_synced_camera_gen = scene.camera_generation;
    }
    app.refresh_properties();
}

#[derive(Clone, Debug)]
pub(in crate::app) struct Step {
    pub tab: u64,
    pub handle: Handle,
    pub label: String,
}

pub(in crate::app) fn trace(app: &OpenCADStudio) -> Vec<Step> {
    let i = app.active_tab;
    let Some(&start) = app.tabs[i].scene.selected_handles_in_order().first() else {
        return vec![];
    };
    if !standard(app, i) {
        use crate::io::pid_convert::{opc::OpcSheetInput, trace::trace_subnet_from_handles};
        let input = [OpcSheetInput {
            tab_index: i,
            fallback_name: app.tabs[i].tab_title.as_str(),
            document: &app.tabs[i].scene.document,
        }];
        return trace_subnet_from_handles(i, &[start], false, &input)
            .ok()
            .map(|r| {
                r.path_steps
                    .into_iter()
                    .filter_map(|s| {
                        Some(Step {
                            tab: app.tabs[i].id,
                            handle: parse_handle(&s.primary_handle_hex)?,
                            label: s.tag_or_label.unwrap_or_else(|| "管段".into()),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
    let mut queue = VecDeque::from([(i, start)]);
    let mut seen = BTreeSet::new();
    let mut steps = vec![];
    let tables: Vec<_> = app
        .tabs
        .iter()
        .map(|t| TopologyTable::load(&t.scene.document))
        .collect();
    while let Some((idx, h)) = queue.pop_front() {
        if !seen.insert((idx, h.value())) {
            continue;
        }
        let d = &app.tabs[idx].scene.document;
        let table = &tables[idx];
        let Some(author) = PidAuthor::load(d, h) else {
            continue;
        };
        let mut label = author.tag.clone();
        let mut add = |s: &str| {
            if let Some(other) = parse_handle(s) {
                queue.push_back((idx, other))
            }
        };
        if let Some(seg) = table.segment_by_handle(h) {
            label = seg.run_tag.clone();
            for end in [&seg.start, &seg.end] {
                if let Some((fit, port)) = end.peer.as_deref().and_then(|s| s.split_once(':')) {
                    if table.fittings.iter().any(|f| {
                        f.handle == fit
                            && f.ports.get(port).and_then(Option::as_ref) == Some(&seg.handle)
                    }) {
                        add(fit)
                    }
                }
            }
            for s in &table.pipe_segments {
                if s.handle == seg.handle {
                    continue;
                }
                let same = table.pipe_runs.iter().any(|r| {
                    r.tag == s.run_tag
                        && table
                            .pipe_runs
                            .iter()
                            .any(|v| v.tag == seg.run_tag && v.line_tag == r.line_tag)
                });
                if !same {
                    continue;
                }
                let touches =
                    |a: &crate::pid::topology::PipeSegmentRecord,
                     b: &crate::pid::topology::PipeSegmentRecord| {
                        let dx = b.end.point[0] - b.start.point[0];
                        let dy = b.end.point[1] - b.start.point[1];
                        [&a.start, &a.end].iter().any(|e| {
                            let x = e.point[0] - b.start.point[0];
                            let y = e.point[1] - b.start.point[1];
                            e.peer.is_none()
                                && (x * dy - y * dx).abs() <= 1e-7
                                && (0.0..=dx * dx + dy * dy).contains(&(x * dx + y * dy))
                        })
                    };
                if touches(s, seg) || touches(seg, s) {
                    add(&s.handle)
                }
            }
        }
        for f in &table.fittings {
            if parse_handle(&f.handle) == Some(h) {
                for (name, s) in &f.ports {
                    if let Some(s) = s {
                        let addr = format!("{}:{name}", f.handle);
                        if table.pipe_segments.iter().any(|v| {
                            &v.handle == s
                                && [&v.start, &v.end]
                                    .iter()
                                    .any(|end| end.peer.as_ref() == Some(&addr))
                        }) {
                            add(s)
                        }
                    }
                }
            }
        }
        for c in &table.connectors {
            if let Some(ch) = parse_handle(&c.handle) {
                if PidAuthor::load(d, ch).is_some_and(|a| parse_handle(&a.owner) == Some(h))
                    && record(app, idx, ch).is_some()
                {
                    add(&c.handle)
                }
            }
        }
        if let Some(c) = table.connector_by_handle(h) {
            label = format!(
                "{} · {}",
                super::super::review::read_title_block_override(d).drawing_number,
                c.line_tag
            );
            if record(app, idx, h).is_some() {
                add(&author.owner);
            }
            if let Some(other) = peer(app, idx, h) {
                queue.push_back(other);
            }
        }
        if label.is_empty() {
            label = "管段".into()
        }
        steps.push(Step {
            tab: app.tabs[idx].id,
            handle: h,
            label,
        });
    }
    if steps.len() < 2 {
        steps.clear()
    }
    steps
}

pub(in crate::app) fn conflict(app: &OpenCADStudio, i: usize) -> Option<String> {
    let tab = app.tabs.get(i)?;
    if !standard(app, i) {
        return None;
    }
    let doc = &tab.scene.document;
    if let Err(err) = crate::pid::propagate::gate_save(doc) {
        return Some(err.to_string());
    }
    if let Err(err) = crate::pid::drc::gate_save(doc, tab.current_path.as_deref()) {
        return Some(err.to_string());
    }
    let table = TopologyTable::load(doc);
    for c in &table.connectors {
        let Some(h) = parse_handle(&c.handle) else {
            return Some("页间连接符身份无效，请重新绑定".into());
        };
        if record(app, i, h).is_none() {
            return Some(format!("连接符 {} 的宿主已变更，请重新绑定", c.line_tag));
        }
        if c.peer.is_some()
            && c.peer_drawing.as_deref().is_some_and(|number| {
                app.tabs.iter().any(|t| {
                    !t.is_start
                        && t.id != tab.id
                        && super::super::review::read_title_block_override(&t.scene.document)
                            .drawing_number
                            .eq_ignore_ascii_case(number)
                })
            })
            && peer(app, i, h).is_none()
        {
            return Some(format!(
                "页间连接 {} 的图号、版次、方向或线号冲突，请核对或断开",
                c.line_tag
            ));
        }
    }
    None
}
