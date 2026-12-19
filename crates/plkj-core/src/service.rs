//! Matrix サービス本体。
//!
//! tokio ランタイム上で動き、UI とはチャンネル（[`Command`] / [`CoreEvent`]）だけでやり取りする。

use plkj_i18n::{t, tf};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};

use futures::{StreamExt, pin_mut};
use imbl::Vector;
use matrix_sdk::{
    Client, Room, RoomMemberships, RoomState,
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    room::edit::EditedContent,
    ruma::{
        OwnedEventId, OwnedRoomId, OwnedRoomOrAliasId, OwnedUserId, UInt,
        api::client::{receipt::create_receipt::v3::ReceiptType, room::create_room, uiaa},
        events::{
            AnySyncTimelineEvent, InitialStateEvent,
            receipt::ReceiptThread,
            room::{
                encryption::RoomEncryptionEventContent,
                message::{
                    OriginalSyncRoomMessageEvent, RoomMessageEventContent,
                    RoomMessageEventContentWithoutRelation,
                },
            },
            space::child::SpaceChildEventContent,
        },
        serde::Raw,
    },
};
use matrix_sdk_ui::eyeball_im::VectorDiff;
use matrix_sdk_ui::{
    room_list_service::{RoomListItem, filters},
    sync_service::{self, SyncService},
    timeline::{
        AttachmentConfig, LatestEventValue, RoomExt, Timeline, TimelineEventItemId, TimelineItem,
    },
};
use tokio::sync::{Mutex, RwLock};
use zeroize::Zeroizing;

use crate::{
    convert::{ConvertCtx, content_summary, convert_item, media_ref_from_mxc, media_source},
    crypto,
    model::*,
    notify::{IncomingMessage, should_notify},
    secrets::SecretStore,
    session::{self, AccountIndex},
    settings::{AppDirs, Settings},
};

/// UI → コア
#[derive(Debug)]
pub enum Command {
    TryRestore,
    Login {
        homeserver: String,
        username: String,
        password: Zeroizing<String>,
    },
    Logout,
    /// ログアウトしても安全か（リカバリー未設定かつ最後のデバイスでないか）を調べる
    CheckLogout,

    OpenRoom(RoomId),
    CloseRoom(RoomId),
    SendMessage {
        room_id: RoomId,
        body: String,
        reply_to: Option<EventId>,
    },
    EditMessage {
        room_id: RoomId,
        item_id: String,
        event_id: Option<EventId>,
        body: String,
    },
    Redact {
        room_id: RoomId,
        item_id: String,
        event_id: Option<EventId>,
    },
    /// 送信失敗したローカルエコーを再送する
    RetrySend {
        room_id: RoomId,
        item_id: String,
    },
    /// 送信失敗（または送信待ち）のローカルエコーを破棄する
    DiscardSend {
        room_id: RoomId,
        item_id: String,
    },
    ToggleReaction {
        room_id: RoomId,
        item_id: String,
        event_id: Option<EventId>,
        key: String,
    },
    PaginateBack {
        room_id: RoomId,
    },
    Typing {
        room_id: RoomId,
        typing: bool,
    },
    MarkRead {
        room_id: RoomId,
    },
    SendFile {
        room_id: RoomId,
        path: PathBuf,
    },
    Forward {
        room_id: RoomId,
        body: String,
        media: Option<MediaRef>,
        filename: String,
    },
    SetRoomAvatar {
        room_id: RoomId,
        path: PathBuf,
    },
    LoadImagePacks(RoomId),
    LoadRoomHistory(RoomId), 
    SetRoomName {
        room_id: RoomId,
        name: String,
    },
    SetRoomTopic {
        room_id: RoomId,
        topic: String,
    },
    SendSticker {
        room_id: RoomId,
        body: String,
        media: MediaRef,
    },
    SaveMedia {
        media: MediaRef,
        dest: PathBuf,
    },
    FetchMedia {
        media: MediaRef,
        thumbnail: Option<(u32, u32)>,
    },
    FetchLinkPreview {
        url: String,
    },
    Pin {
        room_id: RoomId,
        event_id: EventId,
        pin: bool,
    },

    CreateRoom {
        name: String,
        topic: Option<String>,
        encrypted: bool,
    },
    CreateDm {
        user_id: UserId,
    },
    /// ユーザーディレクトリ検索（招待・DM作成用）
    SearchUsers(String),
    JoinRoom(String),
    LeaveRoom(RoomId),
    AcceptInvite(RoomId),
    RejectInvite(RoomId),
    LoadRoomDetails(RoomId),
    Invite {
        room_id: RoomId,
        user_id: UserId,
    },
    Kick {
        room_id: RoomId,
        user_id: UserId,
        reason: Option<String>,
    },
    /// BAN を解除する
    Unban {
        room_id: RoomId,
        user_id: UserId,
    },
    Ban {
        room_id: RoomId,
        user_id: UserId,
        reason: Option<String>,
    },

    SetDisplayName(String),
    SetAvatar(PathBuf),
    LoadDevices,
    RenameDevice {
        device_id: String,
        name: String,
    },
    DeleteDevice {
        device_id: String,
        password: Zeroizing<String>,
    },

    RequestSelfVerification,
    RequestUserVerification {
        user_id: UserId,
    },
    AcceptVerification {
        user_id: UserId,
        flow_id: String,
    },
    ConfirmSas {
        user_id: UserId,
        flow_id: String,
    },
    MismatchSas {
        user_id: UserId,
        flow_id: String,
    },
    CancelVerification {
        user_id: UserId,
        flow_id: String,
    },
    Recover {
        key: Zeroizing<String>,
    },
    ResetRecoveryKey,
    EnableRecovery,
    ResetIdentity {
        password: Zeroizing<String>,
    },
    RefreshEncryptionStatus,

    IgnoreUser(UserId),
    UnignoreUser(UserId),
    LoadIgnoredUsers,

    UpdateSettings(Box<Settings>),
    ClearCache,
    SetFocusedRoom(Option<RoomId>),
}

/// コア → UI
#[derive(Debug, Clone)]
pub enum CoreEvent {
    NeedsLogin,
    LoginFailed(String),
    LoggedIn {
        account: AccountInfo,
        client: Client,
        new_identity: bool,
    },
    LoggedOut,
    /// トークンが無効になりログイン画面へ戻った
    SessionExpired {
        user_id: Option<String>,
        homeserver: Option<String>,
    },
    Sync(SyncStatus),
    Rooms(Arc<Vec<RoomSummary>>),
    Spaces(Arc<Vec<SpaceSummary>>),
    Timeline(TimelineSnapshot),
    Typing {
        room_id: RoomId,
        users: Vec<String>,
    },
    RoomDetails(Box<RoomDetails>),
    /// 部屋のメンバーが変わった（読み込み済みの詳細を更新する合図）
    MembersChanged(RoomId),
    Media {
        media: MediaRef,
        thumbnail: Option<(u32, u32)>,
        bytes: Arc<Vec<u8>>,
    },
    MediaFailed {
        media: MediaRef,
    },
    LinkPreview(LinkPreview),
    Devices(Vec<DeviceInfo>),
    Verification(VerificationView),
    Encryption(EncryptionStatus),
    /// 新しく生成されたリカバリーキー。表示のみで保存しない。
    RecoveryKey(RecoveryKeyDisplay),
    IgnoredUsers(Vec<UserId>),
    ImagePacks(Vec<ImagePack>),
    Profile {
        display_name: Option<String>,
        avatar: Option<MediaRef>,
    },
    Notification {
        room_id: RoomId,
        title: String,
        body: String,
    },
    Info(String),
    Error(String),
    JoinedRoom(RoomId),
    UserSearch {
        term: String,
        results: Vec<UserSearchResult>,
    },
    /// `CheckLogout` の結果。risky=true なら過去の暗号化メッセージが読めなくなる
    LogoutCheck {
        risky: bool,
    },
}

/// リカバリーキーの表示用ラッパー（Debugで中身を出さない）
#[derive(Clone)]
pub struct RecoveryKeyDisplay(pub Arc<Zeroizing<String>>);
impl std::fmt::Debug for RecoveryKeyDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryKeyDisplay([REDACTED])")
    }
}

/// UI 側が持つハンドル
#[derive(Clone)]
pub struct CoreHandle {
    pub commands: async_channel::Sender<Command>,
    pub events: async_channel::Receiver<CoreEvent>,
    pub runtime: tokio::runtime::Handle,
}

impl CoreHandle {
    pub fn send(&self, cmd: Command) {
        if self.commands.try_send(cmd).is_err() {
            tracing::error!("コアへのコマンド送信に失敗しました");
        }
    }
}

