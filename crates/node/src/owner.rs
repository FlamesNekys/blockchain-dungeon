use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use chain::{
    Admission, Block, ChainError, Encode, KeyRing, Ledger, Mempool, Outcome, Recent,
    SignedTransaction, Storage, mine_block,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{interval, timeout};
use tracing::{info, warn};

use crate::{Message, NodeConfig, NodeStatus};

// буфер постоянно живёт внутри асинхронной задачи и при 10_000 лимита занимал бы 320 килобайт
const SEEN_LIMIT: usize = 1024;

pub(crate) type PeerId = u64;

pub(crate) enum Event {
    Connected {
        id: PeerId,
        addr: SocketAddr,
        outbox: mpsc::Sender<Message>,
    },
    Received {
        id: PeerId,
        message: Message,
    },
    Closed {
        id: PeerId,
    },
    Mined {
        job: u64,
        block: Option<Block>,
    },
    Status {
        reply: oneshot::Sender<NodeStatus>,
    },
    Submit {
        signed: SignedTransaction,
        reply: oneshot::Sender<bool>,
    },
    Shutdown,
}

struct Peer {
    addr: SocketAddr,
    outbox: mpsc::Sender<Message>,
    last_heard: Instant,
}

struct Mining {
    job: u64,
    stop: Arc<AtomicBool>,
}

/// Чем кончилась попытка принять транзакцию.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Accepted,
    Ignored,
    Violation,
}

pub(crate) struct Owner<S: Storage> {
    ledger: Ledger<S>,
    mempool: Mempool,
    keys: KeyRing,
    config: NodeConfig,
    events: mpsc::Sender<Event>,
    stop: watch::Sender<bool>,
    tasks: JoinSet<()>,
    // Порядок обхода HashMap влияет лишь на то, кому сообщение уйдёт на мгновение раньше,
    // а на согласие узлов не влияет никак.
    peers: HashMap<PeerId, Peer>,
    seen: Recent<SEEN_LIMIT>,
    mining: Option<Mining>,
    next_job: u64,
    should_announce: bool,
    next_ping: u64,
}

