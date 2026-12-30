//! A second, read-only GPU scene. Only the result pane owns editing, input and history.
use super::*;
use crate::scene::{view::viewport_pane::ViewportPane, Scene};
use std::path::PathBuf;

pub(super) struct Original {
    tab: u64,
    path: PathBuf,
    hash: String,
    #[cfg(not(target_arch = "wasm32"))]
    opened: Option<crate::io::edit_lock::FileFingerprint>,
    scene: Box<Scene>,
}

impl std::fmt::Debug for Original {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Original")
            .field("tab", &self.tab)
            .finish_non_exhaustive()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Original {
    pub(super) fn load(app: &OpenCADStudio) -> Option<Self> {
        use crate::io::edit_lock::FileFingerprint;
        let tab = app.tabs.get(app.active_tab).filter(|t| !t.is_start)?;
        let path = tab.current_path.as_ref()?;
        let ext = path.extension()?.to_str()?;
        if !["dxf", "dwg", "pid"]
            .iter()
            .any(|x| ext.eq_ignore_ascii_case(x))
        {
            return None;
        }
        let batch = &app.pid_shell.batch_convert;
        let expected = batch.source_versions.get(path).map(String::as_str);
        let opened = tab.disk_fingerprint.as_ref();
        if expected.is_none() && opened.is_none() {
            return None;
        }
        let fingerprint = FileFingerprint::capture(path).ok()?;
        if opened.is_some_and(|stamp| stamp != &fingerprint) {
            return None;
        }
        let (document, hash) =
            crate::app::pid_shell::batch_convert::load_version(path, expected).ok()?;
        if FileFingerprint::capture(path).ok()? != fingerprint {
            return None;
        }
        let mut scene = Box::new(Scene::new());
        scene.document = document;
        scene.sync_annotation_scale_from_header();
        scene.bg_color = tab.scene.bg_color;
        scene.bump_geometry();
        Some(Self {
            tab: tab.id,
            path: path.clone(),
            hash,
            opened: opened.cloned(),
            scene,
        })
    }
}

pub(super) fn source<'a>(app: &'a OpenCADStudio, theme: PidTheme) -> Element<'a, AppMessage> {
    let tab = &app.tabs[app.active_tab];
    let original = app.pid_shell.review.original.as_ref().filter(|source| {
        #[cfg(not(target_arch = "wasm32"))]
        if tab.disk_fingerprint.as_ref() != source.opened.as_ref() {
            return false;
        }
        source.tab == tab.id
            && tab.current_path.as_ref() == Some(&source.path)
            && app
                .pid_shell
                .batch_convert
                .source_versions
                .get(&source.path)
                .is_none_or(|h| h == &source.hash)
    });
    let unavailable = |hint: &'static str| -> Element<'a, AppMessage> {
        PosReport::owned(
            "PID_REVIEW:unverified".into(),
            container(
                text(hint)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.ui(theme)),
            )
            .padding(16)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| panel_style(theme)),
        )
        .into()
    };
    let Some(original) = original else {
        return unavailable(if tab.current_path.is_none() {
            "尚无已保存的原图"
        } else {
            "无法核实原图版本，请重新打开图纸或重新识别"
        });
    };
    if !tab.scene.current_layout.eq_ignore_ascii_case("Model")
        || tab.scene.model_tiles.borrow().len() != 1
    {
        return unavailable("请在单视口模型空间对照原图");
    }
    let source = &original.scene;
    // Never lend the current document or its mutable camera to the reference pane.
    *source.camera.borrow_mut() = tab.scene.camera.borrow().clone();
    let color = ColorToken::TextPrimary.ui(theme);
    PosReport::owned(
        "PID_REVIEW:verified".into(),
        iced::widget::shader(ViewportPane::model(
            source,
            false,
            false,
            tab.render_mode,
            [color.r, color.g, color.b, color.a],
        ))
        .width(Fill)
        .height(Fill),
    )
    .into()
}

impl super::State {
    #[cfg(test)]
    pub(in crate::app::pid_shell) fn original_colour(&self) -> Option<[f32; 4]> {
        self.original
            .as_ref()
            .map(|original| original.scene.bg_color)
    }

    /// Both theme entry points must refresh the reference without re-opening the drawing.
    pub(in crate::app) fn refresh_original_colour(&mut self, background: [f32; 4]) {
        let Some(original) = &mut self.original else {
            return;
        };
        let scene = &mut original.scene;
        if scene.bg_color != background {
            scene.bg_color = background;
            scene.recolor_meshes();
            scene.bump_geometry();
            scene.request_refresh(crate::scene::ViewportRefreshScope::All);
        }
    }
}
