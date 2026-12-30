//! One register definition for the E05 screen and the exported files.
use super::{CatalogItem, CATALOG};
use crate::pid::bom::{self, Bom};
use crate::pid::drc::{CheckReport, Severity, Waiver};
use crate::pid::project_index::{
    DrawingSummary, LinkFamily, LinkStatus, ObjectKind, PeerKind, ProjectIndex, SummaryObject,
};

#[derive(Debug)]
pub(super) struct Volume {
    pub item: CatalogItem,
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Structural identity for interactive rows. Never parse a formatted CSV cell.
    pub links: Vec<super::RowLink>,
}

impl Volume {
    fn new(item: CatalogItem) -> Self {
        let headers: &[&str] = match item.code {
            "00" => &["类别", "图号或分册", "数量", "内容"],
            "07" => &[
                "来源",
                "图号或管线",
                "类型或管道等级",
                "位号或公称直径",
                "绝热等级",
                "伴热",
                "长度或工况",
            ],
            "08" => &[
                "接口类型",
                "本端图号",
                "本端管线",
                "对端图号",
                "对端管线",
                "配对状态",
            ],
            "09" => &[
                "图号",
                "记录类型",
                "规则或位号",
                "对象键或类型",
                "理由或覆盖字段",
                "确认人",
            ],
            "S1" => &[
                "图号",
                "类型",
                "位号",
                "流体介质",
                "设计压力",
                "设计温度",
                "操作压力",
                "操作温度",
            ],
            "S2" => &["图号", "位号", "名称", "类型", "类型编码"],
            "S3" => &["图号", "记录类型", "位号", "回路或位置", "类型或接续状态"],
            "S4" => &[
                "记录类型",
                "范围或图号",
                "规则或对象",
                "状态",
                "结论或整改建议",
            ],
            _ => &[], // §3.4 canonical BOM headers supplied below.
        };
        Self {
            item,
            header: words(headers),
            rows: Vec::new(),
            links: Vec::new(),
        }
    }

    pub fn filename(&self) -> String {
        match self.item.code {
            "00" => "00-总图清册摘要.txt".into(),
            "06" => "06-管道材料汇总.csv".into(),
            _ => format!("{}.csv", self.item.title.replace(' ', "-")),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        if self.item.code == "00" {
            let lines = std::iter::once(&self.header)
                .chain(&self.rows)
                .map(|cells| cells.join(" ｜ "))
                .collect::<Vec<_>>();
            return format!("{}\r\n{}\r\n", self.item.title, lines.join("\r\n")).into_bytes();
        }
        // Header only is the canonical CSV for an empty table. 00 lists its
        // explicit zero; do not add a fake material or a non-numeric count.
        let rows = std::iter::once(&self.header)
            .chain(&self.rows)
            .cloned()
            .collect::<Vec<_>>();
        bom::csv_bytes(&rows)
    }
}

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).into()).collect()
}

fn val<'a>(o: &'a SummaryObject, key: &str) -> &'a str {
    o.props.get(key).map(|s| s.trim()).unwrap_or("")
}

pub(super) fn release_gate(report: &CheckReport) -> Option<String> {
    if !report.release_blocked() {
        return None;
    }
    let examples = report
        .results
        .iter()
        .filter(|r| r.severity == Severity::Error && !r.waived)
        .take(3)
        .map(|r| format!("{} {}：{}", r.object.drawing_id, r.rule_id, r.rule_name))
        .collect::<Vec<_>>()
        .join("；");
    let mut reasons = Vec::new();
    if report.summary.errors > 0 {
        reasons.push(format!(
            "所选范围存在 {} 项未整改的严重错误。{examples}",
            report.summary.errors
        ));
    }
    reasons.extend(
        report
            .notices
            .iter()
            .filter(|n| n.code == "MASTERDATA_UNREADABLE")
            .map(|n| n.message.clone()),
    );
    Some(format!(
        "发布门禁拦截：{} 请前往「工程校审」整改后再导出。",
        reasons.join("。")
    ))
}

#[derive(Debug)]
pub(super) struct Registers {
    pub books: [Volume; 15],
    pub gate: Option<String>,
    pub status: &'static str,
    pub notes: Vec<String>,
    pub measurement: Vec<String>,
    pub scope: String,
    pub drawings: usize,
}

