//! Drawing the grid: background runs, then text runs, then the cursor.
//! Narrow cells sharing a style are shaped as one run on a fixed grid;
//! wide characters get their own run so they take two cells.

use super::blocks;
use super::select::Selection;
use super::session::Screen;
use super::{Fitter, Look};
use crate::theme;
use codes_hq_backend::Size;
use gpui::{
    App, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, SharedString, TextAlign, TextRun, UnderlineStyle,
    Window, fill, point, px, rgb, size,
};
use sheprd_protocol::CellData;
use sheprd_terminal::{BOLD, DIM, HIDDEN, ITALIC, REVERSED, STRIKETHROUGH, UNDERLINE};
use std::sync::Mutex;

pub struct Paint {
    pub bounds: Bounds<Pixels>,
    pub font: Font,
    pub font_size: Pixels,
    pub focused: bool,
    pub selection: Option<Selection>,
    pub marked: String,
}

/// The 16 colours come from the look (D20): a soft set for herdr's dark grey
/// background (D18), or a darker one for the light Evening background.
fn palette(i: u8) -> u32 {
    match i {
        0..=15 => theme::pal().ansi[i as usize],
        16..=231 => {
            let i = i - 16;
            let v = |n: u8| if n == 0 { 0 } else { 55 + n as u32 * 40 };
            (v(i / 36) << 16) | (v((i / 6) % 6) << 8) | v(i % 6)
        }
        _ => {
            let g = 8 + (i as u32 - 232) * 10;
            (g << 16) | (g << 8) | g
        }
    }
}

/// Named 1..=16, indexed 0x010000XX, RGB 0x02RRGGBB, 0 = default.
fn color(c: u32, default: u32) -> u32 {
    match c >> 24 {
        1 => palette((c & 0xff) as u8),
        2 => c & 0xff_ffff,
        _ if c == 0 => default,
        _ => palette((c - 1) as u8),
    }
}

fn mix(a: u32, b: u32) -> u32 {
    ((a & 0xfefefe) >> 1) + ((b & 0xfefefe) >> 1)
}

/// Foreground and background of a cell after reverse, dim and hidden.
fn cell_colors(c: &CellData) -> (u32, u32) {
    let mut fg = color(c.fg, theme::pal().term_fg);
    let mut bg = color(c.bg, theme::pal().term_bg);
    if c.modifier & REVERSED != 0 {
        std::mem::swap(&mut fg, &mut bg);
    }
    if c.modifier & DIM != 0 {
        fg = mix(fg, bg);
    }
    if c.modifier & HIDDEN != 0 {
        fg = bg;
    }
    (fg, bg)
}

fn same_style(a: &CellData, b: &CellData) -> bool {
    a.fg == b.fg && a.bg == b.bg && a.modifier == b.modifier
}

fn hsla(c: u32) -> Hsla {
    rgb(c).into()
}

/// Where the `i`th cell edge falls, rounded to a whole screen pixel. At a
/// scale like 1.333 an unrounded edge lands inside a pixel; two neighbouring
/// boxes then each half-cover it and the background shows through as a thin
/// line. Rounded edges are shared exactly. The result is in screen pixels.
fn edge(base: f32, i: usize, step: f32, scale: f32) -> f32 {
    ((base + step * i as f32) * scale).round()
}

/// A box from screen-pixel edges, back in GPUI's logical pixels.
fn snapped(x0: f32, y0: f32, x1: f32, y1: f32, scale: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x0 / scale), px(y0 / scale)), size(px((x1 - x0) / scale), px((y1 - y0) / scale)))
}

