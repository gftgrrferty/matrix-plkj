//! 通話画面。
//! - 上のバー右上：電話（チャット画面に戻る）・チャット・情報
//! - 下部中央：マイク▼・カメラ▼・画面共有・リアクション・退出
//! - 左下：三点メニュー
//! - 右下：スポットライト／グリッド切り替え

use plkj_i18n::{t, tf};
use std::sync::Arc;

use gpui::{
    AnyElement, Context, FontWeight, ImageSource, IntoElement, ObjectFit, RenderImage,
    SharedString, Window, div, img, prelude::*, px,
};
use plkj_call::{CallCommand, CallPhase, ParticipantView};

use crate::{
    app::{AppView, CallSide, MenuKind, OpenMenu},
    icons::Icon,
    theme::Theme,
    widgets::{avatar, icon, tooltip},
};

struct Tile {
    key: String,
    name: String,
    /// アバター色・頭文字に使う表示名（「（自分）」などの付記なし）
    plain_name: String,
    user_id: String,
    frame: Option<Arc<RenderImage>>,
    is_screen: bool,
    speaking: bool,
    muted: bool,
    hand: bool,
    connected: bool,
    is_local: bool,
}

impl AppView {
    fn call_tiles(&self) -> Vec<Tile> {
        let room = self.call_ui.room_id.clone().unwrap_or_default();
        let mut tiles = Vec::new();
        for p in &self.call_ui.participants {
            let plain_name = self.display_name_in_room(&room, &p.user_id);
            let name = if p.is_local {
                tf!("{}（自分）", "{} (you)", plain_name)
            } else {
                plain_name.clone()
            };
            let base = |key: String, frame: Option<Arc<RenderImage>>, is_screen: bool| Tile {
                key,
                name: if is_screen {
                    tf!("{name} の画面", "{name}'s screen")
                } else {
                    name.clone()
                },
                plain_name: plain_name.clone(),
                user_id: p.user_id.clone(),
                frame,
                is_screen,
                speaking: p.speaking && !is_screen,
                muted: p.audio_muted,
                hand: p.hand_raised && !is_screen,
                connected: p.connected,
                is_local: p.is_local,
            };
            let cam = p
                .camera
                .as_ref()
                .and_then(|k| self.call_ui.frames.get(k).cloned());
            tiles.push(base(participant_key(p), cam, false));
            if let Some(sk) = &p.screen {
                tiles.push(base(
                    format!("{}#screen", participant_key(p)),
                    self.call_ui.frames.get(sk).cloned(),
                    true,
                ));
            }
        }
        tiles
    }

