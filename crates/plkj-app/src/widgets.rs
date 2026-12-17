//! 共通の小さな部品（アイコン、ボタン、アバター、トグルなど）。

use plkj_i18n::t;
use std::sync::Arc;

use gpui::{
    AnyElement, AnyView, App, Div, ElementId, Hsla, ImageSource, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, SharedString, Stateful, Styled, Window, div, img,
    prelude::*, px, svg,
};

use crate::{
    icons::Icon,
    theme::{Theme, avatar_color, theme},
};

pub fn icon(i: Icon, size: Pixels, color: Hsla) -> impl IntoElement + use<> {
    svg()
        .path(i.path())
        .size(size)
        .flex_none()
        .text_color(color)
}

pub struct Tooltip(SharedString);

/// メニューを開いている間はツールチップを出さない（メニューに重なるため）
static TOOLTIPS_SUPPRESSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn suppress_tooltips(on: bool) {
    TOOLTIPS_SUPPRESSED.store(on, std::sync::atomic::Ordering::Relaxed);
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        if TOOLTIPS_SUPPRESSED.load(std::sync::atomic::Ordering::Relaxed) {
            return div();
        }
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .font(crate::theme::ui_font())
            .bg(if t.dark {
                gpui::rgb(0x2b323a)
            } else {
                gpui::rgb(0x17191c)
            })
            .text_color(gpui::white())
            .text_xs()
            .shadow_md()
            .child(self.0.clone())
    }
}

pub fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

/// 四角いアイコンボタン（ホバーで背景）
pub fn icon_button(id: impl Into<ElementId>, i: Icon, label: &str, t: &Theme) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .active(|s| s.bg(t.selected))
        .tooltip(tooltip(label.to_string()))
        .child(icon(i, px(20.), t.text_muted))
}

pub fn icon_button_colored(
    id: impl Into<ElementId>,
    i: Icon,
    label: &str,
    t: &Theme,
    color: Hsla,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .tooltip(tooltip(label.to_string()))
        .child(icon(i, px(20.), color))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    t: &Theme,
) -> Stateful<Div> {
    let (bg, fg, hover, border) = match kind {
        ButtonKind::Primary => (t.accent, t.on_accent, t.accent_hover, t.accent),
        ButtonKind::Secondary => (t.surface, t.text, t.hover, t.border),
        ButtonKind::Danger => (t.danger, gpui::white(), t.danger.opacity(0.85), t.danger),
        ButtonKind::Ghost => (
            gpui::transparent_black(),
            t.text,
            t.hover,
            gpui::transparent_black(),
        ),
    };
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(36.))
        .px_4()
        .rounded_lg()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label.into())
}

pub fn disabled(el: Stateful<Div>, disabled: bool) -> Stateful<Div> {
    if disabled {
        el.opacity(0.5).cursor_default()
    } else {
        el
    }
}

/// トグルスイッチ
pub fn toggle(id: impl Into<ElementId>, on: bool, t: &Theme) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .w(px(40.))
        .h(px(22.))
        .rounded_full()
        .p(px(2.))
        .cursor_pointer()
        .bg(if on { t.accent } else { t.selected })
        .when(on, |d| d.justify_end())
        .child(
            div()
                .size(px(18.))
                .rounded_full()
                .bg(gpui::white())
                .shadow_sm(),
        )
}

/// 設定などの行：ラベル＋説明＋右側の操作
pub fn setting_row(label: &str, desc: Option<&str>, control: impl IntoElement, t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_3()
        .border_b_1()
        .border_color(t.border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .flex_1()
                .child(div().text_color(t.text).child(label.to_string()))
                .when_some(desc, |d, desc| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(t.text_muted)
                            .child(desc.to_string()),
                    )
                }),
        )
        .child(control)
}

/// 選択肢を横に並べたセグメント
pub fn segmented<T: Clone + PartialEq + 'static>(
    id: &str,
    options: &[(T, &str)],
    current: &T,
    t: &Theme,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    segmented_inner(id, options, current, t, on_select, false)
}

/// 親の幅いっぱいに均等割りする切替（狭いパネル用。収まらない文字は省略する）
pub fn segmented_fill<T: Clone + PartialEq + 'static>(
    id: &str,
    options: &[(T, &str)],
    current: &T,
    t: &Theme,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    segmented_inner(id, options, current, t, on_select, true)
}

