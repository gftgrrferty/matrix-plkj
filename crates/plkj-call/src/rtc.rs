//! MatrixRTC (MSC4143) シグナリング: トランスポート検出・参加イベント・LiveKitトークン取得。
//!
//! Element Call / matrix-js-sdk の実装（`src/matrixrtc/MembershipManager.ts`,
//! `LivekitTransport.ts`）と互換になるようにしている。

use base64::Engine;
use matrix_sdk::{
    Client, Room,
    ruma::{api::client::account::request_openid_token, events::StateEventType},
};
use plkj_i18n::{t, tf};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const CALL_MEMBER_EVENT: &str = "org.matrix.msc3401.call.member";
pub const LEGACY_LIVEKIT: &str = "livekit";
pub const STABLE_LIVEKIT: &str = "m.livekit";
/// 参加イベントの有効期限（ms）。遅延leaveで消すのが基本で、これは保険。
pub const MEMBERSHIP_EXPIRES_MS: u64 = 4 * 60 * 60 * 1000;

/// LiveKit トランスポート（`foci_preferred` / `rtc_transports` の要素）
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivekitTransport {
    #[serde(rename = "type")]
    pub kind: String,
    /// SFU の WebSocket URL（新方式）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    /// JWT サービスの URL（旧方式）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub livekit_service_url: Option<String>,
}

impl LivekitTransport {
    pub fn is_livekit(&self) -> bool {
        (self.kind == LEGACY_LIVEKIT || self.kind == STABLE_LIVEKIT)
            && (self.url.is_some() || self.livekit_service_url.is_some())
    }

    /// 同じ SFU かどうかを判定するためのキー
    pub fn key(&self) -> String {
        self.url
            .clone()
            .or_else(|| self.livekit_service_url.clone())
            .unwrap_or_default()
    }

    /// 参加イベントに載せる形（Ruma ベースのクライアント互換のため type は常に `livekit`）
    pub fn for_membership(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or(Value::Null);
        v["type"] = Value::String(LEGACY_LIVEKIT.into());
        v
    }
}

/// `m.livekit` を優先して1つ選ぶ（`selectLivekitTransport` 相当）
pub fn select_transport(list: &[LivekitTransport]) -> Option<LivekitTransport> {
    let lk: Vec<&LivekitTransport> = list.iter().filter(|t| t.is_livekit()).collect();
    lk.iter()
        .find(|t| t.kind == STABLE_LIVEKIT)
        .or(lk.first())
        .map(|t| (*t).clone())
}

#[derive(Debug, thiserror::Error)]
pub enum RtcError {
    #[error("{}", plkj_i18n::t!("このホームサーバーには通話用のLiveKitサービスが設定されていません（rtc/transports も .well-known の rtc_foci も見つかりません）", "This homeserver has no LiveKit service for calls (neither rtc/transports nor rtc_foci in .well-known was found)"))]
    NoTransport,
    #[error("{}", plkj_i18n::tf!("LiveKit のトークンを取得できません: {0}", "Cannot get a LiveKit token: {0}", .0))]
    Token(String),
    #[error("{}", plkj_i18n::tf!("通話の参加イベントを送信できません（この部屋で通話に参加する権限が無い可能性があります）: {0}", "Cannot send the call membership event (you may not have permission to join calls in this room): {0}", .0))]
    Membership(String),
    #[error("{0}")]
    Other(String),
}

/// ホームサーバーからトランスポートを取得する。
/// 1. `GET /_matrix/client/v1/rtc/transports`
/// 2. `GET /_matrix/client/unstable/org.matrix.msc4143/rtc/transports`
/// 3. `.well-known/matrix/client` の `org.matrix.msc4143.rtc_foci`
pub async fn discover_transports(client: &Client) -> Vec<LivekitTransport> {
    let http = http();
    let hs = client.homeserver();
    let token = client.access_token();
    for path in [
        "_matrix/client/v1/rtc/transports",
        "_matrix/client/unstable/org.matrix.msc4143/rtc/transports",
    ] {
        let Ok(url) = hs.join(path) else { continue };
        let mut req = http.get(url);
        if let Some(t) = &token {
            req = req.bearer_auth(t);
        }
        if let Ok(resp) = req.send().await
            && resp.status().is_success()
            && let Ok(v) = resp.json::<Value>().await
        {
            // 安定版は `transports`、MSC4143 の不安定版は `rtc_transports`
            let list =
                parse_transport_list(v.get("transports").or_else(|| v.get("rtc_transports")));
            if !list.is_empty() {
                return list;
            }
        }
    }
    // .well-known は server_name 側にある
    if let Some(server) = client.user_id().map(|u| u.server_name().to_string()) {
        let url = format!("https://{server}/.well-known/matrix/client");
        if let Ok(resp) = http.get(&url).send().await
            && let Ok(v) = resp.json::<Value>().await
        {
            let list = parse_transport_list(v.get("org.matrix.msc4143.rtc_foci"));
            if !list.is_empty() {
                return list;
            }
        }
    }
    Vec::new()
}

