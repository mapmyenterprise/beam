//! Commands that belong together, as a program sends them: a language model over MCP (story 66), another
//! program over the REST API (story 65). Each is the JSON of a [`Command`]; one may have a `"ref": "a"`, and
//! a later one writes `"$a"` for the id the first one created. They run one after the other on a **copy** of
//! the model, with all of Archi's rules, so that the caller can look at the result before it takes it over.
//!
//! What comes in is checked twice: only the commands of [`COMMANDS`] and only fields they have, then what
//! a server checks about every command of a client (`edit/incoming.rs`).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::edit::{Command, EditError, Editor, Outcome};
use crate::visualiser::{visualise_indexed, VisualQuery};
use crate::Model;

/// Commands in one batch.
pub const MAX_COMMANDS: usize = 500;
/// Elements and relationships on one generated view: the layout compares every element with every other.
const VIEW_SIZE: (usize, usize) = (200, 600);

/// The commands a batch can have, with their fields (`?`: can be left out). Not here: what carries
/// raw data or images, and what only makes sense with a mouse.
pub const COMMANDS: &[&str] = &[
    // The model.
    "createConcept {kind, name, folder?}",
    "createRelationship {kind, name, source, target, folder?}",
    "createView {name, folder?}",
    "createFolder {parent, name}",
    "rename {id, name}",
    "setDocumentation {id, text}",
    "setPurpose {text}",
    "setProperties {id, properties}",
    "addProperty {id, key, value}",
    "setAttributes {ids, key, value}",
    "setSpecialization {ids, specialization}",
    "setRelationshipEnd {relationship, concept, sourceEnd}",
    "changeType {ids, kind}",
    "moveItemsToFolder {ids, folder}",
    "deleteModelObjects {ids}",
    // Views.
    "generateView {query, name, viewpoint}",
    "setViewpoint {view, viewpoint}",
    "addElementToView {parent, element, bounds}",
    "addRelationshipToView {relationship, source, target}",
    "createElement {parent, kind, name, x, y}",
    "createConnection {view, source, target, kind}",
    "createGroup {parent, x, y, width, height}",
    "createNote {parent, x, y, width, height, text}",
    "setNoteText {id, text}",
    "setBounds {changes}",
    "nest {parent, moves, relations}",
    "setAppearance {ids, key, value}",
    "deleteFromView {view, ids}",
];

/// Fields that hold ids, where a `$name` stands for something created earlier in the proposal.
const ID_FIELDS: [&str; 14] =
    ["id", "ids", "folder", "parent", "source", "target", "relationship", "concept", "view", "element", "object", "connection", "start", "child"];

fn command_name(signature: &str) -> &str {
    signature.split(' ').next().unwrap_or_default()
}

/// The commands so far, on a copy of the model.
pub struct Batch {
    editor: Editor,
    created: BTreeMap<String, String>,
    shared: bool,
}

/// Why a command did not run: a sentence, and the core's reason if it was the core that refused.
#[derive(Debug)]
pub struct Refusal {
    pub message: String,
    pub error: Option<EditError>,
}

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Refusal { message, error: None }
    }
}

impl Batch {
    /// `seed`: the ids the commands create come from it. `shared`: the result is for a shared model, whose
    /// server does not take folders or figures nested without end.
    pub fn new(model: Model, seed: u64, shared: bool) -> Batch {
        Batch { editor: Editor::new(model, seed), created: BTreeMap::new(), shared }
    }

    /// Run the next command. After a refusal the batch is of no use any more.
    pub fn run(&mut self, fields: Map<String, Value>) -> Result<(), Refusal> {
        let (command, name) = parse(fields, &self.created)?;
        check_size(&self.editor, &command)?;
        self.editor.check_command(&command).map_err(|e| self.refused(&command, e))?;
        let outcome = self.editor.execute(command.clone()).map_err(|e| self.refused(&command, e))?;
        if self.shared && self.editor.last_nests_too_deep() {
            return Err(self.refused(&command, Editor::too_deep()));
        }
        if let Some(name) = name {
            let ids = created_ids(&name, outcome);
            if ids.is_empty() {
                return Err("\"ref\" has no use here: this command creates nothing.".to_string().into());
            }
            self.created.extend(ids);
        }
        Ok(())
    }

    fn refused(&self, command: &Command, e: EditError) -> Refusal {
        Refusal { message: explain(&self.editor, command, &e), error: Some(e) }
    }

    /// The model after the commands so far.
    pub fn model(&self) -> &Model {
        self.editor.model()
    }

    /// The ids of what was created, by `ref`.
    pub fn created(&self) -> &BTreeMap<String, String> {
        &self.created
    }
}

/// A text of the caller's in a message: one line, at most `max` characters.
fn short(text: &str, max: usize) -> String {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}');
    let mut out: String = text.chars().take(max).map(|c| if hidden(c) { ' ' } else { c }).collect();
    if text.chars().nth(max).is_some() {
        out.push('…');
    }
    out
}

