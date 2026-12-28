//! A shell in a project's folder, and what its screen shows. `ui::terminal` is the screen around it.
//! The shell runs on a pseudo-terminal of this computer. One inside a distro is `wsl.exe` on such a terminal,
//! as in Windows Terminal, so the helper in the distro has no part in it.
use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Osc52, TermMode, color::Colors, viewport_to_point};
use alacritty_terminal::tty::{self, Options, Shell};
use alacritty_terminal::vte::ansi::{Color as Ansi, CursorShape, NamedColor, Rgb};
use uanops_core::registry::{HostId, Project};
use rune::tok::Family;
use rune::{Color, DecorationLine, GridRow, Key, KeyEvent, LineCap, Mods, Shape, Span, TextDecoration, TextStyle, Waker};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

const TEXT: f32 = 13.0;
/// The font is 600 units wide in 1000, and tall enough for the lines of box drawing to meet.
pub const CELL_W: f32 = TEXT * 0.6;
pub const CELL_H: f32 = 17.0;
const HISTORY: usize = 10_000;

const PAPER: u32 = 0xe6e7e2;
pub const GROUND: u32 = 0x0e1014;
const CURSOR: u32 = 0xa6d230;
const SELECTED: u32 = 0x3f5020;
const PALETTE: [u32; 16] = [
    0x2e343e, 0xff9087, 0x86d08f, 0xf0b557, 0x7fb2ff, 0xd3a4f5, 0x6fd0d0, 0xc9cdd3,
    0x6b7380, 0xffb3ac, 0xa9e3b0, 0xf8d08a, 0xa8ccff, 0xe5c6fb, 0x9ce4e4, 0xffffff,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}
impl Size {
    /// What fits; never so small that programs lose their footing.
    pub fn within(w: f32, h: f32) -> Size {
        Size { cols: ((w / CELL_W) as u16).clamp(10, 500), rows: ((h / CELL_H) as u16).clamp(3, 300) }
    }
    fn window(self) -> WindowSize {
        WindowSize { num_lines: self.rows, num_cols: self.cols, cell_width: CELL_W as u16, cell_height: CELL_H as u16 }
    }
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize { self.rows.into() }
    fn screen_lines(&self) -> usize { self.rows.into() }
    fn columns(&self) -> usize { self.cols.into() }
}

/// What the thread that reads the shell leaves for the window.
#[derive(Default)]
struct Shared {
    to: OnceLock<EventLoopSender>,
    fresh: AtomicBool,
    ended: Mutex<Option<Option<i32>>>,
}
#[derive(Clone)]
pub struct Ears(Arc<Shared>, Waker);

impl EventListener for Ears {
    fn send_event(&self, e: Event) {
        let answer = |text: String| { if let Some(to) = self.0.to.get() { let _ = to.send(Msg::Input(text.into_bytes().into())); } };
        match e {
            // One wake covers everything up to the next time the screen is drawn.
            Event::Wakeup => if !self.0.fresh.swap(true, Relaxed) { (self.1)() },
            Event::PtyWrite(text) => answer(text),
            Event::ColorRequest(n, say) => {
                let [_, r, g, b] = fixed(n).to_be_bytes();
                answer(say(Rgb { r, g, b }));
            }
            Event::ChildExit(status) => self.over(status.code()),
            Event::Exit => self.over(None),
            _ => {}
        }
    }
}
impl Ears {
    fn over(&self, code: Option<i32>) {
        self.0.ended.lock().unwrap().get_or_insert(code);
        self.0.fresh.store(true, Relaxed);
        (self.1)();
    }
}

fn config() -> Config {
    // A program may not reach the clipboard by itself: it would do so for whoever is on the other end of an ssh.
    Config { scrolling_history: HISTORY, osc52: Osc52::Disabled, ..Config::default() }
}

