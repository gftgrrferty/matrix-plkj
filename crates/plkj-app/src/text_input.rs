//! IME 対応のテキスト入力（gpui の examples/input.rs を元に、複数行・折り返し・伏せ字に拡張）。

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    ScrollHandle,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, actions,
    div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    text_input,
    [
        Backspace,
        BackspaceWord,
        Delete,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Enter,
        ShiftEnter,
        CtrlEnter,
        Escape,
        ShowCharacterPalette,
    ]
);

pub const CONTEXT: &str = "TextInput";

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", ShiftEnter, c),
        KeyBinding::new("escape", Escape, c),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-a", SelectAll, c),
        KeyBinding::new("cmd-v", Paste, c),
        KeyBinding::new("cmd-c", Copy, c),
        KeyBinding::new("cmd-x", Cut, c),
        KeyBinding::new("cmd-left", Home, c),
        KeyBinding::new("cmd-right", End, c),
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("alt-backspace", BackspaceWord, c),
        KeyBinding::new("cmd-enter", CtrlEnter, c),
        KeyBinding::new("ctrl-enter", CtrlEnter, c),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, c),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-a", SelectAll, c),
        KeyBinding::new("ctrl-v", Paste, c),
        KeyBinding::new("shift-insert", Paste, c),
        KeyBinding::new("ctrl-c", Copy, c),
        KeyBinding::new("ctrl-x", Cut, c),
        KeyBinding::new("ctrl-left", WordLeft, c),
        KeyBinding::new("ctrl-right", WordRight, c),
        KeyBinding::new("ctrl-backspace", BackspaceWord, c),
        KeyBinding::new("ctrl-enter", CtrlEnter, c),
    ]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Changed,
    Submit,
    Escape,
    /// 空のときに ↑（直前の自分のメッセージを編集する用）
    UpOnEmpty,
    PasteImage {
        bytes: Vec<u8>,
        extension: String,
    },
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    multiline: bool,
    masked: bool,
    /// true: Ctrl+Enter で送信し Enter で改行
    ctrl_enter_submits: bool,
    pub text_color: Hsla,
    pub placeholder_color: Hsla,
    pub cursor_color: Hsla,
    pub selection_color: Hsla,
    /// メンションのピル表示範囲
    pills: Vec<Range<usize>>,
    pub pill_color: Hsla,
    layout: Option<InputLayout>,
    /// 1行入力の横スクロール量
    scroll_x: Pixels,
    is_selecting: bool,
    /// ↑↓ で移動するときの x 座標
    goal_x: Option<Pixels>,
    /// 複数行入力を包むスクロール領域（カーソル追従用）
    pub scroll_handle: ScrollHandle,
    last_scroll_state: Option<(usize, usize)>,
}

struct InputLayout {
    /// (表示テキスト上の開始オフセット, 折り返し済み行)
    paragraphs: Vec<(usize, WrappedLine, Pixels)>,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    scroll_x: Pixels,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(cx: &mut Context<Self>, placeholder: impl Into<SharedString>) -> Self {
        let focus_handle = cx.focus_handle();
        Self {
            focus_handle,
            content: String::new(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            multiline: false,
            masked: false,
            ctrl_enter_submits: false,
            text_color: gpui::black(),
            placeholder_color: gpui::hsla(0., 0., 0.5, 0.6),
            cursor_color: gpui::blue(),
            selection_color: gpui::hsla(0.6, 0.8, 0.5, 0.3),
            pills: Vec::new(),
            pill_color: gpui::hsla(0.6, 0.8, 0.5, 0.35), 
            layout: None,
            scroll_x: px(0.),
            is_selecting: false,
            goal_x: None,
            scroll_handle: ScrollHandle::new(),
            last_scroll_state: None,
        }
    }

    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    pub fn set_ctrl_enter_submits(&mut self, v: bool) {
        self.ctrl_enter_submits = v;
    }

    pub fn set_placeholder(&mut self, p: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = p.into();
        cx.notify();
    }

    pub fn set_colors(&mut self, text: Hsla, placeholder: Hsla, cursor: Hsla, selection: Hsla) {
        self.text_color = text;
        self.placeholder_color = placeholder;
        self.cursor_color = cursor;
        self.selection_color = selection;
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.pills.clear();
        self.content = text.into();
        if !self.multiline {
            self.content = self.content.replace(['\n', '\r'], " ");
        }
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// 内容を消す（パスワード欄は送信後に必ず呼ぶ）
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        // 文字列のメモリを上書きしてから捨てる
        unsafe {
            for b in self.content.as_bytes_mut() {
                *b = 0;
            }
        }
        self.set_text("", cx);
    }

    /// メンションをピル表示で挿入する（名前＋空白）
    pub fn insert_pill(&mut self, text: &str, cx: &mut Context<Self>) {
        let start = self.selected_range.start;
        self.insert(&format!("{text} "), cx);
        self.pills.push(start..start + text.len());
        cx.notify();
    }

    /// 現在のカーソル位置に挿入する
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        let r = self.selected_range.clone();
        self.replace(r, text, cx);
    }

