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
    /// Beyond Archi: snap a moved figure to equal gaps with its row or column neighbours.
    pub spacing: bool,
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
        cols.extend([
            Entry { kind: -1, location: x as f64 },
            Entry { kind: 0, location: (x + (w - 1) / 2) as f64 },
            Entry { kind: 1, location: (x + w - 1) as f64 },
        ]);
        rows.extend([
            Entry { kind: -1, location: y as f64 },
            Entry { kind: 0, location: (y + (h - 1) / 2) as f64 },
            Entry { kind: 1, location: (y + h - 1) as f64 },
        ]);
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

/// A gap between two figures along one axis, shown as an equal-spacing marker: from `from` to
/// `to` on x (`horizontal`) or y, at cross position `at` (container coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Gap {
    pub horizontal: bool,
    pub from: f64,
    pub to: f64,
    pub at: f64,
}

/// One axis of a rectangle: start, length; and the cross axis.
/// A rectangle seen along one axis: (start, length, start across, length across).
type Extent = (f64, f64, f64, f64);

fn axis(r: &Rect, horizontal: bool) -> Extent {
    if horizontal {
        (r.x, r.width, r.y, r.height)
    } else {
        (r.y, r.height, r.x, r.width)
    }
}

/// Beyond Archi (drawing tools like draw.io and Figma): along one axis, snap the moved rectangle
/// so that its gap to the nearest neighbour in the same row (column) equals a gap between two
/// neighbouring siblings of that row, or so that it sits exactly between its two neighbours.
/// Returns the correction and the gaps to show, or `None` when nothing is within the threshold.
fn equal_spacing(rect: Rect, siblings: &[Rect], horizontal: bool) -> Option<(f64, Vec<Gap>)> {
    let (m0, mlen, c0, clen) = axis(&rect, horizontal);
    // Siblings overlapping the moved figure across the axis form its row.
    let mut row: Vec<Extent> = siblings.iter().map(|s| axis(s, horizontal)).filter(|&(_, _, s0, slen)| s0 < c0 + clen && s0 + slen > c0).collect();
    row.sort_by(|a, b| a.0.total_cmp(&b.0));
    let pairs: Vec<(Extent, Extent)> = row.windows(2).filter(|w| w[0].0 + w[0].1 <= w[1].0).map(|w| (w[0], w[1])).collect();
    let left = row.iter().filter(|s| s.0 + s.1 <= m0).max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1))).copied();
    let right = row.iter().filter(|s| s.0 >= m0 + mlen).min_by(|a, b| a.0.total_cmp(&b.0)).copied();
    // Marker position across the axis: the middle of the overlap of two figures.
    let mid = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| (a.2.max(b.2) + (a.2 + a.3).min(b.2 + b.3)) / 2.0;
    let gap = |from: f64, to: f64, at: f64| Gap { horizontal, from, to, at };

    // Candidates: (new start, gaps to show once there).
    let mut candidates: Vec<(f64, Vec<Gap>)> = Vec::new();
    for &(a, b) in &pairs {
        let g = b.0 - (a.0 + a.1);
        let shown = gap(a.0 + a.1, b.0, mid(a, b));
        if let Some(l) = left {
            let start = l.0 + l.1 + g;
            candidates.push((start, vec![shown, gap(l.0 + l.1, start, mid(l, (start, mlen, c0, clen)))]));
        }
        if let Some(r) = right {
            let start = r.0 - g - mlen;
            candidates.push((start, vec![shown, gap(start + mlen, r.0, mid((start, mlen, c0, clen), r))]));
        }
    }
    if let (Some(l), Some(r)) = (left, right) {
        let free = r.0 - (l.0 + l.1) - mlen;
        if free >= 0.0 {
            let start = l.0 + l.1 + (free / 2.0).floor();
            let me = (start, mlen, c0, clen);
            candidates.push((start, vec![gap(l.0 + l.1, start, mid(l, me)), gap(start + mlen, r.0, mid(me, r))]));
        }
    }
    candidates
        .into_iter()
        .filter(|(start, _)| (start - m0).abs() < THRESHOLD)
        .min_by(|a, b| (a.0 - m0).abs().total_cmp(&(b.0 - m0).abs()))
        .map(|(start, gaps)| (start - m0, gaps))
}

