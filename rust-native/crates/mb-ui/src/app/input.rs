use super::*;

impl App {
    pub(super) fn logical_xy(&self, hwnd: Hwnd, lparam: isize) -> (i32, i32) {
        let (px, py) = ui::mouse_xy(lparam);
        let dpi = ui::dpi_of(hwnd).max(96);
        (ui::to_logical(dpi, px), ui::to_logical(dpi, py))
    }

    pub(super) fn level_from_x(&self, x: i32) -> u8 {
        let frac = ((x - TRACK_X) as f64 / TRACK_W as f64).clamp(0.0, 1.0);
        (frac * 100.0).round() as u8
    }

    pub(super) fn on_mouse_down(&mut self, hwnd: Hwnd, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if self.hits.hit(x, y) == Some(HIT_SLIDER) {
            if self.selected_level().is_some() {
                self.drag_level = Some(self.level_from_x(x));
                ui::set_capture(hwnd, true);
                ui::invalidate(hwnd);
            } else {
                self.set_status("请先在上方列表选中显示器");
            }
        }
    }

    pub(super) fn on_mouse_move(&mut self, hwnd: Hwnd, wparam: usize, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if self.drag_level.is_some() && wparam & ui::MK_LBUTTON != 0 {
            let lv = self.level_from_x(x);
            if self.drag_level != Some(lv) {
                self.drag_level = Some(lv);
                ui::invalidate(hwnd);
            }
            return;
        }
        let h = self.hits.hit(x, y);
        if h != self.hover {
            self.hover = h;
            ui::invalidate(hwnd);
        }
        let clickable =
            h.is_some() && !(h == Some(HIT_SLIDER) && self.selected_level().is_none());
        ui::set_cursor_hand(clickable);
    }

    pub(super) fn on_mouse_up(&mut self, hwnd: Hwnd, wparam: usize, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if let Some(lv) = self.drag_level.take() {
            ui::set_capture(hwnd, false);
            self.apply_level(lv);
            ui::invalidate(hwnd);
            return;
        }
        let hit = self.hits.hit(x, y);
        let Some(id) = hit else { return };
        self.on_action(id, wparam);
    }

    pub(super) fn on_dblclk(&mut self, hwnd: Hwnd, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if let Some(id) = self.hits.hit(x, y) {
            if (HIT_TPL_BASE..HIT_TPL_BASE + 64).contains(&id) {
                let i = (id - HIT_TPL_BASE) as usize;
                if i < self.cfg.snapshot_templates.len() {
                    self.selected_tpl = Some(i);
                    ui::invalidate(hwnd);
                    self.switch_scene(i, true);
                }
            } else if (HIT_MON_TAG_BASE..HIT_MON_TAG_BASE + 32).contains(&id) {
                // 双击显示器标签：按稳定锚点重命名（清空输入框即恢复默认名称）
                let i = (id - HIT_MON_TAG_BASE) as usize;
                let Some((anchor, base, initial)) = self.monitors.get(i).map(|m| {
                    let base = present::monitor_short_name(&m.label);
                    let anchor = m.anchor.clone();
                    let initial = if anchor.is_empty() {
                        self.cfg.monitor_names.get(&base).cloned().unwrap_or_default()
                    } else {
                        self.cfg
                            .monitor_names
                            .get(&anchor)
                            .or_else(|| self.cfg.monitor_names.get(&base))
                            .cloned()
                            .unwrap_or_default()
                    };
                    (anchor, base, initial)
                }) else {
                    return;
                };
                if let Some(newname) =
                    crate::dialogs::rename_monitor(hwnd, "重命名显示器", &initial)
                {
                    let trimmed = newname.trim();
                    let key = if anchor.is_empty() { base.clone() } else { anchor };
                    if key != base {
                        self.cfg.monitor_names.remove(&base);
                    }
                    if trimmed.is_empty() {
                        self.cfg.monitor_names.remove(&key);
                    } else {
                        self.cfg.monitor_names.insert(key, trimmed.to_string());
                    }
                    self.save_cfg();
                    self.set_status("显示器名称已更新");
                    ui::invalidate(hwnd);
                }
            }
        }
    }

