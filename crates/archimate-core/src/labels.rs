//! Label expressions as Archi renders them (`com.archimatetool.editor.ui.textrender`,
//! knowledge/archi-internals/labels.md): `${name}`, `${property:key}`, `${if:…:…}` and friends,
//! with prefixes such as `$model`, `$view`, `$parent`, `$source`, `$triggering:target`.
//!
//! An expression is the `labelExpression` feature of a diagram object, connection or folder
//! (a folder's expression labels the concepts and views below it in the model tree).

use std::collections::{HashMap, HashSet};

use fancy_regex::Regex;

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

/// Where everything is, for the prefixes.
pub struct Index<'a> {
    model: &'a Model,
    folder_of: HashMap<&'a str, &'a Folder>,
    elements: HashMap<&'a str, &'a Element>,
    relationships: HashMap<&'a str, &'a Relationship>,
    views: HashMap<&'a str, &'a Diagram>,
    folders: HashMap<&'a str, &'a Folder>,
    figures: HashMap<&'a str, &'a DiagramObject>,
    connections: HashMap<&'a str, &'a Connection>,
    /// Figure or connection -> its view.
    view_of: HashMap<&'a str, &'a Diagram>,
    /// Figure -> parent figure (top-level figures have none).
    parent_of: HashMap<&'a str, &'a DiagramObject>,
    /// Connection -> the figure it is stored under (its eContainer).
    owner_of: HashMap<&'a str, &'a DiagramObject>,
    /// Figure or connection id -> connections ending there, in model order.
    incoming: HashMap<&'a str, Vec<&'a Connection>>,
}