/// The program to start, and what it needs in its environment.
fn shell(host: &HostId, path: &str, windows: bool, wslenv: Option<String>) -> (Option<Shell>, HashMap<String, String>) {
    let mut env: HashMap<String, String> = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")].map(|(k, v)| (k.to_string(), v.to_string())).into();
    let shell = match host {
        HostId::Wsl(d) => {
            env.insert("WSLENV".into(), [wslenv.unwrap_or_default().as_str(), "COLORTERM"].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(":"));
            Some(Shell::new("wsl.exe".into(), ["-d", d, "--cd", path].map(String::from).into()))
        }
        HostId::Local if windows => Some(Shell::new("powershell.exe".into(), vec!["-NoLogo".into()])),
        HostId::Local => None,
    };
    (shell, env)
}

/// Dropping it ends the shell, on the thread that reads it.
pub struct Session {
    term: Arc<FairMutex<Term<Ears>>>,
    shared: Arc<Shared>,
    size: Size,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.send(Msg::Shutdown);
    }
}

/// Starts a program, so not for the window's thread. The folder is known to be there.
pub fn start(p: &Project, size: Size, wake: Waker) -> Result<Session, String> {
    let (shell, env) = shell(&p.host, &p.path, cfg!(windows), std::env::var("WSLENV").ok());
    let options = Options {
        shell,
        // `wsl.exe` is told by its own option; the path means nothing here.
        working_directory: (p.host == HostId::Local).then(|| p.path.clone().into()),
        drain_on_exit: true,
        env,
        #[cfg(windows)]
        escape_args: true,
    };
    let shared = Arc::new(Shared::default());
    let ears = Ears(shared.clone(), wake);
    let pty = tty::new(&options, size.window(), 0).map_err(|e| format!("the shell did not start: {e}"))?;
    let term = Arc::new(FairMutex::new(Term::new(config(), &size, ears.clone())));
    let reader = EventLoop::new(term.clone(), ears, pty, true, false).map_err(|e| format!("the shell did not start: {e}"))?;
    let _ = shared.to.set(reader.channel());
    reader.spawn();
    Ok(Session { term, shared, size })
}

impl Session {
    fn send(&self, m: Msg) {
        if let Some(to) = self.shared.to.get() {
            let _ = to.send(m);
        }
    }
    /// Whether the screen changed since this was last asked.
    pub fn fresh(&self) -> bool {
        self.shared.fresh.swap(false, Relaxed)
    }
    /// Its exit code, if it had one, once it has ended.
    pub fn ended(&self) -> Option<Option<i32>> {
        *self.shared.ended.lock().unwrap()
    }
    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }
    /// What was typed: back to the newest line, and nothing stays selected.
    pub fn input(&self, bytes: Vec<u8>) {
        {
            let mut t = self.term.lock();
            t.scroll_display(Scroll::Bottom);
            t.selection = None;
        }
        self.send(Msg::Input(bytes.into()));
    }
    /// For the program, without touching the view.
    pub fn tell(&self, bytes: Vec<u8>) {
        self.send(Msg::Input(bytes.into()));
    }
    pub fn paste(&self, text: &str) {
        self.input(pasted(text, self.mode().contains(TermMode::BRACKETED_PASTE)));
    }
    /// True if it was another size.
    pub fn resize(&mut self, size: Size) -> bool {
        if size == self.size { return false }
        self.size = size;
        self.term.lock().resize(size);
        self.send(Msg::Resize(size.window()));
        true
    }
    /// Up into the past for more than nothing.
    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }
    pub fn page(&self, up: bool) {
        self.term.lock().scroll_display(if up { Scroll::PageUp } else { Scroll::PageDown });
    }
    pub fn to_end(&self) {
        self.term.lock().scroll_display(Scroll::Bottom);
    }
    /// The cell under a point of the screen, and which half of it.
    pub fn cell(&self, x: f32, y: f32) -> (u16, u16, Side) {
        let col = (x / CELL_W).clamp(0.0, f32::from(self.size.cols) - 0.01);
        let row = (y / CELL_H).clamp(0.0, f32::from(self.size.rows) - 0.01);
        (col as u16, row as u16, if col.fract() < 0.5 { Side::Left } else { Side::Right })
    }
    /// A press starts a selection: by characters, words or lines for one, two or three clicks.
    pub fn select(&self, x: f32, y: f32, clicks: Option<u32>) {
        let (col, row, side) = self.cell(x, y);
        let mut t = self.term.lock();
        let at = viewport_to_point(t.grid().display_offset(), Point::new(row.into(), Column(col.into())));
        match (clicks, &mut t.selection) {
            (Some(n), s) => *s = Some(Selection::new([SelectionType::Simple, SelectionType::Semantic, SelectionType::Lines][(n.clamp(1, 3) - 1) as usize], at, side)),
            (None, Some(s)) => s.update(at, side),
            (None, None) => {}
        }
    }
    pub fn unselect(&self) {
        self.term.lock().selection = None;
    }
    pub fn selected(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }
    pub fn draw(&self, screen: &mut Screen, typing: bool) {
        screen.take(&self.term.lock(), typing);
    }
}

