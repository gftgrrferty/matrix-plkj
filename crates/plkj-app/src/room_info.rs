//! 部屋情報（右パネル）：大きなアバター、部屋名、エイリアス、トピック、暗号化バッジ、メンバー一覧。

use gpui::{
    ClipboardItem, Context, FontWeight, ImageSource, IntoElement, ObjectFit, SharedString, Window,
    div, img, prelude::*, px,
};
use plkj_core::{model::*, settings::RoomNotifyMode};
use plkj_i18n::{t, tf};

use crate::{
    app::{AppView, MenuKind, Modal, OpenMenu},
    icons::Icon,
    theme::Theme,
    widgets::{self, avatar, icon, icon_button},
};

pub fn power_label(level: i64) -> Option<&'static str> {
    match level {
        l if l >= 100 => Some(t!("管理者", "Admin")),
        l if l >= 50 => Some(t!("モデレーター", "Moderator")),
        _ => None,
    }
}

impl AppView {
    pub fn render_room_info(
        &mut self,
        t: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Some(room) = self.current_room().cloned() else {
            return div().into_any_element();
        };
        if self.info_files {
            return self.render_room_files(&room, t, cx).into_any_element();
        }
        if self.info_pinned {
            return self.render_room_pinned(&room, t, cx).into_any_element();
        }
        let d = self.room_details.get(&room.room_id).cloned();
        let name = d
            .as_ref()
            .map(|d| d.name.clone())
            .unwrap_or(room.name.clone());
        let alias = d
            .as_ref()
            .and_then(|d| d.canonical_alias.clone())
            .or(room.canonical_alias.clone());
        let topic = d.as_ref().and_then(|d| d.topic.clone());
        let encrypted = d
            .as_ref()
            .map(|d| d.is_encrypted)
            .unwrap_or(room.is_encrypted);
        let avatar_img = self.media_image(
            &d.as_ref()
                .and_then(|d| d.avatar.clone())
                .or(room.avatar.clone()),
            Some((256, 256)),
        );
        let can_invite = d.as_ref().is_some_and(|d| d.can_invite);
        let history_label = d
            .as_ref()
            .and_then(|d| d.history_visibility.clone())
            .map(|h| match h.as_str() {
                "joined" => t!("参加後の履歴のみ見えます", "History visible from joining"),
                "invited" => t!("招待後の履歴が見えます", "History visible from invite"),
                "world_readable" => t!("誰でも履歴が見えます", "Anyone can read history"),
                _ => t!("メンバーは履歴が見えます", "Members can read history"),
            });
        let rid = room.room_id.clone();
        let notify_mode = self.settings.room_notify_mode(&room.room_id);

        let mut members = div().flex().flex_col();
        if let Some(d) = &d {
            let mut list: Vec<&MemberInfo> = d
                .members
                .iter()
                .filter(|m| {
                    matches!(
                        m.membership,
                        Membership::Joined | Membership::Invited | Membership::Banned
                    )
                })
                .collect();
            // BAN 中のメンバーは最後にまとめる
            list.sort_by(|a, b| {
                (a.membership == Membership::Banned)
                    .cmp(&(b.membership == Membership::Banned))
                    .then(b.power_level.cmp(&a.power_level))
                    .then(
                        a.display_name
                            .to_lowercase()
                            .cmp(&b.display_name.to_lowercase()),
                    )
            });
            for m in list {
                let uid = m.user_id.clone();
                let room_id = room.room_id.clone();
                members = members.child(
                    div()
                        .id(SharedString::from(format!("member-{}", m.user_id)))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1p5()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                            this.menu = Some(OpenMenu {
                                kind: MenuKind::Member {
                                    room_id: room_id.clone(),
                                    user_id: uid.clone(),
                                },
                                position: ev.position(),
                            });
                            cx.notify();
                        }))
                        .child(avatar(
                            &m.display_name,
                            self.media_image(&m.avatar, Some((96, 96))),
                            px(28.),
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_sm().truncate().child(m.display_name.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_faint)
                                        .truncate()
                                        .child(m.user_id.clone()),
                                ),
                        )
                        .when(m.is_verified, |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("verified-{}", m.user_id)))
                                    .tooltip(widgets::tooltip(t!("認証済み", "Verified")))
                                    .child(icon(Icon::ShieldCheck, px(16.), t.success)),
                            )
                        })
                        .when(m.membership == Membership::Invited, |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_muted)
                                    .child(t!("招待中", "invited")),
                            )
                        })
                        .when(m.membership == Membership::Banned, |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(t.danger)
                                    .child(t!("BAN 中", "Banned")),
                            )
                        })
                        .when_some(power_label(m.power_level), |d, l| {
                            d.child(
                                div()
                                    .text_xs()
                                    .px_1p5()
                                    .rounded_sm()
                                    .bg(t.surface)
                                    .text_color(t.text_muted)
                                    .child(l),
                            )
                        }),
                );
            }
        } else {
            members = members.child(
                div()
                    .p_2()
                    .text_sm()
                    .text_color(t.text_muted)
                    .child(t!("読み込み中…", "Loading…")),
            );
        }

        let pinned = d.as_ref().map(|d| d.pinned.clone()).unwrap_or_default();
        let joined = d.as_ref().map(|d| d.joined_count).unwrap_or(0);
        let link = alias.clone().unwrap_or(room.room_id.clone());

        div()
            .id("room-info")
            .w(px(320.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.panel)
            .border_l_1()
            .border_color(t.border)
            .child(
                div()
                    .h(px(56.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("部屋の情報", "Room info")),
                    )
                    .child(
                        icon_button("close-info", Icon::Close, t!("閉じる", "Close"), t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.show_info = false;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .id("room-info-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("info-avatar-img")
                                    .cursor_pointer()
                                    .tooltip(crate::widgets::tooltip(t!(
                                        "アイコンを変更",
                                        "Change icon"
                                    )))
                                    .on_click(cx.listener({
                                        let rid = rid.clone();
                                        move |this, _, _, cx| this.pick_room_avatar(rid.clone(), cx)
                                    }))
                                    .child(avatar(&name, avatar_img, px(96.))),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_center()
                                    .child(name.clone()),
                            )
                            .when_some(alias.clone(), |d, a| {
                                d.child(div().text_sm().text_color(t.text_muted).child(a))
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .text_xs()
                                    .bg(if encrypted {
                                        t.success.opacity(0.15)
                                    } else {
                                        t.warning.opacity(0.15)
                                    })
                                    .text_color(if encrypted { t.success } else { t.warning })
                                    .child(icon(
                                        if encrypted { Icon::Lock } else { Icon::Alert },
                                        px(12.),
                                        if encrypted { t.success } else { t.warning },
                                    ))
                                    .child(if encrypted {
                                        t!("エンドツーエンド暗号化", "End-to-end encryption")
                                    } else {
                                        t!("暗号化されていません", "Not encrypted")
                                    }),
                            )
                            .when_some(history_label, |d, h| {
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .text_xs()
                                        .bg(t.accent.opacity(0.12))
                                        .text_color(t.accent)
                                        .child(icon(Icon::Eye, px(12.), t.accent))
                                        .child(h),
                                )
                            })
                            .when_some(topic, |d, tp| {
                                d.child(
                                    div()
                                        .text_sm()
                                        .text_color(t.text_muted)
                                        .text_center()
                                        .child(tp),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_center()
                            .gap_2()
                            .when(can_invite, |d| {
                                let rid = rid.clone();
                                d.child(
                                    info_action(
                                        "info-invite",
                                        Icon::UserPlus,
                                        t!("招待", "Invite"),
                                        t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.open_modal(Modal::Invite(rid.clone()), window, cx)
                                        },
                                    )),
                                )
                            })
                            .child(
                                info_action("info-link", Icon::Link, t!("リンク", "Copy link"), t)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(format!(
                                            "https://matrix.to/#/{link}"
                                        )));
                                        this.toast(
                                            t!("リンクをコピーしました", "Link copied"),
                                            false,
                                            cx,
                                        );
                                    })),
                            )
                            .child({
                                let rid = rid.clone();
                                info_action("info-call", Icon::Phone, t!("通話", "Call"), t)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.start_call(rid.clone(), false, cx)
                                    }))
                            })
                            .child({
                                let rid = rid.clone();
                                info_action("info-leave", Icon::DoorExit, t!("退出", "Leave"), t)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_modal(
                                            Modal::ConfirmLeave(rid.clone()),
                                            window,
                                            cx,
                                        )
                                    }))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_muted)
                                    .child(t!("この部屋の通知", "Notifications for this room")),
                            )
                            .child(info_rows(&rid, &name, topic_text(&d), pinned.len(), t, cx))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_muted)
                                    .child(t!("通知", "Notifications")),
                            )
                            .child({
                                let rid = rid.clone();
                                let view = cx.entity();
                                widgets::segmented_fill(
                                    "room-notify",
                                    &[
                                        (RoomNotifyMode::Default, t!("既定", "Default")),
                                        (RoomNotifyMode::All, t!("すべて", "All")),
                                        (
                                            RoomNotifyMode::MentionsOnly,
                                            t!("メンション", "Mentions"),
                                        ),
                                        (RoomNotifyMode::Mute, t!("ミュート", "Mute")),
                                    ],
                                    &notify_mode,
                                    t,
                                    move |mode, window, cx| {
                                        let rid = rid.clone();
                                        view.update(cx, |this, cx| {
                                            this.update_settings(window, cx, |s| {
                                                if mode == RoomNotifyMode::Default {
                                                    s.notifications.per_room.remove(&rid);
                                                } else {
                                                    s.notifications
                                                        .per_room
                                                        .insert(rid.clone(), mode);
                                                }
                                            })
                                        });
                                    },
                                )
                            }),
                    )
                    .when(!pinned.is_empty(), |d| {
                        let snap = self.timelines.get(&room.room_id).cloned();
                        let mut col = div().flex().flex_col().gap_1().child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_muted)
                                .child(icon(Icon::Pin, px(12.), t.text_muted))
                                .child(tf!("ピン留め（{}）", "Pinned ({})", pinned.len())),
                        );
                        for eid in pinned.iter().rev().take(5) {
                            let text = snap
                                .as_ref()
                                .and_then(|s| {
                                    s.entries.iter().find_map(|e| match e {
                                        TimelineEntry::Message(m)
                                            if m.event_id.as_deref() == Some(eid.as_str()) =>
                                        {
                                            Some(format!("{}: {}", m.sender_name, m.plain_body))
                                        }
                                        _ => None,
                                    })
                                })
                                .unwrap_or_else(|| {
                                    t!("（読み込まれていないメッセージ）", "(message not loaded)")
                                        .into()
                                });
                            col = col.child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(t.surface)
                                    .text_xs()
                                    .line_clamp(2)
                                    .child(text),
                            );
                        }
                        d.child(col)
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_muted)
                                    .child(tf!("メンバー（{joined}）", "Members ({joined})")),
                            )
                            .child(members),
                    ),
            )
            .into_any_element()
    }
}