impl<S: Storage + Send + 'static> Owner<S> {
    pub(crate) fn new(
        ledger: Ledger<S>,
        keys: KeyRing,
        config: NodeConfig,
        events: mpsc::Sender<Event>,
        stop: watch::Sender<bool>,
        tasks: JoinSet<()>,
    ) -> Owner<S> {
        Owner {
            ledger,
            mempool: Mempool::new(),
            keys,
            config,
            events,
            stop,
            tasks,
            peers: HashMap::new(),
            seen: Recent::new(),
            mining: None,
            next_job: 0,
            should_announce: false,
            next_ping: 0,
        }
    }

    pub(crate) async fn run(mut self, mut inbox: mpsc::Receiver<Event>) -> Ledger<S> {
        let mut ticker = interval(self.config.ping_interval);
        loop {
            tokio::select! {
                event = inbox.recv() => match event {
                    Some(Event::Shutdown) | None => break,
                    Some(event) => {
                        self.handle(event);
                        if std::mem::take(&mut self.should_announce) {
                            let hello = self.hello();
                            self.broadcast(None, &hello);
                        }
                    }
                },
                _ = ticker.tick() => self.on_tick(),
            }
            self.start_mining();
        }
        self.shut_down(inbox).await
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Connected { id, addr, outbox } => {
                self.peers.insert(
                    id,
                    Peer {
                        addr,
                        outbox,
                        last_heard: Instant::now(),
                    },
                );
                self.send_to(id, self.hello());
            }
            Event::Received { id, message } => self.on_message(id, message),
            Event::Closed { id } => self.disconnect(id, "соединение закрыто"),
            Event::Status { reply } => {
                let _ = reply.send(NodeStatus {
                    height: self.ledger.height(),
                    tip: self.ledger.tip(),
                    state_root: self.ledger.state().digest(),
                    waiting: self.mempool.len(),
                    peers: self.peers.len(),
                });
            }
            Event::Shutdown => {}
            Event::Mined { job, block } => self.on_mined(job, block),
            Event::Submit { signed, reply } => {
                let _ = reply.send(self.admit(signed, None) == Verdict::Accepted);
            }
        }
    }

    fn hello(&self) -> Message {
        Message::Hello {
            height: self.ledger.height(),
            tip: self.ledger.tip(),
        }
    }

    fn admit(&mut self, signed: SignedTransaction, source: Option<PeerId>) -> Verdict {
        let key = signed.digest();
        let transaction = &signed.transaction;
        let sender = transaction.sender;
        let nonce = transaction.nonce;
        if self.seen.contains(&key) {
            return Verdict::Accepted;
        }
        if self.keys.verify(&signed).is_err() {
            return Verdict::Violation;
        }
        if nonce < self.ledger.state().next_nonce(sender)
            || (self.mempool.len() >= self.config.waiting_limit
                && !self.mempool.contains(transaction))
        {
            return Verdict::Ignored;
        }
        match self.mempool.insert(transaction.clone()) {
            Admission::Added => {}
            Admission::Duplicate => return Verdict::Accepted,
            Admission::Conflict => return Verdict::Ignored,
        }
        self.seen.insert(key);
        self.broadcast(source, &Message::NewTx(signed));
        Verdict::Accepted
    }

    fn on_mined(&mut self, job: u64, block: Option<Block>) {
        if self.mining.as_ref().is_none_or(|mining| mining.job != job) {
            return;
        }
        self.mining = None;
        let Some(block) = block else { return };
        // Единственный блокирующий вызов владельца: при FileStorage add_block дописывает
        // одну запись в файл. Это короткая запись, и ждать её дольше, чем занимает сама запись, не придётся.
        match self.ledger.add_block(block.clone()) {
            Ok(outcome) => {
                info!(height = block.header().height, "подобран блок");
                self.after_new_block(&outcome);
                self.broadcast(None, &Message::NewBlock(block));
            }
            Err(error) => {
                warn!(%error);
            }
        }
    }

    fn on_message(&mut self, id: PeerId, message: Message) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        peer.last_heard = Instant::now();
        match message {
            Message::Ping(n) => self.send_to(id, Message::Pong(n)),
            Message::GetStatus { player } => {
                let height = self.ledger.height();
                let tip = self.ledger.tip();
                let state_root = self.ledger.state().digest();
                let next_nonce = self.ledger.state().next_nonce(player);
                let map = game::render(self.ledger.state().game());
                self.send_to(
                    id,
                    Message::Status {
                        height,
                        tip,
                        state_root,
                        next_nonce,
                        map,
                    },
                );
            }
            Message::NewTx(signed) => {
                if self.admit(signed, Some(id)) == Verdict::Violation {
                    self.disconnect(id, "неверная подпись");
                }
            }
            Message::GetBlocks { from, count } => {
                let count = u64::from(count.min(32));
                let mut blocks = Vec::new();
                for offset in 0..count {
                    let Some(height) = from.checked_add(offset) else {
                        break;
                    };
                    let Some(block) = self.ledger.block_at_height(height) else {
                        break;
                    };
                    blocks.push(block.clone());
                }
                self.send_to(id, Message::Blocks(blocks));
            }
            Message::Hello { height, tip } => {
                if height > 0 && !self.ledger.contains(&tip) {
                    self.send_to(id, Message::GetBlocks { from: 1, count: 32 });
                }
            }
            Message::NewBlock(block) => {
                self.accept_from(id, block, true);
            }
            Message::Blocks(blocks) => self.on_blocks(id, blocks),
            _ => {}
        }
    }

    fn send_to(&mut self, id: PeerId, message: Message) {
        if let Some(peer) = self.peers.get(&id)
            && peer.outbox.try_send(message).is_err()
        {
            self.disconnect(id, "очередь исходящих переполнена");
        }
    }

    fn broadcast(&mut self, except: Option<PeerId>, message: &Message) {
        let peers: Vec<PeerId> = self
            .peers
            .keys()
            .copied()
            .filter(|&p| Some(p) != except)
            .collect();
        for id in peers {
            self.send_to(id, message.clone());
        }
    }

    fn disconnect(&mut self, id: PeerId, reason: &str) {
        if let Some(peer) = self.peers.remove(&id) {
            warn!(addr = %peer.addr, reason, "сосед отключён");
        }
    }

    fn start_mining(&mut self) {
        if self.mining.is_some() {
            return;
        }
        let candidates = self
            .mempool
            .select(self.ledger.state(), self.config.block_limit);
        if candidates.is_empty() {
            return;
        }
        let (draft, rejected) = self.ledger.build_block(&candidates);
        for r in rejected {
            self.mempool.remove(&r.transaction);
        }
        if !self.config.is_mining || draft.transactions().is_empty() {
            return;
        }
        while self.tasks.try_join_next().is_some() {}
        let job = self.next_job;
        self.next_job = self.next_job.wrapping_add(1);
        let stop = Arc::new(AtomicBool::new(false));
        let miner_stop = Arc::clone(&stop);
        let events = self.events.clone();
        let (difficulty, threads) = (self.config.difficulty, self.config.miner_threads);
        self.tasks.spawn_blocking(move || {
            let block = mine_block(&draft, difficulty, threads, &miner_stop);
            let _ = events.blocking_send(Event::Mined { job, block });
        });
        self.mining = Some(Mining { job, stop });
    }

    /// Принимает блок от соседа. Возвращает, остался ли сосед подключённым.
    fn accept_from(&mut self, id: PeerId, block: Block, should_forward: bool) -> bool {
        if self.ledger.contains(&block.hash()) {
            return true;
        }
        // Единственный блокирующий вызов владельца: при FileStorage add_block дописывает
        // одну запись в файл. Это короткая запись, и ждать её дольше, чем занимает сама запись, не придётся.
        match self.ledger.add_block(block.clone()) {
            Ok(outcome) => {
                self.after_new_block(&outcome);
                if should_forward {
                    self.broadcast(Some(id), &Message::NewBlock(block));
                }
                true
            }
            Err(ChainError::AlreadyKnown(_)) => true,
            Err(ChainError::UnknownParent(_)) => {
                self.send_to(id, Message::GetBlocks { from: 1, count: 32 });
                true
            }
            Err(error) => {
                self.disconnect(id, &format!("неверный блок: {error}"));
                false
            }
        }
    }

    fn on_blocks(&mut self, id: PeerId, blocks: Vec<Block>) {
        let is_full = blocks.len() == 32;
        let next = blocks
            .last()
            .and_then(|block| block.header().height.checked_add(1));
        for block in blocks {
            if !self.accept_from(id, block, false) {
                return;
            }
        }
        if is_full && let Some(from) = next {
            self.send_to(id, Message::GetBlocks { from, count: 32 });
        }
    }

    fn after_new_block(&mut self, outcome: &Outcome) {
        let returned = match outcome {
            Outcome::Reorganized { removed, .. } => self.ledger.transactions_in(removed),
            Outcome::Extended | Outcome::SideBranch => Vec::new(),
        };
        self.mempool.reconcile(returned, self.ledger.state());
        if let Some(mining) = self.mining.take() {
            mining.stop.store(true, Ordering::Relaxed);
        }
        self.should_announce = true;
    }

    fn on_tick(&mut self) {
        let silence = self.config.ping_interval.saturating_mul(3);
        let silent: Vec<PeerId> = self
            .peers
            .iter()
            .filter_map(|(hash, peer)| (peer.last_heard.elapsed() > silence).then_some(*hash))
            .collect();
        for id in silent {
            self.disconnect(id, "сосед молчит");
        }
        self.next_ping = self.next_ping.wrapping_add(1);
        self.broadcast(None, &Message::Ping(self.next_ping));
    }

    async fn shut_down(mut self, mut inbox: mpsc::Receiver<Event>) -> Ledger<S> {
        self.stop.send_replace(true);
        if let Some(mining) = self.mining.take() {
            mining.stop.store(true, Ordering::Relaxed);
        }
        self.peers.clear();
        inbox.close();
        while inbox.recv().await.is_some() {}

        let limit = self.config.shutdown_timeout;
        let joined = timeout(limit, async {
            while self.tasks.join_next().await.is_some() {}
        })
        .await;
        if joined.is_err() {
            warn!(
                left = self.tasks.len(),
                "задачи не завершились за отведённое время"
            );
        }
        self.ledger
    }
}