    pub fn render_call(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.global::<Theme>().clone();
        let room_id = self.call_ui.room_id.clone().unwrap_or_default();
        let room_name = self
            .rooms
            .iter()
            .find(|r| r.room_id == room_id)
            .map(|r| r.name.clone())
            .unwrap_or_default();
        let status = match &self.call_ui.phase {
            CallPhase::Connecting => t!("接続中…", "Connecting…").to_string(),
            CallPhase::Reconnecting => t!("再接続中…", "Reconnecting…").to_string(),
            CallPhase::Connected => self
                .call_ui
                .joined_at
                .map(|j| {
                    let s = j.elapsed().as_secs();
                    format!("{:02}:{:02}", s / 60, s % 60)
                })
                .unwrap_or_default(),
            _ => String::new(),
        };
        let tiles = self.call_tiles();
        let stage = if self.call_ui.grid {
            self.render_grid(tiles, &t, cx)
        } else {
            self.render_spotlight(tiles, &t, cx)
        };
        let side = self.call_ui.side;
        // 経過時間表示のために毎秒再描画
        if self.call_ui.phase == CallPhase::Connected {
            window.request_animation_frame();
        }

        let top = div()
            .h(px(56.))
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .child(icon(Icon::Phone, px(18.), t.accent))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(gpui::white())
                            .truncate()
                            .child(room_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(gpui::rgb(0x9ba3af))
                            .child(status),
                    ),
            )
            .child(
                call_top_button(
                    "call-top-phone",
                    Icon::Phone,
                    t!(
                        "チャット画面に戻る（通話は続きます）",
                        "Back to chat (the call continues)"
                    ),
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.call_ui.minimized = true;
                    if let Some(r) = this.call_ui.room_id.clone() {
                        this.select_room(r, window, cx);
                    }
                    cx.notify();
                })),
            )
            .child(
                call_top_button(
                    "call-top-chat",
                    Icon::Chat,
                    t!("チャット", "Chat"),
                    side == Some(CallSide::Chat),
                    &t,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.call_ui.side = if this.call_ui.side == Some(CallSide::Chat) {
                        None
                    } else {
                        Some(CallSide::Chat)
                    };
                    if this.call_ui.side.is_some()
                        && let Some(r) = this.call_ui.room_id.clone()
                        && this.selected_room.as_deref() != Some(r.as_str())
                    {
                        this.select_room(r, window, cx);
                        this.call_ui.minimized = false;
                    }
                    cx.notify();
                })),
            )
            .child(
                call_top_button(
                    "call-top-info",
                    Icon::Info,
                    t!("部屋の情報", "Room info"),
                    side == Some(CallSide::Info),
                    &t,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.call_ui.side = if this.call_ui.side == Some(CallSide::Info) {
                        None
                    } else {
                        Some(CallSide::Info)
                    };
                    if this.call_ui.side.is_some()
                        && let Some(r) = this.call_ui.room_id.clone()
                        && this.selected_room.as_deref() != Some(r.as_str())
                    {
                        this.select_room(r, window, cx);
                        this.call_ui.minimized = false;
                    }
                    cx.notify();
                })),
            );

        let local = self.call_ui.local.clone();
        let mic_on = local.transmitting() || (local.push_to_talk && !local.deafened);
        let controls = div()
            .h(px(80.))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            // 左下：三点
            .child(div().w(px(120.)).child(
                round_button("call-more", Icon::More, t!("その他", "More"), false, &t).on_click(
                    cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                        this.menu = Some(OpenMenu {
                            kind: MenuKind::CallMore,
                            position: ev.position(),
                        });
                        cx.notify();
                    }),
                ),
            ))
            // 下部中央
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(split_button(
                        "mic",
                        if mic_on { Icon::Mic } else { Icon::MicOff },
                        if local.push_to_talk {
                            t!(
                                "プッシュトゥトーク中（キーを押している間だけ送信）",
                                "Push to talk (sending only while the key is held)"
                            )
                        } else if mic_on {
                            t!("マイクをミュート", "Mute microphone")
                        } else {
                            t!("マイクのミュートを解除", "Unmute microphone")
                        },
                        !mic_on,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.call_cmd(CallCommand::ToggleMic);
                            cx.notify();
                        }),
                        cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                            this.call_cmd(CallCommand::RefreshDevices);
                            this.menu = Some(OpenMenu {
                                kind: MenuKind::CallMic,
                                position: ev.position(),
                            });
                            cx.notify();
                        }),
                    ))
                    .child(split_button(
                        "camera",
                        if local.camera_on {
                            Icon::Video
                        } else {
                            Icon::VideoOff
                        },
                        if local.camera_on {
                            t!("カメラをオフ", "Turn off camera")
                        } else {
                            t!("カメラをオン", "Turn on camera")
                        },
                        !local.camera_on,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.call_cmd(CallCommand::ToggleCamera);
                            cx.notify();
                        }),
                        cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                            this.call_cmd(CallCommand::RefreshDevices);
                            this.menu = Some(OpenMenu {
                                kind: MenuKind::CallCamera,
                                position: ev.position(),
                            });
                            cx.notify();
                        }),
                    ))
                    .child(
                        round_button(
                            "call-screen",
                            if local.screen_on {
                                Icon::ScreenShareOff
                            } else {
                                Icon::ScreenShare
                            },
                            if local.screen_on {
                                t!("画面共有を停止", "Stop sharing screen")
                            } else {
                                t!("画面を共有", "Share screen")
                            },
                            local.screen_on,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.call_ui.local.screen_on {
                                this.call_cmd(CallCommand::SetScreenShare {
                                    on: false,
                                    source: None,
                                });
                            } else {
                                this.call_cmd(CallCommand::ListScreenSources);
                                this.open_modal(crate::app::Modal::ScreenPicker, window, cx);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        round_button(
                            "call-react",
                            if local.hand_raised {
                                Icon::Hand
                            } else {
                                Icon::Smile
                            },
                            t!("リアクション", "Reactions"),
                            local.hand_raised,
                            &t,
                        )
                        .on_click(cx.listener(
                            |this, ev: &gpui::ClickEvent, _, cx| {
                                this.menu = Some(OpenMenu {
                                    kind: MenuKind::CallReactions,
                                    position: ev.position(),
                                });
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .id("call-leave")
                            .h(px(48.))
                            .px_5()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(t.danger)
                            .hover(|s| s.opacity(0.85))
                            .tooltip(tooltip(t!("退出", "Leave")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.call_cmd(CallCommand::Leave);
                                cx.notify();
                            }))
                            .child(icon(Icon::PhoneOff, px(24.), gpui::white().into())),
                    ),
            )
            // 右下：スポットライト／グリッド
            .child(
                div().w(px(120.)).flex().justify_end().child(
                    round_button(
                        "call-layout",
                        if self.call_ui.grid {
                            Icon::Spotlight
                        } else {
                            Icon::Grid
                        },
                        if self.call_ui.grid {
                            t!("スポットライト表示に切り替え", "Switch to spotlight view")
                        } else {
                            t!("グリッド表示に切り替え", "Switch to grid view")
                        },
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.call_ui.grid = !this.call_ui.grid;
                        cx.notify();
                    })),
                ),
            );

        let reactions = {
            let mut col = div()
                .absolute()
                .left(px(24.))
                .bottom(px(96.))
                .flex()
                .flex_col()
                .gap_1();
            for (user, emoji, _) in self.call_ui.reactions.iter().rev().take(6) {
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .bg(gpui::rgba(0x000000aa))
                        .text_color(gpui::white())
                        .child(div().text_xl().child(emoji.clone()))
                        .child(
                            div()
                                .text_sm()
                                .child(self.display_name_in_room(&room_id, user)),
                        ),
                );
            }
            col
        };

        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .child(top)
            .child(div().flex_1().min_h_0().px_4().child(stage))
            .child(controls)
            .child(reactions);

        let side_panel = match side {
            Some(CallSide::Chat) => {
                let room = self.rooms.iter().find(|r| r.room_id == room_id).cloned();
                room.map(|room| {
                    let tt = t.clone();
                    div()
                        .w(px(360.))
                        .h_full()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .bg(tt.bg)
                        .border_l_1()
                        .border_color(tt.border)
                        .child(
                            div()
                                .h(px(56.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .px_4()
                                .border_b_1()
                                .border_color(tt.border)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t!("チャット", "Chat")),
                        )
                        .child(self.render_call_chat(&room, window, cx))
                        .into_any_element()
                })
            }
            Some(CallSide::Info) => Some(self.render_room_info(&t, window, cx).into_any_element()),
            None => None,
        };

        div()
            .size_full()
            .flex()
            .bg(t.call_bg)
            .text_color(gpui::white())
            .child(main)
            .children(side_panel)
    }

    fn render_call_chat(
        &mut self,
        room: &plkj_core::model::RoomSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.global::<Theme>().clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .text_color(t.text)
            .child(self.render_timeline_public(room, &t, window, cx))
            .child(self.render_composer_public(room, &t, cx))
            .into_any_element()
    }

    fn render_grid(&self, tiles: Vec<Tile>, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let n = tiles.len().max(1);
        let cols = (n as f32).sqrt().ceil() as usize;
        let rows = n.div_ceil(cols);
        let mut grid = div().size_full().flex().flex_col().gap_2();
        let mut it = tiles.into_iter();
        for _ in 0..rows {
            let mut row = div().flex().flex_1().min_h_0().gap_2();
            for _ in 0..cols {
                match it.next() {
                    Some(tile) => {
                        row = row.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.render_tile(tile, t, cx)),
                        )
                    }
                    None => row = row.child(div().flex_1()),
                }
            }
            grid = grid.child(row);
        }
        grid.into_any_element()
    }

    fn render_spotlight(&self, tiles: Vec<Tile>, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if tiles.is_empty() {
            return div().into_any_element();
        }
        // 注目する映像：選択されたもの → 画面共有 → 話している人 → 自分以外の先頭
        let focus_ix = self
            .call_ui
            .focus
            .as_ref()
            .and_then(|f| tiles.iter().position(|t| &t.key == f))
            .or_else(|| tiles.iter().position(|t| t.is_screen))
            .or_else(|| tiles.iter().position(|t| t.speaking && !t.is_local))
            .or_else(|| tiles.iter().position(|t| !t.is_local))
            .unwrap_or(0);
        let mut tiles = tiles;
        let main = tiles.remove(focus_ix);
        let mut strip = div()
            .id("spotlight-strip")
            .h(px(120.))
            .flex_none()
            .flex()
            .gap_2()
            .overflow_x_scroll();
        for tile in tiles {
            strip = strip.child(
                div()
                    .w(px(180.))
                    .h_full()
                    .flex_none()
                    .child(self.render_tile(tile, t, cx)),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_tile(main, t, cx)),
            )
            .child(strip)
            .into_any_element()
    }

    fn render_tile(&self, tile: Tile, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = tile.key.clone();
        let room = self.call_ui.room_id.clone().unwrap_or_default();
        let avatar_media = self.room_details.get(&room).and_then(|d| {
            d.members
                .iter()
                .find(|m| m.user_id == tile.user_id)
                .and_then(|m| m.avatar.clone())
        });
        let avatar_img = self.media_image(&avatar_media, Some((96, 96)));
        div()
            .id(SharedString::from(format!("tile-{}", tile.key)))
            .size_full()
            .relative()
            .rounded_xl()
            .overflow_hidden()
            .bg(t.call_tile)
            .border_2()
            .border_color(if tile.speaking {
                t.speaking
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.call_ui.focus = if this.call_ui.focus.as_deref() == Some(key.as_str()) {
                    None
                } else {
                    Some(key.clone())
                };
                this.call_ui.grid = false;
                cx.notify();
            }))
            .child(match tile.frame {
                Some(f) => img(ImageSource::Render(f))
                    .size_full()
                    .object_fit(if tile.is_screen {
                        ObjectFit::Contain
                    } else {
                        ObjectFit::Cover
                    })
                    .into_any_element(),
                None => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if tile.is_screen {
                        div()
                            .text_sm()
                            .text_color(gpui::rgb(0x9ba3af))
                            .child(t!("画面共有を受信中…", "Receiving screen share…"))
                            .into_any_element()
                    } else {
                        avatar(&tile.plain_name, avatar_img, px(72.))
                    })
                    .into_any_element(),
            })
            .child(
                div()
                    .absolute()
                    .left(px(8.))
                    .bottom(px(8.))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .bg(gpui::rgba(0x000000aa))
                    .text_xs()
                    .text_color(gpui::white())
                    .when(!tile.is_screen, |d| {
                        d.child(icon(
                            if tile.muted { Icon::MicOff } else { Icon::Mic },
                            px(12.),
                            if tile.muted {
                                t.danger
                            } else {
                                gpui::white().into()
                            },
                        ))
                    })
                    .child(tile.name)
                    .when(!tile.connected && !tile.is_local, |d| {
                        d.child(
                            div()
                                .text_color(gpui::rgb(0x9ba3af))
                                .child(t!("（接続待ち）", "(connecting)")),
                        )
                    }),
            )
            .when(tile.hand, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(8.))
                        .left(px(8.))
                        .p_1()
                        .rounded_full()
                        .bg(t.warning)
                        .child(icon(Icon::Hand, px(16.), gpui::white().into())),
                )
            })
            .into_any_element()
    }

    /// 通話を最小化している間に部屋画面の上に出すバー
    pub fn render_call_banner(
        &self,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let room_id = self.call_ui.room_id.clone().unwrap_or_default();
        let name = self
            .rooms
            .iter()
            .find(|r| r.room_id == room_id)
            .map(|r| r.name.clone())
            .unwrap_or_default();
        let mic_on = self.call_ui.local.transmitting();
        div()
            .id("call-banner")
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .bg(t.accent.opacity(0.15))
            .border_b_1()
            .border_color(t.border)
            .child(icon(Icon::Phone, px(16.), t.accent))
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .child(tf!("通話中: {name}", "In call: {name}")),
            )
            .child(
                crate::widgets::icon_button(
                    "banner-mic",
                    if mic_on { Icon::Mic } else { Icon::MicOff },
                    t!("マイク", "Microphone"),
                    t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.call_cmd(CallCommand::ToggleMic);
                    cx.notify();
                })),
            )
            .child(
                crate::widgets::button(
                    "banner-return",
                    t!("通話に戻る", "Return to call"),
                    crate::widgets::ButtonKind::Secondary,
                    t,
                )
                .h(px(30.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.call_ui.minimized = false;
                    cx.notify();
                })),
            )
            .child(
                crate::widgets::icon_button_colored(
                    "banner-leave",
                    Icon::PhoneOff,
                    t!("退出", "Leave"),
                    t,
                    t.danger,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.call_cmd(CallCommand::Leave);
                    cx.notify();
                })),
            )
    }
}

