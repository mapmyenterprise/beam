//! Draw2d's `ManhattanConnectionRouter` (GEF Classic R_3_29, the router Archi sets for a view with
//! `connectionRouterType = 2`, story 90f): connections run in horizontal and vertical segments only,
//! bendpoints are ignored. The router remembers the rows and columns its middle segments took for
//! the whole view and moves later connections 2 px off them, so the order of routing matters.
//!
//! Ported line by line, quirks included (an `abs` on the 10 px step-out, integer truncation, the
//! degenerate double points Draw2d keeps). Oracle: `tests/build-fixture-manhattan.ajs` reads Archi's
//! routed points from an off-screen viewer (`tests/manhattan_oracle.rs`).

use std::collections::HashSet;

use crate::anchors::IRect;

/// `IDiagramModel.CONNECTION_ROUTER_MANHATTAN`, the stored `connectionRouterType`.
pub const ROUTER_MANHATTAN: &str = "2";

type Vector = (f64, f64);

const UP: Vector = (0.0, -1.0);
const DOWN: Vector = (0.0, 1.0);
const LEFT: Vector = (-1.0, 0.0);
const RIGHT: Vector = (1.0, 0.0);

fn dot(a: Vector, b: Vector) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

/// `Vector.getSimilarity(start + normal * 10)`: the coordinate 10 px out along the normal, as an absolute value.
fn step_out(normal: Vector, p: Vector) -> f64 {
    dot(normal, (p.0 + normal.0 * 10.0, p.1 + normal.1 * 10.0)).abs()
}

/// `getDirection`: the side of `r` nearest to `p` (ties: up before left, down before up, right only if nearer).
fn direction(r: IRect, p: (i32, i32)) -> Vector {
    let mut distance = (r.x - p.0).abs();
    let mut d = LEFT;
    let i = (r.y - p.1).abs();
    if i <= distance {
        distance = i;
        d = UP;
    }
    let i = (r.bottom() - p.1).abs();
    if i <= distance {
        distance = i;
        d = DOWN;
    }
    let i = (r.right() - p.0).abs();
    if i < distance {
        d = RIGHT;
    }
    d
}

/// One router per view: the rows and columns taken so far (`rowsUsed`, `colsUsed`).
#[derive(Debug, Default)]
pub struct Manhattan {
    rows: HashSet<i32>,
    cols: HashSet<i32>,
}

impl Manhattan {
    /// `getRowNear` / `getColumnNear`: `r` if free (and take it), else the nearest free line 2 px
    /// apart, but not beyond the neighbouring segments `n` and `x`.
    fn near(used: &mut HashSet<i32>, r: i32, n: i32, x: i32) -> i32 {
        let (mut min, mut max) = (n.min(x), n.max(x));
        if min > r {
            max = min;
            min = r - (min - r);
        }
        if max < r {
            min = max;
            max = r + (r - max);
        }
        let mut proximity = 0;
        let mut direction = -1;
        let mut r = r;
        if r % 2 == 1 {
            r -= 1;
        }
        while proximity < r {
            let i = r + proximity * direction;
            if used.insert(i) {
                return i;
            }
            if i <= min {
                return i + 2;
            }
            if i >= max {
                return i - 2;
            }
            if direction == 1 {
                direction = -1;
            } else {
                direction = 1;
                proximity += 2;
            }
        }
        r
    }

    /// `route`: the points from `start` (on the figure or connection `start_owner`) to `end`.
    /// The ends are where the anchors put them (`getStartPoint`/`getEndPoint`: each anchor toward
    /// the other's reference point).
    pub fn route(&mut self, start: (i32, i32), end: (i32, i32), start_owner: IRect, end_owner: IRect) -> Vec<(i32, i32)> {
        let s: Vector = (start.0 as f64, start.1 as f64);
        let e: Vector = (end.0 as f64, end.1 as f64);
        let average = ((s.0 + e.0) / 2.0, (s.1 + e.1) / 2.0);
        let dir = (e.0 - s.0, e.1 - s.1);
        let start_normal = direction(start_owner, start);
        let end_normal = direction(end_owner, end);
        let mut positions: Vec<f64> = Vec::with_capacity(5);
        let mut horizontal = start_normal.0 != 0.0;
        positions.push(if horizontal { s.1 } else { s.0 });
        horizontal = !horizontal;
        let mid = |horizontal: bool| if horizontal { average.1 } else { average.0 };
        if dot(start_normal, end_normal) == 0.0 {
            if !(dot(start_normal, dir) >= 0.0 && dot(end_normal, dir) <= 0.0) {
                let i = if dot(start_normal, dir) < 0.0 { step_out(start_normal, s) } else { mid(horizontal) };
                positions.push(i);
                horizontal = !horizontal;
                let i = if dot(end_normal, dir) > 0.0 { step_out(end_normal, e) } else { mid(horizontal) };
                positions.push(i);
                horizontal = !horizontal;
            }
        } else if dot(start_normal, end_normal) > 0.0 {
            let i = if dot(start_normal, dir) >= 0.0 { step_out(start_normal, s) } else { step_out(end_normal, e) };
            positions.push(i);
            horizontal = !horizontal;
        } else {
            if dot(start_normal, dir) < 0.0 {
                positions.push(step_out(start_normal, s));
                horizontal = !horizontal;
            }
            positions.push(mid(horizontal));
            horizontal = !horizontal;
            if dot(start_normal, dir) < 0.0 {
                positions.push(step_out(end_normal, e));
                horizontal = !horizontal;
            }
        }
        positions.push(if horizontal { e.1 } else { e.0 });
        self.process(start, end, &positions, start_normal.0 != 0.0)
    }

    /// `processPositions`: the alternating coordinates become points; middle segments keep off
    /// rows and columns taken before.
    fn process(&mut self, start: (i32, i32), end: (i32, i32), positions: &[f64], mut horizontal: bool) -> Vec<(i32, i32)> {
        let mut pos: Vec<i32> = Vec::with_capacity(positions.len() + 2);
        pos.push(if horizontal { start.0 } else { start.1 });
        pos.extend(positions.iter().map(|p| *p as i32)); // Double.intValue(): toward zero
        pos.push(if horizontal == (positions.len() % 2 == 1) { end.0 } else { end.1 });
        let mut points = vec![start];
        for i in 2..pos.len() - 1 {
            horizontal = !horizontal;
            let prev = pos[i - 1];
            let adjust = i != pos.len() - 2;
            if horizontal {
                if adjust {
                    pos[i] = Self::near(&mut self.rows, pos[i], pos[i - 2], pos[i + 2]);
                }
                points.push((prev, pos[i]));
            } else {
                if adjust {
                    pos[i] = Self::near(&mut self.cols, pos[i], pos[i - 2], pos[i + 2]);
                }
                points.push((pos[i], prev));
            }
        }
        points.push(end);
        points
    }
}
