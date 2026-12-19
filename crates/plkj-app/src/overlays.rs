//! モーダル・ポップアップメニュー・トースト。

use gpui::{
    Anchor, AnyElement, ClipboardItem, Context, FontWeight, ImageSource, IntoElement, MouseButton,
    ObjectFit, SharedString, Window, anchored, deferred, div, img, point, prelude::*, px,
};
use plkj_call::{CallCommand, REACTIONS};
use plkj_core::{Command, model::*, settings::RoomNotifyMode};
use plkj_i18n::{t, tf};

use crate::{
    app::{AppView, MenuKind, Modal, OpenMenu, SettingsTab, Toast},
    icons::Icon,
    media::MediaState,
    theme::Theme,
    widgets::{
        ButtonKind, avatar, button, field, icon, menu_frame, menu_item, modal_frame, toggle,
    },
};

fn buttons_row() -> gpui::Div {
    div().flex().justify_end().gap_2().pt_2()
}

fn text_block(s: impl Into<SharedString>, t: &Theme) -> gpui::Div {
    div().text_sm().text_color(t.text_muted).child(s.into())
}

fn menu_label(s: &str, t: &Theme) -> gpui::Div {
    div()
        .px_3()
        .pt_2()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_faint)
        .child(s.to_string())
}

fn menu_sep(t: &Theme) -> gpui::Div {
    div().h(px(1.)).my_1().bg(t.border)
}

fn check_item(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    menu_item(
        id,
        Some(if checked { Icon::Check } else { Icon::Blank }),
        label,
        false,
        t,
    )
}

impl AppView {
    // ======================= モーダル =======================

