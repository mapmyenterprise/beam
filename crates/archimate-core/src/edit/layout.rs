//! Layout commands on a view's figures (knowledge/archi-internals/canvas.md §6):
//! align and match size (GEF `AlignmentAction`, `MatchWidth/Height/SizeAction`), default size
//! (Archi `DefaultEditPartSizeAction`), z-order (Archi `ObjectPositionAction`) and, beyond Archi,
//! distribute with equal gaps (as drawing tools like draw.io do).
//!
//! `ids` are diagram object ids in **selection order**: the last one is GEF's primary selection,
//! the reference for align and match. (Archi skips locked objects in these commands, but only
//! Canvas-plugin objects are lockable; ArchiMate figures never are, so there is no lock here.)

use std::collections::HashMap;

use serde::Deserialize;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Match {
    Width,
    Height,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Order {
    BringToFront,
    BringForward,
    SendBackward,
    SendToBack,
}

/// A figure with where it sits: parent id (view or object) and index among the parent's children.
struct Placed {
    id: String,
    parent: String,
    index: usize,
    siblings: usize,
    bounds: Bounds,
    /// Bounds with `-1` sizes resolved, as the figure shows them.
    shown: Bounds,
    kind: String,
    element_kind: Option<String>,
    figure_type: u8,
}

fn attr<'a>(c: &'a Common, key: &str) -> Option<&'a str> {
    c.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn placed(at: Indexed, id: &str) -> Option<Placed> {
    let (d, o) = at.object(id)?;
    let parent = at.parent(id)?;
    let list = if parent == d.common.id { &d.children } else { &at.object(parent)?.1.children };
    let index = list.iter().position(|s| s.common.id == id)?;
    let bounds = o.bounds.unwrap_or_default();
    let (dw, dh) = DEFAULT_FIGURE_SIZE;
    let shown = Bounds { width: if bounds.width < 0 { dw } else { bounds.width }, height: if bounds.height < 0 { dh } else { bounds.height }, ..bounds };
    Some(Placed {
        id: id.to_string(),
        parent: parent.to_string(),
        index,
        siblings: list.len(),
        bounds,
        shown,
        kind: o.kind.clone(),
        element_kind: o.archimate_element.as_deref().and_then(|e| at.element(e)).map(|e| e.kind.clone()),
        figure_type: attr(&o.common, "type").and_then(|v| v.parse().ok()).unwrap_or(0),
    })
}

/// The figure's default size (Archi's `IGraphicalObjectUIProvider.getDefaultSize` per type, with
/// the default preferences 120 × 55): Functions and Principle are square (55 × 55) as the
/// ArchiMate shape (`getDefaultSizeForFigureType`).
pub fn default_figure_size(kind: &str, element_kind: Option<&str>, figure_type: u8) -> (i32, i32) {
    match (kind, element_kind) {
        ("DiagramModelGroup" | "Group", _) => (400, 140),
        ("DiagramModelNote" | "Note", _) => (185, 80),
        ("DiagramModelImage", _) => (200, 150),
        (_, Some(k)) if figure_type == 1 && (k.ends_with("Function") || k == "Principle") => (55, 55),
        (_, Some(k)) => catalog::default_size(k),
        _ => DEFAULT_FIGURE_SIZE,
    }
}

/// Draw2d `PrecisionRectangle.updateInts`: `floor(d + 1e-9)`.
fn to_int(d: f64) -> i32 {
    (d + 0.000000001).floor() as i32
}

impl Editor {
    /// The diagram object shows a Junction (Archi: `LeafEditPart` with a `NonResizableEditPolicy`).
    pub(crate) fn is_junction_figure(&self, id: &str) -> bool {
        let at = self.indexed();
        at.object(id).and_then(|(_, o)| o.archimate_element.as_deref()).and_then(|e| at.element(e)).is_some_and(|e| e.kind == "Junction")
    }

    fn placed_all(&self, ids: &[String]) -> Result<Vec<Placed>, EditError> {
        ids.iter().map(|id| placed(self.indexed(), id).ok_or_else(|| EditError::NotFound { id: id.clone() })).collect()
    }

    /// Drop figures nested in another selected figure (GEF `getSelectionWithoutDependants`).
    fn without_dependants(&self, ids: &[String]) -> Vec<String> {
        let chosen: HashSet<&String> = ids.iter().collect();
        ids.iter()
            .filter(|id| {
                let mut p = placed(self.indexed(), id).map(|p| p.parent);
                while let Some(parent) = p {
                    if chosen.contains(&parent) {
                        return false;
                    }
                    p = placed(self.indexed(), &parent).map(|p| p.parent);
                }
                true
            })
            .cloned()
            .collect()
    }

    fn bounds_ops(changes: Vec<(String, Bounds)>) -> Vec<Op> {
        changes.into_iter().map(|(id, b)| Op::SetBounds { id, bounds: Some(b) }).collect()
    }

