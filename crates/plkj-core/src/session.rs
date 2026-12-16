//! ログイン・セッション復元・ログアウト。

use std::path::Path;

use matrix_sdk::{
    Client, SessionMeta, SessionTokens,
    authentication::matrix::MatrixSession,
    config::RequestConfig,
    encryption::{BackupDownloadStrategy, EncryptionSettings},
    ruma::{OwnedDeviceId, OwnedUserId},
    store::RoomLoadSettings,
};
use matrix_sdk_base::crypto::CollectStrategy;
use zeroize::Zeroizing;

use crate::{
    secrets::{AccountSecrets, SecretStore, StoredSession},
    settings::AppDirs,
};

pub const DEVICE_DISPLAY_NAME: &str = "plkj Desktop";

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("{}", plkj_i18n::t!("ユーザー名を入力してください", "Enter your username"))]
    MissingUser,
    #[error("{}", plkj_i18n::t!("ホームサーバーを特定できません。ホームサーバー欄に入力するか、@user:server 形式で入力してください", "Cannot determine the homeserver. Enter it in the homeserver field or use the @user:server format"))]
    MissingHomeserver,
    #[error("{}", plkj_i18n::tf!("ホームサーバーに接続できません: {0}", "Cannot connect to the homeserver: {0}", .0))]
    Discovery(String),
    #[error("{}", plkj_i18n::tf!("ログインに失敗しました: {0}", "Sign-in failed: {0}", .0))]
    Auth(String),
    #[error(transparent)]
    Secret(#[from] crate::secrets::SecretError),
    #[error("{0}")]
    Other(String),
}

/// 入力されたユーザー名とホームサーバー欄から、接続先（サーバー名 or URL）とログインIDを決める。
pub fn resolve_server(
    homeserver_field: &str,
    username: &str,
) -> Result<(String, String), LoginError> {
    let user = username.trim();
    if user.is_empty() {
        return Err(LoginError::MissingUser);
    }
    let hs = homeserver_field.trim();
    if !hs.is_empty() {
        return Ok((hs.to_string(), user.to_string()));
    }
    // @localpart:server.name
    if let Some(rest) = user.strip_prefix('@')
        && let Some((_, server)) = rest.split_once(':')
        && !server.is_empty()
    {
        return Ok((server.to_string(), user.to_string()));
    }
    Err(LoginError::MissingHomeserver)
}

fn encryption_settings() -> EncryptionSettings {
    EncryptionSettings {
        // クロス署名の初期化は自前で「サーバーにアイデンティティが無いときだけ」行う
        auto_enable_cross_signing: false,
        backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
        auto_enable_backups: false,
    }
}

async fn build_client(
    server: &str,
    store_dir: &Path,
    passphrase: &str,
) -> Result<Client, LoginError> {
    std::fs::create_dir_all(store_dir).map_err(|e| LoginError::Other(e.to_string()))?;
    Client::builder()
        .server_name_or_homeserver_url(server)
        // ローカルストアはパスフレーズで暗号化したSQLite
        .sqlite_store(store_dir, Some(passphrase))
        .with_encryption_settings(encryption_settings())
        // 所有者が署名していないデバイスには部屋鍵を共有しない (MSC4153)
        .with_room_key_recipient_strategy(CollectStrategy::IdentityBasedStrategy)
        .handle_refresh_tokens()
        .request_config(RequestConfig::new().timeout(std::time::Duration::from_secs(60)))
        .user_agent(concat!("plkj/", env!("CARGO_PKG_VERSION")))
        .build()
        .await
        .map_err(|e| LoginError::Discovery(e.to_string()))
}

/// ストア用のランダムなアカウントキー
pub fn new_account_key() -> String {
    format!("acct-{:016x}", rand::random::<u64>())
}

pub struct LoginOutcome {
    pub client: Client,
    pub account_key: String,
}

/// パスワードでログインする。パスワードはこの関数内でのみ使用し、保存しない。
/// クロス署名ブートストラップ（未作成時のみ）にも同じパスワードを使う。
pub async fn login_with_password(
    dirs: &AppDirs,
    secrets: &dyn SecretStore,
    homeserver_field: &str,
    username: &str,
    password: Zeroizing<String>,
) -> Result<(LoginOutcome, bool), LoginError> {
    let (server, login_id) = resolve_server(homeserver_field, username)?;

    // ストアはアカウントごとのランダムIDのディレクトリに作る（ログイン前はユーザーIDが確定しないため）
    let key = new_account_key();
    let account = AccountSecrets::new(secrets, key.clone());
    let store_dir = dirs.store_dir(&key);
    let passphrase = account.store_passphrase()?;
    let client = match build_client(&server, &store_dir, &passphrase).await {
        Ok(c) => c,
        Err(e) => {
            let _ = account.clear();
            let _ = std::fs::remove_dir_all(&store_dir);
            return Err(e);
        }
    };
    let homeserver = client.homeserver().to_string();

    let response = match client
        .matrix_auth()
        .login_username(&login_id, &password)
        .initial_device_display_name(DEVICE_DISPLAY_NAME)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            drop(client);
            let _ = account.clear();
            let _ = std::fs::remove_dir_all(&store_dir);
            return Err(LoginError::Auth(e.to_string()));
        }
    };
    let user_id: OwnedUserId = response.user_id.clone();
    let device_id: OwnedDeviceId = response.device_id.clone();

    account.save_session(&StoredSession {
        homeserver: homeserver.clone(),
        user_id: user_id.to_string(),
        device_id: device_id.to_string(),
        access_token: response.access_token,
        refresh_token: response.refresh_token,
    })?;

    // クロス署名: サーバー上にアイデンティティが無いときだけ初期化する（既存は上書きしない）
    let created_identity = bootstrap_cross_signing_if_absent(&client, &login_id, &password).await;
    drop(password);

    Ok((
        LoginOutcome {
            client,
            account_key: key,
        },
        created_identity,
    ))
}

