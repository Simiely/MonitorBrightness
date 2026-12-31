use super::*;

impl App {
    pub(super) fn toggle_plan_enabled(&mut self, on: bool) {
        if on && self.cfg.snapshot_schedules.is_empty() {
            self.set_status("请先创建定时计划，再开启定时恢复");
            self.redraw();
            return;
        }
        self.cfg.enabled = on;
        self.render_plans();
        let success = if on {
            "定时恢复已开启".to_string()
        } else {
            "定时恢复已停用".to_string()
        };
        self.sync_tasks_commit(!on, success);
    }

    // ---- 场景簿动作 ---------------------------------------------------------

    pub(super) fn open_quick(&mut self, focus_name: bool) {
        let Some(idx) = self.selected_tpl else {
            self.set_status("先在场景簿里选择一个场景，或点「抓取当前」");
            return;
        };
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let labels: Vec<String> = tpl
            .screens
            .iter()
            .map(|sc| {
                let raw = if sc.label.is_empty() {
                    &sc.anchor
                } else {
                    &sc.label
                };
                present::monitor_name(&self.cfg, &sc.anchor, raw)
            })
            .collect();
        let active: Vec<bool> = tpl.screens.iter().map(|sc| sc.active).collect();
        let levels: Vec<u8> = tpl.screens.iter().map(|sc| sc.level).collect();
        let result = Rc::new(RefCell::new(None));
        let dialog = QuickDialog::new(
            &tpl.name,
            labels,
            active,
            levels,
            self.cfg.restore_seconds,
            focus_name,
            Rc::clone(&result),
        );
        let h = quick_dialog_h(tpl.screens.len());
        if let Ok(win) =
            ui::create_dialog_window(self.hwnd, "调整当前场景", 400, h, Box::new(dialog))
        {
            ui::run_modal(self.hwnd, win);
        }
        let taken = result.borrow_mut().take();
        if let Some(r) = taken {
            if let Some(slot) = self.cfg.snapshot_templates.get_mut(idx) {
                slot.name = r.name.clone();
                for (i, sc) in slot.screens.iter_mut().enumerate() {
                    if let Some(a) = r.active.get(i) {
                        sc.active = *a;
                    }
                    if let Some(l) = r.levels.get(i) {
                        sc.level = *l;
                    }
                }
                mb_config::ensure_one_primary(&mut slot.screens);
            }
            self.cfg.restore_seconds = r.restore_seconds;
            self.render_templates();
            self.redraw();
            self.sync_tasks_commit(false, format!("场景「{}」已保存", r.name));
        }
        ui::invalidate(self.hwnd);
    }

    pub(super) fn duplicate_template(&mut self) {
        let Some(idx) = self.selected_tpl else {
            return;
        };
        let Some(src) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let id = snapshot::new_template_id(&self.cfg.snapshot_templates);
        let name =
            unique_template_name(&self.cfg.snapshot_templates, &format!("{} 副本", src.name));
        self.cfg.snapshot_templates.push(SnapshotTemplate {
            id,
            name: name.clone(),
            screens: src.screens,
        });
        self.selected_tpl = Some(self.cfg.snapshot_templates.len() - 1);
        self.save_cfg();
        self.render_templates();
        self.set_status(&format!("已复制为新场景「{name}」"));
    }

    pub(super) fn delete_template(&mut self) {
        let Some(idx) = self.selected_tpl else {
            return;
        };
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let used: Vec<String> = self
            .cfg
            .snapshot_schedules
            .iter()
            .filter(|s| s.template == tpl.id)
            .map(|s| s.time.clone())
            .collect();
        if !used.is_empty() {
            msgbox::message_box(
                self.hwnd,
                "模板正在被使用",
                &format!(
                    "「{}」还被 {} 个计划引用（{}）。\n请先把这些计划改成别的模板，或删掉这些计划，再删模板。",
                    tpl.name,
                    used.len(),
                    used.join("、")
                ),
                true,
            );
            return;
        }
        if !msgbox::confirm(
            self.hwnd,
            "删除场景",
            &format!("删除场景「{}」？", tpl.name),
        ) {
            return;
        }
        let canceled_switch = self.cancel_switch_for_template(&tpl.id);
        self.cfg.snapshot_templates.remove(idx);
        self.selected_tpl = if self.cfg.snapshot_templates.is_empty() {
            None
        } else {
            Some(idx.min(self.cfg.snapshot_templates.len() - 1))
        };
        self.save_cfg();
        self.render_templates();
        if canceled_switch {
            self.set_status(&format!("已删除场景「{}」，并取消切换倒计时", tpl.name));
        } else {
            self.set_status(&format!("已删除场景「{}」", tpl.name));
        }
    }

