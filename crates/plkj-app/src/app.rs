//! アプリ全体の状態とイベント処理。画面ごとの描画は各モジュールの `impl AppView` にある。

use plkj_i18n::{t, tf};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, KeyBinding, KeyDownEvent, Pixels,
    Point, RenderImage, SharedString, Subscription, Window, actions, div, prelude::*, px,
};
use plkj_call::{
    CallCommand, CallEvent, CallHandle, CallPhase, LocalMedia, MediaDevices, ParticipantView,
    ScreenSource,
};
use plkj_core::{
    Command, CoreEvent, CoreHandle,
    matrix_sdk::{
        Client,
        ruma::{OwnedEventId, OwnedRoomId},
    },
    model::*,
    service::RecoveryKeyDisplay,
    settings::{AppDirs, Settings},
};
use plkj_hotkeys::{HotkeyAction, Hotkeys};
use zeroize::Zeroizing;

use crate::{
    media::{self, MediaState},
    text_input::{InputEvent, TextInput},
    theme::Theme,
};

actions!(plkj, [FocusSearch, CloseOverlay, Quit, OpenSettings]);

pub fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-k", FocusSearch, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-k", FocusSearch, None),
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
    ]);
    cx.bind_keys([KeyBinding::new("escape", CloseOverlay, Some("Root"))]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Loading,
    Login,
    Main,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomFilter {
    Unread,
    People,
    Rooms,
    Mentions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Account,
    Sessions,
    Appearance,
    Notifications,
    Preferences,
    Keyboard,
    Sidebar,
    VoiceVideo,
    Security,
    Encryption,
    Help,
}

#[derive(Clone)]
pub enum Modal {
    CreateRoom {
        encrypted: bool,
    },
    JoinRoom,
    StartDm,
    Invite(RoomId),
    ConfirmLeave(RoomId),
    ConfirmLogout {
        risky: bool,
    },
    KickBan {
        room_id: RoomId,
        user_id: UserId,
        ban: bool,
    },
    DeleteDevice(String),
    ResetIdentity,
    RecoveryKey(RecoveryKeyDisplay),
    Recover,
    Verification,
    ScreenPicker,
    EmojiPicker {
        room_id: RoomId,
        item_id: String,
        event_id: Option<EventId>,
    },
    ImageView {
        media: MediaRef,
        name: String,
    },
    VideoView {
        media: MediaRef,
        name: String,
    },
    RoomSearch,
    #[allow(dead_code)]
    PinnedList,
    PasteImage {
        image: Option<std::sync::Arc<gpui::RenderImage>>,
        bytes: std::sync::Arc<Vec<u8>>,
        extension: String,
    },
    DropFiles { room_id: RoomId, paths: Vec<std::path::PathBuf> },
    Forward(Box<MessageItem>), 
    StickerPicker,
    EditRoom { room_id: RoomId, name: String, topic: String },
    #[allow(dead_code)]
    RoomFiles, 
    ConfirmRedact {
        room_id: RoomId,
        item_id: String,
        event_id: Option<EventId>,
    },
    /// ログイン直後、このデバイスが未認証のとき
    VerifyThisDevice,
    IncomingCall {
        room_id: OwnedRoomId,
        sender: String,
        video: bool,
        notification_id: OwnedEventId,
        until: Instant,
    },
}

#[derive(Clone, Debug)]
pub enum MenuKind {
    Compose,
    Room(RoomId),
    Message {
        room_id: RoomId,
        item: Box<MessageItem>,
    },
    Member {
        room_id: RoomId,
        user_id: UserId,
    },
    Pinned {
        room_id: RoomId,
        event_id: String,
        item: Option<Box<MessageItem>>,
    },
    CallMic,
    CallCamera,
    CallReactions,
    CallMore,
}

#[derive(Clone, Debug)]
pub struct OpenMenu {
    pub kind: MenuKind,
    pub position: Point<Pixels>,
}

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallSide {
    Chat,
    Info,
}

pub struct CallUi {
    pub phase: CallPhase,
    pub room_id: Option<RoomId>,
    pub participants: Vec<ParticipantView>,
    pub local: LocalMedia,
    pub frames: HashMap<String, Arc<RenderImage>>,
    pub grid: bool,
    pub focus: Option<String>,
    pub side: Option<CallSide>,
    pub minimized: bool,
    pub devices: MediaDevices,
    pub screen_sources: Vec<ScreenSource>,
    pub reactions: Vec<(String, String, Instant)>,
    pub joined_at: Option<Instant>,
}

impl Default for CallUi {
    fn default() -> Self {
        Self {
            phase: CallPhase::Idle,
            room_id: None,
            participants: Vec::new(),
            local: LocalMedia::default(),
            frames: HashMap::new(),
            grid: true,
            focus: None,
            side: None,
            minimized: false,
            devices: MediaDevices::default(),
            screen_sources: Vec::new(),
            reactions: Vec::new(),
            joined_at: None,
        }
    }
}

impl CallUi {
    pub fn active(&self) -> bool {
        matches!(
            self.phase,
            CallPhase::Connecting | CallPhase::Connected | CallPhase::Reconnecting
        )
    }
}

/// 入力欄をまとめたもの
pub struct Inputs {
    pub login_hs: Entity<TextInput>,
    pub login_user: Entity<TextInput>,
    pub login_pass: Entity<TextInput>,
    pub search: Entity<TextInput>,
    pub composer: Entity<TextInput>,
    pub modal_a: Entity<TextInput>,
    pub modal_b: Entity<TextInput>,
    pub password: Entity<TextInput>,
    pub display_name: Entity<TextInput>,
    pub keyword: Entity<TextInput>,
    pub device_name: Entity<TextInput>,
    pub recovery: Entity<TextInput>,
}

/// メッセージ本文の範囲選択（1ブロック内）
#[derive(Clone, Debug)]
pub struct TextSelection {
    pub msg_id: String,
    pub block: usize,
    pub anchor: usize,
    pub head: usize,
    pub text: String,
}

impl TextSelection {
    pub fn range(&self) -> std::ops::Range<usize> {
        let (a, b) = if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        };
        a.min(self.text.len())..b.min(self.text.len())
    }
    pub fn selected_text(&self) -> &str {
        let r = self.range();
        self.text.get(r).unwrap_or("")
    }
}

pub struct AppView {
    pub core: CoreHandle,
    pub call: Option<CallHandle>,
    pub hotkeys: Option<Hotkeys>,
    pub hotkey_errors: Vec<String>,
    pub settings: Settings,
    /// データ・設定・キャッシュの場所（ヘルプ画面に表示）
    pub dirs: AppDirs,
    pub focus_handle: FocusHandle,
    pub screen: Screen,
    pub account: Option<AccountInfo>,
    pub client: Option<Client>,
    pub inputs: Inputs,
    pub login_error: Option<String>,
    pub login_busy: bool,
    pub logged_out_reason: Option<String>,

    pub rooms: Arc<Vec<RoomSummary>>,
    pub rooms_loaded: bool,
    pub spaces: Arc<Vec<SpaceSummary>>,
    pub selected_space: Option<RoomId>,
    pub filter: Option<RoomFilter>,
    pub collapsed_sections: HashSet<&'static str>,
    pub selected_room: Option<RoomId>,
    pub timelines: HashMap<RoomId, TimelineSnapshot>,
    pub timeline_list: gpui::ListState,
    pub timeline_room: Option<RoomId>,
    pub timeline_len: usize,
    pub reply_to: Option<MessageItem>,
    /// 入力欄では名前で見せ、送信時にユーザーIDへ置き換えるメンション
    pub pending_mentions: Vec<(String, String)>,
    pub editing: Option<MessageItem>,
    pub drafts: HashMap<RoomId, String>,
    pub typing: HashMap<RoomId, Vec<String>>,
    pub typing_sent: Option<(RoomId, Instant)>,
    pub show_info: bool,
    pub info_files: bool,
    pub info_pinned: bool,
    pub files_scroll: gpui::ScrollHandle,
    pub image_zoom: f32,
    pub image_pan: (f32, f32),
    pub image_drag: Option<(f32, f32, f32, f32, bool)>,
    pub hovered_msg: Option<String>,
    pub hover_gen: u64,
    pub history_loaded: std::collections::HashSet<String>,
    pub sidebar_w: f32,
    pub dragging_sidebar: bool,
    pub room_details: HashMap<RoomId, RoomDetails>,
    pub media: HashMap<String, MediaState>,
    pub video: Option<crate::video::VideoPlayer>,
    /// タイムライン上でその場再生中の動画（メッセージID, メディア, 名前）。モーダル再生とは排他。
    pub inline_video: Option<(String, MediaRef, String)>,
    pub link_previews: HashMap<String, Option<LinkPreview>>,
    pub sync: SyncStatus,
    pub user_results: Vec<UserSearchResult>,
    pub image_packs: Vec<ImagePack>,

    pub modal: Option<Modal>,
    pub menu: Option<OpenMenu>,
    pub toasts: Vec<Toast>,
    next_toast: u64,

    pub settings_open: bool,
    pub settings_tab: SettingsTab,
    pub devices: Vec<DeviceInfo>,
    pub renaming_device: Option<String>,
    pub encryption: Option<EncryptionStatus>,
    pub ignored: Vec<UserId>,
    pub verification: Option<VerificationView>,
    /// 認証の相手（自分の別デバイスなら自分）
    pub verification_peer: Option<UserId>,
    pub text_selection: Option<TextSelection>,
    pub selecting_text: bool,
    pub capturing_hotkey: Option<HotkeyAction>,
    pub new_identity: bool,
    pub verify_prompted: bool,

