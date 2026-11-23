use chain::{
    Block, BlockHeader, CountingStorage, Encode, Hash, Ledger, MemoryStorage, Storage, Transaction,
};
use game::{Action, PlayerId};

fn block(height: u64) -> Block {
    let header = BlockHeader {
        parent: Hash::ZERO,
        height,
        state_root: Hash::ZERO,
        tx_root: Block::tx_root(&[]),
        nonce: 0,
    };
    Block::new(header, Vec::new())
}

#[test]
fn asking_for_hash_does_not_change_equality() {
    let asked = block(1);
    let fresh = block(1);
    let _ = asked.hash();
    assert_eq!(asked, fresh);
    assert_eq!(asked.hash(), fresh.hash());
    assert_ne!(asked, block(2));
}

#[test]
fn hash_is_stable_and_equals_header_sum() {
    let block = block(3);
    let first = block.hash();
    assert_eq!(block.hash(), first);
    assert_eq!(first, block.header().digest());
}

#[test]
fn copy_of_a_block_has_the_same_hash() {
    let original = block(4);
    let before = original.clone();
    let hash = original.hash();
    let after = original.clone();
    assert_eq!(before.hash(), hash);
    assert_eq!(after.hash(), hash);
}

#[test]
fn hash_does_not_get_into_block_bytes() {
    let asked = block(5);
    let _ = asked.hash();
    assert_eq!(asked.to_bytes(), block(5).to_bytes());
}

#[test]
fn lookups_are_counted_through_shared_reference() {
    let mut storage = CountingStorage::new(MemoryStorage::new());
    storage.put(block(1)).expect("блок принимается");
    assert_eq!(storage.gets(), 0);
    let reader: &CountingStorage<MemoryStorage> = &storage;
    assert!(reader.get(&block(1).hash()).is_some());
    assert!(reader.get(&Hash::ZERO).is_none());
    assert_eq!(reader.gets(), 2);
    assert_eq!(reader.puts(), 1);
}

#[test]
fn ledger_lookups_are_visible_in_the_counter() {
    let mut ledger =
        Ledger::new(CountingStorage::new(MemoryStorage::new())).expect("пустое хранилище годится");
    let transaction = Transaction {
        sender: PlayerId(1),
        nonce: 0,
        action: Action::Wait,
    };
    let (block, _) = ledger.build_block(&[transaction]);
    ledger.add_block(block).expect("блок верен");
    let before = ledger.storage().gets();
    assert_eq!(ledger.ancestors(ledger.tip()).count(), 2);
    assert_eq!(
        ledger.storage().gets(),
        before + 2,
        "перебор предков ищет в хранилище каждый блок"
    );
}
