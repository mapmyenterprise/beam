//! Archi's model Validator (`com.archimatetool.hammer`, knowledge/archi-internals/validator.md):
//! eight checkers with Archi's texts, grouped as errors, warnings and advice, in Archi's order.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::model::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Advice,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValidationIssue {
    pub severity: Severity,
    /// The checker's title, e.g. "Unused Element".
    pub name: String,
    /// One line, e.g. "'Customer' is not used in a View".
    pub description: String,
    /// Archi's HTML explanation.
    pub explanation: String,
    /// The object the issue is about: a concept, a view, or a diagram object.
    pub object: String,
    /// `ArchiLabelProvider.getLabel(object)` (the "Object" column).
    pub object_label: String,
}

/// `ArchiLabelProvider.getDefaultName(eClass)`: "Business Actor", "Course of Action",
/// "Assignment relation", "View".
pub fn default_name(kind: &str) -> String {
    if kind == "CourseOfAction" {
        return "Course of Action".into();
    }
    if let Some(base) = kind.strip_suffix("Relationship") {
        return format!("{base} relation");
    }
    if kind == "view" || kind == "ArchimateDiagramModel" {
        return "View".into();
    }
    // Words of the type name: "BusinessActor" -> "Business Actor".
    let mut out = String::new();
    for (i, c) in kind.chars().enumerate() {
        if i > 0 && c.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// `ArchiLabelProvider.getLabel`: the name, or the default name when it is blank.
fn label(name: &Option<String>, kind: &str) -> String {
    match name.as_deref() {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => default_name(kind),
    }
}

/// `MessageFormat`/`NLS.bind` in one pass: `''` is a quote, `{n}` an argument (arguments are not
/// scanned again).
fn bind(pattern: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("''") {
            out.push('\'');
            rest = &rest[2..];
        } else if let Some(arg) = rest.strip_prefix('{').and_then(|r| r.split_once('}')).and_then(|(n, _)| n.parse::<usize>().ok().map(|i| (i, n.len()))) {
            out.push_str(args.get(arg.0).copied().unwrap_or(""));
            rest = &rest[arg.1 + 2..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// `bind` for Archi's HTML explanations: model text is escaped, so a name cannot inject markup.
fn bind_html(pattern: &str, args: &[&str]) -> String {
    let escaped: Vec<String> = args.iter().map(|a| a.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")).collect();
    bind(pattern, &escaped.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Concepts and views in `eAllContents` order: in a folder, its sub folders (with everything in
/// them) come before its own elements (`FolderContainer.folders` precedes `Folder.elements`).
fn contents(model: &Model) -> (Vec<&Element>, Vec<&Relationship>, Vec<&Diagram>) {
    fn walk<'a>(f: &'a Folder, e: &mut Vec<&'a Element>, r: &mut Vec<&'a Relationship>, d: &mut Vec<&'a Diagram>) {
        for sub in &f.folders {
            walk(sub, e, r, d);
        }
        for item in &f.items {
            match item {
                Item::Element(x) => e.push(x),
                Item::Relationship(x) => r.push(x),
                Item::Diagram(x) => d.push(x),
                Item::Other(_) => {}
            }
        }
    }
    let (mut e, mut r, mut d) = (Vec::new(), Vec::new(), Vec::new());
    for f in &model.folders {
        walk(f, &mut e, &mut r, &mut d);
    }
    (e, r, d)
}

/// Every diagram object of a view in `eAllContents` (pre-)order.
fn preorder<'a>(list: &'a [DiagramObject], out: &mut Vec<&'a DiagramObject>) {
    for o in list {
        out.push(o);
        preorder(&o.children, out);
    }
}

fn walk_objects<'a>(list: &'a [DiagramObject], f: &mut dyn FnMut(&'a DiagramObject)) {
    for o in list {
        f(o);
        walk_objects(&o.children, f);
    }
}

fn shows(d: &Diagram, out: &mut HashSet<String>) {
    walk_objects(&d.children, &mut |o| {
        if let Some(e) = &o.archimate_element {
            out.insert(e.clone());
        }
        for c in &o.source_connections {
            if let Some(r) = &c.archimate_relationship {
                out.insert(r.clone());
            }
        }
    });
}

/// Archi's `Validator.validate()` with all checkers on (the default preferences).
pub fn validate(model: &Model) -> Vec<ValidationIssue> {
    let (elements, relationships, views) = contents(model);
    let kind_of: HashMap<&str, &str> =
        elements.iter().map(|e| (e.common.id.as_str(), e.kind.as_str())).chain(relationships.iter().map(|r| (r.common.id.as_str(), r.kind.as_str()))).collect();
    let concept_label = |id: &str| -> String {
        if let Some(e) = model.element(id) {
            return label(&e.common.name, &e.kind);
        }
        relationships.iter().find(|r| r.common.id == id).map(|r| label(&r.common.name, &r.kind)).unwrap_or_default()
    };
    let mut used = HashSet::new();
    for d in &views {
        shows(d, &mut used);
    }
    let object_label = |id: &str| -> String {
        if let Some(d) = views.iter().find(|d| d.common.id == id) {
            return label(&d.common.name, "view");
        }
        // A diagram object is labelled with its element (Archi adapts it to the concept).
        let mut element = None;
        for d in &views {
            walk_objects(&d.children, &mut |o| {
                if o.common.id == id {
                    element = o.archimate_element.clone();
                }
            });
        }
        concept_label(element.as_deref().unwrap_or(id))
    };
    let issue = |severity, name: &str, description: String, explanation: String, object: &str| ValidationIssue {
        severity,
        name: name.into(),
        description,
        explanation,
        object: object.into(),
        object_label: object_label(object),
    };
    let (mut errors, mut warnings, mut advice) = (Vec::new(), Vec::new(), Vec::new());

    // InvalidRelationsChecker (ArchimateModelUtils.isValidRelationship, junction rules included).
    let invalid: HashSet<String> = crate::rules::validate(model).into_iter().map(|i| i.relationship_id).collect();
    for r in &relationships {
        if invalid.contains(&r.common.id) {
            let class = default_name(&r.kind);
            let sk = kind_of.get(r.source.as_str()).copied().unwrap_or("");
            let tk = kind_of.get(r.target.as_str()).copied().unwrap_or("");
            errors.push(issue(
                Severity::Error,
                "Illegal relation",
                bind("{0} is not allowed between ''{1}'' and ''{2}''", &[&class, &concept_label(&r.source), &concept_label(&r.target)]),
                bind_html("<p>The <b>{0}</b> type is not allowed between the <b>{1}</b> and <b>{2}</b> concepts.</p><p>Delete this relation and use a vaild relation instead.</p>", &[&class, &default_name(sk), &default_name(tk)]),
                &r.common.id,
            ));
        }
    }
    // UnusedElementsChecker, UnusedRelationsChecker.
    for e in &elements {
        if !used.contains(&e.common.id) {
            let n = label(&e.common.name, &e.kind);
            warnings.push(issue(Severity::Warning, "Unused Element", bind("''{0}'' is not used in a View", &[&n]), bind_html("<p>The element, ''<b>{0}</b>'', is not used in a View.</p><p>It may be redundant in which case you should consider deleting it from the Models Tree.</p>", &[&n]), &e.common.id));
        }
    }
    for r in &relationships {
        if !used.contains(&r.common.id) {
            let n = label(&r.common.name, &r.kind);
            warnings.push(issue(Severity::Warning, "Unused Relation", bind("''{0}'' is not used in a View", &[&n]), bind_html("<p>The relation, ''<b>{0}</b>'', is not used in a View.</p><p>It may be redundant in which case you should consider deleting it from the Models Tree.</p>", &[&n]), &r.common.id));
        }
    }
    // EmptyViewsChecker.
    for d in &views {
        if d.children.is_empty() {
            let n = label(&d.common.name, "view");
            advice.push(issue(Severity::Advice, "Empty View", bind("''{0}'' is empty", &[&n]), bind_html("<p>The ArchiMate View ''<b>{0}</b>'' does not contain any elements or relationships.</p><p>If the View does not serve any purpose consider deleting it.</p>", &[&n]), &d.common.id));
        }
    }
    // ViewpointChecker: elements on views whose viewpoint does not allow them.
    for d in &views {
        let vp_id = d.viewpoint.as_deref().unwrap_or("");
        let vp_name = crate::viewpoints::all().into_iter().find(|v| v.id == vp_id).map_or("None", |v| v.name);
        walk_objects(&d.children, &mut |o| {
            let Some(kind) = o.archimate_element.as_deref().and_then(|e| kind_of.get(e)) else { return };
            if !crate::viewpoints::is_allowed(vp_id, kind) {
                let n = label(&model.element(o.archimate_element.as_deref().unwrap()).and_then(|e| e.common.name.clone()), kind);
                warnings.push(issue(
                    Severity::Warning,
                    "Concept in Viewpoint",
                    bind("''{0}'' does not belong in ''{1}'' ({2} Viewpoint)", &[&n, d.common.name.as_deref().unwrap_or(""), vp_name]),
                    bind_html("<p>The <b>{0}</b> concept does not belong in the <b>{1}</b> Viewpoint.</p><p>Either change the Viewpoint or remove the {2} from the View.</p>", &[&default_name(kind), vp_name, "element"]),
                    &o.common.id,
                ));
            }
        });
    }
    // NestedElementsChecker.
    for d in &views {
        let mut order = Vec::new();
        preorder(&d.children, &mut order);
        // Archi visits each element figure in order, then its direct children.
        for p in order.iter().filter(|o| o.archimate_element.is_some()) {
            for c in &p.children {
                let (Some(pe), Some(ce)) = (p.archimate_element.as_deref(), c.archimate_element.as_deref()) else { continue };
                if nested_without_valid_relation(model, d, p, c, pe, ce) {
                    advice.push(issue(
                    Severity::Advice,
                    "Visual Nesting",
                    bind("''{0}'' is nested inside of ''{1}'' but there is a non-nesting relationship between them or no relationship.", &[model.element(ce).and_then(|e| e.common.name.as_deref()).unwrap_or(""), model.element(pe).and_then(|e| e.common.name.as_deref()).unwrap_or("")]),
                    "<p>An element in a View is nested inside of another element. However, this is only visual as the two elements may not have a semantic relationship in the model or there may be no relationship present.</p><p>The relationship between the elements should be either Composition, Aggregation, Assignment, Access, Realization, or Specialization.</p>".into(),
                    &c.common.id,
                ));
                }
            }
        }
    }
    // DuplicateElementChecker: same type and same name (blank names count), Junctions excepted.
    let mut dupes: Vec<&Element> = Vec::new();
    for (i, a) in elements.iter().enumerate() {
        for b in &elements[i + 1..] {
            if a.kind == "Junction" && b.kind == "Junction" {
                continue;
            }
            if a.kind == b.kind && a.common.name.as_deref().unwrap_or("") == b.common.name.as_deref().unwrap_or("") {
                for x in [*a, *b] {
                    if !dupes.iter().any(|d| d.common.id == x.common.id) {
                        dupes.push(x);
                    }
                }
            }
        }
    }
    for e in dupes {
        warnings.push(issue(Severity::Warning, "Possible duplicate", bind("The name ''{0}'' is used more than once for the type ''{1}''.", &[e.common.name.as_deref().unwrap_or(""), &default_name(&e.kind)]), "<p>Although duplicate names for the same type of element are permitted, this may indicate that an element is a duplicate. Provide a unique name for the element or delete the duplicate..</p>".into(), &e.common.id));
    }
    // JunctionsChecker: all relationships of a Junction must have one type.
    for e in &elements {
        if e.kind != "Junction" {
            continue;
        }
        let kinds: Vec<&str> = relationships_for(model, &e.common.id).iter().map(|r| r.kind.as_str()).collect();
        if kinds.windows(2).any(|w| w[0] != w[1]) {
            let n = label(&e.common.name, &e.kind);
            errors.push(issue(
                Severity::Error,
                "Junction relationships",
                bind("''{0}'' has different relationship types", &[&n]),
                bind_html(
                    "<p>The Junction ''<b>{0}</b>'' has different relationship types. Incoming and outgoing relationships should all be of the same type.</p>",
                    &[&n],
                ),
                &e.common.id,
            ));
        }
    }

    errors.into_iter().chain(warnings).chain(advice).collect()
}

/// `ArchimateModelUtils.getAllRelationshipsForConcept`: where it is the source, then the target.
fn relationships_for<'a>(model: &'a Model, id: &str) -> Vec<&'a Relationship> {
    let mut v: Vec<&Relationship> = model.relationships().filter(|r| r.source == id).collect();
    v.extend(model.relationships().filter(|r| r.target == id));
    v
}

const NESTING: &[&str] = &[
    "CompositionRelationship",
    "SpecializationRelationship",
    "AggregationRelationship",
    "AssignmentRelationship",
    "RealizationRelationship",
    "AccessRelationship",
];

/// `NestedElementsChecker.isNestedWithoutValidRelation`.
fn nested_without_valid_relation(model: &Model, d: &Diagram, parent: &DiagramObject, child: &DiagramObject, pe: &str, ce: &str) -> bool {
    if model.element(ce).is_some_and(|e| e.kind == "Junction") {
        return false;
    }
    let rel = |id: &str| model.relationships().find(|r| r.common.id == id);
    // Connections drawn between parent and child (parent's source and target connections).
    let mut drawn: Vec<&Connection> = parent.source_connections.iter().filter(|c| c.target == child.common.id).collect();
    walk_objects(&d.children, &mut |o| {
        for c in &o.source_connections {
            if c.target == parent.common.id && c.source == child.common.id {
                drawn.push(c);
            }
        }
    });
    for c in drawn {
        let Some(r) = c.archimate_relationship.as_deref().and_then(rel) else { continue };
        if !NESTING.contains(&r.kind.as_str()) {
            return true;
        }
        if r.kind == "SpecializationRelationship" {
            if r.target == ce {
                return true;
            }
        } else if r.source == ce {
            return true;
        }
    }
    for r in relationships_for(model, pe) {
        if (r.target == ce || r.source == ce) && NESTING.contains(&r.kind.as_str()) {
            return false;
        }
    }
    true
}
