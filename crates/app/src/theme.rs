//! Colours and fonts from `assets/tokens.json` (copied as constants: they
//! only change with a design change).

use std::sync::atomic::{AtomicU8, Ordering};

/// Dark ink for text and edges on things that keep their colour in both
/// looks: bubbles, the yellow selected label, pastel cards, pixel borders.
pub const INK: u32 = 0x2B2340;

/// Text on bright fixed colours on the terminal side: account chips,
/// number badges, the yellow current tab.
pub const ON_BRIGHT: u32 = 0x101114;

/// The window's time of day (D20): Evening is light, Night is dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Evening,
    Night,
}

/// Every colour that changes between Evening and Night.
pub struct Palette {
    // The office side's chrome: header, waiting bar, dialogs.
    pub ground: u32,
    pub text: u32,
    pub muted: u32,
    /// Cards and round buttons on the ground.
    pub card: u32,
    pub card_hover: u32,
    /// Thin edges, and the strong edge of an unselected choice.
    pub edge: u32,
    pub edge_strong: u32,
    /// Behind a row of pills.
    pub pill_bg: u32,
    /// The edge of the chosen card or avatar.
    pub pick: u32,
    /// The solid button ("Add project", "Done").
    pub button: u32,
    pub button_text: u32,
    /// A busy desk's label.
    pub label: u32,
    pub label_text: u32,
    /// An empty desk's label.
    pub label_empty: u32,
    pub label_empty_text: u32,

    // The 3D room.
    /// The sky behind the room, top to bottom.
    pub sky: [u32; 3],
    pub floor: u32,
    pub wall_left: u32,
    pub wall_back: u32,
    pub trim: u32,
    pub trim_line: u32,
    pub slab_front: u32,
    pub slab_side: u32,
    pub slab_back_below: u32,
    pub slab_side_below: u32,
    /// Desk rugs are the state colour mixed this much toward `floor`.
    pub rug_dim: f32,
    /// Night: stars, the moon and the lamps are on.
    pub night: bool,

    // The pixel room's wall bands and floor checks.
    pub px_wall_light: u32,
    pub px_wall: u32,
    pub px_skirting: u32,
    pub px_floor: [u32; 2],

    // The terminal side (D18 in Night; a light set in Evening).
    /// Inside a pane, behind the terminal text.
    pub term_bg: u32,
    /// The strips at the top and bottom of the terminal side.
    pub term_chrome: u32,
    /// Around the panes.
    pub term_ground: u32,
    /// Raised things: the open tab, buttons on hover.
    pub term_panel: u32,
    pub term_line: u32,
    pub term_border: u32,
    pub term_text: u32,
    /// The terminal's default text colour.
    pub term_fg: u32,
    pub term_muted: u32,
    /// The border of the pane that has the keys.
    pub term_focus: u32,
    pub term_selection: u32,
    /// Behind a notice ("can't start …").
    pub term_alert: u32,
    /// ANSI colours 0–15.
    pub ansi: [u32; 16],
    /// Coloured code and diffs (D29).
    pub code: CodeColors,
}

/// The colours of code in Changes and Files (D29), one set per look.
pub struct CodeColors {
    pub keyword: u32,
    pub string: u32,
    /// Types, classes, and names that start with a capital.
    pub kind: u32,
    pub function: u32,
    pub comment: u32,
    /// Numbers and constants like `true`.
    pub number: u32,
    /// HTML/JSX tags and attribute names.
    pub tag: u32,
    pub attribute: u32,
    pub punctuation: u32,
    /// Behind added and removed lines.
    pub add_bg: u32,
    pub del_bg: u32,
    /// The `+` / `−` and the numbers in the diff.
    pub add: u32,
    pub del: u32,
    /// Hunk headers ("CompanyForm").
    pub section_bg: u32,
    /// The gutter bars in Files.
    pub bar_added: u32,
    pub bar_modified: u32,
    pub bar_removed: u32,
    /// The status letters: M, A, D.
    pub letter_modified: u32,
    pub letter_added: u32,
    pub letter_deleted: u32,
}

