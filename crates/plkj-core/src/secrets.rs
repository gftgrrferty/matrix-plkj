//! OSの保管庫（macOS Keychain / Windows Credential Manager / Linux Secret Service）への
//! 秘密情報の保存。
//!
//! - アクセストークン・リフレッシュトークン・DB暗号化鍵のみを保存する
//! - パスワードやリカバリーキーは保存しない
//! - 保管庫が使えない場合は**平文に落とさず**エラーを返す

use plkj_i18n::t;
use std::{collections::HashMap, sync::Mutex};

use base64::Engine;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

pub const KEYRING_SERVICE: &str = "dev.plkj.plkj";

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("{}", plkj_i18n::tf!("OSの鍵保管庫が利用できません: {0}。平文での保存は行いません。", "The OS keychain is not available: {0}. Secrets are never stored in plain text.", .0))]
    Unavailable(String),
    #[error("{}", plkj_i18n::tf!("鍵保管庫の操作に失敗しました: {0}", "Keychain operation failed: {0}", .0))]
    Backend(String),
    #[error("{}", plkj_i18n::t!("保存データが壊れています", "Stored data is corrupted"))]
    Corrupt,
}

/// 保管庫に保存するセッション情報。Debug 出力ではトークンを伏せる。
#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct StoredSession {
    pub homeserver: String,
    pub user_id: String,
    pub device_id: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
}

impl std::fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSession")
            .field("homeserver", &self.homeserver)
            .field("user_id", &self.user_id)
            .field("device_id", &self.device_id)
            .field("access_token", &"[REDACTED]")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// 秘密情報の保存先。本番は [`KeyringStore`]、テストは [`MemoryStore`]。
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, SecretError>;
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError>;
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}

pub struct KeyringStore;

impl KeyringStore {
    /// 保管庫が使えるかを確認してから生成する。使えなければエラー。
    pub fn new() -> Result<Self, SecretError> {
        if let Err(e) = keyring::Entry::store_status() {
            return Err(SecretError::Unavailable(e.to_string()));
        }
        Ok(Self)
    }

    fn entry(key: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(KEYRING_SERVICE, key).map_err(map_err)
    }
}

fn map_err(e: keyring::Error) -> SecretError {
    match e {
        keyring::Error::NoDefaultStore
        | keyring::Error::NoStorageAccess(_)
        | keyring::Error::PlatformFailure(_) => SecretError::Unavailable(e.to_string()),
        other => SecretError::Backend(other.to_string()),
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, SecretError> {
        match Self::entry(key)?.get_password() {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        Self::entry(key)?.set_password(value).map_err(map_err)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

/// テスト用のメモリ上ストア
#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, SecretError> {
        Ok(self
            .map
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .map(Zeroizing::new))
    }
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        self.map
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), SecretError> {
        self.map.lock().unwrap().remove(key);
        Ok(())
    }
}

/// アカウント単位の秘密情報アクセサ
pub struct AccountSecrets<'a> {
    store: &'a dyn SecretStore,
    account_key: String,
}

impl<'a> AccountSecrets<'a> {
    pub fn new(store: &'a dyn SecretStore, account_key: impl Into<String>) -> Self {
        Self {
            store,
            account_key: account_key.into(),
        }
    }

    fn session_key(&self) -> String {
        format!("session:{}", self.account_key)
    }

    fn db_key(&self) -> String {
        format!("store-passphrase:{}", self.account_key)
    }

    pub fn load_session(&self) -> Result<Option<StoredSession>, SecretError> {
        match self.store.get(&self.session_key())? {
            Some(json) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|_| SecretError::Corrupt),
            None => Ok(None),
        }
    }

    pub fn save_session(&self, session: &StoredSession) -> Result<(), SecretError> {
        let json =
            Zeroizing::new(serde_json::to_string(session).map_err(|_| SecretError::Corrupt)?);
        self.store.set(&self.session_key(), &json)
    }

    /// ローカル暗号化DBのパスフレーズ。無ければ生成して保管庫に保存する。
    pub fn store_passphrase(&self) -> Result<Zeroizing<String>, SecretError> {
        if let Some(p) = self.store.get(&self.db_key())? {
            return Ok(p);
        }
        let mut bytes = Zeroizing::new([0u8; 32]);
        rand::fill(&mut bytes[..]);
        let pass =
            Zeroizing::new(base64::engine::general_purpose::STANDARD_NO_PAD.encode(&bytes[..]));
        self.store.set(&self.db_key(), &pass)?;
        // 書き込めたことを読み戻して確認（保管庫が黙って失敗する環境対策）
        match self.store.get(&self.db_key())? {
            Some(p) if *p == *pass => Ok(pass),
            _ => Err(SecretError::Unavailable(
                t!(
                    "書き込んだ値を読み戻せませんでした",
                    "Could not read back the stored value"
                )
                .into(),
            )),
        }
    }

    /// ログアウト時に全て削除
    pub fn clear(&self) -> Result<(), SecretError> {
        self.store.delete(&self.session_key())?;
        self.store.delete(&self.db_key())?;
        Ok(())
    }
}

/// ユーザーIDからファイル名・キー名に使える安定した識別子を作る
pub fn account_key(user_id: &str) -> String {
    user_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> StoredSession {
        StoredSession {
            homeserver: "https://matrix.example.org".into(),
            user_id: "@alice:example.org".into(),
            device_id: "ABCDEF".into(),
            access_token: "syt_secret".into(),
            refresh_token: Some("refresh_secret".into()),
        }
    }

    #[test]
    fn session_roundtrip_and_clear() {
        let store = MemoryStore::default();
        let acc = AccountSecrets::new(&store, account_key("@alice:example.org"));
        assert!(acc.load_session().unwrap().is_none());
        acc.save_session(&sample()).unwrap();
        let loaded = acc.load_session().unwrap().unwrap();
        assert_eq!(loaded.access_token, "syt_secret");
        let p1 = acc.store_passphrase().unwrap();
        let p2 = acc.store_passphrase().unwrap();
        assert_eq!(*p1, *p2);
        assert!(p1.len() >= 40);
        acc.clear().unwrap();
        assert!(acc.load_session().unwrap().is_none());
    }

    #[test]
    fn debug_hides_tokens() {
        let s = format!("{:?}", sample());
        assert!(!s.contains("syt_secret"));
        assert!(!s.contains("refresh_secret"));
    }

    #[test]
    fn account_key_is_safe() {
        assert_eq!(account_key("@alice:example.org"), "_alice_example.org");
        assert!(!account_key("@../../x:y").contains('/'));
    }
}
