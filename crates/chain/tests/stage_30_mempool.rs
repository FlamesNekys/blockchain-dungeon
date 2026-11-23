use chain::{
    Admission, Block, ChainState, Hash, Ledger, MemoryStorage, Mempool, Outcome, Transaction,
};
use game::{Action, Direction, PlayerId};

fn tx(sender: u32, nonce: u64, action: Action) -> Transaction {
    Transaction {
        sender: PlayerId(sender),
        nonce,
        action,
    }
}

fn wait(sender: u32, nonce: u64) -> Transaction {
    tx(sender, nonce, Action::Wait)
}

#[test]
fn new_mempool_is_empty() {
    let mempool = Mempool::new();
    assert!(mempool.is_empty());
    assert_eq!(mempool.len(), 0);
    assert_eq!(mempool.select(&ChainState::genesis(), 10).len(), 0);
}

#[test]
fn same_transaction_is_not_queued_twice() {
    let mut mempool = Mempool::new();
    assert_eq!(mempool.insert(wait(1, 0)), Admission::Added);
    assert_eq!(mempool.insert(wait(1, 0)), Admission::Duplicate);
    assert_eq!(mempool.len(), 1);
    assert!(mempool.contains(&wait(1, 0)));
}

#[test]
fn rival_transaction_with_same_number_is_refused() {
    let mut mempool = Mempool::new();
    let first = tx(1, 0, Action::Move(Direction::East));
    let rival = tx(1, 0, Action::Move(Direction::South));
    assert_eq!(mempool.insert(first.clone()), Admission::Added);
    assert_eq!(mempool.insert(rival.clone()), Admission::Conflict);
    assert!(mempool.contains(&first));
    assert!(!mempool.contains(&rival));
}

#[test]
fn selection_goes_by_player_then_by_number() {
    let mut mempool = Mempool::new();
    for transaction in [wait(2, 1), wait(1, 1), wait(2, 0), wait(1, 0), wait(1, 2)] {
        mempool.insert(transaction);
    }
    let selected = mempool.select(&ChainState::genesis(), 10);
    assert_eq!(
        selected,
        [wait(1, 0), wait(1, 1), wait(1, 2), wait(2, 0), wait(2, 1)]
    );
    assert_eq!(mempool.len(), 5, "выбор ничего не убирает из очереди");
}

#[test]
fn selection_stops_at_a_gap_in_numbers() {
    let mut mempool = Mempool::new();
    for transaction in [wait(1, 0), wait(1, 2), wait(1, 3), wait(2, 1)] {
        mempool.insert(transaction);
    }
    // У первого игрока нет хода с номером 1, у второго нет хода с номером 0.
    assert_eq!(mempool.select(&ChainState::genesis(), 10), [wait(1, 0)]);
}

#[test]
fn selection_starts_from_the_number_the_state_expects() {
    let mut state = ChainState::genesis();
    state.apply(&wait(1, 0)).expect("ход разрешён");
    let mut mempool = Mempool::new();
    for transaction in [wait(1, 0), wait(1, 1), wait(1, 2)] {
        mempool.insert(transaction);
    }
    assert_eq!(mempool.select(&state, 10), [wait(1, 1), wait(1, 2)]);
}

#[test]
fn selection_respects_the_limit() {
    let mut mempool = Mempool::new();
    for transaction in [wait(1, 0), wait(1, 1), wait(2, 0)] {
        mempool.insert(transaction);
    }
    assert_eq!(
        mempool.select(&ChainState::genesis(), 2),
        [wait(1, 0), wait(1, 1)]
    );
    assert_eq!(mempool.select(&ChainState::genesis(), 0).len(), 0);
}

#[test]
fn removal_takes_out_exactly_that_transaction() {
    let mut mempool = Mempool::new();
    mempool.insert(tx(1, 0, Action::Move(Direction::East)));
    assert!(!mempool.remove(&tx(1, 0, Action::Move(Direction::South))));
    assert_eq!(mempool.len(), 1);
    assert!(mempool.remove(&tx(1, 0, Action::Move(Direction::East))));
    assert!(mempool.is_empty());
}