    pub(super) fn on_wheel(&mut self, hwnd: Hwnd, wparam: usize, lparam: isize) {
        let (sx, sy) = ui::mouse_xy(lparam);
        let (cx, cy) = ui::screen_to_client(hwnd, sx, sy);
        let dpi = ui::dpi_of(hwnd).max(96);
        let x = ui::to_logical(dpi, cx);
        let y = ui::to_logical(dpi, cy);
        let delta = ui::wheel_delta(wparam);
        let step = if delta > 0 { -1 } else { 1 };
        if x < SIDEBAR_W && (TPL_LIST_Y..=TPL_LIST_Y + TPL_LIST_H).contains(&y) {
            self.tpl_scroll += step * TPL_ITEM_STEP;
            let n = self.cfg.snapshot_templates.len() as i32;
            let max_scroll = (n * TPL_ITEM_STEP - 2 - TPL_LIST_H).max(0);
            self.tpl_scroll = self.tpl_scroll.clamp(0, max_scroll);
            ui::invalidate(hwnd);
        } else if (PLAN_LIST_Y..=PLAN_LIST_Y + PLAN_LIST_H).contains(&y) {
            self.plan_scroll += step * PLAN_ROW_STEP;
            let n = self.cfg.snapshot_schedules.len() as i32;
            let max_scroll = (n * PLAN_ROW_STEP - 2 - PLAN_LIST_H).max(0);
            self.plan_scroll = self.plan_scroll.clamp(0, max_scroll);
            ui::invalidate(hwnd);
        }
    }

    pub(super) fn select_monitor(&mut self, idx: usize, mods: usize) {
        if idx >= self.monitors.len() {
            return;
        }
        let ctrl = mods & ui::MK_CONTROL != 0;
        let shift = mods & ui::MK_SHIFT != 0;
        if shift && !self.sel_mon.is_empty() {
            let a = self.mon_anchor.min(self.monitors.len() - 1);
            let (lo, hi) = if a <= idx { (a, idx) } else { (idx, a) };
            self.sel_mon = (lo..=hi).collect();
        } else if ctrl {
            if let Some(pos) = self.sel_mon.iter().position(|i| *i == idx) {
                self.sel_mon.remove(pos);
            } else {
                self.sel_mon.push(idx);
                self.sel_mon.sort_unstable();
            }
            self.mon_anchor = idx;
        } else {
            self.sel_mon = vec![idx];
            self.mon_anchor = idx;
        }
        ui::invalidate(self.hwnd);
    }

    pub(super) fn on_action(&mut self, id: u32, mods: usize) {
        if self.on_select_range(id, mods) {
            return;
        }
        self.on_command(id);
    }

    pub(super) fn on_select_range(&mut self, id: u32, mods: usize) -> bool {
        if (HIT_PRESET_BASE..HIT_PRESET_BASE + 3).contains(&id) {
            let i = (id - HIT_PRESET_BASE) as usize;
            if let Some(level) = self.cfg.presets.get(i).copied() {
                self.apply_level(level);
            }
            return true;
        }
        if (HIT_TPL_BASE..HIT_TPL_BASE + 64).contains(&id) {
            let i = (id - HIT_TPL_BASE) as usize;
            if i < self.cfg.snapshot_templates.len() {
                self.selected_tpl = Some(i);
                ui::invalidate(self.hwnd);
            }
            return true;
        }
        if (HIT_MON_BASE..HIT_MON_BASE + 32).contains(&id) {
            let i = (id - HIT_MON_BASE) as usize;
            self.select_monitor(i, mods);
            return true;
        }
        if (HIT_MON_TAG_BASE..HIT_MON_TAG_BASE + 32).contains(&id) {
            let i = (id - HIT_MON_TAG_BASE) as usize;
            self.select_monitor(i, mods);
            return true;
        }
        if (HIT_PLAN_BASE..HIT_PLAN_BASE + 64).contains(&id) {
            let i = (id - HIT_PLAN_BASE) as usize;
            if i < self.cfg.snapshot_schedules.len() {
                self.selected_plan = Some(i);
                ui::invalidate(self.hwnd);
            }
            return true;
        }
        false
    }

    pub(super) fn on_command(&mut self, id: u32) {
        match id {
            HIT_KEEP_AWAKE => self.toggle_keep_awake(),
            HIT_SETTINGS => self.open_settings(),
            HIT_HELP => self.show_help(),
            HIT_UPDATE => self.show_update(),
            HIT_CAPTURE => self.dispatch(Op::CaptureTemplate, Tag::CaptureNew),
            HIT_TPL_MORE => self.show_tpl_menu(),
            HIT_QUICK => self.open_quick(false),
            HIT_RESTORE_SCENE => {
                if let Some(idx) = self.selected_tpl {
                    self.switch_scene(idx, true);
                }
            }
            HIT_STORE_SCENE => self.dispatch(Op::CaptureTemplate, Tag::CaptureStore),
            HIT_OFF_SEL => {
                let ids = self.selected_indices();
                self.request_off(ids);
            }
            HIT_ON_SEL => {
                let ids = self.selected_indices();
                self.screen_on(ids);
            }
            HIT_OFF_ALL => {
                let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                self.request_off(all);
            }
            HIT_ON_ALL => {
                let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                self.screen_on(all);
            }
            HIT_CANCEL_SWITCH => self.cancel_switch(true),
            HIT_PLAN_SWITCH => {
                let on = !self.plan_switch_on();
                self.toggle_plan_enabled(on);
            }
            HIT_PLAN_NEW => self.open_schedule_editor(None, None),
            HIT_PLAN_RUN => self.run_selected_plan(),
            HIT_PLAN_EDIT => {
                if let Some(i) = self.selected_plan {
                    self.open_schedule_editor(Some(i), None);
                } else {
                    self.set_status("先选择一个定时计划");
                }
            }
            HIT_PLAN_DEL => self.delete_plan(),
            _ => {}
        }
    }