fn parse_transport_list(v: Option<&Value>) -> Vec<LivekitTransport> {
    v.and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| serde_json::from_value::<LivekitTransport>(x.clone()).ok())
                .filter(|t| t.is_livekit())
                .collect()
        })
        .unwrap_or_default()
}

/// 参加イベントの state key（`_@user:server_DEVICE_m.call`）
pub fn membership_state_key(user_id: &str, device_id: &str) -> String {
    format!("_{user_id}_{device_id}_m.call")
}

/// 参加イベントの content（matrix-js-sdk `makeMyMembership` 互換）
pub fn membership_content(
    device_id: &str,
    user_id: &str,
    transports: &[LivekitTransport],
    video: bool,
    created_ts: Option<u64>,
) -> Value {
    let mut v = json!({
        "application": "m.call",
        "call_id": "",
        "scope": "m.room",
        "device_id": device_id,
        "membershipID": format!("{user_id}:{device_id}"),
        "expires": MEMBERSHIP_EXPIRES_MS,
        "m.call.intent": if video { "video" } else { "audio" },
        "focus_active": { "type": "livekit", "focus_selection": "multi_sfu" },
        "foci_preferred": transports.iter().map(|t| t.for_membership()).collect::<Vec<_>>(),
    });
    if let Some(ts) = created_ts {
        v["created_ts"] = json!(ts);
    }
    v
}

/// 部屋の参加者（他人のメンバーシップ）
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtcMember {
    pub user_id: String,
    pub device_id: String,
    pub member_id: String,
    pub transports: Vec<LivekitTransport>,
    pub created_ts: u64,
}

impl RtcMember {
    /// LiveKit 上の参加者 identity 候補。
    /// - 旧方式（livekit_service_url）: `@user:server:DEVICE`
    /// - 新方式（url / get_token）: base64(sha256(JSON [userId, memberId]))（パディング無し）
    pub fn backend_identities(&self) -> Vec<String> {
        let mut ids = vec![format!("{}:{}", self.user_id, self.device_id)];
        ids.push(hashed_identity(&self.user_id, &self.member_id));
        ids.push(legacy_hashed_identity(
            &self.user_id,
            &self.device_id,
            &self.member_id,
        ));
        ids
    }
}

/// lk-jwt-service の新しい get_token が使う LiveKit identity: SHA-256(JSON["user", "member"]) の base64（パディングなし）
pub fn hashed_identity(user_id: &str, member_id: &str) -> String {
    let json = serde_json::to_string(&[user_id, member_id]).unwrap_or_default();
    let hash = Sha256::digest(json.as_bytes());
    base64::engine::general_purpose::STANDARD_NO_PAD.encode(hash)
}

/// lk-jwt-service の旧 /get_token が使う LiveKit identity: SHA-256(JSON["user", "device", "member"])
pub fn legacy_hashed_identity(user_id: &str, device_id: &str, member_id: &str) -> String {
    let json = serde_json::to_string(&[user_id, device_id, member_id]).unwrap_or_default();
    let hash = Sha256::digest(json.as_bytes());
    base64::engine::general_purpose::STANDARD_NO_PAD.encode(hash)
}

/// LiveKit の JWT から identity（sub）を読む。署名は検証しない（SFU が検証する）。
pub fn jwt_identity(jwt: &str) -> Option<String> {
    use base64::Engine;
    let payload = jwt.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v.get("sub").and_then(|s| s.as_str()).map(str::to_string)
}

/// 部屋の現在の通話参加者を state から読む（期限切れ・空イベントは除外）
pub async fn read_members(room: &Room) -> Vec<RtcMember> {
    let Ok(events) = room
        .get_state_events(StateEventType::from(CALL_MEMBER_EVENT))
        .await
    else {
        return Vec::new();
    };
    let now = now_ms();
    let mut out = Vec::new();
    for raw in events {
        let matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState::Sync(raw) = raw else {
            continue;
        };
        let json: Value = match serde_json::from_str(raw.json().get()) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let sender = json
            .get("sender")
            .and_then(|s| s.as_str())
            .unwrap_or_default()
            .to_string();
        let origin_ts = json
            .get("origin_server_ts")
            .and_then(|s| s.as_u64())
            .unwrap_or(0);
        if let Some(m) = parse_member(
            &sender,
            origin_ts,
            json.get("content").unwrap_or(&Value::Null),
            now,
        ) {
            out.push(m);
        }
    }
    out.sort_by_key(|m| m.created_ts);
    out
}