pub const NIGHT: Palette = Palette {
    ground: 0x131518,
    text: 0xEEEEEF,
    muted: 0x98999B,
    card: 0x1E2026,
    card_hover: 0x2C2E31,
    edge: 0x2C2E33,
    edge_strong: 0x55585F,
    pill_bg: 0x101114,
    pick: 0xA98BFF,
    button: 0xE9E4F7,
    button_text: 0x1B1830,
    label: 0x2B2340,
    label_text: 0xFFFFFF,
    label_empty: 0x3A3D4A,
    label_empty_text: 0xC9C6D6,

    sky: [0x070914, 0x10142B, 0x1F2547],
    floor: 0x2C3150,
    wall_left: 0x272B47,
    wall_back: 0x30365A,
    trim: 0x3E4570,
    trim_line: 0x1A1D33,
    slab_front: 0x14172A,
    slab_side: 0x1C2038,
    slab_back_below: 0x2A2F4E,
    slab_side_below: 0x343A60,
    rug_dim: 0.55,
    night: true,

    px_wall_light: 0x3E4570,
    px_wall: 0x2B3052,
    px_skirting: 0x1E2240,
    px_floor: [0x2C3150, 0x272B48],

    term_bg: 0x17191D,
    term_chrome: 0x101114,
    term_ground: 0x131518,
    term_panel: 0x2C2E31,
    term_line: 0x1E2024,
    term_border: 0x3A3D42,
    term_text: 0xEEEEEF,
    term_fg: 0xD2D4D9,
    term_muted: 0x98999B,
    term_focus: 0x96B2D7,
    term_selection: 0x353940,
    term_alert: 0x4A2A2E,
    ansi: [
        0x2C2E31, 0xE06C75, 0x98C379, 0xE5C07B, 0x81A2BE, 0xC678DD, 0x56B6C2, 0xD2D4D9, //
        0x696A6D, 0xFF7B85, 0xB5E08F, 0xF0D08F, 0x9DBBD6, 0xD79AEA, 0x7CCDD6, 0xFFFFFF,
    ],
    code: CodeColors {
        keyword: 0xC678DD,
        string: 0xE5C07B,
        kind: 0x56B6C2,
        function: 0x61AFEF,
        comment: 0x7F848E,
        number: 0xD19A66,
        tag: 0xE06C75,
        attribute: 0xD19A66,
        punctuation: 0xABB2BF,
        add_bg: 0x1E2A21,
        del_bg: 0x33212A,
        add: 0x98C379,
        del: 0xE06C75,
        section_bg: 0x1E2024,
        bar_added: 0x98C379,
        bar_modified: 0x81A2BE,
        bar_removed: 0xE06C75,
        letter_modified: 0xE5C07B,
        letter_added: 0x98C379,
        letter_deleted: 0xE06C75,
    },
};