/// The one command whose work grows faster than what it is about.
fn check_size(editor: &Editor, command: &Command) -> Result<(), String> {
    let Command::GenerateView { query, .. } = command else { return Ok(()) };
    let (max_nodes, max_edges) = VIEW_SIZE;
    match visualise_indexed(editor.indexed(), &VisualQuery { max_nodes, max_edges, ..query.clone() }).too_large {
        Some(size) => Err(format!(
            "The view would show {} elements and {} relationships; at most {max_nodes} and {max_edges} are possible. Give start, a smaller depth, or relationship_kinds.",
            size.nodes, size.edges
        )),
        None => Ok(()),
    }
}

/// A command from the client's JSON, and its `ref`.
fn parse(mut fields: Map<String, Value>, created: &BTreeMap<String, String>) -> Result<(Command, Option<String>), String> {
    let kind = fields.get("type").and_then(Value::as_str).unwrap_or_default().to_string();
    let Some(signature) = COMMANDS.iter().find(|c| command_name(c) == kind) else {
        return Err(format!("There is no such command. There are: {}.", COMMANDS.iter().map(|c| command_name(c)).collect::<Vec<_>>().join(", ")));
    };
    let name = match fields.remove("ref") {
        None | Some(Value::Null) => None,
        Some(Value::String(n)) if !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') => Some(n),
        Some(_) => return Err("\"ref\" must be a short word of letters, digits, - and _.".into()),
    };
    if name.as_ref().is_some_and(|n| created.contains_key(n)) {
        return Err("This \"ref\" is taken by an earlier command.".into());
    }
    for (field, value) in &mut fields {
        put_ids(field, value, created)?;
    }
    let sent: Vec<String> = fields.keys().cloned().collect();
    let command: Command = serde_json::from_value(Value::Object(fields)).map_err(|e| format!("{}. The fields are {signature}.", short(&e.to_string(), 200)))?;
    // Serde passes over what it does not know: a mistyped field would get lost without a word.
    let known = serde_json::to_value(&command).map_err(|e| e.to_string())?;
    if let Some(unknown) = sent.iter().find(|f| known.get(f.as_str()).is_none()) {
        return Err(format!("There is no field \"{}\". The fields are {signature}.", short(unknown, 40)));
    }
    Ok((command, name))
}

/// Put the ids of what earlier commands created in the place of `$name`.
fn put_ids(field: &str, value: &mut Value, created: &BTreeMap<String, String>) -> Result<(), String> {
    match value {
        Value::String(text) if ID_FIELDS.contains(&field) => {
            if let Some(name) = text.strip_prefix('$') {
                *text = created.get(name).cloned().ok_or_else(|| format!("Nothing created before is called \"${}\".", short(name, 60)))?;
            }
        }
        Value::Array(items) => {
            for item in items {
                put_ids(field, item, created)?;
            }
        }
        Value::Object(fields) => {
            for (field, value) in fields {
                put_ids(field, value, created)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn created_ids(name: &str, outcome: Outcome) -> Vec<(String, String)> {
    let figure = format!("{name}.figure");
    match outcome {
        Outcome::Done => Vec::new(),
        Outcome::Id(id) => vec![(name.into(), id)],
        Outcome::Created(c) => c.concept.into_iter().map(|id| (name.to_string(), id)).chain([(figure, c.diagram)]).collect(),
        Outcome::Ids(ids) => ids.into_iter().enumerate().map(|(i, id)| (format!("{name}.{i}"), id)).collect(),
        Outcome::CreatedMany(many) => many
            .into_iter()
            .enumerate()
            .flat_map(|(i, c)| c.concept.map(|id| (format!("{name}.{i}"), id)).into_iter().chain([(format!("{figure}.{i}"), c.diagram)]))
            .collect(),
    }
}

/// Why the core refused, and what would work.
fn explain(editor: &Editor, command: &Command, e: &EditError) -> String {
    let at = editor.indexed();
    let concept = |figure: &str| -> Option<String> {
        let shown = at.object(figure).and_then(|(_, o)| o.archimate_element.clone());
        shown.or_else(|| at.connection(figure).and_then(|(_, _, c)| c.archimate_relationship.clone()))
    };
    let ends = match command {
        Command::CreateRelationship { source, target, .. } => Some((source.clone(), target.clone())),
        Command::CreateConnection { source, target, .. } => concept(source).zip(concept(target)),
        _ => None,
    };
    match (e, ends) {
        (EditError::NotAllowed { .. }, Some((source, target))) => {
            let kinds = editor.rules().valid_relationships(&source, &target);
            let kind = |id: &str| at.concept_type(id).unwrap_or("nothing").to_string();
            let allowed = if kinds.is_empty() { "no relationship".to_string() } else { kinds.join(", ") };
            format!("ArchiMate does not allow this relationship. From {} to {} it allows: {allowed}.", kind(&source), kind(&target))
        }
        (EditError::Empty, _) => "This would change nothing.".into(),
        _ => format!("{}.", short(&e.to_string(), 300)),
    }
}
