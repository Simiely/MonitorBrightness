use super::*;

impl App {
    pub(super) fn paint_stage_status(&self, c: &Canvas, t: &Theme) {
        let y = 288;
        let v0 = self.verdict.0.as_str();
        let v1 = self.verdict.1.as_str();
        c.ellipse(Self::verdict_dot_color(t, v0), 214, y + 5, 8, 8);
        let text0 = if v0.is_empty() {
            "正在读取显示器状态…"
        } else {
            v0
        };
        let w0 = c.text_width(11, true, text0).min(300);
        c.text_in(
            t.text,
            11,
            true,
            228,
            y,
            w0 + 8,
            18,
            text0,
            TextAlign::Left,
            true,
        );
        let selected_n = self.sel_mon.len();
        let right_text = format!("亮度写回：已选 {selected_n} 台");
        let rw = c.text_width(11, false, &right_text);
        // 右缘与画布右边界 884 对齐（x + w = 884，多出的 2px 只做防抖不改变右缘）
        c.text_in(
            t.sub,
            11,
            false,
            882 - rw,
            y,
            rw + 2,
            18,
            &right_text,
            TextAlign::Right,
            true,
        );
        let d_x = 228 + w0 + 12;
        let d_w = 884 - rw - 10 - d_x;
        if d_w > 20 {
            // 状态行的依据文案只保留结论部分（去掉「依据：」前缀与长免责声明），避免主界面说明文字过长
            let short = Self::evidence_short(v1);
            c.text_in(
                t.sub,
                11,
                false,
                d_x,
                y,
                d_w,
                18,
                &format!("· {short}"),
                TextAlign::Left,
                true,
            );
        }
    }

