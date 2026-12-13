//! Paints a scene built by `OfficeView::scene`.

use super::{Cam, Item};
use crate::theme;
use gpui::{
    App, BorderStyle, Bounds, BoxShadow, Corners, FontWeight, Hsla, PathBuilder, Pixels, SharedString, TextAlign,
    TextRun, Window, font, point, px, quad, rgb, size,
};

/// RENDERING.md "Labels and bubbles": pixel text is Jersey 10.
const PIXEL_FONT: &str = "Jersey 10";

fn hsla(c: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(c).into();
    h.a = a;
    h
}

fn polygon(pts: &[(f32, f32)], cam: &Cam, color: Hsla, window: &mut Window) {
    let mut b = PathBuilder::fill();
    for (i, p) in pts.iter().enumerate() {
        let s = cam.screen(*p);
        if i == 0 { b.move_to(s) } else { b.line_to(s) }
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

fn outline(pts: &[(f32, f32)], cam: &Cam, color: Hsla, width: f32, window: &mut Window) {
    let mut b = PathBuilder::stroke(px(width));
    for (i, p) in pts.iter().enumerate() {
        let s = cam.screen(*p);
        if i == 0 { b.move_to(s) } else { b.line_to(s) }
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// Shapes one line of text; returns it with its width.
fn text(s: &str, family: &'static str, weight: FontWeight, size_px: f32, color: Hsla, window: &mut Window) -> (gpui::ShapedLine, f32) {
    let mut f = font(family);
    f.weight = weight;
    let run = TextRun { len: s.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(SharedString::from(s.to_string()), px(size_px), &[run], None);
    let w = f32::from(line.width);
    (line, w)
}

/// Long names end in "…" (RENDERING.md "Labels and bubbles").
fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max - 1).collect::<String>() + "…" }
}

/// Each item gets its own layer: inside one layer GPUI groups primitives
/// by kind (quads, paths, images), which would lose the draw order.
pub fn paint(items: &[Item], cam: &Cam, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    for item in items {
        window.paint_layer(bounds, |window| paint_item(item, cam, window, cx));
    }
}

fn paint_item(item: &Item, cam: &Cam, window: &mut Window, cx: &mut App) {
    let k = cam.k;
    {
        match item {
            Item::Poly(pts, c) => polygon(pts, cam, hsla(*c, 1.0), window),
            Item::Outline { pts, color, alpha, width } => outline(pts, cam, hsla(*color, *alpha), width * k.max(0.25), window),
            Item::Image { img, frame, x, y, w, h } => {
                let b = Bounds::new(cam.screen((*x, *y)), size(px(w * k), px(h * k)));
                let _ = window.paint_image(b, b, Corners::default(), img.clone(), *frame, false);
            }
            Item::Label { cx: lx, top, text: name, sub, bg, fg, dots, struck, lamp } => {
                // Sized like the terminal side's text (D18).
                let fs = 13. * k;
                let (line, tw) = text(&ellipsize(name, 22), theme::FONT_TITLE, FontWeight::SEMIBOLD, fs, hsla(*fg, 1.0), window);
                // What the agent is doing away from the desk: lighter, after the name (E9).
                let sub = sub.map(|s| text(s, theme::FONT_TITLE, FontWeight::NORMAL, fs, hsla(*fg, 0.62), window));
                let sub_w = sub.as_ref().map_or(0., |(_, w)| w + 5. * k);
                let dot = 8. * k;
                let dots_w = dots.len() as f32 * dot + dots.len().saturating_sub(1) as f32 * 4. * k;
                let (pad_x, pad_y, lh) = (10. * k, 4. * k, fs * 1.3);
                let w = pad_x * 2. + dots_w + 7. * k + tw + sub_w;
                let h = pad_y * 2. + lh;
                let o = cam.screen((*lx, *top));
                let left = o.x - px(w / 2.);
                let b = Bounds::new(point(left, o.y), size(px(w), px(h)));
                window.paint_quad(quad(b, px(h / 2.), rgb(*bg), px(0.), rgb(*bg), BorderStyle::Solid));
                let mut x = left + px(pad_x);
                for c in dots {
                    let d = Bounds::new(point(x, o.y + px(h / 2. - dot / 2.)), size(px(dot), px(dot)));
                    window.paint_quad(quad(d, px(dot / 2.), rgb(*c), px(0.), rgb(*c), BorderStyle::Solid));
                    x += px(dot + 4. * k);
                }
                let x = left + px(pad_x + dots_w + 7. * k);
                let _ = line.paint(point(x, o.y + px(pad_y)), px(lh), TextAlign::Left, None, window, cx);
                if let Some((l, _)) = &sub {
                    let _ = l.paint(point(x + px(tw + 5. * k), o.y + px(pad_y)), px(lh), TextAlign::Left, None, window, cx);
                }
                if *struck {
                    let bar = Bounds::new(point(x, o.y + px(h / 2. - k)), size(px(tw), px(2. * k)));
                    window.paint_quad(quad(bar, px(0.), rgb(*fg), px(0.), rgb(*fg), BorderStyle::Solid));
                }
                // The desk lamp: a lit dot on the label's right end, with a glow.
                if let Some(c) = lamp {
                    let r = 6. * k;
                    let centre = point(left + px(w - 2. * k), o.y + px(k));
                    let glow = Bounds::new(point(centre.x - px(r * 2.), centre.y - px(r * 2.)), size(px(r * 4.), px(r * 4.)));
                    window.paint_quad(quad(glow, px(r * 2.), hsla(*c, 0.28), px(0.), hsla(*c, 0.), BorderStyle::Solid));
                    let dot = Bounds::new(point(centre.x - px(r), centre.y - px(r)), size(px(r * 2.), px(r * 2.)));
                    window.paint_quad(quad(dot, px(r), rgb(*c), px(1.5 * k), rgb(0xFFFFFF), BorderStyle::Solid));
                }
            }
            Item::Ghost(pts, centre) => {
                polygon(pts, cam, hsla(0xFFFFFF, 0.55), window);
                let mut b = PathBuilder::stroke(px(3. * k)).dash_array(&[px(10. * k), px(8. * k)]);
                for (i, p) in pts.iter().enumerate() {
                    let s = cam.screen(*p);
                    if i == 0 { b.move_to(s) } else { b.line_to(s) }
                }
                b.close();
                if let Ok(path) = b.build() {
                    window.paint_path(path, hsla(0x7FA9A0, 1.0));
                }
                plus(cam.screen(*centre), k, window);
            }
            Item::Badge { cx: bx, cy, text: label, on } => {
                let r = 9. * k;
                let c = cam.screen((*bx, *cy));
                let fs = 11. * k;
                let (line, tw) = text(label, theme::FONT_TITLE, FontWeight::SEMIBOLD, fs, hsla(theme::INK, 1.0), window);
                // A circle for one digit, a pill for "+N" (D41).
                let w = (tw + 8. * k).max(r * 2.);
                let b = Bounds::new(point(c.x - px(w / 2.), c.y - px(r)), size(px(w), px(r * 2.)));
                let bg = if *on { theme::SELECTED } else { 0xFFFFFF };
                window.paint_quad(quad(b, px(r), rgb(bg), px(1.5 * k), rgb(theme::INK), BorderStyle::Solid));
                let _ = line.paint(point(c.x - px(tw / 2.), c.y - px(fs * 0.6)), px(fs * 1.2), TextAlign::Left, None, window, cx);
            }
            Item::Bubble { cx: bx, top, text: t, bg } => {
                let fs = 14. * k;
                let (line, tw) = text(t, theme::FONT_TITLE, FontWeight::SEMIBOLD, fs, hsla(theme::INK, 1.0), window);
                let (pad_x, pad_y, lh) = (10. * k, 5. * k, fs * 1.3);
                let (w, h) = (tw + pad_x * 2., lh + pad_y * 2.);
                // Smaller than the design's bubble, so keep its bottom where
                // the design's 40-unit bubble ended, just over the head.
                let o = cam.screen((*bx, *top));
                let o = point(o.x, o.y + px(40.4 * k - h));
                let b = Bounds::new(point(o.x - px(w / 2.), o.y), size(px(w), px(h)));
                let r = px(11. * k);
                let corners = Corners { top_left: r, top_right: r, bottom_right: r, bottom_left: px(3. * k) };
                window.paint_drop_shadows(
                    b,
                    corners,
                    &[BoxShadow {
                        color: hsla(theme::INK, 0.22),
                        offset: point(px(0.), px(5. * k)),
                        blur_radius: px(14. * k),
                        spread_radius: px(0.),
                        inset: false,
                    }],
                );
                window.paint_quad(quad(b, corners, rgb(*bg), px(0.), rgb(*bg), BorderStyle::Solid));
                let _ = line.paint(point(b.origin.x + px(pad_x), o.y + px(pad_y)), px(lh), TextAlign::Left, None, window, cx);
            }
            Item::Plus { cx: px_, cy } => plus(cam.screen((*px_, *cy)), k, window),
            Item::Zzz { x, y, size: zs, alpha, pixel } => {
                // Three z, each smaller and a little higher (design: 20 / 15 / 11).
                let (family, weight) = if *pixel { (PIXEL_FONT, FontWeight::NORMAL) } else { (theme::FONT_TITLE, FontWeight::SEMIBOLD) };
                let color = hsla(theme::pal().text, *alpha);
                let o = cam.screen((*x, *y));
                let mut left = o.x;
                for f in [1., 0.75, 0.55] {
                    let fs = zs * f * k;
                    let (line, w) = text("z", family, weight, fs, color, window);
                    // Bottoms line up with the biggest z.
                    let top = o.y + px(zs * k - fs);
                    let _ = line.paint(point(left, top), px(fs), TextAlign::Left, None, window, cx);
                    left += px(w);
                }
            }
            Item::Chat { x, y, w, h, alpha } => {
                if *alpha > 0.01 {
                    let b = Bounds::new(cam.screen((*x, *y)), size(px(w * k), px(h * k)));
                    let r = h * k / 2.;
                    window.paint_quad(quad(b, px(r), hsla(0xFFFFFF, *alpha), px(0.), hsla(0xFFFFFF, 0.), BorderStyle::Solid));
                    // Three dots, 5 of 24 high, 4 apart (design).
                    let d = h * k * 5. / 24.;
                    let gap = h * k * 4. / 24.;
                    let start = f32::from(b.origin.x) + (w * k - (3. * d + 2. * gap)) / 2.;
                    let cy = f32::from(b.origin.y) + (h * k - d) / 2.;
                    for i in 0..3 {
                        let dot = Bounds::new(point(px(start + i as f32 * (d + gap)), px(cy)), size(px(d), px(d)));
                        window.paint_quad(quad(dot, px(d / 2.), hsla(0x5E536C, *alpha), px(0.), hsla(0, 0.), BorderStyle::Solid));
                    }
                }
            }
            Item::Rects { rects, color, alpha } => {
                for &(x, y, w, h) in rects {
                    let b = Bounds::new(cam.screen((x, y)), size(px(w * k), px(h * k)));
                    window.paint_quad(quad(b, px(0.), hsla(*color, *alpha), px(0.), hsla(*color, 0.), BorderStyle::Solid));
                }
            }
            Item::PxTag { x, y, centred, text: t, font: fs, lh, pad, bg, fg, dots, struck, min_w, max_chars, lamp } => {
                // Prototype units → logical pixels: 3 units per art pixel.
                let u = k / 3.;
                let border = 3. * u;
                let (line, tw) = text(&ellipsize(t, *max_chars), PIXEL_FONT, FontWeight::NORMAL, fs * u, hsla(*fg, 1.0), window);
                let dot = 9. * u;
                let dots_w = if dots.is_empty() { 0. } else { dots.len() as f32 * dot + (dots.len() - 1) as f32 * 3. * u + 6. * u };
                let w = (border * 2. + pad.0 * 2. * u + dots_w + tw).max(min_w * u);
                let h = border * 2. + (pad.1 + pad.2 + lh) * u;
                let o = cam.screen((*x, *y));
                let left = if *centred { o.x - px(w / 2.) } else { o.x };
                let b = Bounds::new(point(left, o.y), size(px(w), px(h)));
                window.paint_quad(quad(b, px(0.), rgb(*bg), px(border), rgb(theme::INK), BorderStyle::Solid));
                let inner = w - border * 2. - pad.0 * 2. * u - dots_w;
                let mut cx_ = left + px(border + pad.0 * u + ((inner - tw) / 2.).max(0.));
                let text_top = o.y + px(border + pad.1 * u);
                for c in dots {
                    let d = Bounds::new(point(cx_, text_top + px((lh * u - dot) / 2.)), size(px(dot), px(dot)));
                    window.paint_quad(quad(d, px(0.), rgb(*c), px(0.), rgb(*c), BorderStyle::Solid));
                    cx_ += px(dot + 3. * u);
                }
                if !dots.is_empty() {
                    cx_ += px(3. * u);
                }
                let _ = line.paint(point(cx_, text_top - px((fs - lh) * u / 2.)), px(fs * u), TextAlign::Left, None, window, cx);
                if *struck {
                    let bar = Bounds::new(point(cx_, text_top + px(lh * u / 2. - u)), size(px(tw), px(2. * u)));
                    window.paint_quad(quad(bar, px(0.), rgb(*fg), px(0.), rgb(*fg), BorderStyle::Solid));
                }
                // The desk lamp: a square light on the tag's top-right corner.
                if let Some(c) = lamp {
                    let s = 12. * u;
                    let b = Bounds::new(point(left + px(w - s + 3. * u), o.y - px(s - 6. * u)), size(px(s), px(s)));
                    window.paint_quad(quad(b, px(0.), rgb(*c), px(border), rgb(theme::INK), BorderStyle::Solid));
                }
            }
            Item::Fill { pts, color, alpha } => polygon(pts, cam, hsla(*color, *alpha), window),
            Item::Pendant { x, y, top, floor } => {
                let s = |dx: f32, dy: f32| cam.screen((x + dx, y + dy));
                let light = theme::LAMP_LIGHT;
                // A faint cone of light down to the floor.
                let drop = floor - y;
                let mut cone = PathBuilder::fill();
                cone.move_to(s(-12., 0.));
                cone.line_to(s(12., 0.));
                cone.line_to(s(62., drop));
                cone.line_to(s(-62., drop));
                cone.close();
                if let Ok(path) = cone.build() {
                    window.paint_path(path, hsla(light, 0.05));
                }
                let mut cord = PathBuilder::stroke(px(1.4 * k));
                cord.move_to(cam.screen((*x, *top)));
                cord.line_to(s(0., -15.));
                if let Ok(path) = cord.build() {
                    window.paint_path(path, hsla(0x6A7096, 1.0));
                }
                // A soft glow: many faint rings, brightest in the middle.
                for i in 0..6 {
                    let f = 1. - i as f32 / 6.;
                    circle(s(0., 2.), (8. + 26. * f) * k, hsla(light, 0.035), window);
                }
                let mut shade = PathBuilder::fill();
                shade.move_to(s(-6., -15.));
                shade.line_to(s(6., -15.));
                shade.line_to(s(15., 0.));
                shade.line_to(s(-15., 0.));
                shade.close();
                if let Ok(path) = shade.build() {
                    window.paint_path(path, hsla(0x3B4168, 1.0));
                }
                let rim = Bounds::new(s(-15., -1.5), size(px(30. * k), px(2. * k)));
                window.paint_quad(quad(rim, px(k), hsla(0xFFE3A3, 1.0), px(0.), hsla(0, 0.), BorderStyle::Solid));
                circle(s(0., 2.), 5. * k, hsla(0xFFF6D8, 1.0), window);
            }
            Item::PxPendant { x, y, top } => {
                // Art pixels: a 1-px cord, a 6×2 shade with a lit bulb under it.
                let r = |x0: f32, y0: f32, w: f32, h: f32, c: Hsla, window: &mut Window| {
                    let b = Bounds::new(cam.screen((x0, y0)), size(px(w * k), px(h * k)));
                    window.paint_quad(quad(b, px(0.), c, px(0.), c, BorderStyle::Solid));
                };
                r(*x, *top, 1., y - top - 2., hsla(0x6A7096, 1.0), window);
                r(x - 3., y - 2., 7., 2., hsla(0x3B4168, 1.0), window);
                r(x - 4., *y, 9., 1., hsla(0xFFE3A3, 1.0), window);
                r(x - 1., y + 1., 3., 1., hsla(0xFFF6D8, 1.0), window);
            }
            Item::PxPlus { x, y } => {
                let b = Bounds::new(cam.screen((*x, *y)), size(px(14. * k), px(14. * k)));
                window.paint_quad(quad(b, px(0.), rgb(0xFFFFFF), px(k), rgb(theme::INK), BorderStyle::Solid));
                let c = b.center();
                let (len, th) = (16. * k / 3., 3.4 * k / 3.);
                for (w, h) in [(len, th), (th, len)] {
                    let bar = Bounds::new(point(c.x - px(w / 2.), c.y - px(h / 2.)), size(px(w), px(h)));
                    window.paint_quad(quad(bar, px(0.), rgb(theme::INK), px(0.), rgb(theme::INK), BorderStyle::Solid));
                }
            }
            Item::PxFloat { text: t, x, y, alpha } => {
                let fs = 24. * k / 3.;
                let (line, _) = text(t, PIXEL_FONT, FontWeight::NORMAL, fs, hsla(0x1B42D8, *alpha), window);
                let _ = line.paint(cam.screen((*x, *y)), px(fs), TextAlign::Left, None, window, cx);
            }
            Item::Float { text: t, x, y, alpha } => {
                let fs = 19. * k;
                let (line, _) = text(t, theme::FONT_MONO, FontWeight::BOLD, fs, hsla(0x1B42D8, *alpha), window);
                let _ = line.paint(cam.screen((*x, *y)), px(fs * 1.2), TextAlign::Left, None, window, cx);
            }
        }
    }
}

fn circle(c: gpui::Point<Pixels>, r: f32, color: Hsla, window: &mut Window) {
    let b = Bounds::new(point(c.x - px(r), c.y - px(r)), size(px(r * 2.), px(r * 2.)));
    window.paint_quad(quad(b, px(r), color, px(0.), hsla(0, 0.), BorderStyle::Solid));
}

/// A star: (x, y) as parts of the view, size, brightness, twinkle phase.
type Star = (f32, f32, f32, f32, f32);

/// Made once from a fixed seed, so the stars never jump around.
fn stars() -> &'static [Star] {
    static STARS: std::sync::OnceLock<Vec<Star>> = std::sync::OnceLock::new();
    STARS.get_or_init(|| {
        let mut seed: u32 = 0x5EED_1234;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        (0..70).map(|_| (next(), next() * next() * 0.85, 0.8 + next() * 1.4, 0.35 + next() * 0.6, next() * 6.3)).collect()
    })
}

/// Behind the room, over the window's sky gradient (D20): the sky's lowest
/// band, then stars and the moon at night, or a low sun in the evening.
pub fn sky(bounds: Bounds<Pixels>, t: f32, reduced: bool, window: &mut Window) {
    let pal = theme::pal();
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let o = bounds.origin;
    let at = |fx: f32, fy: f32| point(o.x + px(fx), o.y + px(fy));
    // The lowest band fades in, so the waiting bar under the room matches.
    let low = Bounds::new(at(0., h * 0.45), size(px(w), px(h * 0.55)));
    window.paint_quad(gpui::fill(
        low,
        gpui::linear_gradient(180., gpui::linear_color_stop(hsla(pal.sky[2], 0.), 0.), gpui::linear_color_stop(hsla(pal.sky[2], 1.), 1.)),
    ));
    if pal.night {
        for &(sx, sy, r, base, phase) in stars() {
            let a = if reduced { base } else { base * (0.55 + 0.45 * (t * (0.6 + phase * 0.15) + phase).sin()) };
            circle(at(sx * w, sy * h), r, hsla(0xE9EDFF, a), window);
        }
        // A crescent: the right half of a circle, less an inner curve.
        let (cx, cy, r) = ((w * 0.80).min(w - 90.), 46., 19.);
        for i in 0..6 {
            let f = 1. - i as f32 / 6.;
            circle(at(cx, cy), r * (1.1 + 1.9 * f), hsla(0xFFF1C9, 0.018), window);
        }
        let mut moon = PathBuilder::fill();
        for i in 0..=24 {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 24. * std::f32::consts::PI;
            let p = at(cx + r * a.cos(), cy + r * a.sin());
            if i == 0 { moon.move_to(p) } else { moon.line_to(p) }
        }
        for i in (0..=24).rev() {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 24. * std::f32::consts::PI;
            moon.line_to(at(cx + 0.3 * r * a.cos(), cy + r * a.sin()));
        }
        moon.close();
        if let Ok(path) = moon.build() {
            window.paint_path(path, hsla(0xFFF1C9, 1.));
        }
    } else {
        // A low sun in a soft haze, half behind the room.
        let c = at(w * 0.16, h * 0.78);
        for i in 0..10 {
            let f = 1. - i as f32 / 10.;
            circle(c, 44. + 110. * f, hsla(0xFFC88A, 0.03), window);
        }
        circle(c, 38., hsla(0xFFE7B5, 0.9), window);
    }
}

/// The round white + (empty desks and the add tile).
fn plus(c: gpui::Point<Pixels>, k: f32, window: &mut Window) {
    let r = 24. * k;
    let b = Bounds::new(point(c.x - px(r), c.y - px(r)), size(px(r * 2.), px(r * 2.)));
    window.paint_quad(quad(b, px(r), rgb(0xFFFFFF), px(3. * k), rgb(theme::INK), BorderStyle::Solid));
    let (len, th) = (16. * k, 3.4 * k);
    for (w, h) in [(len, th), (th, len)] {
        let bar = Bounds::new(point(c.x - px(w / 2.), c.y - px(h / 2.)), size(px(w), px(h)));
        window.paint_quad(quad(bar, px(th / 2.), rgb(theme::INK), px(0.), rgb(theme::INK), BorderStyle::Solid));
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    ZoomIn,
    Fit,
}

/// The two round buttons' icons, drawn on a 24-unit grid like the prototype's SVGs.
pub fn icon(icon: Icon, b: Bounds<Pixels>, window: &mut Window) {
    let s = 16. / 24.;
    let o = point(b.center().x - px(8.), b.center().y - px(8.));
    let p = |x: f32, y: f32| point(o.x + px(x * s), o.y + px(y * s));
    let ink = hsla(theme::pal().text, 1.0);
    let mut path = PathBuilder::stroke(px(1.8));
    match icon {
        Icon::ZoomIn => {
            // Circle at (10.5, 10.5) r 6.5 as a polygon, handle, plus.
            for i in 0..=24 {
                let a = i as f32 / 24. * std::f32::consts::TAU;
                let q = p(10.5 + 6.5 * a.cos(), 10.5 + 6.5 * a.sin());
                if i == 0 { path.move_to(q) } else { path.line_to(q) }
            }
            path.move_to(p(15.5, 15.5));
            path.line_to(p(21., 21.));
            path.move_to(p(10.5, 7.8));
            path.line_to(p(10.5, 13.2));
            path.move_to(p(7.8, 10.5));
            path.line_to(p(13.2, 10.5));
        }
        Icon::Fit => {
            for (a, c, d) in [((4., 9.), (4., 4.), (9., 4.)), ((20., 9.), (20., 4.), (15., 4.)), ((4., 15.), (4., 20.), (9., 20.)), ((20., 15.), (20., 20.), (15., 20.))] {
                path.move_to(p(a.0, a.1));
                path.line_to(p(c.0, c.1));
                path.line_to(p(d.0, d.1));
            }
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}
