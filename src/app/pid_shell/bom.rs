//! 第二工作区 E05：按所选图纸范围预览、按册或整包交付 11 套清册和 4 项安全底稿。

mod catalog;
mod locate;
use locate::RowLink;
mod export;
mod ui;
pub(crate) use ui::view;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use iced::widget::{button, container, row, scrollable, text, tooltip::Position, Space};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::project_index::{self, Scope, Snapshot};
use super::style::{
    action_button, badge, bare_button, card_style, panel_style, pid_tooltip, ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen, ViewFn};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::bom::{self, symbol_labels, BomError, BomOptions, BomScope, BomSource};
use crate::pid::drc::Trigger;
use crate::ui::style::pid_tokens::ColorToken;
use crate::ui::wrap_bar::PosReport;
use catalog::{Registers, Volume};
use export::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogItem {
    pub code: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub is_safety: bool,
}

/// 11 套工程清册（00–10）+ 4 项安全合规底稿（S1–S4）。
pub const CATALOG: [CatalogItem; 15] = [
    CatalogItem {
        code: "00",
        title: "00 总图目录与交付清单",
        desc: "范围内图纸索引与发布包清单摘要",
        is_safety: false,
    },
    CatalogItem {
        code: "01",
        title: "01 设备清册",
        desc: "按位号归并全部容器、泵、换热器与成套设备",
        is_safety: false,
    },
    CatalogItem {
        code: "02",
        title: "02 阀门清册",
        desc: "全部独立编号与在线阀门台账汇总",
        is_safety: false,
    },
    CatalogItem {
        code: "03",
        title: "03 管线清册",
        desc: "按管线位号归集管段数量与图面长度（米）",
        is_safety: false,
    },
    CatalogItem {
        code: "04",
        title: "04 仪表清册",
        desc: "检测元件、变送器、调节阀及控制回路仪表",
        is_safety: false,
    },
    CatalogItem {
        code: "05",
        title: "05 管件与特殊件清册",
        desc: "变径、盲板、三通等沿管路汇总管件",
        is_safety: false,
    },
    CatalogItem {
        code: "06",
        title: "06 管道材料汇总表",
        desc: "按管道等级、公称直径与绝热等级统计总长",
        is_safety: false,
    },
    CatalogItem {
        code: "07",
        title: "07 绝热与伴热清册",
        desc: "带绝热/保冷/伴热属性管道明细与工况摘录",
        is_safety: false,
    },
    CatalogItem {
        code: "08",
        title: "08 跨图接口清册",
        desc: "页间连接符来向与去向配对清单",
        is_safety: false,
    },
    CatalogItem {
        code: "09",
        title: "09 变更与豁免清册",
        desc: "手工覆盖字段与校审豁免审计记录",
        is_safety: false,
    },
    CatalogItem {
        code: "10",
        title: "10 综合材料总表",
        desc: "范围内全部工艺物料与设备总览（同位号去重）",
        is_safety: false,
    },
    CatalogItem {
        code: "S1",
        title: "S1 危险介质与工况底稿",
        desc: "带介质、操作温度或压力参数的工况对象摘要",
        is_safety: true,
    },
    CatalogItem {
        code: "S2",
        title: "S2 安全泄放与超压保护",
        desc: "安全阀、爆破片与泄压旁路设备阀门核查",
        is_safety: true,
    },
    CatalogItem {
        code: "S3",
        title: "S3 安全联锁信号底稿",
        desc: "仪表回路、信号线端点与联锁连接关系归集",
        is_safety: true,
    },
    CatalogItem {
        code: "S4",
        title: "S4 合规校审签核底稿",
        desc: "发布前零阻断校审证明与签核结论",
        is_safety: true,
    },
];

#[derive(Debug)]
struct Coverage {
    scope: std::sync::Weak<Snapshot>,
    missing: Arc<[String]>,
}

struct Preview {
    index: Arc<Snapshot>,
    labels: BTreeMap<String, String>,
    result: Result<Arc<Registers>, String>,
}
impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("E05 register preview")
    }
}

#[derive(Debug)]
pub struct State {
    pub selected_code: &'static str,
    /// Parent folder requested by the user. None is the visible temporary default.
    pub output_root: Option<PathBuf>,
    /// Last successfully published child folder, never a staging folder.
    pub last_export_dir: Option<PathBuf>,
    pub package_summary: Option<String>,
    pub package_error: Option<String>,
    preview: RefCell<Option<Preview>>,
    coverage: RefCell<Option<Coverage>>,
    result_scope: Option<Scope>,
    page: Option<(Scope, usize)>,
    locate_error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected_code: "10",
            output_root: None,
            last_export_dir: None,
            package_summary: None,
            package_error: None,
            preview: RefCell::new(None),
            coverage: RefCell::new(None),
            result_scope: None,
            page: None,
            locate_error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    SelectCatalog(&'static str),
    Page(usize),
    PickOutputRoot,
    OutputRootPicked(Option<PathBuf>),
    DeliverPackage,
    ExportSelectedVolume,
    Locate(locate::Request),
    GoToValidation,
    GoToEditor,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::Bom(msg))
}

