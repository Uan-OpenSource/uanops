//! Columns that sort, and project names that lead to the project.
use super::live::open;
use super::*;
use rune::Cursor;
use std::cmp::Ordering;

/// The sorted column of each table and whether it runs downwards. A table that is not in here has its own order,
/// usually what matters most first.
pub type Sorts = std::collections::BTreeMap<String, (usize, bool)>;

thread_local! {
    /// The width of the window.
    static WIDE: std::cell::Cell<f32> = const { std::cell::Cell::new(1600.0) };
}
pub(super) fn begin(width: f32) {
    WIDE.set(width);
}
/// Too narrow for panels beside each other.
pub(super) fn narrow() -> bool {
    WIDE.get() < 1120.0
}
/// A page and the panel on its right, which goes below it in a narrow window, this high.
pub(super) fn beside(main: El, side: El, high: f32, p: &Pal) -> El {
    if !narrow() {
        return row().child(main).child(side);
    }
    col().child(main.w_full().h(0.0).min_h(0.0)).child(col().key("below").w_full().h(high).min_h(high).border_sides([1.0, 0.0, 0.0, 0.0], p.line).fill(p.surface).scroll(ScrollSpec::default())
        .child(col().child(side.w_full().border_sides([0.0; 4], p.line))))
}
/// A list that takes the room that is left and scrolls, or is as long as it is where everything around it scrolls.
pub(super) fn rest(list: El, whole: bool) -> El {
    if whole { list } else { col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list) }
}
/// The width of the panel on the right, as far as it is there.
pub(super) fn aside(w: f32) -> f32 {
    if narrow() { 0.0 } else { w }
}

/// What a table's rows have beside the sidebar and `aside`, the panels next to the table.
pub(super) fn room(aside: f32) -> f32 {
    const AROUND: f32 = 40.0 + 2.0 + 28.0;
    WIDE.get() - SIDEBAR - AROUND - aside
}

/// The widths of columns with `gap` between them, the first one a name. Where they do not fit, those in `least` go first, in
/// that order, and then the name gets smaller. A column that is left out has no width.
pub(super) fn widths<const N: usize>(mut w: [f32; N], room: f32, gap: f32, least: &[usize]) -> [f32; N] {
    const NAME: f32 = 140.0;
    let left = |w: &[f32; N]| room - w[1..].iter().filter(|x| **x > 0.0).map(|x| x + gap).sum::<f32>();
    for &c in least {
        if left(&w) >= NAME { break }
        w[c] = 0.0;
    }
    w[0] = left(&w).clamp(80.0, w[0]);
    w
}
/// One cell. The same width in the header and in every row, whatever is in it: otherwise each row would shrink differently.
pub(super) fn cell(w: f32, e: El) -> Option<El> {
    (w > 0.0).then(|| row().w(w).min_w(w).items_center().child(e))
}

/// First the way that column is most useful, then the other way, then back to the table's own order.
fn turn(sorts: &mut Sorts, table: &str, column: usize, down_first: bool) {
    match sorts.get(table) {
        Some(&now) if now == (column, down_first) => sorts.insert(table.into(), (column, !down_first)),
        Some(&(c, _)) if c == column => sorts.remove(table),
        _ => sorts.insert(table.into(), (column, down_first)),
    };
}

/// A column's name; pressing it sorts by it.
pub(super) fn th(s: &State, table: &'static str, column: usize, label: &'static str, down_first: bool, p: &Pal) -> El {
    let now = s.sorts.get(table).filter(|n| n.0 == column).map(|n| n.1);
    let says = match now { None => "", Some(false) => ", sorted upwards", Some(true) => ", sorted downwards" };
    let key = format!("sort-{table}-{column}");
    tip(row().key(key.clone()).h(22.0).gap(3.0).items_center().radius(4.0).hover_fill(p.muted.alpha(0.16)).cursor(Cursor::Pointer)
        .focusable(true).role("button").label(format!("Sort by {label}{says}"))
        .on_press(move |s: &mut State| {
            turn(&mut s.sorts, table, column, down_first);
            crate::live::save_sorts(s);
        })
        .child(t(label, SMALL, if now.is_some() { p.text } else { p.muted }))
        .children(now.map(|down| t(if down { "↓" } else { "↑" }, SMALL, p.text))), &key)
}

/// `by` compares two rows in a column, smallest first. Equal rows keep the order they had.
pub(super) fn sort<T>(s: &State, table: &str, rows: &mut [T], by: impl Fn(usize, &T, &T) -> Ordering) {
    if let Some(&(column, down)) = s.sorts.get(table) {
        rows.sort_by(|a, b| if down { by(column, b, a) } else { by(column, a, b) });
    }
}

pub(super) fn words(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

/// A project's name inside a row that does something else when pressed.
pub(super) fn name(key: String, s: &State, i: usize, tab: usize, f: TextStyle, w: f32, p: &Pal) -> El {
    let name = &s.apps[i].name;
    row().w(w).min_w(w).child(row().key(key).shrink().radius(4.0).hover_alone().hover_fill(p.muted.alpha(0.22)).cursor(Cursor::Pointer)
        .focusable(true).role("link").label(format!("Open {name}")).on_press(open(i, tab))
        .child(underlined(name, f, p.text, p).shrink().truncate()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_go_in_order_when_there_is_no_room() {
        let all = [240.0, 90.0, 140.0, 50.0];
        assert_eq!(widths(all, 900.0, 10.0, &[2, 1]), all);
        assert_eq!(widths(all, 500.0, 10.0, &[2, 1]), [190.0, 90.0, 140.0, 50.0], "a shorter name is enough");
        assert_eq!(widths(all, 400.0, 10.0, &[2, 1]), [240.0, 90.0, 0.0, 50.0]);
        assert_eq!(widths(all, 100.0, 10.0, &[2, 1]), [80.0, 0.0, 0.0, 50.0]);
    }

    #[test]
    fn a_column_sorts_both_ways_and_then_lets_go() {
        let mut s = State::default();
        let mut press = |column, down_first| {
            turn(&mut s.sorts, "t", column, down_first);
            let mut rows = [(2, 'a'), (3, 'b'), (1, 'c'), (2, 'd')];
            sort(&s, "t", &mut rows, |c, a, b| if c == 0 { a.0.cmp(&b.0) } else { a.1.cmp(&b.1) });
            rows.map(|r| r.1).iter().collect::<String>()
        };
        assert_eq!([press(0, true), press(0, true), press(0, true)], ["badc", "cadb", "abcd"], "equal rows stay as they were");
        assert_eq!([press(0, false), press(1, true)], ["cadb", "dcba"], "another column starts over");
    }
}