    pub fn render_modal(
        &mut self,
        m: Modal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        // 誤って閉じると困るものは背景クリックで閉じない
        let backdrop_closes = !matches!(
            m,
            Modal::RecoveryKey(_)
                | Modal::Verification
                | Modal::IncomingCall { .. }
                | Modal::VerifyThisDevice
        );
        let content: AnyElement = match m {
            Modal::CreateRoom { encrypted } => modal_frame(t!("新しい部屋を作成", "Create a new room"), px(460.), &t)
                .child(field(Some(t!("名前", "Name")), self.inputs.modal_a.clone(), &t))
                .child(field(Some(t!("トピック", "Topic")), self.inputs.modal_b.clone(), &t))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().child(t!("エンドツーエンド暗号化", "End-to-end encryption")))
                                .child(text_block(t!("あとから無効にはできません", "This cannot be turned off later"), &t)),
                        )
                        .child(toggle("create-enc", encrypted, &t).on_click(cx.listener(move |this, _, _, cx| {
                            this.modal = Some(Modal::CreateRoom { encrypted: !encrypted });
                            cx.notify();
                        }))),
                )
                .child(self.ok_cancel(t!("作成", "Create"), ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::JoinRoom => modal_frame(t!("部屋に参加", "Join a room"), px(460.), &t)
                .child(field(Some(t!("部屋のアドレス", "Room address")), self.inputs.modal_a.clone(), &t))
                .child(self.ok_cancel(t!("参加", "Join"), ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::StartDm => modal_frame(t!("ダイレクトメッセージを開始", "Start a direct message"), px(480.), &t)
                .child(field(None, self.inputs.modal_a.clone(), &t))
                .child(self.user_result_list(None, &t, cx))
                .child(self.ok_cancel(t!("開始", "Start"), ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::Invite(room_id) => modal_frame(t!("この部屋に招待", "Invite to this room"), px(480.), &t)
                .child(field(None, self.inputs.modal_a.clone(), &t))
                .child(self.user_result_list(Some(room_id), &t, cx))
                .child(self.ok_cancel(t!("招待", "Invite"), ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::PasteImage { image, .. } => modal_frame(t!("画像を送信", "Send image"), px(520.), &t)
                .when_some(image, |d, r| d.child(img(r).max_w(px(470.)).max_h(px(420.)).object_fit(gpui::ObjectFit::Contain).rounded_md()))
                .child(self.ok_cancel(t!("送信", "Send"), ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::DropFiles { paths, .. } => modal_frame(t!("ファイルを送信", "Send files"), px(460.), &t)
                .children(paths.iter().map(|p| div().flex().items_center().gap_2().p_2().rounded_md().bg(t.surface).child(icon(Icon::File, px(20.), t.accent)).child(div().truncate().child(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()))))
                .child(self.ok_cancel(t!("送信", "Send"), ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::ConfirmLeave(room_id) => {
                let name = self.rooms.iter().find(|r| r.room_id == room_id).map(|r| r.name.clone()).unwrap_or_default();
                modal_frame(t!("部屋から退出", "Leave room"), px(440.), &t)
                    .child(text_block(tf!("「{name}」から退出しますか？ 招待制の部屋には再度招待されるまで戻れません。", "Leave \"{name}\"? You cannot return to an invite-only room until you are invited again."), &t))
                    .child(self.ok_cancel(t!("退出", "Leave"), ButtonKind::Danger, &t, cx))
                    .into_any_element()
            }
            Modal::ConfirmLogout { risky } => modal_frame(t!("ログアウト", "Sign out"), px(480.), &t)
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
                                t!("リカバリーが設定されておらず、これがサインイン中の最後のデバイスです。このままログアウトすると、暗号化されたメッセージを二度と読めなくなります。", "Recovery is not set up and this is your last signed-in device. If you sign out now, you will never be able to read your encrypted messages again."),
                            )),
                    )
                    .child(button("logout-setup-recovery", t!("先にリカバリーを設定する", "Set up recovery first"), ButtonKind::Primary, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.modal = None;
                        this.open_settings(SettingsTab::Encryption, cx);
                    })))
                })
                .when(!risky, |d| d.child(text_block(t!("このデバイスからログアウトしますか？ ローカルのデータは削除されます。", "Sign out of this device? Local data will be deleted."), &t)))
                .child(self.ok_cancel(if risky { t!("それでもログアウト", "Sign out anyway") } else { t!("ログアウト", "Sign out") }, ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::KickBan { room_id: _, user_id, ban } => modal_frame(if ban { t!("BAN する", "Ban") } else { t!("キックする", "Kick") }, px(440.), &t)
                .child(text_block(
                    if ban { tf!("{user_id} をこの部屋から BAN します。BAN を解除するまで戻れません。", "Ban {user_id} from this room. They cannot return until the ban is lifted.") } else { tf!("{user_id} をこの部屋から外します。", "Remove {user_id} from this room.") },
                    &t,
                ))
                .child(field(Some(t!("理由", "Reason")), self.inputs.modal_a.clone(), &t))
                .child(self.ok_cancel(if ban { t!("BAN", "Ban") } else { t!("キック", "Kick") }, ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::DeleteDevice(device_id) => modal_frame(t!("デバイスをサインアウト", "Sign out device"), px(440.), &t)
                .child(text_block(tf!("デバイス {device_id} をサインアウトさせます。確認のためパスワードを入力してください。", "Sign out device {device_id}. Enter your password to confirm."), &t))
                .child(field(Some(t!("パスワード", "Password")), self.inputs.password.clone(), &t))
                .child(self.ok_cancel(t!("サインアウト", "Sign out"), ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::ResetIdentity => modal_frame(t!("アイデンティティーのリセット", "Reset identity"), px(480.), &t)
                .child(
                    div().flex().gap_3().p_3().rounded_lg().bg(t.danger.opacity(0.12)).child(icon(Icon::Alert, px(22.), t.danger)).child(div().flex_1().text_sm().child(
                        t!("認証済みのデバイスや相手との信頼関係が消え、新しいリカバリーキーが作られます。過去の暗号化メッセージは読めなくなる場合があります。", "Trust with your verified devices and contacts will be lost and a new recovery key will be created. You may lose access to past encrypted messages."),
                    )),
                )
                .child(field(Some(t!("パスワード", "Password")), self.inputs.password.clone(), &t))
                .child(self.ok_cancel(t!("リセット", "Reset"), ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::RecoveryKey(k) => {
                let key = k.0.clone();
                modal_frame(t!("リカバリーキー", "Recovery key"), px(520.), &t)
                    .child(text_block(t!("このキーは今だけ表示されます。plkj は保存しません。パスワードマネージャーや紙など、安全な場所に控えてください。", "This key is shown only now. plkj does not save it. Keep it somewhere safe, such as a password manager or on paper."), &t))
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
                            .child(button("rk-copy", t!("コピー", "Copy"), ButtonKind::Secondary, &t).on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(key.as_str().to_string()));
                                this.toast(t!("コピーしました。貼り付けたらクリップボードを消してください", "Copied. Clear your clipboard after pasting it"), false, cx);
                            })))
                            .child(button("rk-done", t!("控えました", "I saved it"), ButtonKind::Primary, &t).on_click(cx.listener(|this, _, window, cx| {
                                this.modal = None;
                                this.core.send(Command::RefreshEncryptionStatus);
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))),
                    )
                    .into_any_element()
            }
            Modal::Recover => modal_frame(t!("リカバリーキーで復元", "Restore with recovery key"), px(480.), &t)
                .child(text_block(t!("リカバリーキー（またはセキュリティーフレーズ）を入力すると、このデバイスが認証され、過去のメッセージの鍵を復元します。入力したキーは保存しません。", "Enter your recovery key (or security phrase) to verify this device and restore keys for past messages. The key is not saved."), &t))
                .child(field(None, self.inputs.recovery.clone(), &t))
                .child(
                    buttons_row()
                        .child(button("rec-cancel", t!("キャンセル", "Cancel"), ButtonKind::Secondary, &t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))))
                        .child(button("rec-ok", t!("復元", "Restore"), ButtonKind::Primary, &t).on_click(cx.listener(|this, _, window, cx| this.submit_recovery(window, cx)))),
                )
                .into_any_element(),
            Modal::Verification => self.render_verification(&t, cx),
            Modal::VerifyThisDevice => modal_frame(t!("このデバイスを認証", "Verify this device"), px(500.), &t)
                .child(text_block(t!("暗号化されたメッセージを読むには、このデバイスを認証してください。", "Verify this device to read encrypted messages."), &t))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(big_choice("vtd-other", Icon::Smartphone, t!("別のデバイスで認証", "Verify with another device"), t!("ログイン済みの別のデバイスで絵文字を照合します", "Compare emoji on another signed-in device"), &t).on_click(cx.listener(|this, _, _, cx| {
                            this.verification = None;
                            this.modal = Some(Modal::Verification);
                            this.core.send(Command::RequestSelfVerification);
                            cx.notify();
                        })))
                        .child(big_choice("vtd-key", Icon::Key, t!("リカバリーキーを使う", "Use recovery key"), t!("リカバリーキーまたはセキュリティーフレーズを入力します", "Enter your recovery key or security phrase"), &t).on_click(cx.listener(|this, _, window, cx| {
                            this.open_modal(Modal::Recover, window, cx);
                        }))),
                )
                .child(buttons_row().child(button("vtd-later", t!("あとで", "Later"), ButtonKind::Ghost, &t).on_click(cx.listener(|this, _, window, cx| {
                    this.modal = None;
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))))
                .into_any_element(),
            Modal::ScreenPicker => {
                let mut list = div().id("screen-list").flex().flex_col().gap_1().max_h(px(360.)).overflow_y_scroll();
                let sources = self.call_ui.screen_sources.clone();
                if sources.is_empty() {
                    list = list.child(text_block(t!("一覧を取得しています… Linux の Wayland では「共有を開始」を押すとシステムの選択画面が開きます。", "Getting the list… On Linux Wayland, pressing \"Start sharing\" opens the system picker."), &t));
                }
                for s in sources {
                    let src = s.clone();
                    list = list.child(
                        menu_item(SharedString::from(format!("src-{}", s.id)), Some(if s.is_window { Icon::Image } else { Icon::Monitor }), if s.title.is_empty() { tf!("画面 {}", "Screen {}", s.id) } else { s.title.clone() }, false, &t)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.call_cmd(CallCommand::SetScreenShare { on: true, source: Some(src.clone()) });
                                this.modal = None;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            })),
                    );
                }
                modal_frame(t!("共有する画面を選択", "Choose a screen to share"), px(520.), &t)
                    .child(list)
                    .child(
                        buttons_row()
                            .child(button("sp-refresh", t!("再読み込み", "Reload"), ButtonKind::Ghost, &t).on_click(cx.listener(|this, _, _, _| this.call_cmd(CallCommand::ListScreenSources))))
                            .child(button("sp-cancel", t!("キャンセル", "Cancel"), ButtonKind::Secondary, &t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))))
                            .child(button("sp-default", t!("共有を開始", "Start sharing"), ButtonKind::Primary, &t).on_click(cx.listener(|this, _, window, cx| {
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
                modal_frame(t!("リアクション", "Reactions"), px(420.), &t).child(field(None, self.inputs.modal_a.clone(), &t)).child(grid).into_any_element()
            }
            Modal::EditRoom { .. } => modal_frame(t!("部屋を編集", "Edit room"), px(460.), &t)
                .child(field(Some(t!("名前", "Name")), self.inputs.modal_a.clone(), &t))
                .child(field(Some(t!("トピック", "Topic")), self.inputs.modal_b.clone(), &t))
                .child(self.ok_cancel(t!("保存", "Save"), ButtonKind::Primary, &t, cx))
                .into_any_element(),
            Modal::RoomFiles => {
                let room_id = self.selected_room.clone().unwrap_or_default();
                let mut list = div().id("room-files").flex().flex_col().gap_1().max_h(px(420.)).overflow_y_scroll();
                let mut count = 0;
                if let Some(snap) = self.timelines.get(&room_id).cloned() {
                    for e in snap.entries.iter().rev() {
                        if let plkj_core::model::TimelineEntry::Message(m) = e {
                            let label = match &m.body {
                                plkj_core::model::MessageBody::Image { caption, .. } => Some(caption.clone()),
                                plkj_core::model::MessageBody::Video { caption, .. } => Some(caption.clone()),
                                plkj_core::model::MessageBody::Audio { caption, .. } => Some(caption.clone()),
                                plkj_core::model::MessageBody::File { filename, .. } => Some(filename.clone()),
                                _ => None,
                            };
                            if let Some(label) = label {
                                count += 1;
                                let (rid, eid) = (room_id.clone(), m.event_id.clone().unwrap_or_default());
                                list = list.child(div().id(SharedString::from(format!("file-{eid}"))).flex().items_center().gap_2().px_2().py_1p5().rounded_md().cursor_pointer().hover(|s| s.bg(t.hover)).on_click(cx.listener(move |this, _, window, cx| { this.modal = None; this.jump_to_event(&rid, &eid, cx); this.inputs.composer.update(cx, |i, cx| i.focus(window, cx)); })).child(icon(Icon::File, px(16.), t.text_muted)).child(div().flex_1().min_w_0().truncate().child(label)).child(div().text_xs().text_color(t.text_faint).child(m.sender_name.clone())));
                            }
                        }
                    }
                }
                if count == 0 { list = list.child(text_block(t!("読み込み済みのファイルはありません", "No loaded files"), &t)); }
                modal_frame(t!("ファイル", "Files"), px(520.), &t).child(list).into_any_element()
            }
            Modal::StickerPicker => {
                let room_id = self.selected_room.clone().unwrap_or_default();
                let mut content = div().id("sticker-list").flex().flex_col().gap_3().max_h(px(420.)).overflow_y_scroll();
                if self.image_packs.is_empty() {
                    content = content.child(text_block(t!("この部屋・スペースに絵文字パックがありません（読み込み中の場合もあります）", "No image packs in this room or spaces (may still be loading)"), &t));
                }
                for pack in self.image_packs.clone() {
                    let mut grid = div().flex().flex_wrap().gap_1();
                    for image in &pack.images {
                        let (rid, body, media, code, sticker) = (room_id.clone(), image.body.clone(), image.media.clone(), image.shortcode.clone(), image.sticker);
                        let thumb = self.media_image(&Some(image.media.clone()), Some((96, 96)));
                        grid = grid.child(
                            div().id(SharedString::from(format!("pack-{}-{}", pack.name, image.shortcode)))
                                .size(px(56.)).flex().items_center().justify_center().rounded_md().cursor_pointer().hover(|s| s.bg(t.hover))
                                .tooltip(crate::widgets::tooltip(format!(":{}:", image.shortcode)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if sticker {
                                        this.core.send(Command::SendSticker { room_id: rid.clone(), body: body.clone(), media: media.clone() });
                                        this.modal = None;
                                    } else {
                                        this.inputs.composer.update(cx, |i, cx| { i.insert(&format!(":{code}: "), cx); i.focus(window, cx); });
                                        this.modal = None;
                                    }
                                    cx.notify();
                                }))
                                .child(match thumb {
                                    Some(r) => img(ImageSource::Render(r)).size(px(48.)).object_fit(ObjectFit::Contain).into_any_element(),
                                    None => div().text_xs().child(format!(":{}:", image.shortcode)).into_any_element(),
                                }),
                        );
                    }
                    content = content.child(div().flex().flex_col().gap_1().child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(t.text_muted).child(pack.name.clone())).child(grid));
                }
                modal_frame(t!("ステッカー・カスタム絵文字", "Stickers and custom emoji"), px(520.), &t).child(content).into_any_element()
            }
            Modal::Forward(item) => {
                let (media, filename) = match &item.body {
                    MessageBody::Image { media, caption, .. } | MessageBody::Video { media, caption, .. } | MessageBody::Audio { media, caption } => (Some(media.clone()), caption.clone()),
                    MessageBody::File { media, filename, .. } => (Some(media.clone()), filename.clone()),
                    MessageBody::Sticker { media, body } => (Some(media.clone()), body.clone()),
                    _ => (None, String::new()),
                };
                let body = item.plain_body.clone();
                let mut list = div().id("forward-list").flex().flex_col().gap_1().max_h(px(360.)).overflow_y_scroll();
                for r in self.rooms.iter().filter(|r| r.membership == Membership::Joined && !r.is_space) {
                    let (rid, b, m, f) = (r.room_id.clone(), body.clone(), media.clone(), filename.clone());
                    list = list.child(
                        div().id(SharedString::from(format!("forward-{}", r.room_id)))
                            .p_2().rounded_md().cursor_pointer().hover(|s| s.bg(t.hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.core.send(Command::Forward { room_id: rid.clone(), body: b.clone(), media: m.clone(), filename: f.clone() });
                                this.modal = None;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .child(div().text_sm().truncate().child(r.name.clone())),
                    );
                }
                modal_frame(t!("転送先を選択", "Forward to"), px(440.), &t).child(list).into_any_element()
            }
            Modal::RoomSearch => {
                let q = self.inputs.modal_a.read(cx).text().trim().to_lowercase();
                let room_id = self.selected_room.clone().unwrap_or_default();
                let mut list = div().id("room-search-list").flex().flex_col().gap_1().max_h(px(360.)).overflow_y_scroll();
                if q.is_empty() {
                    list = list.child(text_block(t!("読み込み済みのメッセージから検索します", "Searches loaded messages"), &t));
                } else if let Some(snap) = self.timelines.get(&room_id) {
                    let mut found = 0;
                    for e in snap.entries.iter().rev() {
                        let TimelineEntry::Message(m) = e else { continue };
                        if !m.plain_body.to_lowercase().contains(&q) && !m.sender_name.to_lowercase().contains(&q) {
                            continue;
                        }
                        found += 1;
                        if found > 50 { break; }
                        let (r, eid) = (room_id.clone(), m.event_id.clone().unwrap_or_default());
                        list = list.child(
                            div()
                                .id(SharedString::from(format!("search-{}", m.id)))
                                .p_2().rounded_md().cursor_pointer().hover(|s| s.bg(t.hover))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.modal = None;
                                    this.jump_to_event(&r, &eid, cx);
                                    this.focus_handle.focus(window, cx);
                                }))
                                .child(div().text_xs().text_color(t.text_muted).child(m.sender_name.clone()))
                                .child(div().text_sm().truncate().child(m.plain_body.replace('\n', " "))),
                        );
                    }
                    if found == 0 {
                        list = list.child(text_block(t!("見つかりませんでした", "No results"), &t));
                    }
                }
                modal_frame(t!("部屋内検索", "Search in room"), px(520.), &t).child(field(None, self.inputs.modal_a.clone(), &t)).child(list).into_any_element()
            }
            Modal::PinnedList => {
                let room_id = self.selected_room.clone().unwrap_or_default();
                let pinned = self.room_details.get(&room_id).map(|d| d.pinned_messages.clone()).unwrap_or_default();
                let mut list = div().id("pinned-list").flex().flex_col().gap_1().max_h(px(360.)).overflow_y_scroll();
                if pinned.is_empty() {
                    list = list.child(text_block(t!("ピン留めされたメッセージはありません", "No pinned messages"), &t));
                }
                for pm in &pinned {
                    let eid = &pm.event_id;
                    let (r, e2) = (room_id.clone(), eid.clone());
                    let sender = pm.sender.clone();
                    let body = if pm.body.is_empty() {
                        t!("（読み込めませんでした）", "(could not load)").to_string()
                    } else {
                        pm.body.replace('\n', " ")
                    };
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("pinned-{eid}")))
                            .p_2().rounded_md().cursor_pointer().hover(|s| s.bg(t.hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.modal = None;
                                this.jump_to_event(&r, &e2, cx);
                                this.focus_handle.focus(window, cx);
                            }))
                            .when(!sender.is_empty(), |d| d.child(div().text_xs().text_color(t.text_muted).child(sender)))
                            .child(div().text_sm().truncate().child(body)),
                    );
                }
                modal_frame(t!("ピン留め一覧", "Pinned messages"), px(520.), &t).child(list).into_any_element()
            }
            Modal::ImageView { media, name } => {
                let state = self.media.get(&crate::media::key(&media, None)).cloned();
                // ウィンドウ内に全体が収まる大きさまで縮小する
                let vp = window.viewport_size();
                let max_w = (vp.width * 0.9).min(px(1100.));
                let max_h = (vp.height - px(120.)).max(px(200.));
                let fit_size = |iw: f32, ih: f32| {
                    let scale = (f32::from(max_w) / iw).min(f32::from(max_h) / ih).min(1.0);
                    (px(iw * scale), px(ih * scale))
                };
                let image: AnyElement = match state {
                    Some(MediaState::Ready(r)) => {
                        let s = r.size(0);
                        let (w, h) = fit_size(s.width.0 as f32, s.height.0 as f32);
                        let zoom = self.image_zoom;
                        let (zw, zh) = (w * zoom, h * zoom);
                        let left = (max_w - zw) / 2.0 + px(self.image_pan.0);
                        let top = (max_h - zh) / 2.0 + px(self.image_pan.1);
                        div().relative().w(max_w).h(max_h).overflow_hidden().cursor_pointer()
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.image_drag = Some((f32::from(ev.position.x), f32::from(ev.position.y), this.image_pan.0, this.image_pan.1, false));
                            }))
                            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                                if let Some((sx, sy, px0, py0, _)) = this.image_drag {
                                    let dx = f32::from(ev.position.x) - sx;
                                    let dy = f32::from(ev.position.y) - sy;
                                    if dx.abs() + dy.abs() > 4.0 {
                                        this.image_pan = (px0 + dx, py0 + dy);
                                        this.image_drag = Some((sx, sy, px0, py0, true));
                                        cx.notify();
                                    }
                                }
                            }))
                            .on_mouse_up(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseUpEvent, _, cx| {
                                cx.stop_propagation();
                                let moved = this.image_drag.map(|d| d.4).unwrap_or(false);
                                this.image_drag = None;
                                if !moved {
                                    if this.image_zoom > 1.01 {
                                        this.image_zoom = 1.0;
                                        this.image_pan = (0.0, 0.0);
                                    } else {
                                        this.image_zoom = 2.5;
                                    }
                                    cx.notify();
                                }
                                let _ = ev;
                            }))
                            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                                cx.stop_propagation();
                                let dy = f32::from(ev.delta.pixel_delta(px(20.)).y);
                                this.image_zoom = (this.image_zoom * (1.0 - dy * 0.002)).clamp(1.0, 5.0);
                                if this.image_zoom <= 1.01 {
                                    this.image_pan = (0.0, 0.0);
                                }
                                cx.notify();
                            }))
                            .child(div().absolute().left(left).top(top).child(img(ImageSource::Render(r)).w(zw).h(zh).object_fit(ObjectFit::Contain)))
                            .into_any_element()
                    }
                    Some(MediaState::Animated(a)) => img(ImageSource::Image(a)).w(max_w).h(max_h).object_fit(ObjectFit::Contain).into_any_element(), 
                    Some(MediaState::Failed) => text_block(t!("画像を読み込めませんでした", "Could not load the image"), &t).into_any_element(),
                    _ => text_block(t!("読み込み中…", "Loading…"), &t).into_any_element(),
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
                            .child(crate::widgets::icon_button_colored("iv-save", Icon::Download, t!("保存", "Save"), &t, gpui::white()).on_click(cx.listener(move |this, _, _, cx| this.save_media(m2.clone(), n2.clone(), cx))))
                            .child(crate::widgets::icon_button_colored("iv-close", Icon::Close, t!("閉じる", "Close"), &t, gpui::white()).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))),
                    )
                    .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(image))
                    .into_any_element()
            }
            Modal::VideoView { media, name } => {
                let vp = window.viewport_size();
                let max_w = (vp.width * 0.9).min(px(1100.));
                let max_h = (vp.height - px(180.)).max(px(200.));
                let (frame, playing, position, duration, volume) = match &self.video {
                    Some(v) => (v.frame.clone(), v.playing, v.position, v.duration, v.volume),
                    None => (None, false, 0.0, 0.0, 1.0),
                };
                let controls_w = f32::from(max_w.min(px(800.))); 
                let fmt_time = |s: f64| {
                    let s = s.max(0.0) as u64;
                    format!("{}:{:02}", s / 60, s % 60)
                };
                let frac = if duration > 0.0 {
                    (position / duration).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let (m2, n2) = (media.clone(), name.clone());
                let body: AnyElement = match frame {
                    Some(r) => {
                        let s = r.size(0);
                        let scale = (f32::from(max_w) / s.width.0 as f32)
                            .min(f32::from(max_h) / s.height.0 as f32)
                            .min(1.0);
                        img(ImageSource::Render(r))
                            .w(px(s.width.0 as f32 * scale))
                            .h(px(s.height.0 as f32 * scale))
                            .object_fit(ObjectFit::Contain)
                            .into_any_element()
                    }
                    None => div()
                        .w(px(640.))
                        .h(px(360.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(gpui::white())
                        .child(t!("読み込み中…", "Loading…"))
                        .into_any_element(),
                };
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
                            .child(crate::widgets::icon_button_colored("vv-save", Icon::Download, t!("保存", "Save"), &t, gpui::white()).on_click(cx.listener(move |this, _, _, cx| this.save_media(m2.clone(), n2.clone(), cx))))
                            .child(crate::widgets::icon_button_colored("vv-close", Icon::Close, t!("閉じる", "Close"), &t, gpui::white()).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))),
                    )
                    .child(
                        div()
                            .id("vv-body")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(v) = &mut this.video {
                                    v.toggle();
                                }
                                cx.notify();
                            }))
                            .child(body),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .w(max_w.min(px(800.)))
                            .child(crate::widgets::icon_button_colored("vv-play", if playing { Icon::Pause } else { Icon::Play }, if playing { t!("一時停止", "Pause") } else { t!("再生", "Play") }, &t, gpui::white()).on_click(cx.listener(|this, _, _, cx| {
                                if let Some(v) = &mut this.video {
                                    v.toggle();
                                }
                                cx.notify();
                            })))
                            .child(div().text_xs().text_color(gpui::white()).child(format!("{} / {}", fmt_time(position), fmt_time(duration))))
                            .child(div().flex_1())
                            .child(crate::widgets::icon_button_colored("vv-mute", Icon::Volume, t!("音量", "Volume"), &t, gpui::white()).on_click(cx.listener(|this, _, _, cx| {
                                if let Some(v) = &mut this.video {
                                    let next = if v.volume > 0.0 { 0.0 } else { 1.0 };
                                    v.set_volume(next);
                                }
                                cx.notify();
                            })))
                            .child(
                                div()
                                    .id("vv-volume")
                                    .w(px(80.))
                                    .h(px(12.))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                        if let Some(v) = &mut this.video {
                                            v.begin_volume_drag(f32::from(ev.position.x));
                                        }
                                        cx.notify();
                                    }))
                                    .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                                        if ev.pressed_button == Some(MouseButton::Left) {
                                            if let Some(v) = &mut this.video {
                                                v.drag_volume(f32::from(ev.position.x));
                                            }
                                            cx.notify();
                                        }
                                    }))
                                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        if let Some(v) = &mut this.video {
                                            v.end_volume_drag();
                                        }
                                        cx.notify();
                                    }))
                                    .child(div().w_full().h(px(4.)).rounded_full().bg(gpui::white().opacity(0.3)).child(div().h_full().w(gpui::relative(volume)).rounded_full().bg(gpui::white()))),
                            )
                            .child(crate::widgets::icon_button_colored("vv-full", Icon::Fullscreen, t!("全画面", "Fullscreen"), &t, gpui::white()).on_click(cx.listener(|_, _, window, _| window.toggle_fullscreen()))),
                    )
                    .child(
                        div()
                            .id("vv-seek")
                            .w(max_w.min(px(800.)))
                            .h(px(12.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                if let Some(v) = &mut this.video {
                                    v.begin_seek_drag(f32::from(ev.position.x), controls_w);
                                }
                                cx.notify();
                            }))
                            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                                if ev.pressed_button == Some(MouseButton::Left) {
                                    if let Some(v) = &mut this.video {
                                        v.drag_seek(f32::from(ev.position.x));
                                    }
                                    cx.notify();
                                }
                            }))
                            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                if let Some(v) = &mut this.video {
                                    v.end_seek_drag();
                                }
                                cx.notify();
                            }))
                            .child(div().w_full().h(px(4.)).rounded_full().bg(gpui::white().opacity(0.3)).child(div().h_full().w(gpui::relative(frac)).rounded_full().bg(t.accent))),
                    )
                    .into_any_element()
            }
            Modal::ConfirmRedact { .. } => modal_frame(t!("メッセージを削除", "Delete message"), px(420.), &t)
                .child(text_block(t!("このメッセージを削除しますか？ 全員の画面から消えます。", "Delete this message? It will be removed for everyone."), &t))
                .child(self.ok_cancel(t!("削除", "Delete"), ButtonKind::Danger, &t, cx))
                .into_any_element(),
            Modal::IncomingCall { room_id, sender, video, notification_id, .. } => {
                let room_name = self.rooms.iter().find(|r| r.room_id == room_id.as_str()).map(|r| r.name.clone()).unwrap_or_default();
                let rid = room_id.to_string();
                let decline_room = room_id.clone();
                modal_frame(t!("着信", "Incoming call"), px(380.), &t)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .py_2()
                            .child(avatar(&room_name, None, px(72.)))
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(room_name.clone()))
                            .child(text_block(tf!("{sender} から{}通話", "{} call from {sender}", if video { t!("ビデオ", "Video") } else { t!("音声", "Voice") }), &t)),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .gap_6()
                            .child(
                                round_action("call-decline", Icon::PhoneOff, t!("拒否", "Decline"), t.danger).on_click(cx.listener(move |this, _, window, cx| {
                                    this.modal = None;
                                    this.call_cmd(CallCommand::Decline { room_id: decline_room.clone(), notification_id: notification_id.clone() });
                                    this.focus_handle.focus(window, cx);
                                    cx.notify();
                                })),
                            )
                            .child(round_action("call-accept", if video { Icon::Video } else { Icon::Phone }, t!("応答", "Answer"), t.success).on_click(cx.listener(move |this, _, window, cx| {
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
            .when(backdrop_closes, |d| {
                d.on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))
            })
            .child(
                div()
                    .id("modal-content")
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(content),
            )
    }

    fn ok_cancel(
        &self,
        ok: &'static str,
        kind: ButtonKind,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        buttons_row()
            .child(
                button(
                    "modal-cancel",
                    t!("キャンセル", "Cancel"),
                    ButtonKind::Secondary,
                    t,
                )
                .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))),
            )
            .child(
                button("modal-ok", ok, kind, t)
                    .on_click(cx.listener(|this, _, window, cx| this.submit_modal(window, cx))),
            )
    }

    fn user_result_list(
        &self,
        invite_to: Option<RoomId>,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut list = div()
            .id("user-results")
            .flex()
            .flex_col()
            .max_h(px(280.))
            .overflow_y_scroll();
        if self.user_results.is_empty() {
            let typed = self.inputs.modal_a.read(cx).text().trim().len();
            list = list.child(text_block(
                if typed >= 2 {
                    t!(
                        "見つかりません。@user:example.com の形式で入力すると直接指定できます。",
                        "Not found. Enter @user:example.com to specify a user directly."
                    )
                } else {
                    t!(
                        "2文字以上入力すると検索します",
                        "Type at least 2 characters to search"
                    )
                },
                t,
            ));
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
                                this.core.send(Command::Invite {
                                    room_id: room.clone(),
                                    user_id: uid.clone(),
                                });
                                this.core.send(Command::LoadRoomDetails(room.clone()));
                            }
                            None => this.core.send(Command::CreateDm {
                                user_id: uid.clone(),
                            }),
                        }
                        this.modal = None;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }))
                    .child(avatar(
                        &name,
                        self.media_image(&u.avatar, Some((96, 96))),
                        px(32.),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(name))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .truncate()
                                    .child(u.user_id.clone()),
                            ),
                    ),
            );
        }
        list
    }

    fn render_verification(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let me = self
            .account
            .as_ref()
            .map(|a| a.user_id.clone())
            .unwrap_or_default();
        let v = self.verification.clone();
        let frame = modal_frame(t!("デバイスの認証", "Device verification"), px(520.), t);
        let cancel = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            button(id, label, ButtonKind::Secondary, t)
                .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))
        };
        let body: AnyElement = match v {
            None | Some(VerificationView::Requested { .. }) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(text_block(t!("ログイン済みの別のデバイス（Element など）で認証リクエストを承認してください。", "Approve the verification request on another signed-in device (such as Element)."), t))
                .child(div().flex().items_center().gap_2().child(icon(Icon::Clock, px(18.), t.text_muted)).child(text_block(t!("相手の応答を待っています…", "Waiting for the other side…"), t)))
                .child(buttons_row().child(cancel("ver-cancel", t!("キャンセル", "Cancel"), cx)))
                .into_any_element(),
            Some(VerificationView::Incoming { flow_id, user_id, device }) => {
                let uid = user_id.clone();
                let f = flow_id.clone();
                let who = if user_id == me { tf!("あなたの別のデバイス{}", "Your other device{}", device.map(|d| tf!("（{d}）", " ({d})")).unwrap_or_default()) } else { user_id.clone() };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(text_block(tf!("{who} から認証のリクエストが届きました。", "{who} sent a verification request."), t))
                    .child(
                        buttons_row().child(cancel("ver-decline", t!("拒否", "Decline"), cx)).child(button("ver-accept", t!("承認", "Accept"), ButtonKind::Primary, t).on_click(cx.listener(move |this, _, _, cx| {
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
                .child(div().flex().items_center().gap_2().child(icon(Icon::Clock, px(18.), t.text_muted)).child(text_block(t!("相手のデバイスの確認を待っています…", "Waiting for the other device to confirm…"), t)))
                .child(buttons_row().child(cancel("ver-cancel2", t!("キャンセル", "Cancel"), cx)))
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
                            .child(div().text_xs().text_color(t.text_muted).text_center().child(if plkj_i18n::is_en() { e.description.clone() } else { crate::emoji::sas_name_ja(&e.description).to_string() })),
                    );
                }
                let other = self.verification_user(&me);
                let (u1, f1) = (other.clone(), flow_id.clone());
                let (u2, f2) = (other, flow_id);
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(text_block(t!("相手のデバイスに、同じ絵文字が同じ順番で表示されているか確認してください。", "Check that the other device shows the same emoji in the same order."), t))
                    .child(row)
                    .child(
                        buttons_row()
                            .child(button("sas-no", t!("一致しない", "They don't match"), ButtonKind::Danger, t).on_click(cx.listener(move |this, _, _, cx| {
                                this.core.send(Command::MismatchSas { user_id: u1.clone(), flow_id: f1.clone() });
                                cx.notify();
                            })))
                            .child(button("sas-yes", t!("一致する", "They match"), ButtonKind::Primary, t).on_click(cx.listener(move |this, _, _, cx| {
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
                .child(div().flex().items_center().gap_2().child(icon(Icon::ShieldCheck, px(24.), t.success)).child(div().child(t!("認証しました", "Verified"))))
                .child(buttons_row().child(button("ver-done", t!("閉じる", "Close"), ButtonKind::Primary, t).on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))))
                .into_any_element(),
            Some(VerificationView::Cancelled { reason, .. }) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().flex().items_center().gap_2().child(icon(Icon::ShieldAlert, px(24.), t.warning)).child(div().child(t!("認証は中止されました", "Verification was cancelled"))))
                .child(text_block(reason, t))
                .child(
                    buttons_row().child(cancel("ver-close", t!("閉じる", "Close"), cx)).child(button("ver-retry", t!("もう一度", "Try again"), ButtonKind::Primary, t).on_click(cx.listener(|this, _, _, cx| {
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
        self.verification_peer
            .clone()
            .unwrap_or_else(|| me.to_string())
    }

    // ======================= メニュー =======================

    pub fn render_menu(
        &mut self,
        m: OpenMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        let items: AnyElement = match m.kind.clone() {
            MenuKind::Compose => menu_frame(&t)
                .child(
                    menu_item(
                        "m-newroom",
                        Some(Icon::Hash),
                        t!("新しい部屋", "New room"),
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_modal(Modal::CreateRoom { encrypted: true }, window, cx)
                    })),
                )
                .child(
                    menu_item(
                        "m-dm",
                        Some(Icon::User),
                        t!("ダイレクトメッセージを開始", "Start a direct message"),
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_modal(Modal::StartDm, window, cx)
                    })),
                )
                .child(
                    menu_item(
                        "m-join",
                        Some(Icon::Compass),
                        t!("部屋に参加", "Join a room"),
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_modal(Modal::JoinRoom, window, cx)
                    })),
                )
                .into_any_element(),
            MenuKind::Room(room_id) => self.room_menu(room_id, &t, cx),
            MenuKind::Message { room_id, item } => self.message_menu(room_id, *item, &t, cx),
            MenuKind::Member { room_id, user_id } => self.member_menu(room_id, user_id, &t, cx),
            MenuKind::Pinned { room_id, event_id, item } => self.pinned_menu(room_id, event_id, item, &t, cx), 
            MenuKind::CallMic => self.call_mic_menu(&t, cx),
            MenuKind::CallCamera => {
                let d = self.call_ui.devices.clone();
                let mut f = menu_frame(&t).child(menu_label(t!("カメラ", "Camera"), &t));
                if d.cameras.is_empty() {
                    f = f.child(
                        div()
                            .px_3()
                            .py_2()
                            .text_sm()
                            .text_color(t.text_muted)
                            .child(t!("カメラが見つかりません", "No camera found")),
                    );
                }
                for c in d.cameras {
                    let idx = c.index;
                    f = f.child(
                        check_item(
                            SharedString::from(format!("cm-{idx}")),
                            c.name.clone(),
                            d.selected_camera == Some(idx),
                            &t,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.call_cmd(CallCommand::SelectCamera(idx));
                                this.update_settings(window, cx, |s| {
                                    s.media.camera = Some(idx.to_string())
                                });
                                this.menu = None;
                            },
                        )),
                    );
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
                    .child(
                        menu_item(
                            "cr-hand",
                            Some(Icon::Hand),
                            if raised {
                                t!("手を下ろす", "Lower hand")
                            } else {
                                t!("手を挙げる", "Raise hand")
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.call_cmd(CallCommand::SetHandRaised(!raised));
                            this.menu = None;
                            cx.notify();
                        })),
                    )
                    .into_any_element()
            }
            MenuKind::CallMore => {
                let l = self.call_ui.local.clone();
                menu_frame(&t)
                    .child(menu_item("cmore-av", Some(Icon::Sliders), t!("音声とビデオの設定", "Audio and video settings"), false, &t).on_click(cx.listener(|this, _, _, cx| this.open_settings(SettingsTab::VoiceVideo, cx))))
                    .child(menu_item("cmore-fs", Some(Icon::Maximize), t!("全画面表示の切り替え", "Toggle full screen"), false, &t).on_click(cx.listener(|this, _, window, cx| {
                        this.menu = None;
                        window.toggle_fullscreen();
                        cx.notify();
                    })))
                    .child(check_item("cmore-deafen", t!("スピーカーをミュート", "Mute speakers"), l.deafened, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.call_cmd(CallCommand::ToggleDeafen);
                        this.menu = None;
                        cx.notify();
                    })))
                    .child(check_item("cmore-ptt", t!("プッシュトゥトーク", "Push to talk"), l.push_to_talk, &t).on_click(cx.listener(move |this, _, _, cx| {
                        this.call_cmd(CallCommand::SetPushToTalkMode(!l.push_to_talk));
                        if !l.push_to_talk && this.effective_bindings().get(plkj_hotkeys::HotkeyAction::PushToTalk.key()).cloned().flatten().is_none() {
                            this.toast(t!("キーボード設定でプッシュトゥトークのキーを割り当ててください", "Assign a push-to-talk key in Keyboard settings"), false, cx);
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                }),
            )
            .child(deferred(
                {
                    // 通話バーのメニューはボタンを隠さないよう上向きに開く
                    let upward = matches!(
                        m.kind,
                        MenuKind::CallMic
                            | MenuKind::CallCamera
                            | MenuKind::CallReactions
                            | MenuKind::CallMore
                    );
                    let a = anchored().snap_to_window_with_margin(px(8.));
                    if upward {
                        a.anchor(Anchor::BottomLeft)
                            .position(point(m.position.x, m.position.y - px(30.)))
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
        let invited = room
            .as_ref()
            .is_some_and(|r| r.membership == Membership::Invited);
        let mode = self.settings.room_notify_mode(&room_id);
        let mut f = menu_frame(t);
        if invited {
            let (a, b) = (room_id.clone(), room_id.clone());
            return f
                .child(
                    menu_item(
                        "rm-accept",
                        Some(Icon::Check),
                        t!("参加する", "Join"),
                        false,
                        t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.core.send(Command::AcceptInvite(a.clone()));
                        this.menu = None;
                        cx.notify();
                    })),
                )
                .child(
                    menu_item(
                        "rm-reject",
                        Some(Icon::Close),
                        t!("拒否する", "Decline"),
                        true,
                        t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.core.send(Command::RejectInvite(b.clone()));
                        this.menu = None;
                        cx.notify();
                    })),
                )
                .into_any_element();
        }
        let r1 = room_id.clone();
        f = f.child(
            menu_item(
                "rm-read",
                Some(Icon::Check),
                t!("既読にする", "Mark as read"),
                false,
                t,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.core.send(Command::MarkRead {
                    room_id: r1.clone(),
                });
                this.menu = None;
                cx.notify();
            })),
        );
        f = f
            .child(menu_sep(t))
            .child(menu_label(t!("通知", "Notifications"), t));
        for (m, label) in [
            (RoomNotifyMode::Default, t!("既定の設定", "Default")),
            (
                RoomNotifyMode::All,
                t!("すべてのメッセージ", "All messages"),
            ),
            (
                RoomNotifyMode::MentionsOnly,
                t!("メンションとキーワード", "Mentions and keywords"),
            ),
            (RoomNotifyMode::Mute, t!("ミュート", "Mute")),
        ] {
            let rid = room_id.clone();
            f = f.child(
                check_item(
                    SharedString::from(format!("rm-n-{label}")),
                    label,
                    mode == m,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let rid = rid.clone();
                    this.update_settings(window, cx, |s| {
                        if m == RoomNotifyMode::Default {
                            s.notifications.per_room.remove(&rid);
                        } else {
                            s.notifications.per_room.insert(rid, m);
                        }
                    });
                    this.menu = None;
                })),
            );
        }
        let (r2, r3, r4) = (room_id.clone(), room_id.clone(), room_id.clone());
        let link = room
            .as_ref()
            .and_then(|r| r.canonical_alias.clone())
            .unwrap_or(room_id.clone());
        f.child(menu_sep(t))
            .child(
                menu_item(
                    "rm-invite",
                    Some(Icon::UserPlus),
                    t!("招待", "Invite"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal(Modal::Invite(r2.clone()), window, cx)
                })),
            )
            .child(
                menu_item(
                    "rm-link",
                    Some(Icon::Link),
                    t!("リンクをコピー", "Copy link"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(format!(
                        "https://matrix.to/#/{}",
                        link.replace('#', "%23")
                    )));
                    this.menu = None;
                    this.toast(t!("コピーしました", "Copied"), false, cx);
                })),
            )
            .child(
                menu_item(
                    "rm-info",
                    Some(Icon::Info),
                    t!("部屋の情報", "Room info"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    this.select_room(r3.clone(), window, cx);
                    this.show_info = true;
                    cx.notify();
                })),
            )
            .child(menu_sep(t))
            .child(
                menu_item(
                    "rm-leave",
                    Some(Icon::DoorExit),
                    t!("退出", "Leave"),
                    true,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal(Modal::ConfirmLeave(r4.clone()), window, cx)
                })),
            )
            .into_any_element()
    }

    fn pinned_menu(&mut self, room_id: RoomId, event_id: String, item: Option<Box<MessageItem>>, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (r, e) = (room_id.clone(), event_id.clone());
        let mut f = menu_frame(t).child(menu_item("pm-view", Some(Icon::Eye), t!("タイムラインで表示", "View in timeline"), false, t).on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.jump_to_event(&r, &e, cx);
        })));
        let (r, e) = (room_id.clone(), event_id.clone());
        f = f.child(menu_item("pm-unpin", Some(Icon::Pin), t!("ピン留めを外す", "Unpin"), false, t).on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.core.send(Command::Pin { room_id: r.clone(), event_id: e.clone(), pin: false });
            cx.notify();
        })));
        if let Some(item) = item {
            let it = item.clone();
            f = f.child(menu_item("pm-forward", Some(Icon::Send), t!("転送", "Forward"), false, t).on_click(cx.listener(move |this, _, window, cx| {
                this.open_modal(Modal::Forward(it.clone()), window, cx)
            })));
            let details = self.room_details.get(&room_id).cloned();
            if item.is_own || details.as_ref().is_some_and(|d| d.own_power_level >= 50) {
                let (r, i, e) = (room_id.clone(), item.id.clone(), item.event_id.clone());
                f = f.child(menu_sep(t)).child(menu_item("pm-delete", Some(Icon::Trash), t!("削除", "Delete"), true, t).on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal(Modal::ConfirmRedact { room_id: r.clone(), item_id: i.clone(), event_id: e.clone() }, window, cx)
                })));
            }
        }
        f.into_any_element()
    }

    fn message_menu(
        &mut self,
        room_id: RoomId,
        item: MessageItem,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let details = self.room_details.get(&room_id).cloned();
        let can_pin = details.as_ref().is_some_and(|d| d.can_pin);
        let pinned = item
            .event_id
            .as_ref()
            .is_some_and(|e| details.as_ref().is_some_and(|d| d.pinned.contains(e)));
        let can_redact = item.is_own || details.as_ref().is_some_and(|d| d.own_power_level >= 50);
        let sent = item.event_id.is_some();
        let media = match &item.body {
            MessageBody::Image { media, caption, .. }
            | MessageBody::Video { media, caption, .. }
            | MessageBody::Audio { media, caption } => Some((media.clone(), caption.clone())),
            MessageBody::File {
                media, filename, ..
            } => Some((media.clone(), filename.clone())),
            MessageBody::Sticker { media, body } => Some((media.clone(), body.clone())),
            _ => None,
        };
        let mut f = menu_frame(t);
        if sent {
            let (r, i, e) = (room_id.clone(), item.id.clone(), item.event_id.clone());
            f = f.child(
                menu_item(
                    "mm-react",
                    Some(Icon::Smile),
                    t!("リアクション", "Reactions"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal(
                        Modal::EmojiPicker {
                            room_id: r.clone(),
                            item_id: i.clone(),
                            event_id: e.clone(),
                        },
                        window,
                        cx,
                    )
                })),
            );
            let it = item.clone();
            f = f.child(
                menu_item("mm-reply", Some(Icon::Reply), t!("返信", "Reply"), false, t).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.editing = None;
                        this.reply_to = Some(it.clone());
                        this.menu = None;
                        this.inputs.composer.update(cx, |i, cx| i.focus(window, cx));
                        cx.notify();
                    }),
                ),
            );
        }
        if item.is_own && item.editable {
            let it = item.clone();
            f = f.child(
                menu_item("mm-edit", Some(Icon::Edit), t!("編集", "Edit"), false, t).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.menu = None;
                        this.begin_edit(it.clone(), window, cx);
                    }),
                ),
            );
        }
        if can_pin && let Some(eid) = item.event_id.clone() {
            let r = room_id.clone();
            f = f.child(
                menu_item(
                    "mm-pin",
                    Some(Icon::Pin),
                    if pinned {
                        t!("ピン留めを外す", "Unpin")
                    } else {
                        t!("ピン留め", "Pin")
                    },
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.core.send(Command::Pin {
                        room_id: r.clone(),
                        event_id: eid.clone(),
                        pin: !pinned,
                    });
                    this.core.send(Command::LoadRoomDetails(r.clone()));
                    this.menu = None;
                    cx.notify();
                })),
            );
        }
        {
            let it = item.clone();
            f = f.child(
                menu_item("mm-forward", Some(Icon::Send), t!("転送", "Forward"), false, t).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.open_modal(Modal::Forward(Box::new(it.clone())), window, cx)
                    }),
                ),
            );
        }
        let text = item.plain_body.clone();
        f = f.child(
            menu_item(
                "mm-copy",
                Some(Icon::Copy),
                t!("テキストをコピー", "Copy text"),
                false,
                t,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                this.menu = None;
                cx.notify();
            })),
        );
        if let Some(eid) = item.event_id.clone() {
            let link = format!("https://matrix.to/#/{}/{}", room_id, eid);
            f = f.child(
                menu_item(
                    "mm-link",
                    Some(Icon::Link),
                    t!("リンクをコピー", "Copy link"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                    this.menu = None;
                    cx.notify();
                })),
            );
        }
        if let Some((m, name)) = media {
            f = f.child(
                menu_item(
                    "mm-save",
                    Some(Icon::Download),
                    t!("保存", "Save"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.save_media(m.clone(), name.clone(), cx);
                    cx.notify();
                })),
            );
        }
        if !item.is_own {
            let u = item.sender.clone();
            f = f.child(menu_sep(t)).child(
                menu_item(
                    "mm-ignore",
                    Some(Icon::Ban),
                    t!("このユーザーを無視", "Ignore this user"),
                    true,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.core.send(Command::IgnoreUser(u.clone()));
                    this.menu = None;
                    cx.notify();
                })),
            );
        }
        if can_redact && sent {
            let (r, i, e) = (room_id.clone(), item.id.clone(), item.event_id.clone());
            f = f.child(menu_sep(t)).child(
                menu_item(
                    "mm-delete",
                    Some(Icon::Trash),
                    t!("削除", "Delete"),
                    true,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal(
                        Modal::ConfirmRedact {
                            room_id: r.clone(),
                            item_id: i.clone(),
                            event_id: e.clone(),
                        },
                        window,
                        cx,
                    )
                })),
            );
        }
        f.into_any_element()
    }

    fn member_menu(
        &mut self,
        room_id: RoomId,
        user_id: UserId,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let me = self
            .account
            .as_ref()
            .map(|a| a.user_id.clone())
            .unwrap_or_default();
        let details = self.room_details.get(&room_id).cloned();
        let member = details
            .as_ref()
            .and_then(|d| d.members.iter().find(|m| m.user_id == user_id).cloned());
        let their_level = member.as_ref().map(|m| m.power_level).unwrap_or(0);
        let own_level = details.as_ref().map(|d| d.own_power_level).unwrap_or(0);
        let can_kick = details.as_ref().is_some_and(|d| d.can_kick) && own_level > their_level;
        let can_ban = details.as_ref().is_some_and(|d| d.can_ban) && own_level > their_level;
        let name = member
            .as_ref()
            .map(|m| m.display_name.clone())
            .unwrap_or(user_id.clone());
        let is_me = user_id == me;
        let banned = member
            .as_ref()
            .is_some_and(|m| m.membership == Membership::Banned);
        let mut f = menu_frame(t).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .child(avatar(
                    &name,
                    self.media_image(
                        &member.as_ref().and_then(|m| m.avatar.clone()),
                        Some((96, 96)),
                    ),
                    px(36.),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint)
                                .truncate()
                                .child(user_id.clone()),
                        ),
                ),
        );
        f = f.child(menu_sep(t));
        if !is_me {
            let u = user_id.clone();
            f = f.child(
                menu_item(
                    "mem-dm",
                    Some(Icon::Chat),
                    t!("ダイレクトメッセージ", "Direct message"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    // 既存の DM があればそこへ
                    this.core.send(Command::CreateDm { user_id: u.clone() });
                    this.menu = None;
                    cx.notify();
                })),
            );
            let (mention_name, mention_id) = (name.clone(), user_id.clone());
            f = f.child(
                menu_item(
                    "mem-mention",
                    Some(Icon::AtSign),
                    t!("メンション", "Mention"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.insert_mention(&mention_name, &mention_id, window, cx);
                    this.menu = None;
                    cx.notify();
                })),
            );
        }
        if !is_me && !member.as_ref().is_some_and(|m| m.is_verified) {
            let u = user_id.clone();
            f = f.child(
                menu_item(
                    "mem-verify",
                    Some(Icon::ShieldCheck),
                    t!("認証する", "Verify"),
                    false,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.verification = None;
                    this.core
                        .send(Command::RequestUserVerification { user_id: u.clone() });
                    this.menu = None;
                    this.open_modal(Modal::Verification, window, cx);
                })),
            );
        }
        let u = user_id.clone();
        f = f.child(
            menu_item(
                "mem-copy",
                Some(Icon::Copy),
                t!("ユーザー ID をコピー", "Copy user ID"),
                false,
                t,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(u.clone()));
                this.menu = None;
                cx.notify();
            })),
        );
        if !is_me && banned {
            if can_ban {
                let (r, u) = (room_id.clone(), user_id.clone());
                f = f.child(menu_sep(t)).child(
                    menu_item(
                        "mem-unban",
                        Some(Icon::Ban),
                        t!("BAN を解除", "Unban"),
                        false,
                        t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.core.send(Command::Unban {
                            room_id: r.clone(),
                            user_id: u.clone(),
                        });
                        this.menu = None;
                        cx.notify();
                    })),
                );
            }
        } else if !is_me {
            if can_kick || can_ban {
                f = f.child(menu_sep(t));
            }
            if can_kick {
                let (r, u) = (room_id.clone(), user_id.clone());
                f = f.child(
                    menu_item(
                        "mem-kick",
                        Some(Icon::UserMinus),
                        t!("キック", "Kick"),
                        true,
                        t,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_modal(
                            Modal::KickBan {
                                room_id: r.clone(),
                                user_id: u.clone(),
                                ban: false,
                            },
                            window,
                            cx,
                        )
                    })),
                );
            }
            if can_ban {
                let (r, u) = (room_id.clone(), user_id.clone());
                f = f.child(
                    menu_item("mem-ban", Some(Icon::Ban), t!("BAN", "Ban"), true, t).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.open_modal(
                                Modal::KickBan {
                                    room_id: r.clone(),
                                    user_id: u.clone(),
                                    ban: true,
                                },
                                window,
                                cx,
                            )
                        }),
                    ),
                );
            }
            let u = user_id.clone();
            let ignored = self.ignored.contains(&user_id);
            f = f.child(menu_sep(t)).child(
                menu_item(
                    "mem-ignore",
                    Some(Icon::EyeOff),
                    if ignored {
                        t!("無視をやめる", "Stop ignoring")
                    } else {
                        t!("無視する", "Ignore")
                    },
                    !ignored,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if ignored {
                        this.core.send(Command::UnignoreUser(u.clone()));
                    } else {
                        this.core.send(Command::IgnoreUser(u.clone()));
                    }
                    this.core.send(Command::LoadIgnoredUsers);
                    this.menu = None;
                    cx.notify();
                })),
            );
        }
        f.into_any_element()
    }

    fn call_mic_menu(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let d = self.call_ui.devices.clone();
        let l = self.call_ui.local.clone();
        let mut f = menu_frame(t)
            .min_w(px(280.))
            .child(menu_label(t!("マイク", "Microphone"), t));
        if d.microphones.is_empty() {
            f = f.child(
                div()
                    .px_3()
                    .py_2()
                    .text_sm()
                    .text_color(t.text_muted)
                    .child(t!("マイクが見つかりません", "No microphone found")),
            );
        }
        for m in d.microphones {
            let id = m.id.clone();
            f = f.child(
                check_item(
                    SharedString::from(format!("mic-{}", m.id)),
                    m.name.clone(),
                    d.selected_microphone.as_deref() == Some(m.id.as_str()),
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let id = id.clone();
                    this.call_cmd(CallCommand::SelectMicrophone(id.clone()));
                    this.update_settings(window, cx, |s| s.media.microphone = Some(id));
                    this.menu = None;
                })),
            );
        }
        f = f
            .child(menu_sep(t))
            .child(menu_label(t!("スピーカー", "Speaker"), t));
        if d.speakers.is_empty() {
            f = f.child(
                div()
                    .px_3()
                    .py_2()
                    .text_sm()
                    .text_color(t.text_muted)
                    .child(t!("スピーカーが見つかりません", "No speaker found")),
            );
        }
        for s in d.speakers {
            let id = s.id.clone();
            f = f.child(
                check_item(
                    SharedString::from(format!("spk-{}", s.id)),
                    s.name.clone(),
                    d.selected_speaker.as_deref() == Some(s.id.as_str()),
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let id = id.clone();
                    this.call_cmd(CallCommand::SelectSpeaker(id.clone()));
                    this.update_settings(window, cx, |s| s.media.speaker = Some(id));
                    this.menu = None;
                })),
            );
        }
        f.child(menu_sep(t))
            .child(
                check_item(
                    "mic-ns",
                    t!("ノイズ抑制", "Noise suppression"),
                    l.noise_suppression,
                    t,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.update_settings(window, cx, |s| {
                        s.media.noise_suppression = !s.media.noise_suppression
                    });
                })),
            )
            .child(
                check_item(
                    "mic-ec",
                    t!("エコーキャンセル", "Echo cancellation"),
                    l.echo_cancellation,
                    t,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.update_settings(window, cx, |s| {
                        s.media.echo_cancellation = !s.media.echo_cancellation
                    });
                })),
            )
            .child(
                check_item(
                    "mic-deafen",
                    t!("スピーカーをミュート", "Mute speakers"),
                    l.deafened,
                    t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.call_cmd(CallCommand::ToggleDeafen);
                    cx.notify();
                })),
            )
            .into_any_element()
    }

    // ======================= トースト =======================

    pub fn render_toasts(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // 通話画面では操作バーに重ならないよう上へずらす
        let in_call = self.call_ui.active()
            && !self.call_ui.minimized
            && matches!(self.screen, crate::app::Screen::Main);
        let mut col = div()
            .absolute()
            // 入力欄に被らないよう、その上に出す
            .bottom(px(if in_call { 160. } else { 88. }))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .items_center()
            .gap_2();
        for Toast {
            id, text, error, ..
        } in self.toasts.clone()
        {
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
                    .text_color(if error { gpui::white() } else { t.text })
                    .border_1()
                    .border_color(t.border)
                    .text_sm()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toasts.retain(|t| t.id != id);
                        cx.notify();
                    }))
                    .child(icon(
                        if error { Icon::Alert } else { Icon::Info },
                        px(16.),
                        if error { gpui::white() } else { t.text_muted },
                    ))
                    .child(text),
            );
        }
        col
    }
}

fn big_choice(
    id: &'static str,
    i: Icon,
    title: &str,
    desc: &str,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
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
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_muted)
                        .child(desc.to_string()),
                ),
        )
}

fn round_action(
    id: &'static str,
    i: Icon,
    label: &'static str,
    color: gpui::Hsla,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .cursor_pointer()
        .child(
            div()
                .size(px(56.))
                .rounded_full()
                .bg(color)
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.opacity(0.85))
                .child(icon(i, px(26.), gpui::white())),
        )
        .child(div().text_xs().child(label))
}
