//! 3D room geometry from RENDERING.md "3D room". Pure maths, no GPUI.

/// One room unit along x/y/z, in screen units at scale 1.
pub const UX: f32 = 48.5;
pub const UY: f32 = 28.0;
pub const UZ: f32 = 56.0;
/// Cell size.
pub const P: f32 = 3.2;
pub const WALL_H: f32 = 2.2;
/// "Zoom to desk".
pub const ZOOM: f32 = 2.1;
/// Upper floors show up to two slabs below, this far apart.
pub const SLAB_GAP: f32 = 34.0;

/// Grids by desks on the floor (SPEC §10); one cell is the coffee corner.
const ROOMS: [(u32, u32); 4] = [(2, 2), (3, 2), (3, 3), (4, 3)];

/// Screen position of room point (x, y, z) at scale 1.
pub fn at(x: f32, y: f32, z: f32) -> (f32, f32) {
    ((x - y) * UX, (x + y) * UY - z * UZ)
}

/// The grid for `n` desks: the first one with a free cell for each.
pub fn room_for(n: usize) -> (u32, u32) {
    ROOMS.iter().copied().find(|(c, r)| (c * r) as usize > n).unwrap_or(ROOMS[3])
}

/// The cell of the `i`th desk on a floor; cell (0,0) is the coffee corner.
pub fn cell(i: usize, cols: u32) -> (u32, u32) {
    let k = i as u32 + 1;
    (k % cols, k / cols)
}

/// A desk's origin in room units.
pub fn desk_origin((c, r): (u32, u32)) -> (f32, f32) {
    (0.4 + c as f32 * P, 0.4 + r as f32 * P)
}

/// Where the agent's feet go.
pub fn agent_foot(origin: (f32, f32)) -> (f32, f32) {
    at(origin.0 + 0.95, origin.1 + 1.78, 0.0)
}

/// The room for one floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub cols: u32,
    pub rows: u32,
    pub nx: f32,
    pub ny: f32,
    /// Slabs drawn below (0–2).
    pub slabs: u32,
}

impl Room {
    pub fn new(desks_here: usize, floor: usize) -> Self {
        let (cols, rows) = room_for(desks_here);
        Self {
            cols,
            rows,
            nx: cols as f32 * P + 0.6,
            ny: rows as f32 * P + 0.6,
            slabs: floor.min(2) as u32,
        }
    }

    fn tall(&self) -> f32 {
        (self.nx + self.ny) * UY + 150.0 + self.slabs as f32 * SLAB_GAP
    }

    /// The scale that shows the whole room in `w` × `h`.
    pub fn fit(&self, w: f32, h: f32) -> f32 {
        let wide = (self.nx + self.ny) * UX + 40.0;
        (w / wide).min((h - 10.0) / self.tall()).clamp(0.05, 1.3)
    }

    /// The room point put in the middle of the view, whole office or
    /// zoomed to the desk at `cell`.
    pub fn focus(&self, zoomed_cell: Option<(u32, u32)>) -> (f32, f32) {
        match zoomed_cell {
            Some(c) => {
                let o = desk_origin(c);
                at(o.0 + 1.2, o.1 + 1.4, 0.6)
            }
            None => ((self.nx - self.ny) * UX / 2.0, self.tall() / 2.0 - 133.0),
        }
    }
}

/// Whether screen point `p` is inside the diamond with corners `pts`.
pub fn inside(p: (f32, f32), pts: &[(f32, f32)]) -> bool {
    let mut hit = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// A desk's floor patch.
pub fn rug(origin: (f32, f32)) -> [(f32, f32); 4] {
    let (x, y) = origin;
    [at(x + 0.1, y + 0.1, 0.0), at(x + 2.75, y + 0.1, 0.0), at(x + 2.75, y + 2.75, 0.0), at(x + 0.1, y + 2.75, 0.0)]
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids_follow_the_spec_table() {
        assert_eq!(room_for(0), (2, 2));
        assert_eq!(room_for(3), (2, 2));
        assert_eq!(room_for(4), (3, 2));
        assert_eq!(room_for(5), (3, 2));
        assert_eq!(room_for(6), (3, 3));
        assert_eq!(room_for(8), (3, 3));
        assert_eq!(room_for(9), (4, 3));
        assert_eq!(room_for(11), (4, 3));
    }

    #[test]
    fn desks_skip_the_coffee_corner() {
        assert_eq!(cell(0, 3), (1, 0));
        assert_eq!(cell(1, 3), (2, 0));
        assert_eq!(cell(2, 3), (0, 1));
        assert_eq!(cell(4, 3), (2, 1));
    }

    #[test]
    fn projection_matches_the_prototype() {
        // The desk rug corner in Hq.dc.html: (0, 5.6) from the desk origin.
        let o = at(0.4, 0.4, 0.0);
        let r = at(0.5, 0.5, 0.0);
        assert!((r.0 - o.0).abs() < 0.01 && (r.1 - o.1 - 5.6).abs() < 0.01);
    }

    #[test]
    fn fit_is_capped() {
        let room = Room::new(5, 0);
        assert_eq!(room.fit(100_000.0, 100_000.0), 1.3);
        assert!(room.fit(870.0, 700.0) < 1.0);
    }

    #[test]
    fn point_in_rug() {
        let r = rug(desk_origin((1, 0)));
        let c = at(0.4 + P + 1.4, 0.4 + 1.4, 0.0);
        assert!(inside(c, &r));
        assert!(!inside((c.0 + 500.0, c.1), &r));
    }
}
