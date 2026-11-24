use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use chain::{
    Block, ChainState, Encode, FileStorage, Hash, KeyRing, Ledger, MemoryStorage, Pipeline,
    PipelineConfig, SecretKey, SignedTransaction, Status, Storage, StorageError, Transaction,
};
use game::{Action, Direction, PlayerId, Position};

const ANNA: PlayerId = PlayerId(1);
const BORIS: PlayerId = PlayerId(2);

fn config() -> PipelineConfig {
    PipelineConfig {
        difficulty: 8,
        miner_threads: 2,
        queue: 4,
        block_limit: 3,
        waiting_limit: 100,
    }
}

fn start() -> Pipeline<MemoryStorage> {
    Pipeline::start(MemoryStorage::new(), KeyRing::training(), config())
        .expect("пустое хранилище открывается")
}

fn signed(sender: PlayerId, nonce: u64, action: Action) -> SignedTransaction {
    SecretKey::training(sender).sign(Transaction {
        sender,
        nonce,
        action,
    })
}

/// Контрольная сумма состояния, которое получится из начального после перечисленных транзакций.
fn root_after(transactions: &[SignedTransaction]) -> Hash {
    let mut state = ChainState::genesis();
    for signed in transactions {
        state
            .apply(&signed.transaction)
            .expect("транзакция для теста должна применяться");
    }
    state.digest()
}

