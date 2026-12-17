//! 線画アイコン（すべて自作の 24x24 ストロークSVG）。絵文字や文字グリフでは代用しない。
//! `gpui::svg()` はアルファ値をマスクとして text_color で塗るので、線の色は何でもよい。

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Logo,
    Search,
    Phone,
    PhoneOff,
    Info,
    Paperclip,
    Send,
    Settings,
    Plus,
    Minus,
    Blank,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Close,
    Check,
    Mic,
    MicOff,
    Video,
    VideoOff,
    Play,
    Pause,
    Fullscreen,
    ScreenShare,
    ScreenShareOff,
    Smile,
    Hand,
    More,
    Grid,
    Spotlight,
    Chat,
    Users,
    User,
    Home,
    Hash,
    Lock,
    Shield,
    ShieldAlert,
    ShieldCheck,
    Reply,
    Edit,
    Trash,
    Pin,
    Download,
    File,
    Image,
    Copy,
    LogOut,
    Bell,
    BellOff,
    Eye,
    EyeOff,
    Key,
    Monitor,
    Keyboard,
    Sidebar,
    Palette,
    Sliders,
    Headphones,
    HeadphonesOff,
    Refresh,
    AtSign,
    Mail,
    DoorExit,
    Link,
    ArrowDown,
    Smartphone,
    Alert,
    Ban,
    UserPlus,
    UserMinus,
    Help,
    Maximize,
    Minimize,
    Compass,
    Retry,
    Clock,
    Volume,
}

impl Icon {
    pub fn path(self) -> SharedString {
        format!("icons/{:?}.svg", self).into()
    }