/// A pasted escape could end the paste early, and what follows would run as if it had been typed.
fn pasted(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r").replace('\x1b', "");
    if bracketed { format!("\x1b[200~{text}\x1b[201~") } else { text }.into_bytes()
}

/// What a key sends, as xterm has it. None for keys a terminal has no use for.
pub fn bytes(e: &KeyEvent, mode: TermMode) -> Option<Vec<u8>> {
    let Mods { shift, alt, .. } = e.mods;
    let ctrl = e.mods.ctrl || e.mods.cmd;
    let held = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let esc = |s: &str| if alt { format!("\x1b{s}") } else { s.to_string() };
    let arrow = |c: char| match held {
        1 if mode.contains(TermMode::APP_CURSOR) => format!("\x1bO{c}"),
        1 => format!("\x1b[{c}"),
        m => format!("\x1b[1;{m}{c}"),
    };
    let tilde = |n: u8| if held == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{held}~") };
    Some(match &e.key {
        Key::Text(t) if t == " " && ctrl && !alt => "\0".into(),
        // Ctrl and Alt together are AltGr, which types.
        Key::Text(t) => if ctrl { t.clone() } else { esc(t) },
        Key::Command(c) => esc(&match c {
            'a'..='z' | '[' | '\\' | ']' => ((*c as u8 & 0x1f) as char).to_string(),
            ' ' | '@' | '2' => "\0".into(),
            '^' | '6' => "\x1e".into(),
            '_' | '-' | '/' => "\x1f".into(),
            _ => return None,
        }),
        Key::Enter => esc("\r"),
        Key::Backspace => esc(if ctrl { "\x08" } else { "\x7f" }),
        Key::Tab if shift => "\x1b[Z".into(),
        Key::Tab => esc("\t"),
        Key::Escape => esc("\x1b"),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::End => arrow('F'),
        Key::Home => arrow('H'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Function(n @ 1..=4) => {
            let c = b"PQRS"[usize::from(n - 1)] as char;
            if held == 1 { format!("\x1bO{c}") } else { format!("\x1b[1;{held}{c}") }
        }
        Key::Function(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]),
        _ => return None,
    }.into_bytes())
}

/// A button (0 left, 32 more while it moves, 64 and 65 for the wheel) at a cell, for a program that follows the mouse.
pub fn mouse(button: u8, col: u16, row: u16, down: bool) -> Vec<u8> {
    format!("\x1b[<{button};{};{}{}", col + 1, row + 1, if down { 'M' } else { 'm' }).into_bytes()
}

