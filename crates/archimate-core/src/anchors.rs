//! Where a connection meets a figure or another connection, as Archi computes it
//! (knowledge/archi-internals/diagram-model.md §5.1, §5.2). Integer geometry like Draw2d.
//!
//! - Every figure except a Junction uses Archi's `OrthogonalAnchor` (preference
//!   `orthogonalAnchor`, default on): straight lines through the middle of the overlap of two
//!   figures, corner to corner when they overlap in neither direction, arcs on rounded figures.
//! - A Junction uses Draw2d's `EllipseAnchor`.
//! - A connection used as an end uses `LineConnectionAnchor`: the midpoint of its point list.
//! - The reference point of a figure is its bounds centre; of a connection, the centre of its
//!   figure bounds (points, decorations, label, plus 10 for line jumps).

/// An integer rectangle (Draw2d `Rectangle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    /// `Rectangle.getCenter()` (integer division).
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    /// `Rectangle.contains(Point)`.
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.x && p.1 >= self.y && p.0 < self.right() && p.1 < self.bottom()
    }
    /// `Rectangle.union(Rectangle)`.
    pub fn union(&self, o: &IRect) -> IRect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        IRect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
    pub fn expanded(&self, d: i32) -> IRect {
        IRect { x: self.x - d, y: self.y - d, w: self.w + 2 * d, h: self.h + 2 * d }
    }
    /// `PointList.getBounds()`: the points' box, counted inclusively (one pixel wider than the span).
    pub fn of_points(points: &[(i32, i32)]) -> IRect {
        let (mut x1, mut y1, mut x2, mut y2) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y) in points {
            x1 = x1.min(x);
            y1 = y1.min(y);
            x2 = x2.max(x);
            y2 = y2.max(y);
        }
        IRect { x: x1, y: y1, w: x2 - x1 + 1, h: y2 - y1 + 1 }
    }
}

/// `OrthogonalAnchor.getCornerDimension`: the arc of rounded figures (20 × 20 for the rounded
/// rectangle of the type-0 figures of processes, functions, interactions, events, services,
/// capabilities, courses of action, value streams and work packages), the service shape's own arc,
/// the whole size for the Value ellipse; 0 for everything else.
pub fn corner(element_kind: Option<&str>, figure_type: u8, w: i32, h: i32) -> (i32, i32) {
    let Some(k) = element_kind else { return (0, 0) };
    let rounded_type0 = ["Process", "Function", "Interaction", "Event", "Service"].iter().any(|s| k.ends_with(s))
        || matches!(k, "Capability" | "CourseOfAction" | "ValueStream" | "WorkPackage");
    if figure_type == 0 && rounded_type0 {
        return (20, 20);
    }
    if figure_type == 1 && k.ends_with("Service") {
        return ((w * 8 / 10).min(h), h);
    }
    if figure_type == 1 && k == "Value" {
        return (w, h);
    }
    (0, 0)
}