    pub call_ui: CallUi,
    pub room_calls: HashMap<RoomId, usize>,
    pub appearance_dark: bool,
    _subs: Vec<Subscription>,
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn new_input(cx: &mut Context<AppView>, placeholder: &str) -> Entity<TextInput> {
    let p = placeholder.to_string();
    cx.new(|cx| TextInput::new(cx, p))
}

impl AppView {
    pub fn new(
        core: CoreHandle,
        settings: Settings,
        dirs: AppDirs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // 文言を作る前に表示言語を決める
        plkj_i18n::set_english(settings.language == plkj_core::settings::Language::English);
        let inputs = Inputs {
            login_hs: new_input(cx, "matrix.example.com"),
            login_user: new_input(
                cx,
                t!(
                    "ユーザー名 または @user:example.com",
                    "Username or @user:example.com"
                ),
            ),
            login_pass: cx.new(|cx| TextInput::new(cx, t!("パスワード", "Password")).masked()),
            search: new_input(cx, t!("検索", "Search")),
            composer: cx.new(|cx| {
                TextInput::new(cx, t!("メッセージを送信…", "Send a message…")).multiline()
            }),
            modal_a: new_input(cx, ""),
            modal_b: new_input(cx, ""),
            password: cx.new(|cx| TextInput::new(cx, t!("パスワード", "Password")).masked()),
            display_name: new_input(cx, t!("表示名", "Display name")),
            keyword: new_input(cx, t!("キーワードを追加", "Add a keyword")),
            device_name: new_input(cx, t!("デバイス名", "Device name")),
            recovery: cx.new(|cx| {
                TextInput::new(
                    cx,
                    t!(
                        "リカバリーキー（またはパスフレーズ）",
                        "Recovery key (or passphrase)"
                    ),
                )
                .masked()
            }),
        };
        let mut subs = Vec::new();
        for input in [&inputs.login_hs, &inputs.login_user, &inputs.login_pass] {
            subs.push(
                cx.subscribe_in(input, window, |this, _, ev: &InputEvent, window, cx| {
                    if *ev == InputEvent::Submit {
                        this.submit_login(window, cx);
                    }
                }),
            );
        }
        subs.push(cx.subscribe_in(&inputs.composer, window, Self::on_composer_event));
        subs.push(cx.subscribe_in(
            &inputs.search,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Changed => cx.notify(),
                InputEvent::Escape => {
                    this.inputs.search.update(cx, |i, cx| i.clear(cx));
                    this.focus_handle.focus(window, cx);
                }
                InputEvent::Submit => {
                    if let Some(r) = this.visible_rooms(cx).into_iter().next() {
                        let id = r.room_id.clone();
                        this.inputs.search.update(cx, |i, cx| i.clear(cx));
                        this.select_room(id, window, cx);
                    }
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inputs.modal_a,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Submit => this.submit_modal(window, cx),
                InputEvent::Changed => this.on_modal_input_changed(cx),
                InputEvent::Escape => this.close_overlay(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inputs.modal_b,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Submit => this.submit_modal(window, cx),
                InputEvent::Escape => this.close_overlay(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inputs.password,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Submit => this.submit_modal(window, cx),
                InputEvent::Escape => this.close_overlay(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inputs.recovery,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Submit => this.submit_recovery(window, cx),
                InputEvent::Escape => this.close_overlay(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inputs.display_name,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Submit => this.save_display_name(cx),
                InputEvent::Escape => this.close_overlay(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inputs.keyword,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Submit => this.add_keyword(cx),
                InputEvent::Escape => this.close_overlay(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inputs.device_name,
            window,
            |this, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Submit => this.save_device_name(cx),
                InputEvent::Escape => {
                    this.renaming_device = None;
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.observe_window_appearance(window, |this, window, cx| {
            this.appearance_dark = matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            );
            this.apply_theme(window, cx);
        }));

        let timeline_list = gpui::ListState::new(0, gpui::ListAlignment::Bottom, px(800.));
        // 下端にいる間は新着に追従し、上へスクロールしたら止まり、
        // 下端へ戻ると再び追従する（GPUIのTailモード）
        timeline_list.set_follow_mode(gpui::FollowMode::Tail);
        let mut this = Self {
            core,
            call: None,
            hotkeys: None,
            hotkey_errors: Vec::new(),
            settings,
            dirs,
            focus_handle: cx.focus_handle(),
            screen: Screen::Loading,
            account: None,
            client: None,
            inputs,
            login_error: None,
            login_busy: false,
            logged_out_reason: None,
            rooms: Arc::new(Vec::new()),
            rooms_loaded: false,
            spaces: Arc::new(Vec::new()),
            selected_space: None,
            filter: None,
            collapsed_sections: HashSet::new(),
            selected_room: None,
            timelines: HashMap::new(),
            timeline_list,
            timeline_room: None,
            timeline_len: 0,
            reply_to: None,
            pending_mentions: Vec::new(),
            editing: None,
            drafts: HashMap::new(),
            typing: HashMap::new(),
            typing_sent: None,
            show_info: false,
            info_files: false,
            info_pinned: false,
            files_scroll: gpui::ScrollHandle::new(),
            image_zoom: 1.0,
            image_pan: (0.0, 0.0),
            image_drag: None,
            hovered_msg: None,
            hover_gen: 0,
            history_loaded: std::collections::HashSet::new(),
            sidebar_w: 300.,
            dragging_sidebar: false,
            room_details: HashMap::new(),
            media: HashMap::new(),
            video: None,
            inline_video: None,
            link_previews: HashMap::new(),
            sync: SyncStatus::Idle,
            user_results: Vec::new(),
            image_packs: Vec::new(),
            modal: None,
            menu: None,
            toasts: Vec::new(),
            next_toast: 0,
            settings_open: false,
            settings_tab: SettingsTab::Account,
            devices: Vec::new(),
            renaming_device: None,
            encryption: None,
            ignored: Vec::new(),
            verification: None,
            verification_peer: None,
            text_selection: None,
            selecting_text: false,
            capturing_hotkey: None,
            new_identity: false,
            verify_prompted: false,
            call_ui: CallUi::default(),
            room_calls: HashMap::new(),
            appearance_dark: matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            ),
            _subs: subs,
        };
        this.call_ui.local.noise_suppression = this.settings.media.noise_suppression;
        this.call_ui.local.echo_cancellation = this.settings.media.echo_cancellation;
        this.apply_theme(window, cx);
        this.apply_composer_mode(cx);
        this.init_hotkeys();
        this.spawn_core_listener(window, cx);
        this.spawn_ticker(window, cx);
        this.core.send(Command::TryRestore);
        this
    }

    // ---- テーマ ----

    pub fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let appearance = if self.appearance_dark {
            gpui::WindowAppearance::Dark
        } else {
            gpui::WindowAppearance::Light
        };
        let t = Theme::resolve(
            self.settings.appearance.theme,
            appearance,
            self.settings.appearance.font_size,
        );
        let colors = (t.text, t.text_faint, t.accent, t.selection);
        cx.set_global(t);
        for input in self.all_inputs() {
            input.update(cx, |i, cx| {
                i.set_colors(colors.0, colors.1, colors.2, colors.3);
                cx.notify();
            });
        }
        window.refresh();
        cx.notify();
    }

    fn all_inputs(&self) -> Vec<Entity<TextInput>> {
        let i = &self.inputs;
        vec![
            i.login_hs.clone(),
            i.login_user.clone(),
            i.login_pass.clone(),
            i.search.clone(),
            i.composer.clone(),
            i.modal_a.clone(),
            i.modal_b.clone(),
            i.password.clone(),
            i.display_name.clone(),
            i.keyword.clone(),
            i.device_name.clone(),
            i.recovery.clone(),
        ]
    }

    pub fn apply_composer_mode(&mut self, cx: &mut Context<Self>) {
        let ctrl = self.settings.preferences.ctrl_enter_to_send;
        self.inputs
            .composer
            .update(cx, |i, _| i.set_ctrl_enter_submits(ctrl));
    }

    // ---- 設定 ----

    /// 表示言語を切り替える。固定文言は次の描画から、入力欄の案内文とタイムラインはここで作り直す。
    fn apply_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        plkj_i18n::set_english(self.settings.language == plkj_core::settings::Language::English);
        let placeholders: [(&Entity<TextInput>, &'static str); 9] = [
            (
                &self.inputs.login_user,
                t!(
                    "ユーザー名 または @user:example.com",
                    "Username or @user:example.com"
                ),
            ),
            (&self.inputs.login_pass, t!("パスワード", "Password")),
            (&self.inputs.search, t!("検索", "Search")),
            (
                &self.inputs.composer,
                t!("メッセージを送信…", "Send a message…"),
            ),
            (&self.inputs.password, t!("パスワード", "Password")),
            (&self.inputs.display_name, t!("表示名", "Display name")),
            (
                &self.inputs.keyword,
                t!("キーワードを追加", "Add a keyword"),
            ),
            (&self.inputs.device_name, t!("デバイス名", "Device name")),
            (
                &self.inputs.recovery,
                t!(
                    "リカバリーキー（またはパスフレーズ）",
                    "Recovery key (or passphrase)"
                ),
            ),
        ];
        for (input, p) in placeholders {
            input.update(cx, |i, cx| i.set_placeholder(p, cx));
        }
        // タイムラインの状態表示（「〜が参加しました」など）は core で作られるので、開き直して作り直す
        if let Some(room) = self.selected_room.clone() {
            self.core.send(Command::CloseRoom(room.clone()));
            self.core.send(Command::OpenRoom(room));
        }
        window.refresh();
        cx.notify();
    }

    pub fn update_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Settings),
    ) {
        let before = self.settings.clone();
        f(&mut self.settings);
        if self.settings == before {
            return;
        }
        self.core
            .send(Command::UpdateSettings(Box::new(self.settings.clone())));
        if before.appearance != self.settings.appearance {
            self.apply_theme(window, cx);
        }
        if before.preferences.ctrl_enter_to_send != self.settings.preferences.ctrl_enter_to_send {
            self.apply_composer_mode(cx);
        }
        if before.hotkeys != self.settings.hotkeys {
            self.apply_hotkeys();
        }
        if before.language != self.settings.language {
            self.apply_language(window, cx);
        }
        if before.media.noise_suppression != self.settings.media.noise_suppression
            || before.media.echo_cancellation != self.settings.media.echo_cancellation
        {
            self.call_cmd(CallCommand::SetAudioProcessing {
                noise_suppression: self.settings.media.noise_suppression,
                echo_cancellation: self.settings.media.echo_cancellation,
            });
        }
        cx.notify();
    }

    // ---- ホットキー ----

    fn init_hotkeys(&mut self) {
        match Hotkeys::new() {
            Ok(h) => {
                self.hotkeys = Some(h);
                self.apply_hotkeys();
            }
            Err(e) => self.hotkey_errors = vec![e.to_string()],
        }
    }

    pub fn effective_bindings(&self) -> std::collections::BTreeMap<String, Option<String>> {
        let mut map = std::collections::BTreeMap::new();
        for a in HotkeyAction::ALL {
            let v = match self.settings.hotkeys.bindings.get(a.key()) {
                Some(v) => v.clone(),
                None => a.default_binding().map(str::to_string),
            };
            map.insert(a.key().to_string(), v);
        }
        map
    }

    pub fn apply_hotkeys(&mut self) {
        let bindings = self.effective_bindings();
        let enabled = self.settings.hotkeys.enabled;
        if let Some(h) = &mut self.hotkeys {
            if enabled {
                self.hotkey_errors = h
                    .apply(&bindings)
                    .into_iter()
                    .map(|e| e.to_string())
                    .collect();
            } else {
                h.unregister_all();
                self.hotkey_errors.clear();
            }
        }
    }

    fn handle_hotkey(
        &mut self,
        action: HotkeyAction,
        pressed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            HotkeyAction::ToggleMute => self.call_cmd(CallCommand::ToggleMic),
            HotkeyAction::ToggleDeafen => self.call_cmd(CallCommand::ToggleDeafen),
            HotkeyAction::PushToTalk => {
                if !self.call_ui.local.push_to_talk {
                    self.call_cmd(CallCommand::SetPushToTalkMode(true));
                }
                self.call_cmd(CallCommand::PushToTalk(pressed));
            }
            HotkeyAction::PushToMute => self.call_cmd(CallCommand::PushToMute(pressed)),
            HotkeyAction::ToggleCamera => self.call_cmd(CallCommand::ToggleCamera),
            HotkeyAction::ToggleScreenShare => {
                if self.call_ui.local.screen_on {
                    self.call_cmd(CallCommand::SetScreenShare {
                        on: false,
                        source: None,
                    });
                } else if self.call_ui.active() {
                    self.call_cmd(CallCommand::SetScreenShare {
                        on: true,
                        source: None,
                    });
                }
            }
            HotkeyAction::JoinLeaveCall => {
                if self.call_ui.active() {
                    self.call_cmd(CallCommand::Leave);
                } else if let Some(room) = self.selected_room.clone() {
                    self.start_call(room, false, cx);
                }
            }
            HotkeyAction::ToggleWindow => {
                if window.is_window_active() {
                    #[cfg(target_os = "macos")]
                    cx.hide();
                    #[cfg(not(target_os = "macos"))]
                    window.minimize_window();
                } else {
                    window.activate_window();
                    cx.activate(true);
                }
            }
        }
        cx.notify();
    }

    // ---- 定期処理（ホットキー、トースト、リアクション表示の期限） ----

    fn spawn_ticker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let ok = this
                    .update_in(cx, |this, window, cx| {
                        let events = this.hotkeys.as_ref().map(|h| h.poll()).unwrap_or_default();
                        for ev in events {
                            this.handle_hotkey(ev.action, ev.pressed, window, cx);
                        }
                        let now = Instant::now();
                        let before = this.toasts.len() + this.call_ui.reactions.len();
                        this.toasts.retain(|t| now.duration_since(t.at) < Duration::from_secs(if t.error { 8 } else { 4 }));
                        this.call_ui.reactions.retain(|r| now.duration_since(r.2) < Duration::from_secs(4));
                        if before != this.toasts.len() + this.call_ui.reactions.len() {
                            cx.notify();
                        }
                        if let Some(v) = &mut this.video
                            && v.poll()
                        {
                            cx.notify();
                        }
                        // 呼び出しの有効期限が切れた着信表示を閉じる
                        if matches!(&this.modal, Some(Modal::IncomingCall { until, .. }) if now >= *until) {
                            this.modal = None;
                            cx.notify();
                        }
                        // 入力中通知は 4 秒で切れるので更新する
                        if let Some((room, at)) = &this.typing_sent
                            && now.duration_since(*at) > Duration::from_secs(4)
                        {
                            let room = room.clone();
                            this.typing_sent = None;
                            if this.inputs.composer.read(cx).is_empty() {
                                this.core.send(Command::Typing { room_id: room, typing: false });
                            }
                        }
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();
    }

    // ---- コアからのイベント ----

    fn spawn_core_listener(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let events = self.core.events.clone();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = events.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.on_core_event(ev, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn spawn_call_listener(
        &mut self,
        events: async_channel::Receiver<CallEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = events.recv().await {
                // 映像フレームが溜まっていたら最新だけ使う
                if this
                    .update_in(cx, |this, window, cx| this.on_call_event(ev, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        let text = text.into();
        // 同じ内容が表示中なら重ねず、表示時間だけ延ばす
        if let Some(t) = self
            .toasts
            .iter_mut()
            .find(|t| t.text == text && t.error == error)
        {
            t.at = Instant::now();
            cx.notify();
            return;
        }
        self.next_toast += 1;
        self.toasts.push(Toast {
            id: self.next_toast,
            text,
            error,
            at: Instant::now(),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        cx.notify();
    }

    fn on_core_event(&mut self, ev: CoreEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            CoreEvent::NeedsLogin => {
                self.screen = Screen::Login;
                self.login_busy = false;
                self.inputs
                    .login_user
                    .update(cx, |i, cx| i.focus(window, cx));
            }
            CoreEvent::LoginFailed(e) => {
                self.login_busy = false;
                self.login_error = Some(e);
                self.screen = Screen::Login;
            }
            CoreEvent::LoggedIn {
                account,
                client,
                new_identity,
            } => {
                self.login_busy = false;
                self.login_error = None;
                self.logged_out_reason = None;
                self.inputs.login_pass.update(cx, |i, cx| i.clear(cx));
                self.screen = Screen::Main;
                self.new_identity = new_identity;
                self.inputs.display_name.update(cx, |i, cx| {
                    i.set_text(account.display_name.clone().unwrap_or_default(), cx)
                });
                if let Some(a) = &account.avatar {
                    self.request_media(a.clone(), Some((96, 96)));
                }
                self.account = Some(account);
                // 通話エンジン
                let initial = LocalMedia {
                    noise_suppression: self.settings.media.noise_suppression,
                    echo_cancellation: self.settings.media.echo_cancellation,
                    ..LocalMedia::default()
                };
                let handle = plkj_call::start(client.clone(), &self.core.runtime, initial);
                let events = handle.events.clone();
                self.call = Some(handle);
                self.spawn_call_listener(events, window, cx);
                if let Some(m) = self.settings.media.microphone.clone() {
                    self.call_cmd(CallCommand::SelectMicrophone(m));
                }
                if let Some(s) = self.settings.media.speaker.clone() {
                    self.call_cmd(CallCommand::SelectSpeaker(s));
                }
                if let Some(c) = self
                    .settings
                    .media
                    .camera
                    .as_ref()
                    .and_then(|c| c.parse().ok())
                {
                    self.call_cmd(CallCommand::SelectCamera(c));
                }
                self.client = Some(client);
                self.core.send(Command::RefreshEncryptionStatus);
                self.focus_handle.focus(window, cx);
            }
            CoreEvent::LoggedOut => {
                if let Some(call) = self.call.take() {
                    let _ = call.commands.try_send(CallCommand::Leave);
                }
                self.reset_session_state(cx);
                self.screen = Screen::Login;
            }
            CoreEvent::SessionExpired {
                user_id,
                homeserver,
            } => {
                if let Some(call) = self.call.take() {
                    let _ = call.commands.try_send(CallCommand::Leave);
                }
                self.reset_session_state(cx);
                self.screen = Screen::Login;
                self.logged_out_reason = Some(
                    t!(
                        "セッションが無効になりました（別の端末からログアウトされた可能性があります）。もう一度ログインしてください。",
                        "Your session is no longer valid (it may have been signed out from another device). Please sign in again."
                    )
                    .to_string(),
                );
                // 同じアカウントで入り直しやすいようにユーザー ID を入れておく
                if let Some(u) = user_id {
                    self.inputs
                        .login_user
                        .update(cx, |i, cx| i.set_text(&u, cx));
                }
                if let Some(h) = homeserver {
                    self.inputs.login_hs.update(cx, |i, cx| i.set_text(&h, cx));
                }
                self.inputs
                    .login_pass
                    .update(cx, |i, cx| i.focus(window, cx));
            }
            CoreEvent::Sync(s) => self.sync = s,
            CoreEvent::Rooms(rooms) => {
                for r in rooms.iter() {
                    if let Some(a) = &r.avatar
                        && !self.media.contains_key(&media::key(a, Some((96, 96))))
                    {
                        self.request_media(a.clone(), Some((96, 96)));
                    }
                }
                self.rooms = rooms;
                self.rooms_loaded = true;
                if let Some(sel) = &self.selected_room
                    && !self.rooms.iter().any(|r| &r.room_id == sel)
                {
                    self.selected_room = None;
                }
            }
            CoreEvent::Spaces(spaces) => {
                for s in spaces.iter() {
                    if let Some(a) = &s.avatar {
                        self.request_media(a.clone(), Some((96, 96)));
                    }
                }
                self.spaces = spaces;
            }
            CoreEvent::Timeline(snap) => self.on_timeline(snap, cx),
            CoreEvent::Typing { room_id, users } => {
                self.typing.insert(room_id, users);
            }
            CoreEvent::MembersChanged(room_id) => {
                if self.room_details.contains_key(&room_id) {
                    self.core.send(Command::LoadRoomDetails(room_id));
                }
            }
            CoreEvent::RoomDetails(d) => {
                for m in &d.members {
                    if let Some(a) = &m.avatar {
                        self.request_media(a.clone(), Some((96, 96)));
                    }
                }
                if let Some(a) = &d.avatar {
                    self.request_media(a.clone(), Some((256, 256)));
                }
                self.room_details.insert(d.room_id.clone(), *d);
            }
            CoreEvent::Media {
                media: m,
                thumbnail,
                bytes,
            } => {
                // 動画ビューア/その場再生の対象なら一時ファイルに書いて再生する
                let video_target = match &self.modal {
                    Some(Modal::VideoView { media: vm, name }) if vm.uri == m.uri => {
                        Some(name.clone())
                    }
                    _ => match &self.inline_video {
                        Some((_, vm, name)) if vm.uri == m.uri => Some(name.clone()),
                        _ => None,
                    },
                };
                if thumbnail.is_none() && let Some(name) = &video_target {
                    let ext = name.rsplit('.').next().unwrap_or("mp4");
                    let path = std::env::temp_dir().join(format!("plkj-video-{}.{ext}", std::process::id()));
                    if std::fs::write(&path, &*bytes).is_ok() {
                        self.video = crate::video::VideoPlayer::new(path);
                        if self.video.is_none() {
                            self.toast(t!("この動画は再生できませんでした", "Could not play this video"), true, cx);
                        }
                        cx.notify();
                    }
                    return;
                }
                let key = media::key(&m, thumbnail);
                let animate = self.settings.preferences.autoplay_media;
                let max = if thumbnail.is_some() { 512 } else { 2048 };
                let task = cx.background_spawn(async move { media::decode(&bytes, max, animate) });
                cx.spawn(async move |this, cx| {
                    let state = task.await.unwrap_or(MediaState::Failed);
                    let _ = this.update(cx, |this, cx| {
                        this.media.insert(key, state);
                        cx.notify();
                    });
                })
                .detach();
            }
            CoreEvent::MediaFailed { media: m } => {
                for k in [
                    media::key(&m, None),
                    media::key(&m, Some((96, 96))),
                    media::key(&m, Some((256, 256))),
                    media::key(&m, Some((800, 600))),
                ] {
                    if matches!(self.media.get(&k), Some(MediaState::Loading)) {
                        self.media.insert(k, MediaState::Failed);
                    }
                }
            }
            CoreEvent::LinkPreview(p) => {
                self.link_previews.insert(p.url.clone(), Some(p));
            }
            CoreEvent::Devices(d) => self.devices = d,
            CoreEvent::Verification(v) => {
                let finished = matches!(
                    v,
                    VerificationView::Done { .. } | VerificationView::Cancelled { .. }
                );
                match &v {
                    VerificationView::Incoming { user_id, .. } => {
                        self.verification_peer = Some(user_id.clone())
                    }
                    VerificationView::Requested { user_id, .. } => {
                        self.verification_peer = user_id.clone()
                    }
                    _ => {}
                }
                self.verification = Some(v);
                if !matches!(self.modal, Some(Modal::Verification)) {
                    self.modal = Some(Modal::Verification);
                }
                if finished {
                    self.core.send(Command::RefreshEncryptionStatus);
                    self.core.send(Command::LoadDevices);
                    // 認証済みマークを更新する
                    if let Some(room_id) = self.selected_room.clone() {
                        self.core.send(Command::LoadRoomDetails(room_id));
                    }
                }
            }
            CoreEvent::Encryption(s) => {
                // 既存アカウントに新しく入ったデバイスが未認証なら一度だけ認証を促す
                if !self.verify_prompted
                    && !s.device_verified
                    && s.has_identity
                    && !self.new_identity
                    && self.modal.is_none()
                {
                    self.verify_prompted = true;
                    self.modal = Some(Modal::VerifyThisDevice);
                }
                self.encryption = Some(s);
            }
            CoreEvent::RecoveryKey(k) => self.modal = Some(Modal::RecoveryKey(k)),
            CoreEvent::IgnoredUsers(u) => self.ignored = u,
            CoreEvent::Profile {
                display_name,
                avatar,
            } => {
                if let Some(a) = &avatar {
                    self.request_media(a.clone(), Some((96, 96)));
                }
                if let Some(acc) = &mut self.account {
                    // 入力欄が編集されていなければ、最新の表示名に合わせる
                    let shown = self.inputs.display_name.read(cx).text().to_string();
                    if shown.is_empty() || Some(shown.as_str()) == acc.display_name.as_deref() {
                        let name = display_name.clone().unwrap_or_default();
                        self.inputs
                            .display_name
                            .update(cx, |i, cx| i.set_text(name, cx));
                    }
                    acc.display_name = display_name;
                    acc.avatar = avatar;
                }
            }
            CoreEvent::Notification {
                room_id,
                title,
                body,
            } => {
                let focused = window.is_window_active()
                    && self.selected_room.as_deref() == Some(room_id.as_str());
                if !focused {
                    cx.show_system_notification(gpui::SystemNotification {
                        tag: SharedString::from(format!("room:{room_id}")),
                        title: title.into(),
                        body: body.into(),
                        actions: vec![],
                    });
                    if self.settings.notifications.sound {
                        window.play_system_bell();
                    }
                }
            }
            CoreEvent::Info(s) => self.toast(s, false, cx),
            CoreEvent::Error(e) => self.toast(e, true, cx),
            CoreEvent::JoinedRoom(room) => self.select_room(room, window, cx),
            CoreEvent::ImagePacks(packs) => {
                for p in &packs {
                    for img in &p.images {
                        self.request_media(img.media.clone(), Some((96, 96)));
                    }
                }
                self.image_packs = packs;
            }
            CoreEvent::UserSearch { term, results } => {
                let current = self.inputs.modal_a.read(cx).text().trim().to_string();
                if current == term.trim() {
                    for r in &results {
                        if let Some(a) = &r.avatar {
                            self.request_media(a.clone(), Some((96, 96)));
                        }
                    }
                    self.user_results = results;
                }
            }
            CoreEvent::LogoutCheck { risky } => {
                self.modal = Some(Modal::ConfirmLogout { risky });
            }
        }
        cx.notify();
    }

    fn reset_session_state(&mut self, cx: &mut Context<Self>) {
        self.account = None;
        self.client = None;
        self.rooms = Arc::new(Vec::new());
        self.rooms_loaded = false;
        self.spaces = Arc::new(Vec::new());
        self.selected_room = None;
        self.selected_space = None;
        self.timelines.clear();
        self.room_details.clear();
        self.media.clear();
        self.link_previews.clear();
        self.drafts.clear();
        self.typing.clear();
        self.devices.clear();
        self.encryption = None;
        self.verify_prompted = false;
        self.ignored.clear();
        self.verification = None;
        self.modal = None;
        self.menu = None;
        self.settings_open = false;
        self.call_ui = CallUi::default();
        self.room_calls.clear();
        self.inputs.composer.update(cx, |i, cx| i.clear(cx));
    }

    fn on_timeline(&mut self, snap: TimelineSnapshot, cx: &mut Context<Self>) {
        // ファイルパネル表示中は新着でスクロール位置が飛ばないよう保持する
        let files_offset = self.info_files.then(|| self.files_scroll.offset());
        // 画像とアバターのサムネイルを取りに行く
        let show_previews = self.settings.preferences.link_previews;
        for e in snap.entries.iter() {
            if let TimelineEntry::Message(m) = e {
                if let Some(a) = &m.sender_avatar {
                    let k = media::key(a, Some((96, 96)));
                    if !self.media.contains_key(&k) {
                        self.request_media(a.clone(), Some((96, 96)));
                    }
                }
                match &m.body {
                    MessageBody::Image { media: md, .. }
                    | MessageBody::Sticker { media: md, .. } => {
                        let src = match &m.body {
                            MessageBody::Image {
                                thumbnail: Some(t), ..
                            } => t.clone(),
                            _ => md.clone(),
                        };
                        let k = media::key(&src, Some((800, 600)));
                        if !self.media.contains_key(&k) {
                            self.request_media(src, Some((800, 600)));
                        }
                    }
                    MessageBody::Video {
                        thumbnail: Some(t), ..
                    } => {
                        let k = media::key(t, Some((800, 600)));
                        if !self.media.contains_key(&k) {
                            self.request_media(t.clone(), Some((800, 600)));
                        }
                    }
                    _ => {}
                }
                if show_previews
                    && let Some(url) = m.links.first()
                    && !self.link_previews.contains_key(url)
                {
                    self.link_previews.insert(url.clone(), None);
                    self.core
                        .send(Command::FetchLinkPreview { url: url.clone() });
                }
            }
        }
        let is_current = self.selected_room.as_deref() == Some(snap.room_id.as_str());
        let len = snap.entries.len();
        if is_current {
            let room_changed = self.timeline_room.as_deref() != Some(snap.room_id.as_str());
            if room_changed {
                self.timeline_list.reset(len);
                self.timeline_room = Some(snap.room_id.clone());
            } else {
                let top = self.timeline_list.logical_scroll_top();
                // 高さ未測定の項目があると is_scrolled_to_end は None を返す。
                // それを「下端」とみなすと高速スクロール中に最新へ飛ぶので、
                // 下端判定はTail追従状態を正とする（Noneだけでは追従しない）。
                let at_end = self.timeline_list.is_following_tail()
                    || self.timeline_list.is_scrolled_to_end().unwrap_or(false);
                let added_front = self.count_prepended(&snap);
                let appended = len > self.timeline_len + added_front;
                let own_appended = appended
                    && matches!(
                        snap.entries.last(),
                        Some(TimelineEntry::Message(m)) if m.is_own
                    );
                if len >= self.timeline_len {
                    // reset は全項目の高さを捨てて位置が飛ぶので splice で差分だけ足す
                    if added_front > 0 {
                        self.timeline_list.splice(0..0, added_front);
                    }
                    if appended {
                        let at = self.timeline_len + added_front;
                        self.timeline_list.splice(at..at, len - at);
                    }
                    if added_front == 0 && !appended {
                        self.timeline_list.remeasure_items(0..len);
                    }
                } else {
                    self.timeline_list.reset(len);
                    if !(own_appended || at_end) && top.item_ix > 0 {
                        self.timeline_list.scroll_to(gpui::ListOffset {
                            item_ix: top.item_ix.min(len.saturating_sub(1)),
                            offset_in_item: top.offset_in_item,
                        });
                    }
                }
                if own_appended {
                    // 自分の送信では下端へ戻って追従を再開する
                    self.timeline_list.set_follow_mode(gpui::FollowMode::Tail);
                } else if at_end && appended {
                    self.timeline_list.scroll_to_end();
                }
            }
            self.timeline_len = len;
            if window_has_focus_room(self) {
                self.core.send(Command::MarkRead {
                    room_id: snap.room_id.clone(),
                });
            }
        }
        self.timelines.insert(snap.room_id.clone(), snap);
        if let Some(offset) = files_offset {
            self.files_scroll.set_offset(offset);
        }
        cx.notify();
    }

    /// 先頭に追加された項目数（過去ログ読み込み後にスクロール位置を保つため）
    fn count_prepended(&self, snap: &TimelineSnapshot) -> usize {
        let Some(old) = self.timelines.get(&snap.room_id) else {
            return 0;
        };
        let old_first = old.entries.iter().find_map(entry_key);
        match old_first {
            Some(k) => snap
                .entries
                .iter()
                .position(|e| entry_key(e).as_deref() == Some(k.as_str()))
                .unwrap_or(0),
            None => 0,
        }
    }

    pub fn request_media(&mut self, m: MediaRef, thumb: Option<(u32, u32)>) {
        let k = media::key(&m, thumb);
        if self.media.contains_key(&k) {
            return;
        }
        self.media.insert(k, MediaState::Loading);
        self.core.send(Command::FetchMedia {
            media: m,
            thumbnail: thumb,
        });
    }

    pub fn media_image(
        &self,
        m: &Option<MediaRef>,
        thumb: Option<(u32, u32)>,
    ) -> Option<Arc<RenderImage>> {
        let m = m.as_ref()?;
        match self.media.get(&media::key(m, thumb))? {
            MediaState::Ready(r) => Some(r.clone()),
            _ => None,
        }
    }

    // ---- 通話 ----

    pub fn call_cmd(&self, cmd: CallCommand) {
        if let Some(c) = &self.call {
            let _ = c.commands.try_send(cmd);
        }
    }

    pub fn start_call(&mut self, room_id: RoomId, video: bool, cx: &mut Context<Self>) {
        let Ok(rid) = OwnedRoomId::try_from(room_id.as_str()) else {
            return;
        };
        self.call_ui.minimized = false;
        self.call_ui.room_id = Some(room_id);
        self.call_ui.phase = CallPhase::Connecting;
        self.call_cmd(CallCommand::RefreshDevices);
        self.call_cmd(CallCommand::Join {
            room_id: rid,
            video,
            ring: false,
        });
        cx.notify();
    }

    fn on_call_event(&mut self, ev: CallEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            CallEvent::Phase { room_id, phase } => {
                if let CallPhase::Ended(reason) = &phase {
                    if let Some(r) = reason {
                        self.toast(r.clone(), true, cx);
                    }
                    for (_, img) in self.call_ui.frames.drain() {
                        cx.drop_image(img, Some(window));
                    }
                    self.call_ui.participants.clear();
                    self.call_ui.focus = None;
                    self.call_ui.joined_at = None;
                    self.call_ui.phase = CallPhase::Idle;
                    self.call_ui.room_id = None;
                } else {
                    if phase == CallPhase::Connected && self.call_ui.joined_at.is_none() {
                        self.call_ui.joined_at = Some(Instant::now());
                    }
                    self.call_ui.phase = phase;
                    if let Some(r) = room_id {
                        self.call_ui.room_id = Some(r.to_string());
                    }
                }
            }
            CallEvent::Participants(p) => self.call_ui.participants = p,
            CallEvent::Local(l) => self.call_ui.local = l,
            CallEvent::Frame(f) => {
                if self.call_ui.minimized {
                    return;
                }
                if let Some(img) = media::bgra_image(f.width, f.height, &f.bgra)
                    && let Some(old) = self.call_ui.frames.insert(f.key, img)
                {
                    cx.drop_image(old, Some(window));
                }
            }
            CallEvent::FrameEnded(k) => {
                if let Some(old) = self.call_ui.frames.remove(&k) {
                    cx.drop_image(old, Some(window));
                }
            }
            CallEvent::Devices(d) => self.call_ui.devices = d,
            CallEvent::ScreenSources(s) => self.call_ui.screen_sources = s,
            CallEvent::Reaction { user_id, emoji } => {
                self.call_ui
                    .reactions
                    .push((user_id, emoji, Instant::now()))
            }
            CallEvent::Incoming {
                room_id,
                sender,
                ring,
                video,
                notification_id,
                remaining_ms,
            } => {
                if self.call_ui.active() {
                    return;
                }
                let name = self.display_name_in_room(room_id.as_str(), sender.as_str());
                let room_name = self
                    .rooms
                    .iter()
                    .find(|r| r.room_id == room_id.as_str())
                    .map(|r| r.name.clone())
                    .unwrap_or_default();
                if ring {
                    self.modal = Some(Modal::IncomingCall {
                        room_id: room_id.clone(),
                        sender: name.clone(),
                        video,
                        notification_id,
                        until: Instant::now() + Duration::from_millis(remaining_ms),
                    });
                    window.play_system_bell();
                }
                if !window.is_window_active() || !ring {
                    cx.show_system_notification(gpui::SystemNotification {
                        tag: SharedString::from(format!("call:{room_id}")),
                        title: tf!(
                            "{room_name} で通話が始まりました",
                            "A call started in {room_name}"
                        )
                        .into(),
                        body: tf!("{name} からの着信", "Incoming call from {name}").into(),
                        actions: vec![],
                    });
                }
            }
            CallEvent::RoomCallMembers { room_id, count } => {
                self.room_calls.insert(room_id.to_string(), count);
                // 発信者が切ったら着信表示を閉じる
                if count == 0
                    && matches!(&self.modal, Some(Modal::IncomingCall { room_id: r, .. }) if *r == room_id)
                {
                    self.modal = None;
                }
            }
            CallEvent::RingEnded { declined } => {
                self.toast(
                    if declined {
                        t!("相手が通話を拒否しました", "The call was declined")
                    } else {
                        t!("応答がありませんでした", "No answer")
                    },
                    false,
                    cx,
                );
            }
            CallEvent::Error(e) => self.toast(e, true, cx),
        }
        cx.notify();
    }

    pub fn display_name_in_room(&self, room_id: &str, user_id: &str) -> String {
        if let Some(d) = self.room_details.get(room_id)
            && let Some(m) = d.members.iter().find(|m| m.user_id == user_id)
        {
            return m.display_name.clone();
        }
        if self.account.as_ref().is_some_and(|a| a.user_id == user_id) {
            return self
                .account
                .as_ref()
                .and_then(|a| a.display_name.clone())
                .unwrap_or_else(|| user_id.to_string());
        }
        user_id
            .trim_start_matches('@')
            .split(':')
            .next()
            .unwrap_or(user_id)
            .to_string()
    }

    // ---- 操作 ----

    pub fn submit_login(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.login_busy {
            return;
        }
        let hs = self.inputs.login_hs.read(cx).text().trim().to_string();
        let user = self.inputs.login_user.read(cx).text().trim().to_string();
        let pass = Zeroizing::new(self.inputs.login_pass.read(cx).text().to_string());
        if user.is_empty() || pass.is_empty() {
            self.login_error = Some(
                t!(
                    "ユーザー名とパスワードを入力してください",
                    "Enter your username and password"
                )
                .into(),
            );
            cx.notify();
            return;
        }
        self.login_busy = true;
        self.login_error = None;
        self.core.send(Command::Login {
            homeserver: hs,
            username: user,
            password: pass,
        });
        // パスワードはすぐに入力欄から消す
        self.inputs.login_pass.update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }

    /// 返信元メッセージへスクロールする（Element と同じ）
    pub fn hover_msg(&mut self, id: Option<String>, immediate: bool, cx: &mut Context<Self>) {
        self.hover_gen += 1;
        let generation = self.hover_gen;
        if immediate {
            if self.hovered_msg != id {
                self.hovered_msg = id;
                cx.notify();
            }
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = this.update(cx, |this, cx| {
                if this.hover_gen == generation && this.hovered_msg != id {
                    this.hovered_msg = id;
                    cx.notify();
                }
            });
        }).detach();
    }

    pub fn jump_to_event(&mut self, room_id: &str, event_id: &str, cx: &mut Context<Self>) {
        let pos = self.timelines.get(room_id).and_then(|snap| {
            snap.entries.iter().position(|e| {
                matches!(e, TimelineEntry::Message(m) if m.event_id.as_deref() == Some(event_id))
            })
        });
        match pos {
            Some(ix) => {
                self.timeline_list.scroll_to(gpui::ListOffset {
                    item_ix: ix,
                    offset_in_item: px(0.),
                });
                cx.notify();
            }
            None => self.toast(
                t!(
                    "元メッセージはまだ読み込まれていません",
                    "The original message is not loaded yet"
                ),
                false,
                cx,
            ),
        }
    }

    pub fn select_room(&mut self, room_id: RoomId, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_room.as_deref() == Some(room_id.as_str()) {
            return;
        }
        // 下書きを保存
        if let Some(prev) = self.selected_room.take() {
            let text = self.inputs.composer.read(cx).text().to_string();
            if text.is_empty() {
                self.drafts.remove(&prev);
            } else {
                self.drafts.insert(prev.clone(), text);
            }
            self.core.send(Command::CloseRoom(prev));
        }
        let draft = self.drafts.get(&room_id).cloned().unwrap_or_default();
        self.inputs
            .composer
            .update(cx, |i, cx| i.set_text(draft, cx));
        self.reply_to = None;
        self.editing = None;
        // その場再生は部屋を離れたら止める
        if self.inline_video.take().is_some() {
            self.video = None;
        }
        self.selected_room = Some(room_id.clone());
        self.timeline_room = None;
        self.timeline_len = 0;
        self.timeline_list.reset(0);
        if let Some(snap) = self.timelines.get(&room_id).cloned() {
            self.on_timeline(snap, cx);
        }
        self.core.send(Command::OpenRoom(room_id.clone()));
        self.core
            .send(Command::SetFocusedRoom(Some(room_id.clone())));
        self.core.send(Command::MarkRead {
            room_id: room_id.clone(),
        });
        self.core.send(Command::LoadRoomDetails(room_id.clone()));
        if let Ok(rid) = OwnedRoomId::try_from(room_id.as_str()) {
            self.call_cmd(CallCommand::QueryRoom(rid));
        }
        if self.call_ui.active() && self.call_ui.room_id.as_deref() != Some(room_id.as_str()) {
            self.call_ui.minimized = true;
        }
        self.inputs.composer.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    fn on_composer_event(
        &mut self,
        _: &Entity<TextInput>,
        ev: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            InputEvent::Submit => self.send_composer(cx),
            InputEvent::Escape => {
                if self.editing.take().is_some() {
                    self.inputs.composer.update(cx, |i, cx| i.clear(cx));
                }
                self.reply_to = None;
                cx.notify();
            }
            InputEvent::UpOnEmpty => {
                // 直前の自分のメッセージを編集
                if let Some(room) = &self.selected_room
                    && let Some(snap) = self.timelines.get(room)
                    && let Some(m) = snap.entries.iter().rev().find_map(|e| match e {
                        TimelineEntry::Message(m) if m.is_own && m.editable => {
                            Some(m.as_ref().clone())
                        }
                        _ => None,
                    })
                {
                    self.begin_edit(m, window, cx);
                }
            }
            InputEvent::PasteImage { bytes, extension } => {
                if self.selected_room.is_some() {
                    let image = match crate::media::decode(bytes, 800, false) { Some(crate::media::MediaState::Ready(r)) => Some(r), _ => None };
                    self.open_modal(Modal::PasteImage { image, bytes: std::sync::Arc::new(bytes.clone()), extension: extension.clone() }, window, cx);
                }
                if let Some(room) = None::<String> {
                    let ext: String = extension
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect();
                    let ext = if ext.is_empty() { "png".to_string() } else { ext };
                    let path = std::env::temp_dir().join(format!(
                        "plkj-paste-{}-{}.{}",
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis())
                            .unwrap_or(0),
                        ext
                    ));
                    match std::fs::write(&path, bytes) {
                        Ok(()) => {
                            self.core.send(Command::SendFile {
                                room_id: room,
                                path,
                            });
                        }
                        Err(e) => {
                            self.toast(format!("画像を送信できませんでした: {e}"), true, cx);
                        }
                    }
                }
            }
            InputEvent::Changed => {
                if self.settings.preferences.send_typing
                    && let Some(room) = self.selected_room.clone()
                {
                    let empty = self.inputs.composer.read(cx).is_empty();
                    let recently = self
                        .typing_sent
                        .as_ref()
                        .is_some_and(|(r, at)| *r == room && at.elapsed() < Duration::from_secs(3));
                    if empty {
                        if self.typing_sent.take().is_some() {
                            self.core.send(Command::Typing {
                                room_id: room,
                                typing: false,
                            });
                        }
                    } else if !recently {
                        self.typing_sent = Some((room.clone(), Instant::now()));
                        self.core.send(Command::Typing {
                            room_id: room,
                            typing: true,
                        });
                    }
                }
                cx.notify();
            }
        }
    }

    pub fn begin_edit(&mut self, m: MessageItem, window: &mut Window, cx: &mut Context<Self>) {
        let body = m.plain_body.clone();
        self.reply_to = None;
        self.editing = Some(m);
        self.inputs.composer.update(cx, |i, cx| {
            i.set_text(body, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    /// 名前クリック等からメンションを入れる。見た目は名前、送信時にIDへ置換
    pub fn insert_mention(
        &mut self,
        name: &str,
        user_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_mentions
            .push((name.to_string(), user_id.to_string()));
        self.inputs.composer.update(cx, |i, cx| {
            i.insert_pill(name, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    pub fn send_composer(&mut self, cx: &mut Context<Self>) {
        let Some(room) = self.selected_room.clone() else {
            return;
        };
        let mut text = self.inputs.composer.read(cx).text().trim_end().to_string();
        for (name, user_id) in std::mem::take(&mut self.pending_mentions) {
            text = text.replacen(&name, &user_id, 1);
        }
        if text.trim().is_empty() {
            return;
        }
        if let Some(m) = self.editing.take() {
            if text != m.plain_body {
                self.core.send(Command::EditMessage {
                    room_id: room.clone(),
                    item_id: m.id.clone(),
                    event_id: m.event_id.clone(),
                    body: text,
                });
            }
        } else {
            let reply = self.reply_to.take().and_then(|m| m.event_id);
            self.core.send(Command::SendMessage {
                room_id: room.clone(),
                body: text,
                reply_to: reply,
            });
        }
        self.typing_sent = None;
        self.drafts.remove(&room);
        self.inputs.composer.update(cx, |i, cx| i.set_text("", cx));
        self.timeline_list.scroll_to(gpui::ListOffset {
            item_ix: self.timeline_len,
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    pub fn pick_room_avatar(&mut self, room_id: RoomId, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("選択", "Choose").into()),
        });
        let core = self.core.clone();
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    core.send(Command::SetRoomAvatar { room_id, path });
                }
            }
            Ok(Err(e)) => dialog_failed(&this, cx, e),
            _ => {}
        })
        .detach();
    }

    pub fn pick_and_send_files(&mut self, cx: &mut Context<Self>) {
        let Some(room) = self.selected_room.clone() else {
            return;
        };
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t!("送信", "Send").into()),
        });
        let core = self.core.clone();
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                for path in paths {
                    core.send(Command::SendFile {
                        room_id: room.clone(),
                        path,
                    });
                }
            }
            Ok(Err(e)) => dialog_failed(&this, cx, e),
            _ => {}
        })
        .detach();
    }

    pub fn save_media(&mut self, media: MediaRef, name: String, cx: &mut Context<Self>) {
        let dir = directories::UserDirs::new()
            .and_then(|d| d.download_dir().map(|p| p.to_path_buf()))
            .unwrap_or_else(std::env::temp_dir);
        // ファイル名のパス区切りは除く
        let safe: String = name
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '\0') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let rx = cx.prompt_for_new_path(&dir, Some(&safe));
        let core = self.core.clone();
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(dest))) => core.send(Command::SaveMedia { media, dest }),
            Ok(Err(e)) => dialog_failed(&this, cx, e),
            _ => {}
        })
        .detach();
    }