struct OpenTimeline {
    timeline: Arc<Timeline>,
    task: tokio::task::JoinHandle<()>,
    typing_task: Option<tokio::task::JoinHandle<()>>,
    reached_start: Arc<std::sync::atomic::AtomicBool>,
}

struct Session {
    client: Client,
    account_key: String,
    sync: Arc<SyncService>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

pub(crate) struct Inner {
    pub(crate) dirs: AppDirs,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) settings: RwLock<Settings>,
    pub(crate) events: async_channel::Sender<CoreEvent>,
    session: Mutex<Option<Session>>,
    timelines: Mutex<HashMap<RoomId, OpenTimeline>>,
    focused_room: StdMutex<Option<RoomId>>,
    started_at: u64,
}

impl Inner {
    pub(crate) fn emit(&self, ev: CoreEvent) {
        let _ = self.events.try_send(ev);
    }

    pub(crate) fn error(&self, msg: impl Into<String>) {
        self.emit(CoreEvent::Error(msg.into()));
    }

    async fn client(&self) -> Option<Client> {
        self.session.lock().await.as_ref().map(|s| s.client.clone())
    }
}

/// サービスを起動する。tokio ランタイムを専用スレッドで動かす。
pub fn start(
    dirs: AppDirs,
    secrets: Arc<dyn SecretStore>,
    settings: Settings,
) -> anyhow::Result<CoreHandle> {
    let (cmd_tx, cmd_rx) = async_channel::unbounded::<Command>();
    let (ev_tx, ev_rx) = async_channel::unbounded::<CoreEvent>();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("plkj-core")
        .build()?;
    let handle = runtime.handle().clone();
    let inner = Arc::new(Inner {
        dirs,
        secrets,
        settings: RwLock::new(settings),
        events: ev_tx,
        session: Mutex::new(None),
        timelines: Mutex::new(HashMap::new()),
        focused_room: StdMutex::new(None),
        started_at: now_ms(),
    });
    std::thread::Builder::new()
        .name("plkj-runtime".into())
        .spawn(move || {
            runtime.block_on(async move {
                while let Ok(cmd) = cmd_rx.recv().await {
                    let inner = inner.clone();
                    // 各コマンドは独立タスクで処理（長い処理がUIをブロックしないように）
                    tokio::spawn(async move { handle_command(inner, cmd).await });
                }
            });
        })?;
    Ok(CoreHandle {
        commands: cmd_tx,
        events: ev_rx,
        runtime: handle,
    })
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn parse_room(id: &str) -> Option<OwnedRoomId> {
    id.parse().ok()
}

fn parse_user(id: &str) -> Option<OwnedUserId> {
    id.parse().ok()
}

fn item_id(item_id: &str, event_id: &Option<EventId>) -> Option<TimelineEventItemId> {
    if let Some(e) = event_id {
        return e
            .parse::<OwnedEventId>()
            .ok()
            .map(TimelineEventItemId::EventId);
    }
    let _ = item_id;
    None
}

async fn handle_command(inner: Arc<Inner>, cmd: Command) {
    if let Err(e) = handle_command_inner(&inner, cmd).await {
        inner.error(e.to_string());
    }
}

async fn handle_command_inner(inner: &Arc<Inner>, cmd: Command) -> anyhow::Result<()> {
    match cmd {
        Command::TryRestore => try_restore(inner).await,
        Command::Login {
            homeserver,
            username,
            password,
        } => {
            let res = session::login_with_password(
                &inner.dirs,
                inner.secrets.as_ref(),
                &homeserver,
                &username,
                password,
            )
            .await;
            match res {
                Ok((outcome, new_identity)) => {
                    AccountIndex {
                        last_account: Some(outcome.account_key.clone()),
                    }
                    .save(&inner.dirs);
                    start_session(inner, outcome.client, outcome.account_key, new_identity).await;
                }
                Err(e) => inner.emit(CoreEvent::LoginFailed(e.to_string())),
            }
            Ok(())
        }
        Command::Logout => {
            let sess = inner.session.lock().await.take();
            close_all_timelines(inner).await;
            if let Some(s) = sess {
                s.sync.stop().await;
                for t in s.tasks {
                    t.abort();
                }
                session::logout(
                    &s.client,
                    &inner.dirs,
                    inner.secrets.as_ref(),
                    &s.account_key,
                )
                .await?;
            }
            AccountIndex::default().save(&inner.dirs);
            inner.emit(CoreEvent::LoggedOut);
            Ok(())
        }
        Command::CheckLogout => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let recovery_ok = matches!(
                client.encryption().recovery().state(),
                matrix_sdk::encryption::recovery::RecoveryState::Enabled
            );
            let devices = client.devices().await.map(|r| r.devices.len()).unwrap_or(2);
            inner.emit(CoreEvent::LogoutCheck {
                risky: !recovery_ok && devices <= 1,
            });
            Ok(())
        }
        Command::RetrySend { room_id, item_id } => {
            let tl = timeline(inner, &room_id).await?;
            let id = TimelineEventItemId::TransactionId(item_id.into());
            if !tl
                .retry_send(&id, matrix_sdk_ui::timeline::SendTarget::Event)
                .await?
            {
                inner.emit(CoreEvent::Info(
                    t!(
                        "再送するメッセージはありません",
                        "There is no message to resend"
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        Command::DiscardSend { room_id, item_id } => {
            let tl = timeline(inner, &room_id).await?;
            let id = TimelineEventItemId::TransactionId(item_id.into());
            tl.abort_send(&id, matrix_sdk_ui::timeline::SendTarget::Event)
                .await?;
            Ok(())
        }
        Command::SearchUsers(term) => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let mut results: Vec<UserSearchResult> = Vec::new();
            if let Ok(resp) = client.search_users(&term, 20).await {
                for u in resp.results {
                    results.push(UserSearchResult {
                        user_id: u.user_id.to_string(),
                        display_name: u.display_name,
                        avatar: u.avatar_url.as_ref().map(|m| media_ref_from_mxc(m)),
                    });
                }
            }
            // ディレクトリに出ない相手でも、完全なユーザーIDなら候補に入れる
            if let Some(uid) = parse_user(term.trim())
                && !results.iter().any(|r| r.user_id == uid.as_str())
            {
                results.insert(
                    0,
                    UserSearchResult {
                        user_id: uid.to_string(),
                        display_name: None,
                        avatar: None,
                    },
                );
            }
            inner.emit(CoreEvent::UserSearch { term, results });
            Ok(())
        }
        Command::OpenRoom(room_id) => open_timeline(inner, room_id).await,
        Command::CloseRoom(room_id) => {
            if let Some(t) = inner.timelines.lock().await.remove(&room_id) {
                t.task.abort();
                if let Some(tt) = t.typing_task {
                    tt.abort();
                }
            }
            Ok(())
        }
        Command::SendMessage {
            room_id,
            body,
            reply_to,
        } => {
            let tl = timeline(inner, &room_id).await?;
            let markdown = inner.settings.read().await.preferences.markdown;
            // ``` フェンスは Markdown 設定に関わらずコードブロックとして送る
            let has_fence = body.contains("```");
            let content = if markdown || has_fence {
                RoomMessageEventContentWithoutRelation::text_markdown(&body)
            } else {
                RoomMessageEventContentWithoutRelation::text_plain(&body)
            };
            let content = content.add_mentions(mentions_from_body(&body));
            let content = match if has_fence { None } else { mention_html(&body) } {
                Some((plain, html)) => {
                    RoomMessageEventContentWithoutRelation::text_html(plain, html)
                        .add_mentions(mentions_from_body(&body))
                }
                None => content,
            };
            let content = if !has_fence && body.contains(':') {
                match fetch_image_packs(inner, &room_id).await {
                    Ok(packs) => match emoticon_html(&body, &packs) {
                        Some(html) => RoomMessageEventContentWithoutRelation::text_html(body.clone(), html)
                            .add_mentions(mentions_from_body(&body)),
                        None => content,
                    },
                    Err(_) => content,
                }
            } else {
                content
            };
            if let Some(reply) = reply_to.and_then(|e| e.parse::<OwnedEventId>().ok()) {
                tl.send_reply(content, reply).await?;
            } else {
                tl.send(RoomMessageEventContent::from(content).into())
                    .await?;
            }
            if let Some(room) = tl.room().client().get_room(tl.room().room_id()) {
                let _ = room.typing_notice(false).await;
            }
            Ok(())
        }
        Command::EditMessage {
            room_id,
            item_id: iid,
            event_id,
            body,
        } => {
            let tl = timeline(inner, &room_id).await?;
            let id = item_id(&iid, &event_id).ok_or_else(|| {
                anyhow::anyhow!(t!(
                    "編集対象が見つかりません",
                    "The message to edit was not found"
                ))
            })?;
            let markdown = inner.settings.read().await.preferences.markdown;
            let has_fence = body.contains("```");
            let content = if markdown || has_fence {
                RoomMessageEventContentWithoutRelation::text_markdown(&body)
            } else {
                RoomMessageEventContentWithoutRelation::text_plain(&body)
            };
            let content = match if has_fence { None } else { mention_html(&body) } {
                Some((plain, html)) => {
                    RoomMessageEventContentWithoutRelation::text_html(plain, html)
                }
                None => content,
            };
            tl.edit(&id, EditedContent::RoomMessage(content)).await?;
            Ok(())
        }
        Command::Redact {
            room_id,
            item_id: iid,
            event_id,
        } => {
            let tl = timeline(inner, &room_id).await?;
            let id = item_id(&iid, &event_id).ok_or_else(|| {
                anyhow::anyhow!(t!(
                    "削除対象が見つかりません",
                    "The message to delete was not found"
                ))
            })?;
            tl.redact(&id, None).await?;
            Ok(())
        }
        Command::ToggleReaction {
            room_id,
            item_id: iid,
            event_id,
            key,
        } => {
            let tl = timeline(inner, &room_id).await?;
            let id = item_id(&iid, &event_id)
                .ok_or_else(|| anyhow::anyhow!(t!("対象が見つかりません", "Target not found")))?;
            tl.toggle_reaction(&id, &key).await?;
            Ok(())
        }
        Command::PaginateBack { room_id } => {
            let (tl, flag) = {
                let map = inner.timelines.lock().await;
                let t = map.get(&room_id).ok_or_else(|| {
                    anyhow::anyhow!(t!("ルームが開かれていません", "No room is open"))
                })?;
                (t.timeline.clone(), t.reached_start.clone())
            };
            let reached = tl.paginate_backwards(30).await?;
            flag.store(reached, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        Command::Typing { room_id, typing } => {
            if !inner.settings.read().await.preferences.send_typing {
                return Ok(());
            }
            if let Some(room) = room_by_id(inner, &room_id).await {
                room.typing_notice(typing).await?;
            }
            Ok(())
        }
        Command::MarkRead { room_id } => {
            let tl = timeline(inner, &room_id).await?;
            // 「既読を送る」がオフなら、他人に見えない m.read.private を送る
            let receipt = if inner.settings.read().await.preferences.send_read_receipts {
                ReceiptType::Read
            } else {
                ReceiptType::ReadPrivate
            };
            tl.mark_as_read(receipt).await?;
            Ok(())
        }
        Command::SendFile { room_id, path } => {
            let tl = timeline(inner, &room_id).await?;
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            let mut config = AttachmentConfig::default();
            // 画像は縦横の大きさを付けて送る（受信側が正しい比率で枠を用意できるように）
            if mime.type_() == mime::IMAGE
                && let Ok((w, h)) = image::image_dimensions(&path)
            {
                let size = tokio::fs::metadata(&path)
                    .await
                    .ok()
                    .and_then(|m| UInt::new(m.len()));
                config.info = Some(matrix_sdk::attachment::AttachmentInfo::Image(
                    matrix_sdk::attachment::BaseImageInfo {
                        width: Some(UInt::from(w)),
                        height: Some(UInt::from(h)),
                        size,
                        is_animated: Some(mime.subtype() == mime::GIF),
                        ..Default::default()
                    },
                ));
            }
            tl.send_attachment(path, mime, config).await?;
            Ok(())
        }
        Command::Forward { room_id, body, media, filename } => {
            forward_message(inner, &room_id, &body, media, &filename).await
        }
        Command::SetRoomAvatar { room_id, path } => {
            set_room_avatar(inner, &room_id, &path).await
        }
        Command::LoadImagePacks(room_id) => load_image_packs(inner, &room_id).await,
        Command::LoadRoomHistory(room_id) => {
            let tl = timeline(inner, &room_id).await?;
            for _ in 0..40 {
                if tl.paginate_backwards(50).await? {
                    break;
                }
            }
            Ok(())
        }
        Command::SetRoomName { room_id, name } => set_room_name(inner, &room_id, name).await,
        Command::SetRoomTopic { room_id, topic } => set_room_topic(inner, &room_id, &topic).await,
        Command::SendSticker { room_id, body, media } => {
            send_sticker(inner, &room_id, &body, &media).await
        }
        Command::SaveMedia { media, dest } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let source = media_source(&media)
                .ok_or_else(|| anyhow::anyhow!(t!("不正なメディア", "Invalid media")))?;
            let bytes = client
                .media()
                .get_media_content(
                    &MediaRequestParameters {
                        source,
                        format: MediaFormat::File,
                    },
                    true,
                )
                .await?;
            tokio::fs::write(&dest, bytes).await?;
            inner.emit(CoreEvent::Info(tf!(
                "保存しました: {}",
                "Saved: {}",
                dest.display()
            )));
            Ok(())
        }
        Command::FetchMedia { media, thumbnail } => {
            let Some(client) = inner.client().await else {
                return Ok(());
            };
            let Some(source) = media_source(&media) else {
                return Ok(());
            };
            let format = match thumbnail {
                Some((w, h)) => MediaFormat::Thumbnail(MediaThumbnailSettings::new(
                    UInt::from(w),
                    UInt::from(h),
                )),
                None => MediaFormat::File,
            };
            let mut result = client
                .media()
                .get_media_content(
                    &MediaRequestParameters {
                        source: source.clone(),
                        format,
                    },
                    true,
                )
                .await;
            // サムネイルを作れないサーバー・メディアもあるので、そのときは元のファイルを取りに行く
            if result.is_err() && thumbnail.is_some() {
                result = client
                    .media()
                    .get_media_content(
                        &MediaRequestParameters {
                            source,
                            format: MediaFormat::File,
                        },
                        true,
                    )
                    .await;
            }
            match result {
                Ok(bytes) => inner.emit(CoreEvent::Media {
                    media,
                    thumbnail,
                    bytes: Arc::new(bytes),
                }),
                Err(e) => {
                    tracing::debug!("media fetch failed: {e}");
                    inner.emit(CoreEvent::MediaFailed { media });
                }
            }
            Ok(())
        }
        Command::FetchLinkPreview { url } => {
            if !inner.settings.read().await.preferences.link_previews {
                return Ok(());
            }
            let Some(client) = inner.client().await else {
                return Ok(());
            };
            if let Some(p) = crate::link_preview::fetch(&client, &url).await {
                inner.emit(CoreEvent::LinkPreview(p));
            }
            Ok(())
        }
        Command::Pin {
            room_id,
            event_id,
            pin,
        } => {
            let room = room_by_id(inner, &room_id)
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
            let eid: OwnedEventId = event_id.parse()?;
            // 同期でピン一覧が来ていないため、サーバーの現在値に対して付け外しする
            let client = inner.client().await.ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let req = matrix_sdk::ruma::api::client::state::get_state_event_for_key::v3::Request::new(room.room_id().to_owned(), matrix_sdk::ruma::events::StateEventType::RoomPinnedEvents, String::new());
            let mut ids: Vec<OwnedEventId> = Vec::new();
            if let Ok(resp) = client.send(req).await {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(resp.event_or_content.get()) {
                    if let Some(arr) = v["pinned"].as_array() {
                        ids = arr.iter().filter_map(|e| e.as_str()).filter_map(|s| s.parse().ok()).collect();
                    }
                }
            }
            if pin {
                if !ids.contains(&eid) {
                    ids.push(eid);
                }
            } else {
                ids.retain(|e| e != &eid);
            }
            room.send_state_event(matrix_sdk::ruma::events::room::pinned_events::RoomPinnedEventsEventContent::new(ids)).await?;
            load_room_details(inner, &room_id).await
        }
        Command::CreateRoom {
            name,
            topic,
            encrypted,
        } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let mut req = create_room::v3::Request::new();
            req.name = Some(name);
            req.topic = topic;
            if encrypted {
                let ev = InitialStateEvent::with_empty_state_key(
                    RoomEncryptionEventContent::with_recommended_defaults(),
                );
                req.initial_state = vec![Raw::new(&ev)?.cast_unchecked()];
            }
            let room = client.create_room(req).await?;
            inner.emit(CoreEvent::JoinedRoom(room.room_id().to_string()));
            Ok(())
        }
        Command::CreateDm { user_id } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let uid = parse_user(&user_id).ok_or_else(|| {
                anyhow::anyhow!(t!(
                    "ユーザーIDの形式が正しくありません",
                    "Invalid user ID format"
                ))
            })?;
            let room = match client.get_dm_room(&uid) {
                Some(r) => r,
                None => client.create_dm(&uid).await?,
            };
            inner.emit(CoreEvent::JoinedRoom(room.room_id().to_string()));
            Ok(())
        }
        Command::JoinRoom(id_or_alias) => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let id: OwnedRoomOrAliasId = id_or_alias.trim().parse().map_err(|_| {
                anyhow::anyhow!(t!(
                    "ルームIDまたはエイリアスの形式が正しくありません",
                    "Invalid room ID or alias format"
                ))
            })?;
            let room = client.join_room_by_id_or_alias(&id, &[]).await?;
            inner.emit(CoreEvent::JoinedRoom(room.room_id().to_string()));
            Ok(())
        }
        Command::LeaveRoom(room_id) | Command::RejectInvite(room_id) => {
            let room = room_by_id(inner, &room_id)
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
            room.leave().await?;
            Ok(())
        }
        Command::AcceptInvite(room_id) => {
            let room = room_by_id(inner, &room_id)
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
            room.join().await?;
            inner.emit(CoreEvent::JoinedRoom(room_id));
            Ok(())
        }
        Command::LoadRoomDetails(room_id) => load_room_details(inner, &room_id).await,
        Command::Invite { room_id, user_id } => {
            let room = room_by_id(inner, &room_id)
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
            let uid = parse_user(&user_id).ok_or_else(|| {
                anyhow::anyhow!(t!(
                    "ユーザーIDの形式が正しくありません",
                    "Invalid user ID format"
                ))
            })?;
            room.invite_user_by_id(&uid).await?;
            inner.emit(CoreEvent::Info(tf!(
                "{user_id} を招待しました",
                "Invited {user_id}"
            )));
            load_room_details(inner, &room_id).await
        }
        Command::Kick {
            room_id,
            user_id,
            reason,
        } => {
            let room = room_by_id(inner, &room_id)
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
            let uid = parse_user(&user_id)
                .ok_or_else(|| anyhow::anyhow!(t!("ユーザーIDが不正です", "Invalid user ID")))?;
            room.kick_user(&uid, reason.as_deref()).await?;
            load_room_details(inner, &room_id).await
        }
        Command::Unban { room_id, user_id } => {
            let room = room_by_id(inner, &room_id)
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
            let uid = parse_user(&user_id)
                .ok_or_else(|| anyhow::anyhow!(t!("ユーザーIDが不正です", "Invalid user ID")))?;
            room.unban_user(&uid, None).await?;
            load_room_details(inner, &room_id).await
        }
        Command::Ban {
            room_id,
            user_id,
            reason,
        } => {
            let room = room_by_id(inner, &room_id)
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
            let uid = parse_user(&user_id)
                .ok_or_else(|| anyhow::anyhow!(t!("ユーザーIDが不正です", "Invalid user ID")))?;
            room.ban_user(&uid, reason.as_deref()).await?;
            load_room_details(inner, &room_id).await
        }
        Command::SetDisplayName(name) => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            client.account().set_display_name(Some(&name)).await?;
            emit_profile(inner, &client).await;
            Ok(())
        }
        Command::SetAvatar(path) => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let data = tokio::fs::read(&path).await?;
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            if mime.type_() != mime::IMAGE {
                anyhow::bail!(t!("画像ファイルを選択してください", "Choose an image file"));
            }
            client.account().upload_avatar(&mime, data).await?;
            emit_profile(inner, &client).await;
            Ok(())
        }
        Command::LoadDevices => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::emit_devices(inner, &client).await
        }
        Command::RenameDevice { device_id, name } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            client
                .rename_device(device_id.as_str().into(), &name)
                .await?;
            crypto::emit_devices(inner, &client).await
        }
        Command::DeleteDevice {
            device_id,
            password,
        } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::delete_device(&client, &device_id, password).await?;
            crypto::emit_devices(inner, &client).await
        }
        Command::RequestSelfVerification => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::request_self_verification(inner.clone(), client).await
        }
        Command::RequestUserVerification { user_id } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::request_user_verification(inner.clone(), client, &user_id).await
        }
        Command::AcceptVerification { user_id, flow_id } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::accept_verification(inner.clone(), client, &user_id, &flow_id).await
        }
        Command::ConfirmSas { user_id, flow_id } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::confirm_sas(inner, &client, &user_id, &flow_id, true).await
        }
        Command::MismatchSas { user_id, flow_id } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::confirm_sas(inner, &client, &user_id, &flow_id, false).await
        }
        Command::CancelVerification { user_id, flow_id } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::cancel_verification(&client, &user_id, &flow_id).await
        }
        Command::Recover { key } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            // リカバリーキーは入力時に使うだけで保存しない
            client
                .encryption()
                .recovery()
                .recover(key.trim())
                .await
                .map_err(|e| {
                    anyhow::anyhow!(tf!(
                        "リカバリーキーで復元できませんでした: {e}",
                        "Could not restore with the recovery key: {e}"
                    ))
                })?;
            drop(key);
            inner.emit(CoreEvent::Info(
                t!(
                    "リカバリーキーで鍵を復元しました",
                    "Keys restored with the recovery key"
                )
                .into(),
            ));
            crypto::emit_status(inner, &client).await;
            Ok(())
        }
        Command::EnableRecovery => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let key = client.encryption().recovery().enable().await?;
            inner.emit(CoreEvent::RecoveryKey(RecoveryKeyDisplay(Arc::new(
                Zeroizing::new(key),
            ))));
            crypto::emit_status(inner, &client).await;
            Ok(())
        }
        Command::ResetRecoveryKey => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let key = client.encryption().recovery().reset_key().await?;
            inner.emit(CoreEvent::RecoveryKey(RecoveryKeyDisplay(Arc::new(
                Zeroizing::new(key),
            ))));
            crypto::emit_status(inner, &client).await;
            Ok(())
        }
        Command::ResetIdentity { password } => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            crypto::reset_identity(inner, &client, password).await
        }
        Command::RefreshEncryptionStatus => {
            if let Some(client) = inner.client().await {
                crypto::emit_status(inner, &client).await;
            }
            Ok(())
        }
        Command::IgnoreUser(user_id) => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let uid = parse_user(&user_id)
                .ok_or_else(|| anyhow::anyhow!(t!("ユーザーIDが不正です", "Invalid user ID")))?;
            client.account().ignore_user(&uid).await?;
            emit_ignored(inner, &client).await;
            Ok(())
        }
        Command::UnignoreUser(user_id) => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            let uid = parse_user(&user_id)
                .ok_or_else(|| anyhow::anyhow!(t!("ユーザーIDが不正です", "Invalid user ID")))?;
            client.account().unignore_user(&uid).await?;
            emit_ignored(inner, &client).await;
            Ok(())
        }
        Command::LoadIgnoredUsers => {
            if let Some(client) = inner.client().await {
                emit_ignored(inner, &client).await;
            }
            Ok(())
        }
        Command::UpdateSettings(s) => {
            let path = inner.dirs.settings_file();
            s.save(&path)?;
            let changed_timeline_opts = {
                let old = inner.settings.read().await;
                old.preferences.show_join_leave != s.preferences.show_join_leave
                    || old.preferences.show_read_receipts != s.preferences.show_read_receipts
            };
            *inner.settings.write().await = *s;
            if changed_timeline_opts {
                // 再購読して表示を作り直す
                let rooms: Vec<RoomId> = inner.timelines.lock().await.keys().cloned().collect();
                for r in rooms {
                    close_timeline(inner, &r).await;
                    open_timeline(inner, r).await?;
                }
            }
            Ok(())
        }
        Command::ClearCache => {
            let client = inner
                .client()
                .await
                .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
            close_all_timelines(inner).await;
            if let Some(cache) = client.event_cache() {
                cache.clear_all_rooms().await?;
            }
            if let Ok(store) = client.media_store().lock().await
                && let Err(e) = store.clean().await
            {
                tracing::warn!("media cache clean failed: {e}");
            }
            inner.emit(CoreEvent::Info(
                t!("キャッシュを消去しました", "Cache cleared").into(),
            ));
            Ok(())
        }
        Command::SetFocusedRoom(room) => {
            *inner.focused_room.lock().unwrap() = room;
            Ok(())
        }
    }
}

