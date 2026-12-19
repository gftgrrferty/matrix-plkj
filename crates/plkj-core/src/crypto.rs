//! 暗号化まわり: デバイス一覧、絵文字によるデバイス認証、リカバリー、アイデンティティリセット。

use plkj_i18n::{t, tf};
use std::sync::Arc;

use futures::StreamExt;
use matrix_sdk::{
    Client,
    encryption::{
        CrossSigningResetAuthType,
        backups::BackupState,
        recovery::RecoveryState,
        verification::{
            SasState, SasVerification, Verification, VerificationRequest, VerificationRequestState,
        },
    },
    ruma::{
        OwnedDeviceId, OwnedUserId,
        api::client::uiaa,
        events::{
            key::verification::{VerificationMethod, request::ToDeviceKeyVerificationRequestEvent},
            room::message::{MessageType, OriginalSyncRoomMessageEvent},
        },
    },
};
use zeroize::Zeroizing;

use crate::{
    model::*,
    service::{CoreEvent, Inner},
};

pub(crate) async fn emit_status(inner: &Arc<Inner>, client: &Client) {
    let enc = client.encryption();
    let device_verified = match enc.get_own_device().await {
        Ok(Some(d)) => d.is_cross_signed_by_owner(),
        _ => false,
    };
    let cs = enc.cross_signing_status().await;
    let has_identity = match client.user_id() {
        Some(u) => enc.get_user_identity(u).await.ok().flatten().is_some(),
        None => false,
    };
    let recovery = match enc.recovery().state() {
        RecoveryState::Unknown => RecoveryStatus::Unknown,
        RecoveryState::Enabled => RecoveryStatus::Enabled,
        RecoveryState::Disabled => RecoveryStatus::Disabled,
        RecoveryState::Incomplete => RecoveryStatus::Incomplete,
    };
    let backup = match enc.backups().state() {
        BackupState::Unknown => BackupStatus::Unknown,
        BackupState::Creating => BackupStatus::Creating,
        BackupState::Enabling => BackupStatus::Enabling,
        BackupState::Resuming => BackupStatus::Resuming,
        BackupState::Enabled => BackupStatus::Enabled,
        BackupState::Downloading => BackupStatus::Downloading,
        BackupState::Disabling => BackupStatus::Disabling,
    };
    inner.emit(CoreEvent::Encryption(EncryptionStatus {
        device_verified,
        cross_signing_ready: cs
            .map(|c| c.has_master && c.has_self_signing && c.has_user_signing)
            .unwrap_or(false),
        has_identity,
        recovery,
        backup,
    }));
}

pub(crate) fn spawn_status_watchers(inner: Arc<Inner>, client: &Client) {
    let c1 = client.clone();
    let i1 = inner.clone();
    tokio::spawn(async move {
        let mut s = c1.encryption().recovery().state_stream();
        while s.next().await.is_some() {
            emit_status(&i1, &c1).await;
        }
    });
    let c2 = client.clone();
    let i2 = inner.clone();
    tokio::spawn(async move {
        let mut s = c2.encryption().backups().state_stream();
        while s.next().await.is_some() {
            emit_status(&i2, &c2).await;
        }
    });
    let c3 = client.clone();
    tokio::spawn(async move {
        let mut s = c3.encryption().verification_state();
        while s.next().await.is_some() {
            emit_status(&inner, &c3).await;
        }
    });
}

pub(crate) async fn emit_devices(inner: &Arc<Inner>, client: &Client) -> anyhow::Result<()> {
    let resp = client.devices().await?;
    let own_id = client.device_id().map(|d| d.to_string());
    let user_id = client.user_id().map(ToOwned::to_owned);
    let mut out = Vec::new();
    for d in resp.devices {
        let verified = match &user_id {
            Some(u) => client
                .encryption()
                .get_device(u, &d.device_id)
                .await
                .ok()
                .flatten()
                .map(|x| x.is_verified())
                .unwrap_or(false),
            None => false,
        };
        out.push(DeviceInfo {
            is_current: own_id.as_deref() == Some(d.device_id.as_str()),
            device_id: d.device_id.to_string(),
            display_name: d.display_name,
            last_seen_ts: d.last_seen_ts.map(|t| u64::from(t.0)),
            last_seen_ip: d.last_seen_ip,
            is_verified: verified,
        });
    }
    out.sort_by(|a, b| {
        b.is_current
            .cmp(&a.is_current)
            .then(b.last_seen_ts.cmp(&a.last_seen_ts))
    });
    inner.emit(CoreEvent::Devices(out));
    Ok(())
}

fn password_auth(client: &Client, password: &str, session: Option<String>) -> uiaa::AuthData {
    let user = client.user_id().map(|u| u.to_string()).unwrap_or_default();
    let mut pw = uiaa::Password::new(
        uiaa::UserIdentifier::Matrix(uiaa::MatrixUserIdentifier::new(user)),
        password.to_owned(),
    );
    pw.session = session;
    uiaa::AuthData::Password(pw)
}