pub const EVENING: Palette = Palette {
    ground: 0xF7EDE7,
    text: 0x2B2340,
    muted: 0x6E5F6C,
    card: 0xFFFAF6,
    card_hover: 0xF3E6DE,
    edge: 0xEBDAD2,
    edge_strong: 0xA8939A,
    pill_bg: 0xF0E1D9,
    pick: 0x5A35D8,
    button: 0x2B2340,
    button_text: 0xFFFFFF,
    label: 0x2B2340,
    label_text: 0xFFFFFF,
    label_empty: 0xFFFAF6,
    label_empty_text: 0x6E5F6C,

    sky: [0xB9A4DA, 0xF2B3A8, 0xFFD6A0],
    floor: 0xF1E2D6,
    wall_left: 0xF2D9D0,
    wall_back: 0xFAE6DC,
    trim: 0xFFF5EE,
    trim_line: 0xE6CEC4,
    slab_front: 0xB79F9F,
    slab_side: 0xD0B8B4,
    slab_back_below: 0xEACFCB,
    slab_side_below: 0xF3DDD6,
    rug_dim: 0.18,
    night: false,

    px_wall_light: 0xFFF0E8,
    px_wall: 0xF2D3C8,
    px_skirting: 0xC9A3A6,
    px_floor: [0xF2E3D7, 0xEAD7CA],

    term_bg: 0xFCF7F3,
    term_chrome: 0xEFE4DC,
    term_ground: 0xF5ECE6,
    term_panel: 0xE4D7CF,
    term_line: 0xE8DCD4,
    term_border: 0xD3C2B9,
    term_text: 0x2A2530,
    term_fg: 0x3B3541,
    term_muted: 0x7C7077,
    term_focus: 0x5F86C2,
    term_selection: 0xEBD9CB,
    term_alert: 0xF8D5D0,
    ansi: [
        0x3B3541, 0xC4384A, 0x4E8A2E, 0xA86A0C, 0x3A6EA5, 0x9A4AB8, 0x23848F, 0xD8CEC8, //
        0x7C7077, 0xD9505F, 0x5E9E3C, 0xBF8019, 0x4E83BD, 0xAE5FCB, 0x2E99A5, 0xEFE6E0,
    ],
    code: CodeColors {
        keyword: 0x9A3FB8,
        string: 0x8A5A00,
        kind: 0x186670,
        function: 0x2F64A8,
        comment: 0x8C7F87,
        number: 0xA8540C,
        tag: 0xC0364A,
        attribute: 0xA8540C,
        punctuation: 0x5A525F,
        add_bg: 0xE3EFD6,
        del_bg: 0xF6DAD8,
        add: 0x3E7D22,
        del: 0xC4384A,
        section_bg: 0xF1E7E0,
        bar_added: 0x5E9E3C,
        bar_modified: 0x4E83BD,
        bar_removed: 0xC4384A,
        letter_modified: 0xA86A0C,
        letter_added: 0x4E8A2E,
        letter_deleted: 0xC4384A,
    },
};

static LOOK: AtomicU8 = AtomicU8::new(1);

/// Sets the look every painter reads. `Hq` calls it when the theme changes.
pub fn set_look(look: Look) {
    LOOK.store(matches!(look, Look::Night) as u8, Ordering::Relaxed);
}

pub fn look() -> Look {
    if LOOK.load(Ordering::Relaxed) == 1 { Look::Night } else { Look::Evening }
}

/// The colours of the current look.
pub fn pal() -> &'static Palette {
    palette(look())
}

pub fn palette(look: Look) -> &'static Palette {
    match look {
        Look::Night => &NIGHT,
        Look::Evening => &EVENING,
    }
}

/// `a` moved toward `b` by `t` (0–1).
pub fn blend(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32);
        ((x + (y - x) * t).round().clamp(0., 255.) as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

pub const ACCOUNT_CLAUDE: u32 = 0x7FE3E0;
pub const ACCOUNT_CWORK: u32 = 0xC2AEFF;

/// Accents by desk order (RENDERING.md).
pub const ACCENTS: [u32; 8] = [0xFFC93C, 0xFF8CC0, 0xFFA04D, 0x2DC4CA, 0x9BD82E, 0x4E90FF, 0xFF6B6B, 0xA98BFF];

// The whole window uses herdr desktop's fonts (D18): IBM Plex Sans for
// words, Lilex for code. Only text drawn inside the pixel room keeps Jersey 10.
pub const FONT_TITLE: &str = "IBM Plex Sans";
pub const FONT_UI: &str = "IBM Plex Sans";
/// herdr desktop's fonts, used on the terminal side.
pub const FONT_TERM_UI: &str = "IBM Plex Sans";
pub const FONT_MONO: &str = "Lilex";

use codes_hq_model::State;

/// The dot colour of a state (tokens.json `state.*.dot`).
pub fn state_dot(s: State) -> u32 {
    match s {
        State::NoSession => 0xCFC8DC,
        State::Idle => 0xA99DC0,
        State::Working => 0x4E90FF,
        State::NeedsYou => 0xFFA04D,
        State::Done => 0x9BD82E,
    }
}

/// A desk's rug in the current look: the state colour, dimmed at night.
pub fn rug(s: State) -> u32 {
    let p = pal();
    blend(state_floor(s), p.floor, p.rug_dim)
}

/// The light card colour behind a state, for the desk list.
pub fn state_floor(s: State) -> u32 {
    match s {
        State::NoSession => 0xCBE0DB,
        State::Idle => 0xA6DFD3,
        State::Working => 0xA9CBFF,
        State::NeedsYou => 0xFFC48A,
        State::Done => 0xC5EB92,
    }
}

/// The account chip and badge colour, by how the account's agents dress.
pub fn account_color(outfit: codes_hq_model::Outfit) -> u32 {
    match outfit {
        codes_hq_model::Outfit::Casual => ACCOUNT_CLAUDE,
        codes_hq_model::Outfit::Tie => ACCOUNT_CWORK,
    }
}

/// Human words for a state, capitalised for the header.
pub fn state_title(s: State) -> &'static str {
    match s {
        State::NoSession => "No session",
        State::Idle => "Idle",
        State::Working => "Working",
        State::NeedsYou => "Needs you",
        State::Done => "Done",
    }
}

