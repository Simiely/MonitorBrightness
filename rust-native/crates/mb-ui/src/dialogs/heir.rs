use super::*;

const HD_HIT_ROW_BASE: u32 = 300;

const HD_W: i32 = 400;

pub struct HeirDialog {
    candidates: Vec<mb_service::monitors::HeirCandidate>,
    labels: Vec<String>,
    selected: usize,
    result: Rc<RefCell<Option<String>>>,
    hover: Option<u32>,
    hits: HitMap,
}

impl HeirDialog {
    pub fn dialog_height(candidates: &[mb_service::monitors::HeirCandidate]) -> i32 {
        174 + 62 * candidates.len().max(1) as i32
    }

    pub fn new(
        cfg: &Config,
        candidates: Vec<mb_service::monitors::HeirCandidate>,
        result: Rc<RefCell<Option<String>>>,
    ) -> Self {
        let labels = candidates
            .iter()
            .map(|c| crate::present::monitor_name(cfg, &c.anchor, &c.label))
            .collect();
        Self {
            candidates,
            labels,
            selected: 0,
            result,
            hover: None,
            hits: HitMap::new(),
        }
    }

    fn confirm(&self, hwnd: Hwnd) {
        if let Some(c) = self.candidates.get(self.selected) {
            *self.result.borrow_mut() = Some(c.anchor.clone());
        }
        ui::destroy_window(hwnd);
    }

    fn paint(&mut self, hwnd: Hwnd, h: i32) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        let base = t.dialog_bg;
        c.fill(base);
        self.hits.clear();
        let hover = self.hover;
        Self::paint_warn_banner(&c, &t);
        let mut y = 106;
        for (i, cand) in self.candidates.iter().enumerate() {
            let sel = i == self.selected;
            let hot = hover == Some(HD_HIT_ROW_BASE + i as u32);
            Self::paint_candidate_row(&c, &t, &self.labels[i], cand, y, sel, hot);
            self.hits.add(Rect::new(16, y, 368, 56), HD_HIT_ROW_BASE + i as u32);
            y += 62;
        }
        paint_foot(&c, &t, HD_W, h, "熄灭并继续", Some("取消"), hover, &mut self.hits);
        c.end();
    }

    fn paint_warn_banner(c: &Canvas, t: &Theme) {
        let warn_bg = crate::theme::blend(t.warn, t.dialog_bg, 12);
        c.round_rect(warn_bg, 16, 44, 368, 54, 6);
        c.icon(t.warn, 14, 24, 52, 16, 16, '\u{E7BA}');
        let msg = "即将熄灭当前主显示器。请选择接管主屏的显示器，桌面与窗口会转移到所选屏幕。";
        c.text_wrap(t.text, 12, false, 46, 50, 330, 44, msg);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_candidate_row(
        c: &Canvas,
        t: &Theme,
        label: &str,
        cand: &mb_service::monitors::HeirCandidate,
        y: i32,
        sel: bool,
        hot: bool,
    ) {
        let r = Rect::new(16, y, 368, 56);
        if sel {
            c.round_rect(t.accent_soft, r.x, r.y, r.w, r.h, 6);
            c.round_stroke(t.accent, r.x, r.y, r.w, r.h, 6, 1);
        } else {
            let bg = if hot { t.btn_hover } else { t.card };
            c.round_rect(bg, r.x, r.y, r.w, r.h, 6);
            c.round_stroke(t.card_border, r.x, r.y, r.w, r.h, 6, 1);
        }
        c.ring(t.accent, 28, y + 20, 16, 16, 1);
        if sel {
            c.ellipse(t.accent, 32, y + 24, 8, 8);
        }
        c.text_in(t.text, 13, true, 52, y + 9, 320, 20, label, TextAlign::Left, true);
        let sub = format!(
            "{} · 当前{}",
            if cand.vdd { "虚拟屏" } else { "物理屏" },
            if cand.active { "已点亮" } else { "已熄灭 · 接任后将点亮" }
        );
        c.text_in(t.sub, 12, false, 52, y + 30, 320, 18, &sub, TextAlign::Left, true);
    }
}

impl WindowHandler for HeirDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        match msg {
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                let h = Self::dialog_height(&self.candidates);
                self.paint(hwnd, h);
                Some(0)
            }
            ui::WM_MOUSEMOVE_MSG => {
                let (x, y) = cursor_logical(hwnd, lparam);
                let h = self.hits.hit(x, y);
                if h != self.hover {
                    self.hover = h;
                    ui::invalidate(hwnd);
                }
                ui::set_cursor_hand(h.is_some());
                Some(0)
            }
            ui::WM_LBUTTONUP_MSG => {
                let (x, y) = cursor_logical(hwnd, lparam);
                match self.hits.hit(x, y) {
                    Some(HIT_CANCEL) => ui::destroy_window(hwnd),
                    Some(HIT_OK) => self.confirm(hwnd),
                    Some(id) if (HD_HIT_ROW_BASE..HD_HIT_ROW_BASE + 64).contains(&id) => {
                        let i = (id - HD_HIT_ROW_BASE) as usize;
                        if i < self.candidates.len() {
                            self.selected = i;
                            ui::invalidate(hwnd);
                        }
                    }
                    _ => {}
                }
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
            _ => None,
        }
    }
}