/// Опрашивает конвейер, пока условие не выполнится. Ждёт не дольше десяти секунд.
fn wait_until<S: Storage>(pipeline: &Pipeline<S>, is_ready: impl Fn(&Status) -> bool) -> Status {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = pipeline.status().expect("поток-владелец должен работать");
        if is_ready(&status) {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "конвейер не пришёл в нужное состояние за десять секунд: {status:?}"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn fresh_pipeline_stands_on_the_genesis_block() {
    let pipeline = start();
    let status = pipeline.status().expect("поток-владелец должен работать");
    assert_eq!(status.height, 0);
    assert_eq!(status.tip, Block::genesis().hash());
    assert_eq!(status.state_root, ChainState::genesis().digest());
    assert_eq!(status.waiting, 0);
    let report = pipeline.shutdown().expect("потоки завершаются без аварий");
    assert_eq!(report.ledger.height(), 0);
    assert_eq!(report.waiting, []);
}

#[test]
fn signed_move_ends_up_in_a_block() {
    let pipeline = start();
    let step = signed(ANNA, 0, Action::Move(Direction::East));
    let expected = root_after(std::slice::from_ref(&step));
    pipeline
        .submit(step)
        .expect("конвейер принимает транзакцию");
    let status = wait_until(&pipeline, |status| status.state_root == expected);
    assert_eq!(status.height, 1);
    assert_eq!(status.waiting, 0);
    let report = pipeline.shutdown().expect("потоки завершаются без аварий");
    let anna = report
        .ledger
        .state()
        .game()
        .player(ANNA)
        .expect("игрок есть");
    assert_eq!(anna.position, Position { x: 2, y: 1 });
}

#[test]
fn every_mined_block_carries_enough_work() {
    let pipeline = start();
    let moves = [
        signed(ANNA, 0, Action::Move(Direction::East)),
        signed(BORIS, 0, Action::Move(Direction::West)),
        signed(ANNA, 1, Action::Move(Direction::East)),
        signed(ANNA, 2, Action::PickUp),
    ];
    let expected = root_after(&moves);
    for signed in moves {
        pipeline
            .submit(signed)
            .expect("конвейер принимает транзакцию");
    }
    wait_until(&pipeline, |status| status.state_root == expected);
    let report = pipeline.shutdown().expect("потоки завершаются без аварий");
    let ledger = report.ledger;
    assert_eq!(ledger.difficulty(), 8);
    for block in ledger.ancestors(ledger.tip()) {
        if block.header().height > 0 {
            assert!(block.hash().leading_zero_bits() >= 8);
            assert!(
                block.transactions().len() <= 3,
                "в блоке не больше трёх транзакций"
            );
        }
    }
    assert_eq!(ledger.transactions_of(ANNA).count(), 3);
}

#[test]
fn forged_transaction_never_reaches_the_ledger() {
    let pipeline = start();
    // Борис подписывает ход от имени Анны.
    let forged = SecretKey::training(BORIS).sign(Transaction {
        sender: ANNA,
        nonce: 0,
        action: Action::Move(Direction::East),
    });
    let honest = signed(BORIS, 0, Action::Move(Direction::West));
    let expected = root_after(std::slice::from_ref(&honest));
    pipeline
        .submit(forged)
        .expect("конвейер принимает транзакцию");
    pipeline
        .submit(honest)
        .expect("конвейер принимает транзакцию");
    let status = wait_until(&pipeline, |status| status.state_root == expected);
    assert_eq!(status.refused_signatures, 1);
    let report = pipeline.shutdown().expect("потоки завершаются без аварий");
    assert_eq!(report.ledger.transactions_of(ANNA).count(), 0);
    assert_eq!(report.refused_signatures, 1);
}

#[test]
fn moves_wait_for_the_missing_number() {
    let pipeline = start();
    let first = signed(ANNA, 0, Action::Move(Direction::East));
    let second = signed(ANNA, 1, Action::Move(Direction::East));
    let expected = root_after(&[first.clone(), second.clone()]);
    pipeline
        .submit(second)
        .expect("конвейер принимает транзакцию");
    let status = wait_until(&pipeline, |status| status.waiting == 1);
    assert_eq!(status.height, 0, "ход с номером 1 ждёт хода с номером 0");
    pipeline
        .submit(first)
        .expect("конвейер принимает транзакцию");
    wait_until(&pipeline, |status| status.state_root == expected);
    let report = pipeline.shutdown().expect("потоки завершаются без аварий");
    assert_eq!(report.waiting, []);
}

#[test]
fn move_refused_by_the_game_is_counted_and_dropped() {
    let pipeline = start();
    let into_wall = signed(ANNA, 0, Action::Move(Direction::North));
    let honest = signed(BORIS, 0, Action::Move(Direction::West));
    let expected = root_after(std::slice::from_ref(&honest));
    pipeline
        .submit(into_wall)
        .expect("конвейер принимает транзакцию");
    pipeline
        .submit(honest)
        .expect("конвейер принимает транзакцию");
    let status = wait_until(&pipeline, |status| {
        status.state_root == expected && status.waiting == 0
    });
    assert_eq!(status.refused_transactions, 1);
    assert_eq!(status.refused_signatures, 0);
    let _ = pipeline.shutdown().expect("потоки завершаются без аварий");
}

#[test]
fn waiting_room_has_a_limit() {
    // При сложности 200 блок не будет подобран никогда: всё принятое остаётся ждать.
    let config = PipelineConfig {
        difficulty: 200,
        waiting_limit: 3,
        ..config()
    };
    let pipeline = Pipeline::start(MemoryStorage::new(), KeyRing::training(), config)
        .expect("пустое хранилище открывается");
    for nonce in 0..5 {
        pipeline
            .submit(signed(ANNA, nonce, Action::Wait))
            .expect("конвейер принимает транзакцию");
    }
    let status = wait_until(&pipeline, |status| status.refused_transactions == 2);
    assert_eq!(status.waiting, 3);
    assert_eq!(status.height, 0);
    let report = pipeline
        .shutdown()
        .expect("подбор прерывается, потоки завершаются");
    assert_eq!(report.waiting.len(), 3);
    assert_eq!(report.refused_transactions, 2);
}

#[test]
fn shutdown_loses_nothing() {
    let pipeline = start();
    let total = 24_u64;
    for nonce in 0..total / 2 {
        for player in [ANNA, BORIS] {
            pipeline
                .submit(signed(player, nonce, Action::Wait))
                .expect("конвейер принимает транзакцию");
        }
    }
    // Остановка сразу после отправки: часть ходов ещё в каналах, часть в очереди, часть в блоках.
    let report = pipeline.shutdown().expect("потоки завершаются без аварий");
    let ledger = &report.ledger;
    let in_blocks = ledger.transactions_of(ANNA).count() + ledger.transactions_of(BORIS).count();
    let accounted = u64::try_from(in_blocks + report.waiting.len()).expect("число невелико");
    assert_eq!(
        accounted + report.refused_signatures + report.refused_transactions,
        total,
        "каждый ход либо в блоке, либо в очереди, либо посчитан как отклонённый"
    );
    assert_eq!(report.refused_signatures + report.refused_transactions, 0);
    for waiting in &report.waiting {
        assert!(
            waiting.nonce >= ledger.state().next_nonce(waiting.sender),
            "в очереди не остаётся ходов, уже попавших в блоки"
        );
    }
}

#[test]
fn blocks_written_by_the_pipeline_can_be_reopened() {
    let path = std::env::temp_dir().join(format!("dungeon-stage-37-{}.chain", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let storage = FileStorage::open(&path).expect("файл создаётся");
    let pipeline = Pipeline::start(storage, KeyRing::training(), config())
        .expect("пустое хранилище открывается");
    let step = signed(ANNA, 0, Action::Move(Direction::East));
    let expected = root_after(std::slice::from_ref(&step));
    pipeline
        .submit(step)
        .expect("конвейер принимает транзакцию");
    let status = wait_until(&pipeline, |status| status.state_root == expected);
    drop(pipeline.shutdown().expect("потоки завершаются без аварий"));

    let storage = FileStorage::open(&path).expect("файл открывается заново");
    let reopened =
        Ledger::with_settings(storage, Vec::new(), 8).expect("записанные блоки проходят проверку");
    assert_eq!(reopened.tip(), status.tip);
    assert_eq!(reopened.height(), 1);
    let _ = std::fs::remove_file(&path);
}

/// Хранилище, которое сообщает о своём уничтожении. Журнал живёт в потоке-владельце,
/// поэтому сообщение означает, что владелец завершился.
struct Watched {
    inner: MemoryStorage,
    released: mpsc::Sender<()>,
}

impl Storage for Watched {
    fn put(&mut self, block: Block) -> Result<(), StorageError> {
        self.inner.put(block)
    }

    fn get(&self, hash: &Hash) -> Option<&Block> {
        self.inner.get(hash)
    }

    fn get_at(&self, position: usize) -> Option<&Block> {
        self.inner.get_at(position)
    }

    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        let _ = self.released.send(());
    }
}

#[test]
fn forgotten_handle_still_stops_its_threads() {
    // При сложности 200 подбор сам не закончится: остановить его может только отметка.
    let config = PipelineConfig {
        difficulty: 200,
        ..config()
    };
    let (released, ledger_gone) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        let storage = Watched {
            inner: MemoryStorage::new(),
            released,
        };
        let pipeline = Pipeline::start(storage, KeyRing::training(), config)
            .expect("пустое хранилище открывается");
        pipeline
            .submit(signed(ANNA, 0, Action::Wait))
            .expect("конвейер принимает транзакцию");
        wait_until(&pipeline, |status| status.waiting == 1);
        drop(pipeline);
        let _ = done.send(ledger_gone.try_recv().is_ok());
    });
    let is_ledger_gone = finished
        .recv_timeout(Duration::from_secs(10))
        .expect("уничтожение ручки не должно ждать вечно");
    assert!(is_ledger_gone, "к концу drop поток-владелец уже завершён");
}
