use super::*;

// ============================================================
// 设置对话框
// ============================================================

pub struct SettingsResult {
    pub presets: [u8; 3],
    pub restore_seconds: u8,
    pub tray_enabled: bool,
    pub autostart: bool,
    pub window_follow: bool,
}

const S_ED_PRESET0: u32 = 10;
const S_ED_PRESET1: u32 = 11;
const S_ED_PRESET2: u32 = 12;
const S_ED_RESTORE: u32 = 13;
const S_HIT_TRAY: u32 = 100;
const S_HIT_FOLLOW: u32 = 101;
const S_HIT_AUTO: u32 = 103;
const S_HIT_UPDATE: u32 = 104;

const SETTINGS_W: i32 = 500;
const SETTINGS_H: i32 = 584;

pub struct SettingsDialog {
    cfg: Config,
    dir: String,
    result: Rc<RefCell<Option<SettingsResult>>>,
    request_update: Rc<RefCell<bool>>,
    sheet: Sheet,
    edits: [Hwnd; 4],
    tray: bool,
    follow: bool,
    auto: bool,
    hover: Option<u32>,
    hits: HitMap,
}

impl SettingsDialog {
    pub fn new(
        cfg: Config,
        dir: String,
        autostart_initial: bool,
        result: Rc<RefCell<Option<SettingsResult>>>,
        request_update: Rc<RefCell<bool>>,
    ) -> Self {
        let tray = cfg.tray_enabled;
        let follow = cfg.window_follow;
        Self {
            cfg,
            dir,
            result,
            request_update,
            sheet: Sheet::new(),
            edits: [0; 4],
            tray,
            follow,
            auto: autostart_initial,
            hover: None,
            hits: HitMap::new(),
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        // 输入框外框位置（EDIT 子控件放在框内）
        let p0 = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_PRESET0,
            &self.cfg.presets[0].to_string(),
            Rect::new(28, 197, 112, 28),
        );
        let p1 = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_PRESET1,
            &self.cfg.presets[1].to_string(),
            Rect::new(170, 197, 112, 28),
        );
        let p2 = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_PRESET2,
            &self.cfg.presets[2].to_string(),
            Rect::new(312, 197, 112, 28),
        );
        let rs = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_RESTORE,
            &self.cfg.restore_seconds.to_string(),
            Rect::new(28, 263, 112, 28),
        );
        self.edits = [p0, p1, p2, rs];
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        let Some(p0) = parse_range(&ui::get_text(self.edits[0]), 0, 100) else {
            message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(p1) = parse_range(&ui::get_text(self.edits[1]), 0, 100) else {
            message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(p2) = parse_range(&ui::get_text(self.edits[2]), 0, 100) else {
            message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(sec) = parse_range(&ui::get_text(self.edits[3]), 0, 60) else {
            message_box(
                hwnd,
                "输入不合法",
                "切换场景倒计时秒数必须是 0-60 的整数。",
                true,
            );
            return;
        };
        *self.result.borrow_mut() = Some(SettingsResult {
            presets: [p0 as u8, p1 as u8, p2 as u8],
            restore_seconds: sec as u8,
            tray_enabled: self.tray,
            autostart: self.auto,
            window_follow: self.follow,
        });
        ui::destroy_window(hwnd);
    }

    fn paint(&mut self, hwnd: Hwnd) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        let base = t.dialog_bg;
        c.fill(base);
        self.hits.clear();
        let hover = self.hover;
        let ctx = Ctx::new(&c, &t, base);
        self.paint_tray_group(&c, &t, &ctx, hover);
        self.paint_levels_group(&c, &t, &ctx);
        self.paint_startup_group(&c, &t, &ctx, hover);
        self.paint_about_group(&c, &t, &ctx, hover);
        paint_foot(&c, &t, SETTINGS_W, SETTINGS_H, "确定", Some("取消"), hover, &mut self.hits);
        c.end();
    }

    /// 界面与托盘分组。
    fn paint_tray_group(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx, hover: Option<u32>) {
        paint_group(c, t, Rect::new(16, 42, 468, 92), "界面与托盘");
        let label1 = "关闭窗口时最小化到托盘";
        ctx.checkbox(28, 72, 24, label1, self.tray, hover == Some(S_HIT_TRAY), true);
        let w1 = 28 + 22 + c.text_width(12, false, label1) + 6;
        self.hits.add(Rect::new(28, 72, w1, 24), S_HIT_TRAY);
        let label2 = "主屏交接时跟随窗口";
        ctx.checkbox(28, 100, 24, label2, self.follow, hover == Some(S_HIT_FOLLOW), true);
        let w2 = 28 + 22 + c.text_width(12, false, label2) + 6;
        self.hits.add(Rect::new(28, 100, w2, 24), S_HIT_FOLLOW);
    }

    /// 亮度与恢复分组。
    fn paint_levels_group(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx) {
        paint_group(c, t, Rect::new(16, 142, 468, 162), "亮度与恢复");
        let labels = ["预设值 1", "预设值 2", "预设值 3"];
        let xs = [28, 170, 312];
        for i in 0..3 {
            c.text_in(t.sub, 12, false, xs[i], 176, 112, 18, labels[i], TextAlign::Left, false);
            ctx.input_box(Rect::new(xs[i], 196, 112, 28));
            c.text_in(t.sub, 12, false, xs[i] + 118, 196, 14, 28, "%", TextAlign::Left, false);
        }
        let note = "切换场景倒计时秒数（0–60，默认 3）";
        c.text_in(t.sub, 12, false, 28, 242, 420, 18, note, TextAlign::Left, false);
        ctx.input_box(Rect::new(28, 262, 112, 28));
        c.text_in(t.sub, 12, false, 146, 262, 14, 28, "秒", TextAlign::Left, false);
    }

    /// 启动分组。
    fn paint_startup_group(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx, hover: Option<u32>) {
        paint_group(c, t, Rect::new(16, 312, 468, 104), "启动");
        let label4 = "开机自启动（登录后最小化到托盘，仅修正任务配置，不改亮度/熄屏）";
        ctx.checkbox(28, 338, 24, label4, self.auto, hover == Some(S_HIT_AUTO), true);
        let w4 = (28 + 22 + c.text_width(12, false, label4) + 6).min(456);
        self.hits.add(Rect::new(28, 338, w4, 24), S_HIT_AUTO);
        let dir_note = format!("配置目录：{}", self.dir);
        c.text_wrap(t.muted, 11, false, 28, 368, 440, 36, &dir_note);
    }

    /// 关于分组。
    fn paint_about_group(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx, hover: Option<u32>) {
        paint_group(c, t, Rect::new(16, 424, 468, 98), "关于");
        let ver = format!(
            "版本 {} · 原生 Win32 界面（无 Python/WebView）",
            mb_domain::APP_VERSION
        );
        c.text_in(t.sub, 12, false, 28, 450, 440, 18, &ver, TextAlign::Left, true);
        c.text_in(t.sub, 11, false, 28, 468, 440, 18, "内置在线检查、下载与原生替换，可一键升级。", TextAlign::Left, true);
        let upd_r = Rect::new(28, 486, 92, 26);
        ctx.button(upd_r, "检查更新", None, BtnKind::Normal, true, hover == Some(S_HIT_UPDATE), false);
        self.hits.add(upd_r, S_HIT_UPDATE);
    }

    fn on_hover(&mut self, hwnd: Hwnd, lparam: isize) {
        let (x, y) = cursor_logical(hwnd, lparam);
        let h = self.hits.hit(x, y);
        if h != self.hover {
            self.hover = h;
            ui::invalidate(hwnd);
        }
        ui::set_cursor_hand(h.is_some());
    }

    fn on_click(&mut self, hwnd: Hwnd, lparam: isize) {
        let (x, y) = cursor_logical(hwnd, lparam);
        match self.hits.hit(x, y) {
            Some(HIT_CANCEL) => ui::destroy_window(hwnd),
            Some(HIT_OK) => self.confirm(hwnd),
            Some(S_HIT_TRAY) => {
                self.tray = !self.tray;
                ui::invalidate(hwnd);
            }
            Some(S_HIT_FOLLOW) => {
                self.follow = !self.follow;
                ui::invalidate(hwnd);
            }
            Some(S_HIT_AUTO) => {
                self.auto = !self.auto;
                ui::invalidate(hwnd);
            }
            Some(S_HIT_UPDATE) => {
                *self.request_update.borrow_mut() = true;
                ui::destroy_window(hwnd);
            }
            _ => {}
        }
    }
}

impl WindowHandler for SettingsDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        const WM_CREATE_MSG: u32 = 0x0001;
        match msg {
            WM_CREATE_MSG => {
                self.build(hwnd);
                Some(0)
            }
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                self.paint(hwnd);
                Some(0)
            }
            ui::WM_MOUSEMOVE_MSG => {
                self.on_hover(hwnd, lparam);
                Some(0)
            }
            ui::WM_LBUTTONUP_MSG => {
                self.on_click(hwnd, lparam);
                Some(0)
            }
            ui::WM_KEYDOWN_MSG => {
                if wparam == ui::VK_RETURN {
                    self.confirm(hwnd);
                } else if wparam == ui::VK_ESCAPE {
                    ui::destroy_window(hwnd);
                }
                Some(0)
            }
            ui::WM_CLOSE => {
                ui::destroy_window(hwnd);
                Some(0)
            }
            ui::WM_DPICHANGED_MSG => {
                ui::fit_client_logical(hwnd, SETTINGS_W, SETTINGS_H);
                self.sheet.relayout(hwnd);
                None
            }
            _ => None,
        }
    }
}
