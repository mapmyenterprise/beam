//! Archi's Format Painter (story 90b): `FormatPainterInfo` keeps a copy of the source's appearance,
//! `FormatPainterTool.createCommand` pastes it onto one target as one undo step. Oracle:
//! `tests/build-fixture-format-painter.ajs` runs Archi's own `createCommand` on 14 pairs
//! (`tests/format_painter_oracle.rs`). See knowledge/archi-internals/canvas.md §7c.

use super::*;

/// The appearance the Format Painter picked up: a snapshot of the source figure or connection
/// (Archi keeps `component.getCopy()`), so it survives changes to the source and other views.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FormatSource {
    /// `element`, `note`, `group`, `reference`, `relationship` (an ArchiMate connection) or
    /// `connection` (a plain one).
    pub kind: String,
    /// Element type of an ArchiMate figure (its default fill colour).
    pub element: Option<String>,
    /// Its stored attributes and features, as in the file.
    pub attrs: Vec<(String, String)>,
    pub features: Vec<(String, String)>,
}

/// What a diagram component is to the Format Painter (`isPaintableObject`: no Junction, no image).
#[derive(Clone, Copy, PartialEq)]
enum Shape<'a> {
    Element(&'a str),
    Note,
    Group,
    Reference,
    Relationship,
    Connection,
}

impl<'a> Shape<'a> {
    fn of_kind(kind: &str, element: Option<&'a str>) -> Option<Self> {
        Some(match (kind, element) {
            ("DiagramObject", Some("Junction")) => return None,
            ("DiagramObject", Some(e)) => Shape::Element(e),
            ("Note", _) => Shape::Note,
            ("Group", _) => Shape::Group,
            ("DiagramModelReference", _) => Shape::Reference,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Shape::Element(_) => "element",
            Shape::Note => "note",
            Shape::Group => "group",
            Shape::Reference => "reference",
            Shape::Relationship => "relationship",
            Shape::Connection => "connection",
        }
    }

    fn from_name(name: &str, element: Option<&'a str>) -> Option<Self> {
        Some(match name {
            "element" => Shape::Element(element?),
            "note" => Shape::Note,
            "group" => Shape::Group,
            "reference" => Shape::Reference,
            "relationship" => Shape::Relationship,
            "connection" => Shape::Connection,
            _ => return None,
        })
    }

    fn is_object(self) -> bool {
        !matches!(self, Shape::Relationship | Shape::Connection)
    }

    /// `IIconic` and `ITextPosition` (connections have their own text position).
    fn is_iconic(self) -> bool {
        self.is_object()
    }

    /// `IGraphicalObjectUIProvider.hasIcon`: ArchiMate elements (not junctions) and view references.
    fn has_icon(self) -> bool {
        matches!(self, Shape::Element(_) | Shape::Reference)
    }

    /// The fill colour Archi draws when none is stored (`ColorFactory.getDefaultFillColor`, the
    /// inbuilt colours; knowledge/archi-internals/rendering.md §3.1).
    fn default_fill(self) -> &'static str {
        match self {
            Shape::Group => "#d2d7d7",
            Shape::Reference => "#dcebeb",
            Shape::Element(e) => crate::magic::GROUPS
                .iter()
                .find(|(_, kinds)| kinds.contains(&e))
                .map(|(group, _)| match *group {
                    "Strategy" => "#f5deaa",
                    "Business" => "#ffffb5",
                    "Application" => "#b5ffff",
                    "Technology" | "Physical" => "#c9e7b7",
                    "Motivation" => "#ccccff",
                    "Implementation & Migration" => "#ffe0e0",
                    _ if e == "Location" => "#edcfe2",
                    _ => "#ffffff",
                })
                .unwrap_or("#ffffff"),
            _ => "#ffffff",
        }
    }

    /// `getDefaultFeatureValue(FEATURE_LINE_STYLE)`: dashed for a Grouping, else solid.
    fn default_line_style(self) -> &'static str {
        if self == Shape::Element("Grouping") {
            "1"
        } else {
            "0"
        }
    }
}

/// EMF default of an appearance attribute (a value equal to it is not written).
fn attr_default(key: &str, connection: bool) -> Option<&'static str> {
    match key {
        "lineWidth" => Some("1"),
        "textAlignment" => Some("2"),
        "textPosition" if connection => Some("1"),
        "textPosition" | "borderType" | "type" => Some("0"),
        "alpha" => Some("255"),
        "imagePosition" => Some("2"),
        _ => None,
    }
}

fn get<'a>(list: &'a [(String, String)], key: &str) -> Option<&'a str> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// One paste: the source's snapshot onto the target's stored values.
struct Paste<'a> {
    id: &'a str,
    format: &'a FormatSource,
    target: &'a Common,
    source_conn: bool,
    target_conn: bool,
}

impl Paste<'_> {
    /// `EObjectFeatureCommand`: the source's value (its EMF default when unset) unless the target
    /// has it already; a value equal to the target's default is not stored.
    fn attr(&self, key: &str) -> Option<Op> {
        let value = get(&self.format.attrs, key).or(attr_default(key, self.source_conn));
        let default = attr_default(key, self.target_conn);
        let old = get(&self.target.extra_attrs, key).or(default);
        (value != old).then(|| Op::SetAttr {
            id: self.id.to_string(),
            key: key.to_string(),
            value: if value == default { None } else { value.map(str::to_string) },
        })
    }

    /// The source's feature value, or the feature's default.
    fn source_feature<'s>(&'s self, name: &str, default: &'s str) -> &'s str {
        get(&self.format.features, name).unwrap_or(default)
    }

    /// `FeatureCommand`: set unless the target has the value; removed when it is the default.
    fn feature(&self, name: &str, value: &str, default: &str) -> Option<Op> {
        let old = crate::labels::feature(self.target, name).unwrap_or(default);
        (value != old).then(|| Op::SetFeature { id: self.id.to_string(), name: name.to_string(), value: (value != default).then(|| value.to_string()) })
    }
}

