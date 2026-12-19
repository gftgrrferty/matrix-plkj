//! メイン画面：左レール（スペース）＋部屋一覧＋タイムライン＋右パネル。

use plkj_i18n::{t, tf};
use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::{
    AnyElement, App, Context, Entity, ExternalPaths, FontWeight, ImageSource, InteractiveText,
    IntoElement, ObjectFit, SharedString, StyledText, Window, div, img, list, prelude::*, px,
};
use plkj_core::{
    Command,
    model::*,
    rich_text::{BlockKind, CodeToken, RichText, highlight_code},
    settings::MessageLayout,
};

use crate::{
    app::{AppView, MenuKind, Modal, OpenMenu, RoomFilter},
    icons::Icon,
    media::MediaState,
    theme::Theme,
    widgets::{self, avatar, badge, icon, icon_button, tooltip},
};

pub const RAIL_W: f32 = 68.;
pub const LIST_W: f32 = 300.;

impl AppView {
    pub fn render_main(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        let show_call = self.call_ui.active() && !self.call_ui.minimized;
        let center = if show_call {
            self.render_call(window, cx).into_any_element()
        } else {
            self.render_room_area(window, cx).into_any_element()
        };
        div()
            .id("root")
            .size_full()
            .flex()
            .flex_row()
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                if this.dragging_sidebar {
                    let w = f32::from(ev.position.x) - RAIL_W;
                    this.sidebar_w = if w < 140. { 0. } else { w.clamp(200., 520.) };
                    cx.notify();
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging_sidebar = false),
            )
            .child(self.render_rail(&t, cx))
            .when(self.sidebar_w > 0., |d| {
                d.child(self.render_room_list(&t, window, cx))
            })
            .child(
                div()
                    .id("sidebar-drag")
                    .w(px(if self.sidebar_w > 0. { 6. } else { 10. }))
                    .h_full()
                    .flex_none()
                    .cursor_col_resize()
                    .hover(|s| s.bg(t.accent.opacity(0.4)))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.dragging_sidebar = true;
                            cx.stop_propagation();
                        }),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.sidebar_w == 0. {
                            this.sidebar_w = 300.;
                            cx.notify();
                        }
                    })),
            )
            .child(div().flex_1().h_full().min_w(px(360.)).child(center))
            .when(
                self.show_info && !show_call && self.selected_room.is_some(),
                |d| d.child(self.render_room_info(&t, window, cx)),
            )
    }

    // ---------------- 左レール ----------------

    fn render_rail(&mut self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let home_selected = self.selected_space.is_none();
        let home_unread: u64 = self
            .rooms
            .iter()
            .filter(|r| !r.is_space)
            .map(|r| r.unread_notifications)
            .sum();
        let mut spaces = div()
            .id("spaces")
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .flex_1()
            .overflow_y_scroll();
        for s in self.spaces.iter() {
            let selected = self.selected_space.as_deref() == Some(s.room_id.as_str());
            let id = s.room_id.clone();
            let img_data = self.media_image(&s.avatar, Some((96, 96)));
            let unread: u64 = self
                .rooms
                .iter()
                .filter(|r| s.children.contains(&r.room_id))
                .map(|r| r.unread_notifications)
                .sum();
            spaces = spaces.child(
                div()
                    .id(SharedString::from(format!("space-{}", s.room_id)))
                    .relative()
                    .p(px(3.))
                    .rounded_xl()
                    .border_2()
                    .border_color(if selected {
                        t.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .tooltip(tooltip(s.name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_space = Some(id.clone());
                        cx.notify();
                    }))
                    .child(avatar(&s.name, img_data, px(40.)))
                    .when(unread > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-4.))
                                .right(px(-4.))
                                .child(badge(unread, false, t)),
                        )
                    }),
            );
        }
        div()
            .w(px(RAIL_W))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py_3()
            .bg(t.rail)
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .id("home")
                    .relative()
                    .size(px(48.))
                    .rounded_xl()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(if home_selected {
                        t.selected
                    } else {
                        gpui::transparent_black()
                    })
                    .hover(|s| s.bg(t.hover))
                    .tooltip(tooltip(t!("ホーム", "Home")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selected_space = None;
                        cx.notify();
                    }))
                    .child(icon(
                        Icon::Home,
                        px(24.),
                        if home_selected { t.text } else { t.text_muted },
                    ))
                    .when(home_unread > 0, |d| {
                        d.child(div().absolute().top(px(-2.)).right(px(-2.)).child(badge(
                            home_unread,
                            false,
                            t,
                        )))
                    }),
            )
            .child(div().w(px(32.)).h(px(1.)).bg(t.border))
            .child(spaces)
            // 設定は左下の歯車（押しやすい大きさ）
            .child(
                div()
                    .id("open-settings")
                    .size(px(48.))
                    .rounded_xl()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .active(|s| s.bg(t.selected))
                    .tooltip(tooltip(t!("設定", "Settings")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(crate::app::SettingsTab::Account, cx)
                    }))
                    .child(icon(Icon::Settings, px(28.), t.text_muted)),
            )
    }

    // ---------------- 部屋一覧 ----------------

    fn render_room_list(
        &mut self,
        t: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let title = match &self.selected_space {
            Some(s) => self
                .spaces
                .iter()
                .find(|sp| &sp.room_id == s)
                .map(|sp| sp.name.clone())
                .unwrap_or_else(|| t!("スペース", "Spaces").into()),
            None => t!("ホーム", "Home").into(),
        };
        let rooms = self.visible_rooms(cx);
        let invites: Vec<&RoomSummary> = rooms
            .iter()
            .filter(|r| r.membership == Membership::Invited)
            .collect();
        let people: Vec<&RoomSummary> = rooms
            .iter()
            .filter(|r| r.membership != Membership::Invited && r.is_dm)
            .collect();
        let groups: Vec<&RoomSummary> = rooms
            .iter()
            .filter(|r| r.membership != Membership::Invited && !r.is_dm)
            .collect();
        let shortcut = if cfg!(target_os = "macos") {
            "⌘K"
        } else {
            "Ctrl+K"
        };

        let mut filters = div()
            .id("room-filters")
            .flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .gap_1()
            .px_3()
            .pb_2()
            .overflow_x_scroll();
        for (f, label) in [
            (RoomFilter::Unread, "Unread"),
            (RoomFilter::People, "People"),
            (RoomFilter::Rooms, "Rooms"),
            (RoomFilter::Mentions, "Mentions"),
        ] {
            let on = self.filter == Some(f);
            filters = filters.child(
                div()
                    .id(SharedString::from(format!("filter-{label}")))
                    .flex_none()
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .text_xs()
                    .cursor_pointer()
                    .border_color(if on { t.accent } else { t.border })
                    .bg(if on {
                        t.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .text_color(if on { t.on_accent } else { t.text_muted })
                    .hover(|s| s.border_color(t.accent))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter = if this.filter == Some(f) {
                            None
                        } else {
                            Some(f)
                        };
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let mut list_el = div()
            .id("room-list")
            .flex()
            .flex_col()
            .flex_1()
            .overflow_y_scroll()
            .px_2()
            .pb_2();
        for (key, label, items) in [
            ("invites", t!("招待", "Invites"), &invites),
            ("people", t!("連絡先", "People"), &people),
            ("rooms", t!("ルーム", "Rooms"), &groups),
        ] {
            if items.is_empty() {
                continue;
            }
            let collapsed = self.collapsed_sections.contains(key);
            list_el = list_el.child(
                div()
                    .id(SharedString::from(format!("section-{key}")))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .pt_3()
                    .pb_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_muted)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.collapsed_sections.remove(key) {
                            this.collapsed_sections.insert(key);
                        }
                        cx.notify();
                    }))
                    .child(icon(
                        if collapsed {
                            Icon::ChevronRight
                        } else {
                            Icon::ChevronDown
                        },
                        px(14.),
                        t.text_muted,
                    ))
                    .child(tf!("{label}（{}）", "{label} ({})", items.len())),
            );
            if !collapsed {
                for r in items.iter() {
                    list_el = list_el.child(self.render_room_row(r, t, cx));
                }
            }
        }
        if rooms.is_empty() {
            list_el = list_el.child(div().p_4().text_sm().text_color(t.text_muted).child(
                if !self.rooms_loaded {
                    t!("部屋を読み込み中…", "Loading rooms…")
                } else if self.rooms.is_empty() {
                    t!(
                        "まだ部屋がありません。上の ＋ から作成・参加できます",
                        "No rooms yet. Create or join one with the + above"
                    )
                } else {
                    t!("該当する部屋はありません", "No matching rooms")
                },
            ));
        }

        div()
            .w(px(self.sidebar_w))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.panel)
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .h(px(56.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        icon_button(
                            "compose",
                            Icon::Plus,
                            t!(
                                "新規（部屋を作成・DM・参加）",
                                "New (create a room, start a DM, join)"
                            ),
                            t,
                        )
                        .on_click(cx.listener(
                            |this, ev: &gpui::ClickEvent, _, cx| {
                                this.menu = Some(OpenMenu {
                                    kind: MenuKind::Compose,
                                    position: ev.position(),
                                });
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div().px_3().pb_2().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1p5()
                        .rounded_lg()
                        .bg(t.input_bg)
                        .border_1()
                        .border_color(t.border)
                        .child(icon(Icon::Search, px(16.), t.text_muted))
                        .child(div().flex_1().min_w_0().child(self.inputs.search.clone()))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint)
                                .px_1()
                                .rounded_sm()
                                .border_1()
                                .border_color(t.border)
                                .child(shortcut),
                        ),
                ),
            )
            .child(filters)
            .child(list_el)
            .when(
                self.sync == SyncStatus::Offline || self.sync == SyncStatus::Error,
                |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_4()
                            .py_2()
                            .text_xs()
                            .text_color(t.warning)
                            .border_t_1()
                            .border_color(t.border)
                            .child(icon(Icon::Alert, px(14.), t.warning))
                            .child(t!(
                                "サーバーに接続できません。再接続しています…",
                                "Cannot connect to the server. Reconnecting…"
                            )),
                    )
                },
            )
    }

    fn render_room_row(&self, r: &RoomSummary, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected_room.as_deref() == Some(r.room_id.as_str());
        let unread = r.is_unread();
        let id = r.room_id.clone();
        let id_menu = r.room_id.clone();
        let call_count = self
            .room_calls
            .get(&r.room_id)
            .copied()
            .filter(|c| *c > 0)
            .or(r.has_active_call.then_some(0));
        let in_this_call =
            self.call_ui.active() && self.call_ui.room_id.as_deref() == Some(r.room_id.as_str());
        let preview = if self.settings.sidebar.show_preview {
            match r.membership {
                Membership::Invited => Some(tf!(
                    "{} さんからの招待",
                    "Invitation from {}",
                    r.inviter.clone().unwrap_or_default()
                )),
                _ => r
                    .preview
                    .as_ref()
                    .map(|p| match (&r.preview_sender, r.is_dm) {
                        (Some(s), false) => format!("{s}: {p}"),
                        _ => p.clone(),
                    }),
            }
        } else {
            None
        };
        let img_data = self.media_image(&r.avatar, Some((96, 96)));
        div()
            .id(SharedString::from(format!("room-{}", r.room_id)))
            .group("room-row")
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py_1p5()
            .rounded_lg()
            .cursor_pointer()
            .bg(if selected {
                t.selected
            } else {
                gpui::transparent_black()
            })
            .hover(|s| s.bg(t.hover))
            .on_click(
                cx.listener(move |this, _, window, cx| this.select_room(id.clone(), window, cx)),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.menu = Some(OpenMenu {
                        kind: MenuKind::Room(id_menu.clone()),
                        position: ev.position,
                    });
                    cx.notify();
                }),
            )
            .child(avatar(&r.name, img_data, px(36.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_color(t.text)
                            .when(unread || r.membership == Membership::Invited, |d| {
                                d.font_weight(FontWeight::BOLD)
                            })
                            .child(r.name.clone()),
                    )
                    .when_some(preview, |d, p| {
                        d.child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(t.text_muted)
                                .child(p.replace('\n', " ")),
                        )
                    }),
            )
            .when_some(call_count, |d, n| {
                d.child(
                    div()
                        .id(SharedString::from(format!("call-ind-{}", r.room_id)))
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .px_1p5()
                        .py_0p5()
                        .rounded_full()
                        .bg(t.accent.opacity(if in_this_call { 0.35 } else { 0.18 }))
                        .text_xs()
                        .text_color(t.accent)
                        .tooltip(tooltip(t!("通話中", "In call")))
                        .child(icon(Icon::Phone, px(12.), t.accent))
                        .when(n > 0, |d| d.child(n.to_string())),
                )
            })
            .when(self.settings.sidebar.show_unread_badge, |d| {
                d.when(r.unread_notifications > 0, |d| {
                    d.child(badge(r.unread_notifications, r.unread_mentions > 0, t))
                })
                .when(
                    r.unread_notifications == 0 && (r.marked_unread || r.unread_messages > 0),
                    |d| d.child(widgets::dot(t)),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("room-more-{}", r.room_id)))
                    .invisible()
                    .group_hover("room-row", |s| s.visible())
                    .rounded_md()
                    .p_0p5()
                    .hover(|s| s.bg(t.selected))
                    .on_click({
                        let id = r.room_id.clone();
                        cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.menu = Some(OpenMenu {
                                kind: MenuKind::Room(id.clone()),
                                position: ev.position(),
                            });
                            cx.notify();
                        })
                    })
                    .child(icon(Icon::More, px(16.), t.text_muted)),
            )
            .into_any_element()
    }

    // ---------------- 部屋（ヘッダー＋タイムライン＋入力欄） ----------------

    fn render_room_area(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        let Some(room) = self.current_room().cloned() else {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(crate::login::logo_mark(px(72.), &t))
                .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(
                    match &self.account {
                        Some(a) => tf!(
                            "ようこそ、{}",
                            "Welcome, {}",
                            a.display_name.clone().unwrap_or_else(|| a.user_id.clone())
                        ),
                        None => t!("ようこそ", "Welcome").into(),
                    },
                ))
                .child(div().text_color(t.text_muted).child(t!(
                    "左の一覧から部屋を選んでください",
                    "Choose a room from the list on the left"
                )))
                .into_any_element();
        };
        let header = self.render_room_header(&room, &t, cx);
        let body = if room.membership == Membership::Invited {
            self.render_invite(&room, &t, cx).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.render_timeline(&room, &t, window, cx))
                .child(self.render_typing(&room, &t))
                .child(self.render_composer(&room, &t, cx))
                .into_any_element()
        };
        let drop_room = room.room_id.clone();
        div()
            .id("room-area")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(t.accent.opacity(0.08)))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                let paths = paths.paths().to_vec();
                if !paths.is_empty() {
                    this.open_modal(
                        Modal::DropFiles {
                            room_id: drop_room.clone(),
                            paths,
                        },
                        window,
                        cx,
                    );
                }
            }))
            .child(header)
            .when(self.call_ui.active() && self.call_ui.minimized, |d| {
                d.child(self.render_call_banner(&cx.global::<Theme>().clone(), cx))
            })
            .child(body)
            .into_any_element()
    }

    fn render_room_header(
        &self,
        room: &RoomSummary,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let details = self.room_details.get(&room.room_id);
        let topic = details.and_then(|d| d.topic.clone());
        let call_count = self.room_calls.get(&room.room_id).copied().unwrap_or(0);
        let ongoing = (call_count > 0 || room.has_active_call)
            && !(self.call_ui.active()
                && self.call_ui.room_id.as_deref() == Some(room.room_id.as_str()));
        let rid = room.room_id.clone();
        let rid2 = room.room_id.clone();
        let rid3 = room.room_id.clone();
        div()
            .h(px(56.))
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .border_b_1()
            .border_color(t.border)
            .when(self.sidebar_w == 0., |d| {
                d.child(
                    icon_button(
                        "sidebar-open",
                        Icon::ChevronRight,
                        t!("部屋一覧を開く", "Open room list"),
                        t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sidebar_w = 300.;
                        cx.notify();
                    })),
                )
            })
            .child(avatar(
                &room.name,
                self.media_image(&room.avatar, Some((96, 96))),
                px(32.),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(room.name.clone()),
                            )
                            .when(room.is_encrypted, |d| {
                                d.child(icon(Icon::Lock, px(13.), t.text_muted))
                            }),
                    )
                    .when_some(topic, |d, tp| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(t.text_muted)
                                .truncate()
                                .child(tp.replace('\n', " ")),
                        )
                    }),
            )
            .when(ongoing, |d| {
                let rid = room.room_id.clone();
                d.child(
                    widgets::button(
                        "join-call",
                        if call_count > 0 {
                            tf!("通話に参加（{call_count}人）", "Join call ({call_count})")
                        } else {
                            t!("通話に参加", "Join call").into()
                        },
                        widgets::ButtonKind::Primary,
                        t,
                    )
                    .h(px(30.))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.start_call(rid.clone(), false, cx)),
                    ),
                )
            })
            // 右上：電話・検索・ピン・情報
            .child(
                icon_button(
                    "header-call",
                    Icon::Phone,
                    t!("通話を開始", "Start call"),
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.call_ui.active()
                        && this.call_ui.room_id.as_deref() == Some(rid.as_str())
                    {
                        this.call_ui.minimized = false;
                        cx.notify();
                    } else {
                        this.start_call(rid.clone(), false, cx);
                    }
                })),
            )
            .child(
                icon_button(
                    "header-search",
                    Icon::Search,
                    t!("部屋内検索", "Search in room"),
                    t,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_modal(crate::app::Modal::RoomSearch, window, cx)
                })),
            )
            .child(
                icon_button(
                    "header-pinned",
                    Icon::Pin,
                    t!("ピン留め一覧", "Pinned messages"),
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.core.send(Command::LoadRoomDetails(rid3.clone()));
                    this.show_info = true;
                    this.info_files = false;
                    this.info_pinned = true;
                    cx.notify();
                    let _ = window;
                })),
            )
            .child(
                icon_button("header-info", Icon::Info, t!("部屋の情報", "Room info"), t)
                    .when(self.show_info, |d| d.bg(t.selected))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.show_info = !this.show_info;
                        if this.show_info {
                            this.core.send(Command::LoadRoomDetails(rid2.clone()));
                        }
                        cx.notify();
                    })),
            )
    }

    fn render_invite(
        &self,
        room: &RoomSummary,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let a = room.room_id.clone();
        let b = room.room_id.clone();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .child(avatar(
                &room.name,
                self.media_image(&room.avatar, Some((96, 96))),
                px(80.),
            ))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(room.name.clone()),
            )
            .child(div().text_color(t.text_muted).child(tf!(
                "{} さんから招待されています",
                "{} invited you",
                room.inviter.clone().unwrap_or_default()
            )))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        widgets::button(
                            "reject",
                            t!("拒否", "Decline"),
                            widgets::ButtonKind::Secondary,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.core.send(Command::RejectInvite(a.clone()));
                            cx.notify();
                        })),
                    )
                    .child(
                        widgets::button(
                            "accept",
                            t!("参加する", "Join"),
                            widgets::ButtonKind::Primary,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.core.send(Command::AcceptInvite(b.clone()));
                            cx.notify();
                        })),
                    ),
            )
    }

    fn render_typing(&self, room: &RoomSummary, t: &Theme) -> impl IntoElement + use<> {
        let users = self.typing.get(&room.room_id).cloned().unwrap_or_default();
        let text = match users.len() {
            0 => String::new(),
            1 => tf!("{} が入力中…", "{} is typing…", users[0]),
            2 => tf!(
                "{} と {} が入力中…",
                "{} and {} are typing…",
                users[0],
                users[1]
            ),
            n => tf!("{} 人が入力中…", "{} people are typing…", n),
        };
        div()
            .h(px(18.))
            .px_5()
            .text_xs()
            .text_color(t.text_muted)
            .child(text)
    }

    fn render_composer(
        &mut self,
        room: &RoomSummary,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let banner = if let Some(m) = &self.editing {
            Some((
                Icon::Edit,
                t!("メッセージを編集中", "Editing message").to_string(),
                m.plain_body.clone(),
            ))
        } else {
            self.reply_to.as_ref().map(|m| {
                (
                    Icon::Reply,
                    tf!("{} に返信", "Replying to {}", m.sender_name),
                    m.plain_body.clone(),
                )
            })
        };
        let suggestions = self.composer_suggestions(room, cx);
        let can_send = !self.inputs.composer.read(cx).text().trim().is_empty();
        div()
            .flex_none()
            .px_4()
            .pb_4()
            .relative()
            .when(!suggestions.is_empty(), |d| {
                let mut list = div()
                    .absolute()
                    .bottom(px(64.))
                    .left(px(16.))
                    .right(px(16.))
                    .flex()
                    .flex_col()
                    .p_1()
                    .rounded_lg()
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .shadow_lg();
                for (i, (label, insert)) in suggestions.into_iter().enumerate() {
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("sugg-{i}")))
                            .px_3()
                            .py_1p5()
                            .rounded_md()
                            .text_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.inputs.composer.update(cx, |i, cx| {
                                    let (range, _) = i.word_before_cursor();
                                    i.replace_range(range, &format!("{insert} "), cx);
                                    i.focus(window, cx);
                                });
                            }))
                            .child(label),
                    );
                }
                d.child(list)
            })
            .when_some(banner, |d, (ic, title, body)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1p5()
                        .mb_1()
                        .rounded_lg()
                        .bg(t.surface)
                        .child(icon(ic, px(16.), t.accent))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_xs().text_color(t.accent).child(title))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_muted)
                                        .truncate()
                                        .child(body),
                                ),
                        )
                        .child(
                            icon_button("cancel-reply", Icon::Close, t!("キャンセル", "Cancel"), t)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.editing.take().is_some() {
                                        this.inputs.composer.update(cx, |i, cx| i.clear(cx));
                                    }
                                    this.reply_to = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_1()
                    .pl_4()
                    .pr_1p5()
                    .py_1p5()
                    .rounded_xl()
                    .bg(t.input_bg)
                    .border_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .id("composer-scroll")
                            .flex_1()
                            .min_w_0()
                            .py_1p5()
                            .max_h(px(140.))
                            .overflow_y_scroll()
                            .track_scroll(&self.inputs.composer.read(cx).scroll_handle.clone())
                            .child(self.inputs.composer.clone()),
                    )
                    // 右側にクリップと紙飛行機
                    .child(
                        icon_button(
                            "attach",
                            Icon::Paperclip,
                            t!("ファイルを添付", "Attach a file"),
                            t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.pick_and_send_files(cx))),
                    )
                    .child(
                        widgets::icon_button_colored(
                            "send",
                            Icon::Send,
                            t!("送信", "Send"),
                            t,
                            if can_send { t.accent } else { t.text_faint },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.send_composer(cx))),
                    ),
            )
    }

    /// メンション（@）と絵文字（:）の候補
    fn composer_suggestions(&self, room: &RoomSummary, cx: &App) -> Vec<(String, String)> {
        let input = self.inputs.composer.read(cx);
        let (_, word) = input.word_before_cursor();
        if let Some(q) = word.strip_prefix('@')
            && !q.is_empty()
            && let Some(d) = self.room_details.get(&room.room_id)
        {
            let q = q.to_lowercase();
            return d
                .members
                .iter()
                .filter(|m| m.membership == Membership::Joined)
                .filter(|m| {
                    m.display_name.to_lowercase().contains(&q)
                        || m.user_id.to_lowercase().contains(&q)
                })
                .take(6)
                .map(|m| {
                    (
                        format!("{}  {}", m.display_name, m.user_id),
                        m.user_id.clone(),
                    )
                })
                .collect();
        }
        if self.settings.preferences.emoji_suggestions
            && let Some(q) = word.strip_prefix(':')
            && q.len() >= 2
        {
            return crate::emoji::search(q)
                .into_iter()
                .take(6)
                .map(|(code, e)| (format!("{e}  :{code}:"), e.to_string()))
                .collect();
        }
        Vec::new()
    }

    pub fn render_timeline_public(
        &mut self,
        room: &RoomSummary,
        t: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.render_timeline(room, t, window, cx).into_any_element()
    }

    pub fn render_composer_public(
        &mut self,
        room: &RoomSummary,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.render_composer(room, t, cx).into_any_element()
    }

    fn render_timeline(
        &mut self,
        room: &RoomSummary,
        t: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Some(snap) = self.timelines.get(&room.room_id).cloned() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.text_muted)
                .child(t!("読み込み中…", "Loading…"))
                .into_any_element();
        };
        let view = cx.entity();
        let entries = snap.entries.clone();
        let reached_start = snap.reached_start;
        let room_id = room.room_id.clone();
        let core = self.core.clone();
        let last_request: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
        let t = t.clone();
        list(self.timeline_list.clone(), move |ix, window, cx| {
            // 先頭付近が見えたら過去ログを読む
            if ix < 3
                && !reached_start
                && last_request
                    .get()
                    .is_none_or(|i| i.elapsed().as_millis() > 1500)
            {
                last_request.set(Some(Instant::now()));
                core.send(Command::PaginateBack {
                    room_id: room_id.clone(),
                });
            }
            let Some(entry) = entries.get(ix) else {
                return div().into_any_element();
            };
            let prev = if ix > 0 { entries.get(ix - 1) } else { None };
            div()
                .w_full()
                .child(render_entry(&view, entry, prev, &room_id, &t, window, cx))
                .into_any_element()
        })
        .flex_1()
        .size_full()
        .into_any_element()
    }
}

