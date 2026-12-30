use super::*;
use crate::app::pid_shell::assets_studio;
use crate::io::pid_convert::mapping::workshop::{Action, Rebind, Request, Workshop};

// The view needs inventory positions. The mapping engine must keep its original
// preview, whose indices may instead refer to the exact reviewed subset.
pub(super) enum Change {
    Mapping(Preview),
    Parts(Rebind),
}

pub(super) struct Pending {
    pub(super) affected: Vec<usize>,
    pub(super) skipped: Vec<(usize, &'static str)>,
    pub(super) protected: usize,
    pub(super) decision: Option<Box<Decision>>,
    pub(super) change: Change,
}

impl From<Preview> for Pending {
    fn from(p: Preview) -> Self {
        Self {
            affected: p.affected.clone(),
            skipped: p.skipped.clone(),
            protected: p.protected,
            decision: p.decision.clone(),
            change: Change::Mapping(p),
        }
    }
}

fn review_label(request: &Request) -> &'static str {
    match request.history().last().map(|e| &e.action) {
        None => "待受理",
        Some(Action::Submit(_)) => "待审核",
        Some(Action::Approve) => "已获准",
        Some(Action::Reject) => "已拒审",
        Some(Action::Withdraw) => "已撤回",
        Some(Action::Return) => "已退回",
    }
}

#[derive(Default)]
pub(super) struct Parts {
    // Mapping files retain the audit trail. Only the in-process workshop
    // delivers current review results. Loading JSON cannot grant approval.
    receipt: Option<Box<Workshop>>,
    selected: Option<BTreeSet<String>>,
}

impl State {
    pub(super) fn clear_part_selection(&mut self) {
        self.parts.selected = None;
    }

    pub(super) fn clear_marked_parts(&mut self) {
        self.parts.selected = Some(BTreeSet::new());
    }

    pub(super) fn invalidate_marked_parts(&mut self) {
        if let Some(marked) = &mut self.parts.selected {
            marked.clear();
        }
    }

    // Applying an ordinary mapping may have removed draft fields in memory.
    // Persist only the workshop, without also saving unrelated editor state.
    fn save_workshop(&mut self, workshop: Workshop) -> Result<(), String> {
        let mut disk = Store::open(self.store.path.clone())?;
        if disk.stamp != self.store.stamp {
            return Err("映射已由其他窗口修改，请重新加载".into());
        }
        let mut file = std::mem::take(&mut disk.data);
        file.workshop = workshop;
        disk.save(file)?;
        self.store.data.workshop = disk.data.workshop;
        self.store.stamp = disk.stamp;
        self.serial = self.serial.wrapping_add(1);
        Ok(())
    }

    pub(super) fn receive_workshop(
        &mut self,
        app: &OpenCADStudio,
        incoming: Box<Workshop>,
    ) -> Result<(), String> {
        self.pending = None;
        // Require a fresh preview. Do not widen an explicit selection (even
        // the empty set) to the current sheet or batch on a duplicate reply.
        self.parts.receipt = None;
        Self::writable(app)?;
        self.check_store()?;
        let root = project_root(&self.rows).ok_or("请在同一项目中接收工坊记录")?;
        let mut workshop = self.store.data.workshop.clone();
        if incoming.requests().len() != 1
            || incoming
                .requests()
                .keys()
                .any(|id| !workshop.requests().contains_key(id))
        {
            return Err("工坊结果不属于当前申请".into());
        }
        let count = workshop.import(&root, &incoming, true)?;
        if count != 0 {
            self.save_workshop(workshop)?;
        }
        self.parts.receipt = Some(incoming);
        self.note = format!("已核对工坊结果，更新 {count} 份申请。请查看申请进度。");
        Ok(())
    }

