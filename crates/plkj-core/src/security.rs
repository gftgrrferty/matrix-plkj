//! セキュリティ関連のヘルパー。
//!
//! - リンクは安全なスキームだけ許可する
//! - HTMLメッセージは許可リストでサニタイズし、外部リソース（img等）は自動読み込みしない
//! - トークン・鍵・本文をログに出さないための `Redacted` ラッパー

use std::fmt;

use url::Url;

/// クリックで開いてよいスキーム。`javascript:` `file:` `data:` などは拒否する。
pub const SAFE_LINK_SCHEMES: &[&str] = &["https", "http", "mailto", "matrix"];

/// リンクを開いてよいか判定する。許可されたスキームの正規化済みURLを返す。
pub fn safe_link(raw: &str) -> Option<Url> {
    let trimmed = raw.trim();
    // 制御文字や空白を含むURLは偽装に使われるため拒否
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    let url = Url::parse(trimmed).ok()?;
    if !SAFE_LINK_SCHEMES.contains(&url.scheme()) {
        return None;
    }
    if matches!(url.scheme(), "http" | "https") && url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    Some(url)
}

/// Matrixの `formatted_body` (org.matrix.custom.html) をサニタイズする。
///
/// 許可するのは書式系のタグだけ。`img` / `video` / `audio` / `iframe` / `link` / `style`
/// などは外部リソースの自動読み込みにつながるので削除する。
/// `a href` は安全なスキームのみ残し、`rel="noopener noreferrer"` を付与する。
pub fn sanitize_html(html: &str) -> String {
    use std::collections::HashSet;

    let tags: HashSet<&str> = [
        "b",
        "strong",
        "i",
        "em",
        "u",
        "del",
        "s",
        "strike",
        "code",
        "pre",
        "blockquote",
        "p",
        "br",
        "ul",
        "ol",
        "li",
        "a",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "span",
        "sup",
        "sub",
        "hr",
        "table",
        "thead",
        "tbody",
        "tr",
        "th",
        "td",
        "details",
        "summary",
        "font",
        "div",
    ]
    .into_iter()
    .collect();

    let mut builder = ammonia::Builder::default();
    builder
        .tags(tags)
        .clean_content_tags(["script", "style", "mx-reply"].into_iter().collect())
        .url_schemes(SAFE_LINK_SCHEMES.iter().copied().collect())
        .link_rel(Some("noopener noreferrer nofollow"))
        .generic_attributes(HashSet::new())
        .tag_attributes(
            [
                ("a", ["href"].into_iter().collect()),
                ("ol", ["start"].into_iter().collect()),
                // コードブロックの言語指定（class="language-java"）用。値はパーサ側で検証する
                ("code", ["class"].into_iter().collect()),
            ]
            .into_iter()
            .collect(),
        )
        .url_relative(ammonia::UrlRelative::Deny)
        .strip_comments(true);
    builder.clean(html).to_string()
}

/// ログやDebug出力で中身を出さないためのラッパー。
#[derive(Clone, PartialEq, Eq)]
pub struct Redacted<T>(pub T);

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// tracing のフィルタ既定値。matrix-sdk の詳細ログはイベント本文や鍵に近い情報を含みうるため
/// `warn` 以上に抑える。
pub const DEFAULT_LOG_FILTER: &str = "warn,plkj=info,plkj_core=info,plkj_call=info,matrix_sdk=warn,matrix_sdk::http_client=off,matrix_sdk_crypto=warn,matrix_sdk_ui=warn,livekit=warn,libwebrtc=warn";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_schemes() {
        assert!(safe_link("https://example.org/a").is_some());
        assert!(safe_link("http://example.org").is_some());
        assert!(safe_link("mailto:a@example.org").is_some());
        assert!(safe_link("matrix:r/room:example.org").is_some());
        assert!(safe_link("javascript:alert(1)").is_none());
        assert!(safe_link("JaVaScRiPt:alert(1)").is_none());
        assert!(safe_link("file:///etc/passwd").is_none());
        assert!(safe_link("data:text/html,hi").is_none());
        assert!(safe_link("vbscript:x").is_none());
        assert!(safe_link("https://exa\u{0}mple.org").is_none());
        assert!(safe_link("").is_none());
        assert!(safe_link("relative/path").is_none());
    }

    #[test]
    fn sanitize_strips_external_resources() {
        let out = sanitize_html(
            r#"<p>hi <img src="https://tracker.example/p.gif"> <b>bold</b><script>alert(1)</script><iframe src="https://x"></iframe><style>*{}</style></p>"#,
        );
        assert!(!out.contains("img"));
        assert!(!out.contains("tracker"));
        assert!(!out.contains("script"));
        assert!(!out.contains("alert"));
        assert!(!out.contains("iframe"));
        assert!(!out.contains("style"));
        assert!(out.contains("<b>bold</b>"));
    }

    #[test]
    fn sanitize_links() {
        let out = sanitize_html(
            r#"<a href="javascript:alert(1)">x</a><a href="https://ok.example">y</a>"#,
        );
        assert!(!out.contains("javascript"));
        assert!(out.contains(r#"href="https://ok.example""#));
        assert!(out.contains("noopener"));
    }

    #[test]
    fn sanitize_removes_reply_fallback_and_attrs() {
        let out = sanitize_html(
            r#"<mx-reply><blockquote>quoted</blockquote></mx-reply><span style="background:url(https://x)" onclick="x()">t</span>"#,
        );
        assert!(!out.contains("quoted"));
        assert!(!out.contains("style"));
        assert!(!out.contains("onclick"));
        assert!(out.contains('t'));
    }

    #[test]
    fn redacted_hides_value() {
        let r = Redacted("syt_secret_token");
        assert_eq!(format!("{r:?}"), "[REDACTED]");
        assert_eq!(format!("{r}"), "[REDACTED]");
    }
}