    pub(super) fn bright_hint(&self) -> String {
        if self.sel_mon.is_empty() {
            return "未选中任何显示器 — 点击屏幕选择（Ctrl/Shift 多选）".to_string();
        }
        let names: Vec<String> = self
            .sel_mon
            .iter()
            .filter_map(|i| self.monitors.get(*i))
            .map(|m| present::monitor_name(&self.cfg, &m.anchor, &m.label))
            .collect();
        format!("作用于已选 {} 台：{}", names.len(), names.join("、"))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_hit_button(
        &mut self,
        ctx: &Ctx,
        r: Rect,
        label: &str,
        icon: Option<char>,
        kind: BtnKind,
        hover: Option<u32>,
        hit_id: u32,
    ) {
        ctx.button(r, label, icon, kind, true, hover == Some(hit_id), false);
        self.hits.add(r, hit_id);
    }

    pub(super) fn paint_preset_chips(&mut self, ctx: &Ctx, card: Rect, hover: Option<u32>, chips_x: i32) {
        let chip_w = 46;
        let chip_gap = 6;
        for i in 0..3 {
            let p = self
                .cfg
                .presets
                .get(i)
                .copied()
                .unwrap_or([0u8, 75, 100][i]);
            let r = Rect::new(
                chips_x + i as i32 * (chip_w + chip_gap),
                card.y + 9,
                chip_w,
                24,
            );
            let enabled = i < self.cfg.presets.len();
            ctx.button(
                r,
                &format!("{p}%"),
                None,
                BtnKind::Normal,
                enabled,
                hover == Some(HIT_PRESET_BASE + i as u32),
                false,
            );
            if enabled {
                self.hits.add(r, HIT_PRESET_BASE + i as u32);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_bright_header(
        &mut self,
        c: &Canvas,
        t: &Theme,
        ctx: &Ctx,
        card: Rect,
        hover: Option<u32>,
        ix: i32,
        ty: i32,
    ) {
        let ir = card.x + card.w - 12;
        c.text_in(
            t.text,
            12,
            true,
            ix,
            ty,
            80,
            22,
            "亮度与熄屏",
            TextAlign::Left,
            false,
        );
        let hint = self.bright_hint();
        let chip_w = 46;
        let chip_gap = 6;
        let chips_x = ir - (chip_w * 3 + chip_gap * 2);
        c.text_in(
            t.sub,
            11,
            false,
            ix + 78,
            ty,
            chips_x - (ix + 78) - 8,
            22,
            &hint,
            TextAlign::Left,
            true,
        );
        self.paint_preset_chips(ctx, card, hover, chips_x);
    }

    pub(super) fn paint_level_number(c: &Canvas, t: &Theme, ix: i32, row_y: i32, lv: u8) {
        let s = lv.to_string();
        let nw = c.text_width(32, true, &s).max(24);
        c.text_in(
            t.text,
            32,
            true,
            ix,
            row_y,
            nw + 2,
            46,
            &s,
            TextAlign::Right,
            false,
        );
        c.text_in(
            t.sub,
            13,
            true,
            ix + nw + 5,
            row_y + 10,
            18,
            30,
            "%",
            TextAlign::Left,
            false,
        );
    }

    pub(super) fn paint_level_value(&self, c: &Canvas, t: &Theme, ix: i32, row_y: i32, sel_level: Option<u8>) {
        match sel_level {
            Some(lv) => Self::paint_level_number(c, t, ix, row_y, lv),
            None => {
                // 读不到亮度 / 没选屏时不再画大号「—」（28px 粗破折号会被看成残留的滑块），
                // 改为与提示同色的小字说明当前状态
                let label = if self.sel_mon.is_empty() {
                    "未选屏"
                } else {
                    "亮度不可读"
                };
                c.text_in(
                    t.muted,
                    13,
                    false,
                    ix,
                    row_y,
                    120,
                    46,
                    label,
                    TextAlign::Left,
                    true,
                );
            }
        }
    }

    pub(super) fn paint_slider(&mut self, c: &Canvas, t: &Theme, row_y: i32, sel_level: Option<u8>) {
        let cy = row_y + 23;
        let track_bg = blend(t.accent, blend(0x7f7f7f, t.card, 28), 35);
        c.round_rect(track_bg, TRACK_X, cy - 2, TRACK_W, 4, 2);
        if let Some(lv) = sel_level {
            let fill_w = (TRACK_W as f64 * lv as f64 / 100.0).round() as i32;
            if fill_w > 0 {
                c.round_rect(t.accent, TRACK_X, cy - 2, fill_w.max(4), 4, 2);
            }
            let cx = TRACK_X + fill_w;
            // 滑块圆点：4px 轨道上只用 8px 实心点，去掉原先 18px 的粗外环
            c.ellipse(t.accent, cx - 4, cy - 4, 8, 8);
        }
        self.hits.add(slider_rect(), HIT_SLIDER);
        c.text_in(
            t.muted,
            11,
            false,
            TRACK_X + TRACK_W + 10,
            row_y,
            60,
            46,
            "松手写回",
            TextAlign::Right,
            false,
        );
    }

    pub(super) fn paint_power_buttons(
        &mut self,
        c: &Canvas,
        t: &Theme,
        ctx: &Ctx,
        ix: i32,
        py: i32,
        hover: Option<u32>,
    ) {
        // 亮灭按钮行
        let off_sel = Rect::new(ix, py, 92, 28);
        self.paint_hit_button(
            ctx,
            off_sel,
            "熄灭所选",
            Some(ICON_POWER),
            BtnKind::Normal,
            hover,
            HIT_OFF_SEL,
        );
        let on_sel = Rect::new(ix + 98, py, 92, 28);
        self.paint_hit_button(
            ctx,
            on_sel,
            "点亮所选",
            Some(ICON_MONITOR),
            BtnKind::Normal,
            hover,
            HIT_ON_SEL,
        );
        c.rect(t.divider, ix + 200, py + 5, 1, 18);
        let off_all = Rect::new(ix + 212, py, 84, 28);
        self.paint_hit_button(
            ctx,
            off_all,
            "整组熄灭",
            None,
            BtnKind::Normal,
            hover,
            HIT_OFF_ALL,
        );
        let on_all = Rect::new(ix + 304, py, 84, 28);
        self.paint_hit_button(
            ctx,
            on_all,
            "整组点亮",
            None,
            BtnKind::Normal,
            hover,
            HIT_ON_ALL,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_cancel_switch(
        &mut self,
        c: &Canvas,
        t: &Theme,
        ctx: &Ctx,
        ix: i32,
        ir: i32,
        py: i32,
        hover: Option<u32>,
    ) {
        let Some((left, name)) = self
            .switch_countdown
            .as_ref()
            .map(|s| (s.left, s.name.clone()))
        else {
            return;
        };
        let text = format!("{left} 秒后切换到「{name}」");
        let cancel_r = Rect::new(ir - 56, py, 56, 28);
        self.paint_hit_button(
            ctx,
            cancel_r,
            "取消",
            None,
            BtnKind::Normal,
            hover,
            HIT_CANCEL_SWITCH,
        );
        let text_x = ix + 304 + 84 + 8;
        c.text_in(
            t.warn,
            11,
            false,
            text_x,
            py,
            cancel_r.x - text_x - 8,
            28,
            &text,
            TextAlign::Right,
            true,
        );
    }

    pub(super) fn paint_dock_bright(
        &mut self,
        c: &Canvas,
        t: &Theme,
        hover: Option<u32>,
        _tpl: &Option<SnapshotTemplate>,
    ) {
        let card = Rect::new(CANVAS_X, 310, CANVAS_W, 140);
        let ctx = Ctx::new(c, t, t.card);
        ctx.card(card);
        let ix = card.x + 12;
        let ir = card.x + card.w - 12;
        let ty = card.y + 10;
        self.paint_bright_header(c, t, &ctx, card, hover, ix, ty);
        // 大数值 + 滑块
        let row_y = card.y + 34;
        let sel_level = self.drag_level.or_else(|| self.selected_level());
        self.paint_level_value(c, t, ix, row_y, sel_level);
        self.paint_slider(c, t, row_y, sel_level);
        ctx.divider(ix, card.y + 88, card.w - 24);
        let py = card.y + 96;
        self.paint_power_buttons(c, t, &ctx, ix, py, hover);
        if self.switch_countdown.is_some() {
            self.paint_cancel_switch(c, t, &ctx, ix, ir, py, hover);
        }
    }

    pub(super) fn paint_plan_switch(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx, ir: i32, ty: i32) {
        let plan_on = self.plan_switch_on();
        let state_text = if plan_on { "已启用" } else { "已停用" };
        let tw = c.text_width(11, false, state_text);
        let switch_x = ir - tw - 7 - 32;
        ctx.switch(switch_x, ty + 2, plan_on);
        c.text_in(
            t.sub,
            11,
            false,
            switch_x + 39,
            ty,
            tw + 6,
            22,
            state_text,
            TextAlign::Left,
            false,
        );
        self.hits.add(
            Rect::new(switch_x - 4, ty, ir - switch_x + 4, 22),
            HIT_PLAN_SWITCH,
        );
    }

    pub(super) fn paint_next_plan_line(&self, c: &Canvas, t: &Theme, ix: i32, ny: i32, inner_w: i32) {
        // 下一次提示：与计划行同源，直接使用系统任务返回的 NextRunTime
        let line = present::next_plan_line(&self.cfg, &self.plan_next, self.statuses_loaded);
        c.ellipse(t.accent, ix + 2, ny + 6, 6, 6);
        c.text_in(
            t.sub,
            11,
            false,
            ix + 14,
            ny,
            inner_w - 14,
            18,
            &line,
            TextAlign::Left,
            true,
        );
    }

    pub(super) fn plan_row_status(&self, t: &Theme, sch_id: &str) -> (String, Color) {
        let status_text: String = match self.plan_status.get(sch_id) {
            Some(s) => s.clone(),
            None if self.statuses_loaded => describe_status(None),
            None => "状态读取中".to_string(),
        };
        let sc = if status_text.contains("正常") {
            t.ok
        } else if status_text.contains("读取") || status_text.contains("未知") {
            t.muted
        } else {
            t.warn
        };
        (status_text, sc)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_plan_row(
        &self,
        c: &Canvas,
        t: &Theme,
        sch: &SnapshotSchedule,
        y: i32,
        ix: i32,
        ir: i32,
        inner_w: i32,
        selected: bool,
        hot: bool,
    ) -> Rect {
        if selected {
            c.round_rect(t.accent_soft, ix, y, inner_w, 26, 6);
        } else if hot {
            c.round_rect(t.hover_on(t.card), ix, y, inner_w, 26, 6);
        }
        c.text_in(t.text, 12, true, ix + 8, y, 46, 26, &sch.time, TextAlign::Left, false);
        let days = mb_domain::timeutil::days_label(&sch.days);
        c.text_in(t.sub, 11, false, ix + 58, y, 64, 26, &days, TextAlign::Left, true);
        let tpl_name = self.plan_tpl_name(&sch.template);
        // 状态列右缘与卡片内容右边界 ir 对齐，模板名区随之收窄避免与状态列重叠
        let status_w = 300;
        let status_x = ir - status_w;
        let name_x = ix + 128;
        let name_w = (status_x - 8 - name_x).max(120);
        c.text_in(t.text, 12, false, name_x, y, name_w, 26, tpl_name, TextAlign::Left, true);
        let (status_text, sc) = self.plan_row_status(t, &sch.id);
        c.text_in(sc, 11, false, status_x, y, status_w, 26, &status_text, TextAlign::Right, true);
        Rect::new(ix, y, inner_w, 26)
    }

    pub(super) fn plan_tpl_name<'a>(&'a self, id: &str) -> &'a str {
        self.cfg
            .snapshot_templates
            .iter()
            .find(|x| x.id == id)
            .map(|x| x.name.as_str())
            .unwrap_or("（模板已丢失）")
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_plan_rows(
        &mut self,
        c: &Canvas,
        t: &Theme,
        ix: i32,
        ir: i32,
        inner_w: i32,
        list_y: i32,
        hover: Option<u32>,
    ) {
        let save = c.save_dc();
        c.clip_rect(ix, list_y, inner_w, PLAN_LIST_H);
        if self.cfg.snapshot_schedules.is_empty() {
            c.text_in(
                t.muted,
                11,
                false,
                ix,
                list_y + 28,
                inner_w,
                20,
                "还没有定时计划",
                TextAlign::Center,
                false,
            );
        }
        let schedules = self.cfg.snapshot_schedules.clone();
        for (i, sch) in schedules.iter().enumerate() {
            let y = list_y + i as i32 * PLAN_ROW_STEP - self.plan_scroll;
            if y + 26 < list_y || y > list_y + PLAN_LIST_H {
                continue;
            }
            let id = HIT_PLAN_BASE + i as u32;
            let selected = self.selected_plan == Some(i);
            let hot = hover == Some(id);
            let r = self.paint_plan_row(c, t, sch, y, ix, ir, inner_w, selected, hot);
            self.hits.add(r, id);
        }
        c.restore_dc(save);
    }

    pub(super) fn paint_plan_actions(&mut self, ctx: &Ctx, ix: i32, card: Rect, hover: Option<u32>) {
        // 操作按钮行
        let ay = card.y + 168;
        let new_r = Rect::new(ix, ay, 94, 28);
        self.paint_hit_button(
            ctx,
            new_r,
            "新建计划",
            Some(ICON_ADD),
            BtnKind::Normal,
            hover,
            HIT_PLAN_NEW,
        );
        let run_r = Rect::new(ix + 100, ay, 94, 28);
        self.paint_hit_button(
            ctx,
            run_r,
            "立即执行",
            Some(ICON_PLAY),
            BtnKind::Normal,
            hover,
            HIT_PLAN_RUN,
        );
        let edit_r = Rect::new(ix + 200, ay, 62, 28);
        self.paint_hit_button(
            ctx,
            edit_r,
            "编辑",
            None,
            BtnKind::Normal,
            hover,
            HIT_PLAN_EDIT,
        );
        let del_r = Rect::new(ix + 268, ay, 78, 28);
        self.paint_hit_button(
            ctx,
            del_r,
            "删除",
            Some(ICON_DELETE),
            BtnKind::Danger,
            hover,
            HIT_PLAN_DEL,
        );
    }

    pub(super) fn paint_dock_plan(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let card = Rect::new(CANVAS_X, 458, CANVAS_W, 212);
        let ctx = Ctx::new(c, t, t.card);
        ctx.card(card);
        let ix = card.x + 12;
        let ir = card.x + card.w - 12;
        let inner_w = card.w - 24;
        let ty = card.y + 12;
        c.text_in(
            t.text,
            12,
            true,
            ix,
            ty,
            80,
            22,
            "定时恢复",
            TextAlign::Left,
            false,
        );
        self.paint_plan_switch(c, t, &ctx, ir, ty);
        self.paint_next_plan_line(c, t, ix, card.y + 38, inner_w);
        // 计划表
        self.paint_plan_rows(c, t, ix, ir, inner_w, card.y + 62, hover);
        self.paint_plan_actions(&ctx, ix, card, hover);
    }

    pub(super) fn paint_statusbar(&self, c: &Canvas, t: &Theme) {
        c.rect(t.divider, 0, STATUS_Y, WINDOW_W, 1);
        c.text_in(
            t.sub,
            11,
            false,
            16,
            STATUS_Y + 1,
            640,
            30,
            &self.status_text,
            TextAlign::Left,
            true,
        );
        c.text_in(
            t.muted,
            11,
            false,
            644,
            STATUS_Y + 1,
            240,
            30,
            &format!("v{APP_VERSION} · 原生 Win32"),
            TextAlign::Right,
            true,
        );
    }
}
