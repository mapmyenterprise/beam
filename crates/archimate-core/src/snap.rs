//! Snapping while moving and resizing figures, as Archi does it through GEF (sources/gef,
//! `SnapToGrid`, `SnapToGeometry`, `CompoundSnapToHelper`; knowledge/archi-internals/canvas.md).
//!
//! All rectangles are in the coordinates of the container the figure is dropped into (its
//! parent's top-left = 0,0), because GEF snaps relative to the container's content pane.
//! Archi chains the helpers geometry first, then grid: a direction the alignment guides
//! already snapped is not snapped to the grid again.

use serde::{Deserialize, Serialize};

// draw2d `PositionConstants`.
pub const NORTH: u32 = 1;
pub const SOUTH: u32 = 4;
pub const WEST: u32 = 8;
pub const EAST: u32 = 16;
/// Move along x (both edges together).
pub const HORIZONTAL: u32 = 64;
/// Move along y.
pub const VERTICAL: u32 = 128;

/// `SnapToGeometry.THRESHOLD`: how close (model units) an edge or centre must come to snap.
pub const THRESHOLD: f64 = 5.0001;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What a snap changes: added to the rectangle's location and size.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Correction {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// An alignment guide the figure snapped to: a vertical line at `x = at` or a horizontal line at
/// `y = at` (container coordinates), shown as feedback like GEF's `SnapFeedbackPolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Guide {
    pub vertical: bool,
    pub at: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Grid spacing when snap to grid is on (Archi: pref `gridSize`, default 12).
    pub grid: Option<f64>,
    /// Snap to the edges and centres of sibling figures (Archi: "Snap to Alignment Guides").
    pub geometry: bool,
}

/// `Math.IEEEremainder`: `x - y * n` with `n` the integer nearest `x / y`, ties to even.
pub fn ieee_remainder(x: f64, y: f64) -> f64 {
    x - y * (x / y).round_ties_even()
}

/// `SnapToGrid.snapRectangle` (grid origin 0,0). Returns the directions left to snap.
pub fn snap_to_grid(rect: Rect, mut flags: u32, grid: f64, c: &mut Correction) -> u32 {
    if grid <= 0.0 {
        return flags;
    }
    if flags & EAST != 0 {
        c.width -= ieee_remainder(rect.x + rect.width - 1.0, grid);
        flags &= !EAST;
    }
    if flags & (WEST | HORIZONTAL) != 0 {
        let left = ieee_remainder(rect.x, grid);
        c.x -= left;
        if flags & HORIZONTAL == 0 {
            c.width += left;
        }
        flags &= !(WEST | HORIZONTAL);
    }
    if flags & SOUTH != 0 {
        c.height -= ieee_remainder(rect.y + rect.height - 1.0, grid);
        flags &= !SOUTH;
    }
    if flags & (NORTH | VERTICAL) != 0 {
        let top = ieee_remainder(rect.y, grid);
        c.y -= top;
        if flags & VERTICAL == 0 {
            c.height += top;
        }
        flags &= !(NORTH | VERTICAL);
    }
    flags
}

/// `SnapToGeometry.Entry`: -1 = a left/top edge, 0 = a centre, 1 = a right/bottom edge.
#[derive(Clone, Copy)]
struct Entry {
    kind: i8,
    location: f64,
}

/// `populateRowsAndCols`: three entries per sibling figure (integer bounds, as in Draw2d).
fn entries(siblings: &[Rect]) -> (Vec<Entry>, Vec<Entry>) {
    let mut cols = Vec::with_capacity(siblings.len() * 3);
    let mut rows = Vec::with_capacity(siblings.len() * 3);
    for b in siblings {
        let (x, y, w, h) = (b.x as i64, b.y as i64, b.width as i64, b.height as i64);
        cols.extend([Entry { kind: -1, location: x as f64 }, Entry { kind: 0, location: (x + (w - 1) / 2) as f64 }, Entry { kind: 1, location: (x + w - 1) as f64 }]);
        rows.extend([Entry { kind: -1, location: y as f64 }, Entry { kind: 0, location: (y + (h - 1) / 2) as f64 }, Entry { kind: 1, location: (y + h - 1) as f64 }]);
    }
    (cols, rows)
}

