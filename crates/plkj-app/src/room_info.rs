//! 部屋情報（右パネル）：大きなアバター、部屋名、エイリアス、トピック、暗号化バッジ、メンバー一覧。

use gpui::{
    ClipboardItem, Context, FontWeight, IntoElement, SharedString, Window, div, prelude::*, px,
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
                        .when(m.membership == Membership::Invited, |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_muted)
                                    .child(t!("招待中", "Invited")),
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
                            .child(avatar(&name, avatar_img, px(96.)))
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
                                info_action(
                                    "info-link",
                                    Icon::Link,
                                    t!("リンクをコピー", "Copy link"),
                                    t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(format!(
                                            "https://matrix.to/#/{link}"
                                        )));
                                        this.toast(
                                            t!("リンクをコピーしました", "Link copied"),
                                            false,
                                            cx,
                                        );
                                    },
                                )),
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
                            .child({
                                let rid = rid.clone();
                                let view = cx.entity();
                                widgets::segmented(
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

fn info_action(
    id: &'static str,
    i: Icon,
    label: &'static str,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(64.))
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .py_2()
        .rounded_lg()
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .child(icon(i, px(20.), t.text))
        .child(div().text_xs().text_color(t.text_muted).child(label))
}
