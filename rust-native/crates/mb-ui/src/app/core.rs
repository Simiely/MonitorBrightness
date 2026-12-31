use super::*;

impl App {
    pub(super) fn new(store: ConfigStore, cfg: Config, cache: RuntimeCache, started_hidden: bool) -> Self {
        let selected_tpl = if cfg.snapshot_templates.is_empty() {
            None
        } else {
            Some(0)
        };
        let selected_plan = if cfg.snapshot_schedules.is_empty() {
            None
        } else {
            Some(0)
        };
        let last_synced_plan = PlanState::capture(&cfg);
        Self {
            hwnd: 0,
            store,
            cfg,
            cache,
            tray: None,
            monitors: Vec::new(),
            live: Vec::new(),
            verdict: (String::new(), String::new()),
            selected_tpl,
            selected_plan,
            sel_mon: Vec::new(),
            mon_anchor: 0,
            plan_status: BTreeMap::new(),
            plan_next: BTreeMap::new(),
            status_loaded: false,
            statuses_loaded: false,
            startup_synced: false,
            busy: false,
            pending: VecDeque::new(),
            tag: None,
            slot: Arc::new(Mutex::new(None)),
            last_synced_plan,
            switch_countdown: None,
            started_hidden,
            status_text: "就绪".to_string(),
            hover: None,
            hits: HitMap::new(),
            drag_level: None,
            tpl_scroll: 0,
            plan_scroll: 0,
            update_slot: Arc::new(Mutex::new(None)),
            update_phase: UpdatePhase::Idle,
            update_manual_requested: false,
        }
    }

    // ---- 启动初始化 ---------------------------------------------------------

    pub(super) fn on_started(&mut self) {
        self.render_templates();
        self.render_plans();
        self.update_tray();
        if self.cfg.keep_awake {
            mb_platform::power::set_keep_awake(true);
        }
        self.set_status("就绪 · 正在读取显示器与计划任务…");
        if self.started_hidden && self.tray.is_none() {
            ui::show_window(self.hwnd);
        }
        self.dispatch(Op::Refresh, Tag::Refresh);
        // 启动 8s 后静默查一次更新：失败不打扰，有新版只在状态栏提示
        ui::set_timer(self.hwnd, TIMER_UPDATE_CHECK, SILENT_UPDATE_DELAY_MS);
    }

    // ---- 后台派发与收尾 -----------------------------------------------------

    pub(super) fn dispatch(&mut self, op: Op, tag: Tag) {
        // 只读刷新类操作合并为一次，避免排队重复；用户操作保持 FIFO，不静默丢弃。
        if is_read_tag(&tag)
            && (self.tag.as_ref().is_some_and(|t| same_read_tag(t, &tag))
                || self.pending.iter().any(|(_, t)| same_read_tag(t, &tag)))
        {
            return;
        }
        self.pending.push_back((op, tag));
        self.pump();
    }

    pub(super) fn pump(&mut self) {
        if self.busy {
            return;
        }
        let Some((op, tag)) = self.pending.pop_front() else {
            return;
        };
        self.busy = true;
        self.tag = Some(tag);
        let cfg = self.cfg.clone();
        let slot = Arc::clone(&self.slot);
        let hwnd = self.hwnd;
        std::thread::spawn(move || {
            let out = ops::run_op(op, &cfg);
            if let Ok(mut g) = slot.lock() {
                *g = Some(out);
            }
            ui::post_message(hwnd, ui::WM_APP_OP_DONE, 0, 0);
        });
    }

    pub(super) fn on_op_done(&mut self) {
        let out = self.slot.lock().ok().and_then(|mut g| g.take());
        let tag = self.tag.take();
        if let Some(out) = out {
            // handle_outcome 期间保持 busy，内部派发都排到现有队列之后，处理完再 pump。
            self.handle_outcome(tag, out);
        }
        self.busy = false;
        self.pump();
    }

