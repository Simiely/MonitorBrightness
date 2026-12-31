//! 自绘模态对话框：设置、定时计划编辑、主屏交接。
//!
//! 窗口本体全部 GDI 自绘；只有文本输入保留原生 EDIT 子控件（中文输入法需要）。

use std::cell::RefCell;
use std::rc::Rc;

use mb_config::Config;
use mb_domain::model::SnapshotSchedule;
use mb_domain::timeutil::{days_label, normalize_days, normalize_time_input};
use mb_platform::paint::{Canvas, TextAlign};
use mb_platform::ui::{self, Hwnd, WindowHandler};

use crate::kit::{BtnKind, Ctx, HitMap, Rect};
use crate::msgbox::message_box;
use crate::theme::Theme;

// ---- 公共命中 id ------------------------------------------------------------

const HIT_CANCEL: u32 = 901;
const HIT_OK: u32 = 902;

pub fn parse_range(text: &str, lo: i64, hi: i64) -> Option<i64> {
    let v: i64 = text.trim().parse().ok()?;
    if v < lo || v > hi {
        None
    } else {
        Some(v)
    }
}

/// 逻辑像素矩形表，用于 DPI 变化后重排 EDIT 子控件。
#[derive(Default)]
pub struct Sheet {
    rects: Vec<(Hwnd, i32, i32, i32, i32)>,
}

impl Sheet {
    pub fn new() -> Self {
        Self { rects: Vec::new() }
    }

    pub fn add(&mut self, hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
        if hwnd != 0 {
            self.rects.push((hwnd, x, y, w, h));
        }
        hwnd
    }

    pub fn relayout(&self, dialog: Hwnd) {
        let dpi = ui::dpi_of(dialog).max(96);
        for &(ctrl, x, y, w, h) in &self.rects {
            ui::move_window(
                ctrl,
                ui::scale(dpi, x),
                ui::scale(dpi, y),
                ui::scale(dpi, w),
                ui::scale(dpi, h),
            );
            ui::apply_system_font(ctrl, dpi);
        }
    }
}

/// 在圆角输入框内放一个原生 EDIT（仅文本输入用）。
fn field_edit(parent: Hwnd, sheet: &mut Sheet, id: u32, text: &str, r: Rect) -> Hwnd {
    let e = ui::edit_flat(parent, id, text, r.x + 3, r.y + 2, r.w - 6, r.h - 4).unwrap_or(0);
    sheet.add(e, r.x + 3, r.y + 2, r.w - 6, r.h - 4);
    e
}

fn cursor_logical(hwnd: Hwnd, lparam: isize) -> (i32, i32) {
    let (px, py) = ui::mouse_xy(lparam);
    let dpi = ui::dpi_of(hwnd).max(96);
    (ui::to_logical(dpi, px), ui::to_logical(dpi, py))
}

/// 对话框底部：分隔线 + 右对齐按钮（取消在左、主按钮在右）。
#[allow(clippy::too_many_arguments)]
fn paint_foot(
    c: &Canvas,
    t: &Theme,
    w: i32,
    h: i32,
    ok_label: &str,
    cancel_label: Option<&str>,
    hover: Option<u32>,
    hits: &mut HitMap,
) {
    let div_y = h - 60;
    c.rect(t.divider, 0, div_y, w, 1);
    let ctx = Ctx::new(c, t, t.dialog_bg);
    let ok_r = Rect::new(w - 16 - 82, div_y + 15, 82, 30);
    ctx.button(
        ok_r,
        ok_label,
        None,
        BtnKind::Primary,
        true,
        hover == Some(HIT_OK),
        false,
    );
    hits.add(ok_r, HIT_OK);
    if let Some(label) = cancel_label {
        let cancel_r = Rect::new(ok_r.x - 8 - 82, div_y + 15, 82, 30);
        ctx.button(
            cancel_r,
            label,
            None,
            BtnKind::Normal,
            true,
            hover == Some(HIT_CANCEL),
            false,
        );
        hits.add(cancel_r, HIT_CANCEL);
    }
}

fn paint_group(c: &Canvas, t: &Theme, r: Rect, title: &str) {
    let bg = t.group_bg();
    c.round_rect(bg, r.x, r.y, r.w, r.h, 8);
    c.round_stroke(t.card_border, r.x, r.y, r.w, r.h, 8, 1);
    c.text_in(
        t.sub,
        12,
        true,
        r.x + 12,
        r.y + 8,
        r.w - 24,
        18,
        title,
        TextAlign::Left,
        false,
    );
}

mod heir;
mod quick;
mod rename;
mod schedule;
mod settings;

pub use heir::HeirDialog;
pub use quick::{quick_dialog_h, QuickDialog, QuickResult};
pub use rename::rename_monitor;
pub use schedule::ScheduleEditor;
pub use settings::{SettingsDialog, SettingsResult};