/// Warm light from the night's pendant lamps (D20).
pub const LAMP_LIGHT: u32 = 0xFFD27A;

/// The selected desk's label (tokens.json `selected`).
pub const SELECTED: u32 = 0xFFD34F;

/// The desk screen colour of a state (tokens.json `state.*.screen`).
pub fn state_screen(s: State) -> u32 {
    match s {
        State::NoSession => 0x2A2440,
        State::Idle => 0xB9AEDB,
        State::Working => 0x4E90FF,
        State::NeedsYou => 0xFFA04D,
        State::Done => 0xB7E86A,
    }
}

/// Speech bubble text and colour, for the states that have one.
pub fn state_bubble(s: State) -> Option<(&'static str, u32)> {
    match s {
        State::NeedsYou => Some(("Needs you", 0xFFB066)),
        State::Done => Some(("Done!", 0xC9F07F)),
        _ => None,
    }
}

/// The second agent's accent at a desk (tokens.json `second_agent_accent`).
pub fn partner_accent(accent: u32) -> u32 {
    match accent {
        0x2DC4CA => 0xFF6B6B,
        0xFFC93C => 0x4E90FF,
        0xFF8CC0 => 0x2DC4CA,
        0x9BD82E => 0xA98BFF,
        0x4E90FF => 0xFFC93C,
        0xFF6B6B => 0x2DC4CA,
        0xA98BFF => 0x9BD82E,
        0xFFA04D => 0x4E90FF,
        _ => 0xFFC93C,
    }
}

/// The sprite mood of a state (`robot_claude_<mood>`).
pub fn state_mood(s: State) -> &'static str {
    match s {
        State::NoSession | State::Idle => "idle",
        State::Working => "working",
        State::NeedsYou => "needs",
        State::Done => "done",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending() {
        assert_eq!(blend(0x000000, 0xFFFFFF, 0.), 0x000000);
        assert_eq!(blend(0x000000, 0xFFFFFF, 1.), 0xFFFFFF);
        assert_eq!(blend(0x204060, 0x406080, 0.5), 0x305070);
    }

    #[test]
    fn the_look_picks_the_palette() {
        assert!(!palette(Look::Evening).night);
        assert!(palette(Look::Night).night);
        // The terminal is dark at night and light in the evening.
        let luma = |c: u32| ((c >> 16) & 0xff) * 3 + ((c >> 8) & 0xff) * 6 + (c & 0xff);
        assert!(luma(NIGHT.term_bg) < luma(NIGHT.term_fg));
        assert!(luma(EVENING.term_bg) > luma(EVENING.term_fg));
    }

    /// Code stays readable on its own background and on added/removed lines.
    #[test]
    fn code_colours_read_in_both_looks() {
        // WCAG relative luminance and contrast ratio.
        let lum = |c: u32| {
            let ch = |s: u32| {
                let v = ((c >> s) & 0xff) as f64 / 255.;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
        };
        let contrast = |a: u32, b: u32| {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for p in [&NIGHT, &EVENING] {
            let c = &p.code;
            for fg in [c.keyword, c.string, c.kind, c.function, c.number, c.tag, c.punctuation, p.term_fg] {
                for bg in [p.term_bg, c.add_bg, c.del_bg] {
                    assert!(contrast(fg, bg) >= 4.0, "{fg:06X} on {bg:06X}: {:.2}", contrast(fg, bg));
                }
            }
            assert!(contrast(c.comment, p.term_bg) >= 3.0);
        }
    }
}
