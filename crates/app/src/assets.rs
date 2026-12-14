//! Fonts, sprites and tiles from `assets/`. Loading runs on background
//! threads; the UI only ever gets finished `RenderImage`s.

use crate::theme;
use gpui::{App, RenderImage};
use image::{Frame, GrayImage, RgbaImage};
use smallvec::SmallVec;
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// Where `assets/` is: `CODES_HQ_ASSETS` if set; next to an installed
/// program (`~/.local/bin/codes-hq` → `~/.local/share/codes-hq/assets`,
/// see `just install`, or `CodesHQ.app/Contents/Resources/assets` on
/// macOS, see `just mac-app`); else the source tree.
pub fn dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(d) = std::env::var_os("CODES_HQ_ASSETS") {
            return PathBuf::from(d);
        }
        let installed = std::env::current_exe().ok().and_then(|e| {
            let up = e.parent()?.parent()?;
            ["share/codes-hq/assets", "Resources/assets"].into_iter().map(|d| up.join(d)).find(|d| d.join("manifest.json").is_file())
        });
        installed.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"))
    })
    .clone()
}

pub fn load_fonts(cx: &mut App) {
    let fonts = [
        "Fredoka-500",
        "Fredoka-600",
        "Nunito-400",
        "Nunito-700",
        "JetBrainsMono-400",
        "JetBrainsMono-700",
        "Lilex-Regular",
        "Lilex-Bold",
        "Lilex-Italic",
        "Lilex-BoldItalic",
        "IBMPlexSans-Regular",
        "IBMPlexSans-SemiBold",
        "Jersey10-400",
    ];
    let mut data: Vec<Cow<'static, [u8]>> = Vec::new();
    for f in fonts {
        match std::fs::read(dir().join("fonts").join(format!("{f}.ttf"))) {
            Ok(bytes) => data.push(Cow::Owned(bytes)),
            Err(e) => log::warn!("font {f}: {e}"),
        }
    }
    if let Err(e) = cx.text_system().add_fonts(data) {
        log::warn!("fonts: {e}");
    }
}

/// `manifest.json`, read once (from a background thread).
fn manifest() -> &'static serde_json::Value {
    static M: OnceLock<serde_json::Value> = OnceLock::new();
    M.get_or_init(|| {
        std::fs::read(dir().join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(serde_json::Value::Null)
    })
}