pub(crate) const VIEW: Option<ViewFn> = Some(view);

fn unix_seconds_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
fn default_root() -> PathBuf {
    std::env::temp_dir().join("AutoPID-Deliverables")
}

/// Recognized input is independent of whether any one output register has rows.
fn has_engineering_data(d: &crate::pid::project_index::DrawingSummary) -> bool {
    use crate::pid::project_index::ObjectKind;
    !d.segments.is_empty()
        || !d.signal_ends.is_empty()
        || !d.connectors.is_empty()
        || !d.ports.is_empty()
        || d.objects.iter().any(|o| {
            // A blank author record is decoded as Other. It is not a typed
            // engineering object; tagged custom types, however, are valid in BOM 10.
            o.kind != ObjectKind::Other
                || (!o.type_code.trim().is_empty()
                    && (!o.tag.trim().is_empty()
                        || !o.overrides.is_empty()
                        || o.props.values().any(|v| !v.trim().is_empty())))
        })
}

/// Check each member, not the aggregate BOM. A title or a successful DRC report
/// alone does not establish that a drawing's CAD entities were recognized.
pub(super) fn unrecognized_drawings(
    app: &OpenCADStudio,
    snapshot: &Arc<Snapshot>,
) -> Arc<[String]> {
    // The footer and E05 may render in either order. Scan a given working set
    // once; a fresh publication snapshot can never hit an older scope's entry.
    let key = Arc::downgrade(snapshot);
    let cache = &app.pid_shell.bom.coverage;
    if let Some(old) = cache.borrow().as_ref() {
        if old.scope.ptr_eq(&key) {
            return Arc::clone(&old.missing);
        }
    }
    let missing: Arc<[String]> = snapshot
        .summaries
        .iter()
        .filter(|d| snapshot.populated_drawings.contains(&d.drawing_id) && !has_engineering_data(d))
        .map(|d| d.drawing_id.clone())
        .collect();
    cache.replace(Some(Coverage {
        scope: key,
        missing: Arc::clone(&missing),
    }));
    missing
}

fn coverage_gate(missing: &[String]) -> Option<String> {
    if missing.is_empty() {
        return None;
    }
    Some(format!(
        "不能导出：{} 张图纸含有图形，但未识别到工程对象或连接关系：{}。请使用带工程数据的源图完成「识别核对」，确认结果后再导出。设置图例标准不能代替识别。",
        missing.len(), missing.join("、")
    ))
}

fn evaluate(
    app: &OpenCADStudio,
    snapshot: &Arc<Snapshot>,
    labels: BTreeMap<String, String>,
    publishing: bool,
) -> Result<Registers, String> {
    let first = snapshot
        .summaries
        .first()
        .ok_or("所选范围没有图纸，请打开图纸或切换范围。")?;
    if snapshot.index.as_ref().is_some_and(|i| !i.complete) {
        return Err("项目索引不完整。请在工程校审检查待读取图纸，再重新导出。".into());
    }
    let report = if publishing {
        Arc::new(snapshot.report(app, Trigger::BeforePublish))
    } else {
        super::validation::display_report(app)
            .ok_or("未取得所选范围的校审结果，请重新校审后重试。")?
    };
    let drc_gate = catalog::release_gate(&report);
    if let Some(reason) = coverage_gate(&unrecognized_drawings(app, snapshot)) {
        // Never label an incomplete input set as a clean empty register. Preserve
        // independent DRC errors too; fixing coverage does not waive them.
        return Err(match drc_gate {
            Some(drc) => format!("{reason}\n{drc}"),
            None => reason,
        });
    }
    if publishing {
        if let Some(reason) = drc_gate {
            return Err(reason);
        }
    }
    let scope = if snapshot.scope == Scope::Current {
        BomScope::drawing(&first.drawing_id)
    } else {
        BomScope::project()
    };
    let opts = BomOptions {
        scope,
        source: BomSource::Live,
        generated_at: unix_seconds_now(),
        symbol_labels: labels,
    };
    let data = bom::build(&snapshot.summaries, &opts).map_err(|err| match err {
        BomError::DuplicateTag(dups) => {
            let keys = dups
                .iter()
                .take(6)
                .map(|d| {
                    let ids = d
                        .places
                        .iter()
                        .map(|p| p.drawing_id.as_str())
                        .collect::<Vec<_>>()
                        .join("、");
                    format!("{} {}（{}）", d.type_code, d.tag, ids)
                })
                .collect::<Vec<_>>()
                .join("；");
            format!(
                "所选范围存在 {} 组重复位号：{keys}。请先前往「工程校审」或「图纸核对」处理。",
                dups.len()
            )
        }
        BomError::ColumnUnknown(cols) => format!("清册包含无效列：{}", cols.join("、")),
    })?;
    Registers::new(
        snapshot.scope.label(),
        &snapshot.summaries,
        &snapshot.waivers,
        snapshot.index.as_ref(),
        &data,
        &report,
    )
}

