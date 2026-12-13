//! Block and line characters drawn as boxes instead of font glyphs, the way
//! Alacritty, WezTerm and Ghostty do it. A font's `█` is only as tall as the
//! font, but a row is taller and a cell isn't a whole number of pixels, so
//! glyph blocks leave thin gaps: OpenCode's big logo showed a grid and its
//! input box's left bar was broken. Boxes fill the cell edge to edge.
//!
//! Everything here is in screen pixels, already rounded, so neighbouring
//! cells share one edge. Rounded corners, double and dashed lines stay with
//! the font, so Claude Code's rounded boxes look as before.

/// One filled box, in screen pixels. `alpha` is below 1 only for shades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub alpha: f32,
}

/// The one character in a cell's symbol, if it is one we draw ourselves.
pub fn drawn(symbol: &str) -> Option<char> {
    let mut it = symbol.chars();
    let c = it.next()?;
    (it.next().is_none() && (block(c).is_some() || arms(c).is_some())).then_some(c)
}

/// The boxes for `c` in the cell `[x0, y0, x1, y1]` (whole screen pixels).
/// `light` is a light line's thickness in screen pixels; heavy is double.
pub fn boxes(c: char, cell: [f32; 4], light: f32) -> Option<Vec<Rect>> {
    let [x0, y0, x1, y1] = cell;
    let (w, h) = (x1 - x0, y1 - y0);
    if let Some(parts) = block(c) {
        let at = |f: f32, a: f32, b: f32| (a + f * (b - a)).round();
        return Some(
            parts
                .into_iter()
                .flatten()
                .map(|(fx0, fy0, fx1, fy1, alpha)| Rect {
                    x0: at(fx0, x0, x1),
                    y0: at(fy0, y0, y1),
                    x1: at(fx1, x0, x1),
                    y1: at(fy1, y0, y1),
                    alpha,
                })
                .collect(),
        );
    }
    let [up, right, down, left] = arms(c)?;
    let t = |weight: u8| light * weight as f32;
    let (tv, th) = (t(up.max(down)), t(left.max(right)));
    let tmax = t(up.max(down).max(left).max(right));
    // The centre square every arm reaches into, so corners join.
    let cx = x0 + ((w - tmax) / 2.).round();
    let cy = y0 + ((h - tmax) / 2.).round();
    let vx = x0 + ((w - tv) / 2.).round();
    let hy = y0 + ((h - th) / 2.).round();
    // A straight line is one box.
    if left == 0 && right == 0 && up == down {
        return Some(vec![Rect { x0: vx, y0, x1: vx + tv, y1, alpha: 1. }]);
    }
    if up == 0 && down == 0 && left == right {
        return Some(vec![Rect { x0, y0: hy, x1, y1: hy + th, alpha: 1. }]);
    }
    let mut out = Vec::new();
    let mut add = |x0: f32, y0: f32, x1: f32, y1: f32| out.push(Rect { x0, y0, x1, y1, alpha: 1. });
    if up > 0 {
        add(vx, y0, vx + t(up), cy + tmax);
    }
    if down > 0 {
        add(vx, cy, vx + t(down), y1);
    }
    if left > 0 {
        add(x0, hy, cx + tmax, hy + t(left));
    }
    if right > 0 {
        add(cx, hy, x1, hy + t(right));
    }
    Some(out)
}

type Part = (f32, f32, f32, f32, f32);