// ---------------- タイムラインの各項目 ----------------

fn render_entry(
    view: &Entity<AppView>,
    entry: &TimelineEntry,
    prev: Option<&TimelineEntry>,
    room_id: &str,
    t: &Theme,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let this = view.read(cx);
    match entry {
        TimelineEntry::Message(m) => {
            let grouped = matches!(prev, Some(TimelineEntry::Message(p)) if p.sender == m.sender && m.timestamp.saturating_sub(p.timestamp) < 5 * 60 * 1000);
            render_message(view, this, m, grouped, room_id, t)
        }
        TimelineEntry::State {
            text,
            is_membership,
            ..
        } => {
            if *is_membership && !this.settings.preferences.show_join_leave {
                return div().into_any_element();
            }
            div()
                .px_6()
                .py_1()
                .flex()
                .justify_center()
                .child(div().text_xs().text_color(t.text_muted).child(text.clone()))
                .into_any_element()
        }
        TimelineEntry::DateDivider { timestamp, .. } => div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_2()
            .child(div().flex_1().h(px(1.)).bg(t.border))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_muted)
                    .child(widgets::format_date(*timestamp)),
            )
            .child(div().flex_1().h(px(1.)).bg(t.border))
            .into_any_element(),
        TimelineEntry::ReadMarker => div()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_1()
            .child(div().flex_1().h(px(1.)).bg(t.danger.opacity(0.6)))
            .child(
                div()
                    .text_xs()
                    .text_color(t.danger)
                    .child(t!("ここから未読", "New messages")),
            )
            .into_any_element(),
        TimelineEntry::TimelineStart => div()
            .px_6()
            .py_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(div().text_sm().text_color(t.text_muted).child(t!(
                "ここが会話の始まりです",
                "This is the beginning of the conversation"
            )))
            .into_any_element(),
        TimelineEntry::Call {
            sender_name,
            timestamp,
            ..
        } => {
            let rid = room_id.to_string();
            let v = view.clone();
            let active_here =
                this.call_ui.active() && this.call_ui.room_id.as_deref() == Some(room_id);
            // 「参加」は通話が続いているときだけ出す
            let ongoing = this.room_calls.get(room_id).copied().unwrap_or(0) > 0;
            div()
                .px_6()
                .py_1p5()
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1p5()
                        .rounded_full()
                        .bg(t.surface)
                        .text_sm()
                        .child(icon(Icon::Phone, px(14.), t.accent))
                        .child(tf!(
                            "{sender_name} が通話を開始しました",
                            "{sender_name} started a call"
                        ))
                        .child(div().text_xs().text_color(t.text_muted).child(
                            widgets::format_time(
                                *timestamp,
                                this.settings.appearance.time_format
                                    == plkj_core::settings::TimeFormat::H12,
                            ),
                        ))
                        .when(!active_here && ongoing, |d| {
                            d.child(
                                div()
                                    .id("timeline-join-call")
                                    .px_2()
                                    .rounded_md()
                                    .text_color(t.accent)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.hover))
                                    .on_click(move |_, _, cx| {
                                        v.update(cx, |this, cx| {
                                            this.start_call(rid.clone(), false, cx)
                                        })
                                    })
                                    .child(t!("参加", "Join")),
                            )
                        }),
                )
                .into_any_element()
        }
    }
}

