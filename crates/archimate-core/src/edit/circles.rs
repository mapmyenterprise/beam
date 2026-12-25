//! No change makes a relationship or a connection end at itself, directly or over others (backlog 178).
//!
//! Archi refuses the direct case (`ArchimateModelUtils.hasDirectRelationship`). The longer one it allows, and
//! breaks: the connections are gone from the view and from the saved file, and it cannot open that file again
//! (knowledge/archi-internals/commands-and-editing.md §4.3, `tests/probe-connection-circles.ajs`). Beam refuses both.
//!
//! The check looks at the model after the change and takes the change back, so it covers every way in: a command
//! of the user, a script or a program, a command run again on a model others changed meanwhile, the undo of one
//! user's change in a shared model, a script run or an import merged into one.
//!
//! What was accepted before stays: a log that runs again (a working copy, a model on a server) is not checked, the
//! model must still open. Nor is a whole model that replaces this one (an import, an older state). Nothing in it is
//! lost, the file has every connection of a circle (`nesting.rs`), and giving one of them another end resolves it.

use super::*;

fn ends<'a>(at: Indexed<'a>, id: &str) -> impl Iterator<Item = &'a str> {
    let ends = match at.connection(id) {
        Some((_, _, c)) => Some([&c.source, &c.target]),
        None => at.relationship(id).map(|r| [&r.source, &r.target]),
    };
    ends.into_iter().flatten().map(String::as_str)
}

/// Is `from` the connection or relationship `id`, or does it start or end at it, directly or over others?
pub(super) fn reaches(at: Indexed, from: &str, id: &str) -> bool {
    let mut todo = vec![from];
    let mut seen = HashSet::new();
    while let Some(x) = todo.pop() {
        if x == id {
            return true;
        }
        if seen.insert(x) {
            todo.extend(ends(at, x));
        }
    }
    false
}

impl Editor {
    /// Refuse `applied`, which just ran, if one of the ends it set closes a circle. The caller takes it back.
    pub(super) fn check_circles(&self, applied: &[Op]) -> Result<(), EditError> {
        if self.trusting {
            return Ok(());
        }
        let at = self.indexed();
        let ended = applied.iter().filter_map(|op| match op {
            Op::SetEnds { id, .. } | Op::MoveConnectionEnd { id, .. } => Some(id),
            Op::InsertConnection { connection, .. } => Some(&connection.common.id),
            Op::InsertItem { item: Item::Relationship(r), .. } => Some(&r.common.id),
            _ => None,
        });
        match ended.into_iter().find(|id| ends(at, id).any(|end| reaches(at, end, id))) {
            Some(id) => Err(EditError::Circle { id: id.clone() }),
            None => Ok(()),
        }
    }

    /// Run `f` without that check: for what was accepted before.
    pub(super) fn trusted<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::replace(&mut self.trusting, true);
        let done = f(self);
        self.trusting = before;
        done
    }
}