/// 使われなくなったアカウントのローカルストア（ログアウトに失敗した等で残ったもの）を消す
fn remove_stale_stores(dirs: &AppDirs, keep: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(dirs.data.join("stores")) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("acct-") && Some(name.as_str()) != keep {
            tracing::info!("使われていないローカルストアを削除します");
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

async fn try_restore(inner: &Arc<Inner>) -> anyhow::Result<()> {
    let idx = AccountIndex::load(&inner.dirs);
    remove_stale_stores(&inner.dirs, idx.last_account.as_deref());
    let Some(key) = idx.last_account else {
        inner.emit(CoreEvent::NeedsLogin);
        return Ok(());
    };
    match session::restore(&inner.dirs, inner.secrets.as_ref(), &key).await {
        Ok(Some(outcome)) => {
            start_session(inner, outcome.client, outcome.account_key, false).await;
        }
        Ok(None) => inner.emit(CoreEvent::NeedsLogin),
        Err(e) => {
            inner.emit(CoreEvent::LoginFailed(e.to_string()));
            inner.emit(CoreEvent::NeedsLogin);
        }
    }
    Ok(())
}

/// トークンが無効になった（サーバー側でデバイスが消された等）。
/// 同期を止め、保管庫の秘密情報とこのデバイス用のローカルデータを消してログイン画面へ戻す。
async fn expire_session(inner: &Arc<Inner>) {
    let sess = inner.session.lock().await.take();
    close_all_timelines(inner).await;
    let (mut user_id, mut homeserver) = (None, None);
    if let Some(s) = sess {
        user_id = s.client.user_id().map(|u| u.to_string());
        homeserver = Some(
            s.client
                .homeserver()
                .to_string()
                .trim_end_matches('/')
                .to_string(),
        );
        s.sync.stop().await;
        for t in s.tasks {
            t.abort();
        }
        let _ = session::logout(
            &s.client,
            &inner.dirs,
            inner.secrets.as_ref(),
            &s.account_key,
        )
        .await;
    }
    AccountIndex::default().save(&inner.dirs);
    inner.emit(CoreEvent::SessionExpired {
        user_id,
        homeserver,
    });
}

async fn start_session(
    inner: &Arc<Inner>,
    client: Client,
    account_key: String,
    new_identity: bool,
) {
    let sync = match SyncService::builder(client.clone())
        .with_offline_mode()
        .build()
        .await
    {
        Ok(s) => Arc::new(s),
        Err(e) => {
            inner.emit(CoreEvent::LoginFailed(tf!("同期サービスを開始できません（ホームサーバーが Simplified Sliding Sync に対応している必要があります）: {e}", "Cannot start the sync service (the homeserver must support Simplified Sliding Sync): {e}"
            )));
            return;
        }
    };
    let mut tasks = Vec::new();

    // トークン更新を保管庫へ反映
    {
        let inner2 = inner.clone();
        let client2 = client.clone();
        let key = account_key.clone();
        let mut rx = client.subscribe_to_session_changes();
        tasks.push(tokio::spawn(async move {
            while let Ok(change) = rx.recv().await {
                match change {
                    matrix_sdk::SessionChange::TokensRefreshed => {
                        if let Err(e) =
                            session::persist_tokens(&client2, inner2.secrets.as_ref(), &key)
                        {
                            inner2.error(e.to_string());
                        }
                    }
                    matrix_sdk::SessionChange::UnknownToken(_) => {
                        // このタスク自身も止めるので、後始末は別タスクで行う
                        let inner3 = inner2.clone();
                        tokio::spawn(async move { expire_session(&inner3).await });
                        break;
                    }
                }
            }
        }));
    }

    // 同期状態
    {
        let inner2 = inner.clone();
        let sync2 = sync.clone();
        let client2 = client.clone();
        let mut state = sync.state();
        tasks.push(tokio::spawn(async move {
            // エラーで停止した同期は SDK が自動再開しないため、待ち時間を伸ばしながら再開する。
            // オフライン状態は offline mode が /versions を監視して自動で復帰する。
            let mut backoff = Duration::from_secs(1);
            loop {
                let s = state.get();
                let is_error = matches!(s, sync_service::State::Error(_));
                if matches!(s, sync_service::State::Running) {
                    backoff = Duration::from_secs(1);
                    // 通信エラーで止まった送信待ちを再開する（SDK は回復可能なエラーで部屋ごとの送信を止める）
                    client2.send_queue().set_enabled(true).await;
                }
                inner2.emit(CoreEvent::Sync(match s {
                    sync_service::State::Running => SyncStatus::Running,
                    sync_service::State::Idle | sync_service::State::Terminated => SyncStatus::Idle,
                    sync_service::State::Error(_) => SyncStatus::Error,
                    sync_service::State::Offline => SyncStatus::Offline,
                }));
                if is_error {
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                    tracing::info!("同期を再開します");
                    sync2.start().await;
                    continue;
                }
                if state.next().await.is_none() {
                    break;
                }
            }
        }));
    }

    // ルーム一覧
    {
        let inner2 = inner.clone();
        let rls = sync.room_list_service();
        let client2 = client.clone();
        tasks.push(tokio::spawn(async move {
            if let Err(e) = run_room_list(inner2.clone(), client2, rls).await {
                inner2.error(tf!(
                    "ルーム一覧の取得に失敗: {e}",
                    "Failed to load the room list: {e}"
                ));
            }
        }));
    }

    // メンバーの出入り（キック・招待取り消しなどを情報パネルへ反映する）
    {
        let inner2 = inner.clone();
        client.add_event_handler(
            move |_: matrix_sdk::ruma::events::room::member::SyncRoomMemberEvent, room: Room| {
                let inner2 = inner2.clone();
                async move { inner2.emit(CoreEvent::MembersChanged(room.room_id().to_string())) }
            },
        );
    }

    // 通知用のメッセージハンドラ
    {
        let inner2 = inner.clone();
        client.add_event_handler(move |ev: OriginalSyncRoomMessageEvent, room: Room| {
            let inner2 = inner2.clone();
            async move { on_message_for_notification(inner2, ev, room).await }
        });
    }

    crypto::install_verification_handlers(inner.clone(), &client);

    sync.start().await;

    let account = AccountInfo {
        user_id: client.user_id().map(|u| u.to_string()).unwrap_or_default(),
        device_id: client
            .device_id()
            .map(|d| d.to_string())
            .unwrap_or_default(),
        homeserver: client.homeserver().to_string(),
        display_name: None,
        avatar: None,
    };
    *inner.session.lock().await = Some(Session {
        client: client.clone(),
        account_key,
        sync,
        tasks,
    });
    inner.emit(CoreEvent::LoggedIn {
        account,
        client: client.clone(),
        new_identity,
    });

    // 新しいアイデンティティを作成した場合はリカバリー（鍵バックアップ）を有効化してキーを表示
    if new_identity {
        match client.encryption().recovery().enable().await {
            Ok(key) => inner.emit(CoreEvent::RecoveryKey(RecoveryKeyDisplay(Arc::new(
                Zeroizing::new(key),
            )))),
            Err(e) => inner.error(tf!(
                "鍵バックアップを有効化できませんでした: {e}",
                "Could not enable key backup: {e}"
            )),
        }
    }
    emit_profile(inner, &client).await;
    crypto::emit_status(inner, &client).await;
    crypto::spawn_status_watchers(inner.clone(), &client);
}

async fn emit_profile(inner: &Arc<Inner>, client: &Client) {
    let dn = client.account().get_display_name().await.ok().flatten();
    let av = client
        .account()
        .get_avatar_url()
        .await
        .ok()
        .flatten()
        .map(|u| media_ref_from_mxc(&u));
    inner.emit(CoreEvent::Profile {
        display_name: dn,
        avatar: av,
    });
}

async fn emit_ignored(inner: &Arc<Inner>, client: &Client) {
    use matrix_sdk::ruma::events::ignored_user_list::IgnoredUserListEventContent;
    let list = client
        .account()
        .account_data::<IgnoredUserListEventContent>()
        .await
        .ok()
        .flatten()
        .and_then(|raw| raw.deserialize().ok())
        .map(|c| c.ignored_users.keys().map(|u| u.to_string()).collect())
        .unwrap_or_default();
    inner.emit(CoreEvent::IgnoredUsers(list));
}

async fn room_by_id(inner: &Arc<Inner>, room_id: &str) -> Option<Room> {
    let client = inner.client().await?;
    client.get_room(&parse_room(room_id)?)
}

async fn timeline(inner: &Arc<Inner>, room_id: &str) -> anyhow::Result<Arc<Timeline>> {
    if let Some(t) = inner.timelines.lock().await.get(room_id) {
        return Ok(t.timeline.clone());
    }
    open_timeline(inner, room_id.to_string()).await?;
    inner
        .timelines
        .lock()
        .await
        .get(room_id)
        .map(|t| t.timeline.clone())
        .ok_or_else(|| anyhow::anyhow!(t!("タイムラインを開けません", "Cannot open the timeline")))
}

async fn close_timeline(inner: &Arc<Inner>, room_id: &str) {
    if let Some(t) = inner.timelines.lock().await.remove(room_id) {
        t.task.abort();
        if let Some(tt) = t.typing_task {
            tt.abort();
        }
    }
}

async fn close_all_timelines(inner: &Arc<Inner>) {
    let mut map = inner.timelines.lock().await;
    for (_, t) in map.drain() {
        t.task.abort();
        if let Some(tt) = t.typing_task {
            tt.abort();
        }
    }
}

async fn open_timeline(inner: &Arc<Inner>, room_id: RoomId) -> anyhow::Result<()> {
    if inner.timelines.lock().await.contains_key(&room_id) {
        return Ok(());
    }
    let room = room_by_id(inner, &room_id)
        .await
        .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
    let tl = Arc::new(room.timeline().await?);
    let own = room.own_user_id().to_string();
    let reached_start = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let task = {
        let inner2 = inner.clone();
        let tl2 = tl.clone();
        let room_id2 = room_id.clone();
        let reached = reached_start.clone();
        tokio::spawn(async move {
            let (items, stream) = tl2.subscribe().await;
            let mut items: Vector<Arc<TimelineItem>> = items;
            pin_mut!(stream);
            emit_timeline(
                &inner2,
                &room_id2,
                &items,
                &own,
                reached.load(std::sync::atomic::Ordering::Relaxed),
            )
            .await;
            while let Some(diffs) = stream.next().await {
                for d in diffs {
                    d.apply(&mut items);
                }
                emit_timeline(
                    &inner2,
                    &room_id2,
                    &items,
                    &own,
                    reached.load(std::sync::atomic::Ordering::Relaxed),
                )
                .await;
            }
        })
    };

    let typing_task = {
        let inner2 = inner.clone();
        let room2 = room.clone();
        let room_id2 = room_id.clone();
        Some(tokio::spawn(async move {
            let (_guard, mut rx) = room2.subscribe_to_typing_notifications();
            while let Ok(users) = rx.recv().await {
                let mut names = Vec::new();
                for u in users {
                    let name = match room2.get_member_no_sync(&u).await {
                        Ok(Some(m)) => m.name().to_string(),
                        _ => u.to_string(),
                    };
                    names.push(name);
                }
                inner2.emit(CoreEvent::Typing {
                    room_id: room_id2.clone(),
                    users: names,
                });
            }
        }))
    };

    inner.timelines.lock().await.insert(
        room_id.clone(),
        OpenTimeline {
            timeline: tl.clone(),
            task,
            typing_task,
            reached_start,
        },
    );
    // 初回は少し過去ログを読み込む
    let _ = tl.paginate_backwards(30).await;
    Ok(())
}

async fn emit_timeline(
    inner: &Arc<Inner>,
    room_id: &str,
    items: &Vector<Arc<TimelineItem>>,
    own: &str,
    reached_start: bool,
) {
    let prefs = inner.settings.read().await.preferences.clone();
    let ctx = ConvertCtx {
        show_join_leave: prefs.show_join_leave,
        show_read_receipts: prefs.show_read_receipts,
        own_user_id: own,
    };
    let entries: Vec<TimelineEntry> = items.iter().filter_map(|i| convert_item(i, &ctx)).collect();
    let at_start = reached_start
        || entries
            .iter()
            .any(|e| matches!(e, TimelineEntry::TimelineStart));
    inner.emit(CoreEvent::Timeline(TimelineSnapshot {
        room_id: room_id.to_string(),
        entries: Arc::new(entries),
        reached_start: at_start,
        paginating: false,
    }));
}

/// 本文中の `@user:server` からメンション情報を作る（m.mentions）
/// メンション入り本文をHTML化する（ピル表示用）。body側は名前だけに圧縮
fn emoticon_html(body: &str, packs: &[ImagePack]) -> Option<String> {
    let mut map: HashMap<&str, &PackImage> = HashMap::new();
    for p in packs {
        for img in &p.images {
            if img.emoticon {
                map.entry(img.shortcode.as_str()).or_insert(img);
            }
        }
    }
    if map.is_empty() {
        return None;
    }
    let mut html = String::new();
    let mut rest = body;
    let mut found = false;
    while let Some(start) = rest.find(':') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(':') else { break };
        let code = &after[..end];
        if let Some(img) = map.get(code) {
            html.push_str(&escape_html(&rest[..start]));
            html.push_str(&format!("<img data-mx-emoticon height=\"32\" src=\"{}\" alt=\":{}:\" title=\":{}:\" />", img.media.uri, code, code));
            found = true;
            rest = &after[end + 1..];
        } else {
            html.push_str(&escape_html(&rest[..start + 1]));
            rest = after;
        }
    }
    if !found {
        return None;
    }
    html.push_str(&escape_html(rest));
    Some(html.replace('\n', "<br>"))
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn mention_html(body: &str) -> Option<(String, String)> {
    use std::sync::LazyLock;
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"@([a-zA-Z0-9._=\-/+]+):([a-zA-Z0-9.\-]+(?::\d+)?)").unwrap()
    });
    if !RE.is_match(body) {
        return None;
    }
    let plain = RE.replace_all(body, "$1").into_owned();
    let esc = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let html = RE
        .replace_all(&esc, |caps: &regex::Captures| {
            format!("<a href=\"https://matrix.to/#/{}\">{}</a>", &caps[0], &caps[1])
        })
        .replace('\n', "<br>");
    Some((plain, html))
}