impl AppView {
    fn render_room_files(
        &mut self,
        room: &RoomSummary,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut list = div()
            .id("room-files-scroll")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.files_scroll)
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .p_4()
            .flex()
            .flex_col()
            .gap_4();
        let mut count = 0;
        if let Some(snap) = self.timelines.get(&room.room_id).cloned() {
            for e in snap.entries.iter() {
                let TimelineEntry::Message(m) = e else {
                    continue;
                };
                let (name, media, size, thumb) = match &m.body {
                    MessageBody::File {
                        filename,
                        media,
                        size,
                        ..
                    } => (filename.clone(), media.clone(), *size, None),
                    MessageBody::Image {
                        caption,
                        media,
                        thumbnail,
                        ..
                    } => (
                        caption.clone(),
                        media.clone(),
                        None,
                        thumbnail.clone().or(Some(media.clone())),
                    ),
                    MessageBody::Video {
                        caption,
                        media,
                        thumbnail,
                    } => (caption.clone(), media.clone(), None, thumbnail.clone()),
                    MessageBody::Audio { caption, media } => {
                        (caption.clone(), media.clone(), None, None)
                    }
                    _ => continue,
                };
                count += 1;
                if let Some(th) = &thumb {
                    self.request_media(th.clone(), Some((512, 512)));
                }
                let preview = thumb
                    .as_ref()
                    .and_then(|th| self.media_image(&Some(th.clone()), Some((512, 512))));
                let (md, nm) = (media.clone(), name.clone());
                let mut item = div()
                    .id(SharedString::from(format!(
                        "file-{}",
                        m.event_id.clone().unwrap_or_default()
                    )))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(avatar(
                            &m.sender_name,
                            self.media_image(&m.sender_avatar, Some((96, 96))),
                            px(20.),
                        ))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(m.sender_name.clone()),
                        ),
                );
                if let Some(r) = preview {
                    let (md2, nm2, is_video) = (
                        media.clone(),
                        name.clone(),
                        matches!(m.body, MessageBody::Video { .. }),
                    );
                    item = item.child(
                        div()
                            .id(SharedString::from(format!(
                                "prev-{}",
                                m.event_id.clone().unwrap_or_default()
                            )))
                            .rounded_lg()
                            .overflow_hidden()
                            .bg(t.surface)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if is_video {
                                    this.open_modal(
                                        Modal::VideoView {
                                            media: md2.clone(),
                                            name: nm2.clone(),
                                        },
                                        window,
                                        cx,
                                    );
                                } else {
                                    this.open_modal(
                                        Modal::ImageView {
                                            media: md2.clone(),
                                            name: nm2.clone(),
                                        },
                                        window,
                                        cx,
                                    );
                                }
                            }))
                            .child(
                                img(ImageSource::Render(r))
                                    .w_full()
                                    .h(px(240.))
                                    .object_fit(ObjectFit::Contain),
                            ),
                    );
                } else {
                    item = item.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .p_3()
                            .rounded_lg()
                            .bg(t.surface)
                            .child(icon(Icon::File, px(28.), t.accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(div().truncate().child(name.clone()))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.text_faint)
                                            .child(size_label(size)),
                                    ),
                            ),
                    );
                }
                item = item.child(
                    div()
                        .id(SharedString::from(format!(
                            "dl-{}",
                            m.event_id.clone().unwrap_or_default()
                        )))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .py_1p5()
                        .rounded_full()
                        .border_1()
                        .border_color(t.border)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_media(md.clone(), nm.clone(), cx)
                        }))
                        .child(icon(Icon::Download, px(14.), t.text))
                        .child(t!("ダウンロード", "Download")),
                );
                list = list.child(item);
            }
        }
        if count == 0 {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(t.text_muted)
                    .child(t!("読み込み済みのファイルはありません", "No loaded files")),
            );
        }
        div()
            .w(px(320.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.panel)
            .border_l_1()
            .border_color(t.border)
            .child(
                div()
                    .h(px(56.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        icon_button("files-back", Icon::ChevronLeft, t!("戻る", "Back"), t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.info_files = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("ファイル", "Files")),
                    )
                    .child(
                        icon_button("files-close", Icon::Close, t!("閉じる", "Close"), t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.show_info = false;
                                this.info_files = false;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(list)
    }
}

impl AppView {
    fn render_room_pinned(
        &mut self,
        room: &RoomSummary,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let pinned = self
            .room_details
            .get(&room.room_id)
            .map(|d| d.pinned_messages.clone())
            .unwrap_or_default();
        let snap = self.timelines.get(&room.room_id).cloned();
        let mut list = div()
            .id("room-pinned-scroll")
            .flex_1()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_4();
        if pinned.is_empty() {
            list = list.child(div().text_sm().text_color(t.text_muted).child(t!(
                "ピン留めされたメッセージはありません（読み込み中の場合もあります）",
                "No pinned messages (may still be loading)"
            )));
        }
        for pm in &pinned {
            let found = snap.as_ref().and_then(|s| {
                s.entries.iter().find_map(|e| match e {
                    TimelineEntry::Message(m)
                        if m.event_id.as_deref() == Some(pm.event_id.as_str()) =>
                    {
                        Some(m.clone())
                    }
                    _ => None,
                })
            });
            let sender = found
                .as_ref()
                .map(|m| m.sender_name.clone())
                .unwrap_or_else(|| pm.sender.clone());
            let sender_avatar = found.as_ref().and_then(|m| m.sender_avatar.clone());
            let (rid, eid) = (room.room_id.clone(), pm.event_id.clone());
            let mut item = div()
                .id(SharedString::from(format!("pinned-{}", pm.event_id)))
                .flex()
                .flex_col()
                .gap_1()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.jump_to_event(&rid, &eid, cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(avatar(
                            &sender,
                            self.media_image(&sender_avatar, Some((96, 96))),
                            px(20.),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(sender),
                        )
                        .child({
                            let (rid2, eid2, item2) =
                                (room.room_id.clone(), pm.event_id.clone(), found.clone());
                            div()
                                .id(SharedString::from(format!("pinned-menu-{}", pm.event_id)))
                                .p_1()
                                .rounded_md()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.hover))
                                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.menu = Some(OpenMenu {
                                        kind: MenuKind::Pinned {
                                            room_id: rid2.clone(),
                                            event_id: eid2.clone(),
                                            item: item2.clone(),
                                        },
                                        position: ev.position(),
                                    });
                                    cx.notify();
                                }))
                                .child(icon(Icon::More, px(16.), t.text_muted))
                        }),
                );
            match found.as_ref().map(|m| &m.body) {
                Some(MessageBody::File {
                    filename,
                    media,
                    size,
                    ..
                }) => {
                    let (md, nm) = (media.clone(), filename.clone());
                    item = item.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .p_3()
                            .rounded_lg()
                            .bg(t.surface)
                            .child(icon(Icon::File, px(28.), t.accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(div().truncate().child(filename.clone()))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.text_faint)
                                            .child(size_label(*size)),
                                    ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("pinned-dl-{}", pm.event_id)))
                                    .p_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.save_media(md.clone(), nm.clone(), cx);
                                    }))
                                    .child(icon(Icon::Download, px(18.), t.text_muted)),
                            ),
                    );
                }
                _ => {
                    let body = if pm.body.is_empty() {
                        t!("（読み込めませんでした）", "(could not load)").to_string()
                    } else {
                        pm.body.clone()
                    };
                    item = item.child(div().pl(px(24.)).text_sm().child(body));
                }
            }
            list = list.child(item);
        }
        div()
            .w(px(320.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.panel)
            .border_l_1()
            .border_color(t.border)
            .child(
                div()
                    .h(px(56.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        icon_button("pinned-back", Icon::ChevronLeft, t!("戻る", "Back"), t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.info_pinned = false;
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(tf!(
                        "{} 件のピン留め",
                        "{} pinned messages",
                        pinned.len()
                    )))
                    .child(
                        icon_button("pinned-close", Icon::Close, t!("閉じる", "Close"), t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_info = false;
                                this.info_pinned = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(list)
            .when(!pinned.is_empty(), |d| {
                let (rid, ids) = (
                    room.room_id.clone(),
                    pinned
                        .iter()
                        .map(|p| p.event_id.clone())
                        .collect::<Vec<_>>(),
                );
                d.child(
                    div()
                        .id("unpin-all")
                        .flex_none()
                        .py_3()
                        .flex()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            for eid in &ids {
                                this.core.send(plkj_core::Command::Pin {
                                    room_id: rid.clone(),
                                    event_id: eid.clone(),
                                    pin: false,
                                });
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_sm()
                                .underline()
                                .child(t!("すべてのピン留めを外す", "Unpin all messages")),
                        ),
                )
            })
    }
}

fn size_label(size: Option<u64>) -> String {
    match size {
        Some(s) if s >= 1_000_000 => format!("{:.2} MB", s as f64 / 1_000_000.0),
        Some(s) if s >= 1_000 => format!("{:.2} KB", s as f64 / 1_000.0),
        Some(s) => format!("{s} B"),
        None => String::new(),
    }
}

fn topic_text(d: &Option<RoomDetails>) -> String {
    d.as_ref().and_then(|d| d.topic.clone()).unwrap_or_default()
}

fn info_row(
    id: &'static str,
    i: Icon,
    label: &'static str,
    trailing: Option<String>,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .child(icon(i, px(18.), t.text_muted))
        .child(div().flex_1().child(label))
        .when_some(trailing, |d, v| {
            d.child(div().text_sm().text_color(t.text_faint).child(v))
        })
}

fn info_rows(
    rid: &str,
    name: &str,
    topic: String,
    pinned_count: usize,
    t: &Theme,
    cx: &mut Context<AppView>,
) -> gpui::Div {
    let (r1, r2, r3) = (rid.to_string(), rid.to_string(), rid.to_string());
    let (name, topic) = (name.to_string(), topic);
    div()
        .flex()
        .flex_col()
        .border_t_1()
        .border_b_1()
        .border_color(t.border)
        .py_1()
        .child(
            info_row("info-edit", Icon::Edit, t!("編集", "Edit"), None, t).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.open_modal(
                        Modal::EditRoom {
                            room_id: r1.clone(),
                            name: name.clone(),
                            topic: topic.clone(),
                        },
                        window,
                        cx,
                    )
                },
            )),
        )
        .child(
            info_row(
                "info-pinned",
                Icon::Pin,
                t!("固定メッセージ", "Pinned messages"),
                Some(pinned_count.to_string()),
                t,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.core
                    .send(plkj_core::Command::LoadRoomDetails(r2.clone()));
                this.info_pinned = true;
                cx.notify();
                let _ = window;
            })),
        )
        .child(
            info_row("info-files", Icon::File, t!("ファイル", "Files"), None, t).on_click(
                cx.listener(move |this, _, _, cx| {
                    if this.history_loaded.insert(r3.clone()) {
                        this.core
                            .send(plkj_core::Command::LoadRoomHistory(r3.clone()));
                    };
                    this.info_files = true;
                    cx.notify();
                }),
            ),
        )
}

fn info_action(
    id: &'static str,
    i: Icon,
    label: &'static str,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .max_w(px(72.))
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .py_2()
        .rounded_lg()
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .child(icon(i, px(20.), t.text))
        .child(
            div()
                .max_w_full()
                .text_xs()
                .text_color(t.text_muted)
                .truncate()
                .child(label),
        )
}
