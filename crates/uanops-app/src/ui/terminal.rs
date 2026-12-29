//! Shells in the folders of projects, one to a tab. They run on while another screen is shown, and end with UanOps.
use super::live::notice;
use super::*;
use crate::term::{self, CELL_H, CELL_W, GROUND, Screen, Session, Size};
use alacritty_terminal::term::TermMode;
use rune::{Cursor, Drag, Ime, Key, KeyEvent, Phase, Tx, WheelEvent, grid};

pub enum Life {
    Starting,
    On(Session),
    /// Ended by itself with something to read; its code, if it had one.
    Over(Session, Option<i32>),
    Failed(String),
    #[allow(dead_code)]
    Still,
}
pub struct Tab {
    pub id: u64,
    pub project: String,
    pub name: String,
    /// Where it was opened, and on what.
    pub path: String,
    pub host: String,
    pub life: Life,
    pub screen: Screen,
    /// Typed before the shell was there.
    pub ahead: Vec<u8>,
}
impl Tab {
    fn session(&self) -> Option<&Session> {
        match &self.life { Life::On(x) | Life::Over(x, _) => Some(x), _ => None }
    }
}

#[derive(Default)]
pub struct Terminals {
    pub open: Vec<Tab>,
    pub sel: usize,
    /// Picking a project for another one.
    pub choosing: bool,
    pub find: TextEdit,
    /// Whether keys go to the shell on show.
    pub typing: bool,
    last: u64,
    room: Option<Size>,
    /// Something here changed what the screen shows, not the program.
    stale: bool,
    /// Whether the screen was on show, and whether it is to get the keys.
    here: bool,
    focus: bool,
    /// The program, not the selection, has the press under way; and the cell it was last told.
    held: Option<(u16, u16)>,
    /// Parts of a line the wheel has turned.
    turned: f32,
}
impl Terminals {
    fn at(&self) -> Option<&Tab> {
        (!self.choosing).then(|| self.open.get(self.sel)).flatten()
    }
    fn session(&self) -> Option<&Session> {
        self.at()?.session()
    }
    fn show(&mut self, n: usize) {
        (self.sel, self.choosing, self.stale, self.focus) = (n.min(self.open.len().saturating_sub(1)), false, true, true);
    }
    fn close(&mut self, id: u64) {
        let Some(n) = self.open.iter().position(|t| t.id == id) else { return };
        self.open.remove(n);
        self.show(if n < self.sel { self.sel - 1 } else { self.sel });
    }
}

pub fn open_in(s: &mut State, i: usize) {
    let Some(x) = s.apps.get(i) else { return };
    let t = &mut s.terminal;
    t.last += 1;
    let name = (1..).map(|n| if n == 1 { x.name.clone() } else { format!("{} {n}", x.name) }).find(|n| t.open.iter().all(|o| o.name != *n)).unwrap_or_default();
    t.open.push(Tab { id: t.last, project: x.id.clone(), name, path: x.path.clone(), host: x.host.clone(), life: Life::Starting, screen: Screen::default(), ahead: Vec::new() });
    t.find = TextEdit::default();
    t.show(usize::MAX);
    let (id, size) = (t.last, t.room.unwrap_or(Size { cols: 120, rows: 36 }));
    s.page = TERMINAL;
    crate::live::shell(s, i, id, size);
}
/// The shell is there, or did not start. A tab closed in the meantime takes it along.
pub fn began(s: &mut State, id: u64, r: Result<Session, String>) {
    if let Some(t) = s.terminal.open.iter_mut().find(|t| t.id == id) {
        t.life = match r {
            Ok(x) => {
                if !t.ahead.is_empty() { x.input(std::mem::take(&mut t.ahead)) }
                Life::On(x)
            }
            Err(e) => Life::Failed(super::live::capital(&e)),
        };
        s.terminal.stale = true;
    }
}
fn again(s: &mut State, id: u64) {
    let Some(project) = s.terminal.open.iter().find(|t| t.id == id).map(|t| t.project.clone()) else { return };
    s.terminal.close(id);
    match s.apps.iter().position(|a| a.id == project) {
        Some(i) => open_in(s, i),
        None => s.notice = Some("That project is no longer in UanOps".into()),
    }
}

