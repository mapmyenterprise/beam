//! Archi 5.10's legend (backlog 100; knowledge/archi-internals/legend.md): a note with the feature
//! `legend` that lists the concept types and specializations used on its view.
//!
//! - Options: `ILegendOptions` / `LegendOptions` (com.archimatetool.model), stored as the feature
//!   string `display=15,rows=15,offset=0,color=1,sort=1`.
//! - Contents and order: `LegendGraphics#update` (com.archimatetool.editor/diagram/figures/diagram).
//!   The drawing itself is in `web/src/legend.ts`.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::model::*;

/// The feature that makes a note a legend (`IDiagramModelNote.FEATURE_LEGEND`).
pub const FEATURE: &str = "legend";
/// `IDiagramModelNote.LEGEND_MODEL_NAME`: Archi's name of a new legend is "Legend".
pub const DEFAULT_SIZE: (i32, i32) = (210, 320);

const DISPLAY_ELEMENTS: i64 = 1;
const DISPLAY_RELATIONS: i64 = 1 << 1;
const DISPLAY_SPECIALIZATION_ELEMENTS: i64 = 1 << 2;
const DISPLAY_SPECIALIZATION_RELATIONS: i64 = 1 << 3;
const DISPLAY_DEFAULTS: i64 = 15;

/// `ILegendOptions`. Values are clamped as Archi's setters clamp them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LegendOptions {
    pub elements: bool,
    pub relations: bool,
    pub specialization_elements: bool,
    pub specialization_relations: bool,
    /// 1..=100, default 15.
    pub rows_per_column: i32,
    /// Extra width per column, -200..=200, default 0.
    pub width_offset: i32,
    /// 0 none, 1 core (default), 2 user: the fill behind each type icon.
    pub color_scheme: i32,
    /// 0 by name, 1 by category (default).
    pub sort_method: i32,
}

impl Default for LegendOptions {
    fn default() -> Self {
        LegendOptions {
            elements: true,
            relations: true,
            specialization_elements: true,
            specialization_relations: true,
            rows_per_column: 15,
            width_offset: 0,
            color_scheme: 1,
            sort_method: 1,
        }
    }
}

/// `FeatureOptions#parseInteger`: the first `prefix=` followed by an integer, else `default`.
fn parse_int(value: &str, prefix: &str, default: i64) -> i64 {
    let mut rest = value;
    while let Some(at) = rest.find(prefix) {
        let after = rest[at + prefix.len()..].trim_start();
        if let Some(after) = after.strip_prefix('=') {
            let after = after.trim_start();
            let digits: String = after.chars().enumerate().take_while(|(i, c)| c.is_ascii_digit() || (*i == 0 && *c == '-')).map(|(_, c)| c).collect();
            if let Ok(n) = digits.parse::<i64>() {
                return n;
            }
        }
        rest = &rest[at + prefix.len()..];
    }
    default
}

impl LegendOptions {
    /// `new LegendOptions(note)`: read the feature value; missing parts are the defaults.
    pub fn parse(value: &str) -> LegendOptions {
        let display = parse_int(value, "display", DISPLAY_DEFAULTS);
        LegendOptions {
            elements: display & DISPLAY_ELEMENTS != 0,
            relations: display & DISPLAY_RELATIONS != 0,
            specialization_elements: display & DISPLAY_SPECIALIZATION_ELEMENTS != 0,
            specialization_relations: display & DISPLAY_SPECIALIZATION_RELATIONS != 0,
            rows_per_column: parse_int(value, "rows", 15).clamp(1, 100) as i32,
            width_offset: parse_int(value, "offset", 0).clamp(-200, 200) as i32,
            color_scheme: parse_int(value, "color", 1).clamp(0, 2) as i32,
            sort_method: parse_int(value, "sort", 1).clamp(0, 1) as i32,
        }
    }

    /// `LegendOptions#toFeatureString`, after Archi's setters clamped the values.
    pub fn to_feature_string(&self) -> String {
        let display = [
            (self.elements, DISPLAY_ELEMENTS),
            (self.relations, DISPLAY_RELATIONS),
            (self.specialization_elements, DISPLAY_SPECIALIZATION_ELEMENTS),
            (self.specialization_relations, DISPLAY_SPECIALIZATION_RELATIONS),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .fold(0, |a, (_, bit)| a | bit);
        format!(
            "display={display},rows={},offset={},color={},sort={}",
            self.rows_per_column.clamp(1, 100),
            self.width_offset.clamp(-200, 200),
            self.color_scheme.clamp(0, 2),
            self.sort_method.clamp(0, 1)
        )
    }
}

/// The legend options of a diagram object, if it is a legend (a note with the feature).
pub fn options_of(o: &DiagramObject) -> Option<LegendOptions> {
    if o.kind != "Note" {
        return None;
    }
    o.common.extra_children.iter().find(|n| n.name == "feature" && n.attr("name") == Some(FEATURE)).map(|n| LegendOptions::parse(n.attr("value").unwrap_or("")))
}

/// One row of a legend.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LegendEntry {
    /// Concept type whose icon is drawn (a specialization's concept type).
    pub kind: String,
    /// Archi's default name of the type ("Business Actor", "Access relation") or the
    /// specialization's name.
    pub label: String,
    /// Specialization image (archive path), drawn instead of the type icon.
    pub image: Option<String>,
    /// A relationship type (or a relationship specialization).
    pub relationship: bool,
}