fn mentions_from_body(body: &str) -> matrix_sdk::ruma::events::Mentions {
    use std::sync::LazyLock;
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"@[a-zA-Z0-9._=\-/+]+:[a-zA-Z0-9.\-]+(?::\d+)?").unwrap()
    });
    let users: Vec<OwnedUserId> = RE
        .find_iter(body)
        .filter_map(|m| m.as_str().parse().ok())
        .collect();
    let mut mentions = matrix_sdk::ruma::events::Mentions::with_user_ids(users);
    if body.contains("@room") {
        mentions.room = true;
    }
    mentions
}

async fn run_room_list(
    inner: Arc<Inner>,
    client: Client,
    rls: Arc<matrix_sdk_ui::RoomListService>,
) -> anyhow::Result<()> {
    let all = rls.all_rooms().await?;
    let (stream, controller) = all.entries_with_dynamic_adapters(100_000);
    controller.set_filter(Box::new(filters::new_filter_non_left()));
    pin_mut!(stream);
    let mut rooms: Vector<RoomListItem> = Vector::new();
    // 連続更新はまとめて処理する
    let mut debounce = tokio::time::interval(Duration::from_millis(250));
    debounce.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut dirty = false;
    // ルーム情報の更新（未読数・最終メッセージ）も拾う
    let mut info_rx = client.room_info_notable_update_receiver();
    loop {
        tokio::select! {
            diffs = stream.next() => {
                let Some(diffs) = diffs else { break };
                for d in diffs {
                    apply_diff(&mut rooms, d);
                }
                dirty = true;
            }
            r = info_rx.recv() => {
                if r.is_err() && matches!(r, Err(tokio::sync::broadcast::error::RecvError::Closed)) { break; }
                dirty = true;
            }
            _ = debounce.tick() => {
                if dirty {
                    dirty = false;
                    let summaries = build_summaries(&rooms).await;
                    let spaces = build_spaces(&rooms, &summaries).await;
                    let summaries = attach_parents(summaries, &spaces);
                    inner.emit(CoreEvent::Rooms(Arc::new(summaries)));
                    inner.emit(CoreEvent::Spaces(Arc::new(spaces)));
                }
            }
        }
    }
    Ok(())
}

