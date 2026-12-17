//! アプリ内動画再生（macOS: AVFoundation の AVPlayer + AVPlayerItemVideoOutput）。
//! フレームを BGRA で取り出して GPUI の RenderImage として描画し、音声は AVPlayer が出す。

use std::path::PathBuf;
use std::sync::Arc;

use gpui::RenderImage;

pub struct VideoPlayer {
    pub frame: Option<Arc<RenderImage>>,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f32,
    drag_start: Option<(f32, f32)>,
    seek_drag: Option<(f32, f64, f32)>,
    temp_path: PathBuf,
    #[cfg(target_os = "macos")]
    inner: mac::Inner,
}

impl VideoPlayer {
    pub fn new(temp_path: PathBuf) -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            let inner = mac::Inner::new(&temp_path)?;
            let mut p = Self {
                frame: None,
                playing: true,
                position: 0.0,
                duration: 0.0,
                volume: 1.0,
                drag_start: None,
                seek_drag: None,
                temp_path,
                inner,
            };
            p.poll();
            Some(p)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = temp_path;
            None
        }
    }

    pub fn toggle(&mut self) {
        #[cfg(target_os = "macos")]
        {
            if self.playing {
                self.inner.pause();
                self.playing = false;
            } else {
                // 終端まで再生していたら最初から
                if self.duration > 0.0 && self.position >= self.duration - 0.1 {
                    self.inner.seek(0.0);
                }
                self.inner.play();
                self.playing = true;
            }
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        #[cfg(target_os = "macos")]
        self.inner.set_volume(self.volume);
    }

    pub fn begin_volume_drag(&mut self, x: f32) {
        self.drag_start = Some((x, self.volume));
    }

    pub fn drag_volume(&mut self, x: f32) {
        if let Some((start_x, start_v)) = self.drag_start {
            self.set_volume(start_v + (x - start_x) / 80.0);
        }
    }

    pub fn end_volume_drag(&mut self) {
        self.drag_start = None;
    }

    pub fn begin_seek_drag(&mut self, x: f32, width: f32) {
        let frac = if self.duration > 0.0 {
            self.position / self.duration
        } else {
            0.0
        };
        self.seek_drag = Some((x, frac, width.max(1.0)));
    }

    pub fn drag_seek(&mut self, x: f32) {
        if let Some((start_x, start_frac, width)) = self.seek_drag {
            self.seek_frac(start_frac + ((x - start_x) / width) as f64);
        }
    }

    pub fn end_seek_drag(&mut self) {
        self.seek_drag = None;
    }

    pub fn seek_frac(&mut self, frac: f64) {
        #[cfg(target_os = "macos")]
        if self.duration > 0.0 {
            self.inner.seek(self.duration * frac.clamp(0.0, 1.0));
            self.position = self.duration * frac.clamp(0.0, 1.0);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = frac;
    }

    /// 新しいフレームがあれば取り込み、再生位置を更新する。変化があれば true。
    pub fn poll(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        {
            let mut changed = false;
            if let Some(f) = self.inner.next_frame() {
                self.frame = Some(f);
                changed = true;
            }
            let pos = self.inner.position();
            if (pos - self.position).abs() > 0.05 {
                self.position = pos;
                changed = true;
            }
            let dur = self.inner.duration();
            if dur > 0.0 && (dur - self.duration).abs() > 0.05 {
                self.duration = dur;
                changed = true;
            }
            let playing = self.inner.rate() > 0.0;
            if playing != self.playing {
                self.playing = playing;
                changed = true;
            }
            changed
        }
        #[cfg(not(target_os = "macos"))]
        false
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        self.inner.stop();
        let _ = std::fs::remove_file(&self.temp_path);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::Arc;

    use gpui::RenderImage;
    use image::{Frame, ImageBuffer, Rgba};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{Encode, class, msg_send};
    use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CMTime {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    unsafe impl objc2::RefEncode for CMTime {
        const ENCODING_REF: objc2::Encoding = objc2::Encoding::Pointer(&Self::ENCODING);
    }

    unsafe impl objc2::Encode for CMTime {
        const ENCODING: objc2::Encoding =
            objc2::Encoding::Struct("CMTime", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
    }

    #[link(name = "CoreVideo", kind = "framework")]
    #[link(name = "CoreMedia", kind = "framework")]
    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CVPixelBufferLockBaseAddress(buf: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(buf: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(buf: *mut c_void) -> *mut c_void;
        fn CVPixelBufferGetWidth(buf: *mut c_void) -> usize;
        fn CVPixelBufferGetHeight(buf: *mut c_void) -> usize;
        fn CVPixelBufferGetBytesPerRow(buf: *mut c_void) -> usize;
        fn CVBufferRelease(buf: *mut c_void);
        fn CMTimeMakeWithSeconds(seconds: f64, preferred_timescale: i32) -> CMTime;
    }

    pub struct Inner {
        player: Retained<AnyObject>,
        item: Retained<AnyObject>,
        output: Retained<AnyObject>,
    }

    impl Inner {
        pub fn new(path: &Path) -> Option<Self> {
            unsafe {
                let ns_path = NSString::from_str(&path.to_string_lossy());
                let url = NSURL::fileURLWithPath(&ns_path);
                let item: Retained<AnyObject> =
                    msg_send![class!(AVPlayerItem), playerItemWithURL: &*url];
                // 32BGRA でフレームを受け取る
                let fmt = NSNumber::numberWithUnsignedInt(0x4247_5241); // 'BGRA'
                let key = NSString::from_str("PixelFormatType");
                let attrs = NSDictionary::from_slices(&[&*key], &[&*fmt]);
                let alloc: objc2::rc::Allocated<AnyObject> =
                    msg_send![class!(AVPlayerItemVideoOutput), alloc];
                let output: Retained<AnyObject> =
                    msg_send![alloc, initWithPixelBufferAttributes: &*attrs];
                let _: () = msg_send![&*item, addOutput: &*output];
                let player: Retained<AnyObject> =
                    msg_send![class!(AVPlayer), playerWithPlayerItem: &*item];
                let _: () = msg_send![&*player, play];
                Some(Self {
                    player,
                    item,
                    output,
                })
            }
        }

        pub fn play(&self) {
            unsafe {
                let _: () = msg_send![&*self.player, play];
            }
        }

        pub fn set_volume(&self, v: f32) {
            unsafe {
                let _: () = msg_send![&*self.player, setVolume: v];
            }
        }

        pub fn pause(&self) {
            unsafe {
                let _: () = msg_send![&*self.player, pause];
            }
        }

        pub fn stop(&self) {
            unsafe {
                let _: () = msg_send![&*self.player, pause];
                let nil: Option<&AnyObject> = None;
                let _: () = msg_send![&*self.player, replaceCurrentItemWithPlayerItem: nil];
            }
        }

        pub fn rate(&self) -> f32 {
            unsafe { msg_send![&*self.player, rate] }
        }

        fn time_seconds(t: CMTime) -> f64 {
            if t.timescale == 0 {
                0.0
            } else {
                t.value as f64 / t.timescale as f64
            }
        }

        pub fn position(&self) -> f64 {
            unsafe {
                let t: CMTime = msg_send![&*self.player, currentTime];
                Self::time_seconds(t)
            }
        }

        pub fn duration(&self) -> f64 {
            unsafe {
                let t: CMTime = msg_send![&*self.item, duration];
                Self::time_seconds(t)
            }
        }

        pub fn seek(&self, seconds: f64) {
            unsafe {
                let t = CMTimeMakeWithSeconds(seconds, 600);
                let _: () = msg_send![&*self.player, seekToTime: t];
            }
        }

        pub fn next_frame(&self) -> Option<Arc<RenderImage>> {
            unsafe {
                let now: CMTime = msg_send![&*self.player, currentTime];
                let has: bool = msg_send![&*self.output, hasNewPixelBufferForItemTime: now];
                if !has {
                    return None;
                }
                let buf: *mut c_void = msg_send![
                    &*self.output,
                    copyPixelBufferForItemTime: now,
                    itemTimeForDisplay: std::ptr::null_mut::<CMTime>()
                ];
                if buf.is_null() {
                    return None;
                }
                let frame = (|| {
                    if CVPixelBufferLockBaseAddress(buf, 1) != 0 {
                        return None;
                    }
                    let w = CVPixelBufferGetWidth(buf) as u32;
                    let h = CVPixelBufferGetHeight(buf) as u32;
                    let stride = CVPixelBufferGetBytesPerRow(buf);
                    let base = CVPixelBufferGetBaseAddress(buf) as *const u8;
                    if base.is_null() || w == 0 || h == 0 {
                        CVPixelBufferUnlockBaseAddress(buf, 1);
                        return None;
                    }
                    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
                    for y in 0..h as usize {
                        let row = std::slice::from_raw_parts(base.add(y * stride), w as usize * 4);
                        pixels.extend_from_slice(row);
                    }
                    CVPixelBufferUnlockBaseAddress(buf, 1);
                    let buf_img: ImageBuffer<Rgba<u8>, Vec<u8>> =
                        ImageBuffer::from_raw(w, h, pixels)?;
                    Some(Arc::new(RenderImage::new(vec![Frame::new(buf_img)])))
                })();
                CVBufferRelease(buf);
                frame
            }
        }
    }
}