    fn check_part(&self, app: &OpenCADStudio) -> Result<&Source, String> {
        Self::writable(app)?;
        self.check_store()?;
        let row = self.selected().ok_or("请先选择已保存的缺件")?;
        if self.library_error.is_some()
            || app.pid_symbols.unavailable.is_some()
            || self.ts != targets(&app.pid_symbols)
        {
            return Err("请刷新项目元件库后再核对".into());
        }
        if self.store.data.book.get(row) != self.book.get(row)
            || !matches!(
                self.book.get(row),
                Some(Decision {
                    choice: Choice::Missing { .. },
                    exception: false,
                    ..
                })
            )
        {
            return Err("请先登记并保存缺件，人工例外须逐例核对".into());
        }
        if row.is_text() || row.needs_view_review() || row.valve_hold.is_some() || row.ignored {
            return Err("该项须逐例核对，不能直接补库".into());
        }
        self.checked_tab(app, &row.path)?;
        self.check_live_part(app, row)?;
        Ok(row)
    }

    fn check_live_part(&self, app: &OpenCADStudio, row: &Source) -> Result<(), String> {
        if let Some(i) = export_modal::matching_tab(app, &row.path) {
            let tab = &app.tabs[i];
            if !row.text_matches(&tab.scene.document)
                || row
                    .members
                    .iter()
                    .any(|h| tab.scene.document.get_entity(Handle::new(*h)).is_none())
            {
                return Err("来源对象或原文已变更，请重新识别".into());
            }
            if row
                .members
                .iter()
                .any(|h| tab.scene.is_layer_locked(Handle::new(*h)))
            {
                return Err("图层已锁定，不能补绑".into());
            }
        }
        Ok(())
    }

    fn part_request(&self, row: &Source) -> Result<(&str, &Request), String> {
        let Some(Choice::Missing { intent, reason }) = self.book.get(row).map(|d| &d.choice) else {
            return Err("请先选择缺件".into());
        };
        let source = row.id();
        let mut matching = self.store.data.workshop.requests().iter().filter(|(_, r)| {
            r.intent() == intent.trim()
                && r.instances().get(&source).is_some_and(|item| {
                    item.reason == *reason && item.tag == row.tag && item.labels == row.labels
                })
        });
        let (id, request) = matching.next().ok_or("请先申请补库")?;
        if matching.next().is_some() {
            return Err("同一来源有多份申请，请先核对工坊记录".into());
        }
        Ok((id, request))
    }

    pub(super) fn request_part(&mut self, app: &OpenCADStudio) -> Result<(), String> {
        let row = self.check_part(app)?;
        let kind = crate::pid::valve::by_path(&row.symbol)
            .map(|(family, _)| family.kind.as_str())
            .or_else(|| {
                crate::io::pid_convert::promote::sppid_class_to_author_type(&row.class, &row.name)
            })
            .filter(|kind| *kind != "VALVE")
            .ok_or("元件用途待核实，请先逐例核对")?;
        let mut workshop = self.store.data.workshop.clone();
        let id = workshop.request(
            &self.rows,
            &self.book,
            self.pos,
            kind,
            &app.pid_symbols,
            true,
        )?;
        let request = &workshop.requests()[&id];
        self.check_request_sources(app, request)?;
        let count = request.instances().len();
        if self.store.data.workshop.requests().contains_key(&id) {
            return self.part_status();
        }
        self.save_workshop(workshop)?;
        self.note = format!(
            "已保存补库申请 {} · {} · {count} 处。可在命令面板打开工坊草稿。",
            &id[..12],
            label(kind)
        );
        Ok(())
    }

    fn check_request_sources(&self, app: &OpenCADStudio, request: &Request) -> Result<(), String> {
        let mut checked = BTreeSet::new();
        request.check_sources(&self.rows, &self.book)?;
        for s in &self.rows {
            let key = s.id();
            if !request.instances().contains_key(&key) {
                continue;
            }
            if self.store.data.book.get(s) != self.book.get(s) {
                return Err("请先保存并核对组内缺件，再申请补库".into());
            }
            if checked.insert(&s.path) {
                self.checked_tab(app, &s.path)?;
            }
            self.check_live_part(app, s)?;
        }
        Ok(())
    }

