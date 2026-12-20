//! E01 standard sheets use millimetres. The generic CAD template remains in metres.
use super::*;
use crate::modules::insert::xattach::{XAttachCommand, XrefAttachRequest, XrefPlacement};
use document::entities::UnderlayType;
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;
use iced::widget::column;
use std::path::Path;

pub(super) const FRAME: &str = "PID-FRAME";
pub(super) const REFERENCE: &str = "PID-REFERENCE";

#[derive(Debug, Default)]
pub(in crate::app::pid_shell) struct ReferenceDraft {
    pub(super) ticket: u64,
    pub(super) revision: String,
    pub(super) fields: [String; 4],
    pub(super) error: Option<String>,
}

impl ReferenceDraft {
    pub(super) fn reset(&mut self, revision: String) {
        self.ticket = self.ticket.wrapping_add(1);
        self.revision = revision;
        self.fields = [String::new(), "0".into(), "0".into(), "1".into()];
        self.error = None;
    }

    fn prepare(&self) -> Result<Reference, &'static str> {
        let [file, x, y, scale] = &self.fields;
        let number = |v: &str| {
            v.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or("请填写有效的坐标和比例")
        };
        let insertion = DVec3::new(number(x)?, number(y)?, 0.);
        let scale = number(scale)?;
        if scale <= 0. {
            return Err("参考底图比例必须大于零");
        }
        let path = Path::new(file.trim());
        if !path.is_absolute() || !path.is_file() {
            return Err("找不到底图，请选择本地 PDF 或 DXF 文件");
        }
        let path = path.to_str().ok_or("无法读取底图路径")?;
        match Path::new(path)
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("pdf") => {
                crate::scene::model::pdf_raster::page_size_inches(path, "1")
                    .filter(|(w, h)| *w > 0. && *h > 0.)
                    .ok_or("无法读取 PDF 首页")?;
                Ok(Reference::Pdf(path.to_owned(), insertion, scale * 25.4))
            }
            Some("dxf") => {
                let source =
                    crate::io::load_file(Path::new(path)).map_err(|_| "无法读取 DXF 底图")?;
                if source.model_space_entities().next().is_none() {
                    return Err("DXF 底图没有可显示的图元");
                }
                let units = source.header.insertion_units;
                let factor = if units == 0 {
                    1.
                } else {
                    crate::app::properties::insert_unit_scale(4, units).ok_or("不支持该底图单位")?
                };
                let request = XrefAttachRequest {
                    path: path.to_owned(),
                    overlay: true,
                    path_type: crate::io::xref_model::Pathtype::Full,
                };
                let placement = XrefPlacement {
                    insert: Some(insertion),
                    scale: Some([scale * factor; 3]),
                    rotation: Some(0.),
                };
                let entity = XAttachCommand::new(request.clone(), placement, "XATTACH")
                    .immediate()
                    .ok_or("底图放置参数无效")?;
                Ok(Reference::Dxf(request, Box::new(entity)))
            }
            _ => Err("仅支持 PDF 或 DXF 参考底图"),
        }
    }
}

enum Reference {
    Pdf(String, DVec3, f64),
    Dxf(XrefAttachRequest, Box<EntityType>),
}

pub(in crate::app::pid_shell) fn missing_reference(doc: &document::Document) -> bool {
    if doc.layers.get(REFERENCE).is_none() {
        return false;
    }
    doc.model_space_entities()
        .filter(|e| e.common().layer == REFERENCE)
        .any(|e| {
            let path = match e {
                EntityType::Insert(v) => doc
                    .block_records
                    .get(&v.block_name)
                    .map(|b| b.xref_path.as_str()),
                EntityType::Underlay(u) => {
                    crate::entities::underlay::definition(u, doc).map(|d| d.file_path.as_str())
                }
                _ => return false,
            };
            path.is_none_or(|p| !Path::new(p).is_file())
        })
}

fn lock_layer(scene: &mut crate::scene::Scene, name: &str) {
    scene.ensure_layer(name);
    if let Some(layer) = scene.document.layers.get_mut(name) {
        layer.flags.locked = true;
        layer.is_plottable = name != REFERENCE;
    }
}

impl Reference {
    fn attach(self, app: &mut OpenCADStudio, i: usize) {
        app.push_undo_snapshot(i, "挂载参考底图");
        let scene = &mut app.tabs[i].scene;
        let mut entity = match self {
            Self::Dxf(request, mut entity) => {
                let name =
                    crate::modules::insert::xattach::prepare_xref_definition(scene, &request, None);
                if let EntityType::Insert(insert) = &mut *entity {
                    insert.block_name = name;
                }
                *entity
            }
            Self::Pdf(path, insertion, scale) => {
                use crate::modules::insert::pdf_attach::{
                    ensure_underlay_definition, underlays_for_pages,
                };
                let kind = UnderlayType::Pdf;
                let (_, mut entity) =
                    underlays_for_pages(kind, &["1".into()], insertion, scale, 0.)
                        .pop()
                        .expect("one page");
                if let EntityType::Underlay(u) = &mut entity {
                    u.definition_handle =
                        ensure_underlay_definition(&mut scene.document, kind, &path, "1");
                }
                entity
            }
        };
        lock_layer(scene, REFERENCE);
        entity.common_mut().layer = REFERENCE.to_owned();
        scene.add_entity(entity);
    }
}