const COSPI4: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Archi's `OrthogonalAnchor.getLocation`. `remote` is the bounds of the figure at the other end
/// (a connection figure's bounds when that end is a connection).
pub fn orthogonal(fig: IRect, corner: (i32, i32), mut reference: (i32, i32), remote: Option<IRect>) -> (i32, i32) {
    if let Some(r) = remote {
        // "check if reference is contained within a 5x5 rectangle in the center of the figure"
        let (sx, sy) = ((r.w - 5) / 2, (r.h - 5) / 2);
        let centre = IRect { x: r.x + sx, y: r.y + sy, w: r.w - 2 * sx, h: r.h - 2 * sy };
        if centre.contains(reference) {
            reference = ((r.x.max(fig.x) + r.right().min(fig.right())) / 2, (r.y.max(fig.y) + r.bottom().min(fig.bottom())) / 2);
        }
    }
    let (cw, ch) = corner;
    let (rx, ry) = reference;
    // Position of the reference: 1 left, 2 left corner, 3 middle, 4 right corner, 5 right; same for y.
    let px = if rx < fig.x {
        1
    } else if rx < fig.x + cw / 2 {
        2
    } else if rx < fig.right() - cw / 2 {
        3
    } else if rx < fig.right() {
        4
    } else {
        5
    };
    let py = if ry < fig.y {
        1
    } else if ry < fig.y + ch / 2 {
        2
    } else if ry < fig.bottom() - ch / 2 {
        3
    } else if ry < fig.bottom() {
        4
    } else {
        5
    };
    let (hw, hh) = (cw as f64 / 2.0, ch as f64 / 2.0);
    let left_arc_x = |dy: f64| fig.x + cw / 2 - ((dy / hh).asin().cos() * hw) as i32;
    let right_arc_x = |dy: f64| fig.right() - cw / 2 + ((dy / hh).asin().cos() * hw) as i32;
    let top_arc_y = |dx: f64| fig.y + ch / 2 - ((dx / hw).acos().sin() * hh) as i32;
    let bottom_arc_y = |dx: f64| fig.bottom() - ch / 2 + ((dx / hw).acos().sin() * hh) as i32;
    match (px, py) {
        (1, 1) => (fig.x + cw / 2 - (COSPI4 * hw) as i32, fig.y + ch / 2 - (COSPI4 * hh) as i32),
        (2, 1) => (rx, top_arc_y(fig.x as f64 + hw - rx as f64)),
        (3, 1) => (rx, fig.y),
        (4, 1) => (rx, top_arc_y(fig.right() as f64 - hw - rx as f64)),
        (5, 1) => (fig.right() - cw / 2 + (COSPI4 * hw) as i32, fig.y + ch / 2 - (COSPI4 * hh) as i32),
        (1, 2) => (left_arc_x(fig.y as f64 + hh - ry as f64), ry),
        (5, 2) => (right_arc_x(fig.y as f64 + hh - ry as f64), ry),
        (1, 3) => (fig.x, ry),
        (5, 3) => (fig.right(), ry),
        (1, 4) => (left_arc_x(fig.bottom() as f64 - hh - ry as f64), ry),
        (5, 4) => (right_arc_x(fig.bottom() as f64 - hh - ry as f64), ry),
        (1, 5) => (fig.x + cw / 2 - (COSPI4 * hw) as i32, fig.bottom() - ch / 2 + (COSPI4 * hh) as i32),
        (2, 5) => (rx, bottom_arc_y(fig.x as f64 + hw - rx as f64)),
        (3, 5) => (rx, fig.bottom()),
        (4, 5) => (rx, bottom_arc_y(fig.right() as f64 - hw - rx as f64)),
        (5, 5) => (fig.right() - cw / 2 + (COSPI4 * hw) as i32, fig.bottom() - ch / 2 + (COSPI4 * hh) as i32),
        _ => fig.center(),
    }
}

/// Draw2d `EllipseAnchor.getLocation` (Junctions).
pub fn ellipse(fig: IRect, reference: (i32, i32)) -> (i32, i32) {
    let r = IRect { x: fig.x - 1, y: fig.y - 1, w: fig.w + 1, h: fig.h + 1 };
    let (cx, cy) = r.center();
    let (dx, dy) = (reference.0 - cx, reference.1 - cy);
    if dx == 0 {
        return (reference.0, if dy > 0 { r.bottom() } else { r.y });
    }
    if dy == 0 {
        return (if dx > 0 { r.right() } else { r.x }, reference.1);
    }
    let fx: f32 = if dx > 0 { 0.5 } else { -0.5 };
    let fy: f32 = if dy > 0 { 0.5 } else { -0.5 };
    let mut k = (dy * r.w) as f32 / (dx * r.h) as f32;
    k *= k;
    (cx + (r.w as f64 * fx as f64 / (1.0 + k as f64).sqrt()) as i32, cy + (r.h as f64 * fy as f64 / (1.0 + 1.0 / k as f64).sqrt()) as i32)
}

/// Draw2d `PointList.getMidpoint()` (`LineConnectionAnchor`): the middle point for an odd count,
/// else the floored average of the two middle points.
pub fn midpoint(points: &[(i32, i32)]) -> (i32, i32) {
    let n = points.len();
    if n % 2 == 1 {
        return points[n / 2];
    }
    let (a, b) = (points[n / 2 - 1], points[n / 2]);
    (((a.0 + b.0) as f64 * 0.5).floor() as i32, ((a.1 + b.1) as f64 * 0.5).floor() as i32)
}

