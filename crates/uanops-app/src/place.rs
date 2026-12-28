//! Where the window opens: as it was left, and always whole on a screen that is there now.
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use rune::{Display, WindowPlacement};
use serde_json::{Value, json};
use uanops_core::store::{JsonStore, data_dir};

/// The size it has at first, in points.
pub const SIZE: (f32, f32) = (1440.0, 900.0);
/// It cannot be made smaller than this, where every button is still in reach.
pub const SMALLEST: (f32, f32) = (760.0, 520.0);
/// What a title bar takes above the content, and the room left around a window that opens for the first time, in points.
const TITLE: f64 = 32.0;
const ROOM: f64 = 12.0;
/// Windows counts an edge to the frame that is not seen, and draws a thin line around the content.
const UNSEEN: f64 = if cfg!(windows) { 6.0 } else { 0.0 };
const LINES: f64 = 3.0;
const WHAT: &str = "place";

type Area = ((i32, i32), (u32, u32));

/// A window's frame as it was left, in pixels, and how many of those made a point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Left {
    at: (i32, i32),
    size: (u32, u32),
    scale: f64,
    maximized: bool,
}

impl Left {
    fn of(p: &WindowPlacement) -> Option<Left> {
        // One in the taskbar or full screen says nothing about where to open.
        if p.minimized || p.full_screen {
            return None;
        }
        let (at, size) = p.restore.unwrap_or((p.position, p.content_size));
        Some(Left { at, size, scale: p.scale, maximized: p.maximized })
    }
    fn json(&self) -> Value {
        json!({ "x": self.at.0, "y": self.at.1, "width": self.size.0, "height": self.size.1, "scale": self.scale, "maximized": self.maximized })
    }
    fn read(v: &Value) -> Option<Left> {
        let n = |k: &str| v[k].as_i64().and_then(|n| i32::try_from(n).ok());
        let scale = v["scale"].as_f64().filter(|s| (0.5..=8.0).contains(s))?;
        let size = (u32::try_from(n("width")?).ok()?, u32::try_from(n("height")?).ok()?);
        (size.0 > 0 && size.1 > 0).then_some(Left { at: (n("x")?, n("y")?), size, scale, maximized: v["maximized"] == true })
    }
}

/// The screens as (usable area, pixels in a point), the main one first.
fn open_at(left: Option<Left>, screens: &[(Area, f64)]) -> Option<WindowPlacement> {
    // The one that has most of the window, or the main one when it is on none of them.
    let shared = |((x, y), (w, h)): Area| left.map_or(0, |l| {
        let span = |a: i32, n: u32, b: i32, m: u32| (i64::from(a) + i64::from(n)).min(i64::from(b) + i64::from(m)) - i64::from(a.max(b));
        span(l.at.0, l.size.0, x, w).max(0) * span(l.at.1, l.size.1, y, h).max(0)
    });
    let most = screens.iter().map(|s| shared(s.0)).max()?;
    let &(((x, y), (w, h)), scale) = screens.iter().find(|s| shared(s.0) == most)?;
    let (x, y, w, h) = (f64::from(x), f64::from(y), f64::from(w), f64::from(h));
    let room = if left.is_some() { 0.0 } else { ROOM * scale };
    let (want_w, want_h) = left.map_or((f64::from(SIZE.0) * scale, f64::from(SIZE.1) * scale), |l| (f64::from(l.size.0) * scale / l.scale, f64::from(l.size.1) * scale / l.scale));
    let title = TITLE * scale;
    let (width, height) = (want_w.min(w - LINES * scale - 2.0 * room).floor(), want_h.min(h - title - 2.0 * room).floor());
    let x = x - UNSEEN * scale;
    let (spare_w, spare_h) = ((w - LINES * scale - width).max(0.0), (h - title - height).max(0.0));
    let at = match left {
        Some(l) if most > 0 => (f64::from(l.at.0).clamp(x, x + spare_w), f64::from(l.at.1).clamp(y, y + spare_h)),
        _ => (x + spare_w / 2.0, y + spare_h / 2.0),
    };
    Some(WindowPlacement {
        position: (at.0 as i32, at.1 as i32),
        content_size: (width.max(1.0) as u32, height.max(1.0) as u32),
        scale,
        maximized: left.is_some_and(|l| l.maximized),
        ..Default::default()
    })
}

