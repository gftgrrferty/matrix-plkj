//! 設定画面（オーバーレイ）。左にカテゴリ、右に内容。

use gpui::{AnyElement, ClipboardItem, Context, FontWeight, IntoElement, SharedString, Window, div, prelude::*, px};
use plkj_call::CallCommand;
use plkj_core::{
    Command,
    model::{BackupStatus, RecoveryStatus},
    settings::{ImageSize, Language, MessageLayout, RoomNotifyMode, RoomSort, ThemeMode, TimeFormat},
};
use plkj_hotkeys::HotkeyAction;

use crate::{
    app::{AppView, Modal, SettingsTab},
    icons::Icon,
    theme::Theme,
    widgets::{self, ButtonKind, avatar, button, field, icon, icon_button, segmented, setting_row, toggle},
};

const TABS: &[(SettingsTab, Icon, &str)] = &[
    (SettingsTab::Account, Icon::User, "アカウント"),
    (SettingsTab::Sessions, Icon::Smartphone, "セッション"),
    (SettingsTab::Appearance, Icon::Palette, "外観"),
    (SettingsTab::Notifications, Icon::Bell, "通知"),
    (SettingsTab::Preferences, Icon::Sliders, "環境設定"),
    (SettingsTab::Keyboard, Icon::Keyboard, "キーボード"),
    (SettingsTab::Sidebar, Icon::Sidebar, "サイドバー"),
    (SettingsTab::VoiceVideo, Icon::Headphones, "音声とビデオ"),
    (SettingsTab::Security, Icon::Shield, "セキュリティーとプライバシー"),
    (SettingsTab::Encryption, Icon::Key, "暗号化"),
    (SettingsTab::Help, Icon::Help, "ヘルプと概要"),
];

