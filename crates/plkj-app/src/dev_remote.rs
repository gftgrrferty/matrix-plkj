//! 開発用の遠隔操作。cargo feature `dev-remote` を付けたビルドで、かつ環境変数
//! `PLKJ_DEV_DIR` を指定して起動したときだけ動く（配布ビルドには組み込まれない）。
//!
//! OS の画面収録や操作の許可が無い環境でも UI を確認できるよう、指定フォルダの `cmd` に
//! 書かれた命令を 1 行ずつ実行し、結果を `result` に書く。
//!
//! - `shot NAME`      … 今のフレームを `NAME.png` に保存（デバイスピクセル）
//! - `click X Y`      … 論理座標でクリック
//! - `move X Y`       … マウスを移動（ホバー）
//! - `scroll X Y DY`  … スクロール
//! - `key KEYS`       … キー入力（例: `cmd-,` `escape` `enter`）
//! - `type TEXT`      … 文字入力（パスワードの入力には使わない）
//! - `wait MS`        … 待つ
//! - `size`           … ウィンドウの論理サイズと倍率

use std::{path::PathBuf, time::Duration};

use gpui::{
    AnyWindowHandle, App, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, Window, point,
    px,
};

pub fn install(window: AnyWindowHandle, cx: &mut App) {
    let Some(dir) = std::env::var_os("PLKJ_DEV_DIR").map(PathBuf::from) else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    tracing::warn!("開発用の遠隔操作が有効です");
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let cmd_path = dir.join("cmd");
            let Ok(text) = std::fs::read_to_string(&cmd_path) else {
                continue;
            };
            let _ = std::fs::remove_file(&cmd_path);
            let mut out = String::new();
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if let Some(ms) = line.strip_prefix("wait ") {
                    let ms = ms.trim().parse().unwrap_or(500);
                    cx.background_executor()
                        .timer(Duration::from_millis(ms))
                        .await;
                    out.push_str(&format!("{line}: ok\n"));
                    continue;
                }
                let dir = dir.clone();
                let res = cx
                    .update(|cx| window.update(cx, |_, w, cx| run(line, &dir, w, cx)))
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                match res {
                    Ok(s) => out.push_str(&format!("{line}: ok {s}\n")),
                    Err(e) => out.push_str(&format!("{line}: error {e}\n")),
                }
                // 次の命令の前に描画を進める
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
            }
            let _ = std::fs::write(dir.join("result"), out);
        }
    })
    .detach();
}

fn num(s: Option<&str>) -> Result<f32, String> {
    s.ok_or("引数が足りません")?
        .parse()
        .map_err(|_| "数値ではありません".to_string())
}

fn run(line: &str, dir: &std::path::Path, w: &mut Window, cx: &mut App) -> Result<String, String> {
    let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
    let mut args = rest.split_whitespace();
    match cmd {
        "size" => {
            let s = w.viewport_size();
            Ok(format!("{}x{} @{}", s.width, s.height, w.scale_factor()))
        }
        "shot" => {
            let name = args.next().unwrap_or("shot");
            if name.contains(['/', '\\']) || name.starts_with('.') {
                return Err("名前が不正です".into());
            }
            let img = w.render_to_image().map_err(|e| e.to_string())?;
            let path = dir.join(format!("{name}.png"));
            img.save(&path).map_err(|e| e.to_string())?;
            Ok(format!("{}x{}", img.width(), img.height()))
        }
        "click" | "move" | "scroll" => {
            let pos = point(px(num(args.next())?), px(num(args.next())?));
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: pos,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
            match cmd {
                "click" => {
                    w.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Left,
                            position: pos,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    w.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            button: MouseButton::Left,
                            position: pos,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }),
                        cx,
                    );
                }
                "scroll" => {
                    let dy = num(args.next())?;
                    w.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position: pos,
                            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                            modifiers: Modifiers::default(),
                            touch_phase: TouchPhase::Moved,
                            source: ScrollSource::Pointer,
                        }),
                        cx,
                    );
                }
                _ => {}
            }
            w.refresh();
            Ok(String::new())
        }
        "key" => {
            for k in rest.split_whitespace() {
                let ks = Keystroke::parse_with_os(k, cx.platform_info().os)
                    .map_err(|e| e.to_string())?;
                w.dispatch_keystroke(ks, cx);
            }
            w.refresh();
            Ok(String::new())
        }
        "type" => {
            for c in rest.chars() {
                let s = c.to_string();
                w.dispatch_keystroke(
                    Keystroke {
                        modifiers: Modifiers::default(),
                        key: s.clone(),
                        key_char: Some(s),
                    },
                    cx,
                );
            }
            w.refresh();
            Ok(String::new())
        }
        _ => Err("不明な命令です".into()),
    }
}
