//! Label expressions as Archi renders them (`com.archimatetool.editor.ui.textrender`,
//! knowledge/archi-internals/labels.md): `${name}`, `${property:key}`, `${if:…:…}` and friends,
//! with prefixes such as `$model`, `$view`, `$parent`, `$source`, `$triggering:target`.
//!
//! An expression is the `labelExpression` feature of a diagram object, connection or folder
//! (a folder's expression labels the concepts and views below it in the model tree).

use std::collections::HashSet;

use fancy_regex::Regex;

use crate::index::{Indexed, Kind, ModelIndex};
use crate::model::*;
use crate::xml::Node;

/// `ITextRenderer.allPrefixesGroup`.
const PREFIXES: &str = r"(mfolder|vfolder|model|view|source|target|parent|(?:connection:|triggering:|access:|specialization:|composition:|assignment:|aggregation:|realization:|serving:|influence:|flow:|association:)(?:source|target))?";

/// An object a renderer can read from (`IArchimateModelObject`).
#[derive(Clone, Copy)]
pub enum Obj<'a> {
    Model(&'a Model),
    Folder(&'a Folder),
    Element(&'a Element),
    Relationship(&'a Relationship),
    View(&'a Diagram),
    Figure(&'a DiagramObject),
    Connection(&'a Connection),
}

/// Where everything is, for the prefixes: the model with an id index, the caller's or its own.
pub struct Index<'a> {
    model: &'a Model,
    index: Ids<'a>,
}

enum Ids<'a> {
    Own(Box<ModelIndex>),
    Shared(&'a ModelIndex),
}

impl<'a> Index<'a> {
    /// Builds an id index of the whole model; with one at hand use [`Index::of`].
    pub fn new(model: &'a Model) -> Self {
        Index { model, index: Ids::Own(Box::new(ModelIndex::build(model))) }
    }

    /// On an index that is there already (the editor's): costs nothing.
    pub fn of(at: Indexed<'a>) -> Self {
        Index { model: at.model, index: Ids::Shared(at.index) }
    }

    fn at(&self) -> Indexed<'_> {
        let index = match &self.index {
            Ids::Own(ix) => ix,
            Ids::Shared(ix) => *ix,
        };
        Indexed { model: self.model, index }
    }

    /// The folder holding a folder, concept or view (a top-level folder has none).
    fn folder_of(&self, id: &str) -> Option<&Folder> {
        let at = self.at();
        matches!(at.kind(id)?, Kind::Folder | Kind::Element | Kind::Relationship | Kind::Diagram).then(|| at.folder(at.parent(id)?)).flatten()
    }

    /// The object with this id, as a renderer context.
    pub fn obj(&self, id: &str) -> Option<Obj<'_>> {
        let at = self.at();
        match at.kind(id)? {
            Kind::Model => Some(Obj::Model(self.model)),
            Kind::Object | Kind::Connection => self.end(id),
            Kind::Element | Kind::Relationship => self.concept(id),
            Kind::Diagram => at.diagram(id).map(Obj::View),
            Kind::Folder => at.folder(id).map(Obj::Folder),
            Kind::Other => None,
        }
    }

    /// `getActualObject`: a figure or connection of a concept is that concept, a view reference the view.
    fn actual<'s>(&'s self, o: Obj<'s>) -> Obj<'s> {
        let at = self.at();
        match o {
            Obj::Figure(f) => {
                if let Some(e) = f.archimate_element.as_deref().and_then(|id| at.element(id)) {
                    return Obj::Element(e);
                }
                if f.kind == "DiagramModelReference" {
                    if let Some(d) = attr(&f.common, "model").and_then(|id| at.diagram(id)) {
                        return Obj::View(d);
                    }
                }
                o
            }
            Obj::Connection(c) => c.archimate_relationship.as_deref().and_then(|id| at.relationship(id)).map_or(o, Obj::Relationship),
            _ => o,
        }
    }

    fn id(o: Obj<'_>) -> &str {
        match o {
            Obj::Model(m) => &m.common.id,
            Obj::Folder(f) => &f.common.id,
            Obj::Element(e) => &e.common.id,
            Obj::Relationship(r) => &r.common.id,
            Obj::View(d) => &d.common.id,
            Obj::Figure(f) => &f.common.id,
            Obj::Connection(c) => &c.common.id,
        }
    }

    /// A connection end (figure or connection) as an object.
    fn end(&self, id: &str) -> Option<Obj<'_>> {
        let at = self.at();
        at.object(id).map(|(_, f)| Obj::Figure(f)).or_else(|| at.connection(id).map(|(_, _, c)| Obj::Connection(c)))
    }

    /// The EClass name of an object (`eClass().getName()`).
    fn class(&self, o: Obj) -> String {
        match o {
            Obj::Model(_) => "ArchimateModel".into(),
            Obj::Folder(_) => "Folder".into(),
            Obj::Element(e) => e.kind.clone(),
            Obj::Relationship(r) => r.kind.clone(),
            Obj::View(_) => "ArchimateDiagramModel".into(),
            Obj::Figure(f) => match f.kind.as_str() {
                "Note" => "DiagramModelNote".into(),
                "Group" => "DiagramModelGroup".into(),
                "DiagramObject" => "DiagramModelArchimateObject".into(),
                k => k.into(),
            },
            Obj::Connection(c) => if c.archimate_relationship.is_some() { "DiagramModelArchimateConnection" } else { "DiagramModelConnection" }.into(),
        }
    }

    /// The view an object is drawn in. A view is a diagram component itself
    /// (`IDiagramModelComponent.getDiagramModel` returns the view), so `$view`, `$vfolder` and
    /// `${viewpoint}` work on it too.
    fn view_containing<'s>(&'s self, object: Obj<'s>) -> Option<&'s Diagram> {
        match object {
            Obj::View(d) => Some(d),
            Obj::Figure(_) | Obj::Connection(_) => self.at().diagram_of(Self::id(object)),
            _ => None,
        }
    }

    /// The connections on the view of figure or connection `id` that `keep` takes, in model order.
    fn connections_beside(&self, id: &str, keep: impl Fn(&Connection) -> bool) -> Vec<&Connection> {
        fn walk<'m>(list: &'m [DiagramObject], keep: &dyn Fn(&Connection) -> bool, out: &mut Vec<&'m Connection>) {
            for o in list {
                out.extend(o.source_connections.iter().filter(|c| keep(c)));
                walk(&o.children, keep, out);
            }
        }
        let mut out = Vec::new();
        if let Some(d) = self.at().diagram_of(id) {
            walk(&d.children, &keep, &mut out);
        }
        out
    }

    /// `AbstractTextRenderer.getObjectFromPrefix`.
    fn object_for_prefix<'s>(&'s self, object: Obj<'s>, prefix: Option<&str>) -> Option<Obj<'s>> {
        let at = self.at();
        let actual = self.actual(object);
        let Some(prefix) = prefix else { return Some(actual) };
        match prefix {
            "model" => return Some(Obj::Model(self.model)),
            "view" => return self.view_containing(object).map(Obj::View),
            "mfolder" => return self.folder_of(Self::id(actual)).map(Obj::Folder),
            "vfolder" => return self.view_containing(object).and_then(|d| self.folder_of(&d.common.id)).map(Obj::Folder),
            "parent" => {
                let parent = match object {
                    // The figure around it (a connection: the one it is stored under), else the view.
                    Obj::Figure(_) | Obj::Connection(_) => {
                        at.parent(Self::id(object)).and_then(|p| at.object(p).map(|(_, f)| Obj::Figure(f)).or_else(|| at.diagram(p).map(Obj::View)))
                    }
                    Obj::Model(_) => None,
                    other => self.folder_of(Self::id(other)).map(Obj::Folder),
                };
                return parent.map(|p| self.actual(p));
            }
            "source" | "target" => {
                if let Obj::Connection(c) = object {
                    let id = if prefix == "source" { &c.source } else { &c.target };
                    return self.end(id).map(|e| self.actual(e));
                }
                return None;
            }
            _ => {}
        }
        // `$<type>:source/target` needs a connectable diagram component (figure or connection).
        if !matches!(object, Obj::Figure(_) | Obj::Connection(_)) {
            return None;
        }
        let me = Self::id(object);
        let is_concept = matches!(actual, Obj::Element(_) | Obj::Relationship(_));
        let matching = |c: &Connection, kind: &str| self.class(self.actual(Obj::Connection(c))).to_lowercase().contains(kind);
        let related =
            |ids: Vec<&'s str>, kind: &str| ids.into_iter().filter_map(|id| at.relationship_ends(id)).find(|(k, _, _)| k.to_lowercase().contains(kind));
        if let Some(kind) = prefix.strip_suffix(":source") {
            if let Some(c) = self.connections_beside(me, |c| c.target == me).into_iter().find(|c| matching(c, kind)) {
                return self.end(&c.source).map(|e| self.actual(e));
            }
            if is_concept {
                let (_, source, _) = related(at.in_model_order(at.incoming(Self::id(actual))), kind)?;
                return self.concept(source);
            }
        } else if let Some(kind) = prefix.strip_suffix(":target") {
            if let Some(c) = self.connections_beside(me, |c| c.source == me).into_iter().find(|c| matching(c, kind)) {
                return self.end(&c.target).map(|e| self.actual(e));
            }
            if is_concept {
                let (_, _, target) = related(at.in_model_order(at.outgoing(Self::id(actual))), kind)?;
                return self.concept(target);
            }
        }
        None
    }

    fn concept(&self, id: &str) -> Option<Obj<'_>> {
        let at = self.at();
        at.element(id).map(Obj::Element).or_else(|| at.relationship(id).map(Obj::Relationship))
    }
}

