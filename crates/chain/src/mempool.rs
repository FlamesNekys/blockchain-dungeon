use std::collections::{BTreeMap, btree_map::Entry};

use game::PlayerId;

use crate::{ChainState, Transaction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Added,
    Duplicate,
    Conflict,
}

#[derive(Debug, Default)]
pub struct Mempool {
    // Пары сравниваются сначала по игроку, потом по номеру хода, поэтому обход
    // идёт ровно в порядке сборки блока и одинаков на всех узлах.
    waiting: BTreeMap<(PlayerId, u64), Transaction>,
}

fn key(transaction: &Transaction) -> (PlayerId, u64) {
    (transaction.sender, transaction.nonce)
}

impl Mempool {
    #[must_use]
    pub fn new() -> Mempool {
        Mempool::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.waiting.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    #[must_use]
    pub fn contains(&self, transaction: &Transaction) -> bool {
        self.waiting.get(&key(transaction)) == Some(transaction)
    }

    pub fn transactions(&self) -> impl Iterator<Item = &Transaction> {
        self.waiting.values()
    }

    pub fn insert(&mut self, transaction: Transaction) -> Admission {
        match self.waiting.entry(key(&transaction)) {
            Entry::Vacant(slot) => {
                slot.insert(transaction);
                Admission::Added
            }
            Entry::Occupied(slot) if slot.get() == &transaction => Admission::Duplicate,
            Entry::Occupied(_) => Admission::Conflict,
        }
    }

    pub fn remove(&mut self, transaction: &Transaction) -> bool {
        if self.contains(transaction) {
            self.waiting.remove(&key(transaction));
            true
        } else {
            false
        }
    }

    #[must_use]
    pub fn select(&self, state: &ChainState, limit: usize) -> Vec<Transaction> {
        let mut selected = Vec::new();
        let mut current: Option<(PlayerId, u64)> = None;
        for (&(player, nonce), transaction) in &self.waiting {
            if selected.len() >= limit {
                break;
            }
            let expected = match current {
                Some((current_player, next)) if current_player == player => next,
                _ => state.next_nonce(player),
            };
            let next = if nonce == expected {
                selected.push(transaction.clone());
                expected.saturating_add(1)
            } else {
                expected
            };
            current = Some((player, next));
        }
        selected
    }

    pub fn reconcile(
        &mut self,
        returned: impl IntoIterator<Item = Transaction>,
        state: &ChainState,
    ) {
        for transaction in returned {
            self.insert(transaction);
        }
        self.waiting
            .retain(|&(player, nonce), _| nonce >= state.next_nonce(player));
    }
}