    pub fn open_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        match plkj_core::security::safe_link(url) {
            Some(u) => {
                // matrix.to / matrix: のリンクは部屋に参加・移動する
                let s = u.as_str();
                if let Some(target) = matrix_target(s) {
                    if let Some(r) = self.rooms.iter().find(|r| {
                        r.room_id == target || r.canonical_alias.as_deref() == Some(target.as_str())
                    }) {
                        let id = r.room_id.clone();
                        self.select_room(id, window, cx);
                    } else if target.starts_with('@') {
                        // 自分自身へのメンションではDM（空の部屋）を作らない
                        if self.account.as_ref().is_some_and(|a| a.user_id == target) {
                            return;
                        }
                        self.core.send(Command::CreateDm { user_id: target });
                    } else {
                        self.core.send(Command::JoinRoom(target));
                    }
                } else {
                    cx.open_url(s);
                }
            }
            None => self.toast(
                t!(
                    "安全でないリンクは開けません",
                    "This link cannot be opened because it is not safe"
                ),
                true,
                cx,
            ),
        }
    }

    pub fn open_modal(&mut self, modal: Modal, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.user_results.clear();
        for i in [
            &self.inputs.modal_a,
            &self.inputs.modal_b,
            &self.inputs.password,
        ] {
            i.update(cx, |i, cx| i.clear(cx));
        }
        let (pa, pb): (&str, &str) = match &modal {
            Modal::EditRoom { .. } => (
                t!("部屋の名前", "Room name"),
                t!("トピック", "Topic"),
            ),
            Modal::CreateRoom { .. } => (
                t!("部屋の名前", "Room name"),
                t!("トピック（任意）", "Topic (optional)"),
            ),
            Modal::JoinRoom => (
                t!(
                    "#room:example.com または !roomid:example.com",
                    "#room:example.com or !roomid:example.com"
                ),
                "",
            ),
            Modal::StartDm | Modal::Invite(_) => (
                t!(
                    "名前またはユーザーID（@user:example.com）で検索",
                    "Search by name or user ID (@user:example.com)"
                ),
                "",
            ),
            Modal::KickBan { .. } => (t!("理由（任意）", "Reason (optional)"), ""),
            Modal::RoomSearch => (
                t!("この部屋のメッセージを検索", "Search messages in this room"),
                "",
            ),
            Modal::EmojiPicker { .. } => (
                t!("絵文字を検索（例: smile）", "Search emoji (e.g. smile)"),
                "",
            ),
            _ => ("", ""),
        };
        if let Modal::EditRoom { name, topic, .. } = &modal {
            let (name, topic) = (name.clone(), topic.clone());
            self.inputs.modal_a.update(cx, |i, cx| i.set_text(&name, cx));
            self.inputs.modal_b.update(cx, |i, cx| i.set_text(&topic, cx));
        }
        if let Modal::ImageView { media: m, .. } = &modal {
            self.image_zoom = 1.0;
            self.image_pan = (0.0, 0.0);
            self.image_drag = None;
            self.request_media(m.clone(), None);
        }
        if let Modal::VideoView { media: m, .. } = &modal {
            self.video = None;
            self.inline_video = None;
            self.core.send(Command::FetchMedia {
                media: m.clone(),
                thumbnail: None,
            });
        }
        self.inputs
            .modal_a
            .update(cx, |i, cx| i.set_placeholder(pa, cx));
        self.inputs
            .modal_b
            .update(cx, |i, cx| i.set_placeholder(pb, cx));
        let focus_password = matches!(modal, Modal::DeleteDevice(_) | Modal::ResetIdentity);
        let focus_recovery = matches!(modal, Modal::Recover);
        self.modal = Some(modal);
        if focus_password {
            self.inputs.password.update(cx, |i, cx| i.focus(window, cx));
        } else if focus_recovery {
            self.inputs.recovery.update(cx, |i, cx| i.focus(window, cx));
        } else if !pa.is_empty() {
            self.inputs.modal_a.update(cx, |i, cx| i.focus(window, cx));
        }
        cx.notify();
    }

