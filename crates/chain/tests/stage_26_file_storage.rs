use std::fs;
use std::path::PathBuf;

use chain::{
    Block, BlockHeader, Encode, FileStorage, Hash, Ledger, Storage, StorageError, Transaction,
};
use game::{Action, Direction, PlayerId};

// У каждого теста свой файл: тесты выполняются одновременно и не должны мешать друг другу.
fn temp_file(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("dungeon-{}-{name}.blocks", std::process::id()));
    let _ = fs::remove_file(&path);
    path
}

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

fn tx(sender: u32, nonce: u64, action: Action) -> Transaction {
    Transaction {
        sender: PlayerId(sender),
        nonce,
        action,
    }
}

#[test]
fn new_file_is_created_empty() {
    let path = temp_file("new");
    let storage = FileStorage::open(&path).expect("файл создаётся");
    assert!(storage.is_empty());
    assert!(path.exists());
    fs::remove_file(&path).expect("файл удаляется");
}

#[test]
fn blocks_survive_reopening() {
    let path = temp_file("reopen");
    {
        let mut storage = FileStorage::open(&path).expect("файл создаётся");
        storage.put(block(1)).expect("блок записывается");
        storage.put(block(2)).expect("блок записывается");
        assert_eq!(
            storage.put(block(1)),
            Err(StorageError::Duplicate(block(1).hash()))
        );
        assert_eq!(storage.len(), 2);
    }
    let storage = FileStorage::open(&path).expect("файл читается");
    assert_eq!(storage.len(), 2);
    assert_eq!(storage.get_at(0), Some(&block(1)));
    assert_eq!(storage.get_at(1), Some(&block(2)));
    assert_eq!(storage.get(&block(2).hash()), Some(&block(2)));
    assert_eq!(storage.get(&block(3).hash()), None);
    fs::remove_file(&path).expect("файл удаляется");
}

#[test]
fn file_is_length_then_block_for_every_block() {
    let path = temp_file("format");
    {
        let mut storage = FileStorage::open(&path).expect("файл создаётся");
        storage.put(block(1)).expect("блок записывается");
        storage.put(block(2)).expect("блок записывается");
    }
    let mut expected = Vec::new();
    for height in [1, 2] {
        let body = block(height).to_bytes();
        u32::try_from(body.len())
            .expect("блок маленький")
            .encode(&mut expected);
        expected.extend_from_slice(&body);
    }
    assert_eq!(fs::read(&path).expect("файл читается"), expected);
    fs::remove_file(&path).expect("файл удаляется");
}

#[test]
fn half_written_tail_is_dropped() {
    let path = temp_file("tail");
    {
        let mut storage = FileStorage::open(&path).expect("файл создаётся");
        storage.put(block(1)).expect("блок записывается");
        storage.put(block(2)).expect("блок записывается");
    }
    let whole = fs::read(&path).expect("файл читается");
    let one_record = whole.len() / 2;
    // Запись второго блока оборвана: от неё остались длина и несколько байтов.
    fs::write(&path, &whole[..one_record + 10]).expect("файл записывается");

    let mut storage = FileStorage::open(&path).expect("оборванный хвост не мешает открытию");
    assert_eq!(storage.len(), 1);
    assert_eq!(storage.get_at(0), Some(&block(1)));
    assert_eq!(
        fs::read(&path).expect("файл читается").len(),
        one_record,
        "файл укорочен до целого блока"
    );

    storage
        .put(block(3))
        .expect("после починки запись продолжается");
    drop(storage);
    let storage = FileStorage::open(&path).expect("файл читается");
    assert_eq!(storage.len(), 2);
    assert_eq!(storage.get_at(1), Some(&block(3)));
    fs::remove_file(&path).expect("файл удаляется");
}

#[test]
fn tail_shorter_than_length_field_is_dropped() {
    let path = temp_file("short-tail");
    {
        let mut storage = FileStorage::open(&path).expect("файл создаётся");
        storage.put(block(1)).expect("блок записывается");
    }
    let mut bytes = fs::read(&path).expect("файл читается");
    let whole = bytes.len();
    bytes.extend_from_slice(&[9, 9]);
    fs::write(&path, &bytes).expect("файл записывается");
    let storage = FileStorage::open(&path).expect("оборванный хвост не мешает открытию");
    assert_eq!(storage.len(), 1);
    assert_eq!(fs::read(&path).expect("файл читается").len(), whole);
    fs::remove_file(&path).expect("файл удаляется");
}

#[test]
fn damaged_whole_record_is_an_error() {
    let path = temp_file("damaged");
    {
        let mut storage = FileStorage::open(&path).expect("файл создаётся");
        storage.put(block(1)).expect("блок записывается");
        storage.put(block(2)).expect("блок записывается");
    }
    let mut bytes = fs::read(&path).expect("файл читается");
    // В первой записи длина объявлена на один байт меньше настоящей: запись целая, но блок в ней не разбирается.
    bytes[0] -= 1;
    fs::write(&path, &bytes).expect("файл записывается");
    assert!(matches!(
        FileStorage::open(&path),
        Err(StorageError::Corrupted { position: 0 })
    ));
    fs::remove_file(&path).expect("файл удаляется");
}

#[test]
fn unreadable_path_is_an_io_error() {
    let path = std::env::temp_dir()
        .join("dungeon-no-such-folder")
        .join("blocks");
    assert!(matches!(FileStorage::open(&path), Err(StorageError::Io(_))));
}

#[test]
fn ledger_continues_after_restart() {
    let path = temp_file("ledger");
    let (tip, state) = {
        let storage = FileStorage::open(&path).expect("файл создаётся");
        let mut ledger = Ledger::new(storage).expect("пустое хранилище годится");
        for (nonce, direction) in [(0, Direction::East), (1, Direction::East)] {
            let (block, _) = ledger.build_block(&[tx(1, nonce, Action::Move(direction))]);
            ledger.add_block(block).expect("блок верен");
        }
        (ledger.tip(), ledger.state().clone())
    };
    let reopened = Ledger::new(FileStorage::open(&path).expect("файл читается"))
        .expect("цепочка в файле верна");
    assert_eq!(reopened.height(), 2);
    assert_eq!(reopened.tip(), tip);
    assert_eq!(reopened.state(), &state);
    fs::remove_file(&path).expect("файл удаляется");
}