pub(super) fn pick(app: &mut OpenCADStudio) -> Task<AppMessage> {
    let draft = &mut app.pid_shell.editor.reference;
    draft.ticket = draft.ticket.wrapping_add(1);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let ticket = draft.ticket;
        Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .add_filter("PDF / DXF", &["pdf", "dxf"])
                    .pick_file()
                    .await
                    .map(|file| file.path().to_path_buf())
            },
            move |path| send(Message::ReferencePicked(ticket, path)),
        )
    }
    #[cfg(target_arch = "wasm32")]
    Task::none()
}

pub(super) fn fields(ed: &State, theme: PidTheme) -> Element<'_, AppMessage> {
    let draft = &ed.reference;
    let mut rows = column![].spacing(6);
    if ed.template_with_underlay {
        let field = |index: usize, hint: &'static str| {
            text_input(hint, &draft.fields[index])
                .size(12)
                .padding([6, 7])
                .style(move |g, s| super::super::style::input_style(theme, g, s))
                .on_input(move |v| send(Message::ReferenceValue(index, v)))
        };
        rows = rows
            .push(
                row![
                    field(0, "PDF 首页或 DXF 完整路径"),
                    super::super::style::action_button(
                        theme,
                        "选择底图",
                        None,
                        super::super::style::ButtonTone::Secondary,
                        Some(send(Message::PickReference))
                    )
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center),
            )
            .push(
                row![
                    text("X").size(12),
                    field(1, "毫米"),
                    text("Y").size(12),
                    field(2, "毫米"),
                    text("比例").size(12),
                    field(3, "1")
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center),
            )
            .push(text("坐标单位为毫米，无单位 DXF 按毫米挂载。").size(11));
    }
    if let Some(message) = &draft.error {
        rows = rows.push(
            text(message.as_str())
                .size(12)
                .color(ColorToken::Danger.color(theme)),
        );
    }
    rows.into()
}

fn frame(scene: &mut crate::scene::Scene, size: &str, margin: bool) {
    let (width, height) = match size {
        "A0" => (1189., 841.),
        "A2" => (594., 420.),
        "A3" => (420., 297.),
        _ => (841., 594.),
    };
    let header = &mut scene.document.header;
    header.insertion_units = 4;
    header.model_space_limits_min.x = 0.;
    header.model_space_limits_min.y = 0.;
    header.model_space_limits_max.x = width;
    header.model_space_limits_max.y = height;
    scene.sync_annotation_scale_from_header();
    for obj in scene.document.objects.values_mut() {
        if let document::objects::ObjectType::Layout(layout) = obj {
            layout.paper_width = width;
            layout.paper_height = height;
            layout.paper_size = size.into();
        }
    }
    lock_layer(scene, FRAME);
    let mut edges = vec![];
    for inset in [0., 10.].into_iter().take(if margin { 2 } else { 1 }) {
        let x = width - inset;
        let y = height - inset;
        for [(ax, ay), (bx, by)] in [
            [(inset, inset), (x, inset)],
            [(x, inset), (x, y)],
            [(x, y), (inset, y)],
            [(inset, y), (inset, inset)],
        ] {
            let mut edge = EntityType::Line(document::entities::Line::from_points(
                Vector3::new(ax, ay, 0.),
                Vector3::new(bx, by, 0.),
            ));
            edge.common_mut().layer = FRAME.into();
            edges.push(edge);
        }
    }
    let handles = scene.add_entities(edges);
    scene.zoom_to_entities(&handles);
}

pub(super) fn create(app: &mut OpenCADStudio) -> Task<AppMessage> {
    let ed = &mut app.pid_shell.editor;
    if !ed.template_modal_open {
        return Task::none();
    }
    let size = ed.template_size;
    if !matches!(size, "A0" | "A1" | "A2" | "A3") {
        ed.reference.error = Some("请选择标准图幅".into());
        return Task::none();
    }
    let reference = if ed.template_with_underlay {
        match ed.reference.prepare() {
            Ok(value) => Some(value),
            Err(err) => {
                ed.reference.error = Some(format!("{err}。已跳过挂载，可重新选择或继续创建。"));
                ed.template_with_underlay = false;
                return Task::none();
            }
        }
    } else {
        None
    };
    let title = super::super::review::TitleBlockOverride {
        drawing_number: ed.template_dwg_no.trim().into(),
        drawing_title: ed.template_dwg_title.trim().into(),
        revision: ed.reference.revision.trim().into(),
        seed_template: size.into(),
        ..app.pid_shell.asset_frames.applied_title()
    };
    ed.template_modal_open = false;
    let old = app.tabs.get(app.active_tab).map(|tab| tab.id);
    let task = app.update(AppMessage::TabNew);
    let i = app.active_tab;
    if app
        .tabs
        .get(i)
        .is_none_or(|tab| tab.is_start || Some(tab.id) == old)
    {
        return task;
    }
    let tab = &mut app.tabs[i];
    frame(
        &mut tab.scene,
        size,
        app.pid_shell.asset_frames.applied_margin,
    );
    super::flow::initialize(&mut tab.scene.document);
    super::super::review::store_title_block_override(&mut tab.scene.document, &title);
    tab.dirty = true;
    if let Some(reference) = reference {
        reference.attach(app, i);
    }
    app.refresh_layer_panel();
    task
}
