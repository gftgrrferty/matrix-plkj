//! リンクプレビュー。ホームサーバーの preview_url API を使い、クライアントから外部サイトへ直接アクセスしない。

use matrix_sdk::{Client, ruma::api::client::authenticated_media::get_media_preview};

use crate::{model::LinkPreview, security::safe_link};

pub async fn fetch(client: &Client, url: &str) -> Option<LinkPreview> {
    let url = safe_link(url)?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let req = get_media_preview::v1::Request::new(url.to_string());
    let resp = client.send(req).await.ok()?;
    let data: serde_json::Value = serde_json::from_str(resp.data?.get()).ok()?;
    let get = |k: &str| {
        data.get(k)
            .and_then(|v| v.as_str())
            .map(|s| s.chars().take(300).collect::<String>())
    };
    let title = get("og:title");
    let description = get("og:description");
    if title.is_none() && description.is_none() {
        return None;
    }
    Some(LinkPreview {
        url: url.to_string(),
        title,
        description,
        site_name: get("og:site_name"),
    })
}
