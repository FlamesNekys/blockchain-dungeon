use chain::{
    Block, ChainError, ChainState, Hash, Ledger, MemoryStorage, Outcome, Storage, Transaction,
};
use game::{Action, Direction, PlayerId, Position};

fn tx(sender: u32, nonce: u64, action: Action) -> Transaction {
    Transaction {
        sender: PlayerId(sender),
        nonce,
        action,
    }
}

fn new_ledger() -> Ledger<MemoryStorage> {
    Ledger::new(MemoryStorage::new()).expect("пустое хранилище годится")
}

// Собирает блок поверх блока `parent` и возвращает его; транзакции обязаны подходить.
fn block_on(ledger: &Ledger<MemoryStorage>, parent: Hash, transactions: &[Transaction]) -> Block {
    let (block, rejected) = ledger
        .build_block_on(&parent, transactions)
        .expect("предыдущий блок известен");
    assert_eq!(rejected.len(), 0);
    block
}

#[test]
fn block_on_tip_extends_main_branch() {
    let mut ledger = new_ledger();
    let block = block_on(&ledger, ledger.tip(), &[tx(1, 0, Action::Wait)]);
    let hash = block.hash();
    assert_eq!(ledger.add_block(block), Ok(Outcome::Extended));
    assert_eq!(ledger.tip(), hash);
    assert_eq!(ledger.height(), 1);
    assert!(ledger.contains(&hash));
}

#[test]
fn build_block_on_unknown_parent_gives_nothing() {
    let ledger = new_ledger();
    assert!(
        ledger
            .build_block_on(&Hash::from_bytes([9; 32]), &[])
            .is_none()
    );
}

#[test]
fn second_block_on_same_parent_is_kept_as_branch() {
    let mut ledger = new_ledger();
    let genesis = ledger.tip();
    let first = block_on(&ledger, genesis, &[tx(1, 0, Action::Move(Direction::East))]);
    let second = block_on(&ledger, genesis, &[tx(2, 0, Action::Move(Direction::West))]);
    let (first_hash, second_hash) = (first.hash(), second.hash());
    ledger.add_block(first).expect("первый блок верен");
    let outcome = ledger.add_block(second).expect("второй блок тоже верен");

    assert!(ledger.contains(&first_hash));
    assert!(ledger.contains(&second_hash));
    assert_eq!(ledger.storage().len(), 3);
    assert_eq!(ledger.height(), 1);
    // При равной высоте основной считается ветвь, у вершины которой контрольная сумма меньше.
    let winner = first_hash.min(second_hash);
    assert_eq!(ledger.tip(), winner);
    if winner == first_hash {
        assert_eq!(outcome, Outcome::SideBranch);
    } else {
        assert_eq!(
            outcome,
            Outcome::Reorganized {
                removed: vec![first_hash],
                added: vec![second_hash]
            }
        );
    }
}

#[test]
fn order_of_arrival_does_not_change_the_winner() {
    let mut forward = new_ledger();
    let mut backward = new_ledger();
    let genesis = forward.tip();
    let first = block_on(&forward, genesis, &[tx(1, 0, Action::Wait)]);
    let second = block_on(&forward, genesis, &[tx(2, 0, Action::Wait)]);
    forward.add_block(first.clone()).expect("блок верен");
    forward.add_block(second.clone()).expect("блок верен");
    backward.add_block(second).expect("блок верен");
    backward.add_block(first).expect("блок верен");
    assert_eq!(forward.tip(), backward.tip());
    assert_eq!(forward.state(), backward.state());
}

#[test]
fn every_block_remembers_its_own_state() {
    let mut ledger = new_ledger();
    let genesis = ledger.tip();
    let east = block_on(&ledger, genesis, &[tx(1, 0, Action::Move(Direction::East))]);
    let south = block_on(
        &ledger,
        genesis,
        &[tx(1, 0, Action::Move(Direction::South))],
    );
    let (east_hash, south_hash) = (east.hash(), south.hash());
    ledger.add_block(east).expect("блок верен");
    ledger.add_block(south).expect("блок верен");

    let position_at = |hash: &Hash| {
        let state = ledger.state_at(hash).expect("блок принят");
        state
            .game()
            .player(PlayerId(1))
            .expect("игрок есть")
            .position
    };
    assert_eq!(position_at(&genesis), Position { x: 1, y: 1 });
    assert_eq!(position_at(&east_hash), Position { x: 2, y: 1 });
    assert_eq!(position_at(&south_hash), Position { x: 1, y: 2 });
    assert_eq!(ledger.state_at(&genesis), Some(&ChainState::genesis()));
    assert_eq!(ledger.state_at(&Hash::from_bytes([9; 32])), None);
}

#[test]
fn known_block_is_not_accepted_twice() {
    let mut ledger = new_ledger();
    let block = block_on(&ledger, ledger.tip(), &[tx(1, 0, Action::Wait)]);
    let hash = block.hash();
    ledger.add_block(block.clone()).expect("блок верен");
    assert_eq!(ledger.add_block(block), Err(ChainError::AlreadyKnown(hash)));
    assert_eq!(
        ledger.add_block(Block::genesis()),
        Err(ChainError::AlreadyKnown(Block::genesis().hash()))
    );
    assert_eq!(ledger.storage().len(), 2);
}

#[test]
fn height_is_checked_against_the_named_parent() {
    let mut ledger = new_ledger();
    let genesis = ledger.tip();
    let first = block_on(&ledger, genesis, &[tx(1, 0, Action::Wait)]);
    ledger.add_block(first).expect("блок верен");
    // Блок поверх начального обязан иметь высоту 1, хотя вершина журнала уже на высоте 1.
    let rival = block_on(&ledger, genesis, &[tx(2, 0, Action::Wait)]);
    assert_eq!(rival.header().height, 1);
    assert!(ledger.add_block(rival).is_ok());
}
