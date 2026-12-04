//! One shared undo/redo history for confirmed document edits.
//!
//! History stores whole documents (source plus material rules), not diffs. A
//! document is small enough (a few kilobytes) that snapshots are simpler and
//! impossible to desynchronise. Only confirmed edits are recorded: live
//! previews, camera moves, playhead changes, typed drafts and the in-progress
//! flight session never reach this module.

use crate::material::MaterialRule;

/// One confirmed state of the project document.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentSnapshot {
    pub source: String,
    pub materials: Vec<MaterialRule>,
}

/// How many confirmed states are kept. The oldest entry is dropped first.
pub const MAX_ENTRIES: usize = 80;

#[derive(Clone, Debug)]
pub struct History {
    entries: Vec<DocumentSnapshot>,
    cursor: usize,
}

impl History {
    pub fn new(baseline: DocumentSnapshot) -> Self {
        Self {
            entries: vec![baseline],
            cursor: 0,
        }
    }

    /// Starts a new history at `baseline`, for example after opening a project.
    pub fn reset(&mut self, baseline: DocumentSnapshot) {
        *self = Self::new(baseline);
    }

    /// Records a confirmed edit after the current position and drops the redo
    /// tail. An edit identical to the current state adds nothing, so repeated
    /// confirmations of the same value are one step, not many.
    pub fn push(&mut self, snapshot: DocumentSnapshot) {
        if self.entries.get(self.cursor) == Some(&snapshot) {
            return;
        }
        self.entries.truncate(self.cursor + 1);
        self.entries.push(snapshot);
        if self.entries.len() > MAX_ENTRIES {
            self.entries.remove(0);
        }
        self.cursor = self.entries.len() - 1;
    }

    /// Replaces the current state, used to keep one burst of typing in a single
    /// field a single undo step. The entry itself must already exist.
    pub fn replace_current(&mut self, snapshot: DocumentSnapshot) {
        if let Some(entry) = self.entries.get_mut(self.cursor) {
            *entry = snapshot;
        }
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.entries.len()
    }

    pub fn undo(&mut self) -> Option<&DocumentSnapshot> {
        if !self.can_undo() {
            return None;
        }
        self.cursor -= 1;
        self.entries.get(self.cursor)
    }

    pub fn redo(&mut self) -> Option<&DocumentSnapshot> {
        if !self.can_redo() {
            return None;
        }
        self.cursor += 1;
        self.entries.get(self.cursor)
    }

    pub fn current(&self) -> &DocumentSnapshot {
        &self.entries[self.cursor]
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(marker: &str) -> DocumentSnapshot {
        DocumentSnapshot {
            source: marker.to_string(),
            materials: vec![MaterialRule {
                name: "cyan".to_string(),
                source: "color = vec3(0.0, 0.5, 1.0);\nemission = 1.0;".to_string(),
            }],
        }
    }

    #[test]
    fn a_fresh_history_has_nothing_to_undo_or_redo() {
        let history = History::new(snapshot("start"));

        assert!(!history.can_undo());
        assert!(!history.can_redo());
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn undo_walks_back_one_confirmed_edit_at_a_time_and_redo_returns_it() {
        let mut history = History::new(snapshot("start"));
        history.push(snapshot("moved"));

        assert_eq!(history.undo().unwrap().source, "start");
        assert!(!history.can_undo());
        assert_eq!(history.redo().unwrap().source, "moved");
        assert!(!history.can_redo());
    }

    #[test]
    fn a_new_edit_after_undo_drops_the_redo_tail() {
        let mut history = History::new(snapshot("start"));
        history.push(snapshot("first"));
        history.undo();
        history.push(snapshot("second"));

        assert!(!history.can_redo());
        assert_eq!(history.len(), 2);
        assert_eq!(history.current().source, "second");
    }

    #[test]
    fn replacing_the_current_state_keeps_the_step_count() {
        let mut history = History::new(snapshot("start"));
        history.push(snapshot("first key"));
        history.replace_current(snapshot("first key and more"));

        assert_eq!(history.len(), 2);
        assert_eq!(history.undo().unwrap().source, "start");
    }

    #[test]
    fn pushing_the_current_state_again_is_not_a_new_step() {
        let mut history = History::new(snapshot("start"));
        history.push(snapshot("start"));
        history.push(snapshot("once"));
        history.push(snapshot("once"));

        assert_eq!(history.len(), 2);
        assert_eq!(history.undo().unwrap().source, "start");
    }

    #[test]
    fn the_oldest_entries_are_dropped_at_the_limit() {
        let mut history = History::new(snapshot("0"));
        for index in 1..=(MAX_ENTRIES + 10) {
            history.push(snapshot(&index.to_string()));
        }

        assert_eq!(history.len(), MAX_ENTRIES);
        while history.can_undo() {
            history.undo();
        }
        assert_eq!(history.current().source, "11");
    }
}