impl<'a> Index<'a> {
    pub fn new(model: &'a Model) -> Self {
        let mut ix = Index {
            model,
            folder_of: HashMap::new(),
            elements: HashMap::new(),
            relationships: HashMap::new(),
            views: HashMap::new(),
            folders: HashMap::new(),
            figures: HashMap::new(),
            connections: HashMap::new(),
            view_of: HashMap::new(),
            parent_of: HashMap::new(),
            owner_of: HashMap::new(),
            incoming: HashMap::new(),
        };
        fn objects<'a>(ix: &mut Index<'a>, d: &'a Diagram, list: &'a [DiagramObject], parent: Option<&'a DiagramObject>) {
            for o in list {
                ix.figures.insert(&o.common.id, o);
                ix.view_of.insert(&o.common.id, d);
                if let Some(p) = parent {
                    ix.parent_of.insert(&o.common.id, p);
                }
                for c in &o.source_connections {
                    ix.connections.insert(&c.common.id, c);
                    ix.view_of.insert(&c.common.id, d);
                    ix.owner_of.insert(&c.common.id, o);
                    ix.incoming.entry(&c.target).or_default().push(c);
                }
                objects(ix, d, &o.children, Some(o));
            }
        }
        fn folder<'a>(ix: &mut Index<'a>, f: &'a Folder) {
            ix.folders.insert(&f.common.id, f);
            for sub in &f.folders {
                ix.folder_of.insert(&sub.common.id, f);
                folder(ix, sub);
            }
            for item in &f.items {
                match item {
                    Item::Element(e) => {
                        ix.elements.insert(&e.common.id, e);
                        ix.folder_of.insert(&e.common.id, f);
                    }
                    Item::Relationship(r) => {
                        ix.relationships.insert(&r.common.id, r);
                        ix.folder_of.insert(&r.common.id, f);
                    }
                    Item::Diagram(d) => {
                        ix.views.insert(&d.common.id, d);
                        ix.folder_of.insert(&d.common.id, f);
                        objects(ix, d, &d.children, None);
                    }
                    Item::Other(_) => {}
                }
            }
        }
        for f in &model.folders {
            folder(&mut ix, f);
        }
        ix
    }

    /// The object with this id, as a renderer context.
    pub fn obj(&self, id: &str) -> Option<Obj<'a>> {
        if self.model.common.id == id {
            return Some(Obj::Model(self.model));
        }
        if let Some(f) = self.figures.get(id) {
            return Some(Obj::Figure(f));
        }
        if let Some(c) = self.connections.get(id) {
            return Some(Obj::Connection(c));
        }
        if let Some(e) = self.elements.get(id) {
            return Some(Obj::Element(e));
        }
        if let Some(r) = self.relationships.get(id) {
            return Some(Obj::Relationship(r));
        }
        if let Some(d) = self.views.get(id) {
            return Some(Obj::View(d));
        }
        self.folders.get(id).map(|f| Obj::Folder(f))
    }

    /// `getActualObject`: a figure or connection of a concept is that concept, a view reference the view.
    fn actual(&self, o: Obj<'a>) -> Obj<'a> {
        match o {
            Obj::Figure(f) => {
                if let Some(e) = f.archimate_element.as_deref().and_then(|id| self.elements.get(id)) {
                    return Obj::Element(e);
                }
                if f.kind == "DiagramModelReference" {
                    if let Some(d) = attr(&f.common, "model").and_then(|id| self.views.get(id)) {
                        return Obj::View(d);
                    }
                }
                o
            }
            Obj::Connection(c) => c.archimate_relationship.as_deref().and_then(|id| self.relationships.get(id)).map_or(o, |r| Obj::Relationship(r)),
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
    fn end(&self, id: &str) -> Option<Obj<'a>> {
        self.figures.get(id).map(|f| Obj::Figure(f)).or_else(|| self.connections.get(id).map(|c| Obj::Connection(c)))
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

    /// `AbstractTextRenderer.getObjectFromPrefix`.
    fn from_prefix(&self, object: Obj<'a>, prefix: Option<&str>) -> Option<Obj<'a>> {
        let actual = self.actual(object);
        let Some(prefix) = prefix else { return Some(actual) };
        let in_view = matches!(object, Obj::Figure(_) | Obj::Connection(_));
        match prefix {
            "model" => return Some(Obj::Model(self.model)),
            "view" if in_view => return self.view_of.get(Self::id(object)).map(|d| Obj::View(d)),
            "mfolder" => return self.folder_of.get(Self::id(actual)).map(|f| Obj::Folder(f)),
            "vfolder" if in_view => return self.view_of.get(Self::id(object)).and_then(|d| self.folder_of.get(d.common.id.as_str())).map(|f| Obj::Folder(f)),
            "parent" => {
                let parent = match object {
                    Obj::Figure(f) => self.parent_of.get(f.common.id.as_str()).map(|p| Obj::Figure(p)).or_else(|| self.view_of.get(f.common.id.as_str()).map(|d| Obj::View(d))),
                    Obj::Connection(c) => self.owner_of.get(c.common.id.as_str()).map(|o| Obj::Figure(o)),
                    Obj::Model(_) => None,
                    other => self.folder_of.get(Self::id(other)).map(|f| Obj::Folder(f)),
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
        if !in_view {
            return None;
        }
        let me = Self::id(object);
        if let Some(kind) = prefix.strip_suffix(":source") {
            for c in self.incoming.get(me).into_iter().flatten() {
                if self.class(self.actual(Obj::Connection(c))).to_lowercase().contains(kind) {
                    return self.end(&c.source).map(|e| self.actual(e));
                }
            }
            if let Obj::Element(_) | Obj::Relationship(_) = actual {
                let concept = Self::id(actual);
                for r in self.model.relationships() {
                    if r.target == concept && r.kind.to_lowercase().contains(kind) {
                        return self.concept(&r.source);
                    }
                }
            }
        } else if let Some(kind) = prefix.strip_suffix(":target") {
            let outgoing: Vec<&Connection> = match object {
                Obj::Figure(f) => f.source_connections.iter().collect(),
                Obj::Connection(c) => self.connections.values().filter(|x| x.source == c.common.id).copied().collect(),
                _ => Vec::new(),
            };
            for c in outgoing {
                if self.class(self.actual(Obj::Connection(c))).to_lowercase().contains(kind) {
                    return self.end(&c.target).map(|e| self.actual(e));
                }
            }
            if let Obj::Element(_) | Obj::Relationship(_) = actual {
                let concept = Self::id(actual);
                for r in self.model.relationships() {
                    if r.source == concept && r.kind.to_lowercase().contains(kind) {
                        return self.concept(&r.target);
                    }
                }
            }
        }
        None
    }

    fn concept(&self, id: &str) -> Option<Obj<'a>> {
        self.elements.get(id).map(|e| Obj::Element(e)).or_else(|| self.relationships.get(id).map(|r| Obj::Relationship(r)))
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
        let target = |c: &fancy_regex::Captures| ix.from_prefix(object, prefix(c).as_deref());
        // NameRenderer
        let text = Self::each(&self.name, text.to_string(), |c| Some(target(c).map(|o| common(o).name.clone().unwrap_or_default()).unwrap_or_default()))?;
        // DocumentationRenderer (Markdown shown as text)
        let text = Self::each(&self.documentation, text, |c| {
            let doc = match target(c) {
                Some(Obj::Model(m)) => m.purpose.clone().unwrap_or_default(),
                Some(o @ (Obj::Element(_) | Obj::Relationship(_) | Obj::View(_) | Obj::Folder(_) | Obj::Connection(_))) => common(o).documentation.clone().unwrap_or_default(),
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
            Some(target(c).and_then(props).and_then(|p| p.into_iter().find(|p| p.key.as_deref().unwrap_or("") == key)).and_then(|p| p.value).unwrap_or_default())
        })?;
        let all = |p: Vec<Property>, full: bool| p.iter().map(|p| if full { format!("{}: {}", p.key.as_deref().unwrap_or(""), p.value.as_deref().unwrap_or("")) } else { p.value.clone().unwrap_or_default() }).collect::<Vec<_>>().join("\n");
        let text = Self::each(&self.properties, text, |c| target(c).and_then(props).map(|p| all(p, true)))?;
        let text = Self::each(&self.properties_values, text, |c| target(c).and_then(props).map(|p| all(p, false)))?;
        let text = Self::each(&self.properties_filtered, text, |c| {
            let sep = c.get(2).map_or("", |m| m.as_str());
            let key = c.get(3).map_or("", |m| m.as_str());
            target(c).and_then(props).map(|p| p.iter().filter(|p| p.key.as_deref().unwrap_or("") == key).map(|p| p.value.clone().unwrap_or_default()).collect::<Vec<_>>().join(sep))
        })?;
        // TextContentRenderer (notes)
        let text = Self::each(&self.content, text, |c| {
            Some(match target(c) {
                Some(Obj::Figure(f)) if f.kind == "Note" => f.common.extra_children.iter().find(|n| n.name == "content").map(|n| n.text.clone()).unwrap_or_default(),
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
        let vp = match object {
            Obj::Figure(_) | Obj::Connection(_) => ix
                .view_of
                .get(Index::id(object))
                .map(|d| {
                    let id = d.viewpoint.as_deref().unwrap_or("");
                    crate::viewpoints::all().into_iter().find(|v| v.id == id).map_or("None", |v| v.name).to_string()
                })
                .unwrap_or_default(),
            _ => String::new(),
        };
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

/// Archi shows documentation through `MarkdownConverter.toText` (commonmark-java, separate
/// blocks). This covers the common inline and block syntax; plain text passes unchanged.
pub fn markdown_to_text(md: &str) -> String {
    if md.trim().is_empty() {
        return md.to_string();
    }
    static INLINE: std::sync::OnceLock<Vec<(Regex, &'static str)>> = std::sync::OnceLock::new();
    let rules = INLINE.get_or_init(|| {
        [
            // Links and images: the destination (Archi's custom link renderer).
            (r"!?\[([^\]]*)\]\(([^)\s]*)[^)]*\)", "$2"),
            (r"\*\*(.+?)\*\*", "$1"),
            (r"__(.+?)__", "$1"),
            (r"~~(.+?)~~", "$1"),
            (r"\+\+(.+?)\+\+", "$1"),
            (r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*", "$1"),
            (r"(?<![\w_])_(?!\s)(.+?)(?<!\s)_(?!\w)", "$1"),
            (r"`([^`]*)`", "$1"),
        ]
        .into_iter()
        .map(|(p, r)| (Regex::new(p).expect("markdown pattern"), r))
        .collect()
    });
    let inline = |s: &str| -> String {
        let mut t = s.to_string();
        for (re, rep) in rules {
            t = re.replace_all(&t, *rep).into_owned();
        }
        t
    };
    let mut blocks: Vec<String> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let flush = |para: &mut Vec<String>, blocks: &mut Vec<String>| {
        if !para.is_empty() {
            blocks.push(inline(&para.join("\n")));
            para.clear();
        }
    };
    for line in md.replace("\r\n", "\n").lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut para, &mut blocks);
        } else if let Some(h) = trimmed.strip_prefix('#').map(|h| h.trim_start_matches('#')).filter(|h| h.is_empty() || h.starts_with(' ')) {
            flush(&mut para, &mut blocks);
            blocks.push(inline(h.trim()));
        } else {
            para.push(trimmed.to_string());
        }
    }
    flush(&mut para, &mut blocks);
    blocks.join("\n")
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
    let mut folder = ix.folder_of.get(id).copied();
    let mut expr = None;
    while let Some(f) = folder {
        if let Some(e) = feature(&f.common, "labelExpression") {
            expr = Some(e);
            break;
        }
        folder = ix.folder_of.get(f.common.id.as_str()).copied();
    }
    let text = renderer.render(ix, ix.obj(id)?, expr?);
    // `StringUtils.normaliseNewLineCharacters`: every run of line breaks becomes one space.
    let mut normalised = String::with_capacity(text.len());
    let mut in_break = false;
    for ch in text.chars() {
        if ch == '\r' || ch == '\n' {
            if !in_break {
                normalised.push(' ');
            }
            in_break = true;
        } else {
            normalised.push(ch);
            in_break = false;
        }
    }
    let text = normalised;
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
