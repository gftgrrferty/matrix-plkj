//! デスクトップ通知を出すかどうかの判定（純粋関数）。

use crate::settings::{NotificationSettings, RoomNotifyMode};
use plkj_i18n::t;

#[derive(Clone, Debug)]
pub struct IncomingMessage<'a> {
    pub room_id: &'a str,
    pub room_name: &'a str,
    pub sender_name: &'a str,
    pub body: &'a str,
    pub is_dm: bool,
    /// m.mentions で自分が明示的にメンションされている
    pub mentions_me: bool,
    /// @room メンション
    pub mentions_room: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopNotification {
    pub room_id: String,
    pub title: String,
    pub body: String,
}

pub fn should_notify(
    settings: &NotificationSettings,
    room_mode: RoomNotifyMode,
    own_names: &[&str],
    msg: &IncomingMessage<'_>,
) -> Option<DesktopNotification> {
    if !settings.desktop {
        return None;
    }
    let mentioned = msg.mentions_me
        || msg.mentions_room
        || own_names
            .iter()
            .filter(|n| !n.is_empty())
            .any(|n| contains_word(msg.body, n));
    let keyword = settings
        .keywords
        .iter()
        .filter(|k| !k.trim().is_empty())
        .any(|k| contains_word(msg.body, k.trim()));

    let wanted = match room_mode {
        RoomNotifyMode::Mute => false,
        RoomNotifyMode::All => true,
        RoomNotifyMode::MentionsOnly => mentioned || keyword,
        RoomNotifyMode::Default => {
            if settings.mentions_only {
                mentioned || keyword
            } else {
                true
            }
        }
    };
    if !wanted {
        return None;
    }
    let title = if msg.is_dm {
        msg.sender_name.to_string()
    } else {
        format!("{} ({})", msg.sender_name, msg.room_name)
    };
    let body = if settings.show_body {
        truncate(msg.body, 200)
    } else {
        t!("新しいメッセージ", "New message").to_string()
    };
    Some(DesktopNotification {
        room_id: msg.room_id.to_string(),
        title,
        body,
    })
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    let h = haystack.to_lowercase();
    let n = needle.to_lowercase();
    if n.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = h[start..].find(&n) {
        let abs = start + pos;
        let before = h[..abs].chars().next_back();
        let after = h[abs + n.len()..].chars().next();
        let is_boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() || !c.is_ascii());
        if is_boundary(before) && is_boundary(after) {
            return true;
        }
        start = abs + n.len();
    }
    false
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(body: &str) -> IncomingMessage<'_> {
        IncomingMessage {
            room_id: "!r:x",
            room_name: "Room",
            sender_name: "Bob",
            body,
            is_dm: false,
            mentions_me: false,
            mentions_room: false,
        }
    }

    #[test]
    fn default_notifies_all() {
        let s = NotificationSettings::default();
        let n = should_notify(&s, RoomNotifyMode::Default, &[], &msg("hello")).unwrap();
        assert_eq!(n.title, "Bob (Room)");
        // 既定は本文を隠す
        assert_eq!(n.body, "新しいメッセージ");
    }

    #[test]
    fn mentions_only_and_keywords() {
        let mut s = NotificationSettings {
            mentions_only: true,
            show_body: true,
            ..Default::default()
        };
        assert!(should_notify(&s, RoomNotifyMode::Default, &["alice"], &msg("hello")).is_none());
        assert!(
            should_notify(&s, RoomNotifyMode::Default, &["alice"], &msg("hi Alice!")).is_some()
        );
        assert!(should_notify(&s, RoomNotifyMode::Default, &["alice"], &msg("malice")).is_none());
        s.keywords.push("deploy".into());
        assert!(
            should_notify(&s, RoomNotifyMode::Default, &["alice"], &msg("Deploy done")).is_some()
        );
        // 日本語キーワード（単語境界がない言語でも一致）
        s.keywords.push("障害".into());
        assert!(should_notify(&s, RoomNotifyMode::Default, &[], &msg("本番で障害発生")).is_some());
    }

    #[test]
    fn per_room_modes() {
        let s = NotificationSettings::default();
        assert!(should_notify(&s, RoomNotifyMode::Mute, &[], &msg("x")).is_none());
        assert!(should_notify(&s, RoomNotifyMode::MentionsOnly, &["alice"], &msg("x")).is_none());
        let mut m = msg("x");
        m.mentions_me = true;
        assert!(should_notify(&s, RoomNotifyMode::MentionsOnly, &["alice"], &m).is_some());
        let off = NotificationSettings {
            desktop: false,
            ..Default::default()
        };
        assert!(should_notify(&off, RoomNotifyMode::All, &[], &msg("x")).is_none());
    }
}