/// `getCorrectionFor(entries, …, value, side)`: the nearest entry within the threshold. A centre
/// (`side` 0) only matches centres; an edge matches edges of either kind. Returns the correction
/// and the matched location, or `None`.
fn correction_for(entries: &[Entry], value: f64, side: i8) -> Option<(f64, f64)> {
    let mut best = THRESHOLD;
    let mut result = None;
    for e in entries {
        let fits = if side == 0 { e.kind == 0 } else { e.kind != 0 };
        let magnitude = (value - e.location).abs();
        if fits && magnitude < best {
            best = magnitude;
            result = Some((e.location - value, e.location));
        }
    }
    result
}

/// `getCorrectionFor(entries, …, near, far)` for a move: centre first, then the near edge, then
/// the far edge.
fn move_correction(entries: &[Entry], near: f64, far: f64) -> Option<(f64, f64)> {
    let far = far - 1.0;
    let mut total = near + far;
    // Java: `(int) (near - far) % 2 != 0` (truncating cast).
    if ((near - far).trunc() as i64) % 2 != 0 {
        total -= 1.0;
    }
    correction_for(entries, total / 2.0, 0).or_else(|| correction_for(entries, near, -1)).or_else(|| correction_for(entries, far, 1))
}

/// `SnapToGeometry.snapRectangle` against the sibling figures (the moved ones excluded).
pub fn snap_to_geometry(rect: Rect, mut flags: u32, siblings: &[Rect], c: &mut Correction, guides: &mut Vec<Guide>) -> u32 {
    let (cols, rows) = entries(siblings);
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height;
    if flags & HORIZONTAL != 0 {
        if let Some((d, at)) = move_correction(&cols, rect.x, right) {
            flags &= !HORIZONTAL;
            c.x += d;
            guides.push(Guide { vertical: true, at });
        }
    }
    if flags & VERTICAL != 0 {
        if let Some((d, at)) = move_correction(&rows, rect.y, bottom) {
            flags &= !VERTICAL;
            c.y += d;
            guides.push(Guide { vertical: false, at });
        }
    }
    if flags & EAST != 0 {
        if let Some((d, at)) = correction_for(&cols, right - 1.0, 1) {
            flags &= !EAST;
            c.width += d;
            guides.push(Guide { vertical: true, at });
        }
    }
    if flags & WEST != 0 {
        if let Some((d, at)) = correction_for(&cols, rect.x, -1) {
            flags &= !WEST;
            c.width -= d;
            c.x += d;
            guides.push(Guide { vertical: true, at });
        }
    }
    if flags & SOUTH != 0 {
        if let Some((d, at)) = correction_for(&rows, bottom - 1.0, 1) {
            flags &= !SOUTH;
            c.height += d;
            guides.push(Guide { vertical: false, at });
        }
    }
    if flags & NORTH != 0 {
        if let Some((d, at)) = correction_for(&rows, rect.y, -1) {
            flags &= !NORTH;
            c.height -= d;
            c.y += d;
            guides.push(Guide { vertical: false, at });
        }
    }
    flags
}

