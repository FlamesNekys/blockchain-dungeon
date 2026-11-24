use std::cell::Cell;

use chain::{BlockHeader, Encode, Ledger, MemoryStorage, Search, search_nonce};

// Наименьшее число, при котором первый блок без транзакций имеет двенадцать нулевых битов в начале суммы.
const KNOWN_NONCE: u64 = 2219;

fn first_header() -> BlockHeader {
    let ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище открывается");
    let (block, _) = ledger.build_block(&[]);
    block.header().clone()
}

fn bits_with(header: &BlockHeader, nonce: u64) -> u32 {
    let candidate = BlockHeader {
        nonce,
        ..header.clone()
    };
    candidate.digest().leading_zero_bits()
}

#[test]
fn search_from_zero_finds_the_smallest_number() {
    let header = first_header();
    let search = search_nonce(&header, 12, 0, 1, || false);
    assert_eq!(
        search,
        Search {
            nonce: Some(KNOWN_NONCE),
            attempts: KNOWN_NONCE + 1
        }
    );
    assert!(bits_with(&header, KNOWN_NONCE) >= 12);
}

#[test]
fn zero_difficulty_accepts_the_first_number() {
    let search = search_nonce(&first_header(), 0, 77, 5, || false);
    assert_eq!(
        search,
        Search {
            nonce: Some(77),
            attempts: 1
        }
    );
}

#[test]
fn search_visits_only_its_own_numbers() {
    let header = first_header();
    let search = search_nonce(&header, 8, 3, 4, || false);
    let nonce = search
        .nonce
        .expect("при сложности 8 число находится быстро");
    assert_eq!(
        nonce % 4,
        3,
        "поток с началом 3 и шагом 4 видит числа 3, 7, 11..."
    );
    assert!(bits_with(&header, nonce) >= 8);
    assert_eq!(search.attempts, (nonce - 3) / 4 + 1);
}

#[test]
fn zero_step_counts_as_one() {
    let search = search_nonce(&first_header(), 12, 0, 0, || false);
    assert_eq!(search.nonce, Some(KNOWN_NONCE));
}

#[test]
fn raised_flag_prevents_any_attempt() {
    let search = search_nonce(&first_header(), 12, 0, 1, || true);
    assert_eq!(
        search,
        Search {
            nonce: None,
            attempts: 0
        }
    );
}

#[test]
fn search_stops_when_asked() {
    let questions = Cell::new(0_u32);
    let should_stop = || {
        questions.set(questions.get() + 1);
        questions.get() > 100
    };
    // Двести нулевых битов подряд не выпадут никогда: перебор может закончиться только остановкой.
    let search = search_nonce(&first_header(), 200, 0, 1, should_stop);
    assert_eq!(
        search,
        Search {
            nonce: None,
            attempts: 100
        }
    );
}

#[test]
fn search_ends_quietly_when_numbers_run_out() {
    let search = search_nonce(&first_header(), 200, u64::MAX - 5, 4, || false);
    assert_eq!(
        search,
        Search {
            nonce: None,
            attempts: 2
        }
    );
}

#[test]
fn header_is_not_changed_by_the_search() {
    let header = first_header();
    let copy = header.clone();
    let _ = search_nonce(&header, 8, 0, 1, || false);
    assert_eq!(header, copy);
    assert_eq!(header.nonce, 0);
}