/// One end decoration as Draw2d places it: template points scaled, rotated to point away from
/// `toward`, moved to `tip` (`Transform.getTransformed`, `Math.round`). A polygon/polyline's bounds
/// are its points' box grown by 1 (measured, diagram-model.md §5.1).
fn decoration_bounds(tip: (i32, i32), toward: (i32, i32), template: &[(f64, f64)], scale: (f64, f64)) -> IRect {
    let angle = ((tip.1 - toward.1) as f64).atan2((tip.0 - toward.0) as f64);
    let (sin, cos) = angle.sin_cos();
    let pts: Vec<(i32, i32)> = template
        .iter()
        .map(|&(x, y)| {
            let (x, y) = (x * scale.0, y * scale.1);
            ((x * cos - y * sin + tip.0 as f64).round() as i32, (x * sin + y * cos + tip.1 as f64).round() as i32)
        })
        .collect();
    IRect::of_points(&pts).expanded(1)
}

const ARROW: &[(f64, f64)] = &[(0.0, 0.0), (-1.0, 1.0), (-1.0, -1.0)];
const OPEN_ARROW: &[(f64, f64)] = &[(-1.0, 1.0), (0.0, 0.0), (-1.0, -1.0)];
const DIAMOND: &[(f64, f64)] = &[(0.0, 0.0), (-2.0, 2.0), (-4.0, 0.0), (-2.0, -2.0)];
const HALF_ARROW: &[(f64, f64)] = &[(-1.0, -1.0), (0.0, 0.0)];

/// Bounds of a relationship's end decorations (Archi's connection figures; the same templates
/// as web/src/render.ts). `access_type`: 0 write, 1 read, 2 access, 3 read/write.
pub fn decorations(kind: &str, points: &[(i32, i32)], access_type: u8, directed: bool) -> Vec<IRect> {
    if points.len() < 2 {
        return Vec::new();
    }
    let (s, s2) = (points[0], points[1]);
    let (t, t2) = (points[points.len() - 1], points[points.len() - 2]);
    let at_source = |tpl: &[(f64, f64)], scale| decoration_bounds(s, s2, tpl, scale);
    let at_target = |tpl: &[(f64, f64)], scale| decoration_bounds(t, t2, tpl, scale);
    // Assignment's ball: radius 3, centre pulled back 3 px along the line, a 7 × 7 box.
    let ball = || {
        let angle = ((s2.1 - s.1) as f64).atan2((s2.0 - s.0) as f64);
        let (cx, cy) = ((s.0 as f64 + 3.0 * angle.cos()).round() as i32, (s.1 as f64 + 3.0 * angle.sin()).round() as i32);
        IRect { x: cx - 3, y: cy - 3, w: 7, h: 7 }
    };
    match kind {
        "CompositionRelationship" | "AggregationRelationship" => vec![at_source(DIAMOND, (5.0, 3.0))],
        "AssignmentRelationship" => vec![ball(), at_target(ARROW, (7.0, 3.0))],
        "RealizationRelationship" | "SpecializationRelationship" => vec![at_target(ARROW, (10.0, 7.0))],
        "ServingRelationship" | "InfluenceRelationship" => vec![at_target(OPEN_ARROW, (7.0, 3.0))],
        "TriggeringRelationship" | "FlowRelationship" => vec![at_target(ARROW, (7.0, 3.0))],
        "AccessRelationship" => {
            let mut v = Vec::new();
            if access_type == 1 || access_type == 3 {
                v.push(at_source(OPEN_ARROW, (7.0, 3.0)));
            }
            if access_type == 0 || access_type == 3 {
                v.push(at_target(OPEN_ARROW, (7.0, 3.0)));
            }
            v
        }
        "AssociationRelationship" if directed => vec![at_target(HALF_ARROW, (9.0, 4.0))],
        _ => Vec::new(),
    }
}