#[test]
fn accepted_block_clears_its_transactions() {
    let mut ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище годится");
    let mut mempool = Mempool::new();
    for transaction in [wait(1, 0), wait(1, 1), wait(2, 0), wait(2, 2)] {
        mempool.insert(transaction);
    }
    let (block, rejected) = ledger.build_block(&mempool.select(ledger.state(), 10));
    assert_eq!(rejected.len(), 0);
    assert_eq!(block.transactions().len(), 3);
    ledger.add_block(block).expect("блок верен");
    mempool.reconcile([], ledger.state());
    assert_eq!(mempool.len(), 1);
    assert!(
        mempool.contains(&wait(2, 2)),
        "ход после пропуска продолжает ждать"
    );
}

fn block_on(ledger: &Ledger<MemoryStorage>, parent: Hash, transactions: &[Transaction]) -> Block {
    let (block, rejected) = ledger
        .build_block_on(&parent, transactions)
        .expect("предыдущий блок известен");
    assert_eq!(rejected.len(), 0);
    block
}

// Принимает блок и приводит очередь в согласие с журналом, как это будет делать узел сети.
fn accept(ledger: &mut Ledger<MemoryStorage>, mempool: &mut Mempool, block: Block) -> Outcome {
    let outcome = ledger.add_block(block).expect("блок верен");
    let returned = match &outcome {
        Outcome::Reorganized { removed, .. } => ledger.transactions_in(removed),
        Outcome::Extended | Outcome::SideBranch => Vec::new(),
    };
    mempool.reconcile(returned, ledger.state());
    outcome
}

#[test]
fn transactions_of_dropped_branch_return_to_the_queue() {
    let mut ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище годится");
    let mut mempool = Mempool::new();
    let genesis = ledger.tip();

    // Ветвь a: в ней ходят оба игрока.
    let a1 = block_on(&ledger, genesis, &[wait(1, 0), wait(2, 0)]);
    assert_eq!(
        accept(&mut ledger, &mut mempool, a1.clone()),
        Outcome::Extended
    );
    assert!(mempool.is_empty());

    // Ветвь b длиннее. В ней есть тот же ход первого игрока, а хода второго нет.
    let b1 = block_on(&ledger, genesis, &[wait(1, 0)]);
    let b1_hash = b1.hash();
    let first = accept(&mut ledger, &mut mempool, b1);
    let b2 = block_on(&ledger, b1_hash, &[]);
    let b2_hash = b2.hash();
    let second = accept(&mut ledger, &mut mempool, b2);

    // Ветвь a покидает основную ветвь ровно один раз: либо сразу (если у b1 меньше контрольная сумма),
    // либо когда ветвь b становится длиннее.
    let dropped_a = |outcome: &Outcome| matches!(outcome, Outcome::Reorganized { removed, .. } if *removed == [a1.hash()]);
    assert_ne!(dropped_a(&first), dropped_a(&second));
    assert_eq!(ledger.tip(), b2_hash);

    assert!(
        !mempool.contains(&wait(1, 0)),
        "этот ход есть в новой ветви"
    );
    assert!(
        mempool.contains(&wait(2, 0)),
        "этого хода в новой ветви нет, он снова ждёт"
    );
    assert_eq!(mempool.len(), 1);
}

#[test]
fn rival_of_an_included_transaction_is_dropped() {
    let mut state = ChainState::genesis();
    state
        .apply(&tx(1, 0, Action::Move(Direction::East)))
        .expect("ход разрешён");
    let mut mempool = Mempool::new();
    // В основную ветвь вошёл один ход с номером 0, а из отброшенной ветви вернулся другой.
    mempool.reconcile(
        [tx(1, 0, Action::Move(Direction::South)), wait(1, 1)],
        &state,
    );
    assert_eq!(mempool.len(), 1);
    assert!(mempool.contains(&wait(1, 1)));
}