fn preview(app: &OpenCADStudio) -> Result<Arc<Registers>, String> {
    let index = project_index::snapshot(app)?;
    let labels = symbol_labels(&app.pid_symbols);
    let state = &app.pid_shell.bom;
    if let Some(cache) = &*state.preview.borrow() {
        if Arc::ptr_eq(&index, &cache.index) && labels == cache.labels {
            return cache.result.clone();
        }
    }
    let result = evaluate(app, &index, labels.clone(), false).map(Arc::new);
    state.preview.replace(Some(Preview {
        index,
        labels,
        result: result.clone(),
    }));
    result
}

fn publish(app: &mut OpenCADStudio, pick: Selection) {
    let scope = app.pid_shell.project_index.scope;
    let chosen = app.pid_shell.bom.output_root.clone();
    let result = (|| {
        // Do not trust any preview or old sign-off; the same freshly read set
        // drives both the BeforePublish gate and all material calculations.
        let index = project_index::fresh_snapshot(app)?;
        let tables = evaluate(app, &index, symbol_labels(&app.pid_symbols), true)?;
        let root = chosen.clone().unwrap_or_else(default_root);
        let r = export::write(&tables, &root, chosen.is_none(), pick)?;
        let which = match pick {
            Selection::All => "全部 15 册".into(),
            Selection::One(code) if r.files > 1 => format!("当前分册 {code} 及计量说明"),
            Selection::One(code) => format!("当前分册 {code}"),
        };
        let msg = format!(
            "发布门禁{} · {} · {} 张图 · {which}。已向「{}」输出 {} 个文件（{} 条表内记录，共 {} 字节）。{}",
            tables.status, tables.scope, tables.drawings, r.dir.display(), r.files, r.data_rows,
            r.bytes, tables.notes.join("。")
        );
        Ok::<_, String>((r.dir, msg))
    })();
    let st = &mut app.pid_shell.bom;
    st.result_scope = Some(scope);
    match result {
        Ok((dir, msg)) => {
            st.last_export_dir = Some(dir);
            st.package_error = None;
            st.package_summary = Some(msg.clone());
            app.command_line.push_output(&msg);
        }
        Err(e) => {
            st.package_summary = None;
            st.package_error = Some(e);
        }
    }
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    app.pid_shell.bom.locate_error = None;
    match message {
        Message::Locate(request) => {
            if let Err(reason) = locate::focus(app, request) {
                app.pid_shell.bom.locate_error = Some(reason);
            }
        }
        Message::SelectCatalog(code) => {
            if CATALOG.iter().any(|c| c.code == code) {
                app.pid_shell.bom.selected_code = code;
                app.pid_shell.bom.page = None;
            }
        }
        Message::Page(n) => {
            app.pid_shell.bom.page = Some((app.pid_shell.project_index.scope, n));
        }
        Message::PickOutputRoot => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let initial = app.pid_shell.bom.output_root.clone();
                return Task::perform(
                    async move {
                        let mut dialog =
                            rfd::AsyncFileDialog::new().set_title("选择清册交付父目录");
                        if let Some(dir) = initial {
                            dialog = dialog.set_directory(dir);
                        }
                        dialog.pick_folder().await.map(|h| h.path().to_path_buf())
                    },
                    |v| send(Message::OutputRootPicked(v)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            {
                app.pid_shell.bom.package_error = Some("本地目录导出仅在桌面版可用。".into());
            }
        }
        Message::OutputRootPicked(Some(dir)) => {
            app.pid_shell.bom.output_root = Some(dir);
            app.pid_shell.bom.package_error = None;
            app.pid_shell.bom.package_summary = None;
        }
        Message::OutputRootPicked(None) => {}
        Message::DeliverPackage => publish(app, Selection::All),
        Message::ExportSelectedVolume => {
            let code = app.pid_shell.bom.selected_code;
            publish(app, Selection::One(code));
        }
        Message::GoToValidation => {
            let _ = app.show_pid_screen(PidScreen::Validation);
        }
        Message::GoToEditor => {
            let _ = app.show_pid_screen(PidScreen::Editor);
        }
    }
    Task::none()
}