    /// GEF `AlignmentAction`: at least two figures with the same parent, the last one (primary)
    /// is the reference. Label as Archi's menu: "Align Left", "Align Center", …
    pub(crate) fn cmd_align(&mut self, ids: &[String], align: Align) -> Result<(), EditError> {
        let primary = ids.last().ok_or(EditError::Empty)?.clone();
        let ids = self.without_dependants(ids);
        if ids.len() < 2 || !ids.contains(&primary) {
            return Err(EditError::Empty);
        }
        let parts = self.placed_all(&ids)?;
        if parts.iter().any(|p| p.parent != parts[0].parent) {
            return Err(EditError::Empty);
        }
        let r = parts.iter().find(|p| p.id == primary).unwrap().shown;
        let (rx, ry, rw, rh) = (r.x as f64, r.y as f64, r.width as f64, r.height as f64);
        let changes: Vec<(String, Bounds)> = parts
            .iter()
            .filter_map(|p| {
                let s = p.shown;
                let (w, h) = (s.width as f64, s.height as f64);
                let mut b = p.bounds;
                match align {
                    Align::Left => b.x = r.x,
                    Align::Right => b.x = to_int(rx + rw - w),
                    Align::Center => b.x = to_int(rx + rw / 2.0 - w / 2.0),
                    Align::Top => b.y = r.y,
                    Align::Bottom => b.y = to_int(ry + rh - h),
                    Align::Middle => b.y = to_int(ry + rh / 2.0 - h / 2.0),
                }
                (b != p.bounds).then(|| (p.id.clone(), b))
            })
            .collect();
        let label = match align {
            Align::Left => "Align Left",
            Align::Center => "Align Center",
            Align::Right => "Align Right",
            Align::Top => "Align Top",
            Align::Middle => "Align Middle",
            Align::Bottom => "Align Bottom",
        };
        self.commit(label, Self::bounds_ops(changes))
    }

    /// GEF `MatchWidth/Height/SizeAction`: every other figure takes the primary's width and/or
    /// height; the location stays. Parents may differ.
    pub(crate) fn cmd_match_size(&mut self, ids: &[String], what: Match) -> Result<(), EditError> {
        let primary = ids.last().ok_or(EditError::Empty)?;
        let parts = self.placed_all(ids)?;
        let r = parts.last().unwrap().shown;
        let changes: Vec<(String, Bounds)> = parts
            .iter()
            .filter(|p| &p.id != primary)
            // A junction is not resizable (`LeafEditPart` → `NonResizableEditPolicy` gives no
            // command for GEF's REQ_RESIZE), so match size leaves it alone; it can still be the
            // reference.
            .filter(|p| !self.is_junction_figure(&p.id))
            .filter_map(|p| {
                let mut b = p.shown;
                if what != Match::Height {
                    b.width = r.width;
                }
                if what != Match::Width {
                    b.height = r.height;
                }
                (b != p.shown).then(|| (p.id.clone(), b))
            })
            .collect();
        let label = match what {
            Match::Width => "Match Width",
            Match::Height => "Match Height",
            Match::Size => "Match Size",
        };
        self.commit(label, Self::bounds_ops(changes))
    }