pub fn paint(p: &Paint, screen: &Mutex<Screen>, fit: &Fitter, window: &mut Window, cx: &mut App) -> Look {
    let ts = window.text_system().clone();
    let fid = ts.resolve_font(&p.font);
    let cell_w = ts.advance(fid, p.font_size, 'm').map(|s| f32::from(s.width)).unwrap_or(8.4);
    let line_h = (f32::from(p.font_size) * 1.3).round();
    let cols = ((f32::from(p.bounds.size.width) / cell_w).floor() as u16).clamp(2, 1000);
    let rows = ((f32::from(p.bounds.size.height) / line_h).floor() as u16).clamp(1, 1000);
    fit(Size { cols, rows });

    let mut s = screen.lock().unwrap();
    s.sync();
    let m = s.metrics();
    let top = m.history as i64 - m.offset as i64;
    let origin = p.bounds.origin;
    let (cw, lh) = (px(cell_w), px(line_h));
    let grid = &s.grid;
    let mut text = String::new();
    let scale = window.scale_factor();
    let (ox, oy) = (f32::from(origin.x), f32::from(origin.y));
    let col_edge = |i: usize| edge(ox, i, cell_w, scale);
    // A light line is one screen pixel at 1x and 2x, two from 1.5x up.
    let light = scale.round().max(1.);

    for y in 0..grid.h {
        let row = grid.row(y);
        let line = top + y as i64;
        let ly = origin.y + lh * y as f32;
        let (top_px, bottom_px) = (edge(oy, y as usize, line_h, scale), edge(oy, y as usize + 1, line_h, scale));
        let selected = |x: usize| p.selection.is_some_and(|sel| !sel.is_empty() && sel.contains(line, x as u16));

        // Backgrounds: runs of one colour.
        let mut x = 0;
        while x < row.len() {
            let bg = if selected(x) { theme::pal().term_selection } else { cell_colors(&row[x]).1 };
            let start = x;
            while x < row.len() && (if selected(x) { theme::pal().term_selection } else { cell_colors(&row[x]).1 }) == bg {
                x += 1;
            }
            if bg != theme::pal().term_bg {
                window.paint_quad(fill(snapped(col_edge(start), top_px, col_edge(x), bottom_px, scale), rgb(bg)));
            }
        }

        // Text: runs of one style; a wide character is a run of its own.
        let mut x = 0;
        while x < row.len() {
            let c = &row[x];
            if c.skip {
                x += 1;
                continue;
            }
            let wide = row.get(x + 1).is_some_and(|n| n.skip);
            // Block and line characters: boxes, not glyphs (see blocks.rs).
            if let Some(ch) = blocks::drawn(&c.symbol).filter(|_| !wide) {
                let fg = cell_colors(c).0;
                let cell = [col_edge(x), top_px, col_edge(x + 1), bottom_px];
                for r in blocks::boxes(ch, cell, light).unwrap_or_default() {
                    let mut col = hsla(fg);
                    col.a *= r.alpha;
                    window.paint_quad(fill(snapped(r.x0, r.y0, r.x1, r.y1, scale), col));
                }
                x += 1;
                continue;
            }
            let start = x;
            text.clear();
            text.push_str(if c.symbol.is_empty() { " " } else { &c.symbol });
            x += 1 + usize::from(wide);
            if !wide {
                while x < row.len() {
                    let n = &row[x];
                    if n.skip || row.get(x + 1).is_some_and(|m| m.skip) || !same_style(n, c) || blocks::drawn(&n.symbol).is_some() {
                        break;
                    }
                    text.push_str(if n.symbol.is_empty() { " " } else { &n.symbol });
                    x += 1;
                }
            }
            if text.trim().is_empty() && c.modifier & (UNDERLINE | STRIKETHROUGH) == 0 {
                continue;
            }
            let (fg, _) = cell_colors(c);
            let mut f = p.font.clone();
            if c.modifier & BOLD != 0 {
                f.weight = FontWeight::BOLD;
            }
            if c.modifier & ITALIC != 0 {
                f.style = FontStyle::Italic;
            }
            let color = hsla(fg);
            let run = TextRun {
                len: text.len(),
                font: f,
                color,
                background_color: None,
                underline: (c.modifier & UNDERLINE != 0).then_some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false }),
                strikethrough: (c.modifier & STRIKETHROUGH != 0)
                    .then_some(gpui::StrikethroughStyle { thickness: px(1.), color: Some(color) }),
            };
            let shaped = ts.shape_line(SharedString::from(text.clone()), p.font_size, &[run], (!wide).then_some(cw));
            let _ = shaped.paint(point(origin.x + cw * start as f32, ly), lh, TextAlign::Left, None, window, cx);
        }
    }

    // Cursor, or the IME's text being composed.
    if let Some(cur) = grid.cursor.as_ref().filter(|c| c.visible) {
        let at = point(origin.x + cw * cur.x as f32, origin.y + lh * cur.y as f32);
        if !p.marked.is_empty() {
            let color = hsla(theme::pal().term_text);
            let run = TextRun {
                len: p.marked.len(),
                font: p.font.clone(),
                color,
                background_color: Some(hsla(theme::pal().term_panel)),
                underline: Some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false }),
                strikethrough: None,
            };
            let shaped = ts.shape_line(SharedString::from(p.marked.clone()), p.font_size, &[run], None);
            let _ = shaped.paint(at, lh, TextAlign::Left, None, window, cx);
        } else {
            let (cx, cy) = (cur.x as usize, cur.y as usize);
            let cell = snapped(col_edge(cx), edge(oy, cy, line_h, scale), col_edge(cx + 1), edge(oy, cy + 1, line_h, scale), scale);
            let mut col = hsla(theme::pal().term_text);
            if !p.focused {
                // Hollow block while another window or panel has the keys.
                window.paint_quad(gpui::outline(cell, col, gpui::BorderStyle::Solid));
            } else {
                let b = match cur.shape {
                    3 | 4 => Bounds::new(point(cell.origin.x, cell.bottom() - px(2.)), size(cell.size.width, px(2.))),
                    5 | 6 => Bounds::new(cell.origin, size(px(2.), cell.size.height)),
                    _ => {
                        col.a = 0.6;
                        cell
                    }
                };
                window.paint_quad(fill(b, col));
            }
        }
    }

    Look { cell_w, line_h, origin, cols, rows }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(fg: u32, bg: u32, modifier: u16) -> CellData {
        CellData { symbol: "x".into(), fg, bg, modifier, skip: false, hyperlink: None }
    }

    #[test]
    fn colour_encodings() {
        assert_eq!(color(0, 0x123456), 0x123456);
        assert_eq!(color(2, 0), palette(1));
        assert_eq!(color(0x0100_0010, 0), 0x000000); // index 16: cube black
        assert_eq!(color(0x02AB_CDEF, 0), 0xABCDEF);
        assert_eq!(palette(232), 0x080808);
    }

    #[test]
    fn edges_are_whole_pixels_and_shared() {
        let scale = 4. / 3.;
        let (base, step) = (13.4, 8.4);
        for i in 0..50 {
            let e = edge(base, i, step, scale);
            assert_eq!(e, e.round());
            // Cell i ends where cell i+1 starts, so no gap and no overlap.
            assert!(edge(base, i + 1, step, scale) > e);
        }
    }

    #[test]
    fn reverse_and_hidden() {
        let (fg, bg) = cell_colors(&cell(0, 0, REVERSED));
        assert_eq!((fg, bg), (theme::pal().term_bg, theme::pal().term_fg));
        let (fg, bg) = cell_colors(&cell(0x02FF_0000, 0, HIDDEN));
        assert_eq!(fg, bg);
    }
}
