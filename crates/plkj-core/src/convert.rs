//! matrix-sdk-ui のタイムライン項目をUI用モデルへ変換する。

use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch,
    events::room::{MediaSource, message::MessageType},
};
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, MembershipChange, MsgLikeKind, TimelineDetails,
    TimelineItem, TimelineItemContent, TimelineItemKind, VirtualTimelineItem,
};
use plkj_i18n::{t, tf};

use crate::{
    model::*,
    rich_text::{RichText, extract_urls},
};

pub fn media_ref(source: &MediaSource) -> MediaRef {
    let uri = match source {
        MediaSource::Plain(uri) => uri.to_string(),
        MediaSource::Encrypted(file) => file.url.to_string(),
    };
    MediaRef {
        uri,
        source_json: serde_json::to_string(source).unwrap_or_default(),
    }
}

pub fn media_ref_from_mxc(uri: &matrix_sdk::ruma::MxcUri) -> MediaRef {
    media_ref(&MediaSource::Plain(uri.to_owned()))
}

pub fn media_source(r: &MediaRef) -> Option<MediaSource> {
    serde_json::from_str(&r.source_json).ok()
}

fn ts(t: MilliSecondsSinceUnixEpoch) -> u64 {
    u64::from(t.0)
}

pub fn sender_name(item: &EventTimelineItem) -> String {
    match item.sender_profile() {
        TimelineDetails::Ready(p) => p
            .display_name
            .clone()
            .unwrap_or_else(|| item.sender().to_string()),
        _ => item.sender().to_string(),
    }
}

fn message_body(msgtype: &MessageType) -> (MessageBody, String) {
    match msgtype {
        MessageType::Text(t) => {
            let rich = t
                .formatted
                .as_ref()
                .filter(|f| {
                    f.format == matrix_sdk::ruma::events::room::message::MessageFormat::Html
                })
                .map(|f| RichText::from_html(&f.body))
                .unwrap_or_else(|| RichText::plain(&t.body));
            (
                MessageBody::Text {
                    rich,
                    emote: false,
                    notice: false,
                },
                t.body.clone(),
            )
        }
        MessageType::Emote(t) => {
            let rich = t
                .formatted
                .as_ref()
                .map(|f| RichText::from_html(&f.body))
                .unwrap_or_else(|| RichText::plain(&t.body));
            (
                MessageBody::Text {
                    rich,
                    emote: true,
                    notice: false,
                },
                t.body.clone(),
            )
        }
        MessageType::Notice(t) => {
            let rich = t
                .formatted
                .as_ref()
                .map(|f| RichText::from_html(&f.body))
                .unwrap_or_else(|| RichText::plain(&t.body));
            (
                MessageBody::Text {
                    rich,
                    emote: false,
                    notice: true,
                },
                t.body.clone(),
            )
        }
        MessageType::Image(i) => {
            let info = i.info.as_deref();
            (
                MessageBody::Image {
                    caption: i.body.clone(),
                    media: media_ref(&i.source),
                    thumbnail: info
                        .and_then(|x| x.thumbnail_source.as_ref())
                        .map(media_ref),
                    width: info.and_then(|x| x.width).map(|w| u64::from(w) as u32),
                    height: info.and_then(|x| x.height).map(|h| u64::from(h) as u32),
                    mimetype: info.and_then(|x| x.mimetype.clone()),
                },
                tf!("画像: {}", "Image: {}", i.body),
            )
        }
        MessageType::Video(v) => (
            MessageBody::Video {
                caption: v.body.clone(),
                media: media_ref(&v.source),
                thumbnail: v
                    .info
                    .as_deref()
                    .and_then(|x| x.thumbnail_source.as_ref())
                    .map(media_ref),
            },
            tf!("動画: {}", "Video: {}", v.body),
        ),
        MessageType::Audio(a) => (
            MessageBody::Audio {
                caption: a.body.clone(),
                media: media_ref(&a.source),
            },
            tf!("音声: {}", "Audio: {}", a.body),
        ),
        MessageType::File(f) => {
            let name = f.filename.clone().unwrap_or_else(|| f.body.clone());
            (
                MessageBody::File {
                    filename: name.clone(),
                    media: media_ref(&f.source),
                    size: f.info.as_deref().and_then(|x| x.size).map(u64::from),
                    mimetype: f.info.as_deref().and_then(|x| x.mimetype.clone()),
                },
                tf!("ファイル: {name}", "File: {name}"),
            )
        }
        other => (
            MessageBody::Other(other.body().to_string()),
            other.body().to_string(),
        ),
    }
}

