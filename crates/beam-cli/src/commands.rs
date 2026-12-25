//! The commands: each reads its files, asks the core and says what came out.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

use serde::Serialize;
use serde_json::json;

use archimate_core::compare::{compare, Aspect, ComparedCount, ComparedField, ComparedKind, Comparison, FieldDifference, ObjectChange, ObjectChangeKind};
use archimate_core::csv::{encode_windows_1252, tables_to_csv, CsvOptions};
use archimate_core::edit::Editor;
use archimate_core::graph_query::{self, GraphCell, GraphNumber, GraphQueryOptions, GraphQueryResult};
use archimate_core::import_review::{ImportConflict, ImportPlan, ImportSelection, ImportSource, ReviewOptions};
use archimate_core::oef::{export_oef, OefExportOptions};
use archimate_core::tables::{self, Cell, Scope, Table, TableSpec};
use archimate_core::validator::{self, Severity};
use archimate_core::{xlsx, Model};

use crate::files::{self, Content, Format, ModelFile};
use crate::{text, Answer, Csv, Delimiter, Done, Encoding, Exchange, ExportFormat, FailOn, QueryOutput, Trouble};

/// Texts longer than this are cut in the readable output; `--json` has them whole.
const SHOWN: usize = 200;

pub(crate) fn to_json(out: &mut dyn Write, value: &impl Serialize) -> Result<(), Trouble> {
    serde_json::to_writer_pretty(&mut *out, value).map_err(|e| Trouble::Output(e.into()))?;
    writeln!(out)?;
    Ok(())
}

pub(crate) fn say(message: &str) {
    eprintln!("beam: {}", text::lines(message));
}

/// The name a serde enum has in JSON, for the readable output.
pub(crate) fn word(value: &impl Serialize) -> String {
    let camel = serde_json::to_value(value).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    camel.chars().flat_map(|c| if c.is_uppercase() { vec![' ', c.to_ascii_lowercase()] } else { vec![c] }).collect()
}

// ───────────────────────── validate ─────────────────────────

pub fn validate(args: crate::Validate, out: &mut dyn Write) -> Done {
    let issues = validator::validate(&files::open_model(&args.file)?);
    let of = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
    let (errors, warnings, advice) = (of(Severity::Error), of(Severity::Warning), of(Severity::Advice));
    if args.json {
        to_json(out, &json!({ "errors": errors, "warnings": warnings, "advice": advice, "issues": issues }))?;
    } else {
        for i in &issues {
            writeln!(out, "{}: {}: {} [{}]", word(&i.severity), text::line(&i.name), text::line(&i.description), text::line(&i.object))?;
        }
        say(&format!("{}, {}, {advice} advice", text::count(errors, "error"), text::count(warnings, "warning")));
    }
    let bad = match args.fail_on {
        FailOn::Never => 0,
        FailOn::Error => errors,
        FailOn::Warning => errors + warnings,
        FailOn::Advice => errors + warnings + advice,
    };
    Ok(if bad == 0 { Answer::Yes } else { Answer::No })
}

// ───────────────────────── export and convert ─────────────────────────

impl Csv {
    fn options(&self) -> CsvOptions {
        CsvOptions {
            delimiter: match self.delimiter {
                Delimiter::Comma => ',',
                Delimiter::Semicolon => ';',
                Delimiter::Tab => '\t',
            },
            prefix: self.prefix.clone(),
            bom: self.encoding == Encoding::Utf8Bom,
            strip_newlines: self.strip_newlines,
            excel_compatible: self.excel,
        }
    }

    fn encode(&self, content: String) -> Vec<u8> {
        if self.encoding == Encoding::Windows1252 {
            encode_windows_1252(&content)
        } else {
            content.into_bytes()
        }
    }

    /// Write the tables into `folder`. No file is written if one of them exists already, unless `force`.
    pub fn write(&self, tables: &[Table], folder: &Path, force: bool) -> Result<(), Trouble> {
        if self.prefix.contains(['/', '\\', ':']) {
            return Err("the prefix is a part of a file name, not a path".to_string().into());
        }
        let files: Vec<_> = tables_to_csv(tables, &self.options()).into_iter().map(|(name, content)| (folder.join(name), content)).collect();
        if let Some((path, _)) = files.iter().find(|(path, _)| !force && path.exists()) {
            return Err(format!("{}: exists already (--force replaces it)", path.display()).into());
        }
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        for (path, content) in files {
            files::write_output(&path, &self.encode(content), force)?;
        }
        Ok(())
    }
}

impl Exchange {
    fn write(&self, model: &Model) -> Vec<u8> {
        export_oef(model, &OefExportOptions { folders: !self.no_folders, lang: self.lang.clone() }).into_bytes()
    }
}

