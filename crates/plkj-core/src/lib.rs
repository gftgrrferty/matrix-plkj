//! plkj のコア（UI非依存）。matrix-sdk を使ってMatrixとの通信・状態管理を行う。

pub mod convert;
mod crypto;
pub mod link_preview;
pub mod model;
pub mod notify;
pub mod rich_text;
pub mod secrets;
pub mod security;
pub mod service;
pub mod session;
pub mod settings;

pub use matrix_sdk;
pub use service::{Command, CoreEvent, CoreHandle};
