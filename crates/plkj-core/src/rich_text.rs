//! メッセージ本文をUIで描画しやすい形（ブロック + スパン）に変換する。
//!
//! HTML は必ず [`crate::security::sanitize_html`] を通してから簡易パーサで解釈する。
//! 外部リソース（画像など）はこの段階で既に取り除かれている。

use std::sync::LazyLock;

use regex::Regex;

use crate::security::{safe_link, sanitize_html};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpanStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
    /// 安全なスキームと確認済みのリンク先
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Code { language: Option<String> },
    Quote,
    ListItem { ordered: Option<u32>, depth: u8 },
    Heading(u8),
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RichText {
    pub blocks: Vec<Block>,
}

static URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:https?://|mailto:|matrix:)[^\s<>"']+[^\s<>"'.,;:!?)\]]"#).unwrap()
});

/// プレーンテキスト中のURLを抽出する（リンクプレビュー用）。安全なスキームのみ。
pub fn extract_urls(text: &str) -> Vec<String> {
    URL_RE
        .find_iter(text)
        .filter_map(|m| safe_link(m.as_str()).map(|u| u.to_string()))
        .collect()
}

impl RichText {
    pub fn plain(text: &str) -> Self {
        let mut blocks = Vec::new();
        for line in text.split('\n') {
            blocks.push(Block {
                kind: BlockKind::Paragraph,
                spans: linkify(line, &SpanStyle::default()),
            });
        }
        if blocks.is_empty() {
            blocks.push(Block {
                kind: BlockKind::Paragraph,
                spans: vec![],
            });
        }
        RichText { blocks }
    }

    /// `formatted_body` を受け取り、サニタイズしてからパースする。
    pub fn from_html(html: &str) -> Self {
        let clean = sanitize_html(html);
        HtmlParser::default().parse(&clean)
    }