/// Before each frame: what the shells did since the last one. True if there is something new to show.
pub fn sync(s: &mut State, tx: &mut Tx) -> bool {
    let here = s.page == TERMINAL;
    let covered = s.finder.open;
    let t = &mut s.terminal;
    let mut changed = false;
    // One that ended well has nothing more to say. The others stay, to be read.
    while let Some(id) = t.open.iter().find(|x| matches!(&x.life, Life::On(x) if x.ended() == Some(Some(0)))).map(|x| x.id) {
        let choosing = t.choosing;
        t.close(id);
        t.choosing = choosing;
        changed = true;
    }
    for x in &mut t.open {
        if matches!(&x.life, Life::On(x) if x.ended().is_some()) {
            let Life::On(session) = std::mem::replace(&mut x.life, Life::Starting) else { continue };
            let code = session.ended().flatten();
            x.life = Life::Over(session, code);
            (changed, t.stale) = (true, true);
        }
    }
    if here && !covered && (!t.here || std::mem::take(&mut t.focus)) {
        t.focus = false;
        tx.focus_when_shown(if t.at().is_some() { "shell" } else { "find-terminal" }, false);
    }
    t.here = here && !covered;
    if !here || t.choosing { return changed }
    let (typing, room, stale) = (t.typing, t.room, std::mem::take(&mut t.stale));
    let Some(tab) = t.open.get_mut(t.sel) else { return changed };
    let typing = typing && matches!(tab.life, Life::On(_));
    let (Life::On(session) | Life::Over(session, _)) = &mut tab.life else { return changed || stale };
    let resized = room.is_some_and(|r| session.resize(r));
    if session.fresh() || stale || resized {
        session.draw(&mut tab.screen, typing);
        changed = true;
    }
    changed
}

fn copy(s: &mut State, tx: &mut Tx) -> bool {
    let Some(x) = s.terminal.session() else { return false };
    let Some(text) = x.selected() else { return false };
    x.unselect();
    tx.copy(text);
    s.terminal.stale = true;
    true
}
fn paste(s: &State, tx: &mut Tx) {
    let Some(id) = s.terminal.at().map(|t| t.id) else { return };
    // It arrives a moment later, for the tab it was meant for.
    tx.read_clipboard(move |s: &mut State, c, _| {
        if let Some(x) = s.terminal.open.iter().find(|t| t.id == id).and_then(Tab::session).filter(|_| !c.text().is_empty()) {
            x.paste(c.text());
        }
    });
}

/// Almost everything goes to the shell. Kept back: copy, paste, looking back, the next tab, and Ctrl+Shift+K to leave by keyboard.
fn key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    let (shift, ctrl) = (e.mods.shift, (e.mods.ctrl || e.mods.cmd) && !e.mods.alt);
    if ctrl && shift && e.is_command('k') {
        finder::show(s);
        return true;
    }
    if ctrl && e.key == Key::Tab {
        let (n, all) = (s.terminal.sel, s.terminal.open.len());
        s.terminal.show(if shift { (n + all - 1) % all } else { (n + 1) % all });
        return true;
    }
    if ctrl && e.is_command('c') && (copy(s, tx) || shift) {
        return true;
    }
    if (ctrl && e.is_command('v')) || (shift && !ctrl && e.key == Key::Insert) {
        paste(s, tx);
        return true;
    }
    let n = s.terminal.sel;
    if let Some(Tab { life: Life::Starting, ahead, .. }) = s.terminal.open.get_mut(n) {
        let bytes = term::bytes(e, TermMode::NONE);
        ahead.extend(bytes.iter().flatten());
        return bytes.is_some();
    }
    let Some(Tab { life: Life::On(x), .. }) = s.terminal.at() else { return false };
    let mode = x.mode();
    if shift && !ctrl && !mode.contains(TermMode::ALT_SCREEN) && matches!(e.key, Key::PageUp | Key::PageDown) {
        x.page(e.key == Key::PageUp);
        s.terminal.stale = true;
        return true;
    }
    let Some(bytes) = term::bytes(e, mode) else { return false };
    x.input(bytes);
    s.terminal.stale = true;
    true
}
/// What an input method composed: accents, Chinese, emoji.
pub fn on_ime(s: &mut State, e: &Ime, _: &mut Tx) -> bool {
    let (Ime::Commit(text), true, Some(x)) = (e, s.page == TERMINAL && s.terminal.typing, s.terminal.session()) else { return false };
    x.input(text.clone().into_bytes());
    true
}