/// 送信者名。クリックで入力欄にメンションを入れる（Element と同じ）
fn sender_name_el(view: &Entity<AppView>, m: &MessageItem, t: &Theme) -> gpui::Stateful<gpui::Div> {
    let _ = t;
    let v = view.clone();
    let (mention_name, mention_id) = (m.sender_name.clone(), m.sender.clone());
    div()
        .id(SharedString::from(format!("sender-{}", m.id)))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(crate::theme::avatar_color(&m.sender))
        .cursor_pointer()
        .hover(|s| s.underline())
        .on_click(move |_, window, cx| {
            let (name, id) = (mention_name.clone(), mention_id.clone());
            v.update(cx, |this, cx| this.insert_mention(&name, &id, window, cx));
        })
        .child(m.sender_name.clone())
}

#[allow(clippy::too_many_arguments)]
fn render_message(
    view: &Entity<AppView>,
    this: &AppView,
    m: &MessageItem,
    grouped: bool,
    room_id: &str,
    t: &Theme,
) -> AnyElement {
    let layout = this.settings.appearance.layout;
    let h12 = this.settings.appearance.time_format == plkj_core::settings::TimeFormat::H12;
    let time = widgets::format_time(m.timestamp, h12);
    let body = render_body(view, this, m, room_id, t);
    let reactions = render_reactions(view, m, room_id, t);
    let extras = div()
        .min_w_0()
        .max_w_full()
        .flex()
        .flex_col()
        .gap_1()
        .when_some(m.reply_to.clone(), |d, r| {
            d.child(reply_quote(view, room_id, &r, t))
        })
        .child(body)
        .when(this.settings.preferences.link_previews, |d| {
            d.children(
                m.links
                    .first()
                    .and_then(|u| this.link_previews.get(u).cloned().flatten())
                    .map(|p| link_card(view, &p, t)),
            )
        })
        .child(reactions)
        .when(m.send_state == SendState::Failed, |d| {
            d.child(failed_row(view, m, room_id, t))
        });
    let toolbar = message_toolbar(view, this, m, room_id, t);
    let receipts = if this.settings.preferences.show_read_receipts && !m.read_by.is_empty() {
        let mut row = div().flex().flex_none().gap(px(-4.)).items_center();
        for u in m.read_by.iter().take(4) {
            row = row.child(avatar(
                &this.display_name_in_room(room_id, u),
                None,
                px(14.),
            ));
        }
        if m.read_by.len() > 4 {
            row = row.child(
                div()
                    .pl_1()
                    .text_xs()
                    .text_color(t.text_faint)
                    .child(format!("+{}", m.read_by.len() - 4)),
            );
        }
        Some(
            row.id(SharedString::from(format!("rr-{}", m.id)))
                .tooltip(tooltip(tf!(
                    "既読: {}",
                    "Read by: {}",
                    m.read_by
                        .iter()
                        .map(|u| this.display_name_in_room(room_id, u))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))),
        )
    } else {
        None
    };
    let status = match m.send_state {
        SendState::Sending => Some(icon(Icon::Clock, px(12.), t.text_faint).into_any_element()),
        _ => None,
    };
    let shield = m.shield_warning.clone().map(|w| {
        div()
            .id(SharedString::from(format!("shield-{}", m.id)))
            .tooltip(tooltip(w))
            .child(icon(
                Icon::ShieldAlert,
                px(14.),
                if m.shield_severe {
                    t.danger
                } else {
                    t.text_faint
                },
            ))
            .into_any_element()
    });
    let sender_avatar = this.media_image(&m.sender_avatar, Some((96, 96)));
    let (menu_view, menu_room, menu_item) = (view.clone(), room_id.to_string(), m.clone());
    let (hover_view, hover_id) = (view.clone(), m.id.clone());
    let base = div()
        .id(SharedString::from(format!("msg-{}", m.id)))
        .group("msg")
        .relative()
        .px_4()
        .when(m.highlighted, |d| {
            d.bg(t.mention_bg).border_l_2().border_color(t.accent)
        })
        .hover(|s| s.bg(t.surface.opacity(0.6)))
        .on_hover(move |hovered, _, cx| {
            let id = hover_id.clone();
            let hovered = *hovered;
            hover_view.update(cx, |this, cx| {
                if hovered {
                    this.hover_msg(Some(id), true, cx);
                } else if this.hovered_msg.as_deref() == Some(id.as_str()) {
                    this.hover_msg(None, true, cx);
                }
            });
        })
        .on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
            let kind = MenuKind::Message {
                room_id: menu_room.clone(),
                item: Box::new(menu_item.clone()),
            };
            let pos = ev.position;
            menu_view.update(cx, |this, cx| {
                this.menu = Some(OpenMenu {
                    kind,
                    position: pos,
                });
                cx.notify();
            });
            cx.stop_propagation();
        });

    let el = match layout {
        MessageLayout::Irc => base
            .py_0p5()
            .flex()
            .items_start()
            .gap_2()
            .child(
                div()
                    .w(px(48.))
                    .flex_none()
                    .text_xs()
                    .text_color(t.text_faint)
                    .pt_0p5()
                    .child(time),
            )
            .child(
                div()
                    .w(px(110.))
                    .flex_none()
                    .truncate()
                    .child(sender_name_el(view, m, t)),
            )
            .child(div().flex_1().min_w_0().child(extras))
            .children(shield)
            .children(status)
            .children(receipts),
        MessageLayout::Bubble => {
            let own = m.is_own;
            base.py_0p5()
                .when(own, |d| d.pt(px(30.)))
                .flex()
                .when(own, |d| d.flex_row_reverse())
                .items_end()
                .gap_2()
                .child(if own || grouped {
                    div().w(px(32.)).flex_none().into_any_element()
                } else {
                    avatar(&m.sender_name, sender_avatar, px(32.))
                })
                .child(
                    div()
                        .max_w(gpui::relative(0.75))
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .when(own, |d| d.items_end())
                        .when(!own && !grouped, |d| {
                            d.child(div().text_xs().pb_0p5().child(sender_name_el(view, m, t)))
                        })
                        .child(
                            div()
                                .max_w_full()
                                .min_w_0()
                                .px_3()
                                .py_2()
                                .rounded_xl()
                                .bg(if own { t.bubble_own } else { t.bubble_other })
                                .child(extras),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .pt_0p5()
                                .text_xs()
                                .text_color(t.text_faint)
                                .children(shield)
                                .children(status)
                                .child(time)
                                .when(m.edited, |d| d.child(t!("（編集済み）", "(edited)"))),
                        ),
                )
                .children(receipts)
        }
        MessageLayout::Modern => base
            .when(!grouped, |d| d.pt_2())
            .pb_0p5()
            .flex()
            .items_start()
            .gap_3()
            .child(if grouped {
                div()
                    .w(px(36.))
                    .flex_none()
                    .pt_0p5()
                    .text_xs()
                    .text_color(t.text_faint)
                    .invisible()
                    .group_hover("msg", |s| s.visible())
                    .child(time.clone())
                    .into_any_element()
            } else {
                avatar(&m.sender_name, sender_avatar, px(36.))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .when(!grouped, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_2()
                                .child(sender_name_el(view, m, t))
                                .child(
                                    div().text_xs().text_color(t.text_faint).child(time.clone()),
                                ),
                        )
                    })
                    .child(extras)
                    .when(m.edited, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint)
                                .child(t!("（編集済み）", "(edited)")),
                        )
                    }),
            )
            .children(shield)
            .children(status)
            .children(receipts),
    };
    el.child(toolbar).into_any_element()
}