    /// カーソル直前の単語（メンション補完用）
    pub fn word_before_cursor(&self) -> (Range<usize>, &str) {
        let end = self.cursor_offset();
        let start = self.content[..end]
            .rfind(|c: char| c.is_whitespace())
            .map(|i| i + 1)
            .unwrap_or(0);
        (start..end, &self.content[start..end])
    }

    pub fn replace_range(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.replace(range, text, cx);
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let text = if self.multiline {
            text.replace("\r\n", "\n")
        } else {
            text.replace(['\n', '\r'], " ")
        };
        let range = range.start.min(self.content.len())..range.end.min(self.content.len());
        // ピル範囲を編集に追従させる（重なったものは消す）
        let delta = text.len() as isize - (range.end - range.start) as isize;
        self.pills.retain_mut(|p| {
            if p.end <= range.start {
                true
            } else if p.start >= range.end {
                p.start = (p.start as isize + delta) as usize;
                p.end = (p.end as isize + delta) as usize;
                true
            } else {
                false
            }
        });
        self.content.replace_range(range.clone(), &text);
        let pos = range.start + text.len();
        self.selected_range = pos..pos;
        self.selection_reversed = false;
        self.marked_range = None;
        self.goal_x = None;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.previous_word(self.cursor_offset()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.next_word(self.cursor_offset()), window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            cx.emit(InputEvent::UpOnEmpty);
            return;
        }
        if !self.multiline {
            self.move_to(0, window, cx);
            return;
        }
        let target = self.vertical_target(-1).unwrap_or(0);
        self.move_to_keep_goal(target, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            self.move_to(self.content.len(), window, cx);
            return;
        }
        let target = self.vertical_target(1).unwrap_or(self.content.len());
        self.move_to_keep_goal(target, window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        let t = if self.multiline {
            self.vertical_target(-1).unwrap_or(0)
        } else {
            0
        };
        self.select_to(t, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.content.len();
        let t = if self.multiline {
            self.vertical_target(1).unwrap_or(len)
        } else {
            len
        };
        self.select_to(t, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        let c = self.cursor_offset();
        let start = if self.multiline {
            self.content[..c].rfind('\n').map(|i| i + 1).unwrap_or(0)
        } else {
            0
        };
        self.move_to(start, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        let c = self.cursor_offset();
        let end = if self.multiline {
            self.content[c..]
                .find('\n')
                .map(|i| c + i)
                .unwrap_or(self.content.len())
        } else {
            self.content.len()
        };
        self.move_to(end, window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn backspace_word(&mut self, _: &BackspaceWord, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_word(self.cursor_offset());
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        if self.multiline && self.ctrl_enter_submits {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            cx.emit(InputEvent::Submit);
        }
    }

    fn shift_enter(&mut self, _: &ShiftEnter, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            cx.emit(InputEvent::Submit);
        }
    }

    fn ctrl_enter(&mut self, _: &CtrlEnter, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Submit);
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Escape);
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        for entry in item.entries() {
            if let gpui::ClipboardEntry::Image(image) = entry {
                cx.emit(InputEvent::PasteImage {
                    bytes: image.bytes.clone(),
                    extension: image.format.extension().to_string(),
                });
                return;
            }
        }
        if let Some(text) = item.text() {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.focus(&self.focus_handle, cx);
        let idx = self.index_for_mouse_position(event.position);
        if event.click_count >= 2 {
            // ダブルクリックで単語選択
            let start = self.previous_word(idx.min(self.content.len()));
            let end = self.next_word(idx);
            self.selected_range = start.min(idx)..end.max(idx);
            self.selection_reversed = false;
            cx.notify();
            return;
        }
        if event.modifiers.shift {
            self.select_to(idx, window, cx);
        } else {
            self.move_to(idx, window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to_keep_goal(offset, window, cx);
    }

    fn move_to_keep_goal(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    // ---- 表示テキストとの対応（伏せ字のときだけ異なる） ----

    fn display_text(&self) -> String {
        if self.masked {
            "•".repeat(self.content.chars().count())
        } else {
            self.content.clone()
        }
    }

    fn to_display(&self, offset: usize) -> usize {
        if self.masked {
            self.content[..offset.min(self.content.len())]
                .chars()
                .count()
                * '•'.len_utf8()
        } else {
            offset
        }
    }

    fn from_display(&self, offset: usize) -> usize {
        if self.masked {
            let n = offset / '•'.len_utf8();
            self.content
                .char_indices()
                .nth(n)
                .map(|(i, _)| i)
                .unwrap_or(self.content.len())
        } else {
            offset.min(self.content.len())
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        let Some(layout) = &self.layout else { return 0 };
        let mut local = position - layout.bounds.origin;
        local.x += layout.scroll_x;
        if local.y < px(0.) {
            return 0;
        }
        let mut y = px(0.);
        for (start, line, height) in &layout.paragraphs {
            if local.y < y + *height {
                let p = point(local.x.max(px(0.)), local.y - y);
                let ix = match line.closest_index_for_position(p, layout.line_height) {
                    Ok(i) | Err(i) => i,
                };
                return self.from_display(start + ix);
            }
            y += *height;
        }
        self.content.len()
    }

    fn position_for_display_index(&self, idx: usize) -> Option<Point<Pixels>> {
        let layout = self.layout.as_ref()?;
        let mut y = px(0.);
        for (i, (start, line, height)) in layout.paragraphs.iter().enumerate() {
            let end = start + line.len();
            let last = i + 1 == layout.paragraphs.len();
            if idx >= *start && (idx <= end || last) {
                let p = line.position_for_index(idx.min(end) - start, layout.line_height)?;
                return Some(point(p.x - layout.scroll_x, p.y + y));
            }
            y += *height;
        }
        Some(point(px(0.), px(0.)))
    }

    fn vertical_target(&mut self, dir: i32) -> Option<usize> {
        let lh = self.layout.as_ref()?.line_height;
        let cur = self.position_for_display_index(self.to_display(self.cursor_offset()))?;
        let x = *self.goal_x.get_or_insert(cur.x);
        let y = cur.y + lh * (dir as f32) + lh / 2.;
        let origin = self.layout.as_ref()?.bounds.origin;
        let total: Pixels = self
            .layout
            .as_ref()?
            .paragraphs
            .iter()
            .map(|p| p.2)
            .fold(px(0.), |a, b| a + b);
        if y < px(0.) {
            return Some(0);
        }
        if y > total {
            return Some(self.content.len());
        }
        Some(self.index_for_mouse_position(point(origin.x + x, origin.y + y)))
    }

    // ---- UTF-16 変換 ----

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.content.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn previous_word(&self, offset: usize) -> usize {
        self.content
            .split_word_bound_indices()
            .rev()
            .find_map(|(idx, w)| (idx < offset && !w.trim().is_empty()).then_some(idx))
            .unwrap_or(0)
    }

    fn next_word(&self, offset: usize) -> usize {
        self.content
            .split_word_bound_indices()
            .find_map(|(idx, w)| {
                (idx + w.len() > offset && !w.trim().is_empty()).then_some(idx + w.len())
            })
            .unwrap_or(self.content.len())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        if self.masked {
            return Some("•".repeat(self.content[range].chars().count()));
        }
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.replace(range, new_text, cx);
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.content.replace_range(range.clone(), new_text);
        self.marked_range = if new_text.is_empty() {
            None
        } else {
            Some(range.start..range.start + new_text.len())
        };
        let start16 = self.offset_to_utf16(range.start);
        let len16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|s| {
                self.range_from_utf16(&(start16 + s.start.min(len16)..start16 + s.end.min(len16)))
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let lh = self.layout.as_ref()?.line_height;
        let a = self.position_for_display_index(self.to_display(range.start))?;
        let b = self.position_for_display_index(self.to_display(range.end))?;
        Some(Bounds::from_corners(
            point(bounds.left() + a.x, bounds.top() + a.y),
            point(
                bounds.left() + b.x.max(a.x + px(1.)),
                bounds.top() + b.y.max(a.y) + lh,
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let idx = self.index_for_mouse_position(p);
        Some(self.offset_to_utf16(idx))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    paragraphs: Vec<(usize, WrappedLine, Pixels)>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
    pills: Vec<PaintQuad>,
    display: String,
    line_height: Pixels,
    scroll_x: Pixels,
    cursor_y: Pixels,
}

fn shape(
    display: &str,
    input: &TextInput,
    window: &mut Window,
    width: Option<Pixels>,
) -> (Vec<(usize, WrappedLine, Pixels)>, Pixels) {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = window.line_height();
    let (text, color): (SharedString, Hsla) = if display.is_empty() {
        (input.placeholder.clone(), input.placeholder_color)
    } else {
        (display.to_string().into(), input.text_color)
    };
    let base = TextRun {
        len: text.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs: Vec<TextRun> = match (&input.marked_range, display.is_empty()) {
        (Some(m), false) => {
            let (ms, me) = (input.to_display(m.start), input.to_display(m.end));
            vec![
                TextRun {
                    len: ms,
                    ..base.clone()
                },
                TextRun {
                    len: me - ms,
                    underline: Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..base.clone()
                },
                TextRun {
                    len: text.len() - me,
                    ..base
                },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect()
        }
        _ => vec![base],
    };
    let wrap = if input.multiline { width } else { None };
    let lines = window
        .text_system()
        .shape_text(text.clone(), font_size, &runs, wrap, None)
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut start = 0;
    for line in lines {
        let rows = line.wrap_boundaries().len() + 1;
        let h = line_height * rows as f32;
        let len = line.len();
        out.push((start, line, h));
        start += len + 1;
    }
    if out.is_empty() {
        out.push((0, WrappedLine::default(), line_height));
    }
    (out, line_height)
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let input = self.input.clone();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let multiline = input.read(cx).multiline;
        if !multiline {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                gpui::AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let input = input.read(cx);
            let display = input.display_text();
            let (paras, lh) = shape(&display, input, window, width);
            let h: Pixels = paras.iter().map(|p| p.2).fold(px(0.), |a, b| a + b);
            size(width.unwrap_or(px(100.)), h.max(lh))
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PrepaintState {
        let input = self.input.read(cx);
        let display = input.display_text();
        // 1行入力は折り返さず横にスクロールする
        let wrap = if input.multiline {
            Some(bounds.size.width)
        } else {
            None
        };
        let (paragraphs, line_height) = shape(&display, input, window, wrap);
        // カーソルと選択範囲は表示テキスト上の位置で計算する
        let pos_of = |idx: usize| -> Point<Pixels> {
            let mut y = px(0.);
            for (i, (start, line, h)) in paragraphs.iter().enumerate() {
                let end = start + line.len();
                if idx >= *start && (idx <= end || i + 1 == paragraphs.len()) {
                    let p = line
                        .position_for_index(idx.min(end) - start, line_height)
                        .unwrap_or_default();
                    return point(p.x, p.y + y);
                }
                y += *h;
            }
            point(px(0.), px(0.))
        };
        let sel = input.selected_range.clone();
        let mut scroll_x = px(0.);
        if !input.multiline && !display.is_empty() {
            let text_w = paragraphs.first().map(|p| p.1.width()).unwrap_or_default();
            let cur_x = pos_of(input.to_display(input.cursor_offset())).x;
            let view_w = bounds.size.width - px(2.);
            scroll_x = input.scroll_x;
            if cur_x < scroll_x {
                scroll_x = cur_x;
            } else if cur_x > scroll_x + view_w {
                scroll_x = cur_x - view_w;
            }
            scroll_x = scroll_x.min((text_w - view_w).max(px(0.))).max(px(0.));
        }
        let pos_of = |idx: usize| -> Point<Pixels> {
            let p = pos_of(idx);
            point(p.x - scroll_x, p.y)
        };
        let (cursor, selections) = if sel.is_empty() {
            let p = if display.is_empty() {
                point(px(0.), px(0.))
            } else {
                pos_of(input.to_display(input.cursor_offset()))
            };
            (
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + p.x, bounds.top() + p.y),
                        size(px(1.5), line_height),
                    ),
                    input.cursor_color,
                )),
                vec![],
            )
        } else {
            let a = pos_of(input.to_display(sel.start));
            let b = pos_of(input.to_display(sel.end));
            let mut quads = Vec::new();
            if a.y == b.y {
                quads.push(fill(
                    Bounds::from_corners(
                        point(bounds.left() + a.x, bounds.top() + a.y),
                        point(bounds.left() + b.x, bounds.top() + a.y + line_height),
                    ),
                    input.selection_color,
                ));
            } else {
                quads.push(fill(
                    Bounds::from_corners(
                        point(bounds.left() + a.x, bounds.top() + a.y),
                        point(bounds.right(), bounds.top() + a.y + line_height),
                    ),
                    input.selection_color,
                ));
                if b.y > a.y + line_height {
                    quads.push(fill(
                        Bounds::from_corners(
                            point(bounds.left(), bounds.top() + a.y + line_height),
                            point(bounds.right(), bounds.top() + b.y),
                        ),
                        input.selection_color,
                    ));
                }
                quads.push(fill(
                    Bounds::from_corners(
                        point(bounds.left(), bounds.top() + b.y),
                        point(bounds.left() + b.x, bounds.top() + b.y + line_height),
                    ),
                    input.selection_color,
                ));
            }
            (None, quads)
        };
        let pills = input
            .pills
            .iter()
            .map(|p| {
                let a = pos_of(input.to_display(p.start));
                let b = pos_of(input.to_display(p.end));
                let mut q = fill(
                    Bounds::from_corners(
                        point(bounds.left() + a.x - px(3.), bounds.top() + a.y),
                        point(bounds.left() + b.x + px(3.), bounds.top() + a.y + line_height),
                    ),
                    input.pill_color,
                );
                q.corner_radii = gpui::Corners::all(px(8.));
                q
            })
            .collect();
        let cursor_y = if display.is_empty() {
            px(0.)
        } else {
            pos_of(input.to_display(input.cursor_offset())).y
        };
        PrepaintState {
            paragraphs,
            cursor,
            selections,
            pills,
            display,
            line_height,
            scroll_x,
            cursor_y,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for q in prepaint.pills.drain(..) {
            window.paint_quad(q);
        }
        for q in prepaint.selections.drain(..) {
            window.paint_quad(q);
        }
        let scroll_x = prepaint.scroll_x;
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            let mut y = px(0.);
            for (_, line, h) in &prepaint.paragraphs {
                let _ = line.paint(
                    point(bounds.left() - scroll_x, bounds.top() + y),
                    prepaint.line_height,
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                y += *h;
            }
        });
        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }
        let paragraphs = std::mem::take(&mut prepaint.paragraphs);
        let _ = std::mem::take(&mut prepaint.display);
        let line_height = prepaint.line_height;
        let cursor_y = prepaint.cursor_y;
        self.input.update(cx, |input, _| {
            input.scroll_x = scroll_x;
            input.layout = Some(InputLayout {
                paragraphs,
                bounds,
                line_height,
                scroll_x,
            });
            // カーソル移動・入力のときだけ、カーソルが見える位置へスクロールを追従させる
            // （ホイールで手動スクロールしたときは戻さない）
            if input.multiline {
                let state = (input.cursor_offset(), input.content.len());
                if input.last_scroll_state != Some(state) {
                    input.last_scroll_state = Some(state);
                    let viewport_h = input.scroll_handle.bounds().size.height;
                    if viewport_h > px(0.) {
                        let offset = input.scroll_handle.offset();
                        let top = -offset.y;
                        let bottom = top + viewport_h;
                        let new_top = if cursor_y < top {
                            cursor_y
                        } else if cursor_y + line_height > bottom {
                            cursor_y + line_height - viewport_h
                        } else {
                            top
                        };
                        let max_top = (bounds.size.height - viewport_h).max(px(0.));
                        let new_top = new_top.min(max_top).max(px(0.));
                        if new_top != top {
                            input
                                .scroll_handle
                                .set_offset(point(offset.x, -new_top));
                        }
                    }
                }
            }
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .w_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::backspace_word))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::shift_enter))
            .on_action(cx.listener(Self::ctrl_enter))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { input: cx.entity() })
    }
}
