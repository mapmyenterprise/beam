//! Archi's CSV export and import (`com.archimatetool.csv`), byte for byte.
//! Specification: knowledge/archi-internals/csv-format.md. Oracle: tests/fixtures/exchange/*-csv/
//! written by Archi's `--csv.export`.

use std::cmp::Ordering;

use crate::model::*;

#[derive(Debug, Clone)]
pub struct CsvOptions {
    /// `,` (default), `;` or `\t`.
    pub delimiter: char,
    /// File name prefix, e.g. `"my-"` → `my-elements.csv`.
    pub prefix: String,
    /// "UTF-8 BOM": write U+FEFF at the start of each file.
    pub bom: bool,
    /// Replace line breaks in text with a space.
    pub strip_newlines: bool,
    /// Excel-compatible quoting (`"=""0123"""`, injection guard).
    pub excel_compatible: bool,
}

impl Default for CsvOptions {
    fn default() -> Self {
        CsvOptions { delimiter: ',', prefix: String::new(), bom: false, strip_newlines: false, excel_compatible: false }
    }
}

/// The three files Archi always writes: `(file name, content)`.
pub fn export_csv(model: &Model, opts: &CsvOptions) -> Vec<(String, String)> {
    let w = Writer { opts };
    vec![
        (format!("{}elements.csv", opts.prefix), w.file(&ELEMENT_HEADER, w.element_rows(model))),
        (format!("{}relations.csv", opts.prefix), w.file(&RELATION_HEADER, w.relation_rows(model))),
        (format!("{}properties.csv", opts.prefix), w.file(&PROPERTY_HEADER, w.property_rows(model))),
    ]
}

pub(crate) const ELEMENT_HEADER: [&str; 5] = ["ID", "Type", "Name", "Documentation", "Specialization"];
pub(crate) const RELATION_HEADER: [&str; 7] = ["ID", "Type", "Name", "Documentation", "Source", "Target", "Specialization"];
pub(crate) const PROPERTY_HEADER: [&str; 3] = ["ID", "Key", "Value"];

/// `CSVConstants.ACCESS_TYPES`, indexed by `accessType`.
pub(crate) const ACCESS_TYPES: [&str; 4] = ["Write", "Read", "Access", "ReadWrite"];

/// Top-level folders written to elements.csv, in this order (`writeModelAndElements`).
const ELEMENT_FOLDERS: [&str; 7] = ["strategy", "business", "application", "technology", "motivation", "implementation_migration", "other"];

struct Writer<'a> {
    opts: &'a CsvOptions,
}

/// A concept as the exporter sees it.
struct Concept<'a> {
    common: &'a Common,
    kind: &'a str,
    /// Relationships only.
    ends: Option<(&'a str, &'a str)>,
}

fn attr<'a>(c: &'a Common, key: &str) -> Option<&'a str> {
    c.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Java `String.trim()`: strips chars ≤ U+0020 at both ends.
fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// Java `String.compareTo`: UTF-16 code unit order.
fn java_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `CSVExporter.sort`: same class → lower-cased trimmed name; else lower-cased class name. Stable.
fn sort_concepts(list: &mut [Concept]) {
    list.sort_by(|a, b| {
        if a.kind == b.kind {
            let name = |c: &Concept| java_trim(&c.common.name.as_deref().unwrap_or("").to_lowercase()).to_string();
            java_cmp(&name(a), &name(b))
        } else {
            java_cmp(&a.kind.to_lowercase(), &b.kind.to_lowercase())
        }
    });
}

/// `getConcepts`: the folder's own concepts, then each sub-folder depth-first.
fn collect<'a>(f: &'a Folder, out: &mut Vec<Concept<'a>>) {
    for item in &f.items {
        match item {
            Item::Element(e) => out.push(Concept { common: &e.common, kind: &e.kind, ends: None }),
            Item::Relationship(r) => out.push(Concept { common: &r.common, kind: &r.kind, ends: Some((&r.source, &r.target)) }),
            _ => {}
        }
    }
    for sub in &f.folders {
        collect(sub, out);
    }
}

/// Name of the primary (first) specialization: `profiles` IDREFs → the model's `<profile>` children.
fn specialization(model: &Model, c: &Common) -> String {
    let Some(first) = attr(c, "profiles").and_then(|v| v.split_whitespace().next()) else {
        return String::new();
    };
    model
        .common
        .extra_children
        .iter()
        .find(|n| n.name == "profile" && n.attr("id") == Some(first))
        .and_then(|n| n.attr("name"))
        .unwrap_or("")
        .to_string()
}