fn message_toolbar(
    view: &Entity<AppView>,
    this: &AppView,
    m: &MessageItem,
    room_id: &str,
    t: &Theme,
) -> impl IntoElement + use<> {
    let can_act = m.event_id.is_some();
    let own = m.is_own;
    // 吹き出し表示で自分のメッセージは右寄せなので、ツールバーが本文に被らないよう上へ逃がす
    let bubble_own = own && this.settings.appearance.layout == MessageLayout::Bubble;
    let wrap = div()
        .id(SharedString::from(format!("toolbar-{}", m.id)))
        .absolute()
        .top(if bubble_own { px(0.) } else { px(-14.) })
        .right(px(16.))
        .w(px(280.))
        .h(px(44.))
        .flex()
        .justify_end()
        .items_start()
        .occlude()
        .when(this.hovered_msg.as_deref() != Some(m.id.as_str()), |d| {
            d.hidden()
        })
        .on_hover({
            let (v, id) = (view.clone(), m.id.clone());
            move |hovered, _, cx| {
                if *hovered {
                    let id = id.clone();
                    v.update(cx, |this, cx| this.hover_msg(Some(id), true, cx));
                }
            }
        });
    let mut bar = div()
        .flex()
        .gap_0p5()
        .p_0p5()
        .rounded_lg()
        .bg(t.surface)
        .border_1()
        .border_color(t.border)
        .shadow_md();
    if can_act {
        let (v, rid, iid, eid) = (
            view.clone(),
            room_id.to_string(),
            m.id.clone(),
            m.event_id.clone(),
        );
        bar = bar.child(
            icon_button(
                SharedString::from(format!("react-{}", m.id)),
                Icon::Smile,
                t!("リアクション", "Reactions"),
                t,
            )
            .on_click(move |_, window, cx| {
                let modal = Modal::EmojiPicker {
                    room_id: rid.clone(),
                    item_id: iid.clone(),
                    event_id: eid.clone(),
                };
                v.update(cx, |this, cx| this.open_modal(modal, window, cx));
            }),
        );
        let (v, item) = (view.clone(), m.clone());
        bar = bar.child(
            icon_button(
                SharedString::from(format!("reply-{}", m.id)),
                Icon::Reply,
                t!("返信", "Reply"),
                t,
            )
            .on_click(move |_, window, cx| {
                let item = item.clone();
                v.update(cx, |this, cx| {
                    this.editing = None;
                    this.reply_to = Some(item);
                    this.inputs.composer.update(cx, |i, cx| i.focus(window, cx));
                    cx.notify();
                });
            }),
        );
    }
    if own && m.editable {
        let (v, item) = (view.clone(), m.clone());
        bar = bar.child(
            icon_button(
                SharedString::from(format!("edit-{}", m.id)),
                Icon::Edit,
                t!("編集", "Edit"),
                t,
            )
            .on_click(move |_, window, cx| {
                let item = item.clone();
                v.update(cx, |this, cx| this.begin_edit(item, window, cx));
            }),
        );
    }
    if own && m.body != MessageBody::Redacted {
        let (v, rid, iid, eid) = (
            view.clone(),
            room_id.to_string(),
            m.id.clone(),
            m.event_id.clone(),
        );
        bar = bar.child(
            icon_button(
                SharedString::from(format!("del-{}", m.id)),
                Icon::Trash,
                t!("削除", "Delete"),
                t,
            )
            .on_click(move |_, window, cx| {
                let modal = Modal::ConfirmRedact {
                    room_id: rid.clone(),
                    item_id: iid.clone(),
                    event_id: eid.clone(),
                };
                v.update(cx, |this, cx| this.open_modal(modal, window, cx));
            }),
        );
    }
    let _ = this;
    let (v, rid, item) = (view.clone(), room_id.to_string(), m.clone());
    bar = bar.child(
        icon_button(
            SharedString::from(format!("more-{}", m.id)),
            Icon::More,
            t!("その他", "More"),
            t,
        )
        .on_click(move |ev, _, cx| {
            let kind = MenuKind::Message {
                room_id: rid.clone(),
                item: Box::new(item.clone()),
            };
            let pos = ev.position();
            v.update(cx, |this, cx| {
                this.menu = Some(OpenMenu {
                    kind,
                    position: pos,
                });
                cx.notify();
            });
        }),
    );
    wrap.child(bar)
}