/// `CompoundSnapToHelper` over Archi's helpers in order (geometry, then grid) for one rectangle.
fn snap_compound(rect: Rect, flags: u32, siblings: &[Rect], s: &Settings, c: &mut Correction, guides: &mut Vec<Guide>) -> u32 {
    let mut flags = flags;
    if s.geometry && flags != 0 {
        flags = snap_to_geometry(rect, flags, siblings, c, guides);
    }
    if let Some(grid) = s.grid {
        if flags != 0 {
            flags = snap_to_grid(rect, flags, grid, c);
        }
    }
    flags
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapped {
    pub correction: Correction,
    pub guides: Vec<Guide>,
}

/// Moving a selection (`DragEditPartsTracker.snapPoint`): `primary` is the dragged figure, `joint`
/// the union of all moved figures, both already moved by the raw delta. The primary snaps first;
/// directions it leaves open snap with the joint rectangle. Only `x`/`y` of the correction apply.
pub fn snap_move(primary: Rect, joint: Rect, siblings: &[Rect], s: &Settings) -> Snapped {
    let mut c = Correction::default();
    let mut guides = Vec::new();
    let flags = snap_compound(primary, HORIZONTAL | VERTICAL, siblings, s, &mut c, &mut guides);
    if flags != 0 {
        snap_compound(joint, flags, siblings, s, &mut c, &mut guides);
    }
    Snapped { correction: c, guides }
}

/// Resizing (`ResizeTracker`): `rect` already resized by the raw delta, `direction` the edges
/// being dragged (e.g. `SOUTH | EAST` for the bottom-right handle).
pub fn snap_resize(rect: Rect, direction: u32, siblings: &[Rect], s: &Settings) -> Snapped {
    let mut c = Correction::default();
    let mut guides = Vec::new();
    snap_compound(rect, direction, siblings, s, &mut c, &mut guides);
    Snapped { correction: c, guides }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: fn(f64, f64, f64, f64) -> Rect = |x, y, width, height| Rect { x, y, width, height };
    fn grid(size: f64) -> Settings {
        Settings { grid: Some(size), geometry: false }
    }

    #[test]
    fn ieee_remainder_rounds_ties_to_even() {
        assert_eq!(ieee_remainder(6.0, 12.0), 6.0); // 0.5 -> 0
        assert_eq!(ieee_remainder(18.0, 12.0), -6.0); // 1.5 -> 2
        assert_eq!(ieee_remainder(13.0, 12.0), 1.0);
        assert_eq!(ieee_remainder(-5.0, 12.0), -5.0);
        assert_eq!(ieee_remainder(-7.0, 12.0), 5.0);
    }

    #[test]
    fn move_snaps_top_left_to_the_nearest_grid_line() {
        let s = snap_move(R(17.0, 31.0, 120.0, 55.0), R(17.0, 31.0, 120.0, 55.0), &[], &grid(12.0));
        assert_eq!((s.correction.x, s.correction.y), (-5.0, 5.0)); // 12, 36
        assert_eq!((s.correction.width, s.correction.height), (0.0, 0.0));
        // Exactly halfway: ties to even, 18 -> 24 but 6 -> 0.
        let s = snap_move(R(18.0, 6.0, 10.0, 10.0), R(18.0, 6.0, 10.0, 10.0), &[], &grid(12.0));
        assert_eq!((s.correction.x, s.correction.y), (6.0, -6.0));
    }

    #[test]
    fn resize_puts_the_last_pixel_on_the_grid() {
        // Bottom-right handle: x + width - 1 and y + height - 1 land on grid lines.
        let s = snap_resize(R(12.0, 24.0, 125.0, 50.0), SOUTH | EAST, &[], &grid(12.0));
        assert_eq!((12.0 + 125.0 + s.correction.width - 1.0) % 12.0, 0.0);
        assert_eq!((24.0 + 50.0 + s.correction.height - 1.0) % 12.0, 0.0);
        assert_eq!((s.correction.x, s.correction.y), (0.0, 0.0));
        assert_eq!(s.correction.width, -4.0); // 121 wide: last pixel at 132
        // Top-left handle moves the location and keeps the other edges.
        let s = snap_resize(R(15.0, 20.0, 100.0, 100.0), NORTH | WEST, &[], &grid(12.0));
        assert_eq!(s.correction, Correction { x: -3.0, y: 4.0, width: 3.0, height: -4.0 });
    }

    #[test]
    fn geometry_snaps_centres_before_edges_and_beats_the_grid() {
        let sibling = R(100.0, 100.0, 120.0, 55.0); // centre x 159, right 219
        let s = Settings { grid: Some(12.0), geometry: true };
        // Centre 3 px off the sibling's centre: aligned on the centre, y still on the grid.
        let moved = R(100.0 + 3.0, 301.0, 120.0, 55.0);
        let out = snap_move(moved, moved, &[sibling], &s);
        assert_eq!(out.correction.x, -3.0);
        assert_eq!(out.guides, vec![Guide { vertical: true, at: 159.0 }]);
        assert_eq!(out.correction.y, -ieee_remainder(301.0, 12.0));
        // Left edge 4 px right of the sibling's right edge -> snaps onto it (edges match either kind).
        let moved = R(223.0, 0.0, 50.0, 50.0);
        let out = snap_move(moved, moved, &[sibling], &Settings { grid: None, geometry: true });
        assert_eq!(out.correction.x, -4.0);
        // Out of range (6 px): nothing.
        let moved = R(225.0, 0.0, 50.0, 50.0);
        assert_eq!(snap_move(moved, moved, &[sibling], &Settings { grid: None, geometry: true }).correction.x, 0.0);
    }

    #[test]
    fn joint_rectangle_snaps_what_the_primary_left_open() {
        let sibling = R(0.0, 200.0, 50.0, 50.0);
        let s = Settings { grid: None, geometry: true };
        let primary = R(500.0, 500.0, 20.0, 20.0);
        let joint = R(3.0, 500.0, 600.0, 100.0); // left edge 3 px from the sibling's
        let out = snap_move(primary, joint, &[sibling], &s);
        assert_eq!(out.correction.x, -3.0);
    }
}