    pub fn to_plain_string(&self) -> String {
        self.blocks
            .iter()
            .map(|b| b.spans.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn linkify(text: &str, style: &SpanStyle) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut last = 0;
    for m in URL_RE.find_iter(text) {
        if m.start() > last {
            spans.push(Span {
                text: text[last..m.start()].to_string(),
                style: style.clone(),
                link: None,
            });
        }
        let link = safe_link(m.as_str()).map(|u| u.to_string());
        spans.push(Span {
            text: m.as_str().to_string(),
            style: style.clone(),
            link,
        });
        last = m.end();
    }
    if last < text.len() {
        spans.push(Span {
            text: text[last..].to_string(),
            style: style.clone(),
            link: None,
        });
    }
    spans
}

pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let head_len = rest
            .char_indices()
            .take_while(|(i, _)| *i < 12)
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        if let Some(end) = rest[..head_len].find(';') {
            let ent = &rest[1..end];
            let decoded = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = decoded {
                out.push(c);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

#[derive(Default)]
struct HtmlParser {
    blocks: Vec<Block>,
    current: Vec<Span>,
    kind_stack: Vec<BlockKind>,
    list_stack: Vec<Option<u32>>,
    bold: u32,
    italic: u32,
    underline: u32,
    strike: u32,
    code: u32,
    pre: u32,
    link: Vec<Option<String>>,
}

impl HtmlParser {
    fn style(&self) -> SpanStyle {
        SpanStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            underline: self.underline > 0,
            strike: self.strike > 0,
            code: self.code > 0 || self.pre > 0,
        }
    }

    fn current_kind(&self) -> BlockKind {
        self.kind_stack
            .last()
            .cloned()
            .unwrap_or(BlockKind::Paragraph)
    }

    fn flush(&mut self) {
        let spans = std::mem::take(&mut self.current);
        let has_text = spans.iter().any(|s| !s.text.trim().is_empty());
        if has_text {
            self.blocks.push(Block {
                kind: self.current_kind(),
                spans,
            });
        }
    }

    fn push_text(&mut self, raw: &str) {
        let text = decode_entities(raw);
        let text = if self.pre > 0 {
            text
        } else {
            collapse_ws(&text)
        };
        if text.is_empty() {
            return;
        }
        let style = self.style();
        if let Some(Some(href)) = self.link.last() {
            self.current.push(Span {
                text,
                style,
                link: Some(href.clone()),
            });
        } else if self.pre > 0 {
            // コードブロックは1つのブロックにまとめる（末尾の改行は落とす）
            self.current.push(Span {
                text: text.trim_end_matches('\n').to_string(),
                style,
                link: None,
            });
        } else {
            let spans = linkify(&text, &style);
            self.current.extend(spans);
        }
    }

    fn parse(mut self, html: &str) -> RichText {
        let mut rest = html;
        while !rest.is_empty() {
            if let Some(lt) = rest.find('<') {
                if lt > 0 {
                    self.push_text(&rest[..lt]);
                }
                rest = &rest[lt..];
                let Some(gt) = rest.find('>') else {
                    self.push_text(rest);
                    break;
                };
                let tag = &rest[1..gt];
                rest = &rest[gt + 1..];
                self.handle_tag(tag);
            } else {
                self.push_text(rest);
                break;
            }
        }
        self.flush();
        if self.blocks.is_empty() {
            self.blocks.push(Block {
                kind: BlockKind::Paragraph,
                spans: vec![],
            });
        }
        RichText {
            blocks: self.blocks,
        }
    }

    fn handle_tag(&mut self, tag: &str) {
        let closing = tag.starts_with('/');
        let body = tag.trim_start_matches('/').trim_end_matches('/').trim();
        let (name, attrs) = match body.find(char::is_whitespace) {
            Some(i) => (&body[..i], &body[i..]),
            None => (body, ""),
        };
        let name = name.to_ascii_lowercase();
        let delta: i32 = if closing { -1 } else { 1 };
        let bump = |v: &mut u32| {
            *v = (*v as i32 + delta).max(0) as u32;
        };
        match name.as_str() {
            "b" | "strong" => bump(&mut self.bold),
            "i" | "em" => bump(&mut self.italic),
            "u" => bump(&mut self.underline),
            "del" | "s" | "strike" => bump(&mut self.strike),
            "code" => {
                if !closing && self.pre > 0 {
                    if let Some(lang) = attr_value(attrs, "class").and_then(|c| {
                        c.split_whitespace().find_map(|w| {
                            w.strip_prefix("language-")
                                .filter(|l| {
                                    !l.is_empty()
                                        && l.chars()
                                            .all(|ch| ch.is_ascii_alphanumeric() || "+#-".contains(ch))
                                })
                                .map(|l| l.to_ascii_lowercase())
                        })
                    }) {
                        if let Some(BlockKind::Code { language }) = self.kind_stack.last_mut() {
                            *language = Some(lang);
                        }
                    }
                }
                bump(&mut self.code)
            }
            "a" => {
                if closing {
                    self.link.pop();
                } else {
                    let href = attr_value(attrs, "href")
                        .and_then(|h| safe_link(&decode_entities(&h)).map(|u| u.to_string()));
                    self.link.push(href);
                }
            }
            "br" => {
                let kind = self.current_kind();
                let spans = std::mem::take(&mut self.current);
                self.blocks.push(Block { kind, spans });
            }
            "hr" => {
                self.flush();
                self.blocks.push(Block {
                    kind: BlockKind::Rule,
                    spans: vec![],
                });
            }
            "p" | "div" | "details" | "summary" => self.flush(),
            "pre" => {
                self.flush();
                if closing {
                    self.kind_stack.pop();
                } else {
                    self.kind_stack.push(BlockKind::Code { language: None });
                }
                bump(&mut self.pre);
            }
            "blockquote" => {
                self.flush();
                if closing {
                    self.kind_stack.pop();
                } else {
                    self.kind_stack.push(BlockKind::Quote);
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                if closing {
                    self.kind_stack.pop();
                    self.bold = self.bold.saturating_sub(1);
                } else {
                    self.kind_stack
                        .push(BlockKind::Heading(name[1..].parse().unwrap_or(1)));
                    self.bold += 1;
                }
            }
            "ul" | "ol" => {
                self.flush();
                if closing {
                    self.list_stack.pop();
                } else if name == "ol" {
                    let start = attr_value(attrs, "start")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(1);
                    self.list_stack.push(Some(start));
                } else {
                    self.list_stack.push(None);
                }
            }
            "li" => {
                self.flush();
                if closing {
                    self.kind_stack.pop();
                    if let Some(Some(n)) = self.list_stack.last_mut() {
                        *n += 1;
                    }
                } else {
                    let ordered = self.list_stack.last().copied().flatten();
                    let depth = self.list_stack.len().saturating_sub(1) as u8;
                    self.kind_stack.push(BlockKind::ListItem { ordered, depth });
                }
            }
            "tr" => self.flush(),
            "td" | "th" if !closing => self.push_text(" "),
            _ => {}
        }
    }
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for c in s.chars() {
        if c == '\n' || c == '\r' || c == '\t' || c == ' ' {
            if !prev_ws {
                out.push(' ');
            }
            prev_ws = true;
        } else {
            out.push(c);
            prev_ws = false;
        }
    }
    out
}

fn attr_value(attrs: &str, key: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let needle = format!("{key}=");
    let idx = lower.find(&needle)? + needle.len();
    let rest = &attrs[idx..];
    let quote = rest.chars().next()?;
    if quote == '"' || quote == '\'' {
        let end = rest[1..].find(quote)?;
        Some(rest[1..1 + end].to_string())
    } else {
        Some(rest.split_whitespace().next()?.to_string())
    }
}

/// コードブロックのシンタックスハイライト用トークン種別
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeToken {
    Plain,
    Keyword,
    Type,
    Function,
    Variable,
    String,
    Number,
    Comment,
}

const KEYWORDS: &[&str] = &[
    // Java / C# / Kotlin / Swift / C / C++
    "abstract", "assert", "async", "await", "base", "bool", "boolean", "break", "byte",
    "case", "catch", "char", "class", "const", "continue", "default", "delegate", "do",
    "double", "else", "enum", "event", "extends", "extern", "false", "final", "finally",
    "float", "for", "foreach", "fun", "func", "goto", "guard", "if", "implements", "import",
    "in", "instanceof", "int", "interface", "internal", "is", "let", "long", "mut", "namespace",
    "native", "new", "null", "object", "operator", "out", "override", "package", "params",
    "private", "protected", "public", "readonly", "record", "ref", "return", "sealed", "short",
    "signed", "sizeof", "static", "string", "struct", "super", "switch", "synchronized", "this",
    "throw", "throws", "transient", "true", "try", "type", "typedef", "typeof", "uint", "ulong",
    "union", "unsafe", "unsigned", "using", "val", "var", "virtual", "void", "volatile", "when",
    "while", "yield",
    // JS / TS
    "delete", "export", "from", "function", "get", "keyof", "of", "set", "undefined",
    // Rust
    "as", "crate", "dyn", "fn", "impl", "loop", "match", "mod", "move", "pub", "self", "Self",
    "trait", "where",
    // Python / Ruby / Go / shell
    "and", "chan", "def", "defer", "elif", "end", "except", "fi", "go", "lambda", "nil", "None",
    "not", "or", "pass", "print", "raise", "range", "select", "then", "True", "False", "with",
];

/// コードを行ごとにトークン分割する（簡易ハイライタ）。
pub fn highlight_code(code: &str, language: Option<&str>) -> Vec<Vec<(String, CodeToken)>> {
    let hash_comment = matches!(
        language,
        Some("python" | "py" | "ruby" | "rb" | "sh" | "bash" | "zsh" | "yaml" | "yml" | "toml" | "perl")
    );
    let mut lines = Vec::new();
    let mut in_block_comment = false;
    for line in code.lines() {
        let chars: Vec<char> = line.chars().collect();
        let mut tokens: Vec<(String, CodeToken)> = Vec::new();
        let mut i = 0;
        let push = |tokens: &mut Vec<(String, CodeToken)>, s: String, k: CodeToken| {
            if s.is_empty() {
                return;
            }
            if let Some((last, lk)) = tokens.last_mut() {
                if *lk == k {
                    last.push_str(&s);
                    return;
                }
            }
            tokens.push((s, k));
        };
        while i < chars.len() {
            let c = chars[i];
            if in_block_comment {
                let start = i;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                if i <= chars.len() && chars.get(i - 2) == Some(&'*') {
                    in_block_comment = false;
                }
                push(&mut tokens, chars[start..i].iter().collect(), CodeToken::Comment);
                continue;
            }
            if (c == '/' && chars.get(i + 1) == Some(&'/')) || (c == '#' && hash_comment) {
                push(&mut tokens, chars[i..].iter().collect(), CodeToken::Comment);
                break;
            }
            if c == '/' && chars.get(i + 1) == Some(&'*') {
                in_block_comment = true;
                continue;
            }
            if c == '"' || c == '\'' || c == '`' {
                let start = i;
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(chars.len());
                push(&mut tokens, chars[start..i].iter().collect(), CodeToken::String);
                continue;
            }
            if c.is_ascii_digit() {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_')
                {
                    i += 1;
                }
                push(&mut tokens, chars[start..i].iter().collect(), CodeToken::Number);
                continue;
            }
            if c.is_alphabetic() || c == '_' || c == '$' {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let mut j = i;
                while j < chars.len() && chars[j] == ' ' {
                    j += 1;
                }
                let kind = if KEYWORDS.contains(&word.as_str()) {
                    CodeToken::Keyword
                } else if word.chars().next().is_some_and(|f| f.is_uppercase()) {
                    CodeToken::Type
                } else if chars.get(j) == Some(&'(') {
                    CodeToken::Function
                } else {
                    CodeToken::Variable
                };
                push(&mut tokens, word, kind);
                continue;
            }
            push(&mut tokens, c.to_string(), CodeToken::Plain);
            i += 1;
        }
        lines.push(tokens);
    }
    if lines.is_empty() {
        lines.push(vec![]);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_formatting() {
        let rt = RichText::from_html("<p>Hello <b>world</b> &amp; <code>x</code></p>");
        assert_eq!(rt.blocks.len(), 1);
        let spans = &rt.blocks[0].spans;
        assert_eq!(spans[0].text, "Hello ");
        assert!(spans[1].style.bold);
        assert_eq!(spans[1].text, "world");
        assert_eq!(spans[2].text, " & ");
        assert!(spans[3].style.code);
    }

    #[test]
    fn rejects_unsafe_links() {
        let rt = RichText::from_html(
            r#"<a href="javascript:alert(1)">bad</a> <a href="https://ok.example/">good</a>"#,
        );
        let spans = &rt.blocks[0].spans;
        assert!(
            spans
                .iter()
                .find(|s| s.text == "bad")
                .unwrap()
                .link
                .is_none()
        );
        assert_eq!(
            spans
                .iter()
                .find(|s| s.text == "good")
                .unwrap()
                .link
                .as_deref(),
            Some("https://ok.example/")
        );
    }

    #[test]
    fn highlight_dollar_terminates() {
        let lines = highlight_code("$x = $; echo $HOME", Some("sh"));
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn code_block_lines() {
        let rt = RichText::from_html("<pre><code>a\nb</code></pre>");
        assert_eq!(rt.blocks.len(), 1); // 1つのコードブロックにまとまる
        assert!(rt
            .blocks
            .iter()
            .all(|b| matches!(b.kind, BlockKind::Code { .. })));
        let rt = RichText::from_html(
            "<pre><code class=\"language-java\">class A {}</code></pre>",
        );
        assert_eq!(
            rt.blocks[0].kind,
            BlockKind::Code {
                language: Some("java".into())
            }
        );
    }

    #[test]
    fn lists() {
        let rt = RichText::from_html("<ol><li>one</li><li>two</li></ol>");
        assert_eq!(
            rt.blocks[0].kind,
            BlockKind::ListItem {
                ordered: Some(1),
                depth: 0
            }
        );
        assert_eq!(
            rt.blocks[1].kind,
            BlockKind::ListItem {
                ordered: Some(2),
                depth: 0
            }
        );
    }

    #[test]
    fn plain_linkify_and_extract() {
        let rt = RichText::plain("see https://example.org/x. ok");
        assert_eq!(
            rt.blocks[0].spans[1].link.as_deref(),
            Some("https://example.org/x")
        );
        assert_eq!(
            extract_urls("a https://a.example b javascript:x"),
            vec!["https://a.example/".to_string()]
        );
    }

    #[test]
    fn entities() {
        assert_eq!(
            decode_entities("&lt;a&gt; &#x41;&#66; &unknown; &"),
            "<a> AB &unknown; &"
        );
    }

    #[test]
    fn plain_string_uses_link_text() {
        let r = RichText::from_html("see <a href=\"https://duck.ai\">Duck.ai</a> <b>now</b>");
        assert_eq!(r.to_plain_string(), "see Duck.ai now");
    }
}