/// What to load. Equal keys share one image.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageKey {
    /// A whole 3D animation (`robot_claude_idle`) with its accent.
    /// `lying`: turned on its side for a nap, on a bigger square canvas.
    Sheet { name: String, accent: u32, lying: bool },
    /// A 3D tile (`desk0`) with tint masks and their colours.
    Tile { name: String, tints: Vec<(&'static str, u32)> },
    /// A pixel animation, enlarged `n` times with nearest-neighbour.
    PixelSheet { name: String, accent: u32, n: u32, lying: bool },
    /// A pixel tile, tinted and enlarged `n` times.
    PixelTile { name: String, tints: Vec<(&'static str, u32)>, n: u32 },
    /// The pixel room's background: walls, wall art, coffee corner, floor
    /// checks and the outer border, for `cols` × `rows` cells, enlarged `n`
    /// times, in the Night or Evening colours (D20).
    PixelRoom { cols: u32, rows: u32, n: u32, night: bool },
    /// The 3D `window` tile with the look's sky in its glass (D20).
    Window { night: bool },
    /// Only the first frame of a `Sheet` or `PixelSheet`, for the faces in
    /// the panels, which never animate: a whole 3D sheet is 4–5 MB.
    Still(Box<ImageKey>),
}

/// A loaded picture: one frame per animation step.
pub struct Loaded {
    pub image: Arc<RenderImage>,
    pub frames: usize,
    pub fps: f32,
}

pub fn load(key: &ImageKey) -> Result<Loaded, String> {
    load_frames(key, false)
}

/// `first`: keep only the first frame of an animation.
fn load_frames(key: &ImageKey, first: bool) -> Result<Loaded, String> {
    match key {
        ImageKey::Still(inner) => load_frames(inner, true),
        ImageKey::Sheet { name, accent, lying } => {
            let anim = &manifest()["sprites"]["3d"]["animations"][name];
            let (frames, fps) = frames_fps(anim, first);
            let dir = dir().join("sprites/3d");
            let (base, mask) = sheet(&dir, name, anim, first)?;
            let mut out = tint_frames(&base, &[(mask, *accent)], frames);
            if *lying {
                out = out.iter().map(|f| rotate_into(f, LYING_DEGREES, LYING_SIDE)).collect();
            }
            Ok(Loaded { image: render(out), frames: frames as usize, fps })
        }
        ImageKey::Tile { name, tints } => {
            let dir = dir().join("tiles/3d");
            let base = open_rgba(dir.join(format!("{name}.png")))?;
            let masks = tints
                .iter()
                .map(|(m, c)| Ok((open_gray(dir.join(format!("{m}.png")))?, *c)))
                .collect::<Result<Vec<_>, String>>()?;
            Ok(Loaded { image: tinted(&base, &masks, 1), frames: 1, fps: 0.0 })
        }
        ImageKey::PixelSheet { name, accent, n, lying } => {
            let anim = &manifest()["sprites"]["pixel"]["animations"][name];
            let (frames, fps) = frames_fps(anim, first);
            let dir = dir().join("sprites/pixel");
            let (base, mask) = sheet(&dir, name, anim, first)?;
            let out = tint_frames(&base, &[(mask, *accent)], frames)
                .into_iter()
                // A nap is a quarter turn, which keeps every pixel square.
                .map(|f| if *lying { image::imageops::rotate90(&f) } else { f })
                .map(|f| enlarge(&f, *n))
                .collect();
            Ok(Loaded { image: render(out), frames: frames as usize, fps })
        }
        ImageKey::PixelTile { name, tints, n } => {
            let dir = dir().join("tiles/pixel");
            let base = open_rgba(dir.join(format!("{name}.png")))?;
            let masks = tints
                .iter()
                .map(|(m, c)| Ok((open_gray(dir.join(format!("{m}.png")))?, *c)))
                .collect::<Result<Vec<_>, String>>()?;
            let out = tint_frames(&base, &masks, 1).into_iter().map(|f| enlarge(&f, *n)).collect();
            Ok(Loaded { image: render(out), frames: 1, fps: 0.0 })
        }
        ImageKey::Window { night } => {
            let mut base = open_rgba(dir().join("tiles/3d/window.png"))?;
            // The glass, its inner frame, its shine and the white frame.
            let swap: [(u32, u32); 4] = if *night {
                [(0xCFE6FF, 0x1C2552), (0xB6D0F2, 0x2A3566), (0xD8EBFF, 0x26305E), (0xFFFFFF, 0x5B6390)]
            } else {
                [(0xCFE6FF, 0xFFC9A3), (0xB6D0F2, 0xF4AA9E), (0xD8EBFF, 0xFFD8B6), (0xFFFFFF, 0xFFF4EC)]
            };
            for (x, y, p) in base.enumerate_pixels_mut() {
                let c = (p.0[0] as u32) << 16 | (p.0[1] as u32) << 8 | p.0[2] as u32;
                if let Some(&(from, to)) = swap.iter().find(|(from, _)| *from == c) {
                    // Night: 2×2 stars scattered over the plain glass.
                    let star = *night && from == 0xCFE6FF && scatter(x / 2, y / 2).is_multiple_of(47);
                    let to = if star { 0xE9EDFF } else { to };
                    p.0[0] = (to >> 16) as u8;
                    p.0[1] = (to >> 8) as u8;
                    p.0[2] = to as u8;
                }
            }
            Ok(Loaded { image: tinted(&base, &[], 1), frames: 1, fps: 0.0 })
        }
        ImageKey::PixelRoom { cols, rows, n, night } => {
            let room = pixel_room(*cols, *rows, *night)?;
            Ok(Loaded { image: render(vec![enlarge(&to_bgra(&room), *n)]), frames: 1, fps: 0.0 })
        }
    }
}

/// An animation's frame count and speed; one still frame if `first`.
fn frames_fps(anim: &serde_json::Value, first: bool) -> (u32, f32) {
    if first {
        return (1, 0.0);
    }
    (anim["frames"].as_u64().unwrap_or(1).max(1) as u32, anim["fps"].as_f64().unwrap_or(1.0) as f32)
}

/// A sheet and its tint mask, cut to the first frame if `first`.
fn sheet(dir: &std::path::Path, name: &str, anim: &serde_json::Value, first: bool) -> Result<(RgbaImage, GrayImage), String> {
    let mut base = open_rgba(dir.join(format!("{name}.png")))?;
    let mut mask = open_gray(dir.join(format!("{name}_tint.png")))?;
    if first {
        let cell = base.width() / anim["frames"].as_u64().unwrap_or(1).max(1) as u32;
        base = image::imageops::crop_imm(&base, 0, 0, cell, base.height()).to_image();
        mask = image::imageops::crop_imm(&mask, 0, 0, cell, mask.height()).to_image();
    }
    Ok((base, mask))
}

/// RENDERING.md "Pixel room", with the prototype's wall bands: a 2-px ink
/// top, a light line, the wall, a light line, the skirting board and an
/// ink line; then 8×8 floor checks. Cell 0 is the coffee corner; then
/// window, screen, door, repeating (screen only with 2 columns). A 1-px ink
/// border, 2 px at the bottom. Sizes are art pixels.
///
/// The wall and floor take the look's colours, and the sky in the windows
/// becomes dusk or night (D20); at night a few sky pixels are stars.
pub fn pixel_room(cols: u32, rows: u32, night: bool) -> Result<RgbaImage, String> {
    let p = if night { &theme::NIGHT } else { &theme::EVENING };
    let (w, h) = (72 * cols, pixel_room_height(rows));
    let rgb = |c: u32| image::Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
    let mut img = RgbaImage::from_fn(w, h, |x, y| {
        let c = match y {
            0..2 => 0x2B2340,
            2..4 => p.px_wall_light,
            4..30 => p.px_wall,
            30 => p.px_wall_light,
            31..35 => p.px_skirting,
            35 => 0x2B2340,
            _ => p.px_floor[(((x / 8) + ((y - 36) / 8)) % 2) as usize],
        };
        rgb(c)
    });
    let dir = dir().join("tiles/pixel");
    for i in 1..cols {
        let name = if cols == 2 { "wall_screen" } else { ["wall_window", "wall_screen", "wall_door"][((i - 1) % 3) as usize] };
        image::imageops::overlay(&mut img, &open_rgba(dir.join(format!("{name}.png")))?, (i * 72) as i64, 0);
    }
    image::imageops::overlay(&mut img, &open_rgba(dir.join("coffee_corner.png"))?, 0, 0);
    // The window art's sky and city blues (assets/tiles/pixel), recoloured.
    let sky: [(u32, u32); 4] = if night {
        [(0xBFE3FF, 0x1C2552), (0xA3D4FF, 0x151C42), (0x8FB8E8, 0x37446F), (0x7CA6DC, 0x2C3760)]
    } else {
        [(0xBFE3FF, 0xFFCBA0), (0xA3D4FF, 0xF6AE9C), (0x8FB8E8, 0xC795AE), (0x7CA6DC, 0xB2849F)]
    };
    for y in 0..30.min(h) {
        for x in 0..w {
            let px = img.get_pixel(x, y).0;
            let c = (px[0] as u32) << 16 | (px[1] as u32) << 8 | px[2] as u32;
            if let Some(&(from, to)) = sky.iter().find(|(from, _)| *from == c) {
                // A star: a scattered few of the plain sky pixels.
                let star = night && from == 0xBFE3FF && scatter(x, y).is_multiple_of(23);
                img.put_pixel(x, y, rgb(if star { 0xE9EDFF } else { to }));
            }
        }
    }
    let ink = rgb(0x2B2340);
    for x in 0..w {
        img.put_pixel(x, 0, ink);
        img.put_pixel(x, h - 1, ink);
        img.put_pixel(x, h - 2, ink);
    }
    for y in 0..h {
        img.put_pixel(0, y, ink);
        img.put_pixel(w - 1, y, ink);
    }
    Ok(img)
}

/// A fixed jumble of a pixel's position, so stars don't line up.
fn scatter(x: u32, y: u32) -> u32 {
    let h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D) >> 7
}

/// Rows start at y 37 and are 50 high; 3 more for the bottom.
pub fn pixel_room_height(rows: u32) -> u32 {
    40 + 50 * rows
}

/// Nearest-neighbour: every art pixel becomes an `n`×`n` block, so the GPU
/// draws it 1:1 and nothing blurs (RENDERING.md "Sharp pixels").
fn enlarge(img: &RgbaImage, n: u32) -> RgbaImage {
    let n = n.max(1);
    if n == 1 {
        return img.clone();
    }
    image::imageops::resize(img, img.width() * n, img.height() * n, image::imageops::FilterType::Nearest)
}

/// A napping agent in 3D is turned this far (clockwise) onto a square canvas
/// this wide, which holds the 200 × 250 picture turned any way.
pub const LYING_DEGREES: f32 = 60.;
pub const LYING_SIDE: u32 = 330;

/// `img` turned clockwise by `deg` about its centre, onto a transparent
/// `side` × `side` square with the same centre. Bilinear, on premultiplied
/// colour so the edges don't darken.
pub fn rotate_into(img: &RgbaImage, deg: f32, side: u32) -> RgbaImage {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (sin, cos) = deg.to_radians().sin_cos();
    let c = side as f32 / 2.;
    let mut out = RgbaImage::new(side, side);
    let at = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
            return [0.; 4];
        }
        let p = img.get_pixel(x as u32, y as u32).0;
        let a = p[3] as f32;
        [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, a]
    };
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            // Back to the picture: the inverse turn.
            let (sx, sy) = (dx * cos + dy * sin + w / 2. - 0.5, -dx * sin + dy * cos + h / 2. - 0.5);
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let mut acc = [0f32; 4];
            for (ox, oy, wt) in [(0, 0, (1. - fx) * (1. - fy)), (1, 0, fx * (1. - fy)), (0, 1, (1. - fx) * fy), (1, 1, fx * fy)] {
                let p = at(x0 as i32 + ox, y0 as i32 + oy);
                for i in 0..4 {
                    acc[i] += p[i] * wt;
                }
            }
            if acc[3] > 0.5 {
                let a = acc[3];
                out.put_pixel(x, y, image::Rgba([(acc[0] / a).round() as u8, (acc[1] / a).round() as u8, (acc[2] / a).round() as u8, a.round() as u8]));
            }
        }
    }
    out
}