    pub(super) fn on_refresh_done(&mut self, message: &str) {
        self.render_monitors();
        self.redraw();
        self.update_tray();
        if !message.is_empty() {
            self.set_status(message);
        }
        if !self.startup_synced {
            self.startup_synced = true;
            self.dispatch(
                Op::StartupSync {
                    cfg: self.cfg.clone(),
                },
                Tag::StartupSync,
            );
        } else if !self.status_loaded {
            self.status_loaded = true;
            self.dispatch(Op::PlanStatus, Tag::PlanStatus);
        }
    }

    pub(super) fn on_capture_new(&mut self, captured: Option<SnapshotTemplate>) {
        let Some(tpl) = captured else {
            self.set_status("抓取布局失败");
            return;
        };
        let name = unique_template_name(&self.cfg.snapshot_templates, "抓取的布局");
        let id = snapshot::new_template_id(&self.cfg.snapshot_templates);
        self.cfg.snapshot_templates.push(SnapshotTemplate {
            id,
            name: name.clone(),
            screens: tpl.screens,
        });
        self.selected_tpl = Some(self.cfg.snapshot_templates.len() - 1);
        self.render_templates();
        self.sync_tasks_commit(false, format!("已抓取当前布局为场景「{name}」"));
    }

    pub(super) fn on_capture_store(&mut self, captured: Option<SnapshotTemplate>) {
        let Some(tpl) = captured else {
            self.set_status("读取当前布局失败");
            return;
        };
        let Some(idx) = self.selected_tpl else {
            return;
        };
        let Some(slot) = self.cfg.snapshot_templates.get_mut(idx) else {
            return;
        };
        slot.screens = tpl.screens;
        let name = slot.name.clone();
        self.render_templates();
        self.sync_tasks_commit(false, format!("当前配置已保存到「{name}」"));
    }

    pub(super) fn on_sync_tasks(
        &mut self,
        plan: &PlanState,
        success: &str,
        tasks: Option<(bool, bool, Vec<String>)>,
        message: &str,
        errors: &[String],
    ) {
        let ok = tasks.map(|t| t.0).unwrap_or(false);
        let current = PlanState::capture(&self.cfg);
        if ok {
            self.last_synced_plan = plan.clone();
            if current == *plan {
                self.save_cfg();
                self.set_status(success);
                self.render_templates();
                self.render_plans();
                self.redraw();
                self.dispatch(Op::PlanStatus, Tag::PlanStatus);
            }
            return;
        }
        if current != *plan {
            // 已有更新的计划修改排队，等它按最新配置重新对账，不覆盖较新的意图。
            self.set_status("计划任务同步失败，正在按最新配置重试…");
            return;
        }
        let detail = if errors.is_empty() {
            message.to_string()
        } else {
            errors.join("\n")
        };
        self.last_synced_plan.apply(&mut self.cfg);
        self.save_cfg();
        self.render_templates();
        self.render_plans();
        self.redraw();
        self.set_status("计划任务写入失败，已恢复原配置");
        msgbox::message_box(self.hwnd, "计划任务写入失败", &detail, true);
        self.dispatch(Op::PlanStatus, Tag::PlanStatus);
    }

    pub(super) fn on_startup_sync(&mut self, tasks: Option<(bool, bool, Vec<String>)>, message: &str) -> bool {
        let ok = tasks.map(|t| t.0).unwrap_or(true);
        if ok {
            if !message.is_empty() {
                let text = message.trim_start_matches("SKIP ").to_string();
                self.set_status(&text);
            }
        } else {
            self.set_status("计划任务自检失败，可重新保存或开关定时计划重试");
        }
        self.render_plans();
        self.status_loaded = true;
        self.dispatch(Op::PlanStatus, Tag::PlanStatus);
        ok
    }

    pub(super) fn on_plan_status(
        &mut self,
        plan_status: Option<Vec<mb_platform::task_scheduler::SnapshotTaskStatus>>,
    ) {
        self.statuses_loaded = true;
        if let Some(entries) = plan_status {
            self.plan_status = present::plan_status_texts(&entries);
            self.plan_next = present::plan_next_runs(&entries);
        }
        self.render_plans();
    }