/// Presses select, unless the program follows the mouse; with Shift they select even then.
fn drag(s: &mut State, d: &mut Drag, _: &mut Tx) {
    let t = &mut s.terminal;
    let Some(x) = (!t.choosing).then(|| t.open.get(t.sel)).flatten().and_then(Tab::session) else { return };
    let (col, row, _) = x.cell(d.x, d.y);
    let mode = x.mode();
    if d.phase == Phase::Down {
        t.held = (mode.intersects(TermMode::MOUSE_MODE) && mode.contains(TermMode::SGR_MOUSE) && !d.press_mods.shift).then_some((col, row));
    }
    match (d.phase, t.held) {
        (Phase::Down, Some(_)) => x.tell(term::mouse(0, col, row, true)),
        (Phase::Move, Some(was)) => if was != (col, row) && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
            x.tell(term::mouse(32, col, row, true));
            t.held = Some((col, row));
        },
        (Phase::Up, Some(_)) => {
            x.tell(term::mouse(0, col, row, false));
            t.held = None;
        }
        (Phase::Down, None) => x.select(d.x, d.y, Some(d.clicks)),
        (Phase::Move, None) => x.select(d.x, d.y, None),
        (Phase::Up, None) => if x.selected().is_none() { x.unselect() },
    }
    t.stale = true;
}
fn wheel(s: &mut State, e: WheelEvent, _: &mut Tx) -> bool {
    const PER_NOTCH: f32 = 3.0;
    s.terminal.turned += e.ticks.map_or(e.dy / CELL_H, |n| n * PER_NOTCH);
    let lines = s.terminal.turned.trunc();
    s.terminal.turned -= lines;
    let Some(x) = s.terminal.session() else { return false };
    let (n, up, mode) = (lines as i32, lines > 0.0, x.mode());
    let times = n.unsigned_abs().min(30) as usize;
    if mode.intersects(TermMode::MOUSE_MODE) && mode.contains(TermMode::SGR_MOUSE) && !e.mods.shift {
        let (col, row, _) = x.cell(e.x, e.y);
        x.tell(term::mouse(if up { 64 } else { 65 }, col, row, true).repeat(times.div_ceil(PER_NOTCH as usize)));
    } else if mode.contains(TermMode::ALT_SCREEN) {
        if mode.contains(TermMode::ALTERNATE_SCROLL) {
            let arrow = KeyEvent { key: if up { Key::Up } else { Key::Down }, mods: Default::default() };
            x.tell(term::bytes(&arrow, mode).unwrap_or_default().repeat(times));
        }
    } else if n != 0 {
        x.scroll(n);
        s.terminal.stale = true;
    }
    true
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let t = &s.terminal;
    let head = row().h(36.0).items_center().gap(12.0).child(t_title(p).grow(1.0))
        .children((!t.open.is_empty() && !t.choosing).then(|| secondary("new-terminal", "New terminal", p).on_press(|s: &mut State| (s.terminal.choosing, s.terminal.focus) = (true, true))));
    let mut page = col().h_full().px(20.0).py(18.0).gap(12.0).child(head).children(s.notice.is_some().then(|| notice(s, p)));
    if !t.open.is_empty() {
        page = page.child(tabs(t, p));
    }
    match t.at() {
        None => page.child(choose(s, p)),
        Some(tab) => page.child(shell(t, tab, p)).child(foot(tab, p)),
    }
}
fn t_title(p: &Pal) -> El {
    t("Terminal", inter(21.0, 600.0), p.text)
}

fn tabs(all: &Terminals, p: &Pal) -> El {
    let mut out = row().gap(6.0).flex_wrap().role("tablist");
    for (n, tab) in all.open.iter().enumerate() {
        let (id, on) = (tab.id, n == all.sel && !all.choosing);
        let over = matches!(tab.life, Life::Over(..) | Life::Failed(_));
        out = out.child(row().h(30.0).items_center().radius(6.0).fill(if on { p.tint } else { p.surface }).border(1.0, edge(p))
            .child(lively(row().key(format!("term-tab-{n}")).radius(6.0)).h_full().pl(12.0).pr(4.0).gap(8.0).items_center().focusable(true).role("tab").a11y_selected(on).label(tab.name.clone())
                .on_press(move |s: &mut State| s.terminal.show(n))
                .child(t(tab.name.clone(), inter(13.0, if on { 600.0 } else { 500.0 }), p.text))
                .children(over.then(|| t("Ended", SMALL, p.warn))))
            .child(lively(row().key(format!("term-close-{n}")).radius(6.0)).h_full().w(26.0).center().focusable(true).role("button").label(format!("Close {}", tab.name))
                .on_press(move |s: &mut State| s.terminal.close(id))
                .child(t("×", inter(15.0, 500.0), p.muted))));
    }
    out
}

/// Dark in both themes, like the sidebar: programs choose their colours for a dark screen.
fn shell(all: &Terminals, tab: &Tab, p: &Pal) -> El {
    let frame = col().w_full().h(0.0).grow(1.0).shrink().radius(8.0).fill(c(GROUND)).border(1.0, p.line).border_layout().px(10.0).py(8.0);
    let quiet = |text: String| t(text, BODY, c(0x9ba3af)).w(620.0).wrap();
    let screen = &tab.screen;
    let content = match &tab.life {
        Life::Failed(e) => quiet(e.clone()),
        Life::Starting => quiet(format!("Opening a shell in {}", tab.path)),
        _ => {
            let mut g = grid(screen.cols, CELL_W, CELL_H, screen.rows.clone());
            if let Some((col, row)) = screen.caret {
                g = g.grid_caret(col, row);
                if all.typing { g = g.ime_cursor() }
            }
            g
        }
    };
    frame.child(col().key("shell").w_full().h(0.0).grow(1.0).shrink().clip_rounded(0.0).focusable(true).no_focus_ring().label(format!("Terminal, {}", tab.name)).cursor(Cursor::Text)
        .on_layout(|s: &mut State, [_, _, w, h]| s.terminal.room = Some(Size::within(w, h)))
        .on_focus_change(|s: &mut State, on, _| (s.terminal.typing, s.terminal.stale) = (on, true))
        .on_key(key).on_drag(drag).on_wheel(wheel)
        // As in Windows Terminal: copies what is selected, or else pastes.
        .on_secondary_press(|s: &mut State, _, tx: &mut Tx| if !copy(s, tx) { paste(s, tx) })
        .child(content.absolute(0.0, 0.0)))
}

