use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap},
    ops::Deref,
    sync::Arc,
};

use game::{GameState, PlayerId};
use thiserror::Error;

use crate::{
    Block, BlockHeader, ChainError::WrongTxRoot, ChainState, Encode, Hash, Storage, StorageError,
    Transaction, TxError, rules::Rule,
};

#[derive(Debug, PartialEq, Eq, Clone, Error)]
pub enum ChainError {
    #[error("первый блок хранилища не начальный")]
    BadGenesis,
    #[error("неизвестный родитель: {0}")]
    UnknownParent(Hash),
    #[error("блок уже существует: {0}")]
    AlreadyKnown(Hash),
    #[error("количество нулевых битов неверное, ожидалось: {required}, получили: {got}")]
    NotEnoughWork { required: u32, got: u32 },
    #[error("неверная высота, ожидалось {expected} получил {got}")]
    WrongHeight { expected: u64, got: u64 },
    #[error("неверный корень транзакции")]
    WrongTxRoot,
    #[error("неверный корень состояния")]
    WrongStateRoot,
    #[error("транзакция {index} отклонена: {source}")]
    Transaction { index: usize, source: TxError },
    #[error("{index} {rule} {reason}")]
    Rule {
        index: usize,
        rule: String,
        reason: String,
    },
    #[error("отказ хранилища: {0}")]
    Storage(#[from] StorageError),
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Outcome {
    Extended,
    SideBranch,
    Reorganized {
        removed: Vec<Hash>,
        added: Vec<Hash>,
    },
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Rejected {
    pub transaction: Transaction,
    pub reason: ChainError,
}

pub struct Ledger<S: Storage> {
    storage: S,
    rules: Vec<Box<dyn Rule>>,
    entries: Vec<Entry>,
    index: HashMap<Hash, BlockId>,
    tip: BlockId,
    difficulty: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BlockId(usize);

struct Entry {
    hash: Hash,
    parent: Option<BlockId>,
    height: u64,
    state: Arc<ChainState>,
}

impl<S: Storage> Ledger<S> {
    /// Создаёт родительский журнал
    ///
    /// # Errors
    /// Возвращает `ChainError` при неверных полях блока
    pub fn new(storage: S) -> Result<Ledger<S>, ChainError> {
        Ledger::with_rules(storage, Vec::new())
    }

    /// Создаёт родительский журнал с правилами
    ///
    /// # Errors
    /// Возвращает `ChainError` при неверных полях блока
    pub fn with_rules(storage: S, rules: Vec<Box<dyn Rule>>) -> Result<Ledger<S>, ChainError> {
        Ledger::with_settings(storage, rules, 0)
    }

    /// Создаёт родительский журнал с настройками
    ///
    /// # Errors
    /// Возвращает `ChainError` при неверных полях блока
    pub fn with_settings(
        storage: S,
        rules: Vec<Box<dyn Rule>>,
        difficulty: u32,
    ) -> Result<Ledger<S>, ChainError> {
        let genesis = Block::genesis();
        let root = Entry {
            hash: genesis.hash(),
            parent: None,
            height: 0,
            state: Arc::new(ChainState::genesis()),
        };
        let mut ledger = Ledger {
            storage,
            rules,
            difficulty,
            index: HashMap::from([(root.hash, BlockId(0))]),
            entries: vec![root],
            tip: BlockId(0),
        };
        match ledger.storage.get_at(0) {
            None => ledger.storage.put(genesis)?,
            Some(first) if *first == genesis => {}
            Some(_) => return Err(ChainError::BadGenesis),
        }
        for position in 1..ledger.storage().len() {
            let Some(block) = ledger.storage.get_at(position) else {
                break;
            };
            let entry = ledger.validate(block)?;
            ledger.attach(entry);
        }
        Ok(ledger)
    }

    fn entry(&self, id: BlockId) -> &Entry {
        &self.entries[id.0]
    }

    /// Добавляет блок в журнал
    ///
    /// # Errors
    /// `AlreadyKnown`, `UnknownParent`; `Storage`, если отказало хранилище.
    pub fn add_block(&mut self, block: Block) -> Result<Outcome, ChainError> {
        let entry = self.validate(&block)?;
        self.storage.put(block)?;
        Ok(self.attach(entry))
    }

    #[must_use]
    pub fn build_block_on(
        &self,
        parent: &Hash,
        candidates: &[Transaction],
    ) -> Option<(Block, Vec<Rejected>)> {
        let &id = self.index.get(parent)?;
        Some(self.assemble(self.entry(id), candidates))
    }

    #[must_use]
    pub fn difficulty(&self) -> u32 {
        self.difficulty
    }

    #[must_use]
    fn assemble(&self, parent: &Entry, candidates: &[Transaction]) -> (Block, Vec<Rejected>) {
        let mut state = parent.state.deref().to_owned();
        let mut included: Vec<Transaction> = Vec::new();
        let mut rejected = Vec::new();
        for tx in candidates {
            let index = included.len();
            let applied = self
                .check_rules(state.game(), &included, index, tx)
                .and_then(|()| {
                    state
                        .apply(tx)
                        .map_err(|source| ChainError::Transaction { index, source })
                });
            match applied {
                Ok(_) => included.push(tx.clone()),
                Err(err) => {
                    rejected.push(Rejected {
                        transaction: tx.clone(),
                        reason: err,
                    });
                }
            }
        }
        let header = BlockHeader {
            parent: parent.hash,
            height: parent.height.saturating_add(1),
            state_root: state.digest(),
            tx_root: Block::tx_root(&included),
            nonce: 0,
        };
        (Block::new(header, included), rejected)
    }

    #[must_use]
    pub fn build_block(&self, candidates: &[Transaction]) -> (Block, Vec<Rejected>) {
        self.assemble(self.entry(self.tip), candidates)
    }

    #[must_use]
    pub fn transactions_in(&self, blocks: &[Hash]) -> Vec<Transaction> {
        blocks
            .iter()
            .filter_map(|hash| self.storage.get(hash))
            .flat_map(|block| block.transactions().iter().cloned())
            .collect()
    }

    #[must_use]
    pub fn tip(&self) -> Hash {
        self.entry(self.tip).hash
    }

    #[must_use]
    pub fn height(&self) -> u64 {
        self.entry(self.tip).height
    }

    #[must_use]
    pub fn state(&self) -> &ChainState {
        &self.entry(self.tip).state
    }

    #[must_use]
    pub fn state_at(&self, hash: &Hash) -> Option<&ChainState> {
        let position = self.index.get(hash)?;
        Some(&self.entry(*position).state)
    }

    #[must_use]
    pub fn contains(&self, hash: &Hash) -> bool {
        self.index.contains_key(hash)
    }

    #[must_use]
    pub fn storage(&self) -> &S {
        &self.storage
    }

    fn check_rules(
        &self,
        game: &GameState,
        earlier: &[Transaction],
        index: usize,
        tx: &Transaction,
    ) -> Result<(), ChainError> {
        for rule in &self.rules {
            rule.check(game, earlier, tx)
                .map_err(|err| ChainError::Rule {
                    index,
                    rule: rule.name().to_owned(),
                    reason: err,
                })?;
        }
        Ok(())
    }

    /// Проверяет поля блока
    ///
    /// # Errors
    /// Возвращает `ChainError` при неверных полях блока
    fn validate(&self, block: &Block) -> Result<Entry, ChainError> {
        let header = block.header();
        let hash = block.hash();
        if self.index.contains_key(&hash) {
            return Err(ChainError::AlreadyKnown(hash));
        }
        let got = hash.leading_zero_bits();
        if got < self.difficulty {
            return Err(ChainError::NotEnoughWork {
                required: self.difficulty,
                got,
            });
        }
        let parent_id = self
            .index
            .get(&header.parent)
            .copied()
            .ok_or(ChainError::UnknownParent(header.parent))?;
        let parent = self.entry(parent_id);
        let expected_height = parent.height.checked_add(1);
        if expected_height != Some(header.height) {
            return Err(ChainError::WrongHeight {
                expected: parent.height + 1,
                got: header.height,
            });
        }
        if Block::tx_root(block.transactions()) != header.tx_root {
            return Err(WrongTxRoot);
        }
        let state = if block.transactions().is_empty() {
            Arc::clone(&parent.state)
        } else {
            let mut state = ChainState::clone(&parent.state);
            for (index, tx) in block.transactions().iter().enumerate() {
                self.check_rules(
                    state.game(),
                    block.transactions().get(..index).unwrap_or_default(),
                    index,
                    tx,
                )?;
                state
                    .apply(tx)
                    .map_err(|source| ChainError::Transaction { index, source })?;
            }
            Arc::new(state)
        };

        if state.digest() != header.state_root {
            return Err(ChainError::WrongStateRoot);
        }
        Ok(Entry {
            hash,
            parent: Some(parent_id),
            height: header.height,
            state,
        })
    }

    fn attach(&mut self, entry: Entry) -> Outcome {
        let old_tip = self.tip;
        let old = self.entry(old_tip);
        let is_extension = entry.parent == Some(old_tip);
        let is_better = (entry.height, Reverse(entry.hash)) > (old.height, Reverse(old.hash));
        let id = BlockId(self.entries.len());
        self.index.insert(entry.hash, id);
        self.entries.push(entry);
        if is_extension {
            self.tip = id;
            Outcome::Extended
        } else if is_better {
            let (removed, added) = self.fork_paths(old_tip, id);
            self.tip = id;
            Outcome::Reorganized { removed, added }
        } else {
            Outcome::SideBranch
        }
    }

    fn fork_paths(&self, mut old: BlockId, mut new: BlockId) -> (Vec<Hash>, Vec<Hash>) {
        let mut removed = Vec::new();
        let mut added = Vec::new();
        while old != new {
            let old_entry = self.entry(old);
            let new_entry = self.entry(new);
            if new_entry.height >= old_entry.height {
                added.push(new_entry.hash);
                let Some(parent) = new_entry.parent else {
                    break;
                };
                new = parent;
            } else {
                removed.push(old_entry.hash);
                let Some(parent) = old_entry.parent else {
                    break;
                };
                old = parent;
            }
        }
        added.reverse();
        (removed, added)
    }

    #[must_use]
    pub fn ancestors(&self, from: Hash) -> Ancestors<'_, S> {
        Ancestors {
            storage: &self.storage,
            next: Some(from),
        }
    }

    #[must_use]
    pub fn block_at_height(&self, height: u64) -> Option<&Block> {
        self.ancestors(self.tip())
            .find(|block| block.header().height == height)
    }

    #[must_use]
    pub fn common_ancestor(&self, first: Hash, second: Hash) -> Option<Hash> {
        let seen: BTreeSet<Hash> = self.ancestors(first).map(Block::hash).collect();
        self.ancestors(second)
            .map(Block::hash)
            .find(|hash| seen.contains(hash))
    }

    pub fn transactions_of(&self, player: PlayerId) -> impl Iterator<Item = &Transaction> {
        self.ancestors(self.tip())
            .flat_map(|block| block.transactions().iter().rev())
            .filter(move |tx| tx.sender == player)
    }
}

pub struct Ancestors<'a, S: Storage> {
    storage: &'a S,
    next: Option<Hash>,
}

impl<'a, S: Storage> Iterator for Ancestors<'a, S> {
    type Item = &'a Block;

    fn next(&mut self) -> Option<Self::Item> {
        let hash = self.next.take()?;
        let block = self.storage.get(&hash)?;
        if block.header().height != 0 {
            self.next = Some(block.header().parent);
        }
        Some(block)
    }
}