fn failed_row(
    view: &Entity<AppView>,
    m: &MessageItem,
    room_id: &str,
    t: &Theme,
) -> impl IntoElement + use<> {
    let (v1, r1, i1) = (view.clone(), room_id.to_string(), m.id.clone());
    let (v2, r2, i2) = (view.clone(), room_id.to_string(), m.id.clone());
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_xs()
        .text_color(t.danger)
        .child(icon(Icon::Alert, px(14.), t.danger))
        .child(t!("送信できませんでした", "Failed to send"))
        .child(
            div()
                .id(SharedString::from(format!("retry-{}", m.id)))
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded_md()
                .cursor_pointer()
                .text_color(t.text)
                .bg(t.surface)
                .hover(|s| s.bg(t.hover))
                .on_click(move |_, _, cx| {
                    v1.read(cx).core.send(Command::RetrySend {
                        room_id: r1.clone(),
                        item_id: i1.clone(),
                    })
                })
                .child(icon(Icon::Retry, px(12.), t.text))
                .child(t!("再送", "Retry")),
        )
        .child(
            div()
                .id(SharedString::from(format!("discard-{}", m.id)))
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded_md()
                .cursor_pointer()
                .text_color(t.text)
                .bg(t.surface)
                .hover(|s| s.bg(t.hover))
                .on_click(move |_, _, cx| {
                    v2.read(cx).core.send(Command::DiscardSend {
                        room_id: r2.clone(),
                        item_id: i2.clone(),
                    })
                })
                .child(icon(Icon::Trash, px(12.), t.text))
                .child(t!("破棄", "Discard")),
        )
}