fn apply_diff(v: &mut Vector<RoomListItem>, d: VectorDiff<RoomListItem>) {
    d.apply(v);
}

async fn build_summaries(rooms: &Vector<RoomListItem>) -> Vec<RoomSummary> {
    let mut out = Vec::with_capacity(rooms.len());
    for item in rooms.iter() {
        let room: &Room = item;
        out.push(summarize(room).await);
    }
    out
}

pub(crate) async fn summarize(room: &Room) -> RoomSummary {
    let name = room
        .display_name()
        .await
        .map(|n| n.to_string())
        .unwrap_or_else(|_| room.room_id().to_string());
    let is_dm = room.is_direct().await.unwrap_or(false);
    let membership = match room.state() {
        RoomState::Joined => Membership::Joined,
        RoomState::Invited => Membership::Invited,
        RoomState::Left => Membership::Left,
        RoomState::Banned => Membership::Banned,
        RoomState::Knocked => Membership::Knocked,
    };
    let (preview, preview_sender, last_ts, inviter) = match room.latest_event().await {
        LatestEventValue::Remote {
            timestamp,
            profile,
            content,
            sender,
            ..
        } => {
            let s = match profile {
                matrix_sdk_ui::timeline::TimelineDetails::Ready(p) => {
                    p.display_name.unwrap_or_else(|| sender.to_string())
                }
                _ => sender.to_string(),
            };
            (
                content_summary(&content),
                Some(s),
                u64::from(timestamp.0),
                None,
            )
        }
        LatestEventValue::Local {
            timestamp, content, ..
        } => (
            content_summary(&content),
            None,
            u64::from(timestamp.0),
            None,
        ),
        LatestEventValue::RemoteInvite {
            timestamp, inviter, ..
        } => (
            Some(t!("招待されています", "You are invited").into()),
            None,
            u64::from(timestamp.0),
            inviter.map(|u| u.to_string()),
        ),
        LatestEventValue::None => (
            None,
            None,
            room.recency_stamp().map(u64::from).unwrap_or(0),
            None,
        ),
    };
    let counts = room.unread_notification_counts();
    RoomSummary {
        room_id: room.room_id().to_string(),
        name,
        avatar: room.avatar_url().map(|u| media_ref_from_mxc(&u)),
        is_dm,
        is_space: room.is_space(),
        is_encrypted: room.encryption_state().is_encrypted(),
        membership,
        unread_messages: room.num_unread_messages(),
        unread_notifications: room
            .num_unread_notifications()
            .max(counts.notification_count),
        unread_mentions: room.num_unread_mentions().max(counts.highlight_count),
        marked_unread: room.is_marked_unread(),
        preview,
        preview_sender,
        last_activity: last_ts,
        inviter,
        has_active_call: room.has_active_room_call(),
        parent_spaces: Vec::new(),
        canonical_alias: room.canonical_alias().map(|a| a.to_string()),
    }
}

