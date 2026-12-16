//! ログイン画面：ホームサーバー（空欄）、ユーザー名、パスワード。新規登録なし。

use gpui::{Context, IntoElement, Window, div, prelude::*, px};
use plkj_i18n::t;

use crate::{
    app::AppView,
    icons::Icon,
    theme::Theme,
    widgets::{self, icon},
};

impl AppView {
    pub fn render_loading(&self, t: &Theme) -> impl IntoElement + use<> {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .child(logo_mark(px(72.), t))
            .child(
                div()
                    .text_color(t.text_muted)
                    .child(t!("読み込み中…", "Loading…")),
            )
    }

    pub fn render_login(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        let busy = self.login_busy;
        let login_button = widgets::disabled(
            widgets::button(
                "login",
                if busy {
                    t!("ログイン中…", "Signing in…")
                } else {
                    t!("ログイン", "Sign in")
                },
                widgets::ButtonKind::Primary,
                &t,
            )
            .w_full()
            .h(px(44.))
            .text_base()
            .on_click(cx.listener(|this, _, window, cx| this.submit_login(window, cx))),
            busy,
        );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.panel)
            .child(
                div()
                    .w(px(400.))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_8()
                    .rounded_xl()
                    .bg(t.bg)
                    .border_1()
                    .border_color(t.border)
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .pb_2()
                            .child(logo_mark(px(64.), &t))
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child("plkj"),
                            )
                            .child(div().text_sm().text_color(t.text_muted).child(t!(
                                "Matrix アカウントでログイン",
                                "Sign in with your Matrix account"
                            ))),
                    )
                    .when_some(self.logged_out_reason.clone(), |d, r| {
                        d.child(
                            div()
                                .flex()
                                .items_start()
                                .gap_2()
                                .p_2()
                                .rounded_md()
                                .bg(t.warning.opacity(0.12))
                                .text_sm()
                                .text_color(t.warning)
                                .child(div().flex_none().pt(px(2.)).child(icon(
                                    Icon::Alert,
                                    px(16.),
                                    t.warning,
                                )))
                                .child(div().flex_1().min_w_0().child(r)),
                        )
                    })
                    .child(widgets::field(
                        Some(t!("ホームサーバー", "Homeserver")),
                        self.inputs.login_hs.clone(),
                        &t,
                    ))
                    .child(
                        div()
                            .mt(px(-8.))
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(t!(
                                "空欄ならユーザー ID から自動で探します",
                                "Leave blank to find it from your user ID"
                            )),
                    )
                    .child(widgets::field(
                        Some(t!("ユーザー名", "Username")),
                        self.inputs.login_user.clone(),
                        &t,
                    ))
                    .child(widgets::field(
                        Some(t!("パスワード", "Password")),
                        self.inputs.login_pass.clone(),
                        &t,
                    ))
                    .when_some(self.login_error.clone(), |d, e| {
                        d.child(
                            div()
                                .flex()
                                .items_start()
                                .gap_2()
                                .text_sm()
                                .text_color(t.danger)
                                .child(icon(Icon::Alert, px(16.), t.danger))
                                .child(div().flex_1().child(e)),
                        )
                    })
                    .child(div().flex().justify_center().pt_2().child(login_button)),
            )
    }
}

/// アプリのアイコン（白地に黒線の吹き出しの中に p）
pub fn logo_mark(size: gpui::Pixels, t: &Theme) -> impl IntoElement + use<> {
    div()
        .size(size)
        .flex_none()
        .rounded(size * 0.22)
        .bg(gpui::white())
        .border_1()
        .border_color(t.border)
        .flex()
        .items_center()
        .justify_center()
        .child(icon(Icon::Logo, size * 0.78, gpui::black().into()))
}
