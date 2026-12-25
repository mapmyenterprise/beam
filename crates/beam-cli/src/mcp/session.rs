//! The one model file a server works on.
//!
//! Between two calls the model in memory is always the one in the file: a commit saves at once. So when
//! the file changed on disk, there is nothing to lose here, and the next call simply reads it again
//! ([`Session::refresh`]). What was made for the state before (proposals, cursors, the undo list) ends
//! with it.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use archimate_core::edit::Editor;
use archimate_core::ids::RepairedId;
use archimate_core::{archive, Model};
use beam_mcp::changes::WRITES_PER_MINUTE;
use beam_mcp::page::{first, short};
use beam_mcp::ToolError;
use serde_json::{json, Value};

use super::changes::Proposal;
use crate::files::{self, FileError, ModelFile};

/// What the person who starts the server decides; no tool can change it.
pub struct Settings {
    pub read_only: bool,
    /// Objects one proposal may add, change or remove.
    pub max_objects: usize,
}

pub struct Session {
    pub settings: Settings,
    file: ModelFile,
    /// The file name without its folder: that is nobody's business.
    pub name: String,
    pub editor: Editor,
    /// The ids that were repaired in the file as it is on disk: the next change saves them, too.
    pub repaired: Vec<RepairedId>,
    /// Goes up whenever the model is another one.
    pub version: u64,
    /// The file as it was when the server started.
    start: Vec<u8>,
    /// The model of `--base`.
    pub base: Option<Model>,
    pub proposals: VecDeque<Proposal>,
    /// The transactions of this session that can be undone, the newest last: number and label.
    pub transactions: Vec<(u64, String)>,
    writes: VecDeque<Instant>,
}

/// Milliseconds since 1970.
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn edit(model: Model) -> Editor {
    let mut editor = Editor::new(model, files::seed());
    editor.set_clock(now);
    editor
}

impl Session {
    pub fn open(path: &Path, base: Option<&Path>, settings: Settings) -> Result<Session, FileError> {
        let (mut file, model) = ModelFile::open(path)?;
        let base = base.map(files::open_model).transpose()?;
        let mut editor = edit(model);
        Ok(Session {
            settings,
            repaired: editor.take_repairs(),
            name: file.hide_folder(),
            start: file.bytes().to_vec(),
            file,
            editor,
            version: 1,
            base,
            proposals: VecDeque::new(),
            transactions: Vec::new(),
            writes: VecDeque::new(),
        })
    }

    /// Read the file again if someone else changed it. Says whether that happened.
    pub fn refresh(&mut self) -> Result<bool, ToolError> {
        match self.file.reload() {
            Ok(None) => Ok(false),
            Ok(Some(model)) => {
                self.editor = edit(model);
                self.repaired = self.editor.take_repairs();
                self.transactions.clear();
                self.changed();
                Ok(true)
            }
            Err(e) => Err(ToolError::new(format!("The model file changed on disk and cannot be read now: {e}"))),
        }
    }

    /// After a panic the model in memory cannot be trusted: take the one of the file.
    pub fn start_again(&mut self) {
        if let Ok(model) = archive::load(self.file.bytes()) {
            self.editor = edit(model);
        }
        self.transactions.clear();
        self.changed();
    }

    /// The model is another one now.
    fn changed(&mut self) {
        self.version += 1;
        self.proposals.clear();
    }

    /// The model as it was when the server started.
    pub fn at_start(&self) -> Result<Model, ToolError> {
        archive::load(&self.start).map_err(|e| ToolError::new(e.to_string()))
    }

    /// What `model_overview` says besides what is in the model.
    pub fn about_the_file(&self, overview: &mut Value) {
        overview["file"] = short(&self.name);
        overview["read_only"] = self.settings.read_only.into();
        if !self.repaired.is_empty() {
            overview["repaired_ids"] = json!({
                "note": "The file is damaged: these objects had no id, or that of another object. They have new ids here; the file gets them with the next change.",
                "objects": first(&self.repaired, 40, |r| json!({ "id": r.id, "was": r.was, "type": short(&r.kind), "name": short(&r.name) })),
            });
        }
    }

    pub fn count_write(&mut self) -> Result<(), ToolError> {
        let now = Instant::now();
        while self.writes.front().is_some_and(|w| now.duration_since(*w) >= Duration::from_secs(60)) {
            self.writes.pop_front();
        }
        if self.writes.len() >= WRITES_PER_MINUTE {
            return Err(ToolError::new(format!("More than {WRITES_PER_MINUTE} changes in a minute. Wait, and put several changes into one proposal.")));
        }
        self.writes.push_back(now);
        Ok(())
    }

    /// Make `model` the new state, as one transaction, and save it. Gives the transaction's number. If
    /// it cannot be saved, nothing changed.
    pub fn commit(&mut self, label: &str, author: &str, model: Model) -> Result<u64, ToolError> {
        self.editor.set_author(author);
        self.editor.replace(label, model).map_err(|e| ToolError::new(e.to_string()))?;
        if let Err(e) = self.file.save(self.editor.model()) {
            self.editor.undo();
            return Err(ToolError::new(e.to_string()));
        }
        self.changed();
        self.transactions.push((self.version, label.to_string()));
        Ok(self.version)
    }

    /// Take the newest transaction of this session back, and save.
    pub fn undo(&mut self, author: &str) -> Result<(), ToolError> {
        self.editor.set_author(author);
        self.editor.undo().ok_or_else(|| ToolError::new("There is nothing to undo."))?;
        if let Err(e) = self.file.save(self.editor.model()) {
            self.editor.redo();
            return Err(ToolError::new(e.to_string()));
        }
        self.transactions.pop();
        self.changed();
        Ok(())
    }
}
