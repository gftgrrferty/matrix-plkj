//! plkj — GPUI 製の Matrix デスクトップクライアント。

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use plkj_i18n::tf;
mod app;
mod call_view;
#[cfg(feature = "dev-remote")]
mod dev_remote;
mod emoji;
mod icons;
mod login;
mod main_view;
mod media;
mod overlays;
mod room_info;
mod settings_view;
mod text_input;
mod theme;
mod video;
mod widgets;

use std::sync::Arc;

use gpui::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use plkj_core::{
    secrets::{KeyringStore, SecretStore},
    settings::{AppDirs, Settings},
};
use tracing_subscriber::EnvFilter;

fn init_logging() {
    // トークン・鍵・本文はログに出さない（コア側で Redacted を使う）。既定は警告以上のみ。
    let filter = EnvFilter::try_from_env("PLKJ_LOG")
        .unwrap_or_else(|_| EnvFilter::new(plkj_core::security::DEFAULT_LOG_FILTER));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

fn fatal(msg: &str) -> ! {
    eprintln!("plkj: {msg}");
    #[cfg(target_os = "windows")]
    {
        // GUI サブシステムでは標準エラーが見えないので、ログファイルに残す
        if let Some(d) = directories::ProjectDirs::from("dev", "plkj", "plkj") {
            let _ = std::fs::create_dir_all(d.data_dir());
            let _ = std::fs::write(d.data_dir().join("startup-error.txt"), msg);
        }
    }
    std::process::exit(1);
}

fn main() {
    init_logging();
    // 依存先（matrix-sdk / LiveKit / reqwest）で rustls の ring と aws-lc-rs の両方が有効になるため、
    // 既定のプロバイダーを自動で決められず、TLS 接続（wss の SFU など）の時点で panic する。
    // 最初の TLS 接続より前に aws-lc-rs を既定として登録する（登録済みなら何もしない）。
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let dirs = AppDirs::new().unwrap_or_else(|e| {
        fatal(&tf!(
            "データフォルダを用意できません: {e}",
            "Cannot prepare the data folder: {e}"
        ))
    });
    let settings = Settings::load(&dirs.settings_file());
    plkj_i18n::set_english(settings.language == plkj_core::settings::Language::English);
    // OS の保管庫が使えないときは平文に落とさず終了する
    let secrets: Arc<dyn SecretStore> = match KeyringStore::new() {
        Ok(s) => Arc::new(s),
        Err(e) => fatal(&tf!(
            "OS の資格情報保管庫が使えません（macOS: キーチェーン / Windows: 資格情報マネージャー / Linux: Secret Service）。\
             平文での保存はしないため起動を中止します: {e}",
            "The OS credential store is not available (macOS: Keychain / Windows: Credential Manager / Linux: Secret Service). \
             plkj does not store secrets in plain text, so it will not start: {e}"
        )),
    };
    let core = plkj_core::service::start(dirs.clone(), secrets, settings.clone())
        .unwrap_or_else(|e| fatal(&tf!("起動に失敗しました: {e}", "Failed to start: {e}")));

    gpui_platform::application()
        .with_assets(icons::Assets)
        .run(move |cx| {
            theme::init_fonts(cx);
            text_input::bind_keys(cx);
            app::bind_keys(cx);
            cx.set_global(theme::Theme::resolve(
                settings.appearance.theme,
                gpui::WindowAppearance::Light,
                settings.appearance.font_size,
            ));

            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("plkj".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(800.), px(560.))),
                app_id: Some("dev.plkj.plkj".into()),
                focus: true,
                show: true,
                ..Default::default()
            };
            let open = cx.open_window(options, |window, cx| {
                cx.new(|cx| app::AppView::new(core, settings, dirs, window, cx))
            });
            cx.spawn(async move |cx| match open.await {
                Ok(window) => {
                    tracing::info!("ウィンドウを開きました");
                    cx.update(|cx| install_notification_handler(window, cx));
                    #[cfg(feature = "dev-remote")]
                    cx.update(|cx| dev_remote::install(window.into(), cx));
                }
                Err(e) => fatal(&tf!(
                    "ウィンドウを開けません: {e}",
                    "Cannot open the window: {e}"
                )),
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}

/// 通知をクリックしたらその部屋を開く
fn install_notification_handler(window: gpui::WindowHandle<app::AppView>, cx: &mut gpui::App) {
    {
        cx.on_system_notification_response(move |resp, cx| {
            let tag = resp.tag.to_string();
            let room = tag
                .strip_prefix("room:")
                .or_else(|| tag.strip_prefix("call:"))
                .map(str::to_string);
            let _ = window.update(cx, |view, w, cx| {
                w.activate_window();
                if let Some(room) = room {
                    view.select_room(room, w, cx);
                }
            });
            cx.activate(true);
        });
    }
}