pub fn export(args: crate::Export) -> Done {
    let model = files::open_model(&args.file)?;
    let specs = match args.tables.as_slice() {
        [] => tables::archi_specs(),
        names => names.iter().map(|n| TableSpec { table: n.clone(), columns: None, headers: HashMap::new() }).collect(),
    };
    let build = || {
        let known: Vec<&str> = tables::TABLES.iter().map(|t| t.name).collect();
        tables::build(&model, &Scope::default(), &specs).map_err(|e| format!("{e} (there are: {})", known.join(", ")))
    };
    match args.format {
        ExportFormat::Csv => args.csv.write(&build()?, &args.output, args.force)?,
        ExportFormat::Xlsx => files::write_output(&args.output, &xlsx::write_xlsx(&build()?), args.force)?,
        ExportFormat::OpenExchange => files::write_output(&args.output, &args.exchange.write(&model), args.force)?,
    }
    say(&format!("written: {}", args.output.display()));
    Ok(Answer::Yes)
}

pub fn convert(args: crate::Convert) -> Done {
    let Some(format) = Format::for_output(&args.output) else {
        return Err(format!("{}: the ending must be .archimate or .xml (Open Exchange); for tables use beam export", args.output.display()).into());
    };
    let model = files::open_model(&args.input)?;
    let bytes = match format {
        Format::Archimate => files::to_file_bytes(&model)?,
        Format::OpenExchange => args.exchange.write(&model),
    };
    files::write_output(&args.output, &bytes, args.force)?;
    say(&format!("written: {}", args.output.display()));
    Ok(Answer::Yes)
}

// ───────────────────────── query ─────────────────────────

/// A query may work as long here as in a script (`docs/query-language.md`, "In scripts"): nothing
/// waits for it, and Ctrl+C stops it.
const LIMITS: GraphQueryOptions = GraphQueryOptions { max_rows: 1_000_000, max_steps: 200_000_000, max_values: 40_000_000 };

fn query_text(args: &crate::Query) -> Result<String, Trouble> {
    let too_long = |t: &str| t.len() > graph_query::MAX_TEXT;
    let text = match (&args.query_file, args.query.as_deref()) {
        (Some(file), _) => String::from_utf8(files::read(file)?).map_err(|e| format!("{}: {e}", file.display()))?,
        (None, Some("-")) => {
            let mut text = String::new();
            std::io::stdin().take(graph_query::MAX_TEXT as u64 + 1).read_to_string(&mut text).map_err(|e| format!("standard input: {e}"))?;
            text
        }
        (None, text) => text.unwrap_or_default().to_string(),
    };
    if too_long(&text) {
        return Err(format!("the query is longer than {} KB", graph_query::MAX_TEXT >> 10).into());
    }
    Ok(text)
}

pub fn query(args: crate::Query, out: &mut dyn Write) -> Done {
    let query = query_text(&args)?;
    let model = files::open_model(&args.file)?;
    let result = graph_query::run(&model, &query, &LIMITS).map_err(|e| {
        let before = &query[..e.bytes.start.min(query.len())];
        let (line, column) = (before.matches('\n').count() + 1, before.rsplit('\n').next().unwrap_or_default().chars().count() + 1);
        format!("query, line {line}, column {column}: {e}")
    })?;
    match if args.json { QueryOutput::Json } else { args.format } {
        QueryOutput::Json => to_json(out, &result)?,
        QueryOutput::Table => table(out, &result)?,
        QueryOutput::Csv => {
            let rows = result.rows.iter().map(|r| r.iter().map(cell).collect()).collect();
            let table = Table { name: String::new(), headers: result.columns.clone(), rows };
            for (_, content) in tables_to_csv(&[table], &CsvOptions::default()) {
                writeln!(out, "{content}")?;
            }
        }
    }
    if result.truncated {
        return Err(format!("only the first {} rows are shown; use LIMIT", result.rows.len()).into());
    }
    if args.format == QueryOutput::Table && !args.json {
        out.flush()?;
        say(&text::count(result.rows.len(), "row"));
    }
    Ok(if args.expect_none && !result.rows.is_empty() { Answer::No } else { Answer::Yes })
}

fn cell(value: &GraphCell) -> Cell {
    match value {
        GraphCell::Number { value: GraphNumber::Whole(n) } => Cell::Number(*n),
        GraphCell::Number { value: GraphNumber::Fraction(n) } => Cell::Decimal(*n),
        other => Cell::Text(cell_text(other)),
    }
}

