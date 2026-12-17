//! 通話エンジン。UI からの `CallCommand` を受けて MatrixRTC / LiveKit を操作し、
//! 状態を `CallEvent` で返す。core と同じ tokio ランタイム上で動く。

use plkj_i18n::{t, tf};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use futures::StreamExt;
use livekit::{
    ConnectionState, Room as LkRoom, RoomEvent, RoomOptions,
    e2ee::{
        E2eeOptions, EncryptionType,
        key_provider::{KeyDerivationAlgorithm, KeyProvider, KeyProviderOptions},
    },
    id::ParticipantIdentity,
    options::TrackPublishOptions,
    prelude::*,
    webrtc::{video_source::RtcVideoSource, video_stream::native::NativeVideoStream},
};
use matrix_sdk::{
    Client, Room as MxRoom, RoomMemberships,
    deserialized_responses::EncryptionInfo,
    ruma::{
        OwnedDeviceId, OwnedEventId, OwnedRoomId, OwnedUserId,
        api::client::delayed_events::update_delayed_event::UpdateAction,
        events::{
            AnySyncTimelineEvent, AnyToDeviceEvent, AnyToDeviceEventContent, ToDeviceEventType,
        },
        serde::Raw,
        to_device::DeviceIdOrAllDevices,
    },
};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::{
    capture::{self, CameraDevice, CaptureThread, ScreenSource},
    keys::{self, KEY_RING_SIZE, MediaKey, ReceivedKey},
    rtc::{self, LivekitTransport, RtcError, RtcMember},
};

/// 遅延 leave（MSC4140）の遅延時間と更新間隔（matrix-js-sdk と同じ）
const DELAYED_LEAVE_MS: u64 = 8_000;
const DELAYED_RESTART_MS: u64 = 5_000;
/// 新しい鍵を使い始めるまでの待ち時間 / 新規参加者に既存鍵を渡せる鍵の古さ
const USE_KEY_DELAY: Duration = Duration::from_millis(1_000);
const KEY_ROTATION_GRACE: Duration = Duration::from_secs(10);
/// 受信映像の最大幅（UI 表示用）
const MAX_FRAME_WIDTH: u32 = 1280;
const FRAME_INTERVAL: Duration = Duration::from_millis(1000 / 30);