fn participant_key(p: &ParticipantView) -> String {
    format!("{}:{}", p.user_id, p.device_id)
}

fn call_top_button(
    id: &'static str,
    i: Icon,
    label: &'static str,
    active: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(36.))
        .rounded_lg()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(if active {
            t.call_button
        } else {
            gpui::transparent_black()
        })
        .hover(|s| s.bg(t.call_button))
        .tooltip(tooltip(label))
        .child(icon(i, px(20.), gpui::white().into()))
}

fn round_button(
    id: &'static str,
    i: Icon,
    label: &'static str,
    active: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(48.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(if active {
            gpui::white().into()
        } else {
            t.call_button
        })
        .hover(|s| s.opacity(0.85))
        .tooltip(tooltip(label))
        .child(icon(
            i,
            px(22.),
            if active {
                gpui::black().into()
            } else {
                gpui::white().into()
            },
        ))
}

/// マイク▼・カメラ▼ のような「本体＋▼」のボタン
fn split_button(
    id: &'static str,
    i: Icon,
    label: &'static str,
    off: bool,
    t: &Theme,
    on_main: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_menu: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let bg = if off { t.danger } else { t.call_button };
    div()
        .flex()
        .items_center()
        .h(px(48.))
        .rounded_full()
        .bg(bg)
        .child(
            div()
                .id(SharedString::from(format!("{id}-main")))
                .h_full()
                .pl_3p5()
                .pr_2()
                .flex()
                .items_center()
                .rounded_l_full()
                .cursor_pointer()
                .hover(|s| s.bg(gpui::rgba(0xffffff22)))
                .tooltip(tooltip(label))
                .on_click(on_main)
                .child(icon(i, px(22.), gpui::white().into())),
        )
        .child(div().w(px(1.)).h(px(24.)).bg(gpui::rgba(0xffffff33)))
        .child(
            div()
                .id(SharedString::from(format!("{id}-menu")))
                .h_full()
                .pl_1p5()
                .pr_3()
                .flex()
                .items_center()
                .rounded_r_full()
                .cursor_pointer()
                .hover(|s| s.bg(gpui::rgba(0xffffff22)))
                .tooltip(tooltip(t!("デバイスを選択", "Select device")))
                .on_click(on_menu)
                .child(icon(Icon::ChevronDown, px(16.), gpui::white().into())),
        )
}
