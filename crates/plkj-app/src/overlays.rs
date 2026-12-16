//! モーダル・ポップアップメニュー・トースト。

use gpui::{AnyElement, ClipboardItem, Context, FontWeight, ImageSource, IntoElement, MouseButton, ObjectFit, SharedString, Window, Anchor, anchored, deferred, div, img, point, prelude::*, px};
use plkj_call::{CallCommand, REACTIONS};
use plkj_core::{Command, model::*, settings::RoomNotifyMode};

use crate::{
    app::{AppView, MenuKind, Modal, OpenMenu, SettingsTab, Toast},
    icons::Icon,
    media::MediaState,
    theme::Theme,
    widgets::{ButtonKind, avatar, button, field, icon, menu_frame, menu_item, modal_frame, toggle},
};

fn buttons_row() -> gpui::Div {
    div().flex().justify_end().gap_2().pt_2()
}

fn text_block(s: impl Into<SharedString>, t: &Theme) -> gpui::Div {
    div().text_sm().text_color(t.text_muted).child(s.into())
}

fn menu_label(s: &str, t: &Theme) -> gpui::Div {
    div().px_3().pt_2().pb_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(t.text_faint).child(s.to_string())
}

fn menu_sep(t: &Theme) -> gpui::Div {
    div().h(px(1.)).my_1().bg(t.border)
}

fn check_item(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, checked: bool, t: &Theme) -> gpui::Stateful<gpui::Div> {
    menu_item(id, Some(if checked { Icon::Check } else { Icon::Blank }), label, false, t)
}

impl AppView {
    // ======================= モーダル =======================