pub(crate) async fn delete_device(
    client: &Client,
    device_id: &str,
    password: Zeroizing<String>,
) -> anyhow::Result<()> {
    let ids: Vec<OwnedDeviceId> = vec![device_id.into()];
    if let Err(e) = client.delete_devices(&ids, None).await {
        if let Some(info) = e.as_uiaa_response() {
            client
                .delete_devices(
                    &ids,
                    Some(password_auth(client, &password, info.session.clone())),
                )
                .await?;
        } else {
            return Err(e.into());
        }
    }
    Ok(())
}

pub(crate) async fn reset_identity(
    inner: &Arc<Inner>,
    client: &Client,
    password: Zeroizing<String>,
) -> anyhow::Result<()> {
    if let Some(handle) = client.encryption().recovery().reset_identity().await? {
        match handle.auth_type() {
            CrossSigningResetAuthType::Uiaa(info) => {
                handle
                    .reset(password_auth(
                        client,
                        &password,
                        Some(info.session().to_owned()),
                    ))
                    .await?;
            }
            CrossSigningResetAuthType::OAuth(_) => {
                anyhow::bail!(t!(
                    "OAuth アカウントのアイデンティティリセットには未対応です",
                    "Identity reset is not supported for OAuth accounts"
                ));
            }
        }
    }
    drop(password);
    // 新しいアイデンティティ用のリカバリーキーを発行
    let key = client.encryption().recovery().enable().await?;
    inner.emit(CoreEvent::RecoveryKey(crate::service::RecoveryKeyDisplay(
        Arc::new(Zeroizing::new(key)),
    )));
    emit_status(inner, client).await;
    Ok(())
}

pub(crate) fn install_verification_handlers(inner: Arc<Inner>, client: &Client) {
    let inner_room = inner.clone();
    client.add_event_handler(
        move |ev: ToDeviceKeyVerificationRequestEvent, client: Client| {
            let inner = inner.clone();
            async move {
                let Some(req) = client
                    .encryption()
                    .get_verification_request(&ev.sender, &ev.content.transaction_id)
                    .await
                else {
                    return;
                };
                inner.emit(CoreEvent::Verification(VerificationView::Incoming {
                    flow_id: req.flow_id().to_string(),
                    user_id: ev.sender.to_string(),
                    device: Some(ev.content.from_device.to_string()),
                }));
                tokio::spawn(watch_request(inner.clone(), req));
            }
        },
    );
    // ユーザー同士の認証は DM ルーム内の m.key.verification.request で届く
    client.add_event_handler(move |ev: OriginalSyncRoomMessageEvent, client: Client| {
        let inner = inner_room.clone();
        async move {
            if !matches!(ev.content.msgtype, MessageType::VerificationRequest(_)) {
                return;
            }
            if Some(ev.sender.as_ref()) == client.user_id() {
                return;
            }
            let Some(req) = client
                .encryption()
                .get_verification_request(&ev.sender, ev.event_id.as_str())
                .await
            else {
                return;
            };
            inner.emit(CoreEvent::Verification(VerificationView::Incoming {
                flow_id: req.flow_id().to_string(),
                user_id: ev.sender.to_string(),
                device: None,
            }));
            tokio::spawn(watch_request(inner.clone(), req));
        }
    });
}

/// 相手ユーザーとの絵文字 SAS 認証を開始する（DM ルームにリクエストを送る）
pub(crate) async fn request_user_verification(
    inner: Arc<Inner>,
    client: Client,
    user_id: &str,
) -> anyhow::Result<()> {
    let uid: OwnedUserId = user_id.parse()?;
    if Some(uid.as_ref()) == client.user_id() {
        return request_self_verification(inner, client).await;
    }
    let identity = client
        .encryption()
        .get_user_identity(&uid)
        .await?
        .ok_or_else(|| {
            anyhow::anyhow!(t!(
                "相手のクロス署名アイデンティティが見つかりません",
                "The other user's cross-signing identity was not found"
            ))
        })?;
    // DM ルームへのリクエスト送信は SDK が行う。絵文字 SAS のみ対応
    let req = identity
        .request_verification_with_methods(vec![VerificationMethod::SasV1])
        .await?;
    inner.emit(CoreEvent::Verification(VerificationView::Requested {
        flow_id: req.flow_id().to_string(),
        user_id: Some(uid.to_string()),
    }));
    tokio::spawn(watch_request(inner, req));
    Ok(())
}

pub(crate) async fn request_self_verification(
    inner: Arc<Inner>,
    client: Client,
) -> anyhow::Result<()> {
    let user_id = client
        .user_id()
        .ok_or_else(|| anyhow::anyhow!(t!("未ログイン", "Not signed in")))?
        .to_owned();
    let identity = client
        .encryption()
        .get_user_identity(&user_id)
        .await?
        .ok_or_else(|| {
            anyhow::anyhow!(t!(
                "アカウントのクロス署名がまだ設定されていません",
                "Cross-signing is not set up for this account yet"
            ))
        })?;
    let req = identity.request_verification().await?;
    inner.emit(CoreEvent::Verification(VerificationView::Requested {
        flow_id: req.flow_id().to_string(),
        user_id: None,
    }));
    tokio::spawn(watch_request(inner, req));
    Ok(())
}

