//! Changing the model: propose, look, commit.
//!
//! A proposal is a list of the commands that the UI, scripts and collaborators send, too
//! ([`Command`]). They run one after the other on a **copy** of the model, with all of Archi's rules.
//! The client gets the difference and what the Validator says about it. `commit_changes` runs the same
//! commands with the same ids again, so the result is what was shown, and takes it into the model as one
//! transaction.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rmcp::schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use archimate_core::compare::{compare, Comparison};
use archimate_core::edit::{Command, EditError, Editor, Outcome};
use archimate_core::validator::{self, ValidationIssue};
use archimate_core::visualiser::{visualise_indexed, VisualQuery};
use archimate_core::Model;

use super::page::{first, short};
use super::read::{change_entry, issue_entry};
use super::session::Session;
use super::{Tool, ToolError};
use crate::commands::{only_meaning, summary};
use crate::files;
use crate::text::{clip, line};

/// Commands in one proposal.
const MAX_COMMANDS: usize = 500;
/// Open proposals; the oldest is forgotten.
const MAX_PROPOSALS: usize = 20;
/// Elements and relationships on one generated view: the layout compares every element with every other.
const VIEW_SIZE: (usize, usize) = (200, 600);
const LIFETIME: Duration = Duration::from_secs(60 * 60);
/// Differences and new issues shown with a proposal; `diff` has them all.
const SHOWN: usize = 25;

/// The commands a proposal can have, with their fields (`?`: can be left out). Not here: what carries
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

const DESCRIPTION: &str = r##"Work out a change to the model WITHOUT making it. Returns the differences, what the validator newly finds, and a proposal handle for commit_changes. The commands run in order, all or none.

Each command is {"type": …, fields…}. "?" marks fields that can be left out:
<COMMANDS>

- Ids come from the other tools, never names. A command may have "ref": "a"; later commands use "$a" for the id it created. createElement and createConnection make a concept and a figure or connection on the view: "$a" is the concept, "$a.figure" the figure or connection.
- kind: ArchiMate type as in the results of the tools (ApplicationComponent, ServingRelationship). parent: a view, or a figure to put it into. source and target: concepts for createRelationship, figures for createConnection and addRelationshipToView.
- createConnection creates a relationship, too. For an existing relationship use addRelationshipToView.
- bounds: {"x","y","width","height"} relative to the parent; width and height -1 are the default size (120 x 55). setBounds changes: [{"id","x","y","width","height"}]. nest moves: [{"id","x","y"}], relations: [].
- properties: [{"key","value"}], replacing the whole list. setAttributes: key accessType (0 write, 1 read, 2 access, 3 read/write), strength, directed (true/false), or type (and/or) of a Junction.
- generateView draws a view with a layout: query {"start": [ids], "depth": 1, "layout": "layers" or "force" or "radial", "relationship_kinds": []}; [] as start is the whole model; at most 200 elements. viewpoint "" is none. Usually better than placing figures one by one.
- setAppearance: keys such as fillColor with "#rrggbb"; value null is the default.
- deleteModelObjects also deletes the relationships and figures of a concept, as Archi does."##;