impl Editor {
    /// The diagram component `id` as the Format Painter sees it, with its stored attributes.
    fn paintable(&self, id: &str) -> Option<(Shape<'_>, &Common)> {
        let at = self.indexed();
        if let Some((_, o)) = at.object(id) {
            let element = o.archimate_element.as_deref().and_then(|e| at.element(e)).map(|e| e.kind.as_str());
            return Shape::of_kind(&o.kind, element).map(|s| (s, &o.common));
        }
        let (_, _, c) = at.connection(id)?;
        Some((if c.archimate_relationship.is_some() { Shape::Relationship } else { Shape::Connection }, &c.common))
    }

    /// Pick up the appearance of a figure or connection (`FormatPainterInfo.updateWithSourceComponent`).
    /// `None` for what Archi does not paint: junctions, images, unknown objects.
    pub fn copy_format(&self, id: &str) -> Option<FormatSource> {
        let (shape, common) = self.paintable(id)?;
        let features = common
            .extra_children
            .iter()
            .filter(|n| n.name == "feature")
            .filter_map(|n| Some((n.attr("name")?.to_string(), n.attr("value")?.to_string())))
            .collect();
        Some(FormatSource {
            kind: shape.name().into(),
            element: match shape {
                Shape::Element(e) => Some(e.to_string()),
                _ => None,
            },
            attrs: common.extra_attrs.clone(),
            features,
        })
    }

    /// `FormatPainterTool.createCommand(target)`: what Archi copies from `format` onto the target,
    /// as one undo step "Format Painter". `Empty` when nothing changes or the target cannot be
    /// painted (a junction, an image).
    pub(crate) fn cmd_paste_format(&mut self, format: &FormatSource, target: &str) -> Result<(), EditError> {
        let source = Shape::from_name(&format.kind, format.element.as_deref()).ok_or_else(|| EditError::UnknownType { kind: format.kind.clone() })?;
        let (shape, common) = self.paintable(target).ok_or(EditError::Empty)?;
        let p = Paste { id: target, format, target: common, source_conn: !source.is_object(), target_conn: !shape.is_object() };
        let mut ops = Vec::new();

        ops.extend(p.attr("font"));
        ops.extend(p.attr("fontColor"));
        ops.extend(p.attr("lineColor"));
        ops.extend(p.attr("lineWidth"));
        if source == shape && matches!(shape, Shape::Note | Shape::Group) {
            ops.extend(p.attr("borderType"));
        }
        if source.is_iconic() && shape.is_iconic() {
            ops.extend(p.attr("textPosition"));
        }
        ops.extend(p.attr("textAlignment"));
        if source.is_object() && shape.is_object() {
            // Fill colour: the colours drawn are compared; the source's is written out in full.
            let fill = get(&format.attrs, "fillColor").unwrap_or(source.default_fill());
            if fill != get(&common.extra_attrs, "fillColor").unwrap_or(shape.default_fill()) {
                ops.push(Op::SetAttr { id: target.to_string(), key: "fillColor".into(), value: Some(fill.to_string()) });
            }
            ops.extend(p.attr("alpha"));
            ops.extend(p.feature("lineAlpha", p.source_feature("lineAlpha", "255"), "255"));
            let style = get(&format.features, "lineStyle").filter(|v| *v != "-1").unwrap_or(source.default_line_style());
            ops.extend(p.feature("lineStyle", style, shape.default_line_style()));
            ops.extend(p.feature("gradient", p.source_feature("gradient", "-1"), "-1"));
            ops.extend(p.feature("deriveElementLineColor", p.source_feature("deriveElementLineColor", "true"), "true"));
            if shape.has_icon() {
                ops.extend(p.feature("iconVisible", p.source_feature("iconVisible", "0"), "0"));
                if shape != Shape::Reference {
                    ops.extend(p.feature("iconColor", p.source_feature("iconColor", ""), ""));
                }
            }
        }
        if matches!(source, Shape::Element(_)) && matches!(shape, Shape::Element(_)) {
            ops.extend(p.feature("imageSource", p.source_feature("imageSource", "0"), "0"));
        }
        if p.source_conn && p.target_conn {
            ops.extend(p.attr("textPosition"));
            if shape == Shape::Connection {
                ops.extend(p.attr("type"));
            }
        }
        if source.is_iconic() && shape.is_iconic() {
            // The image travels only within the model that holds it (Archi copies the bytes).
            if get(&format.attrs, "imagePath").is_none_or(|path| self.model.images.contains_key(path)) {
                ops.extend(p.attr("imagePath"));
            }
            ops.extend(p.attr("imagePosition"));
        }
        // A legend takes no text or image settings and no border (`NoteUIProvider.unsupportedLegendFeatures`).
        if shape == Shape::Note && crate::labels::feature(common, "legend").is_some() {
            let unsupported = ["textAlignment", "textPosition", "borderType", "imagePath", "imagePosition"];
            ops.retain(|op| !matches!(op, Op::SetAttr { key, .. } if unsupported.contains(&key.as_str())));
        }
        if ops.is_empty() {
            return Err(EditError::Empty);
        }
        self.commit("Format Painter", ops)
    }
}