    pub(super) fn show_tpl_menu(&mut self) {
        if self.selected_tpl.is_none() {
            self.set_status("先在场景簿里选择一个场景");
            return;
        }
        let items = [
            MenuEntry::Item(1, "重命名当前场景".to_string()),
            MenuEntry::Item(2, "复制为新场景".to_string()),
            MenuEntry::Item(3, "为它添加定时计划".to_string()),
            MenuEntry::Separator,
            MenuEntry::Item(4, "删除场景".to_string()),
        ];
        match menu::popup(self.hwnd, &items) {
            1 => self.open_quick(true),
            2 => self.duplicate_template(),
            3 => {
                let tpl_id = self
                    .selected_tpl
                    .and_then(|i| self.cfg.snapshot_templates.get(i))
                    .map(|t| t.id.clone());
                self.open_schedule_editor(None, tpl_id);
            }
            4 => self.delete_template(),
            _ => {}
        }
    }

    // ---- 计划动作 -----------------------------------------------------------

    pub(super) fn open_schedule_editor(&mut self, edit_idx: Option<usize>, preset_tpl: Option<String>) {
        if self.cfg.snapshot_templates.is_empty() {
            msgbox::message_box(
                self.hwnd,
                "还没有布局模板",
                "先点「抓取当前」保存一份当前布局，再建定时恢复。",
                false,
            );
            return;
        }
        let templates = self.cfg.snapshot_templates.clone();
        let schedule = match edit_idx.and_then(|i| self.cfg.snapshot_schedules.get(i).cloned()) {
            Some(s) => s,
            None => SnapshotSchedule {
                id: String::new(),
                template: preset_tpl.unwrap_or_else(|| templates[0].id.clone()),
                time: "22:00".to_string(),
                days: Vec::new(),
            },
        };
        let title = if edit_idx.is_some() {
            "编辑定时恢复"
        } else {
            "新建定时恢复"
        };
        let result = Rc::new(RefCell::new(None));
        let handler = ScheduleEditor::new(schedule, templates, Rc::clone(&result));
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, title, 460, 320, Box::new(handler)) {
            ui::run_modal(self.hwnd, dlg);
        }
        let taken = result.borrow_mut().take();
        if let Some(edited) = taken {
            let time = edited.time.clone();
            match edit_idx {
                Some(i) => {
                    if let Some(slot) = self.cfg.snapshot_schedules.get_mut(i) {
                        let id = slot.id.clone();
                        *slot = edited;
                        slot.id = id;
                    }
                    self.selected_plan = Some(i);
                }
                None => {
                    let id = snapshot::new_schedule_id(&self.cfg.snapshot_schedules);
                    let mut s = edited;
                    s.id = id;
                    self.cfg.snapshot_schedules.push(s);
                    self.selected_plan = Some(self.cfg.snapshot_schedules.len() - 1);
                }
            }
            self.render_plans();
            self.sync_tasks_commit(false, format!("定时恢复 {time} 已保存"));
        }
    }

    pub(super) fn delete_plan(&mut self) {
        let Some(idx) = self.selected_plan else {
            self.set_status("先选择一个定时计划");
            return;
        };
        let Some(sch) = self.cfg.snapshot_schedules.get(idx).cloned() else {
            return;
        };
        if !msgbox::confirm(
            self.hwnd,
            "删除定时恢复",
            &format!("删除 {} 的计划？对应的系统计划任务会被一并清理。", sch.time),
        ) {
            return;
        }
        self.cfg.snapshot_schedules.remove(idx);
        let auto_disabled = self.cfg.snapshot_schedules.is_empty() && self.cfg.enabled;
        if self.cfg.snapshot_schedules.is_empty() {
            self.cfg.enabled = false;
        }
        self.selected_plan = if self.cfg.snapshot_schedules.is_empty() {
            None
        } else {
            Some(idx.min(self.cfg.snapshot_schedules.len() - 1))
        };
        self.render_plans();
        let success = if auto_disabled {
            format!("已删除定时恢复 {}，已无计划并自动停用", sch.time)
        } else {
            format!("已删除定时恢复 {}", sch.time)
        };
        self.sync_tasks_commit(true, success);
    }

    pub(super) fn run_selected_plan(&mut self) {
        let Some(idx) = self.selected_plan else {
            self.set_status("先选择一个定时计划");
            return;
        };
        let Some(sch) = self.cfg.snapshot_schedules.get(idx).cloned() else {
            return;
        };
        let Some(tidx) = self
            .cfg
            .snapshot_templates
            .iter()
            .position(|t| t.id == sch.template)
        else {
            msgbox::message_box(self.hwnd, "无法执行", "计划引用的场景已不存在。", true);
            return;
        };
        self.switch_scene(tidx, false);
    }

    // ---- 设置 / 说明 / 更新 --------------------------------------------------

    /// 顶部「不息屏」开关：切换并立即生效，状态写入配置，下次启动自动恢复。
    pub(super) fn toggle_keep_awake(&mut self) {
        let next = !self.cfg.keep_awake;
        let accepted = mb_platform::power::set_keep_awake(next);
        if next && !accepted {
            self.cfg.keep_awake = false;
            self.set_status("不息屏开启失败：系统未接受电源请求");
        } else {
            self.cfg.keep_awake = next;
            self.set_status(if next {
                "不息屏已开启：阻止系统空闲休眠与显示器关闭"
            } else {
                "不息屏已关闭：恢复系统默认电源策略"
            });
        }
        self.save_cfg();
        ui::invalidate(self.hwnd);
    }

    pub(super) fn open_settings(&mut self) {
        let (auto_now, _) = autostart::get_autostart();
        let result = Rc::new(RefCell::new(None));
        let update_request = Rc::new(RefCell::new(false));
        let dir = self.store.dir().display().to_string();
        let handler = SettingsDialog::new(
            self.cfg.clone(),
            dir,
            auto_now,
            Rc::clone(&result),
            Rc::clone(&update_request),
        );
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, "设置", 500, 584, Box::new(handler))
        {
            ui::run_modal(self.hwnd, dlg);
        }
        let taken = result.borrow_mut().take();
        if let Some(r) = taken {
            self.cfg.presets = r.presets.to_vec();
            self.cfg.restore_seconds = r.restore_seconds;
            self.cfg.tray_enabled = r.tray_enabled;
            self.cfg.window_follow = r.window_follow;
            let mut status = "设置已保存".to_string();
            if r.autostart != auto_now {
                let exe = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let command = format!("\"{exe}\" --minimized");
                match autostart::set_autostart(r.autostart, &command) {
                    Ok(_) => {
                        status = if r.autostart {
                            "已开启开机自启动".to_string()
                        } else {
                            "已关闭开机自启动".to_string()
                        };
                    }
                    Err(e) => {
                        status = "设置已保存，但开机自启动设置失败".to_string();
                        msgbox::message_box(
                            self.hwnd,
                            "自启动设置失败",
                            &format!("写入开机自启动失败：{e}"),
                            true,
                        );
                    }
                }
            }
            self.save_cfg();
            self.redraw();
            self.update_tray();
            self.set_status(&status);
        }
        if *update_request.borrow() {
            self.show_update();
        }
    }

    pub(super) fn show_help(&mut self) {
        msgbox::message_box(
            self.hwnd,
            "使用说明",
            "场景台：左侧是场景簿，右侧舞台实时显示每块屏的亮灭与亮度；点场景卡预览，双击卡片或点「应用场景」切换场景，点「调整当前场景」修改名称、亮灭与亮度。\n\
亮度与熄屏：点击屏幕或标签选中（Ctrl/Shift 多选），拖动滑块松手写回；熄灭主屏前会先确认接任主屏。\n\
切换场景倒计时：切换场景前按设定秒数倒计时，期间可点「取消」；设为 0 则立即切换。\n\
定时恢复：按星期与时间设定切换点，到点由系统计划任务直接执行对应场景，不弹窗；程序退出后仍生效。\n\
托盘：启用托盘后点关闭按钮隐藏到通知区域，右键托盘图标可快速整组熄灭/点亮与启停定时恢复。",
            false,
        );
    }
}
