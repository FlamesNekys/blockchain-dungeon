use chain::{Block, BlockHeader, ChainError, Hash, Ledger, MemoryStorage, Outcome, Storage};

const DIFFICULTY: u32 = 12;
// Наименьшее число, при котором первый блок без транзакций имеет двенадцать нулевых битов в начале суммы.
const KNOWN_NONCE: u64 = 2219;

fn hash_starting_with(first: u8, second: u8) -> Hash {
    let mut bytes = [0xff; 32];
    bytes[0] = first;
    bytes[1] = second;
    Hash::from_bytes(bytes)
}

fn first_block(nonce: u64) -> Block {
    let ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище открывается");
    let (block, _) = ledger.build_block(&[]);
    let header = BlockHeader {
        nonce,
        ..block.header().clone()
    };
    Block::new(header, Vec::new())
}

#[test]
fn leading_zero_bits_are_counted_from_the_first_byte() {
    assert_eq!(hash_starting_with(0x80, 0xff).leading_zero_bits(), 0);
    assert_eq!(hash_starting_with(0x01, 0xff).leading_zero_bits(), 7);
    assert_eq!(hash_starting_with(0x00, 0xff).leading_zero_bits(), 8);
    assert_eq!(hash_starting_with(0x00, 0x1f).leading_zero_bits(), 11);
    assert_eq!(hash_starting_with(0x00, 0x00).leading_zero_bits(), 16);
    assert_eq!(Hash::ZERO.leading_zero_bits(), 256);
}

#[test]
fn ledger_without_settings_requires_no_work() {
    let mut ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище открывается");
    assert_eq!(ledger.difficulty(), 0);
    assert_eq!(ledger.add_block(first_block(0)), Ok(Outcome::Extended));
}

#[test]
fn block_without_work_is_refused() {
    let mut ledger = Ledger::with_settings(MemoryStorage::new(), Vec::new(), DIFFICULTY)
        .expect("пустое хранилище открывается");
    assert_eq!(ledger.difficulty(), DIFFICULTY);
    assert_eq!(
        ledger.add_block(first_block(0)),
        Err(ChainError::NotEnoughWork {
            required: DIFFICULTY,
            got: 0
        })
    );
    assert_eq!(ledger.height(), 0, "отказ не меняет журнал");
}

#[test]
fn block_with_enough_work_is_accepted() {
    let block = first_block(KNOWN_NONCE);
    assert!(block.hash().leading_zero_bits() >= DIFFICULTY);
    let mut ledger = Ledger::with_settings(MemoryStorage::new(), Vec::new(), DIFFICULTY)
        .expect("пустое хранилище открывается");
    assert_eq!(ledger.add_block(block), Ok(Outcome::Extended));
    assert_eq!(ledger.height(), 1);
}

#[test]
fn genesis_block_needs_no_work() {
    let ledger = Ledger::with_settings(MemoryStorage::new(), Vec::new(), 200)
        .expect("начальный блок освобождён от проверки работы");
    assert_eq!(ledger.tip(), Block::genesis().hash());
}

#[test]
fn work_is_checked_before_the_parent_is_looked_up() {
    let header = BlockHeader {
        parent: hash_starting_with(0xaa, 0xbb),
        nonce: 0,
        ..first_block(0).header().clone()
    };
    let orphan = Block::new(header, Vec::new());
    let got = orphan.hash().leading_zero_bits();
    assert!(got < DIFFICULTY, "для этого теста нужен блок без работы");
    let mut ledger = Ledger::with_settings(MemoryStorage::new(), Vec::new(), DIFFICULTY)
        .expect("пустое хранилище открывается");
    assert_eq!(
        ledger.add_block(orphan),
        Err(ChainError::NotEnoughWork {
            required: DIFFICULTY,
            got
        })
    );
}

#[test]
fn stored_blocks_are_checked_again_on_opening() {
    let mut storage = MemoryStorage::new();
    storage
        .put(Block::genesis())
        .expect("начальный блок кладётся");
    storage.put(first_block(0)).expect("блок кладётся");
    let reopened = Ledger::with_settings(storage, Vec::new(), DIFFICULTY);
    assert!(matches!(
        reopened,
        Err(ChainError::NotEnoughWork {
            required: DIFFICULTY,
            got: 0
        })
    ));
}
