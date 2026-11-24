use std::{
    mem::DropGuard,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
};

use thiserror::Error;

use crate::{
    Admission::{self},
    Block, ChainError, Encode, Hash, KeyRing, Ledger, Mempool, Outcome, SignedTransaction, Storage,
    Transaction, mine_block,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineConfig {
    pub difficulty: u32,
    pub miner_threads: usize,
    pub queue: usize,
    pub block_limit: usize,
    pub waiting_limit: usize,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            difficulty: 8,
            miner_threads: 2,
            queue: 64,
            block_limit: 16,
            waiting_limit: 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SubmitError {
    #[error("вход конвейера заполнен")]
    Full,
    #[error("конвейер остановлен")]
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub height: u64,
    pub tip: Hash,
    pub state_root: Hash,
    pub waiting: usize,
    pub refused_signatures: u64,
    pub refused_transactions: u64,
}

pub struct Report<S: Storage> {
    pub ledger: Ledger<S>,
    pub waiting: Vec<Transaction>,
    pub refused_signatures: u64,
    pub refused_transactions: u64,
}

enum Request {
    Transaction(Transaction),
    BadSignature,
    Mined(Option<Block>),
    Status(SyncSender<Status>),
    Stop,
}

pub struct Pipeline<S: Storage> {
    parts: DropGuard<Parts<S>, fn(Parts<S>)>,
}

struct Parts<S: Storage> {
    input: SyncSender<SignedTransaction>,
    requests: SyncSender<Request>,
    verifier: JoinHandle<()>,
    owner: JoinHandle<Report<S>>,
    miner: JoinHandle<()>,
}

impl<S: Storage> Parts<S> {
    fn stop(self) -> Option<Report<S>> {
        let Parts {
            input,
            requests,
            verifier,
            owner,
            miner,
        } = self;
        drop(input);
        let verifier = verifier.join();
        let _ = requests.send(Request::Stop);
        let owner = owner.join();
        let miner = miner.join();
        match (verifier, owner, miner) {
            (Ok(()), Ok(report), Ok(())) => Some(report),
            _ => None,
        }
    }
}

fn stop_forgotten<S: Storage>(parts: Parts<S>) {
    drop(parts.stop());
}

impl<S: Storage + Send + 'static> Pipeline<S> {
    /// Создаёт журнал с настройками и конкурентную систему расчёта и проверки блоков
    ///
    /// # Errors
    /// Возвращает `ChainError` при неверных настройках конфига
    pub fn start(
        storage: S,
        keys: KeyRing,
        config: PipelineConfig,
    ) -> Result<Pipeline<S>, ChainError> {
        let ledger = Ledger::with_settings(storage, Vec::new(), config.difficulty)?;
        let (input, input_rx) = mpsc::sync_channel(config.queue);
        let (requests, requests_rx) = mpsc::sync_channel(config.queue);
        let (jobs, jobs_rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));

        let verifier = {
            let requests = requests.clone();
            thread::spawn(move || run_verifier(&keys, input_rx, &requests))
        };
        let miner = {
            let requests = requests.clone();
            let stop = Arc::clone(&stop);
            thread::spawn(move || run_miner(jobs_rx, &requests, &stop, config))
        };
        let owner = Owner {
            ledger,
            mempool: Mempool::new(),
            jobs,
            stop,
            config,
            is_mining: false,
            refused_signatures: 0,
            refused_transactions: 0,
        };
        let owner = thread::spawn(move || owner.run(requests_rx));
        let parts = Parts {
            input,
            requests,
            verifier,
            owner,
            miner,
        };
        Ok(Pipeline {
            parts: DropGuard::new(parts, stop_forgotten),
        })
    }
}

impl<S: Storage> Pipeline<S> {
    /// Публикует новую задачу
    ///
    /// # Errors
    /// Возвращает [`SubmitError::Closed`] если конвейер остановлен
    pub fn submit(&self, signed: SignedTransaction) -> Result<(), SubmitError> {
        self.parts
            .input
            .send(signed)
            .map_err(|_| SubmitError::Closed)
    }