pub fn parse_member(sender: &str, origin_ts: u64, content: &Value, now: u64) -> Option<RtcMember> {
    let obj = content.as_object()?;
    if obj.is_empty() {
        return None;
    }
    if obj.get("application").and_then(|a| a.as_str()) != Some("m.call") {
        return None;
    }
    if obj
        .get("scope")
        .and_then(|a| a.as_str())
        .is_some_and(|s| s != "m.room")
    {
        return None;
    }
    let device_id = obj.get("device_id")?.as_str()?.to_string();
    let created_ts = obj
        .get("created_ts")
        .and_then(|v| v.as_u64())
        .unwrap_or(origin_ts);
    let expires = obj
        .get("expires")
        .and_then(|v| v.as_u64())
        .unwrap_or(MEMBERSHIP_EXPIRES_MS);
    if created_ts + expires < now {
        return None;
    }
    let transports = parse_transport_list(obj.get("foci_preferred"));
    let member_id = obj
        .get("membershipID")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{sender}:{device_id}"));
    Some(RtcMember {
        user_id: sender.to_string(),
        device_id,
        member_id,
        transports,
        created_ts,
    })
}

/// SFU / JWT サービス / .well-known 用の HTTP クライアント（rustls、OS のルート証明書）
fn http() -> reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(concat!("plkj/", env!("CARGO_PKG_VERSION")))
                .timeout(std::time::Duration::from_secs(20))
                .build()
                .unwrap_or_default()
        })
        .clone()
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// LiveKit 接続情報
#[derive(Clone)]
pub struct SfuGrant {
    pub url: String,
    pub jwt: String,
    /// この接続で自分が使う identity
    pub identity: String,
}

impl std::fmt::Debug for SfuGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SfuGrant")
            .field("url", &self.url)
            .field("jwt", &"[REDACTED]")
            .finish()
    }
}