/// Blocks U+2580..=U+259F as up to three parts in cell fractions.
fn block(c: char) -> Option<[Option<Part>; 3]> {
    let one = |p: Part| Some([Some(p), None, None]);
    const UL: Part = (0., 0., 0.5, 0.5, 1.);
    const UR: Part = (0.5, 0., 1., 0.5, 1.);
    const LL: Part = (0., 0.5, 0.5, 1., 1.);
    const LR: Part = (0.5, 0.5, 1., 1., 1.);
    let n = c as u32;
    match c {
        '▀' => one((0., 0., 1., 0.5, 1.)),
        // ▁ to █: the lower 1/8 to 8/8.
        '\u{2581}'..='\u{2588}' => one((0., 1. - (n - 0x2580) as f32 / 8., 1., 1., 1.)),
        // ▉ to ▏: the left 7/8 to 1/8.
        '\u{2589}'..='\u{258F}' => one((0., 0., (0x2590 - n) as f32 / 8., 1., 1.)),
        '▐' => one((0.5, 0., 1., 1., 1.)),
        '░' => one((0., 0., 1., 1., 0.25)),
        '▒' => one((0., 0., 1., 1., 0.5)),
        '▓' => one((0., 0., 1., 1., 0.75)),
        '▔' => one((0., 0., 1., 0.125, 1.)),
        '▕' => one((0.875, 0., 1., 1., 1.)),
        '▖' => one(LL),
        '▗' => one(LR),
        '▘' => one(UL),
        '▙' => Some([Some(UL), Some(LL), Some(LR)]),
        '▚' => Some([Some(UL), Some(LR), None]),
        '▛' => Some([Some(UL), Some(UR), Some(LL)]),
        '▜' => Some([Some(UL), Some(UR), Some(LR)]),
        '▝' => one(UR),
        '▞' => Some([Some(UR), Some(LL), None]),
        '▟' => Some([Some(UR), Some(LL), Some(LR)]),
        _ => None,
    }
}

/// Straight lines, corners, tees and crosses, light (1) and heavy (2), as
/// arms: up, right, down, left.
fn arms(c: char) -> Option<[u8; 4]> {
    Some(match c {
        '─' => [0, 1, 0, 1],
        '━' => [0, 2, 0, 2],
        '│' => [1, 0, 1, 0],
        '┃' => [2, 0, 2, 0],
        '┌' => [0, 1, 1, 0],
        '┏' => [0, 2, 2, 0],
        '┐' => [0, 0, 1, 1],
        '┓' => [0, 0, 2, 2],
        '└' => [1, 1, 0, 0],
        '┗' => [2, 2, 0, 0],
        '┘' => [1, 0, 0, 1],
        '┛' => [2, 0, 0, 2],
        '├' => [1, 1, 1, 0],
        '┣' => [2, 2, 2, 0],
        '┤' => [1, 0, 1, 1],
        '┫' => [2, 0, 2, 2],
        '┬' => [0, 1, 1, 1],
        '┳' => [0, 2, 2, 2],
        '┴' => [1, 1, 0, 1],
        '┻' => [2, 2, 0, 2],
        '┼' => [1, 1, 1, 1],
        '╋' => [2, 2, 2, 2],
        '╴' => [0, 0, 0, 1],
        '╵' => [1, 0, 0, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 1, 0],
        '╸' => [0, 0, 0, 2],
        '╹' => [2, 0, 0, 0],
        '╺' => [0, 2, 0, 0],
        '╻' => [0, 0, 2, 0],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: [f32; 4] = [10., 20., 21., 43.];

    fn one(c: char) -> Rect {
        let b = boxes(c, CELL, 1.).unwrap();
        assert_eq!(b.len(), 1, "{c}");
        b[0]
    }

    #[test]
    fn blocks_fill_their_part() {
        assert_eq!(one('█'), Rect { x0: 10., y0: 20., x1: 21., y1: 43., alpha: 1. });
        let top = one('▀');
        let bottom = one('▄');
        assert_eq!((top.y0, top.y1, bottom.y0, bottom.y1), (20., 32., 32., 43.));
        assert_eq!(one('▓').alpha, 0.75);
        assert_eq!(one('▌').x1, 16.);
        assert_eq!(boxes('▚', CELL, 1.).unwrap().len(), 2);
    }

    #[test]
    fn lines_reach_the_cell_edges() {
        let bar = one('┃');
        assert_eq!((bar.y0, bar.y1, bar.x1 - bar.x0), (20., 43., 2.));
        let dash = one('─');
        assert_eq!((dash.x0, dash.x1, dash.y1 - dash.y0), (10., 21., 1.));
        // A corner's arms meet.
        let corner = boxes('┌', CELL, 1.).unwrap();
        let (down, right) = (corner[0], corner[1]);
        assert!(down.y0 <= right.y0 && down.x1 >= right.x0);
    }

    #[test]
    fn the_rest_stay_with_the_font() {
        assert_eq!(drawn("█"), Some('█'));
        assert_eq!(drawn("╭"), None);
        assert_eq!(drawn("═"), None);
        assert_eq!(drawn("a"), None);
        assert_eq!(drawn("█a"), None);
        assert_eq!(drawn(""), None);
    }
}
