//! What the site answered in this run, so that nothing known is asked again: the same episode after
//! leaving and opening it, the same title for its next episode.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// A bounded memory, the oldest answer forgotten first.
#[derive(Debug)]
pub(crate) struct AnswerMemory<K, V> {
    most: usize,
    answers: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K: Clone + Eq + Hash, V: Clone> AnswerMemory<K, V> {
    /// A memory for `most` answers.
    pub(crate) fn new(most: usize) -> Self {
        Self {
            most,
            answers: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(crate) fn get(&self, key: &K) -> Option<V> {
        self.answers.get(key).cloned()
    }

    pub(crate) fn put(&mut self, key: K, answer: V) {
        if self.answers.insert(key.clone(), answer).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > self.most {
            if let Some(oldest) = self.order.pop_front() {
                self.answers.remove(&oldest);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_the_oldest_answer_goes_first_and_a_new_one_replaces_the_old() {
        let mut memory = AnswerMemory::new(2);
        memory.put(1, "one");
        memory.put(2, "two");
        memory.put(1, "one again");
        assert_eq!(memory.get(&1), Some("one again"));
        memory.put(3, "three");
        assert_eq!(memory.get(&1), None, "written first, though renewed since");
        assert_eq!(
            (memory.get(&2), memory.get(&3)),
            (Some("two"), Some("three"))
        );
        assert_eq!(memory.answers.len(), memory.order.len());
    }
}
