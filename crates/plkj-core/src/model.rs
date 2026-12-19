//! UIに渡すためのスナップショット型。UI側は matrix-sdk の型を直接触らない。

use std::sync::Arc;

use crate::rich_text::RichText;

pub type RoomId = String;
pub type EventId = String;
pub type UserId = String;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub user_id: UserId,
    pub device_id: String,
    pub homeserver: String,
    pub display_name: Option<String>,
    pub avatar: Option<MediaRef>,
}

/// メディア参照（mxc URI と、暗号化ファイルの場合はその鍵情報をシリアライズしたJSON）。
/// 鍵情報を含むため Debug ではJSONを出さない。
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct MediaRef {
    pub uri: String,
    /// `MediaSource` を serde_json で保存したもの
    pub source_json: String,
}

impl std::fmt::Debug for MediaRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaRef")
            .field("uri", &self.uri)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Membership {
    Joined,
    Invited,
    Left,
    Banned,
    Knocked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoomSummary {
    pub room_id: RoomId,
    pub name: String,
    pub avatar: Option<MediaRef>,
    pub is_dm: bool,
    pub is_space: bool,
    pub is_encrypted: bool,
    pub membership: Membership,
    pub unread_messages: u64,
    pub unread_notifications: u64,
    pub unread_mentions: u64,
    pub marked_unread: bool,
    pub preview: Option<String>,
    pub preview_sender: Option<String>,
    /// ミリ秒
    pub last_activity: u64,
    pub inviter: Option<UserId>,
    pub has_active_call: bool,
    /// このルームが所属するスペース（room_id）
    pub parent_spaces: Vec<RoomId>,
    pub canonical_alias: Option<String>,
}

impl RoomSummary {
    pub fn is_unread(&self) -> bool {
        self.unread_messages > 0 || self.unread_notifications > 0 || self.marked_unread
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpaceSummary {
    pub room_id: RoomId,
    pub name: String,
    pub avatar: Option<MediaRef>,
    pub children: Vec<RoomId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub key: String,
    pub count: usize,
    pub reacted_by_me: bool,
    pub senders: Vec<UserId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MessageBody {
    Text {
        rich: RichText,
        emote: bool,
        notice: bool,
    },
    Image {
        caption: String,
        media: MediaRef,
        thumbnail: Option<MediaRef>,
        width: Option<u32>,
        height: Option<u32>,
        mimetype: Option<String>,
    },
    Video {
        caption: String,
        media: MediaRef,
        thumbnail: Option<MediaRef>,
    },
    Audio {
        caption: String,
        media: MediaRef,
    },
    File {
        filename: String,
        media: MediaRef,
        size: Option<u64>,
        mimetype: Option<String>,
    },
    Sticker {
        body: String,
        media: MediaRef,
    },
    Redacted,
    UnableToDecrypt,
    Poll {
        question: String,
    },
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplyPreview {
    pub event_id: EventId,
    pub sender: Option<String>,
    pub body: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendState {
    Sending,
    Failed,
    Sent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageItem {
    /// イベントID（未送信のローカルエコーは transaction id）
    pub id: String,
    pub event_id: Option<EventId>,
    pub sender: UserId,
    pub sender_name: String,
    pub sender_avatar: Option<MediaRef>,
    pub timestamp: u64,
    pub is_own: bool,
    pub body: MessageBody,
    pub plain_body: String,
    pub edited: bool,
    pub editable: bool,
    pub reactions: Vec<Reaction>,
    pub reply_to: Option<ReplyPreview>,
    pub send_state: SendState,
    pub read_by: Vec<UserId>,
    pub highlighted: bool,
    pub encrypted: bool,
    /// 未認証デバイスからなど、注意表示が必要なとき
    pub shield_warning: Option<String>,
    /// 赤い警告（未認証デバイスなど）。false なら灰色（真正性を確認できないだけ）
    pub shield_severe: bool,
    pub links: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TimelineEntry {
    Message(Box<MessageItem>),
    /// 参加・退出・プロフィール変更などの状態イベント
    State {
        id: String,
        text: String,
        timestamp: u64,
        is_membership: bool,
    },
    DateDivider {
        id: String,
        timestamp: u64,
    },
    ReadMarker,
    TimelineStart,
    Call {
        id: String,
        sender_name: String,
        timestamp: u64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelineSnapshot {
    pub room_id: RoomId,
    pub entries: Arc<Vec<TimelineEntry>>,
    pub reached_start: bool,
    pub paginating: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemberInfo {
    pub user_id: UserId,
    pub display_name: String,
    pub avatar: Option<MediaRef>,
    pub power_level: i64,
    pub membership: Membership,
    /// クロス署名で認証済みか
    pub is_verified: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PinnedMessage {
    pub event_id: EventId,
    pub sender: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoomDetails {
    pub room_id: RoomId,
    pub name: String,
    pub topic: Option<String>,
    pub canonical_alias: Option<String>,
    pub alt_aliases: Vec<String>,
    pub avatar: Option<MediaRef>,
    pub is_encrypted: bool,
    pub is_dm: bool,
    pub members: Vec<MemberInfo>,
    pub joined_count: u64,
    pub pinned: Vec<EventId>,
    pub pinned_messages: Vec<PinnedMessage>,
    pub own_power_level: i64,
    pub can_kick: bool,
    pub can_ban: bool,
    pub can_invite: bool,
    pub can_pin: bool,
    pub history_visibility: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    pub device_id: String,
    pub display_name: Option<String>,
    pub last_seen_ts: Option<u64>,
    pub last_seen_ip: Option<String>,
    pub is_current: bool,
    pub is_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoveryStatus {
    Unknown,
    Disabled,
    Enabled,
    Incomplete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupStatus {
    Unknown,
    Disabled,
    Enabling,
    Enabled,
    Downloading,
    Disabling,
    Creating,
    Resuming,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncryptionStatus {
    pub device_verified: bool,
    pub cross_signing_ready: bool,
    /// サーバー上にこのアカウントのクロス署名アイデンティティがあるか
    pub has_identity: bool,
    pub recovery: RecoveryStatus,
    pub backup: BackupStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SasEmoji {
    pub symbol: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerificationView {
    /// 相手から要求が来た
    Incoming {
        flow_id: String,
        user_id: UserId,
        device: Option<String>,
    },
    Requested {
        flow_id: String,
        /// 相手ユーザー（自分の別デバイス宛てなら None）
        user_id: Option<UserId>,
    },
    Ready {
        flow_id: String,
    },
    Emojis {
        flow_id: String,
        emojis: Vec<SasEmoji>,
    },
    WaitingForOther {
        flow_id: String,
    },
    Done {
        flow_id: String,
    },
    Cancelled {
        flow_id: String,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkPreview {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncStatus {
    Idle,
    Running,
    Offline,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackImage {
    pub shortcode: String,
    pub body: String,
    pub media: MediaRef,
    pub sticker: bool,
    pub emoticon: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImagePack {
    pub name: String,
    pub images: Vec<PackImage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserSearchResult {
    pub user_id: UserId,
    pub display_name: Option<String>,
    pub avatar: Option<MediaRef>,
}
