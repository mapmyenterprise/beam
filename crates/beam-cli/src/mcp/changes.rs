//! The tools that change the file, and the one that compares: what [`beam_mcp`] works out, kept in and
//! committed from this [`Session`].

use std::time::Instant;

use rmcp::schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use archimate_core::batch::MAX_COMMANDS;
use archimate_core::text::{clip, line};
use archimate_core::Model;
use beam_mcp::changes::{attempt, CommitChanges, Preview, ProposeChanges, LIFETIME, MAX_PROPOSALS};
use beam_mcp::page::short;
use beam_mcp::read::{differences, Shown};
use beam_mcp::ToolError;

use super::session::Session;
use super::Tool;
use crate::files;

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

impl Session {
    /// The state the proposal `handle` leads to.
    fn proposed(&mut self, handle: &str) -> Result<(String, Model), ToolError> {
        self.proposals.retain(|p| p.made.elapsed() < LIFETIME);
        let gone = "There is no such proposal. It was committed, is older than an hour, or the model changed since. Propose the changes again.";
        let p = self.proposals.iter().find(|p| p.handle == handle).ok_or_else(|| ToolError::new(gone))?;
        let batch = attempt(self.editor.model(), &p.commands, p.seed)?;
        Ok((p.label.clone(), batch.model().clone()))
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
        let batch = attempt(before, &self.commands, seed)?;
        // What could not be saved is told now, not at the commit.
        files::to_file_bytes(batch.model()).map_err(ToolError::new)?;
        let handle = format!("{:016x}{:016x}", files::seed(), files::seed());
        let preview = Preview {
            handle: &handle,
            label: &label,
            before,
            after: batch.model(),
            created: batch.created(),
            max_objects: session.settings.max_objects,
            next: "Nothing is changed yet. commit_changes with this proposal makes the change and saves the file.",
        };
        let result = preview.answer()?;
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

/// The two states to compare.
#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars", inline)]
#[serde(rename_all = "snake_case")]
enum Since {
    /// From when this server started to now.
    #[default]
    SessionStart,
    /// From the base file the person gave when starting the server (--base) to now.
    Base,
    /// From now to what the proposal would make of it.
    Proposal,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct Diff {
    #[serde(default)]
    compare: Since,
    /// The handle from propose_changes, for compare = proposal.
    proposal: Option<String>,
    /// Also positions, colours and orders. false if left out.
    #[serde(default)]
    layout: bool,
    /// 1 to 100, 25 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

impl Tool for Diff {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let shown = Shown { layout: self.layout, limit: self.limit, cursor: self.cursor };
        match (self.compare, &self.proposal) {
            (Since::Proposal, Some(handle)) => {
                let (_, after) = session.proposed(handle)?;
                differences(session.editor.model(), &after, session.version, shown)
            }
            (Since::Proposal, None) => Err(ToolError::new("Give the handle of the proposal, too.")),
            (_, Some(_)) => Err(ToolError::new("A proposal goes with compare = proposal.")),
            (Since::SessionStart, None) => differences(&session.at_start()?, session.editor.model(), session.version, shown),
            (Since::Base, None) => {
                let base = session.base.as_ref().ok_or_else(|| ToolError::new("This server was started without a base file (--base)."))?;
                differences(base, session.editor.model(), session.version, shown)
            }
        }
    }
}