    /// Beyond Archi: at least three figures with the same parent get equal gaps between them,
    /// along x (`horizontal`) or y. The outermost two stay; the others keep their order (by left /
    /// top edge, then selection order) and the other coordinate.
    pub(crate) fn cmd_distribute(&mut self, ids: &[String], horizontal: bool) -> Result<(), EditError> {
        let ids = self.without_dependants(ids);
        let mut parts = self.placed_all(&ids)?;
        if parts.len() < 3 || parts.iter().any(|p| p.parent != parts[0].parent) {
            return Err(EditError::Empty);
        }
        let pos = |b: &Bounds| if horizontal { (b.x, b.width) } else { (b.y, b.height) };
        parts.sort_by_key(|p| pos(&p.shown).0);
        let (start, _) = pos(&parts[0].shown);
        let (last_at, last_len) = pos(&parts[parts.len() - 1].shown);
        let used: i32 = parts.iter().map(|p| pos(&p.shown).1).sum();
        let gap = ((last_at + last_len - start) - used) as f64 / (parts.len() - 1) as f64;
        let mut at = start as f64;
        let mut changes = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            let (cur, len) = pos(&p.shown);
            let target = if i == parts.len() - 1 { last_at } else { at.round() as i32 };
            if target != cur {
                let mut b = p.bounds;
                if horizontal {
                    b.x = target;
                } else {
                    b.y = target;
                }
                changes.push((p.id.clone(), b));
            }
            at += len as f64 + gap;
        }
        self.commit(if horizontal { "Distribute Horizontally" } else { "Distribute Vertically" }, Self::bounds_ops(changes))
    }

    /// Archi `DefaultEditPartSizeAction` ("Default Size"): the figure's default size, written
    /// explicitly; figures already that size are skipped.
    pub(crate) fn cmd_default_size(&mut self, ids: &[String]) -> Result<(), EditError> {
        let parts = self.placed_all(ids)?;
        let changes: Vec<(String, Bounds)> = parts
            .iter()
            .filter_map(|p| {
                // A legend's own default (the UI, which can measure text, fits it to its rows).
                let legend = self.indexed().object(&p.id).is_some_and(|(_, o)| crate::legend::options_of(o).is_some());
                let (w, h) = if legend { crate::legend::DEFAULT_SIZE } else { default_figure_size(&p.kind, p.element_kind.as_deref(), p.figure_type) };
                (p.bounds.width != w || p.bounds.height != h).then(|| (p.id.clone(), Bounds { width: w, height: h, ..p.bounds }))
            })
            .collect();
        self.commit("Default Size", Self::bounds_ops(changes))
    }

    /// Archi `ResetAspectRatioAction` ("Reset Image Aspect Ratio"): an image object with an image,
    /// or a figure whose image fills it (`imagePosition` 9), gets the image's aspect ratio. The
    /// longer side stays; the other follows, in Java `float` arithmetic truncated to `int`. Sizes
    /// within 0.01 of the ratio, default sizes (`-1`) and images the model does not hold are skipped.
    pub(crate) fn cmd_reset_aspect_ratio(&mut self, ids: &[String]) -> Result<(), EditError> {
        let at = self.indexed();
        let mut changes = Vec::new();
        for id in ids {
            let (_, o) = at.object(id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let element = o.archimate_element.as_deref().and_then(|e| at.element(e));
            let fills = o.kind != "DiagramModelImage" && o.common.extra_attrs.iter().any(|(k, v)| k == "imagePosition" && v == "9");
            if o.kind != "DiagramModelImage" && !fills {
                continue;
            }
            let Some((iw, ih)) = crate::view::figure_image(at.model, o, element).and_then(|p| at.model.images.get(&p)).and_then(|b| crate::view::image_size(b))
            else {
                continue;
            };
            let Some(b) = o.bounds.filter(|b| b.width >= 1 && b.height >= 1) else { continue };
            if iw == 0 || ih == 0 {
                continue;
            }
            let current = b.height as f32 / b.width as f32;
            let other = ih as f32 / iw as f32;
            if (other - current).abs() > 0.01 {
                let (mut w, mut h) = (b.width, b.height);
                if w < h {
                    w = (h as f32 / other) as i32;
                } else {
                    h = (w as f32 * other) as i32;
                }
                changes.push((id.clone(), Bounds { width: w, height: h, ..b }));
            }
        }
        self.commit("Reset Image Aspect Ratio", Self::bounds_ops(changes))
    }

    /// Archi `ObjectPositionAction`: one move per figure in selection order. Whether a figure can
    /// move is decided on the positions before the command (as Archi builds its commands first);
    /// each move then uses the list as the previous moves left it.
    pub(crate) fn cmd_reorder(&mut self, ids: &[String], order: Order) -> Result<(), EditError> {
        let parts = self.placed_all(ids)?;
        let movable: Vec<&Placed> = parts
            .iter()
            .filter(|p| match order {
                Order::BringToFront | Order::BringForward => p.index + 1 < p.siblings,
                Order::SendToBack | Order::SendBackward => p.index > 0,
            })
            .collect();
        // Simulate each parent's child order to compute the indexes the ops will use.
        let mut lists: HashMap<String, Vec<String>> = HashMap::new();
        let mut ops = Vec::new();
        for p in movable {
            let list = lists.entry(p.parent.clone()).or_insert_with(|| self.child_ids(&p.parent));
            let old = list.iter().position(|id| *id == p.id).unwrap();
            let new = match order {
                Order::BringToFront => list.len() - 1,
                Order::BringForward => old + 1,
                Order::SendToBack => 0,
                Order::SendBackward => old - 1,
            };
            let id = list.remove(old);
            list.insert(new, id);
            ops.push(Op::MoveObject { id: p.id.clone(), parent: p.parent.clone(), index: Some(new) });
        }
        let label = match order {
            Order::BringToFront => "Bring To Front",
            Order::BringForward => "Bring Forward",
            Order::SendBackward => "Send Backward",
            Order::SendToBack => "Send To Back",
        };
        self.commit(label, ops)
    }

    /// Ids of a view's or object's children, in order.
    fn child_ids(&self, parent: &str) -> Vec<String> {
        let at = self.indexed();
        if let Some(d) = at.diagram(parent) {
            return d.children.iter().map(|o| o.common.id.clone()).collect();
        }
        at.object(parent).map(|(_, o)| o.children.iter().map(|c| c.common.id.clone()).collect()).unwrap_or_default()
    }
}
