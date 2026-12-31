//! 自绘主题：浅色/暗色两套配色（对应设计稿 CSS 变量），以及颜色混合工具。

use mb_platform::paint::Color;

/// 把 `fg` 以 `pct`（0-100）比例叠在 `bg` 上，模拟 CSS 半透明色。
pub fn blend(fg: Color, bg: Color, pct: u32) -> Color {
    let f = |shift: u32| (fg >> shift) & 0xFF;
    let b = |shift: u32| (bg >> shift) & 0xFF;
    let mix = |shift: u32| -> u32 {
        let v = (b(shift) * (100 - pct) + f(shift) * pct + 50) / 100;
        v.min(255)
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_fg: Color,
    pub accent_soft: Color,
    pub text: Color,
    pub sub: Color,
    pub muted: Color,
    pub card: Color,
    pub card_border: Color,
    pub window_bg: Color,
    pub divider: Color,
    pub btn_bg: Color,
    pub btn_hover: Color,
    pub btn_border: Color,
    pub input_bg: Color,
    pub input_border: Color,
    pub ok: Color,
    pub warn: Color,
    pub danger: Color,
    pub folder_bg: Color,
    pub dialog_bg: Color,
    pub bezel: Color,
    pub screen_on: Color,
    pub shadow: Color,
}

impl Theme {
    pub fn light() -> Self {
        Self {
            dark: false,
            accent: 0x0067c0,
            accent_hover: 0x005a9e,
            accent_fg: 0xffffff,
            accent_soft: 0xe8f1fb,
            text: 0x1b1b1b,
            sub: 0x616161,
            muted: 0x8a8a8a,
            card: 0xffffff,
            card_border: 0xe2e2e2,
            window_bg: 0xf4f4f4,
            divider: 0xe8e8e8,
            btn_bg: 0xfbfbfb,
            btn_hover: 0xf1f1f1,
            btn_border: 0xd4d4d4,
            input_bg: 0xffffff,
            input_border: 0xcfcfcf,
            ok: 0x0f7b0f,
            warn: 0x9d5d00,
            danger: 0xc42b1c,
            folder_bg: 0xeef2f8,
            dialog_bg: 0xf7f7f7,
            bezel: 0x1c1e22,
            screen_on: 0xd7e9ff,
            shadow: 0x0a1220,
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            accent: 0x4cc2ff,
            accent_hover: 0x72cfff,
            accent_fg: 0x00243d,
            accent_soft: 0x1e3346,
            text: 0xf3f3f3,
            sub: 0xb4b4b4,
            muted: 0x8f8f8f,
            card: 0x2c2c2c,
            card_border: 0x3c3c3c,
            window_bg: 0x202020,
            divider: 0x383838,
            btn_bg: 0x323232,
            btn_hover: 0x3d3d3d,
            btn_border: 0x4a4a4a,
            input_bg: 0x2a2a2a,
            input_border: 0x4d4d4d,
            ok: 0x6ccb5f,
            warn: 0xf0b357,
            danger: 0xff6b5e,
            folder_bg: 0x2b313b,
            dialog_bg: 0x292929,
            bezel: 0x111214,
            screen_on: 0x274566,
            shadow: 0x000000,
        }
    }

    pub fn current() -> Self {
        if mb_platform::ui::is_dark() {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// 侧栏底色 = folder-bg 55% 叠在窗口底色上。
    pub fn sidebar_bg(&self) -> Color {
        blend(self.folder_bg, self.window_bg, 55)
    }

    /// 对话框分组卡片底色 = card 55% 叠在 dialog-bg 上。
    pub fn group_bg(&self) -> Color {
        blend(self.card, self.dialog_bg, 55)
    }

    /// 半透明软色（叠在窗口底色上）。
    pub fn soft_over(self, color: Color, bg: Color, pct: u32) -> Color {
        blend(color, bg, pct)
    }

    /// hover 底色：`rgba(127,127,127,.1)` 叠在 `bg` 上。
    pub fn hover_on(&self, bg: Color) -> Color {
        blend(0x7f7f7f, bg, 10)
    }
}