async fn build_spaces(
    rooms: &Vector<RoomListItem>,
    summaries: &[RoomSummary],
) -> Vec<SpaceSummary> {
    let mut out = Vec::new();
    for item in rooms.iter() {
        let room: &Room = item;
        if !room.is_space() || room.state() != RoomState::Joined {
            continue;
        }
        let mut children = Vec::new();
        if let Ok(evs) = room
            .get_state_events_static::<SpaceChildEventContent>()
            .await
        {
            for raw in evs {
                if let Ok(ev) = raw.deserialize() {
                    // via が空の child は削除扱い
                    let (state_key, via_empty) = match &ev {
                        matrix_sdk::deserialized_responses::SyncOrStrippedState::Sync(s) => match s
                        {
                            matrix_sdk::ruma::events::SyncStateEvent::Original(o) => {
                                (o.state_key.to_string(), o.content.via.is_empty())
                            }
                            _ => (String::new(), true),
                        },
                        matrix_sdk::deserialized_responses::SyncOrStrippedState::Stripped(s) => (
                            s.state_key.to_string(),
                            s.content.via.as_ref().is_none_or(|v| v.is_empty()),
                        ),
                    };
                    if !via_empty && !state_key.is_empty() {
                        children.push(state_key);
                    }
                }
            }
        }
        let name = summaries
            .iter()
            .find(|s| s.room_id == room.room_id().as_str())
            .map(|s| s.name.clone())
            .unwrap_or_else(|| room.room_id().to_string());
        out.push(SpaceSummary {
            room_id: room.room_id().to_string(),
            name,
            avatar: room.avatar_url().map(|u| media_ref_from_mxc(&u)),
            children,
        });
    }
    out
}