/// 埋め込みイベント（返信元など）の要約テキスト
/// 一覧・返信元に出す短い文。書式付きメッセージは HTML から作る
/// （`body` には Markdown の原文が入っていることが多く、記号がそのまま見えてしまうため）
fn preview_text(msgtype: &MessageType) -> String {
    let html = match msgtype {
        MessageType::Text(t) => t.formatted.as_ref(),
        MessageType::Emote(t) => t.formatted.as_ref(),
        MessageType::Notice(t) => t.formatted.as_ref(),
        _ => None,
    }
    .filter(|f| f.format == matrix_sdk::ruma::events::room::message::MessageFormat::Html);
    let text = match html {
        Some(f) => RichText::from_html(&f.body).to_plain_string(),
        None => message_body(msgtype).1,
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn content_summary(content: &TimelineItemContent) -> Option<String> {
    match content {
        TimelineItemContent::MsgLike(m) => Some(match &m.kind {
            MsgLikeKind::Message(msg) => preview_text(msg.msgtype()),
            MsgLikeKind::Sticker(s) => tf!("[スタンプ] {}", "[Sticker] {}", s.content().body),
            MsgLikeKind::Poll(p) => tf!(
                "[投票] {}",
                "[Poll] {}",
                p.fallback_text().unwrap_or_default()
            ),
            MsgLikeKind::Redacted => t!("メッセージは削除されました", "Message deleted").into(),
            MsgLikeKind::UnableToDecrypt(_) => {
                t!("復号できないメッセージ", "Unable to decrypt message").into()
            }
            MsgLikeKind::Other(_) => return None,
            MsgLikeKind::LiveLocation(_) => return None,
        }),
        TimelineItemContent::CallInvite | TimelineItemContent::RtcNotification { .. } => {
            Some(t!("通話を開始しました", "Started a call").into())
        }
        _ => None,
    }
}

fn membership_text(name: &str, change: Option<&MembershipChange>) -> Option<String> {
    use MembershipChange as M;
    let c = change?;
    Some(match c {
        M::Joined => tf!("{name} が参加しました", "{name} joined"),
        M::Left => tf!("{name} が退出しました", "{name} left"),
        M::Banned | M::KickedAndBanned => tf!("{name} がBANされました", "{name} was banned"),
        M::Unbanned => tf!("{name} のBANが解除されました", "{name} was unbanned"),
        M::Kicked => tf!("{name} がキックされました", "{name} was kicked"),
        M::Invited => tf!("{name} が招待されました", "{name} was invited"),
        M::InvitationAccepted => tf!("{name} が招待を受諾しました", "{name} accepted the invite"),
        M::InvitationRejected => tf!("{name} が招待を拒否しました", "{name} declined the invite"),
        M::InvitationRevoked => tf!(
            "{name} への招待が取り消されました",
            "{name}'s invite was revoked"
        ),
        M::Knocked => tf!("{name} が参加をリクエストしました", "{name} asked to join"),
        _ => return None,
    })
}

pub struct ConvertCtx<'a> {
    pub show_join_leave: bool,
    pub show_read_receipts: bool,
    pub own_user_id: &'a str,
}

pub fn convert_item(item: &TimelineItem, ctx: &ConvertCtx<'_>) -> Option<TimelineEntry> {
    let id = item.unique_id().0.to_string();
    match item.kind() {
        TimelineItemKind::Virtual(v) => match v {
            VirtualTimelineItem::DateDivider(t) => Some(TimelineEntry::DateDivider {
                id,
                timestamp: ts(*t),
            }),
            VirtualTimelineItem::ReadMarker => Some(TimelineEntry::ReadMarker),
            VirtualTimelineItem::TimelineStart => Some(TimelineEntry::TimelineStart),
            #[allow(unreachable_patterns)]
            _ => None,
        },
        TimelineItemKind::Event(ev) => convert_event(id, ev, ctx),
    }
}

fn convert_event(
    id: String,
    ev: &EventTimelineItem,
    ctx: &ConvertCtx<'_>,
) -> Option<TimelineEntry> {
    let name = sender_name(ev);
    let timestamp = ts(ev.timestamp());
    match ev.content() {
        TimelineItemContent::MsgLike(m) => {
            let (body, plain) = match &m.kind {
                MsgLikeKind::Message(msg) => message_body(msg.msgtype()),
                MsgLikeKind::Sticker(s) => {
                    let c = s.content();
                    (
                        MessageBody::Sticker {
                            body: c.body.clone(),
                            media: media_ref_from_sticker(c),
                        },
                        tf!("[スタンプ] {}", "[Sticker] {}", c.body),
                    )
                }
                MsgLikeKind::Poll(p) => {
                    let q = p.fallback_text().unwrap_or_default();
                    (
                        MessageBody::Poll {
                            question: q.clone(),
                        },
                        q,
                    )
                }
                MsgLikeKind::Redacted => (MessageBody::Redacted, String::new()),
                MsgLikeKind::UnableToDecrypt(_) => (MessageBody::UnableToDecrypt, String::new()),
                MsgLikeKind::Other(_) | MsgLikeKind::LiveLocation(_) => return None,
            };
            let edited = matches!(&m.kind, MsgLikeKind::Message(msg) if msg.is_edited());
            let reactions: Vec<Reaction> = Some(ev.reactions())
                .map(|r| {
                    r.iter()
                        .map(|(key, senders)| Reaction {
                            key: key.clone(),
                            count: senders.len(),
                            reacted_by_me: senders.keys().any(|u| u.as_str() == ctx.own_user_id),
                            senders: senders.keys().map(|u| u.to_string()).collect(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let reply_to = m.in_reply_to.as_ref().map(|r| {
                let (sender, body) = match &r.event {
                    TimelineDetails::Ready(e) => {
                        let s = match &e.sender_profile {
                            TimelineDetails::Ready(p) => p
                                .display_name
                                .clone()
                                .unwrap_or_else(|| e.sender.to_string()),
                            _ => e.sender.to_string(),
                        };
                        (Some(s), content_summary(&e.content))
                    }
                    _ => (None, None),
                };
                ReplyPreview {
                    event_id: r.event_id.to_string(),
                    sender,
                    body,
                }
            });
            let send_state = match ev.send_state() {
                Some(EventSendState::NotSentYet { .. }) => SendState::Sending,
                Some(EventSendState::SendingFailed { .. }) => SendState::Failed,
                Some(EventSendState::Sent { .. }) | None => SendState::Sent,
            };
            let read_by = if ctx.show_read_receipts {
                ev.read_receipts()
                    .keys()
                    .filter(|u| u.as_str() != ctx.own_user_id)
                    .map(|u| u.to_string())
                    .collect()
            } else {
                Vec::new()
            };
            let avatar = match ev.sender_profile() {
                TimelineDetails::Ready(p) => p.avatar_url.as_deref().map(media_ref_from_mxc),
                _ => None,
            };
            let shield = ev.get_shield(false);
            let shield_severe = matches!(
                shield,
                matrix_sdk_ui::timeline::TimelineEventShieldState::Red { .. }
            );
            let shield_warning = {
                use matrix_sdk_ui::timeline::TimelineEventShieldState as S;
                match shield {
                    S::Red { .. } => Some(
                        t!(
                            "未認証のデバイスから送信されました",
                            "Sent from an unverified device"
                        )
                        .to_string(),
                    ),
                    S::Grey { .. } => Some(
                        t!(
                            "このメッセージの真正性を確認できません",
                            "The authenticity of this message cannot be confirmed"
                        )
                        .to_string(),
                    ),
                    _ => None,
                }
            };
            let links = if matches!(body, MessageBody::Text { .. }) {
                extract_urls(&plain)
            } else {
                Vec::new()
            };
            Some(TimelineEntry::Message(Box::new(MessageItem {
                id,
                event_id: ev.event_id().map(|e| e.to_string()),
                sender: ev.sender().to_string(),
                sender_name: name,
                sender_avatar: avatar,
                timestamp,
                is_own: ev.is_own(),
                body,
                plain_body: plain,
                edited,
                editable: ev.is_editable(),
                reactions,
                reply_to,
                send_state,
                read_by,
                highlighted: ev.is_highlighted(),
                encrypted: ev.encryption_info().is_some(),
                shield_warning,
                shield_severe,
                links,
            })))
        }
        TimelineItemContent::MembershipChange(change) => {
            if !ctx.show_join_leave {
                return None;
            }
            // 表示名が分からないとき（BAN 解除など）はユーザー ID のローカル部を使う
            let who = change
                .display_name()
                .unwrap_or_else(|| change.user_id().localpart().to_string());
            let text = membership_text(&who, change.change().as_ref())?;
            Some(TimelineEntry::State {
                id,
                text,
                timestamp,
                is_membership: true,
            })
        }
        TimelineItemContent::ProfileChange(p) => {
            let text = if let Some(dn) = p.displayname_change() {
                match (&dn.old, &dn.new) {
                    (Some(o), Some(n)) => tf!(
                        "{o} が表示名を {n} に変更しました",
                        "{o} changed their display name to {n}"
                    ),
                    (None, Some(n)) => tf!(
                        "{} が表示名を {n} に設定しました",
                        "{} set their display name to {n}",
                        p.user_id()
                    ),
                    (Some(o), None) => tf!(
                        "{o} が表示名を削除しました",
                        "{o} removed their display name"
                    ),
                    _ => return None,
                }
            } else if p.avatar_url_change().is_some() {
                tf!(
                    "{name} がアバターを変更しました",
                    "{name} changed their avatar"
                )
            } else {
                return None;
            };
            Some(TimelineEntry::State {
                id,
                text,
                timestamp,
                is_membership: true,
            })
        }
        TimelineItemContent::OtherState(s) => {
            use matrix_sdk_ui::timeline::AnyOtherStateEventContentChange as C;
            let text = match s.content() {
                C::RoomName(_) => tf!(
                    "{name} がルーム名を変更しました",
                    "{name} changed the room name"
                ),
                C::RoomTopic(_) => tf!(
                    "{name} がトピックを変更しました",
                    "{name} changed the topic"
                ),
                C::RoomAvatar(_) => tf!(
                    "{name} がルームのアバターを変更しました",
                    "{name} changed the room avatar"
                ),
                C::RoomEncryption(_) => t!(
                    "このルームはエンドツーエンド暗号化されています",
                    "This room is end-to-end encrypted"
                )
                .to_string(),
                C::RoomCreate(_) => tf!("{name} がルームを作成しました", "{name} created the room"),
                C::RoomPinnedEvents(_) => tf!(
                    "{name} がピン留めを変更しました",
                    "{name} changed the pinned messages"
                ),
                _ => return None,
            };
            Some(TimelineEntry::State {
                id,
                text,
                timestamp,
                is_membership: false,
            })
        }
        TimelineItemContent::CallInvite | TimelineItemContent::RtcNotification { .. } => {
            Some(TimelineEntry::Call {
                id,
                sender_name: name,
                timestamp,
            })
        }
        _ => None,
    }
}

fn media_ref_from_sticker(c: &matrix_sdk::ruma::events::sticker::StickerEventContent) -> MediaRef {
    use matrix_sdk::ruma::events::sticker::StickerMediaSource;
    match &c.source {
        StickerMediaSource::Plain(uri) => media_ref(&MediaSource::Plain(uri.clone())),
        StickerMediaSource::Encrypted(f) => media_ref(&MediaSource::Encrypted(f.clone())),
        #[allow(unreachable_patterns)]
        _ => MediaRef {
            uri: String::new(),
            source_json: String::new(),
        },
    }
}