pub(crate) async fn accept_verification(
    inner: Arc<Inner>,
    client: Client,
    user_id: &str,
    flow_id: &str,
) -> anyhow::Result<()> {
    let uid: OwnedUserId = user_id.parse()?;
    let req = client
        .encryption()
        .get_verification_request(&uid, flow_id)
        .await
        .ok_or_else(|| {
            anyhow::anyhow!(t!(
                "認証リクエストが見つかりません",
                "Verification request not found"
            ))
        })?;
    req.accept().await?;
    let _ = inner;
    Ok(())
}

async fn watch_request(inner: Arc<Inner>, req: VerificationRequest) {
    let flow_id = req.flow_id().to_string();
    let mut changes = req.changes();
    while let Some(state) = changes.next().await {
        match state {
            VerificationRequestState::Ready { .. } => {
                inner.emit(CoreEvent::Verification(VerificationView::Ready {
                    flow_id: flow_id.clone(),
                }));
                // こちらから開始した場合は SAS を開始
                if req.we_started() {
                    match req.start_sas().await {
                        Ok(Some(sas)) => {
                            tokio::spawn(watch_sas(inner.clone(), sas, flow_id.clone()));
                        }
                        Ok(None) => {}
                        Err(e) => {
                            inner.error(tf!("SAS を開始できません: {e}", "Cannot start SAS: {e}"))
                        }
                    }
                }
            }
            VerificationRequestState::Transitioned { verification } => {
                if let Verification::SasV1(sas) = verification {
                    if !sas.we_started() {
                        let _ = sas.accept().await;
                    }
                    tokio::spawn(watch_sas(inner.clone(), sas, flow_id.clone()));
                }
                break;
            }
            VerificationRequestState::Done => {
                inner.emit(CoreEvent::Verification(VerificationView::Done {
                    flow_id: flow_id.clone(),
                }));
                break;
            }
            VerificationRequestState::Cancelled(info) => {
                inner.emit(CoreEvent::Verification(VerificationView::Cancelled {
                    flow_id: flow_id.clone(),
                    reason: info.reason().to_string(),
                }));
                break;
            }
            _ => {}
        }
    }
}

async fn watch_sas(inner: Arc<Inner>, sas: SasVerification, flow_id: String) {
    let mut changes = sas.changes();
    while let Some(state) = changes.next().await {
        match state {
            SasState::KeysExchanged { emojis, .. } => {
                if let Some(e) = emojis {
                    let emojis = e
                        .emojis
                        .iter()
                        .map(|x| SasEmoji {
                            symbol: x.symbol.to_string(),
                            description: x.description.to_string(),
                        })
                        .collect();
                    inner.emit(CoreEvent::Verification(VerificationView::Emojis {
                        flow_id: flow_id.clone(),
                        emojis,
                    }));
                } else {
                    // 絵文字非対応の相手はキャンセル（仕様上、絵文字認証のみ対応）
                    let _ = sas.cancel().await;
                }
            }
            SasState::Confirmed => {
                inner.emit(CoreEvent::Verification(VerificationView::WaitingForOther {
                    flow_id: flow_id.clone(),
                }));
            }
            SasState::Done { .. } => {
                inner.emit(CoreEvent::Verification(VerificationView::Done {
                    flow_id: flow_id.clone(),
                }));
                break;
            }
            SasState::Cancelled(info) => {
                inner.emit(CoreEvent::Verification(VerificationView::Cancelled {
                    flow_id: flow_id.clone(),
                    reason: info.reason().to_string(),
                }));
                break;
            }
            _ => {}
        }
    }
}

async fn find_sas(
    client: &Client,
    user_id: &str,
    flow_id: &str,
) -> anyhow::Result<SasVerification> {
    let uid: OwnedUserId = user_id.parse()?;
    match client.encryption().get_verification(&uid, flow_id).await {
        Some(Verification::SasV1(sas)) => Ok(sas),
        _ => anyhow::bail!(t!(
            "認証フローが見つかりません",
            "Verification flow not found"
        )),
    }
}

pub(crate) async fn confirm_sas(
    _inner: &Arc<Inner>,
    client: &Client,
    user_id: &str,
    flow_id: &str,
    matches: bool,
) -> anyhow::Result<()> {
    let sas = find_sas(client, user_id, flow_id).await?;
    if matches {
        sas.confirm().await?;
    } else {
        sas.mismatch().await?;
    }
    Ok(())
}

pub(crate) async fn cancel_verification(
    client: &Client,
    user_id: &str,
    flow_id: &str,
) -> anyhow::Result<()> {
    let uid: OwnedUserId = user_id.parse()?;
    if let Some(v) = client.encryption().get_verification(&uid, flow_id).await {
        if let Verification::SasV1(sas) = v {
            sas.cancel().await?;
        }
    } else if let Some(req) = client
        .encryption()
        .get_verification_request(&uid, flow_id)
        .await
    {
        req.cancel().await?;
    }
    Ok(())
}