pub const REACTION_EVENT: &str = "io.element.call.reaction";
pub const RTC_NOTIFICATION_EVENT: &str = "org.matrix.msc4075.rtc.notification";
pub const CALL_NOTIFY_EVENT: &str = "org.matrix.msc4075.call.notify";
/// 着信の拒否（MSC4310）
pub const RTC_DECLINE_EVENT: &str = "org.matrix.msc4310.rtc.decline";
const RTC_DECLINE_EVENT_STABLE: &str = "m.rtc.decline";
/// 呼び出しを鳴らす時間
const RING_LIFETIME_MS: u64 = 30_000;
pub const RAISE_HAND_KEY: &str = "🖐️";
/// Element Call と同じリアクション
pub const REACTIONS: &[(&str, &str)] = &[
    ("👍", "thumbsup"),
    ("🎉", "party"),
    ("👏", "clapping"),
    ("🤘", "rock"),
    ("😂", "laugh"),
    ("❤️", "heart"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallPhase {
    Idle,
    Connecting,
    Connected,
    Reconnecting,
    /// 終了（理由があればエラー文）
    Ended(Option<String>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParticipantView {
    pub user_id: String,
    pub device_id: String,
    pub is_local: bool,
    /// LiveKit 上で接続済みか
    pub connected: bool,
    pub speaking: bool,
    pub audio_muted: bool,
    /// 映像のキー（`CallEvent::Frame` の key と対応）
    pub camera: Option<String>,
    pub screen: Option<String>,
    pub hand_raised: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalMedia {
    pub mic_muted: bool,
    pub deafened: bool,
    pub push_to_talk: bool,
    pub ptt_pressed: bool,
    pub camera_on: bool,
    pub screen_on: bool,
    pub hand_raised: bool,
    pub noise_suppression: bool,
    pub echo_cancellation: bool,
}

impl Default for LocalMedia {
    fn default() -> Self {
        Self {
            mic_muted: false,
            deafened: false,
            push_to_talk: false,
            ptt_pressed: false,
            camera_on: false,
            screen_on: false,
            hand_raised: false,
            noise_suppression: true,
            echo_cancellation: true,
        }
    }
}

impl LocalMedia {
    /// 実際にマイクを送っているか
    pub fn transmitting(&self) -> bool {
        !self.deafened
            && if self.push_to_talk {
                self.ptt_pressed
            } else {
                !self.mic_muted
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaDevices {
    pub microphones: Vec<AudioDevice>,
    pub speakers: Vec<AudioDevice>,
    pub cameras: Vec<CameraDevice>,
    pub selected_microphone: Option<String>,
    pub selected_speaker: Option<String>,
    pub selected_camera: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct VideoFrameData {
    pub key: String,
    pub width: u32,
    pub height: u32,
    /// メモリ順 B,G,R,A
    pub bgra: Arc<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub enum CallEvent {
    Phase {
        room_id: Option<OwnedRoomId>,
        phase: CallPhase,
    },
    Participants(Vec<ParticipantView>),
    Local(LocalMedia),
    Frame(VideoFrameData),
    FrameEnded(String),
    Devices(MediaDevices),
    ScreenSources(Vec<ScreenSource>),
    Reaction {
        user_id: String,
        emoji: String,
    },
    /// 着信（MSC4075）
    Incoming {
        room_id: OwnedRoomId,
        sender: OwnedUserId,
        ring: bool,
        video: bool,
        notification_id: OwnedEventId,
        remaining_ms: u64,
    },
    /// 呼び出しが相手の応答なしで終わった（declined: 相手が拒否した）
    RingEnded {
        declined: bool,
    },
    /// 部屋ごとの通話参加人数（ルーム一覧・ヘッダーの表示用）
    RoomCallMembers {
        room_id: OwnedRoomId,
        count: usize,
    },
    Error(String),
}

#[derive(Clone, Debug)]
pub enum CallCommand {
    Join {
        room_id: OwnedRoomId,
        video: bool,
        ring: bool,
    },
    Leave,
    SetMicMuted(bool),
    ToggleMic,
    SetDeafened(bool),
    ToggleDeafen,
    SetPushToTalkMode(bool),
    /// プッシュトゥトーク（押している間だけ送信）
    PushToTalk(bool),
    /// プッシュトゥミュート（押している間だけミュート）
    PushToMute(bool),
    SetCamera(bool),
    ToggleCamera,
    SetScreenShare {
        on: bool,
        source: Option<ScreenSource>,
    },
    ListScreenSources,
    RefreshDevices,
    SelectMicrophone(String),
    SelectSpeaker(String),
    SelectCamera(u32),
    SetAudioProcessing {
        noise_suppression: bool,
        echo_cancellation: bool,
    },
    SendReaction(String),
    SetHandRaised(bool),
    /// 部屋の通話参加人数を調べる
    QueryRoom(OwnedRoomId),
    /// 着信を拒否する（MSC4310）
    Decline {
        room_id: OwnedRoomId,
        notification_id: OwnedEventId,
    },
}

pub struct CallHandle {
    pub commands: Sender<CallCommand>,
    pub events: Receiver<CallEvent>,
}

enum Internal {
    Key(ReceivedKey),
    Lk {
        conn: String,
        event: RoomEvent,
    },
    CaptureEnded {
        screen: bool,
        error: Option<String>,
    },
    Reaction {
        room_id: OwnedRoomId,
        user_id: String,
        emoji: String,
        raise_hand: Option<(String, bool)>,
    },
    Redacted {
        room_id: OwnedRoomId,
        redacts: String,
    },
    Incoming {
        room_id: OwnedRoomId,
        sender: OwnedUserId,
        ring: bool,
        video: bool,
        notification_id: OwnedEventId,
        remaining_ms: u64,
    },
    Declined {
        room_id: OwnedRoomId,
        sender: OwnedUserId,
        notification_id: String,
    },
    MembershipEvent(OwnedRoomId),
}

/// エンジンを起動する
pub fn start(client: Client, rt: &tokio::runtime::Handle, initial: LocalMedia) -> CallHandle {
    let (cmd_tx, cmd_rx) = async_channel::unbounded();
    let (ev_tx, ev_rx) = async_channel::unbounded();
    let (in_tx, in_rx) = async_channel::unbounded();
    install_handlers(&client, in_tx.clone());
    let engine = Engine {
        client,
        events: ev_tx,
        internal: in_tx,
        local: initial,
        devices: MediaDevices::default(),
        call: None,
        key_cache: HashMap::new(),
        audio: None,
    };
    rt.spawn(engine.run(cmd_rx, in_rx));
    CallHandle {
        commands: cmd_tx,
        events: ev_rx,
    }
}

fn install_handlers(client: &Client, tx: Sender<Internal>) {
    // 通話鍵（to-device）。Olm で暗号化されていないものは拒否する。
    let t = tx.clone();
    client.add_event_handler(
        move |ev: Raw<AnyToDeviceEvent>, info: Option<EncryptionInfo>| {
            let t = t.clone();
            async move {
                let Ok(v) = serde_json::from_str::<Value>(ev.json().get()) else {
                    return;
                };
                let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or_default();
                if ty != keys::LEGACY_KEY_EVENT && ty != keys::STABLE_KEY_EVENT {
                    return;
                }
                let sender = v.get("sender").and_then(|s| s.as_str()).unwrap_or_default();
                match keys::parse_to_device(
                    sender,
                    v.get("content").unwrap_or(&Value::Null),
                    info.is_some(),
                ) {
                    Ok(k) => {
                        let _ = t.send(Internal::Key(k)).await;
                    }
                    Err(e) => tracing::warn!(%sender, "call key rejected: {e}"),
                }
            }
        },
    );

    // リアクション・挙手・着信・参加イベントの変化
    let t = tx;
    client.add_event_handler(move |ev: Raw<AnySyncTimelineEvent>, room: MxRoom| {
        let t = t.clone();
        async move {
            let Ok(v) = serde_json::from_str::<Value>(ev.json().get()) else {
                return;
            };
            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or_default();
            let sender = v
                .get("sender")
                .and_then(|s| s.as_str())
                .unwrap_or_default()
                .to_string();
            let content = v.get("content").cloned().unwrap_or(Value::Null);
            let room_id = room.room_id().to_owned();
            let origin = v
                .get("origin_server_ts")
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            let event_id = v
                .get("event_id")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string();
            match ty {
                rtc::CALL_MEMBER_EVENT => {
                    let _ = t.send(Internal::MembershipEvent(room_id)).await;
                }
                REACTION_EVENT => {
                    if let Some(emoji) = content.get("emoji").and_then(|e| e.as_str()) {
                        let _ = t
                            .send(Internal::Reaction {
                                room_id,
                                user_id: sender,
                                emoji: emoji.to_string(),
                                raise_hand: None,
                            })
                            .await;
                    }
                }
                "m.reaction" => {
                    let rel = content.get("m.relates_to");
                    let key = rel
                        .and_then(|r| r.get("key"))
                        .and_then(|k| k.as_str())
                        .unwrap_or_default();
                    if key.trim_end_matches('\u{fe0f}')
                        == RAISE_HAND_KEY.trim_end_matches('\u{fe0f}')
                    {
                        let target = rel
                            .and_then(|r| r.get("event_id"))
                            .and_then(|k| k.as_str())
                            .unwrap_or_default();
                        let _ = t
                            .send(Internal::Reaction {
                                room_id,
                                user_id: sender,
                                emoji: RAISE_HAND_KEY.into(),
                                raise_hand: Some((format!("{target}|{event_id}"), true)),
                            })
                            .await;
                    }
                }
                "m.room.redaction" => {
                    let redacts = v
                        .get("redacts")
                        .or_else(|| content.get("redacts"))
                        .and_then(|r| r.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let _ = t.send(Internal::Redacted { room_id, redacts }).await;
                }
                RTC_NOTIFICATION_EVENT | CALL_NOTIFY_EVENT => {
                    if room
                        .client()
                        .user_id()
                        .is_some_and(|me| me.as_str() == sender)
                    {
                        return;
                    }
                    let now = rtc::now_ms();
                    let (ring, live) = if ty == RTC_NOTIFICATION_EVENT {
                        let sender_ts = content
                            .get("sender_ts")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(origin);
                        let lifetime = content
                            .get("lifetime")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(30_000);
                        let basis = if sender_ts.saturating_sub(origin) > 20_000 {
                            origin
                        } else {
                            sender_ts
                        };
                        let expiry = (basis + lifetime).min(now + 120_000);
                        (
                            content.get("notification_type").and_then(|x| x.as_str())
                                == Some("ring"),
                            expiry.saturating_sub(now),
                        )
                    } else {
                        (
                            content.get("notify_type").and_then(|x| x.as_str()) == Some("ring"),
                            (origin + 30_000).saturating_sub(now),
                        )
                    };
                    let remaining_ms = live;
                    let live = remaining_ms > 0;
                    if !live || !mentions_me(&room, &content) {
                        return;
                    }
                    let video = content
                        .get("m.call.intent")
                        .and_then(|x| x.as_str())
                        .is_some_and(|i| i.contains("video"));
                    if let (Ok(sender), Ok(notification_id)) = (
                        OwnedUserId::try_from(sender),
                        OwnedEventId::try_from(event_id),
                    ) {
                        let _ = t
                            .send(Internal::Incoming {
                                room_id,
                                sender,
                                ring,
                                video,
                                notification_id,
                                remaining_ms,
                            })
                            .await;
                    }
                }
                RTC_DECLINE_EVENT | RTC_DECLINE_EVENT_STABLE => {
                    let rel = content.get("m.relates_to");
                    if rel.and_then(|r| r.get("rel_type")).and_then(|x| x.as_str())
                        != Some("m.reference")
                    {
                        return;
                    }
                    let target = rel
                        .and_then(|r| r.get("event_id"))
                        .and_then(|x| x.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if let Ok(sender) = OwnedUserId::try_from(sender) {
                        let _ = t
                            .send(Internal::Declined {
                                room_id,
                                sender,
                                notification_id: target,
                            })
                            .await;
                    }
                }
                _ => {}
            }
        }
    });
}

fn mentions_me(room: &MxRoom, content: &Value) -> bool {
    let Some(m) = content.get("m.mentions") else {
        return true;
    };
    if m.get("room").and_then(|r| r.as_bool()) == Some(true) {
        return true;
    }
    let me = room
        .client()
        .user_id()
        .map(|u| u.to_string())
        .unwrap_or_default();
    m.get("user_ids")
        .and_then(|u| u.as_array())
        .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(me.as_str())))
}

struct Connection {
    room: Arc<LkRoom>,
    task: JoinHandle<()>,
    /// この接続で自分が使う identity
    identity: String,
    publishing: bool,
}

struct SharedWith {
    user_id: String,
    device_id: String,
    created_ts: u64,
}

struct OutboundKey {
    key: MediaKey,
    created: Instant,
    shared_with: Vec<SharedWith>,
}

struct VideoTask {
    identity: String,
    source: TrackSource,
    task: JoinHandle<()>,
}

struct ActiveCall {
    room: MxRoom,
    video_intent: bool,
    own_transport: LivekitTransport,
    key_provider: KeyProvider,
    outbound: OutboundKey,
    /// (使い始める時刻, インデックス, 鍵)
    pending_rollout: Option<(Instant, i32, Vec<u8>)>,
    connections: HashMap<String, Connection>,
    members: Vec<RtcMember>,
    delay_id: Option<String>,
    last_restart: Instant,
    membership_sent: Instant,
    created_ts: u64,
    membership_event_id: Option<OwnedEventId>,
    hand_event_id: Option<OwnedEventId>,
    mic: Option<LocalAudioTrack>,
    camera: Option<(CaptureThread, TrackSid, LocalVideoTrack)>,
    screen: Option<(CaptureThread, TrackSid, LocalVideoTrack)>,
    speaking: HashSet<String>,
    muted: HashSet<String>,
    connected: HashSet<String>,
    video_tasks: HashMap<String, VideoTask>,
    remote_audio: HashMap<String, RemoteAudioTrack>,
    /// 挙手: (user_id, 挙手リアクションの event_id)
    hands: HashMap<String, String>,
    /// 参加イベント event_id → user_id:device_id
    membership_ids: HashMap<String, String>,
    last_members_poll: Instant,
    /// SFU から受け取った JWT の sub（自分の LiveKit identity）
    jwt_sub: Option<String>,
    /// 送信の暗号化に使っている鍵インデックス
    active_key_index: i32,
    /// 相手を呼び出し中（DM で最初に参加したとき）
    ringing: Option<Ringing>,
}

struct Ringing {
    notification_id: OwnedEventId,
    recipient: OwnedUserId,
    deadline: Instant,
}

struct Engine {
    client: Client,
    events: Sender<CallEvent>,
    internal: Sender<Internal>,
    local: LocalMedia,
    devices: MediaDevices,
    call: Option<ActiveCall>,
    /// 通話参加前に届いた鍵（room_id → 鍵）
    key_cache: HashMap<String, Vec<ReceivedKey>>,
    audio: Option<PlatformAudio>,
}

impl Engine {
    async fn run(mut self, cmds: Receiver<CallCommand>, internal: Receiver<Internal>) {
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        self.emit(CallEvent::Local(self.local.clone()));
        loop {
            tokio::select! {
                cmd = cmds.recv() => match cmd {
                    Ok(cmd) => self.handle_command(cmd).await,
                    Err(_) => break,
                },
                msg = internal.recv() => if let Ok(msg) = msg { self.handle_internal(msg).await },
                _ = tick.tick() => self.on_tick().await,
            }
        }
        self.leave(None).await;
    }

    fn emit(&self, ev: CallEvent) {
        let _ = self.events.try_send(ev);
    }

    fn error(&self, msg: impl Into<String>) {
        self.emit(CallEvent::Error(msg.into()));
    }

    fn emit_local(&self) {
        self.emit(CallEvent::Local(self.local.clone()));
    }

    async fn handle_command(&mut self, cmd: CallCommand) {
        match cmd {
            CallCommand::Join {
                room_id,
                video,
                ring,
            } => {
                if self
                    .call
                    .as_ref()
                    .is_some_and(|c| c.room.room_id() == room_id)
                {
                    return;
                }
                self.leave(None).await;
                self.emit(CallEvent::Phase {
                    room_id: Some(room_id.clone()),
                    phase: CallPhase::Connecting,
                });
                match self.join(&room_id, video, ring).await {
                    Ok(()) => {
                        self.emit(CallEvent::Phase {
                            room_id: Some(room_id.clone()),
                            phase: CallPhase::Connected,
                        });
                        if video && !self.local.camera_on {
                            self.set_camera(true).await;
                        }
                        self.emit_participants();
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        tracing::warn!("通話に参加できませんでした: {msg}");
                        self.leave(Some(msg)).await;
                    }
                }
            }
            CallCommand::Leave => self.leave(None).await,
            CallCommand::SetMicMuted(m) => {
                self.local.mic_muted = m;
                if !m {
                    self.local.deafened = false;
                    self.apply_deafen();
                }
                self.apply_mic();
            }
            CallCommand::ToggleMic => {
                let m = !self.local.mic_muted;
                Box::pin(self.handle_command(CallCommand::SetMicMuted(m))).await;
            }
            CallCommand::SetDeafened(d) => {
                self.local.deafened = d;
                self.apply_deafen();
                self.apply_mic();
            }
            CallCommand::ToggleDeafen => {
                let d = !self.local.deafened;
                Box::pin(self.handle_command(CallCommand::SetDeafened(d))).await;
            }
            CallCommand::SetPushToTalkMode(on) => {
                self.local.push_to_talk = on;
                self.local.ptt_pressed = false;
                self.apply_mic();
            }
            CallCommand::PushToTalk(pressed) => {
                if self.local.push_to_talk {
                    self.local.ptt_pressed = pressed;
                    self.apply_mic();
                }
            }
            CallCommand::PushToMute(pressed) => {
                if !self.local.push_to_talk {
                    self.local.mic_muted = pressed;
                    self.apply_mic();
                }
            }
            CallCommand::SetCamera(on) => self.set_camera(on).await,
            CallCommand::ToggleCamera => {
                let on = !self.local.camera_on;
                self.set_camera(on).await;
            }
            CallCommand::SetScreenShare { on, source } => self.set_screen(on, source).await,
            CallCommand::ListScreenSources => {
                let ev = self.events.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = ev.try_send(CallEvent::ScreenSources(capture::list_screen_sources()));
                });
            }
            CallCommand::RefreshDevices => self.refresh_devices().await,
            CallCommand::SelectMicrophone(id) => {
                let in_call = self.call.is_some();
                if let Some(audio) = self.ensure_audio() {
                    let r = if in_call {
                        audio.switch_recording_device(&RecordingDeviceId::from_unchecked_guid(&id))
                    } else {
                        audio.set_recording_device(&RecordingDeviceId::from_unchecked_guid(&id))
                    };
                    match r {
                        Ok(()) => self.devices.selected_microphone = Some(id),
                        Err(e) => self.error(tf!(
                            "マイクを切り替えられません: {e}",
                            "Cannot switch the microphone: {e}"
                        )),
                    }
                }
                self.emit(CallEvent::Devices(self.devices.clone()));
            }
            CallCommand::SelectSpeaker(id) => {
                let in_call = self.call.is_some();
                if let Some(audio) = self.ensure_audio() {
                    let r = if in_call {
                        audio.switch_playout_device(&PlayoutDeviceId::from_unchecked_guid(&id))
                    } else {
                        audio.set_playout_device(&PlayoutDeviceId::from_unchecked_guid(&id))
                    };
                    match r {
                        Ok(()) => self.devices.selected_speaker = Some(id),
                        Err(e) => self.error(tf!(
                            "スピーカーを切り替えられません: {e}",
                            "Cannot switch the speaker: {e}"
                        )),
                    }
                }
                self.emit(CallEvent::Devices(self.devices.clone()));
            }
            CallCommand::SelectCamera(idx) => {
                self.devices.selected_camera = Some(idx);
                if self.local.camera_on {
                    self.set_camera(false).await;
                    self.set_camera(true).await;
                }
                self.emit(CallEvent::Devices(self.devices.clone()));
            }
            CallCommand::SetAudioProcessing {
                noise_suppression,
                echo_cancellation,
            } => {
                self.local.noise_suppression = noise_suppression;
                self.local.echo_cancellation = echo_cancellation;
                self.apply_processing();
                self.emit_local();
            }
            CallCommand::SendReaction(emoji) => self.send_reaction(emoji).await,
            CallCommand::SetHandRaised(up) => self.set_hand(up).await,
            CallCommand::Decline {
                room_id,
                notification_id,
            } => {
                if let Some(room) = self.client.get_room(&room_id) {
                    let content = json!({ "m.relates_to": { "rel_type": "m.reference", "event_id": notification_id } });
                    if let Err(e) = room.send_raw(RTC_DECLINE_EVENT, content).await {
                        tracing::info!("rtc decline failed: {e}");
                    }
                }
            }
            CallCommand::QueryRoom(room_id) => {
                if let Some(room) = self.client.get_room(&room_id) {
                    let count = rtc::read_members(&room).await.len();
                    self.emit(CallEvent::RoomCallMembers { room_id, count });
                }
            }
        }
    }

    fn ensure_audio(&mut self) -> Option<&PlatformAudio> {
        if self.audio.is_none() {
            match PlatformAudio::new() {
                Ok(a) => {
                    let _ = a.set_noise_suppression(self.local.noise_suppression, false);
                    let _ = a.set_echo_cancellation(self.local.echo_cancellation, false);
                    self.audio = Some(a);
                }
                Err(e) => {
                    self.error(tf!(
                        "オーディオデバイスを初期化できません: {e}",
                        "Cannot initialize audio devices: {e}"
                    ));
                    return None;
                }
            }
        }
        self.audio.as_ref()
    }

    fn apply_processing(&mut self) {
        let (ns, aec) = (self.local.noise_suppression, self.local.echo_cancellation);
        if let Some(a) = &self.audio {
            if let Err(e) = a.set_noise_suppression(ns, false) {
                self.error(tf!(
                    "ノイズ抑制を設定できません: {e}",
                    "Cannot set noise suppression: {e}"
                ));
            }
            if let Err(e) = a.set_echo_cancellation(aec, false) {
                self.error(tf!(
                    "エコーキャンセルを設定できません: {e}",
                    "Cannot set echo cancellation: {e}"
                ));
            }
        }
    }

    async fn refresh_devices(&mut self) {
        let cameras = tokio::task::spawn_blocking(capture::list_cameras)
            .await
            .unwrap_or_default();
        if let Some(audio) = self.ensure_audio() {
            let microphones = audio
                .recording_devices()
                .map(|d| AudioDevice {
                    id: d.id.as_str().to_string(),
                    name: d.name,
                })
                .collect();
            let speakers = audio
                .playout_devices()
                .map(|d| AudioDevice {
                    id: d.id.as_str().to_string(),
                    name: d.name,
                })
                .collect();
            self.devices.microphones = microphones;
            self.devices.speakers = speakers;
        }
        self.devices.cameras = cameras;
        self.emit(CallEvent::Devices(self.devices.clone()));
    }

    fn apply_mic(&mut self) {
        if let Some(c) = &self.call
            && let Some(mic) = &c.mic
        {
            if self.local.transmitting() {
                mic.unmute();
            } else {
                mic.mute();
            }
        }
        self.emit_local();
        self.emit_participants();
    }

    fn apply_deafen(&mut self) {
        if let Some(c) = &self.call {
            for t in c.remote_audio.values() {
                t.rtc_track().set_enabled(!self.local.deafened);
            }
        }
    }

    // ---- 参加 ----

    async fn join(
        &mut self,
        room_id: &OwnedRoomId,
        video: bool,
        ring: bool,
    ) -> Result<(), RtcError> {
        let room = self
            .client
            .get_room(room_id)
            .ok_or_else(|| RtcError::Other(t!("部屋が見つかりません", "Room not found").into()))?;
        let user_id = self
            .client
            .user_id()
            .ok_or_else(|| RtcError::Other(t!("未ログイン", "Not signed in").into()))?
            .to_string();
        let device_id = self
            .client
            .device_id()
            .ok_or_else(|| RtcError::Other(t!("未ログイン", "Not signed in").into()))?
            .to_string();

        let transports = rtc::discover_transports(&self.client).await;
        let own_transport = rtc::select_transport(&transports).ok_or(RtcError::NoTransport)?;

        let key_provider = KeyProvider::new(KeyProviderOptions {
            ratchet_window_size: 10,
            ratchet_salt: b"LKFrameEncryptionKey".to_vec(),
            failure_tolerance: -1,
            key_ring_size: KEY_RING_SIZE,
            key_derivation_algorithm: KeyDerivationAlgorithm::HKDF,
        });

        // マイク
        let mic = match self.ensure_audio() {
            Some(audio) => {
                let track = LocalAudioTrack::create_audio_track("microphone", audio.rtc_source());
                Some(track)
            }
            None => None,
        };

        let outbound = OutboundKey {
            key: MediaKey::generate(0),
            created: Instant::now(),
            shared_with: Vec::new(),
        };
        let created_ts = rtc::now_ms();
        let mut call = ActiveCall {
            room: room.clone(),
            video_intent: video,
            own_transport: own_transport.clone(),
            key_provider,
            outbound,
            pending_rollout: None,
            connections: HashMap::new(),
            members: Vec::new(),
            delay_id: None,
            last_restart: Instant::now(),
            membership_sent: Instant::now(),
            created_ts,
            membership_event_id: None,
            hand_event_id: None,
            mic,
            camera: None,
            screen: None,
            speaking: HashSet::new(),
            muted: HashSet::new(),
            connected: HashSet::new(),
            video_tasks: HashMap::new(),
            remote_audio: HashMap::new(),
            hands: HashMap::new(),
            membership_ids: HashMap::new(),
            last_members_poll: Instant::now(),
            jwt_sub: None,
            active_key_index: 0,
            ringing: None,
        };
        call.active_key_index = call.outbound.key.index;

        // 自分の SFU に接続して発信
        let grant = rtc::fetch_grant(&self.client, &room, &own_transport).await?;
        let conn = self
            .connect(&own_transport.key(), &grant, &call.key_provider, true)
            .await?;
        // 自分の鍵を自分の identity（候補すべて）に設定
        call.jwt_sub = rtc::jwt_identity(&grant.jwt);
        for id in own_identities(&user_id, &device_id, call.jwt_sub.clone()) {
            call.key_provider.set_key(
                &ParticipantIdentity(id),
                call.outbound.key.index,
                call.outbound.key.key.to_vec(),
            );
        }
        if let Some(mic) = &call.mic {
            if self.local.transmitting() {
                mic.unmute();
            } else {
                mic.mute();
            }
            let opts = TrackPublishOptions {
                source: TrackSource::Microphone,
                dtx: true,
                red: true,
                ..Default::default()
            };
            if let Err(e) = conn
                .room
                .local_participant()
                .publish_track(LocalTrack::Audio(mic.clone()), opts)
                .await
            {
                self.error(tf!(
                    "マイクを送信できません: {e}",
                    "Cannot send the microphone: {e}"
                ));
            }
        }
        call.connections.insert(own_transport.key(), conn);

        // 参加イベント（遅延 leave を先に予約）
        let state_key = rtc::membership_state_key(&user_id, &device_id);
        match room
            .send_state_event_raw(rtc::CALL_MEMBER_EVENT, &state_key, json!({}))
            .into_delayed(Duration::from_millis(DELAYED_LEAVE_MS))
            .await
        {
            Ok(resp) => call.delay_id = Some(resp.delay_id),
            Err(e) => tracing::info!("delayed events unsupported: {e}"),
        }
        let content = rtc::membership_content(
            &device_id,
            &user_id,
            std::slice::from_ref(&own_transport),
            video,
            Some(created_ts),
        );
        let resp = room
            .send_state_event_raw(rtc::CALL_MEMBER_EVENT, &state_key, content)
            .await
            .map_err(|e| RtcError::Membership(e.to_string()))?;
        call.membership_event_id = Some(resp.event_id.clone());
        call.membership_sent = Instant::now();

        // 着信を鳴らす（最初の参加者のときだけ）
        let others = rtc::read_members(&room)
            .await
            .into_iter()
            .filter(|m| !(m.user_id == user_id && m.device_id == device_id))
            .count();
        if others == 0 {
            let is_dm = room.is_direct().await.unwrap_or(false);
            let content = json!({
                "m.relates_to": { "rel_type": "m.reference", "event_id": resp.event_id },
                "slot_id": "m.call#ROOM",
                "m.mentions": { "room": true, "user_ids": [] },
                "notification_type": if ring || is_dm { "ring" } else { "notification" },
                "m.call.intent": if video { "m.video" } else { "m.audio" },
                "sender_ts": rtc::now_ms(),
                "lifetime": RING_LIFETIME_MS,
            });
            match room.send_raw(RTC_NOTIFICATION_EVENT, content).await {
                Ok(sent) => {
                    // DM の呼び出しは、相手が応答・拒否するか時間切れになるまで見張る（Element Call と同じ）
                    if is_dm {
                        let recipient = room
                            .members(RoomMemberships::JOIN | RoomMemberships::INVITE)
                            .await
                            .ok()
                            .and_then(|ms| {
                                ms.into_iter()
                                    .map(|m| m.user_id().to_owned())
                                    .find(|u| u.as_str() != user_id)
                            });
                        if let Some(recipient) = recipient {
                            call.ringing = Some(Ringing {
                                notification_id: sent.response.event_id,
                                recipient,
                                deadline: Instant::now() + Duration::from_millis(RING_LIFETIME_MS),
                            });
                        }
                    }
                }
                Err(e) => tracing::info!("rtc notification failed: {e}"),
            }
        }

        // 参加前に届いた鍵を適用
        if let Some(cached) = self.key_cache.remove(room_id.as_str()) {
            for k in cached {
                apply_remote_key(&call.key_provider, &k);
            }
        }
        self.call = Some(call);
        self.refresh_members().await;
        Ok(())
    }

    async fn connect(
        &self,
        key: &str,
        grant: &rtc::SfuGrant,
        kp: &KeyProvider,
        publishing: bool,
    ) -> Result<Connection, RtcError> {
        let mut opts = RoomOptions::default();
        opts.auto_subscribe = true;
        opts.adaptive_stream = true;
        opts.dynacast = true;
        opts.encryption = Some(E2eeOptions {
            encryption_type: EncryptionType::Gcm,
            key_provider: kp.clone(),
        });
        let (room, mut rx) = LkRoom::connect(&grant.url, &grant.jwt, opts)
            .await
            .map_err(|e| {
                RtcError::Other(tf!(
                    "LiveKit に接続できません: {e}",
                    "Cannot connect to LiveKit: {e}"
                ))
            })?;
        room.e2ee_manager().set_enabled(true);
        let tx = self.internal.clone();
        let conn = key.to_string();
        let task = tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                if tx
                    .send(Internal::Lk {
                        conn: conn.clone(),
                        event,
                    })
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Connection {
            room: Arc::new(room),
            task,
            identity: grant.identity.clone(),
            publishing,
        })
    }

    // ---- 退出 ----

    async fn leave(&mut self, error: Option<String>) {
        let Some(mut call) = self.call.take() else {
            if error.is_some() {
                self.emit(CallEvent::Phase {
                    room_id: None,
                    phase: CallPhase::Ended(error),
                });
            }
            return;
        };
        let room_id = call.room.room_id().to_owned();
        if let Some((t, _, _)) = call.camera.take() {
            t.stop();
        }
        if let Some((t, _, _)) = call.screen.take() {
            t.stop();
        }
        for (_, v) in call.video_tasks.drain() {
            v.task.abort();
        }
        for (_, c) in call.connections.drain() {
            let _ = c.room.close().await;
            c.task.abort();
        }
        if let Some(hand) = call.hand_event_id.take() {
            let _ = call.room.redact(&hand, None, None).await;
        }
        // 参加イベントを消す（遅延 leave を即時送信 → 失敗したら空 state を直接送る）
        let mut left = false;
        if let Some(id) = call.delay_id.take() {
            left = self
                .client
                .update_delayed_event(id, UpdateAction::Send, None)
                .await
                .is_ok();
        }
        if !left && let (Some(u), Some(d)) = (self.client.user_id(), self.client.device_id()) {
            let key = rtc::membership_state_key(u.as_str(), d.as_str());
            if let Err(e) = call
                .room
                .send_state_event_raw(rtc::CALL_MEMBER_EVENT, &key, json!({}))
                .await
            {
                tracing::warn!("failed to send leave: {e}");
            }
        }
        self.local.camera_on = false;
        self.local.screen_on = false;
        self.local.hand_raised = false;
        self.local.ptt_pressed = false;
        self.emit_local();
        self.emit(CallEvent::Participants(Vec::new()));
        // 自分が抜けた後の人数（同期を待たずに部屋一覧・参加ボタンへ反映する）
        self.emit(CallEvent::RoomCallMembers {
            room_id: room_id.clone(),
            count: call.members.len(),
        });
        self.emit(CallEvent::Phase {
            room_id: Some(room_id),
            phase: CallPhase::Ended(error),
        });
    }

    // ---- 定期処理 ----

    async fn on_tick(&mut self) {
        let Some(call) = &mut self.call else { return };
        // 遅延 leave の更新
        if let Some(id) = &call.delay_id
            && call.last_restart.elapsed() >= Duration::from_millis(DELAYED_RESTART_MS)
        {
            call.last_restart = Instant::now();
            if let Err(e) = self
                .client
                .update_delayed_event(id.clone(), UpdateAction::Restart, None)
                .await
            {
                tracing::warn!("delayed leave restart failed: {e}");
            }
        }
        // 参加イベントの期限前に更新
        if call.membership_sent.elapsed()
            > Duration::from_millis(rtc::MEMBERSHIP_EXPIRES_MS - 10 * 60 * 1000)
        {
            let call = self.call.as_mut().unwrap();
            call.membership_sent = Instant::now();
            if let (Some(u), Some(d)) = (self.client.user_id(), self.client.device_id()) {
                let content = rtc::membership_content(
                    d.as_str(),
                    u.as_str(),
                    std::slice::from_ref(&call.own_transport),
                    call.video_intent,
                    Some(call.created_ts),
                );
                let key = rtc::membership_state_key(u.as_str(), d.as_str());
                let _ = call
                    .room
                    .send_state_event_raw(rtc::CALL_MEMBER_EVENT, &key, content)
                    .await;
            }
        }
        let call = self.call.as_mut().unwrap();
        // 新しい鍵の使用開始
        if let Some((at, idx, key)) = &call.pending_rollout
            && Instant::now() >= *at
        {
            if let (Some(u), Some(d)) = (self.client.user_id(), self.client.device_id()) {
                for id in own_identities(u.as_str(), d.as_str(), call.jwt_sub.clone()) {
                    call.key_provider
                        .set_key(&ParticipantIdentity(id), *idx, key.clone());
                }
            }
            call.active_key_index = *idx;
            call.pending_rollout = None;
        }
        sync_local_key_index(call);
        if call.last_members_poll.elapsed() >= Duration::from_secs(3) {
            self.refresh_members().await;
        }
        // 呼び出し: 相手が参加したら終了、時間切れなら通話を抜ける
        let Some(call) = &mut self.call else { return };
        if let Some(r) = &call.ringing {
            if call
                .members
                .iter()
                .any(|m| m.user_id == r.recipient.as_str())
            {
                call.ringing = None;
            } else if Instant::now() >= r.deadline && call.members.is_empty() {
                self.leave(None).await;
                self.emit(CallEvent::RingEnded { declined: false });
            } else if Instant::now() >= r.deadline {
                call.ringing = None;
            }
        }
    }

    async fn refresh_members(&mut self) {
        let Some(call) = &mut self.call else { return };
        call.last_members_poll = Instant::now();
        let (Some(me), Some(dev)) = (
            self.client.user_id().map(|u| u.to_string()),
            self.client.device_id().map(|d| d.to_string()),
        ) else {
            return;
        };
        let members: Vec<RtcMember> = rtc::read_members(&call.room).await;
        let others: Vec<RtcMember> = members
            .iter()
            .filter(|m| !(m.user_id == me && m.device_id == dev))
            .cloned()
            .collect();
        let changed = others != call.members;
        call.members = others;
        if changed {
            self.distribute_keys().await;
            self.connect_other_sfus().await;
            self.emit_participants();
        }
        if let Some(call) = &self.call {
            self.emit(CallEvent::RoomCallMembers {
                room_id: call.room.room_id().to_owned(),
                count: call.members.len() + 1,
            });
        }
    }

    /// 参加者の出入りに合わせて鍵を配る（matrix-js-sdk RTCEncryptionManager と同じ規則）
    async fn distribute_keys(&mut self) {
        let Some(call) = &mut self.call else { return };
        let current: Vec<SharedWith> = call
            .members
            .iter()
            .map(|m| SharedWith {
                user_id: m.user_id.clone(),
                device_id: m.device_id.clone(),
                created_ts: m.created_ts,
            })
            .collect();
        let same = |a: &SharedWith, b: &SharedWith| {
            a.user_id == b.user_id && a.device_id == b.device_id && a.created_ts == b.created_ts
        };
        call.outbound.shared_with.retain(|x| {
            !current.iter().any(|o| {
                x.user_id == o.user_id && x.device_id == o.device_id && x.created_ts != o.created_ts
            })
        });
        let any_left = call
            .outbound
            .shared_with
            .iter()
            .any(|x| !current.iter().any(|o| same(x, o)));
        let joined: Vec<&SharedWith> = current
            .iter()
            .filter(|x| !call.outbound.shared_with.iter().any(|o| same(x, o)))
            .collect();

        let rotate = any_left
            || (!joined.is_empty() && call.outbound.created.elapsed() >= KEY_ROTATION_GRACE);
        let targets: Vec<(String, String)> = if rotate {
            let next = (call.outbound.key.index + 1).rem_euclid(KEY_RING_SIZE);
            call.outbound = OutboundKey {
                key: MediaKey::generate(next),
                created: Instant::now(),
                shared_with: Vec::new(),
            };
            // 送る相手がいなくても新しい鍵へ切り替える（後から来た人はこの鍵だけを受け取る）
            call.pending_rollout = Some((
                Instant::now() + USE_KEY_DELAY,
                call.outbound.key.index,
                call.outbound.key.key.to_vec(),
            ));
            current
                .iter()
                .map(|m| (m.user_id.clone(), m.device_id.clone()))
                .collect()
        } else {
            joined
                .iter()
                .map(|m| (m.user_id.clone(), m.device_id.clone()))
                .collect()
        };
        if targets.is_empty() {
            return;
        }
        let room_id = call.room.room_id().to_string();
        let (Some(me), Some(dev)) = (
            self.client.user_id().map(|u| u.to_string()),
            self.client.device_id().map(|d| d.to_string()),
        ) else {
            return;
        };
        let mut recipients: BTreeMap<OwnedUserId, Vec<DeviceIdOrAllDevices>> = BTreeMap::new();
        for (u, d) in &targets {
            if let Ok(u) = OwnedUserId::try_from(u.as_str()) {
                recipients
                    .entry(u)
                    .or_default()
                    .push(DeviceIdOrAllDevices::DeviceId(OwnedDeviceId::from(
                        d.as_str(),
                    )));
            }
        }
        for (ty, legacy) in [
            (keys::LEGACY_KEY_EVENT, true),
            (keys::STABLE_KEY_EVENT, false),
        ] {
            let content = keys::to_device_content(&room_id, &me, &dev, &call.outbound.key, legacy);
            let Ok(raw) = Raw::<AnyToDeviceEventContent>::from_json_string(content.to_string())
            else {
                continue;
            };
            match self
                .client
                .send_encrypted_to_device(&ToDeviceEventType::from(ty), recipients.clone(), raw)
                .await
            {
                Ok(failed) if !failed.is_empty() => {
                    let n: usize = failed.values().map(|v| v.len()).sum();
                    tracing::warn!("call key not delivered to {n} device(s) ({ty})");
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("call key send failed ({ty}): {e}"),
            }
        }
        let call = self.call.as_mut().unwrap();
        for (u, d) in targets {
            let ts = current
                .iter()
                .find(|m| m.user_id == u && m.device_id == d)
                .map(|m| m.created_ts)
                .unwrap_or(0);
            call.outbound.shared_with.push(SharedWith {
                user_id: u,
                device_id: d,
                created_ts: ts,
            });
        }
    }

    /// 他の参加者が別の SFU にいる場合は受信専用で接続する（multi_sfu）
    async fn connect_other_sfus(&mut self) {
        let Some(call) = &self.call else { return };
        let mut wanted: Vec<LivekitTransport> = Vec::new();
        for m in &call.members {
            if let Some(t) = rtc::select_transport(&m.transports)
                && !call.connections.contains_key(&t.key())
                && !wanted.iter().any(|w| w.key() == t.key())
            {
                wanted.push(t);
            }
        }
        let room = call.room.clone();
        let kp = call.key_provider.clone();
        for t in wanted {
            match rtc::fetch_grant(&self.client, &room, &t).await {
                Ok(grant) => match self.connect(&t.key(), &grant, &kp, false).await {
                    Ok(conn) => {
                        if let Some(call) = &mut self.call {
                            call.connections.insert(t.key(), conn);
                        }
                    }
                    Err(e) => self.error(tf!(
                        "他の参加者の SFU に接続できません: {e}",
                        "Cannot connect to another participant's SFU: {e}"
                    )),
                },
                Err(e) => self.error(tf!(
                    "他の参加者の SFU のトークンを取得できません: {e}",
                    "Cannot get a token for another participant's SFU: {e}"
                )),
            }
        }
    }

    // ---- 映像 ----

    async fn set_camera(&mut self, on: bool) {
        if !on {
            if let Some(call) = &mut self.call
                && let Some((t, sid, _)) = call.camera.take()
            {
                t.stop();
                if let Some(c) = publish_conn(call) {
                    let _ = c.room.local_participant().unpublish_track(&sid).await;
                }
            }
            self.local.camera_on = false;
            self.emit(CallEvent::FrameEnded("local:camera".into()));
            self.emit_local();
            self.emit_participants();
            return;
        }
        if self.call.is_none() {
            return;
        }
        capture::request_camera_permission();
        let index = match self.devices.selected_camera {
            Some(i) => i,
            None => {
                let cams = tokio::task::spawn_blocking(capture::list_cameras)
                    .await
                    .unwrap_or_default();
                match cams.first() {
                    Some(c) => c.index,
                    None => {
                        self.error(t!("カメラが見つかりません", "No camera found"));
                        return;
                    }
                }
            }
        };
        let source = capture::new_video_source(false);
        let track =
            LocalVideoTrack::create_video_track("camera", RtcVideoSource::Native(source.clone()));
        let tx = self.internal.clone();
        let thread = capture::start_camera_capture(index, source, move |error| {
            let _ = tx.try_send(Internal::CaptureEnded {
                screen: false,
                error,
            });
        });
        let call = self.call.as_mut().unwrap();
        let Some(conn) = publish_conn(call) else {
            return;
        };
        let opts = TrackPublishOptions {
            source: TrackSource::Camera,
            simulcast: true,
            ..Default::default()
        };
        match conn
            .room
            .local_participant()
            .publish_track(LocalTrack::Video(track.clone()), opts)
            .await
        {
            Ok(publication) => {
                spawn_local_preview(&self.events, "local:camera", &track);
                call.camera = Some((thread, publication.sid(), track));
                self.local.camera_on = true;
            }
            Err(e) => {
                thread.stop();
                self.error(tf!(
                    "カメラ映像を送信できません: {e}",
                    "Cannot send the camera: {e}"
                ));
            }
        }
        self.emit_local();
        self.emit_participants();
    }

    async fn set_screen(&mut self, on: bool, source: Option<ScreenSource>) {
        if let Some(call) = &mut self.call
            && let Some((t, sid, _)) = call.screen.take()
        {
            t.stop();
            if let Some(c) = publish_conn(call) {
                let _ = c.room.local_participant().unpublish_track(&sid).await;
            }
            self.emit(CallEvent::FrameEnded("local:screen".into()));
        }
        self.local.screen_on = false;
        if on && self.call.is_some() {
            let video = capture::new_video_source(true);
            let track = LocalVideoTrack::create_video_track(
                "screen",
                RtcVideoSource::Native(video.clone()),
            );
            let tx = self.internal.clone();
            let thread = capture::start_screen_capture(source, video, move |error| {
                let _ = tx.try_send(Internal::CaptureEnded {
                    screen: true,
                    error,
                });
            });
            let call = self.call.as_mut().unwrap();
            if let Some(conn) = publish_conn(call) {
                let opts = TrackPublishOptions {
                    source: TrackSource::Screenshare,
                    simulcast: false,
                    ..Default::default()
                };
                match conn
                    .room
                    .local_participant()
                    .publish_track(LocalTrack::Video(track.clone()), opts)
                    .await
                {
                    Ok(publication) => {
                        spawn_local_preview(&self.events, "local:screen", &track);
                        call.screen = Some((thread, publication.sid(), track));
                        self.local.screen_on = true;
                    }
                    Err(e) => {
                        thread.stop();
                        self.error(tf!(
                            "画面共有を送信できません: {e}",
                            "Cannot send the screen share: {e}"
                        ));
                    }
                }
            }
        }
        self.emit_local();
        self.emit_participants();
    }

    // ---- リアクション・挙手 ----

    async fn send_reaction(&mut self, emoji: String) {
        let Some(call) = &self.call else { return };
        let Some(event_id) = &call.membership_event_id else {
            return;
        };
        let name = REACTIONS
            .iter()
            .find(|(e, _)| *e == emoji)
            .map(|(_, n)| *n)
            .unwrap_or("reaction");
        let content = json!({
            "m.relates_to": { "rel_type": "m.reference", "event_id": event_id },
            "emoji": emoji,
            "name": name,
        });
        if let Err(e) = call.room.send_raw(REACTION_EVENT, content).await {
            self.error(tf!(
                "リアクションを送信できません: {e}",
                "Cannot send the reaction: {e}"
            ));
        }
    }

    async fn set_hand(&mut self, up: bool) {
        let Some(call) = &mut self.call else { return };
        if up {
            let Some(event_id) = &call.membership_event_id else {
                return;
            };
            let content = json!({ "m.relates_to": { "rel_type": "m.annotation", "event_id": event_id, "key": RAISE_HAND_KEY } });
            match call.room.send_raw("m.reaction", content).await {
                Ok(r) => {
                    call.hand_event_id = Some(r.response.event_id);
                    self.local.hand_raised = true;
                }
                Err(e) => self.error(tf!("挙手できません: {e}", "Cannot raise your hand: {e}")),
            }
        } else if let Some(id) = call.hand_event_id.take() {
            if let Err(e) = call.room.redact(&id, None, None).await {
                self.error(tf!(
                    "挙手を取り消せません: {e}",
                    "Cannot lower your hand: {e}"
                ));
            }
            self.local.hand_raised = false;
        }
        self.emit_local();
        self.emit_participants();
    }

    // ---- 内部イベント ----

    async fn handle_internal(&mut self, msg: Internal) {
        match msg {
            Internal::Key(k) => match &self.call {
                Some(call) if call.room.room_id().as_str() == k.room_id => {
                    apply_remote_key(&call.key_provider, &k)
                }
                _ => {
                    let list = self.key_cache.entry(k.room_id.clone()).or_default();
                    list.retain(|x| {
                        !(x.sender == k.sender && x.device_id == k.device_id && x.index == k.index)
                    });
                    list.push(k);
                    if list.len() > 64 {
                        list.remove(0);
                    }
                }
            },
            Internal::Lk { conn, event } => self.on_lk_event(&conn, event).await,
            Internal::CaptureEnded { screen, error } => {
                if let Some(e) = error {
                    self.error(e);
                }
                let running = self.call.as_ref().map(|c| {
                    if screen {
                        c.screen.as_ref().map(|s| s.0.is_finished())
                    } else {
                        c.camera.as_ref().map(|s| s.0.is_finished())
                    }
                });
                if running.flatten() == Some(true) {
                    if screen {
                        self.set_screen(false, None).await;
                    } else {
                        self.set_camera(false).await;
                    }
                }
            }
            Internal::Reaction {
                room_id,
                user_id,
                emoji,
                raise_hand,
            } => {
                let Some(call) = &mut self.call else { return };
                if call.room.room_id() != room_id {
                    return;
                }
                if let Some((ids, up)) = raise_hand {
                    let (target, reaction_id) = ids.split_once('|').unwrap_or(("", ""));
                    if up
                        && (call.membership_ids.contains_key(target)
                            || call.members.iter().any(|m| m.user_id == user_id))
                    {
                        call.hands.insert(user_id, reaction_id.to_string());
                        self.emit_participants();
                    }
                } else {
                    self.emit(CallEvent::Reaction { user_id, emoji });
                }
            }
            Internal::Redacted { room_id, redacts } => {
                let Some(call) = &mut self.call else { return };
                if call.room.room_id() != room_id {
                    return;
                }
                let before = call.hands.len();
                call.hands.retain(|_, id| *id != redacts);
                if before != call.hands.len() {
                    self.emit_participants();
                }
            }
            Internal::Incoming {
                room_id,
                sender,
                ring,
                video,
                notification_id,
                remaining_ms,
            } => {
                if self
                    .call
                    .as_ref()
                    .is_some_and(|c| c.room.room_id() == room_id)
                {
                    return;
                }
                self.emit(CallEvent::Incoming {
                    room_id,
                    sender,
                    ring,
                    video,
                    notification_id,
                    remaining_ms,
                });
            }
            Internal::Declined {
                room_id,
                sender,
                notification_id,
            } => {
                let declined = self.call.as_ref().is_some_and(|c| {
                    c.room.room_id() == room_id
                        && c.ringing.as_ref().is_some_and(|r| {
                            r.notification_id.as_str() == notification_id && r.recipient == sender
                        })
                });
                if declined {
                    self.leave(None).await;
                    self.emit(CallEvent::RingEnded { declined: true });
                }
            }
            Internal::MembershipEvent(room_id) => {
                if self
                    .call
                    .as_ref()
                    .is_some_and(|c| c.room.room_id() == room_id)
                {
                    self.refresh_members().await;
                } else if let Some(room) = self.client.get_room(&room_id) {
                    // 参加していない部屋の通話人数（着信表示を閉じる判断・一覧の表示に使う）
                    let count = rtc::read_members(&room).await.len();
                    self.emit(CallEvent::RoomCallMembers { room_id, count });
                }
            }
        }
    }

    async fn on_lk_event(&mut self, conn: &str, event: RoomEvent) {
        let deafened = self.local.deafened;
        let Some(call) = &mut self.call else { return };
        match event {
            RoomEvent::ParticipantConnected(p) => {
                call.connected.insert(p.identity().0);
            }
            RoomEvent::ParticipantDisconnected(p) => {
                let id = p.identity().0;
                call.connected.remove(&id);
                call.speaking.remove(&id);
                let keys: Vec<String> = call
                    .video_tasks
                    .iter()
                    .filter(|(_, v)| v.identity == id)
                    .map(|(k, _)| k.clone())
                    .collect();
                for k in keys {
                    if let Some(v) = call.video_tasks.remove(&k) {
                        v.task.abort();
                    }
                    let _ = self.events.try_send(CallEvent::FrameEnded(k));
                }
            }
            RoomEvent::TrackSubscribed {
                track,
                publication,
                participant,
            } => {
                let id = participant.identity().0;
                call.connected.insert(id.clone());
                if publication.is_muted() {
                    call.muted
                        .insert(format!("{id}|{:?}", publication.source()));
                }
                match track {
                    RemoteTrack::Audio(a) => {
                        a.rtc_track().set_enabled(!deafened);
                        call.remote_audio.insert(a.sid().to_string(), a);
                    }
                    RemoteTrack::Video(v) => {
                        let key = format!("{id}|{}", v.sid());
                        let source = publication.source();
                        let task = spawn_frame_pump(
                            self.events.clone(),
                            key.clone(),
                            NativeVideoStream::new(v.rtc_track()),
                        );
                        if let Some(old) = call.video_tasks.insert(
                            key,
                            VideoTask {
                                identity: id,
                                source,
                                task,
                            },
                        ) {
                            old.task.abort();
                        }
                    }
                }
            }
            RoomEvent::TrackUnsubscribed {
                track, participant, ..
            } => {
                let id = participant.identity().0;
                match track {
                    RemoteTrack::Audio(a) => {
                        call.remote_audio.remove(&a.sid().to_string());
                    }
                    RemoteTrack::Video(v) => {
                        let key = format!("{id}|{}", v.sid());
                        if let Some(t) = call.video_tasks.remove(&key) {
                            t.task.abort();
                        }
                        let _ = self.events.try_send(CallEvent::FrameEnded(key));
                    }
                }
            }
            RoomEvent::TrackMuted {
                participant,
                publication,
            } => {
                call.muted.insert(format!(
                    "{}|{:?}",
                    participant.identity().0,
                    publication.source()
                ));
            }
            RoomEvent::TrackUnmuted {
                participant,
                publication,
            } => {
                call.muted.remove(&format!(
                    "{}|{:?}",
                    participant.identity().0,
                    publication.source()
                ));
            }
            RoomEvent::ActiveSpeakersChanged { speakers } => {
                // 接続ごとに届くので、その接続の参加者だけ入れ替える
                let conn_ids: HashSet<String> = call
                    .connections
                    .get(conn)
                    .map(|c| {
                        c.room
                            .remote_participants()
                            .keys()
                            .map(|k| k.0.clone())
                            .chain(std::iter::once(c.identity.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                call.speaking.retain(|s| !conn_ids.contains(s));
                call.speaking
                    .extend(speakers.iter().map(|p| p.identity().0));
            }
            RoomEvent::ConnectionStateChanged(state) => {
                let publishing = call.connections.get(conn).is_some_and(|c| c.publishing);
                let room_id = Some(call.room.room_id().to_owned());
                if publishing {
                    let phase = match state {
                        ConnectionState::Connected => CallPhase::Connected,
                        ConnectionState::Reconnecting => CallPhase::Reconnecting,
                        ConnectionState::Disconnected => CallPhase::Reconnecting,
                    };
                    let _ = self.events.try_send(CallEvent::Phase { room_id, phase });
                }
            }
            RoomEvent::Disconnected { reason } => {
                let publishing = call.connections.get(conn).is_some_and(|c| c.publishing);
                if publishing {
                    self.leave(Some(tf!(
                        "通話サーバーから切断されました（{reason:?}）",
                        "Disconnected from the call server ({reason:?})"
                    )))
                    .await;
                    return;
                } else if let Some(c) = call.connections.remove(conn) {
                    c.task.abort();
                }
            }
            RoomEvent::ParticipantEncryptionStatusChanged {
                participant,
                is_encrypted,
            } => {
                let is_self = participant.identity().0
                    == call
                        .connections
                        .get(conn)
                        .map(|c| c.identity.clone())
                        .unwrap_or_default();
                if !is_self {
                    // 原因を切り分けるための診断。LiveKit は「全トラックが暗号化され、
                    // かつデータチャネルで平文を受け取っていない」ときだけ暗号化済みとみなす。
                    // トラックの種類と暗号化方式だけを出す（鍵・本文・ユーザー ID は出さない）。
                    let tracks: Vec<String> = participant
                        .track_publications()
                        .values()
                        .map(|p| format!("{:?}:{:?}", p.source(), p.encryption_type()))
                        .collect();
                    let unencrypted_tracks = participant
                        .track_publications()
                        .values()
                        .filter(|p| p.encryption_type() == EncryptionType::None)
                        .count();
                    let cause = if tracks.is_empty() {
                        "no tracks"
                    } else if unencrypted_tracks > 0 {
                        "unencrypted track"
                    } else {
                        "unencrypted data message"
                    };
                    let sid = participant.sid();
                    if is_encrypted {
                        tracing::info!(participant = %sid, ?tracks, "participant media is encrypted");
                    } else {
                        tracing::warn!(
                            participant = %sid,
                            ?tracks,
                            cause,
                            "participant media is not encrypted"
                        );
                    }
                }
            }
            _ => return,
        }
        self.emit_participants();
    }

    fn emit_participants(&self) {
        let Some(call) = &self.call else {
            return;
        };
        let me = self
            .client
            .user_id()
            .map(|u| u.to_string())
            .unwrap_or_default();
        let dev = self
            .client
            .device_id()
            .map(|d| d.to_string())
            .unwrap_or_default();
        let own_ids = own_identities(&me, &dev, call.jwt_sub.clone());
        let mut out = vec![ParticipantView {
            user_id: me.clone(),
            device_id: dev.clone(),
            is_local: true,
            connected: true,
            speaking: own_ids.iter().any(|i| call.speaking.contains(i))
                && self.local.transmitting(),
            audio_muted: !self.local.transmitting(),
            camera: call.camera.as_ref().map(|_| "local:camera".to_string()),
            screen: call.screen.as_ref().map(|_| "local:screen".to_string()),
            hand_raised: self.local.hand_raised,
        }];
        for m in &call.members {
            let ids = m.backend_identities();
            let has = |set: &HashSet<String>| ids.iter().any(|i| set.contains(i));
            let video_for = |src: TrackSource| {
                call.video_tasks
                    .iter()
                    .find(|(_, v)| v.source == src && ids.contains(&v.identity))
                    .map(|(k, _)| k.clone())
            };
            let mic_muted = ids.iter().any(|i| {
                call.muted
                    .contains(&format!("{i}|{:?}", TrackSource::Microphone))
            });
            let has_audio = call.connections.values().any(|c| {
                ids.iter().any(|i| {
                    c.room
                        .remote_participants()
                        .get(&ParticipantIdentity(i.clone()))
                        .is_some_and(|p| {
                            p.track_publications()
                                .values()
                                .any(|t| t.source() == TrackSource::Microphone)
                        })
                })
            });
            out.push(ParticipantView {
                user_id: m.user_id.clone(),
                device_id: m.device_id.clone(),
                is_local: false,
                // 接続前から部屋にいた参加者は ParticipantConnected が来ないので、部屋の参加者一覧も見る
                connected: has(&call.connected)
                    || call.connections.values().any(|c| {
                        ids.iter().any(|i| {
                            c.room
                                .remote_participants()
                                .contains_key(&ParticipantIdentity(i.clone()))
                        })
                    }),
                speaking: has(&call.speaking),
                audio_muted: mic_muted || !has_audio,
                camera: video_for(TrackSource::Camera).filter(|_| {
                    !ids.iter().any(|i| {
                        call.muted
                            .contains(&format!("{i}|{:?}", TrackSource::Camera))
                    })
                }),
                screen: video_for(TrackSource::Screenshare),
                hand_raised: call.hands.contains_key(&m.user_id),
            });
        }
        let _ = self.events.try_send(CallEvent::Participants(out));
    }
}

fn publish_conn(call: &ActiveCall) -> Option<&Connection> {
    call.connections
        .get(&call.own_transport.key())
        .filter(|c| c.publishing)
}

/// LiveKit identity の候補。SFU 側の実装（新 get_token / 旧 get_token / さらに古い実装）で算出方法が違うので全部に鍵を設定する。
fn identity_candidates(user_id: &str, device_id: &str, member_id: &str) -> Vec<String> {
    vec![
        rtc::hashed_identity(user_id, member_id),
        rtc::legacy_hashed_identity(user_id, device_id, member_id),
        format!("{user_id}:{device_id}"),
    ]
}

/// 自分の LiveKit identity の候補（JWT の sub が読めればそれも）
fn own_identities(user_id: &str, device_id: &str, jwt_sub: Option<String>) -> Vec<String> {
    let member_id = format!("{user_id}:{device_id}");
    let mut ids = identity_candidates(user_id, device_id, &member_id);
    if let Some(sub) = jwt_sub
        && !ids.contains(&sub)
    {
        ids.insert(0, sub);
    }
    ids
}

/// 自分の送信トラックの暗号化に使う鍵インデックスを合わせる。
///
/// `KeyProvider::set_key` は鍵を置くだけで、送信側の FrameCryptor は自分の鍵インデックスを
/// 持ち続ける。鍵を入れ替えたら（後から公開したトラックも含めて）明示的に切り替える。
/// 受信側はフレームに書かれたインデックスで復号するので、切り替えは送信側だけでよい。
fn sync_local_key_index(call: &ActiveCall) {
    for conn in call.connections.values().filter(|c| c.publishing) {
        let local = conn.room.local_participant().identity();
        for ((identity, _), cryptor) in conn.room.e2ee_manager().frame_cryptors() {
            if identity == local && cryptor.key_index() != call.active_key_index {
                cryptor.set_key_index(call.active_key_index);
            }
        }
    }
}

fn apply_remote_key(kp: &KeyProvider, k: &ReceivedKey) {
    for id in identity_candidates(&k.sender, &k.device_id, &k.member_id) {
        kp.set_key(&ParticipantIdentity(id), k.index, k.key.clone());
    }
}

/// 受信映像を BGRA に変換して UI へ送る（30fps に間引く）
fn spawn_frame_pump(
    events: Sender<CallEvent>,
    key: String,
    mut stream: NativeVideoStream,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut last = Instant::now() - FRAME_INTERVAL;
        while let Some(frame) = stream.next().await {
            if last.elapsed() < FRAME_INTERVAL {
                continue;
            }
            last = Instant::now();
            let buffer = frame.buffer;
            let (w, h, bgra) = match tokio::task::spawn_blocking(move || {
                capture::frame_to_bgra(buffer.as_ref(), MAX_FRAME_WIDTH)
            })
            .await
            {
                Ok(v) => v,
                Err(_) => continue,
            };
            if events
                .send(CallEvent::Frame(VideoFrameData {
                    key: key.clone(),
                    width: w,
                    height: h,
                    bgra: Arc::new(bgra),
                }))
                .await
                .is_err()
            {
                break;
            }
        }
        let _ = events.send(CallEvent::FrameEnded(key)).await;
    })
}

/// 自分の映像のプレビュー
fn spawn_local_preview(events: &Sender<CallEvent>, key: &str, track: &LocalVideoTrack) {
    let stream = NativeVideoStream::new(track.rtc_track());
    // ストリームが終わればタスクも終わるので、ハンドルは持たない
    drop(spawn_frame_pump(events.clone(), key.to_string(), stream));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transmitting_rules() {
        let mut l = LocalMedia::default();
        assert!(l.transmitting());
        l.mic_muted = true;
        assert!(!l.transmitting());
        l.mic_muted = false;
        l.deafened = true;
        assert!(!l.transmitting());
        l.deafened = false;
        l.push_to_talk = true;
        assert!(!l.transmitting());
        l.ptt_pressed = true;
        assert!(l.transmitting());
    }

    #[test]
    fn own_identity_candidates() {
        let ids = own_identities("@a:b", "DEV", None);
        assert_eq!(ids[0], rtc::hashed_identity("@a:b", "@a:b:DEV"));
        assert_eq!(
            ids[1],
            rtc::legacy_hashed_identity("@a:b", "DEV", "@a:b:DEV")
        );
        assert_eq!(ids[2], "@a:b:DEV");
        let ids = own_identities("@a:b", "DEV", Some("SUB".into()));
        assert_eq!(ids[0], "SUB");
        assert_eq!(ids.len(), 4);
    }
}