/// `wsl:Debian` or `local`, in words.
fn place(host: &str) -> String {
    host.strip_prefix("wsl:").map_or("this machine".into(), |d| format!("{d} in WSL"))
}

fn foot(tab: &Tab, p: &Pal) -> El {
    let id = tab.id;
    let out = row().h(20.0).gap(14.0).items_center();
    let end = match &tab.life {
        Life::Over(_, code) => row().gap(14.0).items_center()
            .child(t(code.map_or("The shell ended".into(), |n| format!("The shell ended with code {n}")), SMALL, p.warn))
            .child(link("term-again".into(), "Open again", p).on_press(move |s: &mut State| again(s, id))),
        Life::Failed(_) => link("term-again".into(), "Try again", p).on_press(move |s: &mut State| again(s, id)),
        _ if tab.screen.back > 0 => row().gap(14.0).items_center()
            .child(t(super::live::count(tab.screen.back, "line", "lines") + " back", SMALL, p.muted))
            .child(link("term-end".into(), "To the newest line", p).on_press(|s: &mut State| {
                if let Some(x) = s.terminal.session() { x.to_end() }
                (s.terminal.stale, s.terminal.focus) = (true, true);
            })),
        _ => t(tips::keys("Ctrl+Shift+C copies, Ctrl+V pastes, Ctrl+Shift+K opens search", "⇧⌘C copies, ⌘V pastes, ⇧⌘K opens search"), SMALL, p.muted),
    };
    out.child(t(format!("{} on {}", tab.path, place(&tab.host)), SMALL, p.muted).w(0.0).grow(1.0).shrink().truncate()).child(end)
}

fn choices(s: &State) -> Vec<usize> {
    let find = s.terminal.find.text.trim().to_lowercase();
    let mut out: Vec<usize> = (0..s.apps.len()).filter(|&i| s.apps[i].name.to_lowercase().contains(&find) || s.apps[i].path.to_lowercase().contains(&find)).collect();
    out.sort_by_key(|&i| (!s.apps[i].on, s.apps[i].name.to_lowercase()));
    out
}
fn choose(s: &State, p: &Pal) -> El {
    let mut list = col();
    let these = choices(s);
    for &i in &these {
        let x = &s.apps[i];
        list = list.child(row().key(format!("term-in-{i}")).h(34.0).px(14.0).gap(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .hover(p.tint.alpha(0.5)).focusable(true).role("button").label(format!("Open a terminal in {}", x.name)).on_press(move |s: &mut State| open_in(s, i))
            .child(dot(x.on, p)).child(t(x.name.clone(), inter(13.5, 500.0), p.text).w(270.0).truncate())
            .child(t(if x.on { "Running" } else { "" }, SMALL, p.good).w(70.0))
            .child(body(x.path.clone(), p.muted).w(0.0).grow(1.0).shrink().truncate()).child(body(place(&x.host), p.muted)));
    }
    if these.is_empty() {
        list = list.child(row().px(14.0).py(11.0).child(body("No project with that in its name or folder.", p.muted)));
    }
    let find = row().px(14.0).pb(10.0).gap(10.0).items_center()
        .child(row().w(300.0).h(30.0).px(10.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
            .child(text_input(&s.terminal.find, BODY).key("find-terminal").label("Find a project").color(p.text).placeholder("Find a project", p.muted).single_line().w(0.0).grow(1.0).shrink()
                .on_edit(|s: &mut State| &mut s.terminal.find)
                .on_submit(|s: &mut State, _: &mut Tx| if let Some(&i) = choices(s).first() { open_in(s, i) })))
        .children((!s.terminal.open.is_empty()).then(|| link("term-back".into(), "Cancel", p).on_press(|s: &mut State| { let n = s.terminal.sel; s.terminal.show(n) })));
    panel("Open a terminal in a project's folder", "", p).h(0.0).grow(1.0).shrink().child(find)
        .child(col().key("term-list").h(0.0).grow(1.0).shrink().scroll(ScrollSpec::default()).child(list))
}
