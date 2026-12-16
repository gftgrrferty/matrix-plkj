//! 映像の取り込み: 画面共有（libwebrtc DesktopCapturer）とカメラ（nokhwa）。
//! どちらも I420 に変換して LiveKit の `NativeVideoSource` に流す。
//! 受信映像は BGRA（GPUI の画像形式）に変換する。

use plkj_i18n::{t, tf};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use livekit::webrtc::{
    desktop_capturer::{
        CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
    },
    native::yuv_helper,
    video_frame::{I420Buffer, VideoBuffer, VideoFrame, VideoRotation},
    video_source::{VideoResolution, native::NativeVideoSource},
};

/// 画面共有の対象（画面またはウィンドウ）
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenSource {
    pub id: u64,
    pub title: String,
    pub is_window: bool,
}

/// カメラ
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraDevice {
    pub index: u32,
    pub name: String,
}

/// 実行中の取り込みスレッド。drop で停止する。
pub struct CaptureThread {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl CaptureThread {
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }

    pub fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(|h| h.is_finished())
    }
}

impl Drop for CaptureThread {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn source_type(is_window: bool) -> DesktopCaptureSourceType {
    if is_window {
        return DesktopCaptureSourceType::Window;
    }
    // Wayland では xdg-desktop-portal（PipeWire）経由になり、選択は OS のダイアログで行う
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return DesktopCaptureSourceType::Generic;
    }
    DesktopCaptureSourceType::Screen
}

/// X11 のエラーでプロセスが落ちないようにする。
///
/// Xlib の既定のエラーハンドラーは、エラーを1つ受け取るだけでプロセスを終了させる。
/// libwebrtc はウィンドウ一覧の取得中などに、ウィンドウマネージャーの状態によっては
/// 無効な Atom で問い合わせることがあり、そのままだとアプリごと終了してしまう。
/// libwebrtc は libX11 を dlopen で読み込むので、同じ共有ライブラリを開いて
/// 「記録して続行する」ハンドラーを設定する（libwebrtc 自身の一時的なハンドラーはそのまま優先される）。
#[cfg(target_os = "linux")]
fn install_x11_error_handler() {
    use std::ffi::{c_int, c_void};
    use std::sync::Once;

    #[repr(C)]
    struct XErrorEvent {
        kind: c_int,
        display: *mut c_void,
        resourceid: std::ffi::c_ulong,
        serial: std::ffi::c_ulong,
        error_code: u8,
        request_code: u8,
        minor_code: u8,
    }

    unsafe extern "C" fn on_error(_display: *mut c_void, ev: *mut XErrorEvent) -> c_int {
        if let Some(ev) = unsafe { ev.as_ref() } {
            tracing::warn!(
                "X11 エラーを無視しました (code={}, request={})",
                ev.error_code,
                ev.request_code
            );
        }
        0
    }

    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        // SAFETY: libX11 の公開 API を、宣言どおりの型で呼び出すだけ。ハンドルは閉じずに保持する。
        unsafe {
            let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if lib.is_null() {
                return;
            }
            let sym = libc::dlsym(lib, c"XSetErrorHandler".as_ptr());
            if sym.is_null() {
                return;
            }
            type Handler = unsafe extern "C" fn(*mut c_void, *mut XErrorEvent) -> c_int;
            let set: unsafe extern "C" fn(Option<Handler>) -> Option<Handler> =
                std::mem::transmute(sym);
            set(Some(on_error));
        }
    });
}

#[cfg(not(target_os = "linux"))]
fn install_x11_error_handler() {}

/// 画面・ウィンドウの一覧（Wayland では OS 側で選ぶため空になることがある）
pub fn list_screen_sources() -> Vec<ScreenSource> {
    install_x11_error_handler();
    let mut out = Vec::new();
    for is_window in [false, true] {
        let Some(cap) = DesktopCapturer::new(DesktopCapturerOptions::new(source_type(is_window)))
        else {
            continue;
        };
        for (i, s) in cap.get_source_list().into_iter().enumerate() {
            let title = s.title();
            let title = if title.is_empty() {
                if is_window {
                    tf!("ウィンドウ {}", "Window {}", i + 1)
                } else {
                    tf!("画面 {}", "Screen {}", i + 1)
                }
            } else {
                title
            };
            out.push(ScreenSource {
                id: s.id(),
                title,
                is_window,
            });
        }
    }
    out
}