/// The axes of a move still open after the alignment guides.
fn snap_spacing(rect: Rect, mut flags: u32, siblings: &[Rect], c: &mut Correction, gaps: &mut Vec<Gap>) -> u32 {
    if flags & HORIZONTAL != 0 {
        if let Some((d, g)) = equal_spacing(rect, siblings, true) {
            c.x += d;
            gaps.extend(g);
            flags &= !HORIZONTAL;
        }
    }
    if flags & VERTICAL != 0 {
        if let Some((d, g)) = equal_spacing(rect, siblings, false) {
            c.y += d;
            gaps.extend(g);
            flags &= !VERTICAL;
        }
    }
    flags
}

/// `CompoundSnapToHelper` over Archi's helpers in order (geometry, then grid) for one rectangle;
/// Beam's equal spacing sits between them, so Archi's guides keep priority.
fn snap_compound(rect: Rect, flags: u32, siblings: &[Rect], s: &Settings, c: &mut Correction, guides: &mut Vec<Guide>, gaps: &mut Vec<Gap>) -> u32 {
    let mut flags = flags;
    if s.geometry && flags != 0 {
        flags = snap_to_geometry(rect, flags, siblings, c, guides);
    }
    if s.spacing && flags & (HORIZONTAL | VERTICAL) != 0 {
        flags = snap_spacing(rect, flags, siblings, c, gaps);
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
    /// Equal-spacing markers (beyond Archi).
    pub spacing: Vec<Gap>,
}

/// Moving a selection (`DragEditPartsTracker.snapPoint`): `primary` is the dragged figure, `joint`
/// the union of all moved figures, both already moved by the raw delta. The primary snaps first;
/// directions it leaves open snap with the joint rectangle. Only `x`/`y` of the correction apply.
pub fn snap_move(primary: Rect, joint: Rect, siblings: &[Rect], s: &Settings) -> Snapped {
    let mut c = Correction::default();
    let mut guides = Vec::new();
    let mut gaps = Vec::new();
    let flags = snap_compound(primary, HORIZONTAL | VERTICAL, siblings, s, &mut c, &mut guides, &mut gaps);
    if flags != 0 {
        snap_compound(joint, flags, siblings, s, &mut c, &mut guides, &mut gaps);
    }
    Snapped { correction: c, guides, spacing: gaps }
}

/// Resizing (`ResizeTracker`): `rect` already resized by the raw delta, `direction` the edges
/// being dragged (e.g. `SOUTH | EAST` for the bottom-right handle).
pub fn snap_resize(rect: Rect, direction: u32, siblings: &[Rect], s: &Settings) -> Snapped {
    let mut c = Correction::default();
    let mut guides = Vec::new();
    snap_compound(rect, direction, siblings, s, &mut c, &mut guides, &mut Vec::new());
    Snapped { correction: c, guides, spacing: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: fn(f64, f64, f64, f64) -> Rect = |x, y, width, height| Rect { x, y, width, height };
    fn grid(size: f64) -> Settings {
        Settings { grid: Some(size), geometry: false, spacing: false }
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
        let s = Settings { grid: Some(12.0), geometry: true, spacing: false };
        // Centre 3 px off the sibling's centre: aligned on the centre, y still on the grid.
        let moved = R(100.0 + 3.0, 301.0, 120.0, 55.0);
        let out = snap_move(moved, moved, &[sibling], &s);
        assert_eq!(out.correction.x, -3.0);
        assert_eq!(out.guides, vec![Guide { vertical: true, at: 159.0 }]);
        assert_eq!(out.correction.y, -ieee_remainder(301.0, 12.0));
        // Left edge 4 px right of the sibling's right edge -> snaps onto it (edges match either kind).
        let moved = R(223.0, 0.0, 50.0, 50.0);
        let out = snap_move(moved, moved, &[sibling], &Settings { grid: None, geometry: true, spacing: false });
        assert_eq!(out.correction.x, -4.0);
        // Out of range (6 px): nothing.
        let moved = R(225.0, 0.0, 50.0, 50.0);
        assert_eq!(snap_move(moved, moved, &[sibling], &Settings { grid: None, geometry: true, spacing: false }).correction.x, 0.0);
    }

    #[test]
    fn joint_rectangle_snaps_what_the_primary_left_open() {
        let sibling = R(0.0, 200.0, 50.0, 50.0);
        let s = Settings { grid: None, geometry: true, spacing: false };
        let primary = R(500.0, 500.0, 20.0, 20.0);
        let joint = R(3.0, 500.0, 600.0, 100.0); // left edge 3 px from the sibling's
        let out = snap_move(primary, joint, &[sibling], &s);
        assert_eq!(out.correction.x, -3.0);
    }

    fn spacing() -> Settings {
        Settings { grid: None, geometry: false, spacing: true }
    }

    #[test]
    fn equal_spacing_extends_a_row() {
        // A (0..100) and B (150..250) in a row: gap 50. C dragged to 297 (gap 47 to B) snaps to 300.
        let (a, b) = (R(0.0, 0.0, 100.0, 50.0), R(150.0, 0.0, 100.0, 50.0));
        let c = R(297.0, 10.0, 100.0, 50.0);
        let out = snap_move(c, c, &[a, b], &spacing());
        assert_eq!(out.correction.x, 3.0);
        assert_eq!(out.spacing, vec![Gap { horizontal: true, from: 100.0, to: 150.0, at: 25.0 }, Gap { horizontal: true, from: 250.0, to: 300.0, at: 30.0 }]);
        // Left of A as well: right edge 4 px short of a 50 gap.
        let c = R(-146.0, 0.0, 100.0, 50.0);
        assert_eq!(snap_move(c, c, &[a, b], &spacing()).correction.x, -4.0);
        // Not in the row (no overlap across): nothing.
        let c = R(297.0, 60.0, 100.0, 50.0);
        assert_eq!(snap_move(c, c, &[a, b], &spacing()).correction.x, 0.0);
    }

    #[test]
    fn equal_spacing_centres_between_two_neighbours() {
        let (a, b) = (R(0.0, 0.0, 100.0, 50.0), R(300.0, 0.0, 100.0, 50.0));
        // Free space 200 for a 100 wide figure: 50 each side, so x = 150.
        let c = R(153.0, 0.0, 100.0, 50.0);
        let out = snap_move(c, c, &[a, b], &spacing());
        assert_eq!(out.correction.x, -3.0);
        assert_eq!(out.spacing.len(), 2);
        // Vertically too (a column).
        let (a, b) = (R(0.0, 0.0, 50.0, 100.0), R(0.0, 300.0, 50.0, 100.0));
        let c = R(0.0, 148.0, 50.0, 100.0);
        assert_eq!(snap_move(c, c, &[a, b], &spacing()).correction.y, 2.0);
    }

    #[test]
    fn alignment_guides_win_over_equal_spacing() {
        // C's left edge is 2 px from B's left edge (a guide) and 3 px from an equal gap: the guide wins.
        let (a, b) = (R(0.0, 0.0, 100.0, 50.0), R(150.0, 0.0, 100.0, 50.0));
        let col = R(298.0, 200.0, 50.0, 50.0); // a figure below whose left edge is a guide at 298
        let c = R(300.0, 0.0, 100.0, 50.0);
        let s = Settings { grid: None, geometry: true, spacing: true };
        let out = snap_move(c, c, &[a, b, col], &s);
        assert_eq!(out.correction.x, -2.0);
        assert!(out.spacing.is_empty());
    }
}