/// "ctrl+shift+KeyM" → "Ctrl + Shift + M"
pub fn pretty_binding(b: &str) -> String {
    b.split('+')
        .map(|p| {
            let p = p.trim();
            let p = p.strip_prefix("Key").or_else(|| p.strip_prefix("Digit")).unwrap_or(p);
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => "Ctrl".to_string(),
                "shift" => "Shift".to_string(),
                "alt" | "option" => if cfg!(target_os = "macos") { "Option".into() } else { "Alt".into() },
                "super" | "cmd" | "meta" | "command" => if cfg!(target_os = "macos") { "Cmd".into() } else { "Super".into() },
                _ => {
                    let mut c = p.chars();
                    match c.next() {
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                        None => String::new(),
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

macro_rules! set {
    ($cx:expr, |$s:ident| $body:expr) => {
        $cx.listener(move |this: &mut AppView, _, window, cx| this.update_settings(window, cx, |$s| $body))
    };
}

impl AppView {
    pub fn render_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        let mut nav = div().w(px(240.)).flex_none().flex().flex_col().gap_0p5().p_3().bg(t.panel).border_r_1().border_color(t.border);
        nav = nav.child(div().px_3().py_2().text_lg().font_weight(FontWeight::SEMIBOLD).child("設定"));
        for (tab, i, label) in TABS.iter().copied() {
            let selected = self.settings_tab == tab;
            nav = nav.child(
                div()
                    .id(SharedString::from(format!("settings-tab-{label}")))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(selected, |d| d.bg(t.selected).font_weight(FontWeight::SEMIBOLD))
                    .when(!selected, |d| d.hover(|s| s.bg(t.hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_tab = tab;
                        this.on_settings_tab(tab, cx);
                        cx.notify();
                    }))
                    .child(icon(i, px(18.), if selected { t.text } else { t.text_muted }))
                    .child(label),
            );
        }
        let title = TABS.iter().find(|(tab, _, _)| *tab == self.settings_tab).map(|x| x.2).unwrap_or("");
        let body = match self.settings_tab {
            SettingsTab::Account => self.settings_account(&t, cx),
            SettingsTab::Sessions => self.settings_sessions(&t, cx),
            SettingsTab::Appearance => self.settings_appearance(&t, cx),
            SettingsTab::Notifications => self.settings_notifications(&t, cx),
            SettingsTab::Preferences => self.settings_preferences(&t, cx),
            SettingsTab::Keyboard => self.settings_keyboard(&t, cx),
            SettingsTab::Sidebar => self.settings_sidebar(&t, cx),
            SettingsTab::VoiceVideo => self.settings_voice(&t, cx),
            SettingsTab::Security => self.settings_security(&t, cx),
            SettingsTab::Encryption => self.settings_encryption(&t, window, cx),
            SettingsTab::Help => self.settings_help(&t, cx),
        };
        div()
            .id("settings-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.overlay)
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("settings-panel")
                    .w(px(960.))
                    .max_w(gpui::relative(0.95))
                    .h(gpui::relative(0.9))
                    .flex()
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(t.bg)
                    .border_1()
                    .border_color(t.border)
                    .shadow_lg()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(nav)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .h(px(60.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_6()
                                    .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(title))
                                    .child(icon_button("settings-close", Icon::Close, "閉じる（Esc）", &t).on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open = false;
                                        cx.notify();
                                    }))),
                            )
                            .child(div().id("settings-body").flex_1().min_h_0().overflow_y_scroll().px_6().pb_6().child(body)),
                    ),
            )
    }

    fn settings_account(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let acc = self.account.clone();
        let name = acc.as_ref().and_then(|a| a.display_name.clone()).unwrap_or_default();
        let user_id = acc.as_ref().map(|a| a.user_id.clone()).unwrap_or_default();
        let img = self.media_image(&acc.as_ref().and_then(|a| a.avatar.clone()), Some((96, 96)));
        let lang = self.settings.language;
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(avatar(if name.is_empty() { &user_id } else { &name }, img, px(80.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(if name.is_empty() { user_id.clone() } else { name.clone() }))
                            .child(div().text_sm().text_color(t.text_muted).child(user_id.clone()))
                            .child(button("change-avatar", "アバターを変更", ButtonKind::Secondary, t).on_click(cx.listener(|this, _, _, cx| {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("選択".into()) });
                                let core = this.core.clone();
                                cx.spawn(async move |_, _| {
                                    if let Ok(Ok(Some(mut paths))) = rx.await
                                        && let Some(p) = paths.pop()
                                    {
                                        core.send(Command::SetAvatar(p));
                                    }
                                })
                                .detach();
                            }))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(div().flex_1().child(field(Some("表示名"), self.inputs.display_name.clone(), t)))
                    .child(button("save-name", "保存", ButtonKind::Primary, t).on_click(cx.listener(|this, _, _, cx| this.save_display_name(cx)))),
            )
            .child(setting_row(
                "言語",
                Some("表示に使う言語（現在は日本語のみ完全対応）"),
                segmented("lang", &[(Language::Japanese, "日本語"), (Language::English, "English")], &lang, t, {
                    let view = cx.entity();
                    move |v, window, cx| view.update(cx, |this, cx| this.update_settings(window, cx, |s| s.language = v))
                }),
                t,
            ))
            .child(
                div().pt_4().flex().child(button("logout", "ログアウト", ButtonKind::Danger, t).on_click(cx.listener(|this, _, _, cx| {
                    // まず危険性を確認してから確認ダイアログを出す
                    this.core.send(Command::CheckLogout);
                    cx.notify();
                }))),
            )
            .into_any_element()
    }

    fn settings_sessions(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap_2();
        let mut devices = self.devices.clone();
        devices.sort_by(|a, b| b.is_current.cmp(&a.is_current).then(b.last_seen_ts.cmp(&a.last_seen_ts)));
        if devices.is_empty() {
            list = list.child(div().text_sm().text_color(t.text_muted).child("読み込み中…"));
        }
        let own_verified = self.encryption.as_ref().is_some_and(|e| e.device_verified);
        for d in devices {
            let id = d.device_id.clone();
            let renaming = self.renaming_device.as_deref() == Some(id.as_str());
            let name = d.display_name.clone().unwrap_or_else(|| d.device_id.clone());
            let last = d.last_seen_ts.map(|ts| format!("最終利用: {} {}", widgets::format_date(ts), widgets::format_time(ts, self.settings.appearance.time_format == TimeFormat::H12)));
            let id_rename = id.clone();
            let id_delete = id.clone();
            let current_name = name.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(t.border)
                    .child(icon(Icon::Smartphone, px(24.), t.text_muted))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(if renaming {
                                div().flex().gap_2().items_center().child(div().flex_1().child(field(None, self.inputs.device_name.clone(), t))).child(
                                    button(SharedString::from(format!("dev-save-{id}")), "保存", ButtonKind::Primary, t).on_click(cx.listener(|this, _, _, cx| this.save_device_name(cx))),
                                ).into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(name.clone()))
                                    .when(d.is_current, |x| x.child(div().text_xs().px_1p5().rounded_sm().bg(t.accent).text_color(t.on_accent).child("このデバイス")))
                                    .into_any_element()
                            })
                            .child(div().text_xs().text_color(t.text_faint).child(d.device_id.clone()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(if d.is_verified { t.success } else { t.warning })
                                    .child(icon(if d.is_verified { Icon::ShieldCheck } else { Icon::ShieldAlert }, px(14.), if d.is_verified { t.success } else { t.warning }))
                                    .child(if d.is_verified { "認証済み" } else { "未認証" })
                                    .when_some(last, |x, l| x.child(div().ml_2().text_color(t.text_faint).child(l))),
                            ),
                    )
                    .when(!renaming, |x| {
                        x.child(icon_button(SharedString::from(format!("dev-rename-{id}")), Icon::Edit, "名前を変更", t).on_click(cx.listener(move |this, _, window, cx| {
                            this.renaming_device = Some(id_rename.clone());
                            let n = current_name.clone();
                            this.inputs.device_name.update(cx, |i, cx| {
                                i.set_text(n, cx);
                                i.focus(window, cx);
                            });
                            cx.notify();
                        })))
                    })
                    .when(!d.is_current && !d.is_verified && own_verified, |x| {
                        x.child(button(SharedString::from(format!("dev-verify-{id}")), "認証", ButtonKind::Secondary, t).on_click(cx.listener(|this, _, window, cx| {
                            this.core.send(Command::RequestSelfVerification);
                            this.open_modal(Modal::Verification, window, cx);
                        })))
                    })
                    .when(!d.is_current, |x| {
                        x.child(icon_button(SharedString::from(format!("dev-del-{id}")), Icon::Trash, "サインアウトさせる", t).on_click(cx.listener(move |this, _, window, cx| {
                            this.open_modal(Modal::DeleteDevice(id_delete.clone()), window, cx);
                        })))
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_sm().text_color(t.text_muted).child("このアカウントでサインインしているデバイスです。心当たりのないデバイスはサインアウトさせてください。"))
            .when(!own_verified, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_3()
                        .rounded_lg()
                        .bg(t.warning.opacity(0.15))
                        .child(icon(Icon::ShieldAlert, px(20.), t.warning))
                        .child(div().flex_1().text_sm().child("このデバイスは未認証です。他のデバイスで認証するか、リカバリーキーを入力してください。"))
                        .child(button("verify-this", "認証する", ButtonKind::Primary, t).on_click(cx.listener(|this, _, window, cx| this.open_modal(Modal::VerifyThisDevice, window, cx)))),
                )
            })
            .child(list)
            .child(div().child(button("reload-devices", "再読み込み", ButtonKind::Ghost, t).on_click(cx.listener(|this, _, _, _| this.core.send(Command::LoadDevices)))))
            .into_any_element()
    }

    fn settings_appearance(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let a = self.settings.appearance.clone();
        let view = cx.entity();
        let v1 = view.clone();
        let v2 = view.clone();
        let v3 = view.clone();
        let v4 = view.clone();
        div()
            .flex()
            .flex_col()
            .child(setting_row(
                "テーマ",
                None,
                segmented("theme", &[(ThemeMode::Light, "ライト"), (ThemeMode::Dark, "ダーク"), (ThemeMode::System, "システムに合わせる")], &a.theme, t, move |v, w, cx| {
                    v1.update(cx, |this, cx| this.update_settings(w, cx, |s| s.appearance.theme = v))
                }),
                t,
            ))
            .child(setting_row(
                "フォントサイズ",
                Some(&format!("{} px", a.font_size as i32)),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon_button("font-down", Icon::Minus, "小さく", t).on_click(set!(cx, |s| s.appearance.font_size = (s.appearance.font_size - 1.0).max(11.0))))
                    .child(div().w(px(36.)).text_center().child(format!("{}", a.font_size as i32)))
                    .child(icon_button("font-up", Icon::Plus, "大きく", t).on_click(set!(cx, |s| s.appearance.font_size = (s.appearance.font_size + 1.0).min(22.0))))
                    .child(button("font-reset", "初期値", ButtonKind::Ghost, t).on_click(set!(cx, |s| s.appearance.font_size = 14.0))),
                t,
            ))
            .child(setting_row(
                "メッセージのレイアウト",
                None,
                segmented("layout", &[(MessageLayout::Modern, "モダン"), (MessageLayout::Bubble, "吹き出し"), (MessageLayout::Irc, "IRC")], &a.layout, t, move |v, w, cx| {
                    v2.update(cx, |this, cx| this.update_settings(w, cx, |s| s.appearance.layout = v))
                }),
                t,
            ))
            .child(setting_row(
                "画像の大きさ",
                None,
                segmented("imgsize", &[(ImageSize::Small, "小"), (ImageSize::Medium, "中"), (ImageSize::Large, "大")], &a.image_size, t, move |v, w, cx| {
                    v3.update(cx, |this, cx| this.update_settings(w, cx, |s| s.appearance.image_size = v))
                }),
                t,
            ))
            .child(setting_row(
                "時刻の表示",
                None,
                segmented("timefmt", &[(TimeFormat::H24, "24時間"), (TimeFormat::H12, "12時間")], &a.time_format, t, move |v, w, cx| {
                    v4.update(cx, |this, cx| this.update_settings(w, cx, |s| s.appearance.time_format = v))
                }),
                t,
            ))
            .into_any_element()
    }

    fn settings_notifications(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let n = self.settings.notifications.clone();
        let mut keywords = div().flex().flex_wrap().gap_2().py_2();
        for k in &n.keywords {
            let k2 = k.clone();
            keywords = keywords.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_3()
                    .pr_1()
                    .py_0p5()
                    .rounded_full()
                    .bg(t.surface)
                    .text_sm()
                    .child(k.clone())
                    .child(icon_button(SharedString::from(format!("kw-del-{k}")), Icon::Close, "削除", t).on_click(set!(cx, |s| s.notifications.keywords.retain(|x| x != &k2)))),
            );
        }
        let mut per_room = div().flex().flex_col();
        for (room_id, mode) in n.per_room.iter() {
            let name = self.rooms.iter().find(|r| &r.room_id == room_id).map(|r| r.name.clone()).unwrap_or(room_id.clone());
            let rid = room_id.clone();
            let view = cx.entity();
            per_room = per_room.child(setting_row(
                &name,
                None,
                segmented(
                    &format!("pr-{room_id}"),
                    &[(RoomNotifyMode::Default, "既定"), (RoomNotifyMode::All, "すべて"), (RoomNotifyMode::MentionsOnly, "メンション"), (RoomNotifyMode::Mute, "ミュート")],
                    mode,
                    t,
                    move |v, w, cx| {
                        let rid = rid.clone();
                        view.update(cx, |this, cx| {
                            this.update_settings(w, cx, |s| {
                                if v == RoomNotifyMode::Default {
                                    s.notifications.per_room.remove(&rid);
                                } else {
                                    s.notifications.per_room.insert(rid, v);
                                }
                            })
                        })
                    },
                ),
                t,
            ));
        }
        div()
            .flex()
            .flex_col()
            .child(setting_row("デスクトップ通知", Some("OS の通知センターに表示します"), toggle("n-desktop", n.desktop, t).on_click(set!(cx, |s| s.notifications.desktop = !s.notifications.desktop)), t))
            .child(setting_row("通知に本文を表示", Some("オフのときは「新しいメッセージ」とだけ表示します"), toggle("n-body", n.show_body, t).on_click(set!(cx, |s| s.notifications.show_body = !s.notifications.show_body)), t))
            .child(setting_row("通知音", None, toggle("n-sound", n.sound, t).on_click(set!(cx, |s| s.notifications.sound = !s.notifications.sound)), t))
            .child(setting_row("メンションとキーワードのみ", Some("自分宛てのメッセージとキーワードだけ通知します"), toggle("n-mentions", n.mentions_only, t).on_click(set!(cx, |s| s.notifications.mentions_only = !s.notifications.mentions_only)), t))
            .child(div().pt_4().font_weight(FontWeight::SEMIBOLD).child("キーワード"))
            .child(div().text_xs().text_color(t.text_muted).child("この言葉を含むメッセージは必ず通知します"))
            .child(keywords)
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(div().flex_1().child(field(None, self.inputs.keyword.clone(), t)))
                    .child(button("kw-add", "追加", ButtonKind::Primary, t).on_click(cx.listener(|this, _, _, cx| this.add_keyword(cx)))),
            )
            .child(div().pt_6().font_weight(FontWeight::SEMIBOLD).child("部屋ごとの設定"))
            .child(div().text_xs().text_color(t.text_muted).child("部屋の情報パネルや部屋のメニューから変更できます"))
            .child(per_room)
            .into_any_element()
    }

    fn settings_preferences(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let p = self.settings.preferences.clone();
        div()
            .flex()
            .flex_col()
            .child(setting_row("既読を送信", Some("オフにすると相手に既読が表示されません"), toggle("p-rr", p.send_read_receipts, t).on_click(set!(cx, |s| s.preferences.send_read_receipts = !s.preferences.send_read_receipts)), t))
            .child(setting_row("入力中であることを送信", None, toggle("p-typing", p.send_typing, t).on_click(set!(cx, |s| s.preferences.send_typing = !s.preferences.send_typing)), t))
            .child(setting_row(
                if cfg!(target_os = "macos") { "Cmd+Enter で送信" } else { "Ctrl+Enter で送信" },
                Some("オンのとき Enter は改行になります"),
                toggle("p-ctrl", p.ctrl_enter_to_send, t).on_click(set!(cx, |s| s.preferences.ctrl_enter_to_send = !s.preferences.ctrl_enter_to_send)),
                t,
            ))
            .child(setting_row("Markdown を使う", None, toggle("p-md", p.markdown, t).on_click(set!(cx, |s| s.preferences.markdown = !s.preferences.markdown)), t))
            .child(setting_row("絵文字の候補を表示", Some(":smile のように入力すると候補を出します"), toggle("p-emoji", p.emoji_suggestions, t).on_click(set!(cx, |s| s.preferences.emoji_suggestions = !s.preferences.emoji_suggestions)), t))
            .child(setting_row("リンクのプレビュー", Some("ホームサーバー経由で取得します"), toggle("p-links", p.link_previews, t).on_click(set!(cx, |s| s.preferences.link_previews = !s.preferences.link_previews)), t))
            .child(setting_row("GIF などを自動再生", None, toggle("p-autoplay", p.autoplay_media, t).on_click(set!(cx, |s| s.preferences.autoplay_media = !s.preferences.autoplay_media)), t))
            .child(setting_row("参加・退出を表示", None, toggle("p-joinleave", p.show_join_leave, t).on_click(set!(cx, |s| s.preferences.show_join_leave = !s.preferences.show_join_leave)), t))
            .child(setting_row("他の人の既読を表示", None, toggle("p-others-rr", p.show_read_receipts, t).on_click(set!(cx, |s| s.preferences.show_read_receipts = !s.preferences.show_read_receipts)), t))
            .into_any_element()
    }

    fn settings_keyboard(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let m = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
        let shortcuts: Vec<(String, &str)> = vec![
            (format!("{m} + K"), "部屋を検索"),
            (format!("{m} + ,"), "設定を開く"),
            ("Enter".into(), if self.settings.preferences.ctrl_enter_to_send { "改行" } else { "送信" }),
            ("Shift + Enter".into(), "改行"),
            (format!("{m} + Enter"), if self.settings.preferences.ctrl_enter_to_send { "送信" } else { "改行" }),
            ("↑（入力欄が空のとき）".into(), "直前の自分のメッセージを編集"),
            ("Esc".into(), "返信・編集をやめる／閉じる"),
            (format!("{m} + Q"), "終了"),
        ];
        let mut sc = div().flex().flex_col();
        for (k, label) in shortcuts {
            sc = sc.child(setting_row(label, None, kbd(&k, t), t));
        }
        let bindings = self.effective_bindings();
        let mut hk = div().flex().flex_col();
        for a in HotkeyAction::ALL {
            let current = bindings.get(a.key()).cloned().flatten();
            let capturing = self.capturing_hotkey == Some(a);
            let label = a.label_ja();
            hk = hk.child(setting_row(
                label,
                a.is_hold().then_some("押している間だけ有効です"),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id(SharedString::from(format!("hk-{}", a.key())))
                            .min_w(px(160.))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(if capturing { t.accent } else { t.border })
                            .bg(t.input_bg)
                            .text_sm()
                            .cursor_pointer()
                            .text_center()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.capturing_hotkey = Some(a);
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .child(if capturing {
                                "キーを押してください（Esc で中止）".to_string()
                            } else {
                                current.as_deref().map(pretty_binding).unwrap_or_else(|| "未割り当て".into())
                            }),
                    )
                    .child(icon_button(SharedString::from(format!("hk-clear-{}", a.key())), Icon::Close, "割り当てを解除", t).on_click(cx.listener(move |this, _, window, cx| {
                        this.update_settings(window, cx, |s| {
                            s.hotkeys.bindings.insert(a.key().to_string(), None);
                        })
                    })))
                    .child(icon_button(SharedString::from(format!("hk-reset-{}", a.key())), Icon::Refresh, "初期値に戻す", t).on_click(cx.listener(move |this, _, window, cx| {
                        this.update_settings(window, cx, |s| {
                            s.hotkeys.bindings.remove(a.key());
                        })
                    }))),
                t,
            ));
        }
        let errors = self.hotkey_errors.clone();
        div()
            .flex()
            .flex_col()
            .child(div().font_weight(FontWeight::SEMIBOLD).pb_1().child("ショートカット"))
            .child(sc)
            .child(div().pt_6().font_weight(FontWeight::SEMIBOLD).child("グローバルキーバインド"))
            .child(div().text_xs().text_color(t.text_muted).pb_2().child(
                "アプリが前面にないときも使えます。OS のホットキー登録機能を使うため、登録した組み合わせだけがアプリに届きます。キー入力全体の監視や記録はしません。",
            ))
            .child(setting_row("グローバルキーバインドを使う", None, toggle("hk-enabled", self.settings.hotkeys.enabled, t).on_click(set!(cx, |s| s.hotkeys.enabled = !s.hotkeys.enabled)), t))
            .when(self.settings.hotkeys.enabled, |d| d.child(hk))
            .children(errors.into_iter().map(|e| div().flex().items_center().gap_2().pt_2().text_sm().text_color(t.danger).child(icon(Icon::Alert, px(16.), t.danger)).child(e)))
            .child(div().pt_4().child(button("hk-reset-all", "すべて初期値に戻す", ButtonKind::Secondary, t).on_click(set!(cx, |s| s.hotkeys.bindings.clear()))))
            .when(cfg!(target_os = "linux"), |d| {
                d.child(div().pt_2().text_xs().text_color(t.text_faint).child("Linux の Wayland では、グローバルキーバインドは XWayland 経由のアプリでのみ動作します。"))
            })
            .into_any_element()
    }

    fn settings_sidebar(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let sb = self.settings.sidebar.clone();
        let view = cx.entity();
        div()
            .flex()
            .flex_col()
            .child(setting_row(
                "並び順",
                None,
                segmented("sort", &[(RoomSort::Recent, "最近の活動"), (RoomSort::Name, "名前")], &sb.sort, t, move |v, w, cx| {
                    view.update(cx, |this, cx| this.update_settings(w, cx, |s| s.sidebar.sort = v))
                }),
                t,
            ))
            .child(setting_row("メッセージのプレビュー", Some("部屋名の下に最新メッセージを表示します"), toggle("sb-preview", sb.show_preview, t).on_click(set!(cx, |s| s.sidebar.show_preview = !s.sidebar.show_preview)), t))
            .child(setting_row("未読バッジ", Some("未読数を表示します"), toggle("sb-badge", sb.show_unread_badge, t).on_click(set!(cx, |s| s.sidebar.show_unread_badge = !s.sidebar.show_unread_badge)), t))
            .into_any_element()
    }

    fn settings_voice(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let d = self.call_ui.devices.clone();
        let m = self.settings.media.clone();
        let mut mics = div().flex().flex_col().gap_1();
        if d.microphones.is_empty() {
            mics = mics.child(div().text_sm().text_color(t.text_muted).child("マイクが見つかりません"));
        }
        for dev in &d.microphones {
            let id = dev.id.clone();
            let selected = d.selected_microphone.as_deref() == Some(dev.id.as_str()) || (d.selected_microphone.is_none() && m.microphone.as_deref() == Some(dev.id.as_str()));
            mics = mics.child(radio_row(SharedString::from(format!("mic-{}", dev.id)), &dev.name, selected, t).on_click(cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.call_cmd(CallCommand::SelectMicrophone(id.clone()));
                this.update_settings(window, cx, |s| s.media.microphone = Some(id));
            })));
        }
        let mut speakers = div().flex().flex_col().gap_1();
        if d.speakers.is_empty() {
            speakers = speakers.child(div().text_sm().text_color(t.text_muted).child("スピーカーが見つかりません"));
        }
        for dev in &d.speakers {
            let id = dev.id.clone();
            let selected = d.selected_speaker.as_deref() == Some(dev.id.as_str()) || (d.selected_speaker.is_none() && m.speaker.as_deref() == Some(dev.id.as_str()));
            speakers = speakers.child(radio_row(SharedString::from(format!("spk-{}", dev.id)), &dev.name, selected, t).on_click(cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.call_cmd(CallCommand::SelectSpeaker(id.clone()));
                this.update_settings(window, cx, |s| s.media.speaker = Some(id));
            })));
        }
        let mut cams = div().flex().flex_col().gap_1();
        if d.cameras.is_empty() {
            cams = cams.child(div().text_sm().text_color(t.text_muted).child("カメラが見つかりません"));
        }
        for cam in &d.cameras {
            let idx = cam.index;
            let selected = d.selected_camera == Some(idx);
            cams = cams.child(radio_row(SharedString::from(format!("cam-{idx}")), &cam.name, selected, t).on_click(cx.listener(move |this, _, window, cx| {
                this.call_cmd(CallCommand::SelectCamera(idx));
                this.update_settings(window, cx, |s| s.media.camera = Some(idx.to_string()));
            })));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("マイク"))
            .child(mics)
            .child(div().pt_4().font_weight(FontWeight::SEMIBOLD).child("スピーカー"))
            .child(speakers)
            .child(div().pt_4().font_weight(FontWeight::SEMIBOLD).child("カメラ"))
            .child(cams)
            .child(div().pt_4().child(setting_row("ノイズ抑制", None, toggle("ns", m.noise_suppression, t).on_click(set!(cx, |s| s.media.noise_suppression = !s.media.noise_suppression)), t)))
            .child(setting_row("エコーキャンセル", None, toggle("ec", m.echo_cancellation, t).on_click(set!(cx, |s| s.media.echo_cancellation = !s.media.echo_cancellation)), t))
            .child(div().pt_2().child(button("refresh-devices", "デバイスを再検出", ButtonKind::Ghost, t).on_click(cx.listener(|this, _, _, _| this.call_cmd(CallCommand::RefreshDevices)))))
            .when(cfg!(target_os = "macos"), |d| {
                d.child(div().pt_2().text_xs().text_color(t.text_faint).child("macOS では「システム設定 → プライバシーとセキュリティ」でマイク・カメラ・画面収録を plkj に許可してください。"))
            })
            .into_any_element()
    }

    fn settings_security(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col();
        if self.ignored.is_empty() {
            list = list.child(div().py_2().text_sm().text_color(t.text_muted).child("無視しているユーザーはいません"));
        }
        for u in self.ignored.clone() {
            let u2 = u.clone();
            list = list.child(setting_row(
                &u,
                None,
                button(SharedString::from(format!("unignore-{u}")), "無視をやめる", ButtonKind::Secondary, t).on_click(cx.listener(move |this, _, _, _| {
                    this.core.send(Command::UnignoreUser(u2.clone()));
                    this.core.send(Command::LoadIgnoredUsers);
                })),
                t,
            ));
        }
        div()
            .flex()
            .flex_col()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("無視しているユーザー"))
            .child(div().text_xs().text_color(t.text_muted).pb_2().child("無視したユーザーのメッセージや招待は表示されません。メンバーのメニューから追加できます。"))
            .child(list)
            .child(div().pt_6().font_weight(FontWeight::SEMIBOLD).child("プライバシー"))
            .child(div().pt_1().text_sm().text_color(t.text_muted).child(
                "plkj はクラッシュレポートや利用状況の情報を送信しません。メッセージ内の外部画像は自動で読み込みません。アクセストークンと暗号化キーは OS の保管庫にのみ保存します。",
            ))
            .into_any_element()
    }

    fn settings_encryption(&mut self, t: &Theme, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let e = self.encryption.clone();
        let status_line = |ok: bool, label: &str, desc: String| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .py_3()
                .border_b_1()
                .border_color(t.border)
                .child(icon(if ok { Icon::ShieldCheck } else { Icon::ShieldAlert }, px(22.), if ok { t.success } else { t.warning }))
                .child(div().flex().flex_col().flex_1().child(div().child(label.to_string())).child(div().text_xs().text_color(t.text_muted).child(desc)))
        };
        let Some(e) = e else {
            return div().text_sm().text_color(t.text_muted).child("読み込み中…").into_any_element();
        };
        let recovery_ok = e.recovery == RecoveryStatus::Enabled;
        let backup_ok = e.backup == BackupStatus::Enabled;
        let backup_text = match e.backup {
            BackupStatus::Enabled => "有効：新しい鍵はサーバーに暗号化して保存されます",
            BackupStatus::Disabled => "無効",
            BackupStatus::Enabling | BackupStatus::Creating => "有効化しています…",
            BackupStatus::Downloading => "鍵をダウンロードしています…",
            BackupStatus::Resuming => "再開しています…",
            BackupStatus::Disabling => "無効化しています…",
            BackupStatus::Unknown => "不明",
        };
        let recovery_text = match e.recovery {
            RecoveryStatus::Enabled => "設定済み",
            RecoveryStatus::Disabled => "未設定：デバイスを全部失うと過去のメッセージを読めなくなります",
            RecoveryStatus::Incomplete => "不完全：このデバイスで復元が必要です",
            RecoveryStatus::Unknown => "確認中…",
        };
        div()
            .flex()
            .flex_col()
            .child(status_line(e.device_verified, "このデバイス", if e.device_verified { "認証済み".into() } else { "未認証".into() }))
            .child(status_line(e.cross_signing_ready, "クロス署名", if e.cross_signing_ready { "準備完了".into() } else { "未設定".into() }))
            .child(status_line(recovery_ok, "リカバリー", recovery_text.into()))
            .child(status_line(backup_ok, "鍵のバックアップ", backup_text.into()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .pt_4()
                    .when(!e.device_verified, |d| d.child(button("enc-verify", "このデバイスを認証", ButtonKind::Primary, t).on_click(cx.listener(|this, _, window, cx| this.open_modal(Modal::VerifyThisDevice, window, cx)))))
                    .when(e.recovery == RecoveryStatus::Incomplete || !e.device_verified, |d| {
                        d.child(button("enc-recover", "リカバリーキーで復元", ButtonKind::Secondary, t).on_click(cx.listener(|this, _, window, cx| this.open_modal(Modal::Recover, window, cx))))
                    })
                    .when(e.recovery == RecoveryStatus::Disabled, |d| {
                        d.child(button("enc-enable", "リカバリーを設定", ButtonKind::Primary, t).on_click(cx.listener(|this, _, _, _| this.core.send(Command::EnableRecovery))))
                    })
                    .when(recovery_ok, |d| {
                        d.child(button("enc-regen", "リカバリーキーを再生成して表示", ButtonKind::Secondary, t).on_click(cx.listener(|this, _, _, _| this.core.send(Command::ResetRecoveryKey))))
                    })
                    .child(button("enc-refresh", "状態を更新", ButtonKind::Ghost, t).on_click(cx.listener(|this, _, _, _| this.core.send(Command::RefreshEncryptionStatus)))),
            )
            .child(div().pt_2().text_xs().text_color(t.text_faint).child("リカバリーキーは表示した時だけ画面に出ます。plkj はリカバリーキーを保存しません。安全な場所に控えてください。"))
            .child(div().pt_8().font_weight(FontWeight::SEMIBOLD).text_color(t.danger).child("暗号化のアイデンティティーをリセット"))
            .child(div().pt_1().text_sm().text_color(t.text_muted).child(
                "他のデバイスもリカバリーキーも無い場合の最終手段です。認証済みの相手やデバイスとの信頼関係が失われ、過去の暗号化メッセージを読めなくなることがあります。",
            ))
            .child(div().pt_2().child(button("enc-reset", "リセット…", ButtonKind::Danger, t).on_click(cx.listener(|this, _, window, cx| this.open_modal(Modal::ResetIdentity, window, cx)))))
            .into_any_element()
    }

    fn settings_help(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hs = self.account.as_ref().map(|a| a.homeserver.clone()).unwrap_or_default();
        let user = self.account.as_ref().map(|a| a.user_id.clone()).unwrap_or_default();
        let device = self.account.as_ref().map(|a| a.device_id.clone()).unwrap_or_default();
        let info = format!("plkj {}\nホームサーバー: {hs}\nユーザー: {user}\nデバイス: {device}", env!("CARGO_PKG_VERSION"));
        div()
            .flex()
            .flex_col()
            .child(div().flex().items_center().gap_3().pb_4().child(crate::login::logo_mark(px(48.), t)).child(div().flex().flex_col().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("plkj")).child(div().text_sm().text_color(t.text_muted).child(format!("バージョン {}", env!("CARGO_PKG_VERSION"))))))
            .child(setting_row("ホームサーバー", None, div().text_sm().text_color(t.text_muted).child(hs), t))
            .child(setting_row("ユーザー ID", None, div().text_sm().text_color(t.text_muted).child(user), t))
            .child(setting_row("デバイス ID", None, div().text_sm().text_color(t.text_muted).child(device), t))
            .child(setting_row("データの保存場所", Some("暗号化されたローカルデータベースと設定"), div().text_xs().text_color(t.text_muted).max_w(px(360.)).child(self.dirs.data.display().to_string()), t))
            .child(setting_row(
                "情報をコピー",
                Some("問い合わせのときに使えます（トークンや鍵は含みません）"),
                button("copy-info", "コピー", ButtonKind::Secondary, t).on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(info.clone()));
                    this.toast("コピーしました", false, cx);
                })),
                t,
            ))
            .child(setting_row(
                "キャッシュを消去",
                Some("画像などのキャッシュを消して再同期します。メッセージや鍵は消えません。"),
                button("clear-cache", "消去", ButtonKind::Secondary, t).on_click(cx.listener(|this, _, _, cx| {
                    this.media.clear();
                    this.core.send(Command::ClearCache);
                    cx.notify();
                })),
                t,
            ))
            .into_any_element()
    }
}

fn kbd(k: &str, t: &Theme) -> impl IntoElement + use<> {
    div().px_2().py_0p5().rounded_md().border_1().border_color(t.border).bg(t.surface).text_sm().child(k.to_string())
}

fn radio_row(id: SharedString, label: &str, selected: bool, t: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .border_1()
        .border_color(if selected { t.accent } else { t.border })
        .hover(|s| s.bg(t.hover))
        .child(
            div()
                .size(px(16.))
                .rounded_full()
                .border_2()
                .border_color(if selected { t.accent } else { t.text_faint })
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |d| d.child(div().size(px(8.)).rounded_full().bg(t.accent))),
        )
        .child(div().text_sm().truncate().child(label.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty() {
        assert_eq!(pretty_binding("ctrl+shift+KeyM"), "Ctrl + Shift + M");
        assert_eq!(pretty_binding("alt+Digit1").ends_with("+ 1"), true);
        assert_eq!(pretty_binding("F13"), "F13");
    }
}
