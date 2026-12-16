//! 画像のデコードとキャッシュ。デコードは UI スレッド外で行う。

use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, ImageBuffer, Rgba};
use plkj_core::model::MediaRef;

#[derive(Clone)]
pub enum MediaState {
    Loading,
    Ready(Arc<RenderImage>),
    /// アニメーションGIF（自動再生がオンのとき）
    Animated(Arc<gpui::Image>),
    Failed,
}

pub fn key(media: &MediaRef, thumb: Option<(u32, u32)>) -> String {
    match thumb {
        Some((w, h)) => format!("{}#{w}x{h}", media.uri),
        None => media.uri.clone(),
    }
}

/// エンコード済み画像を BGRA の RenderImage にする（長辺 max_dim に縮小）
pub fn decode(bytes: &[u8], max_dim: u32, animate: bool) -> Option<MediaState> {
    let format = image::guess_format(bytes).ok()?;
    if animate && format == image::ImageFormat::Gif {
        return Some(MediaState::Animated(Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Gif,
            bytes.to_vec(),
        ))));
    }
    let img = image::load_from_memory_with_format(bytes, format).ok()?;
    let img = if img.width() > max_dim || img.height() > max_dim {
        img.thumbnail(max_dim, max_dim)
    } else {
        img
    };
    let mut rgba = img.into_rgba8();
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    Some(MediaState::Ready(Arc::new(RenderImage::new(vec![
        Frame::new(rgba),
    ]))))
}

/// 通話映像（BGRA）を RenderImage にする
pub fn bgra_image(width: u32, height: u32, bgra: &[u8]) -> Option<Arc<RenderImage>> {
    let buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(width, height, bgra.to_vec())?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buf)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_png_and_swaps_channels() {
        let mut png = Vec::new();
        let img = image::RgbaImage::from_pixel(4, 2, Rgba([10, 20, 30, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let Some(MediaState::Ready(r)) = decode(&png, 100, false) else {
            panic!()
        };
        assert_eq!(&r.as_bytes(0).unwrap()[..4], &[30, 20, 10, 255]);
        assert!(decode(b"not an image", 100, false).is_none());
        assert!(bgra_image(2, 2, &[0; 16]).is_some());
        assert!(bgra_image(2, 2, &[0; 3]).is_none());
    }
}