/// 画面共有を開始する。`source` が None なら最初の画面（Wayland では OS の選択ダイアログ）。
pub fn start_screen_capture(
    source: Option<ScreenSource>,
    video: NativeVideoSource,
    on_end: impl FnOnce(Option<String>) + Send + 'static,
) -> CaptureThread {
    install_x11_error_handler();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let handle = std::thread::Builder::new()
        .name("plkj-screen".into())
        .spawn(move || {
            let is_window = source.as_ref().is_some_and(|s| s.is_window);
            let mut opts = DesktopCapturerOptions::new(source_type(is_window));
            opts.set_include_cursor(true);
            let Some(mut cap) = DesktopCapturer::new(opts) else {
                on_end(Some(t!("画面の取り込みを開始できません（画面収録の権限を確認してください）", "Cannot start screen capture (check the screen recording permission)").into()));
                return;
            };
            let selected = source.and_then(|s| cap.get_source_list().into_iter().find(|c| c.id() == s.id));
            let failed = Arc::new(AtomicBool::new(false));
            let failed2 = failed.clone();
            let mut converter = FrameConverter::default();
            let started = Instant::now();
            cap.start_capture(selected, move |res| match res {
                Ok(frame) => {
                    let (w, h) = (frame.width(), frame.height());
                    if w <= 1 || h <= 1 {
                        return;
                    }
                    // DesktopFrame はメモリ上 BGRA（libyuv の "ARGB"）
                    if let Some(buf) = converter.bgra_to_i420(frame.data(), frame.stride(), w, h) {
                        video.capture_frame(&VideoFrame {
                            rotation: VideoRotation::VideoRotation0,
                            timestamp_us: started.elapsed().as_micros() as i64,
                            frame_metadata: None,
                            buffer: buf,
                        });
                    }
                }
                Err(CaptureError::Permanent) => failed2.store(true, Ordering::SeqCst),
                Err(CaptureError::Temporary) => {}
            });
            let interval = Duration::from_millis(1000 / 30);
            while !stop2.load(Ordering::SeqCst) {
                let t = Instant::now();
                cap.capture_frame();
                if failed.load(Ordering::SeqCst) {
                    on_end(Some(t!("画面共有が終了しました（共有元が閉じられたか、権限が取り消されました）", "Screen sharing ended (the source was closed or permission was revoked)").into()));
                    return;
                }
                if let Some(rest) = interval.checked_sub(t.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
            on_end(None);
        })
        .expect("spawn screen thread");
    CaptureThread {
        stop,
        handle: Some(handle),
    }
}

/// カメラの一覧
pub fn list_cameras() -> Vec<CameraDevice> {
    use nokhwa::utils::{ApiBackend, CameraIndex};
    nokhwa::query(ApiBackend::Auto)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| match c.index() {
            CameraIndex::Index(i) => Some(CameraDevice {
                index: *i,
                name: c.human_name(),
            }),
            CameraIndex::String(_) => None,
        })
        .collect()
}

/// macOS のカメラ権限を要求する（他の OS では何もしない）
pub fn request_camera_permission() {
    #[cfg(target_os = "macos")]
    nokhwa::nokhwa_initialize(|_| {});
}

/// カメラの取り込みを開始する
pub fn start_camera_capture(
    index: u32,
    video: NativeVideoSource,
    on_end: impl FnOnce(Option<String>) + Send + 'static,
) -> CaptureThread {
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let handle = std::thread::Builder::new()
        .name("plkj-camera".into())
        .spawn(move || {
            use nokhwa::{
                Camera,
                pixel_format::RgbFormat,
                utils::{
                    CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
                    Resolution,
                },
            };
            let want = CameraFormat::new(Resolution::new(1280, 720), FrameFormat::MJPEG, 30);
            let requested = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(want));
            let mut cam = match Camera::new(CameraIndex::Index(index), requested) {
                Ok(c) => c,
                Err(e) => {
                    on_end(Some(tf!(
                        "カメラを開けません: {e}",
                        "Cannot open the camera: {e}"
                    )));
                    return;
                }
            };
            if let Err(e) = cam.open_stream() {
                on_end(Some(tf!(
                    "カメラを開始できません: {e}",
                    "Cannot start the camera: {e}"
                )));
                return;
            }
            let mut converter = FrameConverter::default();
            let started = Instant::now();
            let mut errors = 0;
            while !stop2.load(Ordering::SeqCst) {
                let frame = match cam.frame() {
                    Ok(f) => f,
                    Err(e) => {
                        errors += 1;
                        if errors > 30 {
                            let _ = cam.stop_stream();
                            on_end(Some(tf!(
                                "カメラから映像を取得できません: {e}",
                                "Cannot get video from the camera: {e}"
                            )));
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(30));
                        continue;
                    }
                };
                errors = 0;
                let Ok(img) = frame.decode_image::<RgbFormat>() else {
                    continue;
                };
                let (w, h) = (img.width() as i32, img.height() as i32);
                if let Some(buf) = converter.rgb_to_i420(img.as_raw(), w, h) {
                    video.capture_frame(&VideoFrame {
                        rotation: VideoRotation::VideoRotation0,
                        timestamp_us: started.elapsed().as_micros() as i64,
                        frame_metadata: None,
                        buffer: buf,
                    });
                }
            }
            let _ = cam.stop_stream();
            on_end(None);
        })
        .expect("spawn camera thread");
    CaptureThread {
        stop,
        handle: Some(handle),
    }
}