/// A value as one text: a concept is its name, or its type if it has none.
fn cell_text(value: &GraphCell) -> String {
    let list = |items: &[GraphCell], between: &str| items.iter().map(cell_text).collect::<Vec<_>>().join(between);
    match value {
        GraphCell::Null => String::new(),
        GraphCell::Bool { value } => value.to_string(),
        GraphCell::Number { .. } => cell(value).as_text(),
        GraphCell::Text { value } => value.clone(),
        GraphCell::List { items } => list(items, ", "),
        GraphCell::Concept { name, concept_type, .. } if name.is_empty() => concept_type.clone(),
        GraphCell::Concept { name, .. } | GraphCell::View { name, .. } => name.clone(),
        GraphCell::InView { .. } => "IN_VIEW".into(),
        GraphCell::Path { nodes, .. } => list(nodes, " > "),
    }
}

fn table(out: &mut dyn Write, result: &GraphQueryResult) -> std::io::Result<()> {
    let clean = |s: &str| text::clip(&text::line(s), SHOWN);
    let mut rows = vec![result.columns.iter().map(|c| clean(c)).collect::<Vec<_>>()];
    rows.extend(result.rows.iter().map(|r| r.iter().map(|c| clean(&cell_text(c))).collect()));
    let widths: Vec<usize> = (0..result.columns.len()).map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    for (n, row) in rows.iter().enumerate() {
        let cells: Vec<String> = row.iter().zip(&widths).map(|(c, w)| format!("{c}{}", " ".repeat(w - c.chars().count()))).collect();
        writeln!(out, "{}", cells.join(" | ").trim_end())?;
        if n == 0 {
            writeln!(out, "{}", widths.iter().map(|w| "-".repeat(*w)).collect::<Vec<_>>().join("-|-"))?;
        }
    }
    Ok(())
}

// ───────────────────────── diff ─────────────────────────

/// Leave out what is only layout or order.
pub fn only_meaning(c: &mut Comparison) {
    c.changes.retain(|o| o.aspect == Aspect::Meaning);
    for o in &mut c.changes {
        o.fields.retain(|f| f.aspect == Aspect::Meaning);
    }
    let shown = |kind, change| c.changes.iter().filter(|o| o.object == kind && o.change == change).count() as u32;
    let counts: Vec<ComparedCount> = c
        .counts
        .iter()
        .map(|n| ComparedCount {
            object: n.object,
            added: n.added,
            removed: n.removed,
            changed: shown(n.object, ObjectChangeKind::Changed),
            moved: shown(n.object, ObjectChangeKind::Moved),
            looks_only: 0,
        })
        .filter(|n| n.added + n.removed + n.changed + n.moved > 0)
        .collect();
    c.counts = counts;
}

pub fn diff(args: crate::Diff, out: &mut dyn Write) -> Done {
    let (before, after) = (files::open_model(&args.before)?, files::open_model(&args.after)?);
    let mut c = compare(&before, &after, true);
    if args.ignore_layout {
        only_meaning(&mut c);
    }
    if args.json {
        to_json(out, &c)?;
    } else {
        changes(out, &c)?;
        out.flush()?;
        if !c.related {
            say("the two models have almost nothing in common");
        }
        say(&if c.changes.is_empty() { "no differences".into() } else { summary(&c.counts) });
    }
    Ok(if c.changes.is_empty() { Answer::Yes } else { Answer::No })
}

/// `2 elements added, 1 view changed`.
pub fn summary(counts: &[ComparedCount]) -> String {
    let mut parts = Vec::new();
    for c in counts {
        for (n, what) in [(c.added, "added"), (c.removed, "removed"), (c.changed, "changed"), (c.moved, "moved")] {
            if n > 0 {
                parts.push(format!("{} {what}", text::count(n as usize, &word(&c.object))));
            }
        }
    }
    if parts.is_empty() {
        "no changes".into()
    } else {
        parts.join(", ")
    }
}

fn changes(out: &mut dyn Write, c: &Comparison) -> std::io::Result<()> {
    for o in &c.changes {
        writeln!(out, "{}", change_line(o))?;
        if o.change == ObjectChangeKind::Changed || o.change == ObjectChangeKind::Moved {
            for f in &o.fields {
                writeln!(out, "    {}", field_line(f))?;
            }
        }
    }
    Ok(())
}