impl Writer<'_> {
    /// `normalise`: null → "", optional newline stripping, TAB → space, `"` → `""`.
    fn normalise(&self, s: Option<&str>) -> String {
        let mut s = s.unwrap_or("").to_string();
        if self.opts.strip_newlines {
            s = s.replace("\r\n", " ").replace(['\r', '\n'], " ");
        }
        s.replace('\t', " ").replace('"', "\"\"")
    }

    /// `surroundWithQuotes`.
    fn quote(&self, s: &str) -> String {
        if self.opts.excel_compatible {
            if s.starts_with(' ') || s.starts_with('0') {
                return format!("\"=\"\"{s}\"\"\"");
            }
            if s.starts_with(['=', '+', '-', '@']) {
                return format!("\" {s}\"");
            }
        }
        format!("\"{s}\"")
    }

    fn text(&self, s: Option<&str>) -> String {
        self.quote(&self.normalise(s))
    }

    /// Header, then CRLF before each row (no newline at the end), with an optional BOM.
    fn file(&self, header: &[&str], rows: Vec<Vec<String>>) -> String {
        let sep = self.opts.delimiter.to_string();
        let mut out = String::new();
        if self.opts.bom {
            out.push('\u{FEFF}');
        }
        out.push_str(&header.iter().map(|h| format!("\"{h}\"")).collect::<Vec<_>>().join(&sep));
        for row in rows {
            out.push_str("\r\n");
            out.push_str(&row.join(&sep));
        }
        out
    }

    fn element_rows(&self, model: &Model) -> Vec<Vec<String>> {
        let mut rows = vec![vec![
            self.quote(&model.common.id),
            self.quote("ArchimateModel"),
            self.text(model.common.name.as_deref()),
            self.text(model.purpose.as_deref()),
            "\"\"".to_string(),
        ]];
        for kind in ELEMENT_FOLDERS {
            let Some(folder) = model.folders.iter().find(|f| f.kind.as_deref() == Some(kind)) else { continue };
            let mut concepts = Vec::new();
            collect(folder, &mut concepts);
            concepts.retain(|c| c.ends.is_none());
            sort_concepts(&mut concepts);
            for c in concepts {
                rows.push(vec![
                    self.quote(&c.common.id),
                    self.quote(c.kind),
                    self.text(c.common.name.as_deref()),
                    self.text(c.common.documentation.as_deref()),
                    self.text(Some(&specialization(model, c.common))),
                ]);
            }
        }
        rows
    }

    fn relation_rows(&self, model: &Model) -> Vec<Vec<String>> {
        let Some(folder) = model.folders.iter().find(|f| f.kind.as_deref() == Some("relations")) else { return Vec::new() };
        let mut concepts = Vec::new();
        collect(folder, &mut concepts);
        concepts.retain(|c| c.ends.is_some());
        sort_concepts(&mut concepts);
        concepts
            .into_iter()
            .map(|c| {
                let (s, t) = c.ends.unwrap();
                vec![
                    self.quote(&c.common.id),
                    self.quote(c.kind),
                    self.text(c.common.name.as_deref()),
                    self.text(c.common.documentation.as_deref()),
                    self.quote(s),
                    self.quote(t),
                    self.text(Some(&specialization(model, c.common))),
                ]
            })
            .collect()
    }

    fn property_rows(&self, model: &Model) -> Vec<Vec<String>> {
        let mut rows = Vec::new();
        let props = |id: &str, c: &Common, rows: &mut Vec<Vec<String>>| {
            for p in &c.properties {
                rows.push(vec![self.quote(id), self.text(p.key.as_deref()), self.text(p.value.as_deref())]);
            }
        };
        props(&model.common.id, &model.common, &mut rows);

        // eAllContents order: per folder its sub-folders (recursively) first, then its elements.
        fn walk<'a>(f: &'a Folder, out: &mut Vec<Concept<'a>>) {
            for sub in &f.folders {
                walk(sub, out);
            }
            for item in &f.items {
                match item {
                    Item::Element(e) => out.push(Concept { common: &e.common, kind: &e.kind, ends: None }),
                    Item::Relationship(r) => out.push(Concept { common: &r.common, kind: &r.kind, ends: Some((&r.source, &r.target)) }),
                    _ => {}
                }
            }
        }
        let mut all = Vec::new();
        for f in &model.folders {
            walk(f, &mut all);
        }
        for c in all {
            props(&c.common.id, c.common, &mut rows);
            let special = |key: &str, value: &str| vec![self.quote(&c.common.id), self.text(Some(key)), self.text(Some(value))];
            match c.kind {
                "InfluenceRelationship" => {
                    if let Some(s) = attr(c.common, "strength").filter(|s| !s.is_empty()) {
                        rows.push(special("Influence_Strength", s));
                    }
                }
                "AccessRelationship" => {
                    let t: usize = attr(c.common, "accessType").and_then(|v| v.parse().ok()).unwrap_or(0);
                    rows.push(special("Access_Type", ACCESS_TYPES.get(t).copied().unwrap_or("Write")));
                }
                "AssociationRelationship" => {
                    let directed = attr(c.common, "directed") == Some("true");
                    rows.push(special("Directed", if directed { "true" } else { "false" }));
                }
                "Junction" => {
                    let or = attr(c.common, "type").is_some_and(|t| !t.is_empty());
                    rows.push(special("Junction_Type", if or { "Or" } else { "And" }));
                }
                _ => {}
            }
        }
        rows
    }
}