    pub(super) fn on_close_requested(&mut self) {
        if self.cfg.tray_enabled && self.tray.is_some() {
            ui::hide_window(self.hwnd);
        } else {
            ui::destroy_window(self.hwnd);
        }
    }

    pub(super) fn on_destroy(&mut self) {
        ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
        ui::kill_timer(self.hwnd, TIMER_UPDATE_CHECK);
        if let Some(mut t) = self.tray.take() {
            t.remove();
        }
        ui::quit_post(0);
    }
}

impl WindowHandler for App {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        const WM_CREATE_MSG: u32 = 0x0001;
        match msg {
            WM_CREATE_MSG => {
                self.hwnd = hwnd;
                Some(0)
            }
            WM_APP_INIT => {
                self.on_started();
                Some(0)
            }
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                self.paint(hwnd);
                Some(0)
            }
            ui::WM_MOUSEMOVE_MSG | ui::WM_LBUTTONDOWN_MSG | ui::WM_LBUTTONUP_MSG
            | WM_LBUTTONDBLCLK_MSG | ui::WM_MOUSEWHEEL_MSG => {
                self.on_mouse_msg(hwnd, msg, wparam, lparam)
            }
            ui::WM_KEYDOWN_MSG => None,
            ui::WM_COMMAND => Some(0),
            ui::WM_TIMER => {
                self.on_timer_msg(wparam);
                Some(0)
            }
            ui::WM_APP_OP_DONE | WM_APP_UPDATE_DONE | WM_APP_UPDATE_EXIT => {
                self.on_async_msg(msg, wparam, lparam)
            }
            ui::WM_TRAY_CALLBACK => {
                if !ui::is_modal_active() {
                    self.on_tray_callback(lparam);
                }
                Some(0)
            }
            ui::WM_CLOSE => {
                self.on_close_requested();
                Some(0)
            }
            ui::WM_DESTROY_MSG => {
                self.on_destroy();
                Some(0)
            }
            ui::WM_DPICHANGED_MSG => {
                ui::fit_client_logical(self.hwnd, WINDOW_W, WINDOW_H);
                ui::invalidate(self.hwnd);
                None
            }
            _ => None,
        }
    }
}

impl App {
    fn on_mouse_msg(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        match msg {
            ui::WM_MOUSEMOVE_MSG => self.on_mouse_move(hwnd, wparam, lparam),
            ui::WM_LBUTTONDOWN_MSG => self.on_mouse_down(hwnd, lparam),
            ui::WM_LBUTTONUP_MSG => self.on_mouse_up(hwnd, wparam, lparam),
            WM_LBUTTONDBLCLK_MSG => self.on_dblclk(hwnd, lparam),
            ui::WM_MOUSEWHEEL_MSG => self.on_wheel(hwnd, wparam, lparam),
            _ => {}
        }
        Some(0)
    }

    fn on_timer_msg(&mut self, wparam: usize) {
        // 模态/菜单/消息框打开期间暂停倒计时与静默更新检查，关闭后自然恢复。
        if ui::is_modal_active() {
            return;
        }
        if wparam == TIMER_COUNTDOWN {
            self.on_countdown_tick();
        } else if wparam == TIMER_UPDATE_CHECK {
            ui::kill_timer(self.hwnd, TIMER_UPDATE_CHECK);
            self.start_silent_update_check();
        }
    }

    /// 模态窗口打开期间把后台完成消息重新投递，等模态关闭后再处理。
    fn on_async_msg(&mut self, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        if ui::is_modal_active() {
            ui::post_message(self.hwnd, msg, wparam, lparam);
            return Some(0);
        }
        match msg {
            ui::WM_APP_OP_DONE => self.on_op_done(),
            WM_APP_UPDATE_DONE => self.on_update_result(),
            WM_APP_UPDATE_EXIT => ui::destroy_window(self.hwnd),
            _ => {}
        }
        Some(0)
    }
}
