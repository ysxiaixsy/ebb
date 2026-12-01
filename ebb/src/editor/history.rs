//! Undo and redo for the curve.
//!
//! Plain Rust with no framework code. The editor records the curve as it was
//! before each edit; undo steps back through those, redo forward again.

use std::collections::VecDeque;

/// The most steps kept. Older ones are dropped.
pub const MAX_STEPS: usize = 100;

/// A list of earlier and later versions of something, for undo and redo.
#[derive(Clone, Debug)]
pub struct History<T> {
    /// Oldest at the front, newest at the back.
    undo: VecDeque<T>,
    /// Newest redo step at the back.
    redo: Vec<T>,
}

impl<T: Clone + PartialEq> History<T> {
    pub fn new() -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }

    /// Records `before`, the state just before an edit. Clears the redo list.
    /// Does nothing if `before` equals the last recorded state. Keeps at most
    /// [`MAX_STEPS`] states, dropping the oldest.
    pub fn record(&mut self, before: T) {
        if self.undo.back() == Some(&before) {
            return;
        }
        self.redo.clear();
        self.push_undo(before);
    }

    /// Steps back: returns the state to show instead of `current`, and
    /// remembers `current` for redo. `None` if there is nothing to undo.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let previous = self.undo.pop_back()?;
        self.redo.push(current);
        Some(previous)
    }

    /// Steps forward again: returns the state to show instead of `current`,
    /// and remembers `current` for undo. `None` if there is nothing to redo.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo.pop()?;
        self.push_undo(current);
        Some(next)
    }

    /// Pushes onto the undo list, dropping the oldest steps past the cap.
    fn push_undo(&mut self, state: T) {
        self.undo.push_back(state);
        while self.undo.len() > MAX_STEPS {
            self.undo.pop_front();
        }
    }
}

impl<T: Clone + PartialEq> Default for History<T> {
    fn default() -> Self {
        Self::new()
    }
}
