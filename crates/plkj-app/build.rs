//! ビルド時の設定。
//! - Linux: libwebrtc の画面共有（xdg-desktop-portal）が glib/gio の一部関数を直接参照するのでリンクする。
//! - Windows: アイコンなどのリソースは CI で埋め込む。

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux" || target_os == "freebsd" {
        for lib in ["gio-2.0", "gobject-2.0", "glib-2.0"] {
            println!("cargo:rustc-link-lib=dylib={lib}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