/// End decorations of a plain connection: its `type` flags (`LineConnectionFigure`).
pub fn plain_decorations(line_type: u32, points: &[(i32, i32)]) -> Vec<IRect> {
    if points.len() < 2 {
        return Vec::new();
    }
    let n = points.len();
    let end = |fill: u32, line: u32, hollow: u32, tip, toward| {
        let (template, scale) = match line_type {
            t if t & fill != 0 => (ARROW, (10.0, 6.0)),
            t if t & line != 0 => (OPEN_ARROW, (8.0, 5.0)),
            t if t & hollow != 0 => (ARROW, (10.0, 7.0)),
            _ => return None,
        };
        Some(decoration_bounds(tip, toward, template, scale))
    };
    [end(8, 128, 32, points[0], points[1]), end(1, 64, 16, points[n - 1], points[n - 2])].into_iter().flatten().collect()
}

/// Where a connection's label goes, whatever its size: `x`/`y` is the left (`h` 1), centre (0) or
/// right (-1) and the top (`v` 1), centre (0) or bottom (-1) of its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LabelSpot {
    pub x: i32,
    pub y: i32,
    pub h: i8,
    pub v: i8,
}

impl LabelSpot {
    pub fn bounds(&self, w: i32, h: i32) -> IRect {
        let start = |at: i32, side: i8, size: i32| match side {
            1 => at,
            0 => at - size / 2,
            _ => at - size,
        };
        IRect { x: start(self.x, self.h, w), y: start(self.y, self.v, h), w, h }
    }
}

/// Archi's label locators (`AbstractDiagramConnectionFigure.setLabelLocator`). `position`
/// (`textPosition`): 0 source, 2 target (Draw2d's `ConnectionEndpointLocator`, `owner` = the bounds
/// of the figure or connection at that end), else the middle (`ConnectionLocator`) moved by
/// `offset` (`textRelativePosition`, Draw2d's `PositionConstants` flags) with a gap of 5.
pub fn label_spot(points: &[(i32, i32)], position: u8, offset: u8, owner: IRect) -> LabelSpot {
    let n = points.len();
    if n < 2 {
        let (x, y) = points.first().copied().unwrap_or_default();
        return LabelSpot { x, y, h: 0, v: 0 };
    }
    if position != 0 && position != 2 {
        // The middle point, or the middle of the middle segment.
        let (x, y) = if n.is_multiple_of(2) {
            let (a, b) = (points[n / 2 - 1], points[n / 2]);
            (a.0 + (b.0 - a.0) / 2, a.1 + (b.1 - a.1) / 2)
        } else {
            points[n / 2]
        };
        let side = |minus: u8, plus: u8| if offset & minus != 0 { -1 } else { (offset & plus != 0) as i8 };
        let (h, v) = (side(8, 16), side(1, 4));
        return LabelSpot { x: x + 5 * h as i32, y: y + 5 * v as i32, h, v };
    }
    let (start, next) = if position == 0 { (points[0], points[1]) } else { (points[n - 1], points[n - 2]) };
    // Which side of the owner the line leaves from: its diagonal decides.
    let centre = owner.center();
    let slope = |p: (i32, i32)| ((p.1 - centre.1) as f64 / (p.0 - centre.0) as f64).abs();
    let vertical = start.0 == centre.0 || slope(start) > slope((owner.x, owner.y));
    let back = if vertical { start.1 < centre.1 } else { start.0 < centre.0 };
    // Transposed for a vertical side, so that x runs away from the owner.
    let turn = |p: (i32, i32)| if vertical { (p.1, p.0) } else { p };
    let (s, e) = (turn(start), turn(next));
    let tan = if e.0 == s.0 { 1.0 } else { ((e.1 - s.1) as f64 / (e.0 - s.0) as f64).clamp(-1.0, 1.0) };
    let sign = if back { -1 } else { 1 };
    let (x, y) = turn((s.0 + 14 * sign, (s.1 as f64 + (14 * sign) as f64 * tan + 4.0) as i32));
    if vertical {
        LabelSpot { x, y, h: 1, v: sign as i8 }
    } else {
        LabelSpot { x, y, h: sign as i8, v: 1 }
    }
}