impl Registers {
    pub fn new(
        scope: &str,
        drawings: &[DrawingSummary],
        waivers: &[(String, Vec<Waiver>)],
        index: Option<&ProjectIndex>,
        b: &Bom,
        report: &CheckReport,
    ) -> Result<Self, String> {
        if drawings.is_empty() {
            return Err("所选范围没有图纸。请打开图纸或切换范围后重试。".into());
        }
        let mut books = CATALOG.map(Volume::new);
        let main = bom::rows(b, None).map_err(|e| format!("综合材料总表列定义无效：{e}"))?;
        for n in [1, 2, 3, 4, 5, 10] {
            books[n].header = main[0].clone();
        }
        for (row, cells) in b.rows.iter().zip(main.into_iter().skip(1)) {
            let n = match row.kind {
                ObjectKind::Equipment => Some(1),
                ObjectKind::Valve => Some(2),
                ObjectKind::PipeLine => Some(3),
                ObjectKind::Instrument => Some(4),
                ObjectKind::Fitting => Some(5),
                _ => None,
            };
            let link = super::RowLink {
                kind: row.kind,
                tag: row.tag.clone(),
                type_code: row.type_code.clone(),
                drawings: row.drawings.clone(),
            };
            if let Some(n) = n {
                books[n].links.push(link.clone());
                books[n].rows.push(cells.clone());
            }
            books[10].links.push(link);
            books[10].rows.push(cells);
        }
        let mut pipes = bom::pipe_summary_rows(b).into_iter();
        books[6].header = pipes
            .next()
            .expect("canonical pipe table always has a header");
        books[6].rows.extend(pipes);
        for p in &b.pipe_summary {
            if !p.insulation_class.trim().is_empty() {
                books[7].rows.push(vec![
                    "管道汇总".into(),
                    p.lines.join("；"),
                    p.pipe_class.clone(),
                    p.nominal_diameter.clone(),
                    p.insulation_class.clone(),
                    String::new(),
                    format!("{:.2} {}", p.length, p.unit),
                ]);
            }
        }
        for drawing in drawings {
            let id = drawing.drawing_id.as_str();
            for o in &drawing.objects {
                let kind = bom::kind_label(o.kind);
                let tag = if o.tag.trim().is_empty() {
                    o.type_label.as_str()
                } else {
                    &o.tag
                };
                if !val(o, "绝热等级").is_empty() || !val(o, "伴热").is_empty() {
                    books[7].rows.push(words(&[
                        "对象",
                        id,
                        kind,
                        tag,
                        val(o, "绝热等级"),
                        val(o, "伴热"),
                        val(o, "操作温度"),
                    ]));
                }
                if !o.overrides.is_empty() {
                    books[9].rows.push(words(&[
                        id,
                        "手工覆盖",
                        tag,
                        &o.type_code,
                        &o.overrides.join("、"),
                        "",
                    ]));
                }
                let medium = ["流体介质", "介质"]
                    .into_iter()
                    .map(|key| val(o, key))
                    .find(|v| !v.is_empty())
                    .unwrap_or("");
                let conditions = [
                    medium,
                    val(o, "设计压力"),
                    val(o, "设计温度"),
                    val(o, "操作压力"),
                    val(o, "操作温度"),
                ];
                if conditions.iter().any(|v| !v.is_empty()) {
                    let mut cells = words(&[id, kind, tag]);
                    cells.extend(words(&conditions));
                    books[11].rows.push(cells);
                }
                let name = val(o, "名称");
                let ident = format!(
                    "{} {} {} {} {}",
                    o.type_code,
                    o.tag,
                    name,
                    o.type_label,
                    o.symbol.as_deref().unwrap_or("")
                )
                .to_ascii_uppercase();
                if ["PSV", "PRV", "SAFETY", "安全阀", "爆破片", "泄压"]
                    .iter()
                    .any(|t| ident.contains(*t))
                {
                    books[12]
                        .rows
                        .push(words(&[id, tag, name, &o.type_label, &o.type_code]));
                }
                if matches!(o.kind, ObjectKind::Instrument | ObjectKind::SignalLine) {
                    books[13]
                        .rows
                        .push(words(&[id, kind, tag, val(o, "仪表回路"), &o.type_label]));
                }
            }
            for e in &drawing.signal_ends {
                books[13].rows.push(words(&[
                    id,
                    "信号端点",
                    &e.tag,
                    &format!("({:.2}, {:.2})", e.at[0], e.at[1]),
                    if e.joint.is_some() {
                        "已接续"
                    } else {
                        "悬空"
                    },
                ]));
            }
            if index.is_none() {
                for c in &drawing.connectors {
                    let status = match c.peer_kind {
                        PeerKind::None => "待配对",
                        PeerKind::Target => "已指定对端，未跨图核验",
                        PeerKind::Local | PeerKind::Server => "已登记配对，未跨图核验",
                    };
                    books[8].rows.push(words(&[
                        &c.kind,
                        id,
                        &c.line,
                        c.peer_drawing.as_deref().unwrap_or(""),
                        "",
                        status,
                    ]));
                }
            }
            books[0].rows.push(words(&[
                "图纸",
                id,
                &drawing.objects.len().to_string(),
                drawing.file.as_deref().unwrap_or("打开图纸"),
            ]));
        }
        if let Some(idx) = index {
            for link in &idx.links {
                let kind = match link.family {
                    LinkFamily::Pipe => "工艺管线",
                    LinkFamily::Signal => "仪表信号",
                };
                books[8].rows.push(words(&[
                    kind,
                    &link.from.drawing_id,
                    &link.from.line,
                    &link.to.drawing_id,
                    &link.to.line,
                    "已核对配对",
                ]));
            }
            for end in &idx.unresolved {
                let status = match end.status {
                    LinkStatus::OneSided => "对端未匹配",
                    LinkStatus::TargetMissing => "对端不在范围内",
                    LinkStatus::Unpaired => "未配对",
                    LinkStatus::Ambiguous => "多个候选对端",
                };
                books[8].rows.push(words(&[
                    &end.kind,
                    &end.drawing_id,
                    &end.line,
                    end.target.as_deref().unwrap_or(""),
                    "",
                    status,
                ]));
            }
        }
        let inactive: std::collections::BTreeSet<_> = report
            .results
            .iter()
            .filter(|r| r.waiver.is_some() && !r.severity.may_waive())
            .map(|r| (&r.object.drawing_id, &r.rule_id, &r.object_key))
            .collect();
        for (id, set) in waivers {
            for w in set {
                books[9].rows.push(words(&[
                    id,
                    if inactive.contains(&(id, &w.rule_id, &w.object_key)) {
                        "历史豁免未生效"
                    } else {
                        "校审豁免"
                    },
                    &w.rule_id,
                    &w.object_key,
                    &w.reason,
                    &w.by,
                ]));
            }
        }
        let mut measurement = Vec::new();
        if !b.notices.is_empty() {
            let sources = b
                .rows
                .iter()
                .filter(|row| row.kind == ObjectKind::PipeLine)
                .flat_map(|row| &row.drawings)
                .map(String::as_str)
                .collect::<std::collections::BTreeSet<_>>();
            if !sources.is_empty() {
                measurement.push(format!(
                    "管线来源图号：{}",
                    sources.into_iter().collect::<Vec<_>>().join("、")
                ));
            }
            measurement.extend(b.notices.iter().map(|n| n.message.clone()));
        }
        for skipped in &b.skipped {
            let reason = match skipped.reason {
                bom::SkipReason::EmptyTag => "位号为空",
            };
            measurement.push(format!(
                "图号 {} · {}（{:.2}, {:.2}）{}，未计入材料清单",
                skipped.drawing_id,
                bom::kind_label(skipped.kind),
                skipped.at[0],
                skipped.at[1],
                reason
            ));
        }
        for note in &measurement {
            books[0].rows.push(words(&["计量说明", scope, "", note]));
        }
        let gate = release_gate(report);
        let counts = format!(
            "{} 张图；{} 项错误；{} 项警告；{} 项提示；{} 项已豁免",
            drawings.len(),
            report.summary.errors,
            report.summary.warnings,
            report.summary.infos,
            report.summary.waived
        );
        books[14].rows.push(words(&[
            "发布前自动校审",
            scope,
            &report.rule_set_version,
            report.release_status(),
            &counts,
        ]));
        let notes: Vec<_> = report.notices.iter().map(|n| n.message.clone()).collect();
        for note in &report.notices {
            let status = match note.code.as_str() {
                "MASTERDATA_UNREADABLE" => "必检缺失",
                "MASTERDATA_NOT_CONFIGURED" => "未配置",
                "PROJECT_RULES_SKIPPED" if !report.scope.cross_drawing => "范围不适用",
                _ => "说明",
            };
            books[14].rows.push(words(&[
                "校审范围",
                scope,
                "规则执行",
                status,
                &note.message,
            ]));
            books[0]
                .rows
                .push(words(&["校审说明", scope, "", &note.message]));
        }
        for finding in &report.results {
            let status = if finding.waived {
                "已豁免"
            } else {
                match finding.severity {
                    Severity::Error if finding.waiver.is_some() => "错误（历史豁免未生效）",
                    Severity::Error => "错误",
                    Severity::Warning => "警告",
                    Severity::Info => "提示",
                }
            };
            books[14].rows.push(words(&[
                "校审明细",
                &finding.object.drawing_id,
                &finding.rule_id,
                status,
                &format!("{}；{}", finding.message, finding.fix),
            ]));
        }
        for book in &mut books[7..=9] {
            book.rows.sort();
        }
        for book in &mut books[11..=13] {
            book.rows.sort();
        }
        books[0].rows.sort();
        books[0].rows.insert(
            0,
            words(&[
                "范围",
                scope,
                &drawings.len().to_string(),
                &format!("{counts}。以下是完整分册目录。单册导出时按需随附计量说明。"),
            ]),
        );
        let count_00 = books[0].rows.len() + books.len();
        for n in 0..books.len() {
            let book = &books[n];
            let count = if n == 0 { count_00 } else { book.rows.len() };
            let data = words(&[
                "分册",
                book.item.title,
                &count.to_string(),
                &format!(
                    "{}{}",
                    book.filename(),
                    if count == 0 {
                        "（空册：0 条，仅列标题）"
                    } else {
                        ""
                    }
                ),
            ]);
            books[0].rows.push(data);
        }
        Ok(Self {
            books,
            gate,
            status: report.release_status(),
            notes,
            measurement,
            scope: scope.into(),
            drawings: drawings.len(),
        })
    }
}