    fn body(self) -> &'static str {
        match self {
            // 白地に黒線の吹き出しの中に p
            Icon::Logo => {
                r#"<path d="M5 4.5h14a2.5 2.5 0 0 1 2.5 2.5v8a2.5 2.5 0 0 1-2.5 2.5h-8l-4.5 3.5v-3.5H5A2.5 2.5 0 0 1 2.5 15V7A2.5 2.5 0 0 1 5 4.5z"/><path d="M10.2 8.6v7.6"/><path d="M10.2 10.9a2.3 2.3 0 1 0 4.6 0a2.3 2.3 0 1 0-4.6 0"/>"#
            }
            Icon::Search => r#"<circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/>"#,
            Icon::Phone => {
                r#"<path d="M6.6 3.5h2.6l1.4 4-2 1.3a11 11 0 0 0 6.6 6.6l1.3-2 4 1.4v2.6a2 2 0 0 1-2.2 2A16.5 16.5 0 0 1 4.6 5.7a2 2 0 0 1 2-2.2z"/>"#
            }
            Icon::PhoneOff => {
                r#"<path d="M3.6 14.6l2.6-2.1a1.5 1.5 0 0 0 .5-1.5l-.3-1.3a14 14 0 0 1 11.2 0l-.3 1.3a1.5 1.5 0 0 0 .5 1.5l2.6 2.1a1.2 1.2 0 0 0 1.7-.2l.6-.8a1.6 1.6 0 0 0-.2-2.1A15.7 15.7 0 0 0 1.5 11.5a1.6 1.6 0 0 0-.2 2.1l.6.8a1.2 1.2 0 0 0 1.7.2z"/>"#
            }
            Icon::Info => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5"/><path d="M12 7.6v.1"/>"#
            }
            Icon::Paperclip => {
                r#"<path d="M20 11.5l-7.8 7.8a4.8 4.8 0 0 1-6.8-6.8l8.2-8.2a3.2 3.2 0 0 1 4.5 4.5l-8.2 8.2a1.6 1.6 0 0 1-2.3-2.3l7.6-7.6"/>"#
            }
            Icon::Send => r#"<path d="M21 3L10.5 13.5"/><path d="M21 3l-6.5 18-4-7.5-7.5-4z"/>"#,
            Icon::Settings => {
                r#"<circle cx="12" cy="12" r="3"/><path d="M12 2.8l1.6 2.3 2.8-.5.9 2.7 2.6 1.1-.6 2.8 1.9 2.1-1.9 2.1.6 2.8-2.6 1.1-.9 2.7-2.8-.5L12 21.2l-1.6-2.3-2.8.5-.9-2.7-2.6-1.1.6-2.8L2.8 12l1.9-2.1-.6-2.8 2.6-1.1.9-2.7 2.8.5z"/>"#
            }
            Icon::Plus => r#"<path d="M12 5v14"/><path d="M5 12h14"/>"#,
            Icon::Minus => r#"<path d="M5 12h14"/>"#,
            // チェックの無いメニュー項目の位置合わせ用（何も描かない）
            Icon::Blank => "",
            Icon::ChevronDown => r#"<path d="M6 9l6 6 6-6"/>"#,
            Icon::ChevronRight => r#"<path d="M9 6l6 6-6 6"/>"#,
            Icon::ChevronLeft => r#"<path d="M15 6l-6 6 6 6"/>"#,
            Icon::Close => r#"<path d="M6 6l12 12"/><path d="M18 6L6 18"/>"#,
            Icon::Check => r#"<path d="M4.5 12.5l5 5L19.5 7"/>"#,
            Icon::Mic => {
                r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0"/><path d="M12 17.5V21"/>"#
            }
            Icon::MicOff => {
                r#"<path d="M15 9.5V6a3 3 0 0 0-5.8-1"/><path d="M9 9v2a3 3 0 0 0 4.6 2.5"/><path d="M18.5 11a6.5 6.5 0 0 1-1 3.4"/><path d="M5.5 11a6.5 6.5 0 0 0 10.2 5.3"/><path d="M12 17.5V21"/><path d="M3 3l18 18"/>"#
            }
            Icon::Video => {
                r#"<rect x="2.5" y="6" width="13" height="12" rx="2.5"/><path d="M15.5 10.5l6-3.5v10l-6-3.5"/>"#
            }
            Icon::VideoOff => {
                r#"<path d="M10 6h3a2.5 2.5 0 0 1 2.5 2.5v3"/><path d="M15.5 15.5A2.5 2.5 0 0 1 13 18H5a2.5 2.5 0 0 1-2.5-2.5v-7A2.5 2.5 0 0 1 5 6"/><path d="M15.5 10.5l6-3.5v10l-3-1.7"/><path d="M3 3l18 18"/>"#
            }
            Icon::Play => r#"<path d="M7 4.5v15l13-7.5z"/>"#,
            Icon::Pause => r#"<path d="M7 4.5v15"/><path d="M17 4.5v15"/>"#,
            Icon::Fullscreen => {
                r#"<path d="M4 9V4h5"/><path d="M20 9V4h-5"/><path d="M4 15v5h5"/><path d="M20 15v5h-5"/>"#
            }
            Icon::ScreenShare => {
                r#"<rect x="2.5" y="4" width="19" height="13" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/><path d="M12 13.5V8"/><path d="M9.5 10.3L12 7.8l2.5 2.5"/>"#
            }
            Icon::ScreenShareOff => {
                r#"<rect x="2.5" y="4" width="19" height="13" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/><path d="M9.5 8l5 5"/><path d="M14.5 8l-5 5"/>"#
            }
            Icon::Smile => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M8.3 14.3a4.5 4.5 0 0 0 7.4 0"/><path d="M9 9.5v.5"/><path d="M15 9.5v.5"/>"#
            }
            Icon::Hand => {
                r#"<path d="M8 13V5.5a1.5 1.5 0 0 1 3 0V11"/><path d="M11 11V4a1.5 1.5 0 0 1 3 0v7"/><path d="M14 11V5.5a1.5 1.5 0 0 1 3 0V13"/><path d="M17 9.5a1.5 1.5 0 0 1 3 0V14a7 7 0 0 1-7 7h-1.2a6 6 0 0 1-4.7-2.3L4.2 15a1.6 1.6 0 0 1 2.4-2.1L8 14.5"/>"#
            }
            Icon::More => {
                r#"<circle cx="5.5" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="18.5" cy="12" r="1.2"/>"#
            }
            Icon::Grid => {
                r#"<rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/>"#
            }
            Icon::Spotlight => {
                r#"<rect x="2.5" y="3.5" width="19" height="12" rx="2"/><rect x="3.5" y="18" width="4.5" height="3" rx="1"/><rect x="9.75" y="18" width="4.5" height="3" rx="1"/><rect x="16" y="18" width="4.5" height="3" rx="1"/>"#
            }
            Icon::Chat => {
                r#"<path d="M4 5.5h16a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5h-9l-5 3.5v-3.5H4A1.5 1.5 0 0 1 2.5 16V7A1.5 1.5 0 0 1 4 5.5z"/>"#
            }
            Icon::Users => {
                r#"<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0"/><path d="M15.5 4.8a3.5 3.5 0 0 1 0 6.4"/><path d="M18 14.2a6.5 6.5 0 0 1 3.5 5.8"/>"#
            }
            Icon::User => {
                r#"<circle cx="12" cy="8" r="4"/><path d="M4.5 20.5a7.5 7.5 0 0 1 15 0"/>"#
            }
            Icon::Home => {
                r#"<path d="M3.5 10.5L12 3.5l8.5 7"/><path d="M5.5 9v11h13V9"/><path d="M10 20v-6h4v6"/>"#
            }
            Icon::Hash => {
                r#"<path d="M9.5 3.5L7.5 20.5"/><path d="M16.5 3.5l-2 17"/><path d="M4 8.5h16.5"/><path d="M3.5 15.5H20"/>"#
            }
            Icon::Lock => {
                r#"<rect x="4.5" y="10.5" width="15" height="10" rx="2"/><path d="M8 10.5V7.5a4 4 0 0 1 8 0v3"/>"#
            }
            Icon::Shield => {
                r#"<path d="M12 3l7.5 3v5.5c0 4.6-3.2 8.3-7.5 9.5-4.3-1.2-7.5-4.9-7.5-9.5V6z"/>"#
            }
            Icon::ShieldAlert => {
                r#"<path d="M12 3l7.5 3v5.5c0 4.6-3.2 8.3-7.5 9.5-4.3-1.2-7.5-4.9-7.5-9.5V6z"/><path d="M12 8v5"/><path d="M12 16.3v.1"/>"#
            }
            Icon::ShieldCheck => {
                r#"<path d="M12 3l7.5 3v5.5c0 4.6-3.2 8.3-7.5 9.5-4.3-1.2-7.5-4.9-7.5-9.5V6z"/><path d="M8.5 12l2.5 2.5 4.5-5"/>"#
            }
            Icon::Reply => {
                r#"<path d="M9.5 6.5L4 12l5.5 5.5"/><path d="M4 12h10a6 6 0 0 1 6 6v1"/>"#
            }
            Icon::Edit => r#"<path d="M15.5 4.5l4 4L8.5 19.5H4.5v-4z"/><path d="M13.5 6.5l4 4"/>"#,
            Icon::Trash => {
                r#"<path d="M4 6.5h16"/><path d="M9 6.5V4h6v2.5"/><path d="M6 6.5l1 14h10l1-14"/><path d="M10 10.5v6"/><path d="M14 10.5v6"/>"#
            }
            Icon::Pin => {
                r#"<path d="M9 3.5h6l-1 6 3.5 3v1.5h-11V12.5l3.5-3z"/><path d="M12 14.5v6"/>"#
            }
            Icon::Download => {
                r#"<path d="M12 3.5v12"/><path d="M7 10.5l5 5 5-5"/><path d="M4 20.5h16"/>"#
            }
            Icon::File => {
                r#"<path d="M6 2.5h8l5 5v14H6a1.5 1.5 0 0 1-1.5-1.5V4A1.5 1.5 0 0 1 6 2.5z"/><path d="M14 2.5v5h5"/>"#
            }
            Icon::Image => {
                r#"<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9.5" r="1.8"/><path d="M21 16l-5-5-9 9"/>"#
            }
            Icon::Copy => {
                r#"<rect x="8.5" y="8.5" width="12" height="12" rx="2"/><path d="M15.5 8.5V5a1.5 1.5 0 0 0-1.5-1.5H5A1.5 1.5 0 0 0 3.5 5v9A1.5 1.5 0 0 0 5 15.5h3.5"/>"#
            }
            Icon::LogOut => {
                r#"<path d="M9.5 20.5H5A1.5 1.5 0 0 1 3.5 19V5A1.5 1.5 0 0 1 5 3.5h4.5"/><path d="M16 16.5l4.5-4.5L16 7.5"/><path d="M20.5 12H9"/>"#
            }
            Icon::Bell => {
                r#"<path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15z"/><path d="M10 21h4"/>"#
            }
            Icon::BellOff => {
                r#"<path d="M8.4 5.6A6 6 0 0 1 18 11v4"/><path d="M6 11v5.5l-1.5 2h13"/><path d="M10 21h4"/><path d="M3 3l18 18"/>"#
            }
            Icon::Eye => {
                r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
            }
            Icon::EyeOff => {
                r#"<path d="M9.9 5.2A10.4 10.4 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-2.6 3.5"/><path d="M6.6 6.6A16.7 16.7 0 0 0 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.4-1.6"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/><path d="M3 3l18 18"/>"#
            }
            Icon::Key => {
                r#"<circle cx="7.5" cy="15.5" r="4"/><path d="M10.4 12.6L20 3"/><path d="M16.5 6.5l3 3"/><path d="M14 9l2 2"/>"#
            }
            Icon::Monitor => {
                r#"<rect x="2.5" y="4" width="19" height="13" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/>"#
            }
            Icon::Keyboard => {
                r#"<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01"/><path d="M10 10h.01"/><path d="M14 10h.01"/><path d="M18 10h.01"/><path d="M7.5 14h9"/>"#
            }
            Icon::Sidebar => {
                r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M9 4v16"/>"#
            }
            Icon::Palette => {
                r#"<path d="M12 3a9 9 0 0 0 0 18c1.2 0 1.8-.8 1.8-1.7 0-1.3-1.2-1.8-1.2-3 0-1 .8-1.8 1.8-1.8h2.1A4.5 4.5 0 0 0 21 10c0-3.9-4-7-9-7z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10" cy="7" r="1"/><circle cx="15" cy="7.5" r="1"/>"#
            }
            Icon::Sliders => {
                r#"<path d="M4 6h10"/><path d="M18 6h2"/><circle cx="16" cy="6" r="2"/><path d="M4 12h3"/><path d="M11 12h9"/><circle cx="9" cy="12" r="2"/><path d="M4 18h12"/><path d="M20 18h0"/><circle cx="18" cy="18" r="2"/>"#
            }
            Icon::Headphones => {
                r#"<path d="M3.5 18v-5a8.5 8.5 0 0 1 17 0v5"/><rect x="3.5" y="14" width="4" height="6.5" rx="1.5"/><rect x="16.5" y="14" width="4" height="6.5" rx="1.5"/>"#
            }
            Icon::HeadphonesOff => {
                r#"<path d="M3.5 18v-5a8.5 8.5 0 0 1 13.7-6.7"/><path d="M20.5 13v5"/><rect x="3.5" y="14" width="4" height="6.5" rx="1.5"/><rect x="16.5" y="14" width="4" height="6.5" rx="1.5"/><path d="M3 3l18 18"/>"#
            }
            Icon::Refresh => {
                r#"<path d="M20 11a8 8 0 0 0-14.7-4.3L3.5 9"/><path d="M3.5 4v5h5"/><path d="M4 13a8 8 0 0 0 14.7 4.3l1.8-2.3"/><path d="M20.5 20v-5h-5"/>"#
            }
            Icon::AtSign => {
                r#"<circle cx="12" cy="12" r="3.8"/><path d="M15.8 8.5v5a2.7 2.7 0 0 0 5.2 1A9 9 0 1 0 17 19.5"/>"#
            }
            Icon::Mail => {
                r#"<rect x="2.5" y="5" width="19" height="14" rx="2"/><path d="M3 6.5l9 6.5 9-6.5"/>"#
            }
            Icon::DoorExit => {
                r#"<path d="M13.5 3.5H6.5v17h7"/><path d="M13.5 3.5l5 1.5v14l-5 1.5z"/><path d="M11 12h.01"/>"#
            }
            Icon::Link => {
                r#"<path d="M10 14a4.2 4.2 0 0 0 6 0l3-3a4.2 4.2 0 0 0-6-6l-1 1"/><path d="M14 10a4.2 4.2 0 0 0-6 0l-3 3a4.2 4.2 0 0 0 6 6l1-1"/>"#
            }
            Icon::ArrowDown => r#"<path d="M12 4v16"/><path d="M5.5 13.5L12 20l6.5-6.5"/>"#,
            Icon::Smartphone => {
                r#"<rect x="6.5" y="2.5" width="11" height="19" rx="2"/><path d="M11 18.5h2"/>"#
            }
            Icon::Alert => {
                r#"<path d="M12 3.5l9.5 16.5h-19z"/><path d="M12 10v4.5"/><path d="M12 17.3v.1"/>"#
            }
            Icon::Ban => r#"<circle cx="12" cy="12" r="9"/><path d="M5.6 5.6l12.8 12.8"/>"#,
            Icon::UserPlus => {
                r#"<circle cx="10" cy="8" r="4"/><path d="M3 20.5a7 7 0 0 1 12.5-4.3"/><path d="M19 14v6"/><path d="M16 17h6"/>"#
            }
            Icon::UserMinus => {
                r#"<circle cx="10" cy="8" r="4"/><path d="M3 20.5a7 7 0 0 1 12.5-4.3"/><path d="M16 17h6"/>"#
            }
            Icon::Help => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M9.5 9.5a2.6 2.6 0 0 1 5 1c0 1.8-2.5 2.2-2.5 4"/><path d="M12 17.3v.1"/>"#
            }
            Icon::Maximize => {
                r#"<path d="M4 9V4h5"/><path d="M20 9V4h-5"/><path d="M4 15v5h5"/><path d="M20 15v5h-5"/>"#
            }
            Icon::Minimize => {
                r#"<path d="M9 4v5H4"/><path d="M15 4v5h5"/><path d="M9 20v-5H4"/><path d="M15 20v-5h5"/>"#
            }
            Icon::Compass => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M15.5 8.5l-2 5-5 2 2-5z"/>"#
            }
            Icon::Retry => r#"<path d="M4 12a8 8 0 1 0 2.3-5.7L4 8.5"/><path d="M4 3.5v5h5"/>"#,
            Icon::Clock => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>"#,
            Icon::Volume => {
                r#"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6"/><path d="M18.5 6.5a7.5 7.5 0 0 1 0 11"/>"#
            }
        }
    }

    pub fn svg(self) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
            self.body()
        )
    }

    pub const ALL: &'static [Icon] = &[
        Icon::Logo,
        Icon::Search,
        Icon::Phone,
        Icon::PhoneOff,
        Icon::Info,
        Icon::Paperclip,
        Icon::Send,
        Icon::Settings,
        Icon::Plus,
        Icon::Minus,
        Icon::Blank,
        Icon::ChevronDown,
        Icon::ChevronRight,
        Icon::ChevronLeft,
        Icon::Close,
        Icon::Check,
        Icon::Mic,
        Icon::MicOff,
        Icon::Video,
        Icon::VideoOff,
        Icon::Play,
        Icon::Pause,
        Icon::Fullscreen,
        Icon::ScreenShare,
        Icon::ScreenShareOff,
        Icon::Smile,
        Icon::Hand,
        Icon::More,
        Icon::Grid,
        Icon::Spotlight,
        Icon::Chat,
        Icon::Users,
        Icon::User,
        Icon::Home,
        Icon::Hash,
        Icon::Lock,
        Icon::Shield,
        Icon::ShieldAlert,
        Icon::ShieldCheck,
        Icon::Reply,
        Icon::Edit,
        Icon::Trash,
        Icon::Pin,
        Icon::Download,
        Icon::File,
        Icon::Image,
        Icon::Copy,
        Icon::LogOut,
        Icon::Bell,
        Icon::BellOff,
        Icon::Eye,
        Icon::EyeOff,
        Icon::Key,
        Icon::Monitor,
        Icon::Keyboard,
        Icon::Sidebar,
        Icon::Palette,
        Icon::Sliders,
        Icon::Headphones,
        Icon::HeadphonesOff,
        Icon::Refresh,
        Icon::AtSign,
        Icon::Mail,
        Icon::DoorExit,
        Icon::Link,
        Icon::ArrowDown,
        Icon::Smartphone,
        Icon::Alert,
        Icon::Ban,
        Icon::UserPlus,
        Icon::UserMinus,
        Icon::Help,
        Icon::Maximize,
        Icon::Minimize,
        Icon::Compass,
        Icon::Retry,
        Icon::Clock,
        Icon::Volume,
    ];
}

/// アイコンを埋め込みで配信する AssetSource
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path
            .strip_prefix("icons/")
            .and_then(|p| p.strip_suffix(".svg"))
            && let Some(icon) = Icon::ALL.iter().find(|i| format!("{i:?}") == name)
        {
            return Ok(Some(Cow::Owned(icon.svg().into_bytes())));
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        if path.trim_end_matches('/') == "icons" {
            return Ok(Icon::ALL.iter().map(|i| i.path()).collect());
        }
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_valid_svg_and_listed() {
        for icon in Icon::ALL {
            let svg = icon.svg();
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
            let loaded = Assets.load(&icon.path()).unwrap().expect("listed");
            assert_eq!(loaded.len(), svg.len());
            // 絵文字や文字グリフを使っていない
            assert!(!svg.contains("<text"));
        }
    }
}