fn attach_parents(mut summaries: Vec<RoomSummary>, spaces: &[SpaceSummary]) -> Vec<RoomSummary> {
    let mut parents: HashMap<&str, Vec<String>> = HashMap::new();
    for sp in spaces {
        for c in &sp.children {
            parents
                .entry(c.as_str())
                .or_default()
                .push(sp.room_id.clone());
        }
    }
    for s in &mut summaries {
        if let Some(p) = parents.get(s.room_id.as_str()) {
            s.parent_spaces = p.clone();
        }
    }
    summaries
}

async fn forward_message(inner: &Arc<Inner>, room_id: &str, body: &str, media: Option<MediaRef>, filename: &str) -> anyhow::Result<()> {
    let tl = timeline(inner, room_id).await?;
    if let Some(media) = media {
        let client = inner.client().await.ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
        let source = media_source(&media).ok_or_else(|| anyhow::anyhow!(t!("不正なメディア", "Invalid media")))?;
        let bytes = client.media().get_media_content(&MediaRequestParameters { source, format: MediaFormat::File }, true).await?;
        let safe: String = filename.chars().map(|c| if matches!(c, '/' | '\\' | ':') { '_' } else { c }).collect();
        let safe = if safe.is_empty() { "file".to_string() } else { safe };
        let path = std::env::temp_dir().join(format!("plkj-forward-{}-{safe}", std::process::id()));
        tokio::fs::write(&path, bytes).await?;
        let mime = mime_guess::from_path(&path).first_or_octet_stream();
        tl.send_attachment(path.clone(), mime, AttachmentConfig::default()).await?;
        let _ = tokio::fs::remove_file(&path).await;
    } else {
        let content = RoomMessageEventContentWithoutRelation::text_plain(body);
        tl.send(RoomMessageEventContent::from(content).into()).await?;
    }
    inner.emit(CoreEvent::Info(t!("転送しました", "Forwarded").to_string()));
    Ok(())
}

async fn set_room_name(inner: &Arc<Inner>, room_id: &str, name: String) -> anyhow::Result<()> {
    let room = room_by_id(inner, room_id).await.ok_or_else(|| anyhow::anyhow!("room not found"))?;
    room.set_name(name).await?;
    load_room_details(inner, room_id).await
}

async fn set_room_topic(inner: &Arc<Inner>, room_id: &str, topic: &str) -> anyhow::Result<()> {
    let room = room_by_id(inner, room_id).await.ok_or_else(|| anyhow::anyhow!("room not found"))?;
    room.set_room_topic(topic).await?;
    load_room_details(inner, room_id).await
}

async fn set_room_avatar(inner: &Arc<Inner>, room_id: &str, path: &std::path::Path) -> anyhow::Result<()> {
    let room = room_by_id(inner, room_id).await.ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
    let data = tokio::fs::read(path).await?;
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    if mime.type_() != mime::IMAGE {
        anyhow::bail!(t!("画像ファイルを選択してください", "Choose an image file"));
    }
    let client = inner.client().await.ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
    let response = client.media().upload(&mime, data, None).await?;
    room.set_avatar_url(&response.content_uri, None).await?;
    load_room_details(inner, room_id).await?;
    inner.emit(CoreEvent::Info(t!("部屋のアイコンを変更しました", "Room avatar updated").to_string()));
    Ok(())
}

