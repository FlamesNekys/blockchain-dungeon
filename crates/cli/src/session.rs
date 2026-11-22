use chain::{ChainError, Ledger, Storage, Transaction};
use game::Event;

use crate::Command;

pub struct Session<S: Storage> {
    ledger: Ledger<S>,
}

impl<S: Storage> Session<S> {
    /// # Errors
    ///
    /// [`ChainError`], если блоки в хранилище не складываются в правильную цепочку.
    pub fn new(storage: S) -> Result<Session<S>, ChainError> {
        Ok(Self {
            ledger: Ledger::new(storage)?,
        })
    }

    #[must_use]
    pub fn ledger(&self) -> &Ledger<S> {
        &self.ledger
    }

    /// # Errors
    ///
    /// Те же, что у [`Session::submit`].
    pub fn play(&mut self, command: Command) -> Result<Vec<Event>, ChainError> {
        let nonce = self.ledger.state().next_nonce(command.who);
        self.submit(Transaction {
            sender: command.who,
            nonce,
            action: command.action,
        })
    }

    /// # Errors
    ///
    /// [`ChainError::Transaction`], если правила игры или цепочки отклоняют транзакцию;
    /// ошибка хранилища, если блок не удалось сохранить.
    pub fn submit(&mut self, transaction: Transaction) -> Result<Vec<Event>, ChainError> {
        let mut preview = self.ledger().state().clone();
        let events = preview
            .apply(&transaction)
            .map_err(|err| ChainError::Transaction {
                index: 0,
                source: err,
            })?;
        let (block, rejected) = self.ledger.build_block(&[transaction]);
        if let Some(first) = rejected.into_iter().next() {
            return Err(first.reason);
        }
        self.ledger.add_block(block)?;
        Ok(events)
    }
}
