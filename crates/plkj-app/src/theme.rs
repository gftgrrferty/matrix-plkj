//! 配色（Element 風）。ダーク／ライト／システム。

use gpui::{App, Global, Hsla, Rgba, WindowAppearance, rgb, rgba};
use plkj_core::settings::ThemeMode;

#[derive(Clone, Debug)]
pub struct Theme {
    pub dark: bool,
    /// タイムライン背景
    pub bg: Hsla,
    /// 部屋一覧
    pub panel: Hsla,
    /// 左レール
    pub rail: Hsla,
    pub surface: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    pub success: Hsla,
    pub input_bg: Hsla,
    pub bubble_own: Hsla,
    pub bubble_other: Hsla,
    pub selection: Hsla,
    pub overlay: Hsla,
    pub link: Hsla,
    pub mention_bg: Hsla,
    pub code_bg: Hsla,
    pub call_bg: Hsla,
    pub call_tile: Hsla,
    pub call_button: Hsla,
    pub speaking: Hsla,
    pub font_size: f32,
}

impl Global for Theme {}

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

fn ca(v: u32) -> Hsla {
    let r: Rgba = rgba(v);
    r.into()
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: c(0x101317),
            panel: c(0x15191e),
            rail: c(0x0b0d10),
            surface: c(0x1d2127),
            hover: c(0x242a31),
            selected: c(0x2b323a),
            border: c(0x2a2f36),
            text: c(0xebeef2),
            text_muted: c(0x9ba3af),
            text_faint: c(0x6b7380),
            accent: c(0x0dbd8b),
            accent_hover: c(0x0aa679),
            on_accent: c(0xffffff),
            danger: c(0xff5b55),
            warning: c(0xe6a23c),
            success: c(0x0dbd8b),
            input_bg: c(0x1d2127),
            bubble_own: c(0x123c33),
            bubble_other: c(0x1f242a),
            selection: ca(0x0dbd8b55),
            overlay: ca(0x000000aa),
            link: c(0x4fb3ff),
            mention_bg: ca(0x0dbd8b33),
            code_bg: c(0x1a1e24),
            call_bg: c(0x0b0d10),
            call_tile: c(0x1d2127),
            call_button: c(0x2b323a),
            speaking: c(0x0dbd8b),
            font_size: 14.0,
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: c(0xffffff),
            panel: c(0xf4f6f8),
            rail: c(0xe8ebef),
            surface: c(0xf0f2f5),
            hover: c(0xe7eaee),
            selected: c(0xdde2e8),
            border: c(0xdfe3e8),
            text: c(0x17191c),
            text_muted: c(0x5c6470),
            text_faint: c(0x8d95a0),
            accent: c(0x0dbd8b),
            accent_hover: c(0x0aa679),
            on_accent: c(0xffffff),
            danger: c(0xd51928),
            warning: c(0xb86e00),
            success: c(0x078a64),
            input_bg: c(0xf0f2f5),
            bubble_own: c(0xd9f5ea),
            bubble_other: c(0xf0f2f5),
            selection: ca(0x0dbd8b44),
            overlay: ca(0x00000077),
            link: c(0x0467dd),
            mention_bg: ca(0x0dbd8b26),
            code_bg: c(0xf3f4f6),
            call_bg: c(0x101317),
            call_tile: c(0x1d2127),
            call_button: c(0x2b323a),
            speaking: c(0x0dbd8b),
            font_size: 14.0,
        }
    }

    pub fn resolve(mode: ThemeMode, appearance: WindowAppearance, font_size: f32) -> Self {
        let dark = match mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let mut t = if dark { Self::dark() } else { Self::light() };
        t.font_size = font_size.clamp(10.0, 24.0);
        t
    }
}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

/// 名前からアバターの背景色を決める（Element と同じく数色から選ぶ）
pub fn avatar_color(seed: &str) -> Hsla {
    const COLORS: [u32; 6] = [0x368bd6, 0xac3ba8, 0x0dbd8b, 0xe64f7a, 0xff812d, 0x2dc2c5];
    let sum: u32 = seed.bytes().fold(0u32, |a, b| a.wrapping_add(b as u32));
    c(COLORS[(sum as usize) % COLORS.len()])
}

static UI_FONT: std::sync::OnceLock<gpui::Font> = std::sync::OnceLock::new();

/// 起動時に一度だけ、インストールされているフォントから UI フォントを決める
pub fn init_fonts(cx: &gpui::App) {
    let (preferred, fallbacks): (&[&str], &[&str]) = if cfg!(target_os = "macos") {
        (&[".SystemUIFont"], &["Hiragino Sans", "Apple Color Emoji"])
    } else if cfg!(target_os = "windows") {
        (
            &["Segoe UI"],
            &[
                "Yu Gothic UI",
                "Meiryo UI",
                "Meiryo",
                "Segoe UI Emoji",
                "Segoe UI Symbol",
            ],
        )
    } else {
        (
            &[
                "Noto Sans",
                "Noto Sans CJK JP",
                "Cantarell",
                "Ubuntu",
                "Inter",
                "Roboto",
                "DejaVu Sans",
                "Liberation Sans",
                "FreeSans",
            ],
            &[
                "Noto Sans CJK JP",
                "Noto Sans JP",
                "IPAPGothic",
                "IPAGothic",
                "TakaoPGothic",
                "VL PGothic",
                "Noto Color Emoji",
                "DejaVu Sans",
            ],
        )
    };
    let installed: std::collections::HashSet<String> =
        cx.text_system().all_font_names().into_iter().collect();
    let family = preferred
        .iter()
        .find(|f| f.starts_with('.') || installed.contains(**f))
        .map(|f| f.to_string())
        .unwrap_or_else(|| ".SystemUIFont".to_string());
    let fallbacks: Vec<String> = fallbacks
        .iter()
        .filter(|f| installed.contains(**f) && **f != family)
        .map(|f| f.to_string())
        .collect();
    let _ = UI_FONT.set(gpui::Font {
        family: family.into(),
        features: gpui::FontFeatures::default(),
        fallbacks: (!fallbacks.is_empty()).then(|| gpui::FontFallbacks::from_fonts(fallbacks)),
        weight: gpui::FontWeight::NORMAL,
        style: gpui::FontStyle::Normal,
    });
}

/// UI フォント（日本語と絵文字のフォールバック付き）
pub fn ui_font() -> gpui::Font {
    UI_FONT
        .get()
        .cloned()
        .unwrap_or_else(|| gpui::font(".SystemUIFont"))
}

/// 等幅フォント（リカバリーキーやコード）
pub fn mono_font_family() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}
