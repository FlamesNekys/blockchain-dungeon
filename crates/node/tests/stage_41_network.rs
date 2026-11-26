use std::net::SocketAddr;
use std::time::Duration;

use chain::{
    ChainState, Encode, FileStorage, Hash, KeyRing, MemoryStorage, SecretKey, SignedTransaction,
    Storage, Transaction,
};
use game::{Action, Direction, PlayerId};
use node::{NodeConfig, NodeHandle, NodeStatus, start};
use tokio::time::{Instant, sleep};

const ANNA: PlayerId = PlayerId(1);
const BORIS: PlayerId = PlayerId(2);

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

/// Настройки узла, который блоки не подбирает и сам подключается к перечисленным соседям.
fn listener_of(peers: &[SocketAddr]) -> NodeConfig {
    NodeConfig {
        is_mining: false,
        peers: peers.to_vec(),
        ..NodeConfig::local()
    }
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
    let deadline = Instant::now() + Duration::from_secs(10);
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

#[tokio::test]
async fn three_nodes_come_to_the_same_tip() {
    // Первый узел подбирает блоки; второй и третий только слушают. Соединения образуют треугольник.
    let first = start_node(NodeConfig::local()).await;
    let second = start_node(listener_of(&[first.addr()])).await;
    let third = start_node(listener_of(&[first.addr(), second.addr()])).await;
    for node in [&first, &second, &third] {
        wait_until(node, |status| status.peers == 2).await;
    }

    // Ход отправлен узлу, который сам блоки не подбирает: до первого узла ход дойдёт рассылкой.
    let step = signed(ANNA, 0, Action::Move(Direction::East));
    let expected = root_after(std::slice::from_ref(&step));
    assert!(third.submit(step).await);

    let mut tips = Vec::new();
    for node in [&first, &second, &third] {
        let status = wait_until(node, |status| status.state_root == expected).await;
        assert_eq!(status.height, 1);
        assert_eq!(status.waiting, 0, "принятый блок убирает ход из очереди");
        tips.push(status.tip);
    }
    assert!(tips.iter().all(|tip| *tip == tips[0]));
    for node in [first, second, third] {
        assert!(node.shutdown().await.is_some());
    }
}

#[tokio::test]
async fn late_node_catches_up() {
    let config = NodeConfig {
        block_limit: 1,
        ..NodeConfig::local()
    };
    let first = start_node(config).await;
    for nonce in 0..3 {
        assert!(first.submit(signed(ANNA, nonce, Action::Wait)).await);
    }
    let ahead = wait_until(&first, |status| status.height == 3).await;

    let late = start_node(listener_of(&[first.addr()])).await;
    let caught_up = wait_until(&late, |status| status.height == 3).await;
    assert_eq!(caught_up.tip, ahead.tip);
    assert_eq!(caught_up.state_root, ahead.state_root);
    for node in [first, late] {
        assert!(node.shutdown().await.is_some());
    }
}

#[tokio::test]
async fn long_chain_is_fetched_in_several_requests() {
    // Сорок блоков не помещаются в один ответ: за раз узел отдаёт не больше тридцати двух.
    let config = NodeConfig {
        block_limit: 1,
        ..NodeConfig::local()
    };
    let first = start_node(config).await;
    for nonce in 0..40 {
        assert!(first.submit(signed(ANNA, nonce, Action::Wait)).await);
    }
    let ahead = wait_until(&first, |status| status.height == 40).await;

    let late = start_node(listener_of(&[first.addr()])).await;
    let caught_up = wait_until(&late, |status| status.height == 40).await;
    assert_eq!(caught_up.tip, ahead.tip);
    for node in [first, late] {
        assert!(node.shutdown().await.is_some());
    }
}

#[tokio::test]
async fn two_mining_nodes_agree_despite_a_possible_fork() {
    let first = start_node(NodeConfig::local()).await;
    let second = start_node(NodeConfig {
        peers: vec![first.addr()],
        ..NodeConfig::local()
    })
    .await;
    for node in [&first, &second] {
        wait_until(node, |status| status.peers == 1).await;
    }
    // Ходы независимы: в каком бы порядке они ни попали в блоки, состояние получится одинаковым.
    let east = signed(ANNA, 0, Action::Move(Direction::East));
    let west = signed(BORIS, 0, Action::Move(Direction::West));
    let expected = root_after(&[east.clone(), west.clone()]);
    assert!(first.submit(east).await);
    assert!(second.submit(west).await);

    let on_first = wait_until(&first, |status| status.state_root == expected).await;
    let on_second = wait_until(&second, |status| {
        status.state_root == expected && status.tip == on_first.tip
    })
    .await;
    assert_eq!(on_first.height, on_second.height);
    for node in [first, second] {
        assert!(node.shutdown().await.is_some());
    }
}

#[tokio::test]
async fn neighbor_reconnects_after_a_restart() {
    let first = start_node(NodeConfig::local()).await;
    let addr = first.addr();
    let second = start_node(listener_of(&[addr])).await;
    wait_until(&second, |status| status.peers == 1).await;

    assert!(first.shutdown().await.is_some());
    wait_until(&second, |status| status.peers == 0).await;

    // Новый узел занимает прежний адрес; второй узел должен найти его сам.
    let reborn = start_node(NodeConfig {
        listen: addr,
        ..NodeConfig::local()
    })
    .await;
    wait_until(&second, |status| status.peers == 1).await;
    for node in [reborn, second] {
        assert!(node.shutdown().await.is_some());
    }
}

#[tokio::test]
async fn node_continues_from_its_file_after_a_restart() {
    let path = std::env::temp_dir().join(format!("dungeon-stage-41-{}.chain", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let storage = FileStorage::open(&path).expect("файл создаётся");
    let node = start(storage, KeyRing::training(), NodeConfig::local())
        .await
        .expect("узел запускается");
    assert!(node.submit(signed(ANNA, 0, Action::Wait)).await);
    let before = wait_until(&node, |status| status.height == 1).await;
    drop(
        node.shutdown()
            .await
            .expect("узел останавливается без аварий"),
    );

    let storage = FileStorage::open(&path).expect("файл открывается заново");
    let node = start(storage, KeyRing::training(), NodeConfig::local())
        .await
        .expect("узел запускается на прежнем файле");
    let after = node.status().await.expect("узел должен работать");
    assert_eq!((after.height, after.tip), (before.height, before.tip));
    let _ = node.shutdown().await;
    let _ = std::fs::remove_file(&path);
}
