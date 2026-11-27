use std::time::Duration;

use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, Font, FontStyle, FontWeight, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    ScrollWheelEvent, StrikethroughStyle, Styled, Task, TextRun, UnderlineStyle, Window, Bounds, canvas, div, fill, font, point,
    px, size, outline, BorderStyle,
};
use orca_terminal::alacritty_terminal::grid::Dimensions;
use orca_terminal::alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use orca_terminal::alacritty_terminal::selection::{Selection, SelectionType};
use orca_terminal::alacritty_terminal::term::TermMode;
use orca_terminal::alacritty_terminal::term::cell::Flags;
use orca_terminal::alacritty_terminal::vte::ansi::{CursorShape, Rgb};
use orca_terminal::input::{Mods, encode_key};
use orca_terminal::palette::TerminalPalette;
use orca_terminal::{SessionEvent, TerminalSession, TerminalSize};

use crate::actions::{ClearScrollback, Copy, Paste, SendBackTab, SendTab};

pub enum TerminalEvent {
    TitleChanged,
    Exited,
    Focused,
}

#[derive(Clone)]
pub struct TerminalStyle {
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub palette: TerminalPalette,
}

pub struct TerminalView {
    session: TerminalSession,
    focus: FocusHandle,
    pub title: String,
    pub exited: bool,
    style: TerminalStyle,
    cell: Option<(Pixels, Pixels)>,
    origin: Point<Pixels>,
    selecting: bool,
    scroll_remainder: f32,
    _events: Task<()>,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn hsla(c: Rgb) -> Hsla {
    gpui::Rgba { r: c.r as f32 / 255.0, g: c.g as f32 / 255.0, b: c.b as f32 / 255.0, a: 1.0 }.into()
}

struct PaintRun {
    row: usize,
    col: usize,
    text: String,
    font: Font,
    color: Hsla,
    underline: bool,
    strike: bool,
}

struct PaintRect {
    row: usize,
    col: usize,
    cells: usize,
    color: Hsla,
}

struct Frame {
    cell: (Pixels, Pixels),
    font_size: Pixels,
    runs: Vec<PaintRun>,
    rects: Vec<PaintRect>,
    cursor: Option<(usize, usize, CursorShape, Hsla)>,
    focused: bool,
}

impl TerminalView {
    pub fn new(
        session: TerminalSession,
        events: flume::Receiver<SessionEvent>,
        style: TerminalStyle,
        initial_input: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        cx.on_focus(&focus, window, |_, _, cx| cx.emit(TerminalEvent::Focused)).detach();
        let task = cx.spawn(async move |this, cx| {
            if let Some(input) = initial_input {
                // Let the shell print its prompt before typing the agent command.
                cx.background_executor().timer(Duration::from_millis(400)).await;
                let _ = this.update(cx, |this, _| this.session.write(input.as_bytes()));
            }
            while let Ok(event) = events.recv_async().await {
                let alive = this.update(cx, |this, cx| {
                    match event {
                        SessionEvent::Wakeup => {}
                        SessionEvent::Title(t) => {
                            this.title = t;
                            cx.emit(TerminalEvent::TitleChanged);
                        }
                        SessionEvent::ClipboardStore(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                        SessionEvent::Bell => {}
                        // Both the reader (EOF) and the process waiter report exit; emit once.
                        SessionEvent::Exited if !this.exited => {
                            this.exited = true;
                            cx.emit(TerminalEvent::Exited);
                        }
                        SessionEvent::Exited => {}
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        Self {
            session,
            focus,
            title: String::new(),
            exited: false,
            style,
            cell: None,
            origin: Point::default(),
            selecting: false,
            scroll_remainder: 0.0,
            _events: task,
        }
    }

    pub fn set_style(&mut self, style: TerminalStyle, cx: &mut Context<Self>) {
        self.style = style;
        self.cell = None;
        cx.notify();
    }

    fn base_font(&self) -> Font {
        font(self.style.font_family.clone())
    }

    fn measure_cell(&mut self, window: &mut Window) -> (Pixels, Pixels) {
        if let Some(cell) = self.cell {
            return cell;
        }
        let font_size = px(self.style.font_size);
        let ts = window.text_system();
        let font_id = ts.resolve_font(&self.base_font());
        let width = ts.advance(font_id, font_size, 'm').map(|s| s.width).unwrap_or(font_size * 0.6);
        let height = (font_size * self.style.line_height).round();
        let cell = (width, height);
        self.cell = Some(cell);
        cell
    }

    fn layout(&mut self, bounds: Bounds<Pixels>, window: &mut Window) -> Frame {
        let (cw, ch) = self.measure_cell(window);
        self.origin = bounds.origin;
        let cols = ((bounds.size.width / cw).floor() as u16).max(2);
        let rows = ((bounds.size.height / ch).floor() as u16).max(1);
        self.session.resize(TerminalSize { cols, rows });

        let palette = &self.style.palette;
        let focused = self.focus.is_focused(window);
        let term = self.session.term.lock();
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        let colors = content.colors;
        let selection = content.selection;
        let default_bg = palette.background;
        let base = self.base_font();
        let mut runs: Vec<PaintRun> = Vec::new();
        let mut rects: Vec<PaintRect> = Vec::new();
        let cursor_point = content.cursor.point;
        let cursor_shape = content.cursor.shape;
        let block_cursor_at = (focused && cursor_shape == CursorShape::Block).then_some(cursor_point);

        for indexed in content.display_iter {
            let cell = &indexed.cell;
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let row = (indexed.point.line.0 + offset) as usize;
            let col = indexed.point.column.0;
            let width = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            let mut fg = palette.resolve(cell.fg, colors);
            let mut bg = palette.resolve(cell.bg, colors);
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            let selected = selection.is_some_and(|s| s.contains(indexed.point));
            let bg = if selected { Some(palette.selection) } else { (bg != default_bg).then_some(bg) };
            if let Some(bg) = bg {
                let color = hsla(bg);
                match rects.last_mut() {
                    Some(r) if r.row == row && r.col + r.cells == col && r.color == color => r.cells += width,
                    _ => rects.push(PaintRect { row, col, cells: width, color }),
                }
            }
            if cell.c == ' ' || cell.c == '\0' || cell.flags.contains(Flags::HIDDEN) {
                continue;
            }
            let under_cursor = block_cursor_at == Some(indexed.point);
            let mut color = if under_cursor { hsla(default_bg) } else { hsla(fg) };
            if cell.flags.contains(Flags::DIM) {
                color.a *= 0.66;
            }
            let mut f = base.clone();
            if cell.flags.contains(Flags::BOLD) {
                f.weight = FontWeight::BOLD;
            }
            if cell.flags.contains(Flags::ITALIC) {
                f.style = FontStyle::Italic;
            }
            let underline = cell.flags.intersects(Flags::ALL_UNDERLINES);
            let strike = cell.flags.contains(Flags::STRIKEOUT);
            let zerowidth = cell.zerowidth().map(|z| z.iter().collect::<String>()).unwrap_or_default();
            match runs.last_mut() {
                // Only ASCII merges into runs; other glyphs are placed per cell so fallback fonts can't drift columns.
                Some(r) if width == 1
                    && !under_cursor
                    && r.row == row
                    && r.col + r.text.chars().count() == col
                    && r.font == f
                    && r.color == color
                    && r.underline == underline
                    && r.strike == strike
                    && zerowidth.is_empty()
                    && cell.c.is_ascii()
                    && r.text.is_ascii() =>
                {
                    r.text.push(cell.c)
                }
                _ => runs.push(PaintRun { row, col, text: format!("{}{zerowidth}", cell.c), font: f, color, underline, strike }),
            }
        }

        let cursor_row = cursor_point.line.0 + offset;
        let cursor = (cursor_shape != CursorShape::Hidden && cursor_row >= 0 && (cursor_row as usize) < term.screen_lines())
            .then(|| (cursor_row as usize, cursor_point.column.0, cursor_shape, hsla(palette.cursor)));
        drop(term);
        Frame { cell: (cw, ch), font_size: px(self.style.font_size), runs, rects, cursor, focused }
    }

    fn grid_point(&self, pos: Point<Pixels>) -> (GridPoint, Side) {
        let (cw, ch) = self.cell.unwrap_or((px(8.), px(16.)));
        let size = self.session.size();
        let x = (pos.x - self.origin.x).max(px(0.));
        let y = (pos.y - self.origin.y).max(px(0.));
        let col = ((x / cw).floor() as usize).min(size.cols as usize - 1);
        let row = ((y / ch).floor() as usize).min(size.rows as usize - 1);
        let side = if (x / cw).fract() < 0.5 { Side::Left } else { Side::Right };
        let offset = self.session.term.lock().grid().display_offset() as i32;
        (GridPoint::new(Line(row as i32 - offset), Column(col)), side)
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let m = ks.modifiers;
        if m.platform || m.function || (!cfg!(target_os = "macos") && m.control && m.shift) {
            return;
        }
        let app_cursor = self.session.term.lock().mode().contains(TermMode::APP_CURSOR);
        let mods = Mods { ctrl: m.control, alt: m.alt, shift: m.shift };
        if let Some(bytes) = encode_key(&ks.key, ks.key_char.as_deref(), mods, app_cursor) {
            self.input(&bytes, cx);
            cx.stop_propagation();
        }
    }

    fn input(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        {
            let mut term = self.session.term.lock();
            term.selection = None;
        }
        self.session.scroll_to_bottom();
        self.session.write(bytes);
        cx.notify();
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        let (point, side) = self.grid_point(event.position);
        let kind = match event.click_count {
            2 => SelectionType::Semantic,
            3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        let mut term = self.session.term.lock();
        if event.modifiers.shift && term.selection.is_some() {
            if let Some(sel) = term.selection.as_mut() {
                sel.update(point, side);
            }
        } else {
            term.selection = Some(Selection::new(kind, point, side));
        }
        drop(term);
        self.selecting = true;
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (point, side) = self.grid_point(event.position);
        if let Some(sel) = self.session.term.lock().selection.as_mut() {
            sel.update(point, side);
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.selecting = false;
        let mut term = self.session.term.lock();
        if term.selection.as_ref().is_some_and(|s| s.is_empty()) {
            term.selection = None;
        }
        cx.notify();
    }

    fn on_scroll(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (_, ch) = self.cell.unwrap_or((px(8.), px(16.)));
        self.scroll_remainder += event.delta.pixel_delta(ch).y / ch;
        let lines = self.scroll_remainder.trunc() as i32;
        if lines == 0 {
            return;
        }
        self.scroll_remainder -= lines as f32;
        let mode = *self.session.term.lock().mode();
        if mode.intersects(TermMode::MOUSE_MODE) && mode.contains(TermMode::SGR_MOUSE) {
            let (p, _) = self.grid_point(event.position);
            let button = if lines > 0 { 64 } else { 65 };
            let offset = self.session.term.lock().grid().display_offset() as i32;
            let seq = format!("\x1b[<{button};{};{}M", p.column.0 + 1, p.line.0 + offset + 1);
            for _ in 0..lines.abs() {
                self.session.write(seq.as_bytes());
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let key = if lines > 0 { "\x1bOA" } else { "\x1bOB" };
            self.session.write(key.repeat(lines.unsigned_abs() as usize).as_bytes());
        } else {
            self.session.scroll(lines);
        }
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.session.term.lock().selection_to_string() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
            self.session.scroll_to_bottom();
            self.session.paste(&text);
        }
    }

    fn clear_scrollback(&mut self, _: &ClearScrollback, _: &mut Window, cx: &mut Context<Self>) {
        self.session.term.lock().grid_mut().clear_history();
        cx.notify();
    }
}

impl Render for TerminalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let bg = hsla(self.style.palette.background);
        div()
            .id("terminal")
            .track_focus(&self.focus)
            .key_context("Terminal")
            .size_full()
            .bg(bg)
            .p(px(6.))
            .cursor_text()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::clear_scrollback))
            .on_action(cx.listener(|this, _: &SendTab, _, cx| this.input(b"\t", cx)))
            .on_action(cx.listener(|this, _: &SendBackTab, _, cx| this.input(b"\x1b[Z", cx)))
            .child(
                canvas(
                    move |bounds, window, cx| entity.update(cx, |this, _| this.layout(bounds, window)),
                    move |bounds, frame, window, cx| paint_frame(bounds, frame, window, cx),
                )
                .size_full(),
            )
    }
}

fn paint_frame(bounds: Bounds<Pixels>, frame: Frame, window: &mut Window, cx: &mut App) {
    let (cw, ch) = frame.cell;
    let at = |row: usize, col: usize| point(bounds.origin.x + cw * col as f32, bounds.origin.y + ch * row as f32);
    for r in &frame.rects {
        window.paint_quad(fill(Bounds::new(at(r.row, r.col), size(cw * r.cells as f32, ch)), r.color));
    }
    if let Some((row, col, shape, color)) = frame.cursor {
        let b = Bounds::new(at(row, col), size(cw, ch));
        match (frame.focused, shape) {
            (true, CursorShape::Beam) => window.paint_quad(fill(Bounds::new(b.origin, size(px(2.), ch)), color)),
            (true, CursorShape::Underline) => {
                window.paint_quad(fill(Bounds::new(point(b.origin.x, b.origin.y + ch - px(2.)), size(cw, px(2.))), color))
            }
            (true, _) => window.paint_quad(fill(b, color.opacity(0.8))),
            (false, _) => window.paint_quad(outline(b, color, BorderStyle::Solid)),
        }
    }
    for run in frame.runs {
        let len = run.text.len();
        let text_run = TextRun {
            len,
            font: run.font,
            color: run.color,
            background_color: None,
            underline: run.underline.then(|| UnderlineStyle { thickness: px(1.), color: Some(run.color), wavy: false }),
            strikethrough: run.strike.then(|| StrikethroughStyle { thickness: px(1.), color: Some(run.color) }),
        };
        let shaped = window.text_system().shape_line(run.text.into(), frame.font_size, &[text_run], None);
        let _ = shaped.paint(at(run.row, run.col), ch, window, cx);
    }
}