/// LiveKit のトークンを取得する
pub async fn fetch_grant(
    client: &Client,
    room: &Room,
    transport: &LivekitTransport,
) -> Result<SfuGrant, RtcError> {
    let user_id = client
        .user_id()
        .ok_or_else(|| RtcError::Other(t!("未ログイン", "Not signed in").into()))?
        .to_string();
    let device_id = client
        .device_id()
        .ok_or_else(|| RtcError::Other(t!("未ログイン", "Not signed in").into()))?
        .to_string();
    let member_id = format!("{user_id}:{device_id}");
    let http = http();

    // 新方式: ホームサーバー経由 get_token（アクセストークン認証）
    if let Some(sfu_url) = &transport.url {
        let mut body = json!({
            "url": sfu_url,
            "room_id": room.room_id().as_str(),
            // 安定版エンドポイントには安定版のスロット ID（サーバー側で旧形式と同一視される）
            "slot_id": "m.call#room",
            "member_id": member_id,
        });
        if let Some(s) = &transport.server_name {
            body["server_name"] = json!(s);
        }
        let url = client
            .homeserver()
            .join("_matrix/client/v1/rtc/livekit/get_token")
            .map_err(|e| RtcError::Token(e.to_string()))?;
        let mut req = http.post(url).json(&body);
        if let Some(t) = client.access_token() {
            req = req.bearer_auth(t);
        }
        match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                let v: Value = resp
                    .json()
                    .await
                    .map_err(|e| RtcError::Token(e.to_string()))?;
                let jwt = v.get("jwt").and_then(|j| j.as_str()).ok_or_else(|| {
                    RtcError::Token(t!("jwt がありません", "No jwt in the response").into())
                })?;
                return Ok(SfuGrant {
                    url: sfu_url.clone(),
                    jwt: jwt.to_string(),
                    identity: hashed_identity(&user_id, &member_id),
                });
            }
            Ok(resp) if transport.livekit_service_url.is_none() => {
                return Err(RtcError::Token(format!(
                    "get_token: HTTP {}",
                    resp.status()
                )));
            }
            Err(e) if transport.livekit_service_url.is_none() => {
                return Err(RtcError::Token(e.to_string()));
            }
            _ => {}
        }
    }

    // 旧方式: lk-jwt-service に OpenID トークンを渡す
    let service = transport
        .livekit_service_url
        .as_ref()
        .ok_or(RtcError::NoTransport)?;
    let oid = client
        .send(request_openid_token::v3::Request::new(
            client.user_id().unwrap().to_owned(),
        ))
        .await
        .map_err(|e| RtcError::Token(tf!("OpenID トークン: {e}", "OpenID token: {e}")))?;
    let openid = json!({
        "access_token": oid.access_token,
        "token_type": oid.token_type.to_string(),
        "matrix_server_name": oid.matrix_server_name.as_str(),
        "expires_in": oid.expires_in.as_secs(),
    });
    let base = service.trim_end_matches('/');
    // lk-jwt-service の新エンドポイント → 従来の /sfu/get の順に試す
    let attempts = [
        (
            format!("{base}/get_token"),
            json!({
                "room_id": room.room_id().as_str(),
                "slot_id": "m.call#ROOM",
                "openid_token": openid,
                "member": { "id": member_id, "claimed_user_id": user_id, "claimed_device_id": device_id },
            }),
        ),
        (
            format!("{base}/sfu/get"),
            json!({ "room": room.room_id().as_str(), "openid_token": openid, "device_id": device_id }),
        ),
    ];
    let mut last_err = String::new();
    for (url, body) in attempts {
        match http.post(&url).json(&body).send().await {
            Ok(resp) if resp.status().is_success() => {
                let v: Value = resp
                    .json()
                    .await
                    .map_err(|e| RtcError::Token(e.to_string()))?;
                let jwt = v.get("jwt").and_then(|j| j.as_str()).ok_or_else(|| {
                    RtcError::Token(t!("jwt がありません", "No jwt in the response").into())
                })?;
                let sfu = v.get("url").and_then(|j| j.as_str()).ok_or_else(|| {
                    RtcError::Token(t!("url がありません", "No url in the response").into())
                })?;
                return Ok(SfuGrant {
                    url: sfu.to_string(),
                    jwt: jwt.to_string(),
                    identity: format!("{user_id}:{device_id}"),
                });
            }
            Ok(resp) => last_err = format!("{url}: HTTP {}", resp.status()),
            Err(e) => last_err = format!("{url}: {e}"),
        }
    }
    Err(RtcError::Token(last_err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_key_format() {
        assert_eq!(membership_state_key("@a:b.c", "DEV"), "_@a:b.c_DEV_m.call");
    }

    #[test]
    fn select_prefers_stable() {
        let legacy = LivekitTransport {
            kind: "livekit".into(),
            url: None,
            server_name: None,
            livekit_service_url: Some("https://jwt".into()),
        };
        let stable = LivekitTransport {
            kind: "m.livekit".into(),
            url: Some("wss://sfu".into()),
            server_name: None,
            livekit_service_url: None,
        };
        assert_eq!(
            select_transport(&[legacy.clone(), stable.clone()]),
            Some(stable.clone())
        );
        assert_eq!(select_transport(&[legacy.clone()]), Some(legacy.clone()));
        // membership には常に type=livekit で載せる
        assert_eq!(stable.for_membership()["type"], "livekit");
    }

    #[test]
    fn parses_membership() {
        let now = 1_000_000;
        let content = membership_content(
            "DEV",
            "@a:b",
            &[LivekitTransport {
                kind: "livekit".into(),
                url: None,
                server_name: None,
                livekit_service_url: Some("https://jwt".into()),
            }],
            true,
            Some(now - 10),
        );
        let m = parse_member("@a:b", now - 5, &content, now).unwrap();
        assert_eq!(m.device_id, "DEV");
        assert_eq!(m.member_id, "@a:b:DEV");
        assert_eq!(m.transports.len(), 1);
        assert!(m.backend_identities().contains(&"@a:b:DEV".to_string()));
        // 空 content = 退出
        assert!(parse_member("@a:b", now, &json!({}), now).is_none());
        // 期限切れ
        assert!(parse_member("@a:b", 0, &content, now + MEMBERSHIP_EXPIRES_MS + 100).is_none());
    }

    #[test]
    fn hashed_identity_is_stable() {
        let a = hashed_identity("@a:b", "@a:b:DEV");
        assert_eq!(a, hashed_identity("@a:b", "@a:b:DEV"));
        assert_eq!(a.len(), 43);
        assert!(!a.contains('='));
        let l = legacy_hashed_identity("@a:b", "DEV", "@a:b:DEV");
        assert_ne!(a, l);
        assert_eq!(l.len(), 43);
    }

    #[test]
    fn jwt_sub() {
        use base64::Engine;
        let p =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"sub":"abc","video":{}}"#);
        assert_eq!(jwt_identity(&format!("h.{p}.s")).as_deref(), Some("abc"));
        assert_eq!(jwt_identity("bad"), None);
    }
}