fn change_line(o: &ObjectChange) -> String {
    let sign = match o.change {
        ObjectChangeKind::Added => '+',
        ObjectChangeKind::Removed => '-',
        ObjectChangeKind::Changed => '~',
        ObjectChangeKind::Moved => '>',
    };
    let state = o.after.as_ref().or(o.before.as_ref());
    let kind = state.and_then(|s| s.kind.as_deref()).filter(|_| !matches!(o.object, ComparedKind::Folder | ComparedKind::View));
    let kind = kind.map_or_else(|| word(&o.object), text::line);
    let mut line = format!("{sign} {kind} {}", text::name(state.and_then(|s| s.name.as_deref())));
    if let Some((source, target)) = state.and_then(|s| s.ends.as_ref()) {
        line += &format!(" from {} to {}", text::name(Some(source)), text::name(Some(target)));
    }
    if let Some(view) = state.and_then(|s| s.view.as_deref()) {
        line += &format!(" on {}", text::name(Some(view)));
    }
    format!("{line} [{}]", text::line(&o.id))
}

fn field_line(f: &FieldDifference) -> String {
    let value = |v: &Option<String>| v.as_deref().map_or("nothing".into(), |v| format!("\"{}\"", text::clip(&text::line(v), SHOWN)));
    let key = f.key.as_deref().map(|k| format!(" {}", text::name(Some(k)))).unwrap_or_default();
    if f.field == ComparedField::Stored {
        return "only the way it is written in the file".into();
    }
    format!("{}{key}: {} -> {}", word(&f.field), value(&f.before), value(&f.after))
}

// ───────────────────────── merge ─────────────────────────

pub fn merge(args: crate::Merge, out: &mut dyn Write) -> Done {
    if args.output.as_deref().is_some_and(|p| Format::for_output(p) != Some(Format::Archimate)) {
        return Err("the output must be a .archimate file (beam convert makes others of it)".to_string().into());
    }
    if args.output.as_deref().is_some_and(|p| files::same_file(p, &args.file)) {
        return Err("the output is the model itself: use --in-place, which keeps a backup".to_string().into());
    }
    let (mut file, model) = ModelFile::open(&args.file)?;
    let source = match files::open(&args.source)? {
        Content::Model(m) => ImportSource::Model(m),
        Content::OpenExchange(m) => ImportSource::OpenExchange(m),
        Content::Csv(files) => ImportSource::Csv(files),
    };
    let options = ReviewOptions {
        source: args.source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        update: args.update || args.update_all,
        update_all: args.update_all,
        by_name: args.by_name,
        key_property: args.key.clone(),
        ..ReviewOptions::default()
    };
    let about = |e: &dyn std::fmt::Display| format!("{}: {e}", args.source.display());
    let mut editor = Editor::new(model, files::seed());
    let review = editor.review_import(source, options).map_err(|e| about(&e))?;
    let plan = review.plan();
    let conflicts = if args.as_archi { 0 } else { plan.conflicts.len() };
    let refused = conflicts > 0 && !args.allow_conflicts;
    let outcome = editor.apply_import(&review, &ImportSelection { as_archi: args.as_archi, ..Default::default() }).map_err(|e| about(&e))?;

    let target = match (&args.output, args.in_place) {
        _ if refused => None,
        (Some(path), _) => {
            files::write_output(path, &files::to_file_bytes(editor.model())?, args.force)?;
            Some(path)
        }
        (None, true) => {
            file.save(editor.model())?;
            Some(&args.file)
        }
        (None, false) => None,
    };

    if args.json {
        to_json(out, &json!({ "written": target.map(|p| p.display().to_string()), "plan": plan, "messages": outcome.status }))?;
    } else {
        report(out, plan, conflicts)?;
        out.flush()?;
        say(&match target {
            Some(path) => format!("written: {}", path.display()),
            None if refused => format!("{}; nothing written (--allow-conflicts writes all the same)", text::count(conflicts, "conflict")),
            None => "nothing written: this is what would change (--output or --in-place writes it)".into(),
        });
    }
    Ok(if refused { Answer::No } else { Answer::Yes })
}

fn report(out: &mut dyn Write, plan: &ImportPlan, conflicts: usize) -> std::io::Result<()> {
    changes(out, &plan.comparison)?;
    for c in plan.conflicts.iter().take(conflicts) {
        writeln!(out, "! {}", conflict_line(c))?;
    }
    writeln!(out, "{}", summary(&plan.comparison.counts))
}

fn conflict_line(c: &ImportConflict) -> String {
    let kind = c.object_type.as_deref().map_or_else(|| word(&c.object), text::line);
    let mut line = format!("{}: {kind} {} [{}]", word(&c.kind), text::name(c.name.as_deref()), text::line(&c.id));
    if let Some(field) = &c.field {
        line += &format!(", {}", word(field));
    }
    if !c.needs.is_empty() {
        let names: Vec<String> = c.needs.iter().map(|n| n.name.as_deref().map_or_else(|| text::line(&n.id), |n| text::name(Some(n)))).collect();
        line += &format!(", about {}", names.join(", "));
    }
    format!("{line}: {}", word(&c.outcome))
}
