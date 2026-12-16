//! 通話メディアの E2EE 鍵の配布と受信。
//!
//! - 自分の鍵は 32 バイトの乱数。参加者の出入りで作り直す（インデックスを進める）
//! - 送信は Olm 暗号化された to-device のみ（`io.element.call.encryption_keys` と `m.rtc.encryption_key`）
//! - **平文で届いた鍵は破棄する**（`encryption_info` が無いもの）
//! - 鍵はログに出さない

use base64::Engine;
use serde_json::{Value, json};
use zeroize::Zeroizing;

pub const LEGACY_KEY_EVENT: &str = "io.element.call.encryption_keys";
pub const STABLE_KEY_EVENT: &str = "m.rtc.encryption_key";
/// LiveKit（libwebrtc）のキーリングの最大サイズ。自分の鍵インデックスはこの範囲で回す。
/// 相手（matrix-js-sdk）は 0..=255 を使うので受信側はそのまま渡す。
pub const KEY_RING_SIZE: i32 = 255;

pub struct MediaKey {
    pub index: i32,
    pub key: Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for MediaKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaKey")
            .field("index", &self.index)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl MediaKey {
    pub fn generate(index: i32) -> Self {
        let mut key = Zeroizing::new(vec![0u8; 32]);
        rand::fill(&mut key[..]);
        Self {
            index: index.rem_euclid(KEY_RING_SIZE),
            key,
        }
    }

    pub fn to_base64(&self) -> Zeroizing<String> {
        Zeroizing::new(base64::engine::general_purpose::STANDARD_NO_PAD.encode(&self.key[..]))
    }
}

/// 送信用の to-device content（旧形式は `keys` も含める）
pub fn to_device_content(
    room_id: &str,
    user_id: &str,
    device_id: &str,
    key: &MediaKey,
    legacy: bool,
) -> Value {
    let k = json!({ "index": key.index, "key": key.to_base64().as_str() });
    let member_id = format!("{user_id}:{device_id}");
    let mut v = json!({
        "room_id": room_id,
        "member_id": member_id,
        "media_key": k,
        "member": { "claimed_device_id": device_id },
        "session": { "application": "m.call", "call_id": "", "scope": "m.room" },
        "sent_ts": crate::rtc::now_ms(),
    });
    if legacy {
        v["keys"] = k;
        v["member"]["id"] = json!(member_id);
    }
    v
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReceivedKey {
    pub room_id: String,
    pub sender: String,
    pub device_id: String,
    pub member_id: String,
    pub index: i32,
    pub key: Vec<u8>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyRejection {
    #[error("{}", plkj_i18n::t!("平文の to-device で届いた通話鍵を破棄しました", "Discarded a call key that arrived as a plaintext to-device message"))]
    Plaintext,
    #[error("{}", plkj_i18n::t!("通話鍵イベントの形式が不正です", "Malformed call key event"))]
    Malformed,
}

/// to-device イベントの content を検証して鍵を取り出す。
/// `was_encrypted` が false（Olm で暗号化されていない）なら必ず拒否する。
pub fn parse_to_device(
    sender: &str,
    content: &Value,
    was_encrypted: bool,
) -> Result<ReceivedKey, KeyRejection> {
    if !was_encrypted {
        return Err(KeyRejection::Plaintext);
    }
    let room_id = content
        .get("room_id")
        .and_then(|v| v.as_str())
        .ok_or(KeyRejection::Malformed)?;
    let mk = content
        .get("media_key")
        .or_else(|| content.get("keys"))
        .ok_or(KeyRejection::Malformed)?;
    let key_b64 = mk
        .get("key")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or(KeyRejection::Malformed)?;
    let index = mk
        .get("index")
        .and_then(|v| v.as_i64())
        .filter(|i| (0..=255).contains(i))
        .ok_or(KeyRejection::Malformed)?;
    let device_id = content
        .get("member")
        .and_then(|m| m.get("claimed_device_id"))
        .and_then(|v| v.as_str())
        .ok_or(KeyRejection::Malformed)?;
    let member_id = content
        .get("member_id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{sender}:{device_id}"));
    let key = decode_b64(key_b64).ok_or(KeyRejection::Malformed)?;
    if key.is_empty() || key.len() > 128 {
        return Err(KeyRejection::Malformed);
    }
    Ok(ReceivedKey {
        room_id: room_id.to_string(),
        sender: sender.to_string(),
        device_id: device_id.to_string(),
        member_id,
        index: index as i32,
        key,
    })
}

fn decode_b64(s: &str) -> Option<Vec<u8>> {
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
    STANDARD_NO_PAD
        .decode(s.trim_end_matches('='))
        .or_else(|_| STANDARD.decode(s))
        .or_else(|_| URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')))
        .or_else(|_| URL_SAFE.decode(s))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_reject_plaintext() {
        let k = MediaKey::generate(3);
        let c = to_device_content("!r:x", "@a:x", "DEV", &k, true);
        assert_eq!(
            parse_to_device("@a:x", &c, false),
            Err(KeyRejection::Plaintext)
        );
        let r = parse_to_device("@a:x", &c, true).unwrap();
        assert_eq!(r.index, 3);
        assert_eq!(r.key, *k.key);
        assert_eq!(r.device_id, "DEV");
        assert_eq!(r.member_id, "@a:x:DEV");
        assert_eq!(r.room_id, "!r:x");
    }

    #[test]
    fn legacy_only_keys_field() {
        let c = json!({"room_id":"!r:x","keys":{"index":1,"key":"AAAA"},"member":{"claimed_device_id":"D"}});
        let r = parse_to_device("@b:x", &c, true).unwrap();
        assert_eq!(r.member_id, "@b:x:D");
        assert_eq!(r.key, vec![0, 0, 0]);
    }

    #[test]
    fn malformed() {
        assert_eq!(
            parse_to_device("@b:x", &json!({"room_id":"!r"}), true),
            Err(KeyRejection::Malformed)
        );
        assert_eq!(
            parse_to_device(
                "@b:x",
                &json!({"room_id":"!r","media_key":{"index":0,"key":""},"member":{"claimed_device_id":"D"}}),
                true
            ),
            Err(KeyRejection::Malformed)
        );
    }

    #[test]
    fn debug_hides_key() {
        assert!(!format!("{:?}", MediaKey::generate(0)).contains("key: ["));
    }
}
