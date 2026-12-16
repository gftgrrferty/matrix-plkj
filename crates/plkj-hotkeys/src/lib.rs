//! グローバルキーバインド。
//!
//! - 切替系は OS のホットキー登録 API（global-hotkey: RegisterHotKey / Carbon / XGrabKey）を使う。
//!   登録した組み合わせだけがアプリに届く。
//! - プッシュトゥトーク/プッシュトゥミュートも「登録した1キー」の押下/解放イベントだけを見る。
//!   キー入力の記録・保存・送信はしない。全キー入力の監視（キーロガー的なフック）は行わない。

use plkj_i18n::t;
use std::{collections::BTreeMap, str::FromStr};

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    ToggleMute,
    ToggleDeafen,
    PushToTalk,
    PushToMute,
    ToggleCamera,
    ToggleScreenShare,
    JoinLeaveCall,
    ToggleWindow,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 8] = [
        HotkeyAction::ToggleMute,
        HotkeyAction::ToggleDeafen,
        HotkeyAction::PushToTalk,
        HotkeyAction::PushToMute,
        HotkeyAction::ToggleCamera,
        HotkeyAction::ToggleScreenShare,
        HotkeyAction::JoinLeaveCall,
        HotkeyAction::ToggleWindow,
    ];

    pub fn key(self) -> &'static str {
        match self {
            HotkeyAction::ToggleMute => "toggle_mute",
            HotkeyAction::ToggleDeafen => "toggle_deafen",
            HotkeyAction::PushToTalk => "push_to_talk",
            HotkeyAction::PushToMute => "push_to_mute",
            HotkeyAction::ToggleCamera => "toggle_camera",
            HotkeyAction::ToggleScreenShare => "toggle_screen_share",
            HotkeyAction::JoinLeaveCall => "join_leave_call",
            HotkeyAction::ToggleWindow => "toggle_window",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == s)
    }

    pub fn label_ja(self) -> &'static str {
        match self {
            HotkeyAction::ToggleMute => t!("マイクミュート切り替え", "Toggle microphone mute"),
            HotkeyAction::ToggleDeafen => t!(
                "スピーカーミュート（deafen）切り替え",
                "Toggle speaker mute (deafen)"
            ),
            HotkeyAction::PushToTalk => t!("プッシュトゥトーク", "Push to talk"),
            HotkeyAction::PushToMute => t!("プッシュトゥミュート", "Push to mute"),
            HotkeyAction::ToggleCamera => t!("カメラ切り替え", "Toggle camera"),
            HotkeyAction::ToggleScreenShare => t!("画面共有切り替え", "Toggle screen sharing"),
            HotkeyAction::JoinLeaveCall => t!("通話参加／退出", "Join / leave call"),
            HotkeyAction::ToggleWindow => t!("ウィンドウ表示／非表示", "Show / hide window"),
        }
    }

    /// 押している間だけ有効なアクション
    pub fn is_hold(self) -> bool {
        matches!(self, HotkeyAction::PushToTalk | HotkeyAction::PushToMute)
    }

    /// 初期値。PTT/PTM は誤爆防止のため未割り当て。
    pub fn default_binding(self) -> Option<&'static str> {
        match self {
            HotkeyAction::ToggleMute => Some("ctrl+shift+KeyM"),
            HotkeyAction::ToggleDeafen => Some("ctrl+shift+KeyD"),
            HotkeyAction::ToggleCamera => Some("ctrl+shift+KeyV"),
            HotkeyAction::ToggleScreenShare => Some("ctrl+shift+KeyS"),
            HotkeyAction::JoinLeaveCall => Some("ctrl+shift+KeyJ"),
            HotkeyAction::ToggleWindow => Some("ctrl+shift+KeyK"),
            HotkeyAction::PushToTalk | HotkeyAction::PushToMute => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HotkeyError {
    #[error("{}", plkj_i18n::tf!("キーの組み合わせを解釈できません: {0}", "Cannot parse the key combination: {0}", .0))]
    Parse(String),
    #[error("{}", plkj_i18n::tf!("{0} と {1} が同じキーに割り当てられています", "{0} and {1} are assigned to the same keys", .0, .1))]
    Conflict(&'static str, &'static str),
    #[error("{}", plkj_i18n::tf!("OS にホットキーを登録できません（他のアプリが使用中の可能性があります）: {0}", "Cannot register the hotkey with the OS (another app may be using it): {0}", .0))]
    Register(String),
    #[error("{}", plkj_i18n::tf!("このプラットフォームではグローバルキーバインドを利用できません: {0}", "Global key bindings are not available on this platform: {0}", .0))]
    Unsupported(String),
}

/// 正規化した表記に変換して検証する（例: "Ctrl+Shift+M" → "shift+control+KeyM"）
pub fn normalize(binding: &str) -> Result<String, HotkeyError> {
    let hk = parse(binding)?;
    Ok(hk.into_string())
}

pub fn parse(binding: &str) -> Result<HotKey, HotkeyError> {
    let fixed: Vec<String> = binding
        .split('+')
        .map(|p| {
            let p = p.trim();
            // "m" → "KeyM", "1" → "Digit1" に補完
            if p.len() == 1 {
                let c = p.chars().next().unwrap();
                if c.is_ascii_alphabetic() {
                    return format!("Key{}", c.to_ascii_uppercase());
                }
                if c.is_ascii_digit() {
                    return format!("Digit{c}");
                }
            }
            p.to_string()
        })
        .collect();
    HotKey::from_str(&fixed.join("+")).map_err(|e| HotkeyError::Parse(format!("{binding}: {e}")))
}

/// 割り当て一覧（未設定はデフォルト）を作り、競合を検出する
pub fn resolve_bindings(
    configured: &BTreeMap<String, Option<String>>,
) -> Result<BTreeMap<HotkeyAction, HotKey>, HotkeyError> {
    let mut out: BTreeMap<HotkeyAction, HotKey> = BTreeMap::new();
    for action in HotkeyAction::ALL {
        let binding = match configured.get(action.key()) {
            Some(Some(b)) => Some(b.clone()),
            Some(None) => None, // 明示的に解除
            None => action.default_binding().map(str::to_string),
        };
        if let Some(b) = binding {
            let hk = parse(&b)?;
            if let Some((other, _)) = out.iter().find(|(_, h)| h.id() == hk.id()) {
                return Err(HotkeyError::Conflict(other.label_ja(), action.label_ja()));
            }
            out.insert(action, hk);
        }
    }
    Ok(out)
}

/// 競合検出だけ行う（設定画面で使用）
pub fn find_conflicts(
    configured: &BTreeMap<String, Option<String>>,
) -> Vec<(HotkeyAction, HotkeyAction)> {
    let mut seen: Vec<(HotkeyAction, u32)> = Vec::new();
    let mut conflicts = Vec::new();
    for action in HotkeyAction::ALL {
        let binding = match configured.get(action.key()) {
            Some(Some(b)) => Some(b.clone()),
            Some(None) => None,
            None => action.default_binding().map(str::to_string),
        };
        if let Some(Ok(hk)) = binding.map(|b| parse(&b)) {
            if let Some((other, _)) = seen.iter().find(|(_, id)| *id == hk.id()) {
                conflicts.push((*other, action));
            }
            seen.push((action, hk.id()));
        }
    }
    conflicts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotkeyEvent {
    pub action: HotkeyAction,
    pub pressed: bool,
}

/// OS ホットキーの登録を管理する。メインスレッドで生成すること（macOS/Windows の要件）。
pub struct Hotkeys {
    manager: GlobalHotKeyManager,
    registered: BTreeMap<HotkeyAction, HotKey>,
}

impl Hotkeys {
    pub fn new() -> Result<Self, HotkeyError> {
        let manager =
            GlobalHotKeyManager::new().map_err(|e| HotkeyError::Unsupported(e.to_string()))?;
        Ok(Self {
            manager,
            registered: BTreeMap::new(),
        })
    }

    /// 割り当てを反映する。失敗したものはエラー一覧で返す（他は登録される）。
    pub fn apply(&mut self, configured: &BTreeMap<String, Option<String>>) -> Vec<HotkeyError> {
        let mut errors = Vec::new();
        self.unregister_all();
        let bindings = match resolve_bindings(configured) {
            Ok(b) => b,
            Err(e) => return vec![e],
        };
        for (action, hk) in bindings {
            match self.manager.register(hk) {
                Ok(()) => {
                    self.registered.insert(action, hk);
                }
                Err(e) => errors.push(HotkeyError::Register(format!("{}: {e}", action.label_ja()))),
            }
        }
        errors
    }

    pub fn unregister_all(&mut self) {
        let keys: Vec<HotKey> = self.registered.values().copied().collect();
        if !keys.is_empty() {
            let _ = self.manager.unregister_all(&keys);
        }
        self.registered.clear();
    }

    /// OS からのイベントをアクションに変換して返す（ノンブロッキング）。
    /// 登録したキーのイベントしか届かない。
    pub fn poll(&self) -> Vec<HotkeyEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if let Some(ev) = self.map_event(ev) {
                out.push(ev);
            }
        }
        out
    }

    fn map_event(&self, ev: GlobalHotKeyEvent) -> Option<HotkeyEvent> {
        let (action, _) = self.registered.iter().find(|(_, hk)| hk.id() == ev.id())?;
        let pressed = ev.state() == HotKeyState::Pressed;
        // 切替系は押下時のみ発火
        if !action.is_hold() && !pressed {
            return None;
        }
        Some(HotkeyEvent {
            action: *action,
            pressed,
        })
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes() {
        assert!(parse("ctrl+shift+m").is_ok());
        assert!(parse("Ctrl+Shift+KeyM").is_ok());
        assert_eq!(
            parse("ctrl+shift+m").unwrap().id(),
            parse("shift+control+KeyM").unwrap().id()
        );
        assert!(parse("ctrl+nonsense").is_err());
    }

    #[test]
    fn defaults_have_no_conflicts() {
        let map = BTreeMap::new();
        let b = resolve_bindings(&map).unwrap();
        assert!(!b.contains_key(&HotkeyAction::PushToTalk));
        assert_eq!(b.len(), 6);
        assert!(find_conflicts(&map).is_empty());
    }

    #[test]
    fn detects_conflicts_and_unbind() {
        let mut map = BTreeMap::new();
        map.insert(
            "toggle_camera".to_string(),
            Some("ctrl+shift+m".to_string()),
        );
        assert!(matches!(
            resolve_bindings(&map),
            Err(HotkeyError::Conflict(_, _))
        ));
        assert_eq!(
            find_conflicts(&map),
            vec![(HotkeyAction::ToggleMute, HotkeyAction::ToggleCamera)]
        );
        // 解除すれば競合しない
        map.insert("toggle_mute".to_string(), None);
        let b = resolve_bindings(&map).unwrap();
        assert!(!b.contains_key(&HotkeyAction::ToggleMute));
    }

    #[test]
    fn action_keys_roundtrip() {
        for a in HotkeyAction::ALL {
            assert_eq!(HotkeyAction::from_key(a.key()), Some(a));
        }
    }
}
