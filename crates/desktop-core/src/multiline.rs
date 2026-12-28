//! Native multiline text editor widget built on standard `fill_text` / `fill_quad`
//! rendering (Menlo, native cursor/selection/clipboard, virtualized visible-line
//! drawing). Used in place of `text_editor` for reliable native rendering.

use std::marker::PhantomData;

use iced::advanced::clipboard::Kind as ClipboardKind;
use iced::advanced::widget::tree;
use iced::advanced::{self, layout, mouse, renderer, text, Layout, Shell, Text, Widget};
use iced::alignment;
use iced::keyboard::{self, key::Named, Key};
use iced::{Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size};

use crate::theme;

const FONT_SIZE: f32 = 13.0;
const LINE_HEIGHT: f32 = 18.5;
const PAD: f32 = 9.0;
const CHAR_ADVANCE: f32 = FONT_SIZE * 0.60205;

struct EditorState {
    cursor: usize,
    anchor: usize,
    focused: bool,
    dragging: bool,
    scroll_y: f32,
    scroll_x: f32,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            cursor: 0,
            anchor: 0,
            focused: false,
            dragging: false,
            scroll_y: 0.0,
            scroll_x: 0.0,
        }
    }
}

fn floor_boundary(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_boundary(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn prev_boundary(text: &str, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    floor_boundary(text, pos - 1)
}

fn next_boundary(text: &str, pos: usize) -> usize {
    if pos >= text.len() {
        return text.len();
    }
    ceil_boundary(text, pos + 1)
}

fn line_start(text: &str, pos: usize) -> usize {
    text.get(..pos)
        .and_then(|s| s.rfind('\n'))
        .map(|i| i + 1)
        .unwrap_or(0)
}

fn line_end(text: &str, pos: usize) -> usize {
    text.get(pos..)
        .and_then(|s| s.find('\n'))
        .map(|i| pos + i)
        .unwrap_or(text.len())
}

fn lines_with_offsets(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    for seg in text.split('\n') {
        out.push((start, seg));
        start += seg.len() + 1;
    }
    out
}

fn selection_range(state: &EditorState) -> Option<(usize, usize)> {
    if state.cursor == state.anchor {
        None
    } else {
        Some((
            state.cursor.min(state.anchor),
            state.cursor.max(state.anchor),
        ))
    }
}

fn byte_offset_at_x(line: &str, line_start_byte: usize, x: f32) -> usize {
    if x <= 0.0 {
        return line_start_byte;
    }
    let mut acc = 0.0;
    for (i, c) in line.char_indices() {
        let w = char_w(c);
        if x < acc + w * 0.5 {
            return line_start_byte + i;
        }
        acc += w;
    }
    line_start_byte + line.len()
}

fn char_w(c: char) -> f32 {
    if c == '\t' {
        CHAR_ADVANCE * 2.0
    } else if c.is_ascii() {
        CHAR_ADVANCE
    } else {
        FONT_SIZE
    }
}

fn prefix_width(s: &str) -> f32 {
    s.chars().map(char_w).sum()
}

pub struct NativeEditor<'a, Message, Renderer> {
    value: &'a str,
    placeholder: &'a str,
    height: f32,
    dark: bool,
    on_change: Box<dyn Fn(String) -> Message + 'a>,
    _marker: PhantomData<fn() -> Renderer>,
}

pub fn native_editor<'a, Message: 'a>(
    value: &'a str,
    placeholder: &'a str,
    height: f32,
    dark: bool,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    Element::new(NativeEditor::<Message, iced::Renderer> {
        value,
        placeholder,
        height,
        dark,
        on_change: Box::new(on_change),
        _marker: PhantomData,
    })
}

impl<'a, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for NativeEditor<'a, Message, Renderer>
where
    Renderer: advanced::Renderer + text::Renderer<Font = Font>,
{
    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Fixed(self.height),
        }
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<EditorState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(EditorState::default())
    }

    fn layout(
        &mut self,
        tree: &mut tree::Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<EditorState>();
        state.cursor = floor_boundary(self.value, state.cursor);
        state.anchor = floor_boundary(self.value, state.anchor);
        let lines = lines_with_offsets(self.value);
        let max_scroll_y = (lines.len() as f32 * LINE_HEIGHT - (self.height - 2.0 * PAD)).max(0.0);
        state.scroll_y = state.scroll_y.clamp(0.0, max_scroll_y);
        let size = limits.resolve(
            Length::Fill,
            Length::Fixed(self.height),
            Size::new(300.0, self.height),
        );
        layout::Node::new(size)
    }

    fn draw(
        &self,
        tree: &tree::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let _ = theme;
        let state = tree.state.downcast_ref::<EditorState>();
        let bounds = layout.bounds();
        let t = palette_for(self.dark);

        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border {
                    color: if state.focused { t.accent } else { t.border },
                    width: 1.0,
                    radius: theme::rounded(6.0),
                },
                ..Default::default()
            },
            t.field_bg,
        );

        let inner = Rectangle {
            x: bounds.x + PAD,
            y: bounds.y + PAD,
            width: (bounds.width - 2.0 * PAD).max(1.0),
            height: (bounds.height - 2.0 * PAD).max(1.0),
        };
        if inner.height <= 1.0 {
            return;
        }

        let lines = lines_with_offsets(self.value);
        let line_count = lines.len().max(1);
        let max_scroll_y = (line_count as f32 * LINE_HEIGHT - inner.height).max(0.0);
        let scroll_y = state.scroll_y.clamp(0.0, max_scroll_y);

        // Compute max visible width cheaply for horizontal clamp.
        let mut max_w = 0.0_f32;
        for (_, l) in &lines {
            let w = prefix_width(l);
            if w > max_w {
                max_w = w;
            }
        }
        let max_scroll_x = (max_w - inner.width + 40.0).max(0.0);
        let scroll_x = state.scroll_x.clamp(0.0, max_scroll_x);

        let first = ((scroll_y / LINE_HEIGHT).floor() as usize).min(line_count.saturating_sub(1));
        let last = (((scroll_y + inner.height) / LINE_HEIGHT).ceil() as usize + 1).min(line_count);

        renderer.with_layer(bounds, |r| {
            // Selection quads first so text draws on top.
            if let Some((s, e)) = selection_range(state) {
                for (i, &(line_start_byte, line_text)) in
                    lines.iter().enumerate().take(last).skip(first)
                {
                    let line_end_byte = line_start_byte + line_text.len();
                    let line_y = inner.y + i as f32 * LINE_HEIGHT - scroll_y;
                    let a = s.max(line_start_byte);
                    let b = e.min(line_end_byte);
                    if b < a {
                        continue;
                    }
                    let x0 = prefix_width(&line_text[..a - line_start_byte]);
                    let mut w = prefix_width(&line_text[..b - line_start_byte]) - x0;
                    if s < line_end_byte && e > line_end_byte && b == line_end_byte {
                        w += char_w(' ') * 0.5; // newline selection marker
                    }
                    if w < 3.0 {
                        w = 3.0;
                    }
                    let rx = inner.x - scroll_x + x0;
                    if rx + w < inner.x || rx > inner.x + inner.width {
                        continue;
                    }
                    r.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x: rx.max(inner.x),
                                y: line_y,
                                width: w,
                                height: LINE_HEIGHT,
                            },
                            ..Default::default()
                        },
                        t.selection_bg,
                    );
                }
            }

            if self.value.is_empty() {
                r.fill_text(
                    make_text(
                        self.placeholder.to_string(),
                        Size::new(inner.width, LINE_HEIGHT),
                    ),
                    inner.position(),
                    t.placeholder,
                    inner,
                );
            } else {
                for (i, (_, line_text)) in lines.iter().enumerate().take(last).skip(first) {
                    let line_y = inner.y + i as f32 * LINE_HEIGHT - scroll_y;
                    let w = (prefix_width(line_text) + 8.0).max(8.0);
                    let text_pos = Point::new(inner.x - scroll_x, line_y);
                    r.fill_text(
                        make_text(line_text.to_string(), Size::new(w, LINE_HEIGHT)),
                        text_pos,
                        t.text,
                        inner,
                    );
                }
            }

            // Cursor bar.
            if state.focused {
                let cursor = floor_boundary(self.value, state.cursor.min(self.value.len()));
                let ls = line_start(self.value, cursor);
                let li = self.value[..ls].bytes().filter(|b| *b == b'\n').count();
                let cx = prefix_width(&self.value[ls..cursor]);
                let line_y = inner.y + li as f32 * LINE_HEIGHT - scroll_y;
                let rx = inner.x - scroll_x + cx;
                if line_y + LINE_HEIGHT > inner.y && line_y < inner.y + inner.height {
                    r.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x: rx,
                                y: line_y + 1.0,
                                width: 1.6,
                                height: LINE_HEIGHT - 2.0,
                            },
                            ..Default::default()
                        },
                        t.accent,
                    );
                }
            }
        });

        // Native-looking vertical scrollbar thumb when content overflows.
        let content_h = line_count as f32 * LINE_HEIGHT;
        if content_h > inner.height + 4.0 {
            let track_w = 7.0;
            let track_x = bounds.position().x + bounds.size().width - track_w - 3.0;
            let ratio = inner.height / content_h;
            let thumb_h = (inner.height * ratio).clamp(28.0, inner.height);
            let thumb_y = inner.y + (inner.height - thumb_h) * (scroll_y / max_scroll_y.max(1.0));
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: track_x,
                        y: thumb_y,
                        width: track_w,
                        height: thumb_h,
                    },
                    border: Border {
                        radius: theme::rounded(4.0),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                t.scrollbar,
            );
        }
    }

    fn update(
        &mut self,
        tree: &mut tree::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn advanced::Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<EditorState>();
        let bounds = layout.bounds();
        let inner = Rectangle {
            x: bounds.x + PAD,
            y: bounds.y + PAD,
            width: (bounds.width - 2.0 * PAD).max(1.0),
            height: (bounds.height - 2.0 * PAD).max(1.0),
        };

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_over(bounds) {
                    let lines = lines_with_offsets(self.value);
                    let li = (((pos.y - inner.y + state.scroll_y) / LINE_HEIGHT).floor() as isize)
                        .clamp(0, lines.len().saturating_sub(1) as isize)
                        as usize;
                    let (lsb, ltext) = lines.get(li).copied().unwrap_or((0, ""));
                    let byte_pos = byte_offset_at_x(ltext, lsb, pos.x - inner.x + state.scroll_x);
                    state.cursor = byte_pos;
                    state.anchor = byte_pos;
                    state.focused = true;
                    state.dragging = true;
                    shell.capture_event();
                    shell.request_redraw();
                } else if state.focused {
                    state.focused = false;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.dragging = false;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.dragging {
                    if let Some(pos) = cursor
                        .position_over(bounds)
                        .or_else(|| cursor.position().filter(|p| bounds.contains(*p)))
                    {
                        let lines = lines_with_offsets(self.value);
                        let li = (((pos.y - inner.y + state.scroll_y) / LINE_HEIGHT).floor()
                            as isize)
                            .clamp(0, lines.len().saturating_sub(1) as isize)
                            as usize;
                        let (lsb, ltext) = lines.get(li).copied().unwrap_or((0, ""));
                        state.cursor =
                            byte_offset_at_x(ltext, lsb, pos.x - inner.x + state.scroll_x);
                        shell.request_redraw();
                        shell.capture_event();
                    }
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if cursor.is_over(bounds) {
                    let dy = match delta {
                        mouse::ScrollDelta::Lines { x, y } => {
                            (y * LINE_HEIGHT * 3.0, x * CHAR_ADVANCE * 3.0)
                        }
                        mouse::ScrollDelta::Pixels { x, y } => (*y, *x),
                    };
                    let max_scroll_y = (lines_with_offsets(self.value).len() as f32 * LINE_HEIGHT
                        - inner.height)
                        .max(0.0);
                    state.scroll_y = (state.scroll_y - dy.0).clamp(0.0, max_scroll_y);
                    state.scroll_x = (state.scroll_x - dy.1).max(0.0);
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text: key_text,
                ..
            }) if state.focused => {
                let cmd = modifiers.command();
                if cmd {
                    if let Key::Character(c) = key {
                        match c.to_lowercase().as_str() {
                            "a" => {
                                state.anchor = 0;
                                state.cursor = self.value.len();
                                shell.capture_event();
                                shell.request_redraw();
                                return;
                            }
                            "c" => {
                                if let Some((s, e)) = selection_range(state) {
                                    if e <= self.value.len() {
                                        clipboard.write(
                                            ClipboardKind::Standard,
                                            self.value[s..e].to_string(),
                                        );
                                    }
                                }
                                shell.capture_event();
                                return;
                            }
                            "x" => {
                                if let Some((s, e)) = selection_range(state) {
                                    clipboard.write(
                                        ClipboardKind::Standard,
                                        self.value[s..e].to_string(),
                                    );
                                    let next = format!("{}{}", &self.value[..s], &self.value[e..]);
                                    state.cursor = s;
                                    state.anchor = s;
                                    shell.publish((self.on_change)(next));
                                    shell.capture_event();
                                    shell.request_redraw();
                                }
                                return;
                            }
                            "v" => {
                                if let Some(paste) = clipboard.read(ClipboardKind::Standard) {
                                    let (s, e) = selection_range(state)
                                        .unwrap_or((state.cursor, state.cursor));
                                    let next = format!(
                                        "{}{}{}",
                                        &self.value[..s],
                                        paste,
                                        &self.value[e..]
                                    );
                                    state.cursor = s + paste.len();
                                    state.anchor = state.cursor;
                                    shell.publish((self.on_change)(next));
                                }
                                shell.capture_event();
                                shell.request_redraw();
                                return;
                            }
                            _ => return, // leave Cmd+S, Cmd+R etc. to app shortcuts
                        }
                    }
                    return;
                }

                let shift = modifiers.shift();
                match key {
                    Key::Named(named) => {
                        let cursor = floor_boundary(self.value, state.cursor);
                        match named {
                            Named::ArrowLeft => {
                                if selection_range(state).is_some() && !shift {
                                    let (s, _) = selection_range(state).unwrap();
                                    state.cursor = s;
                                    state.anchor = state.cursor;
                                } else {
                                    state.cursor = prev_boundary(self.value, cursor);
                                    if !shift {
                                        state.anchor = state.cursor;
                                    }
                                }
                            }
                            Named::ArrowRight => {
                                if selection_range(state).is_some() && !shift {
                                    let (_, e) = selection_range(state).unwrap();
                                    state.cursor = e;
                                    state.anchor = state.cursor;
                                } else {
                                    state.cursor = next_boundary(self.value, cursor);
                                    if !shift {
                                        state.anchor = state.cursor;
                                    }
                                }
                            }
                            Named::ArrowUp | Named::ArrowDown => {
                                let delta_line = if matches!(named, Named::ArrowUp) {
                                    -1
                                } else {
                                    1
                                };
                                let ls = line_start(self.value, cursor);
                                let col_chars = self.value[ls..cursor].chars().count();
                                let cur_line =
                                    self.value[..ls].bytes().filter(|b| *b == b'\n').count()
                                        as isize;
                                let lines = lines_with_offsets(self.value);
                                let target_line = (cur_line + delta_line)
                                    .clamp(0, lines.len().saturating_sub(1) as isize)
                                    as usize;
                                let (lsb, ltext) = lines[target_line];
                                let byte_off = ltext
                                    .char_indices()
                                    .nth(col_chars)
                                    .map(|(i, _)| i)
                                    .unwrap_or(ltext.len());
                                state.cursor = lsb + byte_off;
                                if !shift {
                                    state.anchor = state.cursor;
                                }
                            }
                            Named::Home => {
                                state.cursor = line_start(self.value, cursor);
                                if !shift {
                                    state.anchor = state.cursor;
                                }
                            }
                            Named::End => {
                                state.cursor = line_end(self.value, cursor);
                                if !shift {
                                    state.anchor = state.cursor;
                                }
                            }
                            Named::PageUp | Named::PageDown => {
                                let visible_lines =
                                    (inner.height / LINE_HEIGHT).floor().max(1.0) as i32;
                                let delta_line = if matches!(named, Named::PageUp) {
                                    -visible_lines
                                } else {
                                    visible_lines
                                };
                                let ls = line_start(self.value, cursor);
                                let col_chars = self.value[ls..cursor].chars().count();
                                let cur_line =
                                    self.value[..ls].bytes().filter(|b| *b == b'\n').count() as i32;
                                let lines = lines_with_offsets(self.value);
                                let target_line = (cur_line + delta_line)
                                    .clamp(0, lines.len().saturating_sub(1) as i32)
                                    as usize;
                                let (lsb, ltext) = lines[target_line];
                                let byte_off = ltext
                                    .char_indices()
                                    .nth(col_chars)
                                    .map(|(i, _)| i)
                                    .unwrap_or(ltext.len());
                                state.cursor = lsb + byte_off;
                                if !shift {
                                    state.anchor = state.cursor;
                                }
                            }
                            Named::Backspace => {
                                if let Some((s, e)) = selection_range(state) {
                                    let next = format!("{}{}", &self.value[..s], &self.value[e..]);
                                    state.cursor = s;
                                    state.anchor = s;
                                    shell.publish((self.on_change)(next));
                                } else if cursor > 0 {
                                    let prev = prev_boundary(self.value, cursor);
                                    let next =
                                        format!("{}{}", &self.value[..prev], &self.value[cursor..]);
                                    state.cursor = prev;
                                    state.anchor = prev;
                                    shell.publish((self.on_change)(next));
                                }
                            }
                            Named::Delete => {
                                if let Some((s, e)) = selection_range(state) {
                                    let next = format!("{}{}", &self.value[..s], &self.value[e..]);
                                    state.cursor = s;
                                    state.anchor = s;
                                    shell.publish((self.on_change)(next));
                                } else if cursor < self.value.len() {
                                    let nxt = next_boundary(self.value, cursor);
                                    let next =
                                        format!("{}{}", &self.value[..cursor], &self.value[nxt..]);
                                    shell.publish((self.on_change)(next));
                                }
                            }
                            Named::Enter => {
                                let (s, e) =
                                    selection_range(state).unwrap_or((state.cursor, state.cursor));
                                let insert = "\n";
                                let next =
                                    format!("{}{}{}", &self.value[..s], insert, &self.value[e..]);
                                state.cursor = s + insert.len();
                                state.anchor = state.cursor;
                                shell.publish((self.on_change)(next));
                            }
                            Named::Tab => {
                                let (s, e) =
                                    selection_range(state).unwrap_or((state.cursor, state.cursor));
                                let insert = "  ";
                                let next =
                                    format!("{}{}{}", &self.value[..s], insert, &self.value[e..]);
                                state.cursor = s + insert.len();
                                state.anchor = state.cursor;
                                shell.publish((self.on_change)(next));
                            }
                            Named::Escape => {
                                state.focused = false;
                            }
                            _ => return,
                        }

                        // Keep cursor line in view vertically and horizontally.
                        ensure_cursor_visible(state, self.value, inner.size());
                        shell.request_redraw();
                        shell.capture_event();
                    }
                    _ => {
                        if !modifiers.alt() {
                            if let Some(t) = key_text {
                                let filtered: String = t
                                    .chars()
                                    .filter(|c| !c.is_control() || *c == '\n')
                                    .collect();
                                if !filtered.is_empty() {
                                    let (s, e) = selection_range(state)
                                        .unwrap_or((state.cursor, state.cursor));
                                    let next = format!(
                                        "{}{}{}",
                                        &self.value[..s],
                                        filtered,
                                        &self.value[e..]
                                    );
                                    state.cursor = s + filtered.len();
                                    state.anchor = state.cursor;
                                    ensure_cursor_visible(state, &next, inner.size());
                                    shell.publish((self.on_change)(next));
                                    shell.capture_event();
                                    shell.request_redraw();
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &tree::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }
}

fn ensure_cursor_visible(state: &mut EditorState, value: &str, inner_size: Size) {
    let cursor = floor_boundary(value, state.cursor);
    let ls = line_start(value, cursor);
    let line_idx = value[..ls].bytes().filter(|b| *b == b'\n').count();
    let line_top = line_idx as f32 * LINE_HEIGHT;
    if line_top < state.scroll_y {
        state.scroll_y = line_top;
    } else if line_top + LINE_HEIGHT > state.scroll_y + inner_size.height {
        state.scroll_y = (line_top + LINE_HEIGHT - inner_size.height).max(0.0);
    }
    let cx = prefix_width(&value[ls..cursor]);
    if cx < state.scroll_x {
        state.scroll_x = cx.max(0.0);
    } else if cx > state.scroll_x + inner_size.width - 20.0 {
        state.scroll_x = cx - inner_size.width + 24.0;
    }
}

fn make_text(content: String, bounds: Size) -> Text<String, Font> {
    Text {
        content,
        bounds,
        size: Pixels(FONT_SIZE),
        line_height: text::LineHeight::Absolute(Pixels(LINE_HEIGHT)),
        font: theme::mono_font(),
        align_x: text::Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    }
}

struct Palette {
    field_bg: Color,
    border: Color,
    accent: Color,
    text: Color,
    placeholder: Color,
    selection_bg: Color,
    scrollbar: Color,
}

fn palette_for(dark: bool) -> Palette {
    let t = theme::tokens(dark);
    Palette {
        field_bg: t.field_bg,
        border: t.push_border,
        accent: t.accent,
        text: t.text_primary,
        placeholder: t.text_tertiary,
        selection_bg: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.32),
        scrollbar: t.scrollbar,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multibyte_boundaries_never_split_chars() {
        let s = "配装 1\nabc\n劲";
        for pos in 0..=s.len() {
            let fl = floor_boundary(s, pos);
            assert!(s.is_char_boundary(fl));
            let ce = ceil_boundary(s, pos);
            assert!(s.is_char_boundary(ce));
            assert!(s.is_char_boundary(prev_boundary(s, pos)));
            assert!(s.is_char_boundary(next_boundary(s, pos)));
        }
        let lines = lines_with_offsets(s);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], (9, "abc"));
        assert_eq!(line_start(s, 10), 9);
        assert_eq!(line_end(s, 10), 12);
        assert_eq!(byte_offset_at_x("abc", 10, 100.0), 13);
        assert_eq!(byte_offset_at_x("abc", 10, -5.0), 10);
    }
}
