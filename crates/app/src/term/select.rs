//! Selecting text and finding links. Plain functions over cells, so they're
//! tested without a window.

use sheprd_protocol::CellData;

/// A cell position counted from the top of the history, so a selection
/// stays on its text while output scrolls the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: i64,
    pub col: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Pos,
    pub head: Pos,
}

impl Selection {
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Whether the cell at (`line`, `col`) is selected. The end is inclusive.
    pub fn contains(&self, line: i64, col: u16) -> bool {
        let (a, b) = self.ordered();
        if line < a.line || line > b.line {
            return false;
        }
        (line > a.line || col >= a.col) && (line < b.line || col <= b.col)
    }
}

/// The text of one row between two columns (inclusive), without the wide
/// characters' spacer cells.
fn row_text(row: &[CellData], from: u16, to: u16) -> String {
    let mut s = String::new();
    for (x, c) in row.iter().enumerate() {
        let x = x as u16;
        if x < from || x > to || c.skip {
            continue;
        }
        s.push_str(if c.symbol.is_empty() { " " } else { &c.symbol });
    }
    s
}

/// The selected text from visible rows. `rows` gives each visible row's
/// absolute line, its cells, and whether it wraps into the next one.
pub fn selected_text<'a>(sel: &Selection, rows: impl Iterator<Item = (i64, &'a [CellData], bool)>) -> String {
    let (a, b) = sel.ordered();
    let mut out = String::new();
    for (line, cells, wraps) in rows {
        if line < a.line || line > b.line {
            continue;
        }
        let from = if line == a.line { a.col } else { 0 };
        let to = if line == b.line { b.col } else { u16::MAX };
        let text = row_text(cells, from, to);
        if wraps && line < b.line {
            out.push_str(&text);
        } else {
            out.push_str(text.trim_end());
            if line < b.line {
                out.push('\n');
            }
        }
    }
    out
}

fn is_word(s: &str) -> bool {
    s.chars().all(|c| c.is_alphanumeric() || "_-./~:@%+#".contains(c)) && !s.is_empty() && s != " "
}

/// The columns of the word under `col` (for a double click).
pub fn word_at(row: &[CellData], col: u16) -> (u16, u16) {
    let word = |x: usize| row.get(x).is_some_and(|c| c.skip || is_word(&c.symbol));
    let col = col as usize;
    if !word(col) {
        return (col as u16, col as u16);
    }
    let mut a = col;
    while a > 0 && word(a - 1) {
        a -= 1;
    }
    let mut b = col;
    while word(b + 1) {
        b += 1;
    }
    (a as u16, b as u16)
}

/// A URL in the row covering `col`, if any: an OSC 8 hyperlink first, then
/// plain `http(s)://` text.
pub fn link_at(row: &[CellData], col: u16, links: &[String]) -> Option<String> {
    if let Some(i) = row.get(col as usize).and_then(|c| c.hyperlink) {
        return links.get(i as usize).cloned();
    }
    // Map text byte offsets back to columns.
    let mut text = String::new();
    let mut cols = Vec::new();
    for (x, c) in row.iter().enumerate() {
        if c.skip {
            continue;
        }
        let sym = if c.symbol.is_empty() { " " } else { c.symbol.as_str() };
        for _ in 0..sym.len() {
            cols.push(x as u16);
        }
        text.push_str(sym);
    }
    let mut start = 0;
    while let Some(off) = text[start..].find("http") {
        let s = start + off;
        let rest = &text[s..];
        if rest.starts_with("http://") || rest.starts_with("https://") {
            let len = rest.find(|c: char| c.is_whitespace() || "<>\"'`|".contains(c)).unwrap_or(rest.len());
            let url = rest[..len].trim_end_matches(['.', ',', ')', ']', ';', ':', '!', '?']);
            let (c0, c1) = (cols[s], cols[s + url.len().max(1) - 1]);
            if (c0..=c1).contains(&col) {
                return Some(url.to_string());
            }
            start = s + len.max(1);
        } else {
            start = s + 4;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(s: &str) -> Vec<CellData> {
        s.chars()
            .map(|c| CellData { symbol: c.to_string(), fg: 0, bg: 0, modifier: 0, skip: false, hyperlink: None })
            .collect()
    }

    #[test]
    fn selection_contains_and_orders() {
        let s = Selection { anchor: Pos { line: 5, col: 3 }, head: Pos { line: 3, col: 7 } };
        assert!(s.contains(3, 7));
        assert!(!s.contains(3, 6));
        assert!(s.contains(4, 0));
        assert!(s.contains(5, 3));
        assert!(!s.contains(5, 4));
    }

    #[test]
    fn copies_across_lines_and_joins_wraps() {
        let a = row("hello world   ");
        let b = row("second line   ");
        let c = row("tail          ");
        let sel = Selection { anchor: Pos { line: 0, col: 6 }, head: Pos { line: 2, col: 3 } };
        let rows = vec![(0, a.as_slice(), false), (1, b.as_slice(), true), (2, c.as_slice(), false)];
        assert_eq!(selected_text(&sel, rows.into_iter()), "world\nsecond line   tail");
    }

    #[test]
    fn wide_characters_copy_once() {
        let mut r = row("a漢 b");
        r[2] = CellData { skip: true, ..r[2].clone() };
        let sel = Selection { anchor: Pos { line: 0, col: 0 }, head: Pos { line: 0, col: 4 } };
        assert_eq!(selected_text(&sel, std::iter::once((0, r.as_slice(), false))), "a漢b");
    }

    #[test]
    fn double_click_picks_a_word_or_path() {
        let r = row("open src/main.rs now");
        assert_eq!(word_at(&r, 7), (5, 15));
        assert_eq!(word_at(&r, 4), (4, 4));
    }

    #[test]
    fn finds_plain_urls() {
        let r = row("see https://example.com/a?b=1). ok");
        assert_eq!(link_at(&r, 10, &[]).as_deref(), Some("https://example.com/a?b=1"));
        assert_eq!(link_at(&r, 0, &[]), None);
        assert_eq!(link_at(&r, 31, &[]), None);
    }

    #[test]
    fn osc8_links_win() {
        let mut r = row("click here");
        r[6].hyperlink = Some(0);
        assert_eq!(link_at(&r, 6, &["https://x.dev".into()]).as_deref(), Some("https://x.dev"));
    }
}