/// A colour by its number: 16 of our own, the usual cube and greys, then the ones that have names.
fn fixed(n: usize) -> u32 {
    let step = |v: usize| if v == 0 { 0 } else { 55 + 40 * v as u32 };
    match n {
        0..=15 => PALETTE[n],
        16..=231 => step((n - 16) / 36) << 16 | step((n - 16) / 6 % 6) << 8 | step((n - 16) % 6),
        232..=255 => (8 + 10 * (n as u32 - 232)) * 0x010101,
        x if x == NamedColor::Background as usize => GROUND,
        x if x == NamedColor::Cursor as usize => CURSOR,
        x if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&x) => dim(PALETTE[x - NamedColor::DimBlack as usize]),
        x if x == NamedColor::DimForeground as usize => dim(PAPER),
        _ => PAPER,
    }
}
fn dim(c: u32) -> u32 {
    let [_, r, g, b] = c.to_be_bytes();
    let [r, g, b] = [r, g, b].map(|v| u32::from(v) * 2 / 3);
    r << 16 | g << 8 | b
}
fn color(c: Ansi, own: &Colors) -> u32 {
    let solid = |c: Rgb| u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b);
    let number = |n: usize| own[n].map_or_else(|| fixed(n), solid);
    match c {
        Ansi::Spec(c) => solid(c),
        Ansi::Indexed(n) => number(n.into()),
        Ansi::Named(n) => number(n as usize),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Look {
    c: char,
    /// Marks that combine with it.
    marks: String,
    width: u16,
    fg: u32,
    bg: Option<u32>,
    bold: bool,
    italic: bool,
    under: bool,
    strike: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
struct Line {
    cells: Vec<Look>,
    wraps: bool,
    /// The cursor, unless it is a block, which is drawn as a cell of its own colours.
    mark: Option<(u16, CursorShape)>,
}

/// The rows on show. One that did not change keeps the layout it was drawn with.
#[derive(Default)]
pub struct Screen {
    lines: Vec<Line>,
    pub rows: Vec<Rc<GridRow>>,
    pub cols: u16,
    pub caret: Option<(u16, u16)>,
    /// How many lines above the end it is showing.
    pub back: usize,
}
impl Screen {
    fn take<T: EventListener>(&mut self, term: &Term<T>, typing: bool) {
        let now = term.renderable_content();
        let (rows, cols) = (term.screen_lines(), term.columns());
        let mut lines = vec![Line::default(); rows];
        (self.back, self.cols) = (now.display_offset, cols as u16);
        let at = now.cursor.point;
        let row = at.line.0 + now.display_offset as i32;
        self.caret = (now.cursor.shape != CursorShape::Hidden && (0..rows as i32).contains(&row)).then_some((at.column.0 as u16, row as u16));
        let shape = if typing { now.cursor.shape } else { CursorShape::HollowBlock };
        for i in now.display_iter {
            let n = i.point.line.0 + now.display_offset as i32;
            let Some(line) = usize::try_from(n).ok().and_then(|n| lines.get_mut(n)) else { continue };
            let f = i.cell.flags;
            let (mut fg, mut bg) = (color(i.cell.fg, now.colors), color(i.cell.bg, now.colors));
            if f.contains(Flags::DIM) { fg = dim(fg) }
            if f.contains(Flags::INVERSE) { (fg, bg) = (bg, fg) }
            if f.contains(Flags::HIDDEN) { fg = bg }
            if now.selection.is_some_and(|s| s.contains(i.point)) { bg = SELECTED }
            if shape == CursorShape::Block && self.caret == Some((i.point.column.0 as u16, n as u16)) { (fg, bg) = (GROUND, CURSOR) }
            let spacer = f.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
            line.wraps |= f.contains(Flags::WRAPLINE);
            line.cells.push(Look {
                c: if spacer || i.cell.c.is_control() { ' ' } else { i.cell.c },
                marks: i.cell.zerowidth().map(|m| m.iter().collect()).unwrap_or_default(),
                width: if f.contains(Flags::WIDE_CHAR) { 2 } else { 1 },
                fg, bg: (bg != GROUND).then_some(bg),
                bold: f.contains(Flags::BOLD), italic: f.contains(Flags::ITALIC),
                under: f.intersects(Flags::ALL_UNDERLINES), strike: f.contains(Flags::STRIKEOUT),
            });
        }
        if let (Some((col, row)), false) = (self.caret, shape == CursorShape::Block) {
            lines[usize::from(row)].mark = Some((col, shape));
        }
        self.rows.truncate(rows);
        for (n, line) in lines.iter().enumerate() {
            match self.rows.get_mut(n) {
                Some(_) if self.lines.get(n) == Some(line) => {}
                Some(row) => *row = Rc::new(paint(line)),
                None => self.rows.push(Rc::new(paint(line))),
            }
        }
        self.lines = lines;
    }
}

/// Characters the font has at its one width. Any other gets a cell to itself, so it cannot push the rest aside.
fn keeps_step(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{a0}'..='\u{17f}' | '\u{2500}'..='\u{259f}')
}

fn paint(line: &Line) -> GridRow {
    let style = TextStyle { line_height: CELL_H, ..TextStyle::new(TEXT, 400.0).family(Family::Named("JetBrains Mono NL")) };
    let (mut text, mut spans, mut strikes, mut own) = (String::new(), Vec::<Span>::new(), Vec::new(), Vec::new());
    let mut fills: Vec<(u16, u16, u32)> = Vec::new();
    for (n, x) in line.cells.iter().enumerate() {
        let (n, ink) = (n as u16, Color::srgb(x.fg));
        if let Some(bg) = x.bg {
            match fills.last_mut() {
                Some((_, end, c)) if *end == n && *c == bg => *end += 1,
                _ => fills.push((n, n + 1, bg)),
            }
        }
        if x.width == 2 || !x.marks.is_empty() || !keeps_step(x.c) {
            let mut style = TextStyle { weight: if x.bold { 700.0 } else { 400.0 }, ..style };
            style.italic = x.italic;
            own.push((n, x.width, format!("{}{}", x.c, x.marks), style, ink));
            text.push(' ');
            continue;
        }
        let from = text.len();
        text.push(x.c);
        let span = Span { weight: x.bold.then_some(700.0), italic: x.italic, color: Some(ink), underline: x.under.then_some(ink), ..Span::new(from, text.len()) };
        match spans.last_mut() {
            Some(s) if s.end == span.start && Span { start: s.start, end: span.end, ..span.clone() } == Span { end: span.end, ..s.clone() } => s.end = span.end,
            _ => spans.push(span),
        }
        if x.strike {
            strikes.push(TextDecoration::new(from..text.len(), DecorationLine::Strikethrough));
        }
    }
    let mut row = GridRow::new(text, spans, style).color(Color::srgb(PAPER)).byte_order(true).wraps(line.wraps).text_decorations(strikes);
    for (n, width, text, style, ink) in own {
        row = row.cell(n, width, text, style, ink);
    }
    for (from, to, bg) in fills {
        row = row.fill(from, to, Color::srgb(bg));
    }
    let Some((col, shape)) = line.mark else { return row };
    let (x, c) = (f32::from(col) * CELL_W, Color::srgb(CURSOR));
    let rule = |a, b, w| Shape::new().line(a, b, w, LineCap::Butt, c);
    row.shape(match shape {
        CursorShape::Beam => rule([x + 1.0, 1.0], [x + 1.0, CELL_H - 1.0], 2.0),
        CursorShape::Underline => rule([x, CELL_H - 1.5], [x + CELL_W, CELL_H - 1.5], 2.0),
        _ => {
            let (l, t, r, b) = (x + 0.5, 0.5, x + CELL_W - 0.5, CELL_H - 0.5);
            Shape::new().stroke(vec![[l, t], [r, t], [r, b], [l, b], [l, t]], 1.0, c.alpha(0.7))
        }
    })
}

/// A screen as it is after `output`, for the scenes and tests.
pub fn still(output: &str, size: Size) -> Screen {
    let mut term = Term::new(config(), &size, alacritty_terminal::event::VoidListener);
    alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(&mut term, output.as_bytes());
    let mut screen = Screen::default();
    screen.take(&term, true);
    screen
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn key(key: Key, held: &str) -> KeyEvent {
        let ctrl = held.contains('c');
        KeyEvent { key, mods: Mods { shift: held.contains('s'), alt: held.contains('a'), ctrl, cmd: ctrl, logo: false } }
    }
    fn sent(k: Key, held: &str) -> String {
        String::from_utf8(bytes(&key(k, held), TermMode::NONE).unwrap()).unwrap()
    }

    #[test]
    fn keys_send_what_xterm_sends() {
        assert_eq!(sent(Key::Text("é".into()), ""), "é");
        assert_eq!(sent(Key::Text("b".into()), "a"), "\x1bb");
        assert_eq!(sent(Key::Text("@".into()), "ca"), "@", "AltGr types");
        assert_eq!(sent(Key::Command('c'), "c"), "\x03");
        assert_eq!(sent(Key::Text(" ".into()), "c"), "\0");
        assert_eq!(sent(Key::Backspace, ""), "\x7f");
        assert_eq!(sent(Key::Tab, "s"), "\x1b[Z");
        assert_eq!(sent(Key::Left, ""), "\x1b[D");
        assert_eq!(sent(Key::Left, "c"), "\x1b[1;5D");
        assert_eq!(sent(Key::Delete, ""), "\x1b[3~");
        assert_eq!(sent(Key::Function(5), "s"), "\x1b[15;2~");
        assert_eq!(bytes(&key(Key::Up, ""), TermMode::APP_CURSOR).unwrap(), b"\x1bOA");
        assert_eq!(bytes(&key(Key::CapsLock, ""), TermMode::NONE), None);
    }

    #[test]
    fn a_paste_cannot_end_itself() {
        assert_eq!(pasted("a\r\nb\x1b[201~\nrm", true), b"\x1b[200~a\rb[201~\rrm\x1b[201~");
        assert_eq!(pasted("a\nb", false), b"a\rb");
    }

    #[test]
    fn a_distro_is_entered_by_its_own_program() {
        let (sh, env) = shell(&HostId::Wsl("Debian".into()), "/home/me/my app", true, Some("X/p".into()));
        assert_eq!(sh, Some(Shell::new("wsl.exe".into(), ["-d", "Debian", "--cd", "/home/me/my app"].map(String::from).into())));
        assert_eq!(env["WSLENV"], "X/p:COLORTERM");
        assert_eq!(shell(&HostId::Local, "/x", false, None).0, None, "the person's own shell");
    }

    #[test]
    fn cells_keep_their_columns_and_unchanged_rows_their_layout() {
        let size = Size { cols: 12, rows: 3 };
        let s = still("\x1b[1;31mab\x1b[0m漢c✓\r\n\x1b[7mx\x1b[0m", size);
        assert_eq!(s.rows[0].text(), "ab  c       ", "wide and unusual ones are drawn apart");
        assert_eq!(s.rows[0].cell_count(), 2);
        assert_eq!(s.rows[0].spans()[0].weight, Some(700.0));
        assert_eq!(s.rows[1].fill_count(), 2, "reversed, and the cursor");
        assert_eq!((s.caret, s.back), (Some((1, 1)), 0));

        let mut term = Term::new(config(), &size, alacritty_terminal::event::VoidListener);
        let mut screen = Screen::default();
        let mut parser = alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        parser.advance(&mut term, b"one\r\n");
        screen.take(&term, true);
        let first = screen.rows[0].clone();
        parser.advance(&mut term, b"two");
        screen.take(&term, true);
        assert!(Rc::ptr_eq(&first, &screen.rows[0]));
        assert!(screen.rows[1].text().starts_with("two"));
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_runs_in_the_folder_and_ends() {
        let dir = std::env::temp_dir().join(format!("uanops term {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p: Project = serde_json::from_value(serde_json::json!({ "id": "x", "name": "x", "path": dir, "port": 1, "category": "" })).unwrap();
        let mut s = start(&p, Size { cols: 100, rows: 10 }, Arc::new(|| {})).unwrap();
        let shows = |s: &Session, what: &str| {
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                let mut screen = Screen::default();
                s.draw(&mut screen, true);
                let all: Vec<&str> = screen.rows.iter().map(|r| r.text().trim_end()).collect();
                // Typed ahead of its prompt, a command may be answered on the same line.
                if all.iter().any(|r| r.ends_with(what)) { return }
                assert!(Instant::now() < until, "no {what:?} in {all:#?}");
                std::thread::sleep(Duration::from_millis(30));
            }
        };
        s.input(b"exec sh\r".to_vec());
        s.input(b"echo in=${PWD##*/} $TERM\r".to_vec());
        shows(&s, &format!("in={} xterm-256color", dir.file_name().unwrap().to_str().unwrap()));
        assert!(s.resize(Size { cols: 60, rows: 8 }));
        s.input(b"echo size=$(stty size)\r".to_vec());
        shows(&s, "size=8 60");
        s.input(b"exit 3\r".to_vec());
        let until = Instant::now() + Duration::from_secs(10);
        while s.ended().is_none() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
        // A Mac starts shells through `login`, which ends with 0 whatever they end with.
        assert_eq!(s.ended(), Some(Some(if cfg!(target_os = "macos") { 0 } else { 3 })));
        let _ = std::fs::remove_dir_all(dir);
    }
}
