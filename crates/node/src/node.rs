use std::net::SocketAddr;
use std::time::Duration;

use crate::connection::{self, Links};
use chain::{ChainError, Hash, KeyRing, Ledger, SignedTransaction, Storage};
use thiserror::Error;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::owner::{Event, Owner};

const EVENTS_CAPACITY: usize = 256;

pub struct NodeConfig {
    pub listen: SocketAddr,
    pub peers: Vec<SocketAddr>,
    pub difficulty: u32,
    pub miner_threads: usize,
    pub is_mining: bool,
    pub block_limit: usize,
    pub waiting_limit: usize,
    pub max_connections: usize,
    pub handshake_timeout: Duration,
    pub ping_interval: Duration,
    pub reconnect_delay: Duration,
    pub shutdown_timeout: Duration,
}

impl NodeConfig {
    /// 127.0.0.1:0, без соседей, сложность 8, один поток подбора, подбор включён, 16 транзакций в блоке,
    /// 1024 ожидающих, 16 соединений, 2 с на приветствие, проверка связи раз в секунду,
    /// повторное подключение через 50 мс, 5 с на остановку.
    #[must_use]
    pub fn local() -> NodeConfig {
        NodeConfig {
            listen: SocketAddr::from(([127, 0, 0, 1], 0)),
            peers: Vec::new(),
            difficulty: 8,
            miner_threads: 1,
            is_mining: true,
            block_limit: 16,
            waiting_limit: 1024,
            max_connections: 16,
            handshake_timeout: Duration::from_secs(2),
            ping_interval: Duration::from_secs(1),
            reconnect_delay: Duration::from_millis(50),
            shutdown_timeout: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NodeError {
    #[error("журнал не открылся: {0}")]
    Chain(#[from] ChainError),
    #[error("ошибка сети: {0}")]
    Io(std::io::ErrorKind),
}

impl From<std::io::Error> for NodeError {
    fn from(error: std::io::Error) -> Self {
        NodeError::Io(error.kind())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeStatus {
    pub height: u64,
    pub tip: Hash,
    pub state_root: Hash,
    pub waiting: usize,
    pub peers: usize,
}

pub struct NodeHandle<S: Storage> {
    addr: SocketAddr,
    events: mpsc::Sender<Event>,
    owner: JoinHandle<Ledger<S>>,
}

/// Запускает узел.
///
/// # Errors
///
/// - [`NodeError::Chain`] если произошла ошибка при открытии журнала
/// - [`NodeError::Io`] если произошла сетевая ошибка
pub async fn start<S>(
    storage: S,
    keys: KeyRing,
    config: NodeConfig,
) -> Result<NodeHandle<S>, NodeError>
where
    S: Storage + Send + 'static,
{
    let ledger = Ledger::with_settings(storage, Vec::new(), config.difficulty)?;
    let listener = TcpListener::bind(config.listen).await?;
    let addr = listener.local_addr()?;
    let (events, inbox) = mpsc::channel(EVENTS_CAPACITY);
    let (stop, stopping) = watch::channel(false);
    let links = Links::new(events.clone(), stopping, config.handshake_timeout);
    let mut tasks = JoinSet::new();
    for &peer in &config.peers {
        tasks.spawn(connection::dial(
            peer,
            config.reconnect_delay,
            links.clone(),
        ));
    }
    tasks.spawn(connection::accept(listener, config.max_connections, links));
    let owner = Owner::new(ledger, keys, config, events.clone(), stop, tasks);
    let owner = tokio::spawn(owner.run(inbox));
    Ok(NodeHandle {
        addr,
        events,
        owner,
    })
}

impl<S: Storage> NodeHandle<S> {
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub async fn status(&self) -> Option<NodeStatus> {
        let (reply, answer) = oneshot::channel();
        self.events.send(Event::Status { reply }).await.ok()?;
        answer.await.ok()
    }

    pub async fn submit(&self, signed: SignedTransaction) -> bool {
        let (reply, answer) = oneshot::channel();
        if self
            .events
            .send(Event::Submit { signed, reply })
            .await
            .is_err()
        {
            return false;
        }
        answer.await.unwrap_or(false)
    }

    pub async fn shutdown(self) -> Option<Ledger<S>> {
        let _ = self.events.send(Event::Shutdown).await;
        self.owner.await.ok()
    }
}
