use chain::{Block, Hash, Ledger, MemoryStorage, Outcome, Storage, Transaction};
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

fn block_on(ledger: &Ledger<MemoryStorage>, parent: Hash, transactions: &[Transaction]) -> Block {
    let (block, rejected) = ledger
        .build_block_on(&parent, transactions)
        .expect("предыдущий блок известен");
    assert_eq!(rejected.len(), 0);
    block
}

// Журнал с двумя ветвями от начального блока:
//   начальный -> a1 -> a2          (первый игрок идёт на восток)
//   начальный -> b1 -> b2 -> b3    (второй игрок идёт на запад)
// Блоки возвращаются в порядке a1, a2, b1, b2, b3. Ветвь b добавлена не полностью: без b3.
fn two_branches() -> (Ledger<MemoryStorage>, Vec<Block>) {
    let mut ledger = new_ledger();
    let genesis = ledger.tip();
    let a1 = block_on(&ledger, genesis, &[tx(1, 0, Action::Move(Direction::East))]);
    ledger.add_block(a1.clone()).expect("блок верен");
    let a2 = block_on(
        &ledger,
        a1.hash(),
        &[tx(1, 1, Action::Move(Direction::East))],
    );
    ledger.add_block(a2.clone()).expect("блок верен");

    let b1 = block_on(&ledger, genesis, &[tx(2, 0, Action::Move(Direction::West))]);
    assert_eq!(ledger.add_block(b1.clone()), Ok(Outcome::SideBranch));
    let b2 = block_on(
        &ledger,
        b1.hash(),
        &[tx(2, 1, Action::Move(Direction::West))],
    );
    ledger.add_block(b2.clone()).expect("блок верен");
    let b3 = block_on(&ledger, b2.hash(), &[tx(1, 0, Action::Wait)]);
    (ledger, vec![a1, a2, b1, b2, b3])
}

#[test]
fn shorter_branch_does_not_move_the_tip() {
    let (ledger, blocks) = two_branches();
    let a_tip = blocks[1].hash();
    let b_tip = blocks[3].hash();
    assert_eq!(ledger.height(), 2);
    assert_eq!(ledger.tip(), a_tip.min(b_tip));
}

#[test]
fn longer_branch_becomes_main() {
    let (mut ledger, blocks) = two_branches();
    let hashes: Vec<Hash> = blocks.iter().map(Block::hash).collect();
    let was_on_a = ledger.tip() == hashes[1];
    let outcome = ledger.add_block(blocks[4].clone()).expect("блок верен");
    if was_on_a {
        let expected = Outcome::Reorganized {
            removed: vec![hashes[1], hashes[0]],
            added: vec![hashes[2], hashes[3], hashes[4]],
        };
        assert_eq!(outcome, expected);
    } else {
        assert_eq!(outcome, Outcome::Extended);
    }
    assert_eq!(ledger.tip(), hashes[4]);
    assert_eq!(ledger.height(), 3);
}

#[test]
fn state_after_reorganization_equals_replay_of_the_winning_branch() {
    let (mut ledger, blocks) = two_branches();
    ledger.add_block(blocks[4].clone()).expect("блок верен");

    let mut replay = new_ledger();
    for block in &blocks[2..] {
        assert_eq!(replay.add_block(block.clone()), Ok(Outcome::Extended));
    }
    assert_eq!(ledger.state(), replay.state());
    assert_eq!(ledger.tip(), replay.tip());

    let game = ledger.state().game();
    assert_eq!(
        game.player(PlayerId(1)).expect("игрок есть").position,
        Position { x: 1, y: 1 }
    );
    assert_eq!(
        game.player(PlayerId(2)).expect("игрок есть").position,
        Position { x: 3, y: 3 }
    );
    assert_eq!(ledger.state().next_nonce(PlayerId(1)), 1);
    assert_eq!(ledger.state().next_nonce(PlayerId(2)), 2);
}

#[test]
fn queries_follow_the_main_branch() {
    let (mut ledger, blocks) = two_branches();
    ledger.add_block(blocks[4].clone()).expect("блок верен");
    assert_eq!(ledger.block_at_height(1), Some(&blocks[2]));
    assert_eq!(ledger.block_at_height(3), Some(&blocks[4]));
    let of_first: Vec<&Action> = ledger
        .transactions_of(PlayerId(1))
        .map(|tx| &tx.action)
        .collect();
    assert_eq!(of_first, [&Action::Wait]);
    assert_eq!(ledger.transactions_of(PlayerId(2)).count(), 2);
}

#[test]
fn common_ancestor_of_two_branches_is_the_fork_point() {
    let (ledger, blocks) = two_branches();
    let genesis = Block::genesis().hash();
    assert_eq!(
        ledger.common_ancestor(blocks[1].hash(), blocks[3].hash()),
        Some(genesis)
    );
    assert_eq!(
        ledger.common_ancestor(blocks[1].hash(), blocks[0].hash()),
        Some(blocks[0].hash())
    );
}

#[test]
fn transactions_of_removed_blocks_can_be_collected() {
    let (ledger, blocks) = two_branches();
    let removed = [blocks[1].hash(), blocks[0].hash()];
    let transactions = ledger.transactions_in(&removed);
    assert_eq!(
        transactions,
        [
            tx(1, 1, Action::Move(Direction::East)),
            tx(1, 0, Action::Move(Direction::East))
        ]
    );
    assert_eq!(
        ledger.transactions_in(&[Hash::from_bytes([9; 32])]).len(),
        0
    );
}

#[test]
fn reopened_storage_restores_all_branches() {
    let (mut ledger, blocks) = two_branches();
    ledger.add_block(blocks[4].clone()).expect("блок верен");
    let mut copy = MemoryStorage::new();
    for position in 0..ledger.storage().len() {
        copy.put(
            ledger
                .storage()
                .get_at(position)
                .expect("блок есть")
                .clone(),
        )
        .expect("блока ещё нет");
    }
    let reopened = Ledger::new(copy).expect("цепочка в хранилище верна");
    assert_eq!(reopened.tip(), ledger.tip());
    assert_eq!(reopened.state(), ledger.state());
    for block in &blocks {
        assert!(reopened.contains(&block.hash()));
    }
}

#[test]
fn empty_blocks_do_not_change_state() {
    let mut ledger = new_ledger();
    let genesis = ledger.tip();
    let empty = block_on(&ledger, genesis, &[]);
    let hash = empty.hash();
    ledger.add_block(empty).expect("блок верен");
    assert_eq!(ledger.state_at(&hash), ledger.state_at(&genesis));
}