pub fn description() -> String {
    DESCRIPTION.replace("<COMMANDS>", &COMMANDS.join("\n"))
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct ProposeChanges {
    /// What the change is for, in a few words. It becomes the name of the transaction.
    label: String,
    /// The commands, in order: objects with "type", the fields of the type, and "ref" if a later command needs what this one creates.
    commands: Vec<Map<String, Value>>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct CommitChanges {
    /// The handle from propose_changes.
    proposal: String,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct UndoMyTransaction {
    /// The number commit_changes returned. It must be the newest transaction that is not undone yet.
    transaction: u64,
}

/// A change that waits for its commit.
pub struct Proposal {
    handle: String,
    label: String,
    commands: Vec<Map<String, Value>>,
    /// The ids the commands create come from this, so they are the same at the commit.
    seed: u64,
    made: Instant,
}

/// Run the commands on a copy of the model. Also gives what was created for each `ref`.
fn attempt(model: &Model, commands: &[Map<String, Value>], seed: u64) -> Result<(Editor, Map<String, Value>), ToolError> {
    let mut editor = Editor::new(model.clone(), seed);
    let mut created: HashMap<String, String> = HashMap::new();
    let mut told = Map::new();
    for (i, fields) in commands.iter().enumerate() {
        let kind = fields.get("type").and_then(Value::as_str).unwrap_or_default().to_string();
        let wrong = |what: String| ToolError::new(format!("Command {} ({}): {what} Nothing was changed.", i + 1, clip(&line(&kind), 40)));
        let (command, name) = parse(fields.clone(), &created).map_err(wrong)?;
        check_size(&editor, &command).map_err(wrong)?;
        let outcome = editor.execute(command.clone()).map_err(|e| wrong(explain(&editor, &command, &e)))?;
        if let Some(name) = name {
            let ids = created_ids(&name, outcome);
            if ids.is_empty() {
                return Err(wrong("\"ref\" has no use here: this command creates nothing.".into()));
            }
            told.extend(ids.iter().map(|(k, id)| (k.clone(), id.clone().into())));
            created.extend(ids);
        }
    }
    Ok((editor, told))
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
fn parse(mut fields: Map<String, Value>, created: &HashMap<String, String>) -> Result<(Command, Option<String>), String> {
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
    let command: Command =
        serde_json::from_value(Value::Object(fields)).map_err(|e| format!("{}. The fields are {signature}.", clip(&line(&e.to_string()), 200)))?;
    // Serde passes over what it does not know: a mistyped field would get lost without a word.
    let known = serde_json::to_value(&command).map_err(|e| e.to_string())?;
    if let Some(unknown) = sent.iter().find(|f| known.get(f.as_str()).is_none()) {
        return Err(format!("There is no field \"{}\". The fields are {signature}.", clip(&line(unknown), 40)));
    }
    Ok((command, name))
}

/// Put the ids of what earlier commands created in the place of `$name`.
fn put_ids(field: &str, value: &mut Value, created: &HashMap<String, String>) -> Result<(), String> {
    match value {
        Value::String(text) if ID_FIELDS.contains(&field) => {
            if let Some(name) = text.strip_prefix('$') {
                *text = created.get(name).cloned().ok_or_else(|| format!("Nothing created before is called \"${}\".", clip(&line(name), 60)))?;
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
        _ => format!("{}.", clip(&line(&e.to_string()), 300)),
    }
}

/// Issues of `after` that `before` does not have.
fn new_issues<'a>(before: &[ValidationIssue], after: &'a [ValidationIssue]) -> Vec<&'a ValidationIssue> {
    let key = |i: &ValidationIssue| (i.name.clone(), i.object.clone(), i.description.clone());
    let old: HashSet<_> = before.iter().map(key).collect();
    after.iter().filter(|i| !old.contains(&key(i))).collect()
}

/// Every object that is added, changed or removed, also those on views that come or go as a whole.
fn objects(c: &Comparison) -> usize {
    let whole = c.views.iter().filter(|v| !v.in_before || !v.in_after).map(|v| (v.added + v.removed) as usize).sum::<usize>();
    c.changes.len() + whole
}

impl Session {
    /// The state the proposal `handle` leads to.
    pub fn proposed(&mut self, handle: &str) -> Result<(String, Model), ToolError> {
        self.proposals.retain(|p| p.made.elapsed() < LIFETIME);
        let gone = "There is no such proposal. It was committed, is older than an hour, or the model changed since. Propose the changes again.";
        let p = self.proposals.iter().find(|p| p.handle == handle).ok_or_else(|| ToolError::new(gone))?;
        let (editor, _) = attempt(self.editor.model(), &p.commands, p.seed)?;
        Ok((p.label.clone(), editor.model().clone()))
    }
}

impl Tool for ProposeChanges {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        session.count_write()?;
        if self.commands.is_empty() || self.commands.len() > MAX_COMMANDS {
            return Err(ToolError::new(format!("A proposal has 1 to {MAX_COMMANDS} commands.")));
        }
        let label = clip(line(&self.label).trim(), 80);
        if label.is_empty() {
            return Err(ToolError::new("The label is empty."));
        }
        let seed = files::seed();
        let before = session.editor.model();
        let (editor, created) = attempt(before, &self.commands, seed)?;
        let after = editor.model();
        // What could not be saved is told now, not at the commit.
        files::to_file_bytes(after).map_err(ToolError::new)?;

        let mut c = compare(before, after, true);
        let (count, max) = (objects(&c), session.settings.max_objects);
        if c.changes.is_empty() {
            return Err(ToolError::new("These commands together change nothing."));
        }
        if count > max {
            return Err(ToolError::new(format!("This would change {count} objects; at most {max} are allowed at once. Make several smaller proposals.")));
        }
        only_meaning(&mut c);
        let (old, new) = (validator::validate(before), validator::validate(after));
        let (found, solved) = (new_issues(&old, &new), new_issues(&new, &old).len());

        let handle = format!("{:016x}{:016x}", files::seed(), files::seed());
        let result = json!({
            "proposal": handle,
            "expires_in_minutes": LIFETIME.as_secs() / 60,
            "label": label,
            "created": created,
            "objects": count,
            "summary": summary(&c.counts),
            "changes": first(&c.changes, SHOWN, change_entry),
            "new_issues": first(&found, SHOWN, |i| issue_entry(i)),
            "solved_issues": solved,
            "next": "Nothing is changed yet. commit_changes with this proposal makes the change and saves the file.",
        });
        session.proposals.push_back(Proposal { handle, label, commands: self.commands, seed, made: Instant::now() });
        while session.proposals.len() > MAX_PROPOSALS {
            session.proposals.pop_front();
        }
        Ok(result)
    }
}

impl Tool for CommitChanges {
    fn run(self, session: &mut Session, client: &str) -> Result<Value, ToolError> {
        session.count_write()?;
        let (label, after) = session.proposed(&self.proposal)?;
        let transaction = session.commit(&label, client, after)?;
        let repaired = std::mem::take(&mut session.repaired).len();
        eprintln!("beam mcp: {} changed {}: {label} (transaction {transaction})", line(client), session.name);
        let mut result =
            json!({ "transaction": transaction, "label": label, "saved": short(&session.name), "backup": short(&format!("{}.bak", session.name)) });
        if repaired > 0 {
            result["repaired_ids"] = json!(format!("{repaired} objects of the damaged file were saved with new ids (model_overview listed them)"));
        }
        Ok(result)
    }
}

impl Tool for UndoMyTransaction {
    fn run(self, session: &mut Session, client: &str) -> Result<Value, ToolError> {
        session.count_write()?;
        let label = match session.transactions.last() {
            None => return Err(ToolError::new("There is no transaction to undo: this session made none, or the file was changed by someone else since.")),
            Some((number, _)) if *number != self.transaction => {
                return Err(ToolError::new(format!("The newest transaction is {number}. Undo that one first.")))
            }
            Some((_, label)) => label.clone(),
        };
        session.undo(client)?;
        eprintln!("beam mcp: {} undid {}: {label} (transaction {})", line(client), session.name, self.transaction);
        Ok(json!({ "undone": self.transaction, "label": label, "saved": short(&session.name) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use archimate_core::edit::{empty_model, IdGen};

    fn command(json: Value) -> Map<String, Value> {
        json.as_object().unwrap().clone()
    }

    fn model() -> Model {
        empty_model(&mut IdGen::new(1), Some("m"))
    }

    /// Every command of the list, with all of its fields, does what it says: the description that
    /// language models read cannot get out of step with the core.
    #[test]
    fn every_command_in_the_description_works_as_written() {
        let business = model().folders.iter().find(|f| f.kind.as_deref() == Some("business")).unwrap().common.id.clone();
        let relations = model().folders.iter().find(|f| f.kind.as_deref() == Some("relations")).unwrap().common.id.clone();
        let views = model().folders.iter().find(|f| f.kind.as_deref() == Some("diagrams")).unwrap().common.id.clone();
        let bounds = json!({ "x": 10, "y": 10, "width": -1, "height": -1 });
        let list = [
            json!({ "type": "createFolder", "ref": "f", "parent": business, "name": "People" }),
            json!({ "type": "createConcept", "ref": "a", "kind": "BusinessActor", "name": "Ann", "folder": "$f" }),
            json!({ "type": "createConcept", "ref": "r", "kind": "BusinessRole", "name": "Buyer" }),
            json!({ "type": "createRelationship", "ref": "ar", "kind": "AssignmentRelationship", "name": "", "source": "$a", "target": "$r", "folder": relations }),
            json!({ "type": "createView", "ref": "v", "name": "V", "folder": views }),
            json!({ "type": "addElementToView", "ref": "fa", "parent": "$v", "element": "$a", "bounds": bounds }),
            json!({ "type": "addElementToView", "ref": "fr", "parent": "$v", "element": "$r", "bounds": { "x": 300, "y": 10, "width": 120, "height": 55 } }),
            json!({ "type": "addRelationshipToView", "ref": "c", "relationship": "$ar", "source": "$fa", "target": "$fr" }),
            json!({ "type": "createElement", "ref": "p", "parent": "$v", "kind": "BusinessProcess", "name": "Buy", "x": 300, "y": 200 }),
            json!({ "type": "createConnection", "ref": "rp", "view": "$v", "source": "$fr", "target": "$p.figure", "kind": "AssignmentRelationship" }),
            json!({ "type": "createGroup", "ref": "g", "parent": "$v", "x": 0, "y": 400, "width": 400, "height": 140 }),
            json!({ "type": "createNote", "ref": "n", "parent": "$v", "x": 500, "y": 10, "width": 100, "height": 60, "text": "$a is no reference here" }),
            json!({ "type": "setNoteText", "id": "$n", "text": "Hello" }),
            json!({ "type": "setBounds", "changes": [{ "id": "$n", "x": 1, "y": 2, "width": 100, "height": 60 }] }),
            json!({ "type": "nest", "parent": "$g", "moves": [{ "id": "$p.figure", "x": 10, "y": 30 }], "relations": [] }),
            json!({ "type": "setAppearance", "ids": ["$fa", "$fr"], "key": "fillColor", "value": "#ff0000" }),
            json!({ "type": "setViewpoint", "view": "$v", "viewpoint": "organization" }),
            json!({ "type": "rename", "id": "$a", "name": "$a" }),
            json!({ "type": "setDocumentation", "id": "$a", "text": "Text" }),
            json!({ "type": "setPurpose", "text": "Why" }),
            json!({ "type": "setProperties", "id": "$a", "properties": [{ "key": "k", "value": "v" }] }),
            json!({ "type": "addProperty", "id": "$a", "key": "k2", "value": "v2" }),
            json!({ "type": "createConcept", "ref": "j", "kind": "Junction", "name": "" }),
            json!({ "type": "setAttributes", "ids": ["$j"], "key": "type", "value": "or" }),
            json!({ "type": "setRelationshipEnd", "relationship": "$rp", "concept": "$a", "sourceEnd": true }),
            json!({ "type": "changeType", "ids": ["$r"], "kind": "BusinessCollaboration" }),
            json!({ "type": "moveItemsToFolder", "ids": ["$p"], "folder": "$f" }),
            json!({ "type": "generateView", "ref": "gv", "query": { "start": ["$a"], "depth": 2, "layout": "layers" }, "name": "Ann", "viewpoint": "" }),
            json!({ "type": "deleteFromView", "view": "$v", "ids": ["$n"] }),
            json!({ "type": "deleteModelObjects", "ids": ["$j", "$gv"] }),
        ];
        let commands: Vec<_> = list.into_iter().map(command).collect();
        let (editor, created) = attempt(&model(), &commands, 7).unwrap_or_else(|e| panic!("{e:?}"));
        let named = editor.indexed().common(created["a"].as_str().unwrap()).unwrap().name.clone();
        assert_eq!(named.as_deref(), Some("$a"), "a name is a text, not a reference");

        for signature in COMMANDS {
            let (name, fields) = signature.split_once(" {").unwrap();
            // A specialization cannot be made with a command of the list.
            if name == "setSpecialization" {
                parse(command(json!({ "type": name, "ids": [], "specialization": null })), &HashMap::new()).unwrap();
                continue;
            }
            let used = commands.iter().find(|c| c["type"] == name).unwrap_or_else(|| panic!("{name} is not tried"));
            for field in fields.trim_end_matches('}').split(", ") {
                assert!(used.contains_key(field.trim_end_matches('?')), "{name}: {field}");
            }
            for field in used.keys().filter(|f| *f != "type" && *f != "ref") {
                assert!(fields.contains(field.as_str()), "{name}: {field} is not in the description");
            }
        }

        // The same commands with the same seed give the same model.
        assert_eq!(attempt(&model(), &commands, 7).unwrap().0.model(), editor.model());
    }

    #[test]
    fn a_wrong_command_is_told_so_that_it_can_be_put_right() {
        let cases = [
            (json!({ "type": "applyPatch", "label": "x", "patch": { "ops": [], "before": [] } }), "no such command"),
            (json!({ "name": "x" }), "no such command"),
            (json!({ "type": "createConcept", "kind": "BusinessActor", "name": "x", "folders": "y" }), "no field \"folders\""),
            (json!({ "type": "createConcept", "kind": "BusinessActor" }), "missing field `name`"),
            (json!({ "type": "createConcept", "kind": "Actor", "name": "x" }), "unknown element type"),
            (json!({ "type": "rename", "id": "$x", "name": "x" }), "Nothing created before is called \"$x\""),
            (json!({ "type": "rename", "id": "id-none", "name": "x" }), "not found"),
            (json!({ "type": "setPurpose", "text": "x", "ref": "a" }), "creates nothing"),
            (json!({ "type": "setPurpose", "text": "x", "ref": "$a" }), "\"ref\" must be"),
        ];
        for (json, expected) in cases {
            let e = attempt(&model(), &[command(json.clone())], 7).err().unwrap();
            assert!(e.0.contains(expected) && e.0.starts_with("Command 1 ("), "{json}: {}", e.0);
        }
        let commands = [
            json!({ "type": "createConcept", "ref": "a", "kind": "BusinessActor", "name": "a" }),
            json!({ "type": "createConcept", "ref": "d", "kind": "DataObject", "name": "d" }),
            json!({ "type": "createRelationship", "kind": "CompositionRelationship", "name": "", "source": "$a", "target": "$d" }),
        ];
        let e = attempt(&model(), &commands.map(command), 7).err().unwrap();
        assert!(e.0.contains("From BusinessActor to DataObject it allows: ") && e.0.contains("AssociationRelationship"), "{}", e.0);
    }
}