    pub fn render_modal(&mut self, m: Modal, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        // 誤って閉じると困るものは背景クリックで閉じない
        let backdrop_closes = !matches!(m, Modal::RecoveryKey(_) | Modal::Verification | Modal::IncomingCall { .. } | Modal::VerifyThisDevice);
        let content: AnyElement = match m {
            Modal::CreateRoom { encrypted } => modal_frame("新しい部屋を作成", px(460.), &t)
                .child(field(Some("名前"), self.inputs.modal_a.clone(), &t))
                .child(field(Some("トピック"), self.inputs.modal_b.clone(), &t))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().child("エンドツーエンド暗号化"))
                                .child(text_block("あとから無効にはできません", &t)),
                        )
                        .child(toggle("create-enc", encrypted, &t).on_click(cx.listener(move |this, _, _, cx| {
                            this.modal = Some(Modal::CreateRoom { encrypted: !encrypted });
                            cx.notify();
                        }))),
                )
                .child(self.ok_cancel("作成", ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::JoinRoom => modal_frame("部屋に参加", px(460.), &t)
                .child(field(Some("部屋のアドレス"), self.inputs.modal_a.clone(), &t))
                .child(self.ok_cancel("参加", ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::StartDm => modal_frame("ダイレクトメッセージを開始", px(480.), &t)
                .child(field(None, self.inputs.modal_a.clone(), &t))
                .child(self.user_result_list(None, &t, cx))
                .child(self.ok_cancel("開始", ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::Invite(room_id) => modal_frame("この部屋に招待", px(480.), &t)
                .child(field(None, self.inputs.modal_a.clone(), &t))
                .child(self.user_result_list(Some(room_id), &t, cx))
                .child(self.ok_cancel("招待", ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::ConfirmLeave(room_id) => {
                let name = self.rooms.iter().find(|r| r.room_id == room_id).map(|r| r.name.clone()).unwrap_or_default();
                modal_frame("部屋から退出", px(440.), &t)
                    .child(text_block(format!("「{name}」から退出しますか？ 招待制の部屋には再度招待されるまで戻れません。"), &t))
                    .child(self.ok_cancel("退出", ButtonKind::Danger, &t, cx))
                    .into_any_element()
            }
            Modal::ConfirmLogout { risky } => modal_frame("ログアウト", px(480.), &t)
                .when(risky, |d| {
                    d.child(
                        div()
                            .flex()
                            .gap_3()
                            .p_3()
                            .rounded_lg()
                            .bg(t.danger.opacity(0.12))
                            .child(icon(Icon::Alert, px(22.), t.danger))
                            .child(div().flex_1().text_sm().child(
                                "リカバリーが設定されておらず、これがサインイン中の最後のデバイスです。このままログアウトすると、暗号化されたメッセージを二度と読めなくなります。",
                            )),
                    )
                    .child(button("logout-setup-recovery", "先にリカバリーを設定する", ButtonKind::Primary, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.modal = None;
                        this.open_settings(SettingsTab::Encryption, cx);
                    })))
                })
                .when(!risky, |d| d.child(text_block("このデバイスからログアウトしますか？ ローカルのデータは削除されます。", &t)))
                .child(self.ok_cancel(if risky { "それでもログアウト" } else { "ログアウト" }, ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::KickBan { room_id: _, user_id, ban } => modal_frame(if ban { "BAN する" } else { "キックする" }, px(440.), &t)
                .child(text_block(
                    if ban { format!("{user_id} をこの部屋から BAN します。BAN を解除するまで戻れません。") } else { format!("{user_id} をこの部屋から外します。") },
                    &t,
                ))
                .child(field(Some("理由"), self.inputs.modal_a.clone(), &t))
                .child(self.ok_cancel(if ban { "BAN" } else { "キック" }, ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::DeleteDevice(device_id) => modal_frame("デバイスをサインアウト", px(440.), &t)
                .child(text_block(format!("デバイス {device_id} をサインアウトさせます。確認のためパスワードを入力してください。"), &t))
                .child(field(Some("パスワード"), self.inputs.password.clone(), &t))
                .child(self.ok_cancel("サインアウト", ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::ResetIdentity => modal_frame("アイデンティティーのリセット", px(480.), &t)
                .child(
                    div().flex().gap_3().p_3().rounded_lg().bg(t.danger.opacity(0.12)).child(icon(Icon::Alert, px(22.), t.danger)).child(div().flex_1().text_sm().child(
                        "認証済みのデバイスや相手との信頼関係が消え、新しいリカバリーキーが作られます。過去の暗号化メッセージは読めなくなる場合があります。",
                    )),
                )
                .child(field(Some("パスワード"), self.inputs.password.clone(), &t))
                .child(self.ok_cancel("リセット", ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::RecoveryKey(k) => {
                let key = k.0.clone();
                modal_frame("リカバリーキー", px(520.), &t)
                    .child(text_block("このキーは今だけ表示されます。plkj は保存しません。パスワードマネージャーや紙など、安全な場所に控えてください。", &t))
                    .child(
                        div()
                            .p_4()
                            .rounded_lg()
                            .bg(t.code_bg)
                            .font_family(crate::theme::mono_font_family())
                            .text_lg()
                            .text_center()
                            .child(key.as_str().to_string()),
                    )
                    .child(
                        buttons_row()
                            .child(button("rk-copy", "コピー", ButtonKind::Secondary, &t).on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(key.as_str().to_string()));
                                this.toast("コピーしました。貼り付けたらクリップボードを消してください", false, cx);
                            })))
                            .child(button("rk-done", "控えました", ButtonKind::Primary, &t).on_click(cx.listener(|this, _, window, cx| {
                                this.modal = None;
                                this.core.send(Command::RefreshEncryptionStatus);
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))),
                    )
                    .into_any_element()
            }
            Modal::Recover => modal_frame("リカバリーキーで復元", px(480.), &t)
                .child(text_block("リカバリーキー（またはセキュリティーフレーズ）を入力すると、このデバイスが認証され、過去のメッセージの鍵を復元します。入力したキーは保存しません。", &t))
                .child(field(None, self.inputs.recovery.clone(), &t))
                .child(
                    buttons_row()
                        .child(button("rec-cancel", "キャンセル", ButtonKind::Secondary, &t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))))
                        .child(button("rec-ok", "復元", ButtonKind::Primary, &t).on_click(cx.listener(|this, _, window, cx| this.submit_recovery(window, cx)))),
                )
                .into_any_element(),
            Modal::Verification => self.render_verification(&t, cx),
            Modal::VerifyThisDevice => modal_frame("このデバイスを認証", px(500.), &t)
                .child(text_block("暗号化されたメッセージを読むには、このデバイスを認証してください。", &t))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(big_choice("vtd-other", Icon::Smartphone, "別のデバイスで認証", "ログイン済みの別のデバイスで絵文字を照合します", &t).on_click(cx.listener(|this, _, _, cx| {
                            this.verification = None;
                            this.modal = Some(Modal::Verification);
                            this.core.send(Command::RequestSelfVerification);
                            cx.notify();
                        })))
                        .child(big_choice("vtd-key", Icon::Key, "リカバリーキーを使う", "リカバリーキーまたはセキュリティーフレーズを入力します", &t).on_click(cx.listener(|this, _, window, cx| {
                            this.open_modal(Modal::Recover, window, cx);
                        }))),
                )
                .child(buttons_row().child(button("vtd-later", "あとで", ButtonKind::Ghost, &t).on_click(cx.listener(|this, _, window, cx| {
                    this.modal = None;
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))))
                .into_any_element(),
            Modal::ScreenPicker => {
                let mut list = div().id("screen-list").flex().flex_col().gap_1().max_h(px(360.)).overflow_y_scroll();
                let sources = self.call_ui.screen_sources.clone();
                if sources.is_empty() {
                    list = list.child(text_block("一覧を取得しています… Linux の Wayland では「共有を開始」を押すとシステムの選択画面が開きます。", &t));
                }
                for s in sources {
                    let src = s.clone();
                    list = list.child(
                        menu_item(SharedString::from(format!("src-{}", s.id)), Some(if s.is_window { Icon::Image } else { Icon::Monitor }), if s.title.is_empty() { format!("画面 {}", s.id) } else { s.title.clone() }, false, &t)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.call_cmd(CallCommand::SetScreenShare { on: true, source: Some(src.clone()) });
                                this.modal = None;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            })),
                    );
                }
                modal_frame("共有する画面を選択", px(520.), &t)
                    .child(list)
                    .child(
                        buttons_row()
                            .child(button("sp-refresh", "再読み込み", ButtonKind::Ghost, &t).on_click(cx.listener(|this, _, _, _| this.call_cmd(CallCommand::ListScreenSources))))
                            .child(button("sp-cancel", "キャンセル", ButtonKind::Secondary, &t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))))
                            .child(button("sp-default", "共有を開始", ButtonKind::Primary, &t).on_click(cx.listener(|this, _, window, cx| {
                                this.call_cmd(CallCommand::SetScreenShare { on: true, source: None });
                                this.modal = None;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))),
                    )
                    .into_any_element()
            }
            Modal::EmojiPicker { room_id, item_id, event_id } => {
                let q = self.inputs.modal_a.read(cx).text().trim().trim_start_matches(':').to_string();
                let list = if q.is_empty() { crate::emoji::EMOJIS.to_vec() } else { crate::emoji::search(&q) };
                let mut grid = div().id("emoji-grid").flex().flex_wrap().gap_1().max_h(px(320.)).overflow_y_scroll();
                for (code, e) in list {
                    let (r, i, ev) = (room_id.clone(), item_id.clone(), event_id.clone());
                    grid = grid.child(
                        div()
                            .id(SharedString::from(format!("emoji-{code}")))
                            .size(px(40.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .text_xl()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .tooltip(crate::widgets::tooltip(format!(":{code}:")))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.core.send(Command::ToggleReaction { room_id: r.clone(), item_id: i.clone(), event_id: ev.clone(), key: e.to_string() });
                                this.modal = None;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .child(e),
                    );
                }
                modal_frame("リアクション", px(420.), &t).child(field(None, self.inputs.modal_a.clone(), &t)).child(grid).into_any_element()
            }
            Modal::ImageView { media, name } => {
                let state = self.media.get(&crate::media::key(&media, None)).cloned();
                let image: AnyElement = match state {
                    Some(MediaState::Ready(r)) => img(ImageSource::Render(r)).max_w(px(1100.)).max_h(px(700.)).object_fit(ObjectFit::Contain).into_any_element(),
                    Some(MediaState::Animated(a)) => img(ImageSource::Image(a)).max_w(px(1100.)).max_h(px(700.)).object_fit(ObjectFit::Contain).into_any_element(),
                    Some(MediaState::Failed) => text_block("画像を読み込めませんでした", &t).into_any_element(),
                    _ => text_block("読み込み中…", &t).into_any_element(),
                };
                let (m2, n2) = (media.clone(), name.clone());
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_color(gpui::white())
                            .child(div().text_sm().max_w(px(600.)).truncate().child(name.clone()))
                            .child(crate::widgets::icon_button_colored("iv-save", Icon::Download, "保存", &t, gpui::white().into()).on_click(cx.listener(move |this, _, _, cx| this.save_media(m2.clone(), n2.clone(), cx))))
                            .child(crate::widgets::icon_button_colored("iv-close", Icon::Close, "閉じる", &t, gpui::white().into()).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))),
                    )
                    .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(image))
                    .into_any_element()
            }
            Modal::ConfirmRedact { .. } => modal_frame("メッセージを削除", px(420.), &t)
                .child(text_block("このメッセージを削除しますか？ 全員の画面から消えます。", &t))
                .child(self.ok_cancel("削除", ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::IncomingCall { room_id, sender, video } => {
                let room_name = self.rooms.iter().find(|r| r.room_id == room_id.as_str()).map(|r| r.name.clone()).unwrap_or_default();
                let rid = room_id.to_string();
                modal_frame("着信", px(380.), &t)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .py_2()
                            .child(avatar(&room_name, None, px(72.)))
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(room_name.clone()))
                            .child(text_block(format!("{sender} から{}通話", if video { "ビデオ" } else { "音声" }), &t)),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .gap_6()
                            .child(
                                round_action("call-decline", Icon::PhoneOff, "拒否", t.danger).on_click(cx.listener(|this, _, window, cx| {
                                    this.modal = None;
                                    this.focus_handle.focus(window, cx);
                                    cx.notify();
                                })),
                            )
                            .child(round_action("call-accept", if video { Icon::Video } else { Icon::Phone }, "応答", t.success).on_click(cx.listener(move |this, _, window, cx| {
                                this.modal = None;
                                let r = rid.clone();
                                this.select_room(r.clone(), window, cx);
                                this.start_call(r, video, cx);
                            }))),
                    )
                    .into_any_element()
            }
        };
        let _ = window;
        div()
            .id("modal-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.overlay)
            .occlude()
            .when(backdrop_closes, |d| d.on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))))
            .child(div().id("modal-content").on_click(|_, _, cx| cx.stop_propagation()).child(content))
    }

    fn ok_cancel(&self, ok: &'static str, kind: ButtonKind, t: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        buttons_row()
            .child(button("modal-cancel", "キャンセル", ButtonKind::Secondary, t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))))
            .child(button("modal-ok", ok, kind, t).on_click(cx.listener(|this, _, window, cx| this.submit_modal(window, cx))))
    }

    fn user_result_list(&self, invite_to: Option<RoomId>, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut list = div().id("user-results").flex().flex_col().max_h(px(280.)).overflow_y_scroll();
        if self.user_results.is_empty() {
            let typed = self.inputs.modal_a.read(cx).text().trim().len();
            list = list.child(text_block(if typed >= 2 { "見つかりません。@user:example.com の形式で入力すると直接指定できます。" } else { "2文字以上入力すると検索します" }, t));
        }
        for u in self.user_results.clone() {
            let name = u.display_name.clone().unwrap_or_else(|| u.user_id.clone());
            let uid = u.user_id.clone();
            let target = invite_to.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("ur-{}", u.user_id)))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        match &target {
                            Some(room) => {
                                this.core.send(Command::Invite { room_id: room.clone(), user_id: uid.clone() });
                                this.core.send(Command::LoadRoomDetails(room.clone()));
                            }
                            None => this.core.send(Command::CreateDm { user_id: uid.clone() }),
                        }
                        this.modal = None;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }))
                    .child(avatar(&name, self.media_image(&u.avatar, Some((96, 96))), px(32.)))
                    .child(div().flex().flex_col().min_w_0().child(div().text_sm().truncate().child(name)).child(div().text_xs().text_color(t.text_faint).truncate().child(u.user_id.clone()))),
            );
        }
        list
    }

    fn render_verification(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let me = self.account.as_ref().map(|a| a.user_id.clone()).unwrap_or_default();
        let v = self.verification.clone();
        let frame = modal_frame("デバイスの認証", px(520.), t);
        let cancel = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            button(id, label, ButtonKind::Secondary, t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))
        };
        let body: AnyElement = match v {
            None | Some(VerificationView::Requested { .. }) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(text_block("ログイン済みの別のデバイス（Element など）で認証リクエストを承認してください。", t))
                .child(div().flex().items_center().gap_2().child(icon(Icon::Clock, px(18.), t.text_muted)).child(text_block("相手の応答を待っています…", t)))
                .child(buttons_row().child(cancel("ver-cancel", "キャンセル", cx)))
                .into_any_element(),
            Some(VerificationView::Incoming { flow_id, user_id, device }) => {
                let uid = user_id.clone();
                let f = flow_id.clone();
                let who = if user_id == me { format!("あなたの別のデバイス{}", device.map(|d| format!("（{d}）")).unwrap_or_default()) } else { user_id.clone() };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(text_block(format!("{who} から認証のリクエストが届きました。"), t))
                    .child(
                        buttons_row().child(cancel("ver-decline", "拒否", cx)).child(button("ver-accept", "承認", ButtonKind::Primary, t).on_click(cx.listener(move |this, _, _, cx| {
                            this.core.send(Command::AcceptVerification { user_id: uid.clone(), flow_id: f.clone() });
                            cx.notify();
                        }))),
                    )
                    .into_any_element()
            }
            Some(VerificationView::Ready { .. }) | Some(VerificationView::WaitingForOther { .. }) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().flex().items_center().gap_2().child(icon(Icon::Clock, px(18.), t.text_muted)).child(text_block("相手のデバイスの確認を待っています…", t)))
                .child(buttons_row().child(cancel("ver-cancel2", "キャンセル", cx)))
                .into_any_element(),
            Some(VerificationView::Emojis { flow_id, emojis }) => {
                let mut row = div().flex().flex_wrap().justify_center().gap_3().py_2();
                for e in &emojis {
                    row = row.child(
                        div()
                            .w(px(60.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .child(div().text_size(px(36.)).child(e.symbol.clone()))
                            .child(div().text_xs().text_color(t.text_muted).text_center().child(crate::emoji::sas_name_ja(&e.description).to_string())),
                    );
                }
                let other = self.verification_user(&me);
                let (u1, f1) = (other.clone(), flow_id.clone());
                let (u2, f2) = (other, flow_id);
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(text_block("相手のデバイスに、同じ絵文字が同じ順番で表示されているか確認してください。", t))
                    .child(row)
                    .child(
                        buttons_row()
                            .child(button("sas-no", "一致しない", ButtonKind::Danger, t).on_click(cx.listener(move |this, _, _, cx| {
                                this.core.send(Command::MismatchSas { user_id: u1.clone(), flow_id: f1.clone() });
                                cx.notify();
                            })))
                            .child(button("sas-yes", "一致する", ButtonKind::Primary, t).on_click(cx.listener(move |this, _, _, cx| {
                                this.core.send(Command::ConfirmSas { user_id: u2.clone(), flow_id: f2.clone() });
                                cx.notify();
                            }))),
                    )
                    .into_any_element()
            }
            Some(VerificationView::Done { .. }) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().flex().items_center().gap_2().child(icon(Icon::ShieldCheck, px(24.), t.success)).child(div().child("認証しました")))
                .child(buttons_row().child(button("ver-done", "閉じる", ButtonKind::Primary, t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))))
                .into_any_element(),
            Some(VerificationView::Cancelled { reason, .. }) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().flex().items_center().gap_2().child(icon(Icon::ShieldAlert, px(24.), t.warning)).child(div().child("認証は中止されました")))
                .child(text_block(reason, t))
                .child(
                    buttons_row().child(cancel("ver-close", "閉じる", cx)).child(button("ver-retry", "もう一度", ButtonKind::Primary, t).on_click(cx.listener(|this, _, _, cx| {
                        this.verification = None;
                        this.core.send(Command::RequestSelfVerification);
                        cx.notify();
                    }))),
                )
                .into_any_element(),
        };
        frame.child(body).into_any_element()
    }

    /// 認証中の相手（自分のデバイス同士なら自分）
    fn verification_user(&self, me: &str) -> String {
        self.verification_peer.clone().unwrap_or_else(|| me.to_string())
    }

    // ======================= メニュー =======================

    pub fn render_menu(&mut self, m: OpenMenu, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        let items: AnyElement = match m.kind.clone() {
            MenuKind::Compose => menu_frame(&t)
                .child(menu_item("m-newroom", Some(Icon::Hash), "新しい部屋", false, &t).on_click(cx.listener(|this, _, window, cx| this.open_modal(Modal::CreateRoom { encrypted: true }, window, cx))))
                .child(menu_item("m-dm", Some(Icon::User), "ダイレクトメッセージを開始", false, &t).on_click(cx.listener(|this, _, window, cx| this.open_modal(Modal::StartDm, window, cx))))
                .child(menu_item("m-join", Some(Icon::Compass), "部屋に参加", false, &t).on_click(cx.listener(|this, _, window, cx| this.open_modal(Modal::JoinRoom, window, cx))))
                .into_any_element(),
            MenuKind::Room(room_id) => self.room_menu(room_id, &t, cx),
            MenuKind::Message { room_id, item } => self.message_menu(room_id, *item, &t, cx),
            MenuKind::Member { room_id, user_id } => self.member_menu(room_id, user_id, &t, cx),
            MenuKind::CallMic => self.call_mic_menu(&t, cx),
            MenuKind::CallCamera => {
                let d = self.call_ui.devices.clone();
                let mut f = menu_frame(&t).child(menu_label("カメラ", &t));
                if d.cameras.is_empty() {
                    f = f.child(div().px_3().py_2().text_sm().text_color(t.text_muted).child("カメラが見つかりません"));
                }
                for c in d.cameras {
                    let idx = c.index;
                    f = f.child(check_item(SharedString::from(format!("cm-{idx}")), c.name.clone(), d.selected_camera == Some(idx), &t).on_click(cx.listener(move |this, _, window, cx| {
                        this.call_cmd(CallCommand::SelectCamera(idx));
                        this.update_settings(window, cx, |s| s.media.camera = Some(idx.to_string()));
                        this.menu = None;
                    })));
                }
                f.into_any_element()
            }
            MenuKind::CallReactions => {
                let mut row = div().flex().gap_1().p_1();
                for (e, name) in REACTIONS.iter().copied() {
                    row = row.child(
                        div()
                            .id(SharedString::from(format!("cr-{name}")))
                            .size(px(44.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .text_2xl()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.call_cmd(CallCommand::SendReaction(e.to_string()));
                                this.menu = None;
                                cx.notify();
                            }))
                            .child(e),
                    );
                }
                let raised = self.call_ui.local.hand_raised;
                menu_frame(&t)
                    .child(row)
                    .child(menu_sep(&t))
                    .child(menu_item("cr-hand", Some(Icon::Hand), if raised { "手を下ろす" } else { "手を挙げる" }, false, &t).on_click(cx.listener(move |this, _, _, cx| {
                        this.call_cmd(CallCommand::SetHandRaised(!raised));
                        this.menu = None;
                        cx.notify();
                    })))
                    .into_any_element()
            }
            MenuKind::CallMore => {
                let l = self.call_ui.local.clone();
                menu_frame(&t)
                    .child(menu_item("cmore-av", Some(Icon::Sliders), "音声とビデオの設定", false, &t).on_click(cx.listener(|this, _, _, cx| this.open_settings(SettingsTab::VoiceVideo, cx))))
                    .child(menu_item("cmore-fs", Some(Icon::Maximize), "全画面表示の切り替え", false, &t).on_click(cx.listener(|this, _, window, cx| {
                        this.menu = None;
                        window.toggle_fullscreen();
                        cx.notify();
                    })))
                    .child(check_item("cmore-deafen", "スピーカーをミュート", l.deafened, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.call_cmd(CallCommand::ToggleDeafen);
                        this.menu = None;
                        cx.notify();
                    })))
                    .child(check_item("cmore-ptt", "プッシュトゥトーク", l.push_to_talk, &t).on_click(cx.listener(move |this, _, _, cx| {
                        this.call_cmd(CallCommand::SetPushToTalkMode(!l.push_to_talk));
                        if !l.push_to_talk && this.effective_bindings().get(plkj_hotkeys::HotkeyAction::PushToTalk.key()).cloned().flatten().is_none() {
                            this.toast("キーボード設定でプッシュトゥトークのキーを割り当ててください", false, cx);
                        }
                        this.menu = None;
                        cx.notify();
                    })))
                    .into_any_element()
            }
        };
        let _ = window;
        div()
            .id("menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .child(deferred(
                {
                    // 通話バーのメニューはボタンを隠さないよう上向きに開く
                    let upward = matches!(m.kind, MenuKind::CallMic | MenuKind::CallCamera | MenuKind::CallReactions | MenuKind::CallMore);
                    let a = anchored().snap_to_window_with_margin(px(8.));
                    if upward {
                        a.anchor(Anchor::BottomLeft).position(point(m.position.x, m.position.y - px(30.)))
                    } else {
                        a.position(m.position)
                    }
                }
                .child(
                    div()
                        .id("menu")
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(items),
                ),
            ))
    }

    fn room_menu(&mut self, room_id: RoomId, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let room = self.rooms.iter().find(|r| r.room_id == room_id).cloned();
        let invited = room.as_ref().is_some_and(|r| r.membership == Membership::Invited);
        let mode = self.settings.room_notify_mode(&room_id);
        let mut f = menu_frame(t);
        if invited {
            let (a, b) = (room_id.clone(), room_id.clone());
            return f
                .child(menu_item("rm-accept", Some(Icon::Check), "参加する", false, t).on_click(cx.listener(move |this, _, _, cx| {
                    this.core.send(Command::AcceptInvite(a.clone()));
                    this.menu = None;
                    cx.notify();
                })))
                .child(menu_item("rm-reject", Some(Icon::Close), "拒否する", true, t).on_click(cx.listener(move |this, _, _, cx| {
                    this.core.send(Command::RejectInvite(b.clone()));
                    this.menu = None;
                    cx.notify();
                })))
                .into_any_element();
        }
        let r1 = room_id.clone();
        f = f.child(menu_item("rm-read", Some(Icon::Check), "既読にする", false, t).on_click(cx.listener(move |this, _, _, cx| {
            this.core.send(Command::MarkRead { room_id: r1.clone() });
            this.menu = None;
            cx.notify();
        })));
        f = f.child(menu_sep(t)).child(menu_label("通知", t));
        for (m, label) in [(RoomNotifyMode::Default, "既定の設定"), (RoomNotifyMode::All, "すべてのメッセージ"), (RoomNotifyMode::MentionsOnly, "メンションとキーワード"), (RoomNotifyMode::Mute, "ミュート")] {
            let rid = room_id.clone();
            f = f.child(check_item(SharedString::from(format!("rm-n-{label}")), label, mode == m, t).on_click(cx.listener(move |this, _, window, cx| {
                let rid = rid.clone();
                this.update_settings(window, cx, |s| {
                    if m == RoomNotifyMode::Default {
                        s.notifications.per_room.remove(&rid);
                    } else {
                        s.notifications.per_room.insert(rid, m);
                    }
                });
                this.menu = None;
            })));
        }
        let (r2, r3, r4) = (room_id.clone(), room_id.clone(), room_id.clone());
        let link = room.as_ref().and_then(|r| r.canonical_alias.clone()).unwrap_or(room_id.clone());
        f.child(menu_sep(t))
            .child(menu_item("rm-invite", Some(Icon::UserPlus), "招待", false, t).on_click(cx.listener(move |this, _, window, cx| this.open_modal(Modal::Invite(r2.clone()), window, cx))))
            .child(menu_item("rm-link", Some(Icon::Link), "リンクをコピー", false, t).on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(format!("https://matrix.to/#/{}", link.replace('#', "%23"))));
                this.menu = None;
                this.toast("コピーしました", false, cx);
            })))
            .child(menu_item("rm-info", Some(Icon::Info), "部屋の情報", false, t).on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.select_room(r3.clone(), window, cx);
                this.show_info = true;
                cx.notify();
            })))
            .child(menu_sep(t))
            .child(menu_item("rm-leave", Some(Icon::DoorExit), "退出", true, t).on_click(cx.listener(move |this, _, window, cx| this.open_modal(Modal::ConfirmLeave(r4.clone()), window, cx))))
            .into_any_element()
    }

    fn message_menu(&mut self, room_id: RoomId, item: MessageItem, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let details = self.room_details.get(&room_id).cloned();
        let can_pin = details.as_ref().is_some_and(|d| d.can_pin);
        let pinned = item.event_id.as_ref().is_some_and(|e| details.as_ref().is_some_and(|d| d.pinned.contains(e)));
        let can_redact = item.is_own || details.as_ref().is_some_and(|d| d.own_power_level >= 50);
        let sent = item.event_id.is_some();
        let media = match &item.body {
            MessageBody::Image { media, caption, .. } | MessageBody::Video { media, caption, .. } | MessageBody::Audio { media, caption } => Some((media.clone(), caption.clone())),
            MessageBody::File { media, filename, .. } => Some((media.clone(), filename.clone())),
            MessageBody::Sticker { media, body } => Some((media.clone(), body.clone())),
            _ => None,
        };
        let mut f = menu_frame(t);
        if sent {
            let (r, i, e) = (room_id.clone(), item.id.clone(), item.event_id.clone());
            f = f.child(menu_item("mm-react", Some(Icon::Smile), "リアクション", false, t).on_click(cx.listener(move |this, _, window, cx| {
                this.open_modal(Modal::EmojiPicker { room_id: r.clone(), item_id: i.clone(), event_id: e.clone() }, window, cx)
            })));
            let it = item.clone();
            f = f.child(menu_item("mm-reply", Some(Icon::Reply), "返信", false, t).on_click(cx.listener(move |this, _, window, cx| {
                this.editing = None;
                this.reply_to = Some(it.clone());
                this.menu = None;
                this.inputs.composer.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            })));
        }
        if item.is_own && item.editable {
            let it = item.clone();
            f = f.child(menu_item("mm-edit", Some(Icon::Edit), "編集", false, t).on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.begin_edit(it.clone(), window, cx);
            })));
        }
        if can_pin && let Some(eid) = item.event_id.clone() {
            let r = room_id.clone();
            f = f.child(menu_item("mm-pin", Some(Icon::Pin), if pinned { "ピン留めを外す" } else { "ピン留め" }, false, t).on_click(cx.listener(move |this, _, _, cx| {
                this.core.send(Command::Pin { room_id: r.clone(), event_id: eid.clone(), pin: !pinned });
                this.core.send(Command::LoadRoomDetails(r.clone()));
                this.menu = None;
                cx.notify();
            })));
        }
        let text = item.plain_body.clone();
        f = f.child(menu_item("mm-copy", Some(Icon::Copy), "テキストをコピー", false, t).on_click(cx.listener(move |this, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            this.menu = None;
            cx.notify();
        })));
        if let Some(eid) = item.event_id.clone() {
            let link = format!("https://matrix.to/#/{}/{}", room_id, eid);
            f = f.child(menu_item("mm-link", Some(Icon::Link), "リンクをコピー", false, t).on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                this.menu = None;
                cx.notify();
            })));
        }
        if let Some((m, name)) = media {
            f = f.child(menu_item("mm-save", Some(Icon::Download), "保存", false, t).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.save_media(m.clone(), name.clone(), cx);
                cx.notify();
            })));
        }
        if !item.is_own {
            let u = item.sender.clone();
            f = f.child(menu_sep(t)).child(menu_item("mm-ignore", Some(Icon::Ban), "このユーザーを無視", true, t).on_click(cx.listener(move |this, _, _, cx| {
                this.core.send(Command::IgnoreUser(u.clone()));
                this.menu = None;
                cx.notify();
            })));
        }
        if can_redact && sent {
            let (r, i, e) = (room_id.clone(), item.id.clone(), item.event_id.clone());
            f = f.child(menu_sep(t)).child(menu_item("mm-delete", Some(Icon::Trash), "削除", true, t).on_click(cx.listener(move |this, _, window, cx| {
                this.open_modal(Modal::ConfirmRedact { room_id: r.clone(), item_id: i.clone(), event_id: e.clone() }, window, cx)
            })));
        }
        f.into_any_element()
    }

    fn member_menu(&mut self, room_id: RoomId, user_id: UserId, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let me = self.account.as_ref().map(|a| a.user_id.clone()).unwrap_or_default();
        let details = self.room_details.get(&room_id).cloned();
        let member = details.as_ref().and_then(|d| d.members.iter().find(|m| m.user_id == user_id).cloned());
        let their_level = member.as_ref().map(|m| m.power_level).unwrap_or(0);
        let own_level = details.as_ref().map(|d| d.own_power_level).unwrap_or(0);
        let can_kick = details.as_ref().is_some_and(|d| d.can_kick) && own_level > their_level;
        let can_ban = details.as_ref().is_some_and(|d| d.can_ban) && own_level > their_level;
        let name = member.as_ref().map(|m| m.display_name.clone()).unwrap_or(user_id.clone());
        let is_me = user_id == me;
        let mut f = menu_frame(t).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .child(avatar(&name, self.media_image(&member.as_ref().and_then(|m| m.avatar.clone()), Some((96, 96))), px(36.)))
                .child(div().flex().flex_col().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(name.clone())).child(div().text_xs().text_color(t.text_faint).truncate().child(user_id.clone()))),
        );
        f = f.child(menu_sep(t));
        if !is_me {
            let u = user_id.clone();
            f = f.child(menu_item("mem-dm", Some(Icon::Chat), "ダイレクトメッセージ", false, t).on_click(cx.listener(move |this, _, _, cx| {
                // 既存の DM があればそこへ
                this.core.send(Command::CreateDm { user_id: u.clone() });
                this.menu = None;
                cx.notify();
            })));
            let mention = format!("{name} ");
            f = f.child(menu_item("mem-mention", Some(Icon::AtSign), "メンション", false, t).on_click(cx.listener(move |this, _, window, cx| {
                let m = mention.clone();
                this.inputs.composer.update(cx, |i, cx| {
                    i.insert(&m, cx);
                    i.focus(window, cx);
                });
                this.menu = None;
                cx.notify();
            })));
        }
        let u = user_id.clone();
        f = f.child(menu_item("mem-copy", Some(Icon::Copy), "ユーザー ID をコピー", false, t).on_click(cx.listener(move |this, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(u.clone()));
            this.menu = None;
            cx.notify();
        })));
        if !is_me {
            if can_kick || can_ban {
                f = f.child(menu_sep(t));
            }
            if can_kick {
                let (r, u) = (room_id.clone(), user_id.clone());
                f = f.child(menu_item("mem-kick", Some(Icon::UserMinus), "キック", true, t).on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal(Modal::KickBan { room_id: r.clone(), user_id: u.clone(), ban: false }, window, cx)
                })));
            }
            if can_ban {
                let (r, u) = (room_id.clone(), user_id.clone());
                f = f.child(menu_item("mem-ban", Some(Icon::Ban), "BAN", true, t).on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal(Modal::KickBan { room_id: r.clone(), user_id: u.clone(), ban: true }, window, cx)
                })));
            }
            let u = user_id.clone();
            let ignored = self.ignored.contains(&user_id);
            f = f.child(menu_sep(t)).child(menu_item("mem-ignore", Some(Icon::EyeOff), if ignored { "無視をやめる" } else { "無視する" }, !ignored, t).on_click(cx.listener(move |this, _, _, cx| {
                if ignored {
                    this.core.send(Command::UnignoreUser(u.clone()));
                } else {
                    this.core.send(Command::IgnoreUser(u.clone()));
                }
                this.core.send(Command::LoadIgnoredUsers);
                this.menu = None;
                cx.notify();
            })));
        }
        f.into_any_element()
    }

    fn call_mic_menu(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let d = self.call_ui.devices.clone();
        let l = self.call_ui.local.clone();
        let mut f = menu_frame(t).min_w(px(280.)).child(menu_label("マイク", t));
        if d.microphones.is_empty() {
            f = f.child(div().px_3().py_2().text_sm().text_color(t.text_muted).child("マイクが見つかりません"));
        }
        for m in d.microphones {
            let id = m.id.clone();
            f = f.child(check_item(SharedString::from(format!("mic-{}", m.id)), m.name.clone(), d.selected_microphone.as_deref() == Some(m.id.as_str()), t).on_click(cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.call_cmd(CallCommand::SelectMicrophone(id.clone()));
                this.update_settings(window, cx, |s| s.media.microphone = Some(id));
                this.menu = None;
            })));
        }
        f = f.child(menu_sep(t)).child(menu_label("スピーカー", t));
        if d.speakers.is_empty() {
            f = f.child(div().px_3().py_2().text_sm().text_color(t.text_muted).child("スピーカーが見つかりません"));
        }
        for s in d.speakers {
            let id = s.id.clone();
            f = f.child(check_item(SharedString::from(format!("spk-{}", s.id)), s.name.clone(), d.selected_speaker.as_deref() == Some(s.id.as_str()), t).on_click(cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.call_cmd(CallCommand::SelectSpeaker(id.clone()));
                this.update_settings(window, cx, |s| s.media.speaker = Some(id));
                this.menu = None;
            })));
        }
        f.child(menu_sep(t))
            .child(check_item("mic-ns", "ノイズ抑制", l.noise_suppression, t).on_click(cx.listener(|this, _, window, cx| {
                this.update_settings(window, cx, |s| s.media.noise_suppression = !s.media.noise_suppression);
            })))
            .child(check_item("mic-ec", "エコーキャンセル", l.echo_cancellation, t).on_click(cx.listener(|this, _, window, cx| {
                this.update_settings(window, cx, |s| s.media.echo_cancellation = !s.media.echo_cancellation);
            })))
            .child(check_item("mic-deafen", "スピーカーをミュート", l.deafened, t).on_click(cx.listener(|this, _, _, cx| {
                this.call_cmd(CallCommand::ToggleDeafen);
                cx.notify();
            })))
            .into_any_element()
    }

    // ======================= トースト =======================

    pub fn render_toasts(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut col = div().absolute().bottom(px(24.)).left_0().right_0().flex().flex_col().items_center().gap_2();
        for Toast { id, text, error, .. } in self.toasts.clone() {
            col = col.child(
                div()
                    .id(SharedString::from(format!("toast-{id}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .max_w(px(560.))
                    .px_4()
                    .py_2()
                    .rounded_lg()
                    .shadow_lg()
                    .bg(if error { t.danger } else { t.surface })
                    .text_color(if error { gpui::white().into() } else { t.text })
                    .border_1()
                    .border_color(t.border)
                    .text_sm()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toasts.retain(|t| t.id != id);
                        cx.notify();
                    }))
                    .child(icon(if error { Icon::Alert } else { Icon::Info }, px(16.), if error { gpui::white().into() } else { t.text_muted }))
                    .child(text),
            );
        }
        col
    }
}

fn big_choice(id: &'static str, i: Icon, title: &str, desc: &str, t: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(t.border)
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .child(icon(i, px(24.), t.accent))
        .child(div().flex().flex_col().child(div().font_weight(FontWeight::SEMIBOLD).child(title.to_string())).child(div().text_xs().text_color(t.text_muted).child(desc.to_string())))
}

fn round_action(id: &'static str, i: Icon, label: &'static str, color: gpui::Hsla) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .cursor_pointer()
        .child(div().size(px(56.)).rounded_full().bg(color).flex().items_center().justify_center().hover(|s| s.opacity(0.85)).child(icon(i, px(26.), gpui::white().into())))
        .child(div().text_xs().child(label))
}