fn reply_quote(
    view: &Entity<AppView>,
    room_id: &str,
    r: &ReplyPreview,
    t: &Theme,
) -> impl IntoElement + use<> {
    let v = view.clone();
    let (rid, eid) = (room_id.to_string(), r.event_id.clone());
    div()
        .id(SharedString::from(format!("reply-{eid}")))
        .flex()
        .flex_col()
        .pl_2()
        .py_0p5()
        .border_l_2()
        .border_color(t.accent)
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .on_click(move |_, _, cx| {
            v.update(cx, |this, cx| this.jump_to_event(&rid, &eid, cx));
        })
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.accent)
                .child(r.sender.clone().unwrap_or_default()),
        )
        .child(
            div().text_xs().text_color(t.text_muted).truncate().child(
                r.body
                    .clone()
                    .unwrap_or_else(|| t!("（読み込み中）", "(loading)").into())
                    .replace('\n', " "),
            ),
        )
}

fn render_reactions(
    view: &Entity<AppView>,
    m: &MessageItem,
    room_id: &str,
    t: &Theme,
) -> impl IntoElement + use<> {
    let mut row = div().flex().flex_wrap().gap_1();
    if m.reactions.is_empty() {
        return row;
    }
    for (i, r) in m.reactions.iter().enumerate() {
        let (v, rid, iid, eid, key) = (
            view.clone(),
            room_id.to_string(),
            m.id.clone(),
            m.event_id.clone(),
            r.key.clone(),
        );
        row = row.child(
            div()
                .id(SharedString::from(format!("rx-{}-{i}", m.id)))
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded_full()
                .border_1()
                .text_sm()
                .cursor_pointer()
                .border_color(if r.reacted_by_me { t.accent } else { t.border })
                .bg(if r.reacted_by_me {
                    t.accent.opacity(0.15)
                } else {
                    t.surface
                })
                .hover(|s| s.border_color(t.accent))
                .tooltip(tooltip(r.senders.join(", ")))
                .on_click(move |_, _, cx| {
                    v.read(cx).core.send(Command::ToggleReaction {
                        room_id: rid.clone(),
                        item_id: iid.clone(),
                        event_id: eid.clone(),
                        key: key.clone(),
                    })
                })
                .child(r.key.clone())
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_muted)
                        .child(r.count.to_string()),
                ),
        );
    }
    let (v, rid, iid, eid) = (
        view.clone(),
        room_id.to_string(),
        m.id.clone(),
        m.event_id.clone(),
    );
    row.child(
        div()
            .id(SharedString::from(format!("rx-add-{}", m.id)))
            .flex()
            .items_center()
            .px_1p5()
            .rounded_full()
            .border_1()
            .border_color(t.border)
            .cursor_pointer()
            .hover(|s| s.border_color(t.accent))
            .tooltip(tooltip(t!("リアクションを追加", "Add reaction")))
            .on_click(move |_, window, cx| {
                let modal = Modal::EmojiPicker {
                    room_id: rid.clone(),
                    item_id: iid.clone(),
                    event_id: eid.clone(),
                };
                v.update(cx, |this, cx| this.open_modal(modal, window, cx));
            })
            .child(icon(Icon::Smile, px(14.), t.text_muted)),
    )
}

fn link_card(view: &Entity<AppView>, p: &LinkPreview, t: &Theme) -> impl IntoElement + use<> {
    let v = view.clone();
    let url = p.url.clone();
    div()
        .id(SharedString::from(format!("lp-{}", p.url)))
        .max_w(px(420.))
        .flex()
        .flex_col()
        .gap_0p5()
        .p_2()
        .rounded_md()
        .border_l_2()
        .border_color(t.accent)
        .bg(t.surface)
        .cursor_pointer()
        .on_click(move |_, window, cx| v.update(cx, |this, cx| this.open_link(&url, window, cx)))
        .when_some(p.site_name.clone(), |d, s| {
            d.child(div().text_xs().text_color(t.text_muted).child(s))
        })
        .when_some(p.title.clone(), |d, s| {
            d.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.link)
                    .child(s),
            )
        })
        .when_some(p.description.clone(), |d, s| {
            d.child(
                div()
                    .text_xs()
                    .text_color(t.text_muted)
                    .line_clamp(3)
                    .child(s),
            )
        })
}

