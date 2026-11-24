use std::thread;

use chain::{Block, CountingStorage, FileStorage, Ledger, MemoryStorage, Mempool, Storage};

fn assert_send<T: Send>() {}
fn assert_sync<T: Sync>() {}

#[test]
fn chain_types_can_cross_threads() {
    assert_send::<Block>();
    assert_sync::<Block>();
    assert_send::<Ledger<MemoryStorage>>();
    assert_sync::<Ledger<MemoryStorage>>();
    assert_send::<Ledger<FileStorage>>();
    assert_send::<Ledger<CountingStorage<MemoryStorage>>>();
    assert_sync::<CountingStorage<MemoryStorage>>();
    assert_send::<Mempool>();
}

#[test]
fn ledger_moves_into_another_thread() {
    let ledger = Ledger::new(MemoryStorage::new()).expect("пустое хранилище открывается");
    let handle = thread::spawn(move || {
        let mut ledger = ledger;
        let (block, _) = ledger.build_block(&[]);
        ledger
            .add_block(block)
            .expect("блок без транзакций принимается");
        ledger
    });
    let ledger = handle
        .join()
        .expect("поток не должен останавливаться аварийно");
    assert_eq!(ledger.height(), 1);
}

#[test]
fn block_hash_is_shared_between_threads() {
    let block = Block::genesis();
    let hashes: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = (0..4).map(|_| scope.spawn(|| block.hash())).collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .expect("поток не должен останавливаться аварийно")
            })
            .collect()
    });
    assert!(hashes.iter().all(|hash| *hash == block.hash()));
}

#[test]
fn counting_storage_counts_lookups_from_several_threads() {
    let mut storage = CountingStorage::new(MemoryStorage::new());
    let genesis = Block::genesis();
    storage.put(genesis.clone()).expect("первый блок кладётся");
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..1000 {
                    assert!(storage.get(&genesis.hash()).is_some());
                }
            });
        }
    });
    assert_eq!(storage.gets(), 4000);
}