#[derive(Default)]
struct FrameConverter {
    rgba: Vec<u8>,
}

impl FrameConverter {
    fn bgra_to_i420(&mut self, data: &[u8], stride: u32, w: i32, h: i32) -> Option<I420Buffer> {
        // I420 は偶数サイズが前提
        let (w, h) = (w & !1, h & !1);
        if w < 2 || h < 2 || data.len() < (stride as usize) * (h as usize) {
            return None;
        }
        let mut buf = I420Buffer::new(w as u32, h as u32);
        let (sy, su, sv) = buf.strides();
        let (y, u, v) = buf.data_mut();
        yuv_helper::argb_to_i420(data, stride, y, sy, u, su, v, sv, w, h);
        Some(buf)
    }

    fn rgb_to_i420(&mut self, rgb: &[u8], w: i32, h: i32) -> Option<I420Buffer> {
        let n = (w as usize) * (h as usize);
        if rgb.len() < n * 3 {
            return None;
        }
        self.rgba.resize(n * 4, 0);
        for (src, dst) in rgb
            .as_chunks::<3>()
            .0
            .iter()
            .zip(self.rgba.chunks_exact_mut(4))
        {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
            dst[3] = 255;
        }
        let (ew, eh) = (w & !1, h & !1);
        if ew < 2 || eh < 2 {
            return None;
        }
        let mut buf = I420Buffer::new(ew as u32, eh as u32);
        let (sy, su, sv) = buf.strides();
        let (y, u, v) = buf.data_mut();
        // メモリ上 RGBA = libyuv の "ABGR"
        yuv_helper::abgr_to_i420(&self.rgba, (w * 4) as u32, y, sy, u, su, v, sv, ew, eh);
        Some(buf)
    }
}

/// 映像ソースを作る（解像度は目安。実際のフレームサイズに追従する）
pub fn new_video_source(screencast: bool) -> NativeVideoSource {
    let res = if screencast {
        VideoResolution {
            width: 1920,
            height: 1080,
        }
    } else {
        VideoResolution {
            width: 1280,
            height: 720,
        }
    };
    NativeVideoSource::new(res, screencast)
}

/// 受信フレームを BGRA（メモリ順 B,G,R,A）に変換する
pub fn frame_to_bgra(buffer: &dyn VideoBuffer, max_width: u32) -> (u32, u32, Vec<u8>) {
    let mut i420 = buffer.to_i420();
    let (mut w, mut h) = (i420.width(), i420.height());
    if w > max_width && max_width > 0 {
        let nh = ((h as u64 * max_width as u64 / w as u64) as u32) & !1;
        i420 = i420.scale(max_width as i32, nh.max(2) as i32);
        w = i420.width();
        h = i420.height();
    }
    let (sy, su, sv) = i420.strides();
    let (y, u, v) = i420.data();
    let mut out = vec![0u8; (w * h * 4) as usize];
    yuv_helper::i420_to_argb(y, sy, u, su, v, sv, &mut out, w * 4, w as i32, h as i32);
    (w, h, out)
}
