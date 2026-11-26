use std::net::SocketAddr;
use std::time::Duration;

use chain::{KeyRing, MemoryStorage, SecretKey};
use cli::{Remote, RemoteError};
use game::{Action, Direction, GameState, PlayerId, render};
use node::{NodeConfig, NodeHandle, start};
use tokio::runtime::Runtime;

const ANNA: PlayerId = PlayerId(1);
const BORIS: PlayerId = PlayerId(2);

/// Узел, работающий в собственной среде выполнения, пока жив этот объект.
/// Сам тест остаётся обычным, не асинхронным: так же устроена и программа игрока.
struct TestNode {
    runtime: Runtime,
    handle: NodeHandle<MemoryStorage>,
}

impl TestNode {
    fn start() -> TestNode {
        let runtime = Runtime::new().expect("среда выполнения создаётся");
        let handle = runtime
            .block_on(start(
                MemoryStorage::new(),
                KeyRing::training(),
                NodeConfig::local(),
            ))
            .expect("узел запускается");
        TestNode { runtime, handle }
    }

    fn addr(&self) -> SocketAddr {
        self.handle.addr()
    }

    fn stop(self) {
        let ledger = self.runtime.block_on(self.handle.shutdown());
        assert!(ledger.is_some(), "узел останавливается без аварий");
    }
}

fn connect(node: &TestNode, player: PlayerId) -> Remote {
    Remote::connect(node.addr(), player, SecretKey::training(player))
        .expect("узел принимает соединение")
}

#[test]
fn player_sees_the_starting_map() {
    let node = TestNode::start();
    let mut anna = connect(&node, ANNA);
    let view = anna.view().expect("узел отвечает");
    assert_eq!(view.height, 0);
    assert_eq!(view.next_nonce, 0);
    assert_eq!(view.map, render(&GameState::genesis()));
    node.stop();
}

#[test]
fn move_is_signed_sent_and_confirmed() {
    let node = TestNode::start();
    let mut anna = connect(&node, ANNA);
    let view = anna
        .play(Action::Move(Direction::East))
        .expect("ход попадает в блок");
    assert_eq!(view.height, 1);
    assert_eq!(view.next_nonce, 1);
    assert_ne!(view.map, render(&GameState::genesis()));
    let next = anna.play(Action::Wait).expect("второй ход попадает в блок");
    assert_eq!((next.height, next.next_nonce), (2, 2));
    node.stop();
}

#[test]
fn two_players_see_each_other_through_the_node() {
    let node = TestNode::start();
    let mut anna = connect(&node, ANNA);
    let mut boris = connect(&node, BORIS);
    let after_anna = anna
        .play(Action::Move(Direction::East))
        .expect("ход попадает в блок");
    let seen_by_boris = boris.view().expect("узел отвечает");
    assert_eq!(seen_by_boris.map, after_anna.map);
    assert_eq!(
        seen_by_boris.next_nonce, 0,
        "у каждого игрока свой счёт ходов"
    );
    node.stop();
}

#[test]
fn move_refused_by_the_rules_is_reported() {
    let node = TestNode::start();
    let mut anna = connect(&node, ANNA).with_patience(Duration::from_millis(300));
    // К северу от начальной клетки первого игрока стена.
    let refused = anna.play(Action::Move(Direction::North));
    assert_eq!(refused, Err(RemoteError::NotConfirmed));
    let view = anna.view().expect("соединение осталось рабочим");
    assert_eq!((view.height, view.next_nonce), (0, 0));
    node.stop();
}

#[test]
fn wrong_key_gets_the_player_disconnected() {
    let node = TestNode::start();
    // Игрок называет себя первым, а подписывает ключом второго.
    let mut impostor = Remote::connect(node.addr(), ANNA, SecretKey::training(BORIS))
        .expect("узел принимает соединение");
    assert_eq!(impostor.play(Action::Wait), Err(RemoteError::Closed));
    node.stop();
}
