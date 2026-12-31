use super::*;

impl App {
    pub(super) fn paint(&mut self, hwnd: Hwnd) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        c.fill(t.window_bg);
        self.hits.clear();
        let hover = self.hover;
        self.paint_topbar(&c, &t, hover);
        self.paint_sidebar(&c, &t, hover);
        self.paint_canvas(&c, &t, hover);
        self.paint_statusbar(&c, &t);
        c.end();
    }

    pub(super) fn paint_topbar_brand(c: &Canvas, t: &Theme) {
        c.round_rect(t.accent, 16, 9, 26, 26, 6);
        c.icon(t.accent_fg, 14, 16, 9, 26, 26, ICON_MONITOR);
        c.text_in(
            t.text,
            14,
            true,
            51,
            9,
            44,
            26,
            "场景台",
            TextAlign::Left,
            false,
        );
        let title_w = c.text_width(14, true, "场景台");
        let sub = format!("v{APP_VERSION}");
        c.text_in(
            t.muted,
            11,
            false,
            51 + title_w + 8,
            9,
            500,
            26,
            &sub,
            TextAlign::Left,
            true,
        );
    }

    pub(super) fn paint_keep_awake(
        &mut self,
        c: &Canvas,
        t: &Theme,
        ctx: &Ctx,
        hover: Option<u32>,
        start: i32,
    ) {
        // 「不息屏」滑块开关：紧挨「设置」左侧（文字 + 32×17 拨动开关）
        let ka_text = "不息屏";
        let ka_tw = c.text_width(11, true, ka_text);
        let ka_switch_x = start - 12 - 32;
        let ka_text_x = ka_switch_x - 6 - ka_tw;
        if hover == Some(HIT_KEEP_AWAKE) {
            c.round_rect(
                t.hover_on(t.window_bg),
                ka_text_x - 6,
                7,
                32 + 6 + ka_tw + 12,
                30,
                6,
            );
        }
        ctx.switch(ka_switch_x, 13, self.cfg.keep_awake);
        c.text_in(
            if self.cfg.keep_awake { t.accent } else { t.sub },
            11,
            self.cfg.keep_awake,
            ka_text_x,
            9,
            ka_tw + 2,
            26,
            ka_text,
            TextAlign::Left,
            true,
        );
        self.hits.add(
            Rect::new(ka_text_x - 6, 6, 32 + 6 + ka_tw + 14, 32),
            HIT_KEEP_AWAKE,
        );
    }

    pub(super) fn paint_topbar(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let ctx = Ctx::new(c, t, t.window_bg);
        Self::paint_topbar_brand(c, t);
        let specs: [(u32, &str, char); 3] = [
            (HIT_SETTINGS, "设置", ICON_SETTINGS),
            (HIT_HELP, "说明", ICON_HELP),
            (HIT_UPDATE, "更新", ICON_UPDATE),
        ];
        let bw = 66;
        let gap = 4;
        let start = WINDOW_W - 16 - (bw * 3 + gap * 2);
        self.paint_keep_awake(c, t, &ctx, hover, start);
        for (i, (id, label, icon)) in specs.iter().enumerate() {
            let r = Rect::new(start + i as i32 * (bw + gap), 9, bw, 26);
            ctx.button(
                r,
                label,
                Some(*icon),
                BtnKind::Subtle,
                true,
                hover == Some(*id),
                false,
            );
            self.hits.add(r, *id);
        }
    }

    pub(super) fn paint_sidebar_header(&self, c: &Canvas, t: &Theme) {
        c.text_in(
            t.sub,
            11,
            true,
            16,
            54,
            100,
            16,
            "场景簿",
            TextAlign::Left,
            false,
        );
        c.text_in(
            t.muted,
            11,
            false,
            120,
            54,
            60,
            16,
            &format!("{} 个", self.cfg.snapshot_templates.len()),
            TextAlign::Right,
            false,
        );
    }

    pub(super) fn paint_tpl_icon(c: &Canvas, t: &Theme, y: i32, selected: bool, sb: Color) {
        let bg = if selected { t.accent_soft } else { blend(0x7f7f7f, sb, 12) };
        c.round_rect(bg, 18, y + 9, 26, 26, 6);
        let fg = if selected { t.accent } else { t.sub };
        c.icon(fg, 13, 18, y + 9, 26, 26, ICON_FOLDER);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_template_card(
        c: &Canvas,
        t: &Theme,
        tpl: &SnapshotTemplate,
        y: i32,
        i: usize,
        selected_tpl: Option<usize>,
        sb: Color,
        hover: Option<u32>,
        hits: &mut HitMap,
    ) {
        let id = HIT_TPL_BASE + i as u32;
        let selected = selected_tpl == Some(i);
        let hot = hover == Some(id);
        let r = Rect::new(10, y, 176, 44);
        if selected {
            c.round_rect(t.card, r.x, r.y, r.w, r.h, 7);
            c.round_stroke(t.card_border, r.x, r.y, r.w, r.h, 7, 1);
        } else if hot {
            c.round_rect(blend(0x7f7f7f, sb, 10), r.x, r.y, r.w, r.h, 7);
        }
        Self::paint_tpl_icon(c, t, y, selected, sb);
        c.text_in(
            t.text,
            12,
            true,
            52,
            y + 5,
            122,
            18,
            &tpl.name,
            TextAlign::Left,
            true,
        );
        c.text_in(
            t.sub,
            11,
            false,
            52,
            y + 22,
            122,
            16,
            &present::template_short_summary(tpl),
            TextAlign::Left,
            true,
        );
        if selected {
            c.ellipse(t.accent, 172, y + 19, 6, 6);
        }
        hits.add(r, id);
    }

    pub(super) fn paint_sidebar_footer(&mut self, ctx: &Ctx, hover: Option<u32>) {
        // 底部按钮
        let cap_r = Rect::new(10, STATUS_Y - 40, 116, 30);
        ctx.button(
            cap_r,
            "抓取当前",
            Some(ICON_ADD),
            BtnKind::Normal,
            true,
            hover == Some(HIT_CAPTURE),
            false,
        );
        self.hits.add(cap_r, HIT_CAPTURE);
        let more_r = Rect::new(132, STATUS_Y - 40, 54, 30);
        ctx.button(
            more_r,
            "",
            Some(ICON_MORE),
            BtnKind::Subtle,
            true,
            hover == Some(HIT_TPL_MORE),
            false,
        );
        self.hits.add(more_r, HIT_TPL_MORE);
    }

    pub(super) fn paint_sidebar(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let sb = t.sidebar_bg();
        c.rect(sb, 0, TOPBAR_H, SIDEBAR_W, STATUS_Y - TOPBAR_H);
        c.rect(t.divider, SIDEBAR_W, TOPBAR_H, 1, STATUS_Y - TOPBAR_H);
        let ctx = Ctx::new(c, t, sb);
        self.paint_sidebar_header(c, t);
        // 场景卡片列表（裁剪 + 滚轮滚动）
        let save = c.save_dc();
        c.clip_rect(0, TPL_LIST_Y, SIDEBAR_W, TPL_LIST_H);
        for (i, tpl) in self.cfg.snapshot_templates.iter().enumerate() {
            let y = TPL_LIST_Y + i as i32 * TPL_ITEM_STEP - self.tpl_scroll;
            if y + 44 < TPL_LIST_Y || y > TPL_LIST_Y + TPL_LIST_H {
                continue;
            }
            Self::paint_template_card(
                c,
                t,
                tpl,
                y,
                i,
                self.selected_tpl,
                sb,
                hover,
                &mut self.hits,
            );
        }
        c.restore_dc(save);
        self.paint_sidebar_footer(&ctx, hover);
    }

    pub(super) fn paint_canvas_title(c: &Canvas, t: &Theme, tpl: &Option<SnapshotTemplate>) {
        match tpl {
            None => {
                c.text_in(
                    t.text,
                    16,
                    true,
                    CANVAS_X,
                    46,
                    500,
                    24,
                    "未选择场景",
                    TextAlign::Left,
                    true,
                );
                c.text_in(
                    t.sub,
                    11,
                    false,
                    CANVAS_X,
                    71,
                    520,
                    18,
                    "点「抓取当前」保存当前布局",
                    TextAlign::Left,
                    true,
                );
            }
            Some(tp) => {
                c.text_in(
                    t.text,
                    16,
                    true,
                    CANVAS_X,
                    46,
                    500,
                    24,
                    &tp.name,
                    TextAlign::Left,
                    true,
                );
                c.text_in(
                    t.sub,
                    11,
                    false,
                    CANVAS_X,
                    71,
                    520,
                    18,
                    &present::template_summary(tp),
                    TextAlign::Left,
                    true,
                );
            }
        }
    }

    pub(super) fn paint_strip_buttons(&mut self, ctx: &Ctx, restore_r: Rect, store_r: Rect, hover: Option<u32>) {
        ctx.button(
            restore_r,
            "应用场景",
            None,
            BtnKind::Normal,
            true,
            hover == Some(HIT_RESTORE_SCENE),
            false,
        );
        self.hits.add(restore_r, HIT_RESTORE_SCENE);
        ctx.button(
            store_r,
            "保存配置",
            None,
            BtnKind::Primary,
            true,
            hover == Some(HIT_STORE_SCENE),
            false,
        );
        self.hits.add(store_r, HIT_STORE_SCENE);
    }

    pub(super) fn paint_strip_bg(c: &Canvas, t: &Theme, strip: Rect, base: Color, bg_a: u32, bd_a: u32) {
        let r = Rect::new(strip.x, strip.y, strip.w, strip.h);
        c.round_rect(blend(base, t.window_bg, bg_a), r.x, r.y, r.w, r.h, 6);
        c.round_stroke(blend(base, t.window_bg, bd_a), r.x, r.y, r.w, r.h, 6, 1);
    }

    pub(super) fn paint_mismatch_strip(
        &mut self,
        c: &Canvas,
        t: &Theme,
        ctx: &Ctx,
        tp: &SnapshotTemplate,
        hover: Option<u32>,
    ) {
        let matched = self.live.is_empty() || present::template_matches(tp, &self.live);
        let strip = Rect::new(CANVAS_X, 96, CANVAS_W, 30);
        let base = if matched { t.ok } else { t.warn };
        let (bg_a, bd_a) = if matched { (10, 30) } else { (11, 35) };
        Self::paint_strip_bg(c, t, strip, base, bg_a, bd_a);
        let (icon, text) = if matched {
            (ICON_CHECK, format!("当前画面与「{}」一致", tp.name))
        } else {
            (ICON_WARN, format!("当前画面与「{}」不一致", tp.name))
        };
        c.icon(base, 12, strip.x + 8, strip.y, 16, strip.h, icon);
        if matched {
            c.text_in(
                t.text,
                11,
                false,
                strip.x + 28,
                strip.y,
                strip.w - 36,
                strip.h,
                &text,
                TextAlign::Left,
                true,
            );
            return;
        }
        let store_r = Rect::new(strip.x + strip.w - 8 - 84, strip.y + 3, 84, 24);
        let restore_r = Rect::new(store_r.x - 6 - 78, strip.y + 3, 78, 24);
        c.text_in(
            t.text,
            11,
            false,
            strip.x + 28,
            strip.y,
            restore_r.x - (strip.x + 28) - 8,
            strip.h,
            &text,
            TextAlign::Left,
            true,
        );
        self.paint_strip_buttons(ctx, restore_r, store_r, hover);
    }

    pub(super) fn paint_canvas(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let tpl = self
            .selected_tpl
            .and_then(|i| self.cfg.snapshot_templates.get(i))
            .cloned();
        let ctx = Ctx::new(c, t, t.window_bg);
        // 头部
        Self::paint_canvas_title(c, t, &tpl);
        let quick_r = Rect::new(748, 52, 136, 30);
        ctx.button(
            quick_r,
            "调整当前场景",
            Some(ICON_TUNE),
            BtnKind::Primary,
            tpl.is_some(),
            hover == Some(HIT_QUICK),
            false,
        );
        if tpl.is_some() {
            self.hits.add(quick_r, HIT_QUICK);
        }
        // 偏离提示条
        if let Some(tp) = &tpl {
            self.paint_mismatch_strip(c, t, &ctx, tp, hover);
        }
        self.paint_stage(c, t, hover);
        self.paint_stage_status(c, t);
        self.paint_dock_bright(c, t, hover, &tpl);
        self.paint_dock_plan(c, t, hover);
    }

    pub(super) fn stage_sizes(monitors: &[MonitorRow]) -> Vec<(i32, i32)> {
        monitors
            .iter()
            .take(4)
            .map(|m| {
                if m.primary {
                    (164, 92)
                } else if m.brightness.is_some() {
                    (128, 72)
                } else {
                    (104, 60)
                }
            })
            .collect()
    }

    pub(super) fn paint_screen_frame(c: &Canvas, t: &Theme, x: i32, display_y: i32, w: i32, h: i32) -> Rect {
        let bezel = Rect::new(x - 5, display_y - 5, w + 10, h + 10);
        c.round_rect(t.bezel, bezel.x, bezel.y, bezel.w, bezel.h, 8);
        // 枚举到的显示器按「点亮」呈现；亮度读不到时数值显示 —（不伪造熄灭）
        c.round_rect(t.screen_on, x, display_y, w, h, 4);
        let mw = ((w as f64) * 0.46) as i32;
        let mh = ((h as f64) * 0.56) as i32;
        let wx = x + (w - mw) / 2;
        let wy = display_y + (h - mh) / 2;
        let win_bg = if t.dark { 0x3a4049 } else { 0xf7fafd };
        c.round_rect(win_bg, wx, wy, mw, mh, 3);
        let bar = if t.dark { 0x9fb3c8 } else { 0x9bb4cc };
        c.rect(bar, wx + 4, wy + 4, mw - 8, 2);
        for k in 0..3 {
            let lw = (mw - 8) / 4;
            c.rect(
                blend(bar, win_bg, 55),
                wx + 4 + k * ((mw - 8) / 3),
                wy + 9,
                lw,
                2,
            );
        }
        bezel
    }

    pub(super) fn paint_screen_outline(c: &Canvas, t: &Theme, bezel: Rect, selected: bool, hot: bool) {
        if selected {
            c.round_stroke(
                t.accent,
                bezel.x - 1,
                bezel.y - 1,
                bezel.w + 2,
                bezel.h + 2,
                9,
                2,
            );
        } else if hot {
            c.round_stroke(
                blend(t.accent, t.window_bg, 45),
                bezel.x - 1,
                bezel.y - 1,
                bezel.w + 2,
                bezel.h + 2,
                9,
                1,
            );
        }
    }

    pub(super) fn paint_monitor_stand(c: &Canvas, t: &Theme, x: i32, w: i32, bezel: Rect) -> i32 {
        let stand_w = (w / 4).max(26);
        let stand_x = x + (w - stand_w) / 2;
        let stand_y = bezel.y + bezel.h;
        let stand_c = if t.dark { 0x2e3136 } else { 0x3a3d42 };
        let base_c = if t.dark { 0x2a2c30 } else { 0x33363b };
        c.rect(stand_c, stand_x, stand_y, stand_w, 7);
        let base_w = ((w as f64) * 0.42) as i32;
        c.round_rect(base_c, x + (w - base_w) / 2, stand_y + 7, base_w, 4, 2);
        stand_y
    }

    pub(super) fn monitor_tag_metrics(c: &Canvas, m: &MonitorRow, short: &str, lv_text: &str) -> (i32, i32, i32, i32, i32) {
        let name_w = c.text_width(11, true, short).min(112);
        let pr_w = if m.primary {
            c.text_width(10, false, "主屏") + 10
        } else {
            0
        };
        let lv_w = c.text_width(11, true, lv_text);
        let tag_w =
            8 + 6 + 5 + name_w + if m.primary { 4 + pr_w + 4 } else { 0 } + 6 + lv_w + 8;
        let tag_h = 22;
        (name_w, pr_w, lv_w, tag_w, tag_h)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_monitor_tag(
        &self,
        c: &Canvas,
        t: &Theme,
        m: &MonitorRow,
        x: i32,
        w: i32,
        stand_y: i32,
        selected: bool,
    ) -> (i32, i32, i32, i32) {
        let short = present::monitor_name(&self.cfg, &m.anchor, &m.label);
        let lv_text = match m.brightness {
            Some(b) => format!("{b}%"),
            None => "—".to_string(),
        };
        let (name_w, pr_w, lv_w, tag_w, tag_h) = Self::monitor_tag_metrics(c, m, &short, &lv_text);
        let tag_x = x + (w - tag_w) / 2;
        let tag_y = stand_y + 7 + 4 + 7;
        let tag_bg = if selected { t.accent_soft } else { blend(0x7f7f7f, t.window_bg, 10) };
        c.round_rect(tag_bg, tag_x, tag_y, tag_w, tag_h, 11);
        let dotc = if m.brightness.is_some() { t.ok } else { t.muted };
        c.ellipse(dotc, tag_x + 8, tag_y + (tag_h - 6) / 2, 6, 6);
        let mut tx = tag_x + 8 + 6 + 5;
        c.text_in(t.text, 11, true, tx, tag_y, name_w, tag_h, &short, TextAlign::Left, true);
        tx += name_w;
        if m.primary {
            tx = Self::paint_primary_badge(c, t, tag_bg, tx, tag_y, pr_w);
        }
        tx += 2;
        let lv_c = if m.brightness.is_some() { t.accent } else { t.muted };
        c.text_in(lv_c, 11, true, tx, tag_y, lv_w + 6, tag_h, &lv_text, TextAlign::Left, false);
        (tag_x, tag_y, tag_w, tag_h)
    }

    pub(super) fn paint_primary_badge(
        c: &Canvas,
        t: &Theme,
        tag_bg: Color,
        tx: i32,
        tag_y: i32,
        pr_w: i32,
    ) -> i32 {
        let x = tx + 4;
        c.round_rect(blend(0x7f7f7f, tag_bg, 13), x, tag_y + 3, pr_w, 16, 3);
        c.text_in(t.sub, 10, false, x, tag_y + 3, pr_w, 16, "主屏", TextAlign::Center, false);
        x + pr_w + 4
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_one_monitor(
        &mut self,
        c: &Canvas,
        t: &Theme,
        i: usize,
        x: i32,
        display_y: i32,
        w: i32,
        h: i32,
        selected: bool,
        hot: bool,
    ) {
        let bezel = Self::paint_screen_frame(c, t, x, display_y, w, h);
        Self::paint_screen_outline(c, t, bezel, selected, hot);
        let stand_y = Self::paint_monitor_stand(c, t, x, w, bezel);
        let m = &self.monitors[i];
        let (tag_x, tag_y, tag_w, tag_h) =
            self.paint_monitor_tag(c, t, m, x, w, stand_y, selected);
        let (body_hr, tag_hr) = monitor_hit_rects(bezel, tag_x, tag_y, tag_w, tag_h);
        self.hits.add(body_hr, HIT_MON_BASE + i as u32);
        // 标签后加，命中优先于本体：仅标签双击触发重命名
        self.hits.add(tag_hr, HIT_MON_TAG_BASE + i as u32);
    }

    pub(super) fn paint_stage(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let area = Rect::new(CANVAS_X, 134, CANVAS_W, 150);
        if self.monitors.is_empty() {
            c.text_in(
                t.muted,
                12,
                false,
                area.x,
                area.y + 60,
                area.w,
                20,
                "正在读取显示器状态…",
                TextAlign::Center,
                false,
            );
            return;
        }
        let n = self.monitors.len().min(4);
        let sizes = Self::stage_sizes(&self.monitors);
        let gap = 18;
        let total: i32 = sizes.iter().map(|s| s.0).sum::<i32>() + gap * (n as i32 - 1);
        let mut x = area.x + (area.w - total).max(0) / 2;
        if total > area.w {
            x = area.x;
        }
        let save = c.save_dc();
        // 选中描边比屏幕外框再外扩 1px，裁剪区域需向上留出余量，否则顶边会被裁掉
        c.clip_rect(area.x, area.y - 4, area.w, area.h + 4);
        for (i, &(w, h)) in sizes.iter().take(n).enumerate() {
            let id = HIT_MON_BASE + i as u32;
            let selected = self.sel_mon.contains(&i);
            let hot = hover == Some(id) || hover == Some(HIT_MON_TAG_BASE + i as u32);
            let display_y = area.y + 4 + (92 - h) / 2;
            self.paint_one_monitor(c, t, i, x, display_y, w, h, selected, hot);
            x += w + gap;
        }
        c.restore_dc(save);
    }

    pub(super) fn verdict_dot_color(t: &Theme, v0: &str) -> Color {
        if v0.is_empty() {
            t.muted
        } else if v0.contains("点亮") || v0.contains("活动") || v0.contains("已读取") {
            t.ok
        } else {
            t.warn
        }
    }

    pub(super) fn evidence_short(v1: &str) -> &str {
        if v1.is_empty() {
            "当场读取"
        } else {
            v1.split('｜').next().unwrap_or(v1).trim_start_matches("依据：")
        }
    }
}