/// A connection figure's bounds (`RoundedPolylineConnection.getBounds`): points, decorations and
/// a non-empty label, grown by 10 for line jumps. The label box is estimated (no font metrics in the
/// core): 17 px high, about 6 px per character.
pub fn connection_bounds(points: &[(i32, i32)], decorations: &[IRect], label: &str, spot: LabelSpot) -> IRect {
    let mut b = IRect::of_points(points);
    for d in decorations {
        b = b.union(d);
    }
    if !label.is_empty() {
        b = b.union(&spot.bounds(6 * label.chars().count() as i32, 17));
    }
    b.expanded(10)
}

/// Draw2d `FanRouter.handleCollision` (Archi routes through FanRouter before the bendpoint router):
/// the `index`-th straight connection between the same two figures (1-based, either direction)
/// gets a middle point `10 * (index / 2)` px off the line, alternating sides. Index 1 is unchanged.
pub fn fan(points: &mut Vec<(i32, i32)>, index: usize) {
    if points.len() != 2 || index < 2 {
        return;
    }
    let (start, end) = (points[0], points[1]);
    if start == end {
        return;
    }
    let mid = ((end.0 + start.0) / 2, (end.1 + start.1) / 2);
    // `end.getPosition(start)`: where start lies seen from end.
    let (dx, dy) = (start.0 - end.0, start.1 - end.1);
    let south_or_east = if dx.abs() > dy.abs() { dx >= 0 } else { dy >= 0 };
    let ray = if south_or_east { ((end.0 - start.0) as f64, (end.1 - start.1) as f64) } else { ((start.0 - end.0) as f64, (start.1 - end.1) as f64) };
    let length = (ray.0 * ray.0 + ray.1 * ray.1).sqrt();
    let step = (index / 2) as f64;
    let (xs, ys) = (10.0 * ray.0 / length * step, 10.0 * ray.1 / length * step);
    let p = if index.is_multiple_of(2) { (mid.0 as f64 - ys, mid.1 as f64 + xs) } else { (mid.0 as f64 + ys, mid.1 as f64 - xs) };
    let bend = ((p.0 + 1e-9).floor() as i32, (p.1 + 1e-9).floor() as i32);
    if bend != mid {
        points.insert(1, bend);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    const R: fn(i32, i32, i32, i32) -> IRect = |x, y, w, h| IRect { x, y, w, h };

    #[test]
    fn orthogonal_straight_lines_through_the_overlap() {
        // Two rectangles side by side whose y ranges overlap 40..95 and 60..115: middle y = 77.
        let a = R(40, 40, 120, 55);
        let b = R(240, 60, 120, 55);
        assert_eq!(orthogonal(a, (0, 0), b.center(), Some(b)), (160, 77));
        assert_eq!(orthogonal(b, (0, 0), a.center(), Some(a)), (240, 77));
        // Diagonal: corner to corner.
        let c = R(300, 300, 120, 55);
        assert_eq!(orthogonal(a, (0, 0), c.center(), Some(c)), (160, 95));
        assert_eq!(orthogonal(c, (0, 0), a.center(), Some(a)), (300, 300));
    }

    #[test]
    fn decorations_match_archis_measured_bounds() {
        // diagram-model.md §5.1: Assignment (160,67)->(400,67): ball (160,64 7x7), arrow (392,63 10x9).
        let d = decorations("AssignmentRelationship", &[(160, 67), (400, 67)], 0, false);
        assert_eq!(d, vec![R(160, 64, 7, 7), R(392, 63, 10, 9)]);
        // Access (403,403)(280,340)(160,400), write: open arrow at the target (159,393 11x9).
        assert_eq!(decorations("AccessRelationship", &[(403, 403), (280, 340), (160, 400)], 0, false), vec![R(159, 393, 11, 9)]);
        // Figure bounds and reference point of the assignment: (150,53 262x29), centre (281,67).
        let b = connection_bounds(&[(160, 67), (400, 67)], &d, "", LabelSpot { x: 0, y: 0, h: 0, v: 0 });
        assert_eq!(b, R(150, 53, 262, 29));
        assert_eq!(b.center(), (281, 67));
    }

    #[test]
    fn midpoints_like_draw2d() {
        assert_eq!(midpoint(&[(160, 67), (400, 67)]), (280, 67));
        assert_eq!(midpoint(&[(403, 403), (280, 340), (160, 400)]), (280, 340));
        assert_eq!(midpoint(&[(0, 0), (3, 3)]), (1, 1));
    }
}