fn segmented_inner<T: Clone + PartialEq + 'static>(
    id: &str,
    options: &[(T, &str)],
    current: &T,
    t: &Theme,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
    fill: bool,
) -> Div {
    let mut row = div()
        .flex()
        .when(fill, |d| d.w_full())
        .when(!fill, |d| d.flex_none())
        .rounded_lg()
        .border_1()
        .border_color(t.border)
        .p(px(2.))
        .gap(px(2.));
    for (i, (value, label)) in options.iter().enumerate() {
        let selected = value == current;
        let v = value.clone();
        let f = on_select.clone();
        row = row.child(
            div()
                .id(SharedString::from(format!("{id}-{i}")))
                .when(fill, |d| {
                    // 文字の長さに応じて配分する（均等割りだと長い項目だけ省略されやすい）
                    d.flex_auto().min_w_0().px_2().flex().justify_center()
                })
                .when(!fill, |d| d.px_3())
                .py_1()
                .rounded_md()
                .text_sm()
                .cursor_pointer()
                .when(selected, |d| d.bg(t.accent).text_color(t.on_accent))
                .when(!selected, |d| d.text_color(t.text).hover(|s| s.bg(t.hover)))
                .on_click(move |_, w, cx| f(v.clone(), w, cx))
                .child(div().truncate().child(label.to_string())),
        );
    }
    row
}

pub fn initials(name: &str) -> String {
    let n = name.trim_start_matches(['@', '#', '!']);
    n.chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

/// アバター（画像があれば画像、無ければ頭文字）
pub fn avatar(name: &str, image: Option<Arc<RenderImage>>, size: Pixels) -> AnyElement {
    match image {
        Some(img_data) => img(ImageSource::Render(img_data))
            .size(size)
            .flex_none()
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(size)
            .flex_none()
            .rounded_full()
            .bg(avatar_color(name))
            .flex()
            .items_center()
            .justify_center()
            .text_color(gpui::white())
            .text_size(size * 0.45)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(initials(name))
            .into_any_element(),
    }
}

pub fn badge(count: u64, highlight: bool, t: &Theme) -> Div {
    let text = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    div()
        .flex_none()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(5.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(gpui::FontWeight::BOLD)
        .bg(if highlight { t.danger } else { t.text_faint })
        .text_color(gpui::white())
        .child(text)
}

pub fn dot(t: &Theme) -> Div {
    div().flex_none().size(px(8.)).rounded_full().bg(t.text)
}

/// モーダルの外枠
pub fn modal_frame(title: &str, width: Pixels, t: &Theme) -> Div {
    div()
        .w(width)
        .max_h(px(720.))
        .flex()
        .flex_col()
        .gap_4()
        .p_6()
        .rounded_xl()
        .bg(t.bg)
        .border_1()
        .border_color(t.border)
        .shadow_lg()
        .text_color(t.text)
        .child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.to_string()),
        )
}

/// 入力欄の枠
pub fn field(label: Option<&str>, input: impl IntoElement, t: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .when_some(label, |d, l| {
            d.child(
                div()
                    .text_sm()
                    .text_color(t.text_muted)
                    .child(l.to_string()),
            )
        })
        .child(
            div()
                .w_full()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(t.border)
                .bg(t.input_bg)
                .text_color(t.text)
                .child(input),
        )
}

/// メニュー項目
pub fn menu_item(
    id: impl Into<ElementId>,
    i: Option<Icon>,
    label: impl Into<SharedString>,
    danger: bool,
    t: &Theme,
) -> Stateful<Div> {
    let color = if danger { t.danger } else { t.text };
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .text_color(color)
        .hover(|s| s.bg(t.hover))
        .when_some(i, |d, i| d.child(icon(i, px(18.), color)))
        .child(label.into())
}

pub fn menu_frame(t: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(200.))
        .p_1()
        .rounded_lg()
        .bg(t.surface)
        .border_1()
        .border_color(t.border)
        .shadow_lg()
}

pub fn format_time(ms: u64, h12: bool) -> String {
    use chrono::{Local, TimeZone};
    let Some(dt) = Local.timestamp_millis_opt(ms as i64).single() else {
        return String::new();
    };
    if h12 {
        dt.format("%-I:%M %p").to_string()
    } else {
        dt.format("%H:%M").to_string()
    }
}

pub fn format_date(ms: u64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(dt) = Local.timestamp_millis_opt(ms as i64).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let d = dt.date_naive();
    if d == today {
        t!("今日", "Today").into()
    } else if Some(d) == today.pred_opt() {
        t!("昨日", "Yesterday").into()
    } else if d.year() == today.year() {
        dt.format(t!("%-m月%-d日", "%b %-d")).to_string()
    } else {
        dt.format(t!("%Y年%-m月%-d日", "%b %-d, %Y")).to_string()
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_and_size() {
        assert_eq!(initials("@alice:x"), "A");
        assert_eq!(initials("#general"), "G");
        assert_eq!(initials("ゆき"), "ゆ");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
    }
}