    /// The workshop receives just the selected request, including its history.
    /// The copy cannot authorize a binding. Only a trusted review callback may
    /// send WorkshopResult after checking the current approval independently.
    pub(in crate::app::pid_shell) fn workshop_request(
        &self,
        app: &OpenCADStudio,
    ) -> Result<(String, Workshop), String> {
        if app.pid_shell.batch_convert.generation != self.generation {
            return Err("批次已变化，请重新进入图例映射".into());
        }
        let row = self.check_part(app)?;
        let (id, request) = self.part_request(row)?;
        // A review refresh must still work after a subset was bound. The
        // original packet is immutable. Eligibility for a new binding is
        // checked separately by affected, preview and confirm.
        if matches!(
            request.history().last().map(|event| &event.action),
            None | Some(Action::Return)
        ) {
            self.check_request_sources(app, request)?;
        }
        Ok((id.to_owned(), self.store.data.workshop.for_request(id)?))
    }

    pub(super) fn part_status(&mut self) -> Result<(), String> {
        self.check_store()?;
        let (id, request) = self.part_request(self.selected().ok_or("请先选择缺件")?)?;
        let status = if request.history().is_empty() || self.has_receipt(id, request) {
            review_label(request)
        } else {
            "已有历史，须由工坊重新核对"
        };
        let reason = request
            .history()
            .last()
            .map_or("", |event| event.reason.as_str());
        let revision = request
            .history()
            .iter()
            .rev()
            .find_map(|event| {
                let Action::Submit(item) = &event.action else {
                    return None;
                };
                Some(format!(
                    " · 送审项目版 {:.12} · 元件修订 {:.12} · {} 个连接点",
                    item.pin.revision, item.target.revision, item.ports
                ))
            })
            .unwrap_or_default();
        self.note = format!(
            "补库申请 {} · {} · {} 处 · {status} {reason}{revision}",
            &id[..12],
            request.intent(),
            request.instances().len()
        );
        Ok(())
    }

    pub(super) fn draft_part(&mut self, app: &mut OpenCADStudio) -> Result<(), String> {
        let (id, packet) = self.workshop_request(app)?;
        let request = &packet.requests()[&id];
        if !matches!(
            request.history().last().map(|e| &e.action),
            None | Some(Action::Return)
        ) {
            return Err(format!("申请{}，请核对工坊记录", review_label(request)));
        }
        if app.pid_shell.assets_studio.editor_open {
            return Err("工坊已有未关闭的草稿，请先处理".into());
        }
        if app.pid_symbols.catalogue().is_some() {
            return Err("当前项目库已锁定，请由工坊另建候选修订".into());
        }
        let (category, preset) = match request.kind() {
            "VALVE_BALL" => ("valve", assets_studio::ShapePreset::JacketedBallValve),
            "PUMP" => ("equipment", assets_studio::ShapePreset::CentrifugalPump),
            "VESSEL" => ("equipment", assets_studio::ShapePreset::VerticalVessel),
            "INSTRUMENT" => ("instrument", assets_studio::ShapePreset::InstrumentBubble),
            _ => return Err("工坊暂无对应类型的本地草稿，请由工坊建立候选修订".into()),
        };
        if !app
            .pid_symbols
            .categories()
            .iter()
            .any(|cat| cat.id == category)
        {
            return Err("当前库缺少所需分类，请由工坊建立候选修订".into());
        }
        if !app.show_pid_screen(PidScreen::AssetSymbols) {
            return Err("无法打开工坊".into());
        }
        app.pid_shell.assets_studio.draft_category = category.into();
        app.pid_shell.assets_studio.draft_preset = preset;
        app.pid_shell.assets_studio.draft_two_ports =
            matches!(request.kind(), "PUMP" | "VALVE_BALL");
        assets_studio::open_new_symbol_editor(app, Some(request.intent().into()));
        Ok(())
    }

    fn has_receipt(&self, id: &str, request: &Request) -> bool {
        self.parts
            .receipt
            .as_ref()
            .and_then(|w| w.requests().get(id))
            == Some(request)
    }

    fn ready_parts(&self, app: &OpenCADStudio) -> Result<(&str, Vec<usize>), String> {
        let row = self.check_part(app)?;
        let (id, request) = self.part_request(row)?;
        if !self.has_receipt(id, request) {
            return Err("请先由工坊回传本次申请的有效审核结果".into());
        }
        if !matches!(
            request.history().last().map(|e| &e.action),
            Some(Action::Approve)
        ) {
            return Err(format!("申请{}，无法补绑", review_label(request)));
        }
        let positions =
            self.store
                .data
                .workshop
                .affected(id, &self.rows, &self.book, &app.pid_symbols)?;
        if !positions.contains(&self.pos) {
            return Err("当前实例不在获准范围内，请逐例核对".into());
        }
        Ok((id, positions))
    }