fn parse_image_pack(v: &serde_json::Value, fallback_name: &str) -> Option<ImagePack> {
    let content = v.get("content").unwrap_or(v);
    let images_obj = content.get("images")?.as_object()?;
    let pack = content.get("pack");
    let name = pack.and_then(|p| p["display_name"].as_str()).unwrap_or(fallback_name).to_string();
    let pack_usage: Vec<String> = pack.and_then(|p| p["usage"].as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let mut images = Vec::new();
    for (shortcode, img) in images_obj {
        let Some(url) = img["url"].as_str() else { continue };
        let usage: Vec<String> = img["usage"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_else(|| pack_usage.clone());
        images.push(PackImage {
            shortcode: shortcode.clone(),
            body: img["body"].as_str().unwrap_or(shortcode).to_string(),
            media: media_ref_from_mxc(url.into()),
            sticker: usage.is_empty() || usage.iter().any(|u| u == "sticker"),
            emoticon: usage.is_empty() || usage.iter().any(|u| u == "emoticon"),
        });
    }
    images.sort_by(|a, b| a.shortcode.cmp(&b.shortcode));
    (!images.is_empty()).then_some(ImagePack { name, images })
}

async fn fetch_image_packs(inner: &Arc<Inner>, room_id: &str) -> anyhow::Result<Vec<ImagePack>> {
    let client = inner.client().await.ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?;
    let mut packs = Vec::new();
    let mut rooms = Vec::new();
    if let Some(r) = room_by_id(inner, room_id).await {
        rooms.push(r);
    }
    for r in client.joined_rooms() {
        if r.is_space() {
            rooms.push(r);
        }
    }
    for room in &rooms {
        for ty in ["im.ponies.room_emotes", "m.image_pack"] {
            let req = matrix_sdk::ruma::api::client::state::get_state_event_for_key::v3::Request::new(room.room_id().to_owned(), ty.into(), String::new());
            if let Ok(resp) = client.send(req).await {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(resp.event_or_content.get()) {
                    if let Some(p) = parse_image_pack(&v, &room.name().unwrap_or_default()) {
                        packs.push(p);
                    }
                }
            }
        }
    }
    if let Ok(Some(raw)) = client.account().account_data_raw("im.ponies.user_emotes".into()).await {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw.json().get()) {
            if let Some(p) = parse_image_pack(&v, "マイ絵文字") {
                packs.push(p);
            }
        }
    }
    Ok(packs)
}

async fn load_image_packs(inner: &Arc<Inner>, room_id: &str) -> anyhow::Result<()> {
    let packs = fetch_image_packs(inner, room_id).await?;
    inner.emit(CoreEvent::ImagePacks(packs));
    Ok(())
}

async fn send_sticker(inner: &Arc<Inner>, room_id: &str, body: &str, media: &MediaRef) -> anyhow::Result<()> {
    let tl = timeline(inner, room_id).await?;
    let content = matrix_sdk::ruma::events::sticker::StickerEventContent::new(
        body.to_string(),
        matrix_sdk::ruma::events::room::ImageInfo::default(),
        media.uri.as_str().into(),
    );
    tl.send(content.into()).await?;
    Ok(())
}

async fn load_room_details(inner: &Arc<Inner>, room_id: &str) -> anyhow::Result<()> {
    let room = room_by_id(inner, room_id)
        .await
        .ok_or_else(|| anyhow::anyhow!(t!("ルームが見つかりません", "Room not found")))?;
    let _ = room.sync_members().await;
    let members = room
        .members(RoomMemberships::JOIN | RoomMemberships::INVITE | RoomMemberships::BAN)
        .await?;
    let client = inner.client().await;
    let mut verified: std::collections::HashMap<String, bool> = Default::default();
    if let Some(client) = &client {
        for m in &members {
            let v = client
                .encryption()
                .get_user_identity(m.user_id())
                .await
                .ok()
                .flatten()
                .map(|id| id.is_verified())
                .unwrap_or(false);
            verified.insert(m.user_id().to_string(), v);
        }
    }
    let mut list: Vec<MemberInfo> = members
        .iter()
        .map(|m| MemberInfo {
            is_verified: verified
                .get(&m.user_id().to_string())
                .copied()
                .unwrap_or(false),
            user_id: m.user_id().to_string(),
            display_name: m.name().to_string(),
            avatar: m.avatar_url().map(media_ref_from_mxc),
            power_level: power_to_i64(m.power_level()),
            membership: match m.membership() {
                matrix_sdk::ruma::events::room::member::MembershipState::Invite => {
                    Membership::Invited
                }
                matrix_sdk::ruma::events::room::member::MembershipState::Ban => Membership::Banned,
                _ => Membership::Joined,
            },
        })
        .collect();
    list.sort_by(|a, b| {
        b.power_level.cmp(&a.power_level).then(
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase()),
        )
    });
    let own = room
        .get_member_no_sync(room.own_user_id())
        .await
        .ok()
        .flatten();
    let pl = room.power_levels().await.ok();
    let can_pin = pl
        .as_ref()
        .map(|p| {
            p.user_can_send_state(
                room.own_user_id(),
                matrix_sdk::ruma::events::StateEventType::RoomPinnedEvents,
            )
        })
        .unwrap_or(false);
    let mut pinned_ids = room.pinned_event_ids().unwrap_or_default();
    if pinned_ids.is_empty() {
        if let Some(client) = inner.client().await {
            let req = matrix_sdk::ruma::api::client::state::get_state_event_for_key::v3::Request::new(room.room_id().to_owned(), matrix_sdk::ruma::events::StateEventType::RoomPinnedEvents, String::new());
            match client.send(req).await {
                Ok(resp) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(resp.event_or_content.get()) {
                        if let Some(arr) = v["pinned"].as_array() {
                            pinned_ids = arr.iter().filter_map(|e| e.as_str()).filter_map(|s| matrix_sdk::ruma::EventId::parse(s).ok()).collect();
                        }
                    }
                }
                Err(e) => tracing::warn!("pinned fetch failed: {e}"),
            }
        }
    }
    let mut pinned_messages = Vec::new(); 
    for eid in &pinned_ids {
        let mut sender = String::new();
        let mut body = String::new();
        if let Ok(ev) = room.event(eid, None).await {
            let raw = ev.raw();
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw.json().get()) {
                sender = v["sender"].as_str().unwrap_or_default().to_string();
                body = v["content"]["body"]
                    .as_str()
                    .or_else(|| v["content"]["filename"].as_str())
                    .unwrap_or_default()
                    .to_string();
            }
        }
        if let Some(m) = list.iter().find(|m| m.user_id == sender) {
            sender = m.display_name.clone();
        }
        pinned_messages.push(PinnedMessage {
            event_id: eid.to_string(),
            sender,
            body,
        });
    }
    let details = RoomDetails {
        room_id: room_id.to_string(),
        name: room
            .display_name()
            .await
            .map(|n| n.to_string())
            .unwrap_or_default(),
        topic: room.topic(),
        canonical_alias: room.canonical_alias().map(|a| a.to_string()),
        alt_aliases: room.alt_aliases().iter().map(|a| a.to_string()).collect(),
        avatar: room.avatar_url().map(|u| media_ref_from_mxc(&u)),
        is_encrypted: room.encryption_state().is_encrypted(),
        is_dm: room.is_direct().await.unwrap_or(false),
        joined_count: room.joined_members_count(),
        members: list,
        pinned: pinned_ids.iter().map(|e| e.to_string()).collect(),
        pinned_messages,
        own_power_level: own
            .as_ref()
            .map(|m| power_to_i64(m.power_level()))
            .unwrap_or(0),
        can_kick: own.as_ref().map(|m| m.can_kick()).unwrap_or(false),
        can_ban: own.as_ref().map(|m| m.can_ban()).unwrap_or(false),
        can_invite: own.as_ref().map(|m| m.can_invite()).unwrap_or(false),
        can_pin,
        history_visibility: room.history_visibility().map(|h| h.as_str().to_owned()),
    };
    inner.emit(CoreEvent::RoomDetails(Box::new(details)));
    Ok(())
}

fn power_to_i64(p: matrix_sdk::ruma::events::room::power_levels::UserPowerLevel) -> i64 {
    use matrix_sdk::ruma::events::room::power_levels::UserPowerLevel;
    match p {
        UserPowerLevel::Infinite => i64::MAX,
        UserPowerLevel::Int(i) => i.into(),
        #[allow(unreachable_patterns)]
        _ => 0,
    }
}

async fn on_message_for_notification(
    inner: Arc<Inner>,
    ev: OriginalSyncRoomMessageEvent,
    room: Room,
) {
    let own = room.own_user_id();
    if ev.sender == own {
        return;
    }
    // 起動前のイベント（初回同期の過去分）は通知しない
    if u64::from(ev.origin_server_ts.0) + 5_000 < inner.started_at {
        return;
    }
    if inner.focused_room.lock().unwrap().as_deref() == Some(room.room_id().as_str()) {
        return;
    }
    let settings = inner.settings.read().await.clone();
    let room_mode = settings.room_notify_mode(room.room_id().as_str());
    let room_name = room
        .display_name()
        .await
        .map(|n| n.to_string())
        .unwrap_or_default();
    let sender_name = match room.get_member_no_sync(&ev.sender).await {
        Ok(Some(m)) => m.name().to_string(),
        _ => ev.sender.to_string(),
    };
    let own_member = room.get_member_no_sync(own).await.ok().flatten();
    let own_name = own_member
        .as_ref()
        .and_then(|m| m.display_name().map(ToOwned::to_owned));
    let localpart = own.localpart().to_string();
    let mut names: Vec<&str> = vec![own.as_str(), localpart.as_str()];
    if let Some(n) = own_name.as_deref() {
        names.push(n);
    }
    let mentions = ev.content.mentions.as_ref();
    let body = ev.content.body().to_string();
    let msg = IncomingMessage {
        room_id: room.room_id().as_str(),
        room_name: &room_name,
        sender_name: &sender_name,
        body: &body,
        is_dm: room.is_direct().await.unwrap_or(false),
        mentions_me: mentions.is_some_and(|m| m.user_ids.contains(own)),
        mentions_room: mentions.is_some_and(|m| m.room),
    };
    if let Some(n) = should_notify(&settings.notifications, room_mode, &names, &msg) {
        inner.emit(CoreEvent::Notification {
            room_id: n.room_id,
            title: n.title,
            body: n.body,
        });
    }
}

#[allow(dead_code)]
fn unused(_: HashSet<()>, _: ReceiptThread, _: uiaa::AuthData, _: AnySyncTimelineEvent) {}