/// Read before there is a window: it is one small file.
pub fn start(displays: &[Display]) -> Option<WindowPlacement> {
    let mut screens: Vec<_> = displays.iter().map(|d| (!d.primary, (d.work_area(), d.scale))).collect();
    screens.sort_by_key(|s| s.0);
    let left = data_dir().ok().and_then(|d| JsonStore::new(d).load_window::<Value>(WHAT)).and_then(|v| Left::read(&v));
    open_at(left, &screens.into_iter().map(|s| s.1).collect::<Vec<_>>())
}

/// Keeps it for next time, once the window has been still for a moment.
pub fn keep(p: &WindowPlacement) {
    static TO: OnceLock<Sender<Left>> = OnceLock::new();
    let Some(left) = Left::of(p) else { return };
    let to = TO.get_or_init(|| {
        let (to, moved) = channel::<Left>();
        std::thread::spawn(move || {
            while let Ok(mut last) = moved.recv() {
                while let Ok(l) = moved.recv_timeout(Duration::from_millis(250)) {
                    last = l;
                }
                if let Ok(d) = data_dir() {
                    let _ = JsonStore::new(d).save_window(WHAT, &last.json());
                }
            }
        });
        to
    });
    let _ = to.send(left);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: (Area, f64) = (((0, 0), (2256, 1432)), 1.5);
    const BESIDE: (Area, f64) = (((2256, 0), (1920, 1040)), 1.0);

    /// Whether all of it is on that screen, with its title bar.
    fn whole(p: &WindowPlacement, ((x, y), (w, h)): Area, scale: f64) -> bool {
        p.position.0 >= x - (UNSEEN * scale) as i32 && p.position.1 >= y && p.position.0 + p.content_size.0 as i32 + (UNSEEN * scale) as i32 <= x + w as i32
            && p.position.1 + p.content_size.1 as i32 + (TITLE * scale) as i32 <= y + h as i32
    }

    #[test]
    fn opens_whole_on_the_screen() {
        for s in [LAPTOP, BESIDE, (((0, 0), (1366, 728)), 1.0), (((0, 0), (3840, 2080)), 1.0), (((-1080, -300), (1080, 1880)), 1.25)] {
            let p = open_at(None, &[s]).unwrap();
            assert!(whole(&p, s.0, s.1), "{p:?} on {s:?}");
        }
        assert_eq!(open_at(None, &[(((0, 0), (3840, 2080)), 1.0)]).unwrap().content_size, (1440, 900), "not larger than it has to be");
        assert_eq!(open_at(None, &[]), None);
    }

    #[test]
    fn opens_where_it_was_left() {
        let left = |x, y, w, h, scale| Left { at: (x, y), size: (w, h), scale, maximized: false };
        let p = open_at(Some(left(300, 200, 1500, 900, 1.5)), &[LAPTOP, BESIDE]).unwrap();
        assert_eq!((p.position, p.content_size), ((300, 200), (1500, 900)));
        let p = open_at(Some(left(2400, 50, 1200, 800, 1.0)), &[LAPTOP, BESIDE]).unwrap();
        assert_eq!((p.position, p.content_size), ((2400, 50), (1200, 800)), "on the second screen");
        // That one is unplugged: the same size in points, in the middle of the other.
        let p = open_at(Some(left(2400, 50, 1200, 800, 1.0)), &[LAPTOP]).unwrap();
        assert_eq!(p.content_size, (1800, 1200));
        assert!(whole(&p, LAPTOP.0, 1.5) && (200..240).contains(&p.position.0));
        // It hung over the edge, or was made for a larger screen.
        for l in [left(161, 152, 2160, 1350, 1.5), left(-500, 900, 1500, 900, 1.5), left(0, 0, 3800, 2000, 1.5)] {
            assert!(whole(&open_at(Some(l), &[LAPTOP]).unwrap(), LAPTOP.0, 1.5), "{l:?}");
        }
        // A full one goes back to its smaller size, and stays full.
        let full = WindowPlacement { position: (-12, -12), content_size: (2256, 1400), scale: 1.5, maximized: true, restore: Some(((300, 200), (1500, 900))), ..Default::default() };
        let l = Left::of(&full).unwrap();
        assert_eq!(Left::read(&l.json()), Some(l));
        assert!(l.maximized && l.at == (300, 200));
        assert_eq!(Left::of(&WindowPlacement { minimized: true, ..full }), None);
        assert_eq!(Left::read(&json!({ "x": 1, "y": 1, "width": 0, "height": 5, "scale": 1.0 })), None);
    }
}