    pub(super) fn mark_part(&mut self, app: &OpenCADStudio) -> Result<(), String> {
        let (_, positions) = self.ready_parts(app)?;
        let keys: BTreeSet<_> = positions.iter().map(|&i| self.rows[i].id()).collect();
        let selected = self.parts.selected.get_or_insert_with(BTreeSet::new);
        if !selected.is_subset(&keys) {
            return Err("已选实例或申请已变化，请先清空补绑选择".into());
        }
        let row = &self.rows[self.pos];
        let id = row.id();
        let action = if selected.remove(&id) {
            "已取消选择"
        } else {
            selected.insert(id);
            "已选中"
        };
        self.note = format!(
            "{action} {} · {}。已选 {} 处，共可补绑 {} 处。",
            row.path.file_name().unwrap_or_default().to_string_lossy(),
            row.tag,
            selected.len(),
            positions.len()
        );
        Ok(())
    }

    pub(super) fn preview_parts(&mut self, app: &OpenCADStudio) -> Result<(), String> {
        let (id, positions) = self.ready_parts(app)?;
        let row = &self.rows[self.pos];
        let scope = self.selected_scope();
        let in_scope = |i: usize| match scope {
            Scope::One => i == self.pos,
            Scope::Sheet => self.rows[i].path == row.path,
            Scope::Batch => true,
        };
        let selected = if let Some(marked) = &self.parts.selected {
            if marked.is_empty() {
                return Err("已取消全部选择，请重新选择补绑实例".into());
            }
            let eligible: BTreeSet<_> = positions.iter().map(|&i| self.rows[i].id()).collect();
            if !marked.is_subset(&eligible) {
                return Err("选择中含已失效的实例，请重新选择".into());
            }
            marked.clone()
        } else {
            positions
                .iter()
                .filter(|&&i| in_scope(i))
                .map(|&i| self.rows[i].id())
                .collect()
        };
        let plan = self.store.data.workshop.preview(
            id,
            &self.rows,
            &self.book,
            &selected,
            &app.pid_symbols,
        )?;
        let mut checked = BTreeSet::new();
        for &i in plan.affected() {
            let s = &self.rows[i];
            if self.store.data.book.get(s) != self.book.get(s) {
                return Err("缺件记录已变化，请先保存并核对".into());
            }
            if checked.insert(&s.path) {
                self.checked_tab(app, &s.path)?;
            }
            self.check_live_part(app, s)?;
        }
        let group = row.group();
        let skipped: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                s.group() == group
                    && !selected.contains(&s.id())
                    && (in_scope(*i) || self.parts.selected.is_some())
            })
            .map(|(i, _)| (i, "未选中或不在获准范围"))
            .collect();
        let catalogue = app.pid_symbols.catalogue().ok_or("项目尚未选版")?;
        let notice = format!(
            "补库申请 {} · 项目版 {} · 元件修订 {} · 可补绑 {} 处，本次选中 {} 处。",
            &id[..12],
            catalogue.revision.chars().take(12).collect::<String>(),
            plan.target().revision.chars().take(12).collect::<String>(),
            positions.len(),
            selected.len()
        );
        let pending = Pending {
            affected: plan.affected().to_vec(),
            protected: skipped.len(),
            skipped,
            decision: Some(Box::new(plan.decision().clone())),
            change: Change::Parts(plan),
        };
        self.pending = Some((stamp(app), Box::new(pending)));
        self.rows_view = false;
        self.note = notice;
        Ok(())
    }

    pub(super) fn apply_parts(
        &self,
        app: &OpenCADStudio,
        plan: &Rebind,
        next: &mut Book,
    ) -> Result<(), String> {
        let receipt = self
            .parts
            .receipt
            .as_deref()
            .ok_or("工坊结果已失效，请重新核对")?;
        for &i in plan.affected() {
            let row = self.rows.get(i).ok_or("来源变化，请重新预览")?;
            self.check_live_part(app, row)?;
        }
        receipt.confirm(&self.rows, next, plan, &app.pid_symbols, true)
    }
}