    pub(super) fn apply_outcome_state(&mut self, out: &mut OpOutcome) {
        if let Some(m) = out.monitors.take() {
            self.monitors = m;
        }
        if let Some(l) = out.live.take() {
            self.live = l;
        }
        if let Some(v) = out.verdict.take() {
            self.verdict = v;
        }
        if let Some(pos) = out.new_positions.take() {
            self.cfg.monitor_positions = pos;
            self.save_cfg();
        }
    }

    pub(super) fn handle_outcome(&mut self, tag: Option<Tag>, mut out: OpOutcome) {
        self.apply_outcome_state(&mut out);
        let OpOutcome {
            message,
            errors,
            captured,
            tasks,
            plan_status,
            needs_refresh,
            ..
        } = out;
        let mut popup_errors = true;
        match tag {
            Some(Tag::Refresh) => self.on_refresh_done(&message),
            Some(Tag::SetLevel) | Some(Tag::ScreenOff) | Some(Tag::ScreenOn)
            | Some(Tag::ApplyTemplate) => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
            }
            Some(Tag::CaptureNew) => self.on_capture_new(captured),
            Some(Tag::CaptureStore) => self.on_capture_store(captured),
            Some(Tag::SyncTasks { plan, success }) => {
                popup_errors = false;
                self.on_sync_tasks(&plan, &success, tasks, &message, &errors);
            }
            Some(Tag::StartupSync) => popup_errors = self.on_startup_sync(tasks, &message),
            Some(Tag::PlanStatus) => {
                popup_errors = false;
                self.on_plan_status(plan_status);
            }
            None => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
            }
        }
        if popup_errors && !errors.is_empty() {
            msgbox::message_box(self.hwnd, "操作提示", &errors.join("\n"), true);
        }
        if needs_refresh {
            self.dispatch(Op::Refresh, Tag::Refresh);
        }
    }

    pub(super) fn save_cfg(&mut self) {
        if let Err(e) = self.store.save(&self.cfg, &self.cache) {
            msgbox::message_box(self.hwnd, "保存配置失败", &e, true);
        }
    }

    pub(super) fn set_status(&mut self, text: &str) {
        self.status_text = text.to_string();
        ui::invalidate(self.hwnd);
    }

    pub(super) fn redraw(&self) {
        ui::invalidate(self.hwnd);
    }

    // ---- 状态整理（视图全部由 paint 现场读取状态） ---------------------------

    pub(super) fn render_templates(&mut self) {
        if let Some(idx) = self.selected_tpl {
            if idx >= self.cfg.snapshot_templates.len() {
                self.selected_tpl = if self.cfg.snapshot_templates.is_empty() {
                    None
                } else {
                    Some(self.cfg.snapshot_templates.len() - 1)
                };
            }
        }
        let n = self.cfg.snapshot_templates.len() as i32;
        let max_scroll = (n * TPL_ITEM_STEP - 2 - TPL_LIST_H).max(0);
        self.tpl_scroll = self.tpl_scroll.clamp(0, max_scroll);
        self.redraw();
    }

    pub(super) fn render_monitors(&mut self) {
        let n = self.monitors.len();
        self.sel_mon.retain(|i| *i < n);
        if self.sel_mon.is_empty() && n > 0 {
            // 默认全选，和「作用于已选 N 台」一致
            self.sel_mon = (0..n).collect();
        }
        self.mon_anchor = self.mon_anchor.min(n.saturating_sub(1));
        self.redraw();
    }

    pub(super) fn render_plans(&mut self) {
        if let Some(idx) = self.selected_plan {
            if idx >= self.cfg.snapshot_schedules.len() {
                self.selected_plan = if self.cfg.snapshot_schedules.is_empty() {
                    None
                } else {
                    Some(self.cfg.snapshot_schedules.len() - 1)
                };
            }
        }
        let n = self.cfg.snapshot_schedules.len() as i32;
        let max_scroll = (n * PLAN_ROW_STEP - 2 - PLAN_LIST_H).max(0);
        self.plan_scroll = self.plan_scroll.clamp(0, max_scroll);
        self.redraw();
    }

    pub(super) fn selected_indices(&self) -> Vec<u32> {
        self.sel_mon
            .iter()
            .filter_map(|i| self.monitors.get(*i).map(|m| m.index))
            .collect()
    }

    pub(super) fn selected_level(&self) -> Option<u8> {
        self.sel_mon
            .iter()
            .filter_map(|i| self.monitors.get(*i))
            .find_map(|m| m.brightness)
            .map(|b| b.min(100) as u8)
    }

    // ---- 托盘 ---------------------------------------------------------------

    pub(super) fn update_tray(&mut self) {
        let tooltip = present::tray_tooltip(&self.verdict.0, &self.monitors);
        if self.cfg.tray_enabled {
            if let Some(t) = self.tray.as_mut() {
                t.update_tooltip(&tooltip);
            } else {
                match NativeTray::add(self.hwnd, &tooltip) {
                    Ok(t) => self.tray = Some(t),
                    Err(e) => self.set_status(&format!("托盘图标创建失败：{e}")),
                }
            }
        } else if let Some(mut t) = self.tray.take() {
            t.remove();
        }
    }

    pub(super) fn plan_switch_on(&self) -> bool {
        self.cfg.enabled && !self.cfg.snapshot_schedules.is_empty()
    }

    pub(super) fn on_tray_callback(&mut self, lparam: isize) {
        let ev = lparam as usize;
        if ev == WM_LBUTTONUP_EVT || ev == ui::WM_LBUTTONDBLCLK_EVT {
            ui::show_window(self.hwnd);
        } else if ev == ui::WM_RBUTTONUP_EVT || ev == ui::WM_CONTEXTMENU_EVT {
            let plan_label = if self.plan_switch_on() {
                "停用定时恢复"
            } else {
                "启用定时恢复"
            };
            let items = [
                MenuEntry::Item(1, "显示主窗口".to_string()),
                MenuEntry::Separator,
                MenuEntry::Item(2, "整组熄灭".to_string()),
                MenuEntry::Item(3, "整组点亮".to_string()),
                MenuEntry::Separator,
                MenuEntry::Item(4, plan_label.to_string()),
                MenuEntry::Separator,
                MenuEntry::Item(5, "退出".to_string()),
            ];
            match menu::popup(self.hwnd, &items) {
                1 => ui::show_window(self.hwnd),
                2 => {
                    let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                    self.request_off(all);
                }
                3 => {
                    let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                    self.screen_on(all);
                }
                4 => {
                    let on = !self.plan_switch_on();
                    self.toggle_plan_enabled(on);
                }
                5 => {
                    ui::destroy_window(self.hwnd);
                }
                _ => {}
            }
        }
    }

    // ---- 切换场景倒计时 -----------------------------------------------------

    /// 切换场景：倒计时秒数 > 0 时延迟执行（期间可取消），= 0 立即执行。
    pub(super) fn switch_scene(&mut self, idx: usize, countdown: bool) {
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        self.cancel_switch(false);
        if !countdown || self.cfg.restore_seconds == 0 {
            self.dispatch(Op::ApplyTemplate { template: tpl }, Tag::ApplyTemplate);
            return;
        }
        let secs = self.cfg.restore_seconds;
        let template_id = tpl.id.clone();
        let name = tpl.name.clone();
        self.set_status(&format!("{secs} 秒后切换到「{name}」，可随时取消"));
        self.switch_countdown = Some(SwitchState {
            left: secs,
            template_id,
            name,
        });
        ui::set_timer(self.hwnd, TIMER_COUNTDOWN, 1000);
        self.redraw();
    }

    pub(super) fn cancel_switch(&mut self, notify: bool) {
        if let Some(s) = self.switch_countdown.take() {
            ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
            self.redraw();
            if notify {
                self.set_status(&format!("已取消切换到「{}」", s.name));
            }
        }
    }

    pub(super) fn cancel_switch_for_template(&mut self, template_id: &str) -> bool {
        let matched = self
            .switch_countdown
            .as_ref()
            .is_some_and(|s| s.template_id == template_id);
        if matched {
            self.cancel_switch(false);
        }
        matched
    }

    pub(super) fn current_template_name(&self, template_id: &str, fallback: &str) -> String {
        self.cfg
            .snapshot_templates
            .iter()
            .find(|t| t.id == template_id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| fallback.to_string())
    }

    pub(super) fn on_countdown_tick(&mut self) {
        let Some((left, template_id, fallback_name)) = self
            .switch_countdown
            .as_ref()
            .map(|s| (s.left, s.template_id.clone(), s.name.clone()))
        else {
            ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
            return;
        };
        let name = self.current_template_name(&template_id, &fallback_name);
        if left > 1 {
            if let Some(s) = self.switch_countdown.as_mut() {
                s.left -= 1;
                s.name = name.clone();
            }
            self.set_status(&format!("{} 秒后切换到「{name}」，可随时取消", left - 1));
            self.redraw();
            return;
        }
        let Some(_) = self.switch_countdown.take() else {
            return;
        };
        ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
        self.redraw();
        let Some(template) = self
            .cfg
            .snapshot_templates
            .iter()
            .find(|t| t.id == template_id)
            .cloned()
        else {
            self.set_status(&format!("场景「{name}」已不存在，已取消切换"));
            return;
        };
        self.dispatch(Op::ApplyTemplate { template }, Tag::ApplyTemplate);
    }

    // ---- 动作 ---------------------------------------------------------------

    pub(super) fn apply_level(&mut self, level: u8) {
        let indices = self.selected_indices();
        if indices.is_empty() {
            self.set_status("请先在上方列表选中显示器");
            return;
        }
        let level = level.min(100);
        self.dispatch(Op::SetLevel { indices, level }, Tag::SetLevel);
    }

    pub(super) fn screen_on(&mut self, indices: Vec<u32>) {
        if indices.is_empty() {
            self.set_status("没有可点亮的显示器");
            return;
        }
        self.dispatch(Op::ScreenOn { indices }, Tag::ScreenOn);
    }

    pub(super) fn request_off(&mut self, indices: Vec<u32>) {
        if indices.is_empty() {
            self.set_status("请先在上方列表选中显示器");
            return;
        }
        let primary_in = indices
            .iter()
            .any(|i| self.monitors.iter().any(|m| m.index == *i && m.primary));
        let mut heir: Option<String> = None;
        if primary_in {
            let off_anchors: Vec<String> =
                monitors::target_anchors(&indices).into_values().collect();
            let cands = monitors::heir_candidates(&off_anchors);
            if cands.is_empty() {
                // 整组全熄：没有接班候选也允许
                self.dispatch(
                    Op::ScreenOff {
                        indices,
                        heir: None,
                    },
                    Tag::ScreenOff,
                );
                return;
            }
            let h = HeirDialog::dialog_height(&cands);
            let result = Rc::new(RefCell::new(None));
            let dlg_handler = HeirDialog::new(&self.cfg, cands, Rc::clone(&result));
            if let Ok(dlg) =
                ui::create_dialog_window(self.hwnd, "选择接任主屏", 400, h, Box::new(dlg_handler))
            {
                ui::run_modal(self.hwnd, dlg);
            }
            let chosen = result.borrow_mut().take();
            let Some(chosen) = chosen else {
                return;
            };
            heir = Some(chosen);
        }
        self.dispatch(Op::ScreenOff { indices, heir }, Tag::ScreenOff);
    }

    /// 计划相关修改统一提交：先乐观更新界面，系统任务同步成功后再落盘；失败恢复上次已同步配置。
    pub(super) fn sync_tasks_commit(&mut self, allow_disable: bool, success: String) {
        let candidate = self.cfg.clone();
        let plan = PlanState::capture(&candidate);
        self.set_status("正在同步计划任务…");
        self.dispatch(
            Op::SyncTasks {
                cfg: candidate,
                enabled: plan.enabled,
                allow_disable,
            },
            Tag::SyncTasks { plan, success },
        );
    }
}