async fn bootstrap_cross_signing_if_absent(
    client: &Client,
    login_id: &str,
    password: &str,
) -> bool {
    use matrix_sdk::ruma::api::client::uiaa;
    let enc = client.encryption();
    let Some(user_id) = client.user_id().map(ToOwned::to_owned) else {
        return false;
    };
    // 既存アイデンティティの有無はサーバーに問い合わせて確認する
    match enc.request_user_identity(&user_id).await {
        Ok(Some(_)) => return false,
        Ok(None) => {}
        Err(e) => {
            tracing::warn!(
                "アイデンティティの確認に失敗したためクロス署名の初期化を見送ります: {e}"
            );
            return false;
        }
    }
    match enc.bootstrap_cross_signing_if_needed(None).await {
        Ok(()) => true,
        Err(e) => {
            if let Some(resp) = e.as_uiaa_response() {
                let mut pw = uiaa::Password::new(
                    uiaa::UserIdentifier::Matrix(uiaa::MatrixUserIdentifier::new(
                        login_id.to_owned(),
                    )),
                    password.to_owned(),
                );
                pw.session = resp.session.clone();
                match enc
                    .bootstrap_cross_signing(Some(uiaa::AuthData::Password(pw)))
                    .await
                {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!("クロス署名の初期化に失敗: {e}");
                        false
                    }
                }
            } else {
                tracing::warn!("クロス署名の初期化に失敗: {e}");
                false
            }
        }
    }
}

/// 保管庫からセッションを復元する。保存が無ければ `Ok(None)`。
pub async fn restore(
    dirs: &AppDirs,
    secrets: &dyn SecretStore,
    account_key: &str,
) -> Result<Option<LoginOutcome>, LoginError> {
    let account = AccountSecrets::new(secrets, account_key);
    let Some(stored) = account.load_session()? else {
        return Ok(None);
    };
    let passphrase = account.store_passphrase()?;
    let client = build_client(
        &stored.homeserver,
        &dirs.store_dir(account_key),
        &passphrase,
    )
    .await?;
    let session = MatrixSession {
        meta: SessionMeta {
            user_id: stored
                .user_id
                .parse()
                .map_err(|_| LoginError::Other("user id".into()))?,
            device_id: stored.device_id.as_str().into(),
        },
        tokens: SessionTokens {
            access_token: stored.access_token.clone(),
            refresh_token: stored.refresh_token.clone(),
        },
    };
    client
        .matrix_auth()
        .restore_session(session, RoomLoadSettings::default())
        .await
        .map_err(|e| LoginError::Auth(e.to_string()))?;
    Ok(Some(LoginOutcome {
        client,
        account_key: account_key.to_string(),
    }))
}

/// リフレッシュ後のトークンを保管庫に保存し直す
pub fn persist_tokens(
    client: &Client,
    secrets: &dyn SecretStore,
    account_key: &str,
) -> Result<(), LoginError> {
    let Some(session) = client.matrix_auth().session() else {
        return Ok(());
    };
    AccountSecrets::new(secrets, account_key).save_session(&StoredSession {
        homeserver: client.homeserver().to_string(),
        user_id: session.meta.user_id.to_string(),
        device_id: session.meta.device_id.to_string(),
        access_token: session.tokens.access_token,
        refresh_token: session.tokens.refresh_token,
    })?;
    Ok(())
}

/// サーバー側のセッションを終了し、保管庫とローカルストアを削除する
pub async fn logout(
    client: &Client,
    dirs: &AppDirs,
    secrets: &dyn SecretStore,
    account_key: &str,
) -> Result<(), LoginError> {
    if let Err(e) = client.logout().await {
        tracing::warn!("サーバー側ログアウトに失敗（ローカルは削除します）: {e}");
    }
    AccountSecrets::new(secrets, account_key).clear()?;
    let _ = std::fs::remove_dir_all(dirs.store_dir(account_key));
    Ok(())
}

/// 最後にログインしたアカウント（秘密情報ではない）
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct AccountIndex {
    pub last_account: Option<String>,
}

impl AccountIndex {
    pub fn load(dirs: &AppDirs) -> Self {
        std::fs::read_to_string(dirs.accounts_file())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, dirs: &AppDirs) {
        let _ = std::fs::create_dir_all(&dirs.config);
        if let Ok(s) = toml::to_string(self) {
            let _ = std::fs::write(dirs.accounts_file(), s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_server() {
        assert_eq!(
            resolve_server("", "@alice:example.org").unwrap(),
            ("example.org".into(), "@alice:example.org".into())
        );
        assert_eq!(
            resolve_server("https://hs.example", "alice").unwrap(),
            ("https://hs.example".into(), "alice".into())
        );
        assert!(matches!(
            resolve_server("", "alice"),
            Err(LoginError::MissingHomeserver)
        ));
        assert!(matches!(
            resolve_server("x", " "),
            Err(LoginError::MissingUser)
        ));
    }
}
