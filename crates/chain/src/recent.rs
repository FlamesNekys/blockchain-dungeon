use std::collections::HashSet;

use crate::{Hash, RingBuffer};

pub struct Recent<const N: usize> {
    order: RingBuffer<Hash, N>,
    // Мы не итерируемся по массиву, а хотим моментально проверить наличие в нем значения
    known: HashSet<Hash>,
}

impl<const N: usize> Recent<N> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            order: RingBuffer::new(),
            known: HashSet::new(),
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    #[must_use]
    pub fn contains(&self, hash: &Hash) -> bool {
        self.known.contains(hash)
    }

    pub fn insert(&mut self, hash: Hash) -> bool {
        if self.contains(&hash) {
            return false;
        }
        if self.order.is_full()
            && let Some(oldest) = self.order.pop_front()
        {
            self.known.remove(&oldest);
        }
        if self.order.push_back(hash).is_err() {
            return false;
        }
        self.known.insert(hash);
        true
    }
}

impl<const N: usize> Default for Recent<N> {
    fn default() -> Self {
        Self::new()
    }
}