fn attr<'c>(c: &'c Common, key: &str) -> Option<&'c str> {
    c.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// A feature (`<feature name=… value=…/>`) of an object.
pub fn feature<'c>(c: &'c Common, name: &str) -> Option<&'c str> {
    c.extra_children.iter().find(|n| n.name == "feature" && n.attr("name") == Some(name)).and_then(|n: &Node| n.attr("value"))
}

fn common<'a>(o: Obj<'a>) -> &'a Common {
    match o {
        Obj::Model(m) => &m.common,
        Obj::Folder(f) => &f.common,
        Obj::Element(e) => &e.common,
        Obj::Relationship(r) => &r.common,
        Obj::View(d) => &d.common,
        Obj::Figure(f) => &f.common,
        Obj::Connection(c) => &c.common,
    }
}

/// `ArchiLabelProvider.getDefaultName(eClass)` for `${type}`.
fn type_name(ix: &Index, o: Obj) -> String {
    match o {
        Obj::Model(_) => "ArchiMate Model".into(),
        Obj::Folder(_) => "Folder".into(),
        Obj::View(_) => "View".into(),
        Obj::Element(e) => crate::validator::default_name(&e.kind),
        Obj::Relationship(r) => crate::validator::default_name(&r.kind),
        Obj::Figure(f) => match f.kind.as_str() {
            "Note" => "Note".into(),
            "Group" => "Group".into(),
            "DiagramModelImage" => "Image".into(),
            "DiagramModelReference" => "View Reference".into(),
            _ => String::new(),
        },
        Obj::Connection(c) => {
            let _ = ix;
            if c.archimate_relationship.is_none() {
                "Connection".into()
            } else {
                String::new()
            }
        }
    }
}