fn render_body(
    view: &Entity<AppView>,
    this: &AppView,
    m: &MessageItem,
    room_id: &str,
    t: &Theme,
) -> AnyElement {
    let max = this.settings.appearance.image_size.max_px();
    match &m.body {
        MessageBody::Text {
            rich,
            emote,
            notice,
        } => {
            let el = render_rich(view, this, rich, &m.id, t);
            div()
                .when(*notice, |d| d.text_color(t.text_muted))
                .when(*emote, |d| {
                    d.flex().gap_1().child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("* {}", m.sender_name)),
                    )
                })
                .child(el)
                .into_any_element()
        }
        MessageBody::Image {
            caption,
            media,
            thumbnail,
            width,
            height,
            ..
        } => {
            let src = thumbnail.clone().unwrap_or_else(|| media.clone());
            let (w, h) = fit(*width, *height, max);
            let state = this
                .media
                .get(&crate::media::key(&src, Some((800, 600))))
                .cloned();
            let (v, md, name) = (view.clone(), media.clone(), caption.clone());
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .id(SharedString::from(format!("img-{}", m.id)))
                        .w(px(w))
                        .h(px(h))
                        .rounded_lg()
                        .overflow_hidden()
                        .bg(t.surface)
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            let modal = Modal::ImageView {
                                media: md.clone(),
                                name: name.clone(),
                            };
                            v.update(cx, |this, cx| {
                                this.request_media(md.clone(), None);
                                this.open_modal(modal, window, cx)
                            });
                        })
                        .child(media_element(state, t)),
                )
                .when(!caption.is_empty() && !looks_like_filename(caption), |d| {
                    d.child(div().text_sm().child(caption.clone()))
                })
                .into_any_element()
        }
        MessageBody::Sticker { body, media } => {
            let state = this
                .media
                .get(&crate::media::key(media, Some((800, 600))))
                .cloned();
            div()
                .id(SharedString::from(format!("sticker-{}", m.id)))
                .size(px(160.))
                .tooltip(tooltip(body))
                .child(media_element(state, t))
                .into_any_element()
        }
        MessageBody::Video {
            caption,
            media,
            thumbnail,
        } => {
            let state = thumbnail.as_ref().and_then(|th| {
                this.media
                    .get(&crate::media::key(th, Some((800, 600))))
                    .cloned()
            });
            // その場再生中ならフレームを出す。クリックで再生/一時停止、右上の拡大でモーダル
            let inline = this
                .inline_video
                .as_ref()
                .is_some_and(|(id, _, _)| *id == m.id);
            let (frame, playing) = if inline {
                match &this.video {
                    Some(v) => (v.frame.clone(), v.playing),
                    None => (None, false),
                }
            } else {
                (None, false)
            };
            let body: AnyElement = match frame {
                Some(r) => img(ImageSource::Render(r))
                    .w(px(max))
                    .h(px(max * 9. / 16.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                None => media_element(state.or(Some(MediaState::Failed)), t),
            };
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .id(SharedString::from(format!("video-{}", m.id)))
                        .relative()
                        .w(px(max))
                        .h(px(max * 9. / 16.))
                        .rounded_lg()
                        .overflow_hidden()
                        .bg(t.surface)
                        .cursor_pointer()
                        .on_click({
                            let (v, md, name, id) = (
                                view.clone(),
                                media.clone(),
                                caption.clone(),
                                m.id.clone(),
                            );
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.toggle_inline_video(id.clone(), md.clone(), name.clone(), cx)
                                });
                            }
                        })
                        .child(body)
                        .when(!playing, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .size(px(56.))
                                            .rounded_full()
                                            .bg(gpui::black().opacity(0.45))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icon(Icon::Play, px(28.), gpui::white())),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("video-expand-{}", m.id)))
                                .absolute()
                                .top(px(6.))
                                .right(px(6.))
                                .size(px(32.))
                                .rounded_full()
                                .bg(gpui::black().opacity(0.45))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .tooltip(tooltip(t!("大きく表示", "Open large")))
                                .on_click({
                                    let (v, md, name) =
                                        (view.clone(), media.clone(), caption.clone());
                                    move |_, window, cx| {
                                        cx.stop_propagation();
                                        let modal = Modal::VideoView {
                                            media: md.clone(),
                                            name: name.clone(),
                                        };
                                        v.update(cx, |this, cx| {
                                            this.open_modal(modal, window, cx)
                                        });
                                    }
                                })
                                .child(icon(Icon::Maximize, px(16.), gpui::white())),
                        ),
                )
                .when(!caption.is_empty() && !looks_like_filename(caption), |d| {
                    d.child(div().text_sm().child(caption.clone()))
                })
                .into_any_element()
        }
        MessageBody::Audio { caption, media } => {
            let (v, md, name) = (view.clone(), media.clone(), caption.clone());
            file_card(view, &m.id, caption, None, t, move |cx| {
                v.update(cx, |this, cx| this.save_media(md.clone(), name.clone(), cx))
            })
            .into_any_element()
        }
        MessageBody::File {
            filename,
            media,
            size,
            ..
        } => {
            let (v, md, name) = (view.clone(), media.clone(), filename.clone());
            file_card(view, &m.id, filename, *size, t, move |cx| {
                v.update(cx, |this, cx| this.save_media(md.clone(), name.clone(), cx))
            })
            .into_any_element()
        }
        MessageBody::Redacted => div()
            .flex()
            .items_center()
            .gap_1p5()
            .text_sm()
            .italic()
            .text_color(t.text_faint)
            .child(icon(Icon::Trash, px(14.), t.text_faint))
            .child(t!("メッセージは削除されました", "Message deleted"))
            .into_any_element(),
        MessageBody::UnableToDecrypt => {
            let v = view.clone();
            let _ = room_id;
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(t.text_muted)
                .child(icon(Icon::Lock, px(14.), t.warning))
                .child(t!(
                    "このメッセージを復号できません（鍵がありません）",
                    "Unable to decrypt this message (missing key)"
                ))
                .child(
                    div()
                        .id(SharedString::from(format!("utd-{}", m.id)))
                        .px_2()
                        .rounded_md()
                        .text_color(t.accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .on_click(move |_, window, cx| {
                            v.update(cx, |this, cx| this.open_modal(Modal::Recover, window, cx))
                        })
                        .child(t!("鍵を復元", "Restore keys")),
                )
                .into_any_element()
        }
        MessageBody::Poll { question } => div()
            .text_sm()
            .text_color(t.text_muted)
            .child(tf!(
                "投票: {question}（このアプリでは未対応です）",
                "Poll: {question} (not supported in this app)"
            ))
            .into_any_element(),
        MessageBody::Other(s) => div()
            .text_sm()
            .text_color(t.text_muted)
            .child(s.clone())
            .into_any_element(),
    }
}

fn looks_like_filename(s: &str) -> bool {
    // スペース入りのファイル名（スクリーンショット 2026-12-19 ....png 等）も含める
    s.rsplit_once('.').is_some_and(|(_, ext)| {
        !ext.contains(' ')
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "mp4" | "mov" | "webm"
                    | "mp3" | "wav" | "ogg" | "m4a" | "pdf" | "zip" | "txt" | "md"
            )
    })
}

fn fit(w: Option<u32>, h: Option<u32>, max: f32) -> (f32, f32) {
    match (w, h) {
        (Some(w), Some(h)) if w > 0 && h > 0 => {
            let scale = (max / w as f32).min(max / h as f32).min(1.0);
            ((w as f32 * scale).max(48.), (h as f32 * scale).max(48.))
        }
        _ => (max, max * 0.75),
    }
}

fn media_element(state: Option<MediaState>, t: &Theme) -> AnyElement {
    match state {
        Some(MediaState::Ready(r)) => img(ImageSource::Render(r))
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        Some(MediaState::Animated(i)) => img(ImageSource::Image(i))
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        Some(MediaState::Failed) => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(icon(Icon::Image, px(32.), t.text_faint))
            .into_any_element(),
        _ => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(t.text_faint)
            .child(t!("読み込み中…", "Loading…"))
            .into_any_element(),
    }
}

fn file_card<F: Fn(&mut App) + 'static>(
    _view: &Entity<AppView>,
    id: &str,
    name: &str,
    size: Option<u64>,
    t: &Theme,
    on_save: F,
) -> impl IntoElement + use<F> {
    div()
        .flex()
        .items_center()
        .gap_3()
        .max_w(px(380.))
        .p_2()
        .rounded_lg()
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
        .child(
            div()
                .size(px(36.))
                .rounded_md()
                .bg(t.selected)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::File, px(20.), t.text_muted)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().truncate().child(name.to_string()))
                .when_some(size, |d, s| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(t.text_muted)
                            .child(widgets::format_size(s)),
                    )
                }),
        )
        .child(
            icon_button(
                SharedString::from(format!("save-{id}")),
                Icon::Download,
                t!("保存", "Save"),
                t,
            )
            .on_click(move |_, _, cx| on_save(cx)),
        )
}

