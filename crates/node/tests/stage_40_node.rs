use std::net::SocketAddr;
use std::time::Duration;

use chain::{
    Block, ChainState, Decode, Encode, Hash, KeyRing, MemoryStorage, SecretKey, SignedTransaction,
    Storage, Transaction,
};
use game::{Action, Direction, GameState, PlayerId, render};
use node::{
    Message, NodeConfig, NodeHandle, NodeStatus, parse_args, read_frame, start, write_frame,
};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep, timeout};

const ANNA: PlayerId = PlayerId(1);
const PATIENCE: Duration = Duration::from_secs(10);

fn signed(sender: PlayerId, nonce: u64, action: Action) -> SignedTransaction {
    SecretKey::training(sender).sign(Transaction {
        sender,
        nonce,
        action,
    })
}

fn root_after(transactions: &[SignedTransaction]) -> Hash {
    let mut state = ChainState::genesis();
    for signed in transactions {
        state
            .apply(&signed.transaction)
            .expect("транзакция для теста должна применяться");
    }
    state.digest()
}

async fn start_node(config: NodeConfig) -> NodeHandle<MemoryStorage> {
    start(MemoryStorage::new(), KeyRing::training(), config)
        .await
        .expect("узел запускается")
}

/// Опрашивает узел, пока условие не выполнится. Ждёт не дольше десяти секунд.
async fn wait_until<S: Storage>(
    node: &NodeHandle<S>,
    is_ready: impl Fn(&NodeStatus) -> bool,
) -> NodeStatus {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let status = node.status().await.expect("узел должен работать");
        if is_ready(&status) {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "узел не пришёл в нужное состояние за десять секунд: {status:?}"
        );
        sleep(Duration::from_millis(5)).await;
    }
}

/// Простейший сосед для тестов: соединение, по которому кадры отправляются и читаются вручную.
struct Client {
    stream: TcpStream,
}

impl Client {
    async fn connect(addr: SocketAddr) -> Client {
        let stream = timeout(PATIENCE, TcpStream::connect(addr))
            .await
            .expect("подключение не должно зависать")
            .expect("узел принимает соединения");
        Client { stream }
    }

    /// Подключается и обменивается приветствиями.
    async fn greeted(addr: SocketAddr) -> Client {
        let mut client = Client::connect(addr).await;
        let hello = client.receive().await;
        assert!(
            matches!(hello, Message::Hello { .. }),
            "узел здоровается первым"
        );
        client
            .send(&Message::Hello {
                height: 0,
                tip: Block::genesis().hash(),
            })
            .await;
        client
    }

    async fn send(&mut self, message: &Message) {
        write_frame(&mut self.stream, &message.to_bytes())
            .await
            .expect("кадр записывается");
    }

    async fn receive(&mut self) -> Message {
        let body = timeout(PATIENCE, read_frame(&mut self.stream))
            .await
            .expect("узел должен ответить за десять секунд")
            .expect("кадр читается")
            .expect("узел не должен закрывать соединение");
        Message::from_bytes(&body).expect("узел присылает понятные сообщения")
    }

    /// Читает сообщения, пропуская проверки связи, пока не встретит подходящее.
    async fn receive_matching(&mut self, is_wanted: impl Fn(&Message) -> bool) -> Message {
        loop {
            let message = self.receive().await;
            if is_wanted(&message) {
                return message;
            }
            assert!(
                matches!(message, Message::Ping(_)),
                "неожиданное сообщение: {message:?}"
            );
        }
    }

    /// Проверяет, что узел закрыл соединение.
    async fn expect_closed(&mut self) {
        let closing = async { while let Ok(Some(_)) = read_frame(&mut self.stream).await {} };
        timeout(PATIENCE, closing)
            .await
            .expect("узел должен закрыть соединение за десять секунд");
    }
}

#[tokio::test]
async fn fresh_node_stands_on_the_genesis_block() {
    let node = start_node(NodeConfig::local()).await;
    assert_ne!(node.addr().port(), 0, "узел сообщает настоящий номер порта");
    let status = node.status().await.expect("узел должен работать");
    assert_eq!(status.height, 0);
    assert_eq!(status.tip, Block::genesis().hash());
    assert_eq!(status.peers, 0);
    let ledger = node
        .shutdown()
        .await
        .expect("узел останавливается без аварий");
    assert_eq!(ledger.height(), 0);
}

#[tokio::test]
async fn node_greets_and_counts_its_neighbors() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::connect(node.addr()).await;
    assert_eq!(
        client.receive().await,
        Message::Hello {
            height: 0,
            tip: Block::genesis().hash()
        }
    );
    wait_until(&node, |status| status.peers == 1).await;
    drop(client);
    wait_until(&node, |status| status.peers == 0).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn node_answers_ping_and_status_questions() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    client.send(&Message::Ping(42)).await;
    let pong = client
        .receive_matching(|message| matches!(message, Message::Pong(_)))
        .await;
    assert_eq!(pong, Message::Pong(42));

    client.send(&Message::GetStatus { player: ANNA }).await;
    let status = client
        .receive_matching(|message| matches!(message, Message::Status { .. }))
        .await;
    assert_eq!(
        status,
        Message::Status {
            height: 0,
            tip: Block::genesis().hash(),
            state_root: ChainState::genesis().digest(),
            next_nonce: 0,
            map: render(&GameState::genesis()),
        }
    );
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn submitted_move_is_mined_into_a_block() {
    let node = start_node(NodeConfig::local()).await;
    let step = signed(ANNA, 0, Action::Move(Direction::East));
    let expected = root_after(std::slice::from_ref(&step));
    assert!(node.submit(step.clone()).await);
    assert!(
        node.submit(step).await,
        "повторная отправка той же транзакции не ошибка"
    );
    let status = wait_until(&node, |status| status.state_root == expected).await;
    assert_eq!(status.height, 1);
    assert_eq!(status.waiting, 0);
    let ledger = node
        .shutdown()
        .await
        .expect("узел останавливается без аварий");
    let block = ledger.block_at_height(1).expect("блок на месте");
    assert!(block.hash().leading_zero_bits() >= ledger.difficulty());
}