fn to_bgra(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for p in out.pixels_mut() {
        p.0.swap(0, 2);
    }
    out
}

fn render(frames: Vec<RgbaImage>) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(frames.into_iter().map(Frame::new).collect::<SmallVec<[Frame; 1]>>()))
}

fn open_rgba(p: PathBuf) -> Result<RgbaImage, String> {
    Ok(image::open(&p).map_err(|e| format!("{}: {e}", p.display()))?.into_rgba8())
}

fn open_gray(p: PathBuf) -> Result<GrayImage, String> {
    Ok(image::open(&p).map_err(|e| format!("{}: {e}", p.display()))?.into_luma8())
}

/// RENDERING.md "Tinting": `rgb_pm = base.rgb * a + Σ mask * colour`, then
/// back to straight alpha, as BGRA for GPUI. Split into `frames` frames.
fn tinted(base: &RgbaImage, masks: &[(GrayImage, u32)], frames: u32) -> Arc<RenderImage> {
    render(tint_frames(base, masks, frames))
}

fn tint_frames(base: &RgbaImage, masks: &[(GrayImage, u32)], frames: u32) -> Vec<RgbaImage> {
    let (w, h) = base.dimensions();
    let cell = w / frames;
    let mut out = Vec::new();
    for f in 0..frames {
        let mut img = RgbaImage::new(cell, h);
        for y in 0..h {
            for x in 0..cell {
                let sx = f * cell + x;
                let p = base.get_pixel(sx, y).0;
                let a = p[3] as f32 / 255.0;
                let mut c = [0u8; 3];
                if a > 0.0 {
                    let mut pm = [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a];
                    for (mask, color) in masks {
                        let t = mask.get_pixel(sx, y).0[0] as f32 / 255.0;
                        if t > 0.0 {
                            pm[0] += t * (color >> 16) as f32;
                            pm[1] += t * ((color >> 8) & 0xff) as f32;
                            pm[2] += t * (color & 0xff) as f32;
                        }
                    }
                    for i in 0..3 {
                        c[i] = (pm[i] / a).round().clamp(0.0, 255.0) as u8;
                    }
                }
                img.put_pixel(x, y, image::Rgba([c[2], c[1], c[0], p[3]]));
            }
        }
        out.push(img);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_turn_moves_the_top_to_the_right() {
        // A mark at the top middle ends up at the right middle, turned clockwise.
        let mut img = RgbaImage::new(5, 5);
        for y in 0..2 {
            img.put_pixel(2, y, image::Rgba([200, 10, 10, 255]));
        }
        let out = rotate_into(&img, 90., 9);
        let mid = out.get_pixel(6, 4).0;
        assert!(mid[3] > 200 && mid[0] > 150, "{mid:?}");
        assert_eq!(out.get_pixel(4, 1).0[3], 0);
    }

    #[test]
    fn a_still_is_the_first_frame_only() {
        // Real assets from the source tree: a face is one 200 × 250 frame,
        // not the whole 24-frame sheet.
        let key = ImageKey::Sheet { name: "robot_claude_idle".into(), accent: 0x5B8DEF, lying: false };
        let still = load(&ImageKey::Still(Box::new(key.clone()))).unwrap();
        assert_eq!((still.frames, still.image.frame_count()), (1, 1));
        let whole = load(&key).unwrap();
        assert!(whole.frames > 1);
        assert_eq!(still.image.size(0), whole.image.size(0));
        let px = ImageKey::PixelSheet { name: "robot_claude_idle".into(), accent: 0x5B8DEF, n: 3, lying: false };
        let still = load(&ImageKey::Still(Box::new(px))).unwrap();
        assert_eq!(still.image.size(0).width.0, 28 * 3);
    }

    #[test]
    fn enlarging_keeps_pixels_sharp() {
        let mut img = RgbaImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let big = enlarge(&img, 3);
        assert_eq!(big.dimensions(), (6, 3));
        assert_eq!(big.get_pixel(2, 2).0, [255, 0, 0, 255]);
        assert_eq!(big.get_pixel(3, 0).0, [0, 0, 0, 0]);
    }

    #[test]
    fn pixel_room_matches_the_reference_size() {
        // compose_reference.py: 3 columns, 2 rows → 216 × 136 (plus our border rows).
        let room = pixel_room(3, 2, false).unwrap();
        assert_eq!(room.dimensions(), (216, 140));
        let c = theme::EVENING.px_skirting;
        assert_eq!(room.get_pixel(100, 33).0, [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
    }

    #[test]
    fn night_walls_are_dark_and_evening_walls_warm() {
        let luma = |p: [u8; 4]| (p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10;
        let night = pixel_room(3, 2, true).unwrap();
        let evening = pixel_room(3, 2, false).unwrap();
        // The skirting board, which no wall art covers.
        let (n, e) = (night.get_pixel(100, 33).0, evening.get_pixel(100, 33).0);
        assert!(luma(n) < 80, "night wall {n:?}");
        assert!(luma(e) > 150 && e[0] > e[2], "evening wall {e:?}");
        // The window's sky turned dark at night: no daytime blue left.
        assert!(!night.pixels().any(|p| p.0[..3] == [0xBF, 0xE3, 0xFF]));
    }
}