    /// Совершает попытку публикации задачи
    ///
    /// # Errors
    /// Возвращает [`SubmitError::Full`] если конвейер переполнен и [`SubmitError::Closed`] если конвейер уже закрыт
    pub fn try_submit(&self, signed: SignedTransaction) -> Result<(), SubmitError> {
        self.parts.input.try_send(signed).map_err(|err| match err {
            TrySendError::Full(_) => SubmitError::Full,
            TrySendError::Disconnected(_) => SubmitError::Closed,
        })
    }

    #[must_use]
    pub fn status(&self) -> Option<Status> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.parts.requests.send(Request::Status(reply)).ok()?;
        answer.recv().ok()
    }

    #[must_use]
    pub fn shutdown(self) -> Option<Report<S>> {
        DropGuard::dismiss(self.parts).stop()
    }
}

fn run_verifier(
    keys: &KeyRing,
    input: Receiver<SignedTransaction>,
    requests: &SyncSender<Request>,
) {
    for signed in input {
        let request = match keys.verify(&signed) {
            Ok(()) => Request::Transaction(signed.transaction),
            Err(_) => Request::BadSignature,
        };
        if requests.send(request).is_err() {
            break;
        }
    }
}

fn run_miner(
    jobs: Receiver<Block>,
    requests: &SyncSender<Request>,
    stop: &AtomicBool,
    config: PipelineConfig,
) {
    for block in jobs {
        let mined = mine_block(&block, config.difficulty, config.miner_threads, stop);
        if requests.send(Request::Mined(mined)).is_err() {
            break;
        }
    }
}

struct Owner<S: Storage> {
    ledger: Ledger<S>,
    mempool: Mempool,
    jobs: SyncSender<Block>,
    stop: Arc<AtomicBool>,
    config: PipelineConfig,
    is_mining: bool,
    refused_signatures: u64,
    refused_transactions: u64,
}

impl<S: Storage> Owner<S> {
    fn run(mut self, requests: Receiver<Request>) -> Report<S> {
        let _stop_mining = DropGuard::new(Arc::clone(&self.stop), |stop| {
            stop.store(true, Ordering::Relaxed);
        });
        for request in requests {
            match request {
                Request::Transaction(transaction) => self.admit(transaction),
                Request::BadSignature => self.refused_signatures += 1,
                Request::Mined(block) => self.accept_mined(block),
                Request::Status(reply) => {
                    let _ = reply.send(self.status());
                }
                Request::Stop => break,
            }
            self.start_mining();
        }
        Report {
            ledger: self.ledger,
            waiting: self.mempool.transactions().cloned().collect(),
            refused_signatures: self.refused_signatures,
            refused_transactions: self.refused_transactions,
        }
    }

    fn admit(&mut self, transaction: Transaction) {
        if self.mempool.contains(&transaction) {
            return;
        }
        if transaction.nonce < self.ledger.state().next_nonce(transaction.sender)
            || self.mempool.len() >= self.config.waiting_limit
        {
            self.refused_transactions += 1;
            return;
        }
        match self.mempool.insert(transaction) {
            Admission::Added | Admission::Duplicate => {}
            Admission::Conflict => {
                self.refused_transactions += 1;
            }
        }
    }

    fn status(&self) -> Status {
        Status {
            height: self.ledger.height(),
            tip: self.ledger.tip(),
            state_root: self.ledger.state().digest(),
            waiting: self.mempool.len(),
            refused_signatures: self.refused_signatures,
            refused_transactions: self.refused_transactions,
        }
    }

    fn start_mining(&mut self) {
        if self.is_mining {
            return;
        }
        let candidates = self
            .mempool
            .select(self.ledger.state(), self.config.block_limit);
        if candidates.is_empty() {
            return;
        }
        let (block, rejected) = self.ledger.build_block(&candidates);
        for r in &rejected {
            self.mempool.remove(&r.transaction);
            self.refused_transactions += 1;
        }
        if block.transactions().is_empty() {
            return;
        }
        match self.jobs.try_send(block) {
            Ok(()) => self.is_mining = true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
        }
    }

    fn accept_mined(&mut self, block: Option<Block>) {
        self.is_mining = false;
        let Some(block) = block else { return };
        if let Ok(outcome) = self.ledger.add_block(block) {
            let returned = match outcome {
                Outcome::Reorganized { removed, .. } => {
                    self.ledger.transactions_in(removed.as_slice())
                }
                Outcome::Extended | Outcome::SideBranch => Vec::new(),
            };
            self.mempool.reconcile(returned, self.ledger.state());
        }
    }
}