/// リッチテキストを描画する（リンクは安全なスキームのみクリック可）
pub fn render_rich(
    view: &Entity<AppView>,
    this: &AppView,
    rich: &RichText,
    id: &str,
    t: &Theme,
) -> AnyElement {
    let mut col = div().min_w_0().max_w_full().flex().flex_col().gap_1();
    for (bi, block) in rich.blocks.iter().enumerate() {
        let mut text = String::new();
        let mut highlights = Vec::new();
        let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for span in &block.spans {
            let start = text.len();
            text.push_str(&span.text);
            let range = start..text.len();
            if range.is_empty() {
                continue;
            }
            let mut hs = gpui::HighlightStyle::default();
            if span.style.bold {
                hs.font_weight = Some(FontWeight::BOLD);
            }
            if span.style.italic {
                hs.font_style = Some(gpui::FontStyle::Italic);
            }
            let is_mention = span
                .link
                .as_deref()
                .is_some_and(|l| l.contains("matrix.to/#/@") || l.starts_with("matrix:u/"));
            if span.style.underline || (span.link.is_some() && !is_mention) {
                hs.underline = Some(gpui::UnderlineStyle {
                    thickness: px(1.),
                    color: None,
                    wavy: false,
                });
            }
            if span.style.strike {
                hs.strikethrough = Some(gpui::StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                });
            }
            if span.style.code {
                hs.background_color = Some(t.code_bg);
            }
            if let Some(l) = &span.link {
                // ユーザーメンションはピル風に背景を付ける
                if l.contains("matrix.to/#/@") || l.starts_with("matrix:u/") {
                    hs.background_color = Some(t.accent.opacity(0.3));
                    hs.color = Some(t.accent);
                    hs.font_weight = Some(FontWeight::SEMIBOLD);
                } else {
                    hs.color = Some(t.link);
                }
                links.push((range.clone(), l.clone()));
            }
            highlights.push((range, hs));
        }
        // 範囲選択のハイライト
        let sel_range = this
            .text_selection
            .as_ref()
            .filter(|sel| sel.msg_id == id && sel.block == bi)
            .map(|sel| sel.range())
            .filter(|r| !r.is_empty());
        if let Some(r) = &sel_range {
            // 重なったハイライトは描画されないので、既存範囲を分割して上書きする
            let sel_hs = gpui::HighlightStyle {
                color: Some(t.on_accent),
                background_color: Some(t.selection),
                underline: Some(gpui::UnderlineStyle {
                    thickness: px(2.),
                    color: Some(t.selection),
                    wavy: false,
                }),
                ..Default::default()
            };
            let mut split = Vec::new();
            for (range, hs) in highlights.drain(..) {
                if range.end <= r.start || range.start >= r.end {
                    split.push((range, hs));
                    continue;
                }
                if range.start < r.start {
                    split.push((range.start..r.start, hs.clone()));
                }
                split.push((range.start.max(r.start)..range.end.min(r.end), sel_hs.clone()));
                if range.end > r.end {
                    split.push((r.end..range.end, hs));
                }
            }
            highlights = split;
        }
        let styled = StyledText::new(SharedString::from(text.clone())).with_highlights(highlights);
        let layout = styled.layout().clone();
        let ranges: Vec<_> = links.iter().map(|(r, _)| r.clone()).collect();
        let urls: Vec<String> = links.into_iter().map(|(_, u)| u).collect();
        let v = view.clone();
        let interactive = InteractiveText::new(SharedString::from(format!("rt-{id}-{bi}")), styled)
            .on_click(ranges, move |ix, window, cx| {
                if let Some(u) = urls.get(ix).cloned() {
                    v.update(cx, |this, cx| this.open_link(&u, window, cx));
                }
            });
        let interactive = {
            let (v_down, v_move, v_up) = (view.clone(), view.clone(), view.clone());
            let (mid_down, mid_move) = (id.to_string(), id.to_string());
            let text_down = text.clone();
            let (layout_down, layout_move) = (layout.clone(), layout.clone());
            div()
                .id(SharedString::from(format!("sel-{id}-{bi}")))
                .cursor_text()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    move |ev: &gpui::MouseDownEvent, _, cx| {
                        let ix = layout_down
                            .index_for_position(ev.position)
                            .unwrap_or_else(|e| e);
                        let (mid, txt) = (mid_down.clone(), text_down.clone());
                        v_down.update(cx, |this, cx| {
                            this.text_selection = Some(crate::app::TextSelection {
                                msg_id: mid,
                                block: bi,
                                anchor: ix,
                                head: ix,
                                text: txt,
                            });
                            this.selecting_text = true;
                            cx.notify();
                        });
                    },
                )
                .on_mouse_move(move |ev: &gpui::MouseMoveEvent, _, cx| {
                    if ev.pressed_button != Some(gpui::MouseButton::Left) {
                        return;
                    }
                    let ix = layout_move
                        .index_for_position(ev.position)
                        .unwrap_or_else(|e| e);
                    let mid = mid_move.clone();
                    v_move.update(cx, |this, cx| {
                        if this.selecting_text {
                            if let Some(sel) = &mut this.text_selection {
                                if sel.msg_id == mid && sel.block == bi && sel.head != ix {
                                    sel.head = ix;
                                    cx.notify();
                                }
                            }
                        }
                    });
                })
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    move |_: &gpui::MouseUpEvent, _, cx| {
                        v_up.update(cx, |this, cx| {
                            this.selecting_text = false;
                            // クリックだけ（範囲なし）なら解除
                            if this
                                .text_selection
                                .as_ref()
                                .is_some_and(|sel| sel.range().is_empty())
                            {
                                this.text_selection = None;
                            }
                            cx.notify();
                        });
                    },
                )
                .child(interactive)
        };
        let el = match &block.kind {
            BlockKind::Paragraph => div().child(interactive),
            BlockKind::Heading(level) => div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(match level {
                    1 => 20.,
                    2 => 18.,
                    _ => 16.,
                }))
                .child(interactive),
            BlockKind::Code { language } => {
                // Element のように1つの箱に行番号付き・色分けして出す
                let mut code = div()
                    .flex()
                    .flex_col()
                    .p_2()
                    .rounded_md()
                    .bg(t.code_bg)
                    .font_family(crate::theme::mono_font_family())
                    .text_sm();
                if let Some(lang) = language {
                    code = code.child(
                        div()
                            .text_xs()
                            .text_color(t.text_faint)
                            .pb_1()
                            .child(lang.clone()),
                    );
                }
                for (i, tokens) in highlight_code(&text, language.as_deref())
                    .into_iter()
                    .enumerate()
                {
                    let mut line_text = String::new();
                    let mut highlights = Vec::new();
                    for (tok, kind) in tokens {
                        let start = line_text.len();
                        line_text.push_str(&tok);
                        let mut hs = gpui::HighlightStyle::default();
                        hs.color = Some(match kind {
                            CodeToken::Keyword => gpui::hsla(0.75, 0.65, 0.55, 1.),
                            CodeToken::Type => gpui::hsla(0.5, 0.75, 0.38, 1.),
                            CodeToken::Function => gpui::hsla(0.6, 0.8, 0.5, 1.),
                            CodeToken::Variable => gpui::hsla(0.07, 0.75, 0.45, 1.),
                            CodeToken::String => gpui::hsla(0.33, 0.55, 0.38, 1.),
                            CodeToken::Number => gpui::hsla(0.03, 0.8, 0.5, 1.),
                            CodeToken::Comment => t.text_faint,
                            CodeToken::Plain => t.text,
                        });
                        if kind == CodeToken::Keyword {
                            hs.font_weight = Some(FontWeight::SEMIBOLD);
                        }
                        if kind == CodeToken::Comment {
                            hs.font_style = Some(gpui::FontStyle::Italic);
                        }
                        highlights.push((start..line_text.len(), hs));
                    }
                    let styled =
                        StyledText::new(SharedString::from(line_text)).with_highlights(highlights);
                    code = code.child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(24.))
                                    .flex_none()
                                    .text_color(t.text_faint)
                                    .child(format!("{}", i + 1)),
                            )
                            .child(div().flex_1().min_w_0().child(styled)),
                    );
                }
                code
            }
            BlockKind::Quote => div()
                .pl_3()
                .border_l_2()
                .border_color(t.border)
                .text_color(t.text_muted)
                .child(interactive),
            BlockKind::ListItem { ordered, depth } => div()
                .flex()
                .gap_2()
                .pl(px(12. * (*depth as f32 + 1.)))
                .child(
                    div()
                        .flex_none()
                        .text_color(t.text_muted)
                        .child(match ordered {
                            Some(n) => format!("{n}."),
                            None => "•".into(),
                        }),
                )
                .child(div().flex_1().min_w_0().child(interactive)),
            BlockKind::Rule => div().h(px(1.)).bg(t.border).my_1(),
        };
        col = col.child(el);
    }
    col.into_any_element()
}