/// What a legend draws: its options and its rows, in Archi's order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RenderLegend {
    pub options: LegendOptions,
    pub entries: Vec<LegendEntry>,
}

/// Category for Archi's "sort by category" (`LegendGraphics#update`): strategy, business,
/// application, technology, physical, motivation, implementation & migration, the rest
/// (location, grouping, junction); relationships always last.
fn category(kind: &str, relationship: bool) -> u8 {
    if relationship {
        return 50;
    }
    if matches!(kind, "Equipment" | "Facility" | "DistributionNetwork" | "Material") {
        return 4;
    }
    match crate::catalog::element_type(kind).map(|t| t.folder) {
        Some("strategy") => 0,
        Some("business") => 1,
        Some("application") => 2,
        Some("technology") => 3,
        Some("motivation") => 5,
        Some("implementation_migration") => 6,
        _ => 10,
    }
}

/// `Collator.getInstance()` on these labels: letters before case, then the exact text.
fn collate(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

/// A concept as the legend counts it: its type, or its first (primary) specialization.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Shown {
    Type { kind: String, relationship: bool },
    Profile { id: String, relationship: bool },
}

/// The distinct types and primary specializations of every ArchiMate figure and connection on the
/// view (`note.getDiagramModel().eAllContents()`: nested ones and connections hidden by nesting
/// count too).
fn shown_on(model: &Model, diagram: &Diagram) -> BTreeSet<Shown> {
    let elements: HashMap<&str, &Element> = model.elements().map(|e| (e.common.id.as_str(), e)).collect();
    let relationships: HashMap<&str, &Relationship> = model.relationships().map(|r| (r.common.id.as_str(), r)).collect();
    let primary = |c: &Common| c.extra_attrs.iter().find(|(k, _)| k == "profiles").and_then(|(_, v)| v.split_whitespace().next().map(str::to_string));
    let mut out = BTreeSet::new();
    let mut add = |kind: &str, c: &Common, relationship: bool| {
        out.insert(match primary(c) {
            Some(id) => Shown::Profile { id, relationship },
            None => Shown::Type { kind: kind.to_string(), relationship },
        });
    };
    fn walk<'a>(objs: &'a [DiagramObject], f: &mut dyn FnMut(&'a DiagramObject)) {
        for o in objs {
            f(o);
            walk(&o.children, f);
        }
    }
    walk(&diagram.children, &mut |o| {
        if let Some(e) = o.archimate_element.as_deref().and_then(|id| elements.get(id)) {
            add(&e.kind, &e.common, false);
        }
        for c in &o.source_connections {
            if let Some(r) = c.archimate_relationship.as_deref().and_then(|id| relationships.get(id)) {
                add(&r.kind, &r.common, true);
            }
        }
    });
    out
}

/// The rows of a legend with these options on `diagram` (`LegendGraphics#update`).
pub fn entries(model: &Model, diagram: &Diagram, options: &LegendOptions) -> Vec<LegendEntry> {
    let profiles: HashMap<&str, &crate::xml::Node> =
        model.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| Some((n.attr("id")?, n))).collect();
    let mut rows: Vec<LegendEntry> = Vec::new();
    for s in shown_on(model, diagram) {
        let entry = match s {
            Shown::Type { kind, relationship } => {
                let shown = if relationship { options.relations } else { options.elements };
                shown.then(|| LegendEntry { label: crate::validator::default_name(&kind), kind, image: None, relationship })
            }
            Shown::Profile { id, relationship } => {
                let shown = if relationship { options.specialization_relations } else { options.specialization_elements };
                let p = profiles.get(id.as_str());
                shown.then(|| LegendEntry {
                    kind: p.and_then(|p| p.attr("conceptType")).unwrap_or_default().to_string(),
                    label: p.and_then(|p| p.attr("name")).unwrap_or_default().to_string(),
                    image: p.and_then(|p| p.attr("imagePath")).filter(|i| !i.is_empty()).map(str::to_string),
                    relationship,
                })
            }
        };
        // ClassInfo is a record: the same type (or specialization) and label once.
        if let Some(e) = entry.filter(|e| !rows.contains(e)) {
            rows.push(e);
        }
    }
    let by_name = options.sort_method == 0;
    rows.sort_by(|a, b| {
        let rank = |e: &LegendEntry| if e.relationship { 50 } else if by_name { 0 } else { category(&e.kind, false) };
        rank(a).cmp(&rank(b)).then_with(|| collate(&a.label, &b.label))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_read_and_write_like_archi() {
        let d = LegendOptions::default();
        assert_eq!(d.to_feature_string(), "display=15,rows=15,offset=0,color=1,sort=1");
        assert_eq!(LegendOptions::parse("display=15,rows=15,offset=0,color=1,sort=1"), d);
        // Missing parts are the defaults; out-of-range values are clamped.
        assert_eq!(LegendOptions::parse(""), d);
        let o = LegendOptions::parse("display=14,rows=500,offset=-999,color=7,sort=0");
        assert!(!o.elements && o.relations && o.specialization_elements && o.specialization_relations);
        assert_eq!((o.rows_per_column, o.width_offset, o.color_scheme, o.sort_method), (100, -200, 2, 0));
        assert_eq!(o.to_feature_string(), "display=14,rows=100,offset=-200,color=2,sort=0");
        assert_eq!(LegendOptions::parse("rows= 6 , offset=20").rows_per_column, 6);
        assert_eq!(LegendOptions::parse("rows= 6 , offset=20").width_offset, 20);
    }
}