const ERROR: &str = "*** Error in Label Expression ***";
const RECURSION: &str = "*** Recursion Error in Label Expression ***";

/// Archi's renderers, compiled once.
pub struct Renderer {
    name: Regex,
    documentation: Regex,
    kind: Regex,
    specialization: Regex,
    property: Regex,
    properties: Regex,
    properties_values: Regex,
    properties_filtered: Regex,
    content: Regex,
    if_then_else: Regex,
    if_then: Regex,
    nvl: Regex,
    wordwrap: Regex,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        let start = format!(r"\${PREFIXES}\{{");
        // Inside the lookahead the prefix group must not capture, or it shifts the group numbers
        // (Java names its groups instead).
        let not_start = format!(r"(?!\$(?:{})?\{{)", &PREFIXES[1..PREFIXES.len() - 2]);
        let key = format!("(?:{not_start}[^\\}}])+");
        let accepted = r"(?:[^:\}\\]|\\:|\\\\)";
        let plain = format!(r"(?:\\:|{not_start}{accepted})*");
        let r = |p: String| Regex::new(&p).expect("label pattern");
        Renderer {
            name: r(format!(r"\${PREFIXES}\{{name\}}")),
            documentation: r(format!(r"\${PREFIXES}\{{(?:documentation|doc)\}}")),
            kind: r(format!(r"\${PREFIXES}\{{type\}}")),
            specialization: r(format!(r"\${PREFIXES}\{{specialization\}}")),
            property: r(format!(r"{start}property:({key})\}}")),
            properties: r(format!(r"{start}properties\}}")),
            properties_values: r(format!(r"{start}propertiesvalues\}}")),
            properties_filtered: r(format!(r"{start}properties:([^:]*):({key})\}}")),
            content: r(r"\$(connection:(?:source|target))?\{content\}".into()),
            if_then_else: r(format!(r"\$\{{if:({plain}):({plain}):({plain})\}}")),
            if_then: r(format!(r"\$\{{if:({plain}):({plain})\}}")),
            nvl: r(format!(r"\$\{{nvl:({plain}):({plain})\}}")),
            wordwrap: r(format!(r"\$\{{wordwrap:([0-9]+):({key})\}}")),
        }
    }

    /// `TextRenderer.renderWithExpression`: the renderers in order, repeated until the text no
    /// longer changes (at most 10 distinct results), then `\:` and `\\` unescaped.
    pub fn render(&self, ix: &Index, object: Obj, expression: &str) -> String {
        if expression.is_empty() {
            return String::new();
        }
        let mut result = expression.replace("\\n", "\n");
        let mut seen = HashSet::new();
        loop {
            seen.insert(result.clone());
            if seen.len() == 10 {
                return RECURSION.into();
            }
            match self.pass(ix, object, &result) {
                Some(next) => result = next,
                None => return ERROR.into(),
            }
            if seen.contains(&result) {
                break;
            }
        }
        result.replace("\\:", ":").replace("\\\\", "\\")
    }

    /// For each match of `re` in the text as it was, replace every occurrence of the matched text
    /// in the current text (Java `Matcher.find` on the old string, `String.replace` on the new).
    fn each(re: &Regex, text: String, mut f: impl FnMut(&fancy_regex::Captures) -> Option<String>) -> Option<String> {
        let original = text.clone();
        let mut text = text;
        for caps in re.captures_iter(&original) {
            let caps = caps.ok()?;
            if let Some(rep) = f(&caps) {
                text = text.replace(caps.get(0)?.as_str(), &rep);
            }
        }
        Some(text)
    }

    fn pass(&self, ix: &Index, object: Obj, text: &str) -> Option<String> {
        let prefix = |c: &fancy_regex::Captures| c.get(1).map(|m| m.as_str().to_string());
        let target = |c: &fancy_regex::Captures| ix.object_for_prefix(object, prefix(c).as_deref());
        // NameRenderer
        let text = Self::each(&self.name, text.to_string(), |c| Some(target(c).map(|o| common(o).name.clone().unwrap_or_default()).unwrap_or_default()))?;
        // DocumentationRenderer (Markdown shown as text)
        let text = Self::each(&self.documentation, text, |c| {
            let doc = match target(c) {
                Some(Obj::Model(m)) => m.purpose.clone().unwrap_or_default(),
                Some(o @ (Obj::Element(_) | Obj::Relationship(_) | Obj::View(_) | Obj::Folder(_) | Obj::Connection(_))) => {
                    common(o).documentation.clone().unwrap_or_default()
                }
                Some(Obj::Figure(f)) if f.kind == "Group" || f.kind == "DiagramModelImage" => f.common.documentation.clone().unwrap_or_default(),
                _ => String::new(),
            };
            Some(markdown_to_text(&doc))
        })?;
        // TypeRenderer
        let text = Self::each(&self.kind, text, |c| Some(target(c).map(|o| type_name(ix, o)).unwrap_or_default()))?;
        // SpecializationRenderer: the primary (first) profile's name.
        let text = Self::each(&self.specialization, text, |c| {
            Some(match target(c) {
                Some(o @ (Obj::Element(_) | Obj::Relationship(_))) => attr(common(o), "profiles")
                    .and_then(|p| p.split_whitespace().next())
                    .and_then(|id| ix.model.common.extra_children.iter().find(|n| n.name == "profile" && n.attr("id") == Some(id)))
                    .and_then(|n| n.attr("name"))
                    .unwrap_or("")
                    .to_string(),
                _ => String::new(),
            })
        })?;
        // PropertiesRenderer
        let props = |o: Obj| -> Option<Vec<Property>> {
            match o {
                Obj::Figure(f) if f.kind == "DiagramObject" || f.kind == "DiagramModelReference" => None,
                o => Some(common(o).properties.clone()),
            }
        };
        let text = Self::each(&self.property, text, |c| {
            let key = c.get(2).map_or("", |m| m.as_str());
            Some(
                target(c).and_then(props).and_then(|p| p.into_iter().find(|p| p.key.as_deref().unwrap_or("") == key)).and_then(|p| p.value).unwrap_or_default(),
            )
        })?;
        let all = |p: Vec<Property>, full: bool| {
            p.iter()
                .map(|p| {
                    if full {
                        format!("{}: {}", p.key.as_deref().unwrap_or(""), p.value.as_deref().unwrap_or(""))
                    } else {
                        p.value.clone().unwrap_or_default()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let text = Self::each(&self.properties, text, |c| target(c).and_then(props).map(|p| all(p, true)))?;
        let text = Self::each(&self.properties_values, text, |c| target(c).and_then(props).map(|p| all(p, false)))?;
        let text = Self::each(&self.properties_filtered, text, |c| {
            let sep = c.get(2).map_or("", |m| m.as_str());
            let key = c.get(3).map_or("", |m| m.as_str());
            target(c)
                .and_then(props)
                .map(|p| p.iter().filter(|p| p.key.as_deref().unwrap_or("") == key).map(|p| p.value.clone().unwrap_or_default()).collect::<Vec<_>>().join(sep))
        })?;
        // TextContentRenderer (notes)
        let text = Self::each(&self.content, text, |c| {
            Some(match target(c) {
                Some(Obj::Figure(f)) if f.kind == "Note" => {
                    f.common.extra_children.iter().find(|n| n.name == "content").map(|n| n.text.clone()).unwrap_or_default()
                }
                _ => String::new(),
            })
        })?;
        // RelationshipRenderer: strength and access type of the object's own relationship.
        let mut text = text;
        if let Obj::Relationship(r) = ix.actual(object) {
            if r.kind == "InfluenceRelationship" {
                text = text.replace("${strength}", attr(&r.common, "strength").unwrap_or(""));
            } else if r.kind == "AccessRelationship" {
                let i: usize = attr(&r.common, "accessType").and_then(|v| v.parse().ok()).unwrap_or(0);
                text = text.replace("${accessType}", ["Write", "Read", "Access", "Read/Write"].get(i).copied().unwrap_or(""));
            }
        }
        // ViewpointRenderer
        let vp = ix
            .view_containing(object)
            .map(|d| {
                let id = d.viewpoint.as_deref().unwrap_or("");
                crate::viewpoints::all().into_iter().find(|v| v.id == id).map_or("None", |v| v.name).to_string()
            })
            .unwrap_or_default();
        let mut text = text.replace("${viewpoint}", &vp);
        // IfRenderer
        let blank = |s: &str| s.trim().is_empty();
        if text.contains("{if:") {
            text = Self::each(&self.if_then_else, text, |c| Some(if blank(&c[1]) { c[3].to_string() } else { c[2].to_string() }))?;
            text = Self::each(&self.if_then, text, |c| Some(if blank(&c[1]) { String::new() } else { c[2].to_string() }))?;
        }
        if text.contains("{nvl:") {
            text = Self::each(&self.nvl, text, |c| Some(if blank(&c[1]) { c[2].to_string() } else { c[1].to_string() }))?;
        }
        // WordWrapRenderer
        Self::each(&self.wordwrap, text, |c| Some(wrap(&c[2], c[1].parse().unwrap_or(999_999))))
    }
}

/// `WordWrapRenderer.wrap`.
fn wrap(s: &str, limit: usize) -> String {
    let mut out = String::new();
    for line in s.split_inclusive('\n') {
        out.push_str(&wrap_line(line, limit));
    }
    out
}

fn wrap_line(line: &str, limit: usize) -> String {
    let len = |s: &str| s.chars().count();
    if line.is_empty() || len(line) <= limit {
        return line.to_string();
    }
    let mut all = String::new();
    let mut current = String::new();
    for word in line.split_inclusive(' ') {
        if len(&current) + len(word) <= limit {
            current.push_str(word);
        } else if len(&current) + len(word.trim()) <= limit {
            current.push_str(word.trim());
        } else {
            if !current.is_empty() {
                all.push_str(&current);
                all.push('\n');
                current.clear();
            }
            current.push_str(word);
        }
    }
    all.push_str(&current);
    all
}

/// Archi shows documentation through `MarkdownConverter.toText` (see `crate::markdown`).
pub fn markdown_to_text(md: &str) -> String {
    crate::markdown::to_text(md)
}

/// Label of a figure as Archi draws it (`AbstractTextControlContainerFigure.setText`): the
/// expression if the figure has one, else `default` (its name, or a note's text).
pub fn figure_label(renderer: &Renderer, ix: &Index, figure: &DiagramObject, default: &str) -> String {
    match feature(&figure.common, "labelExpression") {
        Some(expr) => renderer.render(ix, Obj::Figure(figure), expr),
        None => default.to_string(),
    }
}

/// Label of a connection (`AbstractDiagramConnectionFigure.setText`): empty when the name is
/// hidden (feature `nameVisible` = false), else the expression or the trimmed name.
pub fn connection_label(renderer: &Renderer, ix: &Index, c: &Connection, name: &str) -> String {
    if feature(&c.common, "nameVisible") == Some("false") {
        return String::new();
    }
    match feature(&c.common, "labelExpression") {
        Some(expr) => renderer.render(ix, Obj::Connection(c), expr),
        None => name.trim().to_string(),
    }
}

/// The model tree's label for a concept or view whose folder (or an ancestor folder) has an
/// expression (`TreeModelViewer.getAncestorFolderRenderText`): newlines as spaces, at most 256
/// characters; `None` without an expression or when the result is empty.
pub fn tree_label(renderer: &Renderer, ix: &Index, id: &str) -> Option<String> {
    let mut folder = ix.folder_of(id);
    let mut expr = None;
    while let Some(f) = folder {
        if let Some(e) = feature(&f.common, "labelExpression") {
            expr = Some(e);
            break;
        }
        folder = ix.folder_of(&f.common.id);
    }
    let text = renderer.render(ix, ix.obj(id)?, expr?);
    let text = crate::tree::normalise(&text);
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(256).collect())
}

/// One renderer for the whole program (compiling the patterns is not free).
pub fn shared() -> &'static Renderer {
    static R: std::sync::OnceLock<Renderer> = std::sync::OnceLock::new();
    R.get_or_init(Renderer::new)
}
