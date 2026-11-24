use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use chain::{
    Block, BlockHeader, Encode, Ledger, MemoryStorage, Outcome, Transaction, mine, mine_block,
};
use game::{Action, Direction, PlayerId};

// Наименьшее число, при котором первый блок без транзакций имеет двенадцать нулевых битов в начале суммы.
const KNOWN_NONCE: u64 = 2219;

fn first_header() -> BlockHeader {
    let ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище открывается");
    let (block, _) = ledger.build_block(&[]);
    block.header().clone()
}

#[test]
fn one_thread_finds_the_smallest_number() {
    let stop = AtomicBool::new(false);
    let outcome = mine(&first_header(), 12, 1, &stop);
    let header = outcome.header.expect("число должно найтись");
    assert_eq!(header.nonce, KNOWN_NONCE);
    assert_eq!(outcome.attempts, KNOWN_NONCE + 1);
}

#[test]
fn several_threads_find_a_valid_number() {
    let original = first_header();
    let stop = AtomicBool::new(false);
    let outcome = mine(&original, 16, 4, &stop);
    let header = outcome.header.expect("число должно найтись");
    assert!(header.digest().leading_zero_bits() >= 16);
    assert!(outcome.attempts >= 1);
    assert_eq!(
        BlockHeader { nonce: 0, ..header },
        original,
        "подбор меняет только подбираемое число"
    );
    assert!(
        !stop.load(Ordering::Relaxed),
        "внешнюю отметку функция не трогает"
    );
}

#[test]
fn zero_threads_count_as_one() {
    let stop = AtomicBool::new(false);
    let outcome = mine(&first_header(), 12, 0, &stop);
    assert_eq!(outcome.header.map(|header| header.nonce), Some(KNOWN_NONCE));
}

#[test]
fn raised_flag_cancels_before_the_first_attempt() {
    let stop = AtomicBool::new(true);
    let outcome = mine(&first_header(), 12, 4, &stop);
    assert_eq!(outcome.header, None);
    assert_eq!(outcome.attempts, 0);
}

#[test]
fn flag_raised_from_another_thread_stops_all_workers() {
    let header = first_header();
    let stop = AtomicBool::new(false);
    let outcome = thread::scope(|scope| {
        // Двести нулевых битов подряд не выпадут никогда: закончить подбор может только отметка.
        let miner = scope.spawn(|| mine(&header, 200, 4, &stop));
        thread::sleep(Duration::from_millis(20));
        stop.store(true, Ordering::Relaxed);
        miner
            .join()
            .expect("поток подбора не должен останавливаться аварийно")
    });
    assert_eq!(outcome.header, None);
}

#[test]
fn mined_block_keeps_transactions_and_is_accepted() {
    let difficulty = 14;
    let mut ledger = Ledger::with_settings(MemoryStorage::new(), Vec::new(), difficulty)
        .expect("пустое хранилище открывается");
    let walk = Transaction {
        sender: PlayerId(1),
        nonce: 0,
        action: Action::Move(Direction::East),
    };
    let (draft, rejected) = ledger.build_block(std::slice::from_ref(&walk));
    assert_eq!(rejected.len(), 0);
    let stop = AtomicBool::new(false);
    let block = mine_block(&draft, difficulty, 4, &stop).expect("число должно найтись");
    assert_eq!(block.transactions(), [walk]);
    assert!(block.hash().leading_zero_bits() >= difficulty);
    assert_eq!(ledger.add_block(block), Ok(Outcome::Extended));
    assert_eq!(ledger.height(), 1);
}

#[test]
fn cancelled_block_search_returns_nothing() {
    let stop = AtomicBool::new(true);
    assert_eq!(mine_block(&Block::genesis(), 200, 2, &stop), None);
}
