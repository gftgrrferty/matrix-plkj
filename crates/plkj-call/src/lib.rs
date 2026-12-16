//! plkj の通話機能: MatrixRTC（Element Call 互換）+ LiveKit。
//!
//! - `rtc`: トランスポート検出・参加イベント・トークン取得
//! - `keys`: メディア E2EE 鍵の配布（Olm 暗号化 to-device のみ受理）
//! - `capture`: 画面共有・カメラの取り込み
//! - `engine`: 通話の状態管理

pub mod capture;
pub mod engine;
pub mod keys;
pub mod rtc;

pub use capture::{CameraDevice, ScreenSource};
pub use engine::{
    AudioDevice, CallCommand, CallEvent, CallHandle, CallPhase, LocalMedia, MediaDevices,
    ParticipantView, REACTIONS, VideoFrameData, start,
};