#[tokio::test]
async fn forged_move_is_refused_by_the_handle() {
    let node = start_node(NodeConfig::local()).await;
    let forged = SecretKey::training(PlayerId(2)).sign(Transaction {
        sender: ANNA,
        nonce: 0,
        action: Action::Wait,
    });
    assert!(!node.submit(forged).await);
    assert_eq!(node.status().await.map(|status| status.waiting), Some(0));
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn move_sent_over_the_network_comes_back_inside_a_block() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    let step = signed(ANNA, 0, Action::Move(Direction::East));
    client.send(&Message::NewTx(step.clone())).await;
    let news = client
        .receive_matching(|message| matches!(message, Message::NewBlock(_)))
        .await;
    let Message::NewBlock(block) = news else {
        unreachable!("сообщение уже проверено");
    };
    assert_eq!(block.header().height, 1);
    assert_eq!(block.transactions(), [step.transaction]);
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn node_without_mining_keeps_moves_waiting() {
    let config = NodeConfig {
        is_mining: false,
        ..NodeConfig::local()
    };
    let node = start_node(config).await;
    assert!(node.submit(signed(ANNA, 0, Action::Wait)).await);
    let status = wait_until(&node, |status| status.waiting == 1).await;
    assert_eq!(status.height, 0);
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn waiting_room_has_a_limit() {
    let config = NodeConfig {
        is_mining: false,
        waiting_limit: 2,
        ..NodeConfig::local()
    };
    let node = start_node(config).await;
    assert!(node.submit(signed(ANNA, 0, Action::Wait)).await);
    assert!(node.submit(signed(ANNA, 1, Action::Wait)).await);
    assert!(
        !node.submit(signed(ANNA, 2, Action::Wait)).await,
        "третьему ходу места нет"
    );
    assert_eq!(node.status().await.map(|status| status.waiting), Some(2));
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn node_serves_blocks_of_its_main_branch() {
    let config = NodeConfig {
        block_limit: 1,
        ..NodeConfig::local()
    };
    let node = start_node(config).await;
    for nonce in 0..3 {
        assert!(node.submit(signed(ANNA, nonce, Action::Wait)).await);
    }
    wait_until(&node, |status| status.height == 3).await;

    let mut client = Client::greeted(node.addr()).await;
    client
        .send(&Message::GetBlocks { from: 2, count: 10 })
        .await;
    let answer = client
        .receive_matching(|message| matches!(message, Message::Blocks(_)))
        .await;
    let Message::Blocks(blocks) = answer else {
        unreachable!("сообщение уже проверено");
    };
    let heights: Vec<u64> = blocks.iter().map(|block| block.header().height).collect();
    assert_eq!(heights, [2, 3]);

    client
        .send(&Message::GetBlocks { from: 9, count: 10 })
        .await;
    let answer = client
        .receive_matching(|message| matches!(message, Message::Blocks(_)))
        .await;
    assert_eq!(answer, Message::Blocks(Vec::new()));
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn shutdown_closes_connections_and_returns_the_ledger() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    wait_until(&node, |status| status.peers == 1).await;
    let ledger = timeout(PATIENCE, node.shutdown())
        .await
        .expect("остановка не должна зависать")
        .expect("узел останавливается без аварий");
    assert_eq!(ledger.height(), 0);
    client.expect_closed().await;
}

#[test]
fn command_line_is_parsed() {
    let args = parse_args(
        [
            "--listen",
            "127.0.0.1:7001",
            "--peer",
            "127.0.0.1:7002",
            "--peer",
            "127.0.0.1:7003",
            "--data",
            "chain.bin",
            "--difficulty",
            "12",
            "--threads",
            "4",
            "--no-mining",
        ]
        .map(String::from),
    )
    .expect("параметры разбираются");
    assert_eq!(args.listen.port(), 7001);
    assert_eq!(args.peers.len(), 2);
    assert_eq!(
        args.data.as_deref(),
        Some(std::path::Path::new("chain.bin"))
    );
    assert_eq!(
        (args.difficulty, args.threads, args.is_mining),
        (12, 4, false)
    );

    let defaults = parse_args(Vec::new()).expect("без параметров берутся значения по умолчанию");
    assert_eq!(defaults.listen.port(), 7000);
    assert!(defaults.is_mining);
    assert_eq!(defaults.data, None);
}

#[test]
fn wrong_command_line_is_explained() {
    assert!(parse_args(["--listen".to_owned()]).is_err());
    assert!(parse_args(["--listen".to_owned(), "nowhere".to_owned()]).is_err());
    assert!(parse_args(["--difficulty".to_owned(), "many".to_owned()]).is_err());
    assert!(parse_args(["--speed".to_owned(), "9".to_owned()]).is_err());
}
