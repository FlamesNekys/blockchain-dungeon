use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use chain::{
    Block, BlockHeader, Decode, Encode, Hash, KeyRing, Ledger, MemoryStorage, SecretKey, Storage,
    Transaction, mine_block,
};
use game::{Action, PlayerId};
use node::{
    MAX_FRAME, Message, NodeConfig, NodeHandle, NodeStatus, read_frame, start, write_frame,
};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep, timeout};

const PATIENCE: Duration = Duration::from_secs(10);

async fn start_node(config: NodeConfig) -> NodeHandle<MemoryStorage> {
    start(MemoryStorage::new(), KeyRing::training(), config)
        .await
        .expect("узел запускается")
}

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

    async fn greeted(addr: SocketAddr) -> Client {
        let mut client = Client::connect(addr).await;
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

    /// Читает сообщения, пока не встретит подходящее. Остальные пропускает.
    async fn receive_matching(&mut self, is_wanted: impl Fn(&Message) -> bool) -> Message {
        loop {
            let body = timeout(PATIENCE, read_frame(&mut self.stream))
                .await
                .expect("узел должен ответить за десять секунд")
                .expect("кадр читается")
                .expect("узел не должен закрывать соединение");
            let message = Message::from_bytes(&body).expect("узел присылает понятные сообщения");
            if is_wanted(&message) {
                return message;
            }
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

/// Узел отключил нарушителя и продолжает работать как ни в чём не бывало.
async fn assert_node_is_healthy(node: &NodeHandle<MemoryStorage>) {
    let status = wait_until(node, |status| status.peers == 0).await;
    assert_eq!(status.height, 0);
    assert_eq!(status.waiting, 0);
    let mut honest = Client::greeted(node.addr()).await;
    honest.send(&Message::Ping(1)).await;
    honest
        .receive_matching(|message| *message == Message::Pong(1))
        .await;
}

/// Первый блок поверх начального, для которого подобрано число при сложности 8.
fn mined_block_on(parent: Hash) -> Block {
    let ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище открывается");
    let (draft, _) = ledger.build_block(&[]);
    let header = BlockHeader {
        parent,
        ..draft.header().clone()
    };
    let stop = AtomicBool::new(false);
    mine_block(&Block::new(header, Vec::new()), 8, 1, &stop).expect("число должно найтись")
}

#[tokio::test]
async fn garbage_instead_of_a_message_closes_the_connection() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::connect(node.addr()).await;
    write_frame(&mut client.stream, &[0xde, 0xad, 0xbe, 0xef])
        .await
        .expect("кадр записывается");
    client.expect_closed().await;
    assert_node_is_healthy(&node).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn garbage_after_the_greeting_closes_the_connection() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    wait_until(&node, |status| status.peers == 1).await;
    write_frame(&mut client.stream, &[2, 1, 2, 3])
        .await
        .expect("кадр записывается");
    client.expect_closed().await;
    assert_node_is_healthy(&node).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn oversized_frame_closes_the_connection() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    let too_long = u32::try_from(MAX_FRAME + 1).expect("предел помещается в u32");
    client
        .stream
        .write_all(&too_long.to_le_bytes())
        .await
        .expect("запись удаётся");
    client.expect_closed().await;
    assert_node_is_healthy(&node).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn silent_guest_is_shown_the_door() {
    let config = NodeConfig {
        handshake_timeout: Duration::from_millis(200),
        ..NodeConfig::local()
    };
    let node = start_node(config).await;
    let mut client = Client::connect(node.addr()).await;
    // Гость подключился и молчит.
    client.expect_closed().await;
    assert_node_is_healthy(&node).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn first_message_must_be_a_greeting() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::connect(node.addr()).await;
    client.send(&Message::Ping(1)).await;
    client.expect_closed().await;
    assert_node_is_healthy(&node).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn forged_move_closes_the_connection() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    // Второй игрок подписывает ход от имени первого.
    let forged = SecretKey::training(PlayerId(2)).sign(Transaction {
        sender: PlayerId(1),
        nonce: 0,
        action: Action::Wait,
    });
    client.send(&Message::NewTx(forged)).await;
    client.expect_closed().await;
    assert_node_is_healthy(&node).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn block_without_work_closes_the_connection() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    let ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище открывается");
    let (lazy, _) = ledger.build_block(&[]);
    assert!(
        lazy.hash().leading_zero_bits() < 8,
        "для теста нужен блок без работы"
    );
    client.send(&Message::NewBlock(lazy)).await;
    client.expect_closed().await;
    assert_node_is_healthy(&node).await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn block_with_unknown_parent_is_a_question_not_a_crime() {
    let node = start_node(NodeConfig::local()).await;
    let mut client = Client::greeted(node.addr()).await;
    let orphan = mined_block_on(Hash::of(b"unknown parent"));
    client.send(&Message::NewBlock(orphan)).await;
    // Узел не знает предыдущего блока и просит прислать цепочку с начала.
    let request = client
        .receive_matching(|message| matches!(message, Message::GetBlocks { .. }))
        .await;
    assert_eq!(request, Message::GetBlocks { from: 1, count: 32 });
    client.send(&Message::Blocks(Vec::new())).await;
    client.send(&Message::Ping(5)).await;
    client
        .receive_matching(|message| *message == Message::Pong(5))
        .await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn honest_block_from_a_neighbor_is_accepted() {
    let node = start_node(NodeConfig::local()).await;
    let mut sender = Client::greeted(node.addr()).await;
    let mut watcher = Client::greeted(node.addr()).await;
    wait_until(&node, |status| status.peers == 2).await;
    let block = mined_block_on(Block::genesis().hash());
    let hash = block.hash();
    // Блок приходит ответом Blocks, а такие блоки узел соседям не пересылает.
    sender.send(&Message::Blocks(vec![block])).await;
    let status = wait_until(&node, |status| status.height == 1).await;
    assert_eq!(status.tip, hash);
    // О новой вершине узел объявляет всем соседям приветствием.
    let announced = Message::Hello {
        height: 1,
        tip: hash,
    };
    watcher
        .receive_matching(|message| *message == announced)
        .await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn extra_guests_are_refused() {
    let config = NodeConfig {
        max_connections: 1,
        ..NodeConfig::local()
    };
    let node = start_node(config).await;
    let mut first = Client::greeted(node.addr()).await;
    wait_until(&node, |status| status.peers == 1).await;

    let mut second = Client::connect(node.addr()).await;
    second.expect_closed().await;

    first.send(&Message::Ping(3)).await;
    first
        .receive_matching(|message| *message == Message::Pong(3))
        .await;
    let _ = node.shutdown().await;
}

#[tokio::test]
async fn neighbor_that_stops_answering_is_dropped() {
    let config = NodeConfig {
        // Запас на загруженную машину: отвечающего соседа отключат, только если он молчит дольше 750 мс.
        ping_interval: Duration::from_millis(250),
        ..NodeConfig::local()
    };
    let node = start_node(config).await;

    // Первый сосед отвечает на проверки связи и остаётся подключённым.
    let mut lively = Client::greeted(node.addr()).await;
    // Второй после приветствия ничего не отправляет.
    let mut mute = Client::greeted(node.addr()).await;
    wait_until(&node, |status| status.peers == 2).await;

    let answering = async {
        loop {
            let ping = lively
                .receive_matching(|message| matches!(message, Message::Ping(_)))
                .await;
            if let Message::Ping(number) = ping {
                lively.send(&Message::Pong(number)).await;
            }
        }
    };
    tokio::select! {
        never = answering => match never {},
        () = mute.expect_closed() => {}
    }
    let status = node.status().await.expect("узел должен работать");
    assert_eq!(status.peers, 1, "отвечающий сосед остался");
    let _ = node.shutdown().await;
}
