//! Undo and redo over project snapshots. Each change is a labelled step; a burst of the same kind of
//! change merges into one (typing into one text). A new change after an undo drops the steps ahead.

use std::time::{Duration, Instant};

const MERGE: Duration = Duration::from_millis(600);
const LIMIT: usize = 100;

pub struct History<T> {
    steps: Vec<T>,
    index: usize,
    last: Option<(Instant, String)>,
}

impl<T> History<T> {
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self { steps: vec![value], index: 0, last: Some((Instant::now(), label.into())) }
    }

    pub fn value(&self) -> &T {
        &self.steps[self.index]
    }

    pub fn set(&mut self, value: T, label: impl Into<String>) {
        self.set_at(value, label.into(), Instant::now());
    }

    fn set_at(&mut self, value: T, label: String, now: Instant) {
        let merge = self.last.as_ref().is_some_and(|(at, l)| *l == label && now.duration_since(*at) < MERGE);
        self.last = Some((now, label));
        self.steps.truncate(self.index + 1);
        if merge && self.index > 0 {
            self.steps[self.index] = value;
        } else {
            self.steps.push(value);
        }
        if self.steps.len() > LIMIT {
            self.steps.drain(..self.steps.len() - LIMIT);
        }
        self.index = self.steps.len() - 1;
    }

    pub fn each_mut(&mut self, f: impl FnMut(&mut T)) {
        self.steps.iter_mut().for_each(f);
    }

    pub fn go(&mut self, index: usize) {
        self.last = None;
        self.index = index.min(self.steps.len() - 1);
    }

    pub fn can_undo(&self) -> bool {
        self.index > 0
    }

    pub fn can_redo(&self) -> bool {
        self.index + 1 < self.steps.len()
    }

    pub fn undo(&mut self) {
        if self.can_undo() {
            self.go(self.index - 1);
        }
    }

    pub fn redo(&mut self) {
        if self.can_redo() {
            self.go(self.index + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_of_one_kind_is_one_step() {
        let mut h = History::new(0, "open");
        let t = Instant::now();
        h.set_at(1, "type".into(), t);
        h.set_at(2, "type".into(), t + Duration::from_millis(100));
        h.set_at(3, "delete".into(), t + Duration::from_millis(200));
        assert_eq!(*h.value(), 3);
        h.undo();
        assert_eq!(*h.value(), 2);
        h.set_at(9, "type".into(), t + Duration::from_secs(5));
        assert!(!h.can_redo());
        h.undo();
        assert_eq!(*h.value(), 2);
        h.undo();
        assert_eq!(*h.value(), 0);
        assert!(!h.can_undo());
    }
}
