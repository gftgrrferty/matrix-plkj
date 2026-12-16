//! 表示言語の切り替え。
//!
//! 文言は呼び出し側に日本語と英語を並べて書く（`t!("日本語", "English")`）。
//! どちらもコンパイル時に確定するので、書式の差し込み（`{name}` など）の食い違いはビルドで検出される。
//! 言語は実行中に切り替えられ、次の描画から反映される。

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// 表示言語を英語にするかどうか
pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

/// 現在の表示言語が英語か
pub fn is_en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// 固定の文言: `t!("日本語", "English")` → `&'static str`
#[macro_export]
macro_rules! t {
    ($ja:literal, $en:literal) => {
        if $crate::is_en() { $en } else { $ja }
    };
}

/// 書式付きの文言: `tf!("{name} が参加しました", "{name} joined")` → `String`
#[macro_export]
macro_rules! tf {
    ($ja:literal, $en:literal $($rest:tt)*) => {
        if $crate::is_en() { ::std::format!($en $($rest)*) } else { ::std::format!($ja $($rest)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_language() {
        let name = "alice";
        set_english(false);
        assert_eq!(t!("送信", "Send"), "送信");
        assert_eq!(
            tf!("{name} が参加しました", "{name} joined"),
            "alice が参加しました"
        );
        set_english(true);
        assert_eq!(t!("送信", "Send"), "Send");
        assert_eq!(
            tf!("{name} が参加しました", "{name} joined"),
            "alice joined"
        );
        set_english(false);
    }
}
