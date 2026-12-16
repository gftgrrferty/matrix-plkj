//! アプリ設定（秘密情報は含まない）。設定ディレクトリの `settings.toml` に保存する。

use plkj_i18n::t;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Dark,
    Light,
    #[default]
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageLayout {
    #[default]
    Modern,
    Bubble,
    Irc,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl ImageSize {
    pub fn max_px(self) -> f32 {
        match self {
            ImageSize::Small => 240.0,
            ImageSize::Medium => 360.0,
            ImageSize::Large => 520.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeFormat {
    H12,
    #[default]
    H24,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomSort {
    #[default]
    Recent,
    Name,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Japanese,
    English,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomNotifyMode {
    /// アカウント全体の設定に従う
    #[default]
    Default,
    All,
    MentionsOnly,
    Mute,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: ThemeMode,
    /// 基本フォントサイズ(px)
    pub font_size: f32,
    pub layout: MessageLayout,
    pub image_size: ImageSize,
    pub time_format: TimeFormat,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            font_size: 14.0,
            layout: MessageLayout::Modern,
            image_size: ImageSize::Medium,
            time_format: TimeFormat::H24,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    pub desktop: bool,
    pub show_body: bool,
    pub sound: bool,
    pub mentions_only: bool,
    pub keywords: Vec<String>,
    /// room_id -> mode
    pub per_room: BTreeMap<String, RoomNotifyMode>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            desktop: true,
            // 既定では通知に本文を出さない（画面共有中などの覗き見対策）
            show_body: false,
            sound: true,
            mentions_only: false,
            keywords: Vec::new(),
            per_room: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PreferenceSettings {
    pub send_read_receipts: bool,
    pub send_typing: bool,
    pub ctrl_enter_to_send: bool,
    pub markdown: bool,
    pub emoji_suggestions: bool,
    pub link_previews: bool,
    pub autoplay_media: bool,
    pub show_join_leave: bool,
    pub show_read_receipts: bool,
}

impl Default for PreferenceSettings {
    fn default() -> Self {
        Self {
            send_read_receipts: true,
            send_typing: true,
            ctrl_enter_to_send: false,
            markdown: true,
            emoji_suggestions: true,
            // リンクプレビューはホームサーバー経由で取得する（クライアントから直接は取得しない）
            link_previews: true,
            autoplay_media: false,
            show_join_leave: true,
            show_read_receipts: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarSettings {
    pub sort: RoomSort,
    pub show_preview: bool,
    pub show_unread_badge: bool,
}

impl Default for SidebarSettings {
    fn default() -> Self {
        Self {
            sort: RoomSort::Recent,
            show_preview: true,
            show_unread_badge: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaSettings {
    pub microphone: Option<String>,
    pub speaker: Option<String>,
    pub camera: Option<String>,
    pub noise_suppression: bool,
    pub echo_cancellation: bool,
}

impl Default for MediaSettings {
    fn default() -> Self {
        Self {
            microphone: None,
            speaker: None,
            camera: None,
            noise_suppression: true,
            echo_cancellation: true,
        }
    }
}

/// グローバルキーバインドの割り当て。値は "ctrl+shift+m" 形式。`None` は未割当。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeySettings {
    pub enabled: bool,
    pub bindings: BTreeMap<String, Option<String>>,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            bindings: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Language,
    pub appearance: AppearanceSettings,
    pub notifications: NotificationSettings,
    pub preferences: PreferenceSettings,
    pub sidebar: SidebarSettings,
    pub media: MediaSettings,
    pub hotkeys: HotkeySettings,
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                tracing::warn!("settings.toml の読み込みに失敗したので既定値を使います: {e}");
                Settings::default()
            }),
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let s = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, s)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn room_notify_mode(&self, room_id: &str) -> RoomNotifyMode {
        self.notifications
            .per_room
            .get(room_id)
            .copied()
            .unwrap_or_default()
    }
}

/// アプリのデータ/設定ディレクトリ
#[derive(Clone, Debug)]
pub struct AppDirs {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl AppDirs {
    pub fn new() -> anyhow::Result<Self> {
        let dirs = directories::ProjectDirs::from("dev", "plkj", "plkj").ok_or_else(|| {
            anyhow::anyhow!(t!(
                "ホームディレクトリが見つかりません",
                "Home directory not found"
            ))
        })?;
        Ok(Self {
            config: dirs.config_dir().to_path_buf(),
            data: dirs.data_dir().to_path_buf(),
            cache: dirs.cache_dir().to_path_buf(),
        })
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.toml")
    }

    /// アカウントごとの暗号化ストアの場所
    pub fn store_dir(&self, account_key: &str) -> PathBuf {
        self.data.join("stores").join(account_key)
    }

    pub fn accounts_file(&self) -> PathBuf {
        self.config.join("accounts.toml")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("plkj-test-{}", rand::random::<u64>()));
        let path = dir.join("settings.toml");
        let mut s = Settings::default();
        s.appearance.theme = ThemeMode::Dark;
        s.notifications.keywords.push("rust".into());
        s.notifications
            .per_room
            .insert("!a:b".into(), RoomNotifyMode::Mute);
        s.hotkeys
            .bindings
            .insert("toggle_mute".into(), Some("ctrl+shift+m".into()));
        s.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded, s);
        assert_eq!(loaded.room_notify_mode("!a:b"), RoomNotifyMode::Mute);
        assert_eq!(loaded.room_notify_mode("!x:b"), RoomNotifyMode::Default);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn partial_file_uses_defaults() {
        let s: Settings = toml::from_str("[appearance]\ntheme = \"light\"\n").unwrap();
        assert_eq!(s.appearance.theme, ThemeMode::Light);
        assert!(s.preferences.send_read_receipts);
        assert!(!s.notifications.show_body);
    }
}