    fn on_modal_input_changed(&mut self, cx: &mut Context<Self>) {
        if matches!(self.modal, Some(Modal::StartDm) | Some(Modal::Invite(_))) {
            let term = self.inputs.modal_a.read(cx).text().trim().to_string();
            if term.len() >= 2 {
                self.core.send(Command::SearchUsers(term));
            } else {
                self.user_results.clear();
            }
        }
        cx.notify();
    }

    pub fn submit_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.clone() else {
            return;
        };
        let a = self.inputs.modal_a.read(cx).text().trim().to_string();
        let b = self.inputs.modal_b.read(cx).text().trim().to_string();
        match modal {
            Modal::CreateRoom { encrypted } => {
                if a.is_empty() {
                    return;
                }
                self.core.send(Command::CreateRoom {
                    name: a,
                    topic: (!b.is_empty()).then_some(b),
                    encrypted,
                });
            }
            Modal::JoinRoom => {
                if a.is_empty() {
                    return;
                }
                self.core.send(Command::JoinRoom(a));
            }
            Modal::StartDm => {
                let target = self
                    .user_results
                    .first()
                    .map(|u| u.user_id.clone())
                    .unwrap_or(a);
                if !target.starts_with('@') {
                    self.toast(
                        t!(
                            "ユーザーIDは @user:example.com の形式です",
                            "User IDs look like @user:example.com"
                        ),
                        true,
                        cx,
                    );
                    return;
                }
                self.core.send(Command::CreateDm { user_id: target });
            }
            Modal::Invite(room_id) => {
                let target = self
                    .user_results
                    .first()
                    .map(|u| u.user_id.clone())
                    .unwrap_or(a);
                if !target.starts_with('@') {
                    self.toast(
                        t!(
                            "ユーザーIDは @user:example.com の形式です",
                            "User IDs look like @user:example.com"
                        ),
                        true,
                        cx,
                    );
                    return;
                }
                self.core.send(Command::Invite {
                    room_id: room_id.clone(),
                    user_id: target,
                });
                self.core.send(Command::LoadRoomDetails(room_id));
            }
            Modal::KickBan {
                room_id,
                user_id,
                ban,
            } => {
                let reason = (!a.is_empty()).then_some(a);
                if ban {
                    self.core.send(Command::Ban {
                        room_id: room_id.clone(),
                        user_id,
                        reason,
                    });
                } else {
                    self.core.send(Command::Kick {
                        room_id: room_id.clone(),
                        user_id,
                        reason,
                    });
                }
                self.core.send(Command::LoadRoomDetails(room_id));
            }
            Modal::DeleteDevice(device_id) => {
                let pw = Zeroizing::new(self.inputs.password.read(cx).text().to_string());
                if pw.is_empty() {
                    return;
                }
                self.core.send(Command::DeleteDevice {
                    device_id,
                    password: pw,
                });
                self.inputs.password.update(cx, |i, cx| i.clear(cx));
            }
            Modal::ResetIdentity => {
                let pw = Zeroizing::new(self.inputs.password.read(cx).text().to_string());
                if pw.is_empty() {
                    return;
                }
                self.core.send(Command::ResetIdentity { password: pw });
                self.inputs.password.update(cx, |i, cx| i.clear(cx));
            }
            Modal::EditRoom { room_id, name, topic } => {
                if !a.is_empty() && a != name {
                    self.core.send(Command::SetRoomName { room_id: room_id.clone(), name: a });
                }
                if b != topic {
                    self.core.send(Command::SetRoomTopic { room_id, topic: b });
                }
            }
            Modal::PasteImage { bytes, extension, .. } => {
                if let Some(room) = self.selected_room.clone() {
                    let ext: String = extension.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                    let ext = if ext.is_empty() { "png".to_string() } else { ext };
                    let path = std::env::temp_dir().join(format!("plkj-paste-{}-{}.{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0), ext));
                    match std::fs::write(&path, bytes.as_slice()) {
                        Ok(()) => self.core.send(Command::SendFile { room_id: room, path }),
                        Err(e) => self.toast(format!("画像を送信できませんでした: {e}"), true, cx),
                    }
                }
            }
            Modal::DropFiles { room_id, paths } => {
                for path in paths {
                    self.core.send(Command::SendFile { room_id: room_id.clone(), path });
                }
            }
            Modal::ConfirmLeave(room_id) => self.core.send(Command::LeaveRoom(room_id)),
            Modal::ConfirmLogout { .. } => self.core.send(Command::Logout),
            Modal::ConfirmRedact {
                room_id,
                item_id,
                event_id,
            } => self.core.send(Command::Redact {
                room_id,
                item_id,
                event_id,
            }),
            _ => {}
        }
        self.modal = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn submit_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = Zeroizing::new(self.inputs.recovery.read(cx).text().trim().to_string());
        if key.is_empty() {
            return;
        }
        self.core.send(Command::Recover { key });
        // リカバリーキーは保存しない。入力欄からもすぐ消す。
        self.inputs.recovery.update(cx, |i, cx| i.clear(cx));
        if matches!(
            self.modal,
            Some(Modal::Recover) | Some(Modal::VerifyThisDevice)
        ) {
            self.modal = None;
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn save_display_name(&mut self, cx: &mut Context<Self>) {
        let name = self.inputs.display_name.read(cx).text().trim().to_string();
        if !name.is_empty() {
            self.core.send(Command::SetDisplayName(name));
        }
    }

    pub fn add_keyword(&mut self, cx: &mut Context<Self>) {
        let k = self.inputs.keyword.read(cx).text().trim().to_string();
        if k.is_empty() || self.settings.notifications.keywords.contains(&k) {
            return;
        }
        let mut s = self.settings.clone();
        s.notifications.keywords.push(k);
        self.settings = s;
        self.core
            .send(Command::UpdateSettings(Box::new(self.settings.clone())));
        self.inputs.keyword.update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }

    /// タイムライン上の動画をその場で再生/一時停止する。別の動画を再生したら前のは止まる。
    pub fn toggle_inline_video(
        &mut self,
        item_id: String,
        media: MediaRef,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let same = self
            .inline_video
            .as_ref()
            .is_some_and(|(id, _, _)| *id == item_id);
        if same {
            if let Some(v) = &mut self.video {
                v.toggle();
                cx.notify();
            }
            // 読み込み中（video未生成）の再クリックは何もしない
            return;
        }
        self.video = None;
        self.inline_video = Some((item_id, media.clone(), name));
        self.core.send(Command::FetchMedia {
            media,
            thumbnail: None,
        });
        cx.notify();
    }

    pub fn save_device_name(&mut self, cx: &mut Context<Self>) {
        let Some(device_id) = self.renaming_device.take() else {
            return;
        };
        let name = self.inputs.device_name.read(cx).text().trim().to_string();
        if !name.is_empty() {
            self.core.send(Command::RenameDevice { device_id, name });
            self.core.send(Command::LoadDevices);
        }
        cx.notify();
    }

    pub fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capturing_hotkey.take().is_some() {
        } else if self.menu.take().is_some() {
        } else if let Some(m) = self.modal.take() {
            if matches!(m, Modal::VideoView { .. }) {
                self.video = None;
            }
            if let (Modal::Verification, Some(v)) = (&m, &self.verification) {
                let flow = flow_of(v);
                let active = !matches!(
                    v,
                    VerificationView::Done { .. } | VerificationView::Cancelled { .. }
                );
                if active && let (Some(flow), Some(acc)) = (flow, &self.account) {
                    let user_id = self
                        .verification_peer
                        .clone()
                        .unwrap_or_else(|| acc.user_id.clone());
                    self.core.send(Command::CancelVerification {
                        user_id,
                        flow_id: flow,
                    });
                }
                self.verification = None;
            }
        } else if self.settings_open {
            self.settings_open = false;
        } else if self.show_info {
            self.show_info = false;
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn open_settings(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.menu = None;
        self.settings_open = true;
        self.settings_tab = tab;
        self.on_settings_tab(tab, cx);
        cx.notify();
    }

    pub fn on_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        match tab {
            SettingsTab::Account => {
                // 保存せずに閉じた編集は破棄して、現在の表示名を出す
                let name = self
                    .account
                    .as_ref()
                    .and_then(|a| a.display_name.clone())
                    .unwrap_or_default();
                self.inputs
                    .display_name
                    .update(cx, |i, cx| i.set_text(name, cx));
            }
            SettingsTab::Sessions => self.core.send(Command::LoadDevices),
            SettingsTab::Security => self.core.send(Command::LoadIgnoredUsers),
            SettingsTab::Encryption => self.core.send(Command::RefreshEncryptionStatus),
            SettingsTab::VoiceVideo => self.call_cmd(CallCommand::RefreshDevices),
            _ => {}
        }
    }

    /// ホットキーの割り当て入力（アプリ内でのみ。登録したら OS のホットキーに戻る）
    pub fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // 範囲選択中は Cmd/Ctrl+C でコピー
        let k = &ev.keystroke;
        if (k.modifiers.platform || k.modifiers.control)
            && k.key == "c"
            && self.capturing_hotkey.is_none()
            && let Some(sel) = &self.text_selection
        {
            let text = sel.selected_text().to_string();
            if !text.is_empty() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                cx.stop_propagation();
                return;
            }
        }
        if k.key == "escape" && self.text_selection.is_some() {
            self.text_selection = None;
            cx.notify();
            return;
        }
        let Some(action) = self.capturing_hotkey else {
            return;
        };
        let k = &ev.keystroke;
        if matches!(
            k.key.as_str(),
            "shift" | "control" | "alt" | "platform" | "function" | "cmd" | "ctrl"
        ) {
            return;
        }
        if k.key == "escape" {
            self.capturing_hotkey = None;
            cx.notify();
            return;
        }
        let mut parts = Vec::new();
        if k.modifiers.control {
            parts.push("ctrl".to_string());
        }
        if k.modifiers.alt {
            parts.push("alt".to_string());
        }
        if k.modifiers.shift {
            parts.push("shift".to_string());
        }
        if k.modifiers.platform {
            parts.push("super".to_string());
        }
        parts.push(k.key.clone());
        let binding = parts.join("+");
        match plkj_hotkeys::normalize(&binding) {
            Ok(norm) => {
                let mut map = self.effective_bindings();
                map.insert(action.key().to_string(), Some(norm.clone()));
                let conflicts = plkj_hotkeys::find_conflicts(&map);
                if let Some((a, b)) = conflicts.first() {
                    self.toast(
                        tf!(
                            "「{}」と「{}」が同じキーになります",
                            "\"{}\" and \"{}\" use the same keys",
                            a.label_ja(),
                            b.label_ja()
                        ),
                        true,
                        cx,
                    );
                } else {
                    self.settings
                        .hotkeys
                        .bindings
                        .insert(action.key().to_string(), Some(norm));
                    self.core
                        .send(Command::UpdateSettings(Box::new(self.settings.clone())));
                    self.apply_hotkeys();
                }
            }
            Err(e) => self.toast(e.to_string(), true, cx),
        }
        self.capturing_hotkey = None;
        cx.stop_propagation();
        cx.notify();
    }

    /// 左の部屋一覧に出す部屋（スペース・フィルター・検索を適用）
    pub fn visible_rooms(&self, cx: &App) -> Vec<RoomSummary> {
        let q = self.inputs.search.read(cx).text().trim().to_lowercase();
        let space_children: Option<HashSet<&str>> = self.selected_space.as_ref().and_then(|s| {
            self.spaces
                .iter()
                .find(|sp| &sp.room_id == s)
                .map(|sp| sp.children.iter().map(String::as_str).collect())
        });
        let mut list: Vec<RoomSummary> = self
            .rooms
            .iter()
            .filter(|r| !r.is_space)
            .filter(|r| match &space_children {
                Some(set) => {
                    set.contains(r.room_id.as_str())
                        || r.parent_spaces
                            .iter()
                            .any(|p| Some(p) == self.selected_space.as_ref())
                }
                None => true,
            })
            .filter(|r| match self.filter {
                None => true,
                Some(RoomFilter::Unread) => r.is_unread() || r.membership == Membership::Invited,
                Some(RoomFilter::People) => r.is_dm,
                Some(RoomFilter::Rooms) => !r.is_dm,
                Some(RoomFilter::Mentions) => r.unread_mentions > 0,
            })
            .filter(|r| {
                q.is_empty()
                    || r.name.to_lowercase().contains(&q)
                    || r.canonical_alias
                        .as_deref()
                        .is_some_and(|a| a.to_lowercase().contains(&q))
                    || r.room_id.to_lowercase() == q
            })
            .cloned()
            .collect();
        match self.settings.sidebar.sort {
            plkj_core::settings::RoomSort::Recent => {
                list.sort_by(|a, b| b.last_activity.cmp(&a.last_activity))
            }
            plkj_core::settings::RoomSort::Name => list.sort_by_key(|a| a.name.to_lowercase()),
        }
        list
    }

    pub fn current_room(&self) -> Option<&RoomSummary> {
        let id = self.selected_room.as_ref()?;
        self.rooms.iter().find(|r| &r.room_id == id)
    }
}

fn window_has_focus_room(this: &AppView) -> bool {
    this.selected_room.is_some() && !this.settings_open
}

fn entry_key(e: &TimelineEntry) -> Option<String> {
    match e {
        TimelineEntry::Message(m) => Some(m.id.clone()),
        TimelineEntry::State { id, .. }
        | TimelineEntry::DateDivider { id, .. }
        | TimelineEntry::Call { id, .. } => Some(id.clone()),
        _ => None,
    }
}

pub fn flow_of(v: &VerificationView) -> Option<String> {
    match v {
        VerificationView::Incoming { flow_id, .. }
        | VerificationView::Requested { flow_id, .. }
        | VerificationView::Ready { flow_id }
        | VerificationView::Emojis { flow_id, .. }
        | VerificationView::WaitingForOther { flow_id }
        | VerificationView::Done { flow_id }
        | VerificationView::Cancelled { flow_id, .. } => Some(flow_id.clone()),
    }
}

/// matrix.to / matrix: リンクの対象（部屋 ID・エイリアス・ユーザー ID）
pub fn matrix_target(url: &str) -> Option<String> {
    if let Some(rest) = url.strip_prefix("https://matrix.to/#/") {
        let target = rest.split(['?', '/']).next()?;
        let decoded = target
            .replace("%23", "#")
            .replace("%21", "!")
            .replace("%40", "@")
            .replace("%3A", ":")
            .replace("%3a", ":");
        return Some(decoded);
    }
    if let Some(rest) = url.strip_prefix("matrix:") {
        let mut it = rest.split(['?']).next()?.split('/');
        let kind = it.next()?;
        let id = it.next()?;
        return match kind {
            "r" => Some(format!("#{id}")),
            "roomid" => Some(format!("!{id}")),
            "u" => Some(format!("@{id}")),
            _ => None,
        };
    }
    None
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Theme>().clone();
        crate::widgets::suppress_tooltips(self.menu.is_some());
        let content = match self.screen {
            Screen::Loading => self.render_loading(&t).into_any_element(),
            Screen::Login => self.render_login(window, cx).into_any_element(),
            Screen::Main => self.render_main(window, cx).into_any_element(),
        };
        div()
            .id("root")
            .key_context("Root")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if this.screen == Screen::Main {
                    this.settings_open = false;
                    this.inputs.search.update(cx, |i, cx| i.focus(window, cx));
                    cx.notify();
                }
            }))
            .on_action(
                cx.listener(|this, _: &CloseOverlay, window, cx| this.close_overlay(window, cx)),
            )
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                if this.screen == Screen::Main && !this.settings_open {
                    let tab = this.settings_tab;
                    this.open_settings(tab, cx);
                }
            }))
            .capture_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .relative()
            .bg(t.bg)
            .text_color(t.text)
            .text_size(px(t.font_size))
            .font(crate::theme::ui_font())
            .child(content)
            .when(self.settings_open && self.screen == Screen::Main, |d| {
                d.child(self.render_settings(window, cx))
            })
            .when_some(self.modal.clone(), |d, m| {
                d.child(self.render_modal(m, window, cx))
            })
            .when_some(self.menu.clone(), |d, m| {
                d.child(self.render_menu(m, window, cx))
            })
            .child(self.render_toasts(&t, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_links() {
        assert_eq!(
            matrix_target("https://matrix.to/#/%23rust:matrix.org").as_deref(),
            Some("#rust:matrix.org")
        );
        assert_eq!(
            matrix_target("https://matrix.to/#/@alice:example.com").as_deref(),
            Some("@alice:example.com")
        );
        assert_eq!(
            matrix_target("matrix:r/rust:matrix.org").as_deref(),
            Some("#rust:matrix.org")
        );
        assert_eq!(
            matrix_target("matrix:u/alice:example.com?action=chat").as_deref(),
            Some("@alice:example.com")
        );
        assert_eq!(matrix_target("https://example.com"), None);
    }
}

/// ファイル選択・保存ダイアログを開けなかったとき（Linux では xdg-desktop-portal が必要）
pub fn dialog_failed(this: &gpui::WeakEntity<AppView>, cx: &mut gpui::AsyncApp, e: anyhow::Error) {
    tracing::warn!("file dialog failed: {e:#}");
    let _ = this.update(cx, |this, cx| {
        this.toast(
            if cfg!(target_os = "linux") {
                t!(
                    "ファイル選択画面を開けません。xdg-desktop-portal が必要です",
                    "Cannot open the file dialog. xdg-desktop-portal is required"
                )
            } else {
                t!(
                    "ファイル選択画面を開けません",
                    "Cannot open the file dialog"
                )
            },
            true,
            cx,
        )
    });
}

#[cfg(test)]
mod selection_tests {
    use super::TextSelection;

    fn sel(anchor: usize, head: usize) -> TextSelection {
        TextSelection {
            msg_id: "m".into(),
            block: 0,
            anchor,
            head,
            text: "こんにちは世界".into(),
        }
    }

    #[test]
    fn forward_and_backward() {
        assert_eq!(sel(0, 6).selected_text(), "こん");
        assert_eq!(sel(6, 0).selected_text(), "こん");
        assert!(sel(3, 3).range().is_empty());
    }
}
