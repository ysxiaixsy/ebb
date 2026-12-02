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

    /// Only tests ask so far.
    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_then_redo_round_trips() {
        let mut h = History::new();
        // Edit 1 -> 2.
        h.record(1);
        let current = 2;

        let back = h.undo(current).unwrap();
        assert_eq!(back, 1);
        let forward = h.redo(back).unwrap();
        assert_eq!(forward, 2);
        assert_eq!(h.undo(forward), Some(1));
    }

    #[test]
    fn undo_with_nothing_returns_none() {
        let mut h: History<String> = History::new();
        let current = String::from("curve");
        assert_eq!(h.undo(current.clone()), None);
        assert_eq!(current, "curve");
        assert!(!h.can_redo(), "a failed undo must not fill the redo list");
        assert_eq!(h.redo(current), None);
    }

    #[test]
    fn recording_after_undo_clears_redo() {
        let mut h = History::new();
        h.record(1);
        h.record(2);
        let current = h.undo(3).unwrap();
        assert!(h.can_redo());

        h.record(current);
        assert!(!h.can_redo());
        assert_eq!(h.redo(4), None);
    }

    #[test]
    fn equal_consecutive_records_are_skipped() {
        let mut h = History::new();
        h.record(String::from("a"));
        h.record(String::from("a"));
        h.record(String::from("a"));

        assert_eq!(h.undo(String::from("b")), Some(String::from("a")));
        assert!(!h.can_undo());
    }

    #[test]
    fn equal_record_does_not_clear_redo() {
        let mut h = History::new();
        h.record(1);
        h.record(2);
        let current = h.undo(3).unwrap(); // current = 2, undo top = 1
        h.record(1);
        assert!(h.can_redo());
        assert_eq!(h.redo(current), Some(3));
    }

    #[test]
    fn keeps_only_the_newest_max_steps() {
        let mut h = History::new();
        let total = MAX_STEPS as i32 + 25;
        for i in 0..total {
            h.record(i);
        }

        let mut current = total;
        let mut steps = 0;
        while let Some(prev) = h.undo(current) {
            assert_eq!(prev, current - 1);
            current = prev;
            steps += 1;
        }
        assert_eq!(steps, MAX_STEPS);
        assert!(steps >= 50, "the spec asks for at least 50 undo steps");
        // The oldest kept state is the first of the newest MAX_STEPS.
        assert_eq!(current, total - MAX_STEPS as i32);
    }

    #[test]
    fn redo_after_several_undos_restores_in_order() {
        let mut h = History::new();
        // States 0 -> 1 -> 2 -> 3 -> 4, recording each before-state.
        for i in 0..4 {
            h.record(i);
        }
        let mut current = 4;
        for expected in (0..4).rev() {
            current = h.undo(current).unwrap();
            assert_eq!(current, expected);
        }
        assert!(!h.can_undo());

        for expected in 1..=4 {
            current = h.redo(current).unwrap();
            assert_eq!(current, expected);
        }
        assert!(!h.can_redo());
        assert_eq!(h.undo(current), Some(3));
    }

    #[test]
    fn redo_keeps_the_undo_list_capped() {
        let mut h = History::new();
        for i in 0..MAX_STEPS as i32 {
            h.record(i);
        }
        let current = h.undo(1000).unwrap();
        h.redo(current).unwrap();

        let mut current = 1000;
        let mut steps = 0;
        while let Some(prev) = h.undo(current) {
            current = prev;
            steps += 1;
        }
        assert_eq!(steps, MAX_STEPS);
    }

    #[test]
    fn flags_follow_the_lists() {
        let mut h = History::new();
        assert!(!h.can_undo());
        assert!(!h.can_redo());

        h.record(1);
        assert!(h.can_undo());
        assert!(!h.can_redo());

        let current = h.undo(2).unwrap();
        assert!(!h.can_undo());
        assert!(h.can_redo());

        h.redo(current).unwrap();
        assert!(h.can_undo());
        assert!(!h.can_redo());
    }

    #[test]
    fn default_is_empty() {
        let h: History<i32> = History::default();
        assert!(!h.can_undo());
        assert!(!h.can_redo());
    }
}
